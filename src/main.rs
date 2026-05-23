mod auth;
mod backend;
mod config;
mod config_watcher;
mod dashboard;
mod discovery;
mod error;
mod gateway;
mod middleware;
mod tenant;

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
use crate::auth::oauth_middleware::{oauth_bearer_middleware, AuthState};
use crate::auth::oauth_server::OAuthServer;
use crate::backend::BackendManager;
use crate::middleware::audit_buffer::AuditBuffer;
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

    // Initialize logging (with optional OpenTelemetry)
    let log_buffer = Arc::new(crate::dashboard::log_buffer::LogBuffer::new());
    init_logging(&config.logging, &config.tracing, Arc::clone(&log_buffer));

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

    // Set up backend manager and connect to backends
    let backend_manager = Arc::new(BackendManager::new(
        invalidation_tx,
        Arc::clone(&metrics),
        cancel.clone(),
    ));
    backend_manager.connect_all(&config.backends).await?;

    // Update per-backend metrics
    for name in backend_manager.backend_names() {
        metrics.connected_backends.with_label_values(&[&name]).set(1);
    }

    // Start health checks (also updates Prometheus metrics each cycle)
    backend_manager.start_health_checks(&config.backends);

    // Set up semantic tool discovery index (if enabled).
    // The embedding model is loaded at startup; per-user tool indexes are built
    // lazily on the first search_tools call using each user's OAuth token.
    let tool_index = if config.tool_discovery.enabled {
        tracing::info!("Initializing tool discovery embedding model...");
        match discovery::index::ToolIndex::new(&config.tool_discovery) {
            Ok(index) => {
                tracing::info!("Tool discovery enabled (per-user indexes built on first search)");
                Some(Arc::new(index))
            }
            Err(e) => {
                tracing::error!(error = %e, "Failed to initialize tool discovery; continuing without it");
                None
            }
        }
    } else {
        tracing::info!("Tool discovery disabled");
        None
    };

    // Start cache invalidation listener (after tool_index is created so it can clear caches)
    backend::start_cache_invalidation_listener(
        invalidation_rx,
        Arc::clone(&cache),
        cancel.clone(),
        tool_index.clone(),
    );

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

    // Set up per-tool authorization policy engine
    let policy_engine = if !config.authorization.rules.is_empty() {
        tracing::info!("Per-tool authorization policies enabled ({} rules)", config.authorization.rules.len());
        Some(Arc::new(auth::policy::PolicyEngine::new(&config.authorization)))
    } else {
        None
    };

    // Set up schema validation
    let schema_validator = if config.validation.enabled {
        tracing::info!("Tool input schema validation enabled");
        Some(Arc::new(middleware::validation::SchemaValidator::new()))
    } else {
        None
    };

    // Set up tenant registry and quota tracker
    let (tenant_registry, quota_tracker) = if !config.tenants.is_empty() {
        tracing::info!("Multi-tenancy enabled ({} tenants)", config.tenants.len());
        let registry = Arc::new(tenant::TenantRegistry::new(&config.tenants));
        let tracker = Arc::new(tenant::quota::QuotaTracker::new());
        tenant::quota::QuotaTracker::start_reset_task(Arc::clone(&tracker), cancel.clone());
        (Some(registry), Some(tracker))
    } else {
        (None, None)
    };

    // Set up token blacklist
    let token_blacklist = Arc::new(auth::revocation::TokenBlacklist::new(
        std::time::Duration::from_secs(86400),
    ));
    auth::revocation::TokenBlacklist::start_cleanup_task(
        Arc::clone(&token_blacklist),
        std::time::Duration::from_secs(300),
        cancel.clone(),
    );

    // Build auth state for middleware (combines OAuth server + token blacklist)
    let auth_state = oauth_server.as_ref().map(|srv| AuthState {
        oauth_server: Arc::clone(srv),
        token_blacklist: Arc::clone(&token_blacklist),
    });

    // Create the default MCP StreamableHttpService (serves all backends)
    let gateway_handler = GatewayHandler {
        backend_manager: Arc::clone(&backend_manager),
        cache: Arc::clone(&cache),
        rate_limiter: Arc::clone(&rate_limiter),
        metrics: Arc::clone(&metrics),
        audit_buffer: Arc::clone(&audit_buffer),
        tool_index: tool_index.clone(),
        discovery_mode: config.tool_discovery.mode.clone(),
        route_backends: None,
        policy_engine: policy_engine.clone(),
        schema_validator: schema_validator.clone(),
        tenant_registry: tenant_registry.clone(),
        quota_tracker: quota_tracker.clone(),
    };

    let streamable_http_config = StreamableHttpServerConfig::default()
        .with_stateful_mode(false)
        .with_cancellation_token(cancel.clone())
        .disable_allowed_hosts();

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
    let mcp_router = if let Some(ref auth_st) = auth_state {
        Router::new()
            .nest_service(&mcp_path, mcp_service)
            .layer(axum::middleware::from_fn_with_state(
                auth_st.clone(),
                oauth_bearer_middleware,
            ))
    } else {
        // No auth
        Router::new().nest_service(&mcp_path, mcp_service)
    };

    // Create per-route MCP services for virtual routes
    let mut route_routers: Vec<Router> = Vec::new();
    for route in &config.routes {
        let route_handler = GatewayHandler {
            backend_manager: Arc::clone(&backend_manager),
            cache: Arc::clone(&cache),
            rate_limiter: Arc::clone(&rate_limiter),
            metrics: Arc::clone(&metrics),
            audit_buffer: Arc::clone(&audit_buffer),
            tool_index: tool_index.clone(),
            discovery_mode: route.tool_mode.clone().unwrap_or_else(|| config.tool_discovery.mode.clone()),
            route_backends: Some(route.backends.clone()),
            policy_engine: policy_engine.clone(),
            schema_validator: schema_validator.clone(),
            tenant_registry: tenant_registry.clone(),
            quota_tracker: quota_tracker.clone(),
        };

        let route_config = StreamableHttpServerConfig::default()
            .with_stateful_mode(false)
            .with_cancellation_token(cancel.clone())
            .disable_allowed_hosts();

        let route_service = StreamableHttpService::new(
            move || Ok(route_handler.clone()),
            LocalSessionManager::default().into(),
            route_config,
        );

        let route_router = if let Some(ref auth_st) = auth_state {
            Router::new()
                .nest_service(&route.path, route_service)
                .layer(axum::middleware::from_fn_with_state(
                    auth_st.clone(),
                    oauth_bearer_middleware,
                ))
        } else {
            Router::new().nest_service(&route.path, route_service)
        };

        tracing::info!(
            path = %route.path,
            backends = ?route.backends,
            description = ?route.description,
            "Registered virtual route"
        );

        route_routers.push(route_router);
    }

    // Shared flag for restart-via-dashboard
    let restart_requested = Arc::new(std::sync::atomic::AtomicBool::new(false));

    // Set up dashboard routes (if enabled)
    let dashboard_router = if config.dashboard.enabled {
        let dashboard_state = DashboardState {
            backend_manager: Arc::clone(&backend_manager),
            metrics: Arc::clone(&metrics),
            audit_buffer: Arc::clone(&audit_buffer),
            start_time,
            config_path: cli.config.clone(),
            notify_tx: audit_notify_tx.clone(),
            routes: Arc::new(tokio::sync::RwLock::new(config.routes.clone())),
            routes_dirty: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel: cancel.clone(),
            restart_requested: Arc::clone(&restart_requested),
            token_blacklist: Arc::clone(&token_blacklist),
            oauth_server: oauth_server.clone(),
            tool_index: tool_index.clone(),
            time_series: {
                let ts = Arc::new(crate::dashboard::metrics_ts::MetricsTimeSeries::new());
                crate::dashboard::metrics_ts::start_metrics_collection(
                    Arc::clone(&metrics),
                    Arc::clone(&ts),
                    cancel.clone(),
                );
                ts
            },
            log_buffer: Arc::clone(&log_buffer),
            health_timeline: {
                let ht = Arc::new(crate::dashboard::health_timeline::HealthTimeline::new());
                crate::dashboard::health_timeline::start_health_polling(
                    Arc::clone(&backend_manager),
                    Arc::clone(&ht),
                    cancel.clone(),
                );
                ht
            },
        };
        Some(dashboard::router(dashboard_state, &config.dashboard.static_dir))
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

    // Merge virtual route MCP endpoints
    for route_router in route_routers {
        app = app.merge(route_router);
    }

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

    // Start config file watcher for hot reload
    config_watcher::start_config_watcher(
        std::path::PathBuf::from(&cli.config),
        config.clone(),
        Arc::clone(&backend_manager),
        cancel.clone(),
    );

    let app = app
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    // Start the server
    let addr = SocketAddr::new(
        config.server.host.parse()?,
        config.server.port,
    );

    // Graceful shutdown
    let cancel_for_shutdown = cancel.clone();
    tokio::spawn(async move {
        tokio::signal::ctrl_c()
            .await
            .expect("Failed to install CTRL+C handler");
        tracing::info!("Received CTRL+C, shutting down...");
        cancel_for_shutdown.cancel();
    });

    // Start with TLS if configured
    #[cfg(feature = "tls")]
    if let Some(ref tls_config) = config.server.tls {
        let rustls_server_config = build_rustls_config(tls_config)?;
        let axum_tls_config = axum_server::tls_rustls::RustlsConfig::from_config(Arc::new(rustls_server_config));

        if tls_config.client_ca_cert_path.is_some() {
            tracing::info!(%addr, "MCP Gateway listening (HTTPS with mTLS)");
        } else {
            tracing::info!(%addr, "MCP Gateway listening (HTTPS)");
        }

        axum_server::bind_rustls(addr, axum_tls_config)
            .serve(app.into_make_service())
            .await?;
    } else {
        tracing::info!(%addr, "MCP Gateway listening");
        let listener = tokio::net::TcpListener::bind(addr).await?;
        axum::serve(listener, app)
            .with_graceful_shutdown(async move { cancel.cancelled().await })
            .await?;
    }

    #[cfg(not(feature = "tls"))]
    {
        tracing::info!(%addr, "MCP Gateway listening");
        let listener = tokio::net::TcpListener::bind(addr).await?;
        axum::serve(listener, app)
            .with_graceful_shutdown(async move { cancel.cancelled().await })
            .await?;
    }

    // Explicitly shut down all backends (kills stdio child processes)
    backend_manager.shutdown_all().await;

    // If restart was requested via dashboard, re-exec the same binary
    if restart_requested.load(std::sync::atomic::Ordering::SeqCst) {
        tracing::info!("Restart requested — re-executing process");
        let exe = std::env::current_exe()?;
        let args: Vec<String> = std::env::args().collect();

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            let err = std::process::Command::new(&exe).args(&args[1..]).exec();
            anyhow::bail!("Failed to re-exec: {}", err);
        }

        #[cfg(not(unix))]
        {
            std::process::Command::new(&exe).args(&args[1..]).spawn()?;
        }
    }

    tracing::info!("MCP Gateway shut down");
    Ok(())
}

