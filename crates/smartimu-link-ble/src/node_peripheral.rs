//! BLE node-side peripheral link implementation

use smartimu_link::{LinkError, LinkErrorCode, LinkEvent, LinkFrame, LinkState, NodeLink};

/// BLE node link (peripheral role)
///
/// Implements the node side of the BLE link:
/// - GATT server with IMU telemetry characteristic
/// - Advertising management
/// - Connection handling
/// - Telemetry data transmission
pub struct BleNodeLink {
    connected: bool,
    advertising: bool,
    pending_event: Option<LinkEvent>,
    pending_frame: Option<LinkFrame>,
    last_tx_len: usize,
}

impl BleNodeLink {
    /// Create new BLE node link
    pub fn new() -> Self {
        Self {
            connected: false,
            advertising: false,
            pending_event: None,
            pending_frame: None,
            last_tx_len: 0,
        }
    }

    /// Check if connected
    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Check if advertising
    pub fn is_advertising(&self) -> bool {
        self.advertising
    }

    /// Start advertising
    pub fn start_advertising(&mut self) {
        self.advertising = true;
        self.pending_event = Some(LinkEvent::StateChanged);
    }

    /// Stop advertising
    pub fn stop_advertising(&mut self) {
        self.advertising = false;
        if !self.connected {
            self.pending_event = Some(LinkEvent::StateChanged);
        }
    }

    /// Simulate a host connection in tests / skeleton integrations.
    pub fn simulate_session_opened(&mut self) {
        self.connected = true;
        self.advertising = false;
        self.pending_event = Some(LinkEvent::SessionOpened);
    }

    /// Simulate a host disconnect in tests / skeleton integrations.
    pub fn simulate_session_closed(&mut self) {
        self.connected = false;
        self.pending_event = Some(LinkEvent::SessionClosed);
    }

    /// Simulate an inbound frame.
    pub fn simulate_frame(&mut self, payload: &[u8]) {
        self.pending_frame = LinkFrame::from_slice(payload);
        self.pending_event = Some(LinkEvent::DataReceived);
    }

    /// Get length of the last transmitted frame.
    pub fn last_tx_len(&self) -> usize {
        self.last_tx_len
    }
}

impl Default for BleNodeLink {
    fn default() -> Self {
        Self::new()
    }
}

impl NodeLink for BleNodeLink {
    fn start_advertising(&mut self) -> Result<(), LinkError> {
        BleNodeLink::start_advertising(self);
        Ok(())
    }

    fn stop_advertising(&mut self) -> Result<(), LinkError> {
        BleNodeLink::stop_advertising(self);
        Ok(())
    }

    fn send(&mut self, message: &[u8]) -> Result<(), LinkError> {
        if !self.connected {
            return Err(LinkError {
                code: LinkErrorCode::NotConnected,
            });
        }

        self.last_tx_len = message.len();
        self.pending_event = Some(LinkEvent::DataReceived);
        Ok(())
    }

    fn is_connected(&self) -> bool {
        self.connected
    }

    fn state(&self) -> LinkState {
        if self.connected {
            LinkState::Connected
        } else if self.advertising {
            LinkState::Connecting
        } else {
            LinkState::Disconnected
        }
    }

    fn poll_event(&mut self) -> Option<LinkEvent> {
        self.pending_event.take()
    }

    fn poll_frame(&mut self) -> Option<LinkFrame> {
        self.pending_frame.take()
    }
}
