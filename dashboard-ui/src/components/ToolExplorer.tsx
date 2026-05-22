import { createSignal, createEffect, For, Show } from "solid-js";
import type { ToolMetric } from "../types";

const TOKEN_KEY = "mcp_playground_token";

interface ToolInfo {
  name: string;
  short_name: string;
  description: string;
  input_schema: Record<string, any>;
}

interface BackendGroup {
  name: string;
  tool_count: number;
  tools: ToolInfo[];
}

export default function ToolExplorer(props: { metrics: ToolMetric[] }) {
  const [token, setToken] = createSignal(localStorage.getItem(TOKEN_KEY) || "");

  // Listen for OAuth callback
  if (typeof window !== "undefined") {
    window.addEventListener("message", (e) => {
      if (e.data?.type === "oauth_token" && e.data.token) {
        setToken(e.data.token);
      }
    });
  }
  const [backends, setBackends] = createSignal<BackendGroup[]>([]);
  const [filter, setFilter] = createSignal("");
  const [expanded, setExpanded] = createSignal<Set<string>>(new Set());
  const [expandedTool, setExpandedTool] = createSignal<string | null>(null);
  const [loading, setLoading] = createSignal(false);
  const [error, setError] = createSignal("");

  async function loadTools() {
    if (!token()) return;
    setLoading(true);
    setError("");
    try {
      const res = await fetch("/api/playground/tools", {
        headers: { Authorization: `Bearer ${token()}` },
      });
      if (res.status === 401) { setError("Token invalid or expired"); return; }
      const data = await res.json();
      if (!res.ok) { setError(data.error || "Failed to load tools"); return; }
      setBackends(data.backends);
      // Auto-expand all backends
      setExpanded(new Set(data.backends.map((b: BackendGroup) => b.name)));
    } catch (e: any) {
      setError(e.message || "Network error");
    } finally {
      setLoading(false);
    }
  }

  createEffect(() => { if (token()) loadTools(); });

  function toggleBackend(name: string) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(name)) next.delete(name); else next.add(name);
      return next;
    });
  }

  function getMetric(toolName: string): ToolMetric | undefined {
    return props.metrics.find((m) => `${m.backend}__${m.tool}` === toolName);
  }

  function filteredBackends(): BackendGroup[] {
    const f = filter().toLowerCase();
    if (!f) return backends();
    return backends()
      .map((b) => ({ ...b, tools: b.tools.filter((t) => t.name.toLowerCase().includes(f) || t.description.toLowerCase().includes(f)) }))
      .filter((b) => b.tools.length > 0);
  }

  return (
    <div class="tool-explorer">
      <div class="playground-auth">
        <input
          type="text"
          class="playground-token-input"
          placeholder="Paste Bearer token..."
          value={token()}
          onInput={(e) => { setToken(e.currentTarget.value); localStorage.setItem(TOKEN_KEY, e.currentTarget.value); }}
        />
        <Show when={token()}><span class="auth-ok">✓</span></Show>
        <Show when={!token()}>
          <button class="btn-sm btn-accent" onClick={async () => {
            const regRes = await fetch("/oauth/register", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ client_name: "Dashboard", redirect_uris: [window.location.origin + "/dashboard/oauth/callback"], grant_types: ["authorization_code"], response_types: ["code"], token_endpoint_auth_method: "none" }) });
            const reg = await regRes.json();
            const verifier = crypto.randomUUID() + crypto.randomUUID();
            const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
            const challenge = btoa(String.fromCharCode(...new Uint8Array(hash))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
            sessionStorage.setItem("pkce_verifier", verifier);
            sessionStorage.setItem("oauth_client_id", reg.client_id);
            window.open(`/oauth/authorize?client_id=${reg.client_id}&redirect_uri=${encodeURIComponent(window.location.origin + "/dashboard/oauth/callback")}&response_type=code&code_challenge=${challenge}&code_challenge_method=S256&state=tools`, "_blank", "width=500,height=700");
          }}>
            Login with OAuth
          </button>
        </Show>
        <button class="btn-sm btn-accent" onClick={loadTools} disabled={loading() || !token()}>
          {loading() ? "..." : "Refresh"}
        </button>
      </div>

      <Show when={backends().length > 0}>
        <input
          type="text"
          class="playground-query-input"
          placeholder="Filter tools..."
          value={filter()}
          onInput={(e) => setFilter(e.currentTarget.value)}
        />
      </Show>

      <Show when={error()}>
        <div class="playground-error">{error()}</div>
      </Show>

      <div class="explorer-backends">
        <For each={filteredBackends()}>
          {(backend) => (
            <div class="explorer-backend">
              <div class="explorer-backend-header" onClick={() => toggleBackend(backend.name)}>
                <span class="explorer-chevron">{expanded().has(backend.name) ? "▾" : "▸"}</span>
                <span class="explorer-backend-name">{backend.name}</span>
                <span class="explorer-tool-count">{backend.tools.length} tools</span>
              </div>
              <Show when={expanded().has(backend.name)}>
                <div class="explorer-tools">
                  <For each={backend.tools}>
                    {(tool) => {
                      const metric = () => getMetric(tool.name);
                      return (
                        <div class="explorer-tool">
                          <div class="explorer-tool-row" onClick={() => setExpandedTool(expandedTool() === tool.name ? null : tool.name)}>
                            <span class="explorer-tool-name">{tool.short_name}</span>
                            <span class="explorer-tool-desc">{tool.description}</span>
                          </div>
                          <Show when={expandedTool() === tool.name}>
                            <div class="explorer-tool-detail">
                              <Show when={metric()}>
                                <div class="explorer-stats">
                                  <span>Calls: <strong>{metric()!.calls}</strong></span>
                                  <span>Success: <strong>{metric()!.calls > 0 ? ((metric()!.successes / metric()!.calls) * 100).toFixed(0) + "%" : "-"}</strong></span>
                                  <span>Avg: <strong>{metric()!.avg_latency_ms > 0 ? metric()!.avg_latency_ms.toFixed(1) + "ms" : "-"}</strong></span>
                                </div>
                              </Show>
                              <div class="explorer-schema">
                                <div class="explorer-schema-title">Parameters</div>
                                <Show when={tool.input_schema.properties} fallback={<div class="field-desc">No parameters</div>}>
                                  <For each={Object.entries(tool.input_schema.properties || {})}>
                                    {([name, schema]: [string, any]) => (
                                      <div class="explorer-param">
                                        <span class="explorer-param-name">{name}</span>
                                        <span class="field-type">({schema.type || "any"})</span>
                                        {(tool.input_schema.required || []).includes(name) && <span class="field-required">*</span>}
                                        {schema.description && <span class="field-desc"> — {schema.description}</span>}
                                      </div>
                                    )}
                                  </For>
                                </Show>
                              </div>
                            </div>
                          </Show>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </Show>
            </div>
          )}
        </For>
      </div>
    </div>
  );
}