/// Health check endpoint handler.
async fn health_handler(
    backend_manager: Arc<BackendManager>,
    _metrics: Arc<GatewayMetrics>,
) -> axum::response::Json<serde_json::Value> {
    let total = backend_manager.backend_count();
    let healthy = backend_manager.healthy_count().await;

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

/// Build a rustls ServerConfig with optional mTLS (client certificate verification).
#[cfg(feature = "tls")]
fn build_rustls_config(tls_config: &config::TlsConfig) -> anyhow::Result<rustls::ServerConfig> {
    use std::io::BufReader;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};

    // Load server certificate chain
    let cert_file = std::fs::File::open(&tls_config.cert_path)
        .map_err(|e| anyhow::anyhow!("Failed to open cert file '{}': {}", tls_config.cert_path, e))?;
    let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut BufReader::new(cert_file))
        .collect::<Result<_, _>>()
        .map_err(|e| anyhow::anyhow!("Failed to parse certificates: {}", e))?;

    // Load server private key
    let key_file = std::fs::File::open(&tls_config.key_path)
        .map_err(|e| anyhow::anyhow!("Failed to open key file '{}': {}", tls_config.key_path, e))?;
    let key: PrivateKeyDer<'static> = rustls_pemfile::private_key(&mut BufReader::new(key_file))
        .map_err(|e| anyhow::anyhow!("Failed to parse private key: {}", e))?
        .ok_or_else(|| anyhow::anyhow!("No private key found in '{}'", tls_config.key_path))?;

    // Build server config with or without client auth
    let server_config = if let Some(ref ca_path) = tls_config.client_ca_cert_path {
        // mTLS: require client certificate signed by the given CA
        let ca_file = std::fs::File::open(ca_path)
            .map_err(|e| anyhow::anyhow!("Failed to open CA cert '{}': {}", ca_path, e))?;
        let ca_certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut BufReader::new(ca_file))
            .collect::<Result<_, _>>()
            .map_err(|e| anyhow::anyhow!("Failed to parse CA certificates: {}", e))?;

        let mut root_store = rustls::RootCertStore::empty();
        for cert in ca_certs {
            root_store.add(cert)?;
        }

        let client_verifier = rustls::server::WebPkiClientVerifier::builder(root_store.into())
            .build()
            .map_err(|e| anyhow::anyhow!("Failed to build client verifier: {}", e))?;

        rustls::ServerConfig::builder()
            .with_client_cert_verifier(client_verifier)
            .with_single_cert(certs, key)
            .map_err(|e| anyhow::anyhow!("Failed to build TLS config: {}", e))?
    } else {
        // Standard TLS without client auth
        rustls::ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .map_err(|e| anyhow::anyhow!("Failed to build TLS config: {}", e))?
    };

    Ok(server_config)
}

