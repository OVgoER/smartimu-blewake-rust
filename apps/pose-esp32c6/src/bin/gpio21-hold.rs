#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{
    delay::Delay,
    gpio::{Level, Output, OutputConfig},
};
use esp_println::println;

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
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let mut gpio21 = Output::new(peripherals.GPIO21, Level::Low, OutputConfig::default());
    let mut gpio22 = Output::new(peripherals.GPIO22, Level::Low, OutputConfig::default());
    let delay = Delay::new();
    let mut cycle = 0u32;

    println!("smartimu gpio21 hold test boot");
    println!("common-cathode mode: gpio21 high=on low=off; gpio22 held off");

    loop {
        println!("gpio21-hold cycle={} gpio21=high 10s gpio22=low", cycle);
        gpio22.set_low();
        gpio21.set_high();
        delay.delay_millis(10_000);

        println!("gpio21-hold cycle={} gpio21=low 2s gpio22=low", cycle);
        gpio21.set_low();
        gpio22.set_low();
        delay.delay_millis(2_000);

        cycle = cycle.wrapping_add(1);
    }
}
