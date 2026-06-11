//! Relative pose calculation

/// Runtime configuration for relative pose calculation.
#[derive(Debug, Clone, Copy)]
pub struct PoseRuntimeConfig {
    /// Enable relative pose calculation.
    pub relative_pose_enabled: bool,
    /// Pose low-pass filter alpha in [0.0, 1.0].
    pub filter_alpha: f32,
    /// Installation offsets in degrees.
    pub install_offset_pitch: i16,
    pub install_offset_roll: i16,
    pub install_offset_yaw: i16,
}

impl PoseRuntimeConfig {
    /// Build a runtime pose config from explicit parameters.
    pub fn new(
        relative_pose_enabled: bool,
        filter_alpha: f32,
        install_offset_pitch: i16,
        install_offset_roll: i16,
        install_offset_yaw: i16,
    ) -> Self {
        Self {
            relative_pose_enabled,
            filter_alpha: filter_alpha.clamp(0.0, 1.0),
            install_offset_pitch,
            install_offset_roll,
            install_offset_yaw,
        }
    }
}

impl Default for PoseRuntimeConfig {
    fn default() -> Self {
        Self::new(true, 0.3, 0, 0, 0)
    }
}

/// Relative pose between node and host
#[derive(Debug, Clone, Copy, Default)]
pub struct RelativePose {
    /// Pitch offset in degrees
    pub pitch_offset: f32,
    /// Roll offset in degrees
    pub roll_offset: f32,
    /// Yaw offset in degrees
    pub yaw_offset: f32,
}

/// Servo target angles
#[derive(Debug, Clone, Copy, Default)]
pub struct ServoTarget {
    /// Pitch servo angle in degrees
    pub pitch: i16,
    /// Roll servo angle in degrees
    pub roll: i16,
}

/// Relative pose calculator
pub struct RelativePoseCalculator {
    config: PoseRuntimeConfig,
    last_pose: Option<RelativePose>,
}

impl RelativePoseCalculator {
    /// Create new calculator
    pub fn new(config: PoseRuntimeConfig) -> Self {
        Self {
            config,
            last_pose: None,
        }
    }

    /// Calculate relative pose between host and node
    pub fn calculate(
        &mut self,
        host_orientation: [f32; 3], // roll, pitch, yaw
        node_orientation: [f32; 3],
    ) -> RelativePose {
        if !self.config.relative_pose_enabled {
            let pose = RelativePose::default();
            self.last_pose = Some(pose);
            return pose;
        }

        // Apply installation offsets
        let host_pitch = host_orientation[1] - self.config.install_offset_pitch as f32;
        let host_roll = host_orientation[0] - self.config.install_offset_roll as f32;
        let host_yaw = host_orientation[2] - self.config.install_offset_yaw as f32;

        // Calculate relative pose
        let pitch_offset = node_orientation[1] - host_pitch;
        let roll_offset = node_orientation[0] - host_roll;
        let yaw_offset = node_orientation[2] - host_yaw;

        let new_pose = RelativePose {
            pitch_offset,
            roll_offset,
            yaw_offset,
        };

        // Apply filter
        if let Some(last) = self.last_pose {
            let filtered = RelativePose {
                pitch_offset: last.pitch_offset
                    + self.config.filter_alpha * (new_pose.pitch_offset - last.pitch_offset),
                roll_offset: last.roll_offset
                    + self.config.filter_alpha * (new_pose.roll_offset - last.roll_offset),
                yaw_offset: new_pose.yaw_offset,
            };
            self.last_pose = Some(filtered);
            filtered
        } else {
            self.last_pose = Some(new_pose);
            new_pose
        }
    }

    /// Convert relative pose to servo targets
    pub fn to_servo_targets(&self, pose: &RelativePose) -> ServoTarget {
        ServoTarget {
            pitch: pose.pitch_offset as i16,
            roll: pose.roll_offset as i16,
        }
    }

    /// Reset calculator
    pub fn reset(&mut self) {
        self.last_pose = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{PoseRuntimeConfig, RelativePoseCalculator};

    fn assert_approx(value: f32, expected: f32) {
        let delta = (value - expected).abs();
        assert!(
            delta < 0.0001,
            "value={value}, expected={expected}, delta={delta}"
        );
    }

    #[test]
    fn applies_install_offsets() {
        let config = PoseRuntimeConfig::new(true, 1.0, 2, -3, 1);
        let mut calc = RelativePoseCalculator::new(config);
        let pose = calc.calculate([10.0, 20.0, 30.0], [15.0, 30.0, 50.0]);

        // host pitch=18, host roll=13, host yaw=29
        assert_approx(pose.pitch_offset, 12.0);
        assert_approx(pose.roll_offset, 2.0);
        assert_approx(pose.yaw_offset, 21.0);
    }

    #[test]
    fn filter_alpha_smooths_successive_samples() {
        let config = PoseRuntimeConfig::new(true, 0.5, 0, 0, 0);
        let mut calc = RelativePoseCalculator::new(config);

        let first = calc.calculate([0.0, 0.0, 0.0], [0.0, 10.0, 0.0]);
        assert_approx(first.pitch_offset, 10.0);

        let second = calc.calculate([0.0, 0.0, 0.0], [0.0, 20.0, 0.0]);
        assert_approx(second.pitch_offset, 15.0);
    }

    #[test]
    fn disabled_relative_pose_returns_zero_offsets() {
        let config = PoseRuntimeConfig::new(false, 1.0, 0, 0, 0);
        let mut calc = RelativePoseCalculator::new(config);
        let pose = calc.calculate([1.0, 2.0, 3.0], [10.0, 20.0, 30.0]);

        assert_approx(pose.pitch_offset, 0.0);
        assert_approx(pose.roll_offset, 0.0);
        assert_approx(pose.yaw_offset, 0.0);
    }
}
