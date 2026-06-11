//! Profile validation

use crate::profile::*;

/// Validation error
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationError {
    /// Invalid threshold value
    InvalidThreshold,
    /// Invalid timeout value
    InvalidTimeout,
    /// Invalid interval value
    InvalidInterval,
    /// Value out of range
    OutOfRange,
    /// Invalid profile version
    InvalidVersion,
    /// Configuration not supported
    NotSupported,
}

/// Validation result
pub type ValidationResult<T> = Result<T, ValidationError>;

/// Validator for NodeProfileSnapshot
pub struct NodeProfileValidator;

impl NodeProfileValidator {
    /// Validate node profile snapshot
    pub fn validate(profile: &NodeProfileSnapshot) -> ValidationResult<()> {
        // Check version
        if profile.version != crate::PROFILE_VERSION {
            return Err(ValidationError::InvalidVersion);
        }

        // Validate power profile
        Self::validate_power(&profile.power)?;

        // Validate motion profile
        Self::validate_motion(&profile.motion)?;

        // Validate link profile
        Self::validate_link(&profile.link)?;

        // Validate telemetry profile
        Self::validate_telemetry(&profile.telemetry)?;

        // Validate LED profile
        Self::validate_led(&profile.led)?;

        Ok(())
    }

    fn validate_power(power: &NodePowerProfile) -> ValidationResult<()> {
        // deep_sleep_timeout_s: 1 - 3600 seconds
        if !(1..=3600).contains(&power.deep_sleep_timeout_s) {
            return Err(ValidationError::InvalidTimeout);
        }

        // wake_confirm_window_ms: 100 - 5000 ms
        if !(100..=5000).contains(&power.wake_confirm_window_ms) {
            return Err(ValidationError::InvalidTimeout);
        }

        Ok(())
    }

    fn validate_motion(motion: &NodeMotionProfile) -> ValidationResult<()> {
        // motion_threshold_g: 0.1 - 10.0
        if !(0.1..=10.0).contains(&motion.motion_threshold_g) {
            return Err(ValidationError::InvalidThreshold);
        }

        // motion_duration_samples: 1.0 - 255.0
        if !(1.0..=255.0).contains(&motion.motion_duration_samples) {
            return Err(ValidationError::OutOfRange);
        }

        // sample_rate_hz: 1 - 1000
        if !(1..=1000).contains(&motion.sample_rate_hz) {
            return Err(ValidationError::OutOfRange);
        }

        // filter_cutoff_hz: 0.1 - 100.0 (if filter enabled)
        if motion.filter_enabled && !(0.1..=100.0).contains(&motion.filter_cutoff_hz) {
            return Err(ValidationError::OutOfRange);
        }

        Ok(())
    }

    fn validate_link(link: &NodeLinkProfile) -> ValidationResult<()> {
        // advertising_intervals_ms: 20 - 10240 ms
        for interval in &link.advertising_intervals_ms {
            if !(20..=10240).contains(interval) {
                return Err(ValidationError::InvalidInterval);
            }
        }

        // advertising_durations_ms: 1000 - 30000 ms
        for duration in &link.advertising_durations_ms {
            if !(1000..=30000).contains(duration) {
                return Err(ValidationError::InvalidInterval);
            }
        }

        // connection_timeout_ms: 1000 - 120000 ms
        if !(1000..=120000).contains(&link.connection_timeout_ms) {
            return Err(ValidationError::InvalidTimeout);
        }

        // reconnect_window_ms: 100 - 30000 ms
        if !(100..=30000).contains(&link.reconnect_window_ms) {
            return Err(ValidationError::InvalidTimeout);
        }

        // tx_power_dbm: -20 - 20
        if !(-20..=20).contains(&link.tx_power_dbm) {
            return Err(ValidationError::OutOfRange);
        }

        Ok(())
    }

    fn validate_telemetry(telemetry: &NodeTelemetryProfile) -> ValidationResult<()> {
        // report_interval_ms: 10 - 10000 ms
        if !(10..=10000).contains(&telemetry.report_interval_ms) {
            return Err(ValidationError::InvalidInterval);
        }

        // compression_level: 0 - 9
        if telemetry.compression_level > 9 {
            return Err(ValidationError::OutOfRange);
        }

        Ok(())
    }

    fn validate_led(led: &NodeLedProfile) -> ValidationResult<()> {
        // durations_ms: 0 - 10000 ms
        for duration in &led.durations_ms {
            if *duration > 10000 {
                return Err(ValidationError::InvalidInterval);
            }
        }

        Ok(())
    }
}

/// Validator for HostProfileSnapshot
pub struct HostProfileValidator;

