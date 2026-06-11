//! SmartIMU BLE Link Implementation
//!
//! Provides BLE link implementation for smartimu-link.
//! Covers both node-side peripheral and host-side central roles.
//!
//! This crate will adapt trouble-host BLE stack to the
//! abstract link interfaces defined in smartimu-link.

#![no_std]

mod host_central;
mod node_peripheral;
mod trouble_host_central;
mod trouble_node;

pub use host_central::BleHostLink;
pub use node_peripheral::BleNodeLink;
pub use trouble_host_central::{TroubleHostLink, TroubleHostLinkResources, TroubleHostLinkRunner};
pub use trouble_node::{TroubleNodeLink, TroubleNodeLinkResources, TroubleNodeLinkRunner};
