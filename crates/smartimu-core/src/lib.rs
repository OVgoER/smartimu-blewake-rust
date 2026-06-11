//! SmartIMU Core Types
//!
//! Provides cross-component shared stable basic types.
//! Does not carry large configuration objects, board-level implementations,
//! or runtime platform encapsulation.

#![no_std]

mod action_queue;
mod error;
mod event;
mod state;

pub use action_queue::ActionQueue;
pub use error::{DeviceError, DeviceErrorCode};
pub use event::{DeviceEvent, HostEvent, NodeEvent};
pub use state::{ConnectionState, NodeState, PowerState, WakeReason};

/// Protocol version for compatibility checking
pub const PROTOCOL_VERSION: u8 = 1;

/// Firmware version major.minor.patch
pub struct FirmwareVersion {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

impl FirmwareVersion {
    pub const fn new(major: u8, minor: u8, patch: u8) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }
}

/// Device capabilities bitflags
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities(u8);

impl Capabilities {
    pub const NONE: Self = Self(0);
    pub const MOTION_WAKE: Self = Self(1 << 0);
    pub const BLE_PERIPHERAL: Self = Self(1 << 1);
    pub const BLE_CENTRAL: Self = Self(1 << 2);
    pub const LOCAL_IMU: Self = Self(1 << 3);
    pub const SERVO_CONTROL: Self = Self(1 << 4);
    pub const BATTERY_MONITOR: Self = Self(1 << 5);

    pub fn new(bits: u8) -> Self {
        Self(bits)
    }

    pub fn bits(&self) -> u8 {
        self.0
    }

    pub fn contains(&self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

impl core::ops::BitOr for Capabilities {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl core::ops::BitOrAssign for Capabilities {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// Timestamp in milliseconds since system boot
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Timestamp(pub u64);

impl Timestamp {
    pub const ZERO: Self = Self(0);

    pub fn ms(&self) -> u64 {
        self.0
    }

    pub const fn from_ms(ms: u64) -> Self {
        Self(ms)
    }

    pub fn checked_add(self, ms: u64) -> Option<Self> {
        self.0.checked_add(ms).map(Self)
    }

    pub fn checked_sub(self, other: Self) -> Option<u64> {
        self.0.checked_sub(other.0)
    }
}

/// Duration in milliseconds
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DurationMs(pub u32);

impl DurationMs {
    pub const ZERO: Self = Self(0);

    pub const fn from_millis(ms: u32) -> Self {
        Self(ms)
    }

    pub const fn from_secs(s: u32) -> Self {
        Self(s * 1000)
    }

    pub fn as_millis(&self) -> u32 {
        self.0
    }

    pub fn as_secs(&self) -> u32 {
        self.0 / 1000
    }
}

/// Device role in the system
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DeviceRole {
    /// Gimbal node (sensor + wake)
    Node = 0,
    /// Host controller
    Host = 1,
    /// PC simulation host
    HostPcSim = 2,
}

/// Imu sample data
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[repr(C, packed)]
pub struct ImuSample {
    /// Timestamp in ms
    pub timestamp_ms: u32,
    /// Accelerometer X (LSB)
    pub accel_x: i16,
    /// Accelerometer Y (LSB)
    pub accel_y: i16,
    /// Accelerometer Z (LSB)
    pub accel_z: i16,
    /// Temperature in Celsius
    pub temperature: i8,
}

impl ImuSample {
    /// Calculate magnitude squared in LSB^2
    pub fn magnitude_squared(&self) -> i64 {
        let x = self.accel_x as i64;
        let y = self.accel_y as i64;
        let z = self.accel_z as i64;
        x * x + y * y + z * z
    }

    /// Calculate magnitude in G for the current MPU6050 default +-2G range.
    pub fn magnitude_g(&self) -> f32 {
        const ACCEL_LSB_PER_G: f32 = 16384.0;
        let ms = self.magnitude_squared() as f32;
        libm::sqrtf(ms) / ACCEL_LSB_PER_G
    }
}

/// Battery status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BatteryStatus {
    /// Battery level percentage (0-100)
    pub level_percent: u8,
    /// Battery voltage in mV
    pub voltage_mv: u16,
    /// Is charging
    pub is_charging: bool,
    /// Is critical (need to enter power save)
    pub is_critical: bool,
}

impl BatteryStatus {
    pub const CRITICAL_THRESHOLD_MV: u16 = 3000;
    pub const LOW_THRESHOLD_MV: u16 = 3300;
    pub const FULL_THRESHOLD_MV: u16 = 4200;

    pub fn new(level_percent: u8, voltage_mv: u16, is_charging: bool) -> Self {
        let is_critical = voltage_mv < Self::CRITICAL_THRESHOLD_MV;
        Self {
            level_percent: level_percent.min(100),
            voltage_mv,
            is_charging,
            is_critical,
        }
    }
}
