use crate::smartimu::osal::{Instant, delay_ms};
use crate::smartimu::osal::message_bus::MessageBus;

use crate::smartimu::driver::{BleControl, LedIo, MotionSensor, PowerControl};
use crate::smartimu::service::ble_manager::BleManager;
use crate::smartimu::service::config_manager::{ConfigManager, ConfigStore};
use crate::smartimu::service::led_indicator::LedIndicator;
use crate::smartimu::service::motion_detector::MotionDetector;
use crate::smartimu::service::power_manager::PowerManager;
use crate::smartimu::app::state_machine::StateMachine;
use crate::smartimu::types::{StateEvent, SystemError, SystemMessage, SystemState};

/// High-level application orchestrator.
///
/// Runs a message-driven event loop: hardware inputs are polled and published
/// to the `MessageBus`, then `handle_message()` dispatches all events centrally.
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

    bus: &'static MessageBus,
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
        bus: &'static MessageBus,
    ) -> Self {
        let config_manager = ConfigManager::new(config_store);
        let cfg = crate::smartimu::config::SystemConfig::defaults();
        Self {
            config_manager,
            state_machine: StateMachine::new(cfg),
            led: LedIndicator::new(led_io),
            motion: MotionDetector::new(motion_sensor),
            power: PowerManager::new(power),
            ble: BleManager::new(ble),
            bus,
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

        let state = self.state_machine.state();
        self.motion.set_threshold(state)?;
        self.led.on_state_changed(state, now)?;
        self.led.show_init_success(now)?;

        Ok(())
    }

    // ── Message-driven main loop ────────────────────────────────────────

    /// Run the message-driven event loop.
    ///
    /// 1. Poll hardware inputs (motion, timers, BLE connection) — produce messages
    /// 2. Drive time-based services (LED animation, BLE advertising schedule)
    /// 3. Drain the message queue through `handle_message()`
    /// 4. Yield for one tick
    pub async fn run(&mut self) {
        let mut loop_count = 0u32;

        loop {
            let now = Instant::now();

            // 1. Poll hardware inputs → produce messages into bus
            let _ = self.poll_motion(now);
            self.poll_timeouts(now);
            let _ = self.poll_ble_connection().await;

            // 2. Drive time-based services (not message-driven)
            self.led.poll(now);
            let state = self.state_machine.state();
            let cfg = self.state_machine.config();
            let _ = self.ble.poll(state, cfg, now).await;

            // 3. Drain and dispatch all pending messages
            while let Some(msg) = self.bus.try_receive() {
                let now = Instant::now();
                if let Err(e) = self.handle_message(msg, now).await {
                    esp_println::println!("Message handler error: {:?}", e);
                }
            }

            loop_count = loop_count.wrapping_add(1);
            if loop_count.is_multiple_of(100) {
                log::debug!(
                    "Loop #{}, state: {:?}",
                    loop_count,
                    self.state_machine.state()
                );
            }

            // 4. Yield for one tick
            delay_ms(50).await;
        }
    }

    // ── Producers (poll hardware → publish to bus) ──────────────────────

    /// Poll motion hardware; publish `MotionVerified` on software-verified detection.
    fn poll_motion(&mut self, now: Instant) -> Result<(), SystemError> {
        let hw_interrupt = self.motion.is_motion_detected()?;
        if !hw_interrupt {
            return Ok(());
        }

        self.motion.clear_interrupt()?;

        let current_state = self.state_machine.state();
        let config = self.state_machine.config();

        let threshold_sq = match current_state {
            SystemState::DeepSleep => config.deep_sleep_threshold_sq_lsb,
            SystemState::Active | SystemState::Connected => config.active_threshold_sq_lsb,
            SystemState::Error => return Ok(()),
        };

        let (verified, accel) = self.motion.check_motion_threshold_fast(threshold_sq)?;

        if verified {
            self.motion_count = self.motion_count.wrapping_add(1);
            let mag_sq = MotionDetector::<M>::calculate_magnitude_squared(accel);
            self.bus.try_publish(SystemMessage::MotionVerified {
                accel,
                magnitude_sq: mag_sq,
            });

            // Quick LED feedback (independent of message processing)
            let _ = self.led.show_motion_detected(now);
        }

        Ok(())
    }

    /// Check state machine timeouts; publish `Timeout` if a timer expired.
    fn poll_timeouts(&mut self, now: Instant) {
        if self.state_machine.poll_timeouts(now).is_some() {
            self.bus.try_publish(SystemMessage::Timeout);
        }
    }

    /// Check BLE connection status; publish `BleConnectionChanged` on edge.
    async fn poll_ble_connection(&mut self) -> Result<(), SystemError> {
        let connected = self.ble.is_connected().await?;
        if connected != self.last_ble_connected {
            self.last_ble_connected = connected;
            self.bus
                .try_publish(SystemMessage::BleConnectionChanged { connected });
        }
        Ok(())
    }

    // ── Consumer (central message dispatcher) ───────────────────────────

    /// Central message dispatcher — all event-driven logic flows through here.
    async fn handle_message(
        &mut self,
        msg: SystemMessage,
        now: Instant,
    ) -> Result<(), SystemError> {
        match msg {
            SystemMessage::MotionVerified { accel, .. } => {
                let x = accel[0] as f32;
                let y = accel[1] as f32;
                let z = accel[2] as f32;
                let magnitude = libm::sqrtf(x * x + y * y + z * z);
                let normalized = magnitude / 8192.0;

                let current_state = self.state_machine.state();
                let transition = self
                    .state_machine
                    .process_event(StateEvent::MotionDetected, now)?;

                if let Some(result) = transition {
                    esp_println::println!(
                        "MOTION: accel_lsb=({},{},{}) total={:.3}g state={:?}->{:?}",
                        accel[0],
                        accel[1],
                        accel[2],
                        normalized,
                        result.from,
                        result.to,
                    );
                    if result.from != result.to {
                        self.bus.try_publish(SystemMessage::StateChanged {
                            from: result.from,
                            to: result.to,
                        });
                    }
                } else {
                    esp_println::println!(
                        "MOTION: accel_lsb=({},{},{}) total={:.3}g state={:?} (no transition)",
                        accel[0],
                        accel[1],
                        accel[2],
                        normalized,
                        current_state,
                    );
                }
            }

            SystemMessage::BleConnectionChanged { connected } => {
                let event = if connected {
                    StateEvent::BleConnected
                } else {
                    StateEvent::BleDisconnected
                };
                let prev = self.state_machine.state();
                let _ = self.state_machine.process_event(event, now)?;
                let new_state = self.state_machine.state();
                if prev != new_state {
                    self.bus.try_publish(SystemMessage::StateChanged {
                        from: prev,
                        to: new_state,
                    });
                }
            }

            SystemMessage::StateChanged { from, to } => {
                log::info!("State: {:?} -> {:?}", from, to);
                self.apply_state_actions(now).await?;
            }

            SystemMessage::Timeout => {
                let prev = self.state_machine.state();
                let _ = self.state_machine.process_event(StateEvent::Timeout, now)?;
                let new_state = self.state_machine.state();
                if prev != new_state {
                    self.bus.try_publish(SystemMessage::StateChanged {
                        from: prev,
                        to: new_state,
                    });
                }
            }

            SystemMessage::ConfigChanged => {
                // No dynamic config reload, ignored
            }

            SystemMessage::Error(e) => {
                esp_println::println!("System error: {:?}", e);
                self.led.on_state_changed(SystemState::Error, now)?;
            }
        }

        Ok(())
    }

    // ── State-entry side effects ────────────────────────────────────────

    /// Apply hardware side effects when entering a new state.
    async fn apply_state_actions(&mut self, now: Instant) -> Result<(), SystemError> {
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
}
