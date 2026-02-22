mod auth;
mod backend;
mod config;
mod dashboard;
mod error;
mod gateway;
mod middleware;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::routing::{get, post};
use axum::Router;
use clap::Parser;
use prometheus::Encoder;
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService,
    session::local::LocalSessionManager,
};
use tokio_util::sync::CancellationToken;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

use crate::auth::oauth_handlers;
use crate::auth::oauth_middleware::oauth_bearer_middleware;
use crate::auth::oauth_server::OAuthServer;
use crate::backend::BackendManager;
use crate::dashboard::audit_buffer::AuditBuffer;
use crate::dashboard::DashboardState;
use crate::gateway::{GatewayHandler, GatewayMetrics};
use crate::middleware::cache::CacheLayer;
use crate::middleware::rate_limit::GatewayRateLimiter;

#[derive(Parser, Debug)]
#[command(name = "mcp-gateway", version, about = "MCP Gateway - Aggregating proxy for MCP servers")]
struct Cli {
    /// Path to the configuration file
    #[arg(short, long, default_value = "config.yaml")]
    config: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    // Load configuration
    let config = config::load_config(std::path::Path::new(&cli.config))?;

    // Initialize logging
    init_logging(&config.logging);

    tracing::info!("Starting MCP Gateway v{}", env!("CARGO_PKG_VERSION"));

    let cancel = CancellationToken::new();
    let start_time = std::time::Instant::now();

    // Set up Prometheus registry
    let registry = prometheus::Registry::new();
    let metrics = Arc::new(GatewayMetrics::new());
    metrics.register(&registry);

    // Set up cache layer
    let cache = Arc::new(CacheLayer::new(&config.cache));

    // Set up cache invalidation channel
    let (invalidation_tx, invalidation_rx) = tokio::sync::mpsc::channel(256);

    // Start cache invalidation listener
    backend::start_cache_invalidation_listener(invalidation_rx, Arc::clone(&cache), cancel.clone());

    // Set up backend manager and connect to backends
    let backend_manager = Arc::new(BackendManager::new(
        invalidation_tx,
        Arc::clone(&metrics),
        cancel.clone(),
    ));
    backend_manager.connect_all(&config.backends).await?;

    // Update metrics
    metrics
        .connected_backends
        .set(backend_manager.backend_count() as i64);

    // Start health checks (also updates Prometheus metrics each cycle)
    backend_manager.start_health_checks(&config.backends);

    // Set up rate limiter
    let rate_limiter = Arc::new(GatewayRateLimiter::new(
        &config.rate_limit.per_client,
        &config.rate_limit.per_backend,
    ));

    // Set up audit buffer for dashboard
    let (audit_buffer_inner, audit_notify_tx) = AuditBuffer::new(1000);
    let audit_buffer = Arc::new(audit_buffer_inner);

    // Determine auth mode
    let oauth_enabled = config
        .oauth_server
        .as_ref()
        .map(|o| o.enabled)
        .unwrap_or(false);

    // Set up OAuth proxy server
    let oauth_server = if oauth_enabled {
        let oauth_config = config.oauth_server.clone().unwrap();
        let issuer = oauth_config
            .issuer
            .clone()
            .unwrap_or_else(|| {
                let host = if config.server.host == "0.0.0.0" {
                    "127.0.0.1"
                } else {
                    &config.server.host
                };
                format!("http://{}:{}", host, config.server.port)
            });
        let server = OAuthServer::new(oauth_config, issuer, cancel.clone()).await?;
        tracing::info!("OAuth2 proxy server enabled");
        Some(server)
    } else {
        None
    };

    if !oauth_enabled {
        tracing::warn!("Authentication is disabled");
    }

    // Create the MCP StreamableHttpService
    let gateway_handler = GatewayHandler {
        backend_manager: Arc::clone(&backend_manager),
        cache: Arc::clone(&cache),
        rate_limiter: Arc::clone(&rate_limiter),
        metrics: Arc::clone(&metrics),
        audit_buffer: Arc::clone(&audit_buffer),
    };

    let streamable_http_config = StreamableHttpServerConfig {
        stateful_mode: false,
        cancellation_token: cancel.clone(),
        ..Default::default()
    };

    let mcp_service = StreamableHttpService::new(
        move || Ok(gateway_handler.clone()),
        LocalSessionManager::default().into(),
        streamable_http_config,
    );

    // Build the axum router
    let mcp_path = config.server.mcp_path.clone();
    let health_path = config.server.health_path.clone();
    let metrics_path = config.server.metrics_path.clone();

    let registry_for_metrics = Arc::new(registry);
    let backend_manager_for_health = Arc::clone(&backend_manager);
    let metrics_for_health = Arc::clone(&metrics);

