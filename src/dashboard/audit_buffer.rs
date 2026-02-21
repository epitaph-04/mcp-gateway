use std::collections::VecDeque;
use std::sync::Mutex;

use serde::Serialize;

/// A single audit event captured for dashboard display.
#[derive(Debug, Clone, Serialize)]
pub struct AuditEvent {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub event_type: String,
    pub subject: String,
    pub target: String,
    pub backend: String,
    pub success: Option<bool>,
}

/// Thread-safe bounded ring buffer for recent audit events.
pub struct AuditBuffer {
    events: Mutex<VecDeque<AuditEvent>>,
    capacity: usize,
}

impl AuditBuffer {
    /// Create a new AuditBuffer with the given capacity.
    pub fn new(capacity: usize) -> Self {
        Self {
            events: Mutex::new(VecDeque::with_capacity(capacity)),
            capacity,
        }
    }

    /// Push a new event. Drops the oldest event if at capacity.
    pub fn push(&self, event: AuditEvent) {
        let mut events = self.events.lock().unwrap();
        if events.len() >= self.capacity {
            events.pop_back();
        }
        events.push_front(event);
    }

    /// Return the last `n` events (most recent first).
    pub fn recent(&self, n: usize) -> Vec<AuditEvent> {
        let events = self.events.lock().unwrap();
        events.iter().take(n).cloned().collect()
    }
}

impl Default for AuditBuffer {
    fn default() -> Self {
        Self::new(1000)
    }
}
