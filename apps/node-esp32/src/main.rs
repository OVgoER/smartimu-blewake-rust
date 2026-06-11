//! SmartIMU Node ESP32 Firmware
//!
//! Gimbal node firmware entry point.
//! Assembles BSP, components, and starts the node orchestration.

#![no_std]
#![no_main]

use bt_hci::controller::ExternalController;
use embassy_executor::Spawner;
use embassy_futures::join::join3;
use embassy_time::{Duration, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::rtc_cntl::wakeup_cause;
use esp_hal::system::SleepSource;
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_radio::ble::controller::BleConnector;
use static_cell::StaticCell;
use trouble_host::prelude::*;

use smartimu_bsp_node_esp32::{
    self, CONFIG_PARTITION_ADDRESS, CONFIG_PARTITION_SIZE, DEFAULT_NODE_ID,
    DeepSleepWakeSource, DualSlotStore, Esp32Flash, Esp32Led, Esp32Power, do_deep_sleep,
};
use smartimu_core::{
    BatteryStatus, Capabilities, DeviceError, DeviceErrorCode, ImuSample, NodeEvent, NodeState,
    PROTOCOL_VERSION,
};
use smartimu_driver_mpu6050::Mpu6050;
use smartimu_link::NodeLink;
use smartimu_link_ble::{TroubleNodeLink, TroubleNodeLinkResources, TroubleNodeLinkRunner};
use smartimu_motion::{MotionDetector, MotionResult, MotionRuntimeConfig};
use smartimu_node::{NodeAction, NodeActionExecutor, NodeActions, NodeApp};
use smartimu_pose::OrientationEstimator;
use smartimu_profile::{
    NodeProfileSnapshot, RestoredProfileSource, SnapshotStore, decode_node_profile,
    restore_node_profile,
};
use smartimu_protocol::{
    Ack, HostRequest, LinkError, LinkMessage, NodeBattery, NodeHello, NodeStatus, NodeTelemetry,
    decode_message_with_header, encode_message_with_header,
};

extern crate alloc;

include!(concat!(env!("OUT_DIR"), "/default_profile.rs"));

static LINK_RESOURCES: StaticCell<TroubleNodeLinkResources> = StaticCell::new();

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 1;
const NODE_ADDR_BYTES: [u8; 6] = [0xFF, 0x9F, 0x1A, 0x05, 0xE4, 0xFF];

fn restore_source_label(source: RestoredProfileSource) -> &'static str {
    match source {
        RestoredProfileSource::Persisted => "persisted",
        RestoredProfileSource::Default => "default",
    }
}

fn node_event_label(event: NodeEvent) -> &'static str {
    match event {
        NodeEvent::MotionWakeDetected => "MotionWakeDetected",
        NodeEvent::BootRestored => "BootRestored",
        NodeEvent::LinkSessionOpened => "LinkSessionOpened",
        NodeEvent::LinkSessionClosed => "LinkSessionClosed",
        NodeEvent::TelemetryTick => "TelemetryTick",
        NodeEvent::NodeConfigPatchReceived => "NodeConfigPatchReceived",
        NodeEvent::ConfigApplied => "ConfigApplied",
        NodeEvent::IdleTimeout => "IdleTimeout",
        NodeEvent::BatteryCritical => "BatteryCritical",
        NodeEvent::FatalError => "FatalError",
    }
}

fn node_action_label(action: NodeAction) -> &'static str {
    match action {
        NodeAction::RestoreImuFast => "RestoreImuFast",
        NodeAction::StartLinkAdvertising => "StartLinkAdvertising",
        NodeAction::SendNodeHello => "SendNodeHello",
        NodeAction::StartTelemetryLoop => "StartTelemetryLoop",
        NodeAction::StopTelemetryLoop => "StopTelemetryLoop",
        NodeAction::PersistNodeProfile => "PersistNodeProfile",
        NodeAction::ApplyNodeConfig => "ApplyNodeConfig",
        NodeAction::EnterDeepSleep => "EnterDeepSleep",
        NodeAction::RaiseFault => "RaiseFault",
        NodeAction::None => "None",
    }
}

