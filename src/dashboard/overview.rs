//! The Overview tab and its two modals.

use std::collections::HashMap;
use std::time::Duration;

use topcoat::Result;
use topcoat::context::Cx;
use topcoat::runtime::{Event, Signal, connected, procedure, shard, signal};
use topcoat::view::{View, component, emit, live, view};

use super::{format, next_tick, state};
use crate::backend::BackendStatus;
use crate::config::{BackendConfig, CircuitBreakerConfig, RetryConfig, RouteConfig, TransportConfig};
use crate::gateway::{MetricsSnapshot, ToolMetric};
use crate::middleware::audit_buffer::AuditEvent;

struct Snapshot {
    total_backends: usize,
    healthy_backends: usize,
    metrics: MetricsSnapshot,
    backends: Vec<BackendStatus>,
    routes: Vec<RouteConfig>,
    routes_dirty: bool,
    events: Vec<AuditEvent>,
}

async fn snapshot(cx: &Cx) -> Snapshot {
    let state = state(cx);
    Snapshot {
        total_backends: state.backend_manager.backend_count(),
        healthy_backends: state.backend_manager.healthy_count().await,
        metrics: state.metrics.snapshot(),
        backends: state.backend_manager.backend_statuses().await,
        routes: state.routes.read().await.clone(),
        routes_dirty: state.routes_dirty.load(std::sync::atomic::Ordering::Relaxed),
        events: state.audit_buffer.recent(100),
    }
}

#[shard("/dashboard/_/overview")]
pub async fn overview_tab(
    cx: &Cx,
    active: bool,
    backend_modal: Signal<bool>,
    route_modal: Signal<bool>,
    restarting: Signal<bool>,
) -> Result<impl View> {
    // Read by the audit table so that times render in the browser's time zone.
    let clock = signal(cx, || 0usize);

    Ok(view! {
        if active {
            (live! {
                let mut changed = state(cx).notify_tx.subscribe();
                loop {
                    let data = snapshot(cx).await;
                    let token = emit! {
                        stats_grid(data: &data)
                        tool_metrics_table(metrics: &data.metrics.per_tool)
                        backends_table(backends: &data.backends, add: &backend_modal)
                        routes_table(routes: &data.routes, dirty: data.routes_dirty, add: &route_modal, restarting: &restarting)
                        audit_table(events: &data.events, clock: &clock)
                    }?;
                    if !connected(cx) || !next_tick(cx, &mut changed, Duration::from_secs(15)).await {
                        break Ok(token);
                    }
                }
            })
        }
    })
}

