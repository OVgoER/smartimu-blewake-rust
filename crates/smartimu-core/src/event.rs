//! Device event types

use crate::{ConnectionState, ImuSample, NodeState};

/// Common device events
#[derive(Debug, Clone, Copy)]
pub enum DeviceEvent {
    /// Node-specific event
    Node(NodeEvent),
    /// Host-specific event
    Host(HostEvent),
    /// Link event
    Link(LinkEvent),
    /// Power event
    Power(PowerEvent),
    /// Config event
    Config(ConfigEvent),
}

/// Node-specific events
#[derive(Debug, Clone, Copy)]
pub enum NodeEvent {
    /// Motion wake detected by IMU
    MotionWakeDetected,
    /// IMU fast resume after deep sleep
    BootRestored,
    /// Link session opened with host
    LinkSessionOpened,
    /// Link session closed
    LinkSessionClosed,
    /// Node telemetry tick
    TelemetryTick,
    /// Node config patch received
    NodeConfigPatchReceived,
    /// Node config applied successfully
    ConfigApplied,
    /// Idle timeout reached, should go to sleep
    IdleTimeout,
    /// Battery is critical
    BatteryCritical,
    /// Fatal error occurred
    FatalError,
}

impl NodeEvent {
    pub fn is_wake_event(&self) -> bool {
        matches!(self, Self::MotionWakeDetected | Self::BootRestored)
    }

    pub fn is_sleep_event(&self) -> bool {
        matches!(
            self,
            Self::IdleTimeout | Self::BatteryCritical | Self::FatalError
        )
    }
}

/// Host-specific events
#[derive(Debug, Clone, Copy)]
pub enum HostEvent {
    /// Host boot completed
    HostBootCompleted,
    /// Local IMU is ready
    LocalImuReady,
    /// Received node hello
    NodeHelloReceived,
    /// Received node telemetry
    NodeTelemetryReceived,
    /// Node telemetry timeout (stale data)
    NodeTelemetryTimeout,
    /// Node disconnected
    NodeDisconnected,
    /// Control enabled
    ControlEnabled,
    /// Control disabled
    ControlDisabled,
    /// Fresh pose data available
    FreshPoseAvailable,
    /// Pose invalid or error
    PoseInvalid,
    /// Operator stop requested
    OperatorStop,
    /// Emergency stop
    EmergencyStop,
    /// Recovery requested
    RecoveryRequested,
    /// Fatal error occurred
    FatalError,
}

/// Link (communication) events
#[derive(Debug, Clone, Copy)]
pub enum LinkEvent {
    /// Link session opened
    SessionOpened,
    /// Link session closed
    SessionClosed,
    /// Data received
    DataReceived,
    /// Connection state changed
    StateChanged(ConnectionState),
}

/// Power events
#[derive(Debug, Clone, Copy)]
pub enum PowerEvent {
    /// Battery level changed
    BatteryLevelChanged { level_percent: u8, voltage_mv: u16 },
    /// Power state changed
    StateChanged {
        from: crate::PowerState,
        to: crate::PowerState,
    },
}

/// Configuration events
#[derive(Debug, Clone, Copy)]
pub enum ConfigEvent {
    /// Configuration changed
    Changed,
    /// Configuration update requested
    UpdateRequested,
    /// Configuration applied
    Applied,
    /// Configuration validation failed
    ValidationFailed,
}

#[allow(dead_code)]
/// Node event for state machine input
#[derive(Debug, Clone, Copy)]
pub struct NodeStateEvent {
    /// Event type
    pub event: NodeEvent,
    /// Timestamp in ms
    pub timestamp_ms: u64,
    /// Optional event data
    pub data: Option<NodeEventData>,
}

impl NodeStateEvent {
    #[allow(dead_code)]
    pub fn new(event: NodeEvent, timestamp_ms: u64) -> Self {
        Self {
            event,
            timestamp_ms,
            data: None,
        }
    }

    #[allow(dead_code)]
    pub fn with_data(mut self, data: NodeEventData) -> Self {
        self.data = Some(data);
        self
    }
}

#[allow(dead_code)]
/// Additional data for node events
#[derive(Debug, Clone, Copy)]
pub enum NodeEventData {
    /// IMU sample data
    ImuSample(ImuSample),
    /// Previous node state
    PreviousState(NodeState),
    /// Error code
    ErrorCode(u8),
}
