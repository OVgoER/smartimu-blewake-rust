use heapless::{String, Vec};
use smartimu_core::{
    BoardConfigDto, BoardLifecycle, BoardRole, DeviceId, ErrorCode, ProfileSnapshot,
    RemotePoseBoardSnapshot,
};

pub type MaintenanceOutputs = Vec<MaintenanceOutput, 4>;
pub type TextReply = String<160>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaintenanceCommand {
    Help,
    ReadVersion,
    ReadStatus,
    ReadConfig,
    RestoreFactoryConfig { target: MaintenanceTarget },
    ClearPairing { target: MaintenanceTarget },
    ApplyConfig(BoardConfigDto),
    PhoneStartPoseStream,
    PhoneStopPoseStream,
    PhoneReadPoseSnapshot,
    EnterBootloader,
    Reboot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaintenanceTarget {
    Local,
    PoseBoard,
    ControllerBoard,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaintenanceOutput {
    Reply(MaintenanceReply),
    Action(MaintenanceAction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaintenanceReply {
    Help,
    Version(MaintenanceVersion),
    Status(MaintenanceStatus),
    Config(ProfileSnapshot),
    Accepted,
    Rejected(ErrorCode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaintenanceAction {
    PersistProfile(ProfileSnapshot),
    ForwardConfigToPose(BoardConfigDto),
    PhoneStartPoseStream,
    PhoneStopPoseStream,
    PhoneReadPoseSnapshot,
    RestoreFactoryConfig(MaintenanceTarget),
    ClearPairing(MaintenanceTarget),
    EnterBootloader,
    Reboot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaintenanceVersion {
    pub protocol_version: u8,
    pub firmware_major: u8,
    pub firmware_minor: u8,
    pub firmware_patch: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaintenanceStatus {
    pub role: BoardRole,
    pub device_id: DeviceId,
    pub lifecycle: BoardLifecycle,
    pub remote_pose: Option<RemotePoseBoardSnapshot>,
    pub last_error: ErrorCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaintenanceContext {
    pub role: BoardRole,
    pub device_id: DeviceId,
    pub lifecycle: BoardLifecycle,
    pub version: MaintenanceVersion,
    pub profile: ProfileSnapshot,
    pub remote_pose: Option<RemotePoseBoardSnapshot>,
    pub last_error: ErrorCode,
}

pub struct MaintenanceConsole;

impl MaintenanceConsole {
    pub const fn new() -> Self {
        Self
    }

    pub fn handle(
        &mut self,
        command: MaintenanceCommand,
        context: MaintenanceContext,
    ) -> MaintenanceOutputs {
        let mut outputs = MaintenanceOutputs::new();

        match command {
            MaintenanceCommand::Help => reply(&mut outputs, MaintenanceReply::Help),
            MaintenanceCommand::ReadVersion => {
                reply(&mut outputs, MaintenanceReply::Version(context.version));
            }
            MaintenanceCommand::ReadStatus => reply(
                &mut outputs,
                MaintenanceReply::Status(MaintenanceStatus {
                    role: context.role,
                    device_id: context.device_id,
                    lifecycle: context.lifecycle,
                    remote_pose: context.remote_pose,
                    last_error: context.last_error,
                }),
            ),
            MaintenanceCommand::ReadConfig => {
                reply(&mut outputs, MaintenanceReply::Config(context.profile));
            }
            MaintenanceCommand::RestoreFactoryConfig { target } => {
                action(
                    &mut outputs,
                    MaintenanceAction::RestoreFactoryConfig(target),
                );
                reply(&mut outputs, MaintenanceReply::Accepted);
            }
            MaintenanceCommand::ClearPairing { target } => {
                action(&mut outputs, MaintenanceAction::ClearPairing(target));
                reply(&mut outputs, MaintenanceReply::Accepted);
            }
            MaintenanceCommand::ApplyConfig(dto) => {
                if dto.target_role == context.role {
                    match dto.into_snapshot() {
                        Ok(snapshot) => {
                            action(&mut outputs, MaintenanceAction::PersistProfile(snapshot));
                            reply(&mut outputs, MaintenanceReply::Accepted);
                        }
                        Err(error) => reply(&mut outputs, MaintenanceReply::Rejected(error)),
                    }
                } else if context.role == BoardRole::ControllerBoard
                    && dto.target_role == BoardRole::PoseBoard
                {
                    if dto.into_snapshot().is_ok() {
                        action(&mut outputs, MaintenanceAction::ForwardConfigToPose(dto));
                        reply(&mut outputs, MaintenanceReply::Accepted);
                    } else {
                        reply(
                            &mut outputs,
                            MaintenanceReply::Rejected(ErrorCode::ConfigInvalid),
                        );
                    }
                } else {
                    reply(
                        &mut outputs,
                        MaintenanceReply::Rejected(ErrorCode::ConfigInvalid),
                    );
                }
            }
            MaintenanceCommand::PhoneStartPoseStream => {
                action(&mut outputs, MaintenanceAction::PhoneStartPoseStream);
                reply(&mut outputs, MaintenanceReply::Accepted);
            }
            MaintenanceCommand::PhoneStopPoseStream => {
                action(&mut outputs, MaintenanceAction::PhoneStopPoseStream);
                reply(&mut outputs, MaintenanceReply::Accepted);
            }
            MaintenanceCommand::PhoneReadPoseSnapshot => {
                action(&mut outputs, MaintenanceAction::PhoneReadPoseSnapshot);
                reply(&mut outputs, MaintenanceReply::Accepted);
            }
            MaintenanceCommand::EnterBootloader => {
                action(&mut outputs, MaintenanceAction::EnterBootloader);
                reply(&mut outputs, MaintenanceReply::Accepted);
            }
            MaintenanceCommand::Reboot => {
                action(&mut outputs, MaintenanceAction::Reboot);
                reply(&mut outputs, MaintenanceReply::Accepted);
            }
        }

        outputs
    }
}

impl Default for MaintenanceConsole {
    fn default() -> Self {
        Self::new()
    }
}

pub fn parse_ascii_command(input: &str) -> Result<MaintenanceCommand, ParseError> {
    let trimmed = input.trim();
    match trimmed {
        "help" | "?" => Ok(MaintenanceCommand::Help),
        "version" | "ver" => Ok(MaintenanceCommand::ReadVersion),
        "status" => Ok(MaintenanceCommand::ReadStatus),
        "config" | "config read" => Ok(MaintenanceCommand::ReadConfig),
        "factory" | "factory local" => Ok(MaintenanceCommand::RestoreFactoryConfig {
            target: MaintenanceTarget::Local,
        }),
        "factory pose" => Ok(MaintenanceCommand::RestoreFactoryConfig {
            target: MaintenanceTarget::PoseBoard,
        }),
        "factory controller" => Ok(MaintenanceCommand::RestoreFactoryConfig {
            target: MaintenanceTarget::ControllerBoard,
        }),
        "factory both" => Ok(MaintenanceCommand::RestoreFactoryConfig {
            target: MaintenanceTarget::Both,
        }),
        "pairing clear" | "pairing clear local" => Ok(MaintenanceCommand::ClearPairing {
            target: MaintenanceTarget::Local,
        }),
        "pairing clear pose" => Ok(MaintenanceCommand::ClearPairing {
            target: MaintenanceTarget::PoseBoard,
        }),
        "pairing clear controller" => Ok(MaintenanceCommand::ClearPairing {
            target: MaintenanceTarget::ControllerBoard,
        }),
        "pairing clear both" => Ok(MaintenanceCommand::ClearPairing {
            target: MaintenanceTarget::Both,
        }),
        "phone stream start" | "stream start" => Ok(MaintenanceCommand::PhoneStartPoseStream),
        "phone stream stop" | "stream stop" => Ok(MaintenanceCommand::PhoneStopPoseStream),
        "phone pose snapshot" | "pose snapshot" => Ok(MaintenanceCommand::PhoneReadPoseSnapshot),
        "bootloader" | "dfu" => Ok(MaintenanceCommand::EnterBootloader),
        "reboot" => Ok(MaintenanceCommand::Reboot),
        _ => Err(ParseError::UnknownCommand),
    }
}

pub fn format_reply(reply: MaintenanceReply) -> TextReply {
    use core::fmt::Write;

    let mut output = TextReply::new();
    match reply {
        MaintenanceReply::Help => {
            let _ = write!(
                output,
                "help|version|status|config read|factory <local|pose|controller|both>|pairing clear <local|pose|controller|both>|stream <start|stop>|pose snapshot|bootloader|reboot"
            );
        }
        MaintenanceReply::Version(version) => {
            let _ = write!(
                output,
                "version protocol={} firmware={}.{}.{}",
                version.protocol_version,
                version.firmware_major,
                version.firmware_minor,
                version.firmware_patch
            );
        }
        MaintenanceReply::Status(status) => {
            let _ = write!(
                output,
                "status role={:?} device_id={} lifecycle={:?} error={:?}",
                status.role, status.device_id.0, status.lifecycle, status.last_error
            );
        }
        MaintenanceReply::Config(snapshot) => {
            let _ = write!(
                output,
                "config schema={} profile={} rate_hz={} heartbeat_ms={}",
                snapshot.schema_version,
                snapshot.profile_version,
                snapshot.profile.imu_stream.default_rate_hz,
                snapshot.profile.link.heartbeat_interval_ms
            );
        }
        MaintenanceReply::Accepted => {
            let _ = write!(output, "ok");
        }
        MaintenanceReply::Rejected(error) => {
            let _ = write!(output, "error {:?}", error);
        }
    }
    output
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    UnknownCommand,
}

fn reply(outputs: &mut MaintenanceOutputs, value: MaintenanceReply) {
    let _ = outputs.push(MaintenanceOutput::Reply(value));
}

fn action(outputs: &mut MaintenanceOutputs, value: MaintenanceAction) {
    let _ = outputs.push(MaintenanceOutput::Action(value));
}
