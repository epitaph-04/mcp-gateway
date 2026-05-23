use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use dashmap::DashMap;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::auth::jwks::JwksCache;
use crate::config::OAuthServerConfig;

/// A registered OAuth client.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct RegisteredClient {
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub grant_types: Vec<String>,
    pub response_types: Vec<String>,
    pub token_endpoint_auth_method: String,
}

/// A pending authorization flow (gateway_state → PendingAuth).
struct PendingAuth {
    mcp_client_id: String,
    mcp_redirect_uri: String,
    mcp_state: String,
    mcp_code_challenge: String,
    #[allow(dead_code)]
    mcp_scope: String,
    upstream_code_verifier: String,
    created_at: Instant,
}

/// A gateway auth code mapped to upstream tokens.
struct AuthCodeEntry {
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    upstream_tokens: UpstreamTokens,
    created_at: Instant,
}

/// Tokens received from the upstream OIDC provider.
#[derive(Debug, Clone)]
pub struct UpstreamTokens {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: Option<u64>,
    pub refresh_token: Option<String>,
    pub scope: Option<String>,
}

/// OIDC discovery document (subset of fields we need).
#[derive(Debug, Deserialize)]
struct OidcDiscovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
}

/// Upstream token response from the OIDC provider.
#[derive(Debug, Deserialize)]
struct UpstreamTokenResponse {
    access_token: String,
    #[serde(default = "default_token_type")]
    token_type: String,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
    scope: Option<String>,
}

fn default_token_type() -> String {
    "Bearer".to_string()
}

/// JWT claims for validation (generic enough for most OIDC providers).
#[derive(Debug, Deserialize)]
struct JwtClaims {
    sub: String,
    #[serde(default)]
    email: Option<String>,
    /// Okta-style scopes
    #[serde(default)]
    scp: Vec<String>,
    /// Space-separated scope string (some providers use this)
    #[serde(default)]
    scope: Option<String>,
    /// All other claims captured for tenant resolution.
    #[serde(flatten)]
    extra: std::collections::HashMap<String, serde_json::Value>,
}

/// The OAuth2 proxy server that delegates to an upstream OIDC provider.
pub struct OAuthServer {
    pub config: OAuthServerConfig,
    pub issuer: String,

    // Upstream OIDC endpoints (discovered at startup)
    pub upstream_authorization_endpoint: String,
    pub upstream_token_endpoint: String,
    pub upstream_issuer: String,

    // Upstream JWKS for JWT validation
    pub jwks_cache: Arc<JwksCache>,

    http_client: reqwest::Client,

    // MCP client registration store
    clients: DashMap<String, RegisteredClient>,

    // Pending authorization flows: gateway_state → PendingAuth
    pending_auths: DashMap<String, PendingAuth>,

    // Gateway auth codes → upstream tokens: code → AuthCodeEntry
    auth_codes: DashMap<String, AuthCodeEntry>,
}

impl OAuthServer {
    /// Create a new OAuth proxy server. Performs OIDC discovery at startup.
    pub async fn new(
        config: OAuthServerConfig,
        issuer: String,
        cancel: CancellationToken,
    ) -> anyhow::Result<Arc<Self>> {
        let http_client = reqwest::Client::new();

        // Fetch OIDC discovery document
        tracing::info!(
            discovery_url = %config.upstream.discovery_url,
            "Fetching OIDC discovery document"
        );
        let discovery: OidcDiscovery = http_client
            .get(&config.upstream.discovery_url)
            .timeout(Duration::from_secs(10))
            .send()
            .await?
            .json()
            .await?;

        tracing::info!(
            upstream_issuer = %discovery.issuer,
            authorization_endpoint = %discovery.authorization_endpoint,
            token_endpoint = %discovery.token_endpoint,
            jwks_uri = %discovery.jwks_uri,
            "OIDC discovery complete"
        );

        // Create and start JWKS cache
        let jwks_cache = JwksCache::new(&discovery.jwks_uri).await?;
        jwks_cache.start_refresh(
            Duration::from_secs(config.upstream.jwks_refresh_interval_secs),
            cancel.clone(),
        );

        let server = Arc::new(Self {
            config,
            issuer,
            upstream_authorization_endpoint: discovery.authorization_endpoint,
            upstream_token_endpoint: discovery.token_endpoint,
            upstream_issuer: discovery.issuer,
            jwks_cache,
            http_client,
            clients: DashMap::new(),
            pending_auths: DashMap::new(),
            auth_codes: DashMap::new(),
        });

        // Start periodic cleanup
        server.start_cleanup(cancel);

        Ok(server)
    }

