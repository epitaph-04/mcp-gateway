import { For, Show } from "solid-js";
import type { BackendStatus } from "../types";

function circuitClass(state: string): string {
  if (state === "Closed") return "badge badge-closed";
  if (state === "Open") return "badge badge-open";
  return "badge badge-halfopen";
}

export default function BackendsTable(props: {
  backends: BackendStatus[];
  onAdd: () => void;
}) {
  function removeBackend(name: string) {
    if (!confirm(`Remove backend "${name}"?`)) return;
    fetch(`/api/backends/${encodeURIComponent(name)}`, { method: "DELETE" }).catch(
      (err) => alert("Error: " + err.message)
    );
  }

  return (
    <div class="page-section">
      <div class="section-label">Backends</div>
      <div class="panel">
        <div class="panel-head">
          <div class="panel-title">
            <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
              <rect x="1" y="2" width="12" height="10" rx="2" stroke="currentColor" stroke-width="1.2" fill="none" />
              <path d="M4 7h6M4 5h2M4 9h3" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" />
            </svg>
            Backends
            <span class="panel-count">{props.backends.length}</span>
          </div>
          <button class="btn btn-primary btn-sm" onClick={props.onAdd}>
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none">
              <path d="M5 1v8M1 5h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
            </svg>
            Add Backend
          </button>
        </div>
        <table>
          <thead>
            <tr>
              <th>Name</th>
              <th>Transport</th>
              <th>Circuit</th>
              <th>Health</th>
              <th>Timeout</th>
              <th>Retries</th>
              <th />
            </tr>
          </thead>
          <tbody>
            <Show
              when={props.backends.length > 0}
              fallback={
                <tr>
                  <td colspan="7">
                    <div class="empty-state">
                      <div class="empty-state-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                          <rect x="1" y="2" width="14" height="12" rx="2" stroke="currentColor" stroke-width="1.2" />
                          <path d="M4 6h8M4 9h5" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" />
                        </svg>
                      </div>
                      No backends configured
                    </div>
                  </td>
                </tr>
              }
            >
              <For each={props.backends}>
                {(b) => (
                  <tr>
                    <td style="font-weight:500;color:#cdd2de;">{b.name}</td>
                    <td><code>{b.transport_type}</code></td>
                    <td><span class={circuitClass(b.circuit_state)}>{b.circuit_state}</span></td>
                    <td>
                      {b.healthy ? (
                        <span class="badge badge-healthy"><span class="badge-dot" />Healthy</span>
                      ) : (
                        <span class="badge badge-unhealthy"><span class="badge-dot" />Down</span>
                      )}
                    </td>
                    <td class="mono">{b.timeout_secs}s</td>
                    <td class="mono">{b.max_retries}</td>
                    <td style="text-align:right;">
                      <button class="btn btn-danger btn-sm" onClick={() => removeBackend(b.name)}>Remove</button>
                    </td>
                  </tr>
                )}
              </For>
            </Show>
          </tbody>
        </table>
      </div>
    </div>
  );
}