#[component]
async fn stats_grid<'a>(cx: &Cx, data: &'a Snapshot) -> Result<impl View> {
    let m = &data.metrics;
    let rate = if m.tool_call_total > 0 {
        format!("{:.1}%", m.tool_call_success as f64 / m.tool_call_total as f64 * 100.0)
    } else {
        "100.0%".to_owned()
    };
    let degraded = data.healthy_backends < data.total_backends;
    let failing = m.tool_call_failure > 0;

    Ok(view! {
        <div class="page-section">
            <div class="section-label">"Overview"</div>
            <div class="stats-grid">
                <div class="stat-card">
                    <div class="stat-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                            <rect x="1" y="3" width="14" height="10" rx="2" stroke="#8892a4" stroke-width="1.3" fill="none"></rect>
                            <path d="M5 8h6M5 6h2M5 10h3" stroke="#8892a4" stroke-width="1.2" stroke-linecap="round"></path>
                        </svg>
                    </div>
                    <div class="stat-label">"Backends"</div>
                    <div class="stat-value">(data.total_backends)</div>
                </div>
                <div class="stat-card c-green">
                    <div class="stat-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                            <path d="M3 8.5l3 3 7-7" stroke="#34d17a" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"></path>
                        </svg>
                    </div>
                    <div class="stat-label">"Healthy"</div>
                    <div class=(if degraded { "stat-value c-yellow" } else { "stat-value c-green" })>
                        (format!("{}/{}", data.healthy_backends, data.total_backends))
                    </div>
                </div>
                <div class="stat-card c-blue">
                    <div class="stat-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                            <path d="M2 12l4-4 3 3 5-7" stroke="#4f7ef8" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"></path>
                        </svg>
                    </div>
                    <div class="stat-label">"Tool Calls"</div>
                    <div class="stat-value">(format::number(m.tool_call_total))</div>
                </div>
                <div class="stat-card c-green">
                    <div class="stat-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                            <circle cx="8" cy="8" r="6" stroke="#34d17a" stroke-width="1.3" fill="none"></circle>
                            <path d="M5 8l2 2 4-4" stroke="#34d17a" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"></path>
                        </svg>
                    </div>
                    <div class="stat-label">"Success Rate"</div>
                    <div class="stat-value c-green">(rate)</div>
                </div>
                <div class=(if failing { "stat-card c-red" } else { "stat-card" })>
                    <div class="stat-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                            <path d="M8 3v5M8 11v1" stroke="#f05252" stroke-width="1.5" stroke-linecap="round"></path>
                            <circle cx="8" cy="8" r="6.5" stroke="#f05252" stroke-width="1.3" fill="none"></circle>
                        </svg>
                    </div>
                    <div class="stat-label">"Failures"</div>
                    <div class=(if failing { "stat-value c-red" } else { "stat-value" })>(format::number(m.tool_call_failure))</div>
                </div>
                <div class="stat-card c-blue">
                    <div class="stat-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                            <circle cx="8" cy="8" r="6.5" stroke="#4f7ef8" stroke-width="1.3" fill="none"></circle>
                            <path d="M8 4v4.5l3 1.5" stroke="#4f7ef8" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"></path>
                        </svg>
                    </div>
                    <div class="stat-label">"Avg Latency"</div>
                    <div class="stat-value">(format::latency(m.avg_latency_ms))</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                            <circle cx="8" cy="8" r="6.5" stroke="#8892a4" stroke-width="1.3" fill="none"></circle>
                            <path d="M8 4v4.5l3 1.5" stroke="#8892a4" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"></path>
                        </svg>
                    </div>
                    <div class="stat-label">"P99 Latency"</div>
                    <div class="stat-value">(format::latency(m.p99_latency_ms))</div>
                </div>
            </div>
        </div>
    })
}

#[component]
async fn tool_metrics_table<'a>(cx: &Cx, metrics: &'a [ToolMetric]) -> Result<impl View> {
    Ok(view! {
        <div class="page-section">
            <div class="section-label">"Tool Metrics"</div>
            <div class="panel">
                <div class="panel-head">
                    <div class="panel-title">
                        <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
                            <path d="M2 11V5M5 11V3M8 11V7M11 11V2" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"></path>
                        </svg>
                        "Per-Tool Metrics"
                        <span class="panel-count">(metrics.len())</span>
                    </div>
                </div>
                <table>
                    <thead>
                        <tr>
                            <th>"Backend"</th><th>"Tool"</th><th>"Calls"</th><th>"Success"</th>
                            <th>"Failures"</th><th>"Success Rate"</th><th>"Avg Latency"</th><th>"P99 Latency"</th>
                        </tr>
                    </thead>
                    <tbody>
                        if metrics.is_empty() {
                            <tr>
                                <td colspan="8">
                                    <div class="empty-state">
                                        <div class="empty-state-icon">
                                            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                                <path d="M2 11V5M5 11V3M8 11V7M11 11V2" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"></path>
                                            </svg>
                                        </div>
                                        "No tool calls recorded yet"
                                    </div>
                                </td>
                            </tr>
                        }
                        for t in metrics {
                            let rate = if t.calls > 0 {
                                format!("{:.1}%", t.successes as f64 / t.calls as f64 * 100.0)
                            } else {
                                "-".to_owned()
                            };
                            let rate_class = match (t.calls, t.failures) {
                                (0, _) => "mono",
                                (_, 0) => "mono c-green",
                                _ => "mono c-yellow",
                            };
                            <tr>
                                <td style="color:#8892a4;">(t.backend.as_str())</td>
                                <td style="font-weight:500;color:#cdd2de;"><code>(t.tool.as_str())</code></td>
                                <td class="mono">(format::number(t.calls))</td>
                                <td class="mono c-green">(format::number(t.successes))</td>
                                <td class=(if t.failures > 0 { "mono c-red" } else { "mono" })>(format::number(t.failures))</td>
                                <td class=(rate_class)>(rate)</td>
                                <td class="mono">(format::latency(t.avg_latency_ms))</td>
                                <td class="mono">(format::latency(t.p99_latency_ms))</td>
                            </tr>
                        }
                    </tbody>
                </table>
            </div>
        </div>
    })
}

