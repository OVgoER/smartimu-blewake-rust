//! SmartIMU application logic migrated from `config/main` (ESP-IDF C).
//!
//! This module focuses on keeping the business logic (state machine, config, scheduling)
//! independent from concrete HAL/driver implementations.

#![allow(dead_code)]

pub mod config;
pub mod driver;
pub mod osal;
pub mod service;
pub mod types;

pub mod app;

pub use app::SmartImuApp;
