//! Host control state machine implemented with `statig`.

use statig::prelude::*;

use crate::{HostAction, HostActions};

/// Host control states
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostControlPhase {
    /// Idle
    Idle = 0,
    /// Tracking (active control)
    Tracking = 1,
    /// Hold last target
    HoldLastTarget = 2,
    /// Failsafe
    Failsafe = 3,
}

impl Default for HostControlPhase {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Default)]
struct HostControlContext {
    actions: HostActions,
}

#[derive(Default)]
struct HostControlMachine {
    current_phase: HostControlPhase,
    control_enabled: bool,
}

#[state_machine(initial = "State::idle()")]
impl HostControlMachine {
    #[state]
    fn idle(
        &mut self,
        context: &mut HostControlContext,
        event: &smartimu_core::HostEvent,
    ) -> Outcome<State> {
        self.current_phase = HostControlPhase::Idle;

        match event {
            smartimu_core::HostEvent::FreshPoseAvailable if self.control_enabled => {
                self.current_phase = HostControlPhase::Tracking;
                let _ = context.actions.push(HostAction::ComputeRelativePose);
                let _ = context.actions.push(HostAction::PublishServoTarget);
                Transition(State::tracking())
            }
            smartimu_core::HostEvent::EmergencyStop => {
                self.current_phase = HostControlPhase::Failsafe;
                let _ = context.actions.push(HostAction::DisableServoOutput);
                Transition(State::failsafe())
            }
            smartimu_core::HostEvent::PoseInvalid => {
                self.current_phase = HostControlPhase::Failsafe;
                let _ = context.actions.push(HostAction::CenterServo);
                Transition(State::failsafe())
            }
            _ => Handled,
        }
    }

    #[state]
    fn tracking(
        &mut self,
        context: &mut HostControlContext,
        event: &smartimu_core::HostEvent,
    ) -> Outcome<State> {
        self.current_phase = HostControlPhase::Tracking;

        match event {
            smartimu_core::HostEvent::FreshPoseAvailable => {
                let _ = context.actions.push(HostAction::ComputeRelativePose);
                let _ = context.actions.push(HostAction::PublishServoTarget);
                Handled
            }
            smartimu_core::HostEvent::NodeTelemetryTimeout
            | smartimu_core::HostEvent::NodeDisconnected => {
                self.current_phase = HostControlPhase::HoldLastTarget;
                let _ = context.actions.push(HostAction::HoldServoTarget);
                Transition(State::hold_last_target())
            }
            smartimu_core::HostEvent::PoseInvalid => {
                self.current_phase = HostControlPhase::Failsafe;
                let _ = context.actions.push(HostAction::CenterServo);
                Transition(State::failsafe())
            }
            smartimu_core::HostEvent::EmergencyStop | smartimu_core::HostEvent::ControlDisabled => {
                self.current_phase = HostControlPhase::Failsafe;
                let _ = context.actions.push(HostAction::DisableServoOutput);
                Transition(State::failsafe())
            }
            _ => Handled,
        }
    }

    #[state]
    fn hold_last_target(
        &mut self,
        context: &mut HostControlContext,
        event: &smartimu_core::HostEvent,
    ) -> Outcome<State> {
        self.current_phase = HostControlPhase::HoldLastTarget;

        match event {
            smartimu_core::HostEvent::FreshPoseAvailable if self.control_enabled => {
                self.current_phase = HostControlPhase::Tracking;
                let _ = context.actions.push(HostAction::ComputeRelativePose);
                let _ = context.actions.push(HostAction::PublishServoTarget);
                Transition(State::tracking())
            }
            smartimu_core::HostEvent::PoseInvalid => {
                self.current_phase = HostControlPhase::Failsafe;
                let _ = context.actions.push(HostAction::CenterServo);
                Transition(State::failsafe())
            }
            smartimu_core::HostEvent::EmergencyStop | smartimu_core::HostEvent::ControlDisabled => {
                self.current_phase = HostControlPhase::Failsafe;
                let _ = context.actions.push(HostAction::DisableServoOutput);
                Transition(State::failsafe())
            }
            _ => Handled,
        }
    }

    #[state]
    fn failsafe(
        &mut self,
        context: &mut HostControlContext,
        event: &smartimu_core::HostEvent,
    ) -> Outcome<State> {
        self.current_phase = HostControlPhase::Failsafe;

        match event {
            smartimu_core::HostEvent::RecoveryRequested => {
                self.current_phase = HostControlPhase::Idle;
                Transition(State::idle())
            }
            smartimu_core::HostEvent::ControlDisabled => {
                let _ = context.actions.push(HostAction::DisableServoOutput);
                Handled
            }
            _ => Handled,
        }
    }
}

/// Host control state machine wrapper.
pub struct HostControlStateMachine {
    sm: statig::blocking::StateMachine<HostControlMachine>,
}

impl HostControlStateMachine {
    /// Create new state machine
    pub fn new() -> Self {
        let sm = HostControlMachine::default().state_machine();
        Self { sm }
    }

    /// Enable control
    pub fn enable(&mut self) {
        // Safe here because we only mutate shared bookkeeping, not the active state.
        unsafe {
            self.sm.inner_mut().control_enabled = true;
        }
    }

    /// Disable control
    pub fn disable(&mut self) -> HostActions {
        // Safe here because we only mutate shared bookkeeping, not the active state.
        unsafe {
            self.sm.inner_mut().control_enabled = false;
        }
        self.handle(smartimu_core::HostEvent::ControlDisabled)
    }

    /// Handle fresh pose available
    pub fn on_fresh_pose(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::FreshPoseAvailable)
    }

    /// Handle node lost
    pub fn on_node_lost(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::NodeDisconnected)
    }

    /// Handle pose invalid
    pub fn on_pose_invalid(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::PoseInvalid)
    }

    /// Handle emergency stop
    pub fn on_emergency_stop(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::EmergencyStop)
    }

    /// Handle recovery requested
    pub fn on_recovery(&mut self) -> HostActions {
        self.handle(smartimu_core::HostEvent::RecoveryRequested)
    }

    fn handle(&mut self, event: smartimu_core::HostEvent) -> HostActions {
        let mut context = HostControlContext::default();
        let _ = self.sm.handle_with_context(&event, &mut context);
        context.actions
    }

    /// Get current state
    pub fn state(&self) -> HostControlPhase {
        self.sm.inner().current_phase
    }

    /// Check if control is enabled
    pub fn is_enabled(&self) -> bool {
        self.sm.inner().control_enabled
    }
}

impl Default for HostControlStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_pose_publishes_target_when_enabled() {
        let mut sm = HostControlStateMachine::new();
        sm.enable();

        let actions = sm.on_fresh_pose();
        assert!(matches!(sm.state(), HostControlPhase::Tracking));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::ComputeRelativePose))
        );
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::PublishServoTarget))
        );
    }

    #[test]
    fn node_loss_enters_hold_state() {
        let mut sm = HostControlStateMachine::new();
        sm.enable();
        let _ = sm.on_fresh_pose();

        let actions = sm.on_node_lost();
        assert!(matches!(sm.state(), HostControlPhase::HoldLastTarget));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, HostAction::HoldServoTarget))
        );
    }
}
