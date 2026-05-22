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

  // Listen for OAuth callback postMessage
  if (typeof window !== "undefined") {
    window.addEventListener("message", (e) => {
      if (e.data?.type === "oauth_token" && e.data.token) {
        saveToken(e.data.token);
      }
    });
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
      if (res.status === 401) { setError("Token invalid or expired"); setSearching(false); return; }
      const data: SearchResponse = await res.json();
      if (!res.ok) { setError((data as any).error || "Search failed"); setSearching(false); return; }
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

  return (
    <div class="playground">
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
          <button class="btn-sm btn-accent" onClick={async () => {
            // Auto-register dashboard client
            const regRes = await fetch("/oauth/register", {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({ client_name: "Dashboard", redirect_uris: [window.location.origin + "/dashboard/oauth/callback"], grant_types: ["authorization_code"], response_types: ["code"], token_endpoint_auth_method: "none" })
            });
            const reg = await regRes.json();
            const clientId = reg.client_id;
            // Generate PKCE
            const verifier = crypto.randomUUID() + crypto.randomUUID();
            const encoded = new TextEncoder().encode(verifier);
            const hash = await crypto.subtle.digest("SHA-256", encoded);
            const challenge = btoa(String.fromCharCode(...new Uint8Array(hash))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
            sessionStorage.setItem("pkce_verifier", verifier);
            sessionStorage.setItem("oauth_client_id", clientId);
            const url = `/oauth/authorize?client_id=${clientId}&redirect_uri=${encodeURIComponent(window.location.origin + "/dashboard/oauth/callback")}&response_type=code&code_challenge=${challenge}&code_challenge_method=S256&state=playground`;
            window.open(url, "_blank", "width=500,height=700");
          }}>
            Login with OAuth
          </button>
        </Show>
      </div>

      <div class="playground-search">
        <input
          type="text"
          class="playground-query-input"
          placeholder="Describe what you want to do..."
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
          onKeyDown={(e) => { if (e.key === "Enter") doSearch(); }}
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

      <Show when={error()}>
        <div class="playground-error">{error()}</div>
      </Show>

      <Show when={results().length > 0}>
        <div class="playground-meta">{results().length} results in {elapsed()}ms</div>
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
  const required = () => new Set<string>(props.schema.required || []);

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