/// Initialize tracing/logging based on configuration.
/// When the `otlp` feature is enabled and `tracing.enabled` is true,
/// an OpenTelemetry layer is added that exports spans via OTLP/gRPC.
fn init_logging(logging: &config::LoggingConfig, _tracing_cfg: &config::TracingConfig, log_buffer: Arc<crate::dashboard::log_buffer::LogBuffer>) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(&logging.level));

    let capture_layer = crate::dashboard::log_buffer::LogCaptureLayer::new(log_buffer);

    // Try to set up OpenTelemetry if feature is enabled
    #[cfg(feature = "otlp")]
    if _tracing_cfg.enabled {
        use tracing_subscriber::layer::SubscriberExt;
        use opentelemetry::trace::TracerProvider;
        use opentelemetry_otlp::WithExportConfig;

        let exporter = opentelemetry_otlp::SpanExporter::builder()
            .with_tonic()
            .with_endpoint(&_tracing_cfg.otlp_endpoint)
            .build()
            .expect("Failed to create OTLP exporter");

        let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
            .with_batch_exporter(exporter)
            .with_resource(opentelemetry_sdk::Resource::builder()
                .with_service_name(_tracing_cfg.service_name.clone())
                .build())
            .build();

        let tracer = provider.tracer("mcp-gateway");

        // Build subscriber with JSON fmt + OTel (OTel layer is bound to the subscriber type)
        let fmt_layer = tracing_subscriber::fmt::layer().json();
        let otel_layer = tracing_opentelemetry::layer().with_tracer(tracer);
        let subscriber = tracing_subscriber::registry()
            .with(filter)
            .with(fmt_layer)
            .with(otel_layer);
        tracing::subscriber::set_global_default(subscriber)
            .expect("Failed to set global subscriber");

        tracing::info!("OpenTelemetry tracing enabled (OTLP endpoint: {})", _tracing_cfg.otlp_endpoint);
        return;
    }

    // Standard logging without OTel
    {
        use tracing_subscriber::layer::SubscriberExt;
        match logging.format.as_str() {
            "json" => {
                let subscriber = tracing_subscriber::registry()
                    .with(filter)
                    .with(tracing_subscriber::fmt::layer().json())
                    .with(capture_layer);
                tracing::subscriber::set_global_default(subscriber)
                    .expect("Failed to set global subscriber");
            }
            _ => {
                let subscriber = tracing_subscriber::registry()
                    .with(filter)
                    .with(tracing_subscriber::fmt::layer())
                    .with(capture_layer);
                tracing::subscriber::set_global_default(subscriber)
                    .expect("Failed to set global subscriber");
            }
        }
    }
}
