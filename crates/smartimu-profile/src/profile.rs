//! Profile data structures

use serde::{Deserialize, Serialize};

/// Node profile snapshot - complete node configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeProfileSnapshot {
    /// Power-related configuration
    pub power: NodePowerProfile,
    /// Motion detection configuration
    pub motion: NodeMotionProfile,
    /// Link configuration
    pub link: NodeLinkProfile,
    /// Telemetry configuration
    pub telemetry: NodeTelemetryProfile,
    /// LED configuration
    pub led: NodeLedProfile,
    /// Profile version
    pub version: u32,
    /// Profile revision (incremented on each update)
    pub revision: u32,
}

impl NodeProfileSnapshot {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create with default values
    pub fn with_defaults() -> Self {
        Self::default()
    }
}

impl Default for NodeProfileSnapshot {
    fn default() -> Self {
        Self {
            power: NodePowerProfile::default(),
            motion: NodeMotionProfile::default(),
            link: NodeLinkProfile::default(),
            telemetry: NodeTelemetryProfile::default(),
            led: NodeLedProfile::default(),
            version: super::PROFILE_VERSION,
            revision: super::DEFAULT_REVISION,
        }
    }
}

/// Host profile snapshot - complete host configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostProfileSnapshot {
    /// Power configuration
    pub power: HostPowerProfile,
    /// Motion configuration
    pub motion: HostMotionProfile,
    /// Link configuration
    pub link: HostLinkProfile,
    /// Pose configuration
    pub pose: HostPoseProfile,
    /// Servo configuration
    pub servo: ServoProfile,
    /// Control configuration
    pub control: HostControlProfile,
    /// Profile version
    pub version: u32,
    /// Profile revision
    pub revision: u32,
}

impl HostProfileSnapshot {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Default for HostProfileSnapshot {
    fn default() -> Self {
        Self {
            power: HostPowerProfile::default(),
            motion: HostMotionProfile::default(),
            link: HostLinkProfile::default(),
            pose: HostPoseProfile::default(),
            servo: ServoProfile::default(),
            control: HostControlProfile::default(),
            version: super::PROFILE_VERSION,
            revision: super::DEFAULT_REVISION,
        }
    }
}

// ============================================
// Node-specific profiles
// ============================================

/// Node power profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodePowerProfile {
    /// Deep sleep timeout (seconds of inactivity before entering deep sleep)
    pub deep_sleep_timeout_s: u32,
    /// Wake confirmation window (ms) - stay awake this long after wake to confirm valid motion
    pub wake_confirm_window_ms: u32,
    /// Enable auto wake on motion
    pub auto_wake_enabled: bool,
}

impl Default for NodePowerProfile {
    fn default() -> Self {
        Self {
            deep_sleep_timeout_s: 30,
            wake_confirm_window_ms: 1000,
            auto_wake_enabled: true,
        }
    }
}

/// Node motion profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeMotionProfile {
    /// Motion detection threshold in G (0.1 - 10.0)
    pub motion_threshold_g: f32,
    /// Motion verification duration (samples). Fractional values are allowed;
    /// verification still happens on discrete sample boundaries.
    pub motion_duration_samples: f32,
    /// Sample rate in Hz
    pub sample_rate_hz: u16,
    /// Enable low-pass filter
    pub filter_enabled: bool,
    /// Filter cutoff frequency in Hz
    pub filter_cutoff_hz: f32,
}

impl Default for NodeMotionProfile {
    fn default() -> Self {
        Self {
            motion_threshold_g: 1.1,
            motion_duration_samples: 15.0,
            sample_rate_hz: 100,
            filter_enabled: true,
            filter_cutoff_hz: 10.0,
        }
    }
}

impl NodeMotionProfile {
    /// Convert the G-based threshold to MPU6050 WOM register value (LSB).
    ///
    /// For ±2G range, 1 LSB ≈ 31.25 mg.
    /// So threshold_lsb = threshold_g * 1000 mg / 31.25 = threshold_g * 32.
    /// The WOM threshold register (0x69) is 8-bit, clamped to [1, 255].
    /// A value of 10 → ~320 mg, 32 → ~1G.
    pub fn wom_threshold_lsb(&self) -> u8 {
        ((self.motion_threshold_g * 32.0) as u8).clamp(1, 255)
    }
}

/// Node link profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeLinkProfile {
    /// Advertising interval in ms (phase 1-4)
    pub advertising_intervals_ms: [u32; 4],
    /// Advertising duration in ms (phase 1-4)
    pub advertising_durations_ms: [u32; 4],
    /// Connection timeout in ms
    pub connection_timeout_ms: u32,
    /// Reconnect window in ms
    pub reconnect_window_ms: u32,
    /// TX power in dBm
    pub tx_power_dbm: i8,
}

impl Default for NodeLinkProfile {
    fn default() -> Self {
        Self {
            advertising_intervals_ms: [100, 200, 500, 1000],
            advertising_durations_ms: [3000, 3000, 3000, 3000],
            connection_timeout_ms: 30000,
            reconnect_window_ms: 5000,
            tx_power_dbm: 0,
        }
    }
}

