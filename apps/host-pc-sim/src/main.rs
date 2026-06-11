//! SmartIMU Host PC Simulator
//!
//! PC-based host simulator for development, debugging, and testing.
//! Reuses the same protocol and host control logic as the ESP32 host firmware.

use serde::Deserialize;
use smartimu_core::{Capabilities, DeviceError, DeviceErrorCode, NodeState, PROTOCOL_VERSION};
use smartimu_host::{HostActionExecutor, HostApp, NodeObservation};
use smartimu_link::{HostLink, SimHostLink};
use smartimu_pose::{OrientationEstimate, PoseRuntimeConfig, RelativePoseCalculator};
use smartimu_profile::HostProfileSnapshot;
use smartimu_protocol::{
    LinkError, LinkMessage, NodeBattery, NodeHello, NodeStatus, NodeTelemetry,
    decode_message_with_header, encode_message_with_header,
};
use smartimu_servo::{ServoController, ServoRuntimeConfig};
use std::time::Duration;

fn pose_runtime_config(profile: &HostProfileSnapshot) -> PoseRuntimeConfig {
    PoseRuntimeConfig::new(
        profile.pose.relative_pose_enabled,
        profile.pose.filter_alpha,
        profile.pose.install_offset_pitch,
        profile.pose.install_offset_roll,
        profile.pose.install_offset_yaw,
    )
}

fn servo_runtime_config(profile: &HostProfileSnapshot) -> ServoRuntimeConfig {
    ServoRuntimeConfig::new(
        profile.servo.min_angle,
        profile.servo.max_angle,
        profile.servo.center_angle,
        profile.servo.smooth_enabled,
        profile.servo.smooth_tau_ms,
        profile.servo.hold_on_loss,
        profile.servo.hold_timeout_ms,
    )
}

#[derive(Debug, Clone)]
struct LoadedScenario {
    name: String,
    steps: Vec<TimelineStep>,
}

#[derive(Debug, Clone)]
struct TimelineStep {
    at_ms: Option<u64>,
    action: StepAction,
}

#[derive(Debug, Clone)]
enum StepAction {
    Hello,
    Status {
        state: NodeState,
        error: DeviceErrorCode,
    },
    Battery {
        percent: u8,
        voltage_mv: u16,
        critical: bool,
    },
    Telemetry {
        orientation: OrientationEstimate,
        accel_magnitude: u16,
    },
    FaultFrame {
        code: u8,
        message: String,
    },
    HostPose {
        orientation: OrientationEstimate,
    },
    Wait {
        ms: u64,
    },
    Stale,
    Disconnect,
}

#[derive(Debug, Deserialize)]
struct ScenarioFile {
    name: Option<String>,
    node: Option<ScenarioNode>,
    battery: Option<ScenarioBattery>,
    telemetry: Option<ScenarioTelemetry>,
    actions: Option<ScenarioActions>,
    steps: Option<Vec<ScenarioStepFile>>,
}

#[derive(Debug, Deserialize)]
struct ScenarioNode {
    state: String,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ScenarioBattery {
    percent: u8,
    voltage_mv: u16,
    critical: bool,
}

#[derive(Debug, Deserialize)]
struct ScenarioTelemetry {
    roll: f32,
    pitch: f32,
    yaw: f32,
    accel_magnitude: u16,
}

#[derive(Debug, Deserialize, Default)]
struct ScenarioActions {
    fault_frame: Option<ScenarioFaultFrame>,
    stale_after_telemetry: Option<bool>,
    disconnect_after_telemetry: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct ScenarioFaultFrame {
    code: u8,
    message: String,
}

#[derive(Debug, Deserialize)]
struct ScenarioStepFile {
    kind: String,
    at_ms: Option<u64>,
    state: Option<String>,
    error: Option<String>,
    ms: Option<u64>,
    percent: Option<u8>,
    voltage_mv: Option<u16>,
    critical: Option<bool>,
    roll: Option<f32>,
    pitch: Option<f32>,
    yaw: Option<f32>,
    accel_magnitude: Option<u16>,
    code: Option<u8>,
    message: Option<String>,
}

impl LoadedScenario {
    fn from_args() -> Self {
        match std::env::args().nth(1) {
            Some(arg) if arg.ends_with(".toml") => Self::from_file(&arg),
            Some(arg) => Self::built_in(&arg),
            None => Self::built_in("healthy"),
        }
    }

