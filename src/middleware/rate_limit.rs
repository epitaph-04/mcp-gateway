use std::num::NonZeroU32;
use std::sync::Arc;

use dashmap::DashMap;
use governor::clock::DefaultClock;
use governor::state::{InMemoryState, NotKeyed};
use governor::{Quota, RateLimiter};

use crate::config::RateBucketConfig;

type DirectRateLimiter = RateLimiter<NotKeyed, InMemoryState, DefaultClock>;

/// A keyed rate limiter that creates per-key token buckets on demand.
pub struct KeyedRateLimiter {
    limiters: DashMap<String, Arc<DirectRateLimiter>>,
    quota: Quota,
}

impl KeyedRateLimiter {
    /// Create a new keyed rate limiter from configuration.
    pub fn new(config: &RateBucketConfig) -> Self {
        let rps = NonZeroU32::new(config.requests_per_second).unwrap_or(NonZeroU32::new(1).unwrap());
        let burst = NonZeroU32::new(config.burst_size).unwrap_or(rps);
        let quota = Quota::per_second(rps).allow_burst(burst);

        Self {
            limiters: DashMap::new(),
            quota,
        }
    }

    /// Check if a request for the given key is allowed.
    /// Returns `true` if allowed, `false` if rate limited.
    pub fn check(&self, key: &str) -> bool {
        let limiter = self
            .limiters
            .entry(key.to_string())
            .or_insert_with(|| Arc::new(RateLimiter::direct(self.quota)));

        limiter.check().is_ok()
    }
}

/// Combined rate limiter with per-client and per-backend buckets.
pub struct GatewayRateLimiter {
    pub per_client: KeyedRateLimiter,
    pub per_backend: KeyedRateLimiter,
}

impl GatewayRateLimiter {
    pub fn new(per_client_config: &RateBucketConfig, per_backend_config: &RateBucketConfig) -> Self {
        Self {
            per_client: KeyedRateLimiter::new(per_client_config),
            per_backend: KeyedRateLimiter::new(per_backend_config),
        }
    }

    /// Check both per-client and per-backend rate limits.
    /// Returns `Ok(())` if allowed, `Err(description)` if rate limited.
    pub fn check(&self, client_id: &str, backend_name: &str) -> Result<(), String> {
        if !self.per_client.check(client_id) {
            return Err(format!(
                "Per-client rate limit exceeded for client: {}",
                client_id
            ));
        }
        if !self.per_backend.check(backend_name) {
            return Err(format!(
                "Per-backend rate limit exceeded for backend: {}",
                backend_name
            ));
        }
        Ok(())
    }
}
