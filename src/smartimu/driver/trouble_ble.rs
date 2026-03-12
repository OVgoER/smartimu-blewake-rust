use core::sync::atomic::{AtomicBool, Ordering};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::Duration;

use bt_hci::controller::ControllerCmdSync;
use trouble_host::prelude::*;

use crate::smartimu::driver::BleControl;
use crate::smartimu::types::{ImuDataPacket, SystemError, SystemState, SystemStatus};

pub const CMD_QUEUE_LEN: usize = 8;

const IMU_CHAR_LEN: usize = 14;
const STATUS_CHAR_LEN: usize = 20;

pub(crate) enum BleCommand {
    StartAdvertising { interval_ms: u32 },
    StopAdvertising,
    SendImuData { data: [u8; IMU_CHAR_LEN] },
    SendStatus { data: [u8; STATUS_CHAR_LEN] },
}

fn encode_imu_packet(packet: &ImuDataPacket) -> [u8; IMU_CHAR_LEN] {
    let mut out = [0u8; IMU_CHAR_LEN];
    out[0..4].copy_from_slice(&packet.timestamp.to_le_bytes());
    out[4..6].copy_from_slice(&packet.accel_x.to_le_bytes());
    out[6..8].copy_from_slice(&packet.accel_y.to_le_bytes());
    out[8..10].copy_from_slice(&packet.accel_z.to_le_bytes());
    out[10] = packet.motion_status;
    out[11] = packet.battery_level;
    out[12..14].copy_from_slice(&packet.checksum.to_le_bytes());
    out
}

fn encode_state(state: SystemState) -> u8 {
    match state {
        SystemState::DeepSleep => 0,
        SystemState::Active => 1,
        SystemState::Connected => 2,
        SystemState::Error => 3,
    }
}

fn encode_status(status: &SystemStatus) -> [u8; STATUS_CHAR_LEN] {
    let mut out = [0u8; STATUS_CHAR_LEN];
    out[0] = encode_state(status.current_state);
    out[1..5].copy_from_slice(&status.uptime_seconds.to_le_bytes());
    out[5..9].copy_from_slice(&status.deep_sleep_count.to_le_bytes());
    out[9..13].copy_from_slice(&status.motion_detect_count.to_le_bytes());
    out[13..17].copy_from_slice(&status.ble_connect_count.to_le_bytes());
    out[17] = status.battery_percentage;
    out[18..20].copy_from_slice(&status.battery_voltage_mv.to_le_bytes());
    out
}

/// Shared resources between BLE runner and control handle.
///
/// Allocated as `static` in `main.rs` (platform layer) and passed by reference
/// to both `TroubleBleRunner` and `TroubleBleControl` via dependency injection.
pub struct BleSharedResources {
    pub(crate) cmd_channel: Channel<CriticalSectionRawMutex, BleCommand, CMD_QUEUE_LEN>,
    pub(crate) connected: AtomicBool,
}

impl BleSharedResources {
    pub const fn new() -> Self {
        Self {
            cmd_channel: Channel::new(),
            connected: AtomicBool::new(false),
        }
    }
}

/// A lightweight control handle implementing `BleControl`.
///
/// The actual BLE stack/connection handling is driven by `TroubleBleRunner::run`.
pub struct TroubleBleControl {
    cmd: &'static Channel<CriticalSectionRawMutex, BleCommand, CMD_QUEUE_LEN>,
    connected: &'static AtomicBool,
}

impl TroubleBleControl {
    fn new(
        cmd: &'static Channel<CriticalSectionRawMutex, BleCommand, CMD_QUEUE_LEN>,
        connected: &'static AtomicBool,
    ) -> Self {
        Self { cmd, connected }
    }
}

impl BleControl for TroubleBleControl {
    fn start_advertising(
        &mut self,
        interval_ms: u32,
    ) -> impl core::future::Future<Output = Result<(), SystemError>> + '_ {
        async move {
            self.cmd
                .send(BleCommand::StartAdvertising { interval_ms })
                .await;
            Ok(())
        }
    }

    fn stop_advertising(&mut self) -> impl core::future::Future<Output = Result<(), SystemError>> + '_ {
        async move {
            self.cmd.send(BleCommand::StopAdvertising).await;
            Ok(())
        }
    }

    fn is_connected(&mut self) -> impl core::future::Future<Output = Result<bool, SystemError>> + '_ {
        async move { Ok(self.connected.load(Ordering::Relaxed)) }
    }

    fn send_imu_data<'a>(
        &'a mut self,
        packet: &'a ImuDataPacket,
    ) -> impl core::future::Future<Output = Result<(), SystemError>> + 'a {
        async move {
            self.cmd
                .send(BleCommand::SendImuData {
                    data: encode_imu_packet(packet),
                })
                .await;
            Ok(())
        }
    }

    fn send_status<'a>(
        &'a mut self,
        status: &'a SystemStatus,
    ) -> impl core::future::Future<Output = Result<(), SystemError>> + 'a {
        async move {
            self.cmd
                .send(BleCommand::SendStatus {
                    data: encode_status(status),
                })
                .await;
            Ok(())
        }
    }
}

