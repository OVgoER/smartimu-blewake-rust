#![no_std]

mod maintenance;
mod phone_gateway;

pub use maintenance::{
    MaintenanceAction, MaintenanceCommand, MaintenanceConsole, MaintenanceContext,
    MaintenanceOutput, MaintenanceReply, MaintenanceTarget, MaintenanceVersion, format_reply,
    parse_ascii_command,
};
pub use phone_gateway::{
    GatewayOutput, PhoneCommand, PhoneGateway, PhoneGatewayContext, PhoneReply,
    default_controller_snapshot,
};

use smartimu_core::{
    BoardConfigDto, BoardLifecycle, BoardRole, DeviceId, DeviceProfile, ErrorCode, HeartbeatStatus,
    ProfileSnapshot, RemotePoseBoardSnapshot, Sequence, SessionId, TimestampMs,
};
use smartimu_link::{DatagramLink, LinkError, PeerInfo};
use smartimu_protocol::{
    ConfigUpdateRequest, Envelope, Heartbeat, Payload, PowerOffNotice, PowerOffRequest,
};
pub use smartimu_state::BoardStatusSnapshot;
use smartimu_state::{
    BoardAction, BoardEvent, BoardRuntime, ControllerBoardActor, default_stream_request,
};

pub trait ControllerBoardPorts {
    fn persist_profile(&mut self, snapshot: ProfileSnapshot) -> Result<(), ErrorCode>;
    fn persist_peer(&mut self, peer: PeerInfo) -> Result<(), ErrorCode>;
    fn clear_pairing(&mut self) -> Result<(), ErrorCode>;
    fn restore_factory_config(&mut self) -> Result<(), ErrorCode>;
    fn enter_safe_control(&mut self);
    fn release_power_latch(&mut self) -> Result<(), ErrorCode>;
    fn enter_bootloader(&mut self) -> Result<(), ErrorCode>;
    fn reboot(&mut self) -> Result<(), ErrorCode>;
    fn show_fault(&mut self, error: ErrorCode);
}

pub struct ControllerBoardApp<L, P> {
    actor: ControllerBoardActor,
    link: L,
    ports: P,
    phone_gateway: PhoneGateway,
    maintenance: MaintenanceConsole,
    session_id: SessionId,
    next_sequence: Sequence,
    device_id: DeviceId,
    profile: ProfileSnapshot,
    version: MaintenanceVersion,
}

