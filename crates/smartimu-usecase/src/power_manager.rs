use smartimu_domain::SystemError;
use smartimu_ports::PowerControl;

/// Power manager migrated from `services/power_manager.c`.
pub struct PowerManager<P: PowerControl> {
    power: P,
    initialized: bool,
}

impl<P: PowerControl> PowerManager<P> {
    pub fn new(power: P) -> Self {
        Self {
            power,
            initialized: true,
        }
    }

    pub fn enter_deep_sleep(&mut self) -> Result<(), SystemError> {
        if !self.initialized {
            return Err(SystemError::PowerManagementFailed);
        }
        self.power.enter_deep_sleep()
    }

    pub fn into_inner(self) -> P {
        self.power
    }
}
