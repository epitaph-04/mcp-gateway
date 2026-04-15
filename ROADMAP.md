# Enterprise-Grade MCP Gateway: Feature Analysis & Gap Assessment

## Context
This document provides an extensive analysis of enterprise-grade MCP gateway features, compared against the current `mcp-gateway` repo implementation. The goal is to identify what's implemented, what's missing, and prioritize gaps.

---

## 1. FEATURE MATRIX: Enterprise MCP Gateway vs This Repo

### Legend: [x] Implemented | [~] Partial | [ ] Missing

---

### A. SECURITY & AUTHENTICATION

| # | Feature | Status | Details |
|---|---------|--------|---------|
| 1 | OAuth 2.0 / OIDC Proxy | [x] | Full auth code flow with PKCE, upstream OIDC delegation (`src/auth/oauth_server.rs`) |
| 2 | JWT Validation (JWKS) | [x] | Signature verification, periodic JWKS refresh (`src/auth/jwks.rs`) |
| 3 | Bearer Token Middleware | [x] | Extracts & validates tokens on every request (`src/auth/oauth_middleware.rs`) |
| 4 | Token Forwarding to Backends | [x] | Per-request token propagation to HTTP backends (`src/backend/mod.rs`) |
| 5 | Dynamic Client Registration (RFC 7591) | [x] | MCP clients can register dynamically (`src/auth/oauth_server.rs`) |
| 6 | Scope-Based Access Control | [~] | Scopes extracted from JWT but **not enforced per-tool/per-backend** — no RBAC policy engine |
| 7 | mTLS (Mutual TLS) | [ ] | No mTLS — client certificate verification for service-to-service auth |
| 9 | Per-Tool / Per-Backend Authorization Policies | [ ] | No policy engine (e.g., OPA, Cedar, Casbin) for fine-grained tool-level authz |
| 10 | IP Allowlisting / Geo-Blocking | [ ] | No network-level access control |
| 11 | Secret Management Integration | [~] | Env var expansion in config (`${VAR}`) but no Vault/KMS/Secret Manager integration |
| 12 | Token Revocation / Blacklisting | [ ] | No token revocation list or real-time revocation checks |

---

### B. TRAFFIC MANAGEMENT & ROUTING

| # | Feature | Status | Details |
|---|---------|--------|---------|
| 13 | Multi-Backend Aggregation | [x] | Tools/resources/prompts merged from all backends with namespace prefixing (`backend__tool`) |
| 14 | Per-Client Rate Limiting | [x] | Token bucket via `governor` crate, 10 req/s default (`src/middleware/rate_limit.rs`) |
| 15 | Per-Backend Rate Limiting | [x] | Separate bucket per backend, 50 req/s default |
| 16 | Circuit Breaker | [x] | 3-state (Closed/Open/HalfOpen), configurable threshold & timeout (`src/backend/health.rs`) |
| 17 | Health Checks | [x] | Periodic `list_tools()` pings, configurable interval |
| 18 | Weighted / Priority Routing | [ ] | No load balancing across replicas of same backend |
| 19 | Request Retry with Backoff | [x] | Exponential backoff with configurable `max_retries`, `initial_backoff_ms`, `max_backoff_ms` per backend (`src/backend/mod.rs`, `src/config.rs`) |
| 20 | Request Timeout Configuration | [x] | Per-backend `timeout_secs` (default 30) wrapping all RPC calls via `tokio::time::timeout` (`src/backend/mod.rs`) |
| 21 | Canary / Blue-Green Routing | [ ] | No traffic splitting or progressive rollout |
| 22 | Request Queuing / Backpressure | [ ] | No queue — requests rejected immediately when rate limited |
| 23 | Sticky Sessions / Affinity | [ ] | No session affinity for stateful backends |
| 24 | Geographic / Latency-Based Routing | [ ] | No multi-region awareness |
| 25 | Request/Response Transformation | [ ] | No middleware for payload modification before/after backend |
| 26 | Request Deduplication / Idempotency | [ ] | No idempotency key support |

