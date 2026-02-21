pub mod audit_buffer;
pub mod components;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Path as AxumPath, State};
use axum::response::Html;
use axum::routing::{delete, get, post, put};
use axum::Router;
use serde::Deserialize;

use crate::backend::BackendManager;
use crate::config::{
    BackendConfig, CircuitBreakerConfig, GatewayConfig, TransportConfig,
};
use crate::gateway::GatewayMetrics;

use self::audit_buffer::AuditBuffer;
use self::components::{render_dashboard, DashboardProps};

/// Shared state for dashboard handlers.
#[derive(Clone)]
pub struct DashboardState {
    pub backend_manager: Arc<BackendManager>,
    pub metrics: Arc<GatewayMetrics>,
    pub audit_buffer: Arc<AuditBuffer>,
    pub start_time: Instant,
    pub config_path: String,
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
        }
    }
}

/// Build the dashboard router with all routes.
pub fn router(state: DashboardState) -> Router {
    Router::new()
        .route("/dashboard", get(dashboard_handler))
        .route("/api/status", get(api_status))
        .route("/api/audit", get(api_audit))
        .route("/api/backends", get(api_backends))
        .route("/api/backends", post(api_add_backend))
        .route("/api/backends/{name}", put(api_update_backend))
        .route("/api/backends/{name}", delete(api_delete_backend))
        .with_state(state)
}

/// SSR-rendered HTML dashboard page.
async fn dashboard_handler(State(state): State<DashboardState>) -> Html<String> {
    let backends = state.backend_manager.backend_statuses().await;
    let metrics = state.metrics.snapshot();
    let audit_events = state.audit_buffer.recent(100);
    let uptime_secs = state.start_time.elapsed().as_secs();

    let props = DashboardProps {
        backends,
        metrics,
        audit_events,
        uptime_secs,
    };

    Html(render_dashboard(&props))
}

/// JSON API: full gateway status snapshot.
async fn api_status(
    State(state): State<DashboardState>,
) -> axum::response::Json<serde_json::Value> {
    let backends = state.backend_manager.backend_statuses().await;
    let metrics = state.metrics.snapshot();
    let uptime_secs = state.start_time.elapsed().as_secs();

    axum::response::Json(serde_json::json!({
        "total_backends": state.backend_manager.backend_count(),
        "healthy_backends": state.backend_manager.healthy_count().await,
        "metrics": metrics,
        "backends": backends,
        "uptime_secs": uptime_secs,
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

    persist_config(&state).map_err(|e| {
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": format!("Backend added but config save failed: {}", e) })),
        )
    })?;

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

    persist_config(&state).map_err(|e| {
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": format!("Backend updated but config save failed: {}", e) })),
        )
    })?;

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

    persist_config(&state).map_err(|e| {
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(serde_json::json!({ "error": format!("Backend removed but config save failed: {}", e) })),
        )
    })?;

    Ok(axum::response::Json(serde_json::json!({
        "status": "ok",
        "message": format!("Backend '{}' removed", name),
    })))
}

/// Persist the current backend configurations to the config YAML file.
fn persist_config(state: &DashboardState) -> anyhow::Result<()> {
    let path = Path::new(&state.config_path);
    let mut config: GatewayConfig = crate::config::load_config(path)?;
    config.backends = state.backend_manager.get_configs();
    crate::config::save_config(path, &config)?;
    Ok(())
}