    fn built_in(name: &str) -> Self {
        match name {
            "stale" => Self {
                name: "stale".into(),
                steps: vec![
                    step(
                        None,
                        StepAction::HostPose {
                            orientation: OrientationEstimate::new(0.0, 0.0, 0.0),
                        },
                    ),
                    step(Some(0), StepAction::Hello),
                    step(
                        Some(20),
                        StepAction::Status {
                            state: NodeState::Reporting,
                            error: DeviceErrorCode::NoError,
                        },
                    ),
                    step(
                        Some(40),
                        StepAction::Battery {
                            percent: 84,
                            voltage_mv: 3920,
                            critical: false,
                        },
                    ),
                    step(
                        Some(60),
                        StepAction::Telemetry {
                            orientation: OrientationEstimate::new(0.0, 8.0, 0.0),
                            accel_magnitude: 100,
                        },
                    ),
                    step(Some(3100), StepAction::Wait { ms: 0 }),
                ],
            },
            "fault" => Self {
                name: "fault".into(),
                steps: vec![
                    step(
                        None,
                        StepAction::HostPose {
                            orientation: OrientationEstimate::new(0.0, 0.0, 0.0),
                        },
                    ),
                    step(Some(0), StepAction::Hello),
                    step(
                        Some(20),
                        StepAction::Status {
                            state: NodeState::Fault,
                            error: DeviceErrorCode::IllegalState,
                        },
                    ),
                    step(
                        Some(40),
                        StepAction::Battery {
                            percent: 84,
                            voltage_mv: 3920,
                            critical: false,
                        },
                    ),
                    step(
                        Some(60),
                        StepAction::Telemetry {
                            orientation: OrientationEstimate::new(0.0, 8.0, 0.0),
                            accel_magnitude: 100,
                        },
                    ),
                    step(
                        Some(80),
                        StepAction::FaultFrame {
                            code: 0x11,
                            message: "simulated node fault".into(),
                        },
                    ),
                ],
            },
            "critical-battery" => Self {
                name: "critical-battery".into(),
                steps: vec![
                    step(
                        None,
                        StepAction::HostPose {
                            orientation: OrientationEstimate::new(0.0, 0.0, 0.0),
                        },
                    ),
                    step(Some(0), StepAction::Hello),
                    step(
                        Some(20),
                        StepAction::Status {
                            state: NodeState::Reporting,
                            error: DeviceErrorCode::NoError,
                        },
                    ),
                    step(
                        Some(40),
                        StepAction::Battery {
                            percent: 4,
                            voltage_mv: 2950,
                            critical: true,
                        },
                    ),
                    step(
                        Some(60),
                        StepAction::Telemetry {
                            orientation: OrientationEstimate::new(0.0, 8.0, 0.0),
                            accel_magnitude: 100,
                        },
                    ),
                ],
            },
            "disconnect" => Self {
                name: "disconnect".into(),
                steps: vec![
                    step(
                        None,
                        StepAction::HostPose {
                            orientation: OrientationEstimate::new(0.0, 0.0, 0.0),
                        },
                    ),
                    step(Some(0), StepAction::Hello),
                    step(
                        Some(20),
                        StepAction::Status {
                            state: NodeState::Reporting,
                            error: DeviceErrorCode::NoError,
                        },
                    ),
                    step(
                        Some(40),
                        StepAction::Battery {
                            percent: 84,
                            voltage_mv: 3920,
                            critical: false,
                        },
                    ),
                    step(
                        Some(60),
                        StepAction::Telemetry {
                            orientation: OrientationEstimate::new(0.0, 8.0, 0.0),
                            accel_magnitude: 100,
                        },
                    ),
                    step(Some(120), StepAction::Disconnect),
                ],
            },
            _ => Self {
                name: "healthy".into(),
                steps: vec![
                    step(
                        None,
                        StepAction::HostPose {
                            orientation: OrientationEstimate::new(0.0, 0.0, 0.0),
                        },
                    ),
                    step(Some(0), StepAction::Hello),
                    step(
                        Some(20),
                        StepAction::Status {
                            state: NodeState::Reporting,
                            error: DeviceErrorCode::NoError,
                        },
                    ),
                    step(
                        Some(40),
                        StepAction::Battery {
                            percent: 84,
                            voltage_mv: 3920,
                            critical: false,
                        },
                    ),
                    step(
                        Some(60),
                        StepAction::Telemetry {
                            orientation: OrientationEstimate::new(0.0, 8.0, 0.0),
                            accel_magnitude: 100,
                        },
                    ),
                ],
            },
        }
    }

