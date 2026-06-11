//! SmartIMU Servo Control Module
//!
//! Provides servo control abstraction and output constraints.

#![no_std]

mod controller;
mod profile;

pub use controller::ServoController;
pub use profile::ServoRuntimeConfig;
