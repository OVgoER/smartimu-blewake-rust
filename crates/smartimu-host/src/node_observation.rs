//! Node observation model shared by host runtimes.

use smartimu_core::{DeviceErrorCode, NodeState};
use smartimu_protocol::{NodeBattery, NodeStatus};

/// Host-side cached view of the remote node's health and last reported status.
#[derive(Debug, Clone, Default)]
pub struct NodeObservation {
    status: Option<NodeStatus>,
    battery: Option<NodeBattery>,
    health_fault_active: bool,
}

impl NodeObservation {
    /// Create an empty observation cache.
    pub const fn new() -> Self {
        Self {
            status: None,
            battery: None,
            health_fault_active: false,
        }
    }

    /// Clear cached node data, typically after disconnect.
    pub fn clear(&mut self) {
        self.status = None;
        self.battery = None;
        self.health_fault_active = false;
    }

    /// Update the cached status frame.
    pub fn update_status(&mut self, status: NodeStatus) {
        self.status = Some(status);
    }

    /// Update the cached battery frame.
    pub fn update_battery(&mut self, battery: NodeBattery) {
        self.battery = Some(battery);
    }

    /// Access the last known status.
    pub fn status(&self) -> Option<&NodeStatus> {
        self.status.as_ref()
    }

    /// Access the last known battery frame.
    pub fn battery(&self) -> Option<&NodeBattery> {
        self.battery.as_ref()
    }

    /// Check whether any health-related frame has been observed.
    pub fn has_snapshot(&self) -> bool {
        self.status.is_some() || self.battery.is_some()
    }

    /// Return the node state decoded from the latest status frame.
    pub fn node_state(&self) -> Option<NodeState> {
        self.status
            .as_ref()
            .and_then(|status| NodeState::from_u8(status.state))
    }

    /// Return the decoded node error code from the latest status frame.
    pub fn error_code(&self) -> Option<DeviceErrorCode> {
        self.status
            .as_ref()
            .and_then(|status| DeviceErrorCode::from_u8(status.error_code))
    }

    /// Whether the cached node state should be treated as unhealthy.
    pub fn is_unhealthy(&self) -> bool {
        self.error_code()
            .is_some_and(|code| code != DeviceErrorCode::NoError)
            || self
                .node_state()
                .is_some_and(|state| state == NodeState::Fault)
            || self
                .battery
                .as_ref()
                .is_some_and(|battery| battery.is_critical)
    }

    /// Whether the host has already reacted to the current unhealthy state.
    pub fn health_fault_active(&self) -> bool {
        self.health_fault_active
    }

    /// Update whether host-side health failsafe is active.
    pub fn set_health_fault_active(&mut self, active: bool) {
        self.health_fault_active = active;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unhealthy_when_node_fault_or_battery_critical() {
        let mut obs = NodeObservation::new();
        obs.update_status(NodeStatus::new(
            NodeState::Fault,
            1,
            0,
            0,
            0,
            DeviceErrorCode::NoError,
        ));
        assert!(obs.is_unhealthy());

        obs.clear();
        obs.update_battery(NodeBattery {
            level_percent: 3,
            voltage_mv: 2900,
            is_charging: false,
            is_critical: true,
        });
        assert!(obs.is_unhealthy());
    }

    #[test]
    fn healthy_snapshot_reports_decoded_types() {
        let mut obs = NodeObservation::new();
        obs.update_status(NodeStatus::new(
            NodeState::Reporting,
            12,
            1,
            2,
            3,
            DeviceErrorCode::NoError,
        ));

        assert_eq!(obs.node_state(), Some(NodeState::Reporting));
        assert_eq!(obs.error_code(), Some(DeviceErrorCode::NoError));
        assert!(!obs.is_unhealthy());
    }
}
