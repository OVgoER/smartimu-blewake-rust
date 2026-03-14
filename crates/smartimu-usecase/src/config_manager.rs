use smartimu_domain::SystemError;
use smartimu_params::SystemConfig;
use smartimu_ports::ConfigStore;

/// Simple in-memory store (useful for unit tests).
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
            cfg.validate().map_err(|_| SystemError::ConfigInvalid)?;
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
        cfg.validate().map_err(|_| SystemError::ConfigInvalid)?;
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
