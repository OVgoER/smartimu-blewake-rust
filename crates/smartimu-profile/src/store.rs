//! Snapshot store abstraction and encoding
//!
//! Defines the SnapshotStore trait for persisting profile snapshots,
//! and provides postcard-based encoding/decoding.

use crate::CONFIG_PAYLOAD_CAPACITY;
use crate::profile::{HostProfileSnapshot, NodeProfileSnapshot};

/// Snapshot store error
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    /// Flash read failed
    ReadFailed,
    /// Flash write failed
    WriteFailed,
    /// Flash erase failed
    EraseFailed,
    /// Decode failed (corrupt or incompatible data)
    DecodeFailed,
    /// Encode failed (payload too large)
    EncodeFailed,
    /// No valid snapshot found
    NotFound,
    /// CRC mismatch
    CrcMismatch,
    /// Magic mismatch
    MagicMismatch,
    /// Version mismatch
    VersionMismatch,
}

/// Snapshot store trait - abstract persistent storage for profile snapshots
///
/// Implementations handle flash layout, dual-slot management, CRC, etc.
/// The store is generic over the snapshot type (Node or Host).
pub trait SnapshotStore<T> {
    /// Load the most recent valid snapshot from persistent storage
    fn load(&mut self) -> Result<Option<T>, StoreError>;

    /// Save a snapshot to persistent storage
    fn save(&mut self, snapshot: &T) -> Result<(), StoreError>;

    /// Erase all stored snapshots (factory reset)
    fn erase(&mut self) -> Result<(), StoreError>;
}

/// Flash operations trait - low-level flash access
pub trait FlashAccess {
    /// Read bytes from flash
    fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), StoreError>;

    /// Write bytes to flash
    fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), StoreError>;

    /// Erase flash region
    fn erase(&mut self, from: u32, to: u32) -> Result<(), StoreError>;
}

// ============================================
// Record format for flash storage
// ============================================

/// Storage record magic bytes "SMPR" (SmartIMU Profile Record)
pub const RECORD_MAGIC: [u8; 4] = [0x53, 0x4D, 0x50, 0x52];

/// Record header size: magic(4) + schema_version(2) + sequence(4) + payload_len(2) + crc32(4) = 16
pub const RECORD_HEADER_SIZE: usize = 16;

/// Maximum record size
pub const RECORD_MAX_SIZE: usize = RECORD_HEADER_SIZE + CONFIG_PAYLOAD_CAPACITY;

/// Record header (stored in flash before the payload)
#[derive(Debug, Clone, Copy)]
pub struct RecordHeader {
    /// Magic bytes for validation
    pub magic: [u8; 4],
    /// Schema version for migration
    pub schema_version: u16,
    /// Monotonic sequence number (higher = newer)
    pub sequence: u32,
    /// Payload length in bytes
    pub payload_len: u16,
    /// CRC32 of payload
    pub crc32: u32,
}

impl RecordHeader {
    /// Encode header to bytes
    pub fn encode(&self, buf: &mut [u8; RECORD_HEADER_SIZE]) {
        buf[0..4].copy_from_slice(&self.magic);
        buf[4..6].copy_from_slice(&self.schema_version.to_le_bytes());
        buf[6..10].copy_from_slice(&self.sequence.to_le_bytes());
        buf[10..12].copy_from_slice(&self.payload_len.to_le_bytes());
        buf[12..16].copy_from_slice(&self.crc32.to_le_bytes());
    }

    /// Decode header from bytes
    pub fn decode(buf: &[u8; RECORD_HEADER_SIZE]) -> Result<Self, StoreError> {
        let magic = [buf[0], buf[1], buf[2], buf[3]];
        if magic != RECORD_MAGIC {
            return Err(StoreError::MagicMismatch);
        }

        let schema_version = u16::from_le_bytes([buf[4], buf[5]]);
        let sequence = u32::from_le_bytes([buf[6], buf[7], buf[8], buf[9]]);
        let payload_len = u16::from_le_bytes([buf[10], buf[11]]);
        let crc32 = u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]);

        Ok(Self {
            magic,
            schema_version,
            sequence,
            payload_len,
            crc32,
        })
    }
}

// ============================================
// Profile encoding/decoding (postcard)
// ============================================

/// Encode a NodeProfileSnapshot to bytes
pub fn encode_node_profile(
    profile: &NodeProfileSnapshot,
    buf: &mut [u8],
) -> Result<usize, StoreError> {
    postcard::to_slice(profile, buf)
        .map(|encoded| encoded.len())
        .map_err(|_| StoreError::EncodeFailed)
}