#[component]
async fn plus_icon(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none">
            <path d="M5 1v8M1 5h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"></path>
        </svg>
    })
}

#[component]
async fn backends_table<'a>(
    cx: &Cx,
    backends: &'a [BackendStatus],
    add: &'a Signal<bool>,
) -> Result<impl View> {
    Ok(view! {
        <div class="page-section">
            <div class="section-label">"Backends"</div>
            <div class="panel">
                <div class="panel-head">
                    <div class="panel-title">
                        <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
                            <rect x="1" y="2" width="12" height="10" rx="2" stroke="currentColor" stroke-width="1.2" fill="none"></rect>
                            <path d="M4 7h6M4 5h2M4 9h3" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"></path>
                        </svg>
                        "Backends"
                        <span class="panel-count">(backends.len())</span>
                    </div>
                    <button class="btn btn-primary btn-sm" @click=$(|_e| add.set(true))>
                        plus_icon()
                        "Add Backend"
                    </button>
                </div>
                <table>
                    <thead>
                        <tr>
                            <th>"Name"</th><th>"Transport"</th><th>"Circuit"</th><th>"Health"</th>
                            <th>"Timeout"</th><th>"Retries"</th><th></th>
                        </tr>
                    </thead>
                    <tbody>
                        if backends.is_empty() {
                            <tr>
                                <td colspan="7">
                                    <div class="empty-state">
                                        <div class="empty-state-icon">
                                            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                                <rect x="1" y="2" width="14" height="12" rx="2" stroke="currentColor" stroke-width="1.2"></rect>
                                                <path d="M4 6h8M4 9h5" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"></path>
                                            </svg>
                                        </div>
                                        "No backends configured"
                                    </div>
                                </td>
                            </tr>
                        }
                        for b in backends {
                            let circuit = match b.circuit_state.as_str() {
                                "Closed" => "badge badge-closed",
                                "Open" => "badge badge-open",
                                _ => "badge badge-halfopen",
                            };
                            let name = b.name.clone();
                            let question = format!("Remove backend \"{}\"?", b.name);
                            <tr>
                                <td style="font-weight:500;color:#cdd2de;">(b.name.as_str())</td>
                                <td><code>(b.transport_type.as_str())</code></td>
                                <td><span class=(circuit)>(b.circuit_state.as_str())</span></td>
                                <td>
                                    if b.healthy {
                                        <span class="badge badge-healthy"><span class="badge-dot"></span>"Healthy"</span>
                                    } else {
                                        <span class="badge badge-unhealthy"><span class="badge-dot"></span>"Down"</span>
                                    }
                                </td>
                                <td class="mono">(b.timeout_secs) "s"</td>
                                <td class="mono">(b.max_retries)</td>
                                <td style="text-align:right;">
                                    <button
                                        class="btn btn-danger btn-sm"
                                        @click=$(async |_e| {
                                            if raw!("cx.hydrate(confirm(${question}.toString()))", true) {
                                                remove_backend(name.to_owned()).await;
                                            }
                                        })
                                    >"Remove"</button>
                                </td>
                            </tr>
                        }
                    </tbody>
                </table>
            </div>
        </div>
    })
}

