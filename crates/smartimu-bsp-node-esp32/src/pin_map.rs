#![allow(dead_code)]
//! Pin mapping for ESP32 Node

/// IMU I2C pins
pub mod imu {
    /// I2C SDA pin
    pub const SDA: u8 = 6;
    /// I2C SCL pin
    pub const SCL: u8 = 7;
    /// I2C frequency in Hz
    pub const FREQ_HZ: u32 = 400_000;
}

/// Power control pins
pub mod power {
    /// Power enable pin (controls IMU power)
    pub const ENABLE: u8 = 2;
    /// RTC wake pin (connected to IMU interrupt)
    pub const WAKE_RTC: u8 = 3;
}

/// LED pins
pub mod led {
    /// Green LED pin
    pub const GREEN: u8 = 23;
    /// Yellow LED pin
    pub const YELLOW: u8 = 22;
    /// Red LED pin
    pub const RED: u8 = 21;
}

/// Flash pins (defined by ESP32)
pub mod flash {
    /// Flash CS pin
    pub const CS: u8 = 10;
}
