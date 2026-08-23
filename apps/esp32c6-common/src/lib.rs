#![no_std]

use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use esp_hal::gpio::{Level, Output, OutputConfig, OutputPin};
use esp_println::println;
use esp_radio::{
    Controller,
    esp_now::{EspNow, EspNowWifiInterface},
    wifi::{ClientConfig, Config as WifiConfig, ModeConfig, WifiController},
};
use esp_storage::{FlashStorage, FlashStorageError};
use smartimu_controller_board::ControllerBoardPorts;
use smartimu_core::{
    BoardConfigDto, BoardLifecycle, BoardRole, DeviceId, DeviceProfile, ErrorCode, LedPolicyConfig,
    PROTOCOL_VERSION, PoseTelemetry, PowerState, ProfileSnapshot, Sequence, SessionId, TimestampMs,
};
use smartimu_link::PeerInfo;
use smartimu_link_espnow::{EspNowConfig, EspNowDriver, EspNowDriverError, ReceivedFrame};
use smartimu_pose_board::PoseBoardPorts;
use smartimu_state::BoardStatusSnapshot;

pub const ESPNOW_CHANNEL: u8 = 6;

pub const POSE_PORT: &str = "COM3";
pub const POSE_MAC: [u8; 6] = [0x98, 0xa3, 0x16, 0xa0, 0xad, 0xc0];
pub const POSE_DEVICE_ID: DeviceId = DeviceId(0x98a3_16a0_adc0);

pub const CONTROLLER_PORT: &str = "COM7";
pub const CONTROLLER_MAC: [u8; 6] = [0x58, 0x8c, 0x81, 0x3c, 0x6f, 0x24];
pub const CONTROLLER_DEVICE_ID: DeviceId = DeviceId(0x588c_813c_6f24);

pub const SESSION_ID: SessionId = SessionId(1);
pub const FIRST_SEQUENCE: Sequence = Sequence(1);

pub const MPU6050_ADDRESS: u8 = 0x68;
pub const MPU6050_INT_GPIO: u8 = 3;
pub const MPU6050_SCL_GPIO: u8 = 7;
pub const MPU6050_SDA_GPIO: u8 = 6;
pub const STATUS_LED_GPIO: u8 = 22;
pub const RED_LED_GPIO: u8 = 21;
pub const DEFAULT_BATTERY_MV: u16 = 3900;

const STORE_MAGIC: u32 = 0x5349_4d55;
const STORE_FORMAT_VERSION: u16 = 1;
const STORE_KIND_PROFILE: u16 = 1;
const STORE_KIND_PEER: u16 = 2;
const STORE_RECORD_HEADER_LEN: usize = 16;
const STORE_RECORD_CAPACITY: usize = 512;
const STORE_PROFILE_OFFSET_FROM_END: u32 = FlashStorage::SECTOR_SIZE * 2;
const STORE_PEER_OFFSET_FROM_END: u32 = FlashStorage::SECTOR_SIZE;

const MPU6050_REG_WHO_AM_I: u8 = 0x75;
const MPU6050_REG_PWR_MGMT_1: u8 = 0x6b;
const MPU6050_REG_ACCEL_XOUT_H: u8 = 0x3b;

pub struct Mpu6050<I2C> {
    i2c: I2C,
}

impl<I2C> Mpu6050<I2C>
where
    I2C: embedded_hal::i2c::I2c,
{
    pub fn new(i2c: I2C) -> Self {
        Self { i2c }
    }

    pub fn init(&mut self) -> Result<(), ErrorCode> {
        let mut who = [0u8; 1];
        let mut detected = false;
        for _ in 0..8 {
            if self
                .i2c
                .write_read(MPU6050_ADDRESS, &[MPU6050_REG_WHO_AM_I], &mut who)
                .is_ok()
            {
                detected = true;
                break;
            }
        }
        if !detected {
            return Err(ErrorCode::ImuInitFailed);
        }
        if who[0] != 0x68 {
            println!("mpu6050 unexpected who_am_i=0x{:02x}", who[0]);
            return Err(ErrorCode::ImuInitFailed);
        }
        let mut awake = false;
        for _ in 0..8 {
            if self
                .i2c
                .write(MPU6050_ADDRESS, &[MPU6050_REG_PWR_MGMT_1, 0x00])
                .is_ok()
            {
                awake = true;
                break;
            }
        }
        if !awake {
            return Err(ErrorCode::ImuInitFailed);
        }
        println!("mpu6050 initialized who_am_i=0x{:02x}", who[0]);
        Ok(())
    }

    pub fn read_telemetry(
        &mut self,
        sequence: Sequence,
        timestamp_ms: TimestampMs,
    ) -> Result<PoseTelemetry, ErrorCode> {
        let mut raw = [0u8; 14];
        self.i2c
            .write_read(MPU6050_ADDRESS, &[MPU6050_REG_ACCEL_XOUT_H], &mut raw)
            .map_err(|_| ErrorCode::ImuRuntimeFailed)?;

        Ok(PoseTelemetry {
            sequence,
            timestamp_ms,
            quaternion: None,
            raw_accel: Some([
                be_i16(raw[0], raw[1]),
                be_i16(raw[2], raw[3]),
                be_i16(raw[4], raw[5]),
            ]),
            raw_gyro: Some([
                be_i16(raw[8], raw[9]),
                be_i16(raw[10], raw[11]),
                be_i16(raw[12], raw[13]),
            ]),
            battery_mv: DEFAULT_BATTERY_MV,
        })
    }
}

