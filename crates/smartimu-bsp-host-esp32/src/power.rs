//! Host power implementation.

use smartimu_core::{DeviceError, DeviceErrorCode, WakeReason};

/// Minimal host-side power controller.
pub struct Esp32HostPower {
    wake_reason: WakeReason,
    external_power_present: bool,
}

impl Esp32HostPower {
    /// Create new host power controller.
    pub fn new() -> Self {
        Self {
            wake_reason: WakeReason::PowerOn,
            external_power_present: true,
        }
    }

    /// Set wake reason for tests / skeleton wiring.
    pub fn set_wake_reason(&mut self, wake_reason: WakeReason) {
        self.wake_reason = wake_reason;
    }

    /// Get wake reason.
    pub fn wake_reason(&self) -> WakeReason {
        self.wake_reason
    }

    /// Whether external power is present.
    pub fn external_power_present(&self) -> bool {
        self.external_power_present
    }

    /// Update external power state.
    pub fn set_external_power_present(&mut self, present: bool) {
        self.external_power_present = present;
    }

    /// Soft standby placeholder.
    pub fn enter_standby(&mut self) -> Result<(), DeviceError> {
        if !self.external_power_present {
            return Err(DeviceError::new(DeviceErrorCode::PowerManagementFailed));
        }
        Ok(())
    }
}

impl Default for Esp32HostPower {
    fn default() -> Self {
        Self::new()
    }
}
