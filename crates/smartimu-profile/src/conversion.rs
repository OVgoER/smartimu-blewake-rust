//! Profile to configuration conversion

use crate::profile::*;

/// Runtime configuration for motion detection
#[derive(Debug, Clone)]
pub struct MotionConfig {
    /// Motion threshold in G
    pub threshold_g: f32,
    /// Motion threshold squared in LSB^2 (pre-computed)
    pub threshold_sq_lsb: i64,
    /// Motion verification duration
    pub duration_samples: f32,
    /// Sample rate in Hz
    pub sample_rate_hz: u16,
    /// Filter enabled
    pub filter_enabled: bool,
    /// Filter cutoff in Hz
    pub filter_cutoff_hz: f32,
}

impl MotionConfig {
    /// Create from NodeMotionProfile
    pub fn from_profile(profile: &NodeMotionProfile) -> Self {
        let threshold_sq_lsb = compute_threshold_sq_lsb(profile.motion_threshold_g);
        Self {
            threshold_g: profile.motion_threshold_g,
            threshold_sq_lsb,
            duration_samples: profile.motion_duration_samples,
            sample_rate_hz: profile.sample_rate_hz,
            filter_enabled: profile.filter_enabled,
            filter_cutoff_hz: profile.filter_cutoff_hz,
        }
    }
}

/// Runtime configuration for BLE advertising
#[derive(Debug, Clone)]
pub struct AdvertisingConfig {
    /// Advertising intervals in ms
    pub intervals_ms: [u32; 4],
    /// Advertising durations in ms
    pub durations_ms: [u32; 4],
    /// Connection timeout in ms
    pub connection_timeout_ms: u32,
    /// Reconnect window in ms
    pub reconnect_window_ms: u32,
    /// TX power in dBm
    pub tx_power_dbm: i8,
}

impl AdvertisingConfig {
    /// Create from NodeLinkProfile
    pub fn from_profile(profile: &NodeLinkProfile) -> Self {
        Self {
            intervals_ms: profile.advertising_intervals_ms,
            durations_ms: profile.advertising_durations_ms,
            connection_timeout_ms: profile.connection_timeout_ms,
            reconnect_window_ms: profile.reconnect_window_ms,
            tx_power_dbm: profile.tx_power_dbm,
        }
    }
}

/// Runtime configuration for LED
#[derive(Debug, Clone)]
pub struct LedConfig {
    /// LED enabled
    pub enabled: bool,
    /// LED durations in ms
    pub durations_ms: [u32; 4],
    /// LED brightness
    pub brightness: u8,
}

impl LedConfig {
    /// Create from NodeLedProfile
    pub fn from_profile(profile: &NodeLedProfile) -> Self {
        Self {
            enabled: profile.enabled,
            durations_ms: profile.durations_ms,
            brightness: profile.brightness,
        }
    }
}

/// Runtime configuration for power management
#[derive(Debug, Clone)]
pub struct PowerConfig {
    /// Deep sleep timeout in seconds
    pub deep_sleep_timeout_s: u32,
    /// Wake confirm window in ms
    pub wake_confirm_window_ms: u32,
    /// Auto wake enabled
    pub auto_wake_enabled: bool,
}

impl PowerConfig {
    /// Create from NodePowerProfile
    pub fn from_node_profile(profile: &NodePowerProfile) -> Self {
        Self {
            deep_sleep_timeout_s: profile.deep_sleep_timeout_s,
            wake_confirm_window_ms: profile.wake_confirm_window_ms,
            auto_wake_enabled: profile.auto_wake_enabled,
        }
    }

    /// Create from HostPowerProfile
    pub fn from_host_profile(profile: &HostPowerProfile) -> Self {
        Self {
            deep_sleep_timeout_s: profile.standby_timeout_s,
            wake_confirm_window_ms: profile.power_on_delay_ms,
            auto_wake_enabled: profile.motion_wake_enabled,
        }
    }
}

