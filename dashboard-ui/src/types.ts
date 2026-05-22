export interface ToolMetric {
  backend: string;
  tool: string;
  calls: number;
  successes: number;
  failures: number;
  avg_latency_ms: number;
  p99_latency_ms: number;
}

export interface MetricsSnapshot {
  tool_call_total: number;
  tool_call_success: number;
  tool_call_failure: number;
  connected_backends: number;
  healthy_backends: number;
  avg_latency_ms: number;
  p99_latency_ms: number;
  per_tool: ToolMetric[];
}

export interface BackendStatus {
  name: string;
  transport_type: string;
  circuit_state: string;
  healthy: boolean;
  timeout_secs: number;
  max_retries: number;
}

export interface AuditEvent {
  timestamp: string;
  event_type: string;
  subject: string;
  target: string;
  backend: string;
}

export interface RouteInfo {
  path: string;
  backends: string[];
  description: string | null;
}

export interface DashboardData {
  total_backends: number;
  healthy_backends: number;
  metrics: MetricsSnapshot;
  backends: BackendStatus[];
  routes: RouteInfo[];
  routes_dirty: boolean;
  uptime_secs: number;
  audit: { events: AuditEvent[] };
}

export interface SearchResult {
  name: string;
  description: string;
  input_schema: Record<string, any>;
  score: number;
}

export interface SearchResponse {
  results: SearchResult[];
  elapsed_ms: number;
}

export interface ExecuteResponse {
  result?: any;
  error?: string;
  elapsed_ms: number;
}
