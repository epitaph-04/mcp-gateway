use std::time::{Duration, Instant};

use dashmap::DashMap;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

/// In-memory token blacklist.
/// Tokens are identified by their JWT `jti` claim or SHA-256 hash.
pub struct TokenBlacklist {
    /// Maps token identifier -> revocation time.
    revoked: DashMap<String, Instant>,
    /// Maximum age after which entries are cleaned up.
    max_age: Duration,
}

impl TokenBlacklist {
    pub fn new(max_age: Duration) -> Self {
        Self {
            revoked: DashMap::new(),
            max_age,
        }
    }

    /// Revoke a token by its identifier (jti or hash).
    pub fn revoke(&self, token_id: &str) {
        self.revoked.insert(token_id.to_string(), Instant::now());
    }

    /// Revoke a token by hashing the raw JWT.
    pub fn revoke_by_token(&self, raw_token: &str) {
        let hash = Self::hash_token(raw_token);
        self.revoke(&hash);
    }

    /// Check if a token is revoked. Checks both the jti and the token hash.
    pub fn is_revoked(&self, jti: Option<&str>, raw_token: &str) -> bool {
        if let Some(jti) = jti {
            if self.revoked.contains_key(jti) {
                return true;
            }
        }
        let hash = Self::hash_token(raw_token);
        self.revoked.contains_key(&hash)
    }

    /// Remove entries older than max_age.
    pub fn cleanup(&self) {
        let cutoff = Instant::now() - self.max_age;
        self.revoked.retain(|_, v| *v > cutoff);
    }

    /// Number of revoked tokens currently tracked.
    pub fn len(&self) -> usize {
        self.revoked.len()
    }

    fn hash_token(token: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(token.as_bytes());
        format!("{:x}", hasher.finalize())
    }

    /// Start a background cleanup task that runs periodically.
    pub fn start_cleanup_task(
        blacklist: std::sync::Arc<Self>,
        interval: Duration,
        cancel: CancellationToken,
    ) {
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        blacklist.cleanup();
                    }
                }
            }
        });
    }
}
