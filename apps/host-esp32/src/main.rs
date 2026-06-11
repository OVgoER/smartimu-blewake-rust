//! SmartIMU Host ESP32 Firmware
//!
//! Host controller firmware entry point.
//! Assembles BSP, components, and starts the host control loop.

#![no_std]
#![no_main]

use bt_hci::controller::ExternalController;
use bt_hci::param::{AddrKind, BdAddr};
use embassy_executor::Spawner;
use embassy_futures::join::join3;
use embassy_time::{Duration, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::ledc::{LSGlobalClkSource, Ledc, LowSpeed, timer, timer::TimerIFace};
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_radio::ble::controller::BleConnector;
use static_cell::StaticCell;
use trouble_host::prelude::*;

use smartimu_bsp_host_esp32::{
    CONFIG_PARTITION_ADDRESS, CONFIG_PARTITION_SIZE, DEFAULT_HOST_ID, DualSlotStore,
    Esp32HostFlash, HostImu, HostServoPwm, PowerButton,
};
use smartimu_core::{DeviceError, DeviceErrorCode, NodeState};
use smartimu_host::{HostActionExecutor, HostApp, NodeObservation};
use smartimu_link::HostLink;
use smartimu_link_ble::{TroubleHostLink, TroubleHostLinkResources, TroubleHostLinkRunner};
use smartimu_pose::{
    OrientationEstimate, OrientationEstimator, PoseRuntimeConfig, RelativePoseCalculator,
};
use smartimu_profile::{
    HostProfileSnapshot, RestoredProfileSource, SnapshotStore, decode_host_profile,
    restore_host_profile,
};
use smartimu_protocol::{
    HostRequest, LinkMessage, decode_message_with_header, encode_message_with_header,
};
use smartimu_servo::{ServoController, ServoRuntimeConfig};

extern crate alloc;

include!(concat!(env!("OUT_DIR"), "/default_profile.rs"));

static HOST_LINK_RESOURCES: StaticCell<TroubleHostLinkResources> = StaticCell::new();

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 1;
const NODE_ADDR_BYTES: [u8; 6] = [0xFF, 0x9F, 0x1A, 0x05, 0xE4, 0xFF];

fn restore_source_label(source: RestoredProfileSource) -> &'static str {
    match source {
        RestoredProfileSource::Persisted => "persisted",
        RestoredProfileSource::Default => "default",
    }
}

esp_bootloader_esp_idf::esp_app_desc!();

struct HostRuntime<'a> {
    link: TroubleHostLink,
    pose: RelativePoseCalculator,
    estimator: OrientationEstimator,
    servo: ServoController,
    servo_pwm: HostServoPwm<'a>,
    store: DualSlotStore<Esp32HostFlash>,
    host_orientation: [f32; 3],
    node_orientation: [f32; 3],
    pending_servo_target: Option<i16>,
    node_observation: NodeObservation,
    node_stale_timeout_ms: u32,
    last_node_frame_ms: Option<u32>,
    stale_reported: bool,
}

fn pose_runtime_config(profile: &HostProfileSnapshot) -> PoseRuntimeConfig {
    PoseRuntimeConfig::new(
        profile.pose.relative_pose_enabled,
        profile.pose.filter_alpha,
        profile.pose.install_offset_pitch,
        profile.pose.install_offset_roll,
        profile.pose.install_offset_yaw,
    )
}

fn servo_runtime_config(profile: &HostProfileSnapshot) -> ServoRuntimeConfig {
    ServoRuntimeConfig::new(
        profile.servo.min_angle,
        profile.servo.max_angle,
        profile.servo.center_angle,
        profile.servo.smooth_enabled,
        profile.servo.smooth_tau_ms,
        profile.servo.hold_on_loss,
        profile.servo.hold_timeout_ms,
    )
}

impl<'a> HostRuntime<'a> {
    fn new(
        link: TroubleHostLink,
        servo_pwm: HostServoPwm<'a>,
        profile: &HostProfileSnapshot,
        store: DualSlotStore<Esp32HostFlash>,
    ) -> Self {
        let mut servo = ServoController::new();
        servo.apply_config(servo_runtime_config(profile));

        Self {
            link,
            pose: RelativePoseCalculator::new(pose_runtime_config(profile)),
            estimator: OrientationEstimator::new(profile.pose.filter_alpha),
            servo,
            servo_pwm,
            store,
            host_orientation: [0.0, 0.0, 0.0],
            node_orientation: [0.0, 5.0, 0.0],
            pending_servo_target: None,
            node_observation: NodeObservation::new(),
            node_stale_timeout_ms: profile.link.node_stale_timeout_ms,
            last_node_frame_ms: None,
            stale_reported: false,
        }
    }

