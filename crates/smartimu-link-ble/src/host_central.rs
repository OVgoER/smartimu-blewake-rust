//! BLE host-side central link implementation

use smartimu_link::{HostLink, LinkError, LinkErrorCode, LinkEvent, LinkFrame, LinkState};

/// BLE host link (central role)
///
/// Implements the host side of the BLE link:
/// - Scanning for node devices
/// - Connection establishment
/// - GATT client for receiving telemetry
/// - Command transmission to node
pub struct BleHostLink {
    connected: bool,
    scanning: bool,
    pending_event: Option<LinkEvent>,
    pending_frame: Option<LinkFrame>,
    last_tx_len: usize,
}

impl BleHostLink {
    /// Create new BLE host link
    pub fn new() -> Self {
        Self {
            connected: false,
            scanning: false,
            pending_event: None,
            pending_frame: None,
            last_tx_len: 0,
        }
    }

    /// Check if connected to a node
    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Check if scanning
    pub fn is_scanning(&self) -> bool {
        self.scanning
    }

    /// Start scanning for nodes
    pub fn start_scanning(&mut self) {
        self.scanning = true;
        self.pending_event = Some(LinkEvent::StateChanged);
    }

    /// Stop scanning
    pub fn stop_scanning(&mut self) {
        self.scanning = false;
        if !self.connected {
            self.pending_event = Some(LinkEvent::StateChanged);
        }
    }

    /// Simulate discovering and connecting to a node.
    pub fn simulate_session_opened(&mut self) {
        self.connected = true;
        self.scanning = false;
        self.pending_event = Some(LinkEvent::SessionOpened);
    }

    /// Simulate node disconnect.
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

impl Default for BleHostLink {
    fn default() -> Self {
        Self::new()
    }
}

impl HostLink for BleHostLink {
    fn start_discovery(&mut self) -> Result<(), LinkError> {
        BleHostLink::start_scanning(self);
        Ok(())
    }

    fn stop_discovery(&mut self) -> Result<(), LinkError> {
        BleHostLink::stop_scanning(self);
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
        } else if self.scanning {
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
