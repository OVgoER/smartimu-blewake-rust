use core::cmp::min;

use esp_hal::gpio::{Level, Output};
use esp_hal::rtc_cntl::sleep::{Ext1WakeupSource, WakeupLevel};
use esp_hal::rtc_cntl::Rtc;

use crate::smartimu::drivers::{LedIo, MotionSensor, PowerControl};
use crate::smartimu::types::{SystemError, SystemState};

// ===== Board-level pin mapping (mirrors `system_types.h`) =====

// MPU6050 I2C
pub const MPU6050_ADDR: u8 = 0x68;

// Registers
const REG_WHO_AM_I: u8 = 0x75;
const REG_PWR_MGMT_1: u8 = 0x6B;
const REG_PWR_MGMT_2: u8 = 0x6C;
const REG_ACCEL_CONFIG: u8 = 0x1C;
const REG_MOT_THR: u8 = 0x1F;
const REG_MOT_DUR: u8 = 0x20;
const REG_INT_PIN_CFG: u8 = 0x37;
const REG_INT_ENABLE: u8 = 0x38;
const REG_INT_STATUS: u8 = 0x3A;
const REG_MOT_DETECT_CTRL: u8 = 0x69;

const DEVICE_ID_EXPECTED: u8 = 0x68;

// Values
const ACCEL_CONFIG_4G_DHPF_5HZ: u8 = 0x09;  // ±4G range + 5Hz DHPF
const INT_PIN_CFG_LOW_LEVEL: u8 = 0x80;       // INT pin active-low
const INT_ENABLE_MOTION: u8 = 0x40;           // Enable motion interrupt
const MOT_DETECT_CTRL_XYZ: u8 = 0x15;         // Motion detection on X, Y, Z axes
const PWR_MGMT_2_GYRO_OFF: u8 = 0x07;        // Disable gyro for power saving
const PWR_MGMT_1_TEMP_OFF: u8 = 0x08;        // Disable temperature sensor

// Hardware motion detection thresholds (unit: 32mg/LSB at ±4G range)
// DHPF filters out static gravity, so these compare acceleration CHANGES
// Conservative thresholds to avoid missing events: target / √3
// DeepSleep: 3.0g / √3 ≈ 1.73g → 54 LSB
// Active: 1.1g / √3 ≈ 0.64g → 20 LSB
const HW_DEEP_SLEEP_MOT_THR_LSB: u8 = 54;   // 1.73g ≈ 3.0g/√3
const HW_ACTIVE_MOT_THR_LSB: u8 = 20;        // 0.64g ≈ 1.1g/√3
const MOTION_DURATION_MS: u8 = 15;            // Motion must persist for 15ms

/// ESP32-C6 LED IO backed by `esp-hal` GPIO outputs.
///
/// The pins are expected to be active-high.
pub struct Esp32c6LedIo {
    green: Output<'static>,
    yellow: Output<'static>,
    red: Output<'static>,
}

impl Esp32c6LedIo {
    pub fn new(green: Output<'static>, yellow: Output<'static>, red: Output<'static>) -> Self {
        Self { green, yellow, red }
    }
}

impl LedIo for Esp32c6LedIo {
    fn set_status_green(&mut self, on: bool) {
        self.green.set_level(if on { Level::High } else { Level::Low });
    }

    fn set_ble_yellow(&mut self, on: bool) {
        self.yellow.set_level(if on { Level::High } else { Level::Low });
    }

    fn set_error_red(&mut self, on: bool) {
        self.red.set_level(if on { Level::High } else { Level::Low });
    }
}

/// Minimal MPU6050 driver for motion threshold + interrupt status.
///
/// This is a direct Rust port of the register-level behavior in `config/main/drivers/mpu6050_driver.c`.
pub struct Mpu6050<I2C> {
    i2c: I2C,
    addr: u8,
    initialized: bool,
}

impl<I2C> Mpu6050<I2C> {
    pub fn new(i2c: I2C) -> Self {
        Self {
            i2c,
            addr: MPU6050_ADDR,
            initialized: false,
        }
    }

    pub fn init(&mut self) -> Result<(), SystemError>
    where
        I2C: embedded_hal::i2c::I2c,
    {
        // Verify device ID first.
        let who = self.read_u8(REG_WHO_AM_I)?;
        if who != DEVICE_ID_EXPECTED {
            return Err(SystemError::Mpu6050NotFound);
        }

        // Wake device (skip explicit reset to avoid needing delays).
        self.write_u8(REG_PWR_MGMT_1, 0x00)?;

        // Configure accel range to ±4g + DHPF 5Hz.
        self.write_u8(REG_ACCEL_CONFIG, ACCEL_CONFIG_4G_DHPF_5HZ)?;

        // Disable gyro + temperature for power saving.
        self.write_u8(REG_PWR_MGMT_2, PWR_MGMT_2_GYRO_OFF)?;
        self.write_u8(REG_PWR_MGMT_1, PWR_MGMT_1_TEMP_OFF)?;

        // Configure hardware motion detection
        // Hardware threshold (conservative): target / √3 to avoid missing events
        self.write_u8(REG_MOT_THR, HW_DEEP_SLEEP_MOT_THR_LSB)?;  // 1.73g
        self.write_u8(REG_MOT_DUR, MOTION_DURATION_MS)?;           // 15ms
        self.write_u8(REG_INT_PIN_CFG, INT_PIN_CFG_LOW_LEVEL)?;   // Active-low
        self.write_u8(REG_MOT_DETECT_CTRL, MOT_DETECT_CTRL_XYZ)?; // XYZ axes
        self.write_u8(REG_INT_ENABLE, INT_ENABLE_MOTION)?;         // Enable

        self.initialized = true;
        Ok(())
    }

