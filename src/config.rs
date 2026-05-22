use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Virtual route: an MCP endpoint that serves a subset of backends.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RouteConfig {
    pub path: String,
    pub backends: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Per-route tool discovery mode. Overrides global `tool_discovery.mode` if set.
    #[serde(default)]
    pub tool_mode: Option<ToolDiscoveryMode>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GatewayConfig {
    pub server: ServerConfig,
    #[serde(default)]
    pub oauth_server: Option<OAuthServerConfig>,
    #[serde(default)]
    pub backends: Vec<BackendConfig>,
    #[serde(default)]
    pub routes: Vec<RouteConfig>,
    #[serde(default)]
    pub rate_limit: RateLimitConfig,
    #[serde(default)]
    pub cache: CacheConfig,
    #[serde(default)]
    pub logging: LoggingConfig,
    #[serde(default)]
    pub dashboard: DashboardConfig,
    #[serde(default)]
    pub tool_discovery: ToolDiscoveryConfig,
    #[serde(default)]
    pub tracing: TracingConfig,
    #[serde(default)]
    pub authorization: crate::auth::policy::AuthorizationConfig,
    #[serde(default)]
    pub validation: ValidationConfig,
    #[serde(default)]
    pub tenants: Vec<TenantConfig>,
}

/// Tool input schema validation configuration.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct ValidationConfig {
    #[serde(default)]
    pub enabled: bool,
}

impl Default for ValidationConfig {
    fn default() -> Self {
        Self { enabled: false }
    }
}

/// Tenant configuration for multi-tenancy.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct TenantConfig {
    pub id: String,
    pub name: String,
    /// JWT claim field to match for tenant resolution.
    #[serde(default = "default_tenant_claim")]
    pub claim_field: String,
    /// Value the claim must have to match this tenant.
    pub claim_value: String,
    /// Backends visible to this tenant. Empty means all.
    #[serde(default)]
    pub allowed_backends: Vec<String>,
    /// Per-tenant rate limit override.
    #[serde(default)]
    pub rate_limit: Option<RateBucketConfig>,
    /// Per-tenant usage quota.
    #[serde(default)]
    pub quota: Option<QuotaConfig>,
}

fn default_tenant_claim() -> String {
    "org".to_string()
}

/// Per-tenant usage quota.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct QuotaConfig {
    #[serde(default)]
    pub max_calls_per_hour: Option<u64>,
    #[serde(default)]
    pub max_calls_per_day: Option<u64>,
}

/// OpenTelemetry tracing configuration.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct TracingConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_otlp_endpoint")]
    pub otlp_endpoint: String,
    #[serde(default = "default_service_name")]
    pub service_name: String,
}

impl Default for TracingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            otlp_endpoint: default_otlp_endpoint(),
            service_name: default_service_name(),
        }
    }
}

fn default_otlp_endpoint() -> String { "http://localhost:4317".to_string() }
fn default_service_name() -> String { "mcp-gateway".to_string() }

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct ServerConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_mcp_path")]
    pub mcp_path: String,
    #[serde(default = "default_health_path")]
    pub health_path: String,
    #[serde(default = "default_metrics_path")]
    pub metrics_path: String,
    /// TLS configuration (requires `tls` feature).
    #[serde(default)]
    pub tls: Option<TlsConfig>,
}

/// TLS configuration for HTTPS and mTLS.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct TlsConfig {
    /// Path to the server certificate PEM file.
    pub cert_path: String,
    /// Path to the server private key PEM file.
    pub key_path: String,
    /// Path to the CA certificate PEM file for client certificate verification (mTLS).
    /// When set, clients must present a certificate signed by this CA.
    #[serde(default)]
    pub client_ca_cert_path: Option<String>,
}

fn default_host() -> String {
    "0.0.0.0".to_string()
}
fn default_port() -> u16 {
    8080
}
fn default_mcp_path() -> String {
    "/mcp".to_string()
}
fn default_health_path() -> String {
    "/health".to_string()
}
fn default_metrics_path() -> String {
    "/metrics".to_string()
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct BackendConfig {
    pub name: String,
    pub transport: TransportConfig,
    #[serde(default = "default_health_check_interval")]
    pub health_check_interval_secs: u64,
    #[serde(default)]
    pub circuit_breaker: CircuitBreakerConfig,
    /// Per-backend request timeout in seconds (default 30).
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    /// Retry configuration for transient failures.
    #[serde(default)]
    pub retry: RetryConfig,
}

fn default_timeout() -> u64 {
    30
}

/// Configuration for retry with exponential backoff.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RetryConfig {
    /// Maximum number of retries (0 = no retries).
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    /// Initial backoff in milliseconds.
    #[serde(default = "default_initial_backoff_ms")]
    pub initial_backoff_ms: u64,
    /// Maximum backoff in milliseconds.
    #[serde(default = "default_max_backoff_ms")]
    pub max_backoff_ms: u64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_retries: 2,
            initial_backoff_ms: 100,
            max_backoff_ms: 5000,
        }
    }
}

