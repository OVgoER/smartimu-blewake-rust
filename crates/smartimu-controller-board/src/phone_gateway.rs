use heapless::Vec;
use smartimu_core::{
    BoardConfigDto, BoardLifecycle, BoardRole, DeviceProfile, ErrorCode, ProfileSnapshot,
    RemotePoseBoardSnapshot, Sequence, TimestampMs,
};
use smartimu_protocol::{ConfigUpdateRequest, Envelope, Payload, PowerOffReason, PowerOffRequest};
use smartimu_state::{BoardEvent, default_stream_request};

pub type GatewayOutputs = Vec<GatewayOutput, 4>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneCommand {
    ReadControllerConfig,
    ReadPoseBoardSnapshot,
    WriteControllerConfig(BoardConfigDto),
    WritePoseBoardConfig(BoardConfigDto),
    StartPoseStream { now: TimestampMs },
    StopPoseStream,
    RequestPoseBoardPowerOff { reason: PowerOffReason },
    RequestControllerPowerOff { reason: PowerOffReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayOutput {
    Reply(PhoneReply),
    ControllerEvent(BoardEvent),
    SendToPoseBoard(Envelope),
    PersistControllerProfile(ProfileSnapshot),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneReply {
    ControllerConfig { snapshot: ProfileSnapshot },
    PoseBoardSnapshot { snapshot: RemotePoseBoardSnapshot },
    Accepted,
    Rejected { error: ErrorCode },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhoneGatewayContext {
    pub controller_profile: ProfileSnapshot,
    pub remote_pose: RemotePoseBoardSnapshot,
    pub controller_state: BoardLifecycle,
}

pub struct PhoneGateway {
    session_sequence: Sequence,
    session_id: smartimu_core::SessionId,
}

impl PhoneGateway {
    pub const fn new(session_id: smartimu_core::SessionId) -> Self {
        Self {
            session_sequence: Sequence(1),
            session_id,
        }
    }

    pub fn handle(
        &mut self,
        command: PhoneCommand,
        context: PhoneGatewayContext,
    ) -> GatewayOutputs {
        let mut outputs = GatewayOutputs::new();

        match command {
            PhoneCommand::ReadControllerConfig => push(
                &mut outputs,
                GatewayOutput::Reply(PhoneReply::ControllerConfig {
                    snapshot: context.controller_profile,
                }),
            ),
            PhoneCommand::ReadPoseBoardSnapshot => push(
                &mut outputs,
                GatewayOutput::Reply(PhoneReply::PoseBoardSnapshot {
                    snapshot: context.remote_pose,
                }),
            ),
            PhoneCommand::WriteControllerConfig(dto) => {
                if dto.target_role != BoardRole::ControllerBoard {
                    reject(&mut outputs, ErrorCode::ConfigInvalid);
                } else {
                    match dto.into_snapshot() {
                        Ok(snapshot) => {
                            push(
                                &mut outputs,
                                GatewayOutput::PersistControllerProfile(snapshot),
                            );
                            push(&mut outputs, GatewayOutput::Reply(PhoneReply::Accepted));
                        }
                        Err(error) => reject(&mut outputs, error),
                    }
                }
            }
            PhoneCommand::WritePoseBoardConfig(dto) => {
                if dto.target_role != BoardRole::PoseBoard {
                    reject(&mut outputs, ErrorCode::ConfigInvalid);
                } else if dto.into_snapshot().is_err() {
                    reject(&mut outputs, ErrorCode::ConfigInvalid);
                } else {
                    let envelope = self
                        .pose_envelope(Payload::ConfigUpdateRequest(ConfigUpdateRequest { dto }));
                    push(&mut outputs, GatewayOutput::SendToPoseBoard(envelope));
                    push(&mut outputs, GatewayOutput::Reply(PhoneReply::Accepted));
                }
            }
            PhoneCommand::StartPoseStream { now } => {
                let request = default_stream_request(context.controller_profile.profile);
                let sequence = self.next_sequence();
                push(
                    &mut outputs,
                    GatewayOutput::ControllerEvent(BoardEvent::ImuStreamStartRequest {
                        sequence,
                        request,
                        now,
                    }),
                );
            }
            PhoneCommand::StopPoseStream => {
                let sequence = self.next_sequence();
                push(
                    &mut outputs,
                    GatewayOutput::ControllerEvent(BoardEvent::ImuStreamStopRequest { sequence }),
                );
            }
            PhoneCommand::RequestPoseBoardPowerOff { reason } => {
                let envelope =
                    self.pose_envelope(Payload::PowerOffRequest(PowerOffRequest { reason }));
                push(&mut outputs, GatewayOutput::SendToPoseBoard(envelope));
                push(&mut outputs, GatewayOutput::Reply(PhoneReply::Accepted));
            }
            PhoneCommand::RequestControllerPowerOff { reason } => {
                let event = match reason {
                    PowerOffReason::BatteryCritical => BoardEvent::BatteryCritical,
                    _ => BoardEvent::ShutdownHoldSatisfied,
                };
                push(&mut outputs, GatewayOutput::ControllerEvent(event));
            }
        }

        outputs
    }

    fn pose_envelope(&mut self, payload: Payload) -> Envelope {
        let sequence = self.next_sequence();
        Envelope::new(
            sequence,
            self.session_id,
            BoardRole::ControllerBoard,
            BoardRole::PoseBoard,
            payload,
        )
    }

    fn next_sequence(&mut self) -> Sequence {
        let sequence = self.session_sequence;
        self.session_sequence.0 = self.session_sequence.0.wrapping_add(1).max(1);
        sequence
    }
}

fn push(outputs: &mut GatewayOutputs, output: GatewayOutput) {
    let _ = outputs.push(output);
}

fn reject(outputs: &mut GatewayOutputs, error: ErrorCode) {
    push(
        outputs,
        GatewayOutput::Reply(PhoneReply::Rejected { error }),
    );
}

pub fn default_controller_snapshot(profile_version: u32) -> ProfileSnapshot {
    ProfileSnapshot {
        schema_version: 1,
        profile_version,
        profile: DeviceProfile::default_controller_board(),
    }
}
