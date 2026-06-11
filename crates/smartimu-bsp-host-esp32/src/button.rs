//! Power button abstraction for host boards.

use esp_hal::gpio::{Input, InputConfig, InputPin, Pull};

/// Host power button backed by a GPIO input.
pub struct PowerButton<'d> {
    pin: Input<'d>,
}

impl<'d> PowerButton<'d> {
    /// Create a new button input using a pull-up configuration.
    pub fn new(pin: impl InputPin + 'd) -> Self {
        Self {
            pin: Input::new(pin, InputConfig::default().with_pull(Pull::Up)),
        }
    }

    /// Whether button is currently pressed.
    /// Assumes active-low wiring.
    pub fn is_pressed(&self) -> bool {
        self.pin.is_low()
    }
}
