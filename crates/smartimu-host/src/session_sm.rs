//! Host session state machine implemented with `statig`.

use statig::prelude::*;

use crate::{HostAction, HostActions};

/// Host session states
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostSessionPhase {
    /// Booting
    Booting = 0,
    /// Waiting for node
    WaitingNode = 1,
    /// Node online
    NodeOnline = 2,
    /// Node stale (data not fresh)
    NodeStale = 3,
    /// Fault
    Fault = 4,
}

impl Default for HostSessionPhase {
    fn default() -> Self {
        Self::Booting
    }
}

#[derive(Default)]
struct HostSessionContext {
    actions: HostActions,
}

#[derive(Default)]
struct HostSessionMachine {
    current_phase: HostSessionPhase,
    node_online: bool,
}

#[state_machine(initial = "State::booting()")]
impl HostSessionMachine {
    #[state]
    fn booting(
        &mut self,
        context: &mut HostSessionContext,
        event: &smartimu_core::HostEvent,
    ) -> Outcome<State> {
        self.current_phase = HostSessionPhase::Booting;

        match event {
            smartimu_core::HostEvent::HostBootCompleted => {
                self.current_phase = HostSessionPhase::WaitingNode;
                let _ = context.actions.push(HostAction::StartLocalPose);
                let _ = context.actions.push(HostAction::StartNodeDiscovery);
                Transition(State::waiting_node())
            }
            smartimu_core::HostEvent::FatalError => {
                self.current_phase = HostSessionPhase::Fault;
                let _ = context.actions.push(HostAction::RaiseFault);
                Transition(State::fault())
            }
            _ => Handled,
        }
    }

    #[state]
    fn waiting_node(
        &mut self,
        context: &mut HostSessionContext,
        event: &smartimu_core::HostEvent,
    ) -> Outcome<State> {
        self.current_phase = HostSessionPhase::WaitingNode;
        self.node_online = false;

        match event {
            smartimu_core::HostEvent::NodeHelloReceived => {
                self.current_phase = HostSessionPhase::NodeOnline;
                self.node_online = true;
                let _ = context.actions.push(HostAction::MarkNodeOnline);
                Transition(State::node_online())
            }
            smartimu_core::HostEvent::FatalError => {
                self.current_phase = HostSessionPhase::Fault;
                let _ = context.actions.push(HostAction::RaiseFault);
                Transition(State::fault())
            }
            _ => Handled,
        }
    }

    #[state]
    fn node_online(
        &mut self,
        context: &mut HostSessionContext,
        event: &smartimu_core::HostEvent,
    ) -> Outcome<State> {
        self.current_phase = HostSessionPhase::NodeOnline;
        self.node_online = true;

        match event {
            smartimu_core::HostEvent::NodeTelemetryTimeout => {
                self.current_phase = HostSessionPhase::NodeStale;
                self.node_online = false;
                let _ = context.actions.push(HostAction::MarkNodeStale);
                Transition(State::node_stale())
            }
            smartimu_core::HostEvent::NodeDisconnected => {
                self.current_phase = HostSessionPhase::WaitingNode;
                self.node_online = false;
                let _ = context.actions.push(HostAction::StartNodeDiscovery);
                Transition(State::waiting_node())
            }
            smartimu_core::HostEvent::FatalError => {
                self.current_phase = HostSessionPhase::Fault;
                let _ = context.actions.push(HostAction::RaiseFault);
                Transition(State::fault())
            }
            _ => Handled,
        }
    }

    #[state]
    fn node_stale(
        &mut self,
        context: &mut HostSessionContext,
        event: &smartimu_core::HostEvent,
    ) -> Outcome<State> {
        self.current_phase = HostSessionPhase::NodeStale;
        self.node_online = false;

        match event {
            smartimu_core::HostEvent::NodeTelemetryReceived => {
                self.current_phase = HostSessionPhase::NodeOnline;
                self.node_online = true;
                let _ = context.actions.push(HostAction::MarkNodeOnline);
                Transition(State::node_online())
            }
            smartimu_core::HostEvent::NodeDisconnected => {
                self.current_phase = HostSessionPhase::WaitingNode;
                let _ = context.actions.push(HostAction::StartNodeDiscovery);
                Transition(State::waiting_node())
            }
            smartimu_core::HostEvent::FatalError => {
                self.current_phase = HostSessionPhase::Fault;
                let _ = context.actions.push(HostAction::RaiseFault);
                Transition(State::fault())
            }
            _ => Handled,
        }
    }

    #[state]
    fn fault(
        &mut self,
        context: &mut HostSessionContext,
        event: &smartimu_core::HostEvent,
    ) -> Outcome<State> {
        self.current_phase = HostSessionPhase::Fault;
        let _ = (context, event);
        Handled
    }
}

/// Host session state machine wrapper.
pub struct HostSessionStateMachine {
    sm: statig::blocking::StateMachine<HostSessionMachine>,
}

impl HostSessionStateMachine {
    /// Create new state machine
    pub fn new() -> Self {
        let sm = HostSessionMachine::default().state_machine();
        Self { sm }
    }

    /// Handle boot completed
    pub fn on_boot_completed(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::HostBootCompleted)
    }

    /// Handle node hello received
    pub fn on_node_hello(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::NodeHelloReceived)
    }

    /// Handle node telemetry received
    pub fn on_node_telemetry(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::NodeTelemetryReceived)
    }

    /// Handle node telemetry timeout
    pub fn on_node_timeout(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::NodeTelemetryTimeout)
    }

    /// Handle node disconnected
    pub fn on_node_disconnected(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::NodeDisconnected)
    }

    /// Handle fatal error
    pub fn on_fatal_error(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::FatalError)
    }

    fn handle(&mut self, event: smartimu_core::HostEvent) -> HostActions {
        let mut context = HostSessionContext::default();
        let _ = self.sm.handle_with_context(&event, &mut context);
        context.actions
    }

    /// Get current state
    pub fn state(&self) -> HostSessionPhase {
        self.sm.inner().current_phase
    }

    /// Check if node is online
    pub fn is_node_online(&self) -> bool {
        self.sm.inner().node_online
    }
}

impl Default for HostSessionStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_starts_pose_and_discovery() {
        let mut sm = HostSessionStateMachine::new();
        let actions = sm.on_boot_completed();

        assert!(matches!(sm.state(), HostSessionPhase::WaitingNode));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::StartLocalPose))
        );
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::StartNodeDiscovery))
        );
    }

    #[test]
    fn node_timeout_marks_stale() {
        let mut sm = HostSessionStateMachine::new();
        let _ = sm.on_boot_completed();
        let _ = sm.on_node_hello();

        let actions = sm.on_node_timeout();
        assert!(matches!(sm.state(), HostSessionPhase::NodeStale));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::MarkNodeStale))
        );
    }
}
