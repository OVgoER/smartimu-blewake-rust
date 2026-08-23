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
    let mut status = Output::new(peripherals.GPIO22, Level::Low, OutputConfig::default());
    let mut red = Output::new(peripherals.GPIO21, Level::Low, OutputConfig::default());
    let delay = Delay::new();
    let mut cycle = 0u32;

    println!("smartimu led selftest boot");
    println!("common-cathode mode: gpio22/gpio21 high=on low=off");
    println!("phase order: gpio21-only, gpio22-only, both-on, both-off");

    loop {
        println!("led-selftest cycle={} gpio21-only 1s", cycle);
        status.set_low();
        red.set_high();
        delay.delay_millis(1000);

        println!("led-selftest cycle={} gpio22-only 1s", cycle);
        status.set_high();
        red.set_low();
        delay.delay_millis(1000);

        println!("led-selftest cycle={} gpio21+gpio22 both-on 1s", cycle);
        status.set_high();
        red.set_high();
        delay.delay_millis(1000);

        println!("led-selftest cycle={} gpio21+gpio22 both-off 1s", cycle);
        status.set_low();
        red.set_low();
        delay.delay_millis(1000);

        cycle = cycle.wrapping_add(1);
    }
}
