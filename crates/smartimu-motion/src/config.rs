//! Motion runtime configuration

/// Runtime motion configuration.
#[derive(Debug, Clone)]
pub struct MotionRuntimeConfig {
    /// Motion threshold in G
    pub threshold_g: f32,
    /// Pre-computed threshold squared in LSB^2
    pub threshold_sq_lsb: i64,
    /// Motion duration in samples. Fractional values are allowed; detection is
    /// evaluated when the discrete sample counter reaches this threshold.
    pub duration_samples: f32,
    /// Sample rate in Hz
    pub sample_rate_hz: u16,
    /// Filter enabled
    pub filter_enabled: bool,
    /// Filter cutoff frequency in Hz
    pub filter_cutoff_hz: f32,
}

impl MotionRuntimeConfig {
    /// Create from explicit runtime parameters.
    pub fn new(
        threshold_g: f32,
        duration_samples: f32,
        sample_rate_hz: u16,
        filter_enabled: bool,
        filter_cutoff_hz: f32,
    ) -> Self {
        let threshold_sq_lsb = Self::compute_threshold_sq_lsb(threshold_g);
        Self {
            threshold_g,
            threshold_sq_lsb,
            duration_samples,
            sample_rate_hz,
            filter_enabled,
            filter_cutoff_hz,
        }
    }

    /// Compute threshold squared in LSB^2
    /// MPU6050 default +-2G range: 16384 LSB = 1G
    fn compute_threshold_sq_lsb(threshold_g: f32) -> i64 {
        const ACCEL_LSB_PER_G: i64 = 16384;
        let threshold_lsb = threshold_g * ACCEL_LSB_PER_G as f32;
        let threshold_lsb_i64 = threshold_lsb as i64;
        threshold_lsb_i64 * threshold_lsb_i64
    }

    /// Get sample interval in ms
    pub fn sample_interval_ms(&self) -> u32 {
        1000 / self.sample_rate_hz as u32
    }
}

/// Motion detection result
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionResult {
    /// Motion detected and verified
    Detected,
    /// Motion detected but not yet verified
    ThresholdBreached,
    /// No motion detected
    None,
}

#[cfg(test)]
mod tests {
    use super::MotionRuntimeConfig;

    #[test]
    fn computes_threshold_square_from_g() {
        let cfg = MotionRuntimeConfig::new(1.0, 3.0, 100, true, 5.0);
        assert_eq!(cfg.threshold_sq_lsb, 16384i64 * 16384i64);
    }

    #[test]
    fn computes_sample_interval_from_rate() {
        let cfg = MotionRuntimeConfig::new(1.2, 4.0, 200, false, 0.0);
        assert_eq!(cfg.sample_interval_ms(), 5);
    }
}
