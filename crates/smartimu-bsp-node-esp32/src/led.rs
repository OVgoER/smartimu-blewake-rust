//! LED implementation

use esp_hal::gpio::{Level, Output, OutputConfig, OutputPin};
use smartimu_core::{DeviceError, NodeState};

/// LED color
#[derive(Debug, Clone, Copy)]
pub enum LedColor {
    /// Green LED
    Green,
    /// Yellow LED
    Yellow,
    /// Red LED
    Red,
}

/// LED state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedState {
    /// LED off
    Off,
    /// LED on
    On,
    /// LED blinking
    Blinking { on_ms: u32, off_ms: u32 },
}

/// ESP32 LED controller
pub struct Esp32Led<'d> {
    green_pin: Option<Output<'d>>,
    yellow_pin: Option<Output<'d>>,
    red_pin: Option<Output<'d>>,
    green: LedState,
    yellow: LedState,
    red: LedState,
    pattern_started_ms: u32,
}

impl<'d> Esp32Led<'d> {
    /// Create a hardware LED controller.
    ///
    /// The LEDs are driven active-high: `On` sets the GPIO high.
    pub fn new(
        green: impl OutputPin + 'd,
        yellow: impl OutputPin + 'd,
        red: impl OutputPin + 'd,
    ) -> Self {
        let mut this = Self {
            green_pin: Some(Output::new(green, Level::Low, OutputConfig::default())),
            yellow_pin: Some(Output::new(yellow, Level::Low, OutputConfig::default())),
            red_pin: Some(Output::new(red, Level::Low, OutputConfig::default())),
            green: LedState::Off,
            yellow: LedState::Off,
            red: LedState::Off,
            pattern_started_ms: 0,
        };
        let _ = this.tick(0);
        this
    }

    /// Create a no-op LED controller for boards without the mapped LEDs.
    pub fn new_noop() -> Self {
        Self {
            green_pin: None,
            yellow_pin: None,
            red_pin: None,
            green: LedState::Off,
            yellow: LedState::Off,
            red: LedState::Off,
            pattern_started_ms: 0,
        }
    }

    /// Set LED state
    pub fn set(&mut self, color: LedColor, state: LedState) -> Result<(), DeviceError> {
        self.set_at(color, state, 0)
    }

    /// Set LED state and restart the blink phase from `now_ms`.
    pub fn set_at(
        &mut self,
        color: LedColor,
        state: LedState,
        now_ms: u32,
    ) -> Result<(), DeviceError> {
        match color {
            LedColor::Green => self.green = state,
            LedColor::Yellow => self.yellow = state,
            LedColor::Red => self.red = state,
        }
        self.pattern_started_ms = now_ms;
        self.tick(now_ms)?;
        Ok(())
    }

    /// Update hardware GPIO levels for blinking LEDs.
    pub fn tick(&mut self, now_ms: u32) -> Result<(), DeviceError> {
        let elapsed_ms = now_ms.wrapping_sub(self.pattern_started_ms);
        Self::drive_pin(&mut self.green_pin, self.green, elapsed_ms);
        Self::drive_pin(&mut self.yellow_pin, self.yellow, elapsed_ms);
        Self::drive_pin(&mut self.red_pin, self.red, elapsed_ms);
        Ok(())
    }

    /// Show init success pattern
    pub fn show_init_success(&mut self) -> Result<(), DeviceError> {
        self.set_states(
            LedState::Blinking {
                on_ms: 100,
                off_ms: 100,
            },
            LedState::Off,
            LedState::Off,
            0,
        )
    }

    /// Show error pattern
    pub fn show_error(&mut self) -> Result<(), DeviceError> {
        self.set_states(
            LedState::Off,
            LedState::Off,
            LedState::Blinking {
                on_ms: 200,
                off_ms: 200,
            },
            0,
        )
    }

    /// Show deep sleep state
    pub fn show_deep_sleep(&mut self) -> Result<(), DeviceError> {
        self.set_states(LedState::Off, LedState::Off, LedState::Off, 0)
    }

    /// Show the LED pattern for a node state.
    pub fn show_node_state(&mut self, state: NodeState, now_ms: u32) -> Result<(), DeviceError> {
        match state {
            NodeState::DeepSleep => {
                self.set_states(LedState::Off, LedState::Off, LedState::Off, now_ms)
            }
            NodeState::Waking => self.set_states(
                LedState::Off,
                LedState::Blinking {
                    on_ms: 100,
                    off_ms: 100,
                },
                LedState::Off,
                now_ms,
            ),
            NodeState::LinkStandby => self.set_states(
                LedState::Off,
                LedState::Blinking {
                    on_ms: 200,
                    off_ms: 800,
                },
                LedState::Off,
                now_ms,
            ),
            NodeState::Reporting => {
                self.set_states(LedState::On, LedState::Off, LedState::Off, now_ms)
            }
            NodeState::ApplyingConfig => self.set_states(
                LedState::Blinking {
                    on_ms: 100,
                    off_ms: 100,
                },
                LedState::Blinking {
                    on_ms: 100,
                    off_ms: 100,
                },
                LedState::Off,
                now_ms,
            ),
            NodeState::Fault => self.set_states(
                LedState::Off,
                LedState::Off,
                LedState::Blinking {
                    on_ms: 200,
                    off_ms: 200,
                },
                now_ms,
            ),
        }
    }

    /// Get cached state for tests or orchestration wiring.
    pub fn state(&self, color: LedColor) -> LedState {
        match color {
            LedColor::Green => self.green,
            LedColor::Yellow => self.yellow,
            LedColor::Red => self.red,
        }
    }

    fn set_states(
        &mut self,
        green: LedState,
        yellow: LedState,
        red: LedState,
        now_ms: u32,
    ) -> Result<(), DeviceError> {
        self.green = green;
        self.yellow = yellow;
        self.red = red;
        self.pattern_started_ms = now_ms;
        self.tick(now_ms)
    }

    fn drive_pin(pin: &mut Option<Output<'d>>, state: LedState, elapsed_ms: u32) {
        let Some(pin) = pin.as_mut() else {
            return;
        };

        pin.set_level(Self::level_for_state(state, elapsed_ms));
    }

    fn level_for_state(state: LedState, elapsed_ms: u32) -> Level {
        match state {
            LedState::Off => Level::Low,
            LedState::On => Level::High,
            LedState::Blinking { on_ms, off_ms } => {
                if on_ms == 0 {
                    return Level::Low;
                }

                if off_ms == 0 {
                    return Level::High;
                }

                let period_ms = on_ms.saturating_add(off_ms);
                if period_ms == 0 || elapsed_ms % period_ms < on_ms {
                    Level::High
                } else {
                    Level::Low
                }
            }
        }
    }
}

/// Default implementation
impl Default for Esp32Led<'_> {
    fn default() -> Self {
        Self::new_noop()
    }
}