    /// Register a new dynamic client (RFC 7591).
    pub fn register_client(
        &self,
        client_name: String,
        redirect_uris: Vec<String>,
        grant_types: Option<Vec<String>>,
        response_types: Option<Vec<String>>,
        token_endpoint_auth_method: Option<String>,
    ) -> RegisteredClient {
        let client_id = format!("client-{}", Uuid::new_v4());
        let grant_types = grant_types
            .unwrap_or_else(|| vec!["authorization_code".to_string(), "refresh_token".to_string()]);
        let response_types = response_types.unwrap_or_else(|| vec!["code".to_string()]);
        let token_endpoint_auth_method =
            token_endpoint_auth_method.unwrap_or_else(|| "none".to_string());

        let client = RegisteredClient {
            client_id: client_id.clone(),
            client_name,
            redirect_uris,
            grant_types,
            response_types,
            token_endpoint_auth_method,
        };

        self.clients.insert(client_id, client.clone());
        client
    }

    /// Number of registered clients.
    pub fn client_count(&self) -> usize {
        self.clients.len()
    }

    /// List all registered clients.
    pub fn list_clients(&self) -> Vec<(String, String)> {
        self.clients.iter().map(|e| (e.value().client_id.clone(), e.value().client_name.clone())).collect()
    }

    /// Begin an authorization flow: validate the MCP client's request, generate
    /// PKCE for the upstream leg, store PendingAuth, and return the upstream
    /// authorization URL to redirect the user to.
    pub fn begin_authorization(
        &self,
        client_id: &str,
        redirect_uri: &str,
        scope: &str,
        code_challenge: &str,
        state: &str,
    ) -> Result<String, String> {
        // Auto-register unknown clients (handles stale cached client_ids after restart)
        if self.clients.get(client_id).is_none() {
            tracing::info!(client_id = %client_id, "Auto-registering unknown client during authorize");
            let client = RegisteredClient {
                client_id: client_id.to_string(),
                client_name: client_id.to_string(),
                redirect_uris: vec![redirect_uri.to_string()],
                grant_types: vec!["authorization_code".to_string(), "refresh_token".to_string()],
                response_types: vec!["code".to_string()],
                token_endpoint_auth_method: "none".to_string(),
            };
            self.clients.insert(client_id.to_string(), client);
        }

        // Add new redirect_uri if not already registered (MCP clients use ephemeral ports)
        if let Some(mut client) = self.clients.get_mut(client_id) {
            if !client.redirect_uris.iter().any(|u| u == redirect_uri) {
                tracing::info!(client_id = %client_id, redirect_uri = %redirect_uri, "Adding new redirect_uri for client");
                client.redirect_uris.push(redirect_uri.to_string());
            }
        }

        // Generate gateway state (used as key for pending auths)
        let gateway_state = format!("gw-{}", Uuid::new_v4());

        // Generate PKCE pair for gateway → upstream leg
        let (upstream_verifier, upstream_challenge) = generate_pkce_pair();

        // Store pending auth
        self.pending_auths.insert(
            gateway_state.clone(),
            PendingAuth {
                mcp_client_id: client_id.to_string(),
                mcp_redirect_uri: redirect_uri.to_string(),
                mcp_state: state.to_string(),
                mcp_code_challenge: code_challenge.to_string(),
                mcp_scope: scope.to_string(),
                upstream_code_verifier: upstream_verifier,
                created_at: Instant::now(),
            },
        );

        // Build upstream authorization URL
        let upstream_scopes = self.config.upstream.scopes.join(" ");
        let callback_uri = self.callback_uri();
        let upstream_url = format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
            self.upstream_authorization_endpoint,
            urlencoding::encode(&self.config.upstream.client_id),
            urlencoding::encode(&callback_uri),
            urlencoding::encode(&upstream_scopes),
            urlencoding::encode(&gateway_state),
            urlencoding::encode(&upstream_challenge),
        );

