#![no_std]

use smartimu_core::{
    BoardConfigDto, BoardLifecycle, BoardRole, DeviceId, DeviceProfile, ErrorCode, HeartbeatStatus,
    PoseTelemetry, Sequence, SessionId, TimestampMs,
};
use smartimu_link::{DatagramLink, LinkError, PeerInfo};
use smartimu_protocol::{
    Envelope, Heartbeat, Payload, PowerOffNotice, PowerOffReason, PowerOffRequest,
};
pub use smartimu_state::BoardStatusSnapshot;
use smartimu_state::{BoardAction, BoardEvent, BoardRuntime, PoseBoardActor, heartbeat_for};

pub trait PoseBoardPorts {
    fn start_imu(&mut self) -> Result<(), ErrorCode>;
    fn stop_imu(&mut self) -> Result<(), ErrorCode>;
    fn read_telemetry(
        &mut self,
        sequence: Sequence,
        timestamp_ms: TimestampMs,
    ) -> Result<PoseTelemetry, ErrorCode>;
    fn start_telemetry(&mut self) -> Result<(), ErrorCode>;
    fn stop_telemetry(&mut self) -> Result<(), ErrorCode>;
    fn persist_profile(&mut self, dto: BoardConfigDto) -> Result<(), ErrorCode>;
    fn persist_peer(&mut self, peer: PeerInfo) -> Result<(), ErrorCode>;
    fn release_power_latch(&mut self) -> Result<(), ErrorCode>;
    fn show_fault(&mut self, error: ErrorCode);
}

#[derive(Debug)]
pub struct PoseBoardApp<L, P> {
    actor: PoseBoardActor,
    link: L,
    ports: P,
    session_id: SessionId,
    next_sequence: Sequence,
    device_id: DeviceId,
    battery_mv: u16,
}

impl<L, P> PoseBoardApp<L, P>
where
    L: DatagramLink,
    P: PoseBoardPorts,
{
    pub fn new(
        profile: DeviceProfile,
        link: L,
        ports: P,
        session_id: SessionId,
        device_id: DeviceId,
    ) -> Self {
        Self {
            actor: PoseBoardActor::new(profile),
            link,
            ports,
            session_id,
            next_sequence: Sequence(1),
            device_id,
            battery_mv: 0,
        }
    }

    pub fn state(&self) -> BoardLifecycle {
        self.actor.state()
    }

    pub fn status(&self) -> BoardStatusSnapshot {
        self.actor.status()
    }

    pub fn link(&self) -> &L {
        &self.link
    }

    pub fn link_mut(&mut self) -> &mut L {
        &mut self.link
    }

    pub fn ports_mut(&mut self) -> &mut P {
        &mut self.ports
    }

    pub fn handle_event(&mut self, event: BoardEvent) -> Result<(), ErrorCode> {
        let peer = self.link.peer_info();
        let mut runtime = PoseBoardRuntime {
            link: &mut self.link,
            ports: &mut self.ports,
            peer,
            session_id: self.session_id,
            next_sequence: &mut self.next_sequence,
            device_id: self.device_id,
            battery_mv: self.battery_mv,
        };
        self.actor.dispatch(event, &mut runtime)
    }

    pub fn poll_link(&mut self, now: TimestampMs) -> Result<(), ErrorCode> {
        while let Some(envelope) = self.link.poll_frame().map_err(map_link_error)? {
            if let Some(event) = pose_event_from_envelope(envelope, now) {
                self.handle_event(event)?;
            }
        }
        Ok(())
    }

    pub fn bind_controller(&mut self, peer: PeerInfo) -> Result<(), ErrorCode> {
        if peer.role != BoardRole::ControllerBoard {
            return Err(ErrorCode::PeerRejected);
        }
        self.link.bind_peer(peer).map_err(map_link_error)?;
        self.handle_event(BoardEvent::PeerPaired)
    }

    pub fn publish_telemetry(&mut self, telemetry: PoseTelemetry) -> Result<(), ErrorCode> {
        let envelope = Envelope::new(
            telemetry.sequence,
            self.session_id,
            BoardRole::PoseBoard,
            BoardRole::ControllerBoard,
            Payload::ImuTelemetry(telemetry),
        );
        self.link.send_frame(&envelope).map_err(map_link_error)
    }

    pub fn publish_next_telemetry(&mut self, now: TimestampMs) -> Result<(), ErrorCode> {
        let sequence = self.take_sequence();
        let telemetry = self.ports.read_telemetry(sequence, now)?;
        self.battery_mv = telemetry.battery_mv;
        self.publish_telemetry(telemetry)
    }

    pub fn update_battery_mv(&mut self, battery_mv: u16) {
        self.battery_mv = battery_mv;
    }

    pub fn publish_heartbeat(&mut self) -> Result<(), ErrorCode> {
        let status = heartbeat_status(self.status(), self.battery_mv);
        let envelope = Envelope::new(
            self.take_sequence(),
            self.session_id,
            BoardRole::PoseBoard,
            BoardRole::ControllerBoard,
            Payload::Heartbeat(Heartbeat {
                device_id: self.device_id,
                status,
            }),
        );
        self.link.send_frame(&envelope).map_err(map_link_error)
    }

    fn take_sequence(&mut self) -> Sequence {
        let value = self.next_sequence;
        self.next_sequence.0 = self.next_sequence.0.wrapping_add(1).max(1);
        value
    }
}

