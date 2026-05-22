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
import ToolExplorer from "./components/ToolExplorer";
import UsageAnalytics from "./components/UsageAnalytics";
import LogViewer from "./components/LogViewer";
import HealthTimeline from "./components/HealthTimeline";
import SessionViewer from "./components/SessionViewer";
import ConfigEditor from "./components/ConfigEditor";

const EMPTY: DashboardData = {
  total_backends: 0,
  healthy_backends: 0,
  metrics: {
    tool_call_total: 0,
    tool_call_success: 0,
    tool_call_failure: 0,
    connected_backends: 0,
    healthy_backends: 0,
    avg_latency_ms: 0,
    p99_latency_ms: 0,
    per_tool: [],
  },
  backends: [],
  routes: [],
  routes_dirty: false,
  uptime_secs: 0,
  audit: { events: [] },
};

export default function App() {
  const [data, setData] = createSignal<DashboardData>(EMPTY);
  const [showBackendModal, setShowBackendModal] = createSignal(false);
  const [showRouteModal, setShowRouteModal] = createSignal(false);
  const [activeTab, setActiveTab] = createSignal("overview");

  let es: EventSource | null = null;

  function connect() {
    es = new EventSource("/api/stream");
    es.addEventListener("update", (e) => {
      setData(JSON.parse((e as MessageEvent).data));
    });
    es.onerror = () => {
      es?.close();
      setTimeout(connect, 3000);
    };
  }

  onMount(() => {
    fetch("/api/status")
      .then((r) => r.json())
      .then((d) => setData(d))
      .catch(() => {});
    connect();
  });

  onCleanup(() => es?.close());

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
        <Show when={activeTab() === "tools"}>
          <ToolExplorer metrics={data().metrics.per_tool} />
        </Show>
        <Show when={activeTab() === "analytics"}>
          <UsageAnalytics />
        </Show>
        <Show when={activeTab() === "logs"}>
          <LogViewer />
        </Show>
        <Show when={activeTab() === "health"}>
          <HealthTimeline />
        </Show>
        <Show when={activeTab() === "sessions"}>
          <SessionViewer />
        </Show>
        <Show when={activeTab() === "config"}>
          <ConfigEditor />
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
