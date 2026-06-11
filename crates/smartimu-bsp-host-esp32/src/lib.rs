//! SmartIMU Host ESP32 Board Support Package
//!
//! Provides host-side board-level implementations:
//! - Host IMU initialization
//! - BLE central hardware configuration
//! - PWM servo output
//! - Host flash storage
//! - Host pin map and optional power button

#![no_std]

mod button;
mod flash;
mod imu;
mod power;
mod pwm;

// Chip feature guard
#[cfg(not(any(feature = "chip-esp32c3", feature = "chip-esp32c6")))]
compile_error!("Select exactly one chip: chip-esp32c3 or chip-esp32c6");

#[cfg(all(feature = "chip-esp32c3", feature = "chip-esp32c6"))]
compile_error!("Select exactly one chip: chip-esp32c3 or chip-esp32c6");

/// Default host device ID
pub const DEFAULT_HOST_ID: u32 = 0x484F5354; // "HOST"

/// Host flash configuration
pub const CONFIG_PARTITION_ADDRESS: u32 = 0x3F_0000;
pub const CONFIG_PARTITION_SIZE: u32 = 4096;

pub use button::PowerButton;
pub use flash::Esp32HostFlash;
pub use imu::HostImu;
pub use power::Esp32HostPower;
pub use pwm::HostServoPwm;
pub use smartimu_profile::{DualSlotStore, FlashAccess, SnapshotStore};
