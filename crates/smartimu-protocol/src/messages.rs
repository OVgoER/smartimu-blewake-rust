//! Protocol message types

use serde::{Deserialize, Serialize};
use smartimu_core::{Capabilities, DeviceErrorCode, NodeState};

/// Link message enumeration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[repr(u8)]
pub enum LinkMessage {
    /// Node hello - first message after node boot
    NodeHello(NodeHello) = 0x01,
    /// Node telemetry - periodic pose/status data
    NodeTelemetry(NodeTelemetry) = 0x02,
    /// Node status - current node state
    NodeStatus(NodeStatus) = 0x03,
    /// Node battery info
    NodeBattery(NodeBattery) = 0x04,
    /// Host request to node
    HostRequest(HostRequest) = 0x10,
    /// Set node configuration patch
    SetNodeConfig(NodeConfigPatch) = 0x11,
    /// Acknowledgment
    Ack(Ack) = 0x20,
    /// Error frame
    Error(LinkError) = 0x21,
}

impl LinkMessage {
    /// Get message type ID
    pub fn msg_type(&self) -> u8 {
        match self {
            Self::NodeHello(_) => 0x01,
            Self::NodeTelemetry(_) => 0x02,
            Self::NodeStatus(_) => 0x03,
            Self::NodeBattery(_) => 0x04,
            Self::HostRequest(_) => 0x10,
            Self::SetNodeConfig(_) => 0x11,
            Self::Ack(_) => 0x20,
            Self::Error(_) => 0x21,
        }
    }
}

/// Node hello message - sent after node boot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeHello {
    /// Node ID (unique identifier)
    pub node_id: u32,
    /// Protocol version
    pub protocol_version: u8,
    /// Firmware version
    pub firmware_version: FirmwareVersionBytes,
    /// Node capabilities
    pub capabilities: u8,
    /// Current node state
    pub state: u8,
}

impl NodeHello {
    pub fn new(
        node_id: u32,
        protocol_version: u8,
        major: u8,
        minor: u8,
        patch: u8,
        capabilities: Capabilities,
        state: NodeState,
    ) -> Self {
        Self {
            node_id,
            protocol_version,
            firmware_version: FirmwareVersionBytes {
                major,
                minor,
                patch,
            },
            capabilities: capabilities.bits(),
            state: state.as_u8(),
        }
    }
}

/// Firmware version as bytes (no_std compatible)
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[repr(C, packed)]
pub struct FirmwareVersionBytes {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

/// Node telemetry - periodic pose data
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeTelemetry {
    /// Timestamp in ms since node boot
    pub timestamp_ms: u32,
    /// Orientation quaternion (x, y, z, w) - if available
    pub orientation: Option<[i16; 4]>,
    /// Acceleration magnitude in 0.01G units
    pub accel_magnitude: u16,
    /// Angular velocity (x, y, z) in deg/s * 100
    pub gyro: Option<[i16; 3]>,
    /// RSSI of last BLE measurement (if applicable)
    pub rssi: Option<i8>,
}

impl NodeTelemetry {
    pub fn new(timestamp_ms: u32) -> Self {
        Self {
            timestamp_ms,
            orientation: None,
            accel_magnitude: 0,
            gyro: None,
            rssi: None,
        }
    }

    pub fn with_orientation(mut self, orientation: [i16; 4]) -> Self {
        self.orientation = Some(orientation);
        self
    }

    pub fn with_accel_magnitude(mut self, magnitude: u16) -> Self {
        self.accel_magnitude = magnitude;
        self
    }

    pub fn with_gyro(mut self, gyro: [i16; 3]) -> Self {
        self.gyro = Some(gyro);
        self
    }
}

/// Node status message
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeStatus {
    /// Current node state
    pub state: u8,
    /// Uptime in seconds
    pub uptime_seconds: u32,
    /// Number of deep sleep cycles
    pub deep_sleep_count: u32,
    /// Number of motion detections
    pub motion_detect_count: u32,
    /// Current profile revision
    pub profile_revision: u32,
    /// Error code if any
    pub error_code: u8,
}

impl NodeStatus {
    pub fn new(
        state: NodeState,
        uptime_seconds: u32,
        deep_sleep_count: u32,
        motion_detect_count: u32,
        profile_revision: u32,
        error_code: DeviceErrorCode,
    ) -> Self {
        Self {
            state: state.as_u8(),
            uptime_seconds,
            deep_sleep_count,
            motion_detect_count,
            profile_revision,
            error_code: error_code.as_u8(),
        }
    }
}

/// Node battery information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeBattery {
    /// Battery level percentage (0-100)
    pub level_percent: u8,
    /// Battery voltage in mV
    pub voltage_mv: u16,
    /// Is charging
    pub is_charging: bool,
    /// Is critical (low battery)
    pub is_critical: bool,
}