impl<L, P> ControllerBoardApp<L, P>
where
    L: DatagramLink,
    P: ControllerBoardPorts,
{
    pub fn new(
        profile: ProfileSnapshot,
        link: L,
        ports: P,
        session_id: SessionId,
        device_id: DeviceId,
        version: MaintenanceVersion,
    ) -> Self {
        Self {
            actor: ControllerBoardActor::new(profile.profile),
            link,
            ports,
            phone_gateway: PhoneGateway::new(session_id),
            maintenance: MaintenanceConsole::new(),
            session_id,
            next_sequence: Sequence(1),
            device_id,
            profile,
            version,
        }
    }

    pub fn state(&self) -> BoardLifecycle {
        self.actor.state()
    }

    pub fn status(&self) -> BoardStatusSnapshot {
        self.actor.status()
    }

    pub fn remote_pose(&self) -> RemotePoseBoardSnapshot {
        self.actor.remote()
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
        let mut runtime = ControllerRuntime {
            link: &mut self.link,
            ports: &mut self.ports,
            peer,
            session_id: self.session_id,
            next_sequence: &mut self.next_sequence,
        };
        self.actor.dispatch(event, &mut runtime)
    }

    pub fn bind_pose_board(&mut self, peer: PeerInfo) -> Result<(), ErrorCode> {
        if peer.role != BoardRole::PoseBoard {
            return Err(ErrorCode::PeerRejected);
        }
        self.link.bind_peer(peer).map_err(map_link_error)?;
        self.handle_event(BoardEvent::PeerPaired)
    }

    pub fn poll_link(&mut self, now: TimestampMs) -> Result<(), ErrorCode> {
        while let Some(envelope) = self.link.poll_frame().map_err(map_link_error)? {
            if let Some(event) = controller_event_from_envelope(envelope, now) {
                self.handle_event(event)?;
            }
        }
        Ok(())
    }

    pub fn request_pose_stream(&mut self, now: TimestampMs) -> Result<(), ErrorCode> {
        self.handle_event(start_pose_stream_event(self.profile.profile, now))
    }

    pub fn publish_heartbeat(&mut self) -> Result<(), ErrorCode> {
        let status = heartbeat_status(self.status());
        let envelope = Envelope::new(
            self.take_sequence(),
            self.session_id,
            BoardRole::ControllerBoard,
            BoardRole::PoseBoard,
            Payload::Heartbeat(Heartbeat {
                device_id: self.device_id,
                status,
            }),
        );
        self.link.send_frame(&envelope).map_err(map_link_error)
    }

    pub fn handle_phone_command(
        &mut self,
        command: PhoneCommand,
    ) -> Result<Option<PhoneReply>, ErrorCode> {
        let context = PhoneGatewayContext {
            controller_profile: self.profile,
            remote_pose: self.actor.remote(),
            controller_state: self.actor.state(),
        };
        let outputs = self.phone_gateway.handle(command, context);
        let mut reply = None;
        for output in outputs {
            match output {
                GatewayOutput::Reply(value) => reply = Some(value),
                GatewayOutput::ControllerEvent(event) => self.handle_event(event)?,
                GatewayOutput::SendToPoseBoard(envelope) => {
                    self.link.send_frame(&envelope).map_err(map_link_error)?;
                }
                GatewayOutput::PersistControllerProfile(snapshot) => {
                    self.ports.persist_profile(snapshot)?;
                    self.profile = snapshot;
                }
            }
        }
        Ok(reply)
    }

    pub fn handle_maintenance_command(
        &mut self,
        command: MaintenanceCommand,
    ) -> Result<Option<MaintenanceReply>, ErrorCode> {
        let context = MaintenanceContext {
            role: BoardRole::ControllerBoard,
            device_id: self.device_id,
            lifecycle: self.actor.state(),
            version: self.version,
            profile: self.profile,
            remote_pose: Some(self.actor.remote()),
            last_error: ErrorCode::None,
        };
        let outputs = self.maintenance.handle(command, context);
        let mut reply = None;
        for output in outputs {
            match output {
                MaintenanceOutput::Reply(value) => reply = Some(value),
                MaintenanceOutput::Action(action) => self.execute_maintenance_action(action)?,
            }
        }
        Ok(reply)
    }

    fn execute_maintenance_action(&mut self, action: MaintenanceAction) -> Result<(), ErrorCode> {
        match action {
            MaintenanceAction::PersistProfile(snapshot) => {
                self.ports.persist_profile(snapshot)?;
                self.profile = snapshot;
            }
            MaintenanceAction::ForwardConfigToPose(dto) => self.send_pose_config(dto)?,
            MaintenanceAction::PhoneStartPoseStream => {
                let _ = self.handle_phone_command(PhoneCommand::StartPoseStream {
                    now: TimestampMs(0),
                })?;
            }
            MaintenanceAction::PhoneStopPoseStream => {
                let _ = self.handle_phone_command(PhoneCommand::StopPoseStream)?;
            }
            MaintenanceAction::PhoneReadPoseSnapshot => {
                let _ = self.handle_phone_command(PhoneCommand::ReadPoseBoardSnapshot)?;
            }
            MaintenanceAction::RestoreFactoryConfig(_) => self.ports.restore_factory_config()?,
            MaintenanceAction::ClearPairing(_) => self.ports.clear_pairing()?,
            MaintenanceAction::EnterBootloader => self.ports.enter_bootloader()?,
            MaintenanceAction::Reboot => self.ports.reboot()?,
        }
        Ok(())
    }

    fn send_pose_config(&mut self, dto: BoardConfigDto) -> Result<(), ErrorCode> {
        let envelope = Envelope::new(
            self.take_sequence(),
            self.session_id,
            BoardRole::ControllerBoard,
            BoardRole::PoseBoard,
            Payload::ConfigUpdateRequest(ConfigUpdateRequest { dto }),
        );
        self.link.send_frame(&envelope).map_err(map_link_error)
    }

    fn take_sequence(&mut self) -> Sequence {
        let value = self.next_sequence;
        self.next_sequence.0 = self.next_sequence.0.wrapping_add(1).max(1);
        value
    }
}

fn heartbeat_status(status: BoardStatusSnapshot) -> HeartbeatStatus {
    HeartbeatStatus {
        lifecycle: status.lifecycle,
        link_state: status.link_state,
        power_state: status.power_state,
        stream_state: status.stream_state,
        battery_mv: 0,
        last_error: status.last_error,
    }
}

