# Dashboard Search Playground Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a Search Playground tab to the dashboard where authenticated users can search tools, view results with scores/schemas, and execute tools interactively.

**Architecture:** New REST endpoints in the Rust dashboard module proxy to ToolIndex and BackendManager. SolidJS frontend adds tab navigation and a SearchPlayground component with auth, search, and execute capabilities.

**Tech Stack:** Rust (axum), SolidJS, Vite, CSS

---

### Task 1: Backend — Playground API Endpoints

**Files:**
- Modify: `src/dashboard/mod.rs`

- [ ] **Step 1: Add playground search handler**

Add after the existing handlers in `src/dashboard/mod.rs`:

```rust
#[derive(Debug, Deserialize)]
struct PlaygroundSearchRequest {
    query: String,
    limit: Option<usize>,
}

async fn api_playground_search(
    State(state): State<DashboardState>,
    headers: axum::http::HeaderMap,
    axum::Json(req): axum::Json<PlaygroundSearchRequest>,
) -> impl IntoResponse {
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

    // Rebuild index if needed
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
```

- [ ] **Step 2: Add playground execute handler**

```rust
#[derive(Debug, Deserialize)]
struct PlaygroundExecuteRequest {
    name: String,
    arguments: Option<serde_json::Map<String, serde_json::Value>>,
}

async fn api_playground_execute(
    State(state): State<DashboardState>,
    headers: axum::http::HeaderMap,
    axum::Json(req): axum::Json<PlaygroundExecuteRequest>,
) -> impl IntoResponse {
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

fn extract_bearer(headers: &axum::http::HeaderMap) -> Option<String> {
    headers.get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .map(|t| t.to_string())
}
```

- [ ] **Step 3: Add DashboardState fields for OAuth and ToolIndex**

Add to `DashboardState`:

```rust
pub oauth_server: Option<Arc<OAuthServer>>,
pub tool_index: Option<Arc<ToolIndex>>,
```

Update wherever `DashboardState` is constructed in `src/main.rs` to pass these.

- [ ] **Step 4: Register the routes**

Add to the router builder in `dashboard_router()`:

```rust
.route("/api/playground/search", post(api_playground_search))
.route("/api/playground/execute", post(api_playground_execute))
```

- [ ] **Step 5: Verify it compiles**

Run: `cargo check`
Expected: No errors

- [ ] **Step 6: Commit**

```bash
git add src/dashboard/mod.rs src/main.rs
git commit -m "feat(dashboard): add playground search and execute API endpoints"
```

---

### Task 2: Frontend — Tab Navigation

**Files:**
- Modify: `dashboard-ui/src/App.tsx`
- Create: `dashboard-ui/src/components/TabBar.tsx`

- [ ] **Step 1: Create TabBar component**

```tsx
// dashboard-ui/src/components/TabBar.tsx
export default function TabBar(props: { active: string; onChange: (tab: string) => void }) {
  const tabs = [
    { id: "overview", label: "Overview" },
    { id: "search", label: "Search" },
  ];

  return (
    <div class="tab-bar">
      {tabs.map((tab) => (
        <button
          class={`tab-btn${props.active === tab.id ? " active" : ""}`}
          onClick={() => props.onChange(tab.id)}
        >
          {tab.label}
        </button>
      ))}
    </div>
  );
}
```

- [ ] **Step 2: Update App.tsx to use tabs**