    fn from_file(path: &str) -> Self {
        let content = std::fs::read_to_string(path)
            .unwrap_or_else(|err| panic!("failed to read scenario file {}: {}", path, err));
        let parsed: ScenarioFile = toml::from_str(&content)
            .unwrap_or_else(|err| panic!("failed to parse scenario file {}: {}", path, err));
        let actions = parsed.actions.unwrap_or_default();

        let steps = if let Some(step_files) = parsed.steps {
            step_files.into_iter().map(parse_timeline_step).collect()
        } else {
            let node = parsed
                .node
                .unwrap_or_else(|| panic!("scenario file {} missing [node] section", path));
            let battery = parsed
                .battery
                .unwrap_or_else(|| panic!("scenario file {} missing [battery] section", path));
            let telemetry = parsed
                .telemetry
                .unwrap_or_else(|| panic!("scenario file {} missing [telemetry] section", path));

            let mut steps = vec![
                step(
                    None,
                    StepAction::HostPose {
                        orientation: OrientationEstimate::new(0.0, 0.0, 0.0),
                    },
                ),
                step(Some(0), StepAction::Hello),
                step(
                    Some(20),
                    StepAction::Status {
                        state: parse_node_state(&node.state),
                        error: node
                            .error
                            .as_deref()
                            .map(parse_error_code)
                            .unwrap_or(DeviceErrorCode::NoError),
                    },
                ),
                step(
                    Some(40),
                    StepAction::Battery {
                        percent: battery.percent,
                        voltage_mv: battery.voltage_mv,
                        critical: battery.critical,
                    },
                ),
                step(
                    Some(60),
                    StepAction::Telemetry {
                        orientation: OrientationEstimate::new(
                            telemetry.roll,
                            telemetry.pitch,
                            telemetry.yaw,
                        ),
                        accel_magnitude: telemetry.accel_magnitude,
                    },
                ),
            ];

            if let Some(fault) = actions.fault_frame {
                steps.push(step(
                    Some(80),
                    StepAction::FaultFrame {
                        code: fault.code,
                        message: fault.message,
                    },
                ));
            }
            if actions.stale_after_telemetry.unwrap_or(false) {
                steps.push(step(Some(3100), StepAction::Wait { ms: 0 }));
            }
            if actions.disconnect_after_telemetry.unwrap_or(false) {
                steps.push(step(Some(120), StepAction::Disconnect));
            }

            steps
        };

        Self {
            name: parsed.name.unwrap_or_else(|| path.to_string()),
            steps,
        }
    }

