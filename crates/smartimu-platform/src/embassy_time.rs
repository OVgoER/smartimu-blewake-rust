//! Embassy-based runtime primitives.

pub use embassy_time::{Duration, Instant};

pub use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex as OsalRawMutex;
pub use embassy_sync::channel::Channel as OsalChannel;

pub async fn delay_ms(ms: u32) {
    embassy_time::Timer::after(Duration::from_millis(ms as u64)).await;
}

pub use embassy_futures::select::Either;
pub use embassy_futures::select::select;
