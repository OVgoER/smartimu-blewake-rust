//! Host PWM servo output wrapper using `esp-hal` LEDC.

use esp_hal::{
    gpio::{DriveMode, interconnect::PeripheralOutput},
    ledc::{
        Ledc, LowSpeed,
        channel::{self, Channel, ChannelIFace},
        timer::TimerIFace,
    },
};
use smartimu_core::{DeviceError, DeviceErrorCode};
use smartimu_servo::ServoRuntimeConfig;

/// Host servo PWM wrapper around an already configured LEDC timer/channel setup.
pub struct HostServoPwm<'a> {
    channel: Channel<'a, LowSpeed>,
    config: ServoRuntimeConfig,
}

impl<'a> HostServoPwm<'a> {
    /// Create a new PWM servo output.
    ///
    /// The caller owns the LEDC peripheral and timer configuration; this wrapper
    /// only owns the channel bound to that timer.
    pub fn new(
        ledc: &Ledc<'a>,
        timer: &'a dyn TimerIFace<LowSpeed>,
        output_pin: impl PeripheralOutput<'a>,
        config: ServoRuntimeConfig,
    ) -> Result<Self, DeviceError> {
        let mut channel = ledc.channel(channel::Number::Channel0, output_pin);
        channel
            .configure(channel::config::Config {
                timer,
                duty_pct: angle_to_duty_pct(config.center_angle),
                drive_mode: DriveMode::PushPull,
            })
            .map_err(|_| DeviceError::new(DeviceErrorCode::PowerManagementFailed))?;

        Ok(Self { channel, config })
    }

    /// Set servo angle in degrees.
    pub fn set_angle(&mut self, angle: i16) -> Result<(), DeviceError> {
        let clamped = angle.clamp(self.config.min_angle, self.config.max_angle);
        self.channel
            .set_duty(angle_to_duty_pct(clamped))
            .map_err(|_| DeviceError::new(DeviceErrorCode::PowerManagementFailed))
    }

    /// Move to center angle.
    pub fn center(&mut self) -> Result<(), DeviceError> {
        self.set_angle(self.config.center_angle)
    }
}

fn angle_to_duty_pct(angle_deg: i16) -> u8 {
    let clamped = angle_deg.clamp(-90, 90) as i32;
    let pulse_us = 1500 + (clamped * 500 / 90);
    ((pulse_us * 100) / 20_000) as u8
}
