//! Servo controller

use crate::profile::ServoRuntimeConfig;
use smartimu_core::DeviceError;

/// Servo error
#[derive(Debug)]
pub enum Error {
    /// Out of range
    OutOfRange,
    /// Hardware error
    HardwareError,
}

impl From<Error> for DeviceError {
    fn from(e: Error) -> Self {
        use smartimu_core::DeviceErrorCode;
        let code = match e {
            Error::OutOfRange => DeviceErrorCode::ValidationFailed,
            Error::HardwareError => DeviceErrorCode::PowerManagementFailed,
        };
        DeviceError::new(code)
    }
}

/// Servo command
#[derive(Debug, Clone, Copy)]
pub struct ServoCommand {
    /// Target angle in degrees
    pub target_angle: i16,
    /// Time to reach target in ms
    pub duration_ms: u16,
}

impl ServoCommand {
    /// Create new command
    pub fn new(angle: i16) -> Self {
        Self {
            target_angle: angle,
            duration_ms: 0, // Immediate
        }
    }

    /// Create command with duration
    pub fn with_duration(mut self, duration_ms: u16) -> Self {
        self.duration_ms = duration_ms;
        self
    }
}

/// Servo controller
pub struct ServoController {
    config: Option<ServoRuntimeConfig>,
    last_target: Option<i16>,
    current_angle: i16,
    enabled: bool,
}

impl ServoController {
    /// Create new controller
    pub fn new() -> Self {
        Self {
            config: None,
            last_target: None,
            current_angle: 0,
            enabled: false,
        }
    }

    /// Apply configuration
    pub fn apply_config(&mut self, config: ServoRuntimeConfig) {
        let center = config.center_angle;
        self.config = Some(config);
        self.current_angle = center;
    }

    /// Set target angle
    pub fn set_target(&mut self, angle: i16) -> Result<ServoCommand, Error> {
        let config = self.config.as_ref().ok_or(Error::HardwareError)?;

        // Clamp to range
        let clamped = angle.clamp(config.min_angle, config.max_angle);

        self.last_target = Some(clamped);

        Ok(ServoCommand::new(clamped))
    }

    /// Get current angle
    pub fn current_angle(&self) -> i16 {
        self.current_angle
    }

    /// Enable servo output
    pub fn enable(&mut self) {
        self.enabled = true;
    }

    /// Disable servo output
    pub fn disable(&mut self) {
        self.enabled = false;
    }

    /// Check if enabled
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Center servo
    pub fn center(&mut self) -> Result<ServoCommand, Error> {
        let config = self.config.as_ref().ok_or(Error::HardwareError)?;
        self.set_target(config.center_angle)
    }

    /// Hold last target (for loss of signal)
    pub fn hold_last(&self) -> Option<i16> {
        self.last_target
    }
}

impl Default for ServoController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::ServoController;
    use crate::ServoRuntimeConfig;

    #[test]
    fn target_is_clamped_to_configured_range() {
        let mut controller = ServoController::new();
        controller.apply_config(ServoRuntimeConfig::new(-30, 45, 5, true, 100, true, 0));

        let cmd = controller.set_target(80).unwrap();
        assert_eq!(cmd.target_angle, 45);

        let cmd = controller.set_target(-80).unwrap();
        assert_eq!(cmd.target_angle, -30);
    }

    #[test]
    fn center_and_hold_last_behave_consistently() {
        let mut controller = ServoController::new();
        controller.apply_config(ServoRuntimeConfig::new(-90, 90, 10, false, 0, true, 0));

        let _ = controller.set_target(20).unwrap();
        assert_eq!(controller.hold_last(), Some(20));

        let centered = controller.center().unwrap();
        assert_eq!(centered.target_angle, 10);
        assert_eq!(controller.hold_last(), Some(10));
    }
}
