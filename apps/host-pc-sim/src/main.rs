use smartimu_controller_board::{
    GatewayOutput, MaintenanceAction, MaintenanceCommand, MaintenanceConsole, MaintenanceContext,
    MaintenanceOutput, MaintenanceVersion, PhoneCommand, PhoneGateway, PhoneGatewayContext,
    default_controller_snapshot, format_reply,
};
use smartimu_core::{
    BoardLifecycle, BoardRole, DeviceId, DeviceProfile, HeartbeatStatus, LinkState, PoseTelemetry,
    PowerState, Sequence, SessionId, StreamState, TimestampMs,
};
use smartimu_link::{DatagramLink, PeerInfo, SimDatagramLink};
use smartimu_protocol::{Envelope, Heartbeat, Payload};
use smartimu_state::{
    BoardAction, BoardEvent, BoardRuntime, ControllerBoardActor, PoseBoardActor, heartbeat_for,
};

fn main() {
    let mut sim = DualBoardSim::new();
    sim.boot_and_connect();
    sim.controller_request_stream();
    sim.pose_send_telemetry(Sequence(2), TimestampMs(150));
    sim.handle_usb_command(MaintenanceCommand::ReadStatus);
    sim.controller_shutdown();

    println!("SmartIMU ESP-NOW dual-board simulation");
    println!("controller_state={:?}", sim.controller.state());
    println!("pose_state={:?}", sim.pose.state());
    println!("remote_pose={:?}", sim.controller.remote());
}

struct DualBoardSim {
    pose: PoseBoardActor,
    controller: ControllerBoardActor,
    pose_link: SimDatagramLink,
    controller_link: SimDatagramLink,
    phone_gateway: PhoneGateway,
    maintenance: MaintenanceConsole,
    session_id: SessionId,
}

impl DualBoardSim {
    fn new() -> Self {
        let pose_profile = DeviceProfile::default_pose_board();
        let controller_profile = DeviceProfile::default_controller_board();
        let mut pose_link = SimDatagramLink::new(PeerInfo {
            role: BoardRole::PoseBoard,
            device_id: DeviceId(0x1001),
            mac: [0x02, 0, 0, 0, 0, 1],
        });
        let mut controller_link = SimDatagramLink::new(PeerInfo {
            role: BoardRole::ControllerBoard,
            device_id: DeviceId(0x2001),
            mac: [0x02, 0, 0, 0, 0, 2],
        });
        pose_link.bind_peer(controller_link.local()).unwrap();
        controller_link.bind_peer(pose_link.local()).unwrap();

        Self {
            pose: PoseBoardActor::new(pose_profile),
            controller: ControllerBoardActor::new(controller_profile),
            pose_link,
            controller_link,
            phone_gateway: PhoneGateway::new(SessionId(1)),
            maintenance: MaintenanceConsole::new(),
            session_id: SessionId(1),
        }
    }

    fn boot_and_connect(&mut self) {
        self.dispatch_pose(BoardEvent::BootReady);
        self.dispatch_controller(BoardEvent::BootReady);
        self.dispatch_pose(BoardEvent::LinkStable);
        self.dispatch_controller(BoardEvent::LinkStable);

        let status = heartbeat_for(
            BoardLifecycle::ConnectedIdle,
            LinkState::Stable,
            PowerState::On,
            StreamState::Stopped,
            3900,
        );
        self.send_heartbeat(BoardRole::PoseBoard, status);
        self.pump_frames();
        assert_eq!(self.pose.state(), BoardLifecycle::ConnectedIdle);
        assert_eq!(self.controller.state(), BoardLifecycle::ConnectedIdle);
    }

    fn controller_request_stream(&mut self) {
        self.handle_phone_command(PhoneCommand::StartPoseStream {
            now: TimestampMs(100),
        });
        self.pump_frames();
        assert_eq!(self.pose.state(), BoardLifecycle::Streaming);
        assert_eq!(self.controller.state(), BoardLifecycle::ReceivingStream);
    }

