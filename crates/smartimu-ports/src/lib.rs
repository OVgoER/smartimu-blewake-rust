#![no_std]

use core::future::Future;

use smartimu_domain::{ImuDataPacket, SystemError, SystemState, SystemStatus};
use smartimu_params::SystemConfig;

/// GPIO abstraction for LEDs.
pub trait LedIo {
    fn set_status_green(&mut self, on: bool);
    fn set_ble_yellow(&mut self, on: bool);
    fn set_error_red(&mut self, on: bool);
}

/// Motion sensor abstraction.
pub trait MotionSensor {
    fn set_threshold_for_state(&mut self, state: SystemState) -> Result<(), SystemError>;
    fn is_motion_detected(&mut self) -> Result<bool, SystemError>;
    fn clear_motion_interrupt(&mut self) -> Result<(), SystemError>;
    fn read_accel(&mut self) -> Result<[i16; 3], SystemError>;
}

/// Power management abstraction.
pub trait PowerControl {
    fn enter_deep_sleep(&mut self) -> Result<(), SystemError>;
}

/// BLE abstraction.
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

/// Configuration persistence abstraction.
pub trait ConfigStore {
    fn load(&mut self) -> Result<Option<SystemConfig>, SystemError>;
    fn save(&mut self, config: &SystemConfig) -> Result<(), SystemError>;
    fn erase(&mut self) -> Result<(), SystemError>;
}

/// Flash read/write/erase abstraction for storage adapters.
pub trait FlashOps {
    fn flash_read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), ()>;
    fn flash_write(&mut self, offset: u32, data: &[u8]) -> Result<(), ()>;
    fn flash_erase(&mut self, from: u32, to: u32) -> Result<(), ()>;
}
