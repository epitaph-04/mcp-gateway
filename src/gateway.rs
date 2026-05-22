use std::sync::Arc;
use std::time::Instant;

use prometheus::{HistogramOpts, HistogramVec, IntCounterVec, IntGaugeVec, Opts};
use rmcp::model::*;
use rmcp::service::{RequestContext, RoleServer};
use serde::Serialize;

use crate::auth::AuthenticatedUser;
use crate::auth::policy::PolicyEngine;
use crate::backend::BackendManager;
use crate::config::ToolDiscoveryMode;
use crate::middleware::audit_buffer::AuditBuffer;
use crate::discovery::index::ToolIndex;
use crate::discovery::meta_tools;
use crate::error::GatewayError;
use crate::middleware::audit;
use crate::middleware::cache::CacheLayer;
use crate::middleware::rate_limit::GatewayRateLimiter;
use crate::middleware::validation::SchemaValidator;
use crate::tenant::TenantRegistry;
use crate::tenant::quota::QuotaTracker;

/// Histogram buckets for latency measurements (seconds).
const LATENCY_BUCKETS: &[f64] = &[0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0];

/// Prometheus-style metrics for the gateway.
pub struct GatewayMetrics {
    pub tool_call_total: IntCounterVec,
    pub tool_call_success: IntCounterVec,
    pub tool_call_failure: IntCounterVec,
    pub connected_backends: IntGaugeVec,
    pub healthy_backends: IntGaugeVec,
    pub tool_call_duration: HistogramVec,
    pub backend_request_duration: HistogramVec,
}

impl GatewayMetrics {
    pub fn new() -> Self {
        Self {
            tool_call_total: IntCounterVec::new(
                Opts::new("mcp_gateway_tool_call_total", "Total tool call requests"),
                &["backend", "tool"],
            )
            .unwrap(),
            tool_call_success: IntCounterVec::new(
                Opts::new("mcp_gateway_tool_call_success", "Successful tool calls"),
                &["backend", "tool"],
            )
            .unwrap(),
            tool_call_failure: IntCounterVec::new(
                Opts::new("mcp_gateway_tool_call_failure", "Failed tool calls"),
                &["backend", "tool"],
            )
            .unwrap(),
            connected_backends: IntGaugeVec::new(
                Opts::new("mcp_gateway_connected_backends", "Number of connected backends"),
                &["backend"],
            )
            .unwrap(),
            healthy_backends: IntGaugeVec::new(
                Opts::new("mcp_gateway_healthy_backends", "Number of healthy backends"),
                &["backend"],
            )
            .unwrap(),
            tool_call_duration: HistogramVec::new(
                HistogramOpts::new(
                    "mcp_gateway_tool_call_duration_seconds",
                    "Tool call latency in seconds",
                )
                .buckets(LATENCY_BUCKETS.to_vec()),
                &["backend", "tool", "status"],
            )
            .unwrap(),
            backend_request_duration: HistogramVec::new(
                HistogramOpts::new(
                    "mcp_gateway_backend_request_duration_seconds",
                    "Backend request latency in seconds",
                )
                .buckets(LATENCY_BUCKETS.to_vec()),
                &["backend", "operation"],
            )
            .unwrap(),
        }
    }

    /// Export current metric values as a serializable snapshot.
    pub fn snapshot(&self) -> MetricsSnapshot {
        // Sum across all label combinations for aggregate counters
        let tool_call_total = sum_counter_vec(&self.tool_call_total);
        let tool_call_success = sum_counter_vec(&self.tool_call_success);
        let tool_call_failure = sum_counter_vec(&self.tool_call_failure);

        // Sum connected/healthy across backends
        let connected_backends = sum_gauge_vec(&self.connected_backends);
        let healthy_backends = sum_gauge_vec(&self.healthy_backends);

        // Compute average latency from histogram
        let avg_latency_ms = avg_histogram_ms(&self.tool_call_duration);
        let p99_latency_ms = p99_histogram_ms(&self.tool_call_duration);

        // Collect per-tool metrics
        let per_tool = collect_per_tool_metrics(
            &self.tool_call_total,
            &self.tool_call_success,
            &self.tool_call_failure,
            &self.tool_call_duration,
        );

        MetricsSnapshot {
            tool_call_total,
            tool_call_success,
            tool_call_failure,
            connected_backends,
            healthy_backends,
            avg_latency_ms,
            p99_latency_ms,
            per_tool,
        }
    }

