use smartimu_domain::{SystemError, SystemState};
use smartimu_ports::MotionSensor;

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

    pub fn calculate_magnitude_squared(accel: [i16; 3]) -> i64 {
        let x = accel[0] as i64;
        let y = accel[1] as i64;
        let z = accel[2] as i64;
        x * x + y * y + z * z
    }

    pub fn check_motion_threshold_fast(
        &mut self,
        threshold_sq_lsb: i64,
    ) -> Result<(bool, [i16; 3]), SystemError> {
        let accel = self.read_accel()?;
        let mag_sq = Self::calculate_magnitude_squared(accel);
        let detected = mag_sq >= threshold_sq_lsb;
        Ok((detected, accel))
    }

    pub fn into_inner(self) -> M {
        self.sensor
    }
}
