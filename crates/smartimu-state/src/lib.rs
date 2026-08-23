#![no_std]

use heapless::{Deque, Vec};
use smartimu_core::{
    BoardConfigDto, BoardLifecycle, DeviceProfile, ErrorCode, HeartbeatStatus, LinkState,
    PowerState, RemoteControllerBoardSession, RemotePoseBoardSnapshot, Sequence, StreamState,
    TimestampMs,
};
use smartimu_protocol::{
    Ack, ConfigUpdateResult, ImuStreamStartRequest, PowerOffReason, PowerOffRequest,
};

pub type Actions = Vec<BoardAction, 8>;
type InternalEvents = Deque<BoardEvent, 16>;

pub trait BoardRuntime {
    fn execute(&mut self, action: BoardAction) -> Result<Option<BoardEvent>, ErrorCode>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActorStats {
    pub dispatched_events: u32,
    pub executed_actions: u32,
    pub failed_actions: u32,
}

impl ActorStats {
    pub const ZERO: Self = Self {
        dispatched_events: 0,
        executed_actions: 0,
        failed_actions: 0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardStatusSnapshot {
    pub lifecycle: BoardLifecycle,
    pub link_state: LinkState,
    pub power_state: PowerState,
    pub stream_state: StreamState,
    pub last_error: ErrorCode,
}

#[derive(Debug, Clone)]
pub struct PoseBoardActor {
    machine: PoseBoardMachine,
    internal_queue: InternalEvents,
    max_internal_events_per_turn: u8,
    stats: ActorStats,
}

impl PoseBoardActor {
    pub fn new(profile: DeviceProfile) -> Self {
        Self {
            machine: PoseBoardMachine::new(profile),
            internal_queue: InternalEvents::new(),
            max_internal_events_per_turn: profile.actor.max_internal_events_per_turn,
            stats: ActorStats::ZERO,
        }
    }

    pub const fn state(&self) -> BoardLifecycle {
        self.machine.state()
    }

    pub const fn status(&self) -> BoardStatusSnapshot {
        self.machine.status()
    }

    pub const fn stats(&self) -> ActorStats {
        self.stats
    }

    pub fn dispatch<R: BoardRuntime>(
        &mut self,
        event: BoardEvent,
        runtime: &mut R,
    ) -> Result<(), ErrorCode> {
        dispatch_actor_event(
            &mut self.machine,
            &mut self.internal_queue,
            self.max_internal_events_per_turn,
            &mut self.stats,
            event,
            runtime,
        )
    }
}

#[derive(Debug, Clone)]
pub struct ControllerBoardActor {
    machine: ControllerBoardMachine,
    internal_queue: InternalEvents,
    max_internal_events_per_turn: u8,
    stats: ActorStats,
}

impl ControllerBoardActor {
    pub fn new(profile: DeviceProfile) -> Self {
        Self {
            machine: ControllerBoardMachine::new(profile),
            internal_queue: InternalEvents::new(),
            max_internal_events_per_turn: profile.actor.max_internal_events_per_turn,
            stats: ActorStats::ZERO,
        }
    }

    pub const fn state(&self) -> BoardLifecycle {
        self.machine.state()
    }

    pub const fn status(&self) -> BoardStatusSnapshot {
        self.machine.status()
    }

    pub const fn remote(&self) -> RemotePoseBoardSnapshot {
        self.machine.remote()
    }

    pub const fn stats(&self) -> ActorStats {
        self.stats
    }

    pub fn dispatch<R: BoardRuntime>(
        &mut self,
        event: BoardEvent,
        runtime: &mut R,
    ) -> Result<(), ErrorCode> {
        dispatch_actor_event(
            &mut self.machine,
            &mut self.internal_queue,
            self.max_internal_events_per_turn,
            &mut self.stats,
            event,
            runtime,
        )
    }
}

trait Machine {
    fn handle_event(&mut self, event: BoardEvent) -> Actions;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardEvent {
    BootReady,
    PairingHoldSatisfied,
    PeerPaired,
    PeerHandshakeOk,
    LinkStable,
    HeartbeatReceived {
        at: TimestampMs,
        status: HeartbeatStatus,
    },
    HeartbeatTimeout,
    PowerOnHoldSatisfied,
    ShutdownHoldSatisfied,
    BatteryLow,
    BatteryCritical,
    RemotePowerOffRequest(PowerOffRequest),
    PeerPowerOffNoticeReceived {
        reason: PowerOffReason,
    },
    ImuReady,
    ImuInitFailed,
    ImuStreamStartRequest {
        sequence: Sequence,
        request: ImuStreamStartRequest,
        now: TimestampMs,
    },
    ImuStreamStopRequest {
        sequence: Sequence,
    },
    ConfigUpdateRequest {
        sequence: Sequence,
        dto: BoardConfigDto,
    },
    StreamStartAck {
        sequence: Sequence,
        accepted: bool,
    },
    PoseTelemetryReceived {
        sequence: Sequence,
        at: TimestampMs,
    },
    ConfigUpdateResultReceived {
        accepted: bool,
        error: ErrorCode,
    },
    TelemetryStale,
    StreamLeaseExpired,
    ControlAckTimeout,
    ActionFailed(ErrorCode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardAction {
    StartPairing,
    StopPairing,
    PersistPeer,
    StartHandshake,
    SendHello,
    SendHeartbeat,
    SendAck(Ack),
    PersistPoseConfig(BoardConfigDto),
    SendConfigUpdateResult(ConfigUpdateResult),
    SendPowerOffNotice(PowerOffReason),
    SendPowerOffRequest(PowerOffReason),
    SendImuStreamStartRequest(ImuStreamStartRequest),
    SendImuStreamStopRequest,
    StartImu,
    StopImu,
    StartTelemetry,
    StopTelemetry,
    MarkRemoteOffline,
    EnterSafeControl,
    ReleasePowerLatch,
    ShowFault(ErrorCode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoseBoardMachine {
    state: BoardLifecycle,
    profile: DeviceProfile,
    link_state: LinkState,
    power_state: PowerState,
    imu_ready: bool,
    stable_link: bool,
    session: RemoteControllerBoardSession,
    last_error: ErrorCode,
}

impl PoseBoardMachine {
    pub fn new(profile: DeviceProfile) -> Self {
        Self {
            state: BoardLifecycle::Booting,
            profile,
            link_state: LinkState::Unpaired,
            power_state: PowerState::On,
            imu_ready: false,
            stable_link: false,
            session: RemoteControllerBoardSession::default(),
            last_error: ErrorCode::None,
        }
    }

    pub const fn state(&self) -> BoardLifecycle {
        self.state
    }

    pub const fn status(&self) -> BoardStatusSnapshot {
        BoardStatusSnapshot {
            lifecycle: self.state,
            link_state: self.link_state,
            power_state: self.power_state,
            stream_state: if self.session.stream_requested {
                StreamState::Active
            } else {
                StreamState::Stopped
            },
            last_error: self.last_error,
        }
    }

    pub fn handle(&mut self, event: BoardEvent) -> Actions {
        let mut actions = Actions::new();

        if self.handle_global(event, &mut actions) {
            return actions;
        }

        match self.state {
            BoardLifecycle::Booting => match event {
                BoardEvent::BootReady => {
                    self.link_state = LinkState::Handshaking;
                    self.state = BoardLifecycle::Linking;
                    push(&mut actions, BoardAction::StartHandshake);
                    push(&mut actions, BoardAction::StartImu);
                }
                BoardEvent::PairingHoldSatisfied => {
                    self.link_state = LinkState::Pairing;
                    self.state = BoardLifecycle::Pairing;
                    push(&mut actions, BoardAction::StartPairing);
                }
                BoardEvent::ImuInitFailed => self.fault(ErrorCode::ImuInitFailed, &mut actions),
                _ => {}
            },
            BoardLifecycle::Pairing => match event {
                BoardEvent::PeerPaired => {
                    self.link_state = LinkState::Paired;
                    self.state = BoardLifecycle::Linking;
                    push(&mut actions, BoardAction::PersistPeer);
                    push(&mut actions, BoardAction::StopPairing);
                    push(&mut actions, BoardAction::StartHandshake);
                }
                BoardEvent::HeartbeatTimeout => {
                    self.link_state = LinkState::Unpaired;
                }
                _ => {}
            },
            BoardLifecycle::Linking => match event {
                BoardEvent::ImuReady => self.imu_ready = true,
                BoardEvent::PeerHandshakeOk | BoardEvent::LinkStable => {
                    self.stable_link = true;
                    self.link_state = LinkState::Stable;
                    self.state = BoardLifecycle::ConnectedIdle;
                    push(&mut actions, BoardAction::SendHello);
                }
                BoardEvent::HeartbeatTimeout => {
                    self.stable_link = false;
                    self.link_state = LinkState::Timeout;
                }
                _ => {}
            },
            BoardLifecycle::ConnectedIdle => match event {
                BoardEvent::ConfigUpdateRequest { sequence, dto } => {
                    if dto.profile.validate().is_ok() {
                        push(&mut actions, BoardAction::PersistPoseConfig(dto));
                        push(
                            &mut actions,
                            BoardAction::SendConfigUpdateResult(ConfigUpdateResult {
                                accepted: true,
                                profile_version: dto.profile_version,
                                error: ErrorCode::None,
                            }),
                        );
                    } else {
                        push(
                            &mut actions,
                            BoardAction::SendConfigUpdateResult(ConfigUpdateResult {
                                accepted: false,
                                profile_version: dto.profile_version,
                                error: ErrorCode::ConfigInvalid,
                            }),
                        );
                    }
                    push(&mut actions, BoardAction::SendAck(Ack::ok(sequence)));
                }
                BoardEvent::ImuReady => self.imu_ready = true,
                BoardEvent::ImuStreamStartRequest {
                    sequence,
                    request,
                    now,
                } => {
                    if self.can_stream(now, request.lease_ms) {
                        self.state = BoardLifecycle::Streaming;
                        self.session.stream_requested = true;
                        self.session.stream_lease_until_ms =
                            TimestampMs(now.0 + request.lease_ms as u64);
                        self.session.last_command_sequence = sequence;
                        push(&mut actions, BoardAction::SendAck(Ack::ok(sequence)));
                        push(&mut actions, BoardAction::StartTelemetry);
                    } else {
                        push(
                            &mut actions,
                            BoardAction::SendAck(Ack::reject(sequence, ErrorCode::IllegalEvent)),
                        );
                    }
                }
                BoardEvent::HeartbeatTimeout => {
                    self.stable_link = false;
                    self.link_state = LinkState::Timeout;
                    self.state = BoardLifecycle::Linking;
                }
                _ => {}
            },
            BoardLifecycle::Streaming => match event {
                BoardEvent::ConfigUpdateRequest { sequence, dto } => {
                    if dto.profile.validate().is_ok() {
                        push(&mut actions, BoardAction::PersistPoseConfig(dto));
                        push(
                            &mut actions,
                            BoardAction::SendConfigUpdateResult(ConfigUpdateResult {
                                accepted: true,
                                profile_version: dto.profile_version,
                                error: ErrorCode::None,
                            }),
                        );
                    } else {
                        push(
                            &mut actions,
                            BoardAction::SendConfigUpdateResult(ConfigUpdateResult {
                                accepted: false,
                                profile_version: dto.profile_version,
                                error: ErrorCode::ConfigInvalid,
                            }),
                        );
                    }
                    push(&mut actions, BoardAction::SendAck(Ack::ok(sequence)));
                }
                BoardEvent::ImuStreamStopRequest { sequence } => {
                    self.session.stream_requested = false;
                    self.state = BoardLifecycle::ConnectedIdle;
                    push(&mut actions, BoardAction::SendAck(Ack::ok(sequence)));
                    push(&mut actions, BoardAction::StopTelemetry);
                }
                BoardEvent::HeartbeatTimeout | BoardEvent::StreamLeaseExpired => {
                    self.session.stream_requested = false;
                    self.state = BoardLifecycle::ConnectedIdle;
                    push(&mut actions, BoardAction::StopTelemetry);
                }
                BoardEvent::BatteryLow => {
                    self.power_state = PowerState::LowBattery;
                    self.session.stream_requested = false;
                    self.state = BoardLifecycle::ConnectedIdle;
                    push(&mut actions, BoardAction::StopTelemetry);
                }
                BoardEvent::ImuInitFailed => self.fault(ErrorCode::ImuRuntimeFailed, &mut actions),
                _ => {}
            },
            BoardLifecycle::ShuttingDown | BoardLifecycle::Fault => {}
            BoardLifecycle::RequestingStream | BoardLifecycle::ReceivingStream => {
                self.fault(ErrorCode::IllegalEvent, &mut actions)
            }
        }

        actions
    }

    fn handle_global(&mut self, event: BoardEvent, actions: &mut Actions) -> bool {
        match event {
            BoardEvent::ShutdownHoldSatisfied => {
                self.shutdown(PowerOffReason::UserLongPress, actions);
                true
            }
            BoardEvent::BatteryCritical => {
                self.shutdown(PowerOffReason::BatteryCritical, actions);
                true
            }
            BoardEvent::RemotePowerOffRequest(request) => {
                self.shutdown(request.reason, actions);
                true
            }
            BoardEvent::PeerPowerOffNoticeReceived { reason: _ } => {
                self.session.power_state = PowerState::PoweringOff;
                if self.state == BoardLifecycle::Streaming {
                    push(actions, BoardAction::StopTelemetry);
                }
                self.state = BoardLifecycle::ConnectedIdle;
                true
            }
            BoardEvent::ActionFailed(code) => {
                self.fault(code, actions);
                true
            }
            _ => false,
        }
    }

    fn can_stream(&self, now: TimestampMs, lease_ms: u32) -> bool {
        self.state == BoardLifecycle::ConnectedIdle
            && self.stable_link
            && self.imu_ready
            && self.power_state == PowerState::On
            && lease_ms >= self.profile.imu_stream.stream_lease_ms.min(lease_ms)
            && now.0 > 0
    }

    fn shutdown(&mut self, reason: PowerOffReason, actions: &mut Actions) {
        if self.state == BoardLifecycle::Streaming {
            push(actions, BoardAction::StopTelemetry);
        }
        self.state = BoardLifecycle::ShuttingDown;
        self.power_state = PowerState::PoweringOff;
        if self.link_state == LinkState::Stable {
            push(actions, BoardAction::SendPowerOffNotice(reason));
        }
        push(actions, BoardAction::ReleasePowerLatch);
    }

    fn fault(&mut self, code: ErrorCode, actions: &mut Actions) {
        self.last_error = code;
        self.state = BoardLifecycle::Fault;
        push(actions, BoardAction::StopTelemetry);
        push(actions, BoardAction::ShowFault(code));
    }
}

impl Machine for PoseBoardMachine {
    fn handle_event(&mut self, event: BoardEvent) -> Actions {
        self.handle(event)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControllerBoardMachine {
    state: BoardLifecycle,
    profile: DeviceProfile,
    link_state: LinkState,
    power_state: PowerState,
    remote: RemotePoseBoardSnapshot,
    last_error: ErrorCode,
}

impl ControllerBoardMachine {
    pub fn new(profile: DeviceProfile) -> Self {
        Self {
            state: BoardLifecycle::Booting,
            profile,
            link_state: LinkState::Unpaired,
            power_state: PowerState::On,
            remote: RemotePoseBoardSnapshot::default(),
            last_error: ErrorCode::None,
        }
    }

    pub const fn state(&self) -> BoardLifecycle {
        self.state
    }

    pub const fn status(&self) -> BoardStatusSnapshot {
        BoardStatusSnapshot {
            lifecycle: self.state,
            link_state: self.link_state,
            power_state: self.power_state,
            stream_state: self.remote.stream_state,
            last_error: self.last_error,
        }
    }

    pub const fn remote(&self) -> RemotePoseBoardSnapshot {
        self.remote
    }

    pub fn handle(&mut self, event: BoardEvent) -> Actions {
        let mut actions = Actions::new();

        if self.handle_global(event, &mut actions) {
            return actions;
        }

        match self.state {
            BoardLifecycle::Booting => match event {
                BoardEvent::BootReady => {
                    self.link_state = LinkState::Handshaking;
                    self.state = BoardLifecycle::Linking;
                    push(&mut actions, BoardAction::StartHandshake);
                }
                BoardEvent::PairingHoldSatisfied => {
                    self.link_state = LinkState::Pairing;
                    self.state = BoardLifecycle::Pairing;
                    push(&mut actions, BoardAction::StartPairing);
                }
                _ => {}
            },
            BoardLifecycle::Pairing => {
                if event == BoardEvent::PeerPaired {
                    self.link_state = LinkState::Paired;
                    self.state = BoardLifecycle::Linking;
                    push(&mut actions, BoardAction::PersistPeer);
                    push(&mut actions, BoardAction::StopPairing);
                    push(&mut actions, BoardAction::StartHandshake);
                }
            }
            BoardLifecycle::Linking => match event {
                BoardEvent::PeerHandshakeOk | BoardEvent::LinkStable => {
                    self.link_state = LinkState::Stable;
                    self.remote.link_state = LinkState::Stable;
                    self.state = BoardLifecycle::ConnectedIdle;
                    push(&mut actions, BoardAction::SendHello);
                }
                BoardEvent::HeartbeatTimeout => {
                    self.link_state = LinkState::Timeout;
                    self.remote.link_state = LinkState::Timeout;
                }
                _ => {}
            },
            BoardLifecycle::ConnectedIdle => match event {
                BoardEvent::ConfigUpdateResultReceived { accepted, error } => {
                    if !accepted {
                        self.remote.last_error = error;
                    }
                }
                BoardEvent::ImuStreamStartRequest { request, .. } => {
                    self.state = BoardLifecycle::RequestingStream;
                    self.remote.stream_state = StreamState::Requested;
                    push(
                        &mut actions,
                        BoardAction::SendImuStreamStartRequest(request),
                    );
                }
                BoardEvent::HeartbeatTimeout => {
                    self.link_state = LinkState::Timeout;
                    self.remote.link_state = LinkState::Timeout;
                    push(&mut actions, BoardAction::EnterSafeControl);
                }
                _ => {}
            },
            BoardLifecycle::RequestingStream => match event {
                BoardEvent::StreamStartAck { accepted: true, .. } => {
                    self.state = BoardLifecycle::ReceivingStream;
                    self.remote.stream_state = StreamState::Active;
                }
                BoardEvent::StreamStartAck {
                    accepted: false, ..
                }
                | BoardEvent::ControlAckTimeout => {
                    self.state = BoardLifecycle::ConnectedIdle;
                    self.remote.stream_state = StreamState::Stopped;
                    push(&mut actions, BoardAction::EnterSafeControl);
                }
                _ => {}
            },
            BoardLifecycle::ReceivingStream => match event {
                BoardEvent::ConfigUpdateResultReceived { accepted, error } => {
                    if !accepted {
                        self.remote.last_error = error;
                    }
                }
                BoardEvent::PoseTelemetryReceived { sequence, at } => {
                    self.remote.last_sequence = sequence;
                    self.remote.last_telemetry_ms = at;
                    self.remote.stream_state = StreamState::Active;
                }
                BoardEvent::ImuStreamStopRequest { .. } => {
                    self.state = BoardLifecycle::ConnectedIdle;
                    self.remote.stream_state = StreamState::Stopped;
                    push(&mut actions, BoardAction::SendImuStreamStopRequest);
                }
                BoardEvent::TelemetryStale | BoardEvent::HeartbeatTimeout => {
                    self.state = BoardLifecycle::ConnectedIdle;
                    self.remote.stream_state = StreamState::Stale;
                    self.remote.link_state = if matches!(event, BoardEvent::HeartbeatTimeout) {
                        LinkState::Timeout
                    } else {
                        self.remote.link_state
                    };
                    push(&mut actions, BoardAction::EnterSafeControl);
                }
                _ => {}
            },
            BoardLifecycle::ShuttingDown | BoardLifecycle::Fault => {}
            BoardLifecycle::Streaming => self.fault(ErrorCode::IllegalEvent, &mut actions),
        }

        actions
    }

    fn handle_global(&mut self, event: BoardEvent, actions: &mut Actions) -> bool {
        match event {
            BoardEvent::HeartbeatReceived { at, status } => {
                self.remote.last_heartbeat_ms = at;
                self.remote.lifecycle = status.lifecycle;
                self.remote.link_state = status.link_state;
                self.remote.power_state = status.power_state;
                self.remote.stream_state = status.stream_state;
                self.remote.battery_mv = status.battery_mv;
                self.remote.last_error = status.last_error;
                true
            }
            BoardEvent::ShutdownHoldSatisfied => {
                self.shutdown(PowerOffReason::UserLongPress, actions);
                true
            }
            BoardEvent::BatteryCritical => {
                self.shutdown(PowerOffReason::BatteryCritical, actions);
                true
            }
            BoardEvent::PeerPowerOffNoticeReceived { reason: _ } => {
                self.remote.power_state = PowerState::PoweringOff;
                self.remote.stream_state = StreamState::Stopped;
                if self.state == BoardLifecycle::ReceivingStream {
                    self.state = BoardLifecycle::ConnectedIdle;
                    push(actions, BoardAction::EnterSafeControl);
                }
                true
            }
            BoardEvent::ActionFailed(code) => {
                self.fault(code, actions);
                true
            }
            _ => false,
        }
    }

    fn shutdown(&mut self, reason: PowerOffReason, actions: &mut Actions) {
        self.state = BoardLifecycle::ShuttingDown;
        self.power_state = PowerState::PoweringOff;
        self.remote.stream_state = StreamState::Stopped;
        if self.link_state == LinkState::Stable {
            push(actions, BoardAction::SendPowerOffNotice(reason));
        }
        push(actions, BoardAction::ReleasePowerLatch);
    }

    fn fault(&mut self, code: ErrorCode, actions: &mut Actions) {
        self.last_error = code;
        self.state = BoardLifecycle::Fault;
        push(actions, BoardAction::EnterSafeControl);
        push(actions, BoardAction::ShowFault(code));
    }
}

impl Machine for ControllerBoardMachine {
    fn handle_event(&mut self, event: BoardEvent) -> Actions {
        self.handle(event)
    }
}

fn push(actions: &mut Actions, action: BoardAction) {
    let _ = actions.push(action);
}

fn dispatch_actor_event<M, R>(
    machine: &mut M,
    internal_queue: &mut InternalEvents,
    max_internal_events_per_turn: u8,
    stats: &mut ActorStats,
    event: BoardEvent,
    runtime: &mut R,
) -> Result<(), ErrorCode>
where
    M: Machine,
    R: BoardRuntime,
{
    let _ = internal_queue.push_back(event);
    let mut processed_internal_events = 0u8;

    while let Some(next_event) = internal_queue.pop_front() {
        processed_internal_events = processed_internal_events.saturating_add(1);
        if processed_internal_events > max_internal_events_per_turn {
            let actions =
                machine.handle_event(BoardEvent::ActionFailed(ErrorCode::ActionLoopDetected));
            execute_actions(runtime, internal_queue, stats, actions)?;
            return Err(ErrorCode::ActionLoopDetected);
        }

        stats.dispatched_events = stats.dispatched_events.saturating_add(1);
        let actions = machine.handle_event(next_event);
        execute_actions(runtime, internal_queue, stats, actions)?;
    }

    Ok(())
}

fn execute_actions<R>(
    runtime: &mut R,
    internal_queue: &mut InternalEvents,
    stats: &mut ActorStats,
    actions: Actions,
) -> Result<(), ErrorCode>
where
    R: BoardRuntime,
{
    for action in actions {
        stats.executed_actions = stats.executed_actions.saturating_add(1);
        match runtime.execute(action) {
            Ok(Some(event)) => {
                if internal_queue.push_back(event).is_err() {
                    stats.failed_actions = stats.failed_actions.saturating_add(1);
                    return Err(ErrorCode::ActionLoopDetected);
                }
            }
            Ok(None) => {}
            Err(error) => {
                stats.failed_actions = stats.failed_actions.saturating_add(1);
                if internal_queue
                    .push_back(BoardEvent::ActionFailed(error))
                    .is_err()
                {
                    return Err(ErrorCode::ActionLoopDetected);
                }
                break;
            }
        }
    }

    Ok(())
}

pub fn default_stream_request(profile: DeviceProfile) -> ImuStreamStartRequest {
    ImuStreamStartRequest {
        rate_hz: profile.imu_stream.default_rate_hz,
        lease_ms: profile.imu_stream.stream_lease_ms,
        include_quaternion: profile.imu_stream.include_quaternion,
        include_raw_accel: profile.imu_stream.include_raw_accel,
        include_raw_gyro: profile.imu_stream.include_raw_gyro,
    }
}

pub fn heartbeat_for(
    lifecycle: BoardLifecycle,
    link_state: LinkState,
    power_state: PowerState,
    stream_state: StreamState,
    battery_mv: u16,
) -> HeartbeatStatus {
    HeartbeatStatus {
        lifecycle,
        link_state,
        power_state,
        stream_state,
        battery_mv,
        last_error: ErrorCode::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_streams_only_after_stable_link_request_and_imu_ready() {
        let profile = DeviceProfile::default_pose_board();
        let mut pose = PoseBoardMachine::new(profile);

        let actions = pose.handle(BoardEvent::BootReady);
        assert!(actions.contains(&BoardAction::StartHandshake));
        assert!(actions.contains(&BoardAction::StartImu));
        assert_eq!(pose.state(), BoardLifecycle::Linking);

        pose.handle(BoardEvent::ImuReady);
        pose.handle(BoardEvent::LinkStable);
        assert_eq!(pose.state(), BoardLifecycle::ConnectedIdle);

        let request = default_stream_request(profile);
        let actions = pose.handle(BoardEvent::ImuStreamStartRequest {
            sequence: Sequence(9),
            request,
            now: TimestampMs(100),
        });
        assert_eq!(pose.state(), BoardLifecycle::Streaming);
        assert!(actions.contains(&BoardAction::SendAck(Ack::ok(Sequence(9)))));
        assert!(actions.contains(&BoardAction::StartTelemetry));
    }

    #[test]
    fn pose_stops_streaming_on_heartbeat_timeout() {
        let profile = DeviceProfile::default_pose_board();
        let mut pose = PoseBoardMachine::new(profile);
        pose.handle(BoardEvent::BootReady);
        pose.handle(BoardEvent::ImuReady);
        pose.handle(BoardEvent::LinkStable);
        pose.handle(BoardEvent::ImuStreamStartRequest {
            sequence: Sequence(1),
            request: default_stream_request(profile),
            now: TimestampMs(100),
        });

        let actions = pose.handle(BoardEvent::HeartbeatTimeout);
        assert_eq!(pose.state(), BoardLifecycle::ConnectedIdle);
        assert!(actions.contains(&BoardAction::StopTelemetry));
    }

    #[test]
    fn pose_rejects_stream_start_before_link_and_imu_are_ready() {
        let profile = DeviceProfile::default_pose_board();
        let mut pose = PoseBoardMachine::new(profile);
        pose.handle(BoardEvent::BootReady);

        let actions = pose.handle(BoardEvent::ImuStreamStartRequest {
            sequence: Sequence(4),
            request: default_stream_request(profile),
            now: TimestampMs(100),
        });

        assert_eq!(pose.state(), BoardLifecycle::Linking);
        assert!(!actions.contains(&BoardAction::StartTelemetry));
    }

    #[test]
    fn pose_stream_stop_request_stops_data_flow() {
        let profile = DeviceProfile::default_pose_board();
        let mut pose = PoseBoardMachine::new(profile);
        pose.handle(BoardEvent::BootReady);
        pose.handle(BoardEvent::ImuReady);
        pose.handle(BoardEvent::LinkStable);
        pose.handle(BoardEvent::ImuStreamStartRequest {
            sequence: Sequence(1),
            request: default_stream_request(profile),
            now: TimestampMs(100),
        });

        let actions = pose.handle(BoardEvent::ImuStreamStopRequest {
            sequence: Sequence(2),
        });

        assert_eq!(pose.state(), BoardLifecycle::ConnectedIdle);
        assert!(actions.contains(&BoardAction::SendAck(Ack::ok(Sequence(2)))));
        assert!(actions.contains(&BoardAction::StopTelemetry));
    }

    #[test]
    fn pose_low_battery_shutdown_sends_notice_when_link_stable() {
        let profile = DeviceProfile::default_pose_board();
        let mut pose = PoseBoardMachine::new(profile);
        pose.handle(BoardEvent::BootReady);
        pose.handle(BoardEvent::ImuReady);
        pose.handle(BoardEvent::LinkStable);

        let actions = pose.handle(BoardEvent::BatteryCritical);

        assert_eq!(pose.state(), BoardLifecycle::ShuttingDown);
        assert_eq!(
            actions.as_slice(),
            &[
                BoardAction::SendPowerOffNotice(PowerOffReason::BatteryCritical),
                BoardAction::ReleasePowerLatch,
            ]
        );
    }

    #[test]
    fn controller_enters_receiving_after_stream_ack() {
        let profile = DeviceProfile::default_controller_board();
        let mut controller = ControllerBoardMachine::new(profile);
        controller.handle(BoardEvent::BootReady);
        controller.handle(BoardEvent::LinkStable);

        let actions = controller.handle(BoardEvent::ImuStreamStartRequest {
            sequence: Sequence(1),
            request: default_stream_request(profile),
            now: TimestampMs(1),
        });
        assert_eq!(controller.state(), BoardLifecycle::RequestingStream);
        assert!(matches!(
            actions.first(),
            Some(BoardAction::SendImuStreamStartRequest(_))
        ));

        controller.handle(BoardEvent::StreamStartAck {
            sequence: Sequence(1),
            accepted: true,
        });
        assert_eq!(controller.state(), BoardLifecycle::ReceivingStream);
    }

    #[test]
    fn controller_ack_timeout_returns_to_idle_and_safe_control() {
        let profile = DeviceProfile::default_controller_board();
        let mut controller = ControllerBoardMachine::new(profile);
        controller.handle(BoardEvent::BootReady);
        controller.handle(BoardEvent::LinkStable);
        controller.handle(BoardEvent::ImuStreamStartRequest {
            sequence: Sequence(1),
            request: default_stream_request(profile),
            now: TimestampMs(1),
        });

        let actions = controller.handle(BoardEvent::ControlAckTimeout);

        assert_eq!(controller.state(), BoardLifecycle::ConnectedIdle);
        assert_eq!(controller.remote().stream_state, StreamState::Stopped);
        assert!(actions.contains(&BoardAction::EnterSafeControl));
    }

    #[test]
    fn controller_stop_request_sends_stop_to_pose_board() {
        let profile = DeviceProfile::default_controller_board();
        let mut controller = ControllerBoardMachine::new(profile);
        controller.handle(BoardEvent::BootReady);
        controller.handle(BoardEvent::LinkStable);
        controller.handle(BoardEvent::ImuStreamStartRequest {
            sequence: Sequence(1),
            request: default_stream_request(profile),
            now: TimestampMs(1),
        });
        controller.handle(BoardEvent::StreamStartAck {
            sequence: Sequence(1),
            accepted: true,
        });

        let actions = controller.handle(BoardEvent::ImuStreamStopRequest {
            sequence: Sequence(2),
        });

        assert_eq!(controller.state(), BoardLifecycle::ConnectedIdle);
        assert_eq!(controller.remote().stream_state, StreamState::Stopped);
        assert!(actions.contains(&BoardAction::SendImuStreamStopRequest));
    }

    #[test]
    fn shutdown_sends_notice_before_releasing_latch_when_link_stable() {
        let profile = DeviceProfile::default_controller_board();
        let mut controller = ControllerBoardMachine::new(profile);
        controller.handle(BoardEvent::BootReady);
        controller.handle(BoardEvent::LinkStable);

        let actions = controller.handle(BoardEvent::ShutdownHoldSatisfied);
        assert_eq!(controller.state(), BoardLifecycle::ShuttingDown);
        assert_eq!(
            actions.as_slice(),
            &[
                BoardAction::SendPowerOffNotice(PowerOffReason::UserLongPress),
                BoardAction::ReleasePowerLatch,
            ]
        );
    }

    #[derive(Default)]
    struct RecordingRuntime {
        actions: heapless::Vec<BoardAction, 16>,
        fail_on: Option<BoardAction>,
    }

    impl BoardRuntime for RecordingRuntime {
        fn execute(&mut self, action: BoardAction) -> Result<Option<BoardEvent>, ErrorCode> {
            let _ = self.actions.push(action);
            if self.fail_on == Some(action) {
                return Err(ErrorCode::ActionFailed);
            }

            if action == BoardAction::StartImu {
                return Ok(Some(BoardEvent::ImuReady));
            }

            Ok(None)
        }
    }

    #[test]
    fn actor_executes_actions_and_internal_events_in_order() {
        let profile = DeviceProfile::default_pose_board();
        let mut actor = PoseBoardActor::new(profile);
        let mut runtime = RecordingRuntime::default();

        actor.dispatch(BoardEvent::BootReady, &mut runtime).unwrap();

        assert_eq!(actor.state(), BoardLifecycle::Linking);
        assert_eq!(actor.stats().dispatched_events, 2);
        assert_eq!(
            runtime.actions.as_slice(),
            &[BoardAction::StartHandshake, BoardAction::StartImu]
        );
    }

    #[test]
    fn actor_turns_action_failure_into_fault() {
        let profile = DeviceProfile::default_pose_board();
        let mut actor = PoseBoardActor::new(profile);
        let mut runtime = RecordingRuntime {
            fail_on: Some(BoardAction::StartImu),
            ..RecordingRuntime::default()
        };

        actor.dispatch(BoardEvent::BootReady, &mut runtime).unwrap();

        assert_eq!(actor.state(), BoardLifecycle::Fault);
        assert!(
            runtime
                .actions
                .contains(&BoardAction::ShowFault(ErrorCode::ActionFailed))
        );
    }
}
