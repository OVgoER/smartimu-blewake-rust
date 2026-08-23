#![no_std]

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum BoardRole {
    PoseBoard = 1,
    ControllerBoard = 2,
}

impl BoardRole {
    pub const fn peer(self) -> Self {
        match self {
            Self::PoseBoard => Self::ControllerBoard,
            Self::ControllerBoard => Self::PoseBoard,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DeviceId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SessionId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Sequence(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct TimestampMs(pub u64);

impl TimestampMs {
    pub const ZERO: Self = Self(0);

    pub const fn from_ms(value: u64) -> Self {
        Self(value)
    }

    pub const fn as_ms(self) -> u64 {
        self.0
    }

    pub fn elapsed_since(self, earlier: Self) -> Option<u64> {
        self.0.checked_sub(earlier.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DurationMs(pub u32);

impl DurationMs {
    pub const fn from_ms(value: u32) -> Self {
        Self(value)
    }

    pub const fn as_ms(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum BoardLifecycle {
    Booting = 1,
    Pairing = 2,
    Linking = 3,
    ConnectedIdle = 4,
    Streaming = 5,
    RequestingStream = 6,
    ReceivingStream = 7,
    ShuttingDown = 8,
    Fault = 9,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum LinkState {
    Unpaired = 1,
    Pairing = 2,
    Paired = 3,
    Handshaking = 4,
    Stable = 5,
    Timeout = 6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum PowerState {
    On = 1,
    LowBattery = 2,
    CriticalBattery = 3,
    PoweringOff = 4,
    Off = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum StreamState {
    Stopped = 1,
    Requested = 2,
    Active = 3,
    Stale = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ErrorCode {
    None = 0,
    ConfigInvalid = 1,
    EspNowInitFailed = 2,
    PeerRejected = 3,
    ProtocolMismatch = 4,
    AckTimeout = 5,
    LinkTimeout = 6,
    ImuInitFailed = 7,
    ImuRuntimeFailed = 8,
    BatteryCritical = 9,
    ActionLoopDetected = 10,
    IllegalEvent = 11,
    ActionFailed = 12,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceProfile {
    pub button: ButtonTimingConfig,
    pub battery: BatteryPolicyConfig,
    pub link: LinkTimingConfig,
    pub imu_stream: ImuStreamConfig,
    pub actor: ActorConfig,
    pub scheduler: SchedulerConfig,
    pub led: LedPolicyConfig,
}

impl DeviceProfile {
    pub const fn default_for_role(role: BoardRole) -> Self {
        match role {
            BoardRole::PoseBoard => Self::default_pose_board(),
            BoardRole::ControllerBoard => Self::default_controller_board(),
        }
    }

    pub const fn default_pose_board() -> Self {
        Self {
            button: ButtonTimingConfig::DEFAULT,
            battery: BatteryPolicyConfig::DEFAULT,
            link: LinkTimingConfig::DEFAULT,
            imu_stream: ImuStreamConfig::DEFAULT,
            actor: ActorConfig::DEFAULT,
            scheduler: SchedulerConfig::DEFAULT,
            led: LedPolicyConfig::DEFAULT,
        }
    }

    pub const fn default_controller_board() -> Self {
        Self {
            button: ButtonTimingConfig::DEFAULT,
            battery: BatteryPolicyConfig::DEFAULT,
            link: LinkTimingConfig::DEFAULT,
            imu_stream: ImuStreamConfig::DEFAULT,
            actor: ActorConfig::DEFAULT,
            scheduler: SchedulerConfig::DEFAULT,
            led: LedPolicyConfig::DEFAULT,
        }
    }

    pub fn validate(&self) -> Result<(), ErrorCode> {
        if self.button.power_on_hold_ms == 0
            || self.button.pairing_hold_ms == 0
            || self.button.shutdown_hold_ms == 0
            || self.button.debounce_ms == 0
            || self.battery.critical_battery_mv >= self.battery.low_battery_mv
            || self.battery.shutdown_confirm_samples == 0
            || self.link.heartbeat_interval_ms == 0
            || self.link.heartbeat_timeout_ms <= self.link.heartbeat_interval_ms
            || self.link.stable_heartbeat_count == 0
            || self.link.control_retry_count == 0
            || self.imu_stream.default_rate_hz == 0
            || self.imu_stream.stream_lease_ms <= self.link.heartbeat_interval_ms
            || self.actor.max_internal_events_per_turn == 0
            || self.scheduler.tick_ms == 0
            || self.scheduler.alive_log_interval_ms == 0
            || !self.led.is_valid()
        {
            return Err(ErrorCode::ConfigInvalid);
        }

        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonTimingConfig {
    pub power_on_hold_ms: u32,
    pub pairing_hold_ms: u32,
    pub shutdown_hold_ms: u32,
    pub debounce_ms: u32,
}

impl ButtonTimingConfig {
    pub const DEFAULT: Self = Self {
        power_on_hold_ms: 800,
        pairing_hold_ms: 3000,
        shutdown_hold_ms: 1600,
        debounce_ms: 40,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryPolicyConfig {
    pub low_battery_mv: u16,
    pub critical_battery_mv: u16,
    pub battery_sample_interval_ms: u32,
    pub shutdown_confirm_samples: u8,
}

impl BatteryPolicyConfig {
    pub const DEFAULT: Self = Self {
        low_battery_mv: 3400,
        critical_battery_mv: 3200,
        battery_sample_interval_ms: 10_000,
        shutdown_confirm_samples: 3,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkTimingConfig {
    pub heartbeat_interval_ms: u32,
    pub heartbeat_timeout_ms: u32,
    pub stable_heartbeat_count: u8,
    pub pairing_window_ms: u32,
    pub reconnect_interval_ms: u32,
    pub control_ack_timeout_ms: u32,
    pub control_retry_count: u8,
}

impl LinkTimingConfig {
    pub const DEFAULT: Self = Self {
        heartbeat_interval_ms: 500,
        heartbeat_timeout_ms: 2500,
        stable_heartbeat_count: 3,
        pairing_window_ms: 30_000,
        reconnect_interval_ms: 1000,
        control_ack_timeout_ms: 300,
        control_retry_count: 3,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImuStreamConfig {
    pub default_rate_hz: u16,
    pub stream_lease_ms: u32,
    pub telemetry_stale_timeout_ms: u32,
    pub include_quaternion: bool,
    pub include_raw_accel: bool,
    pub include_raw_gyro: bool,
}

impl ImuStreamConfig {
    pub const DEFAULT: Self = Self {
        default_rate_hz: 100,
        stream_lease_ms: 3000,
        telemetry_stale_timeout_ms: 1000,
        include_quaternion: true,
        include_raw_accel: false,
        include_raw_gyro: false,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActorConfig {
    pub max_internal_events_per_turn: u8,
}

impl ActorConfig {
    pub const DEFAULT: Self = Self {
        max_internal_events_per_turn: 8,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchedulerConfig {
    pub tick_ms: u32,
    pub alive_log_interval_ms: u32,
}

impl SchedulerConfig {
    pub const DEFAULT: Self = Self {
        tick_ms: 50,
        alive_log_interval_ms: 1000,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedPolicyConfig {
    pub boot_period_ms: u32,
    pub boot_on_ms: u32,
    pub pairing_period_ms: u32,
    pub pairing_on_ms: u32,
    pub linking_period_ms: u32,
    pub linking_on_ms: u32,
    pub linking_gap_ms: u32,
    pub connected_period_ms: u32,
    pub connected_on_ms: u32,
    pub streaming_period_ms: u32,
    pub streaming_on_ms: u32,
    pub low_battery_period_ms: u32,
    pub low_battery_on_ms: u32,
    pub shutdown_period_ms: u32,
    pub shutdown_on_ms: u32,
    pub shutdown_total_ms: u32,
    pub fault_period_ms: u32,
    pub fault_on_ms: u32,
    pub fault_gap_ms: u32,
}

impl LedPolicyConfig {
    pub const DEFAULT: Self = Self {
        boot_period_ms: 2000,
        boot_on_ms: 1000,
        pairing_period_ms: 250,
        pairing_on_ms: 125,
        linking_period_ms: 1600,
        linking_on_ms: 120,
        linking_gap_ms: 300,
        connected_period_ms: 2000,
        connected_on_ms: 80,
        streaming_period_ms: 1000,
        streaming_on_ms: 940,
        low_battery_period_ms: 1500,
        low_battery_on_ms: 250,
        shutdown_period_ms: 150,
        shutdown_on_ms: 75,
        shutdown_total_ms: 1200,
        fault_period_ms: 3000,
        fault_on_ms: 120,
        fault_gap_ms: 300,
    };

    pub const LEGACY_DEFAULT: Self = Self {
        boot_period_ms: 1000,
        boot_on_ms: 500,
        pairing_period_ms: 250,
        pairing_on_ms: 125,
        linking_period_ms: 1200,
        linking_on_ms: 90,
        linking_gap_ms: 180,
        connected_period_ms: 2000,
        connected_on_ms: 80,
        streaming_period_ms: 500,
        streaming_on_ms: 60,
        low_battery_period_ms: 1500,
        low_battery_on_ms: 250,
        shutdown_period_ms: 150,
        shutdown_on_ms: 75,
        shutdown_total_ms: 1200,
        fault_period_ms: 3000,
        fault_on_ms: 120,
        fault_gap_ms: 300,
    };

    pub const fn is_valid(&self) -> bool {
        nonzero_on_less_than_period(self.boot_period_ms, self.boot_on_ms)
            && nonzero_on_less_than_period(self.pairing_period_ms, self.pairing_on_ms)
            && nonzero_on_less_than_period(self.linking_period_ms, self.linking_on_ms)
            && self.linking_gap_ms > self.linking_on_ms
            && self.linking_gap_ms <= self.linking_period_ms.saturating_sub(self.linking_on_ms)
            && nonzero_on_less_than_period(self.connected_period_ms, self.connected_on_ms)
            && nonzero_on_less_than_period(self.streaming_period_ms, self.streaming_on_ms)
            && nonzero_on_less_than_period(self.low_battery_period_ms, self.low_battery_on_ms)
            && nonzero_on_less_than_period(self.shutdown_period_ms, self.shutdown_on_ms)
            && self.shutdown_total_ms > 0
            && nonzero_on_less_than_period(self.fault_period_ms, self.fault_on_ms)
            && self.fault_gap_ms > self.fault_on_ms
            && self.fault_period_ms / self.fault_gap_ms >= 9
    }

    pub const fn sanitized(self) -> Self {
        if self.is_legacy_default() {
            Self::DEFAULT
        } else if self.is_valid() {
            self
        } else {
            Self::DEFAULT
        }
    }

    pub const fn is_legacy_default(&self) -> bool {
        self.boot_period_ms == Self::LEGACY_DEFAULT.boot_period_ms
            && self.boot_on_ms == Self::LEGACY_DEFAULT.boot_on_ms
            && self.pairing_period_ms == Self::LEGACY_DEFAULT.pairing_period_ms
            && self.pairing_on_ms == Self::LEGACY_DEFAULT.pairing_on_ms
            && self.linking_period_ms == Self::LEGACY_DEFAULT.linking_period_ms
            && self.linking_on_ms == Self::LEGACY_DEFAULT.linking_on_ms
            && self.linking_gap_ms == Self::LEGACY_DEFAULT.linking_gap_ms
            && self.connected_period_ms == Self::LEGACY_DEFAULT.connected_period_ms
            && self.connected_on_ms == Self::LEGACY_DEFAULT.connected_on_ms
            && self.streaming_period_ms == Self::LEGACY_DEFAULT.streaming_period_ms
            && self.streaming_on_ms == Self::LEGACY_DEFAULT.streaming_on_ms
            && self.low_battery_period_ms == Self::LEGACY_DEFAULT.low_battery_period_ms
            && self.low_battery_on_ms == Self::LEGACY_DEFAULT.low_battery_on_ms
            && self.shutdown_period_ms == Self::LEGACY_DEFAULT.shutdown_period_ms
            && self.shutdown_on_ms == Self::LEGACY_DEFAULT.shutdown_on_ms
            && self.shutdown_total_ms == Self::LEGACY_DEFAULT.shutdown_total_ms
            && self.fault_period_ms == Self::LEGACY_DEFAULT.fault_period_ms
            && self.fault_on_ms == Self::LEGACY_DEFAULT.fault_on_ms
            && self.fault_gap_ms == Self::LEGACY_DEFAULT.fault_gap_ms
    }
}

const fn nonzero_on_less_than_period(period_ms: u32, on_ms: u32) -> bool {
    period_ms > 0 && on_ms > 0 && on_ms < period_ms
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSnapshot {
    pub schema_version: u16,
    pub profile_version: u32,
    pub profile: DeviceProfile,
}

impl ProfileSnapshot {
    pub fn validated_or_default(self, role: BoardRole) -> Self {
        if self.profile.validate().is_ok() {
            self
        } else {
            Self {
                schema_version: self.schema_version,
                profile_version: self.profile_version,
                profile: DeviceProfile::default_for_role(role),
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardConfigDto {
    pub schema_version: u16,
    pub profile_version: u32,
    pub target_role: BoardRole,
    pub profile: DeviceProfile,
}

impl BoardConfigDto {
    pub fn into_snapshot(self) -> Result<ProfileSnapshot, ErrorCode> {
        self.profile.validate()?;
        Ok(ProfileSnapshot {
            schema_version: self.schema_version,
            profile_version: self.profile_version,
            profile: self.profile,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoseTelemetry {
    pub sequence: Sequence,
    pub timestamp_ms: TimestampMs,
    pub quaternion: Option<[i16; 4]>,
    pub raw_accel: Option<[i16; 3]>,
    pub raw_gyro: Option<[i16; 3]>,
    pub battery_mv: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeartbeatStatus {
    pub lifecycle: BoardLifecycle,
    pub link_state: LinkState,
    pub power_state: PowerState,
    pub stream_state: StreamState,
    pub battery_mv: u16,
    pub last_error: ErrorCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemotePoseBoardSnapshot {
    pub device_id: DeviceId,
    pub link_state: LinkState,
    pub lifecycle: BoardLifecycle,
    pub power_state: PowerState,
    pub stream_state: StreamState,
    pub battery_mv: u16,
    pub last_heartbeat_ms: TimestampMs,
    pub last_telemetry_ms: TimestampMs,
    pub last_sequence: Sequence,
    pub last_error: ErrorCode,
}

impl Default for RemotePoseBoardSnapshot {
    fn default() -> Self {
        Self {
            device_id: DeviceId(0),
            link_state: LinkState::Unpaired,
            lifecycle: BoardLifecycle::Booting,
            power_state: PowerState::On,
            stream_state: StreamState::Stopped,
            battery_mv: 0,
            last_heartbeat_ms: TimestampMs::ZERO,
            last_telemetry_ms: TimestampMs::ZERO,
            last_sequence: Sequence(0),
            last_error: ErrorCode::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteControllerBoardSession {
    pub device_id: DeviceId,
    pub mac: [u8; 6],
    pub protocol_version: u8,
    pub session_id: SessionId,
    pub last_heartbeat_ms: TimestampMs,
    pub last_command_sequence: Sequence,
    pub stream_requested: bool,
    pub stream_lease_until_ms: TimestampMs,
    pub power_state: PowerState,
    pub last_error: ErrorCode,
}

impl Default for RemoteControllerBoardSession {
    fn default() -> Self {
        Self {
            device_id: DeviceId(0),
            mac: [0; 6],
            protocol_version: PROTOCOL_VERSION,
            session_id: SessionId(0),
            last_heartbeat_ms: TimestampMs::ZERO,
            last_command_sequence: Sequence(0),
            stream_requested: false,
            stream_lease_until_ms: TimestampMs::ZERO,
            power_state: PowerState::On,
            last_error: ErrorCode::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_profile_snapshot_falls_back_to_role_default() {
        let mut invalid = DeviceProfile::default_pose_board();
        invalid.link.heartbeat_timeout_ms = invalid.link.heartbeat_interval_ms;
        let snapshot = ProfileSnapshot {
            schema_version: 1,
            profile_version: 3,
            profile: invalid,
        };

        let restored = snapshot.validated_or_default(BoardRole::PoseBoard);

        assert_eq!(restored.schema_version, 1);
        assert_eq!(restored.profile_version, 3);
        assert_eq!(restored.profile, DeviceProfile::default_pose_board());
    }

    #[test]
    fn led_policy_rejects_always_on_timing() {
        let mut invalid = DeviceProfile::default_pose_board();
        invalid.led.streaming_on_ms = invalid.led.streaming_period_ms;
        let snapshot = ProfileSnapshot {
            schema_version: 1,
            profile_version: 4,
            profile: invalid,
        };

        let restored = snapshot.validated_or_default(BoardRole::PoseBoard);

        assert_eq!(restored.profile_version, 4);
        assert_eq!(restored.profile.led, LedPolicyConfig::DEFAULT);
    }
}
