//! Motion detector implementation

use smartimu_core::{DeviceError, ImuSample};

use crate::config::{MotionResult, MotionRuntimeConfig};

/// Motion detector error
#[derive(Debug)]
pub enum Error {
    /// Sensor error
    SensorError,
    /// Not initialized
    NotInitialized,
    /// Invalid configuration
    InvalidConfig,
}

impl From<Error> for DeviceError {
    fn from(e: Error) -> Self {
        use smartimu_core::DeviceErrorCode;
        let code = match e {
            Error::SensorError => DeviceErrorCode::I2cCommunicationFailed,
            Error::NotInitialized => DeviceErrorCode::IllegalState,
            Error::InvalidConfig => DeviceErrorCode::ConfigInvalid,
        };
        DeviceError::new(code)
    }
}

/// Motion event
#[derive(Debug, Clone, Copy)]
pub enum MotionEvent {
    /// Motion wake detected (verified)
    WakeDetected,
    /// Motion threshold breached (not yet verified)
    ThresholdBreached,
    /// Motion cleared
    MotionCleared,
}

/// Motion detector state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectorState {
    /// Idle, monitoring for motion
    Idle,
    /// Motion threshold breached, waiting for verification
    Detecting,
    /// Motion verified, event emitted
    Verified,
}

/// Motion detector
pub struct MotionDetector {
    config: Option<MotionRuntimeConfig>,
    state: DetectorState,
    consecutive_samples: f32,
}

impl MotionDetector {
    /// Create new detector
    pub fn new() -> Self {
        Self {
            config: None,
            state: DetectorState::Idle,
            consecutive_samples: 0.0,
        }
    }

    /// Apply configuration
    pub fn apply_config(&mut self, config: MotionRuntimeConfig) {
        self.config = Some(config);
        self.state = DetectorState::Idle;
        self.consecutive_samples = 0.0;
    }

    /// Check if motion is detected from hardware interrupt
    pub fn check_hw_interrupt(&mut self, has_interrupt: bool) -> Option<MotionEvent> {
        if !has_interrupt {
            return None;
        }

        Some(MotionEvent::ThresholdBreached)
    }

    /// Analyze motion from IMU sample
    pub fn analyze_sample(&mut self, sample: &ImuSample) -> MotionResult {
        let config = match &self.config {
            Some(c) => c,
            None => return MotionResult::None,
        };

        // Calculate magnitude squared
        let mag_sq = sample.magnitude_squared();

        // Check against threshold
        if mag_sq >= config.threshold_sq_lsb {
            self.consecutive_samples =
                (self.consecutive_samples + 1.0).min(config.duration_samples);

            // Check if duration threshold met
            if self.consecutive_samples >= config.duration_samples {
                self.state = DetectorState::Verified;
                MotionResult::Detected
            } else {
                self.state = DetectorState::Detecting;
                MotionResult::ThresholdBreached
            }
        } else {
            // Reset counter
            self.consecutive_samples = 0.0;
            self.state = DetectorState::Idle;
            MotionResult::None
        }
    }

    /// Verify motion from acceleration values directly
    pub fn verify_motion(&mut self, accel: [i16; 3]) -> MotionResult {
        let x = accel[0] as i64;
        let y = accel[1] as i64;
        let z = accel[2] as i64;
        let mag_sq = x * x + y * y + z * z;

        let config = match &self.config {
            Some(c) => c,
            None => return MotionResult::None,
        };

        if mag_sq >= config.threshold_sq_lsb {
            self.consecutive_samples =
                (self.consecutive_samples + 1.0).min(config.duration_samples);

            if self.consecutive_samples >= config.duration_samples {
                self.state = DetectorState::Verified;
                MotionResult::Detected
            } else {
                self.state = DetectorState::Detecting;
                MotionResult::ThresholdBreached
            }
        } else {
            self.consecutive_samples = 0.0;
            self.state = DetectorState::Idle;
            MotionResult::None
        }
    }

    /// Get current state
    pub fn state(&self) -> DetectorState {
        self.state
    }

    /// Reset detector
    pub fn reset(&mut self) {
        self.state = DetectorState::Idle;
        self.consecutive_samples = 0.0;
    }

    /// Check if configured
    pub fn is_configured(&self) -> bool {
        self.config.is_some()
    }
}

impl Default for MotionDetector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use smartimu_core::ImuSample;

    use super::*;

    fn motion_sample() -> ImuSample {
        ImuSample {
            timestamp_ms: 0,
            accel_x: 0,
            accel_y: 20_000,
            accel_z: 0,
            temperature: 25,
        }
    }

    #[test]
    fn sustained_motion_does_not_overflow_analyze_sample_counter() {
        let mut detector = MotionDetector::new();
        detector.apply_config(MotionRuntimeConfig::new(0.5, 3.0, 100, true, 5.0));

        for _ in 0..300 {
            let result = detector.analyze_sample(&motion_sample());
            assert!(matches!(
                result,
                MotionResult::ThresholdBreached | MotionResult::Detected
            ));
        }

        assert_eq!(detector.state(), DetectorState::Verified);
    }

    #[test]
    fn sustained_motion_does_not_overflow_verify_motion_counter() {
        let mut detector = MotionDetector::new();
        detector.apply_config(MotionRuntimeConfig::new(0.5, 3.0, 100, true, 5.0));

        for _ in 0..300 {
            let result = detector.verify_motion([0, 20_000, 0]);
            assert!(matches!(
                result,
                MotionResult::ThresholdBreached | MotionResult::Detected
            ));
        }

        assert_eq!(detector.state(), DetectorState::Verified);
    }

    #[test]
    fn fractional_duration_detects_on_next_discrete_sample() {
        let mut detector = MotionDetector::new();
        detector.apply_config(MotionRuntimeConfig::new(0.5, 1.5, 100, true, 5.0));

        assert_eq!(
            detector.analyze_sample(&motion_sample()),
            MotionResult::ThresholdBreached
        );
        assert_eq!(
            detector.analyze_sample(&motion_sample()),
            MotionResult::Detected
        );
    }
}
