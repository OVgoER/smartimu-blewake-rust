//! MPU6050 Register Definitions

/// MPU6050 I2C Address
pub const I2C_ADDR: u8 = 0x68;

/// Register addresses
pub mod reg {
    // Sample rate divider
    pub const SMPLRT_DIV: u8 = 0x19;

    // Configuration
    pub const CONFIG: u8 = 0x1A;
    pub const GYRO_CONFIG: u8 = 0x1B;
    pub const ACCEL_CONFIG: u8 = 0x1C;
    pub const MOT_THR: u8 = 0x1F;
    pub const MOT_DUR: u8 = 0x20;

    // Interrupt enable
    pub const INT_PIN_CFG: u8 = 0x37;
    pub const INT_ENABLE: u8 = 0x38;

    // Interrupt status
    pub const INT_STATUS: u8 = 0x3A;

    // Accelerometer outputs
    pub const ACCEL_XOUT_H: u8 = 0x3B;
    pub const ACCEL_XOUT_L: u8 = 0x3C;
    pub const ACCEL_YOUT_H: u8 = 0x3D;
    pub const ACCEL_YOUT_L: u8 = 0x3E;
    pub const ACCEL_ZOUT_H: u8 = 0x3F;
    pub const ACCEL_ZOUT_L: u8 = 0x40;

    // Temperature output
    pub const TEMP_OUT_H: u8 = 0x41;
    pub const TEMP_OUT_L: u8 = 0x42;

    // Gyroscope outputs
    pub const GYRO_XOUT_H: u8 = 0x43;
    pub const GYRO_XOUT_L: u8 = 0x44;
    pub const GYRO_YOUT_H: u8 = 0x45;
    pub const GYRO_YOUT_L: u8 = 0x46;
    pub const GYRO_ZOUT_H: u8 = 0x47;
    pub const GYRO_ZOUT_L: u8 = 0x48;

    // Signal path reset
    pub const SIGNAL_PATH_RESET: u8 = 0x68;
    pub const MOT_DETECT_CTRL: u8 = 0x69;

    // User control
    pub const USER_CTRL: u8 = 0x6A;

    // Power management
    pub const PWR_MGMT_1: u8 = 0x6B;
    pub const PWR_MGMT_2: u8 = 0x6C;

    // WHO_AM_I
    pub const WHO_AM_I: u8 = 0x75;
}

/// Accelerometer full-scale range
#[derive(Debug, Clone, Copy)]
pub enum AccelRange {
    /// ±2G
    Range2G = 0,
    /// ±4G
    Range4G = 1,
    /// ±8G
    Range8G = 2,
    /// ±16G
    Range16G = 3,
}

impl AccelRange {
    /// Get LSB per G for this range
    pub fn lsb_per_g(&self) -> f32 {
        match self {
            Self::Range2G => 16384.0,
            Self::Range4G => 8192.0,
            Self::Range8G => 4096.0,
            Self::Range16G => 2048.0,
        }
    }

    /// Convert register value
    pub fn from_bits(bits: u8) -> Self {
        match bits & 0x18 {
            0 => Self::Range2G,
            0x08 => Self::Range4G,
            0x10 => Self::Range8G,
            _ => Self::Range16G,
        }
    }

    /// Get register bits
    pub fn bits(&self) -> u8 {
        (self.clone() as u8) << 3
    }
}

/// Gyroscope full-scale range
#[derive(Debug, Clone, Copy)]
pub enum GyroRange {
    /// ±250 °/s
    Range250 = 0,
    /// ±500 °/s
    Range500 = 1,
    /// ±1000 °/s
    Range1000 = 2,
    /// ±2000 °/s
    Range2000 = 3,
}

impl GyroRange {
    /// Get LSB per degree/s for this range
    pub fn lsb_per_dps(&self) -> f32 {
        match self {
            Self::Range250 => 131.0,
            Self::Range500 => 65.5,
            Self::Range1000 => 32.8,
            Self::Range2000 => 16.4,
        }
    }

    /// Convert register value
    pub fn from_bits(bits: u8) -> Self {
        match bits & 0x18 {
            0 => Self::Range250,
            0x08 => Self::Range500,
            0x10 => Self::Range1000,
            _ => Self::Range2000,
        }
    }

    /// Get register bits
    pub fn bits(&self) -> u8 {
        (self.clone() as u8) << 3
    }
}

/// Digital low-pass filter configuration
#[derive(Debug, Clone, Copy)]
pub enum DlpfConfig {
    /// 260Hz bandwidth, 0.96ms delay
    Bandwidth260 = 0,
    /// 184Hz bandwidth, 2.9ms delay
    Bandwidth184 = 1,
    /// 94Hz bandwidth, 3.9ms delay
    Bandwidth94 = 2,
    /// 44Hz bandwidth, 5.9ms delay
    Bandwidth44 = 3,
    /// 21Hz bandwidth, 9.9ms delay
    Bandwidth21 = 4,
    /// 10Hz bandwidth, 17.85ms delay
    Bandwidth10 = 5,
    /// 5Hz bandwidth, 33.48ms delay
    Bandwidth5 = 6,
    /// Reserved
    Reserved = 7,
}

impl DlpfConfig {
    /// Get bandwidth in Hz
    pub fn bandwidth_hz(&self) -> u16 {
        match self {
            Self::Bandwidth260 => 260,
            Self::Bandwidth184 => 184,
            Self::Bandwidth94 => 94,
            Self::Bandwidth44 => 44,
            Self::Bandwidth21 => 21,
            Self::Bandwidth10 => 10,
            Self::Bandwidth5 => 5,
            Self::Reserved => 0,
        }
    }

    /// Get delay in ms (approximate)
    pub fn delay_ms(&self) -> f32 {
        match self {
            Self::Bandwidth260 => 0.96,
            Self::Bandwidth184 => 2.9,
            Self::Bandwidth94 => 3.9,
            Self::Bandwidth44 => 5.9,
            Self::Bandwidth21 => 9.9,
            Self::Bandwidth10 => 17.85,
            Self::Bandwidth5 => 33.48,
            Self::Reserved => 0.0,
        }
    }

    /// Get register bits
    pub fn bits(&self) -> u8 {
        *self as u8
    }
}

/// Interrupt source flags
#[derive(Debug, Clone, Copy, Default)]
pub struct IntStatus {
    /// Data ready
    pub data_ready: bool,
    /// I2C master interrupt
    pub i2c_master: bool,
    /// FIFO overflow interrupt
    pub fifo_overflow: bool,
    /// Motion detection interrupt
    pub motion: bool,
}

impl IntStatus {
    pub fn from_register(value: u8) -> Self {
        Self {
            data_ready: (value & 0x01) != 0,
            i2c_master: (value & 0x08) != 0,
            fifo_overflow: (value & 0x10) != 0,
            motion: (value & 0x40) != 0,
        }
    }
}
