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
    last_ble_connected: bool,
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
            last_ble_connected: false,
        }
    }

    pub fn init(&mut self, now: Instant) -> Result<(), SystemError> {
        self.boot_count = self.boot_count.wrapping_add(1);

        self.config_manager.init()?;
        let cfg = *self.config_manager.get();
        self.state_machine.set_config(cfg);

        // Apply initial state-side effects.
        let state = self.state_machine.state();

        self.motion.set_threshold(state)?;  // Configure hardware threshold

        self.led.on_state_changed(state, now)?;

        self.led.show_init_success(now)?;

        Ok(())
    }

    /// Handle motion detection using hardware interrupt + software verification.
    /// Stage 1: Hardware checks for any axis exceeding threshold (via DHPF-filtered comparison)
    /// Stage 2: Software verifies total acceleration magnitude using fast integer comparison
    pub fn handle_motion(&mut self, now: Instant) -> Result<(), SystemError> {
        // Stage 1: Check hardware interrupt flag (very fast, 1 byte I2C read)
        let hw_interrupt = self.motion.is_motion_detected()?;
        if !hw_interrupt {
            return Ok(());  // No hardware interrupt, return immediately (ultra low power)
        }

        // Hardware interrupt triggered - clear it and verify with software
        self.motion.clear_interrupt()?;

        let current_state = self.state_machine.state();
        let config = self.state_machine.config();

        // Select pre-computed squared threshold (integer, no runtime calculation needed)
        let threshold_sq = match current_state {
            SystemState::DeepSleep => config.deep_sleep_threshold_sq_lsb,
            SystemState::Active | SystemState::Connected => config.active_threshold_sq_lsb,
            SystemState::Error => return Ok(()),
        };

        // Stage 2: Fast integer comparison (no sqrt)
        let (verified, accel) = self.motion.check_motion_threshold_fast(threshold_sq)?;

        if verified {
            self.motion_count = self.motion_count.wrapping_add(1);

            // Calculate actual magnitude only for logging (after verification)
            let x = accel[0] as f32;
            let y = accel[1] as f32;
            let z = accel[2] as f32;
            let magnitude = libm::sqrtf(x * x + y * y + z * z);
            let normalized = magnitude / 8192.0;

            // Process state machine event
            let transition_result = self
                .state_machine
                .process_event(StateEvent::MotionDetected, now)?;

            // Only serial output on verified motion: xyz, total accel, current state, and transition cause.
            if let Some(result) = transition_result {
                esp_println::println!(
                    "MOTION: accel_lsb=({},{},{}) total={:.3}g state={:?}->{:?} cause={:?}",
                    accel[0],
                    accel[1],
                    accel[2],
                    normalized,
                    result.from,
                    result.to,
                    StateEvent::MotionDetected
                );
            } else {
                esp_println::println!(
                    "MOTION: accel_lsb=({},{},{}) total={:.3}g state={:?} cause={:?} (no transition)",
                    accel[0],
                    accel[1],
                    accel[2],
                    normalized,
                    current_state,
                    StateEvent::MotionDetected
                );
            }

            self.led.show_motion_detected(now)?;
        } else {
            // Hardware false trigger: intentionally no serial output.
            let _ = threshold_sq;
        }
        Ok(())
    }

    /// Periodic app poll; call from an async loop.
    pub async fn poll(&mut self, now: Instant) -> Result<(), SystemError> {
        // Drive LED patterns.
        self.led.poll(now);

        // Time-based events -> state machine.
        if let Some(event) = self.state_machine.poll_timeouts(now) {
            let _ = self.state_machine.process_event(event, now)?;
        }

        // BLE scheduling based on current state.
        let state = self.state_machine.state();
        let cfg = self.state_machine.config();
        self.ble.poll(state, cfg, now).await?;

        // Feed BLE connection edges into the state machine so `Connected` is reachable.
        let connected = self.ble.is_connected().await?;
        if connected != self.last_ble_connected {
            self.last_ble_connected = connected;
            let event = if connected {
                StateEvent::BleConnected
            } else {
                StateEvent::BleDisconnected
            };
            let _ = self.state_machine.process_event(event, now)?;
        }

        Ok(())
    }

    /// Apply state-entry actions that have hardware meaning.
    pub fn apply_state_actions(&mut self, now: Instant) -> Result<(), SystemError> {
        // Configure hardware threshold based on new state
        let state = self.state_machine.state();
        self.motion.set_threshold(state)?;

        match state {
            SystemState::DeepSleep => {
                self.led.show_deep_sleep_state()?;
                let _ = now;
            }
            SystemState::Active => {
                self.led.on_state_changed(SystemState::Active, now)?;
            }
            SystemState::Connected => {
                self.led.on_state_changed(SystemState::Connected, now)?;
                let _ = now;
            }
            SystemState::Error => {
                self.led.on_state_changed(SystemState::Error, now)?;
            }
        }
        Ok(())
    }   

    /// Async variant that can stop advertising on state changes.
    pub async fn apply_state_actions_async(&mut self, now: Instant) -> Result<(), SystemError> {
        // Configure hardware threshold based on new state
        let state = self.state_machine.state();
        self.motion.set_threshold(state)?;

        match state {
            SystemState::DeepSleep => {
                self.led.show_deep_sleep_state()?;
                self.ble.stop_all().await?;
                // NOTE: Deep sleep disabled for debugging
                // let _ = self.power.enter_deep_sleep()?;
            }
            SystemState::Active => {
                self.led.on_state_changed(SystemState::Active, now)?;
            }
            SystemState::Connected => {
                self.led.on_state_changed(SystemState::Connected, now)?;
                self.ble.stop_all().await?;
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
            }
            TransitionAction::StopAdvertising => {
                let _ = now;
            }
            TransitionAction::EnterDeepSleep => {
                self.led.show_deep_sleep_state()?;
                let _ = now;
            }
            TransitionAction::StartFastReconnect => {
                // Not implemented yet in the migrated Rust.
            }
            TransitionAction::ResetActiveTimer | TransitionAction::None => {}
        }

        Ok(())
    }

    pub async fn handle_transition_action_async(
        &mut self,
        action: TransitionAction,
        now: Instant,
    ) -> Result<(), SystemError> {
        match action {
            TransitionAction::StartBleAdvertising => {
                self.led.on_state_changed(SystemState::Active, now)?;
                self.motion.set_threshold(SystemState::Active)?;
            }
            TransitionAction::StopAdvertising => {
                self.ble.stop_all().await?;
            }
            TransitionAction::EnterDeepSleep => {
                self.ble.stop_all().await?;
                self.led.show_deep_sleep_state()?;
            }
            TransitionAction::StartFastReconnect => {}
            TransitionAction::ResetActiveTimer | TransitionAction::None => {}
        }
        Ok(())
    }
}