fn log_state_machine_transition(
    event: NodeEvent,
    before: NodeState,
    after: NodeState,
    actions: &NodeActions,
) {
    let mut header_logged = false;

    if before != after {
        log::info!(
            "HIL node.sm event={} state={} -> {}",
            node_event_label(event),
            before,
            after
        );
        header_logged = true;
    }

    for action in actions.iter().copied() {
        if matches!(action, NodeAction::None) {
            continue;
        }

        if !header_logged {
            log::info!(
                "HIL node.sm event={} state={} -> {}",
                node_event_label(event),
                before,
                after
            );
            header_logged = true;
        }

        log::info!("HIL node.sm action={}", node_action_label(action));
    }
}

fn log_imu_sample(
    phase: &str,
    sample: &ImuSample,
    state: NodeState,
    has_interrupt: bool,
    motion_result: Option<MotionResult>,
) {
    let timestamp_ms = sample.timestamp_ms;
    let accel_x = sample.accel_x;
    let accel_y = sample.accel_y;
    let accel_z = sample.accel_z;
    let magnitude_g = sample.magnitude_g();

    match motion_result {
        Some(result) => log::info!(
            "HIL imu.{} ts={}ms state={} accel=({}, {}, {}) mag_g={:.3} hw_int={} motion={:?}",
            phase,
            timestamp_ms,
            state,
            accel_x,
            accel_y,
            accel_z,
            magnitude_g,
            has_interrupt,
            result
        ),
        None => log::info!(
            "HIL imu.{} ts={}ms state={} accel=({}, {}, {}) mag_g={:.3} hw_int={}",
            phase,
            timestamp_ms,
            state,
            accel_x,
            accel_y,
            accel_z,
            magnitude_g,
            has_interrupt
        ),
    }
}

fn log_motion_transition(
    last_motion_result: &mut MotionResult,
    phase: &str,
    sample: &ImuSample,
    state: NodeState,
    has_interrupt: bool,
    motion_result: MotionResult,
) {
    let motion_active = !matches!(motion_result, MotionResult::None);
    let state_changed = *last_motion_result != motion_result;

    if has_interrupt || (motion_active && state_changed) {
        log_imu_sample(phase, sample, state, has_interrupt, Some(motion_result));
    }

    *last_motion_result = motion_result;
}

fn log_wake_threshold(tag: &str, profile: &NodeProfileSnapshot) {
    let threshold_g = profile.motion.motion_threshold_g;
    let wom_lsb = profile.motion.wom_threshold_lsb();
    let threshold_mg = (wom_lsb as u32) * 31;

    log::info!(
        "HIL node.{} motion_threshold_g={:.3} wom_threshold_lsb={} approx_threshold_mg={} motion_duration_samples={:.2}",
        tag,
        threshold_g,
        wom_lsb,
        threshold_mg,
        profile.motion.motion_duration_samples
    );
}

fn prepare_sensor_for_deep_sleep<I2C>(
    sensor: &mut Mpu6050<I2C>,
    profile: &NodeProfileSnapshot,
    tag: &str,
) -> bool
where
    I2C: embedded_hal::i2c::I2c,
{
    let wom_lsb = profile.motion.wom_threshold_lsb();
    log_wake_threshold(tag, profile);
    match sensor.prepare_for_deep_sleep(wom_lsb) {
        Ok(()) => {
            log::info!("HIL node.deep_sleep_imu_ready wom_threshold_lsb={}", wom_lsb);
            true
        }
        Err(_) => {
            log::error!("HIL node.deep_sleep_imu_prepare_failed wom_threshold_lsb={}", wom_lsb);
            false
        }
    }
}

fn handle_node_event<I2C>(
    app: &mut NodeApp,
    runtime: &mut NodeRuntime<I2C>,
    event: NodeEvent,
    timestamp_ms: u32,
) -> Result<(), DeviceError>
where
    I2C: embedded_hal::i2c::I2c,
{
    let before = app.state();
    let actions = match event {
        NodeEvent::MotionWakeDetected => app.on_motion_wake(),
        NodeEvent::BootRestored => app.on_boot_restored(),
        NodeEvent::LinkSessionOpened => app.on_link_session_opened(),
        NodeEvent::LinkSessionClosed => app.on_link_session_closed(),
        NodeEvent::TelemetryTick => app.on_telemetry_tick(),
        NodeEvent::NodeConfigPatchReceived => app.on_config_patch_received(),
        NodeEvent::ConfigApplied => app.on_config_applied(),
        NodeEvent::IdleTimeout => app.on_idle_timeout(),
        NodeEvent::BatteryCritical => app.on_battery_critical(),
        NodeEvent::FatalError => app.on_fatal_error(),
    };
    let after = app.state();
    log_state_machine_transition(event, before, after, &actions);
    if before != after
        || actions
            .iter()
            .any(|action| matches!(action, NodeAction::EnterDeepSleep | NodeAction::RaiseFault))
    {
        runtime.show_led_state(after, timestamp_ms);
    }
    app.execute_actions(&actions, runtime)
}