    pub fn register(&self, registry: &prometheus::Registry) {
        let _ = registry.register(Box::new(self.tool_call_total.clone()));
        let _ = registry.register(Box::new(self.tool_call_success.clone()));
        let _ = registry.register(Box::new(self.tool_call_failure.clone()));
        let _ = registry.register(Box::new(self.connected_backends.clone()));
        let _ = registry.register(Box::new(self.healthy_backends.clone()));
        let _ = registry.register(Box::new(self.tool_call_duration.clone()));
        let _ = registry.register(Box::new(self.backend_request_duration.clone()));
    }
}

/// Sum all values across label combinations for an IntCounterVec.
fn sum_counter_vec(cv: &IntCounterVec) -> u64 {
    use prometheus::core::Collector;
    cv.collect()
        .iter()
        .flat_map(|mf| mf.get_metric())
        .map(|m| m.get_counter().get_value() as u64)
        .sum()
}

/// Sum all values across label combinations for an IntGaugeVec.
fn sum_gauge_vec(gv: &IntGaugeVec) -> i64 {
    use prometheus::core::Collector;
    gv.collect()
        .iter()
        .flat_map(|mf| mf.get_metric())
        .map(|m| m.get_gauge().get_value() as i64)
        .sum()
}

/// Compute average latency in ms from a HistogramVec.
fn avg_histogram_ms(hv: &HistogramVec) -> f64 {
    use prometheus::core::Collector;
    let (mut total_sum, mut total_count) = (0.0, 0u64);
    for mf in hv.collect() {
        for m in mf.get_metric() {
            let h = m.get_histogram();
            total_sum += h.get_sample_sum();
            total_count += h.get_sample_count();
        }
    }
    if total_count > 0 {
        (total_sum / total_count as f64) * 1000.0
    } else {
        0.0
    }
}

/// Estimate p99 latency in ms from a HistogramVec using bucket interpolation.
fn p99_histogram_ms(hv: &HistogramVec) -> f64 {
    use prometheus::core::Collector;
    // Merge all bucket counts across label combinations
    let mut merged_buckets: Vec<(f64, u64)> = Vec::new();
    let mut total_count = 0u64;

    for mf in hv.collect() {
        for m in mf.get_metric() {
            let h = m.get_histogram();
            total_count += h.get_sample_count();
            let buckets = h.get_bucket();
            if merged_buckets.is_empty() {
                for b in buckets {
                    merged_buckets.push((b.get_upper_bound(), b.get_cumulative_count()));
                }
            } else {
                for (i, b) in buckets.iter().enumerate() {
                    if i < merged_buckets.len() {
                        merged_buckets[i].1 += b.get_cumulative_count();
                    }
                }
            }
        }
    }

    if total_count == 0 || merged_buckets.is_empty() {
        return 0.0;
    }

    let target = (total_count as f64 * 0.99).ceil() as u64;
    let mut prev_count = 0u64;
    let mut prev_bound = 0.0;

    for &(bound, count) in &merged_buckets {
        if count >= target {
            // Linear interpolation within this bucket
            let bucket_count = count - prev_count;
            if bucket_count == 0 {
                return bound * 1000.0;
            }
            let fraction = (target - prev_count) as f64 / bucket_count as f64;
            return (prev_bound + (bound - prev_bound) * fraction) * 1000.0;
        }
        prev_count = count;
        prev_bound = bound;
    }

    // If we didn't find it, return the last bucket bound
    merged_buckets.last().map(|b| b.0 * 1000.0).unwrap_or(0.0)
}

