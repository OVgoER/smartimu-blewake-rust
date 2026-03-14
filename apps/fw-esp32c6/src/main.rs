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

use static_cell::StaticCell;

use smartimu_infra_ble::{BleSharedResources, TroubleBleRunner};
use smartimu_infra_esp32c6::imu::Mpu6050;
use smartimu_infra_esp32c6::led::Esp32c6LedIo;
use smartimu_infra_esp32c6::power::Esp32c6PowerControl;
use smartimu_infra_esp32c6::storage::{Esp32c6Flash, NvsConfigStore};
use smartimu_platform::MessageBus;
use smartimu_usecase::SmartImuApp;

extern crate alloc;

static BLE_RESOURCES: StaticCell<BleSharedResources> = StaticCell::new();
static MESSAGE_BUS: StaticCell<MessageBus> = StaticCell::new();

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 1;

esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    for _ in 0..1_000_000 {
        core::hint::spin_loop();
    }

    esp_println::println!("[EARLY] main() started");
    esp_println::println!("[EARLY] About to init HAL");

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    esp_println::println!("[EARLY] esp_hal::init completed");

    esp_println::logger::init_logger(log::LevelFilter::Info);

    esp_println::println!("========================================");
    esp_println::println!("SmartIMU BLE Wake starting...");
    esp_println::println!("========================================");

    log::info!("Logger initialized");
    log::info!("HAL initialized, CPU clock: {:?}", CpuClock::max());

    let timg0 = peripherals.TIMG0;
    let sw_interrupt = peripherals.SW_INTERRUPT;
    let bt = peripherals.BT;
    let i2c0 = peripherals.I2C0;
    let gpio2 = peripherals.GPIO2;
    let lpwr = peripherals.LPWR;
    let flash_peripheral = peripherals.FLASH;
    let gpio6 = peripherals.GPIO6;
    let gpio7 = peripherals.GPIO7;
    let gpio_green = peripherals.GPIO23;
    let gpio_yellow = peripherals.GPIO22;
    let gpio_red = peripherals.GPIO21;

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 65536);
    log::info!("Heap allocator initialized");

    let timg0 = TimerGroup::new(timg0);
    let sw_interrupt = esp_hal::interrupt::software::SoftwareInterruptControl::new(sw_interrupt);
    esp_rtos::start(timg0.timer0, sw_interrupt.software_interrupt0);
    log::info!("RTOS started");

    log::info!("Initializing BLE controller...");
    let radio_init = esp_radio::init().expect("Failed to initialize Wi-Fi/BLE controller");
    log::info!("Radio initialized");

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

    let ble_res = BLE_RESOURCES.init(BleSharedResources::new());
    let (ble_runner, ble_control) = TroubleBleRunner::new(peripheral, "ESP32C6_IMU", ble_res);
    log::info!("BLE peripheral '{}' created", "ESP32C6_IMU");

    let _ = spawner;

    let rtc = Rtc::new(lpwr);

    let green = Output::new(gpio_green, Level::Low, OutputConfig::default());
    let yellow = Output::new(gpio_yellow, Level::Low, OutputConfig::default());
    let red = Output::new(gpio_red, Level::Low, OutputConfig::default());
    let led_io = Esp32c6LedIo::new(green, yellow, red);

    let i2c_cfg = I2cConfig::default().with_frequency(Rate::from_hz(400_000));
    let i2c = I2c::new(i2c0, i2c_cfg)
        .unwrap()
        .with_sda(gpio6)
        .with_scl(gpio7);

    log::info!("Initializing MPU6050 on I2C0 (SDA=GPIO6, SCL=GPIO7, 400kHz)...");
    let mut motion_sensor = Mpu6050::new(i2c);
    motion_sensor.init().expect(
        "CRITICAL: MPU6050 initialization failed! Check I2C wiring (SDA=GPIO6, SCL=GPIO7).",
    );
    log::info!("MPU6050 initialized successfully");

    let bus = MESSAGE_BUS.init(MessageBus::new());

    let flash = Esp32c6Flash::new(flash_peripheral);
    let config_store = NvsConfigStore::new(flash, 0x3F_0000, 4096);
    let mut app = SmartImuApp::new(
        config_store,
        led_io,
        motion_sensor,
        Esp32c6PowerControl::new(rtc, gpio2),
        ble_control,
        bus,
    );

    let init_now = Instant::now();
    log::info!("Initializing SmartIMU application...");
    app.init(init_now)
        .expect("CRITICAL: SmartImuApp initialization failed!");
    log::info!("SmartIMU application initialized, entering main loop");

    let _ = join3(runner.run(), ble_runner.run(), app.run()).await;

    loop {
        Timer::after(Duration::from_secs(1)).await;
    }
}
