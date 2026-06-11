//! In-memory simulation link implementations for host and node.

use crate::{HostLink, LinkError, LinkErrorCode, LinkEvent, LinkFrame, LinkState, NodeLink};

/// Host-side simulation link.
pub struct SimHostLink {
    connected: bool,
    discovering: bool,
    pending_event: Option<LinkEvent>,
    pending_frame: Option<LinkFrame>,
    last_tx_len: usize,
}

impl SimHostLink {
    /// Create a new host-side simulation link.
    pub fn new() -> Self {
        Self {
            connected: false,
            discovering: false,
            pending_event: None,
            pending_frame: None,
            last_tx_len: 0,
        }
    }

    /// Simulate connection establishment.
    pub fn simulate_session_opened(&mut self) {
        self.connected = true;
        self.discovering = false;
        self.pending_event = Some(LinkEvent::SessionOpened);
    }

    /// Simulate disconnection.
    pub fn simulate_session_closed(&mut self) {
        self.connected = false;
        self.pending_event = Some(LinkEvent::SessionClosed);
    }

    /// Inject a received frame.
    pub fn simulate_frame(&mut self, payload: &[u8]) {
        self.pending_frame = LinkFrame::from_slice(payload);
        self.pending_event = Some(LinkEvent::DataReceived);
    }

    /// Last transmitted payload length.
    pub fn last_tx_len(&self) -> usize {
        self.last_tx_len
    }
}

impl Default for SimHostLink {
    fn default() -> Self {
        Self::new()
    }
}

impl HostLink for SimHostLink {
    fn start_discovery(&mut self) -> Result<(), LinkError> {
        self.discovering = true;
        self.pending_event = Some(LinkEvent::StateChanged);
        Ok(())
    }

    fn stop_discovery(&mut self) -> Result<(), LinkError> {
        self.discovering = false;
        if !self.connected {
            self.pending_event = Some(LinkEvent::StateChanged);
        }
        Ok(())
    }

    fn send(&mut self, message: &[u8]) -> Result<(), LinkError> {
        if !self.connected {
            return Err(LinkError {
                code: LinkErrorCode::NotConnected,
            });
        }
        self.last_tx_len = message.len();
        Ok(())
    }

    fn is_connected(&self) -> bool {
        self.connected
    }

    fn state(&self) -> LinkState {
        if self.connected {
            LinkState::Connected
        } else if self.discovering {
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

/// Node-side simulation link.
pub struct SimNodeLink {
    connected: bool,
    advertising: bool,
    pending_event: Option<LinkEvent>,
    pending_frame: Option<LinkFrame>,
    last_tx_len: usize,
}

impl SimNodeLink {
    /// Create a new node-side simulation link.
    pub fn new() -> Self {
        Self {
            connected: false,
            advertising: false,
            pending_event: None,
            pending_frame: None,
            last_tx_len: 0,
        }
    }

    /// Simulate connection establishment.
    pub fn simulate_session_opened(&mut self) {
        self.connected = true;
        self.advertising = false;
        self.pending_event = Some(LinkEvent::SessionOpened);
    }

    /// Simulate disconnection.
    pub fn simulate_session_closed(&mut self) {
        self.connected = false;
        self.pending_event = Some(LinkEvent::SessionClosed);
    }

    /// Inject a received frame.
    pub fn simulate_frame(&mut self, payload: &[u8]) {
        self.pending_frame = LinkFrame::from_slice(payload);
        self.pending_event = Some(LinkEvent::DataReceived);
    }

    /// Last transmitted payload length.
    pub fn last_tx_len(&self) -> usize {
        self.last_tx_len
    }
}

impl Default for SimNodeLink {
    fn default() -> Self {
        Self::new()
    }
}

impl NodeLink for SimNodeLink {
    fn start_advertising(&mut self) -> Result<(), LinkError> {
        self.advertising = true;
        self.pending_event = Some(LinkEvent::StateChanged);
        Ok(())
    }

    fn stop_advertising(&mut self) -> Result<(), LinkError> {
        self.advertising = false;
        if !self.connected {
            self.pending_event = Some(LinkEvent::StateChanged);
        }
        Ok(())
    }

    fn send(&mut self, message: &[u8]) -> Result<(), LinkError> {
        if !self.connected {
            return Err(LinkError {
                code: LinkErrorCode::NotConnected,
            });
        }
        self.last_tx_len = message.len();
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
