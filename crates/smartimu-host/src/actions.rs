//! Host-side actions emitted by the orchestrator state machines.

use smartimu_core::ActionQueue;

/// Host-side actions.
#[derive(Debug, Clone, Copy)]
pub enum HostAction {
    /// Start local pose estimation pipeline.
    StartLocalPose,
    /// Start remote node discovery / connection attempts.
    StartNodeDiscovery,
    /// Mark node online in higher-level status reporting.
    MarkNodeOnline,
    /// Mark node stale / offline in higher-level status reporting.
    MarkNodeStale,
    /// Compute new relative pose target.
    ComputeRelativePose,
    /// Publish servo target to actuator layer.
    PublishServoTarget,
    /// Hold last servo target.
    HoldServoTarget,
    /// Center servo output.
    CenterServo,
    /// Disable servo output.
    DisableServoOutput,
    /// Raise host fault.
    RaiseFault,
    /// No action.
    None,
}

impl Default for HostAction {
    fn default() -> Self {
        Self::None
    }
}

/// Fixed-capacity host action queue.
pub type HostActions = ActionQueue<HostAction, 6>;