/// Runtime configuration for telemetry
#[derive(Debug, Clone)]
pub struct TelemetryConfig {
    /// Report interval in ms
    pub report_interval_ms: u32,
    /// Include orientation
    pub include_orientation: bool,
    /// Include gyro
    pub include_gyro: bool,
    /// Compression level
    pub compression_level: u8,
}

impl TelemetryConfig {
    /// Create from NodeTelemetryProfile
    pub fn from_profile(profile: &NodeTelemetryProfile) -> Self {
        Self {
            report_interval_ms: profile.report_interval_ms,
            include_orientation: profile.include_orientation,
            include_gyro: profile.include_gyro,
            compression_level: profile.compression_level,
        }
    }
}

/// Compute threshold squared in LSB^2
/// MPU6050 default +-2G range uses 16384 LSB/g
fn compute_threshold_sq_lsb(threshold_g: f32) -> i64 {
    const ACCEL_LSB_PER_G: i64 = 16384;
    let threshold_lsb = threshold_g * ACCEL_LSB_PER_G as f32;
    let threshold_lsb_i64 = threshold_lsb as i64;
    threshold_lsb_i64 * threshold_lsb_i64
}

/// Helper to convert NodeProfileSnapshot to runtime configs
pub struct NodeConfigConverter;

impl NodeConfigConverter {
    /// Convert to motion config
    pub fn to_motion_config(profile: &NodeProfileSnapshot) -> MotionConfig {
        MotionConfig::from_profile(&profile.motion)
    }

    /// Convert to advertising config
    pub fn to_advertising_config(profile: &NodeProfileSnapshot) -> AdvertisingConfig {
        AdvertisingConfig::from_profile(&profile.link)
    }

    /// Convert to LED config
    pub fn to_led_config(profile: &NodeProfileSnapshot) -> LedConfig {
        LedConfig::from_profile(&profile.led)
    }

    /// Convert to power config
    pub fn to_power_config(profile: &NodeProfileSnapshot) -> PowerConfig {
        PowerConfig::from_node_profile(&profile.power)
    }

    /// Convert to telemetry config
    pub fn to_telemetry_config(profile: &NodeProfileSnapshot) -> TelemetryConfig {
        TelemetryConfig::from_profile(&profile.telemetry)
    }
}

/// Helper to convert HostProfileSnapshot to runtime configs
pub struct HostConfigConverter;

impl HostConfigConverter {
    /// Convert to power config
    pub fn to_power_config(profile: &HostProfileSnapshot) -> PowerConfig {
        PowerConfig::from_host_profile(&profile.power)
    }

    /// Convert to motion config (host local IMU)
    pub fn to_motion_config(profile: &HostProfileSnapshot) -> HostMotionConfig {
        HostMotionConfig {
            sample_rate_hz: profile.motion.sample_rate_hz,
            orientation_enabled: profile.motion.orientation_enabled,
            filter_enabled: profile.motion.filter_enabled,
            filter_cutoff_hz: profile.motion.filter_cutoff_hz,
        }
    }

    /// Convert to link config
    pub fn to_link_config(profile: &HostProfileSnapshot) -> HostLinkConfig {
        HostLinkConfig {
            scan_interval_ms: profile.link.scan_interval_ms,
            scan_window_ms: profile.link.scan_window_ms,
            connection_interval_ms: profile.link.connection_interval_ms,
            connection_timeout_ms: profile.link.connection_timeout_ms,
            node_stale_timeout_ms: profile.link.node_stale_timeout_ms,
        }
    }

    /// Convert to pose config
    pub fn to_pose_config(profile: &HostProfileSnapshot) -> PoseConfig {
        PoseConfig {
            relative_pose_enabled: profile.pose.relative_pose_enabled,
            filter_alpha: profile.pose.filter_alpha,
            install_offset_pitch: profile.pose.install_offset_pitch,
            install_offset_roll: profile.pose.install_offset_roll,
            install_offset_yaw: profile.pose.install_offset_yaw,
        }
    }