/// Collect per-(backend, tool) metrics from the label-indexed vectors.
pub fn collect_per_tool_metrics(
    total: &IntCounterVec,
    success: &IntCounterVec,
    failure: &IntCounterVec,
    duration: &HistogramVec,
) -> Vec<ToolMetric> {
    use prometheus::core::Collector;
    use std::collections::HashMap;

    // Gather call counts keyed by (backend, tool)
    let mut keys: HashMap<(String, String), ToolMetric> = HashMap::new();

    for mf in total.collect() {
        for m in mf.get_metric() {
            let labels = m.get_label();
            let backend = labels.iter().find(|l| l.get_name() == "backend").map(|l| l.get_value().to_string()).unwrap_or_default();
            let tool = labels.iter().find(|l| l.get_name() == "tool").map(|l| l.get_value().to_string()).unwrap_or_default();
            let key = (backend.clone(), tool.clone());
            let entry = keys.entry(key).or_insert_with(|| ToolMetric {
                backend,
                tool,
                calls: 0,
                successes: 0,
                failures: 0,
                avg_latency_ms: 0.0,
                p99_latency_ms: 0.0,
            });
            entry.calls = m.get_counter().get_value() as u64;
        }
    }

    for mf in success.collect() {
        for m in mf.get_metric() {
            let labels = m.get_label();
            let backend = labels.iter().find(|l| l.get_name() == "backend").map(|l| l.get_value().to_string()).unwrap_or_default();
            let tool = labels.iter().find(|l| l.get_name() == "tool").map(|l| l.get_value().to_string()).unwrap_or_default();
            if let Some(entry) = keys.get_mut(&(backend, tool)) {
                entry.successes = m.get_counter().get_value() as u64;
            }
        }
    }

    for mf in failure.collect() {
        for m in mf.get_metric() {
            let labels = m.get_label();
            let backend = labels.iter().find(|l| l.get_name() == "backend").map(|l| l.get_value().to_string()).unwrap_or_default();
            let tool = labels.iter().find(|l| l.get_name() == "tool").map(|l| l.get_value().to_string()).unwrap_or_default();
            if let Some(entry) = keys.get_mut(&(backend, tool)) {
                entry.failures = m.get_counter().get_value() as u64;
            }
        }
    }

    // Compute per-tool latency from histogram (labels: backend, tool, status)
    // Group histogram data by (backend, tool), merging across status labels
    let mut latency_data: HashMap<(String, String), (f64, u64, Vec<(f64, u64)>)> = HashMap::new();
    for mf in duration.collect() {
        for m in mf.get_metric() {
            let labels = m.get_label();
            let backend = labels.iter().find(|l| l.get_name() == "backend").map(|l| l.get_value().to_string()).unwrap_or_default();
            let tool = labels.iter().find(|l| l.get_name() == "tool").map(|l| l.get_value().to_string()).unwrap_or_default();
            let h = m.get_histogram();
            let key = (backend, tool);
            let entry = latency_data.entry(key).or_insert_with(|| (0.0, 0, Vec::new()));
            entry.0 += h.get_sample_sum();
            entry.1 += h.get_sample_count();
            let buckets = h.get_bucket();
            if entry.2.is_empty() {
                for b in buckets {
                    entry.2.push((b.get_upper_bound(), b.get_cumulative_count()));
                }
            } else {
                for (i, b) in buckets.iter().enumerate() {
                    if i < entry.2.len() {
                        entry.2[i].1 += b.get_cumulative_count();
                    }
                }
            }
        }
    }

    for ((backend, tool), (sum, count, buckets)) in &latency_data {
        if let Some(entry) = keys.get_mut(&(backend.clone(), tool.clone())) {
            if *count > 0 {
                entry.avg_latency_ms = (sum / *count as f64) * 1000.0;
                // p99 from buckets
                let target = (*count as f64 * 0.99).ceil() as u64;
                let mut prev_count = 0u64;
                let mut prev_bound = 0.0;
                for &(bound, bc) in buckets {
                    if bc >= target {
                        let bucket_count = bc - prev_count;
                        if bucket_count == 0 {
                            entry.p99_latency_ms = bound * 1000.0;
                        } else {
                            let fraction = (target - prev_count) as f64 / bucket_count as f64;
                            entry.p99_latency_ms = (prev_bound + (bound - prev_bound) * fraction) * 1000.0;
                        }
                        break;
                    }
                    prev_count = bc;
                    prev_bound = bound;
                }
                if entry.p99_latency_ms == 0.0 && !buckets.is_empty() {
                    entry.p99_latency_ms = buckets.last().map(|b| b.0 * 1000.0).unwrap_or(0.0);
                }
            }
        }
    }

    let mut result: Vec<ToolMetric> = keys.into_values().collect();
    result.sort_by(|a, b| b.calls.cmp(&a.calls));
    result
}