#[component]
async fn routes_table<'a>(
    cx: &Cx,
    routes: &'a [RouteConfig],
    dirty: bool,
    add: &'a Signal<bool>,
    restarting: &'a Signal<bool>,
) -> Result<impl View> {
    Ok(view! {
        <div class="page-section">
            <div class="section-label">"Virtual Routes"</div>
            if dirty {
                <div class="restart-banner">
                    "Routes changed \u{2014} restart required to activate."
                    <button
                        class="btn btn-primary btn-sm"
                        @click=$(async |_e| {
                            if raw!("cx.hydrate(confirm('Restart the gateway? Active connections will be dropped.'))", true) {
                                restart_gateway().await;
                                restarting.set(true);
                                raw!("setTimeout(() => location.reload(), 3000)", ());
                            }
                        })
                    >"Restart Gateway"</button>
                </div>
            }
            <div class="panel">
                <div class="panel-head">
                    <div class="panel-title">
                        <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
                            <path d="M2 5h10M2 9h10" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"></path>
                            <path d="M5 2l-3 3 3 3M9 5l3 3-3 3" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"></path>
                        </svg>
                        "Routes"
                        <span class="panel-count">(routes.len())</span>
                    </div>
                    <button class="btn btn-primary btn-sm" @click=$(|_e| add.set(true))>
                        plus_icon()
                        "Add Route"
                    </button>
                </div>
                <table>
                    <thead><tr><th>"Path"</th><th>"Backends"</th><th>"Description"</th><th></th></tr></thead>
                    <tbody>
                        if routes.is_empty() {
                            <tr><td colspan="4"><div class="empty-state">"No virtual routes configured"</div></td></tr>
                        }
                        for r in routes {
                            let path = r.path.clone();
                            let question = format!("Remove route \"{}\"?", r.path);
                            <tr>
                                <td><code>(r.path.as_str())</code></td>
                                <td style="color:#cdd2de;">(r.backends.join(", "))</td>
                                <td style="color:#8892a4;">(r.description.clone().unwrap_or_default())</td>
                                <td style="text-align:right;">
                                    <button
                                        class="btn btn-danger btn-sm"
                                        @click=$(async |_e| {
                                            if raw!("cx.hydrate(confirm(${question}.toString()))", true) {
                                                remove_route(path.to_owned()).await;
                                            }
                                        })
                                    >"Remove"</button>
                                </td>
                            </tr>
                        }
                    </tbody>
                </table>
            </div>
        </div>
    })
}

#[component]
async fn audit_table<'a>(
    cx: &Cx,
    events: &'a [AuditEvent],
    clock: &'a Signal<usize>,
) -> Result<impl View> {
    Ok(view! {
        <div class="page-section">
            <div class="section-label">"Activity"</div>
            <div class="panel">
                <div class="panel-head">
                    <div class="panel-title">
                        <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
                            <path d="M2 4h10M2 7h7M2 10h5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"></path>
                        </svg>
                        "Recent Activity"
                    </div>
                </div>
                <table>
                    <thead><tr><th>"Time"</th><th>"Event"</th><th>"User"</th><th>"Target"</th><th>"Backend"</th></tr></thead>
                    <tbody>
                        if events.is_empty() {
                            <tr>
                                <td colspan="5">
                                    <div class="empty-state">
                                        <div class="empty-state-icon">
                                            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                                <path d="M2 4h12M2 8h9M2 12h6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"></path>
                                            </svg>
                                        </div>
                                        "No recent activity"
                                    </div>
                                </td>
                            </tr>
                        }
                        for e in events {
                            let (class, label) = match e.event_type.as_str() {
                                "tool_call" => ("badge badge-tool", "tool call"),
                                "resource_read" => ("badge badge-resource", "resource"),
                                "prompt_get" => ("badge badge-prompt", "prompt"),
                                other => ("badge", other),
                            };
                            let millis = e.timestamp.timestamp_millis().to_string();
                            let utc = e.timestamp.format("%H:%M:%S").to_string();
                            <tr>
                                <td class="mono">
                                    $({
                                        let _clock = clock.get();
                                        raw!("new Date(Number(${millis}.toString())).toTimeString().slice(0, 8)", utc)
                                    })
                                </td>
                                <td><span class=(class)>(label)</span></td>
                                <td style="color:#cdd2de;">(e.subject.as_str())</td>
                                <td class="mono">(format::truncate(&e.target, 32))</td>
                                <td style="color:#8892a4;">(e.backend.as_str())</td>
                            </tr>
                        }
                    </tbody>
                </table>
            </div>
        </div>
    })
}

// ── Modals ──

