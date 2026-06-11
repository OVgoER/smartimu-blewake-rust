//! SmartIMU Host Controller
//!
//! Host-side control orchestration.
//! Manages local IMU, remote node data, relative pose, servo control.

#![cfg_attr(not(test), no_std)]

mod actions;
mod app;
mod config_manager;
mod control_sm;
mod executor;
mod node_observation;
mod session_sm;
mod status;

pub use actions::{HostAction, HostActions};
pub use app::HostApp;
pub use config_manager::HostConfigManager;
pub use control_sm::{HostControlPhase, HostControlStateMachine};
pub use executor::HostActionExecutor;
pub use node_observation::NodeObservation;
pub use session_sm::{HostSessionPhase, HostSessionStateMachine};
pub use status::{HostStatusSnapshot, NodeHealthState};
