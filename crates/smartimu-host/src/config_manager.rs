//! Host configuration manager

use smartimu_profile::{HostProfileSnapshot, HostProfileValidator, ValidationError};
use smartimu_protocol::HostConfigPatch;

/// Host configuration manager
pub struct HostConfigManager {
    profile: HostProfileSnapshot,
}

impl HostConfigManager {
    /// Create new manager with default profile
    pub fn new() -> Self {
        Self {
            profile: HostProfileSnapshot::default(),
        }
    }

    /// Create with existing profile
    pub fn with_profile(profile: HostProfileSnapshot) -> Self {
        Self { profile }
    }

    /// Get current profile
    pub fn profile(&self) -> &HostProfileSnapshot {
        &self.profile
    }

    /// Get mutable profile
    pub fn profile_mut(&mut self) -> &mut HostProfileSnapshot {
        &mut self.profile
    }

    /// Validate and apply profile
    pub fn apply_profile(&mut self, profile: HostProfileSnapshot) -> Result<(), ConfigError> {
        // Validate
        HostProfileValidator::validate(&profile)?;

        // Apply
        self.profile = profile;
        Ok(())
    }

    /// Validate and apply a runtime patch to the current host profile.
    pub fn apply_patch(&mut self, patch: &HostConfigPatch) -> Result<(), ConfigError> {
        let mut profile = self.profile.clone();

        match patch.section {
            0 => Self::apply_power_patch(&mut profile, patch)?,
            1 => Self::apply_motion_patch(&mut profile, patch)?,
            2 => Self::apply_link_patch(&mut profile, patch)?,
            3 => Self::apply_pose_patch(&mut profile, patch)?,
            4 => Self::apply_servo_patch(&mut profile, patch)?,
            5 => Self::apply_control_patch(&mut profile, patch)?,
            _ => return Err(ConfigError::UnsupportedPatch),
        }

        profile.revision = self.profile.revision.wrapping_add(1);
        self.apply_profile(profile)
    }

    /// Get revision
    pub fn revision(&self) -> u32 {
        self.profile.revision
    }

    /// Increment revision
    pub fn bump_revision(&mut self) {
        self.profile.revision += 1;
    }
}

impl Default for HostConfigManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Configuration error
#[derive(Debug)]
pub enum ConfigError {
    ValidationFailed,
    PersistenceFailed,
    UnsupportedPatch,
}

impl From<ValidationError> for ConfigError {
    fn from(_: ValidationError) -> Self {
        ConfigError::ValidationFailed
    }
}

impl HostConfigManager {
    fn apply_power_patch(
        profile: &mut HostProfileSnapshot,
        patch: &HostConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.power.button_power_enabled = patch.value_u32 != 0,
            1 => profile.power.motion_wake_enabled = patch.value_u32 != 0,
            2 => profile.power.power_on_delay_ms = patch.value_u32,
            3 => profile.power.standby_timeout_s = patch.value_u32,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }

    fn apply_motion_patch(
        profile: &mut HostProfileSnapshot,
        patch: &HostConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.motion.sample_rate_hz = patch.value_u32 as u16,
            1 => profile.motion.orientation_enabled = patch.value_u32 != 0,
            2 => profile.motion.filter_enabled = patch.value_u32 != 0,
            3 => profile.motion.filter_cutoff_hz = patch.value_f32,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }

    fn apply_link_patch(
        profile: &mut HostProfileSnapshot,
        patch: &HostConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.link.scan_interval_ms = patch.value_u32,
            1 => profile.link.scan_window_ms = patch.value_u32,
            2 => profile.link.connection_interval_ms = patch.value_u32 as u16,
            3 => profile.link.connection_timeout_ms = patch.value_u32,
            4 => profile.link.node_stale_timeout_ms = patch.value_u32,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }

    fn apply_pose_patch(
        profile: &mut HostProfileSnapshot,
        patch: &HostConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.pose.relative_pose_enabled = patch.value_u32 != 0,
            1 => profile.pose.filter_alpha = patch.value_f32,
            2 => profile.pose.install_offset_pitch = patch.value_u32 as i16,
            3 => profile.pose.install_offset_roll = patch.value_u32 as i16,
            4 => profile.pose.install_offset_yaw = patch.value_u32 as i16,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }

    fn apply_servo_patch(
        profile: &mut HostProfileSnapshot,
        patch: &HostConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.servo.min_angle = patch.value_u32 as i16,
            1 => profile.servo.max_angle = patch.value_u32 as i16,
            2 => profile.servo.center_angle = patch.value_u32 as i16,
            3 => profile.servo.smooth_enabled = patch.value_u32 != 0,
            4 => profile.servo.smooth_tau_ms = patch.value_u32 as u16,
            5 => profile.servo.hold_on_loss = patch.value_u32 != 0,
            6 => profile.servo.hold_timeout_ms = patch.value_u32,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }

    fn apply_control_patch(
        profile: &mut HostProfileSnapshot,
        patch: &HostConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.control.control_enabled = patch.value_u32 != 0,
            1 => profile.control.invert_pitch = patch.value_u32 != 0,
            2 => profile.control.invert_roll = patch.value_u32 != 0,
            3 => profile.control.sensitivity = patch.value_f32,
            4 => {
                profile.control.failsafe_mode = match patch.value_u32 {
                    0 => smartimu_profile::FailSafeMode::HoldLast,
                    1 => smartimu_profile::FailSafeMode::ReturnCenter,
                    2 => smartimu_profile::FailSafeMode::Disable,
                    _ => return Err(ConfigError::ValidationFailed),
                };
            }
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_link_patch_and_bumps_revision() {
        let mut manager = HostConfigManager::new();
        let patch = HostConfigPatch {
            sequence: 1,
            section: 2,
            field_index: 4,
            value_u32: 2500,
            value_f32: 0.0,
        };

        manager.apply_patch(&patch).unwrap();

        assert_eq!(manager.profile().link.node_stale_timeout_ms, 2500);
        assert_eq!(manager.revision(), 1);
    }

    #[test]
    fn rejects_unknown_host_patch_section() {
        let mut manager = HostConfigManager::new();
        let patch = HostConfigPatch {
            sequence: 1,
            section: 9,
            field_index: 0,
            value_u32: 0,
            value_f32: 0.0,
        };

        assert!(matches!(
            manager.apply_patch(&patch),
            Err(ConfigError::UnsupportedPatch)
        ));
    }
}
