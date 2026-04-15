import { For, Show } from "solid-js";
import type { AuditEvent } from "../types";
import { truncate } from "../utils";

function eventBadge(t: string): [string, string] {
  if (t === "tool_call") return ["badge badge-tool", "tool call"];
  if (t === "resource_read") return ["badge badge-resource", "resource"];
  if (t === "prompt_get") return ["badge badge-prompt", "prompt"];
  return ["badge", t];
}

function fmtTime(ts: string): string {
  const d = new Date(ts);
  return [d.getHours(), d.getMinutes(), d.getSeconds()]
    .map((n) => String(n).padStart(2, "0"))
    .join(":");
}

export default function AuditTable(props: { events: AuditEvent[] }) {
  return (
    <div class="page-section">
      <div class="section-label">Activity</div>
      <div class="panel">
        <div class="panel-head">
          <div class="panel-title">
            <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
              <path d="M2 4h10M2 7h7M2 10h5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
            </svg>
            Recent Activity
          </div>
        </div>
        <table>
          <thead>
            <tr>
              <th>Time</th>
              <th>Event</th>
              <th>User</th>
              <th>Target</th>
              <th>Backend</th>
            </tr>
          </thead>
          <tbody>
            <Show
              when={props.events.length > 0}
              fallback={
                <tr>
                  <td colspan="5">
                    <div class="empty-state">
                      <div class="empty-state-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                          <path d="M2 4h12M2 8h9M2 12h6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
                        </svg>
                      </div>
                      No recent activity
                    </div>
                  </td>
                </tr>
              }
            >
              <For each={props.events}>
                {(e) => {
                  const [cls, label] = eventBadge(e.event_type);
                  return (
                    <tr>
                      <td class="mono">{fmtTime(e.timestamp)}</td>
                      <td><span class={cls}>{label}</span></td>
                      <td style="color:#cdd2de;">{e.subject}</td>
                      <td class="mono">{truncate(e.target, 32)}</td>
                      <td style="color:#8892a4;">{e.backend}</td>
                    </tr>
                  );
                }}
              </For>
            </Show>
          </tbody>
        </table>
      </div>
    </div>
  );
}
