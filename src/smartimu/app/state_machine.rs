use crate::smartimu::osal::{Duration, Instant};

use crate::smartimu::config::SystemConfig;
use crate::smartimu::types::{StateEvent, SystemError, SystemState};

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

    active_deadline: Option<Instant>,
    reconnect_deadline: Option<Instant>,

    pub motion_count: u32,
    on_state_changed: Option<StateChangedCallback>,

    initialized: bool,
}

impl StateMachine {
    pub fn new(config: SystemConfig) -> Self {
        Self {
            state: SystemState::DeepSleep,
            config,
            active_deadline: None,
            reconnect_deadline: None,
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

    pub fn reset_active_timer(&mut self, now: Instant) {
        self.active_deadline = Some(now + Duration::from_millis(self.config.active_timeout_ms as u64));
    }

    pub fn start_reconnect_timer(&mut self, now: Instant) {
        self.reconnect_deadline =
            Some(now + Duration::from_millis(self.config.reconnect_window_ms as u64));
    }

    pub fn stop_all_timers(&mut self) {
        self.active_deadline = None;
        self.reconnect_deadline = None;
    }

    pub fn active_remaining_ms(&self, now: Instant) -> Option<u32> {
        self.active_deadline.map(|deadline| {
            let remaining = deadline.saturating_duration_since(now);
            remaining.as_millis().min(u32::MAX as u64) as u32
        })
    }

    /// Periodic poll used to generate time-based events (mirrors ESP timer callbacks).
    pub fn poll_timeouts(&mut self, now: Instant) -> Option<StateEvent> {
        if let Some(deadline) = self.active_deadline {
            if now >= deadline {
                self.active_deadline = None;
                return Some(StateEvent::Timeout);
            }
        }

        if let Some(deadline) = self.reconnect_deadline {
            if now >= deadline {
                self.reconnect_deadline = None;
                // In the original C, reconnect timer is used by BLE manager; here we keep it as
                // an internal signal if needed later.
            }
        }

        None
    }

    pub fn process_event(&mut self, event: StateEvent, now: Instant) -> Result<Option<TransitionResult>, SystemError> {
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
                self.reset_active_timer(now);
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

            // No transition
            _ => return Ok(None),
        };

        self.state = to;

        if from != to {
            match to {
                SystemState::Active => self.reset_active_timer(now),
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