---

### C. OBSERVABILITY & MONITORING

| # | Feature | Status | Details |
|---|---------|--------|---------|
| 27 | Prometheus Metrics | [x] | 7 metric families: tool calls (total/success/fail) with `[backend,tool]` labels, connected/healthy backends with `[backend]` labels, tool call duration histogram, backend request duration histogram (`src/gateway.rs`) |
| 28 | Structured Logging (JSON) | [x] | Configurable JSON/text format with tracing (`src/main.rs`) |
| 29 | Audit Logging | [x] | Tool calls, resource reads, prompt gets — with user identity (`src/middleware/audit.rs`) |
| 30 | Real-Time Event Streaming (SSE) | [x] | Dashboard SSE stream with 15s heartbeat (`src/dashboard/mod.rs`) |
| 31 | Health Endpoint | [x] | `/health` with backend count and overall status |
| 32 | Distributed Tracing (OpenTelemetry) | [x] | Optional `otlp` feature flag — OTLP/gRPC span export to Jaeger/Tempo, `TracingConfig` in YAML, structured `tracing::info!` with tool/backend/client fields (`src/main.rs`, `src/gateway.rs`) |
| 33 | Latency Histograms / P99 Metrics | [x] | `HistogramVec` for `tool_call_duration_seconds` and `backend_request_duration_seconds`, p99 estimation from buckets, avg/p99 in dashboard (`src/gateway.rs`) |
| 34 | Per-Tool / Per-Backend Metrics | [x] | All counters/gauges use `IntCounterVec`/`IntGaugeVec` with `["backend","tool"]` labels (`src/gateway.rs`) |
| 35 | Error Rate Alerting / SLO Monitoring | [ ] | No alerting rules or SLO definitions |
| 36 | Request/Response Payload Logging | [ ] | Audit logs event type but not request/response bodies |
| 37 | External Log Shipping | [ ] | Logs to stdout only — no direct integration with ELK, Datadog, Splunk |
| 38 | Cost Attribution / Usage Metering | [ ] | No per-user or per-tenant usage tracking for billing |

---

### D. CACHING & PERFORMANCE

| # | Feature | Status | Details |
|---|---------|--------|---------|
| 39 | In-Memory TTL Cache | [x] | Tool/resource/prompt list caching with configurable TTL (`src/middleware/cache.rs`) |
| 40 | Event-Driven Cache Invalidation | [x] | Backend notifications trigger cache invalidation (`src/backend/client_handler.rs`) |
| 41 | Per-User Semantic Index Cache | [x] | Discovery index cached per user with TTL (`src/discovery/index.rs`) |
| 42 | Distributed Cache (Redis/Memcached) | [ ] | In-memory only — cache lost on restart, not shared across instances |
| 43 | Response Caching (Tool Results) | [ ] | Only list caching — individual tool call results not cached |
| 44 | Cache Warm-Up on Startup | [ ] | Cache built lazily on first request — cold start penalty |
| 45 | Connection Pooling | [~] | HTTP backends use reqwest (has connection pool), but no explicit pool config |

---

### E. TOOL DISCOVERY & INTELLIGENCE

| # | Feature | Status | Details |
|---|---------|--------|---------|
| 46 | Semantic Tool Search | [x] | FastEmbed embeddings (all-MiniLM-L6-v2), cosine similarity (`src/discovery/index.rs`) |
| 47 | Meta-Tools (search_tools, execute_tool) | [x] | LLM-friendly discovery interface (`src/discovery/meta_tools.rs`) |
| 48 | Discovery Modes (Semantic / All) | [x] | Configurable: expose only meta-tools or all tools directly |
| 49 | Tool Schema Validation | [ ] | No input validation against JSON schema before forwarding to backend |
| 50 | Tool Versioning | [ ] | No version tracking — tools assumed immutable between cache refreshes |
| 51 | Tool Deprecation / Lifecycle | [ ] | No deprecation markers or migration paths |
| 52 | Tool Usage Analytics | [ ] | Call counts exist but no per-tool popularity tracking |
| 53 | Tool Composition / Chaining | [ ] | No server-side tool orchestration or workflow engine |

