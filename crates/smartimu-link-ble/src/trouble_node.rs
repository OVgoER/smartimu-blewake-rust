//! Real `trouble-host` node-side peripheral link adapter.

use core::sync::atomic::{AtomicBool, Ordering};

use bt_hci::controller::ControllerCmdSync;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::Duration;
use trouble_host::prelude::*;

use smartimu_link::{
    LinkError, LinkErrorCode, LinkEvent, LinkFrame, LinkState, MAX_LINK_FRAME_LEN, NodeLink,
};

pub const CMD_QUEUE_LEN: usize = 8;
pub const EVENT_QUEUE_LEN: usize = 8;
pub const LINK_FRAME_LEN: usize = MAX_LINK_FRAME_LEN;

const SMARTIMU_SERVICE_UUID: u16 = 0xFFF0;
const UPLINK_CHAR_UUID: u16 = 0xFFF1;
const DOWNLINK_CHAR_UUID: u16 = 0xFFF2;

enum NodeCommand {
    StartAdvertising,
    StopAdvertising,
    SendFrame {
        data: [u8; LINK_FRAME_LEN],
        len: usize,
    },
}

/// Shared resources between the `TroubleNodeLinkRunner` and `TroubleNodeLink`.
pub struct TroubleNodeLinkResources {
    cmd_channel: Channel<CriticalSectionRawMutex, NodeCommand, CMD_QUEUE_LEN>,
    event_channel: Channel<CriticalSectionRawMutex, LinkEvent, EVENT_QUEUE_LEN>,
    frame_channel: Channel<CriticalSectionRawMutex, LinkFrame, EVENT_QUEUE_LEN>,
    connected: AtomicBool,
}

impl TroubleNodeLinkResources {
    pub const fn new() -> Self {
        Self {
            cmd_channel: Channel::new(),
            event_channel: Channel::new(),
            frame_channel: Channel::new(),
            connected: AtomicBool::new(false),
        }
    }
}

/// Sync control handle implementing `NodeLink`.
pub struct TroubleNodeLink {
    cmd: &'static Channel<CriticalSectionRawMutex, NodeCommand, CMD_QUEUE_LEN>,
    events: &'static Channel<CriticalSectionRawMutex, LinkEvent, EVENT_QUEUE_LEN>,
    frames: &'static Channel<CriticalSectionRawMutex, LinkFrame, EVENT_QUEUE_LEN>,
    connected: &'static AtomicBool,
}

impl TroubleNodeLink {
    pub fn new(resources: &'static TroubleNodeLinkResources) -> Self {
        Self {
            cmd: &resources.cmd_channel,
            events: &resources.event_channel,
            frames: &resources.frame_channel,
            connected: &resources.connected,
        }
    }

    fn push_event(&self, event: LinkEvent) {
        let _ = self.events.try_send(event);
    }
}

impl NodeLink for TroubleNodeLink {
    fn start_advertising(&mut self) -> Result<(), LinkError> {
        self.cmd
            .try_send(NodeCommand::StartAdvertising)
            .map_err(|_| LinkError {
                code: LinkErrorCode::HardwareError,
            })?;
        self.push_event(LinkEvent::StateChanged);
        Ok(())
    }

    fn stop_advertising(&mut self) -> Result<(), LinkError> {
        self.cmd
            .try_send(NodeCommand::StopAdvertising)
            .map_err(|_| LinkError {
                code: LinkErrorCode::HardwareError,
            })?;
        self.push_event(LinkEvent::StateChanged);
        Ok(())
    }

    fn send(&mut self, message: &[u8]) -> Result<(), LinkError> {
        if message.len() > LINK_FRAME_LEN {
            return Err(LinkError {
                code: LinkErrorCode::SendFailed,
            });
        }

        let mut data = [0u8; LINK_FRAME_LEN];
        data[..message.len()].copy_from_slice(message);

        self.cmd
            .try_send(NodeCommand::SendFrame {
                data,
                len: message.len(),
            })
            .map_err(|_| LinkError {
                code: LinkErrorCode::SendFailed,
            })
    }

    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    fn state(&self) -> LinkState {
        if self.connected.load(Ordering::Relaxed) {
            LinkState::Connected
        } else {
            LinkState::Disconnected
        }
    }

