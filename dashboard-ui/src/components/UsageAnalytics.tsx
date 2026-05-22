import { createSignal, onMount, For, Show } from "solid-js";

interface MetricBucket {
  timestamp: number;
  calls: number;
  errors: number;
  avg_latency_ms: number;
}

interface AnalyticsData {
  series: Record<string, MetricBucket[]>;
}

function Sparkline(props: { data: number[]; color: string; height?: number; width?: number }) {
  const h = props.height || 24;
  const w = props.width || 120;

  const points = () => {
    const vals = props.data;
    if (vals.length === 0) return "";
    const max = Math.max(...vals, 1);
    return vals
      .map((v, i) => `${(i / Math.max(vals.length - 1, 1)) * w},${h - (v / max) * (h - 2) - 1}`)
      .join(" ");
  };

  return (
    <svg width={w} height={h} class="sparkline">
      <polyline points={points()} fill="none" stroke={props.color} stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
  );
}

export default function UsageAnalytics() {
  const [data, setData] = createSignal<AnalyticsData>({ series: {} });
  const [loading, setLoading] = createSignal(true);

  async function loadAnalytics() {
    try {
      const res = await fetch("/api/analytics");
      if (res.ok) setData(await res.json());
    } catch {}
    setLoading(false);
  }

  onMount(() => {
    loadAnalytics();
    const interval = setInterval(loadAnalytics, 60000);
    return () => clearInterval(interval);
  });

  function toolEntries() {
    return Object.entries(data().series)
      .map(([key, buckets]) => {
        const [backend, ...toolParts] = key.split("_");
        const tool = toolParts.join("_");
        const totalCalls = buckets.reduce((s, b) => s + b.calls, 0);
        const totalErrors = buckets.reduce((s, b) => s + b.errors, 0);
        const avgLatency = buckets.length > 0
          ? buckets.reduce((s, b) => s + b.avg_latency_ms, 0) / buckets.length
          : 0;
        return { key, backend, tool, buckets, totalCalls, totalErrors, avgLatency };
      })
      .sort((a, b) => b.totalCalls - a.totalCalls);
  }

  return (
    <div class="analytics">
      <div class="section-label">Usage Analytics <span class="analytics-subtitle">(last 60 minutes, 1-min buckets)</span></div>

      <Show when={loading()}>
        <div class="playground-meta">Loading...</div>
      </Show>

      <Show when={!loading() && toolEntries().length === 0}>
        <div class="playground-meta">No data yet. Metrics are collected every 60 seconds.</div>
      </Show>

      <Show when={toolEntries().length > 0}>
        <table class="analytics-table">
          <thead>
            <tr>
              <th>Tool</th>
              <th>Backend</th>
              <th>Calls</th>
              <th>Errors</th>
              <th>Avg Latency</th>
              <th>Call Rate</th>
              <th>Error Rate</th>
              <th>Latency</th>
            </tr>
          </thead>
          <tbody>
            <For each={toolEntries()}>
              {(entry) => (
                <tr>
                  <td class="analytics-tool-name">{entry.tool}</td>
                  <td class="analytics-backend">{entry.backend}</td>
                  <td>{entry.totalCalls}</td>
                  <td class={entry.totalErrors > 0 ? "analytics-error-count" : ""}>{entry.totalErrors}</td>
                  <td>{entry.avgLatency > 0 ? entry.avgLatency.toFixed(1) + "ms" : "-"}</td>
                  <td><Sparkline data={entry.buckets.map((b) => b.calls)} color="var(--accent)" /></td>
                  <td><Sparkline data={entry.buckets.map((b) => b.errors)} color="var(--red)" /></td>
                  <td><Sparkline data={entry.buckets.map((b) => b.avg_latency_ms)} color="var(--yellow)" /></td>
                </tr>
              )}
            </For>
          </tbody>
        </table>
      </Show>
    </div>
  );
}