---

### F. MULTI-TENANCY & GOVERNANCE

| # | Feature | Status | Details |
|---|---------|--------|---------|
| 54 | User Identity Propagation | [x] | Subject, email, scopes extracted from JWT and passed through |
| 55 | Namespace Isolation | [x] | Backend-level namespacing prevents tool name collisions |
| 56 | Tenant / Organization Isolation | [ ] | No workspace or org-level isolation — single tenant |
| 57 | Per-Tenant Backend Visibility | [ ] | All users see all backends — no backend-level access control |
| 58 | Per-Tenant Rate Limits / Quotas | [ ] | Rate limits are global config — not per-tenant or per-org |
| 59 | Per-Tenant Audit Streams | [ ] | Single audit stream — not partitioned by tenant |
| 60 | Data Residency / Compliance Controls | [ ] | No data locality enforcement |

---

### G. OPERATIONS & DEPLOYMENT

| # | Feature | Status | Details |
|---|---------|--------|---------|
| 61 | YAML Configuration | [x] | Full config with env var expansion (`src/config.rs`) |
| 62 | Dynamic Backend Management | [x] | Add/remove/update backends at runtime via API (`src/dashboard/mod.rs`) |
| 63 | Config Persistence | [x] | Dashboard changes saved back to YAML |
| 64 | Graceful Shutdown | [x] | SIGINT handling, backend cleanup, 5s timeout (`src/main.rs`) |
| 65 | Web Dashboard | [x] | Leptos SSR dashboard with real-time updates (`src/dashboard/`) |
| 66 | CLI Arguments | [x] | Config file path via `--config` flag |
| 67 | Horizontal Scaling / Clustering | [ ] | Single-instance only — no leader election, shared state, or coordination |
| 68 | Hot Config Reload | [ ] | Config changes require restart (except backend CRUD via dashboard) |
| 69 | Kubernetes Operator / Helm Chart | [ ] | No k8s-native deployment artifacts |
| 70 | Docker Image / Compose | [ ] | No containerization artifacts |
| 71 | Database-Backed State | [ ] | All state in-memory — lost on restart |
| 72 | Backup / Restore | [ ] | No state export/import beyond config.yaml |
| 73 | Plugin / Extension System | [ ] | No middleware pipeline for custom plugins |
| 74 | API Versioning | [ ] | No versioned API endpoints |
| 75 | Feature Flags | [ ] | No feature toggle system |

---

## 2. CURRENT IMPLEMENTATION SUMMARY

### What This Gateway Does Well (Strengths)
1. **Complete OAuth2/OIDC proxy** — full authorization code flow with PKCE, dynamic client registration, JWKS validation
2. **Sophisticated backend management** — multi-transport (HTTP + stdio), circuit breakers, health checks, graceful shutdown
3. **Semantic tool discovery** — embedding-based search is a differentiating feature not found in most gateways
4. **Real-time dashboard** — SSR + SSE provides operational visibility without external tools
5. **Clean architecture** — well-separated modules, proper error types, async throughout
6. **Dual-layer rate limiting** — both client-side and backend-side protection

### Architecture Stats
- **~4,000+ lines of Rust** across 15+ source files
- **30 external crate dependencies** (+ 4 optional OTel crates behind `otlp` feature)
- **13 HTTP endpoints** (MCP + OAuth + Dashboard + API)
- **7 Prometheus metric families** exposed (counters, gauges, histograms — all with per-backend/per-tool labels)

---

## 3. GAP ANALYSIS: TOP PRIORITY MISSING FEATURES

### Tier 1 — Critical for Enterprise Production