/// Owns the `trouble-host` peripheral role and runs the accept + minimal GATT loop.
pub struct TroubleBleRunner<'a, C: Controller> {
    peripheral: Peripheral<'a, C, DefaultPacketPool>,

    adv_data: [u8; 31],
    adv_len: usize,
    scan_data: [u8; 31],
    scan_len: usize,

    gatt_name: [u8; 16],

    cmd: &'static Channel<CriticalSectionRawMutex, BleCommand, CMD_QUEUE_LEN>,
    connected: &'static AtomicBool,
}

impl<'a, C: Controller> TroubleBleRunner<'a, C> {
    /// Create a runner + a control handle.
    ///
    /// `resources` must be a `&'static BleSharedResources` allocated in `main.rs`.
    /// This is designed to be called from `main`, and the returned runner must be
    /// `.run().await` concurrently with `runner.run()` from trouble-host.
    pub fn new(
        peripheral: Peripheral<'a, C, DefaultPacketPool>,
        name: &'a str,
        resources: &'static BleSharedResources,
    ) -> (Self, TroubleBleControl) {
        let cmd = &resources.cmd_channel;
        let connected = &resources.connected;

        // Advertising payloads.
        let mut adv_data = [0u8; 31];
        let adv_len = AdStructure::encode_slice(
            &[AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED)],
            &mut adv_data,
        )
        .unwrap_or(0);

        let mut scan_data = [0u8; 31];
        let scan_len = AdStructure::encode_slice(
            &[AdStructure::CompleteLocalName(name.as_bytes())],
            &mut scan_data,
        )
        .unwrap_or(0);

        let mut gatt_name = [0u8; 16];
        let name_bytes = name.as_bytes();
        let copy_len = core::cmp::min(name_bytes.len(), gatt_name.len());
        gatt_name[..copy_len].copy_from_slice(&name_bytes[..copy_len]);

        let runner = Self {
            peripheral,
            adv_data,
            adv_len,
            scan_data,
            scan_len,
            gatt_name,
            cmd,
            connected,
        };