```tsx
import { createSignal, onMount, onCleanup, Show } from "solid-js";
import type { DashboardData } from "./types";
import TopBar from "./components/TopBar";
import TabBar from "./components/TabBar";
import StatsGrid from "./components/StatsGrid";
import ToolMetricsTable from "./components/ToolMetricsTable";
import BackendsTable from "./components/BackendsTable";
import RoutesTable from "./components/RoutesTable";
import AuditTable from "./components/AuditTable";
import AddBackendModal from "./components/AddBackendModal";
import AddRouteModal from "./components/AddRouteModal";
import SearchPlayground from "./components/SearchPlayground";

// ... existing EMPTY const and signals ...

export default function App() {
  const [data, setData] = createSignal<DashboardData>(EMPTY);
  const [showBackendModal, setShowBackendModal] = createSignal(false);
  const [showRouteModal, setShowRouteModal] = createSignal(false);
  const [activeTab, setActiveTab] = createSignal("overview");

  // ... existing connect/onMount/onCleanup ...

  return (
    <>
      <TopBar uptime_secs={data().uptime_secs} />
      <TabBar active={activeTab()} onChange={setActiveTab} />
      <div class="container">
        <Show when={activeTab() === "overview"}>
          <StatsGrid data={data()} />
          <ToolMetricsTable metrics={data().metrics.per_tool} />
          <BackendsTable
            backends={data().backends}
            onAdd={() => setShowBackendModal(true)}
          />
          <RoutesTable
            routes={data().routes}
            dirty={data().routes_dirty}
            onAdd={() => setShowRouteModal(true)}
          />
          <AuditTable events={data().audit.events} />
        </Show>
        <Show when={activeTab() === "search"}>
          <SearchPlayground />
        </Show>
      </div>
      <AddBackendModal
        open={showBackendModal()}
        onClose={() => setShowBackendModal(false)}
      />
      <AddRouteModal
        open={showRouteModal()}
        onClose={() => setShowRouteModal(false)}
      />
    </>
  );
}
```

- [ ] **Step 3: Commit**

```bash
git add dashboard-ui/src/App.tsx dashboard-ui/src/components/TabBar.tsx
git commit -m "feat(dashboard): add tab navigation"
```

---

### Task 3: Frontend — SearchPlayground Component

**Files:**
- Create: `dashboard-ui/src/components/SearchPlayground.tsx`
- Modify: `dashboard-ui/src/types.ts`

- [ ] **Step 1: Add types**

Add to `dashboard-ui/src/types.ts`:

```ts
export interface SearchResult {
  name: string;
  description: string;
  input_schema: Record<string, any>;
  score: number;
}

export interface SearchResponse {
  results: SearchResult[];
  elapsed_ms: number;
}

export interface ExecuteResponse {
  result?: any;
  error?: string;
  elapsed_ms: number;
}
```

- [ ] **Step 2: Create SearchPlayground component**

