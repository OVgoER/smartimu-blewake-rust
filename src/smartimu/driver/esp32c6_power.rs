use esp_hal::rtc_cntl::sleep::{Ext1WakeupSource, WakeupLevel};
use esp_hal::rtc_cntl::Rtc;

use crate::smartimu::driver::PowerControl;
use crate::smartimu::types::SystemError;

/// ESP32-C6 power control.
///
/// Uses the `LPWR` RTC controller to enter deep sleep and configures EXT1
/// wake on GPIO2 (active-low).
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
        // EXT1 wakeup: wake from deep sleep when GPIO2 is held LOW.
        // (MPU6050 INT configured active-low / level).

        let wakeup_pins: &mut [(&mut dyn esp_hal::gpio::RtcPinWithResistors, WakeupLevel)] =
            &mut [(&mut self.wake_pin, WakeupLevel::Low)];
        let ext1 = Ext1WakeupSource::new(wakeup_pins);

        // This never returns.
        self.rtc.sleep_deep(&[&ext1]);
    }
}