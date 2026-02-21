use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GatewayConfig {
    pub server: ServerConfig,
    #[serde(default)]
    pub oauth_server: Option<OAuthServerConfig>,
    #[serde(default)]
    pub backends: Vec<BackendConfig>,
    #[serde(default)]
    pub rate_limit: RateLimitConfig,
    #[serde(default)]
    pub cache: CacheConfig,
    #[serde(default)]
    pub logging: LoggingConfig,
    #[serde(default)]
    pub dashboard: DashboardConfig,
}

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
}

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
}

impl Default for DashboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
        }
    }
}

fn default_dashboard_enabled() -> bool {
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
