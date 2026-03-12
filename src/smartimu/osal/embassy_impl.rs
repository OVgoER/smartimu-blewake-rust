//! Embassy-based OSAL implementation.
//!
//! When switching to a different runtime (bare-metal, FreeRTOS), replace this
//! file with an equivalent implementation exposing the same public API.

// Time primitives
pub use embassy_time::{Duration, Instant};

// Synchronization primitives
pub use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex as OsalRawMutex;
pub use embassy_sync::channel::Channel as OsalChannel;

/// Async delay for the specified number of milliseconds.
pub async fn delay_ms(ms: u32) {
    embassy_time::Timer::after(Duration::from_millis(ms as u64)).await;
}

/// Concurrently execute two futures, returning the result of whichever completes first.
pub use embassy_futures::select::select;
pub use embassy_futures::select::Either;