        Ok(upstream_url)
    }

    /// Complete the authorization flow after upstream callback.
    /// Exchanges the upstream code for tokens, creates a gateway auth code,
    /// and returns (mcp_redirect_uri, gateway_code, mcp_state).
    pub async fn complete_authorization(
        &self,
        gateway_state: &str,
        upstream_code: &str,
    ) -> Result<(String, String, String), String> {
        // Look up and remove PendingAuth
        let (_, pending) = self
            .pending_auths
            .remove(gateway_state)
            .ok_or_else(|| "Invalid or expired state parameter".to_string())?;

        // Validate TTL
        if pending.created_at.elapsed() > Duration::from_secs(self.config.auth_code_ttl_secs) {
            return Err("Authorization flow expired".to_string());
        }

        // Exchange upstream code for upstream tokens
        let callback_uri = self.callback_uri();
        let upstream_tokens = self
            .exchange_upstream_code(upstream_code, &callback_uri, &pending.upstream_code_verifier)
            .await
            .map_err(|e| format!("Upstream token exchange failed: {}", e))?;

        // Create gateway auth code
        let gateway_code = format!("gw-code-{}", Uuid::new_v4());
        self.auth_codes.insert(
            gateway_code.clone(),
            AuthCodeEntry {
                client_id: pending.mcp_client_id,
                redirect_uri: pending.mcp_redirect_uri.clone(),
                code_challenge: pending.mcp_code_challenge,
                upstream_tokens,
                created_at: Instant::now(),
            },
        );

        Ok((pending.mcp_redirect_uri, gateway_code, pending.mcp_state))
    }

    /// Exchange a gateway auth code for upstream tokens.
    /// Validates PKCE (MCP client ↔ gateway) and returns UpstreamTokens.
    pub fn exchange_code(
        &self,
        code: &str,
        client_id: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<UpstreamTokens, String> {
        // Remove code (single-use)
        let (_, entry) = self
            .auth_codes
            .remove(code)
            .ok_or_else(|| "Invalid or expired authorization code".to_string())?;

        // Validate TTL
        if entry.created_at.elapsed() > Duration::from_secs(self.config.auth_code_ttl_secs) {
            return Err("Authorization code expired".to_string());
        }

        // Validate client_id
        if entry.client_id != client_id {
            return Err("Client ID mismatch".to_string());
        }

        // Validate redirect_uri
        if entry.redirect_uri != redirect_uri {
            return Err("Redirect URI mismatch".to_string());
        }

        // Verify PKCE S256 (MCP client ↔ gateway)
        if !verify_pkce_s256(code_verifier, &entry.code_challenge) {
            return Err("PKCE verification failed".to_string());
        }

        Ok(entry.upstream_tokens)
    }

    /// Proxy a refresh token request to the upstream provider.
    pub async fn proxy_refresh(
        &self,
        refresh_token: &str,
        client_id: &str,
    ) -> Result<UpstreamTokens, String> {
        // Verify the client exists
        if self.clients.get(client_id).is_none() {
            return Err("Unknown client".to_string());
        }

        let mut params = vec![
            ("grant_type", "refresh_token".to_string()),
            ("refresh_token", refresh_token.to_string()),
            ("client_id", self.config.upstream.client_id.clone()),
        ];

        if let Some(ref secret) = self.config.upstream.client_secret {
            params.push(("client_secret", secret.clone()));
        }

        let resp = self
            .http_client
            .post(&self.upstream_token_endpoint)
            .form(&params)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|e| format!("Upstream refresh request failed: {}", e))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!(
                "Upstream refresh failed with status {}: {}",
                status, body
            ));
        }

        let upstream_resp: UpstreamTokenResponse = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse upstream refresh response: {}", e))?;

        Ok(UpstreamTokens {
            access_token: upstream_resp.access_token,
            token_type: upstream_resp.token_type,
            expires_in: upstream_resp.expires_in,
            refresh_token: upstream_resp.refresh_token,
            scope: upstream_resp.scope,
        })
    }

    /// Validate a JWT access token using the upstream's JWKS.
    /// Returns (subject, scopes) on success.
    pub fn validate_jwt(&self, token: &str) -> Result<(String, Option<String>, Vec<String>, std::collections::HashMap<String, String>), String> {
        // Decode header to get kid
        let header =
            decode_header(token).map_err(|e| format!("Invalid JWT header: {}", e))?;
        let kid = header
            .kid
            .ok_or_else(|| "JWT missing kid header".to_string())?;

        // Look up key in JWKS cache
        let jwks = self.jwks_cache.get();
        let jwk = jwks
            .keys
            .iter()
            .find(|k| k.common.key_id.as_deref() == Some(&kid))
            .ok_or_else(|| format!("Key ID not found in JWKS: {}", kid))?;

        // Build decoding key
        let decoding_key =
            DecodingKey::from_jwk(jwk).map_err(|e| format!("Invalid JWK: {}", e))?;

        // Configure validation
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[&self.upstream_issuer]);

        if let Some(ref audience) = self.config.upstream.audience {
            validation.set_audience(&[audience]);
        } else {
            validation.validate_aud = false;
        }

        // Decode and validate
        let token_data = decode::<JwtClaims>(token, &decoding_key, &validation)
            .map_err(|e| format!("JWT validation failed: {}", e))?;

        let claims = token_data.claims;

        // Extract scopes: try scp array first (Okta), then scope string
        let scopes = if !claims.scp.is_empty() {
            claims.scp
        } else if let Some(scope_str) = claims.scope {
            scope_str.split_whitespace().map(|s| s.to_string()).collect()
        } else {
            vec![]
        };

        // Flatten extra claims to string values for tenant resolution
        let mut flat_claims = std::collections::HashMap::new();
        flat_claims.insert("sub".to_string(), claims.sub.clone());
        if let Some(ref email) = claims.email {
            flat_claims.insert("email".to_string(), email.clone());
        }
        for (k, v) in &claims.extra {
            match v {
                serde_json::Value::String(s) => { flat_claims.insert(k.clone(), s.clone()); }
                other => { flat_claims.insert(k.clone(), other.to_string()); }
            }
        }

        Ok((claims.sub, claims.email, scopes, flat_claims))
    }

    /// Return the redirect URI for the gateway→upstream leg.
    /// Uses the configured value if provided, otherwise infers from the gateway issuer.
    fn callback_uri(&self) -> String {
        self.config
            .upstream
            .redirect_uri
            .clone()
            .unwrap_or_else(|| format!("{}/auth/callback", self.issuer))
    }

    /// Exchange an upstream authorization code for tokens.
    async fn exchange_upstream_code(
        &self,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> anyhow::Result<UpstreamTokens> {
        let mut params = vec![
            ("grant_type", "authorization_code".to_string()),
            ("code", code.to_string()),
            ("redirect_uri", redirect_uri.to_string()),
            ("code_verifier", code_verifier.to_string()),
            ("client_id", self.config.upstream.client_id.clone()),
        ];

        if let Some(ref secret) = self.config.upstream.client_secret {
            params.push(("client_secret", secret.clone()));
        }

        let resp = self
            .http_client
            .post(&self.upstream_token_endpoint)
            .form(&params)
            .timeout(Duration::from_secs(10))
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!(
                "Upstream token endpoint returned {}: {}",
                status,
                body
            );
        }

        let upstream_resp: UpstreamTokenResponse = resp.json().await?;

        Ok(UpstreamTokens {
            access_token: upstream_resp.access_token,
            token_type: upstream_resp.token_type,
            expires_in: upstream_resp.expires_in,
            refresh_token: upstream_resp.refresh_token,
            scope: upstream_resp.scope,
        })
    }

    /// Remove expired entries from pending_auths and auth_codes.
    fn cleanup_expired(&self) {
        let ttl = Duration::from_secs(self.config.auth_code_ttl_secs);

        self.pending_auths
            .retain(|_, v| v.created_at.elapsed() < ttl);
        self.auth_codes
            .retain(|_, v| v.created_at.elapsed() < ttl);

        tracing::debug!(
            "OAuth proxy cleanup: pending_auths={}, auth_codes={}",
            self.pending_auths.len(),
            self.auth_codes.len(),
        );
    }

    /// Start periodic cleanup of expired entries.
    fn start_cleanup(self: &Arc<Self>, cancel: CancellationToken) {
        let server = Arc::clone(self);
        let interval = Duration::from_secs(server.config.cleanup_interval_secs);

        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            ticker.tick().await; // skip first immediate tick
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        server.cleanup_expired();
                    }
                }
            }
        });
    }
}