    #[cfg(test)]
    fn controller_request_stream_without_pumping(&mut self) {
        self.handle_phone_command(PhoneCommand::StartPoseStream {
            now: TimestampMs(100),
        });
        assert_eq!(self.controller.state(), BoardLifecycle::RequestingStream);
    }

    #[cfg(test)]
    fn controller_request_stop_stream(&mut self) {
        self.handle_phone_command(PhoneCommand::StopPoseStream);
        self.pump_frames();
        assert_eq!(self.pose.state(), BoardLifecycle::ConnectedIdle);
    }

    fn pose_send_telemetry(&mut self, sequence: Sequence, at: TimestampMs) {
        let telemetry = PoseTelemetry {
            sequence,
            timestamp_ms: at,
            quaternion: Some([0, 0, 0, 32767]),
            raw_accel: None,
            raw_gyro: None,
            battery_mv: 3900,
        };
        let envelope = Envelope::new(
            sequence,
            self.session_id,
            BoardRole::PoseBoard,
            BoardRole::ControllerBoard,
            Payload::ImuTelemetry(telemetry),
        );
        self.pose_link.send_frame(&envelope).unwrap();
        self.pump_frames();
        assert_eq!(self.controller.remote().last_sequence, sequence);
    }

    fn controller_shutdown(&mut self) {
        self.dispatch_controller(BoardEvent::ShutdownHoldSatisfied);
        self.pump_frames();
        assert_eq!(self.controller.state(), BoardLifecycle::ShuttingDown);
        assert_eq!(self.pose.state(), BoardLifecycle::ConnectedIdle);
    }

    fn dispatch_pose(&mut self, event: BoardEvent) {
        let mut runtime = PoseSimRuntime {
            link: &mut self.pose_link,
            session_id: self.session_id,
        };
        self.pose.dispatch(event, &mut runtime).unwrap();
    }

    fn dispatch_controller(&mut self, event: BoardEvent) {
        let mut runtime = ControllerSimRuntime {
            link: &mut self.controller_link,
            session_id: self.session_id,
        };
        self.controller.dispatch(event, &mut runtime).unwrap();
    }

    fn handle_phone_command(&mut self, command: PhoneCommand) {
        let context = PhoneGatewayContext {
            controller_profile: default_controller_snapshot(1),
            remote_pose: self.controller.remote(),
            controller_state: self.controller.state(),
        };
        let outputs = self.phone_gateway.handle(command, context);

        for output in outputs {
            match output {
                GatewayOutput::ControllerEvent(event) => self.dispatch_controller(event),
                GatewayOutput::SendToPoseBoard(envelope) => {
                    self.controller_link.send_frame(&envelope).unwrap();
                }
                GatewayOutput::Reply(reply) => {
                    println!("phone_reply={reply:?}");
                }
                GatewayOutput::PersistControllerProfile(_) => {}
            }
        }
    }