esp_bootloader_esp_idf::esp_app_desc!();

struct NodeRuntime<I2C> {
    power: Esp32Power,
    led: Esp32Led<'static>,
    led_enabled: bool,
    link: TroubleNodeLink,
    motion: MotionDetector,
    orientation: OrientationEstimator,
    store: DualSlotStore<Esp32Flash>,
    pending_hello: Option<([u8; smartimu_protocol::MAX_PAYLOAD_SIZE], usize)>,
    telemetry_running: bool,
    telemetry_interval_ms: u32,
    include_orientation: bool,
    include_gyro: bool,
    last_telemetry_ms: u32,
    idle_timeout_ms: u32,
    last_activity_ms: u32,
    motion_detect_count: u32,
    deep_sleep_count: u32,
    last_error: DeviceErrorCode,
    /// Set to true when EnterDeepSleep action is executed.
    /// The app layer should call esp_rtos::sleep() and block until wake.
    pending_deep_sleep: bool,
    /// Owned MPU6050 sensor (used by restore_imu_fast to re-init after wake).
    sensor: Option<Mpu6050<I2C>>,
}

impl<I2C> NodeRuntime<I2C>
where
    I2C: embedded_hal::i2c::I2c,
{
    fn new(link: TroubleNodeLink, store: DualSlotStore<Esp32Flash>, led: Esp32Led<'static>) -> Self {
        Self {
            power: Esp32Power::new(),
            led,
            led_enabled: true,
            link,
            motion: MotionDetector::new(),
            orientation: OrientationEstimator::default(),
            store,
            pending_hello: None,
            telemetry_running: false,
            telemetry_interval_ms: 100,
            include_orientation: false,
            include_gyro: false,
            last_telemetry_ms: 0,
            idle_timeout_ms: 30_000,
            last_activity_ms: 0,
            motion_detect_count: 0,
            deep_sleep_count: 0,
            last_error: DeviceErrorCode::NoError,
            pending_deep_sleep: false,
            sensor: None,
        }
    }

    /// Attach the motion sensor so restore_imu_fast can re-init it after wake.
    fn with_sensor(self, sensor: Mpu6050<I2C>) -> Self {
        Self {
            sensor: Some(sensor),
            ..self
        }
    }

    /// Re-initialize the motion sensor after deep sleep wake.
    fn sensor_mut(&mut self) -> Option<&mut Mpu6050<I2C>> {
        self.sensor.as_mut()
    }

    fn note_activity(&mut self, timestamp_ms: u32) {
        self.last_activity_ms = timestamp_ms;
    }

    fn show_led_state(&mut self, state: NodeState, timestamp_ms: u32) {
        if self.led_enabled {
            let _ = self.led.show_node_state(state, timestamp_ms);
        } else {
            let _ = self.led.show_node_state(NodeState::DeepSleep, timestamp_ms);
        }
    }

    fn tick_led(&mut self, timestamp_ms: u32) {
        if self.led_enabled {
            let _ = self.led.tick(timestamp_ms);
        }
    }

    fn send_message(&mut self, msg: &LinkMessage) -> Result<(), DeviceError> {
        let mut buf = [0u8; smartimu_protocol::MAX_PAYLOAD_SIZE];
        let len = encode_message_with_header(msg, &mut buf)
            .map_err(|_| DeviceError::new(DeviceErrorCode::LinkFailed))?;
        NodeLink::send(&mut self.link, &buf[..len])
            .map_err(|_| DeviceError::new(DeviceErrorCode::LinkFailed))
    }

    fn send_sample_telemetry(
        &mut self,
        sample: &smartimu_core::ImuSample,
    ) -> Result<(), DeviceError> {
        if !self.telemetry_running || !self.link.is_connected() {
            return Ok(());
        }

        let magnitude_g = sample.magnitude_g();
        let orientation = self
            .orientation
            .estimate([sample.accel_x, sample.accel_y, sample.accel_z])
            .to_quaternion();
        let orientation_q = orientation.map(|v| (v * 32767.0) as i16);
        let mut telemetry = NodeTelemetry::new(sample.timestamp_ms)
            .with_accel_magnitude((magnitude_g * 100.0) as u16);

        if self.include_orientation {
            telemetry = telemetry.with_orientation(orientation_q);
        }

        if self.include_gyro {
            telemetry = telemetry.with_gyro([0, 0, 0]);
        }

        let msg = LinkMessage::NodeTelemetry(telemetry);
        self.send_message(&msg)?;
        self.last_telemetry_ms = sample.timestamp_ms;
        Ok(())
    }

    fn send_status(
        &mut self,
        state: NodeState,
        uptime_ms: u32,
        profile_revision: u32,
    ) -> Result<(), DeviceError> {
        let msg = LinkMessage::NodeStatus(NodeStatus::new(
            state,
            uptime_ms / 1000,
            self.deep_sleep_count,
            self.motion_detect_count,
            profile_revision,
            self.last_error,
        ));
        self.send_message(&msg)
    }

    fn send_battery(&mut self) -> Result<(), DeviceError> {
        let voltage_mv = self
            .power
            .read_battery_voltage()
            .unwrap_or(BatteryStatus::CRITICAL_THRESHOLD_MV);
        let level_percent = self.power.get_battery_level().unwrap_or(0);
        let status = BatteryStatus::new(level_percent, voltage_mv, false);
        self.send_message(&LinkMessage::NodeBattery(NodeBattery::from_core(&status)))
    }

    fn send_ack(&mut self, original_msg_type: u8, sequence: u32) -> Result<(), DeviceError> {
        self.send_message(&LinkMessage::Ack(Ack::ok(original_msg_type, sequence)))
    }

    fn send_error(&mut self, code: DeviceErrorCode, message: &str) -> Result<(), DeviceError> {
        self.last_error = code;
        self.send_message(&LinkMessage::Error(LinkError::new(code.as_u8(), message)))
    }
}