    fn poll_event(&mut self) -> Option<LinkEvent> {
        self.events.try_receive().ok()
    }

    fn poll_frame(&mut self) -> Option<LinkFrame> {
        self.frames.try_receive().ok()
    }
}

/// Owns the peripheral role and drives a minimal GATT service for raw frame uplink/downlink.
pub struct TroubleNodeLinkRunner<'a, C: Controller> {
    peripheral: Peripheral<'a, C, DefaultPacketPool>,
    adv_data: [u8; 31],
    adv_len: usize,
    scan_data: [u8; 31],
    scan_len: usize,
    cmd: &'static Channel<CriticalSectionRawMutex, NodeCommand, CMD_QUEUE_LEN>,
    events: &'static Channel<CriticalSectionRawMutex, LinkEvent, EVENT_QUEUE_LEN>,
    frames: &'static Channel<CriticalSectionRawMutex, LinkFrame, EVENT_QUEUE_LEN>,
    connected: &'static AtomicBool,
}

impl<'a, C: Controller> TroubleNodeLinkRunner<'a, C> {
    pub fn new(
        peripheral: Peripheral<'a, C, DefaultPacketPool>,
        name: &'a str,
        resources: &'static TroubleNodeLinkResources,
    ) -> (Self, TroubleNodeLink) {
        let mut adv_data = [0u8; 31];
        let adv_len = AdStructure::encode_slice(
            &[AdStructure::Flags(
                LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED,
            )],
            &mut adv_data,
        )
        .unwrap_or(0);

        let mut scan_data = [0u8; 31];
        let scan_len = AdStructure::encode_slice(
            &[AdStructure::CompleteLocalName(name.as_bytes())],
            &mut scan_data,
        )
        .unwrap_or(0);

        let runner = Self {
            peripheral,
            adv_data,
            adv_len,
            scan_data,
            scan_len,
            cmd: &resources.cmd_channel,
            events: &resources.event_channel,
            frames: &resources.frame_channel,
            connected: &resources.connected,
        };

        (runner, TroubleNodeLink::new(resources))
    }

    fn adv_params(interval_ms: u32) -> AdvertisementParameters {
        let mut params = AdvertisementParameters::default();
        let d = Duration::from_millis(interval_ms as u64);
        params.interval_min = d;
        params.interval_max = d;
        params
    }

