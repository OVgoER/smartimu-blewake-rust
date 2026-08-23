#![no_std]
#![no_main]

extern crate alloc;

use esp_backtrace as _;
use esp_hal::{
    delay::Delay,
    i2c::master::{Config as I2cConfig, I2c},
    interrupt::software::SoftwareInterruptControl,
    time::Rate,
    timer::timg::TimerGroup,
};
use esp_println::println;
use esp32c6_common::{
    DEFAULT_BATTERY_MV, DualGpioStatusLed, Mpu6050, OptionalBoardHardware, POSE_MAC,
    PoseBoardPlatform, RadioEspNowStack, RuntimeStore, SESSION_ID, StatusLedPolicy, announce,
    espnow_config, peer_for,
};
use smartimu_core::{BoardLifecycle, BoardRole, ErrorCode, PoseTelemetry, Sequence, TimestampMs};
use smartimu_link_espnow::EspNowDatagramLink;
use smartimu_pose_board::{PoseBoardApp, PoseBoardPorts};
use smartimu_state::BoardEvent;

#[unsafe(export_name = "esp_app_desc")]
#[unsafe(link_section = ".rodata_desc")]
#[used]
pub static ESP_APP_DESC: esp_bootloader_esp_idf::EspAppDesc =
    esp_bootloader_esp_idf::EspAppDesc::new_internal(
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_NAME"),
        esp_bootloader_esp_idf::BUILD_TIME,
        esp_bootloader_esp_idf::BUILD_DATE,
        esp_bootloader_esp_idf::ESP_IDF_COMPATIBLE_VERSION,
        0,
        u16::MAX,
        esp_bootloader_esp_idf::MMU_PAGE_SIZE,
        esp_bootloader_esp_idf::SECURE_VERSION,
    );

#[esp_hal::main]
fn main() -> ! {
    esp_alloc::heap_allocator!(size: 72 * 1024);

    let peripherals = esp_hal::init(esp_hal::Config::default());
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let software_interrupt = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    esp_rtos::start(timg0.timer0, software_interrupt.software_interrupt0);

    let store = RuntimeStore::flash(BoardRole::PoseBoard);
    let profile = store.load_profile();
    let mut platform = PoseBoardPlatform::with_store(store, OptionalBoardHardware::stub());
    let peer = platform
        .store
        .load_peer()
        .unwrap_or_else(|| peer_for(BoardRole::PoseBoard));
    if let Err(error) = platform.store.save_peer(peer) {
        println!("pose preload peer persist error {:?}", error);
    }
    let mut status_led = DualGpioStatusLed::common_cathode(peripherals.GPIO22, peripherals.GPIO21);
    let mut led_policy = StatusLedPolicy::from_profile(profile.profile);
    status_led.off();

    let i2c = I2c::new(
        peripherals.I2C0,
        I2cConfig::default().with_frequency(Rate::from_khz(400)),
    )
    .expect("i2c")
    .with_sda(peripherals.GPIO6)
    .with_scl(peripherals.GPIO7);

    announce(BoardRole::PoseBoard, POSE_MAC);

    let radio = esp_radio::init().expect("esp-radio init");
    println!("esp-radio initialized");
    let radio_stack = RadioEspNowStack::new(&radio, peripherals.WIFI).expect("esp-now radio stack");

    let link = EspNowDatagramLink::new(
        radio_stack.driver,
        espnow_config(BoardRole::PoseBoard, POSE_MAC),
    )
    .expect("espnow placeholder link");
    let _wifi = radio_stack.wifi;
    let mut app = PoseBoardApp::new(
        profile.profile,
        link,
        EspPosePorts {
            imu: Mpu6050::new(i2c),
            telemetry_enabled: false,
            platform,
        },
        SESSION_ID,
        esp32c6_common::POSE_DEVICE_ID,
    );
    app.bind_controller(peer).expect("bind controller");
    app.handle_event(BoardEvent::BootReady)
        .expect("pose boot ready");
    app.handle_event(BoardEvent::LinkStable)
        .expect("pose link stable");
    app.update_battery_mv(DEFAULT_BATTERY_MV);

    let delay = Delay::new();
    let mut elapsed_ms = 0u32;
    let mut log_elapsed_ms = 0u32;
    let mut heartbeat_elapsed_ms = profile.profile.link.heartbeat_interval_ms;
    let mut telemetry_elapsed_ms = 0u32;
    let mut telemetry_count = 0u32;
    let mut last_state = app.state();
    let tick_ms = profile.profile.scheduler.tick_ms;
    let alive_log_interval_ms = profile.profile.scheduler.alive_log_interval_ms;
    let heartbeat_interval_ms = profile.profile.link.heartbeat_interval_ms;
    let telemetry_interval_ms = 1000u32
        .saturating_div(profile.profile.imu_stream.default_rate_hz as u32)
        .max(tick_ms);
    loop {
        let now = TimestampMs(elapsed_ms as u64);
        if let Err(error) = app.poll_link(now) {
            println!("pose poll_link error {:?}", error);
        }
        if app.state() != last_state {
            last_state = app.state();
            println!("pose state changed {:?}", last_state);
        }
        if let Some(event) = app
            .ports_mut()
            .platform
            .hardware
            .poll_power_button(elapsed_ms)
        {
            if let Err(error) = app.handle_event(event) {
                println!("pose power button event error {:?}", error);
            }
        }
        if let Some(battery_mv) = app.ports_mut().platform.hardware.read_battery_mv() {
            app.update_battery_mv(battery_mv);
        }
        if heartbeat_elapsed_ms >= heartbeat_interval_ms {
            if let Err(error) = app.publish_heartbeat() {
                println!("pose heartbeat error {:?}", error);
            }
            heartbeat_elapsed_ms = 0;
        }
        if app.state() == BoardLifecycle::Streaming && telemetry_elapsed_ms >= telemetry_interval_ms
        {
            if let Err(error) = app.publish_next_telemetry(now) {
                println!("pose telemetry error {:?}", error);
            } else {
                telemetry_count = telemetry_count.wrapping_add(1);
                if telemetry_count % 20 == 0 {
                    println!("pose telemetry sent count={}", telemetry_count);
                }
            }
            telemetry_elapsed_ms = 0;
        }

        led_policy.update(app.status());
        led_policy.drive_dual(&mut status_led, elapsed_ms);

        if log_elapsed_ms >= alive_log_interval_ms {
            println!(
                "pose firmware alive state={:?} error={:?}",
                app.state(),
                app.status().last_error
            );
            log_elapsed_ms = 0;
        }

        delay.delay_millis(tick_ms);
        elapsed_ms = elapsed_ms.wrapping_add(tick_ms);
        log_elapsed_ms = log_elapsed_ms.wrapping_add(tick_ms);
        heartbeat_elapsed_ms = heartbeat_elapsed_ms.wrapping_add(tick_ms);
        telemetry_elapsed_ms = telemetry_elapsed_ms.wrapping_add(tick_ms);
    }
}

