use smartimu_domain::SystemError;
use smartimu_params::SystemConfig;
use smartimu_ports::{ConfigStore, FlashOps};

/// Flash-backed persistent configuration store.
pub struct NvsConfigStore<F> {
    flash: F,
    base_offset: u32,
    sector_size: u32,
    active_slot: u8,
}

const NVS_MAGIC: [u8; 4] = [0x53, 0x4D, 0x49, 0x55];

impl<F> NvsConfigStore<F> {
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
    F: FlashOps,
{
    fn load(&mut self) -> Result<Option<SystemConfig>, SystemError> {
        let cfg_size = core::mem::size_of::<SystemConfig>();
        let record_size = NVS_MAGIC.len() + cfg_size;
        let mut buf = [0u8; 4 + 128];

        let mut best: Option<SystemConfig> = None;

        for slot in 0..2u8 {
            let offset = self.slot_offset(slot);
            if self
                .flash
                .flash_read(offset, &mut buf[..record_size])
                .is_err()
            {
                continue;
            }

            if buf[..4] != NVS_MAGIC {
                continue;
            }

            let cfg = unsafe {
                core::ptr::read_unaligned(buf[4..4 + cfg_size].as_ptr() as *const SystemConfig)
            };

            if cfg.validate().is_err() {
                continue;
            }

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

        let write_slot = 1 - self.active_slot;
        let offset = self.slot_offset(write_slot);

        self.flash
            .flash_erase(offset, offset + self.sector_size)
            .map_err(|_| SystemError::NvsInitFailed)?;

        let mut buf = [0u8; 4 + 128];
        buf[..4].copy_from_slice(&NVS_MAGIC);
        let config_bytes = unsafe {
            core::slice::from_raw_parts((config as *const SystemConfig).cast::<u8>(), cfg_size)
        };
        buf[4..4 + cfg_size].copy_from_slice(config_bytes);

        self.flash
            .flash_write(offset, &buf[..record_size])
            .map_err(|_| SystemError::NvsInitFailed)?;

        self.active_slot = write_slot;
        Ok(())
    }

    fn erase(&mut self) -> Result<(), SystemError> {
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
