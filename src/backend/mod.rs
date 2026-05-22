pub mod client_handler;
pub mod health;

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use dashmap::DashMap;
use rmcp::model::*;
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::ServiceExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use serde::Serialize;

use crate::config::{BackendConfig, TransportConfig};
use crate::error::GatewayError;
use crate::middleware::cache::CacheLayer;

use self::client_handler::{BackendClientHandler, CacheInvalidation};
use self::health::{CircuitBreaker, CircuitState};

/// The namespace separator used to prefix tool/resource/prompt names.
pub const NAMESPACE_SEP: &str = "__";

/// Timeout for graceful service shutdown before force-killing.
const SERVICE_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Represents a backend MCP server (connected or auth-deferred).
pub struct BackendConnection {
    pub name: String,
    /// The shared (unauthenticated) MCP session, wrapped in a Mutex so it can
    /// be taken out for explicit shutdown. `None` for backends that require
    /// authentication or after shutdown.
    pub service: tokio::sync::Mutex<Option<RunningService<RoleClient, BackendClientHandler>>>,
    pub circuit_breaker: Arc<CircuitBreaker>,
    /// URL for HTTP backends (used for per-request token-forwarding connections).
    pub url: Option<String>,
    /// Per-backend cancellation token for health check tasks.
    pub cancel: CancellationToken,
    /// Per-backend request timeout.
    pub timeout: Duration,
    /// Per-backend retry configuration.
    pub retry_config: crate::config::RetryConfig,
}

impl BackendConnection {
    /// Ping this backend for health checking.
    pub async fn ping(&self) -> bool {
        let guard = self.service.lock().await;
        let service = match guard.as_ref() {
            Some(s) => s,
            None => return true, // auth-deferred backends are assumed healthy
        };
        match service.peer().list_tools(None).await {
            Ok(_) => {
                self.circuit_breaker.record_success().await;
                true
            }
            Err(_) => {
                self.circuit_breaker.record_failure().await;
                false
            }
        }
    }

    /// Explicitly shut down the MCP service and clean up the child process.
    /// For stdio backends this closes the transport and kills the child process
    /// with a timeout. For HTTP backends this cleanly closes the session.
    pub async fn shutdown(&self) {
        // Cancel health check first
        self.cancel.cancel();

        // Take the service out of the mutex so we own it
        let service = self.service.lock().await.take();
        if let Some(mut svc) = service {
            match svc.close_with_timeout(SERVICE_SHUTDOWN_TIMEOUT).await {
                Ok(Some(reason)) => {
                    tracing::debug!(
                        backend = %self.name,
                        ?reason,
                        "Backend service shut down cleanly"
                    );
                }
                Ok(None) => {
                    tracing::warn!(
                        backend = %self.name,
                        "Backend service shutdown timed out after {:?}, process may have been force-killed",
                        SERVICE_SHUTDOWN_TIMEOUT
                    );
                }
                Err(e) => {
                    tracing::error!(
                        backend = %self.name,
                        error = %e,
                        "Error during backend service shutdown"
                    );
                }
            }
        }
    }
}

/// Manages all backend MCP server connections.
pub struct BackendManager {
    backends: DashMap<String, Arc<BackendConnection>>,
    configs: DashMap<String, BackendConfig>,
    invalidation_tx: mpsc::Sender<CacheInvalidation>,
    metrics: Arc<crate::gateway::GatewayMetrics>,
    global_cancel: CancellationToken,
}

impl BackendManager {
    pub fn new(
        invalidation_tx: mpsc::Sender<CacheInvalidation>,
        metrics: Arc<crate::gateway::GatewayMetrics>,
        global_cancel: CancellationToken,
    ) -> Self {
        Self {
            backends: DashMap::new(),
            configs: DashMap::new(),
            invalidation_tx,
            metrics,
            global_cancel,
        }
    }

    /// Connect to all configured backends.
    pub async fn connect_all(&self, configs: &[BackendConfig]) -> anyhow::Result<()> {
        for config in configs {
            match self.connect_backend(config).await {
                Ok(()) => {
                    tracing::info!(backend = %config.name, "Connected to backend");
                }
                Err(e) => {
                    tracing::error!(backend = %config.name, error = %e, "Failed to connect to backend");
                }
            }
            self.configs.insert(config.name.clone(), config.clone());
        }
        Ok(())
    }