    fn handle_usb_command(&mut self, command: MaintenanceCommand) {
        let context = MaintenanceContext {
            role: BoardRole::ControllerBoard,
            device_id: DeviceId(0x2001),
            lifecycle: self.controller.state(),
            version: MaintenanceVersion {
                protocol_version: smartimu_core::PROTOCOL_VERSION,
                firmware_major: 0,
                firmware_minor: 1,
                firmware_patch: 0,
            },
            profile: default_controller_snapshot(1),
            remote_pose: Some(self.controller.remote()),
            last_error: smartimu_core::ErrorCode::None,
        };
        let outputs = self.maintenance.handle(command, context);

        for output in outputs {
            match output {
                MaintenanceOutput::Reply(reply) => {
                    println!("usb_reply={}", format_reply(reply));
                }
                MaintenanceOutput::Action(MaintenanceAction::ClearPairing(target)) => {
                    println!("usb_action=clear_pairing target={target:?}");
                }
                MaintenanceOutput::Action(MaintenanceAction::RestoreFactoryConfig(target)) => {
                    println!("usb_action=restore_factory target={target:?}");
                }
                MaintenanceOutput::Action(MaintenanceAction::ForwardConfigToPose(dto)) => {
                    let envelope = Envelope::new(
                        Sequence(77),
                        self.session_id,
                        BoardRole::ControllerBoard,
                        BoardRole::PoseBoard,
                        Payload::ConfigUpdateRequest(smartimu_protocol::ConfigUpdateRequest {
                            dto,
                        }),
                    );
                    self.controller_link.send_frame(&envelope).unwrap();
                }
                MaintenanceOutput::Action(MaintenanceAction::PhoneStartPoseStream) => {
                    self.handle_phone_command(PhoneCommand::StartPoseStream {
                        now: TimestampMs(100),
                    });
                }
                MaintenanceOutput::Action(MaintenanceAction::PhoneStopPoseStream) => {
                    self.handle_phone_command(PhoneCommand::StopPoseStream);
                }
                MaintenanceOutput::Action(MaintenanceAction::PhoneReadPoseSnapshot) => {
                    self.handle_phone_command(PhoneCommand::ReadPoseBoardSnapshot);
                }
                MaintenanceOutput::Action(MaintenanceAction::PersistProfile(_)) => {
                    println!("usb_action=persist_profile");
                }
                MaintenanceOutput::Action(MaintenanceAction::EnterBootloader) => {
                    println!("usb_action=enter_bootloader");
                }
                MaintenanceOutput::Action(MaintenanceAction::Reboot) => {
                    println!("usb_action=reboot");
                }
            }
        }
    }

    fn send_heartbeat(&mut self, from: BoardRole, status: HeartbeatStatus) {
        let envelope = Envelope::new(
            Sequence(0),
            self.session_id,
            from,
            from.peer(),
            Payload::Heartbeat(Heartbeat {
                device_id: DeviceId(if from == BoardRole::PoseBoard {
                    0x1001
                } else {
                    0x2001
                }),
                status,
            }),
        );
        match from {
            BoardRole::PoseBoard => self.pose_link.send_frame(&envelope).unwrap(),
            BoardRole::ControllerBoard => self.controller_link.send_frame(&envelope).unwrap(),
        }
    }

    #[cfg(test)]
    fn send_power_off_notice(
        &mut self,
        from: BoardRole,
        reason: smartimu_protocol::PowerOffReason,
    ) {
        let envelope = Envelope::new(
            Sequence(99),
            self.session_id,
            from,
            from.peer(),
            Payload::PowerOffNotice(smartimu_protocol::PowerOffNotice { reason }),
        );
        match from {
            BoardRole::PoseBoard => self.pose_link.send_frame(&envelope).unwrap(),
            BoardRole::ControllerBoard => self.controller_link.send_frame(&envelope).unwrap(),
        }
    }

    fn pump_frames(&mut self) {
        self.pose_link.drain_outgoing_to(&mut self.controller_link);
        self.controller_link.drain_outgoing_to(&mut self.pose_link);

        while let Some(envelope) = self.pose_link.poll_frame().unwrap() {
            self.handle_pose_rx(envelope);
        }
        while let Some(envelope) = self.controller_link.poll_frame().unwrap() {
            self.handle_controller_rx(envelope);
        }

        self.pose_link.drain_outgoing_to(&mut self.controller_link);
        while let Some(envelope) = self.controller_link.poll_frame().unwrap() {
            self.handle_controller_rx(envelope);
        }
    }