/// Returns an empty string on success, otherwise the message to show.
#[procedure("/dashboard/_/add-backend")]
async fn create_backend(
    cx: &Cx,
    name: String,
    transport: String,
    url: String,
    command: String,
    args: String,
    env: String,
    health_interval: String,
) -> Result<String> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Ok("Name is required".into());
    }
    let transport = if transport == "http" {
        let url = url.trim().to_owned();
        if url.is_empty() {
            return Ok("URL is required for HTTP transport".into());
        }
        TransportConfig::Http { url }
    } else {
        let command = command.trim().to_owned();
        if command.is_empty() {
            return Ok("Command is required for Stdio transport".into());
        }
        let args = match args.trim() {
            "" => Vec::new(),
            args => args.split(',').map(|a| a.trim().to_owned()).collect(),
        };
        let env: HashMap<String, String> = env
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(key, _)| !key.is_empty())
            .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
            .collect();
        TransportConfig::Stdio { command, args, env }
    };
    let config = BackendConfig {
        name,
        transport,
        health_check_interval_secs: health_interval.parse().unwrap_or(30),
        circuit_breaker: CircuitBreakerConfig::default(),
        timeout_secs: 30,
        retry: RetryConfig::default(),
    };
    Ok(match super::actions::add_backend(state(cx), config).await {
        Ok(()) => String::new(),
        Err(message) => format!("Error: {message}"),
    })
}

#[procedure("/dashboard/_/add-route")]
async fn create_route(cx: &Cx, path: String, backends: String, description: String) -> Result<String> {
    let path = path.trim().to_owned();
    if !path.starts_with('/') {
        return Ok("Path must start with /".into());
    }
    if backends.trim().is_empty() {
        return Ok("At least one backend is required".into());
    }
    let route = RouteConfig {
        path,
        backends: backends.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect(),
        description: Some(description.trim().to_owned()).filter(|d| !d.is_empty()),
        tool_mode: None,
    };
    Ok(match super::actions::add_route(state(cx), route).await {
        Ok(()) => String::new(),
        Err(message) => format!("Error: {message}"),
    })
}

#[procedure("/dashboard/_/remove-backend")]
async fn remove_backend(cx: &Cx, name: String) -> Result<bool> {
    Ok(super::actions::remove_backend(state(cx), &name).await.is_ok())
}

#[procedure("/dashboard/_/remove-route")]
async fn remove_route(cx: &Cx, path: String) -> Result<bool> {
    Ok(super::actions::remove_route(state(cx), &path).await.is_ok())
}

#[procedure("/dashboard/_/restart")]
async fn restart_gateway(cx: &Cx) -> Result<bool> {
    super::actions::request_restart(state(cx));
    Ok(true)
}