/// Decode a NodeProfileSnapshot from bytes
pub fn decode_node_profile(data: &[u8]) -> Result<NodeProfileSnapshot, StoreError> {
    postcard::from_bytes(data).map_err(|_| StoreError::DecodeFailed)
}

/// Encode a HostProfileSnapshot to bytes
pub fn encode_host_profile(
    profile: &HostProfileSnapshot,
    buf: &mut [u8],
) -> Result<usize, StoreError> {
    postcard::to_slice(profile, buf)
        .map(|encoded| encoded.len())
        .map_err(|_| StoreError::EncodeFailed)
}

/// Decode a HostProfileSnapshot from bytes
pub fn decode_host_profile(data: &[u8]) -> Result<HostProfileSnapshot, StoreError> {
    postcard::from_bytes(data).map_err(|_| StoreError::DecodeFailed)
}

// ============================================
// CRC32 (simple implementation for no_std)
// ============================================

/// Simple CRC32 computation (IEEE 802.3)
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

// ============================================
// Generic dual-slot snapshot store
// ============================================

/// Generic dual-slot snapshot store backed by flash
///
/// Uses two flash slots for safe writes (write to inactive slot, then swap).
pub struct DualSlotStore<F> {
    flash: F,
    base_offset: u32,
    sector_size: u32,
    active_slot: u8,
    sequence: u32,
}

impl<F> DualSlotStore<F> {
    /// Create new dual-slot store
    pub fn new(flash: F, base_offset: u32, sector_size: u32) -> Self {
        Self {
            flash,
            base_offset,
            sector_size,
            active_slot: 0,
            sequence: 0,
        }
    }

    /// Get flash reference
    pub fn flash(&self) -> &F {
        &self.flash
    }

    /// Get mutable flash reference
    pub fn flash_mut(&mut self) -> &mut F {
        &mut self.flash
    }

    fn slot_offset(&self, slot: u8) -> u32 {
        self.base_offset + (slot as u32) * self.sector_size
    }
}

impl<F: FlashAccess> DualSlotStore<F> {
    /// Load raw record from a slot, returns (header, payload_bytes)
    fn load_slot(
        &mut self,
        slot: u8,
    ) -> Result<(RecordHeader, [u8; CONFIG_PAYLOAD_CAPACITY]), StoreError> {
        let offset = self.slot_offset(slot);

        let mut header_buf = [0u8; RECORD_HEADER_SIZE];
        self.flash.read(offset, &mut header_buf)?;

        let header = RecordHeader::decode(&header_buf)?;

        if header.payload_len == 0 || header.payload_len as usize > CONFIG_PAYLOAD_CAPACITY {
            return Err(StoreError::DecodeFailed);
        }

        let mut payload = [0u8; CONFIG_PAYLOAD_CAPACITY];
        self.flash.read(
            offset + RECORD_HEADER_SIZE as u32,
            &mut payload[..header.payload_len as usize],
        )?;

        // Verify CRC
        let computed_crc = crc32(&payload[..header.payload_len as usize]);
        if computed_crc != header.crc32 {
            return Err(StoreError::CrcMismatch);
        }

        Ok((header, payload))
    }

    /// Save raw payload to the inactive slot
    fn save_raw(&mut self, payload: &[u8], schema_version: u16) -> Result<(), StoreError> {
        let write_slot = 1 - self.active_slot;
        let offset = self.slot_offset(write_slot);

        self.sequence += 1;

        let header = RecordHeader {
            magic: RECORD_MAGIC,
            schema_version,
            sequence: self.sequence,
            payload_len: payload.len() as u16,
            crc32: crc32(payload),
        };

        // Erase target slot
        self.flash.erase(offset, offset + self.sector_size)?;

        // Write header
        let mut header_buf = [0u8; RECORD_HEADER_SIZE];
        header.encode(&mut header_buf);
        self.flash.write(offset, &header_buf)?;

        // Write payload
        self.flash
            .write(offset + RECORD_HEADER_SIZE as u32, payload)?;

        self.active_slot = write_slot;
        Ok(())
    }
}

