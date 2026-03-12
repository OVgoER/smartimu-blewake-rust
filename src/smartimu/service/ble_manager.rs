use crate::smartimu::osal::{Duration, Instant};

use crate::smartimu::config::SystemConfig;
use crate::smartimu::driver::BleControl;
use crate::smartimu::types::{SystemError, SystemState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvertisingPhase {
    pub duration_ms: u32,
    pub interval_ms: u32,
}

/// BLE manager logic migrated from the C scheduling approach.
///
/// Concrete BLE stack (trouble-host/NimBLE/etc.) is abstracted behind `BleControl`.
pub struct BleManager<B: BleControl> {
    ble: B,

    phase_index: usize,
    phase_deadline: Option<Instant>,

    advertising: bool,
}

impl<B: BleControl> BleManager<B> {
    pub fn new(ble: B) -> Self {
        Self {
            ble,
            phase_index: 0,
            phase_deadline: None,
            advertising: false,
        }
    }

    pub async fn is_connected(&mut self) -> Result<bool, SystemError> {
        self.ble.is_connected().await
    }

    pub async fn stop_all(&mut self) -> Result<(), SystemError> {
        self.phase_deadline = None;
        self.phase_index = 0;
        if self.advertising {
            self.ble.stop_advertising().await?;
            self.advertising = false;
        }
        Ok(())
    }

    fn phases_from_config(config: &SystemConfig) -> [AdvertisingPhase; 4] {
        [
            AdvertisingPhase {
                duration_ms: config.advertising_durations_ms[0],
                interval_ms: config.advertising_intervals_ms[0],
            },
            AdvertisingPhase {
                duration_ms: config.advertising_durations_ms[1],
                interval_ms: config.advertising_intervals_ms[1],
            },
            AdvertisingPhase {
                duration_ms: config.advertising_durations_ms[2],
                interval_ms: config.advertising_intervals_ms[2],
            },
            AdvertisingPhase {
                duration_ms: config.advertising_durations_ms[3],
                interval_ms: config.advertising_intervals_ms[3],
            },
        ]
    }

    pub async fn start_advertising(
        &mut self,
        config: &SystemConfig,
        now: Instant,
    ) -> Result<(), SystemError> {
        let phases = Self::phases_from_config(config);
        self.phase_index = 0;
        self.phase_deadline = Some(now + Duration::from_millis(phases[0].duration_ms as u64));
        self.ble.start_advertising(phases[0].interval_ms).await?;
        self.advertising = true;
        Ok(())
    }

    /// Call this periodically (e.g. every 100-500ms) while in ACTIVE.
    pub async fn poll(
        &mut self,
        state: SystemState,
        config: &SystemConfig,
        now: Instant,
    ) -> Result<(), SystemError> {
        if state != SystemState::Active {
            // Not active: ensure advertising is off.
            return self.stop_all().await;
        }

        // In ACTIVE: advertise unless connected.
        if self.ble.is_connected().await? {
            return self.stop_all().await;
        }

        if !self.advertising {
            return self.start_advertising(config, now).await;
        }

        // Phase advancement.
        let Some(deadline) = self.phase_deadline else {
            return Ok(());
        };

        if now < deadline {
            return Ok(());
        }

        let phases = Self::phases_from_config(config);
        self.phase_index = (self.phase_index + 1).min(3);
        let phase = phases[self.phase_index];
        self.phase_deadline = Some(now + Duration::from_millis(phase.duration_ms as u64));
        self.ble.start_advertising(phase.interval_ms).await?;
        Ok(())
    }

    pub fn into_inner(self) -> B {
        self.ble
    }
}
