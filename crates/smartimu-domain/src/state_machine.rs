use smartimu_params::SystemConfig;

use crate::{StateEvent, SystemError, SystemState};

pub type StateChangedCallback = fn(SystemState);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionAction {
    StartBleAdvertising,
    StopAdvertising,
    EnterDeepSleep,
    StartFastReconnect,
    ResetActiveTimer,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitionResult {
    pub from: SystemState,
    pub to: SystemState,
    pub action: TransitionAction,
}

/// State machine migrated from `config/main/managers/state_machine.c`.
pub struct StateMachine {
    state: SystemState,
    config: SystemConfig,

    active_deadline_ms: Option<u64>,
    reconnect_deadline_ms: Option<u64>,

    pub motion_count: u32,
    on_state_changed: Option<StateChangedCallback>,

    initialized: bool,
}

impl StateMachine {
    pub fn new(config: SystemConfig) -> Self {
        Self {
            state: SystemState::DeepSleep,
            config,
            active_deadline_ms: None,
            reconnect_deadline_ms: None,
            motion_count: 0,
            on_state_changed: None,
            initialized: true,
        }
    }

    pub fn state(&self) -> SystemState {
        self.state
    }

    pub fn config(&self) -> &SystemConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: SystemConfig) {
        self.config = config;
    }

    pub fn set_state_changed_callback(&mut self, cb: Option<StateChangedCallback>) {
        self.on_state_changed = cb;
    }

    pub fn force_state(&mut self, new_state: SystemState) {
        let old_state = self.state;
        self.state = new_state;
        if old_state != new_state {
            if let Some(cb) = self.on_state_changed {
                cb(new_state);
            }
        }
    }

    pub fn reset_active_timer(&mut self, now_ms: u64) {
        self.active_deadline_ms = Some(now_ms + u64::from(self.config.active_timeout_ms));
    }

    pub fn start_reconnect_timer(&mut self, now_ms: u64) {
        self.reconnect_deadline_ms = Some(now_ms + u64::from(self.config.reconnect_window_ms));
    }

    pub fn stop_all_timers(&mut self) {
        self.active_deadline_ms = None;
        self.reconnect_deadline_ms = None;
    }

    pub fn active_remaining_ms(&self, now_ms: u64) -> Option<u32> {
        self.active_deadline_ms
            .map(|deadline| deadline.saturating_sub(now_ms).min(u64::from(u32::MAX)) as u32)
    }

    /// Periodic poll used to generate time-based events (mirrors ESP timer callbacks).
    pub fn poll_timeouts(&mut self, now_ms: u64) -> Option<StateEvent> {
        if let Some(deadline) = self.active_deadline_ms {
            if now_ms >= deadline {
                self.active_deadline_ms = None;
                return Some(StateEvent::Timeout);
            }
        }

        if let Some(deadline) = self.reconnect_deadline_ms {
            if now_ms >= deadline {
                self.reconnect_deadline_ms = None;
            }
        }

        None
    }

    pub fn process_event(
        &mut self,
        event: StateEvent,
        now_ms: u64,
    ) -> Result<Option<TransitionResult>, SystemError> {
        if !self.initialized {
            return Err(SystemError::MemoryAllocationFailed);
        }

        let from = self.state;
        let (to, action) = match (from, event) {
            (SystemState::DeepSleep, StateEvent::MotionDetected) => {
                (SystemState::Active, TransitionAction::StartBleAdvertising)
            }

            (SystemState::Active, StateEvent::BleConnected) => {
                (SystemState::Connected, TransitionAction::StopAdvertising)
            }
            (SystemState::Active, StateEvent::Timeout) => {
                (SystemState::DeepSleep, TransitionAction::EnterDeepSleep)
            }
            (SystemState::Active, StateEvent::MotionDetected) => {
                self.reset_active_timer(now_ms);
                (SystemState::Active, TransitionAction::ResetActiveTimer)
            }

            (SystemState::Connected, StateEvent::BleDisconnected) => {
                (SystemState::DeepSleep, TransitionAction::EnterDeepSleep)
            }

            (SystemState::Active, StateEvent::ErrorOccurred)
            | (SystemState::Connected, StateEvent::ErrorOccurred)
            | (SystemState::DeepSleep, StateEvent::ErrorOccurred) => {
                (SystemState::Error, TransitionAction::None)
            }

            _ => return Ok(None),
        };

        self.state = to;

        if from != to {
            match to {
                SystemState::Active => self.reset_active_timer(now_ms),
                SystemState::DeepSleep => self.stop_all_timers(),
                _ => {}
            }

            if let Some(cb) = self.on_state_changed {
                cb(to);
            }
        }

        Ok(Some(TransitionResult { from, to, action }))
    }
}