| Priority | Feature | Status |
|----------|---------|--------|
| ~~P0~~ | ~~**Distributed Tracing (OpenTelemetry)**~~ | DONE (Phase 1) — optional `otlp` feature, OTLP/gRPC export |
| ~~P0~~ | ~~**Latency Metrics / Histograms**~~ | DONE (Phase 1) — `HistogramVec` with buckets, avg/p99 in dashboard |
| ~~P0~~ | ~~**Per-Tool/Per-Backend Metric Labels**~~ | DONE (Phase 1) — `IntCounterVec`/`IntGaugeVec` with `[backend,tool]` labels |
| ~~P0~~ | ~~**Request Timeouts**~~ | DONE (Phase 1) — per-backend `timeout_secs`, `tokio::time::timeout` wrapping |
| P1 | **Per-Tool Authorization Policies** | Scopes exist but aren't enforced — any authenticated user can call any tool |
| P1 | **Docker / Container Image** | Table stakes for enterprise deployment |
| P1 | **mTLS (Mutual TLS)** | Client certificate verification for service-to-service authentication |

### Tier 2 — Important for Scale

| Priority | Feature | Status |
|----------|---------|--------|
| P2 | **Distributed Cache (Redis)** | Required for horizontal scaling — in-memory cache doesn't share across instances |
| ~~P2~~ | ~~**Request Retry with Backoff**~~ | DONE (Phase 1) — exponential backoff, configurable `RetryConfig` per backend |
| P2 | **Multi-Tenancy** | Enterprise deployments need org/workspace isolation |
| P2 | **Per-Tenant Quotas** | Different customers need different usage limits |
| P2 | **Hot Config Reload** | Config changes shouldn't require restart in production |

### Tier 3 — Nice-to-Have for Maturity

| Priority | Feature | Why Useful |
|----------|---------|-----------|
| P3 | **Request/Response Payload Logging** | Debugging and compliance — full request audit trail |
| P3 | **Cost Attribution / Usage Metering** | Chargeback and billing for tool usage |
| P3 | **Tool Schema Validation** | Catch invalid inputs before they reach backends |
| P3 | **Kubernetes Operator** | Cloud-native deployment and auto-scaling |
| P3 | **Plugin / Extension System** | Custom middleware without forking |
| P3 | **Canary Routing** | Safe rollout of backend changes |

---

## 4. SCORECARD

| Category | Implemented | Partial | Missing | Score |
|----------|------------|---------|---------|-------|
| Security & Auth | 5 | 2 | 4 | **64%** |
| Traffic Management | 7 | 0 | 7 | **50%** |
| Observability | 8 | 0 | 4 | **67%** |
| Caching & Perf | 3 | 1 | 3 | **50%** |
| Tool Discovery | 3 | 0 | 4 | **43%** |
| Multi-Tenancy | 2 | 0 | 5 | **29%** |
| Operations | 6 | 0 | 8 | **43%** |
| **TOTAL** | **34** | **3** | **35** | **49%** |

After Phase 1 completion, the score improved from 42% to 49%. All P0 observability gaps are now closed. Traffic management improved from 36% to 50% with timeouts and retries. Observability jumped from 42% to 67% with labeled metrics, histograms, and distributed tracing. Remaining gaps are primarily in security hardening, multi-tenancy, and operations.

---

## 5. PHASED IMPLEMENTATION ROADMAP

---

### PHASE 1: Observability & Reliability Foundation -- COMPLETED

**Status:** All 5 features implemented and compiling. Dashboard updated with latency cards, per-backend timeout/retry columns.

**Implementation order** (dependency-driven):

#### 1.1 Per-Tool/Per-Backend Metric Labels
- **Modify** `src/gateway.rs` — Replace `IntCounter` with `IntCounterVec` using labels `["backend", "tool"]`. `connected_backends`/`healthy_backends` become `IntGaugeVec` with `["backend"]` label.
- **Modify** `src/backend/mod.rs` — Set per-backend gauge values in `start_backend_health_check`.
- **Modify** `src/dashboard/mod.rs` — Update `MetricsSnapshot` to handle vector metrics.
- **New crates:** None (`prometheus` already supports `IntCounterVec`).
- **Verify:** `/metrics` shows `mcp_gateway_tool_call_total{backend="x",tool="y"} N`.

