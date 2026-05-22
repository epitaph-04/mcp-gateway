use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::backend::BackendManager;

const MAX_EVENTS: usize = 100;

#[derive(Debug, Clone, Serialize)]
pub struct HealthEvent {
    pub timestamp: u64,
    pub backend: String,
    pub state: String, // "closed", "open", "half_open"
}

/// Tracks circuit breaker state transitions per backend.
pub struct HealthTimeline {
    events: Mutex<VecDeque<HealthEvent>>,
    last_states: Mutex<HashMap<String, String>>,
}

impl HealthTimeline {
    pub fn new() -> Self {
        Self {
            events: Mutex::new(VecDeque::with_capacity(MAX_EVENTS)),
            last_states: Mutex::new(HashMap::new()),
        }
    }

    pub fn record(&self, backend: &str, state: &str) {
        let mut last = self.last_states.lock().unwrap();
        let changed = last.get(backend).map(|s| s != state).unwrap_or(true);
        if changed {
            last.insert(backend.to_string(), state.to_string());
            drop(last);
            let mut events = self.events.lock().unwrap();
            if events.len() >= MAX_EVENTS {
                events.pop_front();
            }
            events.push_back(HealthEvent {
                timestamp: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
                backend: backend.to_string(),
                state: state.to_string(),
            });
        }
    }

    pub fn get_all(&self) -> Vec<HealthEvent> {
        self.events.lock().unwrap().iter().cloned().collect()
    }

    pub fn get_current_states(&self) -> HashMap<String, String> {
        self.last_states.lock().unwrap().clone()
    }
}

/// Spawn a background task that polls backend states every 10 seconds.
pub fn start_health_polling(
    backend_manager: Arc<BackendManager>,
    timeline: Arc<HealthTimeline>,
    cancel: tokio_util::sync::CancellationToken,
) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(10));
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = interval.tick() => {
                    for entry in backend_manager.backends_iter() {
                        let name = entry.key().clone();
                        let backend = entry.value();
                        let state = backend.circuit_breaker.state().await;
                        let state_str = match state {
                            crate::backend::health::CircuitState::Closed => "closed",
                            crate::backend::health::CircuitState::Open => "open",
                            crate::backend::health::CircuitState::HalfOpen => "half_open",
                        };
                        timeline.record(&name, state_str);
                    }
                }
            }
        }
    });
}