fn default_max_retries() -> u32 { 2 }
fn default_initial_backoff_ms() -> u64 { 100 }
fn default_max_backoff_ms() -> u64 { 5000 }

fn default_health_check_interval() -> u64 {
    30
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TransportConfig {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: HashMap<String, String>,
    },
    Http {
        url: String,
    },
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct CircuitBreakerConfig {
    #[serde(default = "default_failure_threshold")]
    pub failure_threshold: u32,
    #[serde(default = "default_recovery_timeout")]
    pub recovery_timeout_secs: u64,
}

impl Default for CircuitBreakerConfig {
    fn default() -> Self {
        Self {
            failure_threshold: 5,
            recovery_timeout_secs: 30,
        }
    }
}

fn default_failure_threshold() -> u32 {
    5
}
fn default_recovery_timeout() -> u64 {
    30
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RateLimitConfig {
    #[serde(default)]
    pub per_client: RateBucketConfig,
    #[serde(default)]
    pub per_backend: RateBucketConfig,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            per_client: RateBucketConfig {
                requests_per_second: 10,
                burst_size: 20,
            },
            per_backend: RateBucketConfig {
                requests_per_second: 50,
                burst_size: 100,
            },
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RateBucketConfig {
    #[serde(default = "default_rps")]
    pub requests_per_second: u32,
    #[serde(default = "default_burst")]
    pub burst_size: u32,
}

impl Default for RateBucketConfig {
    fn default() -> Self {
        Self {
            requests_per_second: 10,
            burst_size: 20,
        }
    }
}

fn default_rps() -> u32 {
    10
}
fn default_burst() -> u32 {
    20
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct CacheConfig {
    #[serde(default = "default_cache_ttl")]
    pub tool_list_ttl_secs: u64,
    #[serde(default = "default_cache_ttl")]
    pub resource_list_ttl_secs: u64,
    #[serde(default = "default_cache_ttl")]
    pub prompt_list_ttl_secs: u64,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            tool_list_ttl_secs: 300,
            resource_list_ttl_secs: 300,
            prompt_list_ttl_secs: 300,
        }
    }
}

fn default_cache_ttl() -> u64 {
    300
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct LoggingConfig {
    #[serde(default = "default_log_level")]
    pub level: String,
    #[serde(default = "default_log_format")]
    pub format: String,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: "info".to_string(),
            format: "json".to_string(),
        }
    }
}

fn default_log_level() -> String {
    "info".to_string()
}
fn default_log_format() -> String {
    "json".to_string()
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct DashboardConfig {
    #[serde(default = "default_dashboard_enabled")]
    pub enabled: bool,
    /// Path to the built dashboard-ui dist directory.
    #[serde(default = "default_dashboard_static_dir")]
    pub static_dir: String,
}

impl Default for DashboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            static_dir: default_dashboard_static_dir(),
        }
    }
}

fn default_dashboard_static_dir() -> String {
    "public".to_string()
}

fn default_dashboard_enabled() -> bool {
    true
}

/// Controls how tools are presented to the LLM.
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ToolDiscoveryMode {
    /// Only expose `search_tools` and `execute_tool` meta-tools (semantic search).
    Semantic,
    /// List all backend tools directly (original behaviour).
    All,
}

impl Default for ToolDiscoveryMode {
    fn default() -> Self {
        Self::Semantic
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct ToolOverride {
    /// Additional keywords appended to embedding text for this tool.
    #[serde(default)]
    pub keywords: String,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct ToolDiscoveryConfig {
    #[serde(default = "default_tool_discovery_enabled")]
    pub enabled: bool,
    /// `semantic` (default) — only meta-tools; `all` — list every backend tool.
    #[serde(default)]
    pub mode: ToolDiscoveryMode,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub default_limit: Option<usize>,
    #[serde(default)]
    pub min_score: Option<f32>,
    /// Per-user cache TTL in seconds (default 300).
    #[serde(default)]
    pub cache_ttl_secs: Option<u64>,
    /// Multiplier for usage-based score boost. 0 disables. Default 0.1.
    #[serde(default)]
    pub usage_boost_factor: Option<f32>,
    /// Per-tool keyword overrides to improve embedding quality.
    #[serde(default)]
    pub overrides: HashMap<String, ToolOverride>,
}

impl Default for ToolDiscoveryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: ToolDiscoveryMode::default(),
            model: None,
            default_limit: Some(10),
            min_score: None,
            cache_ttl_secs: Some(300),
            usage_boost_factor: Some(0.1),
            overrides: HashMap::new(),
        }
    }
}

