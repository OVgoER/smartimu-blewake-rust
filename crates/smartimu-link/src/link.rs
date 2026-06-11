//! Link abstraction

use smartimu_core::ConnectionState;

/// Maximum raw frame size carried by the link abstraction.
pub const MAX_LINK_FRAME_LEN: usize = 128;

/// Raw frame received from the link.
#[derive(Debug, Clone, Copy)]
pub struct LinkFrame {
    /// Frame bytes.
    pub data: [u8; MAX_LINK_FRAME_LEN],
    /// Number of valid bytes.
    pub len: usize,
}

impl LinkFrame {
    /// Create a frame from a byte slice.
    pub fn from_slice(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_LINK_FRAME_LEN {
            return None;
        }

        let mut data = [0u8; MAX_LINK_FRAME_LEN];
        data[..bytes.len()].copy_from_slice(bytes);
        Some(Self {
            data,
            len: bytes.len(),
        })
    }

    /// Access valid payload bytes.
    pub fn as_slice(&self) -> &[u8] {
        &self.data[..self.len]
    }
}

/// Link events
#[derive(Debug, Clone, Copy)]
pub enum LinkEvent {
    /// Session opened
    SessionOpened,
    /// Session closed
    SessionClosed,
    /// Link state changed
    StateChanged,
    /// Data received
    DataReceived,
    /// Error occurred
    Error,
}

/// Link state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    /// Disconnected
    Disconnected,
    /// Advertising/Scanning
    Connecting,
    /// Connected
    Connected,
}

impl Default for LinkState {
    fn default() -> Self {
        Self::Disconnected
    }
}

impl From<LinkState> for ConnectionState {
    fn from(state: LinkState) -> Self {
        match state {
            LinkState::Disconnected => ConnectionState::Disconnected,
            LinkState::Connecting => ConnectionState::Connecting,
            LinkState::Connected => ConnectionState::Connected,
        }
    }
}

/// Node link trait - abstract communication channel
pub trait NodeLink {
    /// Start advertising (node side)
    fn start_advertising(&mut self) -> Result<(), LinkError>;

    /// Stop advertising
    fn stop_advertising(&mut self) -> Result<(), LinkError>;

    /// Send message
    fn send(&mut self, message: &[u8]) -> Result<(), LinkError>;

    /// Check if connected
    fn is_connected(&self) -> bool;

    /// Get current state
    fn state(&self) -> LinkState;

    /// Poll for events
    fn poll_event(&mut self) -> Option<LinkEvent>;

    /// Poll for the next received frame.
    fn poll_frame(&mut self) -> Option<LinkFrame>;
}

/// Host link trait - abstract communication channel from the controller side.
pub trait HostLink {
    /// Start scanning / discovery (host side).
    fn start_discovery(&mut self) -> Result<(), LinkError>;

    /// Stop scanning / discovery.
    fn stop_discovery(&mut self) -> Result<(), LinkError>;

    /// Send message to the node.
    fn send(&mut self, message: &[u8]) -> Result<(), LinkError>;

    /// Check if connected.
    fn is_connected(&self) -> bool;

    /// Get current state.
    fn state(&self) -> LinkState;

    /// Poll for events.
    fn poll_event(&mut self) -> Option<LinkEvent>;

    /// Poll for the next received frame.
    fn poll_frame(&mut self) -> Option<LinkFrame>;
}

/// Link error
#[derive(Debug)]
pub struct LinkError {
    pub code: LinkErrorCode,
}

#[derive(Debug)]
pub enum LinkErrorCode {
    NotConnected,
    SendFailed,
    ReceiveFailed,
    HardwareError,
}
