use crate::smartimu::types::{ImuDataPacket, SystemError, SystemState, SystemStatus};
use core::future::Future;

/// GPIO abstraction for LEDs.
pub trait LedIo {
    fn set_status_green(&mut self, on: bool);
    fn set_ble_yellow(&mut self, on: bool);
    fn set_error_red(&mut self, on: bool);
}

/// Motion sensor abstraction.
pub trait MotionSensor {
    /// Configure the sensor threshold based on the system state.
    fn set_threshold_for_state(&mut self, state: SystemState) -> Result<(), SystemError>;

    /// True if a motion interrupt/status is currently asserted.
    fn is_motion_detected(&mut self) -> Result<bool, SystemError>;

    /// Clear the interrupt/status flag.
    fn clear_motion_interrupt(&mut self) -> Result<(), SystemError>;

    /// Read raw acceleration data.
    fn read_accel(&mut self) -> Result<[i16; 3], SystemError>;
}

/// Power management abstraction.
pub trait PowerControl {
    /// Enter deep sleep.
    ///
    /// Note: on embedded this typically never returns, but we keep the signature
    /// compatible with older toolchains by returning `Result<(), _>`.
    fn enter_deep_sleep(&mut self) -> Result<(), SystemError>;
}

/// BLE abstraction (kept minimal; can be backed by `trouble-host`).
pub trait BleControl {
    fn start_advertising(
        &mut self,
        interval_ms: u32,
    ) -> impl Future<Output = Result<(), SystemError>> + '_;

    fn stop_advertising(&mut self) -> impl Future<Output = Result<(), SystemError>> + '_;

    fn is_connected(&mut self) -> impl Future<Output = Result<bool, SystemError>> + '_;

    fn send_imu_data<'a>(
        &'a mut self,
        packet: &'a ImuDataPacket,
    ) -> impl Future<Output = Result<(), SystemError>> + 'a;

    fn send_status<'a>(
        &'a mut self,
        status: &'a SystemStatus,
    ) -> impl Future<Output = Result<(), SystemError>> + 'a;
}

pub mod esp32c6_flash;
pub mod esp32c6_led;
pub mod esp32c6_imu;
pub mod esp32c6_power;
pub mod trouble_ble;
