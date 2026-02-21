use std::sync::Arc;

use rmcp::model::*;
use rmcp::service::{RequestContext, RoleServer};
use serde::Serialize;

use crate::auth::AuthenticatedUser;
use crate::backend::BackendManager;
use crate::dashboard::audit_buffer::AuditBuffer;
use crate::error::GatewayError;
use crate::middleware::audit;
use crate::middleware::cache::CacheLayer;
use crate::middleware::rate_limit::GatewayRateLimiter;

/// Prometheus-style metrics for the gateway.
pub struct GatewayMetrics {
    pub tool_call_total: prometheus::IntCounter,
    pub tool_call_success: prometheus::IntCounter,
    pub tool_call_failure: prometheus::IntCounter,
    pub connected_backends: prometheus::IntGauge,
    pub healthy_backends: prometheus::IntGauge,
}

impl GatewayMetrics {
    pub fn new() -> Self {
        Self {
            tool_call_total: prometheus::IntCounter::new(
                "mcp_gateway_tool_call_total",
                "Total tool call requests",
            )
            .unwrap(),
            tool_call_success: prometheus::IntCounter::new(
                "mcp_gateway_tool_call_success",
                "Successful tool calls",
            )
            .unwrap(),
            tool_call_failure: prometheus::IntCounter::new(
                "mcp_gateway_tool_call_failure",
                "Failed tool calls",
            )
            .unwrap(),
            connected_backends: prometheus::IntGauge::new(
                "mcp_gateway_connected_backends",
                "Number of connected backends",
            )
            .unwrap(),
            healthy_backends: prometheus::IntGauge::new(
                "mcp_gateway_healthy_backends",
                "Number of healthy backends",
            )
            .unwrap(),
        }
    }

    /// Export current metric values as a serializable snapshot.
    pub fn snapshot(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            tool_call_total: self.tool_call_total.get(),
            tool_call_success: self.tool_call_success.get(),
            tool_call_failure: self.tool_call_failure.get(),
            connected_backends: self.connected_backends.get(),
            healthy_backends: self.healthy_backends.get(),
        }
    }

    pub fn register(&self, registry: &prometheus::Registry) {
        let _ = registry.register(Box::new(self.tool_call_total.clone()));
        let _ = registry.register(Box::new(self.tool_call_success.clone()));
        let _ = registry.register(Box::new(self.tool_call_failure.clone()));
        let _ = registry.register(Box::new(self.connected_backends.clone()));
        let _ = registry.register(Box::new(self.healthy_backends.clone()));
    }
}

/// Serializable snapshot of current metric values.
#[derive(Debug, Clone, Serialize)]
pub struct MetricsSnapshot {
    pub tool_call_total: u64,
    pub tool_call_success: u64,
    pub tool_call_failure: u64,
    pub connected_backends: i64,
    pub healthy_backends: i64,
}

/// The main MCP gateway handler. Implements `ServerHandler` manually
/// because tools/resources/prompts are dynamically aggregated from backends.
#[derive(Clone)]
pub struct GatewayHandler {
    pub backend_manager: Arc<BackendManager>,
    pub cache: Arc<CacheLayer>,
    pub rate_limiter: Arc<GatewayRateLimiter>,
    pub metrics: Arc<GatewayMetrics>,
    pub audit_buffer: Arc<AuditBuffer>,
}

/// Extract the authenticated user from the request context extensions.
/// The StreamableHttpService injects the HTTP request Parts into the extensions,
/// and our auth middleware inserts the AuthenticatedUser into the Parts extensions.
fn extract_user(context: &RequestContext<RoleServer>) -> Option<AuthenticatedUser> {
    // The StreamableHttpService puts http::request::Parts into the extensions.
    // Our auth middleware inserts AuthenticatedUser into the Parts extensions.
    // The rmcp framework propagates Parts into the RequestContext.extensions.
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|parts| parts.extensions.get::<AuthenticatedUser>().cloned())
}

/// Extract the raw JWT token from the request context for forwarding to backends.
fn extract_token(context: &RequestContext<RoleServer>) -> Option<String> {
    extract_user(context).and_then(|u| u.token)
}

/// Get a client identifier from the request context for rate limiting.
fn client_id(context: &RequestContext<RoleServer>) -> String {
    extract_user(context)
        .map(|u| u.subject)
        .unwrap_or_else(|| "anonymous".to_string())
}

