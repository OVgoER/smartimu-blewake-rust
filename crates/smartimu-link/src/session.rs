//! Session management

/// Session state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    /// No session
    None,
    /// Session opening
    Opening,
    /// Session active
    Active,
    /// Session closing
    Closing,
}

/// Session manager
pub struct SessionManager {
    state: SessionState,
    session_id: Option<u32>,
    last_activity_ms: u64,
}

impl SessionManager {
    /// Create new manager
    pub fn new() -> Self {
        Self {
            state: SessionState::None,
            session_id: None,
            last_activity_ms: 0,
        }
    }

    /// Open session
    pub fn open_session(&mut self, session_id: u32, now_ms: u64) {
        self.state = SessionState::Active;
        self.session_id = Some(session_id);
        self.last_activity_ms = now_ms;
    }

    /// Close session
    pub fn close_session(&mut self) {
        self.state = SessionState::None;
        self.session_id = None;
    }

    /// Update activity timestamp
    pub fn update_activity(&mut self, now_ms: u64) {
        self.last_activity_ms = now_ms;
    }

    /// Check if session is active
    pub fn is_active(&self) -> bool {
        self.state == SessionState::Active
    }

    /// Get session ID
    pub fn session_id(&self) -> Option<u32> {
        self.session_id
    }

    /// Get state
    pub fn state(&self) -> SessionState {
        self.state
    }

    /// Check for timeout
    pub fn is_timeout(&self, now_ms: u64, timeout_ms: u64) -> bool {
        if self.state != SessionState::Active {
            return false;
        }
        now_ms - self.last_activity_ms > timeout_ms
    }
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}