/// Implement SnapshotStore<NodeProfileSnapshot> for DualSlotStore
impl<F: FlashAccess> SnapshotStore<NodeProfileSnapshot> for DualSlotStore<F> {
    fn load(&mut self) -> Result<Option<NodeProfileSnapshot>, StoreError> {
        let mut best: Option<(u32, NodeProfileSnapshot)> = None;

        for slot in 0..2u8 {
            if let Ok((header, payload)) = self.load_slot(slot) {
                if let Ok(profile) = decode_node_profile(&payload[..header.payload_len as usize]) {
                    match &best {
                        Some((seq, _)) if *seq >= header.sequence => {}
                        _ => {
                            self.active_slot = slot;
                            self.sequence = header.sequence;
                            best = Some((header.sequence, profile));
                        }
                    }
                }
            }
        }

        Ok(best.map(|(_, profile)| profile))
    }

    fn save(&mut self, snapshot: &NodeProfileSnapshot) -> Result<(), StoreError> {
        let mut buf = [0u8; CONFIG_PAYLOAD_CAPACITY];
        let len = encode_node_profile(snapshot, &mut buf)?;
        self.save_raw(&buf[..len], crate::PROFILE_VERSION as u16)
    }

    fn erase(&mut self) -> Result<(), StoreError> {
        for slot in 0..2u8 {
            let offset = self.slot_offset(slot);
            self.flash.erase(offset, offset + self.sector_size)?;
        }
        self.active_slot = 0;
        self.sequence = 0;
        Ok(())
    }
}

/// Implement SnapshotStore<HostProfileSnapshot> for DualSlotStore
impl<F: FlashAccess> SnapshotStore<HostProfileSnapshot> for DualSlotStore<F> {
    fn load(&mut self) -> Result<Option<HostProfileSnapshot>, StoreError> {
        let mut best: Option<(u32, HostProfileSnapshot)> = None;

        for slot in 0..2u8 {
            if let Ok((header, payload)) = self.load_slot(slot) {
                if let Ok(profile) = decode_host_profile(&payload[..header.payload_len as usize]) {
                    match &best {
                        Some((seq, _)) if *seq >= header.sequence => {}
                        _ => {
                            self.active_slot = slot;
                            self.sequence = header.sequence;
                            best = Some((header.sequence, profile));
                        }
                    }
                }
            }
        }

        Ok(best.map(|(_, profile)| profile))
    }

    fn save(&mut self, snapshot: &HostProfileSnapshot) -> Result<(), StoreError> {
        let mut buf = [0u8; CONFIG_PAYLOAD_CAPACITY];
        let len = encode_host_profile(snapshot, &mut buf)?;
        self.save_raw(&buf[..len], crate::PROFILE_VERSION as u16)
    }

    fn erase(&mut self) -> Result<(), StoreError> {
        for slot in 0..2u8 {
            let offset = self.slot_offset(slot);
            self.flash.erase(offset, offset + self.sector_size)?;
        }
        self.active_slot = 0;
        self.sequence = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_header_roundtrip() {
        let header = RecordHeader {
            magic: RECORD_MAGIC,
            schema_version: 1,
            sequence: 42,
            payload_len: 100,
            crc32: 0xDEADBEEF,
        };

        let mut buf = [0u8; RECORD_HEADER_SIZE];
        header.encode(&mut buf);

        let decoded = RecordHeader::decode(&buf).unwrap();
        assert_eq!(decoded.magic, RECORD_MAGIC);
        assert_eq!(decoded.schema_version, 1);
        assert_eq!(decoded.sequence, 42);
        assert_eq!(decoded.payload_len, 100);
        assert_eq!(decoded.crc32, 0xDEADBEEF);
    }

    #[test]
    fn test_node_profile_encode_decode() {
        let profile = NodeProfileSnapshot::default();
        let mut buf = [0u8; CONFIG_PAYLOAD_CAPACITY];
        let len = encode_node_profile(&profile, &mut buf).unwrap();
        assert!(len > 0);

        let decoded = decode_node_profile(&buf[..len]).unwrap();
        assert_eq!(decoded.version, profile.version);
        assert_eq!(decoded.revision, profile.revision);
    }

    #[test]
    fn test_host_profile_encode_decode() {
        let profile = HostProfileSnapshot::default();
        let mut buf = [0u8; CONFIG_PAYLOAD_CAPACITY];
        let len = encode_host_profile(&profile, &mut buf).unwrap();
        assert!(len > 0);

        let decoded = decode_host_profile(&buf[..len]).unwrap();
        assert_eq!(decoded.version, profile.version);
        assert_eq!(decoded.revision, profile.revision);
    }

    #[test]
    fn test_crc32_basic() {
        let data = b"hello";
        let c = crc32(data);
        assert_ne!(c, 0);

        // Same data should produce same CRC
        assert_eq!(c, crc32(data));

        // Different data should produce different CRC
        assert_ne!(c, crc32(b"world"));
    }
}