    /// Convert to servo config
    pub fn to_servo_config(profile: &HostProfileSnapshot) -> ServoConfig {
        ServoConfig {
            min_angle: profile.servo.min_angle,
            max_angle: profile.servo.max_angle,
            center_angle: profile.servo.center_angle,
            smooth_enabled: profile.servo.smooth_enabled,
            smooth_tau_ms: profile.servo.smooth_tau_ms,
            hold_on_loss: profile.servo.hold_on_loss,
            hold_timeout_ms: profile.servo.hold_timeout_ms,
        }
    }

    /// Convert to control config
    pub fn to_control_config(profile: &HostProfileSnapshot) -> ControlConfig {
        ControlConfig {
            control_enabled: profile.control.control_enabled,
            invert_pitch: profile.control.invert_pitch,
            invert_roll: profile.control.invert_roll,
            sensitivity: profile.control.sensitivity,
            failsafe_mode: profile.control.failsafe_mode,
        }
    }
}

// Host-specific runtime configs

/// Host motion config
#[derive(Debug, Clone)]
pub struct HostMotionConfig {
    pub sample_rate_hz: u16,
    pub orientation_enabled: bool,
    pub filter_enabled: bool,
    pub filter_cutoff_hz: f32,
}

/// Host link config
#[derive(Debug, Clone)]
pub struct HostLinkConfig {
    pub scan_interval_ms: u32,
    pub scan_window_ms: u32,
    pub connection_interval_ms: u16,
    pub connection_timeout_ms: u32,
    pub node_stale_timeout_ms: u32,
}

/// Pose config
#[derive(Debug, Clone)]
pub struct PoseConfig {
    pub relative_pose_enabled: bool,
    pub filter_alpha: f32,
    pub install_offset_pitch: i16,
    pub install_offset_roll: i16,
    pub install_offset_yaw: i16,
}

/// Servo config
#[derive(Debug, Clone)]
pub struct ServoConfig {
    pub min_angle: i16,
    pub max_angle: i16,
    pub center_angle: i16,
    pub smooth_enabled: bool,
    pub smooth_tau_ms: u16,
    pub hold_on_loss: bool,
    pub hold_timeout_ms: u32,
}

/// Control config
#[derive(Debug, Clone)]
pub struct ControlConfig {
    pub control_enabled: bool,
    pub invert_pitch: bool,
    pub invert_roll: bool,
    pub sensitivity: f32,
    pub failsafe_mode: FailSafeMode,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_motion_config_conversion() {
        let profile = NodeProfileSnapshot::default();
        let config = NodeConfigConverter::to_motion_config(&profile);

        assert_eq!(config.threshold_g, 1.1);
        assert_eq!(config.duration_samples, 15.0);
    }

    #[test]
    fn test_threshold_computation() {
        let profile = NodeMotionProfile {
            motion_threshold_g: 1.0,
            ..Default::default()
        };
        let config = MotionConfig::from_profile(&profile);

        // 1G = 16384 LSB, squared = 268435456
        let expected = 16384i64 * 16384i64;
        assert_eq!(config.threshold_sq_lsb, expected);
    }

    #[test]
    fn test_wom_threshold_lsb() {
        // 1G → 32 LSB (each LSB ≈ 31.25 mg)
        let profile = NodeMotionProfile { motion_threshold_g: 1.0, ..Default::default() };
        assert_eq!(profile.wom_threshold_lsb(), 32);

        // 0.5G → 16 LSB
        let profile = NodeMotionProfile { motion_threshold_g: 0.5, ..Default::default() };
        assert_eq!(profile.wom_threshold_lsb(), 16);

        // Default 1.1G → 35 LSB
        let profile = NodeMotionProfile::default();
        assert_eq!(profile.wom_threshold_lsb(), 35);

        // Very high threshold saturates at 255
        let profile = NodeMotionProfile { motion_threshold_g: 10.0, ..Default::default() };
        assert_eq!(profile.wom_threshold_lsb(), 255);
    }
}