struct ControllerRuntime<'a, L, P> {
    link: &'a mut L,
    ports: &'a mut P,
    peer: Option<PeerInfo>,
    session_id: SessionId,
    next_sequence: &'a mut Sequence,
}

impl<L, P> BoardRuntime for ControllerRuntime<'_, L, P>
where
    L: DatagramLink,
    P: ControllerBoardPorts,
{
    fn execute(&mut self, action: BoardAction) -> Result<Option<BoardEvent>, ErrorCode> {
        match action {
            BoardAction::StartPairing => self.link.start_pairing().map_err(map_link_error)?,
            BoardAction::StopPairing => self.link.stop_pairing().map_err(map_link_error)?,
            BoardAction::SendImuStreamStartRequest(request) => {
                self.send_payload(Payload::ImuStreamStartRequest(request))?;
            }
            BoardAction::SendImuStreamStopRequest => {
                self.send_payload(Payload::ImuStreamStopRequest(
                    smartimu_protocol::ImuStreamStopRequest {
                        reason: smartimu_protocol::StopReason::Operator,
                    },
                ))?;
            }
            BoardAction::SendPowerOffNotice(reason) => {
                self.send_payload(Payload::PowerOffNotice(PowerOffNotice { reason }))?;
            }
            BoardAction::SendPowerOffRequest(reason) => {
                self.send_payload(Payload::PowerOffRequest(PowerOffRequest { reason }))?;
            }
            BoardAction::EnterSafeControl => self.ports.enter_safe_control(),
            BoardAction::ReleasePowerLatch => self.ports.release_power_latch()?,
            BoardAction::ShowFault(error) => self.ports.show_fault(error),
            BoardAction::PersistPeer => {
                if let Some(peer) = self.peer {
                    self.ports.persist_peer(peer)?;
                }
            }
            BoardAction::PersistPoseConfig(_)
            | BoardAction::SendConfigUpdateResult(_)
            | BoardAction::StartHandshake
            | BoardAction::SendHello
            | BoardAction::SendHeartbeat
            | BoardAction::SendAck(_)
            | BoardAction::StartImu
            | BoardAction::StopImu
            | BoardAction::StartTelemetry
            | BoardAction::StopTelemetry
            | BoardAction::MarkRemoteOffline => {}
        }
        Ok(None)
    }
}

impl<L, P> ControllerRuntime<'_, L, P>
where
    L: DatagramLink,
{
    fn send_payload(&mut self, payload: Payload) -> Result<(), ErrorCode> {
        let envelope = Envelope::new(
            self.take_sequence(),
            self.session_id,
            BoardRole::ControllerBoard,
            BoardRole::PoseBoard,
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

pub fn controller_event_from_envelope(envelope: Envelope, now: TimestampMs) -> Option<BoardEvent> {
    match envelope.payload {
        Payload::Ack(ack) => Some(BoardEvent::StreamStartAck {
            sequence: ack.acked_sequence,
            accepted: ack.accepted,
        }),
        Payload::ImuTelemetry(telemetry) => Some(BoardEvent::PoseTelemetryReceived {
            sequence: telemetry.sequence,
            at: telemetry.timestamp_ms,
        }),
        Payload::Heartbeat(heartbeat) => Some(BoardEvent::HeartbeatReceived {
            at: now,
            status: heartbeat.status,
        }),
        Payload::ConfigUpdateResult(result) => Some(BoardEvent::ConfigUpdateResultReceived {
            accepted: result.accepted,
            error: result.error,
        }),
        Payload::PowerOffNotice(notice) => Some(BoardEvent::PeerPowerOffNoticeReceived {
            reason: notice.reason,
        }),
        Payload::PowerOffRequest(request) => Some(BoardEvent::RemotePowerOffRequest(request)),
        _ => None,
    }
}

pub fn start_pose_stream_event(profile: DeviceProfile, now: TimestampMs) -> BoardEvent {
    BoardEvent::ImuStreamStartRequest {
        sequence: Sequence(0),
        request: default_stream_request(profile),
        now,
    }
}

fn map_link_error(error: LinkError) -> ErrorCode {
    match error {
        LinkError::NotPaired => ErrorCode::PeerRejected,
        LinkError::Encode(_) | LinkError::Decode(_) => ErrorCode::ProtocolMismatch,
        LinkError::DriverFailed | LinkError::WouldBlock => ErrorCode::ActionFailed,
    }
}