impl NodeBattery {
    pub fn from_core(status: &smartimu_core::BatteryStatus) -> Self {
        Self {
            level_percent: status.level_percent,
            voltage_mv: status.voltage_mv,
            is_charging: status.is_charging,
            is_critical: status.is_critical,
        }
    }
}

/// Host request to node
#[derive(Debug, Clone, Serialize, Deserialize)]
#[repr(u8)]
pub enum HostRequest {
    /// Request node status immediately
    GetStatus = 0x01,
    /// Request node to enter deep sleep
    EnterDeepSleep = 0x02,
    /// Request node to reboot
    Reboot = 0x03,
    /// Request telemetry immediately
    SendTelemetryNow = 0x04,
}

impl HostRequest {
    pub fn request_type(&self) -> u8 {
        match self {
            Self::GetStatus => 0x01,
            Self::EnterDeepSleep => 0x02,
            Self::Reboot => 0x03,
            Self::SendTelemetryNow => 0x04,
        }
    }
}

/// Node configuration patch
/// Simplified representation - patch data is encoded separately
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeConfigPatch {
    /// Patch sequence number
    pub sequence: u32,
    /// Target section (0=motion, 1=link, 2=telemetry, 3=led, 4=power)
    pub section: u8,
    /// Field index within section
    pub field_index: u8,
    /// New value as u32
    pub value_u32: u32,
    /// New value as f32
    pub value_f32: f32,
}

/// Host configuration patch DTO.
///
/// This is intentionally separate from `NodeConfigPatch` so the target role stays explicit
/// even when the patch is transported or persisted outside the link message enum.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostConfigPatch {
    /// Patch sequence number.
    pub sequence: u32,
    /// Target section (0=power, 1=motion, 2=link, 3=pose, 4=servo, 5=control).
    pub section: u8,
    /// Field index within the section.
    pub field_index: u8,
    /// New value encoded as `u32`.
    pub value_u32: u32,
    /// New value encoded as `f32`.
    pub value_f32: f32,
}

/// Acknowledgment message
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ack {
    /// Original message type being acknowledged
    pub original_msg_type: u8,
    /// Sequence number if applicable
    pub sequence: u32,
    /// Result code (0 = success)
    pub result: u8,
}

impl Ack {
    pub fn ok(original_msg_type: u8, sequence: u32) -> Self {
        Self {
            original_msg_type,
            sequence,
            result: 0,
        }
    }

    pub fn error(original_msg_type: u8, sequence: u32, error_code: u8) -> Self {
        Self {
            original_msg_type,
            sequence,
            result: error_code,
        }
    }

    pub fn is_ok(&self) -> bool {
        self.result == 0
    }
}

/// Link error frame
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkError {
    /// Error code
    pub error_code: u8,
    /// Error message (fixed size buffer)
    pub message: [u8; 24],
    /// Message length
    pub msg_len: u8,
}

impl LinkError {
    pub fn new(error_code: u8, message: &str) -> Self {
        let mut msg = [0u8; 24];
        let len = message.len().min(24);
        msg[..len].copy_from_slice(&message.as_bytes()[..len]);
        Self {
            error_code,
            message: msg,
            msg_len: len as u8,
        }
    }

    pub fn protocol_mismatch(_supported: u8) -> Self {
        // Static message to avoid format! in no_std
        let msg = b"Protocol mismatch";
        let mut message = [0u8; 24];
        message[..msg.len()].copy_from_slice(msg);
        Self {
            error_code: 0x01,
            message,
            msg_len: msg.len() as u8,
        }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.message[..self.msg_len as usize])
            .unwrap_or("Invalid error message")
    }
}
