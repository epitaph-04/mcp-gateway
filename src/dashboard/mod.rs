pub mod metrics_ts;
pub mod log_buffer;
pub mod health_timeline;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Path as AxumPath, State};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::Router;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures::stream::{self, Stream};
use serde::Deserialize;
use tokio::sync::{broadcast, RwLock};
use tokio_util::sync::CancellationToken;
use tower_http::services::ServeDir;

use crate::auth::oauth_server::OAuthServer;
use crate::auth::revocation::TokenBlacklist;
use crate::backend::BackendManager;
use crate::config::{
    BackendConfig, CircuitBreakerConfig, GatewayConfig, RouteConfig, TransportConfig,
};
use crate::discovery::index::ToolIndex;
use crate::gateway::GatewayMetrics;

use crate::middleware::audit_buffer::AuditBuffer;

/// Shared state for dashboard handlers.
#[derive(Clone)]
pub struct DashboardState {
    pub backend_manager: Arc<BackendManager>,
    pub metrics: Arc<GatewayMetrics>,
    pub audit_buffer: Arc<AuditBuffer>,
    pub start_time: Instant,
    pub config_path: String,
    /// Broadcast channel: any sender fires to wake all SSE clients.
    pub notify_tx: broadcast::Sender<()>,
    /// Virtual routes (mutable for dashboard CRUD).
    pub routes: Arc<RwLock<Vec<RouteConfig>>>,
    /// Tracks whether routes have been modified since startup (requires restart).
    pub routes_dirty: Arc<std::sync::atomic::AtomicBool>,
    /// Cancellation token to trigger graceful shutdown (for restart).
    pub cancel: CancellationToken,
    /// Set to true when a restart (not just shutdown) is requested.
    pub restart_requested: Arc<std::sync::atomic::AtomicBool>,
    /// Token blacklist for revocation.
    pub token_blacklist: Arc<TokenBlacklist>,
    /// OAuth server for token validation in playground.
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

/// Request body for adding a route.
#[derive(Debug, Deserialize)]
pub struct RouteRequest {
    pub path: String,
    pub backends: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// Request body for adding or updating a backend.
#[derive(Debug, Deserialize)]
pub struct BackendRequest {
    pub name: String,
    pub transport: TransportRequest,
    #[serde(default = "default_health_check_interval")]
    pub health_check_interval_secs: u64,
    #[serde(default)]
    pub circuit_breaker: Option<CircuitBreakerRequest>,
}

fn default_health_check_interval() -> u64 {
    30
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TransportRequest {
    Http { url: String },
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: HashMap<String, String>,
    },
}

#[derive(Debug, Deserialize)]
pub struct CircuitBreakerRequest {
    pub failure_threshold: Option<u32>,
    pub recovery_timeout_secs: Option<u64>,
}

impl BackendRequest {
    fn into_config(self) -> BackendConfig {
        let transport = match self.transport {
            TransportRequest::Http { url } => TransportConfig::Http { url },
            TransportRequest::Stdio { command, args, env } => {
                TransportConfig::Stdio { command, args, env }
            }
        };
        let circuit_breaker = match self.circuit_breaker {
            Some(cb) => CircuitBreakerConfig {
                failure_threshold: cb.failure_threshold.unwrap_or(5),
                recovery_timeout_secs: cb.recovery_timeout_secs.unwrap_or(30),
            },
            None => CircuitBreakerConfig::default(),
        };
        BackendConfig {
            name: self.name,
            transport,
            health_check_interval_secs: self.health_check_interval_secs,
            circuit_breaker,
            timeout_secs: 30,
            retry: crate::config::RetryConfig::default(),
        }
    }
}

/// Build the dashboard router with all routes.
/// `static_dir` is the path to the built SolidJS dashboard assets (dashboard-ui/dist).
pub fn router(state: DashboardState, static_dir: &str) -> Router {
    let index_path = format!("{}/index.html", static_dir);

    Router::new()
        .route("/dashboard", get({
            let path = index_path.clone();
            move || serve_index(path.clone())
        }))
        .route("/dashboard/oauth/callback", get(|| async {
            axum::response::Html(r#"<!DOCTYPE html>
<html><head><title>OAuth Callback</title></head><body><p>Completing login...</p>
<script>
(async()=>{const p=new URLSearchParams(location.search),code=p.get('code'),err=p.get('error');
if(err){document.body.innerHTML='<p style="color:red">'+err+'</p>';return}
if(!code){document.body.innerHTML='<p style="color:red">No code</p>';return}
const v=opener?.sessionStorage?.getItem('pkce_verifier')||'',c=opener?.sessionStorage?.getItem('oauth_client_id')||'';
if(!v||!c){document.body.innerHTML='<p style="color:red">Missing PKCE data. Try again.</p>';return}
const r=await fetch('/oauth/token',{method:'POST',headers:{'Content-Type':'application/x-www-form-urlencoded'},
body:new URLSearchParams({grant_type:'authorization_code',code,client_id:c,redirect_uri:location.origin+'/dashboard/oauth/callback',code_verifier:v})});
const d=await r.json();
if(d.access_token){localStorage.setItem('mcp_playground_token',d.access_token);
opener?.postMessage({type:'oauth_token',token:d.access_token},'*');
document.body.innerHTML='<p style="color:green">✓ Logged in! Closing...</p>';setTimeout(()=>close(),1000)}
else{document.body.innerHTML='<p style="color:red">'+(d.error_description||d.error||'failed')+'</p>'}
})();
</script></body></html>"#)
        }))
        .route("/api/stream", get(api_stream))
        .route("/api/status", get(api_status))
        .route("/api/audit", get(api_audit))
        .route("/api/backends", get(api_backends))
        .route("/api/backends", post(api_add_backend))
        .route("/api/backends/{name}", put(api_update_backend))
        .route("/api/backends/{name}", delete(api_delete_backend))
        .route("/api/routes", get(api_routes))
        .route("/api/routes", post(api_add_route))
        .route("/api/routes/{*path}", delete(api_delete_route))
        .route("/api/restart", post(api_restart))
        .route("/api/tokens/revoke", post(api_revoke_token))
        .route("/api/playground/search", post(api_playground_search))
        .route("/api/playground/execute", post(api_playground_execute))
        .route("/api/playground/tools", get(api_playground_tools))
        .route("/api/analytics", get(api_analytics))
        .route("/api/logs", get(api_logs))
        .route("/api/health-timeline", get(api_health_timeline))
        .route("/api/sessions", get(api_sessions))
        .route("/api/config", get(api_config_get))
        .route("/api/config", put(api_config_put))
        .fallback_service(ServeDir::new(static_dir))
        .with_state(state)
}

async fn serve_index(path: String) -> impl axum::response::IntoResponse {
    match tokio::fs::read_to_string(&path).await {
        Ok(html) => axum::response::Html(html).into_response(),
        Err(_) => (
            axum::http::StatusCode::NOT_FOUND,
            "Dashboard not found. Run 'bun run build' in dashboard-ui/",
        ).into_response(),
    }
}

/// SSE endpoint: pushes a full status snapshot to the browser whenever
/// something changes (backend CRUD, audit event) or every 15 s as a heartbeat.
async fn api_stream(
    State(state): State<DashboardState>,
) -> Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>> {
    let rx = state.notify_tx.subscribe();
    let cancel = state.cancel.clone();

    let s = stream::unfold(
        (state, rx, cancel),
        |(state, mut rx, cancel)| async move {
            // Wait for a notification, a 15-second heartbeat, or cancellation.
            let triggered = tokio::select! {
                _ = rx.recv() => true,
                _ = tokio::time::sleep(std::time::Duration::from_secs(15)) => true,
                _ = cancel.cancelled() => return None,
            };

            if !triggered {
                return None;
            }

            let backends = state.backend_manager.backend_statuses().await;
            let metrics = state.metrics.snapshot();
            let audit_events = state.audit_buffer.recent(100);
            let uptime_secs = state.start_time.elapsed().as_secs();

            let routes_data = state.routes.read().await;
            let routes: Vec<serde_json::Value> = routes_data.iter().map(|r| {
                serde_json::json!({ "path": r.path, "backends": r.backends, "description": r.description })
            }).collect();
            let routes_dirty = state.routes_dirty.load(std::sync::atomic::Ordering::Relaxed);
            drop(routes_data);

            let data = serde_json::json!({
                "total_backends": state.backend_manager.backend_count(),
                "healthy_backends": state.backend_manager.healthy_count().await,
                "metrics": metrics,
                "backends": backends,
                "routes": routes,
                "routes_dirty": routes_dirty,
                "uptime_secs": uptime_secs,
                "audit": { "events": audit_events },
            });

            let event = Event::default()
                .event("update")
                .data(data.to_string());

            Some((Ok(event), (state, rx, cancel)))
        },
    );

    Sse::new(s).keep_alive(KeepAlive::default())
}

/// JSON API: full gateway status snapshot.
async fn api_status(
    State(state): State<DashboardState>,
) -> axum::response::Json<serde_json::Value> {
    let backends = state.backend_manager.backend_statuses().await;
    let metrics = state.metrics.snapshot();
    let uptime_secs = state.start_time.elapsed().as_secs();

    let routes_data = state.routes.read().await;
    let routes: Vec<serde_json::Value> = routes_data.iter().map(|r| {
        serde_json::json!({ "path": r.path, "backends": r.backends, "description": r.description })
    }).collect();
    let routes_dirty = state.routes_dirty.load(std::sync::atomic::Ordering::Relaxed);

    let audit_events = state.audit_buffer.recent(100);

    axum::response::Json(serde_json::json!({
        "total_backends": state.backend_manager.backend_count(),
        "healthy_backends": state.backend_manager.healthy_count().await,
        "metrics": metrics,
        "backends": backends,
        "routes": routes,
        "routes_dirty": routes_dirty,
        "uptime_secs": uptime_secs,
        "audit": { "events": audit_events },
    }))
}

/// JSON API: recent audit events.
async fn api_audit(
    State(state): State<DashboardState>,
) -> axum::response::Json<serde_json::Value> {
    let events = state.audit_buffer.recent(100);
    axum::response::Json(serde_json::json!({
        "events": events,
    }))
}

/// JSON API: per-backend details.
async fn api_backends(
    State(state): State<DashboardState>,
) -> axum::response::Json<serde_json::Value> {
    let backends = state.backend_manager.backend_statuses().await;
    axum::response::Json(serde_json::json!({
        "backends": backends,
    }))
}

/// POST /api/backends — add a new backend.
async fn api_add_backend(
    State(state): State<DashboardState>,
    axum::Json(request): axum::Json<BackendRequest>,
) -> axum::response::Result<axum::response::Json<serde_json::Value>> {
    let config = request.into_config();
    let name = config.name.clone();

    state
        .backend_manager
        .add_backend(config)
        .await
        .map_err(|e| {
            (
                axum::http::StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({ "error": e.to_string() })),
            )
        })?;

    persist_config(&state).await.map_err(|e| {
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": format!("Backend added but config save failed: {}", e) })),
        )
    })?;

