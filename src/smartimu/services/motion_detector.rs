use crate::smartimu::drivers::MotionSensor;
use crate::smartimu::types::{SystemError, SystemState};

/// Motion detector service migrated from `services/motion_detector.c`.
pub struct MotionDetector<M: MotionSensor> {
    sensor: M,
    initialized: bool,
}

impl<M: MotionSensor> MotionDetector<M> {
    pub fn new(sensor: M) -> Self {
        Self {
            sensor,
            initialized: true,
        }
    }

    pub fn set_threshold(&mut self, state: SystemState) -> Result<(), SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }
        self.sensor.set_threshold_for_state(state)
    }

    pub fn is_motion_detected(&mut self) -> Result<bool, SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }
        self.sensor.is_motion_detected()
    }

    pub fn clear_interrupt(&mut self) -> Result<(), SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }
        self.sensor.clear_motion_interrupt()
    }

    pub fn read_accel(&mut self) -> Result<[i16; 3], SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }
        self.sensor.read_accel()
    }

    /// Normalize magnitude LSB to the abstract unit used in the C code.
    pub fn normalize_magnitude_lsb(mag_lsb: f32) -> f32 {
        mag_lsb / 800.0
    }

    pub fn into_inner(self) -> M {
        self.sensor
    }
}