impl<I2C> NodeActionExecutor for NodeRuntime<I2C>
where
    I2C: embedded_hal::i2c::I2c,
{
    fn restore_imu_fast(&mut self) -> Result<(), DeviceError> {
        self.power.enable_peripherals()?;
        // Re-init the MPU6050 after deep sleep wake
        if let Some(sensor) = self.sensor_mut() {
            let _ = sensor.init();
        }
        self.motion.reset();
        self.motion_detect_count = self.motion_detect_count.wrapping_add(1);
        Ok(())
    }

    fn start_link_advertising(&mut self) -> Result<(), DeviceError> {
        self.show_led_state(NodeState::LinkStandby, self.last_activity_ms);
        log::info!("HIL node.advertising_started");
        NodeLink::start_advertising(&mut self.link)
            .map_err(|_| DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed))
    }

    fn send_node_hello(
        &mut self,
        node_id: u32,
        state: smartimu_core::NodeState,
        _profile_revision: u32,
    ) -> Result<(), DeviceError> {
        let msg = LinkMessage::NodeHello(NodeHello::new(
            node_id,
            PROTOCOL_VERSION,
            0,
            1,
            0,
            Capabilities::MOTION_WAKE | Capabilities::BLE_PERIPHERAL,
            state,
        ));
        let mut buf = [0u8; smartimu_protocol::MAX_PAYLOAD_SIZE];
        let len = encode_message_with_header(&msg, &mut buf)
            .map_err(|_| DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed))?;

        if self.link.is_connected() {
            NodeLink::send(&mut self.link, &buf[..len])
                .map_err(|_| DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed))?;
        } else {
            self.pending_hello = Some((buf, len));
        }
        Ok(())
    }

    fn start_telemetry_loop(&mut self) -> Result<(), DeviceError> {
        self.show_led_state(NodeState::Reporting, self.last_activity_ms);
        log::info!("HIL node.telemetry_started");
        self.telemetry_running = true;
        if let Some((buf, len)) = self.pending_hello.take() {
            if self.link.is_connected() {
                NodeLink::send(&mut self.link, &buf[..len])
                    .map_err(|_| DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed))?;
            } else {
                self.pending_hello = Some((buf, len));
            }
        }
        Ok(())
    }

    fn stop_telemetry_loop(&mut self) -> Result<(), DeviceError> {
        self.telemetry_running = false;
        self.show_led_state(NodeState::LinkStandby, self.last_activity_ms);
        Ok(())
    }

    fn persist_node_profile(&mut self, profile: &NodeProfileSnapshot) -> Result<(), DeviceError> {
        self.show_led_state(NodeState::ApplyingConfig, self.last_activity_ms);
        self.store
            .save(profile)
            .map_err(|_| DeviceError::new(smartimu_core::DeviceErrorCode::StorageInitFailed))?;
        log::info!("HIL node.persist_profile revision={}", profile.revision);
        Ok(())
    }

    fn apply_node_profile(&mut self, profile: &NodeProfileSnapshot) -> Result<(), DeviceError> {
        self.led_enabled = profile.led.enabled;
        if !self.led_enabled {
            let _ = self
                .led
                .show_node_state(NodeState::DeepSleep, self.last_activity_ms);
        }

        let runtime_cfg = MotionRuntimeConfig::new(
            profile.motion.motion_threshold_g,
            profile.motion.motion_duration_samples,
            profile.motion.sample_rate_hz,
            profile.motion.filter_enabled,
            profile.motion.filter_cutoff_hz,
        );
        self.motion.apply_config(runtime_cfg);
        self.telemetry_interval_ms = profile.telemetry.report_interval_ms.max(10);
        self.include_orientation = profile.telemetry.include_orientation;
        self.include_gyro = profile.telemetry.include_gyro;
        self.idle_timeout_ms = profile.power.deep_sleep_timeout_s.saturating_mul(1000);
        log::info!("HIL node.apply_profile revision={}", profile.revision);
        Ok(())
    }

    fn enter_deep_sleep(&mut self) -> Result<(), DeviceError> {
        self.deep_sleep_count = self.deep_sleep_count.wrapping_add(1);
        self.show_led_state(NodeState::DeepSleep, self.last_activity_ms);
        log::info!("HIL node.deep_sleep_enter");
        // Configure the wake source (IMU interrupt on GPIO 3).
        // The actual do_deep_sleep() call is made by the app layer after
        // action execution, so that the wake source can be properly configured.
        self.power.configure_deep_sleep(DeepSleepWakeSource::Ext1(
            smartimu_bsp_node_esp32::power::WAKE_RTC,
        ));
        self.pending_deep_sleep = true;
        Ok(())
    }

    fn raise_fault(&mut self) -> Result<(), DeviceError> {
        self.last_error = DeviceErrorCode::IllegalState;
        self.show_led_state(NodeState::Fault, self.last_activity_ms);
        Ok(())
    }
}

