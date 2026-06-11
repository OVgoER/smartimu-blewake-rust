//! Device state types

use core::fmt;

/// Node state machine states
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum NodeState {
    /// Deep sleep state, lowest power consumption
    DeepSleep = 0,
    /// Waking up from motion interrupt
    Waking = 1,
    /// Link standby, ready to connect
    LinkStandby = 2,
    /// Reporting, actively sending telemetry
    Reporting = 3,
    /// Applying configuration update
    ApplyingConfig = 4,
    /// Fault state, requires intervention
    Fault = 5,
}

impl NodeState {
    pub fn as_u8(&self) -> u8 {
        *self as u8
    }

    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::DeepSleep),
            1 => Some(Self::Waking),
            2 => Some(Self::LinkStandby),
            3 => Some(Self::Reporting),
            4 => Some(Self::ApplyingConfig),
            5 => Some(Self::Fault),
            _ => None,
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Waking | Self::LinkStandby | Self::Reporting | Self::ApplyingConfig
        )
    }

    pub fn can_sleep(&self) -> bool {
        matches!(self, Self::DeepSleep)
    }
}

impl fmt::Display for NodeState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeepSleep => write!(f, "DeepSleep"),
            Self::Waking => write!(f, "Waking"),
            Self::LinkStandby => write!(f, "LinkStandby"),
            Self::Reporting => write!(f, "Reporting"),
            Self::ApplyingConfig => write!(f, "ApplyingConfig"),
            Self::Fault => write!(f, "Fault"),
        }
    }
}

impl Default for NodeState {
    fn default() -> Self {
        Self::DeepSleep
    }
}

/// Connection state for link
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ConnectionState {
    /// Not connected, not advertising
    Disconnected = 0,
    /// Advertising / scanning
    Advertising = 1,
    /// Connecting / connecting
    Connecting = 2,
    /// Connected
    Connected = 3,
    /// Connected but data not fresh
    Stale = 4,
}

impl ConnectionState {
    pub fn as_u8(&self) -> u8 {
        *self as u8
    }

    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected | Self::Stale)
    }
}

impl Default for ConnectionState {
    fn default() -> Self {
        Self::Disconnected
    }
}

impl fmt::Display for ConnectionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disconnected => write!(f, "Disconnected"),
            Self::Advertising => write!(f, "Advertising"),
            Self::Connecting => write!(f, "Connecting"),
            Self::Connected => write!(f, "Connected"),
            Self::Stale => write!(f, "Stale"),
        }
    }
}

/// Wake reason - why the device woke up
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum WakeReason {
    /// Power on / cold boot
    PowerOn = 0,
    /// Woke up from motion detection
    MotionDetected = 1,
    /// Woke up from RTC timer
    RtcTimer = 2,
    /// Woke up from BLE event
    BleEvent = 3,
    /// Woke up from button press
    ButtonPress = 4,
    /// Woke up from external interrupt
    ExternalInterrupt = 5,
    /// Unknown wake reason
    Unknown = 255,
}

impl WakeReason {
    pub fn as_u8(&self) -> u8 {
        *self as u8
    }
}

impl fmt::Display for WakeReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PowerOn => write!(f, "PowerOn"),
            Self::MotionDetected => write!(f, "MotionDetected"),
            Self::RtcTimer => write!(f, "RtcTimer"),
            Self::BleEvent => write!(f, "BleEvent"),
            Self::ButtonPress => write!(f, "ButtonPress"),
            Self::ExternalInterrupt => write!(f, "ExternalInterrupt"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

impl Default for WakeReason {
    fn default() -> Self {
        Self::PowerOn
    }
}

/// Power state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PowerState {
    /// Full power, all peripherals active
    Active = 0,
    /// Low power mode, reduced functionality
    LowPower = 1,
    /// Sleep mode, minimal power
    Sleep = 2,
    /// Deep sleep, RTC only
    DeepSleep = 3,
    /// Power off
    Off = 4,
}

impl PowerState {
    pub fn as_u8(&self) -> u8 {
        *self as u8
    }

    pub fn is_power_saving(&self) -> bool {
        matches!(self, Self::Sleep | Self::DeepSleep)
    }
}

impl fmt::Display for PowerState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Active => write!(f, "Active"),
            Self::LowPower => write!(f, "LowPower"),
            Self::Sleep => write!(f, "Sleep"),
            Self::DeepSleep => write!(f, "DeepSleep"),
            Self::Off => write!(f, "Off"),
        }
    }
}

impl Default for PowerState {
    fn default() -> Self {
        Self::Active
    }
}