    fn handle_pose_rx(&mut self, envelope: Envelope) {
        match envelope.payload {
            Payload::ImuStreamStartRequest(request) => {
                self.dispatch_pose(BoardEvent::ImuStreamStartRequest {
                    sequence: envelope.sequence,
                    request,
                    now: TimestampMs(100),
                });
            }
            Payload::ImuStreamStopRequest(_) => {
                self.dispatch_pose(BoardEvent::ImuStreamStopRequest {
                    sequence: envelope.sequence,
                });
            }
            Payload::PowerOffNotice(notice) => {
                self.dispatch_pose(BoardEvent::PeerPowerOffNoticeReceived {
                    reason: notice.reason,
                });
            }
            Payload::PowerOffRequest(request) => {
                self.dispatch_pose(BoardEvent::RemotePowerOffRequest(request));
            }
            Payload::Heartbeat(heartbeat) => {
                self.dispatch_pose(BoardEvent::HeartbeatReceived {
                    at: TimestampMs(100),
                    status: heartbeat.status,
                });
            }
            _ => {}
        }
    }

    fn handle_controller_rx(&mut self, envelope: Envelope) {
        match envelope.payload {
            Payload::Ack(ack) => {
                self.dispatch_controller(BoardEvent::StreamStartAck {
                    sequence: ack.acked_sequence,
                    accepted: ack.accepted,
                });
            }
            Payload::ImuTelemetry(telemetry) => {
                self.dispatch_controller(BoardEvent::PoseTelemetryReceived {
                    sequence: telemetry.sequence,
                    at: telemetry.timestamp_ms,
                });
            }
            Payload::Heartbeat(heartbeat) => {
                self.dispatch_controller(BoardEvent::HeartbeatReceived {
                    at: TimestampMs(100),
                    status: heartbeat.status,
                });
            }
            Payload::PowerOffNotice(notice) => {
                self.dispatch_controller(BoardEvent::PeerPowerOffNoticeReceived {
                    reason: notice.reason,
                });
            }
            _ => {}
        }
    }
}

struct PoseSimRuntime<'a> {
    link: &'a mut SimDatagramLink,
    session_id: SessionId,
}

impl BoardRuntime for PoseSimRuntime<'_> {
    fn execute(
        &mut self,
        action: BoardAction,
    ) -> Result<Option<BoardEvent>, smartimu_core::ErrorCode> {
        match action {
            BoardAction::StartImu => Ok(Some(BoardEvent::ImuReady)),
            BoardAction::SendAck(ack) => {
                let envelope = Envelope::new(
                    Sequence(ack.acked_sequence.0),
                    self.session_id,
                    BoardRole::PoseBoard,
                    BoardRole::ControllerBoard,
                    Payload::Ack(ack),
                );
                self.link
                    .send_frame(&envelope)
                    .map_err(|_| smartimu_core::ErrorCode::ActionFailed)?;
                Ok(None)
            }
            BoardAction::SendPowerOffNotice(reason) => {
                let envelope = Envelope::new(
                    Sequence(99),
                    self.session_id,
                    BoardRole::PoseBoard,
                    BoardRole::ControllerBoard,
                    Payload::PowerOffNotice(smartimu_protocol::PowerOffNotice { reason }),
                );
                self.link
                    .send_frame(&envelope)
                    .map_err(|_| smartimu_core::ErrorCode::ActionFailed)?;
                Ok(None)
            }
            BoardAction::StartTelemetry
            | BoardAction::StopTelemetry
            | BoardAction::StartHandshake
            | BoardAction::SendHello
            | BoardAction::ReleasePowerLatch => Ok(None),
            _ => Ok(None),
        }
    }
}

struct ControllerSimRuntime<'a> {
    link: &'a mut SimDatagramLink,
    session_id: SessionId,
}