    fn write_u8(&mut self, reg: u8, value: u8) -> Result<(), SystemError>
    where
        I2C: embedded_hal::i2c::I2c,
    {
        self.i2c
            .write(self.addr, &[reg, value])
            .map_err(|_| SystemError::I2cCommunicationFailed)
    }

    fn read_u8(&mut self, reg: u8) -> Result<u8, SystemError>
    where
        I2C: embedded_hal::i2c::I2c,
    {
        let mut out = [0u8; 1];
        self.i2c
            .write_read(self.addr, &[reg], &mut out)
            .map_err(|_| SystemError::I2cCommunicationFailed)?;
        Ok(out[0])
    }

    fn read_many(&mut self, reg: u8, out: &mut [u8]) -> Result<(), SystemError>
    where
        I2C: embedded_hal::i2c::I2c,
    {
        self.i2c
            .write_read(self.addr, &[reg], out)
            .map_err(|_| SystemError::I2cCommunicationFailed)
    }
}

impl<I2C> MotionSensor for Mpu6050<I2C>
where
    I2C: embedded_hal::i2c::I2c,
{
    fn set_threshold_for_state(&mut self, state: SystemState) -> Result<(), SystemError> {
        // Switch hardware threshold based on state
        let thr = match state {
            SystemState::DeepSleep => HW_DEEP_SLEEP_MOT_THR_LSB,    // 54 (1.73g)
            SystemState::Active | SystemState::Connected => HW_ACTIVE_MOT_THR_LSB,  // 20 (0.64g)
            _ => return Err(SystemError::ConfigInvalid),
        };
        self.write_u8(REG_MOT_THR, thr)
    }

    fn is_motion_detected(&mut self) -> Result<bool, SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }
        // Read INT_STATUS register to check motion interrupt flag
        let status = self.read_u8(REG_INT_STATUS)?;
        Ok((status & 0x40) != 0)  // bit 6: MOT_INT
    }

    fn clear_motion_interrupt(&mut self) -> Result<(), SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }
        // Reading INT_STATUS clears the interrupt flag
        let _ = self.read_u8(REG_INT_STATUS)?;
        Ok(())
    }

    fn read_accel(&mut self) -> Result<[i16; 3], SystemError> {
        if !self.initialized {
            return Err(SystemError::Mpu6050NotFound);
        }

        let mut raw = [0u8; 6];
        // ACCEL_XOUT_H
        self.read_many(0x3B, &mut raw)?;

        let x = i16::from_be_bytes([raw[0], raw[1]]);
        let y = i16::from_be_bytes([raw[2], raw[3]]);
        let z = i16::from_be_bytes([raw[4], raw[5]]);
        Ok([x, y, z])
    }
}

/// ESP32-C6 power control.
///
/// Uses the `LPWR` RTC controller to enter deep sleep and configures EXT1
/// wake on GPIO2 (active-low).
pub struct Esp32c6PowerControl {
    rtc: Rtc<'static>,
    wake_pin: esp_hal::peripherals::GPIO2<'static>,
}

impl Esp32c6PowerControl {
    pub fn new(rtc: Rtc<'static>, wake_pin: esp_hal::peripherals::GPIO2<'static>) -> Self {
        Self { rtc, wake_pin }
    }
}

impl PowerControl for Esp32c6PowerControl {
    fn enter_deep_sleep(&mut self) -> Result<(), SystemError> {
        // EXT1 wakeup: wake from deep sleep when GPIO2 is held LOW.
        // (MPU6050 INT configured active-low / level).

        let wakeup_pins: &mut [(&mut dyn esp_hal::gpio::RtcPinWithResistors, WakeupLevel)] =
            &mut [(&mut self.wake_pin, WakeupLevel::Low)];
        let ext1 = Ext1WakeupSource::new(wakeup_pins);

        // This never returns.
        self.rtc.sleep_deep(&[&ext1]);
    }
}

/// Utility: clamp an advertising interval to BLE-friendly range (ms).
pub fn clamp_adv_interval_ms(interval_ms: u32) -> u32 {
    // typical BLE advertising interval constraints: 20ms..10.24s.
    min(10_240, interval_ms.max(20))
}