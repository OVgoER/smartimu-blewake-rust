//! SmartIMU Profile
//!
//! Device-level complete runtime configuration snapshots.
//! Provides configuration validation, version migration,
//! and ability to split into multiple sub-configs.

#![no_std]

mod conversion;
mod profile;
mod restore;
mod store;
mod validation;

pub use conversion::*;
pub use profile::*;
pub use restore::*;
pub use store::*;
pub use validation::*;

/// Profile version for schema migration
pub const PROFILE_VERSION: u32 = 1;

/// Default profile revision
pub const DEFAULT_REVISION: u32 = 0;

/// Configuration payload capacity
pub const CONFIG_PAYLOAD_CAPACITY: usize = 160;
