#![no_std]

use heapless::Vec;
use serde::{Deserialize, Serialize};
use smartimu_core::{BoardRole, DeviceId};
use smartimu_protocol::{Envelope, ProtocolError};

pub type Frame = Vec<u8, { smartimu_protocol::ESPNOW_MAX_FRAME_SIZE }>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerInfo {
    pub role: BoardRole,
    pub device_id: DeviceId,
    pub mac: [u8; 6],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkError {
    NotPaired,
    Encode(ProtocolError),
    Decode(ProtocolError),
    DriverFailed,
    WouldBlock,
}

pub trait DatagramLink {
    fn start_pairing(&mut self) -> Result<(), LinkError>;
    fn stop_pairing(&mut self) -> Result<(), LinkError>;
    fn bind_peer(&mut self, peer: PeerInfo) -> Result<(), LinkError>;
    fn peer_info(&self) -> Option<PeerInfo>;
    fn send_frame(&mut self, envelope: &Envelope) -> Result<(), LinkError>;
    fn poll_frame(&mut self) -> Result<Option<Envelope>, LinkError>;
}

#[derive(Debug, Clone)]
pub struct SimDatagramLink {
    local: PeerInfo,
    peer: Option<PeerInfo>,
    pairing: bool,
    outgoing: FrameQueue,
    incoming: FrameQueue,
}

impl SimDatagramLink {
    pub fn new(local: PeerInfo) -> Self {
        Self {
            local,
            peer: None,
            pairing: false,
            outgoing: FrameQueue::new(),
            incoming: FrameQueue::new(),
        }
    }

    pub const fn local(&self) -> PeerInfo {
        self.local
    }

    pub fn drain_outgoing_to(&mut self, other: &mut Self) {
        while let Some(frame) = self.outgoing.pop() {
            let _ = other.incoming.push(frame);
        }
    }

    pub fn drop_outgoing(&mut self) {
        self.outgoing.clear();
    }

    pub fn drop_incoming(&mut self) {
        self.incoming.clear();
    }
}

impl DatagramLink for SimDatagramLink {
    fn start_pairing(&mut self) -> Result<(), LinkError> {
        self.pairing = true;
        Ok(())
    }

    fn stop_pairing(&mut self) -> Result<(), LinkError> {
        self.pairing = false;
        Ok(())
    }

    fn bind_peer(&mut self, peer: PeerInfo) -> Result<(), LinkError> {
        self.peer = Some(peer);
        Ok(())
    }

    fn peer_info(&self) -> Option<PeerInfo> {
        self.peer
    }

    fn send_frame(&mut self, envelope: &Envelope) -> Result<(), LinkError> {
        if self.peer.is_none() {
            return Err(LinkError::NotPaired);
        }

        let mut frame = Frame::new();
        frame
            .resize_default(smartimu_protocol::ESPNOW_MAX_FRAME_SIZE)
            .map_err(|_| LinkError::DriverFailed)?;
        let len =
            smartimu_protocol::encode(envelope, frame.as_mut_slice()).map_err(LinkError::Encode)?;
        frame.truncate(len);
        self.outgoing.push(frame)
    }

    fn poll_frame(&mut self) -> Result<Option<Envelope>, LinkError> {
        let Some(frame) = self.incoming.pop() else {
            return Ok(None);
        };
        smartimu_protocol::decode(frame.as_slice())
            .map(Some)
            .map_err(LinkError::Decode)
    }
}

#[derive(Debug, Clone)]
struct FrameQueue {
    items: Vec<Frame, 16>,
}

impl FrameQueue {
    fn new() -> Self {
        Self { items: Vec::new() }
    }

    fn push(&mut self, frame: Frame) -> Result<(), LinkError> {
        self.items.push(frame).map_err(|_| LinkError::WouldBlock)
    }

    fn pop(&mut self) -> Option<Frame> {
        if self.items.is_empty() {
            None
        } else {
            Some(self.items.remove(0))
        }
    }

    fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smartimu_core::{
        BoardLifecycle, ErrorCode, HeartbeatStatus, LinkState, PowerState, Sequence, SessionId,
        StreamState,
    };
    use smartimu_protocol::{Envelope, Heartbeat, Payload};

    #[test]
    fn sim_link_transports_envelopes() {
        let mut pose = SimDatagramLink::new(PeerInfo {
            role: BoardRole::PoseBoard,
            device_id: DeviceId(1),
            mac: [1, 2, 3, 4, 5, 6],
        });
        let mut controller = SimDatagramLink::new(PeerInfo {
            role: BoardRole::ControllerBoard,
            device_id: DeviceId(2),
            mac: [6, 5, 4, 3, 2, 1],
        });
        pose.bind_peer(controller.local()).unwrap();
        controller.bind_peer(pose.local()).unwrap();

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

        pose.send_frame(&envelope).unwrap();
        pose.drain_outgoing_to(&mut controller);
        let received = controller.poll_frame().unwrap().unwrap();
        assert_eq!(received.sequence, Sequence(1));
    }
}