    fn name(&self) -> &str {
        &self.name
    }
}

fn step(at_ms: Option<u64>, action: StepAction) -> TimelineStep {
    TimelineStep { at_ms, action }
}

fn parse_timeline_step(step_file: ScenarioStepFile) -> TimelineStep {
    let action = match step_file.kind.as_str() {
        "hello" => StepAction::Hello,
        "status" => StepAction::Status {
            state: parse_node_state(step_file.state.as_deref().unwrap_or("Reporting")),
            error: step_file
                .error
                .as_deref()
                .map(parse_error_code)
                .unwrap_or(DeviceErrorCode::NoError),
        },
        "battery" => StepAction::Battery {
            percent: step_file.percent.unwrap_or(100),
            voltage_mv: step_file.voltage_mv.unwrap_or(4200),
            critical: step_file.critical.unwrap_or(false),
        },
        "telemetry" => StepAction::Telemetry {
            orientation: OrientationEstimate::new(
                step_file.roll.unwrap_or(0.0),
                step_file.pitch.unwrap_or(0.0),
                step_file.yaw.unwrap_or(0.0),
            ),
            accel_magnitude: step_file.accel_magnitude.unwrap_or(100),
        },
        "fault" => StepAction::FaultFrame {
            code: step_file.code.unwrap_or(0x11),
            message: step_file
                .message
                .unwrap_or_else(|| "fault from step".into()),
        },
        "host-pose" => StepAction::HostPose {
            orientation: OrientationEstimate::new(
                step_file.roll.unwrap_or(0.0),
                step_file.pitch.unwrap_or(0.0),
                step_file.yaw.unwrap_or(0.0),
            ),
        },
        "wait" => StepAction::Wait {
            ms: step_file.ms.unwrap_or(0),
        },
        "stale" => StepAction::Stale,
        "disconnect" => StepAction::Disconnect,
        other => panic!("unsupported scenario step kind {}", other),
    };

    TimelineStep {
        at_ms: step_file.at_ms,
        action,
    }
}

fn parse_node_state(value: &str) -> NodeState {
    match value {
        "DeepSleep" => NodeState::DeepSleep,
        "Waking" => NodeState::Waking,
        "LinkStandby" => NodeState::LinkStandby,
        "Reporting" => NodeState::Reporting,
        "ApplyingConfig" => NodeState::ApplyingConfig,
        "Fault" => NodeState::Fault,
        other => panic!("unsupported node state {}", other),
    }
}

fn parse_error_code(value: &str) -> DeviceErrorCode {
    match value {
        "NoError" => DeviceErrorCode::NoError,
        "I2cInitFailed" => DeviceErrorCode::I2cInitFailed,
        "I2cTimeout" => DeviceErrorCode::I2cTimeout,
        "I2cCommunicationFailed" => DeviceErrorCode::I2cCommunicationFailed,
        "ImuNotFound" => DeviceErrorCode::ImuNotFound,
        "BleInitFailed" => DeviceErrorCode::BleInitFailed,
        "StorageInitFailed" => DeviceErrorCode::StorageInitFailed,
        "ConfigInvalid" => DeviceErrorCode::ConfigInvalid,
        "OutOfMemory" => DeviceErrorCode::OutOfMemory,
        "InterruptConfigFailed" => DeviceErrorCode::InterruptConfigFailed,
        "PowerManagementFailed" => DeviceErrorCode::PowerManagementFailed,
        "LinkFailed" => DeviceErrorCode::LinkFailed,
        "LinkDisconnected" => DeviceErrorCode::LinkDisconnected,
        "ProtocolMismatch" => DeviceErrorCode::ProtocolMismatch,
        "ValidationFailed" => DeviceErrorCode::ValidationFailed,
        "Timeout" => DeviceErrorCode::Timeout,
        "NotSupported" => DeviceErrorCode::NotSupported,
        "IllegalState" => DeviceErrorCode::IllegalState,
        other => panic!("unsupported device error code {}", other),
    }
}

struct SimRuntime {
    pose: RelativePoseCalculator,
    servo: ServoController,
    persisted_profile: Option<HostProfileSnapshot>,
    host_orientation: [f32; 3],
    node_orientation: [f32; 3],
    pending_servo_target: Option<i16>,
    node_observation: NodeObservation,
    node_stale_timeout_ms: u32,
    sim_time_ms: u64,
    last_node_frame_ms: Option<u64>,
    stale_reported: bool,
}

impl SimRuntime {
    fn new(profile: &HostProfileSnapshot) -> Self {
        let mut servo = ServoController::new();
        servo.apply_config(servo_runtime_config(profile));

        Self {
            pose: RelativePoseCalculator::new(pose_runtime_config(profile)),
            servo,
            persisted_profile: Some(profile.clone()),
            host_orientation: [0.0, 0.0, 0.0],
            node_orientation: [0.0, 0.0, 0.0],
            pending_servo_target: None,
            node_observation: NodeObservation::new(),
            node_stale_timeout_ms: profile.link.node_stale_timeout_ms,
            sim_time_ms: 0,
            last_node_frame_ms: None,
            stale_reported: false,
        }
    }

    fn apply_profile_to_runtime(&mut self, profile: &HostProfileSnapshot) {
        self.pose = RelativePoseCalculator::new(pose_runtime_config(profile));
        self.servo.apply_config(servo_runtime_config(profile));
        self.pending_servo_target = None;
        self.node_stale_timeout_ms = profile.link.node_stale_timeout_ms;
    }

    fn set_host_orientation(&mut self, orientation: OrientationEstimate) {
        self.host_orientation = [orientation.roll, orientation.pitch, orientation.yaw];
    }