/// Per-tool metric breakdown.
#[derive(Debug, Clone, Serialize)]
pub struct ToolMetric {
    pub backend: String,
    pub tool: String,
    pub calls: u64,
    pub successes: u64,
    pub failures: u64,
    pub avg_latency_ms: f64,
    pub p99_latency_ms: f64,
}

/// Serializable snapshot of current metric values.
#[derive(Debug, Clone, Serialize)]
pub struct MetricsSnapshot {
    pub tool_call_total: u64,
    pub tool_call_success: u64,
    pub tool_call_failure: u64,
    pub connected_backends: i64,
    pub healthy_backends: i64,
    pub avg_latency_ms: f64,
    pub p99_latency_ms: f64,
    pub per_tool: Vec<ToolMetric>,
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
    pub tool_index: Option<Arc<ToolIndex>>,
    pub discovery_mode: ToolDiscoveryMode,
    /// When set, restricts this handler to only serve the listed backends.
    /// `None` means all backends (default behavior).
    pub route_backends: Option<Vec<String>>,
    pub policy_engine: Option<Arc<PolicyEngine>>,
    pub schema_validator: Option<Arc<SchemaValidator>>,
    pub tenant_registry: Option<Arc<TenantRegistry>>,
    pub quota_tracker: Option<Arc<QuotaTracker>>,
}

