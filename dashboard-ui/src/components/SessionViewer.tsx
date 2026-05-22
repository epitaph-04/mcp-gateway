import { createSignal, onMount, onCleanup, For, Show } from "solid-js";

interface OAuthClient {
  client_id: string;
  client_name: string;
}

interface IndexCache {
  user: string;
  tool_count: number;
  age_secs: number;
}

function fmtAge(secs: number): string {
  if (secs < 60) return `${secs}s`;
  if (secs < 3600) return `${Math.floor(secs / 60)}m`;
  return `${Math.floor(secs / 3600)}h ${Math.floor((secs % 3600) / 60)}m`;
}

export default function SessionViewer() {
  const [clients, setClients] = createSignal<OAuthClient[]>([]);
  const [caches, setCaches] = createSignal<IndexCache[]>([]);

  async function load() {
    try {
      const res = await fetch("/api/sessions");
      if (res.ok) {
        const data = await res.json();
        setClients(data.oauth_clients);
        setCaches(data.index_caches);
      }
    } catch {}
  }

  onMount(() => {
    load();
    const interval = setInterval(load, 10000);
    onCleanup(() => clearInterval(interval));
  });

  return (
    <div class="session-viewer">
      <div class="session-section">
        <div class="section-label">OAuth Clients ({clients().length})</div>
        <Show when={clients().length > 0} fallback={<div class="playground-meta">No registered clients</div>}>
          <table class="session-table">
            <thead><tr><th>Client ID</th><th>Name</th></tr></thead>
            <tbody>
              <For each={clients()}>
                {(c) => <tr><td class="session-mono">{c.client_id}</td><td>{c.client_name}</td></tr>}
              </For>
            </tbody>
          </table>
        </Show>
      </div>

      <div class="session-section">
        <div class="section-label">Tool Index Caches ({caches().length})</div>
        <Show when={caches().length > 0} fallback={<div class="playground-meta">No cached indexes</div>}>
          <table class="session-table">
            <thead><tr><th>User</th><th>Tools</th><th>Age</th></tr></thead>
            <tbody>
              <For each={caches()}>
                {(c) => <tr><td class="session-mono">{c.user}</td><td>{c.tool_count}</td><td>{fmtAge(c.age_secs)}</td></tr>}
              </For>
            </tbody>
          </table>
        </Show>
      </div>
    </div>
  );
}
