//! SmartIMU Motion Detection Engine
//!
//! Manages motion detection capability.
//! Holds and applies MotionConfig.
//! Converts raw IMU capability into motion events.

#![no_std]

mod config;
mod detector;

pub use config::{MotionResult, MotionRuntimeConfig};
pub use detector::MotionDetector;
