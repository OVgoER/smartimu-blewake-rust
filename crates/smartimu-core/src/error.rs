//! Device error types

use core::fmt;

/// Device error codes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DeviceErrorCode {
    NoError = 0x00,
    /// I2C initialization failed
    I2cInitFailed = 0x01,
    /// I2C communication timeout
    I2cTimeout = 0x02,
    /// I2C communication failed
    I2cCommunicationFailed = 0x03,
    /// IMU sensor not found
    ImuNotFound = 0x04,
    /// BLE initialization failed
    BleInitFailed = 0x05,
    /// Storage initialization failed
    StorageInitFailed = 0x06,
    /// Configuration invalid
    ConfigInvalid = 0x07,
    /// Memory allocation failed
    OutOfMemory = 0x08,
    /// Interrupt configuration failed
    InterruptConfigFailed = 0x09,
    /// Power management failed
    PowerManagementFailed = 0x0A,
    /// Link/connection failed
    LinkFailed = 0x0B,
    /// Link disconnected unexpectedly
    LinkDisconnected = 0x0C,
    /// Protocol version mismatch
    ProtocolMismatch = 0x0D,
    /// Validation failed
    ValidationFailed = 0x0E,
    /// Operation timeout
    Timeout = 0x0F,
    /// Not supported
    NotSupported = 0x10,
    /// Illegal state
    IllegalState = 0x11,
}

impl DeviceErrorCode {
    pub fn as_u8(&self) -> u8 {
        *self as u8
    }

    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0x00 => Some(Self::NoError),
            0x01 => Some(Self::I2cInitFailed),
            0x02 => Some(Self::I2cTimeout),
            0x03 => Some(Self::I2cCommunicationFailed),
            0x04 => Some(Self::ImuNotFound),
            0x05 => Some(Self::BleInitFailed),
            0x06 => Some(Self::StorageInitFailed),
            0x07 => Some(Self::ConfigInvalid),
            0x08 => Some(Self::OutOfMemory),
            0x09 => Some(Self::InterruptConfigFailed),
            0x0A => Some(Self::PowerManagementFailed),
            0x0B => Some(Self::LinkFailed),
            0x0C => Some(Self::LinkDisconnected),
            0x0D => Some(Self::ProtocolMismatch),
            0x0E => Some(Self::ValidationFailed),
            0x0F => Some(Self::Timeout),
            0x10 => Some(Self::NotSupported),
            0x11 => Some(Self::IllegalState),
            _ => None,
        }
    }
}

impl fmt::Display for DeviceErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoError => write!(f, "No error"),
            Self::I2cInitFailed => write!(f, "I2C initialization failed"),
            Self::I2cTimeout => write!(f, "I2C timeout"),
            Self::I2cCommunicationFailed => write!(f, "I2C communication failed"),
            Self::ImuNotFound => write!(f, "IMU sensor not found"),
            Self::BleInitFailed => write!(f, "BLE initialization failed"),
            Self::StorageInitFailed => write!(f, "Storage initialization failed"),
            Self::ConfigInvalid => write!(f, "Configuration invalid"),
            Self::OutOfMemory => write!(f, "Out of memory"),
            Self::InterruptConfigFailed => write!(f, "Interrupt configuration failed"),
            Self::PowerManagementFailed => write!(f, "Power management failed"),
            Self::LinkFailed => write!(f, "Link failed"),
            Self::LinkDisconnected => write!(f, "Link disconnected"),
            Self::ProtocolMismatch => write!(f, "Protocol version mismatch"),
            Self::ValidationFailed => write!(f, "Validation failed"),
            Self::Timeout => write!(f, "Operation timeout"),
            Self::NotSupported => write!(f, "Operation not supported"),
            Self::IllegalState => write!(f, "Illegal state"),
        }
    }
}

/// Device error with optional context
#[derive(Debug, Clone, Copy)]
pub struct DeviceError {
    pub code: DeviceErrorCode,
    pub context: Option<u16>,
}

impl DeviceError {
    pub const fn new(code: DeviceErrorCode) -> Self {
        Self {
            code,
            context: None,
        }
    }

    pub const fn with_context(code: DeviceErrorCode, context: u16) -> Self {
        Self {
            code,
            context: Some(context),
        }
    }

    pub fn code(&self) -> DeviceErrorCode {
        self.code
    }
}

impl From<DeviceErrorCode> for DeviceError {
    fn from(code: DeviceErrorCode) -> Self {
        Self::new(code)
    }
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code)?;
        if let Some(ctx) = self.context {
            write!(f, " (context: {})", ctx)?;
        }
        Ok(())
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for DeviceError {
    fn format(&self, f: defmt::Formatter<'_>) {
        defmt::write!(f, "{}", self)
    }
}