/// Merge route-level and tenant-level backend filters.
/// Returns the intersection when both are present, or whichever is set.
fn merge_filters(route: Option<&[String]>, tenant: Option<&[String]>) -> Option<Vec<String>> {
    match (route, tenant) {
        (None, None) => None,
        (Some(r), None) => Some(r.to_vec()),
        (None, Some(t)) => Some(t.to_vec()),
        (Some(r), Some(t)) => {
            // Intersection: only backends in both lists
            let filtered: Vec<String> = r.iter()
                .filter(|name| t.iter().any(|tn| tn == *name))
                .cloned()
                .collect();
            Some(filtered)
        }
    }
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

impl GatewayHandler {
    /// Resolve the tenant for a user and return their allowed backend filter.
    /// Returns None if no tenant system or no tenant matched (single-tenant mode).
    fn resolve_tenant_filter(&self, user: Option<&AuthenticatedUser>) -> Option<Vec<String>> {
        let registry = self.tenant_registry.as_ref()?;
        let user = user?;
        let tenant = registry.resolve(user)?;
        registry.allowed_backends(&tenant).map(|b| b.to_vec())
    }

    /// Check tenant quota (if tenancy is configured).
    async fn check_tenant_quota(&self, user: Option<&AuthenticatedUser>) -> Result<(), GatewayError> {
        let registry = match self.tenant_registry.as_ref() {
            Some(r) => r,
            None => return Ok(()),
        };
        let tracker = match self.quota_tracker.as_ref() {
            Some(t) => t,
            None => return Ok(()),
        };
        let user = match user {
            Some(u) => u,
            None => return Ok(()),
        };
        if let Some(tenant) = registry.resolve(user) {
            let quota = &tenant.config.quota;
            let max_hour = quota.as_ref().and_then(|q| q.max_calls_per_hour);
            let max_day = quota.as_ref().and_then(|q| q.max_calls_per_day);
            if max_hour.is_some() || max_day.is_some() {
                tracker.check_and_increment(&tenant.id, max_hour, max_day).await?;
            }
        }
        Ok(())
    }

    /// Look up a tool by its namespaced name from the cache.
    /// Returns None if cache is empty (validation skipped — backend validates).
    fn find_cached_tool(&self, name: &str) -> Option<Tool> {
        self.cache
            .get_tools()
            .and_then(|tools| tools.into_iter().find(|t| t.name.as_ref() == name))
    }

    /// Handle the `search_tools` meta-tool call.
    /// Each user gets their own cached index built from the tools visible to
    /// their token. The cache is rebuilt on first call and after TTL expiry.
    async fn handle_search_tools(
        &self,
        arguments: Option<JsonObject>,
        context: &RequestContext<RoleServer>,
    ) -> Result<CallToolResult, ErrorData> {
        let index = self.tool_index.as_ref().ok_or_else(|| {
            let e: GatewayError =
                GatewayError::ToolDiscoveryError("Tool index not available".into());
            let ed: ErrorData = e.into();
            ed
        })?;

        let token = extract_token(context);
        let user_id = client_id(context);

        // Populate / refresh the per-user index if missing or expired.
        // Use filtered list when a route restricts visible backends.
        let cache_key = match &self.route_backends {
            Some(backends) => format!("{}:{}", user_id, backends.join(",")),
            None => user_id.clone(),
        };

        if !index.has_valid_cache(&cache_key) {
            match self
                .backend_manager
                .list_tools_filtered(token.as_deref(), self.route_backends.as_deref())
                .await
            {
                Ok(tools) => {
                    if let Err(e) = index.rebuild_user(&cache_key, tools).await {
                        tracing::warn!(user = %user_id, error = %e, "Failed to build tool index for user");
                    }
                }
                Err(e) => {
                    tracing::warn!(user = %user_id, error = %e, "Failed to fetch tools for user index");
                }
            }
        }

        let args = arguments.unwrap_or_default();

        let query = args
            .get("query")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                ErrorData::invalid_params("Missing required parameter: query", None)
            })?
            .to_string();

        let limit = args
            .get("limit")
            .and_then(|v| v.as_u64())
            .map(|v| v.min(50).max(1) as usize);

        let results = index
            .search(&cache_key, &query, limit, None)
            .await
            .map_err(|e| -> ErrorData { e.into() })?;

        let json = serde_json::to_string_pretty(&results).unwrap_or_else(|_| "[]".to_string());

        self.metrics.tool_call_success.with_label_values(&["_gateway", "search_tools"]).inc();
        Ok(CallToolResult::success(vec![Content::text(json)]))
    }

    /// Handle the `execute_tool` meta-tool call.
    async fn handle_execute_tool(
        &self,
        arguments: Option<JsonObject>,
        context: &RequestContext<RoleServer>,
    ) -> Result<CallToolResult, ErrorData> {
        let args = arguments.unwrap_or_default();

        let tool_name = args
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                ErrorData::invalid_params("Missing required parameter: name", None)
            })?
            .to_string();

        let tool_arguments: Option<JsonObject> = args
            .get("arguments")
            .and_then(|v| v.as_object().cloned());

        let token = extract_token(context);
        let user = extract_user(context);
        let cid = client_id(context);

        // Validate that the tool name is properly namespaced
        let (backend_name, _original_name) =
            BackendManager::split_namespaced(&tool_name).map_err(|e| -> ErrorData { e.into() })?;

        // Enforce route access — prevent execute_tool from bypassing virtual route restrictions
        BackendManager::check_route_access(backend_name, self.route_backends.as_deref())
            .map_err(|e| -> ErrorData { e.into() })?;

        self.rate_limiter
            .check(&cid, backend_name)
            .map_err(|msg| -> ErrorData { GatewayError::RateLimited(msg).into() })?;

        // Schema validation for execute_tool
        if let Some(ref validator) = self.schema_validator {
            if let Some(tool) = self.find_cached_tool(&tool_name) {
                validator.validate(&tool_name, &tool, &tool_arguments)
                    .map_err(|e| -> ErrorData { e.into() })?;
            }
        }

        audit::audit_tool_call(
            user.as_ref(),
            &tool_name,
            backend_name,
            Some(&self.audit_buffer),
        );

        let start = Instant::now();
        match self
            .backend_manager
            .call_tool(&tool_name, tool_arguments, token.as_deref())
            .await
        {
            Ok(result) => {
                let elapsed = start.elapsed().as_secs_f64();
                self.metrics.tool_call_success.with_label_values(&[backend_name, _original_name]).inc();
                self.metrics.tool_call_duration.with_label_values(&[backend_name, _original_name, "success"]).observe(elapsed);
                if let Some(ref index) = self.tool_index {
                    index.record_usage(&tool_name);
                }
                Ok(result)
            }
            Err(e) => {
                let elapsed = start.elapsed().as_secs_f64();
                self.metrics.tool_call_failure.with_label_values(&[backend_name, _original_name]).inc();
                self.metrics.tool_call_duration.with_label_values(&[backend_name, _original_name, "error"]).observe(elapsed);
                Err(e.into())
            }
        }
    }
}

