use esp_hal::gpio::{Level, Output};

use crate::smartimu::driver::LedIo;

/// ESP32-C6 LED IO backed by `esp-hal` GPIO outputs.
///
/// The pins are expected to be active-high.
pub struct Esp32c6LedIo {
    green: Output<'static>,
    yellow: Output<'static>,
    red: Output<'static>,
}

impl Esp32c6LedIo {
    pub fn new(green: Output<'static>, yellow: Output<'static>, red: Output<'static>) -> Self {
        Self { green, yellow, red }
    }
}

impl LedIo for Esp32c6LedIo {
    fn set_status_green(&mut self, on: bool) {
        self.green.set_level(if on { Level::High } else { Level::Low });
    }

    fn set_ble_yellow(&mut self, on: bool) {
        self.yellow.set_level(if on { Level::High } else { Level::Low });
    }

    fn set_error_red(&mut self, on: bool) {
        self.red.set_level(if on { Level::High } else { Level::Low });
    }
}