        let control = TroubleBleControl::new(cmd, connected);
        (runner, control)
    }

    fn adv_params(interval_ms: u32) -> AdvertisementParameters {
        let mut params = AdvertisementParameters::default();
        let d = Duration::from_millis(interval_ms as u64);
        params.interval_min = d;
        params.interval_max = d;
        params
    }

    pub async fn run(self) -> Result<(), SystemError>
    where
        C: Controller
            + ControllerCmdSync<bt_hci::cmd::le::LeSetAdvData>
            + ControllerCmdSync<bt_hci::cmd::le::LeSetAdvParams>
            + ControllerCmdSync<bt_hci::cmd::le::LeSetAdvEnable>
            + ControllerCmdSync<bt_hci::cmd::le::LeSetScanResponseData>,
    {
        log::info!("BLE runner starting, creating GATT services...");
        // The advertised name is stored in the GATT table too.
        // NOTE: trouble-host's attribute table stores references to characteristic values,
        // so these buffers must live as long as `server`.
        let gap_name = self.gatt_name;
        let gap_appearance: [u8; 2] = [0x80, 0x07];

        // Storage for mutable characteristic values must outlive the attribute table.
        let mut imu_store = [0u8; IMU_CHAR_LEN];
        let mut status_store = [0u8; STATUS_CHAR_LEN];

        // Minimal GATT: GAP service with device name + appearance.
        let mut table: AttributeTable<'_, CriticalSectionRawMutex, 24> = AttributeTable::new();
        let mut gap = table.add_service(Service::new(0x1800u16));
        let _ = gap.add_characteristic_ro(0x2a00u16, &gap_name);
        let _ = gap.add_characteristic_ro(0x2a01u16, &gap_appearance);
        gap.build();
        table.add_service(Service::new(0x1801u16));

        // SmartIMU custom service with notify characteristics.
        // 0xFFF0: service, 0xFFF1: IMU packet (14B), 0xFFF2: status snapshot (20B)
        let mut smartimu = table.add_service(Service::new(0xFFF0u16));
        let imu_char = smartimu
            .add_characteristic::<[u8; IMU_CHAR_LEN], _>(
                0xFFF1u16,
                &[CharacteristicProp::Read, CharacteristicProp::Notify],
                [0u8; IMU_CHAR_LEN],
                &mut imu_store,
            )
            .build();
        let status_char = smartimu
            .add_characteristic::<[u8; STATUS_CHAR_LEN], _>(
                0xFFF2u16,
                &[CharacteristicProp::Read, CharacteristicProp::Notify],
                [0u8; STATUS_CHAR_LEN],
                &mut status_store,
            )
            .build();
        smartimu.build();

        let server = AttributeServer::<CriticalSectionRawMutex, DefaultPacketPool, 24, 1, 1>::new(table);
        let mut peripheral = self.peripheral;
        let cmd = self.cmd;
        let connected = self.connected;

        let adv_data = self.adv_data;
        let adv_len = self.adv_len;
        let scan_data = self.scan_data;
        let scan_len = self.scan_len;

        loop {
            // Wait for commands.
            let command = cmd.receive().await;
            let mut advertising_interval_ms: Option<u32> = match command {
                BleCommand::StartAdvertising { interval_ms } => {
                    log::info!("BLE start advertising, interval: {}ms", interval_ms);
                    Some(interval_ms)
                }
                BleCommand::StopAdvertising => {
                    log::info!("BLE stop advertising");
                    None
                }
                BleCommand::SendImuData { .. } | BleCommand::SendStatus { .. } => {
                    // Ignore data/status sends while not advertising/connected.
                    continue;
                }
            };

            while let Some(interval_ms) = advertising_interval_ms {
                // If we already have a connection, just wait for a stop command.
                if connected.load(Ordering::Relaxed) {
                    match cmd.receive().await {
                        BleCommand::StartAdvertising { interval_ms } => {
                            advertising_interval_ms = Some(interval_ms);
                        }
                        BleCommand::StopAdvertising => {
                            advertising_interval_ms = None;
                        }
                        BleCommand::SendImuData { .. } | BleCommand::SendStatus { .. } => {
                            // Ignore sends while already connected.
                        }
                    }
                    continue;
                }

                let params = Self::adv_params(interval_ms);
                let acceptor = peripheral
                    .advertise(
                        &params,
                        Advertisement::ConnectableScannableUndirected {
                            adv_data: &adv_data[..adv_len],
                            scan_data: &scan_data[..scan_len],
                        },
                    )
                    .await
                    .map_err(|_| SystemError::BleInitFailed)?;

                // Wait for either an incoming connection or a new command.
                let conn_or_cmd = embassy_futures::select::select(acceptor.accept(), cmd.receive()).await;
                match conn_or_cmd {
                    embassy_futures::select::Either::First(conn_res) => {
                        let conn = conn_res.map_err(|_| SystemError::BleInitFailed)?;
                        connected.store(true, Ordering::Relaxed);
                        log::info!("BLE client connected!");

                        let gatt = conn
                            .with_attribute_server(&server)
                            .map_err(|_| SystemError::BleInitFailed)?;

                        // Connection loop: drive GATT, handle notify sends, detect disconnect.
                        loop {
                            let ev_or_cmd = embassy_futures::select::select(gatt.next(), cmd.receive()).await;
                            match ev_or_cmd {
                                embassy_futures::select::Either::First(ev) => match ev {
                                    GattConnectionEvent::Disconnected { .. } => {
                                        log::info!("BLE client disconnected");
                                        break;
                                    }
                                    GattConnectionEvent::Gatt { .. } => {}
                                    _ => {}
                                },
                                embassy_futures::select::Either::Second(cmd2) => match cmd2 {
                                    BleCommand::SendImuData { data } => {
                                        imu_char
                                            .notify(&gatt, &data)
                                            .await
                                            .map_err(|_| SystemError::BleInitFailed)?;
                                    }
                                    BleCommand::SendStatus { data } => {
                                        status_char
                                            .notify(&gatt, &data)
                                            .await
                                            .map_err(|_| SystemError::BleInitFailed)?;
                                    }
                                    BleCommand::StartAdvertising { .. } | BleCommand::StopAdvertising => {
                                        // Ignore advertising commands while connected.
                                    }
                                },
                            }
                        }

                        connected.store(false, Ordering::Relaxed);
                    }
                    embassy_futures::select::Either::Second(cmd2) => {
                        match cmd2 {
                            BleCommand::StartAdvertising { interval_ms } => {
                                advertising_interval_ms = Some(interval_ms);
                            }
                            BleCommand::StopAdvertising => {
                                advertising_interval_ms = None;
                            }
                            BleCommand::SendImuData { .. } | BleCommand::SendStatus { .. } => {
                                // Ignore sends while not connected.
                            }
                        }
                    }
                }
            }
        }
    }
}
