//! Queryable host status snapshot.

use core::fmt;

use smartimu_core::{DeviceErrorCode, NodeState};

use crate::{HostControlPhase, HostSessionPhase, NodeObservation};

/// High-level node health as seen by the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeHealthState {
    /// No node status has been observed yet.
    Unknown,
    /// Latest node status looks healthy.
    Healthy,
    /// Latest node status indicates a fault or critical battery.
    Unhealthy,
}

impl fmt::Display for NodeHealthState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => write!(f, "Unknown"),
            Self::Healthy => write!(f, "Healthy"),
            Self::Unhealthy => write!(f, "Unhealthy"),
        }
    }
}

/// Queryable host-side status snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct HostStatusSnapshot {
    /// Session state machine phase.
    pub session_phase: HostSessionPhase,
    /// Control state machine phase.
    pub control_phase: HostControlPhase,
    /// Whether local pose estimation is ready.
    pub local_pose_ready: bool,
    /// Whether the host currently considers the node online.
    pub node_online: bool,
    /// Last decoded node state from status frames.
    pub node_state: Option<NodeState>,
    /// Last decoded node error code from status frames.
    pub node_error: Option<DeviceErrorCode>,
    /// Last battery percentage if known.
    pub battery_percent: Option<u8>,
    /// Last battery voltage if known.
    pub battery_voltage_mv: Option<u16>,
    /// Whether the last battery snapshot was critical.
    pub battery_critical: bool,
    /// High-level node health view.
    pub node_health: NodeHealthState,
}

impl HostStatusSnapshot {
    /// Create a snapshot from host state machine phases and node observation.
    pub fn from_parts(
        session_phase: HostSessionPhase,
        control_phase: HostControlPhase,
        local_pose_ready: bool,
        node_online: bool,
        node_observation: &NodeObservation,
    ) -> Self {
        let battery = node_observation.battery();
        let node_health = if !node_observation.has_snapshot() {
            NodeHealthState::Unknown
        } else if node_observation.is_unhealthy() {
            NodeHealthState::Unhealthy
        } else {
            NodeHealthState::Healthy
        };

        Self {
            session_phase,
            control_phase,
            local_pose_ready,
            node_online,
            node_state: node_observation.node_state(),
            node_error: node_observation.error_code(),
            battery_percent: battery.map(|value| value.level_percent),
            battery_voltage_mv: battery.map(|value| value.voltage_mv),
            battery_critical: battery.is_some_and(|value| value.is_critical),
            node_health,
        }
    }
}

impl fmt::Display for HostStatusSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "session={:?} control={:?} local_pose_ready={} node_online={} node_health={}",
            self.session_phase,
            self.control_phase,
            self.local_pose_ready,
            self.node_online,
            self.node_health
        )?;

        if let Some(node_state) = self.node_state {
            write!(f, " node_state={}", node_state)?;
        }
        if let Some(node_error) = self.node_error {
            write!(f, " node_error={}", node_error)?;
        }
        if let Some(percent) = self.battery_percent {
            write!(f, " battery={}%", percent)?;
        }
        if let Some(voltage_mv) = self.battery_voltage_mv {
            write!(f, " battery_mv={}", voltage_mv)?;
        }
        if self.battery_critical {
            write!(f, " battery_critical=true")?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NodeObservation;

    #[test]
    fn snapshot_reports_unknown_without_node_frames() {
        let observation = NodeObservation::new();
        let snapshot = HostStatusSnapshot::from_parts(
            HostSessionPhase::WaitingNode,
            HostControlPhase::Idle,
            false,
            false,
            &observation,
        );

        assert_eq!(snapshot.node_health, NodeHealthState::Unknown);
        assert_eq!(snapshot.node_state, None);
        assert_eq!(snapshot.node_error, None);
    }
}
