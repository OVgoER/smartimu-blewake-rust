//! Host flash storage implementation.

use core::cell::RefCell;

use critical_section::Mutex;
use smartimu_profile::{FlashAccess, StoreError};

use crate::{CONFIG_PARTITION_ADDRESS, CONFIG_PARTITION_SIZE};

static FLASH_STORAGE: Mutex<RefCell<[u8; CONFIG_PARTITION_SIZE as usize]>> =
    Mutex::new(RefCell::new([0xFF; CONFIG_PARTITION_SIZE as usize]));

/// Minimal host flash wrapper.
pub struct Esp32HostFlash;

impl Esp32HostFlash {
    /// Create new host flash instance.
    pub fn new() -> Self {
        Self
    }

    fn map_range(&self, offset: u32, len: usize) -> Option<(usize, usize)> {
        let start = offset.checked_sub(CONFIG_PARTITION_ADDRESS)? as usize;
        let end = start.checked_add(len)?;
        if end > CONFIG_PARTITION_SIZE as usize {
            return None;
        }
        Some((start, end))
    }
}

impl FlashAccess for Esp32HostFlash {
    fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), StoreError> {
        let (start, end) = self
            .map_range(offset, buf.len())
            .ok_or(StoreError::ReadFailed)?;
        critical_section::with(|cs| {
            let storage = FLASH_STORAGE.borrow(cs).borrow();
            buf.copy_from_slice(&storage[start..end]);
        });
        Ok(())
    }

    fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), StoreError> {
        let (start, end) = self
            .map_range(offset, data.len())
            .ok_or(StoreError::WriteFailed)?;
        critical_section::with(|cs| {
            let mut storage = FLASH_STORAGE.borrow(cs).borrow_mut();
            storage[start..end].copy_from_slice(data);
        });
        Ok(())
    }

    fn erase(&mut self, from: u32, to: u32) -> Result<(), StoreError> {
        if to < from {
            return Err(StoreError::EraseFailed);
        }
        let len = (to - from) as usize;
        let (start, end) = self.map_range(from, len).ok_or(StoreError::EraseFailed)?;
        critical_section::with(|cs| {
            let mut storage = FLASH_STORAGE.borrow(cs).borrow_mut();
            for byte in &mut storage[start..end] {
                *byte = 0xFF;
            }
        });
        Ok(())
    }
}

impl Default for Esp32HostFlash {
    fn default() -> Self {
        Self::new()
    }
}
