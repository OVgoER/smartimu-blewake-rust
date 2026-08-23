#![no_std]
#![no_main]

extern crate alloc;

use esp_backtrace as _;
use esp_hal::{
    delay::Delay, interrupt::software::SoftwareInterruptControl, timer::timg::TimerGroup,
};
use esp_println::println;
use esp32c6_common::{
    CONTROLLER_MAC, ControllerBoardPlatform, DualGpioStatusLed, OptionalBoardHardware,
    RadioEspNowStack, RuntimeStore, SESSION_ID, StatusLedPolicy, StubControllerPorts, announce,
    espnow_config, peer_for,
};
use smartimu_controller_board::{ControllerBoardApp, MaintenanceVersion, PhoneCommand};
use smartimu_core::{BoardLifecycle, BoardRole, ProfileSnapshot, TimestampMs};
use smartimu_link_espnow::EspNowDatagramLink;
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

    let mut platform = ControllerBoardPlatform::with_store(
        RuntimeStore::flash(BoardRole::ControllerBoard),
        OptionalBoardHardware::stub(),
    );
    let profile = platform.store.load_profile();
    let peer = platform
        .store
        .load_peer()
        .unwrap_or_else(|| peer_for(BoardRole::ControllerBoard));
    if let Err(error) = platform.store.save_peer(peer) {
        println!("controller preload peer persist error {:?}", error);
    }
    let mut status_led = DualGpioStatusLed::common_cathode(peripherals.GPIO22, peripherals.GPIO21);
    let mut led_policy = StatusLedPolicy::from_profile(profile.profile);
    status_led.off();

    announce(BoardRole::ControllerBoard, CONTROLLER_MAC);

    let radio = esp_radio::init().expect("esp-radio init");
    println!("esp-radio initialized");
    let radio_stack = RadioEspNowStack::new(&radio, peripherals.WIFI).expect("esp-now radio stack");

    let link = EspNowDatagramLink::new(
        radio_stack.driver,
        espnow_config(BoardRole::ControllerBoard, CONTROLLER_MAC),
    )
    .expect("espnow placeholder link");
    let _wifi = radio_stack.wifi;
    let profile = ProfileSnapshot {
        schema_version: 1,
        profile_version: 1,
        profile: profile.profile,
    };
    let mut app = ControllerBoardApp::new(
        profile,
        link,
        StubControllerPorts { platform },
        SESSION_ID,
        esp32c6_common::CONTROLLER_DEVICE_ID,
        MaintenanceVersion {
            firmware_major: 0,
            firmware_minor: 1,
            firmware_patch: 0,
            protocol_version: smartimu_core::PROTOCOL_VERSION,
        },
    );
    app.bind_pose_board(peer).expect("bind pose");
    app.handle_event(BoardEvent::BootReady)
        .expect("controller boot ready");
    app.handle_event(BoardEvent::LinkStable)
        .expect("controller link stable");

    let delay = Delay::new();
    let mut elapsed_ms = 0u32;
    let mut log_elapsed_ms = 0u32;
    let tick_ms = profile.profile.scheduler.tick_ms;
    let alive_log_interval_ms = profile.profile.scheduler.alive_log_interval_ms;
    let heartbeat_interval_ms = profile.profile.link.heartbeat_interval_ms;
    let control_ack_timeout_ms = profile.profile.link.control_ack_timeout_ms;
    let control_retry_count = profile.profile.link.control_retry_count;
    let reconnect_interval_ms = profile.profile.link.reconnect_interval_ms;
    let mut heartbeat_elapsed_ms = heartbeat_interval_ms;
    let mut stream_requested = false;
    let mut stream_request_elapsed_ms = 0u32;
    let mut stream_start_elapsed_ms = 0u32;
    let mut stream_request_retries = 0u8;
    let mut last_telemetry_sequence = 0u32;
    loop {
        let now = TimestampMs(elapsed_ms as u64);
        if let Err(error) = app.poll_link(now) {
            println!("controller poll_link error {:?}", error);
        }
        if let Some(event) = app
            .ports_mut()
            .platform
            .hardware
            .poll_power_button(elapsed_ms)
        {
            if let Err(error) = app.handle_event(event) {
                println!("controller power button event error {:?}", error);
            }
        }
        if heartbeat_elapsed_ms >= heartbeat_interval_ms {
            if let Err(error) = app.publish_heartbeat() {
                println!("controller heartbeat error {:?}", error);
            }
            heartbeat_elapsed_ms = 0;
        }
        if !stream_requested
            && app.state() == BoardLifecycle::ConnectedIdle
            && stream_start_elapsed_ms >= reconnect_interval_ms
            && stream_request_retries < control_retry_count
        {
            match app.handle_phone_command(PhoneCommand::StartPoseStream { now }) {
                Ok(_) => {
                    stream_requested = true;
                    stream_request_elapsed_ms = 0;
                    stream_start_elapsed_ms = 0;
                    println!("controller requested pose stream");
                }
                Err(error) => println!("controller stream request error {:?}", error),
            }
        }
        if app.state() == BoardLifecycle::RequestingStream
            && stream_request_elapsed_ms >= control_ack_timeout_ms
        {
            if let Err(error) = app.handle_event(BoardEvent::ControlAckTimeout) {
                println!("controller stream ack timeout handling error {:?}", error);
            } else {
                stream_request_retries = stream_request_retries.saturating_add(1);
                stream_requested = false;
                stream_request_elapsed_ms = 0;
                println!(
                    "controller stream request ack timeout retry={}/{}",
                    stream_request_retries, control_retry_count
                );
            }
        }
        if stream_request_retries >= control_retry_count {
            stream_requested = false;
            stream_request_retries = 0;
            stream_start_elapsed_ms = 0;
        }
        if app.state() == BoardLifecycle::ReceivingStream {
            stream_requested = true;
            stream_request_retries = 0;
        }

        led_policy.update(app.status());
        led_policy.drive_dual(&mut status_led, elapsed_ms);

        if log_elapsed_ms >= alive_log_interval_ms {
            println!("controller firmware alive state={:?}", app.state());
            let remote = app.remote_pose();
            if remote.last_sequence.0 != last_telemetry_sequence {
                last_telemetry_sequence = remote.last_sequence.0;
                println!(
                    "controller telemetry rx sequence={} stream_state={:?}",
                    remote.last_sequence.0, remote.stream_state
                );
            }
            log_elapsed_ms = 0;
        }

        delay.delay_millis(tick_ms);
        elapsed_ms = elapsed_ms.wrapping_add(tick_ms);
        log_elapsed_ms = log_elapsed_ms.wrapping_add(tick_ms);
        heartbeat_elapsed_ms = heartbeat_elapsed_ms.wrapping_add(tick_ms);
        stream_request_elapsed_ms = stream_request_elapsed_ms.wrapping_add(tick_ms);
        stream_start_elapsed_ms = stream_start_elapsed_ms.wrapping_add(tick_ms);
    }
}