impl rmcp::ServerHandler for GatewayHandler {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::default(),
            capabilities: ServerCapabilities::builder()
                .enable_tools()
                .enable_tool_list_changed()
                .enable_resources()
                .enable_resources_list_changed()
                .enable_prompts()
                .enable_prompts_list_changed()
                .enable_logging()
                .build(),
            server_info: Implementation {
                name: "mcp-gateway".to_string(),
                title: Some("MCP Gateway".to_string()),
                version: env!("CARGO_PKG_VERSION").to_string(),
                description: Some("Aggregating MCP Gateway".to_string()),
                icons: None,
                website_url: None,
            },
            instructions: Some(
                "This gateway aggregates multiple MCP backend servers. \
                 Tools, resources, and prompts are namespaced with the backend name \
                 using a double-underscore separator (e.g., 'github__create_issue')."
                    .to_string(),
            ),
        }
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListToolsResult, ErrorData>> + Send + '_ {
        async move {
            let token = extract_token(&context);

            // Check cache first
            if let Some(cached) = self.cache.get_tools() {
                return Ok(ListToolsResult {
                    tools: cached,
                    next_cursor: None,
                    meta: None,
                });
            }

            // Fetch from backends
            let tools = self
                .backend_manager
                .list_all_tools(token.as_deref())
                .await
                .map_err(|e| -> ErrorData { e.into() })?;

            // Cache the result
            self.cache.set_tools(tools.clone());

            Ok(ListToolsResult {
                tools,
                next_cursor: None,
                meta: None,
            })
        }
    }

    fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<CallToolResult, ErrorData>> + Send + '_ {
        async move {
            let tool_name = request.name.to_string();
            self.metrics.tool_call_total.inc();

            let token = extract_token(&context);
            let user = extract_user(&context);
            let cid = client_id(&context);

            let (backend_name, _original_name) =
                BackendManager::split_namespaced(&tool_name).map_err(|e| -> ErrorData { e.into() })?;

            self.rate_limiter
                .check(&cid, backend_name)
                .map_err(|msg| -> ErrorData { GatewayError::RateLimited(msg).into() })?;

            audit::audit_tool_call(user.as_ref(), &tool_name, backend_name, Some(&self.audit_buffer));

            match self
                .backend_manager
                .call_tool(&tool_name, request.arguments, token.as_deref())
                .await
            {
                Ok(result) => {
                    self.metrics.tool_call_success.inc();
                    Ok(result)
                }
                Err(e) => {
                    self.metrics.tool_call_failure.inc();
                    Err(e.into())
                }
            }
        }
    }

    fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListResourcesResult, ErrorData>> + Send + '_ {
        async move {
            let token = extract_token(&context);

            if let Some(cached) = self.cache.get_resources() {
                return Ok(ListResourcesResult {
                    resources: cached,
                    next_cursor: None,
                    meta: None,
                });
            }

            let resources = self
                .backend_manager
                .list_all_resources(token.as_deref())
                .await
                .map_err(|e| -> ErrorData { e.into() })?;

            self.cache.set_resources(resources.clone());

            Ok(ListResourcesResult {
                resources,
                next_cursor: None,
                meta: None,
            })
        }
    }

    fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListResourceTemplatesResult, ErrorData>> + Send + '_ {
        async move {
            let token = extract_token(&context);

            let templates = self
                .backend_manager
                .list_all_resource_templates(token.as_deref())
                .await
                .map_err(|e| -> ErrorData { e.into() })?;

            Ok(ListResourceTemplatesResult {
                resource_templates: templates,
                next_cursor: None,
                meta: None,
            })
        }
    }

    fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ReadResourceResult, ErrorData>> + Send + '_ {
        async move {
            let token = extract_token(&context);
            let user = extract_user(&context);

            let (backend_name, _original_uri) =
                BackendManager::split_namespaced(&request.uri).map_err(|e| -> ErrorData { e.into() })?;

            audit::audit_resource_read(user.as_ref(), &request.uri, backend_name, Some(&self.audit_buffer));

            self.backend_manager
                .read_resource(&request.uri, token.as_deref())
                .await
                .map_err(|e| -> ErrorData { e.into() })
        }
    }

    fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListPromptsResult, ErrorData>> + Send + '_ {
        async move {
            let token = extract_token(&context);

            if let Some(cached) = self.cache.get_prompts() {
                return Ok(ListPromptsResult {
                    prompts: cached,
                    next_cursor: None,
                    meta: None,
                });
            }

            let prompts = self
                .backend_manager
                .list_all_prompts(token.as_deref())
                .await
                .map_err(|e| -> ErrorData { e.into() })?;

            self.cache.set_prompts(prompts.clone());

            Ok(ListPromptsResult {
                prompts,
                next_cursor: None,
                meta: None,
            })
        }
    }

    fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<GetPromptResult, ErrorData>> + Send + '_ {
        async move {
            let token = extract_token(&context);
            let user = extract_user(&context);

            let (backend_name, _original_name) =
                BackendManager::split_namespaced(&request.name).map_err(|e| -> ErrorData { e.into() })?;

            audit::audit_prompt_get(user.as_ref(), &request.name, backend_name, Some(&self.audit_buffer));

            self.backend_manager
                .get_prompt(&request.name, request.arguments, token.as_deref())
                .await
                .map_err(|e| -> ErrorData { e.into() })
        }
    }

    fn ping(
        &self,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<(), ErrorData>> + Send + '_ {
        std::future::ready(Ok(()))
    }
}
