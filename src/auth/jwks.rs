use std::sync::Arc;
use std::time::Duration;

use arc_swap::ArcSwap;
use jsonwebtoken::jwk::JwkSet;

/// JWKS cache that fetches and periodically refreshes keys from an OIDC provider.
pub struct JwksCache {
    jwks: ArcSwap<JwkSet>,
    jwks_uri: String,
    client: reqwest::Client,
}

impl JwksCache {
    /// Create a new JWKS cache and perform the initial fetch.
    pub async fn new(jwks_uri: &str) -> anyhow::Result<Arc<Self>> {
        let client = reqwest::Client::new();
        let jwks = Self::fetch_jwks(&client, jwks_uri).await?;

        let cache = Arc::new(Self {
            jwks: ArcSwap::from_pointee(jwks),
            jwks_uri: jwks_uri.to_string(),
            client,
        });

        Ok(cache)
    }

    /// Start a background refresh task.
    pub fn start_refresh(
        self: &Arc<Self>,
        interval: Duration,
        cancel: tokio_util::sync::CancellationToken,
    ) {
        let cache = Arc::clone(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            ticker.tick().await; // Skip the first immediate tick
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        match Self::fetch_jwks(&cache.client, &cache.jwks_uri).await {
                            Ok(new_jwks) => {
                                cache.jwks.store(Arc::new(new_jwks));
                                tracing::info!("JWKS cache refreshed successfully");
                            }
                            Err(e) => {
                                tracing::error!(error = %e, "Failed to refresh JWKS cache");
                            }
                        }
                    }
                }
            }
        });
    }

    /// Get the current JWKS.
    pub fn get(&self) -> Arc<JwkSet> {
        self.jwks.load_full()
    }

    /// Fetch JWKS from the remote endpoint.
    async fn fetch_jwks(client: &reqwest::Client, uri: &str) -> anyhow::Result<JwkSet> {
        let response = client
            .get(uri)
            .timeout(Duration::from_secs(10))
            .send()
            .await?;

        let jwks: JwkSet = response.json().await?;
        tracing::debug!(num_keys = jwks.keys.len(), "Fetched JWKS");
        Ok(jwks)
    }
}