    fn set_host_orientation(&mut self, orientation: OrientationEstimate) {
        self.host_orientation = [orientation.roll, orientation.pitch, orientation.yaw];
    }

    fn send_request(&mut self, request: HostRequest) -> Result<(), DeviceError> {
        let msg = LinkMessage::HostRequest(request);
        let mut buf = [0u8; smartimu_protocol::MAX_PAYLOAD_SIZE];
        let len = encode_message_with_header(&msg, &mut buf)
            .map_err(|_| DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed))?;
        HostLink::send(&mut self.link, &buf[..len])
            .map_err(|_| DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed))
    }

    fn has_unhealthy_node_state(&self) -> bool {
        self.node_observation.is_unhealthy()
    }

    fn has_health_snapshot(&self) -> bool {
        self.node_observation.has_snapshot()
    }

    fn apply_profile_to_runtime(&mut self, profile: &HostProfileSnapshot) {
        self.pose = RelativePoseCalculator::new(pose_runtime_config(profile));
        self.estimator = OrientationEstimator::new(profile.pose.filter_alpha);
        self.servo.apply_config(servo_runtime_config(profile));
        self.pending_servo_target = None;
        self.node_stale_timeout_ms = profile.link.node_stale_timeout_ms;
    }
}

fn reconcile_node_health(app: &mut HostApp, runtime: &mut HostRuntime<'_>) {
    let unhealthy = runtime.has_unhealthy_node_state();
    if unhealthy && !runtime.node_observation.health_fault_active() {
        let actions = app.on_pose_invalid();
        let _ = app.execute_actions(&actions, runtime);
        runtime.node_observation.set_health_fault_active(true);
    } else if !unhealthy
        && runtime.node_observation.health_fault_active()
        && runtime.has_health_snapshot()
    {
        let actions = app.on_recovery_requested();
        let _ = app.execute_actions(&actions, runtime);
        runtime.node_observation.set_health_fault_active(false);
    }
}

fn log_node_snapshot(app: &HostApp, runtime: &HostRuntime<'_>) {
    let snapshot = app.status_snapshot(&runtime.node_observation);
    log::info!("host snapshot: {}", snapshot);

    if let Some(status) = runtime.node_observation.status() {
        let state = snapshot.node_state.unwrap_or(NodeState::Fault);
        let error = snapshot.node_error.unwrap_or(DeviceErrorCode::IllegalState);
        log::info!(
            "node status: state={} uptime={}s deep_sleep={} motion={} revision={} error={}",
            state,
            status.uptime_seconds,
            status.deep_sleep_count,
            status.motion_detect_count,
            status.profile_revision,
            error
        );
    }

    if let Some(battery) = runtime.node_observation.battery() {
        log::info!(
            "node battery: {}% {}mV charging={} critical={}",
            battery.level_percent,
            battery.voltage_mv,
            battery.is_charging,
            battery.is_critical
        );
    }
}

impl HostActionExecutor for HostRuntime<'_> {
    fn start_local_pose(&mut self) -> Result<(), DeviceError> {
        log::info!("HIL host.local_pose_started");
        Ok(())
    }

    fn start_node_discovery(&mut self) -> Result<(), DeviceError> {
        log::info!("HIL host.node_discovery_started");
        self.link
            .start_discovery()
            .map_err(|_| DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed))
    }

    fn mark_node_online(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }

    fn mark_node_stale(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }

    fn compute_relative_pose(&mut self) -> Result<(), DeviceError> {
        let relative = self
            .pose
            .calculate(self.host_orientation, self.node_orientation);
        let target = self.pose.to_servo_targets(&relative);
        self.pending_servo_target = Some(target.pitch);
        log::info!("HIL host.relative_pose_computed pitch={}", target.pitch);
        Ok(())
    }

    fn publish_servo_target(&mut self) -> Result<(), DeviceError> {
        if let Some(target) = self.pending_servo_target.take() {
            let _ = self.servo.set_target(target).map_err(DeviceError::from)?;
            self.servo_pwm.set_angle(target)?;
            log::info!("HIL host.servo_target_published angle={}", target);
        }
        Ok(())
    }

    fn hold_servo_target(&mut self) -> Result<(), DeviceError> {
        if let Some(target) = self.servo.hold_last() {
            self.servo_pwm.set_angle(target)?;
        }
        Ok(())
    }

    fn center_servo(&mut self) -> Result<(), DeviceError> {
        let _ = self.servo.center().map_err(DeviceError::from)?;
        self.servo_pwm.center()?;
        Ok(())
    }

    fn disable_servo_output(&mut self) -> Result<(), DeviceError> {
        self.servo.disable();
        Ok(())
    }

    fn persist_host_profile(&mut self, profile: &HostProfileSnapshot) -> Result<(), DeviceError> {
        self.store
            .save(profile)
            .map_err(|_| DeviceError::new(DeviceErrorCode::StorageInitFailed))?;
        log::info!("HIL host.persist_profile revision={}", profile.revision);
        Ok(())
    }

    fn apply_host_profile(&mut self, profile: &HostProfileSnapshot) -> Result<(), DeviceError> {
        self.apply_profile_to_runtime(profile);
        log::info!("HIL host.apply_profile revision={}", profile.revision);
        Ok(())
    }

    fn raise_fault(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }
}