```tsx
// dashboard-ui/src/components/SearchPlayground.tsx
import { createSignal, For, Show } from "solid-js";
import type { SearchResult, SearchResponse, ExecuteResponse } from "../types";

const TOKEN_KEY = "mcp_playground_token";

export default function SearchPlayground() {
  const [token, setToken] = createSignal(localStorage.getItem(TOKEN_KEY) || "");
  const [query, setQuery] = createSignal("");
  const [limit, setLimit] = createSignal(3);
  const [results, setResults] = createSignal<SearchResult[]>([]);
  const [elapsed, setElapsed] = createSignal(0);
  const [searching, setSearching] = createSignal(false);
  const [error, setError] = createSignal("");
  const [expandedTool, setExpandedTool] = createSignal<string | null>(null);
  const [execResult, setExecResult] = createSignal<Record<string, ExecuteResponse>>({});
  const [executing, setExecuting] = createSignal<string | null>(null);

  function saveToken(t: string) {
    setToken(t);
    if (t) localStorage.setItem(TOKEN_KEY, t);
    else localStorage.removeItem(TOKEN_KEY);
  }

  async function doSearch() {
    if (!token() || !query()) return;
    setSearching(true);
    setError("");
    try {
      const res = await fetch("/api/playground/search", {
        method: "POST",
        headers: { "Content-Type": "application/json", Authorization: `Bearer ${token()}` },
        body: JSON.stringify({ query: query(), limit: limit() }),
      });
      if (res.status === 401) { setError("Token invalid or expired"); return; }
      const data: SearchResponse = await res.json();
      if (!res.ok) { setError((data as any).error || "Search failed"); return; }
      setResults(data.results);
      setElapsed(data.elapsed_ms);
    } catch (e: any) {
      setError(e.message || "Network error");
    } finally {
      setSearching(false);
    }
  }

  async function doExecute(name: string, args: Record<string, any>) {
    setExecuting(name);
    try {
      const res = await fetch("/api/playground/execute", {
        method: "POST",
        headers: { "Content-Type": "application/json", Authorization: `Bearer ${token()}` },
        body: JSON.stringify({ name, arguments: args }),
      });
      const data: ExecuteResponse = await res.json();
      setExecResult((prev) => ({ ...prev, [name]: data }));
    } catch (e: any) {
      setExecResult((prev) => ({ ...prev, [name]: { error: e.message, elapsed_ms: 0 } }));
    } finally {
      setExecuting(null);
    }
  }

  function scoreClass(score: number): string {
    if (score >= 0.6) return "score-green";
    if (score >= 0.3) return "score-yellow";
    return "score-red";
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === "Enter") doSearch();
  }

  return (
    <div class="playground">
      {/* Auth bar */}
      <div class="playground-auth">
        <input
          type="text"
          class="playground-token-input"
          placeholder="Paste Bearer token..."
          value={token()}
          onInput={(e) => saveToken(e.currentTarget.value)}
        />
        <Show when={token()}>
          <span class="auth-ok">✓</span>
          <button class="btn-sm btn-muted" onClick={() => saveToken("")}>Clear</button>
        </Show>
        <Show when={!token()}>
          <button class="btn-sm btn-accent" onClick={() => window.open("/oauth/authorize?client_id=dashboard&redirect_uri=" + encodeURIComponent(window.location.origin + "/dashboard/oauth/callback") + "&response_type=code&code_challenge=placeholder&code_challenge_method=S256", "_blank", "width=500,height=600")}>
            Login with OAuth
          </button>
        </Show>
      </div>

      {/* Search bar */}
      <div class="playground-search">
        <input
          type="text"
          class="playground-query-input"
          placeholder="Describe what you want to do..."
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
          onKeyDown={handleKeyDown}
        />
        <select class="playground-limit" value={limit()} onChange={(e) => setLimit(Number(e.currentTarget.value))}>
          <option value={3}>Top 3</option>
          <option value={5}>Top 5</option>
          <option value={10}>Top 10</option>
        </select>
        <button class="btn-sm btn-accent" onClick={doSearch} disabled={searching() || !token()}>
          {searching() ? "..." : "Search"}
        </button>
      </div>

      {/* Error */}
      <Show when={error()}>
        <div class="playground-error">{error()}</div>
      </Show>

      {/* Results */}
      <Show when={results().length > 0}>
        <div class="playground-meta">
          {results().length} results in {elapsed()}ms
        </div>
        <div class="playground-results">
          <For each={results()}>
            {(r) => (
              <div class="result-card">
                <div class="result-header">
                  <span class="result-name">{r.name}</span>
                  <span class={`result-score ${scoreClass(r.score)}`}>{r.score.toFixed(3)}</span>
                </div>
                <div class="result-desc">{r.description}</div>
                <div class="result-actions">
                  <button class="btn-xs" onClick={() => setExpandedTool(expandedTool() === r.name ? null : r.name)}>
                    {expandedTool() === r.name ? "Hide" : "Parameters"}
                  </button>
                  <button class="btn-xs btn-accent" onClick={() => setExpandedTool(r.name)} disabled={executing() === r.name}>
                    {executing() === r.name ? "Running..." : "Execute"}
                  </button>
                </div>
                <Show when={expandedTool() === r.name}>
                  <ToolExecuteForm
                    schema={r.input_schema}
                    onExecute={(args) => doExecute(r.name, args)}
                    executing={executing() === r.name}
                  />
                  <Show when={execResult()[r.name]}>
                    <div class={`exec-result ${execResult()[r.name]!.error ? "exec-error" : "exec-success"}`}>
                      <div class="exec-timing">{execResult()[r.name]!.elapsed_ms}ms</div>
                      <pre>{JSON.stringify(execResult()[r.name]!.result || execResult()[r.name]!.error, null, 2)}</pre>
                    </div>
                  </Show>
                </Show>
              </div>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}

function ToolExecuteForm(props: { schema: Record<string, any>; onExecute: (args: Record<string, any>) => void; executing: boolean }) {
  const [args, setArgs] = createSignal<Record<string, string>>({});
  const properties = () => props.schema.properties || {};
  const required = () => new Set(props.schema.required || []);

  function handleSubmit() {
    const parsed: Record<string, any> = {};
    for (const [key, val] of Object.entries(args())) {
      if (!val) continue;
      const prop = properties()[key];
      if (prop?.type === "integer" || prop?.type === "number") parsed[key] = Number(val);
      else if (prop?.type === "object" || prop?.type === "array") {
        try { parsed[key] = JSON.parse(val); } catch { parsed[key] = val; }
      } else parsed[key] = val;
    }
    props.onExecute(parsed);
  }

  return (
    <div class="exec-form">
      <For each={Object.entries(properties())}>
        {([name, schema]: [string, any]) => (
          <div class="exec-field">
            <label>
              {name} <span class="field-type">({schema.type || "any"})</span>
              {required().has(name) && <span class="field-required">*</span>}
            </label>
            {schema.description && <div class="field-desc">{schema.description}</div>}
            {schema.type === "object" || schema.type === "array" ? (
              <textarea
                rows={3}
                placeholder={`JSON ${schema.type}`}
                onInput={(e) => setArgs((p) => ({ ...p, [name]: e.currentTarget.value }))}
              />
            ) : (
              <input
                type={schema.type === "integer" || schema.type === "number" ? "number" : "text"}
                placeholder={schema.description || name}
                onInput={(e) => setArgs((p) => ({ ...p, [name]: e.currentTarget.value }))}
              />
            )}
          </div>
        )}
      </For>
      <button class="btn-sm btn-accent" onClick={handleSubmit} disabled={props.executing}>
        {props.executing ? "Running..." : "Run"}
      </button>
    </div>
  );
}
```

