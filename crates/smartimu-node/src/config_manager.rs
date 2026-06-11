//! Node configuration manager

use smartimu_profile::{
    MotionConfig, NodeConfigConverter, NodeProfileSnapshot, NodeProfileValidator, ValidationError,
};
use smartimu_protocol::NodeConfigPatch;

/// Node configuration manager
pub struct NodeConfigManager {
    profile: NodeProfileSnapshot,
    motion_config: Option<MotionConfig>,
}

impl NodeConfigManager {
    /// Create new manager with default profile
    pub fn new() -> Self {
        let profile = NodeProfileSnapshot::default();
        let motion_config = Some(NodeConfigConverter::to_motion_config(&profile));

        Self {
            profile,
            motion_config,
        }
    }

    /// Create with existing profile
    pub fn with_profile(profile: NodeProfileSnapshot) -> Self {
        let motion_config = Some(NodeConfigConverter::to_motion_config(&profile));
        Self {
            profile,
            motion_config,
        }
    }

    /// Get current profile
    pub fn profile(&self) -> &NodeProfileSnapshot {
        &self.profile
    }

    /// Get mutable profile
    pub fn profile_mut(&mut self) -> &mut NodeProfileSnapshot {
        &mut self.profile
    }

    /// Get motion config
    pub fn motion_config(&self) -> Option<&MotionConfig> {
        self.motion_config.as_ref()
    }

    /// Validate and apply profile
    pub fn apply_profile(&mut self, profile: NodeProfileSnapshot) -> Result<(), ConfigError> {
        // Validate
        NodeProfileValidator::validate(&profile)?;

        // Apply
        self.profile = profile;
        self.motion_config = Some(NodeConfigConverter::to_motion_config(&self.profile));

        Ok(())
    }

    /// Validate and apply a runtime patch to the current profile.
    pub fn apply_patch(&mut self, patch: &NodeConfigPatch) -> Result<(), ConfigError> {
        let mut profile = self.profile.clone();

        match patch.section {
            0 => Self::apply_motion_patch(&mut profile, patch)?,
            1 => Self::apply_link_patch(&mut profile, patch)?,
            2 => Self::apply_telemetry_patch(&mut profile, patch)?,
            3 => Self::apply_led_patch(&mut profile, patch)?,
            4 => Self::apply_power_patch(&mut profile, patch)?,
            _ => return Err(ConfigError::UnsupportedPatch),
        }

        profile.revision = self.profile.revision.wrapping_add(1);
        self.apply_profile(profile)
    }

    /// Get revision
    pub fn revision(&self) -> u32 {
        self.profile.revision
    }

    /// Increment revision (call after config change)
    pub fn bump_revision(&mut self) {
        self.profile.revision += 1;
    }

    fn apply_motion_patch(
        profile: &mut NodeProfileSnapshot,
        patch: &NodeConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.motion.motion_threshold_g = patch.value_f32,
            1 => profile.motion.motion_duration_samples = patch.value_f32,
            2 => profile.motion.sample_rate_hz = patch.value_u32 as u16,
            3 => profile.motion.filter_enabled = patch.value_u32 != 0,
            4 => profile.motion.filter_cutoff_hz = patch.value_f32,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }

    fn apply_link_patch(
        profile: &mut NodeProfileSnapshot,
        patch: &NodeConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0..=3 => {
                let idx = patch.field_index as usize;
                profile.link.advertising_intervals_ms[idx] = patch.value_u32;
            }
            4..=7 => {
                let idx = (patch.field_index - 4) as usize;
                profile.link.advertising_durations_ms[idx] = patch.value_u32;
            }
            8 => profile.link.connection_timeout_ms = patch.value_u32,
            9 => profile.link.reconnect_window_ms = patch.value_u32,
            10 => profile.link.tx_power_dbm = patch.value_u32 as i8,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }

    fn apply_telemetry_patch(
        profile: &mut NodeProfileSnapshot,
        patch: &NodeConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.telemetry.report_interval_ms = patch.value_u32,
            1 => profile.telemetry.include_orientation = patch.value_u32 != 0,
            2 => profile.telemetry.include_gyro = patch.value_u32 != 0,
            3 => profile.telemetry.compression_level = patch.value_u32 as u8,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }

    fn apply_led_patch(
        profile: &mut NodeProfileSnapshot,
        patch: &NodeConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.led.enabled = patch.value_u32 != 0,
            1..=4 => {
                let idx = (patch.field_index - 1) as usize;
                profile.led.durations_ms[idx] = patch.value_u32;
            }
            5 => profile.led.brightness = patch.value_u32 as u8,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }

    fn apply_power_patch(
        profile: &mut NodeProfileSnapshot,
        patch: &NodeConfigPatch,
    ) -> Result<(), ConfigError> {
        match patch.field_index {
            0 => profile.power.deep_sleep_timeout_s = patch.value_u32,
            1 => profile.power.wake_confirm_window_ms = patch.value_u32,
            2 => profile.power.auto_wake_enabled = patch.value_u32 != 0,
            _ => return Err(ConfigError::UnsupportedPatch),
        }
        Ok(())
    }
}

impl Default for NodeConfigManager {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_motion_patch_and_bumps_revision() {
        let mut manager = NodeConfigManager::new();
        let patch = NodeConfigPatch {
            sequence: 1,
            section: 0,
            field_index: 0,
            value_u32: 0,
            value_f32: 2.5,
        };

        manager.apply_patch(&patch).unwrap();

        assert_eq!(manager.profile().motion.motion_threshold_g, 2.5);
        assert_eq!(manager.revision(), 1);
    }

    #[test]
    fn rejects_unknown_patch_field() {
        let mut manager = NodeConfigManager::new();
        let patch = NodeConfigPatch {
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