    let _ = state.notify_tx.send(());

    Ok(axum::response::Json(serde_json::json!({
        "status": "ok",
        "message": format!("Backend '{}' added", name),
    })))
}

/// PUT /api/backends/:name — update an existing backend.
async fn api_update_backend(
    State(state): State<DashboardState>,
    AxumPath(name): AxumPath<String>,
    axum::Json(mut request): axum::Json<BackendRequest>,
) -> axum::response::Result<axum::response::Json<serde_json::Value>> {
    // Override the request name with the URL path parameter
    request.name = name.clone();
    let config = request.into_config();

    state
        .backend_manager
        .update_backend(config)
        .await
        .map_err(|e| {
            (
                axum::http::StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({ "error": e.to_string() })),
            )
        })?;

    persist_config(&state).await.map_err(|e| {
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": format!("Backend updated but config save failed: {}", e) })),
        )
    })?;

    let _ = state.notify_tx.send(());

    Ok(axum::response::Json(serde_json::json!({
        "status": "ok",
        "message": format!("Backend '{}' updated", name),
    })))
}

/// DELETE /api/backends/:name — remove a backend.
async fn api_delete_backend(
    State(state): State<DashboardState>,
    AxumPath(name): AxumPath<String>,
) -> axum::response::Result<axum::response::Json<serde_json::Value>> {
    state
        .backend_manager
        .remove_backend(&name)
        .await
        .map_err(|e| {
            (
                axum::http::StatusCode::NOT_FOUND,
                axum::Json(serde_json::json!({ "error": e.to_string() })),
            )
        })?;

    persist_config(&state).await.map_err(|e| {
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": format!("Backend removed but config save failed: {}", e) })),
        )
    })?;

    let _ = state.notify_tx.send(());

    Ok(axum::response::Json(serde_json::json!({
        "status": "ok",
        "message": format!("Backend '{}' removed", name),
    })))
}

