#![no_std]

use heapless::Vec;
use smartimu_core::{BoardRole, DeviceId};
use smartimu_link::{DatagramLink, LinkError, PeerInfo};
use smartimu_protocol::{Envelope, ProtocolError};

pub const ESPNOW_BROADCAST_MAC: [u8; 6] = [0xff; 6];

pub type Frame = Vec<u8, { smartimu_protocol::ESPNOW_MAX_FRAME_SIZE }>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EspNowConfig {
    pub channel: u8,
    pub local_role: BoardRole,
    pub local_device_id: DeviceId,
    pub local_mac: [u8; 6],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EspNowDriverError {
    InitFailed,
    PeerFailed,
    SendFailed,
    ReceiveFailed,
    WouldBlock,
}

impl From<EspNowDriverError> for LinkError {
    fn from(value: EspNowDriverError) -> Self {
        match value {
            EspNowDriverError::WouldBlock => Self::WouldBlock,
            EspNowDriverError::InitFailed
            | EspNowDriverError::PeerFailed
            | EspNowDriverError::SendFailed
            | EspNowDriverError::ReceiveFailed => Self::DriverFailed,
        }
    }
}

pub trait EspNowDriver {
    fn init(&mut self, config: EspNowConfig) -> Result<(), EspNowDriverError>;
    fn set_channel(&mut self, channel: u8) -> Result<(), EspNowDriverError>;
    fn add_peer(&mut self, mac: [u8; 6], channel: u8) -> Result<(), EspNowDriverError>;
    fn remove_peer(&mut self, mac: [u8; 6]) -> Result<(), EspNowDriverError>;
    fn send(&mut self, mac: [u8; 6], frame: &[u8]) -> Result<(), EspNowDriverError>;
    fn receive(&mut self, output: &mut [u8]) -> Result<Option<ReceivedFrame>, EspNowDriverError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceivedFrame {
    pub mac: [u8; 6],
    pub len: usize,
}

#[derive(Debug, Clone)]
pub struct EspNowDatagramLink<D> {
    driver: D,
    config: EspNowConfig,
    peer: Option<PeerInfo>,
    pairing: bool,
}

impl<D> EspNowDatagramLink<D>
where
    D: EspNowDriver,
{
    pub fn new(mut driver: D, config: EspNowConfig) -> Result<Self, LinkError> {
        driver.init(config).map_err(LinkError::from)?;
        Ok(Self {
            driver,
            config,
            peer: None,
            pairing: false,
        })
    }

    pub const fn config(&self) -> EspNowConfig {
        self.config
    }

    pub fn into_driver(self) -> D {
        self.driver
    }

    fn encode(envelope: &Envelope) -> Result<Frame, LinkError> {
        let mut frame = Frame::new();
        frame
            .resize_default(smartimu_protocol::ESPNOW_MAX_FRAME_SIZE)
            .map_err(|_| LinkError::DriverFailed)?;
        let len =
            smartimu_protocol::encode(envelope, frame.as_mut_slice()).map_err(LinkError::Encode)?;
        frame.truncate(len);
        Ok(frame)
    }
}

impl<D> DatagramLink for EspNowDatagramLink<D>
where
    D: EspNowDriver,
{
    fn start_pairing(&mut self) -> Result<(), LinkError> {
        self.pairing = true;
        self.driver
            .add_peer(ESPNOW_BROADCAST_MAC, self.config.channel)
            .map_err(LinkError::from)
    }

    fn stop_pairing(&mut self) -> Result<(), LinkError> {
        self.pairing = false;
        self.driver
            .remove_peer(ESPNOW_BROADCAST_MAC)
            .map_err(LinkError::from)
    }

    fn bind_peer(&mut self, peer: PeerInfo) -> Result<(), LinkError> {
        self.driver
            .add_peer(peer.mac, self.config.channel)
            .map_err(LinkError::from)?;
        self.peer = Some(peer);
        Ok(())
    }

    fn peer_info(&self) -> Option<PeerInfo> {
        self.peer
    }

    fn send_frame(&mut self, envelope: &Envelope) -> Result<(), LinkError> {
        let target_mac = if self.pairing && self.peer.is_none() {
            ESPNOW_BROADCAST_MAC
        } else {
            self.peer.ok_or(LinkError::NotPaired)?.mac
        };
        let frame = Self::encode(envelope)?;
        self.driver
            .send(target_mac, frame.as_slice())
            .map_err(LinkError::from)
    }

    fn poll_frame(&mut self) -> Result<Option<Envelope>, LinkError> {
        let mut buffer = [0u8; smartimu_protocol::ESPNOW_MAX_FRAME_SIZE];
        let Some(frame) = self.driver.receive(&mut buffer).map_err(LinkError::from)? else {
            return Ok(None);
        };

        if frame.len > buffer.len() {
            return Err(LinkError::Decode(ProtocolError::BufferTooSmall));
        }

        smartimu_protocol::decode(&buffer[..frame.len])
            .map(Some)
            .map_err(LinkError::Decode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smartimu_core::{
        BoardLifecycle, ErrorCode, HeartbeatStatus, LinkState, PowerState, Sequence, SessionId,
        StreamState,
    };
    use smartimu_protocol::{Heartbeat, Payload};

    #[derive(Default)]
    struct MockDriver {
        sent: heapless::Vec<([u8; 6], Frame), 4>,
        incoming: heapless::Vec<([u8; 6], Frame), 4>,
    }

    impl EspNowDriver for MockDriver {
        fn init(&mut self, _config: EspNowConfig) -> Result<(), EspNowDriverError> {
            Ok(())
        }

        fn set_channel(&mut self, _channel: u8) -> Result<(), EspNowDriverError> {
            Ok(())
        }

        fn add_peer(&mut self, _mac: [u8; 6], _channel: u8) -> Result<(), EspNowDriverError> {
            Ok(())
        }

        fn remove_peer(&mut self, _mac: [u8; 6]) -> Result<(), EspNowDriverError> {
            Ok(())
        }

        fn send(&mut self, mac: [u8; 6], frame: &[u8]) -> Result<(), EspNowDriverError> {
            let mut owned = Frame::new();
            owned
                .extend_from_slice(frame)
                .map_err(|_| EspNowDriverError::SendFailed)?;
            self.sent
                .push((mac, owned))
                .map_err(|_| EspNowDriverError::WouldBlock)
        }

        fn receive(
            &mut self,
            output: &mut [u8],
        ) -> Result<Option<ReceivedFrame>, EspNowDriverError> {
            if self.incoming.is_empty() {
                return Ok(None);
            }
            let (mac, frame) = self.incoming.remove(0);
            output[..frame.len()].copy_from_slice(frame.as_slice());
            Ok(Some(ReceivedFrame {
                mac,
                len: frame.len(),
            }))
        }
    }

    fn config() -> EspNowConfig {
        EspNowConfig {
            channel: 6,
            local_role: BoardRole::PoseBoard,
            local_device_id: DeviceId(1),
            local_mac: [1, 2, 3, 4, 5, 6],
        }
    }

    #[test]
    fn sends_encoded_frame_to_bound_peer() {
        let mut link = EspNowDatagramLink::new(MockDriver::default(), config()).unwrap();
        link.bind_peer(PeerInfo {
            role: BoardRole::ControllerBoard,
            device_id: DeviceId(2),
            mac: [6, 5, 4, 3, 2, 1],
        })
        .unwrap();

        let envelope = Envelope::new(
            Sequence(1),
            SessionId(1),
            BoardRole::PoseBoard,
            BoardRole::ControllerBoard,
            Payload::Heartbeat(Heartbeat {
                device_id: DeviceId(1),
                status: HeartbeatStatus {
                    lifecycle: BoardLifecycle::ConnectedIdle,
                    link_state: LinkState::Stable,
                    power_state: PowerState::On,
                    stream_state: StreamState::Stopped,
                    battery_mv: 3900,
                    last_error: ErrorCode::None,
                },
            }),
        );

        link.send_frame(&envelope).unwrap();
        let driver = link.into_driver();
        assert_eq!(driver.sent[0].0, [6, 5, 4, 3, 2, 1]);
    }
}