#[component]
pub async fn add_backend_modal<'a>(cx: &Cx, open: &'a Signal<bool>) -> Result<impl View> {
    let name = signal(cx, String::new);
    let transport = signal(cx, || "http".to_owned());
    let url = signal(cx, String::new);
    let command = signal(cx, String::new);
    let args = signal(cx, String::new);
    let env = signal(cx, String::new);
    let interval = signal(cx, || "30".to_owned());

    Ok(view! {
        <div
            id="backend-overlay"
            :class=$(if open.get() { "modal-overlay active" } else { "modal-overlay" })
            @click=$(|e: Event| if e.target.id == "backend-overlay" { open.set(false) })
        >
            <div class="modal">
                <div class="modal-header">
                    <h2>"Add Backend"</h2>
                    <button class="modal-close" @click=$(|_e| open.set(false))>"\u{00D7}"</button>
                </div>
                <div class="modal-body">
                    <div class="form-group">
                        <label for="backend-name">"Name"</label>
                        <input id="backend-name" type="text" placeholder="my-backend" autocomplete="off" spellcheck="false"
                            :value=$(name.get()) @input=$(|e: Event| name.set(e.target.value))>
                    </div>
                    <div class="form-group">
                        <label for="transport-type">"Transport Type"</label>
                        <select id="transport-type" :value=$(transport.get()) @change=$(|e: Event| transport.set(e.target.value))>
                            <option value="http">"HTTP"</option>
                            <option value="stdio">"Stdio"</option>
                        </select>
                    </div>
                    <div class="form-group" :hidden=$(transport.get() != "http")>
                        <label for="backend-url">"URL"</label>
                        <input id="backend-url" type="text" placeholder="http://localhost:9090/mcp" spellcheck="false"
                            :value=$(url.get()) @input=$(|e: Event| url.set(e.target.value))>
                    </div>
                    <div :hidden=$(transport.get() != "stdio")>
                        <div class="form-group">
                            <label for="backend-command">"Command"</label>
                            <input id="backend-command" type="text" placeholder="npx" spellcheck="false"
                                :value=$(command.get()) @input=$(|e: Event| command.set(e.target.value))>
                        </div>
                        <div class="form-group">
                            <label for="backend-args">"Args (comma-separated)"</label>
                            <input id="backend-args" type="text" placeholder="-y,@modelcontextprotocol/server-everything" spellcheck="false"
                                :value=$(args.get()) @input=$(|e: Event| args.set(e.target.value))>
                        </div>
                        <div class="form-group">
                            <label for="backend-env">"Env (KEY=VALUE, one per line)"</label>
                            <textarea id="backend-env" placeholder="NODE_ENV=production" spellcheck="false"
                                :value=$(env.get()) @input=$(|e: Event| env.set(e.target.value))></textarea>
                        </div>
                    </div>
                    <div class="form-group">
                        <label for="health-interval">"Health Check Interval (seconds)"</label>
                        <input id="health-interval" type="number" min="1"
                            :value=$(interval.get()) @input=$(|e: Event| interval.set(e.target.value))>
                    </div>
                </div>
                <div class="form-actions">
                    <button class="btn btn-ghost" @click=$(|_e| open.set(false))>"Cancel"</button>
                    <button
                        class="btn btn-primary"
                        @click=$(async |_e| {
                            let error = create_backend(
                                name.get(), transport.get(), url.get(), command.get(),
                                args.get(), env.get(), interval.get(),
                            ).await;
                            if error.is_empty() {
                                name.set("".to_owned());
                                transport.set("http".to_owned());
                                url.set("".to_owned());
                                command.set("".to_owned());
                                args.set("".to_owned());
                                env.set("".to_owned());
                                interval.set("30".to_owned());
                                open.set(false);
                            } else {
                                raw!("alert(${error}.toString())", ());
                            }
                        })
                    >"Add Backend"</button>
                </div>
            </div>
        </div>
    })
}

#[component]
pub async fn add_route_modal<'a>(cx: &Cx, open: &'a Signal<bool>) -> Result<impl View> {
    let path = signal(cx, String::new);
    let backends = signal(cx, String::new);
    let description = signal(cx, String::new);

    Ok(view! {
        <div
            id="route-overlay"
            :class=$(if open.get() { "modal-overlay active" } else { "modal-overlay" })
            @click=$(|e: Event| if e.target.id == "route-overlay" { open.set(false) })
        >
            <div class="modal">
                <div class="modal-header">
                    <h2>"Add Route"</h2>
                    <button class="modal-close" @click=$(|_e| open.set(false))>"\u{00D7}"</button>
                </div>
                <div class="modal-body">
                    <div class="form-group">
                        <label for="route-path">"Path"</label>
                        <input id="route-path" type="text" placeholder="/mcp/custom" autocomplete="off" spellcheck="false"
                            :value=$(path.get()) @input=$(|e: Event| path.set(e.target.value))>
                    </div>
                    <div class="form-group">
                        <label for="route-backends">"Backends (comma-separated)"</label>
                        <input id="route-backends" type="text" placeholder="backend1,backend2" autocomplete="off" spellcheck="false"
                            :value=$(backends.get()) @input=$(|e: Event| backends.set(e.target.value))>
                    </div>
                    <div class="form-group">
                        <label for="route-description">"Description (optional)"</label>
                        <input id="route-description" type="text" placeholder="Custom route" autocomplete="off" spellcheck="false"
                            :value=$(description.get()) @input=$(|e: Event| description.set(e.target.value))>
                    </div>
                </div>
                <div class="form-actions">
                    <button class="btn btn-ghost" @click=$(|_e| open.set(false))>"Cancel"</button>
                    <button
                        class="btn btn-primary"
                        @click=$(async |_e| {
                            let error = create_route(path.get(), backends.get(), description.get()).await;
                            if error.is_empty() {
                                path.set("".to_owned());
                                backends.set("".to_owned());
                                description.set("".to_owned());
                                open.set(false);
                            } else {
                                raw!("alert(${error}.toString())", ());
                            }
                        })
                    >"Add Route"</button>
                </div>
            </div>
        </div>
    })
}