impl HostProfileValidator {
    /// Validate host profile snapshot
    pub fn validate(profile: &HostProfileSnapshot) -> ValidationResult<()> {
        // Check version
        if profile.version != crate::PROFILE_VERSION {
            return Err(ValidationError::InvalidVersion);
        }

        // Validate power profile
        Self::validate_power(&profile.power)?;

        // Validate motion profile
        Self::validate_motion(&profile.motion)?;

        // Validate link profile
        Self::validate_link(&profile.link)?;

        // Validate pose profile
        Self::validate_pose(&profile.pose)?;

        // Validate servo profile
        Self::validate_servo(&profile.servo)?;

        // Validate control profile
        Self::validate_control(&profile.control)?;

        Ok(())
    }

    fn validate_power(power: &HostPowerProfile) -> ValidationResult<()> {
        // power_on_delay_ms: 0 - 10000 ms
        if power.power_on_delay_ms > 10000 {
            return Err(ValidationError::InvalidTimeout);
        }

        // standby_timeout_s: 0 - 86400 (24 hours)
        if power.standby_timeout_s > 86400 {
            return Err(ValidationError::InvalidTimeout);
        }

        Ok(())
    }

    fn validate_motion(motion: &HostMotionProfile) -> ValidationResult<()> {
        // sample_rate_hz: 1 - 1000
        if !(1..=1000).contains(&motion.sample_rate_hz) {
            return Err(ValidationError::OutOfRange);
        }

        // filter_cutoff_hz: 0.1 - 100.0
        if motion.filter_enabled && !(0.1..=100.0).contains(&motion.filter_cutoff_hz) {
            return Err(ValidationError::OutOfRange);
        }

        Ok(())
    }

    fn validate_link(link: &HostLinkProfile) -> ValidationResult<()> {
        // scan_interval_ms: 10 - 10240 ms
        if !(10..=10240).contains(&link.scan_interval_ms) {
            return Err(ValidationError::InvalidInterval);
        }

        // scan_window_ms: 10 - 10240 ms
        if !(10..=10240).contains(&link.scan_window_ms) {
            return Err(ValidationError::InvalidInterval);
        }

        // connection_interval_ms: 7.5 - 4000 ms (BLE spec)
        if !(7..=4000).contains(&link.connection_interval_ms) {
            return Err(ValidationError::InvalidInterval);
        }

        // connection_timeout_ms: 1000 - 120000 ms
        if !(1000..=120000).contains(&link.connection_timeout_ms) {
            return Err(ValidationError::InvalidTimeout);
        }

        // node_stale_timeout_ms: 100 - 10000 ms
        if !(100..=10000).contains(&link.node_stale_timeout_ms) {
            return Err(ValidationError::InvalidTimeout);
        }

        Ok(())
    }

    fn validate_pose(pose: &HostPoseProfile) -> ValidationResult<()> {
        // filter_alpha: 0.0 - 1.0
        if !(0.0..=1.0).contains(&pose.filter_alpha) {
            return Err(ValidationError::OutOfRange);
        }

        // install offsets: -180 - 180 degrees
        if !(-180..=180).contains(&pose.install_offset_pitch)
            || !(-180..=180).contains(&pose.install_offset_roll)
            || !(-180..=180).contains(&pose.install_offset_yaw)
        {
            return Err(ValidationError::OutOfRange);
        }

        Ok(())
    }

    fn validate_servo(servo: &ServoProfile) -> ValidationResult<()> {
        // min_angle < max_angle
        if servo.min_angle >= servo.max_angle {
            return Err(ValidationError::OutOfRange);
        }

        // angles within -180 - 180
        if !(-180..=180).contains(&servo.min_angle)
            || !(-180..=180).contains(&servo.max_angle)
            || !(-180..=180).contains(&servo.center_angle)
        {
            return Err(ValidationError::OutOfRange);
        }

        // smooth_tau_ms: 0 - 10000
        if servo.smooth_tau_ms > 10000 {
            return Err(ValidationError::OutOfRange);
        }

        // hold_timeout_ms: 0 - 60000
        if servo.hold_timeout_ms > 60000 {
            return Err(ValidationError::OutOfRange);
        }

        Ok(())
    }

    fn validate_control(control: &HostControlProfile) -> ValidationResult<()> {
        // sensitivity: 0.1 - 2.0
        if !(0.1..=2.0).contains(&control.sensitivity) {
            return Err(ValidationError::OutOfRange);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_node_profile() {
        let profile = NodeProfileSnapshot::default();
        assert!(NodeProfileValidator::validate(&profile).is_ok());
    }

    #[test]
    fn test_validate_host_profile() {
        let profile = HostProfileSnapshot::default();
        assert!(HostProfileValidator::validate(&profile).is_ok());
    }

    #[test]
    fn test_invalid_motion_threshold() {
        let mut profile = NodeProfileSnapshot::default();
        profile.motion.motion_threshold_g = 15.0;
        assert!(NodeProfileValidator::validate(&profile).is_err());
    }
}
