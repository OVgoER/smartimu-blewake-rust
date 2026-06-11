//! SmartIMU Protocol
//!
//! Defines the protocol between node and host.
//! Provides message types, payloads, and encoding/decoding.

#![no_std]

mod codec;
mod messages;

pub use codec::*;
pub use messages::*;

/// Maximum payload size for BLE transmission
pub const MAX_PAYLOAD_SIZE: usize = 512;

/// Protocol magic number for identification
pub const PROTOCOL_MAGIC: u32 = 0x534D494D; // "SMIM"

/// Protocol version
pub const PROTOCOL_VERSION: u8 = 1;