impl rmcp::ServerHandler for GatewayHandler {
    fn get_info(&self) -> ServerInfo {
        let instructions = if self.tool_index.is_some()
            && self.discovery_mode == ToolDiscoveryMode::Semantic
        {
            "This gateway aggregates multiple MCP backend servers. \
             To find a tool, call search_tools with a natural language query describing \
             what you want to do. It returns ranked results with full input schemas. \
             Then call execute_tool with the tool name and arguments to run it. \
             Tools are namespaced with the backend name using a double-underscore \
             separator (e.g., 'github__create_issue')."
                .to_string()
        } else {
            "This gateway aggregates multiple MCP backend servers. \
             Tools, resources, and prompts are namespaced with the backend name \
             using a double-underscore separator (e.g., 'github__create_issue')."
                .to_string()
        };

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
            instructions: Some(instructions),
        }
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListToolsResult, ErrorData>> + Send + '_ {
        async move {
            // When semantic discovery is active, return only the two meta-tools
            if self.tool_index.is_some()
                && self.discovery_mode == ToolDiscoveryMode::Semantic
            {
                let tools = vec![
                    meta_tools::search_tools_definition(),
                    meta_tools::execute_tool_definition(),
                ];
                return Ok(ListToolsResult {
                    tools,
                    next_cursor: None,
                    meta: None,
                });
            }

            let extra = Vec::new();

            let token = extract_token(&context);
            let user = extract_user(&context);
            let tenant_filter = self.resolve_tenant_filter(user.as_ref());
            let route_filter = self.route_backends.as_deref();

            // Merge route + tenant filters
            let effective_filter = merge_filters(route_filter, tenant_filter.as_deref());
            let filter = effective_filter.as_deref();
            let has_filter = filter.is_some();

            // Only use cache when no filter is applied (default route, no tenant)
            if !has_filter {
                if let Some(cached) = self.cache.get_tools() {
                    let mut tools = extra;
                    tools.extend(cached);
                    return Ok(ListToolsResult {
                        tools,
                        next_cursor: None,
                        meta: None,
                    });
                }
            }

            // Fetch from backends (filtered by route + tenant)
            let tools = self
                .backend_manager
                .list_tools_filtered(token.as_deref(), filter)
                .await
                .map_err(|e| -> ErrorData { e.into() })?;

            // Cache only for unfiltered route
            if !has_filter {
                self.cache.set_tools(tools.clone());
            }

            let mut all = extra;
            all.extend(tools);

            Ok(ListToolsResult {
                tools: all,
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

            // Intercept meta-tools only in semantic discovery mode
            if self.tool_index.is_some()
                && self.discovery_mode == ToolDiscoveryMode::Semantic
            {
                if tool_name == meta_tools::SEARCH_TOOLS_NAME {
                    self.metrics.tool_call_total.with_label_values(&["_gateway", "search_tools"]).inc();
                    return self.handle_search_tools(request.arguments, &context).await;
                }
                if tool_name == meta_tools::EXECUTE_TOOL_NAME {
                    self.metrics.tool_call_total.with_label_values(&["_gateway", "execute_tool"]).inc();
                    return self.handle_execute_tool(request.arguments, &context).await;
                }
            }

            let token = extract_token(&context);
            let user = extract_user(&context);
            let cid = client_id(&context);

            let (backend_name, original_name) =
                BackendManager::split_namespaced(&tool_name).map_err(|e| -> ErrorData { e.into() })?;

            BackendManager::check_route_access(backend_name, self.route_backends.as_deref())
                .map_err(|e| -> ErrorData { e.into() })?;

            // Per-tool authorization policy check
            if let (Some(ref engine), Some(ref u)) = (&self.policy_engine, &user) {
                engine.check(u, &tool_name).map_err(|e| -> ErrorData { e.into() })?;
            }

            // Tenant-level backend access check
            if let Some(tenant_backends) = self.resolve_tenant_filter(user.as_ref()) {
                BackendManager::check_route_access(backend_name, Some(&tenant_backends))
                    .map_err(|e| -> ErrorData { e.into() })?;
            }

            // Tenant quota check
            self.check_tenant_quota(user.as_ref()).await
                .map_err(|e| -> ErrorData { e.into() })?;

            // Schema validation
            if let Some(ref validator) = self.schema_validator {
                if let Some(tool) = self.find_cached_tool(&tool_name) {
                    validator.validate(&tool_name, &tool, &request.arguments)
                        .map_err(|e| -> ErrorData { e.into() })?;
                }
            }

            tracing::info!(
                tool = %tool_name,
                backend = %backend_name,
                client = %cid,
                "gateway.call_tool"
            );

            self.metrics.tool_call_total.with_label_values(&[backend_name, original_name]).inc();

            self.rate_limiter
                .check(&cid, backend_name)
                .map_err(|msg| -> ErrorData { GatewayError::RateLimited(msg).into() })?;

            audit::audit_tool_call(user.as_ref(), &tool_name, backend_name, Some(&self.audit_buffer));

            let start = Instant::now();
            match self
                .backend_manager
                .call_tool(&tool_name, request.arguments, token.as_deref())
                .await
            {
                Ok(result) => {
                    let elapsed = start.elapsed().as_secs_f64();
                    self.metrics.tool_call_success.with_label_values(&[backend_name, original_name]).inc();
                    self.metrics.tool_call_duration.with_label_values(&[backend_name, original_name, "success"]).observe(elapsed);
                    Ok(result)
                }
                Err(e) => {
                    let elapsed = start.elapsed().as_secs_f64();
                    self.metrics.tool_call_failure.with_label_values(&[backend_name, original_name]).inc();
                    self.metrics.tool_call_duration.with_label_values(&[backend_name, original_name, "error"]).observe(elapsed);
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
            let user = extract_user(&context);
            let tenant_filter = self.resolve_tenant_filter(user.as_ref());
            let route_filter = self.route_backends.as_deref();
            let effective_filter = merge_filters(route_filter, tenant_filter.as_deref());
            let filter = effective_filter.as_deref();
            let has_filter = filter.is_some();

            if !has_filter {
                if let Some(cached) = self.cache.get_resources() {
                    return Ok(ListResourcesResult {
                        resources: cached,
                        next_cursor: None,
                        meta: None,
                    });
                }
            }

            let resources = self
                .backend_manager
                .list_resources_filtered(token.as_deref(), filter)
                .await
                .map_err(|e| -> ErrorData { e.into() })?;

            if !has_filter {
                self.cache.set_resources(resources.clone());
            }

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
            let user = extract_user(&context);
            let tenant_filter = self.resolve_tenant_filter(user.as_ref());
            let route_filter = self.route_backends.as_deref();
            let effective_filter = merge_filters(route_filter, tenant_filter.as_deref());
            let filter = effective_filter.as_deref();

            let templates = self
                .backend_manager
                .list_resource_templates_filtered(token.as_deref(), filter)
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

            BackendManager::check_route_access(backend_name, self.route_backends.as_deref())
                .map_err(|e| -> ErrorData { e.into() })?;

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
            let user = extract_user(&context);
            let tenant_filter = self.resolve_tenant_filter(user.as_ref());
            let route_filter = self.route_backends.as_deref();
            let effective_filter = merge_filters(route_filter, tenant_filter.as_deref());
            let filter = effective_filter.as_deref();
            let has_filter = filter.is_some();

            if !has_filter {
                if let Some(cached) = self.cache.get_prompts() {
                    return Ok(ListPromptsResult {
                        prompts: cached,
                        next_cursor: None,
                        meta: None,
                    });
                }
            }

            let prompts = self
                .backend_manager
                .list_prompts_filtered(token.as_deref(), filter)
                .await
                .map_err(|e| -> ErrorData { e.into() })?;

            if !has_filter {
                self.cache.set_prompts(prompts.clone());
            }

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

            BackendManager::check_route_access(backend_name, self.route_backends.as_deref())
                .map_err(|e| -> ErrorData { e.into() })?;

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
