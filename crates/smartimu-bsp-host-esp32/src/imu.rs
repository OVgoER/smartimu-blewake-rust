//! Host IMU wrapper.

use embedded_hal::i2c::I2c;
use smartimu_core::{DeviceError, DeviceErrorCode, ImuSample};
use smartimu_driver_mpu6050::{Error as MpuError, Mpu6050};

/// Host-side IMU wrapper using the shared MPU6050 driver.
pub struct HostImu<I2C> {
    driver: Mpu6050<I2C>,
}

impl<I2C> HostImu<I2C>
where
    I2C: I2c,
{
    /// Create a new host IMU wrapper.
    pub fn new(i2c: I2C) -> Self {
        Self {
            driver: Mpu6050::new(i2c),
        }
    }

    /// Initialize the IMU.
    pub fn init(&mut self) -> Result<(), DeviceError> {
        self.driver.init().map_err(map_driver_error)
    }

    /// Resume quickly after standby / wake.
    pub fn resume_after_wake(&mut self) -> Result<(), DeviceError> {
        self.driver
            .resume_after_deep_sleep()
            .map_err(map_driver_error)
    }

    /// Read a sample with an external timestamp.
    pub fn read_sample(&mut self, timestamp_ms: u32) -> Result<ImuSample, DeviceError> {
        self.driver
            .read_sample(timestamp_ms)
            .map_err(map_driver_error)
    }

    /// Access the underlying driver.
    pub fn driver_mut(&mut self) -> &mut Mpu6050<I2C> {
        &mut self.driver
    }
}

fn map_driver_error(error: MpuError) -> DeviceError {
    let code = match error {
        MpuError::I2c => DeviceErrorCode::I2cCommunicationFailed,
        MpuError::NotFound => DeviceErrorCode::ImuNotFound,
        MpuError::InvalidConfig => DeviceErrorCode::ConfigInvalid,
        MpuError::Timeout => DeviceErrorCode::Timeout,
    };

    DeviceError::new(code)
}
