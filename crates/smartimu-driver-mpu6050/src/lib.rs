//! MPU6050 IMU Driver
//!
//! Pure MPU6050 driver - handles registers, I2C, interrupts, raw data reading.
//! Does not understand business state, threshold strategy, or product flow.

#![no_std]

mod driver;
mod registers;

pub use driver::{Error, Mpu6050};
pub use registers::*;