/// JSON API: virtual routes configuration.
async fn api_routes(
    State(state): State<DashboardState>,
) -> axum::response::Json<serde_json::Value> {
    let routes_data = state.routes.read().await;
    let routes: Vec<serde_json::Value> = routes_data.iter().map(|r| {
        serde_json::json!({ "path": r.path, "backends": r.backends, "description": r.description })
    }).collect();
    let routes_dirty = state.routes_dirty.load(std::sync::atomic::Ordering::Relaxed);
    axum::response::Json(serde_json::json!({ "routes": routes, "routes_dirty": routes_dirty }))
}

/// POST /api/routes — add a new virtual route.
async fn api_add_route(
    State(state): State<DashboardState>,
    axum::Json(request): axum::Json<RouteRequest>,
) -> axum::response::Result<axum::response::Json<serde_json::Value>> {
    if request.path.is_empty() || !request.path.starts_with('/') {
        return Err((axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({ "error": "Path must start with '/'" }))).into());
    }
    if request.backends.is_empty() {
        return Err((axum::http::StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({ "error": "At least one backend is required" }))).into());
    }

    let route = RouteConfig {
        path: request.path.clone(),
        backends: request.backends,
        description: request.description,
    };

    {
        let mut routes = state.routes.write().await;
        if routes.iter().any(|r| r.path == route.path) {
            return Err((axum::http::StatusCode::CONFLICT,
                axum::Json(serde_json::json!({ "error": format!("Route '{}' already exists", route.path) }))).into());
        }
        routes.push(route);
    }

    state.routes_dirty.store(true, std::sync::atomic::Ordering::Relaxed);

    persist_config(&state).await.map_err(|e| {
        (axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": format!("Route added but config save failed: {}", e) })))
    })?;

    let _ = state.notify_tx.send(());

    Ok(axum::response::Json(serde_json::json!({
        "status": "ok",
        "message": format!("Route '{}' added (restart required to activate)", request.path),
    })))
}