    /// Connect to a single backend.
    /// For HTTP backends, if the initial unauthenticated connection fails (e.g.
    /// because the backend requires OAuth), the backend is still registered with
    /// `service: None` so that per-request authenticated connections work.
    async fn connect_backend(&self, config: &BackendConfig) -> anyhow::Result<()> {
        let circuit_breaker = Arc::new(CircuitBreaker::new(
            config.circuit_breaker.failure_threshold,
            Duration::from_secs(config.circuit_breaker.recovery_timeout_secs),
        ));

        let handler = BackendClientHandler {
            backend_name: config.name.clone(),
            invalidation_tx: self.invalidation_tx.clone(),
        };

        let (service, url) = match &config.transport {
            TransportConfig::Stdio { command, args, env } => {
                let mut cmd = tokio::process::Command::new(command);
                cmd.args(args);
                for (k, v) in env {
                    cmd.env(k, v);
                }
                let transport =
                    rmcp::transport::TokioChildProcess::new(cmd).map_err(|e| {
                        anyhow::anyhow!("Failed to spawn process for {}: {}", config.name, e)
                    })?;
                let svc = handler.serve(transport).await.map_err(|e| {
                    anyhow::anyhow!("Failed to initialize backend {}: {}", config.name, e)
                })?;
                (Some(svc), None)
            }
            TransportConfig::Http { url } => {
                let transport =
                    rmcp::transport::StreamableHttpClientTransport::from_uri(url.as_str());
                match handler.serve(transport).await {
                    Ok(svc) => (Some(svc), Some(url.clone())),
                    Err(e) => {
                        tracing::warn!(
                            backend = %config.name,
                            error = %e,
                            "Shared connection failed (backend may require auth); \
                             registering as auth-deferred"
                        );
                        (None, Some(url.clone()))
                    }
                }
            }
        };

        let cancel = CancellationToken::new();

        let connection = Arc::new(BackendConnection {
            name: config.name.clone(),
            service: tokio::sync::Mutex::new(service),
            circuit_breaker,
            url,
            cancel,
            timeout: Duration::from_secs(config.timeout_secs),
            retry_config: config.retry.clone(),
        });

        self.backends.insert(config.name.clone(), connection);
        Ok(())
    }

    /// Start periodic health checks for all backends.
    /// Updates circuit breaker state and Prometheus metrics gauges each cycle.
    pub fn start_health_checks(self: &Arc<Self>, configs: &[BackendConfig]) {
        for config in configs {
            self.start_backend_health_check(config);
        }
    }

