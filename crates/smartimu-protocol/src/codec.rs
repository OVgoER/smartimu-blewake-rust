//! Protocol encoding and decoding

use crate::{LinkMessage, PROTOCOL_MAGIC};
use postcard::{from_bytes, to_slice};

/// Codec error
#[derive(Debug, Clone, Copy)]
pub struct CodecError {
    pub code: CodecErrorCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecErrorCode {
    /// Encoding failed
    EncodeFailed,
    /// Decoding failed
    DecodeFailed,
    /// Buffer too small
    BufferTooSmall,
    /// Invalid message type
    InvalidMessageType,
    /// Checksum mismatch
    ChecksumMismatch,
}

impl From<postcard::Error> for CodecError {
    fn from(_: postcard::Error) -> Self {
        Self {
            code: CodecErrorCode::DecodeFailed,
        }
    }
}

/// Encode a LinkMessage to bytes
/// Returns the number of bytes written
pub fn encode_message(msg: &LinkMessage, buf: &mut [u8]) -> Result<usize, CodecError> {
    let used = to_slice(msg, buf).map_err(|_| CodecError {
        code: CodecErrorCode::EncodeFailed,
    })?;
    Ok(used.len())
}

/// Decode bytes to a LinkMessage
pub fn decode_message(buf: &[u8]) -> Result<LinkMessage, CodecError> {
    from_bytes(buf).map_err(|_| CodecError {
        code: CodecErrorCode::DecodeFailed,
    })
}

/// Encode message with header
/// Returns the total encoded length
pub fn encode_message_with_header(msg: &LinkMessage, buf: &mut [u8]) -> Result<usize, CodecError> {
    // Header: MAGIC (4) + LEN (2) = 6 bytes minimum
    if buf.len() < 6 {
        return Err(CodecError {
            code: CodecErrorCode::BufferTooSmall,
        });
    }

    // Write magic
    buf[0..4].copy_from_slice(&PROTOCOL_MAGIC.to_le_bytes());

    // Encode message into buffer after header
    let encoded_len = encode_message(msg, &mut buf[6..])?;

    // Write length
    let total_len = 6 + encoded_len;
    buf[4..6].copy_from_slice(&(encoded_len as u16).to_le_bytes());

    Ok(total_len)
}

/// Decode message from buffer with header
pub fn decode_message_with_header(buf: &[u8]) -> Result<LinkMessage, CodecError> {
    // Minimum header size
    if buf.len() < 6 {
        return Err(CodecError {
            code: CodecErrorCode::BufferTooSmall,
        });
    }

    // Check magic
    let magic = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    if magic != PROTOCOL_MAGIC {
        return Err(CodecError {
            code: CodecErrorCode::InvalidMessageType,
        });
    }

    // Read length
    let len = u16::from_le_bytes([buf[4], buf[5]]) as usize;

    // Check buffer size
    if buf.len() < 6 + len {
        return Err(CodecError {
            code: CodecErrorCode::BufferTooSmall,
        });
    }

    // Decode message
    decode_message(&buf[6..6 + len])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeHello, NodeStatus, NodeTelemetry};
    use smartimu_core::{Capabilities, DeviceErrorCode, NodeState};

    #[test]
    fn test_encode_decode_hello() {
        let msg = LinkMessage::NodeHello(NodeHello::new(
            0x12345678,
            1,
            1,
            0,
            0,
            Capabilities::MOTION_WAKE | Capabilities::BLE_PERIPHERAL,
            NodeState::DeepSleep,
        ));

        let mut buf = [0u8; 256];
        let len = encode_message(&msg, &mut buf).unwrap();
        let decoded = decode_message(&buf[..len]).unwrap();

        match (msg, decoded) {
            (LinkMessage::NodeHello(a), LinkMessage::NodeHello(b)) => {
                assert_eq!(a.node_id, b.node_id);
                assert_eq!(a.protocol_version, b.protocol_version);
            }
            _ => panic!("Message type mismatch"),
        }
    }

    #[test]
    fn test_encode_decode_telemetry() {
        let msg = LinkMessage::NodeTelemetry(NodeTelemetry::new(1000).with_accel_magnitude(150));

        let mut buf = [0u8; 256];
        let len = encode_message(&msg, &mut buf).unwrap();
        let decoded = decode_message(&buf[..len]).unwrap();

        assert!(matches!(decoded, LinkMessage::NodeTelemetry(_)));
    }

    #[test]
    fn test_header_encoding() {
        let msg = LinkMessage::NodeStatus(NodeStatus::new(
            NodeState::DeepSleep,
            60,
            10,
            5,
            1,
            DeviceErrorCode::NoError,
        ));

        let mut buf = [0u8; 512];
        let total_len = encode_message_with_header(&msg, &mut buf).unwrap();

        // First 4 bytes should be magic
        let magic = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        assert_eq!(magic, PROTOCOL_MAGIC);

        // Decode back
        let decoded = decode_message_with_header(&buf[..total_len]).unwrap();
        assert!(matches!(decoded, LinkMessage::NodeStatus(_)));
    }
}