impl BoardRuntime for ControllerSimRuntime<'_> {
    fn execute(
        &mut self,
        action: BoardAction,
    ) -> Result<Option<BoardEvent>, smartimu_core::ErrorCode> {
        match action {
            BoardAction::SendImuStreamStartRequest(request) => {
                let envelope = Envelope::new(
                    Sequence(1),
                    self.session_id,
                    BoardRole::ControllerBoard,
                    BoardRole::PoseBoard,
                    Payload::ImuStreamStartRequest(request),
                );
                self.link
                    .send_frame(&envelope)
                    .map_err(|_| smartimu_core::ErrorCode::ActionFailed)?;
                Ok(None)
            }
            BoardAction::SendPowerOffNotice(reason) => {
                let envelope = Envelope::new(
                    Sequence(99),
                    self.session_id,
                    BoardRole::ControllerBoard,
                    BoardRole::PoseBoard,
                    Payload::PowerOffNotice(smartimu_protocol::PowerOffNotice { reason }),
                );
                self.link
                    .send_frame(&envelope)
                    .map_err(|_| smartimu_core::ErrorCode::ActionFailed)?;
                Ok(None)
            }
            BoardAction::SendImuStreamStopRequest => {
                let envelope = Envelope::new(
                    Sequence(2),
                    self.session_id,
                    BoardRole::ControllerBoard,
                    BoardRole::PoseBoard,
                    Payload::ImuStreamStopRequest(smartimu_protocol::ImuStreamStopRequest {
                        reason: smartimu_protocol::StopReason::Operator,
                    }),
                );
                self.link
                    .send_frame(&envelope)
                    .map_err(|_| smartimu_core::ErrorCode::ActionFailed)?;
                Ok(None)
            }
            BoardAction::ReleasePowerLatch
            | BoardAction::EnterSafeControl
            | BoardAction::StartHandshake
            | BoardAction::SendHello => Ok(None),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smartimu_controller_board::{ControllerBoardApp, ControllerBoardPorts, MaintenanceTarget};
    use smartimu_pose_board::{PoseBoardApp, PoseBoardPorts};
    use smartimu_protocol::PowerOffReason;

    #[test]
    fn dual_board_stream_lifecycle() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();
        sim.controller_request_stream();
        sim.pose_send_telemetry(Sequence(7), TimestampMs(220));
        assert_eq!(sim.controller.remote().stream_state, StreamState::Active);
        assert_eq!(sim.controller.remote().last_sequence, Sequence(7));
    }

    #[test]
    fn remote_poweroff_notice_stops_controller_using_pose() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();
        sim.controller_request_stream();
        sim.send_power_off_notice(BoardRole::PoseBoard, PowerOffReason::BatteryCritical);
        sim.pump_frames();
        assert_eq!(sim.controller.state(), BoardLifecycle::ConnectedIdle);
        assert_eq!(sim.controller.remote().power_state, PowerState::PoweringOff);
        assert_eq!(sim.controller.remote().stream_state, StreamState::Stopped);
    }

    #[test]
    fn controller_timeout_leaves_receiving_stream() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();
        sim.controller_request_stream();
        let mut runtime = ControllerSimRuntime {
            link: &mut sim.controller_link,
            session_id: sim.session_id,
        };
        sim.controller
            .dispatch(BoardEvent::TelemetryStale, &mut runtime)
            .unwrap();
        assert_eq!(sim.controller.state(), BoardLifecycle::ConnectedIdle);
        assert!(sim.controller.stats().executed_actions > 0);
    }

    #[test]
    fn espnow_packet_loss_keeps_stream_request_pending_until_timeout() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();

        sim.controller_request_stream_without_pumping();
        sim.controller_link.drop_outgoing();
        assert_eq!(sim.pose.state(), BoardLifecycle::ConnectedIdle);
        assert_eq!(sim.controller.state(), BoardLifecycle::RequestingStream);

        sim.dispatch_controller(BoardEvent::ControlAckTimeout);

        assert_eq!(sim.controller.state(), BoardLifecycle::ConnectedIdle);
        assert_eq!(sim.controller.remote().stream_state, StreamState::Stopped);
    }

    #[test]
    fn ack_loss_returns_controller_to_idle_after_timeout() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();

        sim.controller_request_stream_without_pumping();
        sim.controller_link.drain_outgoing_to(&mut sim.pose_link);
        while let Some(envelope) = sim.pose_link.poll_frame().unwrap() {
            sim.handle_pose_rx(envelope);
        }
        assert_eq!(sim.pose.state(), BoardLifecycle::Streaming);

        sim.pose_link.drop_outgoing();
        assert_eq!(sim.controller.state(), BoardLifecycle::RequestingStream);
        sim.dispatch_controller(BoardEvent::ControlAckTimeout);

        assert_eq!(sim.controller.state(), BoardLifecycle::ConnectedIdle);
        assert_eq!(sim.controller.remote().stream_state, StreamState::Stopped);
    }

    #[test]
    fn heartbeat_timeout_stops_both_sides_using_stream() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();
        sim.controller_request_stream();

        sim.dispatch_pose(BoardEvent::HeartbeatTimeout);
        sim.dispatch_controller(BoardEvent::HeartbeatTimeout);

        assert_eq!(sim.pose.state(), BoardLifecycle::ConnectedIdle);
        assert_eq!(sim.controller.state(), BoardLifecycle::ConnectedIdle);
        assert_eq!(sim.controller.remote().link_state, LinkState::Timeout);
    }

    #[test]
    fn pose_low_battery_auto_shutdown_notifies_controller() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();
        sim.controller_request_stream();

        sim.dispatch_pose(BoardEvent::BatteryCritical);
        sim.pump_frames();

        assert_eq!(sim.pose.state(), BoardLifecycle::ShuttingDown);
        assert_eq!(sim.controller.remote().power_state, PowerState::PoweringOff);
        assert_eq!(sim.controller.state(), BoardLifecycle::ConnectedIdle);
    }

    #[test]
    fn phone_can_update_controller_config() {
        let mut sim = DualBoardSim::new();
        let dto = smartimu_core::BoardConfigDto {
            schema_version: 1,
            profile_version: 22,
            target_role: BoardRole::ControllerBoard,
            profile: DeviceProfile::default_controller_board(),
        };

        sim.handle_phone_command(PhoneCommand::WriteControllerConfig(dto));

        assert_eq!(sim.controller.state(), BoardLifecycle::Booting);
    }

    #[test]
    fn phone_can_request_pose_board_poweroff_through_controller() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();

        sim.handle_phone_command(PhoneCommand::RequestPoseBoardPowerOff {
            reason: PowerOffReason::RemoteRequest,
        });
        sim.pump_frames();

        assert_eq!(sim.pose.state(), BoardLifecycle::ShuttingDown);
    }

    #[test]
    fn usb_maintenance_clear_pairing_is_accepted() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();

        sim.handle_usb_command(MaintenanceCommand::ClearPairing {
            target: MaintenanceTarget::Both,
        });

        assert_eq!(sim.controller.state(), BoardLifecycle::ConnectedIdle);
    }

    #[test]
    fn usb_maintenance_can_forward_pose_config() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();
        let dto = smartimu_core::BoardConfigDto {
            schema_version: 1,
            profile_version: 10,
            target_role: BoardRole::PoseBoard,
            profile: DeviceProfile::default_pose_board(),
        };

        sim.handle_usb_command(MaintenanceCommand::ApplyConfig(dto));
        sim.pump_frames();

        assert_eq!(sim.pose.state(), BoardLifecycle::ConnectedIdle);
    }

    #[test]
    fn phone_can_forward_pose_config_through_controller() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();
        let dto = smartimu_core::BoardConfigDto {
            schema_version: 1,
            profile_version: 11,
            target_role: BoardRole::PoseBoard,
            profile: DeviceProfile::default_pose_board(),
        };

        sim.handle_phone_command(PhoneCommand::WritePoseBoardConfig(dto));
        sim.pump_frames();

        assert_eq!(sim.pose.state(), BoardLifecycle::ConnectedIdle);
    }

    #[test]
    fn controller_can_stop_pose_stream() {
        let mut sim = DualBoardSim::new();
        sim.boot_and_connect();
        sim.controller_request_stream();

        sim.controller_request_stop_stream();

        assert_eq!(sim.pose.state(), BoardLifecycle::ConnectedIdle);
    }

    #[derive(Default)]
    struct MockPosePorts {
        telemetry_started: bool,
    }

    impl PoseBoardPorts for MockPosePorts {
        fn start_imu(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn stop_imu(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn read_telemetry(
            &mut self,
            sequence: Sequence,
            timestamp_ms: TimestampMs,
        ) -> Result<PoseTelemetry, smartimu_core::ErrorCode> {
            Ok(PoseTelemetry {
                sequence,
                timestamp_ms,
                quaternion: None,
                raw_accel: Some([0, 0, 0]),
                raw_gyro: Some([0, 0, 0]),
                battery_mv: 3900,
            })
        }

        fn start_telemetry(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            self.telemetry_started = true;
            Ok(())
        }

        fn stop_telemetry(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            self.telemetry_started = false;
            Ok(())
        }

        fn persist_profile(
            &mut self,
            _dto: smartimu_core::BoardConfigDto,
        ) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn persist_peer(&mut self, _peer: PeerInfo) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn release_power_latch(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn show_fault(&mut self, _error: smartimu_core::ErrorCode) {}
    }

    #[derive(Default)]
    struct MockControllerPorts {
        safe_control: bool,
    }

    impl ControllerBoardPorts for MockControllerPorts {
        fn persist_profile(
            &mut self,
            _snapshot: smartimu_core::ProfileSnapshot,
        ) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn persist_peer(&mut self, _peer: PeerInfo) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn clear_pairing(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn restore_factory_config(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn enter_safe_control(&mut self) {
            self.safe_control = true;
        }

        fn release_power_latch(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn enter_bootloader(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn reboot(&mut self) -> Result<(), smartimu_core::ErrorCode> {
            Ok(())
        }

        fn show_fault(&mut self, _error: smartimu_core::ErrorCode) {}
    }

    #[test]
    fn new_board_apps_exchange_stream_request_over_datagram_link() {
        let session_id = SessionId(11);
        let mut pose_link = SimDatagramLink::new(PeerInfo {
            role: BoardRole::PoseBoard,
            device_id: DeviceId(0x1001),
            mac: [1, 1, 1, 1, 1, 1],
        });
        let mut controller_link = SimDatagramLink::new(PeerInfo {
            role: BoardRole::ControllerBoard,
            device_id: DeviceId(0x2001),
            mac: [2, 2, 2, 2, 2, 2],
        });
        pose_link.bind_peer(controller_link.local()).unwrap();
        controller_link.bind_peer(pose_link.local()).unwrap();

        let mut pose = PoseBoardApp::new(
            DeviceProfile::default_pose_board(),
            pose_link,
            MockPosePorts::default(),
            session_id,
            DeviceId(0x1001),
        );
        let mut controller = ControllerBoardApp::new(
            default_controller_snapshot(1),
            controller_link,
            MockControllerPorts::default(),
            session_id,
            DeviceId(0x2001),
            MaintenanceVersion {
                protocol_version: smartimu_core::PROTOCOL_VERSION,
                firmware_major: 0,
                firmware_minor: 1,
                firmware_patch: 0,
            },
        );

        pose.handle_event(BoardEvent::BootReady).unwrap();
        controller.handle_event(BoardEvent::BootReady).unwrap();
        pose.handle_event(BoardEvent::LinkStable).unwrap();
        controller.handle_event(BoardEvent::LinkStable).unwrap();

        controller
            .handle_phone_command(PhoneCommand::StartPoseStream {
                now: TimestampMs(500),
            })
            .unwrap();
        controller.link_mut().drain_outgoing_to(pose.link_mut());
        pose.poll_link(TimestampMs(500)).unwrap();
        pose.link_mut().drain_outgoing_to(controller.link_mut());
        controller.poll_link(TimestampMs(510)).unwrap();

        assert_eq!(pose.state(), BoardLifecycle::Streaming);
        assert_eq!(controller.state(), BoardLifecycle::ReceivingStream);
    }
}
