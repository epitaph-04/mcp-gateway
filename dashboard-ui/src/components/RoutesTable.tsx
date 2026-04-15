import { For, Show } from "solid-js";
import type { RouteInfo } from "../types";

export default function RoutesTable(props: {
  routes: RouteInfo[];
  dirty: boolean;
  onAdd: () => void;
}) {
  function removeRoute(path: string) {
    if (!confirm(`Remove route "${path}"?`)) return;
    fetch(`/api/routes/${path.replace(/^\//, "")}`, { method: "DELETE" }).catch(
      (err) => alert("Error: " + err.message)
    );
  }

  function restart() {
    if (!confirm("Restart the gateway? Active connections will be dropped.")) return;
    fetch("/api/restart", { method: "POST" })
      .then(() => {
        document.body.innerHTML =
          '<div style="display:flex;align-items:center;justify-content:center;height:100vh;color:#8892a4;font-family:sans-serif;">Restarting\u2026</div>';
        setTimeout(() => location.reload(), 3000);
      })
      .catch((err) => alert("Error: " + err.message));
  }

  return (
    <div class="page-section">
      <div class="section-label">Virtual Routes</div>
      <Show when={props.dirty}>
        <div class="restart-banner">
          Routes changed — restart required to activate.
          <button class="btn btn-primary btn-sm" onClick={restart}>Restart Gateway</button>
        </div>
      </Show>
      <div class="panel">
        <div class="panel-head">
          <div class="panel-title">
            <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
              <path d="M2 5h10M2 9h10" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
              <path d="M5 2l-3 3 3 3M9 5l3 3-3 3" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none" />
            </svg>
            Routes
            <span class="panel-count">{props.routes.length}</span>
          </div>
          <button class="btn btn-primary btn-sm" onClick={props.onAdd}>
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none">
              <path d="M5 1v8M1 5h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
            </svg>
            Add Route
          </button>
        </div>
        <table>
          <thead>
            <tr>
              <th>Path</th>
              <th>Backends</th>
              <th>Description</th>
              <th />
            </tr>
          </thead>
          <tbody>
            <Show
              when={props.routes.length > 0}
              fallback={
                <tr><td colspan="4"><div class="empty-state">No virtual routes configured</div></td></tr>
              }
            >
              <For each={props.routes}>
                {(r) => (
                  <tr>
                    <td><code>{r.path}</code></td>
                    <td style="color:#cdd2de;">{r.backends.join(", ")}</td>
                    <td style="color:#8892a4;">{r.description || ""}</td>
                    <td style="text-align:right;">
                      <button class="btn btn-danger btn-sm" onClick={() => removeRoute(r.path)}>Remove</button>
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
