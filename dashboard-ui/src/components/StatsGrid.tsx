import type { DashboardData } from "../types";
import { fmtNumber, fmtLatency } from "../utils";

function StatCard(props: {
  label: string;
  value: string;
  valueClass?: string;
  cardClass?: string;
  icon: () => any;
}) {
  return (
    <div class={`stat-card${props.cardClass || ""}`}>
      <div class="stat-icon">{props.icon()}</div>
      <div class="stat-label">{props.label}</div>
      <div class={`stat-value${props.valueClass || ""}`}>{props.value}</div>
    </div>
  );
}

export default function StatsGrid(props: { data: DashboardData }) {
  const d = () => props.data;
  const m = () => d().metrics;
  const rate = () =>
    m().tool_call_total > 0
      ? ((m().tool_call_success / m().tool_call_total) * 100).toFixed(1) + "%"
      : "100.0%";

  return (
    <div class="page-section">
      <div class="section-label">Overview</div>
      <div class="stats-grid">
        <StatCard
          label="Backends"
          value={d().total_backends.toString()}
          icon={() => (
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <rect x="1" y="3" width="14" height="10" rx="2" stroke="#8892a4" stroke-width="1.3" fill="none" />
              <path d="M5 8h6M5 6h2M5 10h3" stroke="#8892a4" stroke-width="1.2" stroke-linecap="round" />
            </svg>
          )}
        />
        <StatCard
          label="Healthy"
          value={`${d().healthy_backends}/${d().total_backends}`}
          valueClass={d().healthy_backends < d().total_backends ? " c-yellow" : " c-green"}
          cardClass=" c-green"
          icon={() => (
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <path d="M3 8.5l3 3 7-7" stroke="#34d17a" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          )}
        />
        <StatCard
          label="Tool Calls"
          value={fmtNumber(m().tool_call_total)}
          cardClass=" c-blue"
          icon={() => (
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <path d="M2 12l4-4 3 3 5-7" stroke="#4f7ef8" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none" />
            </svg>
          )}
        />
        <StatCard
          label="Success Rate"
          value={rate()}
          valueClass=" c-green"
          cardClass=" c-green"
          icon={() => (
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <circle cx="8" cy="8" r="6" stroke="#34d17a" stroke-width="1.3" fill="none" />
              <path d="M5 8l2 2 4-4" stroke="#34d17a" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          )}
        />
        <StatCard
          label="Failures"
          value={fmtNumber(m().tool_call_failure)}
          valueClass={m().tool_call_failure > 0 ? " c-red" : ""}
          cardClass={m().tool_call_failure > 0 ? " c-red" : ""}
          icon={() => (
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <path d="M8 3v5M8 11v1" stroke="#f05252" stroke-width="1.5" stroke-linecap="round" />
              <circle cx="8" cy="8" r="6.5" stroke="#f05252" stroke-width="1.3" fill="none" />
            </svg>
          )}
        />
        <StatCard
          label="Avg Latency"
          value={fmtLatency(m().avg_latency_ms)}
          cardClass=" c-blue"
          icon={() => (
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <circle cx="8" cy="8" r="6.5" stroke="#4f7ef8" stroke-width="1.3" fill="none" />
              <path d="M8 4v4.5l3 1.5" stroke="#4f7ef8" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          )}
        />
        <StatCard
          label="P99 Latency"
          value={fmtLatency(m().p99_latency_ms)}
          icon={() => (
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <circle cx="8" cy="8" r="6.5" stroke="#8892a4" stroke-width="1.3" fill="none" />
              <path d="M8 4v4.5l3 1.5" stroke="#8892a4" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          )}
        />
      </div>
    </div>
  );
}
