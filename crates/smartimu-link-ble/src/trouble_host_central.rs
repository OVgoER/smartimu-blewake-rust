//! Real `trouble-host` host-side central link adapter.

use core::sync::atomic::{AtomicBool, Ordering};

use bt_hci::controller::{ControllerCmdAsync, ControllerCmdSync};
use bt_hci::param::{AddrKind, BdAddr};
use embassy_futures::select::select;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use trouble_host::prelude::*;

use smartimu_link::{
    HostLink, LinkError, LinkErrorCode, LinkEvent, LinkFrame, LinkState, MAX_LINK_FRAME_LEN,
};

pub const HOST_CMD_QUEUE_LEN: usize = 8;
pub const HOST_EVENT_QUEUE_LEN: usize = 8;
pub const LINK_FRAME_LEN: usize = MAX_LINK_FRAME_LEN;

const SMARTIMU_SERVICE_UUID: u16 = 0xFFF0;
const UPLINK_CHAR_UUID: u16 = 0xFFF1;
const DOWNLINK_CHAR_UUID: u16 = 0xFFF2;

enum HostCommand {
    StartDiscovery,
    StopDiscovery,
    SendFrame {
        data: [u8; LINK_FRAME_LEN],
        len: usize,
    },
}

/// Shared resources between the host-side central runner and control handle.
pub struct TroubleHostLinkResources {
    cmd_channel: Channel<CriticalSectionRawMutex, HostCommand, HOST_CMD_QUEUE_LEN>,
    event_channel: Channel<CriticalSectionRawMutex, LinkEvent, HOST_EVENT_QUEUE_LEN>,
    frame_channel: Channel<CriticalSectionRawMutex, LinkFrame, HOST_EVENT_QUEUE_LEN>,
    connected: AtomicBool,
}

impl TroubleHostLinkResources {
    pub const fn new() -> Self {
        Self {
            cmd_channel: Channel::new(),
            event_channel: Channel::new(),
            frame_channel: Channel::new(),
            connected: AtomicBool::new(false),
        }
    }
}

/// Sync host-side control handle implementing `HostLink`.
pub struct TroubleHostLink {
    cmd: &'static Channel<CriticalSectionRawMutex, HostCommand, HOST_CMD_QUEUE_LEN>,
    events: &'static Channel<CriticalSectionRawMutex, LinkEvent, HOST_EVENT_QUEUE_LEN>,
    frames: &'static Channel<CriticalSectionRawMutex, LinkFrame, HOST_EVENT_QUEUE_LEN>,
    connected: &'static AtomicBool,
}