    fn replay_log(&self, kind: &str, details: &str) {
        println!("[{:06} ms] {:<10} {}", self.sim_time_ms, kind, details);
    }

    fn mark_node_frame(&mut self) {
        self.last_node_frame_ms = Some(self.sim_time_ms);
        self.stale_reported = false;
    }

    fn advance_time(&mut self, ms: u64) {
        if ms == 0 {
            return;
        }
        self.replay_log("wait", &format!("{} ms", ms));
        std::thread::sleep(Duration::from_millis(ms));
        self.sim_time_ms = self.sim_time_ms.saturating_add(ms);
    }

    fn advance_to(&mut self, at_ms: u64) {
        if at_ms > self.sim_time_ms {
            self.advance_time(at_ms - self.sim_time_ms);
        }
    }

    fn maybe_trigger_stale(&mut self, app: &mut HostApp) -> Result<(), DeviceError> {
        if self.stale_reported {
            return Ok(());
        }

        if let Some(last_node_frame_ms) = self.last_node_frame_ms {
            if self.sim_time_ms.saturating_sub(last_node_frame_ms)
                >= self.node_stale_timeout_ms as u64
            {
                self.replay_log("event", "node_timeout");
                let stale_actions = app.on_node_timeout();
                app.execute_actions(&stale_actions, self)?;
                self.stale_reported = true;
            }
        }

        Ok(())
    }

    fn print_summary(&self, app: &HostApp) {
        let snapshot = app.status_snapshot(&self.node_observation);
        println!("summary: {}", snapshot);

        if let Some(status) = self.node_observation.status() {
            println!(
                "summary: status state={} uptime={}s deep_sleep={} motion={} revision={} error={}",
                status.state,
                status.uptime_seconds,
                status.deep_sleep_count,
                status.motion_detect_count,
                status.profile_revision,
                status.error_code
            );
        }

        if let Some(battery) = self.node_observation.battery() {
            println!(
                "summary: battery {}% {}mV critical={}",
                battery.level_percent, battery.voltage_mv, battery.is_critical
            );
        }
    }
}

impl HostActionExecutor for SimRuntime {
    fn start_local_pose(&mut self) -> Result<(), DeviceError> {
        self.replay_log("action", "start_local_pose");
        Ok(())
    }

    fn start_node_discovery(&mut self) -> Result<(), DeviceError> {
        self.replay_log("action", "start_node_discovery");
        Ok(())
    }

    fn mark_node_online(&mut self) -> Result<(), DeviceError> {
        self.replay_log("action", "mark_node_online");
        Ok(())
    }

    fn mark_node_stale(&mut self) -> Result<(), DeviceError> {
        self.replay_log("action", "mark_node_stale");
        Ok(())
    }

    fn compute_relative_pose(&mut self) -> Result<(), DeviceError> {
        let relative = self
            .pose
            .calculate(self.host_orientation, self.node_orientation);
        let target = self.pose.to_servo_targets(&relative);
        self.pending_servo_target = Some(target.pitch);
        self.replay_log(
            "action",
            &format!("compute_relative_pose pitch={}", target.pitch),
        );
        Ok(())
    }

    fn publish_servo_target(&mut self) -> Result<(), DeviceError> {
        if let Some(target) = self.pending_servo_target.take() {
            let cmd = self.servo.set_target(target).map_err(DeviceError::from)?;
            self.replay_log(
                "action",
                &format!("publish_servo_target angle={}", cmd.target_angle),
            );
        }
        Ok(())
    }

    fn hold_servo_target(&mut self) -> Result<(), DeviceError> {
        self.replay_log("action", "hold_servo_target");
        Ok(())
    }

    fn center_servo(&mut self) -> Result<(), DeviceError> {
        let cmd = self.servo.center().map_err(DeviceError::from)?;
        self.replay_log(
            "action",
            &format!("center_servo angle={}", cmd.target_angle),
        );
        Ok(())
    }

    fn disable_servo_output(&mut self) -> Result<(), DeviceError> {
        self.servo.disable();
        self.replay_log("action", "disable_servo_output");
        Ok(())
    }

    fn persist_host_profile(&mut self, profile: &HostProfileSnapshot) -> Result<(), DeviceError> {
        self.persisted_profile = Some(profile.clone());
        self.replay_log("action", "persist_host_profile");
        Ok(())
    }

