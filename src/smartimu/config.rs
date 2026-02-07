use crate::smartimu::types::SystemError;

/// System configuration (mirrors `struct system_config` in C).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct SystemConfig {
    // Motion detection
    pub deep_sleep_threshold: u8,
    pub active_threshold: u8,
    pub motion_duration: u8,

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

pub const DEFAULT_DEEP_SLEEP_THRESHOLD: u8 = 30;
pub const DEFAULT_ACTIVE_THRESHOLD: u8 = 10;
pub const DEFAULT_MOTION_DURATION: u8 = 15;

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

        if self.deep_sleep_threshold == 0 {
            return Err(SystemError::ConfigInvalid);
        }
        if self.active_threshold == 0 {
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
