import { For, Show } from "solid-js";
import type { ToolMetric } from "../types";
import { fmtNumber, fmtLatency } from "../utils";

export default function ToolMetricsTable(props: { metrics: ToolMetric[] }) {
  return (
    <div class="page-section">
      <div class="section-label">Tool Metrics</div>
      <div class="panel">
        <div class="panel-head">
          <div class="panel-title">
            <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
              <path d="M2 11V5M5 11V3M8 11V7M11 11V2" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
            </svg>
            Per-Tool Metrics
            <span class="panel-count">{props.metrics.length}</span>
          </div>
        </div>
        <table>
          <thead>
            <tr>
              <th>Backend</th>
              <th>Tool</th>
              <th>Calls</th>
              <th>Success</th>
              <th>Failures</th>
              <th>Success Rate</th>
              <th>Avg Latency</th>
              <th>P99 Latency</th>
            </tr>
          </thead>
          <tbody>
            <Show
              when={props.metrics.length > 0}
              fallback={
                <tr>
                  <td colspan="8">
                    <div class="empty-state">
                      <div class="empty-state-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                          <path d="M2 11V5M5 11V3M8 11V7M11 11V2" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
                        </svg>
                      </div>
                      No tool calls recorded yet
                    </div>
                  </td>
                </tr>
              }
            >
              <For each={props.metrics}>
                {(t) => {
                  const rate = t.calls > 0 ? ((t.successes / t.calls) * 100).toFixed(1) + "%" : "-";
                  const failClass = t.failures > 0 ? "mono c-red" : "mono";
                  const rateClass =
                    t.calls > 0 && t.failures === 0
                      ? "mono c-green"
                      : t.calls > 0
                        ? "mono c-yellow"
                        : "mono";
                  return (
                    <tr>
                      <td style="color:#8892a4;">{t.backend}</td>
                      <td style="font-weight:500;color:#cdd2de;">
                        <code>{t.tool}</code>
                      </td>
                      <td class="mono">{fmtNumber(t.calls)}</td>
                      <td class="mono c-green">{fmtNumber(t.successes)}</td>
                      <td class={failClass}>{fmtNumber(t.failures)}</td>
                      <td class={rateClass}>{rate}</td>
                      <td class="mono">{fmtLatency(t.avg_latency_ms)}</td>
                      <td class="mono">{fmtLatency(t.p99_latency_ms)}</td>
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
