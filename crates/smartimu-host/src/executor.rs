//! Action execution boundary for host orchestration.

use smartimu_core::DeviceError;
use smartimu_profile::HostProfileSnapshot;

/// External action executor for host-side orchestration.
pub trait HostActionExecutor {
    /// Start local pose estimation pipeline.
    fn start_local_pose(&mut self) -> Result<(), DeviceError>;

    /// Start node discovery / scanning.
    fn start_node_discovery(&mut self) -> Result<(), DeviceError>;

    /// Update outward-facing status for node online.
    fn mark_node_online(&mut self) -> Result<(), DeviceError>;

    /// Update outward-facing status for node stale / offline.
    fn mark_node_stale(&mut self) -> Result<(), DeviceError>;

    /// Compute relative pose target.
    fn compute_relative_pose(&mut self) -> Result<(), DeviceError>;

    /// Publish latest servo target to actuator layer.
    fn publish_servo_target(&mut self) -> Result<(), DeviceError>;

    /// Hold the last valid servo target.
    fn hold_servo_target(&mut self) -> Result<(), DeviceError>;

    /// Center servo output.
    fn center_servo(&mut self) -> Result<(), DeviceError>;

    /// Disable servo output.
    fn disable_servo_output(&mut self) -> Result<(), DeviceError>;

    /// Persist the current host profile snapshot.
    fn persist_host_profile(&mut self, profile: &HostProfileSnapshot) -> Result<(), DeviceError>;

    /// Apply the current host profile snapshot to runtime components.
    fn apply_host_profile(&mut self, profile: &HostProfileSnapshot) -> Result<(), DeviceError>;

    /// Raise host fault handling path.
    fn raise_fault(&mut self) -> Result<(), DeviceError>;
}