    pub async fn run(self) -> Result<(), smartimu_core::DeviceError>
    where
        C: Controller
            + ControllerCmdSync<bt_hci::cmd::le::LeSetAdvData>
            + ControllerCmdSync<bt_hci::cmd::le::LeSetAdvParams>
            + ControllerCmdSync<bt_hci::cmd::le::LeSetAdvEnable>
            + ControllerCmdSync<bt_hci::cmd::le::LeSetScanResponseData>,
    {
        let mut uplink_store = [0u8; LINK_FRAME_LEN];
        let mut downlink_store = [0u8; LINK_FRAME_LEN];

        let mut table: AttributeTable<'_, CriticalSectionRawMutex, 16> = AttributeTable::new();
        table.add_service(Service::new(0x1801u16));

        let mut smartimu = table.add_service(Service::new(SMARTIMU_SERVICE_UUID));
        let uplink_char = smartimu
            .add_characteristic::<[u8; LINK_FRAME_LEN], _>(
                UPLINK_CHAR_UUID,
                &[CharacteristicProp::Read, CharacteristicProp::Notify],
                [0u8; LINK_FRAME_LEN],
                &mut uplink_store,
            )
            .build();
        let downlink_char = smartimu
            .add_characteristic::<[u8; LINK_FRAME_LEN], _>(
                DOWNLINK_CHAR_UUID,
                &[CharacteristicProp::Read, CharacteristicProp::Write],
                [0u8; LINK_FRAME_LEN],
                &mut downlink_store,
            )
            .build();
        smartimu.build();

        let server =
            AttributeServer::<CriticalSectionRawMutex, DefaultPacketPool, 16, 1, 1>::new(table);
        let mut peripheral = self.peripheral;
        let cmd = self.cmd;
        let events = self.events;
        let frames = self.frames;
        let connected = self.connected;

        let adv_data = self.adv_data;
        let adv_len = self.adv_len;
        let scan_data = self.scan_data;
        let scan_len = self.scan_len;

        loop {
            let command = cmd.receive().await;
            let mut advertising = match command {
                NodeCommand::StartAdvertising => Some(100u32),
                NodeCommand::StopAdvertising => None,
                NodeCommand::SendFrame { .. } => continue,
            };

            while let Some(interval_ms) = advertising {
                if connected.load(Ordering::Relaxed) {
                    match cmd.receive().await {
                        NodeCommand::StartAdvertising => advertising = Some(interval_ms),
                        NodeCommand::StopAdvertising => advertising = None,
                        NodeCommand::SendFrame { .. } => {}
                    }
                    continue;
                }

                let acceptor = peripheral
                    .advertise(
                        &Self::adv_params(interval_ms),
                        Advertisement::ConnectableScannableUndirected {
                            adv_data: &adv_data[..adv_len],
                            scan_data: &scan_data[..scan_len],
                        },
                    )
                    .await
                    .map_err(|_| {
                        smartimu_core::DeviceError::new(
                            smartimu_core::DeviceErrorCode::BleInitFailed,
                        )
                    })?;

                let conn_or_cmd =
                    embassy_futures::select::select(acceptor.accept(), cmd.receive()).await;
                match conn_or_cmd {
                    embassy_futures::select::Either::First(conn_res) => {
                        let conn = conn_res.map_err(|_| {
                            smartimu_core::DeviceError::new(
                                smartimu_core::DeviceErrorCode::BleInitFailed,
                            )
                        })?;
                        connected.store(true, Ordering::Relaxed);
                        let _ = events.try_send(LinkEvent::SessionOpened);

                        let gatt = conn.with_attribute_server(&server).map_err(|_| {
                            smartimu_core::DeviceError::new(
                                smartimu_core::DeviceErrorCode::BleInitFailed,
                            )
                        })?;

                        loop {
                            let ev_or_cmd =
                                embassy_futures::select::select(gatt.next(), cmd.receive()).await;
                            match ev_or_cmd {
                                embassy_futures::select::Either::First(ev) => match ev {
                                    GattConnectionEvent::Disconnected { .. } => {
                                        connected.store(false, Ordering::Relaxed);
                                        let _ = events.try_send(LinkEvent::SessionClosed);
                                        break;
                                    }
                                    GattConnectionEvent::Gatt {
                                        event: GattEvent::Write(event),
                                    } => {
                                        if event.handle() == downlink_char.handle {
                                            if let Some(frame) = LinkFrame::from_slice(event.data())
                                            {
                                                let _ = frames.try_send(frame);
                                            }
                                            if let Ok(reply) = event.accept() {
                                                let _ = reply.send().await;
                                            }
                                            let _ = events.try_send(LinkEvent::DataReceived);
                                        }
                                    }
                                    _ => {}
                                },
                                embassy_futures::select::Either::Second(cmd2) => match cmd2 {
                                    NodeCommand::SendFrame { data, len } => {
                                        let _ = len;
                                        uplink_char.notify(&gatt, &data).await.map_err(|_| {
                                            smartimu_core::DeviceError::new(
                                                smartimu_core::DeviceErrorCode::LinkFailed,
                                            )
                                        })?;
                                    }
                                    NodeCommand::StopAdvertising => {}
                                    NodeCommand::StartAdvertising => {}
                                },
                            }
                        }
                    }
                    embassy_futures::select::Either::Second(cmd2) => match cmd2 {
                        NodeCommand::StartAdvertising => advertising = Some(interval_ms),
                        NodeCommand::StopAdvertising => advertising = None,
                        NodeCommand::SendFrame { .. } => {}
                    },
                }
            }
        }
    }
}
