//! SmartIMU Pose Module
//!
//! Provides pose estimation and relative pose calculation.

#![no_std]

mod orientation;
mod relative;

pub use orientation::OrientationEstimate;
pub use orientation::OrientationEstimator;
pub use relative::PoseRuntimeConfig;
pub use relative::RelativePoseCalculator;