- [ ] **Step 3: Commit**

```bash
git add dashboard-ui/src/components/SearchPlayground.tsx dashboard-ui/src/types.ts
git commit -m "feat(dashboard): add SearchPlayground component"
```

---

### Task 4: Frontend — Styles

**Files:**
- Modify: `dashboard-ui/src/styles.css`

- [ ] **Step 1: Add tab and playground styles**

Append to `dashboard-ui/src/styles.css`:

```css
/* ── Tabs ── */
.tab-bar {
    display: flex;
    gap: 2px;
    padding: 0 28px;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
}
.tab-btn {
    padding: 10px 20px;
    background: none;
    border: none;
    color: var(--text-muted);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    border-bottom: 2px solid transparent;
    transition: color 0.15s, border-color 0.15s;
}
.tab-btn:hover { color: var(--text); }
.tab-btn.active { color: var(--accent); border-bottom-color: var(--accent); }

/* ── Playground ── */
.playground { display: flex; flex-direction: column; gap: 16px; }
.playground-auth {
    display: flex; align-items: center; gap: 8px;
    padding: 12px 16px; background: var(--surface-2); border-radius: var(--radius); border: 1px solid var(--border);
}
.playground-token-input {
    flex: 1; background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-sm);
    padding: 8px 12px; color: var(--text); font-size: 13px; font-family: monospace;
}
.playground-token-input::placeholder { color: var(--text-muted); }
.auth-ok { color: var(--green); font-size: 16px; }
.playground-search {
    display: flex; align-items: center; gap: 8px;
}
.playground-query-input {
    flex: 1; background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-sm);
    padding: 10px 14px; color: var(--text); font-size: 14px;
}
.playground-query-input::placeholder { color: var(--text-muted); }
.playground-limit {
    background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-sm);
    padding: 8px; color: var(--text); font-size: 13px;
}
.playground-error {
    padding: 10px 14px; background: var(--red-dim); border: 1px solid var(--red); border-radius: var(--radius-sm);
    color: var(--red); font-size: 13px;
}
.playground-meta { color: var(--text-muted); font-size: 12px; }
.playground-results { display: flex; flex-direction: column; gap: 10px; }

/* Result cards */
.result-card {
    background: var(--surface-2); border: 1px solid var(--border); border-radius: var(--radius);
    padding: 14px 16px;
}
.result-header { display: flex; align-items: center; justify-content: space-between; margin-bottom: 6px; }
.result-name { font-weight: 600; font-size: 14px; font-family: monospace; }
.result-score { font-size: 12px; font-weight: 600; padding: 2px 8px; border-radius: 10px; }
.score-green { background: var(--green-dim); color: var(--green); }
.score-yellow { background: var(--yellow-dim); color: var(--yellow); }
.score-red { background: var(--red-dim); color: var(--red); }
.result-desc { color: var(--text-dim); font-size: 13px; margin-bottom: 8px; }
.result-actions { display: flex; gap: 6px; }

/* Execute form */
.exec-form { margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--border); display: flex; flex-direction: column; gap: 10px; }
.exec-field label { font-size: 12px; font-weight: 500; display: block; margin-bottom: 4px; }
.field-type { color: var(--text-muted); font-weight: 400; }
.field-required { color: var(--red); margin-left: 2px; }
.field-desc { color: var(--text-muted); font-size: 11px; margin-bottom: 4px; }
.exec-field input, .exec-field textarea {
    width: 100%; background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-sm);
    padding: 8px 10px; color: var(--text); font-size: 13px; font-family: monospace;
}
.exec-result {
    margin-top: 10px; padding: 10px; border-radius: var(--radius-sm); font-size: 12px; overflow-x: auto;
}
.exec-result pre { white-space: pre-wrap; word-break: break-word; margin-top: 4px; }
.exec-success { background: var(--green-dim); border: 1px solid var(--green); }
.exec-error { background: var(--red-dim); border: 1px solid var(--red); }
.exec-timing { color: var(--text-muted); font-size: 11px; }

/* Buttons */
.btn-sm { padding: 6px 14px; border-radius: var(--radius-sm); border: 1px solid var(--border); background: var(--surface); color: var(--text); font-size: 12px; cursor: pointer; }
.btn-sm:hover { border-color: var(--border-2); }
.btn-sm.btn-accent { background: var(--accent-dim); border-color: var(--accent); color: var(--accent); }
.btn-sm.btn-muted { color: var(--text-muted); }
.btn-xs { padding: 4px 10px; border-radius: var(--radius-sm); border: 1px solid var(--border); background: var(--surface); color: var(--text-dim); font-size: 11px; cursor: pointer; }
.btn-xs.btn-accent { border-color: var(--accent); color: var(--accent); }
.btn-sm:disabled, .btn-xs:disabled { opacity: 0.5; cursor: not-allowed; }
```

- [ ] **Step 2: Commit**

```bash
git add dashboard-ui/src/styles.css
git commit -m "feat(dashboard): add playground and tab styles"
```

---

### Task 5: Build and Verify

**Files:**
- None new

- [ ] **Step 1: Build the frontend**

Run: `cd dashboard-ui && bun run build`
Expected: Outputs to `../public/app.js` and `../public/app.css`

- [ ] **Step 2: Verify backend compiles**

Run: `cargo check`
Expected: No errors

- [ ] **Step 3: Test locally**

Start the gateway, open `http://localhost:8051/dashboard`, verify:
- Tab bar shows "Overview" and "Search"
- Clicking "Search" shows the playground
- Pasting a token and searching returns results
- Expanding a result shows parameters
- Executing a tool shows the response

- [ ] **Step 4: Rebuild Docker image**

```bash
docker build -t localhost/mcp-gateway:latest .
```

- [ ] **Step 5: Final commit**

```bash
git add -A
git commit -m "feat(dashboard): search playground complete"
```
