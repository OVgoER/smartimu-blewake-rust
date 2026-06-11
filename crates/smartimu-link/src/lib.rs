//! SmartIMU Link Module
//!
//! Provides communication abstraction between node and host.
//! Supports BLE, simulated link, and PC debugging link.

#![no_std]

mod link;
mod session;
mod sim;

pub use link::{
    HostLink, LinkError, LinkErrorCode, LinkEvent, LinkFrame, LinkState, MAX_LINK_FRAME_LEN,
    NodeLink,
};
pub use session::SessionManager;
pub use sim::{SimHostLink, SimNodeLink};
