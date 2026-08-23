#![no_std]

use serde::{Deserialize, Serialize};
use smartimu_core::{
    BoardConfigDto, BoardRole, DeviceId, ErrorCode, HeartbeatStatus, PROTOCOL_VERSION,
    PoseTelemetry, Sequence, SessionId,
};

pub const ESPNOW_MAX_FRAME_SIZE: usize = 250;
pub const PROTOCOL_MAGIC: u16 = 0x5349;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub magic: u16,
    pub protocol_version: u8,
    pub sequence: Sequence,
    pub session_id: SessionId,
    pub from_role: BoardRole,
    pub to_role: BoardRole,
    pub payload: Payload,
}

impl Envelope {
    pub fn new(
        sequence: Sequence,
        session_id: SessionId,
        from_role: BoardRole,
        to_role: BoardRole,
        payload: Payload,
    ) -> Self {
        Self {
            magic: PROTOCOL_MAGIC,
            protocol_version: PROTOCOL_VERSION,
            sequence,
            session_id,
            from_role,
            to_role,
            payload,
        }
    }

    pub fn requires_ack(&self) -> bool {
        self.payload.reliability() == Reliability::Ack
    }

    pub fn validate_direction(&self) -> Result<(), ProtocolError> {
        if self.magic != PROTOCOL_MAGIC {
            return Err(ProtocolError::InvalidMagic);
        }
        if self.protocol_version != PROTOCOL_VERSION {
            return Err(ProtocolError::VersionMismatch);
        }
        if self.from_role == self.to_role {
            return Err(ProtocolError::InvalidDirection);
        }
        if !self.payload.allows_direction(self.from_role, self.to_role) {
            return Err(ProtocolError::InvalidDirection);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Payload {
    PairingHello(PairingHello),
    PairingAccept(PairingAccept),
    Hello(Hello),
    Heartbeat(Heartbeat),
    ImuStreamStartRequest(ImuStreamStartRequest),
    ImuStreamStopRequest(ImuStreamStopRequest),
    ImuTelemetry(PoseTelemetry),
    PowerOffRequest(PowerOffRequest),
    PowerOffNotice(PowerOffNotice),
    ConfigUpdateRequest(ConfigUpdateRequest),
    ConfigUpdateResult(ConfigUpdateResult),
    Ack(Ack),
    Error(ErrorReport),
}

impl Payload {
    pub fn reliability(self) -> Reliability {
        match self {
            Self::PairingAccept(_)
            | Self::Hello(_)
            | Self::ImuStreamStartRequest(_)
            | Self::ImuStreamStopRequest(_)
            | Self::PowerOffRequest(_)
            | Self::ConfigUpdateRequest(_) => Reliability::Ack,
            Self::PairingHello(_)
            | Self::Heartbeat(_)
            | Self::ImuTelemetry(_)
            | Self::PowerOffNotice(_)
            | Self::ConfigUpdateResult(_)
            | Self::Ack(_)
            | Self::Error(_) => Reliability::BestEffort,
        }
    }

    pub fn allows_direction(self, from: BoardRole, to: BoardRole) -> bool {
        use BoardRole::{ControllerBoard, PoseBoard};
        match self {
            Self::ImuStreamStartRequest(_)
            | Self::ImuStreamStopRequest(_)
            | Self::ConfigUpdateRequest(_) => from == ControllerBoard && to == PoseBoard,
            Self::ImuTelemetry(_) | Self::ConfigUpdateResult(_) => {
                from == PoseBoard && to == ControllerBoard
            }
            Self::PairingHello(_)
            | Self::PairingAccept(_)
            | Self::Hello(_)
            | Self::Heartbeat(_)
            | Self::PowerOffRequest(_)
            | Self::PowerOffNotice(_)
            | Self::Ack(_)
            | Self::Error(_) => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reliability {
    BestEffort,
    Ack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingHello {
    pub device_id: DeviceId,
    pub product_id: u16,
    pub role: BoardRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingAccept {
    pub device_id: DeviceId,
    pub accepted_role: BoardRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub device_id: DeviceId,
    pub status: HeartbeatStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heartbeat {
    pub device_id: DeviceId,
    pub status: HeartbeatStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImuStreamStartRequest {
    pub rate_hz: u16,
    pub lease_ms: u32,
    pub include_quaternion: bool,
    pub include_raw_accel: bool,
    pub include_raw_gyro: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImuStreamStopRequest {
    pub reason: StopReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StopReason {
    Operator,
    LinkUnstable,
    Shutdown,
    LeaseExpired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerOffRequest {
    pub reason: PowerOffReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerOffNotice {
    pub reason: PowerOffReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerOffReason {
    UserLongPress,
    BatteryCritical,
    RemoteRequest,
    Fault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigUpdateRequest {
    pub dto: BoardConfigDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigUpdateResult {
    pub accepted: bool,
    pub profile_version: u32,
    pub error: ErrorCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ack {
    pub acked_sequence: Sequence,
    pub accepted: bool,
    pub error: ErrorCode,
}

impl Ack {
    pub const fn ok(acked_sequence: Sequence) -> Self {
        Self {
            acked_sequence,
            accepted: true,
            error: ErrorCode::None,
        }
    }

    pub const fn reject(acked_sequence: Sequence, error: ErrorCode) -> Self {
        Self {
            acked_sequence,
            accepted: false,
            error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorReport {
    pub code: ErrorCode,
    pub context: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolError {
    BufferTooSmall,
    EncodeFailed,
    DecodeFailed,
    InvalidMagic,
    VersionMismatch,
    InvalidDirection,
}

pub fn encode(envelope: &Envelope, output: &mut [u8]) -> Result<usize, ProtocolError> {
    envelope.validate_direction()?;
    let used = postcard::to_slice(envelope, output).map_err(|_| ProtocolError::EncodeFailed)?;
    Ok(used.len())
}

pub fn decode(input: &[u8]) -> Result<Envelope, ProtocolError> {
    let envelope: Envelope =
        postcard::from_bytes(input).map_err(|_| ProtocolError::DecodeFailed)?;
    envelope.validate_direction()?;
    Ok(envelope)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smartimu_core::{BoardLifecycle, LinkState, PowerState, StreamState};

    fn status() -> HeartbeatStatus {
        HeartbeatStatus {
            lifecycle: BoardLifecycle::ConnectedIdle,
            link_state: LinkState::Stable,
            power_state: PowerState::On,
            stream_state: StreamState::Stopped,
            battery_mv: 3800,
            last_error: ErrorCode::None,
        }
    }

    #[test]
    fn encode_decode_heartbeat_envelope() {
        let envelope = Envelope::new(
            Sequence(7),
            SessionId(42),
            BoardRole::PoseBoard,
            BoardRole::ControllerBoard,
            Payload::Heartbeat(Heartbeat {
                device_id: DeviceId(1),
                status: status(),
            }),
        );
        let mut frame = [0u8; ESPNOW_MAX_FRAME_SIZE];
        let len = encode(&envelope, &mut frame).unwrap();
        let decoded = decode(&frame[..len]).unwrap();
        assert_eq!(decoded.sequence, Sequence(7));
        assert!(matches!(decoded.payload, Payload::Heartbeat(_)));
    }

    #[test]
    fn rejects_wrong_stream_request_direction() {
        let envelope = Envelope::new(
            Sequence(1),
            SessionId(1),
            BoardRole::PoseBoard,
            BoardRole::ControllerBoard,
            Payload::ImuStreamStartRequest(ImuStreamStartRequest {
                rate_hz: 100,
                lease_ms: 3000,
                include_quaternion: true,
                include_raw_accel: false,
                include_raw_gyro: false,
            }),
        );
        assert_eq!(
            envelope.validate_direction(),
            Err(ProtocolError::InvalidDirection)
        );
    }
}