struct EspPosePorts<I2C> {
    imu: Mpu6050<I2C>,
    telemetry_enabled: bool,
    platform: PoseBoardPlatform,
}

impl<I2C> PoseBoardPorts for EspPosePorts<I2C>
where
    I2C: embedded_hal::i2c::I2c,
{
    fn start_imu(&mut self) -> Result<(), ErrorCode> {
        self.imu.init()
    }

    fn stop_imu(&mut self) -> Result<(), ErrorCode> {
        Ok(())
    }

    fn read_telemetry(
        &mut self,
        sequence: Sequence,
        timestamp_ms: TimestampMs,
    ) -> Result<PoseTelemetry, ErrorCode> {
        self.imu.read_telemetry(sequence, timestamp_ms)
    }

    fn start_telemetry(&mut self) -> Result<(), ErrorCode> {
        self.telemetry_enabled = true;
        println!("pose telemetry enabled");
        Ok(())
    }

    fn stop_telemetry(&mut self) -> Result<(), ErrorCode> {
        self.telemetry_enabled = false;
        println!("pose telemetry disabled");
        Ok(())
    }

    fn persist_profile(&mut self, dto: smartimu_core::BoardConfigDto) -> Result<(), ErrorCode> {
        let snapshot = dto.into_snapshot()?;
        self.platform.store.save_profile(snapshot)
    }

    fn persist_peer(&mut self, peer: smartimu_link::PeerInfo) -> Result<(), ErrorCode> {
        self.platform.store.save_peer(peer)
    }

    fn release_power_latch(&mut self) -> Result<(), ErrorCode> {
        self.platform
            .hardware
            .release_power_latch(BoardRole::PoseBoard)
    }

    fn show_fault(&mut self, error: ErrorCode) {
        println!("pose fault {:?}", error);
    }
}