/// DELETE /api/routes/:path — remove a virtual route.
async fn api_delete_route(
    State(state): State<DashboardState>,
    AxumPath(path): AxumPath<String>,
) -> axum::response::Result<axum::response::Json<serde_json::Value>> {
    let route_path = format!("/{}", path);
    {
        let mut routes = state.routes.write().await;
        let before = routes.len();
        routes.retain(|r| r.path != route_path);
        if routes.len() == before {
            return Err((axum::http::StatusCode::NOT_FOUND,
                axum::Json(serde_json::json!({ "error": format!("Route '{}' not found", route_path) }))).into());
        }
    }

    state.routes_dirty.store(true, std::sync::atomic::Ordering::Relaxed);

    persist_config(&state).await.map_err(|e| {
        (axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": format!("Route removed but config save failed: {}", e) })))
    })?;

    let _ = state.notify_tx.send(());

    Ok(axum::response::Json(serde_json::json!({
        "status": "ok",
        "message": format!("Route '{}' removed (restart required to deactivate)", route_path),
    })))
}

/// POST /api/restart — gracefully restart the gateway.
async fn api_restart(
    State(state): State<DashboardState>,
) -> axum::response::Json<serde_json::Value> {
    tracing::info!("Restart requested via dashboard");
    state.restart_requested.store(true, std::sync::atomic::Ordering::SeqCst);

    let cancel = state.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        cancel.cancel();
    });

    axum::response::Json(serde_json::json!({
        "status": "ok",
        "message": "Gateway is restarting...",
    }))
}

