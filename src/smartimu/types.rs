/// System state (mirrors `enum system_state` in C).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemState {
    DeepSleep,
    Active,
    Connected,
    Error,
}

/// State machine event (mirrors `enum state_event` in C).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateEvent {
    MotionDetected,
    BleConnected,
    BleDisconnected,
    Timeout,
    ErrorOccurred,
}

/// System error codes (mirrors `enum system_error` in C).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SystemError {
    NoError = 0x00,
    I2cInitFailed = 0x01,
    I2cTimeout = 0x02,
    I2cCommunicationFailed = 0x03,
    Mpu6050NotFound = 0x04,
    BleInitFailed = 0x05,
    NvsInitFailed = 0x06,
    ConfigInvalid = 0x07,
    MemoryAllocationFailed = 0x08,
    InterruptConfigFailed = 0x09,
    PowerManagementFailed = 0x0A,
}

/// IMU data packet (mirrors `struct imu_data_packet`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C, packed)]
pub struct ImuDataPacket {
    pub timestamp: u32,
    pub accel_x: i16,
    pub accel_y: i16,
    pub accel_z: i16,
    pub motion_status: u8,
    pub battery_level: u8,
    pub checksum: u16,
}

impl ImuDataPacket {
    pub fn new(
        timestamp: u32,
        accel_x: i16,
        accel_y: i16,
        accel_z: i16,
        motion_status: u8,
        battery_level: u8,
    ) -> Self {
        let mut packet = Self {
            timestamp,
            accel_x,
            accel_y,
            accel_z,
            motion_status,
            battery_level,
            checksum: 0,
        };
        packet.checksum = packet.compute_checksum();
        packet
    }

    pub fn compute_checksum(&self) -> u16 {
        // Simple additive checksum similar to the C style.
        // Sum all bytes except checksum field itself.
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (self as *const Self).cast::<u8>(),
                core::mem::size_of::<Self>(),
            )
        };

        let len_without_checksum = bytes.len().saturating_sub(core::mem::size_of::<u16>());
        let mut sum: u16 = 0;
        for &b in &bytes[..len_without_checksum] {
            sum = sum.wrapping_add(b as u16);
        }
        sum
    }
}

/// System message for the unified message bus (pub/sub).
#[derive(Debug, Clone, Copy)]
pub enum SystemMessage {
    /// State machine state changed.
    StateChanged { from: SystemState, to: SystemState },
    /// Motion verified by software (passed magnitude threshold).
    MotionVerified { accel: [i16; 3], magnitude_sq: i64 },
    /// BLE connection state changed.
    BleConnectionChanged { connected: bool },
    /// Timeout event (from state machine timer).
    Timeout,
    /// Configuration parameters changed.
    ConfigChanged,
    /// System error occurred.
    Error(SystemError),
}

/// System status snapshot (subset of `struct system_status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemStatus {
    pub current_state: SystemState,
    pub uptime_seconds: u32,
    pub deep_sleep_count: u32,
    pub motion_detect_count: u32,
    pub ble_connect_count: u32,
    pub battery_percentage: u8,
    pub battery_voltage_mv: u16,
}
