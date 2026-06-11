//! SmartIMU ESP32 Node BSP
//!
//! Board support package for ESP32 series (esp32c3, esp32c6) node devices.
//! Provides pin mapping, RTC, I2C, Flash, LED, power control implementations.

#![no_std]

mod flash;
mod led;
pub mod pin_map;
pub mod power;

#[cfg(not(any(feature = "chip-esp32c3", feature = "chip-esp32c6")))]
compile_error!("Select exactly one chip: chip-esp32c3 or chip-esp32c6");

#[cfg(all(feature = "chip-esp32c3", feature = "chip-esp32c6"))]
compile_error!("Select exactly one chip: chip-esp32c3 or chip-esp32c6");

pub use flash::Esp32Flash;
pub use led::Esp32Led;
pub use power::{DeepSleepWakeSource, Esp32Power, do_deep_sleep};

// Re-export store types for convenience
pub use smartimu_profile::{DualSlotStore, FlashAccess, SnapshotStore};

/// Default node ID
pub const DEFAULT_NODE_ID: u32 = 0x534D494D; // "SMIM"

/// Flash partition for config storage
pub const CONFIG_PARTITION_ADDRESS: u32 = 0x3F_0000;
pub const CONFIG_PARTITION_SIZE: u32 = 4096;