const fn be_i16(high: u8, low: u8) -> i16 {
    i16::from_be_bytes([high, low])
}

pub struct GpioStatusLed<'d> {
    pin: Output<'d>,
    polarity: LedPolarity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedPolarity {
    ActiveHigh,
    ActiveLow,
}

impl<'d> GpioStatusLed<'d> {
    pub fn new(pin: impl OutputPin + 'd) -> Self {
        Self::common_cathode(pin)
    }

    pub fn common_cathode(pin: impl OutputPin + 'd) -> Self {
        Self::with_polarity(pin, LedPolarity::ActiveHigh)
    }

    pub fn common_anode(pin: impl OutputPin + 'd) -> Self {
        Self::with_polarity(pin, LedPolarity::ActiveLow)
    }

    pub fn with_polarity(pin: impl OutputPin + 'd, polarity: LedPolarity) -> Self {
        let inactive = match polarity {
            LedPolarity::ActiveHigh => Level::Low,
            LedPolarity::ActiveLow => Level::High,
        };
        Self {
            pin: Output::new(pin, inactive, OutputConfig::default()),
            polarity,
        }
    }

    pub fn on(&mut self) {
        match self.polarity {
            LedPolarity::ActiveHigh => self.pin.set_high(),
            LedPolarity::ActiveLow => self.pin.set_low(),
        }
    }

    pub fn off(&mut self) {
        match self.polarity {
            LedPolarity::ActiveHigh => self.pin.set_low(),
            LedPolarity::ActiveLow => self.pin.set_high(),
        }
    }

    pub fn toggle(&mut self) {
        self.pin.toggle();
    }

    pub fn apply(&mut self, on: bool) {
        if on {
            self.on();
        } else {
            self.off();
        }
    }
}

pub struct DualGpioStatusLed<'d> {
    status: GpioStatusLed<'d>,
    red: GpioStatusLed<'d>,
}

impl<'d> DualGpioStatusLed<'d> {
    pub fn new(status: impl OutputPin + 'd, red: impl OutputPin + 'd) -> Self {
        Self::common_cathode(status, red)
    }

    pub fn common_cathode(status: impl OutputPin + 'd, red: impl OutputPin + 'd) -> Self {
        Self {
            status: GpioStatusLed::common_cathode(status),
            red: GpioStatusLed::common_cathode(red),
        }
    }

    pub fn common_anode(status: impl OutputPin + 'd, red: impl OutputPin + 'd) -> Self {
        Self {
            status: GpioStatusLed::common_anode(status),
            red: GpioStatusLed::common_anode(red),
        }
    }

    pub fn off(&mut self) {
        self.status.off();
        self.red.off();
    }

