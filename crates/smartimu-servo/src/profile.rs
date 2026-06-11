//! Servo runtime configuration

/// Runtime servo configuration.
#[derive(Debug, Clone)]
pub struct ServoRuntimeConfig {
    /// Minimum angle in degrees
    pub min_angle: i16,
    /// Maximum angle in degrees
    pub max_angle: i16,
    /// Center angle in degrees
    pub center_angle: i16,
    /// Smooth motion enabled
    pub smooth_enabled: bool,
    /// Smooth time constant in ms
    pub smooth_tau_ms: u16,
    /// Hold on signal loss
    pub hold_on_loss: bool,
    /// Hold timeout in ms (0 = forever)
    pub hold_timeout_ms: u32,
}

impl ServoRuntimeConfig {
    /// Create from explicit runtime parameters.
    pub fn new(
        min_angle: i16,
        max_angle: i16,
        center_angle: i16,
        smooth_enabled: bool,
        smooth_tau_ms: u16,
        hold_on_loss: bool,
        hold_timeout_ms: u32,
    ) -> Self {
        Self {
            min_angle,
            max_angle,
            center_angle,
            smooth_enabled,
            smooth_tau_ms,
            hold_on_loss,
            hold_timeout_ms,
        }
    }

    /// Validate angle range
    pub fn is_valid_angle(&self, angle: i16) -> bool {
        angle >= self.min_angle && angle <= self.max_angle
    }

    /// Clamp angle to range
    pub fn clamp_angle(&self, angle: i16) -> i16 {
        angle.clamp(self.min_angle, self.max_angle)
    }
}

impl Default for ServoRuntimeConfig {
    fn default() -> Self {
        Self::new(-90, 90, 0, true, 100, true, 0)
    }
}