    /// Start a periodic health check for a single backend.
    fn start_backend_health_check(self: &Arc<Self>, config: &BackendConfig) {
        let manager = Arc::clone(self);
        let name = config.name.clone();
        let interval = Duration::from_secs(config.health_check_interval_secs);
        let global_cancel = self.global_cancel.clone();
        let metrics = Arc::clone(&self.metrics);

        // Get the per-backend cancel token
        let backend_cancel = self
            .backends
            .get(&name)
            .map(|entry| entry.value().cancel.clone())
            .unwrap_or_else(|| CancellationToken::new());

        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            loop {
                tokio::select! {
                    _ = global_cancel.cancelled() => break,
                    _ = backend_cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        if let Some(backend) = manager.backends.get(&name) {
                            let healthy = backend.ping().await;
                            tracing::debug!(
                                backend = %name,
                                healthy = healthy,
                                "Health check completed"
                            );

                            // Update per-backend gauge
                            metrics.connected_backends.with_label_values(&[&name]).set(1);
                            metrics.healthy_backends.with_label_values(&[&name]).set(if healthy { 1 } else { 0 });
                        }
                    }
                }
            }
        });
    }

    /// Add a new backend at runtime.
    pub async fn add_backend(self: &Arc<Self>, config: BackendConfig) -> anyhow::Result<()> {
        // Validate name
        if config.name.is_empty() {
            anyhow::bail!("Backend name cannot be empty");
        }
        if config.name.contains(NAMESPACE_SEP) {
            anyhow::bail!(
                "Backend name cannot contain the namespace separator '{}'",
                NAMESPACE_SEP
            );
        }
        if self.backends.contains_key(&config.name) {
            anyhow::bail!("Backend '{}' already exists", config.name);
        }

        self.connect_backend(&config).await?;
        self.configs.insert(config.name.clone(), config.clone());
        self.start_backend_health_check(&config);
        self.invalidate_all_caches();

        tracing::info!(backend = %config.name, "Added backend dynamically");
        Ok(())
    }

    /// Remove a backend at runtime, explicitly shutting down its MCP service
    /// and killing any stdio child process.
    pub async fn remove_backend(self: &Arc<Self>, name: &str) -> anyhow::Result<()> {
        let connection = if let Some((_, connection)) = self.backends.remove(name) {
            connection
        } else {
            anyhow::bail!("Backend '{}' not found", name);
        };
        self.configs.remove(name);

        // Explicitly shut down the service (closes transport, kills child process)
        connection.shutdown().await;

        self.invalidate_all_caches();

        tracing::info!(backend = %name, "Removed backend dynamically");
        Ok(())
    }

    /// Update a backend at runtime (remove + add).
    pub async fn update_backend(self: &Arc<Self>, config: BackendConfig) -> anyhow::Result<()> {
        let name = config.name.clone();
        // Remove existing if present, with explicit shutdown
        if let Some((_, connection)) = self.backends.remove(&name) {
            connection.shutdown().await;
            self.configs.remove(&name);
        }

        self.connect_backend(&config).await?;
        self.configs.insert(config.name.clone(), config.clone());
        self.start_backend_health_check(&config);
        self.invalidate_all_caches();

        tracing::info!(backend = %name, "Updated backend dynamically");
        Ok(())
    }

    /// Shut down all backends gracefully. Call during gateway shutdown to ensure
    /// all stdio child processes are terminated.
    pub async fn shutdown_all(&self) {
        tracing::info!("Shutting down all backends...");
        let entries: Vec<_> = self.backends.iter().map(|e| Arc::clone(e.value())).collect();
        for connection in entries {
            connection.shutdown().await;
        }
        self.backends.clear();
        self.configs.clear();
        tracing::info!("All backends shut down");
    }

    /// Get all current backend configs (for persistence).
    pub fn get_configs(&self) -> Vec<BackendConfig> {
        self.configs
            .iter()
            .map(|entry| entry.value().clone())
            .collect()
    }

    /// Iterate over connected backends (for health polling).
    pub fn backends_iter(&self) -> dashmap::iter::Iter<'_, String, Arc<BackendConnection>> {
        self.backends.iter()
    }

    /// Send cache invalidation signals for tools, resources, and prompts.
    pub fn invalidate_all_caches(&self) {
        let _ = self
            .invalidation_tx
            .try_send(CacheInvalidation::ToolListChanged("*".to_string()));
        let _ = self
            .invalidation_tx
            .try_send(CacheInvalidation::ResourceListChanged("*".to_string()));
        let _ = self
            .invalidation_tx
            .try_send(CacheInvalidation::PromptListChanged("*".to_string()));
    }

    /// Split a namespaced name into (backend_name, original_name).
    pub fn split_namespaced(namespaced: &str) -> Result<(&str, &str), GatewayError> {
        namespaced
            .split_once(NAMESPACE_SEP)
            .ok_or_else(|| GatewayError::InvalidNamespacedName(namespaced.to_string()))
    }

    /// Create a namespaced name from backend name and original name.
    pub fn namespace(backend_name: &str, name: &str) -> String {
        format!("{}{}{}", backend_name, NAMESPACE_SEP, name)
    }

    /// Get a backend connection by name.
    pub fn get_backend(&self, name: &str) -> Result<Arc<BackendConnection>, GatewayError> {
        self.backends
            .get(name)
            .map(|entry| Arc::clone(entry.value()))
            .ok_or_else(|| GatewayError::BackendNotFound(name.to_string()))
    }

    /// Create a temporary MCP client connection with an auth token for an HTTP backend.
    /// Returns a RunningService whose peer can be used for a single operation.
    /// The service is dropped after use, closing the connection.
    async fn create_authed_service(
        &self,
        backend: &BackendConnection,
        token: &str,
    ) -> Result<RunningService<RoleClient, BackendClientHandler>, GatewayError> {
        let url = backend
            .url
            .as_deref()
            .ok_or_else(|| GatewayError::BackendNotFound(
                format!("{}: token forwarding requires HTTP backend", backend.name),
            ))?;

        let config = StreamableHttpClientTransportConfig::with_uri(url)
            .auth_header(token);
        let transport = StreamableHttpClientTransport::from_config(config);
        let handler = BackendClientHandler {
            backend_name: backend.name.clone(),
            invalidation_tx: self.invalidation_tx.clone(),
        };

        handler.serve(transport).await.map_err(|e| {
            GatewayError::Internal(format!(
                "Authed connection to {} failed: {}",
                backend.name, e
            ))
        })
    }

    /// List all tools from all healthy backends, with namespace prefixes.
    pub async fn list_all_tools(&self, token: Option<&str>) -> Result<Vec<Tool>, GatewayError> {
        let mut all_tools = Vec::new();

        for entry in self.backends.iter() {
            let backend = entry.value();
            if !backend.circuit_breaker.is_allowed().await {
                tracing::warn!(backend = %backend.name, "Skipping unhealthy backend for tool listing");
                continue;
            }

            let result = if let (Some(token), Some(_url)) = (token, &backend.url) {
                let svc = self.create_authed_service(backend, token).await?;
                svc.peer().list_all_tools().await
            } else {
                let guard = backend.service.lock().await;
                if let Some(ref service) = *guard {
                    service.peer().list_all_tools().await
                } else {
                    tracing::debug!(backend = %backend.name, "Skipping auth-deferred backend (no token)");
                    continue;
                }
            };

            match result {
                Ok(tools) => {
                    backend.circuit_breaker.record_success().await;
                    for mut tool in tools {
                        tool.name = Cow::Owned(Self::namespace(&backend.name, &tool.name));
                        all_tools.push(tool);
                    }
                }
                Err(e) => {
                    backend.circuit_breaker.record_failure().await;
                    tracing::error!(backend = %backend.name, error = %e, "Failed to list tools from backend");
                }
            }
        }

        Ok(all_tools)
    }

    /// Route a tool call to the correct backend, with timeout and retry.
    pub async fn call_tool(
        &self,
        namespaced_name: &str,
        arguments: Option<JsonObject>,
        token: Option<&str>,
    ) -> Result<CallToolResult, GatewayError> {
        let (backend_name, tool_name) = Self::split_namespaced(namespaced_name)?;
        let backend = self.get_backend(backend_name)?;

        if !backend.circuit_breaker.is_allowed().await {
            return Err(GatewayError::BackendUnhealthy(backend.name.clone()));
        }

        let timeout = backend.timeout;
        let retry_config = &backend.retry_config;
        let mut last_err = None;

        for attempt in 0..=retry_config.max_retries {
            if attempt > 0 {
                let backoff_ms = std::cmp::min(
                    retry_config.initial_backoff_ms * 2u64.saturating_pow(attempt - 1),
                    retry_config.max_backoff_ms,
                );
                tokio::time::sleep(Duration::from_millis(backoff_ms)).await;

                // Re-check circuit breaker
                if !backend.circuit_breaker.is_allowed().await {
                    return Err(GatewayError::BackendUnhealthy(backend.name.clone()));
                }
            }

            let params = CallToolRequestParams {
                meta: None,
                name: Cow::Owned(tool_name.to_string()),
                arguments: arguments.clone(),
                task: None,
            };

            let start = std::time::Instant::now();
            let result = {
                let fut = async {
                    if let (Some(token), Some(_url)) = (token, &backend.url) {
                        let svc = self.create_authed_service(&backend, token).await?;
                        svc.peer().call_tool(params).await.map_err(GatewayError::BackendServiceError)
                    } else {
                        let guard = backend.service.lock().await;
                        if let Some(ref service) = *guard {
                            service.peer().call_tool(params).await.map_err(GatewayError::BackendServiceError)
                        } else {
                            Err(GatewayError::Internal(format!(
                                "Backend {} requires authentication but no token provided",
                                backend.name,
                            )))
                        }
                    }
                };

                match tokio::time::timeout(timeout, fut).await {
                    Ok(r) => r,
                    Err(_) => Err(GatewayError::Timeout(format!(
                        "Backend {} timed out after {:?}",
                        backend.name, timeout
                    ))),
                }
            };
            let elapsed = start.elapsed().as_secs_f64();

            self.metrics.backend_request_duration
                .with_label_values(&[backend_name, "call_tool"])
                .observe(elapsed);

            match result {
                Ok(r) => {
                    backend.circuit_breaker.record_success().await;
                    return Ok(r);
                }
                Err(e) => {
                    backend.circuit_breaker.record_failure().await;
                    // Only retry on transient errors
                    let retryable = matches!(&e,
                        GatewayError::Timeout(_)
                        | GatewayError::BackendServiceError(_)
                        | GatewayError::BackendUnhealthy(_)
                    );
                    if !retryable || attempt == retry_config.max_retries {
                        return Err(e);
                    }
                    tracing::warn!(
                        backend = %backend.name,
                        attempt = attempt + 1,
                        error = %e,
                        "Retrying tool call"
                    );
                    last_err = Some(e);
                }
            }
        }

        Err(last_err.unwrap_or_else(|| GatewayError::Internal("Retry loop exhausted".into())))
    }

    /// List all resources from all healthy backends, with namespace prefixes.
    pub async fn list_all_resources(&self, token: Option<&str>) -> Result<Vec<Resource>, GatewayError> {
        let mut all_resources = Vec::new();

        for entry in self.backends.iter() {
            let backend = entry.value();
            if !backend.circuit_breaker.is_allowed().await {
                tracing::warn!(backend = %backend.name, "Skipping unhealthy backend for resource listing");
                continue;
            }

            let result = if let (Some(token), Some(_url)) = (token, &backend.url) {
                let svc = self.create_authed_service(backend, token).await?;
                svc.peer().list_all_resources().await
            } else {
                let guard = backend.service.lock().await;
                if let Some(ref service) = *guard {
                    service.peer().list_all_resources().await
                } else {
                    tracing::debug!(backend = %backend.name, "Skipping auth-deferred backend (no token)");
                    continue;
                }
            };

            match result {
                Ok(resources) => {
                    backend.circuit_breaker.record_success().await;
                    for mut resource in resources {
                        resource.raw.name =
                            Self::namespace(&backend.name, &resource.raw.name);
                        all_resources.push(resource);
                    }
                }
                Err(e) => {
                    backend.circuit_breaker.record_failure().await;
                    tracing::error!(backend = %backend.name, error = %e, "Failed to list resources from backend");
                }
            }
        }

        Ok(all_resources)
    }

    /// List all resource templates from all healthy backends, with namespace prefixes.
    pub async fn list_all_resource_templates(&self, token: Option<&str>) -> Result<Vec<ResourceTemplate>, GatewayError> {
        let mut all_templates = Vec::new();

        for entry in self.backends.iter() {
            let backend = entry.value();
            if !backend.circuit_breaker.is_allowed().await {
                tracing::warn!(backend = %backend.name, "Skipping unhealthy backend for resource template listing");
                continue;
            }

            let result = if let (Some(token), Some(_url)) = (token, &backend.url) {
                let svc = self.create_authed_service(backend, token).await?;
                svc.peer().list_all_resource_templates().await
            } else {
                let guard = backend.service.lock().await;
                if let Some(ref service) = *guard {
                    service.peer().list_all_resource_templates().await
                } else {
                    tracing::debug!(backend = %backend.name, "Skipping auth-deferred backend (no token)");
                    continue;
                }
            };

            match result {
                Ok(templates) => {
                    backend.circuit_breaker.record_success().await;
                    for mut template in templates {
                        template.raw.name =
                            Self::namespace(&backend.name, &template.raw.name);
                        all_templates.push(template);
                    }
                }
                Err(e) => {
                    backend.circuit_breaker.record_failure().await;
                    tracing::error!(backend = %backend.name, error = %e, "Failed to list resource templates from backend");
                }
            }
        }

        Ok(all_templates)
    }

    /// Route a resource read to the correct backend, with timeout.
    pub async fn read_resource(&self, namespaced_uri: &str, token: Option<&str>) -> Result<ReadResourceResult, GatewayError> {
        let (backend_name, original_uri) = Self::split_namespaced(namespaced_uri)?;
        let backend = self.get_backend(backend_name)?;

        if !backend.circuit_breaker.is_allowed().await {
            return Err(GatewayError::BackendUnhealthy(backend.name.clone()));
        }

        let params = ReadResourceRequestParams {
            meta: None,
            uri: original_uri.to_string(),
        };

        let start = std::time::Instant::now();
        let result = {
            let fut = async {
                if let (Some(token), Some(_url)) = (token, &backend.url) {
                    let svc = self.create_authed_service(&backend, token).await?;
                    svc.peer().read_resource(params).await.map_err(GatewayError::BackendServiceError)
                } else {
                    let guard = backend.service.lock().await;
                    if let Some(ref service) = *guard {
                        service.peer().read_resource(params).await.map_err(GatewayError::BackendServiceError)
                    } else {
                        Err(GatewayError::Internal(format!(
                            "Backend {} requires authentication but no token provided",
                            backend.name,
                        )))
                    }
                }
            };
            match tokio::time::timeout(backend.timeout, fut).await {
                Ok(r) => r,
                Err(_) => Err(GatewayError::Timeout(format!("Backend {} timed out", backend.name))),
            }
        };
        let elapsed = start.elapsed().as_secs_f64();
        self.metrics.backend_request_duration.with_label_values(&[backend_name, "read_resource"]).observe(elapsed);

        match result {
            Ok(r) => {
                backend.circuit_breaker.record_success().await;
                Ok(r)
            }
            Err(e) => {
                backend.circuit_breaker.record_failure().await;
                Err(e)
            }
        }
    }

    /// List all prompts from all healthy backends, with namespace prefixes.
    pub async fn list_all_prompts(&self, token: Option<&str>) -> Result<Vec<Prompt>, GatewayError> {
        let mut all_prompts = Vec::new();

        for entry in self.backends.iter() {
            let backend = entry.value();
            if !backend.circuit_breaker.is_allowed().await {
                tracing::warn!(backend = %backend.name, "Skipping unhealthy backend for prompt listing");
                continue;
            }

            let result = if let (Some(token), Some(_url)) = (token, &backend.url) {
                let svc = self.create_authed_service(backend, token).await?;
                svc.peer().list_all_prompts().await
            } else {
                let guard = backend.service.lock().await;
                if let Some(ref service) = *guard {
                    service.peer().list_all_prompts().await
                } else {
                    tracing::debug!(backend = %backend.name, "Skipping auth-deferred backend (no token)");
                    continue;
                }
            };

            match result {
                Ok(prompts) => {
                    backend.circuit_breaker.record_success().await;
                    for mut prompt in prompts {
                        prompt.name =
                            Self::namespace(&backend.name, &prompt.name);
                        all_prompts.push(prompt);
                    }
                }
                Err(e) => {
                    backend.circuit_breaker.record_failure().await;
                    tracing::error!(backend = %backend.name, error = %e, "Failed to list prompts from backend");
                }
            }
        }

        Ok(all_prompts)
    }

    /// Route a prompt get to the correct backend, with timeout.
    pub async fn get_prompt(
        &self,
        namespaced_name: &str,
        arguments: Option<JsonObject>,
        token: Option<&str>,
    ) -> Result<GetPromptResult, GatewayError> {
        let (backend_name, prompt_name) = Self::split_namespaced(namespaced_name)?;
        let backend = self.get_backend(backend_name)?;

        if !backend.circuit_breaker.is_allowed().await {
            return Err(GatewayError::BackendUnhealthy(backend.name.clone()));
        }

        let params = GetPromptRequestParams {
            meta: None,
            name: prompt_name.to_string(),
            arguments,
        };

        let start = std::time::Instant::now();
        let result = {
            let fut = async {
                if let (Some(token), Some(_url)) = (token, &backend.url) {
                    let svc = self.create_authed_service(&backend, token).await?;
                    svc.peer().get_prompt(params).await.map_err(GatewayError::BackendServiceError)
                } else {
                    let guard = backend.service.lock().await;
                    if let Some(ref service) = *guard {
                        service.peer().get_prompt(params).await.map_err(GatewayError::BackendServiceError)
                    } else {
                        Err(GatewayError::Internal(format!(
                            "Backend {} requires authentication but no token provided",
                            backend.name,
                        )))
                    }
                }
            };
            match tokio::time::timeout(backend.timeout, fut).await {
                Ok(r) => r,
                Err(_) => Err(GatewayError::Timeout(format!("Backend {} timed out", backend.name))),
            }
        };
        let elapsed = start.elapsed().as_secs_f64();
        self.metrics.backend_request_duration.with_label_values(&[backend_name, "get_prompt"]).observe(elapsed);

        match result {
            Ok(r) => {
                backend.circuit_breaker.record_success().await;
                Ok(r)
            }
            Err(e) => {
                backend.circuit_breaker.record_failure().await;
                Err(e)
            }
        }
    }

    // ── Route filtering helpers ──

    /// Check whether a backend is allowed by the given filter.
    /// `None` means all backends are allowed.
    fn is_backend_allowed(name: &str, filter: Option<&[String]>) -> bool {
        match filter {
            None => true,
            Some(names) => names.iter().any(|n| n == "*" || n == name),
        }
    }

    /// Verify that a backend is reachable on this route.
    pub fn check_route_access(
        backend_name: &str,
        route_backends: Option<&[String]>,
    ) -> Result<(), GatewayError> {
        if Self::is_backend_allowed(backend_name, route_backends) {
            Ok(())
        } else {
            Err(GatewayError::BackendNotFound(format!(
                "{} (not available on this route)",
                backend_name
            )))
        }
    }

    /// List tools from backends matching the filter, with namespace prefixes.
    /// Pass `None` to include all backends.
    pub async fn list_tools_filtered(
        &self,
        token: Option<&str>,
        filter: Option<&[String]>,
    ) -> Result<Vec<Tool>, GatewayError> {
        let mut all_tools = Vec::new();
        for entry in self.backends.iter() {
            let backend = entry.value();
            if !Self::is_backend_allowed(&backend.name, filter) {
                continue;
            }
            if !backend.circuit_breaker.is_allowed().await {
                continue;
            }
            let result = if let (Some(token), Some(_url)) = (token, &backend.url) {
                let svc = self.create_authed_service(backend, token).await?;
                svc.peer().list_all_tools().await
            } else {
                let guard = backend.service.lock().await;
                if let Some(ref service) = *guard {
                    service.peer().list_all_tools().await
                } else {
                    continue;
                }
            };
            match result {
                Ok(tools) => {
                    backend.circuit_breaker.record_success().await;
                    for mut tool in tools {
                        tool.name = Cow::Owned(Self::namespace(&backend.name, &tool.name));
                        all_tools.push(tool);
                    }
                }
                Err(e) => {
                    backend.circuit_breaker.record_failure().await;
                    tracing::error!(backend = %backend.name, error = %e, "Failed to list tools");
                }
            }
        }
        Ok(all_tools)
    }

    /// List resources from backends matching the filter.
    pub async fn list_resources_filtered(
        &self,
        token: Option<&str>,
        filter: Option<&[String]>,
    ) -> Result<Vec<Resource>, GatewayError> {
        let mut all = Vec::new();
        for entry in self.backends.iter() {
            let backend = entry.value();
            if !Self::is_backend_allowed(&backend.name, filter) { continue; }
            if !backend.circuit_breaker.is_allowed().await { continue; }
            let result = if let (Some(token), Some(_url)) = (token, &backend.url) {
                let svc = self.create_authed_service(backend, token).await?;
                svc.peer().list_all_resources().await
            } else {
                let guard = backend.service.lock().await;
                if let Some(ref service) = *guard { service.peer().list_all_resources().await } else { continue; }
            };
            match result {
                Ok(resources) => {
                    backend.circuit_breaker.record_success().await;
                    for mut r in resources { r.raw.name = Self::namespace(&backend.name, &r.raw.name); all.push(r); }
                }
                Err(e) => { backend.circuit_breaker.record_failure().await; tracing::error!(backend = %backend.name, error = %e, "Failed to list resources"); }
            }
        }
        Ok(all)
    }

    /// List resource templates from backends matching the filter.
    pub async fn list_resource_templates_filtered(
        &self,
        token: Option<&str>,
        filter: Option<&[String]>,
    ) -> Result<Vec<ResourceTemplate>, GatewayError> {
        let mut all = Vec::new();
        for entry in self.backends.iter() {
            let backend = entry.value();
            if !Self::is_backend_allowed(&backend.name, filter) { continue; }
            if !backend.circuit_breaker.is_allowed().await { continue; }
            let result = if let (Some(token), Some(_url)) = (token, &backend.url) {
                let svc = self.create_authed_service(backend, token).await?;
                svc.peer().list_all_resource_templates().await
            } else {
                let guard = backend.service.lock().await;
                if let Some(ref service) = *guard { service.peer().list_all_resource_templates().await } else { continue; }
            };
            match result {
                Ok(templates) => {
                    backend.circuit_breaker.record_success().await;
                    for mut t in templates { t.raw.name = Self::namespace(&backend.name, &t.raw.name); all.push(t); }
                }
                Err(e) => { backend.circuit_breaker.record_failure().await; tracing::error!(backend = %backend.name, error = %e, "Failed to list resource templates"); }
            }
        }
        Ok(all)
    }

    /// List prompts from backends matching the filter.
    pub async fn list_prompts_filtered(
        &self,
        token: Option<&str>,
        filter: Option<&[String]>,
    ) -> Result<Vec<Prompt>, GatewayError> {
        let mut all = Vec::new();
        for entry in self.backends.iter() {
            let backend = entry.value();
            if !Self::is_backend_allowed(&backend.name, filter) { continue; }
            if !backend.circuit_breaker.is_allowed().await { continue; }
            let result = if let (Some(token), Some(_url)) = (token, &backend.url) {
                let svc = self.create_authed_service(backend, token).await?;
                svc.peer().list_all_prompts().await
            } else {
                let guard = backend.service.lock().await;
                if let Some(ref service) = *guard { service.peer().list_all_prompts().await } else { continue; }
            };
            match result {
                Ok(prompts) => {
                    backend.circuit_breaker.record_success().await;
                    for mut p in prompts { p.name = Self::namespace(&backend.name, &p.name); all.push(p); }
                }
                Err(e) => { backend.circuit_breaker.record_failure().await; tracing::error!(backend = %backend.name, error = %e, "Failed to list prompts"); }
            }
        }
        Ok(all)
    }

    /// Get the number of connected backends.
    pub fn backend_count(&self) -> usize {
        self.backends.len()
    }

    /// Get the number of healthy backends.
    pub async fn healthy_count(&self) -> usize {
        let mut count = 0;
        for entry in self.backends.iter() {
            if entry.value().circuit_breaker.is_allowed().await {
                count += 1;
            }
        }
        count
    }

    /// Get the names of all backends.
    pub fn backend_names(&self) -> Vec<String> {
        self.backends.iter().map(|e| e.key().clone()).collect()
    }

    /// Get status info for all backends, including circuit breaker state.
    pub async fn backend_statuses(&self) -> Vec<BackendStatus> {
        let mut statuses = Vec::new();
        for entry in self.backends.iter() {
            let name = entry.key().clone();
            let backend = entry.value();
            let circuit_state = backend.circuit_breaker.state().await;
            let healthy = backend.circuit_breaker.is_allowed().await;

            let transport_type = self
                .configs
                .get(&name)
                .map(|c| match &c.transport {
                    TransportConfig::Stdio { .. } => "stdio".to_string(),
                    TransportConfig::Http { .. } => "http".to_string(),
                })
                .unwrap_or_else(|| "unknown".to_string());

            let (timeout_secs, max_retries) = self
                .configs
                .get(&name)
                .map(|c| (c.timeout_secs, c.retry.max_retries))
                .unwrap_or((30, 2));

            statuses.push(BackendStatus {
                name,
                transport_type,
                circuit_state: match circuit_state {
                    CircuitState::Closed => "Closed".to_string(),
                    CircuitState::Open => "Open".to_string(),
                    CircuitState::HalfOpen => "HalfOpen".to_string(),
                },
                healthy,
                timeout_secs,
                max_retries,
            });
        }
        statuses.sort_by(|a, b| a.name.cmp(&b.name));
        statuses
    }
}

