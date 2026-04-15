use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use dashmap::DashMap;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

use crate::error::GatewayError;

/// Tracks per-tenant usage quotas with periodic reset.
pub struct QuotaTracker {
    /// tenant_id -> call count in current hourly window.
    hourly: DashMap<String, AtomicU64>,
    /// tenant_id -> call count in current daily window.
    daily: DashMap<String, AtomicU64>,
    hourly_reset: RwLock<Instant>,
    daily_reset: RwLock<Instant>,
}

impl QuotaTracker {
    pub fn new() -> Self {
        Self {
            hourly: DashMap::new(),
            daily: DashMap::new(),
            hourly_reset: RwLock::new(Instant::now()),
            daily_reset: RwLock::new(Instant::now()),
        }
    }

    /// Check and increment the quota for a tenant.
    pub async fn check_and_increment(
        &self,
        tenant_id: &str,
        max_per_hour: Option<u64>,
        max_per_day: Option<u64>,
    ) -> Result<(), GatewayError> {
        // Check hourly
        if let Some(limit) = max_per_hour {
            let reset = self.hourly_reset.read().await;
            if reset.elapsed() >= Duration::from_secs(3600) {
                drop(reset);
                let mut w = self.hourly_reset.write().await;
                if w.elapsed() >= Duration::from_secs(3600) {
                    self.hourly.clear();
                    *w = Instant::now();
                }
            }
            let entry = self
                .hourly
                .entry(tenant_id.to_string())
                .or_insert_with(|| AtomicU64::new(0));
            let current = entry.value().fetch_add(1, Ordering::Relaxed);
            if current >= limit {
                entry.value().fetch_sub(1, Ordering::Relaxed);
                return Err(GatewayError::RateLimited(format!(
                    "Tenant '{}' exceeded hourly quota ({}/{})",
                    tenant_id,
                    current,
                    limit
                )));
            }
        }

        // Check daily
        if let Some(limit) = max_per_day {
            let reset = self.daily_reset.read().await;
            if reset.elapsed() >= Duration::from_secs(86400) {
                drop(reset);
                let mut w = self.daily_reset.write().await;
                if w.elapsed() >= Duration::from_secs(86400) {
                    self.daily.clear();
                    *w = Instant::now();
                }
            }
            let entry = self
                .daily
                .entry(tenant_id.to_string())
                .or_insert_with(|| AtomicU64::new(0));
            let current = entry.value().fetch_add(1, Ordering::Relaxed);
            if current >= limit {
                entry.value().fetch_sub(1, Ordering::Relaxed);
                return Err(GatewayError::RateLimited(format!(
                    "Tenant '{}' exceeded daily quota ({}/{})",
                    tenant_id,
                    current,
                    limit
                )));
            }
        }

        Ok(())
    }

    /// Start a background task that periodically resets quota counters.
    pub fn start_reset_task(
        tracker: std::sync::Arc<Self>,
        cancel: CancellationToken,
    ) {
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        // Check and reset hourly
                        {
                            let reset = tracker.hourly_reset.read().await;
                            if reset.elapsed() >= Duration::from_secs(3600) {
                                drop(reset);
                                let mut w = tracker.hourly_reset.write().await;
                                if w.elapsed() >= Duration::from_secs(3600) {
                                    tracker.hourly.clear();
                                    *w = Instant::now();
                                    tracing::debug!("Hourly quota counters reset");
                                }
                            }
                        }
                        // Check and reset daily
                        {
                            let reset = tracker.daily_reset.read().await;
                            if reset.elapsed() >= Duration::from_secs(86400) {
                                drop(reset);
                                let mut w = tracker.daily_reset.write().await;
                                if w.elapsed() >= Duration::from_secs(86400) {
                                    tracker.daily.clear();
                                    *w = Instant::now();
                                    tracing::debug!("Daily quota counters reset");
                                }
                            }
                        }
                    }
                }
            }
        });
    }
}