/// POST /api/tokens/revoke — revoke a token.
async fn api_revoke_token(
    State(state): State<DashboardState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> axum::response::Json<serde_json::Value> {
    let token_id = body
        .get("token")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    if token_id.is_empty() {
        return axum::response::Json(serde_json::json!({
            "status": "error",
            "message": "Missing 'token' field",
        }));
    }

    state.token_blacklist.revoke_by_token(token_id);
    tracing::info!("Token revoked via dashboard API");

    axum::response::Json(serde_json::json!({
        "status": "ok",
        "message": "Token revoked",
        "blacklist_size": state.token_blacklist.len(),
    }))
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

// ── Playground endpoints ──

#[derive(Debug, Deserialize)]
struct PlaygroundSearchRequest {
    query: String,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct PlaygroundExecuteRequest {
    name: String,
    arguments: Option<serde_json::Map<String, serde_json::Value>>,
}

fn extract_bearer(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .map(|t| t.to_string())
}

async fn api_playground_search(
    State(state): State<DashboardState>,
    headers: axum::http::HeaderMap,
    axum::Json(req): axum::Json<PlaygroundSearchRequest>,
) -> axum::response::Response {
    let token = match extract_bearer(&headers) {
        Some(t) => t,
        None => return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({"error": "unauthorized"}))).into_response(),
    };

    let user = match state.oauth_server.as_ref().and_then(|s| s.validate_jwt(&token).ok()) {
        Some((sub, _email, _scopes)) => sub,
        None => return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({"error": "invalid token"}))).into_response(),
    };

    let index = match state.tool_index.as_ref() {
        Some(i) => i,
        None => return (axum::http::StatusCode::SERVICE_UNAVAILABLE, axum::Json(serde_json::json!({"error": "tool index not available"}))).into_response(),
    };

    let start = std::time::Instant::now();

    if !index.has_valid_cache(&user) {
        if let Ok(tools) = state.backend_manager.list_tools_filtered(Some(&token), None).await {
            let _ = index.rebuild_user(&user, tools).await;
        }
    }

    match index.search(&user, &req.query, req.limit, None).await {
        Ok(results) => {
            let elapsed_ms = start.elapsed().as_millis() as u64;
            axum::Json(serde_json::json!({"results": results, "elapsed_ms": elapsed_ms})).into_response()
        }
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, axum::Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

async fn api_playground_tools(
    State(state): State<DashboardState>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    let token = match extract_bearer(&headers) {
        Some(t) => t,
        None => return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({"error": "unauthorized"}))).into_response(),
    };

    if state.oauth_server.as_ref().and_then(|s| s.validate_jwt(&token).ok()).is_none() {
        return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({"error": "invalid token"}))).into_response();
    }

    match state.backend_manager.list_tools_filtered(Some(&token), None).await {
        Ok(tools) => {
            let mut grouped: HashMap<String, Vec<serde_json::Value>> = HashMap::new();
            for tool in &tools {
                let name = tool.name.as_ref();
                let (backend, tool_name) = name.split_once("__").unwrap_or(("unknown", name));
                grouped.entry(backend.to_string()).or_default().push(serde_json::json!({
                    "name": name,
                    "short_name": tool_name,
                    "description": tool.description.as_deref().unwrap_or(""),
                    "input_schema": serde_json::to_value(&*tool.input_schema).unwrap_or_default(),
                }));
            }
            let backends: Vec<serde_json::Value> = grouped.into_iter()
                .map(|(name, tools)| serde_json::json!({"name": name, "tool_count": tools.len(), "tools": tools}))
                .collect();
            axum::Json(serde_json::json!({"backends": backends})).into_response()
        }
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, axum::Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

async fn api_playground_execute(
    State(state): State<DashboardState>,
    headers: axum::http::HeaderMap,
    axum::Json(req): axum::Json<PlaygroundExecuteRequest>,
) -> axum::response::Response {
    let token = match extract_bearer(&headers) {
        Some(t) => t,
        None => return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({"error": "unauthorized"}))).into_response(),
    };

    if state.oauth_server.as_ref().and_then(|s| s.validate_jwt(&token).ok()).is_none() {
        return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({"error": "invalid token"}))).into_response();
    }

    let start = std::time::Instant::now();
    match state.backend_manager.call_tool(&req.name, req.arguments, Some(&token)).await {
        Ok(result) => {
            let elapsed_ms = start.elapsed().as_millis() as u64;
            let content = serde_json::to_value(&result).unwrap_or_default();
            axum::Json(serde_json::json!({"result": content, "elapsed_ms": elapsed_ms})).into_response()
        }
        Err(e) => {
            let elapsed_ms = start.elapsed().as_millis() as u64;
            (axum::http::StatusCode::BAD_REQUEST, axum::Json(serde_json::json!({"error": e.to_string(), "elapsed_ms": elapsed_ms}))).into_response()
        }
    }
}