/// Status information for a single backend.
#[derive(Debug, Clone, Serialize)]
pub struct BackendStatus {
    pub name: String,
    pub transport_type: String,
    pub circuit_state: String,
    pub healthy: bool,
    pub timeout_secs: u64,
    pub max_retries: u32,
}

/// Start listening for cache invalidation signals and invalidate the cache layer accordingly.
/// When a `ToolIndex` is provided, all per-user caches are cleared on tool-list changes
/// so that each user's next `search_tools` call re-fetches with their token.
pub fn start_cache_invalidation_listener(
    mut invalidation_rx: mpsc::Receiver<CacheInvalidation>,
    cache: Arc<CacheLayer>,
    cancel: tokio_util::sync::CancellationToken,
    tool_index: Option<Arc<crate::discovery::index::ToolIndex>>,
) {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                msg = invalidation_rx.recv() => {
                    match msg {
                        Some(CacheInvalidation::ToolListChanged(backend)) => {
                            tracing::info!(backend = %backend, "Invalidating tool cache");
                            cache.invalidate_tools();

                            // Clear all per-user discovery caches so they
                            // re-populate on next search_tools call
                            if let Some(ref index) = tool_index {
                                index.invalidate_all();
                            }
                        }
                        Some(CacheInvalidation::ResourceListChanged(backend)) => {
                            tracing::info!(backend = %backend, "Invalidating resource cache");
                            cache.invalidate_resources();
                        }
                        Some(CacheInvalidation::PromptListChanged(backend)) => {
                            tracing::info!(backend = %backend, "Invalidating prompt cache");
                            cache.invalidate_prompts();
                        }
                        None => break,
                    }
                }
            }
        }
    });
}