fn heartbeat_status(status: BoardStatusSnapshot, battery_mv: u16) -> HeartbeatStatus {
    HeartbeatStatus {
        lifecycle: status.lifecycle,
        link_state: status.link_state,
        power_state: status.power_state,
        stream_state: status.stream_state,
        battery_mv,
        last_error: status.last_error,
    }
}

struct PoseBoardRuntime<'a, L, P> {
    link: &'a mut L,
    ports: &'a mut P,
    peer: Option<PeerInfo>,
    session_id: SessionId,
    next_sequence: &'a mut Sequence,
    device_id: DeviceId,
    battery_mv: u16,
}

impl<L, P> BoardRuntime for PoseBoardRuntime<'_, L, P>
where
    L: DatagramLink,
    P: PoseBoardPorts,
{
    fn execute(&mut self, action: BoardAction) -> Result<Option<BoardEvent>, ErrorCode> {
        match action {
            BoardAction::StartPairing => self.link.start_pairing().map_err(map_link_error)?,
            BoardAction::StopPairing => self.link.stop_pairing().map_err(map_link_error)?,
            BoardAction::StartImu => {
                self.ports.start_imu()?;
                return Ok(Some(BoardEvent::ImuReady));
            }
            BoardAction::StopImu => self.ports.stop_imu()?,
            BoardAction::StartTelemetry => self.ports.start_telemetry()?,
            BoardAction::PersistPeer => {
                if let Some(peer) = self.peer {
                    self.ports.persist_peer(peer)?;
                }
            }
            BoardAction::StopTelemetry => self.ports.stop_telemetry()?,
            BoardAction::ReleasePowerLatch => self.ports.release_power_latch()?,
            BoardAction::ShowFault(error) => self.ports.show_fault(error),
            BoardAction::SendAck(ack) => self.send_payload(Payload::Ack(ack))?,
            BoardAction::PersistPoseConfig(dto) => self.ports.persist_profile(dto)?,
            BoardAction::SendConfigUpdateResult(result) => {
                self.send_payload(Payload::ConfigUpdateResult(result))?;
            }
            BoardAction::SendPowerOffNotice(reason) => {
                self.send_payload(Payload::PowerOffNotice(PowerOffNotice { reason }))?;
            }
            BoardAction::SendPowerOffRequest(reason) => {
                self.send_payload(Payload::PowerOffRequest(PowerOffRequest { reason }))?;
            }
            BoardAction::SendHeartbeat => {
                let status = heartbeat_for(
                    BoardLifecycle::ConnectedIdle,
                    smartimu_core::LinkState::Stable,
                    smartimu_core::PowerState::On,
                    smartimu_core::StreamState::Stopped,
                    self.battery_mv,
                );
                self.send_payload(Payload::Heartbeat(Heartbeat {
                    device_id: self.device_id,
                    status,
                }))?;
            }
            BoardAction::StartHandshake
            | BoardAction::SendHello
            | BoardAction::SendImuStreamStartRequest(_)
            | BoardAction::SendImuStreamStopRequest
            | BoardAction::MarkRemoteOffline
            | BoardAction::EnterSafeControl => {}
        }
        Ok(None)
    }
}

impl<L, P> PoseBoardRuntime<'_, L, P>
where
    L: DatagramLink,
{
    fn send_payload(&mut self, payload: Payload) -> Result<(), ErrorCode> {
        let envelope = Envelope::new(
            self.take_sequence(),
            self.session_id,
            BoardRole::PoseBoard,
            BoardRole::ControllerBoard,
            payload,
        );
        self.link.send_frame(&envelope).map_err(map_link_error)
    }

    fn take_sequence(&mut self) -> Sequence {
        let value = *self.next_sequence;
        self.next_sequence.0 = self.next_sequence.0.wrapping_add(1).max(1);
        value
    }
}

pub fn pose_event_from_envelope(envelope: Envelope, now: TimestampMs) -> Option<BoardEvent> {
    match envelope.payload {
        Payload::ImuStreamStartRequest(request) => Some(BoardEvent::ImuStreamStartRequest {
            sequence: envelope.sequence,
            request,
            now,
        }),
        Payload::ImuStreamStopRequest(_) => Some(BoardEvent::ImuStreamStopRequest {
            sequence: envelope.sequence,
        }),
        Payload::PowerOffRequest(request) => Some(BoardEvent::RemotePowerOffRequest(request)),
        Payload::PowerOffNotice(notice) => Some(BoardEvent::PeerPowerOffNoticeReceived {
            reason: notice.reason,
        }),
        Payload::Heartbeat(heartbeat) => Some(BoardEvent::HeartbeatReceived {
            at: now,
            status: heartbeat.status,
        }),
        Payload::ConfigUpdateRequest(request) => Some(BoardEvent::ConfigUpdateRequest {
            sequence: envelope.sequence,
            dto: request.dto,
        }),
        _ => None,
    }
}

fn map_link_error(error: LinkError) -> ErrorCode {
    match error {
        LinkError::NotPaired => ErrorCode::PeerRejected,
        LinkError::Encode(_) | LinkError::Decode(_) => ErrorCode::ProtocolMismatch,
        LinkError::DriverFailed | LinkError::WouldBlock => ErrorCode::ActionFailed,
    }
}

pub fn shutdown_event(reason: PowerOffReason) -> BoardEvent {
    match reason {
        PowerOffReason::BatteryCritical => BoardEvent::BatteryCritical,
        _ => BoardEvent::ShutdownHoldSatisfied,
    }
}
