//! Action execution boundary for node orchestration.

use smartimu_core::{DeviceError, NodeState};
use smartimu_profile::NodeProfileSnapshot;

/// External action executor for node-side orchestration.
pub trait NodeActionExecutor {
    /// Restore IMU state after motion wake.
    fn restore_imu_fast(&mut self) -> Result<(), DeviceError>;

    /// Start link advertising / discovery from node side.
    fn start_link_advertising(&mut self) -> Result<(), DeviceError>;

    /// Send node hello to the host.
    fn send_node_hello(
        &mut self,
        node_id: u32,
        state: NodeState,
        profile_revision: u32,
    ) -> Result<(), DeviceError>;

    /// Start telemetry reporting.
    fn start_telemetry_loop(&mut self) -> Result<(), DeviceError>;

    /// Stop telemetry reporting.
    fn stop_telemetry_loop(&mut self) -> Result<(), DeviceError>;

    /// Persist node profile snapshot.
    fn persist_node_profile(&mut self, profile: &NodeProfileSnapshot) -> Result<(), DeviceError>;

    /// Apply node profile to runtime components.
    fn apply_node_profile(&mut self, profile: &NodeProfileSnapshot) -> Result<(), DeviceError>;

    /// Enter deep sleep / power saving path.
    fn enter_deep_sleep(&mut self) -> Result<(), DeviceError>;

    /// Raise fault handling path.
    fn raise_fault(&mut self) -> Result<(), DeviceError>;
}