/// Node telemetry profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeTelemetryProfile {
    /// Telemetry reporting interval in ms
    pub report_interval_ms: u32,
    /// Include orientation data
    pub include_orientation: bool,
    /// Include gyroscope data
    pub include_gyro: bool,
    /// Data compression level (0 = none)
    pub compression_level: u8,
}

impl Default for NodeTelemetryProfile {
    fn default() -> Self {
        Self {
            report_interval_ms: 100,
            include_orientation: false,
            include_gyro: false,
            compression_level: 0,
        }
    }
}

/// Node LED profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeLedProfile {
    /// LED enabled
    pub enabled: bool,
    /// LED durations for each phase [ms]
    pub durations_ms: [u32; 4],
    /// LED brightness (0-255)
    pub brightness: u8,
}

impl Default for NodeLedProfile {
    fn default() -> Self {
        Self {
            enabled: true,
            durations_ms: [2000, 1000, 500, 1000],
            brightness: 255,
        }
    }
}

// ============================================
// Host-specific profiles
// ============================================

/// Host power profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostPowerProfile {
    /// Enable button power on
    pub button_power_enabled: bool,
    /// Enable motion wake
    pub motion_wake_enabled: bool,
    /// Power on delay after button press (ms)
    pub power_on_delay_ms: u32,
    /// Standby timeout (s), 0 = never enter standby
    pub standby_timeout_s: u32,
}

impl Default for HostPowerProfile {
    fn default() -> Self {
        Self {
            button_power_enabled: true,
            motion_wake_enabled: false,
            power_on_delay_ms: 100,
            standby_timeout_s: 0,
        }
    }
}

/// Host motion profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostMotionProfile {
    /// Local IMU sample rate in Hz
    pub sample_rate_hz: u16,
    /// Enable orientation estimation
    pub orientation_enabled: bool,
    /// Filter enabled
    pub filter_enabled: bool,
    /// Filter cutoff in Hz
    pub filter_cutoff_hz: f32,
}

impl Default for HostMotionProfile {
    fn default() -> Self {
        Self {
            sample_rate_hz: 100,
            orientation_enabled: true,
            filter_enabled: true,
            filter_cutoff_hz: 20.0,
        }
    }
}

/// Host link profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostLinkProfile {
    /// Scan interval in ms
    pub scan_interval_ms: u32,
    /// Scan window in ms
    pub scan_window_ms: u32,
    /// Connection interval in ms
    pub connection_interval_ms: u16,
    /// Connection timeout in ms
    pub connection_timeout_ms: u32,
    /// Node stale timeout in ms
    pub node_stale_timeout_ms: u32,
}

impl Default for HostLinkProfile {
    fn default() -> Self {
        Self {
            scan_interval_ms: 100,
            scan_window_ms: 80,
            connection_interval_ms: 50,
            connection_timeout_ms: 30000,
            node_stale_timeout_ms: 500,
        }
    }
}

/// Host pose profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostPoseProfile {
    /// Enable relative pose calculation
    pub relative_pose_enabled: bool,
    /// Pose filter alpha (0.0 - 1.0)
    pub filter_alpha: f32,
    /// Installation offset (degrees)
    pub install_offset_pitch: i16,
    pub install_offset_roll: i16,
    pub install_offset_yaw: i16,
}

impl Default for HostPoseProfile {
    fn default() -> Self {
        Self {
            relative_pose_enabled: true,
            filter_alpha: 0.3,
            install_offset_pitch: 0,
            install_offset_roll: 0,
            install_offset_yaw: 0,
        }
    }
}

/// Servo profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServoProfile {
    /// Servo min angle (degrees)
    pub min_angle: i16,
    /// Servo max angle (degrees)
    pub max_angle: i16,
    /// Servo center angle (degrees)
    pub center_angle: i16,
    /// Enable smooth motion
    pub smooth_enabled: bool,
    /// Smooth time constant (ms)
    pub smooth_tau_ms: u16,
    /// Hold last target on node loss
    pub hold_on_loss: bool,
    /// Hold timeout (ms), 0 = hold forever
    pub hold_timeout_ms: u32,
}

impl Default for ServoProfile {
    fn default() -> Self {
        Self {
            min_angle: -90,
            max_angle: 90,
            center_angle: 0,
            smooth_enabled: true,
            smooth_tau_ms: 100,
            hold_on_loss: true,
            hold_timeout_ms: 0,
        }
    }
}

/// Host control profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostControlProfile {
    /// Control enabled by default
    pub control_enabled: bool,
    /// Invert pitch axis
    pub invert_pitch: bool,
    /// Invert roll axis
    pub invert_roll: bool,
    /// Sensitivity multiplier (0.1 - 2.0)
    pub sensitivity: f32,
    /// Fail-safe mode on error
    pub failsafe_mode: FailSafeMode,
}

/// Fail-safe mode
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[repr(u8)]
pub enum FailSafeMode {
    /// Hold last target
    HoldLast = 0,
    /// Return to center
    ReturnCenter = 1,
    /// Disable output
    Disable = 2,
}

impl Default for HostControlProfile {
    fn default() -> Self {
        Self {
            control_enabled: true,
            invert_pitch: false,
            invert_roll: false,
            sensitivity: 1.0,
            failsafe_mode: FailSafeMode::HoldLast,
        }
    }
}
