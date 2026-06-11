//! Power control implementation.

pub use crate::pin_map::power::WAKE_RTC;

use core::time::Duration;

use smartimu_core::{DeviceError, DeviceErrorCode, WakeReason};

/// Power control error.
#[derive(Debug)]
pub enum PowerError {
    /// RTC error.
    RtcError,
    /// GPIO error.
    GpioError,
    /// Sleep error.
    SleepError,
}

impl From<PowerError> for DeviceError {
    fn from(_e: PowerError) -> Self {
        DeviceError::new(DeviceErrorCode::PowerManagementFailed)
    }
}

/// ESP32 power controller.
pub struct Esp32Power {
    peripherals_enabled: bool,
    wake_reason: WakeReason,
    battery_voltage_mv: u16,
    pending_wake_source: Option<DeepSleepWakeSource>,
}

impl Esp32Power {
    /// Create new power controller.
    pub fn new() -> Self {
        Self {
            peripherals_enabled: true,
            wake_reason: WakeReason::PowerOn,
            battery_voltage_mv: 4200,
            pending_wake_source: None,
        }
    }

    /// Enable power to peripherals.
    pub fn enable_peripherals(&mut self) -> Result<(), DeviceError> {
        self.peripherals_enabled = true;
        Ok(())
    }

    /// Disable power to peripherals.
    pub fn disable_peripherals(&mut self) -> Result<(), DeviceError> {
        self.peripherals_enabled = false;
        Ok(())
    }

    /// Configure deep sleep and return the wake source.
    pub fn configure_deep_sleep(
        &mut self,
        wake_source: DeepSleepWakeSource,
    ) -> DeepSleepWakeSource {
        self.peripherals_enabled = false;
        self.wake_reason = match wake_source {
            DeepSleepWakeSource::Ext1(_) => WakeReason::ExternalInterrupt,
            DeepSleepWakeSource::Timer(_) => WakeReason::RtcTimer,
            DeepSleepWakeSource::None => WakeReason::Unknown,
        };
        self.pending_wake_source = Some(wake_source);
        wake_source
    }

    /// Take the pending wake source.
    pub fn take_pending_wake_source(&mut self) -> Option<DeepSleepWakeSource> {
        self.pending_wake_source.take()
    }

    /// Get wake reason.
    pub fn get_wake_reason(&self) -> WakeReason {
        self.wake_reason
    }

    /// Get battery voltage.
    pub fn read_battery_voltage(&self) -> Result<u16, DeviceError> {
        Ok(self.battery_voltage_mv)
    }

    /// Get battery level percentage.
    pub fn get_battery_level(&self) -> Result<u8, DeviceError> {
        let voltage = self.read_battery_voltage()?;
        let level = if voltage >= 4200 {
            100
        } else if voltage >= 3700 {
            ((voltage - 3700) / 5) as u8
        } else {
            0
        };
        Ok(level.min(100))
    }

    /// Update mock battery voltage for tests.
    pub fn set_battery_voltage(&mut self, voltage_mv: u16) {
        self.battery_voltage_mv = voltage_mv;
    }

    /// Check whether peripheral rail is enabled.
    pub fn peripherals_enabled(&self) -> bool {
        self.peripherals_enabled
    }
}

impl Default for Esp32Power {
    fn default() -> Self {
        Self::new()
    }
}

/// Deep sleep wake source.
#[derive(Debug, Clone, Copy)]
pub enum DeepSleepWakeSource {
    /// External GPIO wake.
    Ext1(u8),
    /// Timer wake in microseconds.
    Timer(u64),
    /// No wake source.
    None,
}

#[cfg(feature = "chip-esp32c6")]
fn enter_gpio_wakeup_sleep() -> ! {
    use esp_hal::{
        gpio::RtcPinWithResistors,
        peripherals,
        rtc_cntl::{
            Rtc,
            sleep::{Ext1WakeupSource, WakeupLevel},
        },
    };

    let mut rtc = Rtc::new(unsafe { peripherals::LPWR::steal() });
    let mut int_pin = unsafe { peripherals::GPIO3::steal() };
    int_pin.rtcio_pullup(false);
    int_pin.rtcio_pulldown(true);
    let wakeup_pins: &mut [(&mut dyn RtcPinWithResistors, WakeupLevel)] =
        &mut [(&mut int_pin, WakeupLevel::High)];
    let ext1 = Ext1WakeupSource::new(wakeup_pins);

    rtc.sleep_deep(&[&ext1]);
}

#[cfg(feature = "chip-esp32c3")]
fn enter_gpio_wakeup_sleep() -> ! {
    use esp_hal::{
        gpio::RtcPinWithResistors,
        peripherals,
        rtc_cntl::{
            Rtc,
            sleep::{RtcioWakeupSource, WakeupLevel},
        },
    };

    let mut rtc = Rtc::new(unsafe { peripherals::LPWR::steal() });
    let mut int_pin = unsafe { peripherals::GPIO3::steal() };
    int_pin.rtcio_pullup(false);
    int_pin.rtcio_pulldown(true);
    let wakeup_pins: &mut [(&mut dyn RtcPinWithResistors, WakeupLevel)] =
        &mut [(&mut int_pin, WakeupLevel::High)];
    let rtcio = RtcioWakeupSource::new(wakeup_pins);

    rtc.sleep_deep(&[&rtcio]);
}

fn enter_timer_sleep(us: u64) -> ! {
    use esp_hal::{
        peripherals,
        rtc_cntl::{
            Rtc,
            sleep::TimerWakeupSource,
        },
    };

    let mut rtc = Rtc::new(unsafe { peripherals::LPWR::steal() });
    let timer = TimerWakeupSource::new(Duration::from_micros(us));
    rtc.sleep_deep(&[&timer]);
}

/// Enter real ESP deep sleep with the given wake source.
pub fn do_deep_sleep(wake_source: DeepSleepWakeSource) -> ! {
    match wake_source {
        DeepSleepWakeSource::Ext1(pin) if pin == WAKE_RTC => enter_gpio_wakeup_sleep(),
        DeepSleepWakeSource::Timer(us) => enter_timer_sleep(us),
        DeepSleepWakeSource::Ext1(_) | DeepSleepWakeSource::None => loop {
            // SAFETY: `wfi` is a standard RISC-V hint instruction with no side effects.
            unsafe { core::arch::asm!("wfi") };
        },
    }
}