    fn apply_host_profile(&mut self, profile: &HostProfileSnapshot) -> Result<(), DeviceError> {
        self.apply_profile_to_runtime(profile);
        self.replay_log("action", "apply_host_profile");
        Ok(())
    }

    fn raise_fault(&mut self) -> Result<(), DeviceError> {
        self.replay_log("action", "raise_fault");
        Ok(())
    }
}

fn inject_message(link: &mut SimHostLink, msg: &LinkMessage) {
    let mut buf = [0u8; smartimu_protocol::MAX_PAYLOAD_SIZE];
    let len = encode_message_with_header(msg, &mut buf).expect("encode simulated frame");
    link.simulate_frame(&buf[..len]);
}

fn process_link_events(
    app: &mut HostApp,
    runtime: &mut SimRuntime,
    link: &mut SimHostLink,
) -> Result<(), DeviceError> {
    while let Some(event) = link.poll_event() {
        match event {
            smartimu_link::LinkEvent::SessionOpened => {
                runtime.replay_log("event", "session_opened");
            }
            smartimu_link::LinkEvent::SessionClosed => {
                runtime.replay_log("event", "session_closed");
                runtime.last_node_frame_ms = None;
                runtime.stale_reported = false;
                let actions = app.on_node_disconnected();
                app.execute_actions(&actions, runtime)?;
            }
            smartimu_link::LinkEvent::DataReceived => {
                if let Some(frame) = link.poll_frame() {
                    runtime.mark_node_frame();
                    match decode_message_with_header(frame.as_slice())
                        .expect("decode simulated frame")
                    {
                        LinkMessage::NodeHello(hello) => {
                            runtime
                                .replay_log("event", &format!("node_hello id={}", hello.node_id));
                            let actions = app.on_node_hello();
                            app.execute_actions(&actions, runtime)?;
                        }
                        LinkMessage::NodeTelemetry(telemetry) => {
                            if let Some(q) = telemetry.orientation {
                                let quat = [
                                    q[0] as f32 / 32767.0,
                                    q[1] as f32 / 32767.0,
                                    q[2] as f32 / 32767.0,
                                    q[3] as f32 / 32767.0,
                                ];
                                let estimate = OrientationEstimate::from_quaternion(quat);
                                runtime.node_orientation =
                                    [estimate.roll, estimate.pitch, estimate.yaw];
                            }
                            runtime.replay_log(
                                "event",
                                &format!("node_telemetry accel_mag={}", telemetry.accel_magnitude),
                            );
                            let actions = app.on_node_telemetry();
                            app.execute_actions(&actions, runtime)?;
                        }
                        LinkMessage::NodeStatus(status) => {
                            runtime.replay_log(
                                "event",
                                &format!(
                                    "node_status state={} error={}",
                                    status.state, status.error_code
                                ),
                            );
                            runtime.node_observation.update_status(status);
                        }
                        LinkMessage::NodeBattery(battery) => {
                            runtime.replay_log(
                                "event",
                                &format!(
                                    "node_battery percent={} voltage={} critical={}",
                                    battery.level_percent, battery.voltage_mv, battery.is_critical
                                ),
                            );
                            runtime.node_observation.update_battery(battery);
                        }
                        LinkMessage::Ack(ack) => {
                            runtime.replay_log(
                                "event",
                                &format!(
                                    "ack type=0x{:02X} result={}",
                                    ack.original_msg_type, ack.result
                                ),
                            );
                        }
                        LinkMessage::Error(err) => {
                            runtime.replay_log(
                                "event",
                                &format!("error code={} msg={}", err.error_code, err.as_str()),
                            );
                            let actions = app.on_pose_invalid();
                            app.execute_actions(&actions, runtime)?;
                        }
                        LinkMessage::HostRequest(_) | LinkMessage::SetNodeConfig(_) => {}
                    }
                }
            }
            smartimu_link::LinkEvent::StateChanged => {
                runtime.replay_log("event", "state_changed");
            }
            smartimu_link::LinkEvent::Error => {
                runtime.replay_log("event", "link_error");
            }
        }
    }

    Ok(())
}

fn run_scenario(
    scenario: &LoadedScenario,
    app: &mut HostApp,
    runtime: &mut SimRuntime,
    link: &mut SimHostLink,
) -> Result<(), DeviceError> {
    for timeline_step in &scenario.steps {
        if let Some(at_ms) = timeline_step.at_ms {
            runtime.advance_to(at_ms);
            runtime.maybe_trigger_stale(app)?;
        }

        match &timeline_step.action {
            StepAction::Hello => {
                inject_message(
                    link,
                    &LinkMessage::NodeHello(NodeHello::new(
                        0x1234_5678,
                        PROTOCOL_VERSION,
                        0,
                        1,
                        0,
                        Capabilities::MOTION_WAKE | Capabilities::BLE_PERIPHERAL,
                        NodeState::Reporting,
                    )),
                );
                process_link_events(app, runtime, link)?;
            }
            StepAction::Status { state, error } => {
                inject_message(
                    link,
                    &LinkMessage::NodeStatus(NodeStatus::new(*state, 12, 3, 7, 1, *error)),
                );
                process_link_events(app, runtime, link)?;
            }
            StepAction::Battery {
                percent,
                voltage_mv,
                critical,
            } => {
                inject_message(
                    link,
                    &LinkMessage::NodeBattery(NodeBattery {
                        level_percent: *percent,
                        voltage_mv: *voltage_mv,
                        is_charging: false,
                        is_critical: *critical,
                    }),
                );
                process_link_events(app, runtime, link)?;

                if *critical {
                    let actions = app.on_pose_invalid();
                    app.execute_actions(&actions, runtime)?;
                }
            }
            StepAction::Telemetry {
                orientation,
                accel_magnitude,
            } => {
                let q = orientation.to_quaternion();
                let orientation_q = q.map(|v| (v * 32767.0) as i16);
                inject_message(
                    link,
                    &LinkMessage::NodeTelemetry(
                        NodeTelemetry::new(runtime.sim_time_ms as u32)
                            .with_orientation(orientation_q)
                            .with_accel_magnitude(*accel_magnitude),
                    ),
                );
                process_link_events(app, runtime, link)?;
            }
            StepAction::FaultFrame { code, message } => {
                inject_message(link, &LinkMessage::Error(LinkError::new(*code, message)));
                process_link_events(app, runtime, link)?;
            }
            StepAction::HostPose { orientation } => {
                runtime.set_host_orientation(*orientation);
                runtime.replay_log(
                    "event",
                    &format!(
                        "host_pose roll={:.1} pitch={:.1} yaw={:.1}",
                        orientation.roll, orientation.pitch, orientation.yaw
                    ),
                );
                let actions = app.on_local_pose_ready();
                app.execute_actions(&actions, runtime)?;
            }
            StepAction::Wait { ms } => {
                runtime.advance_time(*ms);
                runtime.maybe_trigger_stale(app)?;
            }
            StepAction::Stale => {
                runtime.replay_log("event", "manual_stale");
                let stale_actions = app.on_node_timeout();
                app.execute_actions(&stale_actions, runtime)?;
                runtime.stale_reported = true;
            }
            StepAction::Disconnect => {
                link.simulate_session_closed();
                process_link_events(app, runtime, link)?;
            }
        }
    }

    Ok(())
}

fn main() {
    let scenario = LoadedScenario::from_args();
    let profile = HostProfileSnapshot::default();
    let mut app = HostApp::with_profile(profile.clone());
    let mut runtime = SimRuntime::new(&profile);
    let mut link = SimHostLink::new();

    let startup_actions = app.init();
    let _ = app.execute_actions(&startup_actions, &mut runtime);
    let enable_actions = app.enable_control();
    let _ = app.execute_actions(&enable_actions, &mut runtime);

    runtime.set_host_orientation(OrientationEstimate::new(0.0, 0.0, 0.0));
    let pose_actions = app.on_local_pose_ready();
    let _ = app.execute_actions(&pose_actions, &mut runtime);

    println!("SmartIMU Host PC Simulator");
    println!("scenario: {}", scenario.name());
    println!(
        "available scenarios: healthy | stale | fault | critical-battery | disconnect | <path>.toml"
    );

    let _ = link.start_discovery();
    link.simulate_session_opened();
    let _ = process_link_events(&mut app, &mut runtime, &mut link);

    let _ = run_scenario(&scenario, &mut app, &mut runtime, &mut link);
    runtime.print_summary(&app);
}