    // MCP endpoint — StreamableHttpService is a Tower Service, use nest_service
    let mcp_router = if let Some(ref oauth_srv) = oauth_server {
        Router::new()
            .nest_service(&mcp_path, mcp_service)
            .layer(axum::middleware::from_fn_with_state(
                Arc::clone(oauth_srv),
                oauth_bearer_middleware,
            ))
    } else {
        // No auth
        Router::new().nest_service(&mcp_path, mcp_service)
    };

    // Set up dashboard routes (if enabled)
    let dashboard_router = if config.dashboard.enabled {
        let dashboard_state = DashboardState {
            backend_manager: Arc::clone(&backend_manager),
            metrics: Arc::clone(&metrics),
            audit_buffer: Arc::clone(&audit_buffer),
            start_time,
            config_path: cli.config.clone(),
            notify_tx: audit_notify_tx.clone(),
        };
        Some(dashboard::router(dashboard_state))
    } else {
        None
    };

    let mut app = Router::new()
        // Health endpoint
        .route(
            &health_path,
            get({
                let bm = backend_manager_for_health;
                let m = metrics_for_health;
                move || health_handler(bm, m)
            }),
        )
        // Metrics endpoint
        .route(
            &metrics_path,
            get({
                let reg = Arc::clone(&registry_for_metrics);
                move || metrics_handler(reg)
            }),
        )
        // MCP endpoint
        .merge(mcp_router);

    // OAuth routes (Mode B only)
    if let Some(ref oauth_srv) = oauth_server {
        // OAuth metadata and token endpoints with CORS (needed for browser-based flows)
        let oauth_router = Router::new()
            .route(
                "/.well-known/oauth-authorization-server",
                get(oauth_handlers::metadata_handler),
            )
            .route(
                "/.well-known/oauth-protected-resource",
                get(oauth_handlers::resource_metadata_handler),
            )
            .route("/oauth/register", post(oauth_handlers::register_handler))
            .route("/oauth/token", post(oauth_handlers::token_handler))
            .layer(CorsLayer::permissive())
            .with_state(Arc::clone(oauth_srv));

        // Authorize and callback routes (browser-only, no CORS needed)
        let authorize_router = Router::new()
            .route(
                "/oauth/authorize",
                get(oauth_handlers::authorize_get),
            )
            .route(
                "/auth/callback",
                get(oauth_handlers::callback_handler),
            )
            .with_state(Arc::clone(oauth_srv));

        app = app.merge(oauth_router).merge(authorize_router);
        tracing::info!("OAuth2 endpoints registered");
    }

    // Merge dashboard routes if enabled
    if let Some(dashboard) = dashboard_router {
        app = app.merge(dashboard);
        tracing::info!("Dashboard enabled at /dashboard");
    }

    let app = app
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    // Start the server
    let addr = SocketAddr::new(
        config.server.host.parse()?,
        config.server.port,
    );

    tracing::info!(%addr, "MCP Gateway listening");

    let listener = tokio::net::TcpListener::bind(addr).await?;

    // Graceful shutdown
    let cancel_for_shutdown = cancel.clone();
    tokio::spawn(async move {
        tokio::signal::ctrl_c()
            .await
            .expect("Failed to install CTRL+C handler");
        tracing::info!("Received CTRL+C, shutting down...");
        cancel_for_shutdown.cancel();
    });

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            cancel.cancelled().await;
        })
        .await?;

    // Explicitly shut down all backends (kills stdio child processes)
    backend_manager.shutdown_all().await;

    tracing::info!("MCP Gateway shut down");
    Ok(())
}

/// Health check endpoint handler.
async fn health_handler(
    backend_manager: Arc<BackendManager>,
    metrics: Arc<GatewayMetrics>,
) -> axum::response::Json<serde_json::Value> {
    let total = backend_manager.backend_count();
    let healthy = backend_manager.healthy_count().await;

    metrics.connected_backends.set(total as i64);
    metrics.healthy_backends.set(healthy as i64);

    axum::response::Json(serde_json::json!({
        "status": if healthy > 0 { "healthy" } else { "degraded" },
        "backends": {
            "total": total,
            "healthy": healthy,
            "names": backend_manager.backend_names(),
        }
    }))
}

/// Prometheus metrics endpoint handler.
async fn metrics_handler(
    registry: Arc<prometheus::Registry>,
) -> String {
    let mut buffer = Vec::new();
    let encoder = prometheus::TextEncoder::new();
    let metric_families = registry.gather();
    encoder.encode(&metric_families, &mut buffer).unwrap();
    String::from_utf8(buffer).unwrap()
}

/// Initialize tracing/logging based on configuration.
fn init_logging(config: &config::LoggingConfig) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(&config.level));

    match config.format.as_str() {
        "json" => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .json()
                .init();
        }
        _ => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .init();
        }
    }
}
