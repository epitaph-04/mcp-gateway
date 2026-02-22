use std::collections::VecDeque;
use std::sync::Mutex;

use serde::Serialize;
use tokio::sync::broadcast;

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
/// Pushing an event also sends a notification on the broadcast channel so that
/// SSE subscribers can be woken up immediately.
pub struct AuditBuffer {
    events: Mutex<VecDeque<AuditEvent>>,
    capacity: usize,
    /// Sending half kept here so `push` can notify SSE clients.
    notify_tx: broadcast::Sender<()>,
}

impl AuditBuffer {
    /// Create a new AuditBuffer with the given capacity.
    /// Returns the buffer and the broadcast sender so callers can subscribe.
    pub fn new(capacity: usize) -> (Self, broadcast::Sender<()>) {
        let (tx, _) = broadcast::channel(64);
        let buf = Self {
            events: Mutex::new(VecDeque::with_capacity(capacity)),
            capacity,
            notify_tx: tx.clone(),
        };
        (buf, tx)
    }

    /// Push a new event. Drops the oldest event if at capacity and wakes SSE clients.
    pub fn push(&self, event: AuditEvent) {
        {
            let mut events = self.events.lock().unwrap();
            if events.len() >= self.capacity {
                events.pop_back();
            }
            events.push_front(event);
        }
        // Ignore send errors — no subscribers is fine.
        let _ = self.notify_tx.send(());
    }

    /// Return the last `n` events (most recent first).
    pub fn recent(&self, n: usize) -> Vec<AuditEvent> {
        let events = self.events.lock().unwrap();
        events.iter().take(n).cloned().collect()
    }
}
