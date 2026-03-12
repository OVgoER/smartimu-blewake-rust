use crate::smartimu::config::SystemConfig;
use crate::smartimu::types::SystemError;

/// Storage backend for configuration.
///
/// In ESP-IDF C this was NVS. Here we keep it pluggable so you can back it with
/// NVS/flash later (e.g. via an ESP storage crate).
pub trait ConfigStore {
    fn load(&mut self) -> Result<Option<SystemConfig>, SystemError>;
    fn save(&mut self, config: &SystemConfig) -> Result<(), SystemError>;
    fn erase(&mut self) -> Result<(), SystemError>;
}

/// Simple in-memory store (useful while migrating and for unit tests).
pub struct InMemoryConfigStore {
    value: Option<SystemConfig>,
}

impl InMemoryConfigStore {
    pub const fn new() -> Self {
        Self { value: None }
    }
}

impl ConfigStore for InMemoryConfigStore {
    fn load(&mut self) -> Result<Option<SystemConfig>, SystemError> {
        Ok(self.value)
    }

    fn save(&mut self, config: &SystemConfig) -> Result<(), SystemError> {
        self.value = Some(*config);
        Ok(())
    }

    fn erase(&mut self) -> Result<(), SystemError> {
        self.value = None;
        Ok(())
    }
}

/// Flash-backed persistent configuration store.
///
/// Uses a dual-slot scheme for basic wear-leveling:
/// - Slot 0: `base_offset .. base_offset + sector_size`
/// - Slot 1: `base_offset + sector_size .. base_offset + 2*sector_size`
///
/// Each write alternates between slots. On read, the slot with a valid
/// checksum is used. If both are valid, slot with the higher `config_version` wins.
pub struct NvsConfigStore<F> {
    flash: F,
    base_offset: u32,
    sector_size: u32,
    /// Which slot was last written (0 or 1). Toggled on each save.
    active_slot: u8,
}

/// Magic bytes written before config data to distinguish from erased flash (0xFF).
const NVS_MAGIC: [u8; 4] = [0x53, 0x4D, 0x49, 0x55]; // "SMIU"

impl<F> NvsConfigStore<F> {
    /// Create a new NVS config store.
    ///
    /// `base_offset`: start address of the 2-sector flash region (must be sector-aligned).
    /// `sector_size`: flash erase sector size in bytes (typically 4096).
    pub fn new(flash: F, base_offset: u32, sector_size: u32) -> Self {
        Self {
            flash,
            base_offset,
            sector_size,
            active_slot: 0,
        }
    }

    fn slot_offset(&self, slot: u8) -> u32 {
        self.base_offset + (slot as u32) * self.sector_size
    }
}

impl<F> ConfigStore for NvsConfigStore<F>
where
    F: crate::smartimu::driver::esp32c6_flash::FlashOps,
{
    fn load(&mut self) -> Result<Option<SystemConfig>, SystemError> {
        let cfg_size = core::mem::size_of::<SystemConfig>();
        let record_size = NVS_MAGIC.len() + cfg_size;
        let mut buf = [0u8; 4 + 128]; // 4 magic + up to 128 bytes config (enough)

        // Try both slots, pick the one with valid magic + checksum.
        let mut best: Option<SystemConfig> = None;

        for slot in 0..2u8 {
            let offset = self.slot_offset(slot);
            if self.flash.flash_read(offset, &mut buf[..record_size]).is_err() {
                continue;
            }

            // Check magic bytes
            if buf[..4] != NVS_MAGIC {
                continue;
            }

            // Deserialize config from raw bytes
            let cfg = unsafe {
                core::ptr::read_unaligned(buf[4..4 + cfg_size].as_ptr() as *const SystemConfig)
            };

            // Validate checksum
            if cfg.validate().is_err() {
                continue;
            }

            // Pick the slot with higher config_version, or any valid one
            match &best {
                Some(existing) if existing.config_version >= cfg.config_version => {}
                _ => {
                    self.active_slot = slot;
                    best = Some(cfg);
                }
            }
        }

        Ok(best)
    }

    fn save(&mut self, config: &SystemConfig) -> Result<(), SystemError> {
        let cfg_size = core::mem::size_of::<SystemConfig>();
        let record_size = NVS_MAGIC.len() + cfg_size;

        // Write to the alternate slot
        let write_slot = 1 - self.active_slot;
        let offset = self.slot_offset(write_slot);

        // Erase the target sector first
        self.flash
            .flash_erase(offset, offset + self.sector_size)
            .map_err(|_| SystemError::NvsInitFailed)?;

        // Build the record: [magic(4)] [config bytes]
        let mut buf = [0u8; 4 + 128];
        buf[..4].copy_from_slice(&NVS_MAGIC);
        let config_bytes = unsafe {
            core::slice::from_raw_parts(
                (config as *const SystemConfig).cast::<u8>(),
                cfg_size,
            )
        };
        buf[4..4 + cfg_size].copy_from_slice(config_bytes);

        // Write the record
        self.flash
            .flash_write(offset, &buf[..record_size])
            .map_err(|_| SystemError::NvsInitFailed)?;

        self.active_slot = write_slot;
        Ok(())
    }

    fn erase(&mut self) -> Result<(), SystemError> {
        // Erase both slots
        for slot in 0..2u8 {
            let offset = self.slot_offset(slot);
            self.flash
                .flash_erase(offset, offset + self.sector_size)
                .map_err(|_| SystemError::NvsInitFailed)?;
        }
        self.active_slot = 0;
        Ok(())
    }
}

pub struct ConfigManager<S: ConfigStore> {
    store: S,
    current: SystemConfig,
    initialized: bool,
}

impl<S: ConfigStore> ConfigManager<S> {
    pub fn new(store: S) -> Self {
        Self {
            store,
            current: SystemConfig::defaults(),
            initialized: false,
        }
    }

    pub fn init(&mut self) -> Result<(), SystemError> {
        if self.initialized {
            return Ok(());
        }

        if let Some(cfg) = self.store.load()? {
            let cfg = cfg.with_recalculated_checksum();
            cfg.validate()?;
            self.current = cfg;
        } else {
            self.current = SystemConfig::defaults();
            self.store.save(&self.current)?;
        }

        self.initialized = true;
        Ok(())
    }

    pub fn get(&self) -> &SystemConfig {
        &self.current
    }

    pub fn update(&mut self, new_cfg: SystemConfig) -> Result<(), SystemError> {
        if !self.initialized {
            return Err(SystemError::NvsInitFailed);
        }

        let cfg = new_cfg.with_recalculated_checksum();
        cfg.validate()?;
        self.current = cfg;
        self.store.save(&self.current)?;
        Ok(())
    }

    pub fn reset_to_defaults(&mut self) -> Result<(), SystemError> {
        if !self.initialized {
            return Err(SystemError::NvsInitFailed);
        }
        self.store.erase()?;
        self.current = SystemConfig::defaults();
        self.store.save(&self.current)?;
        Ok(())
    }
}