#### 1.2 Latency Histograms (P50/P95/P99)
- **Modify** `src/gateway.rs` — Add `HistogramVec` fields: `tool_call_duration_seconds` (labels: `["backend","tool","status"]`) and `backend_request_duration_seconds` (labels: `["backend","operation"]`). Buckets: `[0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]`.
- **Modify** `src/backend/mod.rs` — Instrument each RPC method with `Instant::now()` / `elapsed()`.
- **Depends on:** 1.1 (same label convention).
- **Verify:** `/metrics` shows `_bucket`, `_sum`, `_count` lines for histograms.

#### 1.3 OpenTelemetry Distributed Tracing
- **Modify** `Cargo.toml` — Add `opentelemetry 0.28`, `opentelemetry-otlp 0.28`, `opentelemetry_sdk 0.28`, `tracing-opentelemetry 0.29`.
- **Modify** `src/config.rs` — Add `TracingConfig { enabled, otlp_endpoint, service_name, sample_rate }`.
- **Modify** `src/main.rs` — Add OTel tracing layer to subscriber stack. Shutdown tracer on graceful exit.
- **Modify** `src/gateway.rs` — Add `tracing::info_span!` in `call_tool`, `list_tools`, `read_resource`, `get_prompt` with backend/tool/client fields.
- **Modify** `src/backend/mod.rs` — Create child spans for backend RPC calls. Inject `traceparent` header (W3C Trace Context) into HTTP backend requests.
- **Modify** `src/auth/oauth_middleware.rs` — Add span for token validation.
- **Verify:** Run with Jaeger. Make a tool call. Verify parent-child spans: `gateway.call_tool` → `backend.call_tool`.

#### 1.4 Request Timeout Configuration
- **Modify** `src/config.rs` — Add `timeout_secs: u64` (default 30) to `BackendConfig`, optional `global_timeout_secs` to `GatewayConfig`.
- **Modify** `src/backend/mod.rs` — Store `timeout: Duration` per backend. Wrap all RPC calls with `tokio::time::timeout()`.
- **Modify** `src/error.rs` — Add `Timeout(String)` variant.
- **New crates:** None (tokio built-in).
- **Verify:** Configure 1s timeout, point at slow backend → timeout error returned.

#### 1.5 Request Retry with Exponential Backoff
- **Create** `src/backend/retry.rs` — Retry wrapper with `IsRetryable` trait. Only retry on `BackendServiceError`, `Timeout`, `BackendUnhealthy`. Never retry `RateLimited`, `Forbidden`, `InvalidNamespacedName`.
- **Modify** `Cargo.toml` — Add `backon = "1"`.
- **Modify** `src/config.rs` — Add `RetryConfig { max_retries: 2, initial_backoff_ms: 100, max_backoff_ms: 5000, backoff_multiplier: 2.0 }` to `BackendConfig`.
- **Modify** `src/backend/mod.rs` — Wrap `call_tool`, `read_resource`, `get_prompt` with retry.
- **Depends on:** 1.4 (timeouts trigger retries).
- **Verify:** Mock backend fails twice then succeeds → call succeeds with 3 attempts visible in metrics.

---

### PHASE 2: Security Hardening

#### 2.1 Per-Tool Authorization Policies
- **Create** `src/auth/policy.rs` — `PolicyEngine` with `Vec<PolicyRule>`. Rules have `ToolMatcher` (exact/prefix/glob), `allow_scopes`, `allow_roles`, `deny` flag. Deny rules evaluated first.
- **Modify** `src/config.rs` — Add `authorization: AuthorizationConfig { default_policy: "allow"|"deny", rules: Vec<PolicyRule> }`.
- **Modify** `src/gateway.rs` — Add `policy_engine` to `GatewayHandler`. Check in `call_tool` before backend dispatch.
- **Modify** `src/auth/mod.rs` — Extend `AuthenticatedUser` with `roles: Vec<String>` from JWT claims.
- **Depends on:** None.
- **Verify:** Deny `github__delete_*` for `mcp:read` scope → 403. Allow for `mcp:write` → success.

