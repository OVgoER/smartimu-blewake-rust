use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};

/// Trait abstracting flash read/write/erase operations.
///
/// This allows `NvsConfigStore` to be generic over flash implementations
/// (real hardware flash, mock for testing, etc.)
pub trait FlashOps {
    fn flash_read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), ()>;
    fn flash_write(&mut self, offset: u32, data: &[u8]) -> Result<(), ()>;
    fn flash_erase(&mut self, from: u32, to: u32) -> Result<(), ()>;
}

/// ESP32-C6 Flash storage driver.
///
/// Wraps `esp_storage::FlashStorage` and implements `FlashOps`
/// for use by upper layers (e.g., NvsConfigStore).
pub struct Esp32c6Flash<'d> {
    flash: esp_storage::FlashStorage<'d>,
}

impl<'d> Esp32c6Flash<'d> {
    pub fn new(flash_peripheral: esp_hal::peripherals::FLASH<'d>) -> Self {
        Self {
            flash: esp_storage::FlashStorage::new(flash_peripheral),
        }
    }
}

impl<'d> FlashOps for Esp32c6Flash<'d> {
    fn flash_read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), ()> {
        self.flash.read(offset, buf).map_err(|_| ())
    }

    fn flash_write(&mut self, offset: u32, data: &[u8]) -> Result<(), ()> {
        self.flash.write(offset, data).map_err(|_| ())
    }

    fn flash_erase(&mut self, from: u32, to: u32) -> Result<(), ()> {
        self.flash.erase(from, to).map_err(|_| ())
    }
}
