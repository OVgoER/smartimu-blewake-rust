//! MPU6050 Driver Implementation

use embedded_hal::i2c::I2c;
use smartimu_core::ImuSample;

use crate::registers::*;

/// MPU6050 driver error
#[derive(Debug, Clone, Copy)]
pub enum Error {
    /// I2C error
    I2c,
    /// Device not found
    NotFound,
    /// Invalid configuration
    InvalidConfig,
    /// Communication timeout
    Timeout,
}

/// MPU6050 configuration
#[derive(Debug, Clone)]
pub struct Config {
    /// Accelerometer full-scale range
    pub accel_range: AccelRange,
    /// Gyroscope full-scale range
    pub gyro_range: GyroRange,
    /// Digital low-pass filter
    pub dlpf: DlpfConfig,
    /// Sample rate divider (sample_rate = 8kHz / (1 + divider))
    pub sample_rate_div: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            accel_range: AccelRange::Range2G,
            gyro_range: GyroRange::Range250,
            dlpf: DlpfConfig::Bandwidth44,
            sample_rate_div: 79, // 8kHz / 80 = 100Hz
        }
    }
}

/// MPU6050 driver instance
pub struct Mpu6050<I2C> {
    i2c: I2C,
    config: Config,
    addr: u8,
}

impl<I2C> Mpu6050<I2C>
where
    I2C: I2c,
{
    /// Create new MPU6050 instance
    pub fn new(i2c: I2C) -> Self {
        Self {
            i2c,
            config: Config::default(),
            addr: I2C_ADDR,
        }
    }

    /// Create with custom address
    pub fn new_with_addr(i2c: I2C, addr: u8) -> Self {
        Self {
            i2c,
            config: Config::default(),
            addr,
        }
    }

    /// Get configuration
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Check if device is present
    pub fn test_connection(&mut self) -> Result<bool, Error> {
        let result: Result<u8, _> = self.read_register(reg::WHO_AM_I);
        match result {
            Ok(who_am_i) => Ok(who_am_i == I2C_ADDR),
            Err(_) => Err(Error::I2c),
        }
    }

    /// Initialize the device
    pub fn init(&mut self) -> Result<(), Error> {
        // Wake up device
        self.write_register(reg::PWR_MGMT_1, 0x00)
            .map_err(|_| Error::I2c)?;

        // Configure sample rate
        self.write_register(reg::SMPLRT_DIV, self.config.sample_rate_div)
            .map_err(|_| Error::I2c)?;

        // Configure DLPF
        self.write_register(reg::CONFIG, self.config.dlpf.bits())
            .map_err(|_| Error::I2c)?;

        // Configure accelerometer
        self.write_register(reg::ACCEL_CONFIG, self.config.accel_range.bits())
            .map_err(|_| Error::I2c)?;

        // Configure gyroscope
        self.write_register(reg::GYRO_CONFIG, self.config.gyro_range.bits())
            .map_err(|_| Error::I2c)?;

        // Clear any pending interrupts
        let _: Result<u8, _> = self.read_register(reg::INT_STATUS);

        Ok(())
    }

    /// Configure accelerometer range
    pub fn set_accel_range(&mut self, range: AccelRange) -> Result<(), Error> {
        self.config.accel_range = range;
        self.write_register(reg::ACCEL_CONFIG, range.bits())
            .map_err(|_| Error::I2c)?;
        Ok(())
    }

    /// Configure gyroscope range
    pub fn set_gyro_range(&mut self, range: GyroRange) -> Result<(), Error> {
        self.config.gyro_range = range;
        self.write_register(reg::GYRO_CONFIG, range.bits())
            .map_err(|_| Error::I2c)?;
        Ok(())
    }

    /// Configure sample rate
    pub fn set_sample_rate(&mut self, hz: u16) -> Result<(), Error> {
        // Calculate divider: 8kHz / hz - 1
        let divider = (8000 / hz as u32).saturating_sub(1) as u8;
        self.config.sample_rate_div = divider;
        self.write_register(reg::SMPLRT_DIV, divider)
            .map_err(|_| Error::I2c)?;
        Ok(())
    }

    /// Enable motion interrupt
    pub fn enable_motion_interrupt(&mut self, threshold: u8) -> Result<(), Error> {
        self.write_register(reg::INT_ENABLE, 0x00)
            .map_err(|_| Error::I2c)?;
        let _: Result<u8, _> = self.read_register(reg::INT_STATUS);

        // Enable the accelerometer high-pass path used by the MPU6050 motion
        // detector while preserving the configured full-scale range.
        self.write_register(reg::ACCEL_CONFIG, self.config.accel_range.bits() | 0x01)
            .map_err(|_| Error::I2c)?;

        // 1 WOM LSB is about 31.25mg in the default +/-2G accelerometer range.
        self.write_register(reg::MOT_THR, threshold.max(1))
            .map_err(|_| Error::I2c)?;

        // Keep hardware WOM duration short; firmware debounces with
        // motion_duration_samples, including fractional values.
        self.write_register(reg::MOT_DUR, 0x01)
            .map_err(|_| Error::I2c)?;

        // Active-high, push-pull, latched until INT_STATUS is read.
        self.write_register(reg::INT_PIN_CFG, 0x20)
            .map_err(|_| Error::I2c)?;

        self.write_register(reg::MOT_DETECT_CTRL, 0x15)
            .map_err(|_| Error::I2c)?;

        self.write_register(reg::INT_ENABLE, 0x40)
            .map_err(|_| Error::I2c)?;

        Ok(())
    }

    #[cfg(any())]
    fn _old_enable_motion_interrupt_unreachable(&mut self, threshold: u8) -> Result<(), Error> {
        // Set motion detection threshold (in LSB, ~1 LSB = 32mg for ±2G range)
        self.write_register(0x1F, threshold)
            .map_err(|_| Error::I2c)?;

        // Motion duration counter: number of consecutive samples above threshold
        self.write_register(0x20, 0x01).map_err(|_| Error::I2c)?;

        // Configure interrupt pin: active-high, push-pull, latch until read
        // Register 0x37 = INT_PIN_CFG
        self.write_register(0x37, 0x20).map_err(|_| Error::I2c)?;

        // Enable motion interrupt (bit 6)
        self.write_register(reg::INT_ENABLE, 0x40)
            .map_err(|_| Error::I2c)?;

        Ok(())
    }

    /// Disable motion interrupt
    pub fn disable_motion_interrupt(&mut self) -> Result<(), Error> {
        self.write_register(reg::INT_ENABLE, 0x00)
            .map_err(|_| Error::I2c)?;
        Ok(())
    }

    /// Read interrupt status
    pub fn get_interrupt_status(&mut self) -> Result<IntStatus, Error> {
        let status = self
            .read_register(reg::INT_STATUS)
            .map_err(|_| Error::I2c)?;
        Ok(IntStatus::from_register(status))
    }

    /// Check if motion interrupt is triggered
    pub fn is_motion_detected(&mut self) -> Result<bool, Error> {
        let status = self.get_interrupt_status()?;
        Ok(status.motion)
    }

    /// Read accelerometer and temperature data
    pub fn read_accel_temp(&mut self) -> Result<AccelTempData, Error> {
        let mut buf = [0u8; 8];
        self.read_bytes(reg::ACCEL_XOUT_H, &mut buf)
            .map_err(|_| Error::I2c)?;

        let accel_x = i16::from_be_bytes([buf[0], buf[1]]);
        let accel_y = i16::from_be_bytes([buf[2], buf[3]]);
        let accel_z = i16::from_be_bytes([buf[4], buf[5]]);
        let temp = i16::from_be_bytes([buf[6], buf[7]]);

        Ok(AccelTempData {
            accel_x,
            accel_y,
            accel_z,
            temp_raw: temp,
        })
    }

    /// Read accelerometer data
    pub fn read_accelerometer(&mut self) -> Result<[i16; 3], Error> {
        let data = self.read_accel_temp()?;
        Ok([data.accel_x, data.accel_y, data.accel_z])
    }

    /// Read gyroscope data
    pub fn read_gyroscope(&mut self) -> Result<[i16; 3], Error> {
        let mut buf = [0u8; 6];
        self.read_bytes(reg::GYRO_XOUT_H, &mut buf)
            .map_err(|_| Error::I2c)?;

        let gyro_x = i16::from_be_bytes([buf[0], buf[1]]);
        let gyro_y = i16::from_be_bytes([buf[2], buf[3]]);
        let gyro_z = i16::from_be_bytes([buf[4], buf[5]]);

        Ok([gyro_x, gyro_y, gyro_z])
    }

    /// Read complete IMU sample
    pub fn read_sample(&mut self, timestamp_ms: u32) -> Result<ImuSample, Error> {
        let accel = self.read_accelerometer()?;
        let temp_data = self.read_accel_temp()?;

        // Temperature: 36.53°C + value/340
        let temperature = (temp_data.temp_raw as f32 / 340.0 + 36.53) as i8;

        Ok(ImuSample {
            timestamp_ms,
            accel_x: accel[0],
            accel_y: accel[1],
            accel_z: accel[2],
            temperature,
        })
    }

    /// Reset device
    pub fn reset(&mut self) -> Result<(), Error> {
        // Set reset bit
        self.write_register(reg::PWR_MGMT_1, 0x80)
            .map_err(|_| Error::I2c)?;
        Ok(())
    }

    /// Put device to sleep
    pub fn sleep(&mut self) -> Result<(), Error> {
        self.write_register(reg::PWR_MGMT_1, 0x40)
            .map_err(|_| Error::I2c)?;
        Ok(())
    }

    /// Wake device from sleep
    pub fn wake(&mut self) -> Result<(), Error> {
        self.write_register(reg::PWR_MGMT_1, 0x00)
            .map_err(|_| Error::I2c)?;
        Ok(())
    }

    /// Fast resume after deep sleep (minimal re-init)
    pub fn resume_after_deep_sleep(&mut self) -> Result<(), Error> {
        // Device should already be in low-power state
        // Wake up and re-enable sensors
        self.wake()?;
        Ok(())
    }

    /// Prepare the IMU for wake-on-motion while the MCU is in deep sleep.
    ///
    /// This keeps the accelerometer motion interrupt armed and moves the device
    /// into a conservative accel-only cycle mode so it can wake the host while
    /// using less power than the normal fully-active configuration.
    pub fn prepare_for_deep_sleep(&mut self, wom_threshold_lsb: u8) -> Result<(), Error> {
        self.enable_motion_interrupt(wom_threshold_lsb)?;

        // Disable the gyros while sleeping. This keeps the accelerometer path
        // active for wake-on-motion without paying the full gyro power cost.
        self.write_register(reg::PWR_MGMT_2, 0xC7)
            .map_err(|_| Error::I2c)?;

        // Enable low-power cycle mode. The device periodically wakes the accel
        // front-end, checks motion, and re-asserts INT when the threshold is crossed.
        self.write_register(reg::PWR_MGMT_1, 0x20)
            .map_err(|_| Error::I2c)?;

        Ok(())
    }

    // ===== Private helper methods =====

    fn read_register(&mut self, reg: u8) -> Result<u8, I2C::Error> {
        let mut buf = [0u8; 1];
        self.i2c.write_read(self.addr, &[reg], &mut buf)?;
        Ok(buf[0])
    }

    fn write_register(&mut self, reg: u8, value: u8) -> Result<(), I2C::Error> {
        self.i2c.write(self.addr, &[reg, value])
    }

    fn read_bytes(&mut self, start_reg: u8, buf: &mut [u8]) -> Result<(), I2C::Error> {
        self.i2c.write_read(self.addr, &[start_reg], buf)
    }
}

/// Accelerometer and temperature data
#[derive(Debug, Default)]
pub struct AccelTempData {
    pub accel_x: i16,
    pub accel_y: i16,
    pub accel_z: i16,
    pub temp_raw: i16,
}