#### 2.2 Tool Input Schema Validation
- **Create** `src/middleware/validation.rs` — `SchemaValidator` with `DashMap<String, jsonschema::Validator>` cache. Compile tool's `input_schema` on first use.
- **Modify** `Cargo.toml` — Add `jsonschema = "0.28"`.
- **Modify** `src/gateway.rs` — Validate arguments in `call_tool` before forwarding.
- **Modify** `src/config.rs` — Add `validation: ValidationConfig { enabled, strict }`.
- **Verify:** Call tool with missing required field → detailed `INVALID_PARAMS` error.

#### 2.3 Token Revocation / Blacklisting
- **Create** `src/auth/revocation.rs` — `TokenBlacklist` using `DashMap<String, Instant>` keyed by JWT `jti` (or token hash). Background cleanup task.
- **Modify** `src/auth/oauth_middleware.rs` — Check blacklist after JWT validation.
- **Modify** `src/dashboard/mod.rs` — Add `POST /api/tokens/revoke` endpoint.
- **Verify:** Revoke token via API → subsequent requests return 401.

#### 2.4 mTLS (Mutual TLS)
- **Modify** `Cargo.toml` — Add `axum-server 0.7` (tls-rustls), `rustls 0.23`, `rustls-pemfile 2`.
- **Modify** `src/config.rs` — Add `MtlsConfig { enabled, ca_cert_path, server_cert_path, server_key_path }` to `ServerConfig`.
- **Modify** `src/main.rs` — Configure `rustls::ServerConfig` with `client_auth_required`, load CA cert for client verification, bind with `axum_server::bind_rustls`.
- **Modify** `src/auth/mod.rs` — Extract client certificate CN/SAN into `AuthenticatedUser` for identity propagation.
- **Verify:** Client with valid cert → authenticated. Client without cert or wrong CA → connection rejected.

---

### PHASE 3: Multi-Tenancy & Scale

#### 3.1 Tenant/Organization Isolation Model
- **Create** `src/tenant/mod.rs` — `Tenant { id, name, allowed_backends, rate_limit, quota, metadata }` and `TenantRegistry` with claim-based resolution.
- **Modify** `src/config.rs` — Add `tenants: Vec<TenantConfig>` mapping JWT claims to tenants.
- **Modify** `src/auth/mod.rs` — Extend `AuthenticatedUser` with `tenant_id: Option<String>`.
- **Modify** `src/auth/oauth_middleware.rs` — Resolve tenant from JWT claims post-validation.
- **Verify:** Two tenants with different claim patterns → correct resolution. No tenants config → single-tenant mode (backward compatible).

#### 3.2 Per-Tenant Backend Visibility
- **Modify** `src/backend/mod.rs` — Add `list_all_tools_for_tenant(token, allowed_backends)` filtering backend iteration. Same for resources/prompts.
- **Modify** `src/gateway.rs` — In `list_tools`/`call_tool`, resolve tenant and filter by `allowed_backends`.
- **Depends on:** 3.1.
- **Verify:** Tenant A (backends: `["github"]`) cannot call `jira__*` tools or see them in `list_tools`.

#### 3.3 Per-Tenant Rate Limits and Quotas
- **Create** `src/middleware/quota.rs` — `QuotaTracker` with `DashMap<String, AtomicU64>` and periodic reset.
- **Modify** `src/middleware/rate_limit.rs` — Add `TenantRateLimiter` to `GatewayRateLimiter`.
- **Modify** `src/config.rs` — Add `QuotaConfig { max_calls_per_hour, max_calls_per_day }` to tenant config.
- **Modify** `src/gateway.rs` — Apply tenant-specific rate limits and quotas in `call_tool`.
- **Depends on:** 3.1, 3.2.
- **Verify:** Tenant with `max_calls_per_hour: 5` → 6th call rejected.

