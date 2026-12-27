//! The dashboard's shared state and what it can do to the gateway.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{Map, Value, json};
use tokio::sync::{broadcast, RwLock};
use tokio_util::sync::CancellationToken;

use crate::auth::oauth_server::OAuthServer;
use crate::backend::BackendManager;
use crate::config::{BackendConfig, GatewayConfig, RouteConfig};
use crate::discovery::index::{ToolIndex, ToolSearchResult};
use crate::gateway::GatewayMetrics;
use crate::middleware::audit_buffer::AuditBuffer;
use super::collectors::{health_timeline, log_buffer, metrics_ts};

/// Shared state for the dashboard.
#[derive(Clone)]
pub struct DashboardState {
    pub backend_manager: Arc<BackendManager>,
    pub metrics: Arc<GatewayMetrics>,
    pub audit_buffer: Arc<AuditBuffer>,
    pub start_time: Instant,
    pub config_path: String,
    /// Broadcast channel: any sender fires to wake every live view.
    pub notify_tx: broadcast::Sender<()>,
    /// Virtual routes (mutable for dashboard CRUD).
    pub routes: Arc<RwLock<Vec<RouteConfig>>>,
    /// Tracks whether routes have been modified since startup (requires restart).
    pub routes_dirty: Arc<std::sync::atomic::AtomicBool>,
    /// Cancellation token to trigger graceful shutdown (for restart).
    pub cancel: CancellationToken,
    /// Set to true when a restart (not just shutdown) is requested.
    pub restart_requested: Arc<std::sync::atomic::AtomicBool>,
    /// OAuth server for login and playground token validation.
    pub oauth_server: Option<Arc<OAuthServer>>,
    /// Tool index for playground search.
    pub tool_index: Option<Arc<ToolIndex>>,
    /// Time-series metrics buffer for analytics.
    pub time_series: Arc<metrics_ts::MetricsTimeSeries>,
    /// Log buffer for log viewer.
    pub log_buffer: Arc<log_buffer::LogBuffer>,
    /// Health timeline for circuit breaker history.
    pub health_timeline: Arc<health_timeline::HealthTimeline>,
}

/// Persist the config and wake every live view.
pub(super) async fn commit(state: &DashboardState, what: &str) -> Result<(), String> {
    persist_config(state)
        .await
        .map_err(|e| format!("{what} but config save failed: {e}"))?;
    let _ = state.notify_tx.send(());
    Ok(())
}

pub(super) async fn add_backend(state: &DashboardState, config: BackendConfig) -> Result<(), String> {
    state.backend_manager.add_backend(config).await.map_err(|e| e.to_string())?;
    commit(state, "Backend added").await
}

pub(super) async fn remove_backend(state: &DashboardState, name: &str) -> Result<(), String> {
    state.backend_manager.remove_backend(name).await.map_err(|e| e.to_string())?;
    commit(state, "Backend removed").await
}

pub(super) async fn add_route(state: &DashboardState, route: RouteConfig) -> Result<(), String> {
    {
        let mut routes = state.routes.write().await;
        if routes.iter().any(|r| r.path == route.path) {
            return Err(format!("Route '{}' already exists", route.path));
        }
        routes.push(route);
    }
    state.routes_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
    commit(state, "Route added").await
}

pub(super) async fn remove_route(state: &DashboardState, path: &str) -> Result<(), String> {
    {
        let mut routes = state.routes.write().await;
        let before = routes.len();
        routes.retain(|r| r.path != path);
        if routes.len() == before {
            return Err(format!("Route '{path}' not found"));
        }
    }
    state.routes_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
    commit(state, "Route removed").await
}

pub(super) fn request_restart(state: &DashboardState) {
    tracing::info!("Restart requested via dashboard");
    state.restart_requested.store(true, std::sync::atomic::Ordering::SeqCst);

    let cancel = state.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        cancel.cancel();
    });
}

/// Persist the current backend and route configurations to the config YAML file.
async fn persist_config(state: &DashboardState) -> anyhow::Result<()> {
    let path = Path::new(&state.config_path);
    let mut config: GatewayConfig = crate::config::load_config(path)?;
    config.backends = state.backend_manager.get_configs();
    config.routes = state.routes.read().await.clone();
    crate::config::save_config(path, &config)?;
    Ok(())
}

/// Subject of a valid gateway JWT, or `None`.
pub(super) fn jwt_subject(state: &DashboardState, token: &str) -> Option<String> {
    state.oauth_server.as_ref()?.validate_jwt(token).ok().map(|(subject, ..)| subject)
}

pub(super) const BAD_TOKEN: &str = "Token invalid or expired";

/// Returns the search results and the elapsed milliseconds.
pub(super) async fn search_tools(
    state: &DashboardState,
    token: &str,
    query: &str,
    limit: usize,
) -> Result<(Vec<ToolSearchResult>, u64), String> {
    let user = jwt_subject(state, token).ok_or(BAD_TOKEN)?;
    let index = state.tool_index.as_ref().ok_or("tool index not available")?;
    let start = Instant::now();

    if !index.has_valid_cache(&user) {
        if let Ok(tools) = state.backend_manager.list_tools_filtered(Some(token), None).await {
            let _ = index.rebuild_user(&user, tools).await;
        }
    }

    let results = index
        .search(&user, query, Some(limit), None)
        .await
        .map_err(|e| e.to_string())?;
    Ok((results, start.elapsed().as_millis() as u64))
}

/// All tools visible to the token, grouped by backend.
pub(super) async fn grouped_tools(state: &DashboardState, token: &str) -> Result<BTreeMap<String, Vec<Value>>, String> {
    jwt_subject(state, token).ok_or(BAD_TOKEN)?;
    let tools = state
        .backend_manager
        .list_tools_filtered(Some(token), None)
        .await
        .map_err(|e| e.to_string())?;

    let mut grouped = BTreeMap::<String, Vec<Value>>::new();
    for tool in &tools {
        let name = tool.name.as_ref();
        let (backend, short_name) = name.split_once("__").unwrap_or(("unknown", name));
        grouped.entry(backend.to_string()).or_default().push(json!({
            "name": name,
            "short_name": short_name,
            "description": tool.description.as_deref().unwrap_or(""),
            "input_schema": serde_json::to_value(&*tool.input_schema).unwrap_or_default(),
        }));
    }
    Ok(grouped)
}

pub(super) async fn execute_tool(
    state: &DashboardState,
    token: &str,
    name: &str,
    arguments: Map<String, Value>,
) -> (Result<Value, String>, u64) {
    if jwt_subject(state, token).is_none() {
        return (Err("invalid token".into()), 0);
    }
    let start = Instant::now();
    let result = state
        .backend_manager
        .call_tool(name, Some(arguments), Some(token))
        .await
        .map(|r| serde_json::to_value(&r).unwrap_or_default())
        .map_err(|e| e.to_string());
    (result, start.elapsed().as_millis() as u64)
}

/// Validate and write the config file; the file watcher applies it.
pub(super) async fn save_config_text(state: &DashboardState, body: &str) -> Result<String, String> {
    serde_yaml::from_str::<GatewayConfig>(body)
        .map_err(|e| format!("Invalid config: {e}"))?;
    tokio::fs::write(&state.config_path, body)
        .await
        .map_err(|e| e.to_string())?;
    Ok("Config saved. File watcher will apply changes.".into())
}