async fn api_analytics(
    State(state): State<DashboardState>,
) -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "series": state.time_series.get_all()
    }))
}

async fn api_logs(
    State(state): State<DashboardState>,
) -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "entries": state.log_buffer.get_all()
    }))
}

async fn api_health_timeline(
    State(state): State<DashboardState>,
) -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "events": state.health_timeline.get_all(),
        "current": state.health_timeline.get_current_states(),
    }))
}

async fn api_sessions(
    State(state): State<DashboardState>,
) -> axum::Json<serde_json::Value> {
    let clients: Vec<serde_json::Value> = state.oauth_server.as_ref()
        .map(|s| s.list_clients().into_iter().map(|(id, name)| serde_json::json!({"client_id": id, "client_name": name})).collect())
        .unwrap_or_default();

    let caches: Vec<serde_json::Value> = state.tool_index.as_ref()
        .map(|idx| idx.list_caches().into_iter().map(|(user, count, age)| serde_json::json!({"user": user, "tool_count": count, "age_secs": age})).collect())
        .unwrap_or_default();

    axum::Json(serde_json::json!({
        "oauth_clients": clients,
        "index_caches": caches,
    }))
}

async fn api_config_get(
    State(state): State<DashboardState>,
) -> axum::response::Response {
    match tokio::fs::read_to_string(&state.config_path).await {
        Ok(content) => (axum::http::StatusCode::OK, [(axum::http::header::CONTENT_TYPE, "text/yaml")], content).into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, axum::Json(serde_json::json!({"error": e.to_string()}))).into_response(),
    }
}

async fn api_config_put(
    State(state): State<DashboardState>,
    body: String,
) -> axum::response::Response {
    // Validate YAML parses as a valid config
    if let Err(e) = serde_yaml::from_str::<GatewayConfig>(&body) {
        return (axum::http::StatusCode::BAD_REQUEST, axum::Json(serde_json::json!({"error": format!("Invalid config: {}", e)}))).into_response();
    }

    // Write to disk (config watcher will pick up changes)
    if let Err(e) = tokio::fs::write(&state.config_path, &body).await {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, axum::Json(serde_json::json!({"error": e.to_string()}))).into_response();
    }

    axum::Json(serde_json::json!({"status": "ok", "message": "Config saved. File watcher will apply changes."})).into_response()
}