async fn node_loop<I2C>(
    mut app: NodeApp,
    mut runtime: NodeRuntime<I2C>,
    woke_from_motion_sleep: bool,
) -> !
where
    I2C: embedded_hal::i2c::I2c,
{
    // Take sensor from runtime; if we enter deep sleep the chip resets, so this
    // handle only exists for the current boot session.
    let mut sensor = runtime.sensor.take().expect("motion sensor not set");

    let _ = runtime.apply_node_profile(app.config_manager().profile());

    // Route: woke from deep sleep → motion_wake path, otherwise cold boot → boot_restored
    if woke_from_motion_sleep {
        log_wake_threshold("deep_sleep_wake_threshold", app.config_manager().profile());
        match sensor.get_interrupt_status() {
            Ok(status) => log::info!(
                "HIL node.deep_sleep_wake_int_status motion={} data_ready={} fifo_overflow={} i2c_master={}",
                status.motion,
                status.data_ready,
                status.fifo_overflow,
                status.i2c_master
            ),
            Err(_) => log::error!("HIL node.deep_sleep_wake_int_status_read_failed"),
        }
        match sensor.read_sample(0) {
            Ok(sample) => log_imu_sample("deep_sleep_wake", &sample, app.state(), false, None),
            Err(_) => log::error!("HIL imu.deep_sleep_wake_read_failed"),
        }
        let _ = sensor.init();
        log::info!("HIL node.motion_wake");
        let _ = handle_node_event(
            &mut app,
            &mut runtime,
            NodeEvent::MotionWakeDetected,
            0,
        );
        log::info!("HIL node.boot_restored");
        let _ = handle_node_event(&mut app, &mut runtime, NodeEvent::BootRestored, 0);
    } else {
        let _ = sensor.init();
        if !prepare_sensor_for_deep_sleep(
            &mut sensor,
            app.config_manager().profile(),
            "deep_sleep_cold_boot_threshold",
        ) {
            loop {
                Timer::after(Duration::from_millis(1000)).await;
            }
        }
        log::info!("HIL node.deep_sleep_cold_boot");
        runtime
            .power
            .configure_deep_sleep(DeepSleepWakeSource::Ext1(
                smartimu_bsp_node_esp32::power::WAKE_RTC,
            ));
        do_deep_sleep(
            runtime
                .power
                .take_pending_wake_source()
                .unwrap_or(DeepSleepWakeSource::None),
        );
    }

    let mut timestamp_ms: u32 = 0;
    let mut last_motion_result = MotionResult::None;

    loop {
        runtime.tick_led(timestamp_ms);

        // Check for pending deep sleep: once requested, enter real deep sleep.
        // After wake the chip reboots and the firmware resumes from `main`.
        if runtime.pending_deep_sleep {
            runtime.pending_deep_sleep = false;
            // Put MPU6050 in low-power cycle mode before ESP32 deep sleeps.
            // The sensor will keep monitoring for motion and drive INT HIGH to wake us.
            if !prepare_sensor_for_deep_sleep(
                &mut sensor,
                app.config_manager().profile(),
                "deep_sleep_enter_threshold",
            ) {
                runtime.last_error = DeviceErrorCode::InterruptConfigFailed;
                continue;
            }
            let wake_src = runtime.power.take_pending_wake_source();
            if let Some(wake_src) = wake_src {
                do_deep_sleep(wake_src);
            }
        }

        if app.should_advertise() {
            let has_interrupt = sensor.is_motion_detected().unwrap_or(false);

            if let Ok(sample) = sensor.read_sample(timestamp_ms) {
                let motion_result = runtime.motion.analyze_sample(&sample);
                log_motion_transition(
                    &mut last_motion_result,
                    "standby",
                    &sample,
                    app.state(),
                    has_interrupt,
                    motion_result,
                );

                // Keep the node awake while verified motion continues after wake.
                if matches!(motion_result, MotionResult::Detected) {
                    runtime.note_activity(timestamp_ms);
                }
            }
        }

        if app.should_advertise()
            && runtime.idle_timeout_ms > 0
            && timestamp_ms.wrapping_sub(runtime.last_activity_ms) >= runtime.idle_timeout_ms
        {
            runtime.note_activity(timestamp_ms);
            let _ = handle_node_event(
                &mut app,
                &mut runtime,
                NodeEvent::IdleTimeout,
                timestamp_ms,
            );
        }

        if let Some(event) = runtime.link.poll_event() {
            match event {
                smartimu_link::LinkEvent::SessionOpened => {
                    runtime.note_activity(timestamp_ms);
                    log::info!("HIL node.session_opened");
                    let _ = handle_node_event(
                        &mut app,
                        &mut runtime,
                        NodeEvent::LinkSessionOpened,
                        timestamp_ms,
                    );
                }
                smartimu_link::LinkEvent::SessionClosed => {
                    runtime.note_activity(timestamp_ms);
                    log::info!("HIL node.session_closed");
                    let _ = handle_node_event(
                        &mut app,
                        &mut runtime,
                        NodeEvent::LinkSessionClosed,
                        timestamp_ms,
                    );
                }
                smartimu_link::LinkEvent::DataReceived => {
                    runtime.note_activity(timestamp_ms);
                    if let Some(frame) = runtime.link.poll_frame() {
                        if let Ok(message) = decode_message_with_header(frame.as_slice()) {
                            match message {
                                LinkMessage::SetNodeConfig(patch) => {
                                    let before_state = app.state();
                                    match app.apply_config_patch(&patch, &mut runtime) {
                                        Ok(()) => {
                                            let after_state = app.state();
                                            if before_state != after_state {
                                                log::info!(
                                                    "HIL node.sm event=ConfigPatch state={} -> {}",
                                                    before_state,
                                                    after_state
                                                );
                                            }
                                            log::info!(
                                                "HIL node.config_patch_applied sequence={}",
                                                patch.sequence
                                            );
                                            let _ = runtime.send_ack(
                                                LinkMessage::SetNodeConfig(patch.clone())
                                                    .msg_type(),
                                                patch.sequence,
                                            );
                                        }
                                        Err(error) => {
                                            let _ = runtime.send_error(
                                                error.code(),
                                                "Failed to apply node config patch",
                                            );
                                        }
                                    }
                                }
                                LinkMessage::HostRequest(HostRequest::GetStatus) => {
                                    let _ = runtime.send_status(
                                        app.state(),
                                        timestamp_ms,
                                        app.config_manager().revision(),
                                    );
                                    let _ = runtime.send_battery();
                                }
                                LinkMessage::HostRequest(HostRequest::EnterDeepSleep) => {
                                    let _ = handle_node_event(
                                        &mut app,
                                        &mut runtime,
                                        NodeEvent::BatteryCritical,
                                        timestamp_ms,
                                    );
                                    let _ = runtime.send_ack(
                                        LinkMessage::HostRequest(HostRequest::EnterDeepSleep)
                                            .msg_type(),
                                        0,
                                    );
                                }
                                LinkMessage::HostRequest(HostRequest::SendTelemetryNow) => {
                                    if let Ok(sample) = sensor.read_sample(timestamp_ms) {
                                        let motion_result = runtime.motion.analyze_sample(&sample);
                                        log_motion_transition(
                                            &mut last_motion_result,
                                            "report_now",
                                            &sample,
                                            app.state(),
                                            false,
                                            motion_result,
                                        );
                                        let _ = runtime.send_sample_telemetry(&sample);
                                    }
                                    let _ = runtime.send_ack(
                                        LinkMessage::HostRequest(HostRequest::SendTelemetryNow)
                                            .msg_type(),
                                        0,
                                    );
                                }
                                LinkMessage::HostRequest(HostRequest::Reboot) => {
                                    let _ = runtime.send_error(
                                        DeviceErrorCode::NotSupported,
                                        "Reboot not implemented",
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if runtime.telemetry_running
            && runtime.link.is_connected()
            && timestamp_ms.wrapping_sub(runtime.last_telemetry_ms) >= runtime.telemetry_interval_ms
        {
            if let Ok(sample) = sensor.read_sample(timestamp_ms) {
                let motion_result = runtime.motion.analyze_sample(&sample);
                log_motion_transition(
                    &mut last_motion_result,
                    "report",
                    &sample,
                    app.state(),
                    false,
                    motion_result,
                );
                let _ = runtime.send_sample_telemetry(&sample);
            }
            let _ = handle_node_event(
                &mut app,
                &mut runtime,
                NodeEvent::TelemetryTick,
                timestamp_ms,
            );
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
    let wake_source = wakeup_cause();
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
    let stack = trouble_host::new(ble_controller, &mut resources)
        .set_random_address(Address::random(NODE_ADDR_BYTES));
    let Host {
        peripheral,
        mut runner,
        ..
    } = stack.build();

    let link_resources = LINK_RESOURCES.init(TroubleNodeLinkResources::new());
    let (link_runner, link_handle) =
        TroubleNodeLinkRunner::new(peripheral, "SMARTIMU_NODE", link_resources);

    let i2c_cfg = I2cConfig::default().with_frequency(Rate::from_hz(400_000));
    let i2c = I2c::new(peripherals.I2C0, i2c_cfg)
        .unwrap()
        .with_sda(peripherals.GPIO6)
        .with_scl(peripherals.GPIO7);
    let motion_sensor = Mpu6050::new(i2c);

    let default_profile =
        decode_node_profile(DEFAULT_NODE_PROFILE_BYTES).expect("generated node profile");
    let mut store = DualSlotStore::new(
        Esp32Flash::new(),
        CONFIG_PARTITION_ADDRESS,
        CONFIG_PARTITION_SIZE,
    );
    let restored = restore_node_profile(&mut store, &default_profile);
    log::info!(
        "HIL node.profile_restored source={}",
        restore_source_label(restored.source)
    );
    let app = NodeApp::with_profile(DEFAULT_NODE_ID, restored.profile);
    let led = Esp32Led::new(peripherals.GPIO23, peripherals.GPIO22, peripherals.GPIO21);
    let runtime = NodeRuntime::new(link_handle, store, led);
    let woke_from_motion_sleep = matches!(wake_source, SleepSource::Ext1);

    let _ = join3(
        runner.run(),
        link_runner.run(),
        node_loop(app, runtime.with_sensor(motion_sensor), woke_from_motion_sleep),
    )
    .await;

    loop {
        Timer::after(Duration::from_secs(1)).await;
    }
}
