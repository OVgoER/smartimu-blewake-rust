use crate::smartimu::types::{ImuDataPacket, SystemError, SystemState, SystemStatus};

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
    fn start_advertising(&mut self, interval_ms: u32) -> Result<(), SystemError>;
    fn stop_advertising(&mut self) -> Result<(), SystemError>;
    fn is_connected(&mut self) -> Result<bool, SystemError>;

    fn send_imu_data(&mut self, _packet: &ImuDataPacket) -> Result<(), SystemError> {
        Ok(())
    }

    fn send_status(&mut self, _status: &SystemStatus) -> Result<(), SystemError> {
        Ok(())
    }
}

/// A do-nothing implementation used to get the migrated logic compiling early.
pub struct StubLedIo;
impl LedIo for StubLedIo {
    fn set_status_green(&mut self, _on: bool) {}
    fn set_ble_yellow(&mut self, _on: bool) {}
    fn set_error_red(&mut self, _on: bool) {}
}

pub struct StubMotionSensor;
impl MotionSensor for StubMotionSensor {
    fn set_threshold_for_state(&mut self, _state: SystemState) -> Result<(), SystemError> {
        Ok(())
    }
    fn is_motion_detected(&mut self) -> Result<bool, SystemError> {
        Ok(false)
    }
    fn clear_motion_interrupt(&mut self) -> Result<(), SystemError> {
        Ok(())
    }
    fn read_accel(&mut self) -> Result<[i16; 3], SystemError> {
        Ok([0, 0, 0])
    }
}

pub struct StubPowerControl;
impl PowerControl for StubPowerControl {
    fn enter_deep_sleep(&mut self) -> Result<(), SystemError> {
        loop {
            core::hint::spin_loop();
        }
    }
}

pub struct StubBleControl {
    connected: bool,
    advertising: bool,
}

impl StubBleControl {
    pub const fn new() -> Self {
        Self {
            connected: false,
            advertising: false,
        }
    }
}

impl BleControl for StubBleControl {
    fn start_advertising(&mut self, _interval_ms: u32) -> Result<(), SystemError> {
        self.advertising = true;
        Ok(())
    }

    fn stop_advertising(&mut self) -> Result<(), SystemError> {
        self.advertising = false;
        Ok(())
    }

    fn is_connected(&mut self) -> Result<bool, SystemError> {
        Ok(self.connected)
    }
}