fn default_tool_discovery_enabled() -> bool {
    true
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct OAuthServerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub issuer: Option<String>,
    pub upstream: UpstreamOAuthConfig,
    #[serde(default = "default_scopes_supported")]
    pub scopes_supported: Vec<String>,
    #[serde(default = "default_auth_code_ttl")]
    pub auth_code_ttl_secs: u64,
    #[serde(default = "default_cleanup_interval")]
    pub cleanup_interval_secs: u64,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct UpstreamOAuthConfig {
    pub discovery_url: String,
    pub client_id: String,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default = "default_upstream_scopes")]
    pub scopes: Vec<String>,
    #[serde(default = "default_upstream_jwks_refresh")]
    pub jwks_refresh_interval_secs: u64,
    #[serde(default)]
    pub audience: Option<String>,
    #[serde(default)]
    pub redirect_uri: Option<String>,
}

fn default_auth_code_ttl() -> u64 {
    120
}
fn default_scopes_supported() -> Vec<String> {
    vec!["mcp:read".to_string(), "mcp:write".to_string()]
}
fn default_cleanup_interval() -> u64 {
    300
}
fn default_upstream_scopes() -> Vec<String> {
    vec!["openid".to_string(), "profile".to_string(), "email".to_string(), "offline_access".to_string()]
}
fn default_upstream_jwks_refresh() -> u64 {
    3600
}

/// Expand environment variables in a string value. Supports `${VAR_NAME}` syntax.
fn expand_env_vars(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '$' && chars.peek() == Some(&'{') {
            chars.next(); // consume '{'
            let mut var_name = String::new();
            for c in chars.by_ref() {
                if c == '}' {
                    break;
                }
                var_name.push(c);
            }
            match std::env::var(&var_name) {
                Ok(val) => result.push_str(&val),
                Err(_) => {
                    // Keep original placeholder if env var not set
                    result.push_str(&format!("${{{}}}", var_name));
                }
            }
        } else {
            result.push(ch);
        }
    }

    result
}

/// Recursively expand environment variables in all string values of a YAML value.
fn expand_env_in_yaml(value: serde_yaml::Value) -> serde_yaml::Value {
    match value {
        serde_yaml::Value::String(s) => serde_yaml::Value::String(expand_env_vars(&s)),
        serde_yaml::Value::Mapping(map) => {
            let expanded: serde_yaml::Mapping = map
                .into_iter()
                .map(|(k, v)| (k, expand_env_in_yaml(v)))
                .collect();
            serde_yaml::Value::Mapping(expanded)
        }
        serde_yaml::Value::Sequence(seq) => {
            let expanded: Vec<serde_yaml::Value> =
                seq.into_iter().map(expand_env_in_yaml).collect();
            serde_yaml::Value::Sequence(expanded)
        }
        other => other,
    }
}

/// Save the current configuration back to a YAML file.
pub fn save_config(path: &Path, config: &GatewayConfig) -> anyhow::Result<()> {
    let yaml = serde_yaml::to_string(config)?;
    std::fs::write(path, yaml)?;
    Ok(())
}

/// Load and parse configuration from a YAML file with environment variable expansion.
pub fn load_config(path: &Path) -> anyhow::Result<GatewayConfig> {
    let content = std::fs::read_to_string(path)?;
    let yaml_value: serde_yaml::Value = serde_yaml::from_str(&content)?;
    let expanded = expand_env_in_yaml(yaml_value);
    let config: GatewayConfig = serde_yaml::from_value(expanded)?;

    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_expand_env_vars() {
        std::env::set_var("TEST_VAR", "hello");
        assert_eq!(expand_env_vars("${TEST_VAR}"), "hello");
        assert_eq!(expand_env_vars("prefix_${TEST_VAR}_suffix"), "prefix_hello_suffix");
        assert_eq!(expand_env_vars("no_vars_here"), "no_vars_here");
    }

    #[test]
    fn test_namespace_separator() {
        let name = "github";
        let tool = "create_issue";
        let namespaced = format!("{}__{}", name, tool);
        assert_eq!(namespaced, "github__create_issue");

        let parts: Vec<&str> = namespaced.splitn(2, "__").collect();
        assert_eq!(parts, vec!["github", "create_issue"]);
    }
}