    pub fn apply(&mut self, output: StatusLedOutput) {
        self.status.apply(output.status_on);
        self.red.apply(output.red_on);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusLedOutput {
    pub status_on: bool,
    pub red_on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusLedPattern {
    SlowBlink,
    FastBlink,
    DoubleBlink,
    IdleShortBlink,
    StreamingHeartbeat,
    LowBatterySlowBlink,
    CriticalBatteryFastBlink,
    ShutdownBurstThenOff,
    FaultCode(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusLedPolicy {
    pattern: StatusLedPattern,
    config: LedPolicyConfig,
}

impl StatusLedPolicy {
    pub const fn new(config: LedPolicyConfig) -> Self {
        Self {
            pattern: StatusLedPattern::SlowBlink,
            config: config.sanitized(),
        }
    }

    pub const fn from_profile(profile: DeviceProfile) -> Self {
        Self::new(profile.led)
    }

    pub fn update(&mut self, status: BoardStatusSnapshot) {
        self.pattern = pattern_for_status(status);
    }

    pub fn drive(&self, led: &mut GpioStatusLed<'_>, elapsed_ms: u32) {
        let output = self.output(elapsed_ms);
        led.apply(output.status_on || output.red_on);
    }

    pub fn drive_dual(&self, led: &mut DualGpioStatusLed<'_>, elapsed_ms: u32) {
        led.apply(self.output(elapsed_ms));
    }

    pub fn output(&self, elapsed_ms: u32) -> StatusLedOutput {
        match self.pattern {
            StatusLedPattern::SlowBlink
            | StatusLedPattern::FastBlink
            | StatusLedPattern::DoubleBlink
            | StatusLedPattern::IdleShortBlink
            | StatusLedPattern::StreamingHeartbeat => StatusLedOutput {
                status_on: self.is_on(elapsed_ms),
                red_on: false,
            },
            StatusLedPattern::LowBatterySlowBlink | StatusLedPattern::CriticalBatteryFastBlink => {
                StatusLedOutput {
                    status_on: false,
                    red_on: self.is_on(elapsed_ms),
                }
            }
            StatusLedPattern::FaultCode(_) => StatusLedOutput {
                status_on: false,
                red_on: self.is_on(elapsed_ms),
            },
            StatusLedPattern::ShutdownBurstThenOff => {
                let on = self.is_on(elapsed_ms);
                StatusLedOutput {
                    status_on: on,
                    red_on: on,
                }
            }
        }
    }

    fn is_on(&self, elapsed_ms: u32) -> bool {
        match self.pattern {
            StatusLedPattern::SlowBlink => blink(
                elapsed_ms,
                self.config.boot_period_ms,
                self.config.boot_on_ms,
            ),
            StatusLedPattern::FastBlink => blink(
                elapsed_ms,
                self.config.pairing_period_ms,
                self.config.pairing_on_ms,
            ),
            StatusLedPattern::DoubleBlink => double_blink(
                elapsed_ms,
                self.config.linking_period_ms,
                self.config.linking_on_ms,
                self.config.linking_gap_ms,
            ),
            StatusLedPattern::IdleShortBlink => blink(
                elapsed_ms,
                self.config.connected_period_ms,
                self.config.connected_on_ms,
            ),
            StatusLedPattern::StreamingHeartbeat => blink(
                elapsed_ms,
                self.config.streaming_period_ms,
                self.config.streaming_on_ms,
            ),
            StatusLedPattern::LowBatterySlowBlink => blink(
                elapsed_ms,
                self.config.low_battery_period_ms,
                self.config.low_battery_on_ms,
            ),
            StatusLedPattern::CriticalBatteryFastBlink => blink(
                elapsed_ms,
                self.config.pairing_period_ms,
                self.config.pairing_on_ms,
            ),
            StatusLedPattern::ShutdownBurstThenOff => shutdown_burst(
                elapsed_ms,
                self.config.shutdown_total_ms,
                self.config.shutdown_period_ms,
                self.config.shutdown_on_ms,
            ),
            StatusLedPattern::FaultCode(code) => fault_code(
                elapsed_ms,
                code,
                self.config.fault_period_ms,
                self.config.fault_gap_ms,
                self.config.fault_on_ms,
            ),
        }
    }
}

pub fn pattern_for_status(status: BoardStatusSnapshot) -> StatusLedPattern {
    if status.lifecycle == BoardLifecycle::Fault {
        return StatusLedPattern::FaultCode(error_blink_count(status.last_error));
    }
    if status.lifecycle == BoardLifecycle::ShuttingDown {
        return StatusLedPattern::ShutdownBurstThenOff;
    }
    if status.power_state == PowerState::CriticalBattery {
        return StatusLedPattern::CriticalBatteryFastBlink;
    }
    if status.power_state == PowerState::LowBattery {
        return StatusLedPattern::LowBatterySlowBlink;
    }

    match status.lifecycle {
        BoardLifecycle::Booting => StatusLedPattern::SlowBlink,
        BoardLifecycle::Pairing => StatusLedPattern::FastBlink,
        BoardLifecycle::Linking => StatusLedPattern::DoubleBlink,
        BoardLifecycle::ConnectedIdle => StatusLedPattern::IdleShortBlink,
        BoardLifecycle::RequestingStream => StatusLedPattern::DoubleBlink,
        BoardLifecycle::Streaming | BoardLifecycle::ReceivingStream => {
            StatusLedPattern::StreamingHeartbeat
        }
        BoardLifecycle::ShuttingDown | BoardLifecycle::Fault => unreachable!(),
    }
}

const fn blink(elapsed_ms: u32, period_ms: u32, on_ms: u32) -> bool {
    if period_ms == 0 || on_ms == 0 || on_ms >= period_ms {
        return false;
    }
    elapsed_ms % period_ms < on_ms
}

const fn double_blink(elapsed_ms: u32, period_ms: u32, on_ms: u32, gap_ms: u32) -> bool {
    if period_ms == 0 || on_ms == 0 || on_ms >= period_ms || gap_ms <= on_ms {
        return false;
    }
    let phase = elapsed_ms % period_ms;
    phase < on_ms || (phase >= gap_ms && phase < gap_ms.saturating_add(on_ms))
}

const fn shutdown_burst(elapsed_ms: u32, total_ms: u32, period_ms: u32, on_ms: u32) -> bool {
    elapsed_ms < total_ms && blink(elapsed_ms, period_ms, on_ms)
}

const fn fault_code(elapsed_ms: u32, code: u8, period_ms: u32, gap_ms: u32, on_ms: u32) -> bool {
    if period_ms == 0 || gap_ms == 0 || on_ms == 0 || on_ms >= gap_ms {
        return false;
    }
    let count = if code == 0 { 1 } else { code };
    let phase = elapsed_ms % period_ms;
    let slot = phase / gap_ms;
    let within_slot = phase % gap_ms;
    slot < count as u32 && within_slot < on_ms
}

const fn error_blink_count(error: ErrorCode) -> u8 {
    let value = error as u8;
    if value == 0 {
        1
    } else if value > 9 {
        9
    } else {
        value
    }
}

pub fn peer_for(role: BoardRole) -> PeerInfo {
    match role {
        BoardRole::PoseBoard => PeerInfo {
            role: BoardRole::ControllerBoard,
            device_id: CONTROLLER_DEVICE_ID,
            mac: CONTROLLER_MAC,
        },
        BoardRole::ControllerBoard => PeerInfo {
            role: BoardRole::PoseBoard,
            device_id: POSE_DEVICE_ID,
            mac: POSE_MAC,
        },
    }
}

pub fn espnow_config(role: BoardRole, local_mac: [u8; 6]) -> EspNowConfig {
    EspNowConfig {
        channel: ESPNOW_CHANNEL,
        local_role: role,
        local_device_id: device_id_for(role),
        local_mac,
    }
}

pub const fn device_id_for(role: BoardRole) -> DeviceId {
    match role {
        BoardRole::PoseBoard => POSE_DEVICE_ID,
        BoardRole::ControllerBoard => CONTROLLER_DEVICE_ID,
    }
}

pub fn announce(role: BoardRole, mac: [u8; 6]) {
    println!(
        "smartimu {:?} boot protocol={} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        role, PROTOCOL_VERSION, mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    );
}

#[derive(Debug)]
pub struct RuntimeStore {
    role: BoardRole,
    profile: ProfileSnapshot,
    peer: Option<PeerInfo>,
    flash: Option<FlashStorage>,
}

impl RuntimeStore {
    pub fn new(role: BoardRole) -> Self {
        Self {
            role,
            profile: ProfileSnapshot {
                schema_version: 1,
                profile_version: 1,
                profile: DeviceProfile::default_for_role(role),
            },
            peer: None,
            flash: None,
        }
    }

    pub fn flash(role: BoardRole) -> Self {
        let mut store = Self {
            flash: Some(FlashStorage::new()),
            ..Self::new(role)
        };
        store.profile = store.read_profile_from_flash().unwrap_or(store.profile);
        store.peer = store.read_peer_from_flash().unwrap_or(None);
        println!(
            "store flash backend role={:?} profile_version={} peer_loaded={}",
            role,
            store.profile.profile_version,
            store.peer.is_some()
        );
        store
    }

    pub fn load_profile(&self) -> ProfileSnapshot {
        self.profile.validated_or_default(self.role)
    }

    pub fn save_profile(&mut self, snapshot: ProfileSnapshot) -> Result<(), ErrorCode> {
        snapshot.profile.validate()?;
        if self.profile == snapshot {
            println!(
                "store profile unchanged role={:?} version={}",
                self.role, snapshot.profile_version
            );
            return Ok(());
        }
        self.write_record(STORE_KIND_PROFILE, &snapshot)?;
        self.profile = snapshot;
        println!(
            "store profile role={:?} schema={} version={}",
            self.role, snapshot.schema_version, snapshot.profile_version
        );
        Ok(())
    }

    pub fn load_peer(&self) -> Option<PeerInfo> {
        self.peer
    }

    pub fn save_peer(&mut self, peer: PeerInfo) -> Result<(), ErrorCode> {
        if self.peer == Some(peer) {
            println!(
                "store peer unchanged role={:?} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                peer.role,
                peer.mac[0],
                peer.mac[1],
                peer.mac[2],
                peer.mac[3],
                peer.mac[4],
                peer.mac[5]
            );
            return Ok(());
        }
        self.write_record(STORE_KIND_PEER, &peer)?;
        self.peer = Some(peer);
        println!(
            "store peer role={:?} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            peer.role, peer.mac[0], peer.mac[1], peer.mac[2], peer.mac[3], peer.mac[4], peer.mac[5]
        );
        Ok(())
    }

    pub fn clear_peer(&mut self) -> Result<(), ErrorCode> {
        self.erase_record(STORE_KIND_PEER)?;
        self.peer = None;
        println!("store peer cleared role={:?}", self.role);
        Ok(())
    }

    pub fn restore_factory_profile(&mut self) -> Result<(), ErrorCode> {
        let snapshot = ProfileSnapshot {
            schema_version: 1,
            profile_version: self.profile.profile_version.saturating_add(1),
            profile: DeviceProfile::default_for_role(self.role),
        };
        self.write_record(STORE_KIND_PROFILE, &snapshot)?;
        self.profile = snapshot;
        println!("store profile restored role={:?}", self.role);
        Ok(())
    }

    fn read_profile_from_flash(&mut self) -> Result<ProfileSnapshot, ErrorCode> {
        let snapshot: ProfileSnapshot = self.read_record(STORE_KIND_PROFILE)?;
        snapshot.profile.validate()?;
        Ok(snapshot.validated_or_default(self.role))
    }

    fn read_peer_from_flash(&mut self) -> Result<Option<PeerInfo>, ErrorCode> {
        self.read_record(STORE_KIND_PEER).map(Some)
    }

    fn record_offset(&self, kind: u16) -> Option<u32> {
        let capacity = self.flash.as_ref()?.capacity() as u32;
        let from_end = match kind {
            STORE_KIND_PROFILE => STORE_PROFILE_OFFSET_FROM_END,
            STORE_KIND_PEER => STORE_PEER_OFFSET_FROM_END,
            _ => return None,
        };
        capacity.checked_sub(from_end)
    }

    fn read_record<T>(&mut self, kind: u16) -> Result<T, ErrorCode>
    where
        T: for<'de> serde::Deserialize<'de>,
    {
        let Some(offset) = self.record_offset(kind) else {
            return Err(ErrorCode::ActionFailed);
        };
        let Some(flash) = self.flash.as_mut() else {
            return Err(ErrorCode::ActionFailed);
        };

        let mut record = AlignedStoreRecord::erased();
        flash_read(flash, offset, &mut record.bytes)?;
        let header = StoreRecordHeader::decode(&record.bytes[..STORE_RECORD_HEADER_LEN])
            .ok_or(ErrorCode::ConfigInvalid)?;
        if header.magic != STORE_MAGIC
            || header.format_version != STORE_FORMAT_VERSION
            || header.kind != kind
            || header.len as usize > STORE_RECORD_CAPACITY - STORE_RECORD_HEADER_LEN
        {
            return Err(ErrorCode::ConfigInvalid);
        }
        let start = STORE_RECORD_HEADER_LEN;
        let end = start + header.len as usize;
        let payload = &record.bytes[start..end];
        if crc32(payload) != header.crc32 {
            return Err(ErrorCode::ConfigInvalid);
        }
        postcard::from_bytes(payload).map_err(|_| ErrorCode::ConfigInvalid)
    }

    fn write_record<T>(&mut self, kind: u16, value: &T) -> Result<(), ErrorCode>
    where
        T: serde::Serialize,
    {
        let Some(offset) = self.record_offset(kind) else {
            return Ok(());
        };
        let Some(flash) = self.flash.as_mut() else {
            return Ok(());
        };

        let mut record = AlignedStoreRecord::erased();
        let payload = postcard::to_slice(value, &mut record.bytes[STORE_RECORD_HEADER_LEN..])
            .map_err(|_| ErrorCode::ConfigInvalid)?;
        let header = StoreRecordHeader {
            magic: STORE_MAGIC,
            format_version: STORE_FORMAT_VERSION,
            kind,
            len: payload.len() as u16,
            crc32: crc32(payload),
        };
        header.encode(&mut record.bytes[..STORE_RECORD_HEADER_LEN]);

        flash_erase(flash, offset)?;
        flash_write(flash, offset, &record.bytes)?;
        Ok(())
    }

    fn erase_record(&mut self, kind: u16) -> Result<(), ErrorCode> {
        let Some(offset) = self.record_offset(kind) else {
            return Ok(());
        };
        let Some(flash) = self.flash.as_mut() else {
            return Ok(());
        };
        flash_erase(flash, offset)
    }
}

#[repr(align(4))]
struct AlignedStoreRecord {
    bytes: [u8; STORE_RECORD_CAPACITY],
}

impl AlignedStoreRecord {
    const fn erased() -> Self {
        Self {
            bytes: [0xff; STORE_RECORD_CAPACITY],
        }
    }
}

#[derive(Clone, Copy)]
struct StoreRecordHeader {
    magic: u32,
    format_version: u16,
    kind: u16,
    len: u16,
    crc32: u32,
}

impl StoreRecordHeader {
    fn encode(self, output: &mut [u8]) {
        output[0..4].copy_from_slice(&self.magic.to_le_bytes());
        output[4..6].copy_from_slice(&self.format_version.to_le_bytes());
        output[6..8].copy_from_slice(&self.kind.to_le_bytes());
        output[8..10].copy_from_slice(&self.len.to_le_bytes());
        output[10..14].copy_from_slice(&self.crc32.to_le_bytes());
        output[14..16].copy_from_slice(&[0, 0]);
    }

    fn decode(input: &[u8]) -> Option<Self> {
        Some(Self {
            magic: u32::from_le_bytes(input.get(0..4)?.try_into().ok()?),
            format_version: u16::from_le_bytes(input.get(4..6)?.try_into().ok()?),
            kind: u16::from_le_bytes(input.get(6..8)?.try_into().ok()?),
            len: u16::from_le_bytes(input.get(8..10)?.try_into().ok()?),
            crc32: u32::from_le_bytes(input.get(10..14)?.try_into().ok()?),
        })
    }
}

fn flash_read(flash: &mut FlashStorage, offset: u32, output: &mut [u8]) -> Result<(), ErrorCode> {
    flash.read(offset, output).map_err(store_error)
}

fn flash_erase(flash: &mut FlashStorage, offset: u32) -> Result<(), ErrorCode> {
    flash
        .erase(offset, offset + FlashStorage::SECTOR_SIZE)
        .map_err(store_error)
}

fn flash_write(flash: &mut FlashStorage, offset: u32, bytes: &[u8]) -> Result<(), ErrorCode> {
    flash.write(offset, bytes).map_err(store_error)
}

fn store_error(error: FlashStorageError) -> ErrorCode {
    println!("store flash error {:?}", error);
    ErrorCode::ActionFailed
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

#[derive(Debug, Clone, Copy)]
pub struct OptionalBoardHardware {
    power_button_configured: bool,
    power_latch_configured: bool,
    battery_adc_configured: bool,
}

impl OptionalBoardHardware {
    pub const fn stub() -> Self {
        Self {
            power_button_configured: false,
            power_latch_configured: false,
            battery_adc_configured: false,
        }
    }

    pub fn poll_power_button(&self, _elapsed_ms: u32) -> Option<smartimu_state::BoardEvent> {
        let _ = self.power_button_configured;
        None
    }

    pub fn release_power_latch(&self, role: BoardRole) -> Result<(), ErrorCode> {
        if self.power_latch_configured {
            println!("power latch release role={:?}", role);
        } else {
            println!(
                "power latch release requested role={:?} but gpio is not configured",
                role
            );
        }
        Ok(())
    }

    pub fn read_battery_mv(&self) -> Option<u16> {
        if self.battery_adc_configured {
            Some(DEFAULT_BATTERY_MV)
        } else {
            None
        }
    }
}

pub struct PoseBoardPlatform {
    pub store: RuntimeStore,
    pub hardware: OptionalBoardHardware,
}

impl PoseBoardPlatform {
    pub fn new(role: BoardRole, hardware: OptionalBoardHardware) -> Self {
        Self {
            store: RuntimeStore::new(role),
            hardware,
        }
    }

    pub fn with_store(store: RuntimeStore, hardware: OptionalBoardHardware) -> Self {
        Self { store, hardware }
    }
}

pub struct ControllerBoardPlatform {
    pub store: RuntimeStore,
    pub hardware: OptionalBoardHardware,
}

impl ControllerBoardPlatform {
    pub fn new(role: BoardRole, hardware: OptionalBoardHardware) -> Self {
        Self {
            store: RuntimeStore::new(role),
            hardware,
        }
    }

    pub fn with_store(store: RuntimeStore, hardware: OptionalBoardHardware) -> Self {
        Self { store, hardware }
    }
}

pub struct StubPosePorts;

impl PoseBoardPorts for StubPosePorts {
    fn start_imu(&mut self) -> Result<(), ErrorCode> {
        println!(
            "pose imu start requested mpu6050 addr=0x{:02x} int=gpio{} scl=gpio{} sda=gpio{}",
            MPU6050_ADDRESS, MPU6050_INT_GPIO, MPU6050_SCL_GPIO, MPU6050_SDA_GPIO
        );
        Ok(())
    }

    fn stop_imu(&mut self) -> Result<(), ErrorCode> {
        println!("pose imu stop requested");
        Ok(())
    }

    fn read_telemetry(
        &mut self,
        sequence: Sequence,
        timestamp_ms: TimestampMs,
    ) -> Result<PoseTelemetry, ErrorCode> {
        Ok(PoseTelemetry {
            sequence,
            timestamp_ms,
            quaternion: None,
            raw_accel: Some([0, 0, 0]),
            raw_gyro: Some([0, 0, 0]),
            battery_mv: DEFAULT_BATTERY_MV,
        })
    }

    fn start_telemetry(&mut self) -> Result<(), ErrorCode> {
        println!("pose telemetry start requested");
        Ok(())
    }

    fn stop_telemetry(&mut self) -> Result<(), ErrorCode> {
        println!("pose telemetry stop requested");
        Ok(())
    }

    fn persist_profile(&mut self, dto: BoardConfigDto) -> Result<(), ErrorCode> {
        dto.into_snapshot().map(|_| ())
    }

    fn persist_peer(&mut self, peer: PeerInfo) -> Result<(), ErrorCode> {
        println!(
            "pose persist peer placeholder {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            peer.mac[0], peer.mac[1], peer.mac[2], peer.mac[3], peer.mac[4], peer.mac[5]
        );
        Ok(())
    }

    fn release_power_latch(&mut self) -> Result<(), ErrorCode> {
        println!("pose power latch release requested but gpio is not configured");
        Ok(())
    }

    fn show_fault(&mut self, error: ErrorCode) {
        println!("pose fault {:?}", error);
    }
}

pub struct StubControllerPorts {
    pub platform: ControllerBoardPlatform,
}

impl ControllerBoardPorts for StubControllerPorts {
    fn persist_profile(&mut self, snapshot: ProfileSnapshot) -> Result<(), ErrorCode> {
        self.platform.store.save_profile(snapshot)
    }

    fn persist_peer(&mut self, peer: PeerInfo) -> Result<(), ErrorCode> {
        self.platform.store.save_peer(peer)
    }

    fn clear_pairing(&mut self) -> Result<(), ErrorCode> {
        self.platform.store.clear_peer()
    }

    fn restore_factory_config(&mut self) -> Result<(), ErrorCode> {
        self.platform.store.restore_factory_profile()
    }

    fn enter_safe_control(&mut self) {
        println!("controller enter safe control");
    }

    fn release_power_latch(&mut self) -> Result<(), ErrorCode> {
        self.platform
            .hardware
            .release_power_latch(BoardRole::ControllerBoard)
    }

    fn enter_bootloader(&mut self) -> Result<(), ErrorCode> {
        println!("controller enter bootloader requested");
        Ok(())
    }

    fn reboot(&mut self) -> Result<(), ErrorCode> {
        println!("controller reboot requested");
        Ok(())
    }

    fn show_fault(&mut self, error: ErrorCode) {
        println!("controller fault {:?}", error);
    }
}

pub struct NullEspNowDriver;

impl EspNowDriver for NullEspNowDriver {
    fn init(&mut self, config: EspNowConfig) -> Result<(), EspNowDriverError> {
        println!(
            "espnow placeholder init role={:?} channel={} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            config.local_role,
            config.channel,
            config.local_mac[0],
            config.local_mac[1],
            config.local_mac[2],
            config.local_mac[3],
            config.local_mac[4],
            config.local_mac[5]
        );
        Ok(())
    }

    fn set_channel(&mut self, channel: u8) -> Result<(), EspNowDriverError> {
        println!("espnow placeholder set channel {}", channel);
        Ok(())
    }

    fn add_peer(&mut self, mac: [u8; 6], channel: u8) -> Result<(), EspNowDriverError> {
        println!(
            "espnow placeholder add peer {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} channel={}",
            mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], channel
        );
        Ok(())
    }

    fn remove_peer(&mut self, mac: [u8; 6]) -> Result<(), EspNowDriverError> {
        println!(
            "espnow placeholder remove peer {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
        );
        Ok(())
    }

    fn send(&mut self, mac: [u8; 6], frame: &[u8]) -> Result<(), EspNowDriverError> {
        println!(
            "espnow placeholder send {} bytes to {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            frame.len(),
            mac[0],
            mac[1],
            mac[2],
            mac[3],
            mac[4],
            mac[5]
        );
        Ok(())
    }

    fn receive(&mut self, _output: &mut [u8]) -> Result<Option<ReceivedFrame>, EspNowDriverError> {
        Ok(None)
    }
}

pub struct RadioEspNowDriver<'d> {
    esp_now: EspNow<'d>,
}

pub struct RadioEspNowStack<'d> {
    pub wifi: WifiController<'d>,
    pub driver: RadioEspNowDriver<'d>,
}

impl<'d> RadioEspNowStack<'d> {
    pub fn new(
        controller: &'d Controller<'d>,
        wifi: esp_hal::peripherals::WIFI<'d>,
    ) -> Result<Self, EspNowDriverError> {
        let (mut wifi, interfaces) = esp_radio::wifi::new(controller, wifi, WifiConfig::default())
            .map_err(|_| EspNowDriverError::InitFailed)?;
        wifi.set_config(&ModeConfig::Client(ClientConfig::default()))
            .map_err(|_| EspNowDriverError::InitFailed)?;
        wifi.start().map_err(|_| EspNowDriverError::InitFailed)?;
        Ok(Self {
            wifi,
            driver: RadioEspNowDriver {
                esp_now: interfaces.esp_now,
            },
        })
    }
}

impl EspNowDriver for RadioEspNowDriver<'_> {
    fn init(&mut self, config: EspNowConfig) -> Result<(), EspNowDriverError> {
        self.esp_now
            .set_channel(config.channel)
            .map_err(|_| EspNowDriverError::InitFailed)
    }

    fn set_channel(&mut self, channel: u8) -> Result<(), EspNowDriverError> {
        self.esp_now
            .set_channel(channel)
            .map_err(|_| EspNowDriverError::InitFailed)
    }

    fn add_peer(&mut self, mac: [u8; 6], channel: u8) -> Result<(), EspNowDriverError> {
        if self.esp_now.peer_exists(&mac) {
            println!(
                "espnow peer already exists {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
            );
            return Ok(());
        }
        println!(
            "espnow add peer {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} current_channel={}",
            mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], channel
        );
        self.esp_now
            .add_peer(esp_radio::esp_now::PeerInfo {
                interface: EspNowWifiInterface::Sta,
                peer_address: mac,
                lmk: None,
                channel: None,
                encrypt: false,
            })
            .map_err(|_| EspNowDriverError::PeerFailed)?;
        println!(
            "espnow peer added {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
        );
        Ok(())
    }

    fn remove_peer(&mut self, mac: [u8; 6]) -> Result<(), EspNowDriverError> {
        if !self.esp_now.peer_exists(&mac) {
            return Ok(());
        }
        self.esp_now
            .remove_peer(&mac)
            .map_err(|_| EspNowDriverError::PeerFailed)
    }

    fn send(&mut self, mac: [u8; 6], frame: &[u8]) -> Result<(), EspNowDriverError> {
        println!(
            "espnow send {} bytes to {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            frame.len(),
            mac[0],
            mac[1],
            mac[2],
            mac[3],
            mac[4],
            mac[5]
        );
        self.esp_now
            .send(&mac, frame)
            .map_err(|_| EspNowDriverError::SendFailed)?
            .wait()
            .map_err(|_| EspNowDriverError::SendFailed)?;
        println!(
            "espnow send ok {} bytes to {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            frame.len(),
            mac[0],
            mac[1],
            mac[2],
            mac[3],
            mac[4],
            mac[5]
        );
        Ok(())
    }

    fn receive(&mut self, output: &mut [u8]) -> Result<Option<ReceivedFrame>, EspNowDriverError> {
        let Some(frame) = self.esp_now.receive() else {
            return Ok(None);
        };
        if frame.data().len() > output.len() {
            return Err(EspNowDriverError::ReceiveFailed);
        }
        println!(
            "espnow rx {} bytes from {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            frame.data().len(),
            frame.info.src_address[0],
            frame.info.src_address[1],
            frame.info.src_address[2],
            frame.info.src_address[3],
            frame.info.src_address[4],
            frame.info.src_address[5]
        );
        output[..frame.data().len()].copy_from_slice(frame.data());
        Ok(Some(ReceivedFrame {
            mac: frame.info.src_address,
            len: frame.data().len(),
        }))
    }
}