impl TroubleHostLink {
    pub fn new(resources: &'static TroubleHostLinkResources) -> Self {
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

impl HostLink for TroubleHostLink {
    fn start_discovery(&mut self) -> Result<(), LinkError> {
        self.cmd
            .try_send(HostCommand::StartDiscovery)
            .map_err(|_| LinkError {
                code: LinkErrorCode::HardwareError,
            })?;
        self.push_event(LinkEvent::StateChanged);
        Ok(())
    }

    fn stop_discovery(&mut self) -> Result<(), LinkError> {
        self.cmd
            .try_send(HostCommand::StopDiscovery)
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
            .try_send(HostCommand::SendFrame {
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

/// Real central-side runner using `trouble-host`.
pub struct TroubleHostLinkRunner<'a, C: Controller> {
    stack: &'a Stack<'a, C, DefaultPacketPool>,
    central: Central<'a, C, DefaultPacketPool>,
    target_addr_kind: AddrKind,
    target_addr: BdAddr,
    cmd: &'static Channel<CriticalSectionRawMutex, HostCommand, HOST_CMD_QUEUE_LEN>,
    events: &'static Channel<CriticalSectionRawMutex, LinkEvent, HOST_EVENT_QUEUE_LEN>,
    frames: &'static Channel<CriticalSectionRawMutex, LinkFrame, HOST_EVENT_QUEUE_LEN>,
    connected: &'static AtomicBool,
}

impl<'a, C: Controller> TroubleHostLinkRunner<'a, C> {
    pub fn new(
        stack: &'a Stack<'a, C, DefaultPacketPool>,
        central: Central<'a, C, DefaultPacketPool>,
        target_addr_kind: AddrKind,
        target_addr: BdAddr,
        resources: &'static TroubleHostLinkResources,
    ) -> (Self, TroubleHostLink) {
        let runner = Self {
            stack,
            central,
            target_addr_kind,
            target_addr,
            cmd: &resources.cmd_channel,
            events: &resources.event_channel,
            frames: &resources.frame_channel,
            connected: &resources.connected,
        };

        (runner, TroubleHostLink::new(resources))
    }

    pub async fn run(mut self) -> Result<(), smartimu_core::DeviceError>
    where
        C: Controller
            + ControllerCmdSync<bt_hci::cmd::le::LeClearFilterAcceptList>
            + ControllerCmdSync<bt_hci::cmd::le::LeAddDeviceToFilterAcceptList>
            + ControllerCmdAsync<bt_hci::cmd::le::LeCreateConn>,
    {
        let accept_list = [(self.target_addr_kind, &self.target_addr)];
        let service_uuid: Uuid = SMARTIMU_SERVICE_UUID.into();
        let uplink_uuid: Uuid = UPLINK_CHAR_UUID.into();
        let downlink_uuid: Uuid = DOWNLINK_CHAR_UUID.into();

        loop {
            match self.cmd.receive().await {
                HostCommand::StartDiscovery => {
                    let config = ConnectConfig {
                        scan_config: ScanConfig {
                            active: true,
                            filter_accept_list: &accept_list,
                            ..Default::default()
                        },
                        connect_params: Default::default(),
                    };

                    let conn = self.central.connect(&config).await.map_err(|_| {
                        smartimu_core::DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed)
                    })?;

                    self.connected.store(true, Ordering::Relaxed);
                    let _ = self.events.try_send(LinkEvent::SessionOpened);

                    let client = GattClient::<C, DefaultPacketPool, 4>::new(self.stack, &conn)
                        .await
                        .map_err(|_| {
                            smartimu_core::DeviceError::new(
                                smartimu_core::DeviceErrorCode::LinkFailed,
                            )
                        })?;

                    let services = client.services_by_uuid(&service_uuid).await.map_err(|_| {
                        smartimu_core::DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed)
                    })?;
                    let service = services.first().ok_or_else(|| {
                        smartimu_core::DeviceError::new(smartimu_core::DeviceErrorCode::LinkFailed)
                    })?;
                    let uplink_char: Characteristic<[u8; LINK_FRAME_LEN]> = client
                        .characteristic_by_uuid::<[u8; LINK_FRAME_LEN]>(service, &uplink_uuid)
                        .await
                        .map_err(|_| {
                            smartimu_core::DeviceError::new(
                                smartimu_core::DeviceErrorCode::LinkFailed,
                            )
                        })?;
                    let downlink_char: Characteristic<[u8; LINK_FRAME_LEN]> = client
                        .characteristic_by_uuid::<[u8; LINK_FRAME_LEN]>(service, &downlink_uuid)
                        .await
                        .map_err(|_| {
                            smartimu_core::DeviceError::new(
                                smartimu_core::DeviceErrorCode::LinkFailed,
                            )
                        })?;

                    let mut listener =
                        client.subscribe(&uplink_char, false).await.map_err(|_| {
                            smartimu_core::DeviceError::new(
                                smartimu_core::DeviceErrorCode::LinkFailed,
                            )
                        })?;

                    loop {
                        let conn_or_notif = select(conn.next(), listener.next()).await;
                        let item = select(async { conn_or_notif }, self.cmd.receive()).await;
                        match item {
                            embassy_futures::select::Either::First(conn_or_notif) => {
                                match conn_or_notif {
                                    embassy_futures::select::Either::First(event) => match event {
                                        ConnectionEvent::Disconnected { .. } => {
                                            self.connected.store(false, Ordering::Relaxed);
                                            let _ = self.events.try_send(LinkEvent::SessionClosed);
                                            break;
                                        }
                                        _ => {}
                                    },
                                    embassy_futures::select::Either::Second(notification) => {
                                        if let Some(frame) =
                                            LinkFrame::from_slice(notification.as_ref())
                                        {
                                            let _ = self.frames.try_send(frame);
                                        }
                                        let _ = self.events.try_send(LinkEvent::DataReceived);
                                    }
                                }
                            }
                            embassy_futures::select::Either::Second(cmd) => match cmd {
                                HostCommand::SendFrame { data, len } => {
                                    client
                                        .write_characteristic(&downlink_char, &data[..len])
                                        .await
                                        .map_err(|_| {
                                            smartimu_core::DeviceError::new(
                                                smartimu_core::DeviceErrorCode::LinkFailed,
                                            )
                                        })?;
                                }
                                HostCommand::StopDiscovery => {
                                    conn.disconnect();
                                }
                                HostCommand::StartDiscovery => {}
                            },
                        }
                    }
                }
                HostCommand::StopDiscovery => {}
                HostCommand::SendFrame { .. } => {}
            }
        }
    }
}
