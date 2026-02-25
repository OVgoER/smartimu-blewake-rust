#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use bt_hci::controller::ExternalController;
use embassy_executor::Spawner;
use embassy_futures::join::join3;
use embassy_time::{Duration, Instant, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::gpio::{Level, Output, OutputConfig};
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::rtc_cntl::Rtc;
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_radio::ble::controller::BleConnector;
use trouble_host::prelude::*;

use smartimu_blewake::smartimu::drivers::esp32c6::{Esp32c6LedIo, Esp32c6PowerControl, Mpu6050};
use smartimu_blewake::smartimu::drivers::trouble_ble::TroubleBleRunner;
use smartimu_blewake::smartimu::managers::config_manager::InMemoryConfigStore;
use smartimu_blewake::smartimu::SmartImuApp;

extern crate alloc;

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 1;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    // generator version: 1.2.0

    // Wait a bit for USB serial to stabilize
    for _ in 0..1000000 {
        core::hint::spin_loop();
    }

    // Try to output as early as possible
    esp_println::println!("[EARLY] main() started");
    esp_println::println!("[EARLY] About to init HAL");

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    esp_println::println!("[EARLY] esp_hal::init completed");

    // Initialize logger for serial output AFTER esp_hal::init
    esp_println::logger::init_logger(log::LevelFilter::Info);

    esp_println::println!("========================================");
    esp_println::println!("SmartIMU BLE Wake starting...");
    esp_println::println!("========================================");

    log::info!("Logger initialized");
    log::info!("HAL initialized, CPU clock: {:?}", CpuClock::max());

    // Rest of initialization...
    let timg0 = peripherals.TIMG0;
    let sw_interrupt = peripherals.SW_INTERRUPT;
    let bt = peripherals.BT;
    let i2c0 = peripherals.I2C0;
    let gpio2 = peripherals.GPIO2;
    let lpwr = peripherals.LPWR;
    let gpio6 = peripherals.GPIO6;
    let gpio7 = peripherals.GPIO7;
    // Custom wiring
    // LED: green=GPIO23, yellow=GPIO22, red=GPIO21
    let gpio_green = peripherals.GPIO23;
    let gpio_yellow = peripherals.GPIO22;
    let gpio_red = peripherals.GPIO21;

    // ESP32-C6 has a tighter DRAM2 reclaimed region; keep heap conservative.
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 65536);
    log::info!("Heap allocator initialized");

    let timg0 = TimerGroup::new(timg0);
    let sw_interrupt = esp_hal::interrupt::software::SoftwareInterruptControl::new(sw_interrupt);
    esp_rtos::start(timg0.timer0, sw_interrupt.software_interrupt0);
    log::info!("RTOS started");

    log::info!("Initializing BLE controller...");
    let radio_init = esp_radio::init().expect("Failed to initialize Wi-Fi/BLE controller");
    log::info!("Radio initialized");
    // find more examples https://github.com/embassy-rs/trouble/tree/main/examples/esp32
    let transport = BleConnector::new(&radio_init, bt, Default::default()).unwrap();
    let ble_controller = ExternalController::<_, 1>::new(transport);
    let mut resources: HostResources<DefaultPacketPool, CONNECTIONS_MAX, L2CAP_CHANNELS_MAX> =
        HostResources::new();
    let stack = trouble_host::new(ble_controller, &mut resources);
    let Host {
        peripheral,
        mut runner,
        ..
    } = stack.build();
    log::info!("BLE stack built");

    let (ble_runner, ble_control) = TroubleBleRunner::new(peripheral, "ESP32C6_IMU");
    log::info!("BLE peripheral '{}' created", "ESP32C6_IMU");

    // NOTE: We currently keep everything in a single `main` future by joining
    // the host runner and the application loop.
    let _ = spawner;

    // NOTE: GPIO2 is reserved for deep-sleep wake (EXT1, low level) via `Esp32c6PowerControl`.
    let rtc = Rtc::new(lpwr);

    // GPIO outputs (active-high).
    let green = Output::new(gpio_green, Level::Low, OutputConfig::default());
    let yellow = Output::new(gpio_yellow, Level::Low, OutputConfig::default());
    let red = Output::new(gpio_red, Level::Low, OutputConfig::default());
    let led_io = Esp32c6LedIo::new(green, yellow, red);

    // I2C0 @ 400kHz on SDA=GPIO6, SCL=GPIO7.
    let i2c_cfg = I2cConfig::default().with_frequency(Rate::from_hz(400_000));
    let i2c = I2c::new(i2c0, i2c_cfg)
        .unwrap()
        .with_sda(gpio6)
        .with_scl(gpio7);

    log::info!("Initializing MPU6050 on I2C0 (SDA=GPIO6, SCL=GPIO7, 400kHz)...");
    let mut motion_sensor = Mpu6050::new(i2c);
    motion_sensor.init()
        .expect("CRITICAL: MPU6050 initialization failed! Check I2C wiring (SDA=GPIO6, SCL=GPIO7).");
    log::info!("MPU6050 initialized successfully");

    let config_store = InMemoryConfigStore::new();
    let mut app = SmartImuApp::new(
        config_store,
        led_io,
        motion_sensor,
        Esp32c6PowerControl::new(rtc, gpio2),
        ble_control,
    );

    let init_now = Instant::now();
    log::info!("Initializing SmartIMU application...");
    app.init(init_now)
        .expect("CRITICAL: SmartImuApp initialization failed!");
    log::info!("SmartIMU application initialized, entering main loop");

    let mut loop_count = 0u32;
    let mut last_state = app.state_machine.state();

    let app_loop = async {
        loop {
            let now = Instant::now();

            // In the C implementation, motion is interrupt-driven; here we poll INT_STATUS.
            // Motion errors are tolerated (may be transient I2C issues).
            let _ = app.handle_motion(now);

            // Core logic failures should panic.
            app.poll(now).await
                .expect("FATAL: App poll failed!");

            // Only apply state actions if state changed
            let current_state = app.state_machine.state();
            if current_state != last_state {
                log::info!("State changed: {:?} -> {:?}", last_state, current_state);
                app.apply_state_actions_async(now).await
                    .expect("FATAL: State action failed!");
                last_state = current_state;
            }

            loop_count = loop_count.wrapping_add(1);

            // Log periodically to show the system is alive
            if loop_count % 100 == 0 {
                log::debug!("Loop count: {}, state: {:?}", loop_count, current_state);
            }

            Timer::after(Duration::from_millis(50)).await;
        }

        #[allow(unreachable_code)]
        ()
    };

    // Run the BLE host runner, BLE peripheral accept loop, and the SmartIMU app concurrently.
    let _ = join3(runner.run(), ble_runner.run(), app_loop).await;

    loop {
        Timer::after(Duration::from_secs(1)).await;
    }

    // for inspiration have a look at the examples at https://github.com/esp-rs/esp-hal/tree/esp-hal-v1.0.0/examples
}
