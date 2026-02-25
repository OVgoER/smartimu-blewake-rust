use crate::smartimu::types::SystemError;

/// System configuration (mirrors `struct system_config` in C).
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct SystemConfig {
    // Motion detection (normalized thresholds: total_accel_lsb / 8192)
    pub deep_sleep_threshold: f32,
    pub active_threshold: f32,
    pub motion_duration: u8,

    // Pre-computed squared thresholds (in LSB² domain)
    // Avoids expensive sqrt calculation: compare mag² >= threshold²
    pub deep_sleep_threshold_sq_lsb: i64,
    pub active_threshold_sq_lsb: i64,

    // Timing
    pub active_timeout_ms: u32,
    pub reconnect_window_ms: u32,

    // Advertising schedule (4 phases)
    pub advertising_intervals_ms: [u32; 4],
    pub advertising_durations_ms: [u32; 4],

    // LED
    pub led_enabled: bool,
    pub led_durations_ms: [u32; 4],

    // System
    pub config_version: u32,
    pub checksum: u32,
}

// Normalized abstract thresholds (total_acceleration_lsb / 8192)
pub const DEFAULT_DEEP_SLEEP_THRESHOLD: f32 = 3.0;   // Deep sleep wakeup threshold (in g)
pub const DEFAULT_ACTIVE_THRESHOLD: f32 = 1.1;       // Active state motion detection (in g)
pub const DEFAULT_MOTION_DURATION: u8 = 15;

// Constants for threshold calculation
// ±4G range: 8192 LSB = 1g
const ACCEL_LSB_PER_G: i64 = 8192;

// Pre-computed squared thresholds for fast integer comparison
// Formula: (threshold_g × 8192)²
// 3.0g → (3.0 × 8192)² = 603979776
// 1.1g → (1.1 × 8192)² = 81272217
const THRESHOLD_SQ_3_0G: i64 = (3.0_f32 * ACCEL_LSB_PER_G as f32) as i64
    * (3.0_f32 * ACCEL_LSB_PER_G as f32) as i64;
const THRESHOLD_SQ_1_1G: i64 = (1.1_f32 * ACCEL_LSB_PER_G as f32) as i64
    * (1.1_f32 * ACCEL_LSB_PER_G as f32) as i64;

pub const DEFAULT_ACTIVE_TIMEOUT_MS: u32 = 12_000;
pub const DEFAULT_RECONNECT_WINDOW_MS: u32 = 5_000;

pub const DEFAULT_ADV_INTERVALS_MS: [u32; 4] = [100, 200, 500, 1000];
pub const DEFAULT_ADV_DURATIONS_MS: [u32; 4] = [3000, 3000, 3000, 3000];

impl SystemConfig {
    pub fn defaults() -> Self {
        let mut cfg = Self {
            deep_sleep_threshold: DEFAULT_DEEP_SLEEP_THRESHOLD,
            active_threshold: DEFAULT_ACTIVE_THRESHOLD,
            motion_duration: DEFAULT_MOTION_DURATION,
            // Pre-computed squared thresholds (avoid runtime sqrt calculation)
            deep_sleep_threshold_sq_lsb: THRESHOLD_SQ_3_0G,  // 603979776
            active_threshold_sq_lsb: THRESHOLD_SQ_1_1G,       // 81272217
            active_timeout_ms: DEFAULT_ACTIVE_TIMEOUT_MS,
            reconnect_window_ms: DEFAULT_RECONNECT_WINDOW_MS,
            advertising_intervals_ms: DEFAULT_ADV_INTERVALS_MS,
            advertising_durations_ms: DEFAULT_ADV_DURATIONS_MS,
            led_enabled: true,
            // C defaults: [2000, 1000, 500, 1000]
            led_durations_ms: [2000, 1000, 500, 1000],
            config_version: 1,
            checksum: 0,
        };
        cfg.checksum = cfg.calculate_checksum();
        cfg
    }

    pub fn calculate_checksum(&self) -> u32 {
        // Sum bytes excluding the checksum field (same idea as C).
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (self as *const Self).cast::<u8>(),
                core::mem::size_of::<Self>(),
            )
        };

        // Locate checksum field at the end of struct.
        let checksum_len = core::mem::size_of::<u32>();
        let len_without_checksum = bytes.len().saturating_sub(checksum_len);

        let mut sum: u32 = 0;
        for &b in &bytes[..len_without_checksum] {
            sum = sum.wrapping_add(b as u32);
        }
        sum
    }

    pub fn with_recalculated_checksum(mut self) -> Self {
        self.checksum = self.calculate_checksum();
        self
    }

    pub fn validate(&self) -> Result<(), SystemError> {
        if self.calculate_checksum() != self.checksum {
            return Err(SystemError::ConfigInvalid);
        }

        if self.deep_sleep_threshold <= 0.0 || self.deep_sleep_threshold > 10.0 {
            return Err(SystemError::ConfigInvalid);
        }
        if self.active_threshold <= 0.0 || self.active_threshold > 10.0 {
            return Err(SystemError::ConfigInvalid);
        }
        if self.motion_duration == 0 {
            return Err(SystemError::ConfigInvalid);
        }

        if !(1000..=60_000).contains(&self.active_timeout_ms) {
            return Err(SystemError::ConfigInvalid);
        }
        if !(1000..=30_000).contains(&self.reconnect_window_ms) {
            return Err(SystemError::ConfigInvalid);
        }

        for i in 0..4 {
            let interval = self.advertising_intervals_ms[i];
            let duration = self.advertising_durations_ms[i];
            if !(20..=10_240).contains(&interval) {
                return Err(SystemError::ConfigInvalid);
            }
            if !(1000..=30_000).contains(&duration) {
                return Err(SystemError::ConfigInvalid);
            }
            if self.led_durations_ms[i] > 10_000 {
                return Err(SystemError::ConfigInvalid);
            }
        }

        if self.config_version == 0 {
            return Err(SystemError::ConfigInvalid);
        }

        Ok(())
    }
}
