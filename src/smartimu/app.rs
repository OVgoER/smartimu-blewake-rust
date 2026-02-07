use embassy_time::Instant;

use crate::smartimu::config::SystemConfig;
use crate::smartimu::drivers::{BleControl, LedIo, MotionSensor, PowerControl};
use crate::smartimu::managers::ble_manager::BleManager;
use crate::smartimu::managers::config_manager::{ConfigManager, ConfigStore};
use crate::smartimu::services::led_indicator::LedIndicator;
use crate::smartimu::services::motion_detector::MotionDetector;
use crate::smartimu::services::power_manager::PowerManager;
use crate::smartimu::state_machine::{TransitionAction, StateMachine};
use crate::smartimu::types::{StateEvent, SystemError, SystemState};

/// High-level application wiring (roughly mirrors `system_context` + main loop in C).
pub struct SmartImuApp<CS, L, M, P, B>
where
    CS: ConfigStore,
    L: LedIo,
    M: MotionSensor,
    P: PowerControl,
    B: BleControl,
{
    pub config_manager: ConfigManager<CS>,
    pub state_machine: StateMachine,
    pub led: LedIndicator<L>,
    pub motion: MotionDetector<M>,
    pub power: PowerManager<P>,
    pub ble: BleManager<B>,

    boot_count: u32,
    motion_count: u32,
}

impl<CS, L, M, P, B> SmartImuApp<CS, L, M, P, B>
where
    CS: ConfigStore,
    L: LedIo,
    M: MotionSensor,
    P: PowerControl,
    B: BleControl,
{
    pub fn new(
        config_store: CS,
        led_io: L,
        motion_sensor: M,
        power: P,
        ble: B,
    ) -> Self {
        let cfg_mgr = ConfigManager::new(config_store);
        let cfg = SystemConfig::defaults();
        Self {
            config_manager: cfg_mgr,
            state_machine: StateMachine::new(cfg),
            led: LedIndicator::new(led_io),
            motion: MotionDetector::new(motion_sensor),
            power: PowerManager::new(power),
            ble: BleManager::new(ble),
            boot_count: 0,
            motion_count: 0,
        }
    }

    pub fn init(&mut self, now: Instant) -> Result<(), SystemError> {
        self.boot_count = self.boot_count.wrapping_add(1);

        self.config_manager.init()?;
        let cfg = *self.config_manager.get();
        self.state_machine.set_config(cfg);

        // Apply initial state-side effects.
        let state = self.state_machine.state();
        self.motion.set_threshold(state)?;
        self.led.on_state_changed(state, now)?;
        self.led.show_init_success(now)?;

        Ok(())
    }

    /// Handle motion interrupt or polled motion status.
    pub fn handle_motion(&mut self, now: Instant) -> Result<(), SystemError> {
        if self.motion.is_motion_detected()? {
            self.motion_count = self.motion_count.wrapping_add(1);
            self.motion.clear_interrupt()?;

            let _ = self
                .state_machine
                .process_event(StateEvent::MotionDetected, now)?;

            self.led.show_motion_detected(now)?;
        }
        Ok(())
    }

    /// Periodic app poll; call from an async loop.
    pub fn poll(&mut self, now: Instant) -> Result<(), SystemError> {
        // Drive LED patterns.
        self.led.poll(now);

        // Time-based events -> state machine.
        if let Some(event) = self.state_machine.poll_timeouts(now) {
            let _ = self.state_machine.process_event(event, now)?;
        }

        // BLE scheduling based on current state.
        let state = self.state_machine.state();
        let cfg = self.state_machine.config();
        self.ble.poll(state, cfg, now)?;

        Ok(())
    }

    /// Apply state-entry actions that have hardware meaning.
    pub fn apply_state_actions(&mut self, now: Instant) -> Result<(), SystemError> {
        // This function is intentionally conservative; you can expand it as you migrate more behavior.
        match self.state_machine.state() {
            SystemState::DeepSleep => {
                self.led.show_deep_sleep_state()?;
                // In C: stop BLE, then enter deep sleep.
                // Here: we only stop BLE; deep sleep can be enabled when real PowerControl exists.
                self.ble.stop_all()?;
            }
            SystemState::Active => {
                self.motion.set_threshold(SystemState::Active)?;
                self.led.on_state_changed(SystemState::Active, now)?;
            }
            SystemState::Connected => {
                self.motion.set_threshold(SystemState::Connected)?;
                self.led.on_state_changed(SystemState::Connected, now)?;
                self.ble.stop_all()?;
            }
            SystemState::Error => {
                self.led.on_state_changed(SystemState::Error, now)?;
            }
        }
        Ok(())
    }

    /// Helper to consume a transition and trigger any side-effects.
    pub fn handle_transition_action(
        &mut self,
        action: TransitionAction,
        now: Instant,
    ) -> Result<(), SystemError> {
        match action {
            TransitionAction::StartBleAdvertising => {
                // BLE manager will start advertising on next poll.
                self.led.on_state_changed(SystemState::Active, now)?;
                self.motion.set_threshold(SystemState::Active)?;
            }
            TransitionAction::StopAdvertising => {
                self.ble.stop_all()?;
            }
            TransitionAction::EnterDeepSleep => {
                self.ble.stop_all()?;
                self.led.show_deep_sleep_state()?;
                // When you are ready, replace this with:
                // let _never = self.power.enter_deep_sleep()?;
            }
            TransitionAction::StartFastReconnect => {
                // Not implemented yet in the migrated Rust.
            }
            TransitionAction::ResetActiveTimer | TransitionAction::None => {}
        }

        Ok(())
    }
}