async fn host_loop<I2C>(
    mut app: HostApp,
    mut runtime: HostRuntime<'_>,
    mut host_imu: HostImu<I2C>,
    button: PowerButton<'_>,
) -> !
where
    I2C: embedded_hal::i2c::I2c,
{
    let startup_actions = app.init();
    let _ = app.execute_actions(&startup_actions, &mut runtime);

    let mut control_enabled = false;
    let mut timestamp_ms: u32 = 0;

    loop {
        if button.is_pressed() && !control_enabled {
            let actions = app.enable_control();
            let _ = app.execute_actions(&actions, &mut runtime);
            control_enabled = true;
        }

        if let Ok(sample) = host_imu.read_sample(timestamp_ms) {
            let estimate =
                runtime
                    .estimator
                    .estimate([sample.accel_x, sample.accel_y, sample.accel_z]);
            runtime.set_host_orientation(estimate);

            if !app.is_local_pose_ready() {
                log::info!("HIL host.local_pose_ready");
                let actions = app.on_local_pose_ready();
                let _ = app.execute_actions(&actions, &mut runtime);
            }
        }

        if let Some(event) = runtime.link.poll_event() {
            match event {
                smartimu_link::LinkEvent::SessionOpened => {
                    runtime.last_node_frame_ms = Some(timestamp_ms);
                    runtime.stale_reported = false;
                    let _ = runtime.send_request(HostRequest::GetStatus);
                }
                smartimu_link::LinkEvent::SessionClosed => {
                    let actions = app.on_node_disconnected();
                    let _ = app.execute_actions(&actions, &mut runtime);
                    runtime.last_node_frame_ms = None;
                    runtime.stale_reported = false;
                    runtime.node_observation.clear();
                    log::warn!("node session closed");
                }
                smartimu_link::LinkEvent::DataReceived => {
                    if let Some(frame) = runtime.link.poll_frame() {
                        if let Ok(message) = decode_message_with_header(frame.as_slice()) {
                            runtime.last_node_frame_ms = Some(timestamp_ms);
                            runtime.stale_reported = false;
                            match message {
                                LinkMessage::NodeHello(_) => {
                                    log::info!("HIL host.node_hello_received");
                                    let actions = app.on_node_hello();
                                    let _ = app.execute_actions(&actions, &mut runtime);
                                }
                                LinkMessage::NodeTelemetry(telemetry) => {
                                    log::info!("HIL host.node_telemetry_received");
                                    if let Some(q) = telemetry.orientation {
                                        let quat = [
                                            q[0] as f32 / 32767.0,
                                            q[1] as f32 / 32767.0,
                                            q[2] as f32 / 32767.0,
                                            q[3] as f32 / 32767.0,
                                        ];
                                        let estimate = OrientationEstimate::from_quaternion(quat);
                                        runtime.node_orientation =
                                            [estimate.roll, estimate.pitch, estimate.yaw];
                                    }
                                    let actions = app.on_node_telemetry();
                                    let _ = app.execute_actions(&actions, &mut runtime);
                                }
                                LinkMessage::NodeStatus(status) => {
                                    if status.error_code != 0 {
                                        log::warn!(
                                            "node status reports error_code={}, state={}",
                                            status.error_code,
                                            status.state
                                        );
                                    }
                                    runtime.node_observation.update_status(status);
                                    log_node_snapshot(&app, &runtime);
                                    reconcile_node_health(&mut app, &mut runtime);
                                }
                                LinkMessage::NodeBattery(battery) => {
                                    if battery.is_critical {
                                        log::warn!(
                                            "node battery critical: {}% {}mV",
                                            battery.level_percent,
                                            battery.voltage_mv
                                        );
                                    }
                                    runtime.node_observation.update_battery(battery);
                                    log_node_snapshot(&app, &runtime);
                                    reconcile_node_health(&mut app, &mut runtime);
                                }
                                LinkMessage::Ack(_ack) => {}
                                LinkMessage::Error(_err) => {}
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if runtime.link.is_connected()
            && !runtime.stale_reported
            && runtime.node_stale_timeout_ms > 0
        {
            if let Some(last_frame_ms) = runtime.last_node_frame_ms {
                if timestamp_ms.wrapping_sub(last_frame_ms) >= runtime.node_stale_timeout_ms {
                    let actions = app.on_node_timeout();
                    let _ = app.execute_actions(&actions, &mut runtime);
                    runtime.stale_reported = true;
                    log::warn!(
                        "node telemetry stale after {} ms",
                        runtime.node_stale_timeout_ms
                    );
                }
            }
        }

        timestamp_ms = timestamp_ms.wrapping_add(50);
        Timer::after(Duration::from_millis(50)).await;
    }
}

#[allow(
    clippy::large_stack_frames,
    reason = "runtime setup with BLE resources and drivers naturally requires larger stack frames"
)]
#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    esp_println::logger::init_logger(log::LevelFilter::Info);

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 65536);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let sw_interrupt =
        esp_hal::interrupt::software::SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    esp_rtos::start(timg0.timer0, sw_interrupt.software_interrupt0);

    let radio_init = esp_radio::init().expect("Failed to initialize BLE controller");
    let transport = BleConnector::new(&radio_init, peripherals.BT, Default::default()).unwrap();
    let ble_controller = ExternalController::<_, 1>::new(transport);
    let mut resources: HostResources<DefaultPacketPool, CONNECTIONS_MAX, L2CAP_CHANNELS_MAX> =
        HostResources::new();
    let stack = trouble_host::new(ble_controller, &mut resources);
    let Host {
        central,
        mut runner,
        ..
    } = stack.build();

    let link_resources = HOST_LINK_RESOURCES.init(TroubleHostLinkResources::new());
    let (link_runner, link_handle) = TroubleHostLinkRunner::new(
        &stack,
        central,
        AddrKind::RANDOM,
        BdAddr::new(NODE_ADDR_BYTES),
        link_resources,
    );

    let i2c_cfg = I2cConfig::default().with_frequency(Rate::from_hz(400_000));
    let i2c = I2c::new(peripherals.I2C0, i2c_cfg)
        .unwrap()
        .with_sda(peripherals.GPIO6)
        .with_scl(peripherals.GPIO7);
    let mut host_imu = HostImu::new(i2c);
    let _ = host_imu.init();

    let default_profile =
        decode_host_profile(DEFAULT_HOST_PROFILE_BYTES).expect("generated host profile");
    let mut store = DualSlotStore::new(
        Esp32HostFlash::new(),
        CONFIG_PARTITION_ADDRESS,
        CONFIG_PARTITION_SIZE,
    );
    let restored = restore_host_profile(&mut store, &default_profile);
    log::info!(
        "HIL host.profile_restored source={}",
        restore_source_label(restored.source)
    );
    let app = HostApp::with_profile(restored.profile.clone());
    let _ = DEFAULT_HOST_ID;

    let button = PowerButton::new(peripherals.GPIO9);

    let servo_cfg = servo_runtime_config(&restored.profile);

    let mut ledc = Ledc::new(peripherals.LEDC);
    ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
    let mut timer = ledc.timer::<LowSpeed>(timer::Number::Timer0);
    let _ = timer.configure(timer::config::Config {
        duty: timer::config::Duty::Duty14Bit,
        clock_source: timer::LSClockSource::APBClk,
        frequency: Rate::from_hz(50),
    });
    let servo_pwm =
        HostServoPwm::new(&ledc, &timer, peripherals.GPIO4, servo_cfg).expect("servo pwm init");

    let runtime = HostRuntime::new(link_handle, servo_pwm, &restored.profile, store);

    let _ = join3(
        runner.run(),
        link_runner.run(),
        host_loop(app, runtime, host_imu, button),
    )
    .await;

    loop {
        Timer::after(Duration::from_secs(1)).await;
    }
}
