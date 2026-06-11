//! SmartIMU Node Orchestration
//!
//! Node-side business orchestration.
//! Manages motion wake, advertising, telemetry reporting, sleep, and config updates.

#![cfg_attr(not(test), no_std)]

mod app;
mod config_manager;
mod executor;
mod state_machine;

pub use app::NodeApp;
pub use config_manager::NodeConfigManager;
pub use executor::NodeActionExecutor;
pub use state_machine::{NodeAction, NodeActions, NodeStateMachine};
