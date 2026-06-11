//! Node state machine implemented with `statig`.

use smartimu_core::{ActionQueue, NodeEvent, NodeState};
use statig::prelude::*;

/// Node state machine states (as per architecture document)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodePhase {
    /// Deep sleep state, lowest power consumption
    DeepSleep = 0,
    /// Waking up from motion interrupt
    Waking = 1,
    /// Link standby, ready to connect
    LinkStandby = 2,
    /// Reporting, actively sending telemetry
    Reporting = 3,
    /// Applying configuration update
    ApplyingConfig = 4,
    /// Fault state, requires intervention
    Fault = 5,
}

impl NodePhase {
    pub fn as_node_state(&self) -> NodeState {
        match self {
            Self::DeepSleep => NodeState::DeepSleep,
            Self::Waking => NodeState::Waking,
            Self::LinkStandby => NodeState::LinkStandby,
            Self::Reporting => NodeState::Reporting,
            Self::ApplyingConfig => NodeState::ApplyingConfig,
            Self::Fault => NodeState::Fault,
        }
    }
}

impl Default for NodePhase {
    fn default() -> Self {
        Self::DeepSleep
    }
}

/// State machine actions (to be executed by orchestrator)
#[derive(Debug, Clone, Copy)]
pub enum NodeAction {
    /// Restore IMU fast after deep sleep
    RestoreImuFast,
    /// Start BLE advertising
    StartLinkAdvertising,
    /// Send node hello message
    SendNodeHello,
    /// Start telemetry loop
    StartTelemetryLoop,
    /// Stop telemetry loop
    StopTelemetryLoop,
    /// Persist node profile
    PersistNodeProfile,
    /// Apply node config
    ApplyNodeConfig,
    /// Enter deep sleep
    EnterDeepSleep,
    /// Raise fault
    RaiseFault,
    /// No action
    None,
}

impl Default for NodeAction {
    fn default() -> Self {
        Self::None
    }
}

/// Fixed-capacity node action queue.
pub type NodeActions = ActionQueue<NodeAction, 4>;

#[derive(Default)]
struct NodeContext {
    actions: NodeActions,
}

#[derive(Default)]
struct NodeMachine {
    current_phase: NodePhase,
    motion_count: u32,
    deep_sleep_count: u32,
    uptime_seconds: u32,
}

#[state_machine(initial = "State::deep_sleep()")]
impl NodeMachine {
    #[state]
    fn deep_sleep(&mut self, context: &mut NodeContext, event: &NodeEvent) -> Outcome<State> {
        self.current_phase = NodePhase::DeepSleep;

        match event {
            NodeEvent::MotionWakeDetected => {
                self.current_phase = NodePhase::Waking;
                self.motion_count += 1;
                let _ = context.actions.push(NodeAction::RestoreImuFast);
                Transition(State::waking())
            }
            NodeEvent::BatteryCritical => {
                self.deep_sleep_count += 1;
                let _ = context.actions.push(NodeAction::EnterDeepSleep);
                Handled
            }
            NodeEvent::FatalError => {
                self.current_phase = NodePhase::Fault;
                let _ = context.actions.push(NodeAction::RaiseFault);
                Transition(State::fault())
            }
            _ => Handled,
        }
    }

    #[state]
    fn waking(&mut self, context: &mut NodeContext, event: &NodeEvent) -> Outcome<State> {
        self.current_phase = NodePhase::Waking;

        match event {
            NodeEvent::BootRestored => {
                self.current_phase = NodePhase::LinkStandby;
                let _ = context.actions.push(NodeAction::StartLinkAdvertising);
                let _ = context.actions.push(NodeAction::SendNodeHello);
                Transition(State::link_standby())
            }
            NodeEvent::BatteryCritical => {
                self.current_phase = NodePhase::DeepSleep;
                self.deep_sleep_count += 1;
                let _ = context.actions.push(NodeAction::EnterDeepSleep);
                Transition(State::deep_sleep())
            }
            NodeEvent::FatalError => {
                self.current_phase = NodePhase::Fault;
                let _ = context.actions.push(NodeAction::RaiseFault);
                Transition(State::fault())
            }
            _ => Handled,
        }
    }

    #[state]
    fn link_standby(&mut self, context: &mut NodeContext, event: &NodeEvent) -> Outcome<State> {
        self.current_phase = NodePhase::LinkStandby;

        match event {
            NodeEvent::LinkSessionOpened => {
                self.current_phase = NodePhase::Reporting;
                let _ = context.actions.push(NodeAction::StartTelemetryLoop);
                Transition(State::reporting())
            }
            NodeEvent::IdleTimeout | NodeEvent::BatteryCritical => {
                self.current_phase = NodePhase::DeepSleep;
                self.deep_sleep_count += 1;
                let _ = context.actions.push(NodeAction::EnterDeepSleep);
                Transition(State::deep_sleep())
            }
            NodeEvent::FatalError => {
                self.current_phase = NodePhase::Fault;
                let _ = context.actions.push(NodeAction::RaiseFault);
                Transition(State::fault())
            }
            _ => Handled,
        }
    }

