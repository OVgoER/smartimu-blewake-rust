use smartimu_domain::{SystemError, SystemState};
use smartimu_ports::MotionSensor;

// MPU6050 I2C
pub const MPU6050_ADDR: u8 = 0x68;

const REG_WHO_AM_I: u8 = 0x75;
const REG_PWR_MGMT_1: u8 = 0x6B;
const REG_PWR_MGMT_2: u8 = 0x6C;
const REG_ACCEL_CONFIG: u8 = 0x1C;
const REG_MOT_THR: u8 = 0x1F;
const REG_MOT_DUR: u8 = 0x20;
const REG_INT_PIN_CFG: u8 = 0x37;
const REG_INT_ENABLE: u8 = 0x38;
const REG_INT_STATUS: u8 = 0x3A;
const REG_MOT_DETECT_CTRL: u8 = 0x69;

const DEVICE_ID_EXPECTED: u8 = 0x68;

const ACCEL_CONFIG_4G_DHPF_5HZ: u8 = 0x09;
const INT_PIN_CFG_LOW_LEVEL: u8 = 0x80;
const INT_ENABLE_MOTION: u8 = 0x40;
const MOT_DETECT_CTRL_XYZ: u8 = 0x15;
const PWR_MGMT_2_GYRO_OFF: u8 = 0x07;
const PWR_MGMT_1_TEMP_OFF: u8 = 0x08;

const HW_DEEP_SLEEP_MOT_THR_LSB: u8 = 54;
const HW_ACTIVE_MOT_THR_LSB: u8 = 20;
const MOTION_DURATION_MS: u8 = 15;

/// Minimal MPU6050 driver for motion threshold + interrupt status.
pub struct Mpu6050<I2C> {
    i2c: I2C,
    addr: u8,
    initialized: bool,
}

impl<I2C> Mpu6050<I2C> {
    pub fn new(i2c: I2C) -> Self {
        Self {
            i2c,
            addr: MPU6050_ADDR,
            initialized: false,
        }
    }

    pub fn init(&mut self) -> Result<(), SystemError>
    where
        I2C: embedded_hal::i2c::I2c,
    {
        let who = self.read_u8(REG_WHO_AM_I)?;
        if who != DEVICE_ID_EXPECTED {
            return Err(SystemError::Mpu6050NotFound);
        }

        self.write_u8(REG_PWR_MGMT_1, 0x00)?;
        self.write_u8(REG_ACCEL_CONFIG, ACCEL_CONFIG_4G_DHPF_5HZ)?;
        self.write_u8(REG_PWR_MGMT_2, PWR_MGMT_2_GYRO_OFF)?;
        self.write_u8(REG_PWR_MGMT_1, PWR_MGMT_1_TEMP_OFF)?;

        self.write_u8(REG_MOT_THR, HW_DEEP_SLEEP_MOT_THR_LSB)?;
        self.write_u8(REG_MOT_DUR, MOTION_DURATION_MS)?;
        self.write_u8(REG_INT_PIN_CFG, INT_PIN_CFG_LOW_LEVEL)?;
        self.write_u8(REG_MOT_DETECT_CTRL, MOT_DETECT_CTRL_XYZ)?;
        self.write_u8(REG_INT_ENABLE, INT_ENABLE_MOTION)?;

        self.initialized = true;
        Ok(())
    }

    fn write_u8(&mut self, reg: u8, value: u8) -> Result<(), SystemError>
    where
        I2C: embedded_hal::i2c::I2c,
    {
        self.i2c
            .write(self.addr, &[reg, value])
            .map_err(|_| SystemError::I2cCommunicationFailed)
    }

    fn read_u8(&mut self, reg: u8) -> Result<u8, SystemError>
    where
        I2C: embedded_hal::i2c::I2c,
    {
        let mut out = [0u8; 1];
        self.i2c
            .write_read(self.addr, &[reg], &mut out)
            .map_err(|_| SystemError::I2cCommunicationFailed)?;
        Ok(out[0])
    }

    fn read_many(&mut self, reg: u8, out: &mut [u8]) -> Result<(), SystemError>
    where
        I2C: embedded_hal::i2c::I2c,
    {
        self.i2c
            .write_read(self.addr, &[reg], out)
            .map_err(|_| SystemError::I2cCommunicationFailed)
    }
}

impl<I2C> MotionSensor for Mpu6050<I2C>
where
    I2C: embedded_hal::i2c::I2c,
{
    fn set_threshold_for_state(&mut self, state: SystemState) -> Result<(), SystemError> {
        let thr = match state {
            SystemState::DeepSleep => HW_DEEP_SLEEP_MOT_THR_LSB,
            SystemState::Active | SystemState::Connected => HW_ACTIVE_MOT_THR_LSB,
            _ => return Err(SystemError::ConfigInvalid),
        };
        self.write_u8(REG_MOT_THR, thr)
    }

    fn is_motion_detected(&mut self) -> Result<bool, SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }
        let status = self.read_u8(REG_INT_STATUS)?;
        Ok((status & 0x40) != 0)
    }

    fn clear_motion_interrupt(&mut self) -> Result<(), SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }
        let _ = self.read_u8(REG_INT_STATUS)?;
        Ok(())
    }

    fn read_accel(&mut self) -> Result<[i16; 3], SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }

        let mut raw = [0u8; 6];
        self.read_many(0x3B, &mut raw)?;

        let x = i16::from_be_bytes([raw[0], raw[1]]);
        let y = i16::from_be_bytes([raw[2], raw[3]]);
        let z = i16::from_be_bytes([raw[4], raw[5]]);
        Ok([x, y, z])
    }
}
