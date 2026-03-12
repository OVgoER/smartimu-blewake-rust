use crate::smartimu::osal::{Duration, Instant};

use crate::smartimu::driver::LedIo;
use crate::smartimu::types::{SystemError, SystemState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedPattern {
    Off,
    On,
    BlinkSlow,
    BlinkFast,
    Pulse,
    TripleBlink,
    SyncBlinkAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedChannel {
    StatusGreen,
    BleYellow,
    ErrorRed,
    All,
}

/// LED indicator logic migrated from `services/led_indicator.c`.
///
/// This implementation is tick-driven (no esp_timer), so it can run on embassy.
pub struct LedIndicator<L: LedIo> {
    io: L,

    current: (LedChannel, LedPattern),
    // Next toggle moment for blinking patterns.
    next_toggle: Option<Instant>,
    toggles_done: u32,
    toggles_max: Option<u32>,

    // One-shot green motion indicator
    motion_green_off_at: Option<Instant>,

    initialized: bool,
}

impl<L: LedIo> LedIndicator<L> {
    pub fn new(io: L) -> Self {
        Self {
            io,
            current: (LedChannel::All, LedPattern::Off),
            next_toggle: None,
            toggles_done: 0,
            toggles_max: None,
            motion_green_off_at: None,
            initialized: true,
        }
    }

    pub fn stop_all(&mut self) -> Result<(), SystemError> {
        self.set_all(false);
        self.current = (LedChannel::All, LedPattern::Off);
        self.next_toggle = None;
        self.toggles_done = 0;
        self.toggles_max = None;
        self.motion_green_off_at = None;
        Ok(())
    }

    pub fn show_init_success(&mut self, now: Instant) -> Result<(), SystemError> {
        // Yellow on 2s.
        self.set_pattern(LedChannel::BleYellow, LedPattern::On, Some(Duration::from_secs(2)), now)
    }

    pub fn show_motion_detected(&mut self, now: Instant) -> Result<(), SystemError> {
        // Green on 1s, but do not override other patterns.
        self.io.set_status_green(true);
        self.motion_green_off_at = Some(now + Duration::from_secs(1));
        Ok(())
    }

    pub fn show_active_state(&mut self, now: Instant) -> Result<(), SystemError> {
        // Red fast blink, continuous.
        self.set_pattern(LedChannel::ErrorRed, LedPattern::BlinkFast, None, now)
    }

    pub fn show_connected_state(&mut self, now: Instant) -> Result<(), SystemError> {
        self.set_pattern(LedChannel::All, LedPattern::SyncBlinkAll, None, now)
    }

    pub fn show_deep_sleep_state(&mut self) -> Result<(), SystemError> {
        self.stop_all()
    }

    pub fn on_state_changed(&mut self, state: SystemState, now: Instant) -> Result<(), SystemError> {
        match state {
            SystemState::DeepSleep => self.show_deep_sleep_state(),
            SystemState::Active => self.show_active_state(now),
            SystemState::Connected => self.show_connected_state(now),
            SystemState::Error => {
                // Red on 5s (or continuous if desired).
                self.set_pattern(LedChannel::ErrorRed, LedPattern::On, Some(Duration::from_secs(5)), now)
            }
        }
    }

    fn set_all(&mut self, on: bool) {
        self.io.set_status_green(on);
        self.io.set_ble_yellow(on);
        self.io.set_error_red(on);
    }

    fn set_channel(&mut self, channel: LedChannel, on: bool) {
        match channel {
            LedChannel::StatusGreen => self.io.set_status_green(on),
            LedChannel::BleYellow => self.io.set_ble_yellow(on),
            LedChannel::ErrorRed => self.io.set_error_red(on),
            LedChannel::All => self.set_all(on),
        }
    }

    fn set_pattern(
        &mut self,
        channel: LedChannel,
        pattern: LedPattern,
        duration: Option<Duration>,
        now: Instant,
    ) -> Result<(), SystemError> {
        if !self.initialized {
            return Err(SystemError::MemoryAllocationFailed);
        }

        // Stop existing blink schedule (but keep motion green independent).
        self.next_toggle = None;
        self.toggles_done = 0;
        self.toggles_max = None;

        self.current = (channel, pattern);

        match pattern {
            LedPattern::Off => {
                self.set_channel(channel, false);
            }
            LedPattern::On => {
                self.set_channel(channel, true);
                if let Some(dur) = duration {
                    self.next_toggle = Some(now + dur);
                    self.toggles_max = Some(1);
                }
            }
            LedPattern::BlinkSlow => {
                // 500ms toggle => 1s full period.
                self.next_toggle = Some(now + Duration::from_millis(500));
                if let Some(dur) = duration {
                    let toggles = (dur.as_millis() / 500).max(1) as u32;
                    self.toggles_max = Some(toggles);
                }
            }
            LedPattern::BlinkFast => {
                // 250ms toggle => 0.5s full period.
                self.next_toggle = Some(now + Duration::from_millis(250));
                if let Some(dur) = duration {
                    let toggles = (dur.as_millis() / 250).max(1) as u32;
                    self.toggles_max = Some(toggles);
                }
            }
            LedPattern::Pulse => {
                self.set_channel(channel, true);
                self.next_toggle = Some(now + Duration::from_millis(100));
                self.toggles_max = Some(1);
            }
            LedPattern::TripleBlink => {
                // 3 blinks = 6 toggles, 200ms per toggle.
                self.next_toggle = Some(now + Duration::from_millis(200));
                self.toggles_max = Some(6);
            }
            LedPattern::SyncBlinkAll => {
                self.next_toggle = Some(now + Duration::from_millis(500));
                // Continuous unless duration provided.
                if let Some(dur) = duration {
                    let toggles = (dur.as_millis() / 500).max(1) as u32;
                    self.toggles_max = Some(toggles);
                }
            }
        }

        Ok(())
    }

    /// Drive the LED patterns forward.
    pub fn poll(&mut self, now: Instant) {
        // Independent one-shot motion green.
        if let Some(off_at) = self.motion_green_off_at {
            if now >= off_at {
                self.io.set_status_green(false);
                self.motion_green_off_at = None;
            }
        }

        let Some(next) = self.next_toggle else {
            return;
        };
        if now < next {
            return;
        }

        let (channel, pattern) = self.current;

        match pattern {
            LedPattern::On => {
                // One-shot off.
                self.set_channel(channel, false);
            }
            LedPattern::BlinkSlow | LedPattern::BlinkFast | LedPattern::TripleBlink => {
                // Toggle channel.
                // We don't track current level inside io; we simply alternate by toggles_done parity.
                let on = (self.toggles_done % 2) == 0;
                self.set_channel(channel, on);
            }
            LedPattern::SyncBlinkAll => {
                let on = (self.toggles_done % 2) == 0;
                self.set_all(on);
            }
            LedPattern::Pulse => {
                self.set_channel(channel, false);
            }
            LedPattern::Off => {}
        }

        self.toggles_done = self.toggles_done.saturating_add(1);

        if let Some(max) = self.toggles_max {
            if self.toggles_done >= max {
                self.next_toggle = None;
                // Ensure off at end for blink patterns.
                match pattern {
                    LedPattern::BlinkSlow
                    | LedPattern::BlinkFast
                    | LedPattern::TripleBlink
                    | LedPattern::Pulse
                    | LedPattern::On => self.set_channel(channel, false),
                    LedPattern::SyncBlinkAll => self.set_all(false),
                    _ => {}
                }
                return;
            }
        }

        // Schedule next toggle.
        let step = match pattern {
            LedPattern::BlinkSlow | LedPattern::SyncBlinkAll => Duration::from_millis(500),
            LedPattern::BlinkFast => Duration::from_millis(250),
            LedPattern::TripleBlink => Duration::from_millis(200),
            LedPattern::Pulse | LedPattern::On => Duration::from_millis(0),
            LedPattern::Off => Duration::from_millis(0),
        };

        if step.as_millis() > 0 {
            self.next_toggle = Some(now + step);
        } else {
            self.next_toggle = None;
        }
    }

    pub fn into_inner(self) -> L {
        self.io
    }
}