    #[state]
    fn reporting(&mut self, context: &mut NodeContext, event: &NodeEvent) -> Outcome<State> {
        self.current_phase = NodePhase::Reporting;

        match event {
            NodeEvent::LinkSessionClosed => {
                self.current_phase = NodePhase::LinkStandby;
                let _ = context.actions.push(NodeAction::StopTelemetryLoop);
                Transition(State::link_standby())
            }
            NodeEvent::NodeConfigPatchReceived => {
                self.current_phase = NodePhase::ApplyingConfig;
                let _ = context.actions.push(NodeAction::PersistNodeProfile);
                let _ = context.actions.push(NodeAction::ApplyNodeConfig);
                Transition(State::applying_config())
            }
            NodeEvent::BatteryCritical => {
                self.current_phase = NodePhase::DeepSleep;
                self.deep_sleep_count += 1;
                let _ = context.actions.push(NodeAction::StopTelemetryLoop);
                let _ = context.actions.push(NodeAction::EnterDeepSleep);
                Transition(State::deep_sleep())
            }
            NodeEvent::FatalError => {
                self.current_phase = NodePhase::Fault;
                let _ = context.actions.push(NodeAction::RaiseFault);
                Transition(State::fault())
            }
            _ => Handled,
        }
    }

    #[state]
    fn applying_config(&mut self, context: &mut NodeContext, event: &NodeEvent) -> Outcome<State> {
        self.current_phase = NodePhase::ApplyingConfig;

        match event {
            NodeEvent::ConfigApplied => {
                self.current_phase = NodePhase::Reporting;
                Transition(State::reporting())
            }
            NodeEvent::LinkSessionClosed => {
                self.current_phase = NodePhase::LinkStandby;
                let _ = context.actions.push(NodeAction::StopTelemetryLoop);
                Transition(State::link_standby())
            }
            NodeEvent::BatteryCritical => {
                self.current_phase = NodePhase::DeepSleep;
                self.deep_sleep_count += 1;
                let _ = context.actions.push(NodeAction::EnterDeepSleep);
                Transition(State::deep_sleep())
            }
            NodeEvent::FatalError => {
                self.current_phase = NodePhase::Fault;
                let _ = context.actions.push(NodeAction::RaiseFault);
                Transition(State::fault())
            }
            _ => Handled,
        }
    }

    #[state]
    fn fault(&mut self, context: &mut NodeContext, event: &NodeEvent) -> Outcome<State> {
        self.current_phase = NodePhase::Fault;

        match event {
            NodeEvent::BatteryCritical => {
                self.current_phase = NodePhase::DeepSleep;
                self.deep_sleep_count += 1;
                let _ = context.actions.push(NodeAction::EnterDeepSleep);
                Transition(State::deep_sleep())
            }
            _ => Handled,
        }
    }
}

/// Node state machine wrapper used by the orchestrator.
pub struct NodeStateMachine {
    sm: statig::blocking::StateMachine<NodeMachine>,
}

impl NodeStateMachine {
    /// Create new state machine
    pub fn new() -> Self {
        let sm = NodeMachine::default().state_machine();
        Self { sm }
    }

    /// Get current state
    pub fn state(&self) -> NodePhase {
        self.sm.inner().current_phase
    }

    /// Process event and return actions for the orchestrator.
    pub fn handle_event(&mut self, event: NodeEvent) -> NodeActions {
        let mut context = NodeContext::default();
        let _ = self.sm.handle_with_context(&event, &mut context);
        context.actions
    }

    /// Get motion count
    pub fn motion_count(&self) -> u32 {
        self.sm.inner().motion_count
    }

    /// Get deep sleep count
    pub fn deep_sleep_count(&self) -> u32 {
        self.sm.inner().deep_sleep_count
    }

    /// Get uptime in seconds
    pub fn uptime_seconds(&self) -> u32 {
        self.sm.inner().uptime_seconds
    }

    /// Increment uptime
    pub fn increment_uptime(&mut self) {
        // Safe here because we only mutate shared bookkeeping, not the active state.
        unsafe {
            self.sm.inner_mut().uptime_seconds += 1;
        }
    }

    /// Check if can sleep
    pub fn can_sleep(&self) -> bool {
        matches!(self.state(), NodePhase::DeepSleep)
    }

    /// Check if can advertise
    pub fn can_advertise(&self) -> bool {
        matches!(self.state(), NodePhase::LinkStandby)
    }

    /// Check if can report telemetry
    pub fn can_report(&self) -> bool {
        matches!(self.state(), NodePhase::Reporting)
    }
}

impl Default for NodeStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_to_reporting_flow_matches_plan() {
        let mut sm = NodeStateMachine::new();

        let actions = sm.handle_event(NodeEvent::MotionWakeDetected);
        assert!(matches!(sm.state(), NodePhase::Waking));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, NodeAction::RestoreImuFast))
        );

        let actions = sm.handle_event(NodeEvent::BootRestored);
        assert!(matches!(sm.state(), NodePhase::LinkStandby));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, NodeAction::StartLinkAdvertising))
        );
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, NodeAction::SendNodeHello))
        );

        let actions = sm.handle_event(NodeEvent::LinkSessionOpened);
        assert!(matches!(sm.state(), NodePhase::Reporting));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, NodeAction::StartTelemetryLoop))
        );
    }

    #[test]
    fn config_patch_enters_applying_config_and_returns() {
        let mut sm = NodeStateMachine::new();
        let _ = sm.handle_event(NodeEvent::MotionWakeDetected);
        let _ = sm.handle_event(NodeEvent::BootRestored);
        let _ = sm.handle_event(NodeEvent::LinkSessionOpened);

        let actions = sm.handle_event(NodeEvent::NodeConfigPatchReceived);
        assert!(matches!(sm.state(), NodePhase::ApplyingConfig));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, NodeAction::PersistNodeProfile))
        );
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, NodeAction::ApplyNodeConfig))
        );

        let actions = sm.handle_event(NodeEvent::ConfigApplied);
        assert!(actions.is_empty());
        assert!(matches!(sm.state(), NodePhase::Reporting));
    }
}