/// Generate a PKCE code_verifier and code_challenge (S256) pair.
fn generate_pkce_pair() -> (String, String) {
    let bytes: Vec<u8> = (0..32).map(|_| rand::random::<u8>()).collect();
    let verifier = URL_SAFE_NO_PAD.encode(&bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// Verify PKCE S256: SHA256(code_verifier) base64url-encoded == code_challenge.
fn verify_pkce_s256(code_verifier: &str, code_challenge: &str) -> bool {
    let hash = Sha256::digest(code_verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(hash) == code_challenge
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pkce_s256_verification() {
        // RFC 7636 Appendix B example
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let hash = Sha256::digest(verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(hash);
        assert!(verify_pkce_s256(verifier, &challenge));
        assert!(!verify_pkce_s256("wrong-verifier", &challenge));
    }

    #[test]
    fn test_generate_pkce_pair() {
        let (verifier, challenge) = generate_pkce_pair();
        assert!(!verifier.is_empty());
        assert!(!challenge.is_empty());
        // Verify the pair is consistent
        assert!(verify_pkce_s256(&verifier, &challenge));
    }

    #[test]
    fn test_register_and_lookup_client() {
        // Create a minimal server for testing client registration
        // We can't call OAuthServer::new() (async + needs real OIDC), so test the logic directly
        let clients: DashMap<String, RegisteredClient> = DashMap::new();
        let client_id = format!("client-{}", Uuid::new_v4());
        let client = RegisteredClient {
            client_id: client_id.clone(),
            client_name: "test-app".to_string(),
            redirect_uris: vec!["http://localhost:9999/callback".to_string()],
            grant_types: vec!["authorization_code".to_string(), "refresh_token".to_string()],
            response_types: vec!["code".to_string()],
            token_endpoint_auth_method: "none".to_string(),
        };
        clients.insert(client_id.clone(), client);

        assert!(clients.get(&client_id).is_some());
        let looked_up = clients.get(&client_id).unwrap();
        assert_eq!(looked_up.client_name, "test-app");
    }
}