#### 3.4 Hot Configuration Reload
- **Create** `src/config_watcher.rs` — File watcher using `notify` crate. Debounce 500ms, parse new config, diff, apply changes.
- **Modify** `Cargo.toml` — Add `notify = "7"`.
- **Modify** `src/main.rs` — Wrap config in `Arc<ArcSwap<GatewayConfig>>`. Start watcher task.
- **Modify** `src/middleware/rate_limit.rs` — Add `reload()` method.
- **Limitation:** Server host/port and TLS require restart.
- **Verify:** Edit config.yaml to add backend → appears within seconds without restart.

#### 3.5 Distributed Cache with Redis
- **Create** `src/middleware/cache_backend.rs` — `CacheBackend` async trait abstracting get/set/invalidate for tools/resources/prompts.
- **Create** `src/middleware/redis_cache.rs` — `RedisCacheLayer` implementing `CacheBackend` with `SET EX`/`GET`/`DEL`. Redis pub/sub for cross-instance invalidation.
- **Modify** `Cargo.toml` — Add `redis = { version = "0.27", features = ["tokio-comp", "connection-manager"] }`.
- **Modify** `src/middleware/cache.rs` — Implement `CacheBackend` for existing `CacheLayer`.
- **Modify** `src/config.rs` — Add `CacheBackendConfig { InMemory | Redis { url, prefix } }`.
- **Modify** `src/gateway.rs` — Change `cache: Arc<CacheLayer>` to `cache: Arc<dyn CacheBackend>`.
- **Verify:** Two gateway instances sharing Redis → cache invalidation propagates across both.

---

### PHASE 4: Operations & Ecosystem

#### 4.1 Request/Response Payload Logging
- **Create** `src/middleware/payload_log.rs` — `PayloadLogger` with configurable redaction patterns (regex), max body size, log target.
- **Modify** `src/config.rs` — Add `PayloadLoggingConfig { enabled, max_body_size, redact_fields, target }`.
- **Modify** `src/gateway.rs` — Log request/response in `call_tool`.
- **Verify:** Enable logging → request/response bodies in logs. Redacted fields show `***`.

#### 4.2 Cost Attribution / Usage Metering
- **Create** `src/middleware/metering.rs` — `UsageMeter` with `DashMap<MeterKey, AtomicU64>`. Hourly buckets. Periodic flush to configurable sink (log, webhook, Prometheus).
- **Modify** `src/gateway.rs` — Record usage after successful `call_tool`.
- **Modify** `src/dashboard/mod.rs` — Add `GET /api/usage` endpoint.
- **Depends on:** Phase 3 (tenant_id for attribution).
- **Verify:** Multiple tool calls → usage counts in `/api/usage` grouped by tenant/user/tool.

#### 4.3 Plugin/Extension Middleware System
- **Create** `src/plugin/mod.rs` — `GatewayPlugin` trait with hooks: `on_tool_call_pre`, `on_tool_call_post`, `on_list_tools`. `PluginRegistry` runs plugins in configured order.
- **Modify** `src/gateway.rs` — Run plugin hooks around `call_tool` and `list_tools`.
- **Modify** `src/config.rs` — Add `plugins: Vec<PluginConfig>`.
- **Verify:** Test plugin that blocks a specific tool → tool blocked. Test plugin that adds metadata → metadata appears.

#### 4.4 Canary Routing
- **Create** `src/backend/canary.rs` — `CanaryRouter` with weight-based selection and optional sticky routing (user hash).
- **Modify** `src/config.rs` — Add `canary_routes: Vec<CanaryConfig { primary, canary, weight, sticky }>`.
- **Modify** `src/backend/mod.rs` — Check canary routes before backend dispatch.
- **Depends on:** 3.4 (hot reload for adjusting weights).
- **Verify:** Weight 0.5, 1000 requests → ~50/50 split. Sticky → same user always same backend.

