use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::RwLock;

/// Circuit breaker states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed,
    Open,
    HalfOpen,
}

/// Circuit breaker that tracks backend health and prevents sending requests
/// to unhealthy backends.
#[derive(Debug)]
pub struct CircuitBreaker {
    failure_count: AtomicU32,
    failure_threshold: u32,
    recovery_timeout: Duration,
    state: RwLock<CircuitState>,
    last_failure_time: RwLock<Option<Instant>>,
}

impl CircuitBreaker {
    pub fn new(failure_threshold: u32, recovery_timeout: Duration) -> Self {
        Self {
            failure_count: AtomicU32::new(0),
            failure_threshold,
            recovery_timeout,
            state: RwLock::new(CircuitState::Closed),
            last_failure_time: RwLock::new(None),
        }
    }

    /// Check if requests are allowed through the circuit breaker.
    pub async fn is_allowed(&self) -> bool {
        let state = *self.state.read().await;
        match state {
            CircuitState::Closed => true,
            CircuitState::HalfOpen => true, // Allow probe requests
            CircuitState::Open => {
                // Check if recovery timeout has elapsed
                let last_failure = self.last_failure_time.read().await;
                if let Some(last) = *last_failure {
                    if last.elapsed() >= self.recovery_timeout {
                        // Transition to half-open
                        drop(last_failure);
                        *self.state.write().await = CircuitState::HalfOpen;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
        }
    }

    /// Record a successful request.
    pub async fn record_success(&self) {
        self.failure_count.store(0, Ordering::Relaxed);
        *self.state.write().await = CircuitState::Closed;
    }

    /// Record a failed request.
    pub async fn record_failure(&self) {
        let count = self.failure_count.fetch_add(1, Ordering::Relaxed) + 1;
        *self.last_failure_time.write().await = Some(Instant::now());

        if count >= self.failure_threshold {
            *self.state.write().await = CircuitState::Open;
        }
    }

    /// Get the current circuit breaker state.
    pub async fn state(&self) -> CircuitState {
        // Re-evaluate state based on timing
        let current = *self.state.read().await;
        if current == CircuitState::Open {
            let last_failure = self.last_failure_time.read().await;
            if let Some(last) = *last_failure {
                if last.elapsed() >= self.recovery_timeout {
                    drop(last_failure);
                    *self.state.write().await = CircuitState::HalfOpen;
                    return CircuitState::HalfOpen;
                }
            }
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_circuit_breaker_transitions() {
        let cb = CircuitBreaker::new(3, Duration::from_millis(100));

        // Starts closed
        assert_eq!(cb.state().await, CircuitState::Closed);
        assert!(cb.is_allowed().await);

        // Record failures up to threshold
        cb.record_failure().await;
        cb.record_failure().await;
        assert_eq!(cb.state().await, CircuitState::Closed);

        // Third failure trips the breaker
        cb.record_failure().await;
        assert_eq!(cb.state().await, CircuitState::Open);
        assert!(!cb.is_allowed().await);

        // After recovery timeout, should transition to half-open
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(cb.is_allowed().await);
        assert_eq!(cb.state().await, CircuitState::HalfOpen);

        // Success resets to closed
        cb.record_success().await;
        assert_eq!(cb.state().await, CircuitState::Closed);
    }
}
