use esp_hal::rtc_cntl::Rtc;
use esp_hal::rtc_cntl::sleep::{Ext1WakeupSource, WakeupLevel};

use smartimu_domain::SystemError;
use smartimu_ports::PowerControl;

/// ESP32-C6 power control.
pub struct Esp32c6PowerControl {
    rtc: Rtc<'static>,
    wake_pin: esp_hal::peripherals::GPIO2<'static>,
}

impl Esp32c6PowerControl {
    pub fn new(rtc: Rtc<'static>, wake_pin: esp_hal::peripherals::GPIO2<'static>) -> Self {
        Self { rtc, wake_pin }
    }
}

impl PowerControl for Esp32c6PowerControl {
    fn enter_deep_sleep(&mut self) -> Result<(), SystemError> {
        let wakeup_pins: &mut [(&mut dyn esp_hal::gpio::RtcPinWithResistors, WakeupLevel)] =
            &mut [(&mut self.wake_pin, WakeupLevel::Low)];
        let ext1 = Ext1WakeupSource::new(wakeup_pins);

        self.rtc.sleep_deep(&[&ext1]);
    }
}