#### 4.5 Dockerfile & docker-compose
- **Create** `Dockerfile` — Multi-stage: `rust:1.85-slim` builder → `debian:bookworm-slim` runtime.
- **Create** `docker-compose.yml` — Gateway + Redis + Jaeger + Prometheus full stack.
- **Create** `prometheus.yml` — Scrape config for gateway.
- **Create** `.dockerignore` — Exclude `target/`, `.git/`, `.fastembed_cache/`.
- **Verify:** `docker compose up` → gateway accessible, Jaeger shows traces, Prometheus scrapes metrics.

#### 4.6 Kubernetes Helm Chart
- **Create** `charts/mcp-gateway/` — Chart.yaml, values.yaml, templates for Deployment, Service, ConfigMap, Ingress, HPA, ServiceMonitor.
- Readiness/liveness probes use `/health`. ConfigMap holds config.yaml. Secrets for OAuth credentials.
- **Depends on:** 4.5 (Docker image).
- **Verify:** `helm template` renders valid YAML. `helm install` on test cluster → pods run.

---

## 6. NEW DEPENDENCIES SUMMARY

| Phase | Crate | Version | Purpose |
|-------|-------|---------|---------|
| 1 | `opentelemetry` | 0.28 | Tracing API |
| 1 | `opentelemetry-otlp` | 0.28 | OTLP exporter |
| 1 | `opentelemetry_sdk` | 0.28 | SDK runtime |
| 1 | `tracing-opentelemetry` | 0.29 | Bridge tracing → OTel |
| 1 | `backon` | 1 | Retry with backoff |
| 2 | `jsonschema` | 0.28 | Schema validation |
| 2 | `axum-server` | 0.7 | TLS termination |
| 2 | `rustls` | 0.23 | TLS implementation |
| 2 | `rustls-pemfile` | 2 | PEM parsing |
| 3 | `notify` | 7 | File system watcher |
| 3 | `redis` | 0.27 | Distributed cache |
| 4 | `regex` | 1 | Payload redaction |

## 7. NEW FILES SUMMARY

| Phase | File | Purpose |
|-------|------|---------|
| 1 | `src/backend/retry.rs` | Retry with exponential backoff |
| 2 | `src/auth/policy.rs` | Per-tool authorization policies |
| 2 | `src/middleware/validation.rs` | Tool input schema validation |
| 2 | `src/auth/revocation.rs` | Token blacklisting |
| 3 | `src/tenant/mod.rs` | Tenant isolation model |
| 3 | `src/middleware/quota.rs` | Usage quotas |
| 3 | `src/config_watcher.rs` | Hot config reload |
| 3 | `src/middleware/cache_backend.rs` | Cache trait abstraction |
| 3 | `src/middleware/redis_cache.rs` | Redis cache implementation |
| 4 | `src/middleware/payload_log.rs` | Payload logging |
| 4 | `src/middleware/metering.rs` | Usage metering |
| 4 | `src/plugin/mod.rs` | Plugin system |
| 4 | `src/backend/canary.rs` | Canary routing |
| 4 | `Dockerfile` | Container image |
| 4 | `docker-compose.yml` | Full stack compose |
| 4 | `charts/mcp-gateway/` | Helm chart (7 files) |

## 8. CRITICAL FILES (Modified in Multiple Phases)

| File | Phases | Role |
|------|--------|------|
| `src/gateway.rs` | 1,2,3,4 | Central handler — metrics, tracing, policy, plugins all wired here |
| `src/backend/mod.rs` | 1,2,3,4 | Backend manager — timeouts, retries, canary, tenant filtering |
| `src/config.rs` | 1,2,3,4 | Config root — every feature adds its config struct here |
| `src/main.rs` | 1,2,3,4 | Server bootstrap — all components wired together |
| `src/error.rs` | 1,2,3 | Error enum — new variants per phase (Timeout, SchemaValidation, QuotaExceeded) |
| `Cargo.toml` | 1,2,3,4 | Dependencies added per phase |
