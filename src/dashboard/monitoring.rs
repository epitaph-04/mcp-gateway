//! Analytics, Logs, Health and Sessions tabs. Each re-renders on the interval
//! the previous dashboard polled at.

use std::collections::BTreeMap;
use std::time::Duration;

use topcoat::Result;
use topcoat::context::Cx;
use topcoat::runtime::{Event, Signal, connected, shard, signal};
use topcoat::view::{View, component, emit, live, view};

use super::state;
use super::collectors::metrics_ts::MetricBucket;

/// Sleep until the next refresh; `false` once the gateway is shutting down.
async fn wait(cx: &Cx, secs: u64) -> bool {
    tokio::select! {
        _ = state(cx).cancel.cancelled() => false,
        _ = tokio::time::sleep(Duration::from_secs(secs)) => true,
    }
}

// ── Analytics ──

#[shard("/dashboard/_/analytics")]
pub async fn analytics_tab(cx: &Cx, active: bool) -> Result<impl View> {
    Ok(view! {
        if active {
            (live! {
                loop {
                    let token = emit! { analytics_view() }?;
                    if !connected(cx) || !wait(cx, 60).await {
                        break Ok(token);
                    }
                }
            })
        }
    })
}

#[component]
async fn analytics_view(cx: &Cx) -> Result<impl View> {
    let series: BTreeMap<String, Vec<MetricBucket>> = state(cx).time_series.get_all().into_iter().collect();
    let mut entries: Vec<_> = series
        .into_iter()
        .map(|(key, buckets)| {
            let (backend, tool) = key.split_once('_').unwrap_or((key.as_str(), ""));
            let calls: u64 = buckets.iter().map(|b| b.calls).sum();
            let errors: u64 = buckets.iter().map(|b| b.errors).sum();
            let latency = buckets.iter().map(|b| b.avg_latency_ms).sum::<f64>() / buckets.len().max(1) as f64;
            (backend.to_owned(), tool.to_owned(), calls, errors, latency, buckets)
        })
        .collect();
    entries.sort_by(|a, b| b.2.cmp(&a.2));

    Ok(view! {
        <div class="analytics">
            <div class="section-label">"Usage Analytics " <span class="analytics-subtitle">"(last 60 minutes, 1-min buckets)"</span></div>
            if entries.is_empty() {
                <div class="playground-meta">"No data yet. Metrics are collected every 60 seconds."</div>
            } else {
                <table class="analytics-table">
                    <thead>
                        <tr>
                            <th>"Tool"</th><th>"Backend"</th><th>"Calls"</th><th>"Errors"</th>
                            <th>"Avg Latency"</th><th>"Call Rate"</th><th>"Error Rate"</th><th>"Latency"</th>
                        </tr>
                    </thead>
                    <tbody>
                        for (backend, tool, calls, errors, latency, buckets) in &entries {
                            <tr>
                                <td class="analytics-tool-name">(tool.as_str())</td>
                                <td class="analytics-backend">(backend.as_str())</td>
                                <td>(*calls)</td>
                                <td class=(if *errors > 0 { "analytics-error-count" } else { "" })>(*errors)</td>
                                <td>(if *latency > 0.0 { format!("{latency:.1}ms") } else { "-".to_owned() })</td>
                                <td>sparkline(points: points(buckets.iter().map(|b| b.calls as f64)), color: "var(--accent)")</td>
                                <td>sparkline(points: points(buckets.iter().map(|b| b.errors as f64)), color: "var(--red)")</td>
                                <td>sparkline(points: points(buckets.iter().map(|b| b.avg_latency_ms)), color: "var(--yellow)")</td>
                            </tr>
                        }
                    </tbody>
                </table>
            }
        </div>
    })
}

const SPARK_W: f64 = 120.0;
const SPARK_H: f64 = 24.0;

fn points(values: impl Iterator<Item = f64>) -> String {
    let values: Vec<f64> = values.collect();
    let max = values.iter().copied().fold(1.0, f64::max);
    let steps = values.len().saturating_sub(1).max(1) as f64;
    values
        .iter()
        .enumerate()
        .map(|(i, v)| format!("{},{}", i as f64 / steps * SPARK_W, SPARK_H - v / max * (SPARK_H - 2.0) - 1.0))
        .collect::<Vec<_>>()
        .join(" ")
}

#[component]
async fn sparkline(cx: &Cx, points: String, color: &'static str) -> Result<impl View> {
    Ok(view! {
        <svg width="120" height="24" class="sparkline">
            <polyline points=(points) fill="none" stroke=(color) stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"></polyline>
        </svg>
    })
}

// ── Logs ──

#[shard("/dashboard/_/logs")]
pub async fn logs_tab(cx: &Cx, active: bool) -> Result<impl View> {
    Ok(view! {
        if active {
            logs_panel()
        }
    })
}

// A component, so its signals are dropped when the tab is left and
// start fresh when it is opened again.
#[component]
async fn logs_panel(cx: &Cx) -> Result<impl View> {
    let filter = signal(cx, || "ALL".to_owned());
    let follow = signal(cx, || true);

    Ok(view! {
        (live! {
            loop {
                let token = emit! { log_view(filter: &filter, follow: &follow) }?;
                if !connected(cx) || !wait(cx, 3).await {
                    break Ok(token);
                }
            }
        })
    })
}

#[component]
async fn log_view<'a>(cx: &Cx, filter: &'a Signal<String>, follow: &'a Signal<bool>) -> Result<impl View> {
    let level = filter.get();
    let entries: Vec<_> = state(cx)
        .log_buffer
        .get_all()
        .into_iter()
        .filter(|e| level == "ALL" || e.level == level)
        .collect();

    Ok(view! {
        <div class="log-viewer">
            <div class="log-controls">
                <div class="log-filters">
                    for l in ["ALL", "INFO", "WARN", "ERROR"] {
                        let value = l.to_owned();
                        <button
                            class=(if level == l { "log-filter-btn active" } else { "log-filter-btn" })
                            @click=$(|_e| filter.set(value.to_owned()))
                        >(l)</button>
                    }
                </div>
                <label class="log-autoscroll">
                    <input type="checkbox" :checked=$(follow.get()) @change=$(|e: Event| follow.set(e.target.checked))>
                    "Auto-scroll"
                </label>
                <span class="playground-meta">(entries.len()) " entries"</span>
            </div>
            <div :class=$(if follow.get() { "log-container follow" } else { "log-container" })>
                <div>
                    for entry in &entries {
                        let class = match entry.level.as_str() {
                            "ERROR" => "log-error",
                            "WARN" => "log-warn",
                            "INFO" => "log-info",
                            _ => "log-debug",
                        };
                        <div class=(format!("log-entry {class}"))>
                            <span class="log-time">(entry.timestamp.get(11..23).unwrap_or_default())</span>
                            <span class=(format!("log-level {class}"))>(format!("{:<5}", entry.level))</span>
                            <span class="log-target">(entry.target.as_str())</span>
                            <span class="log-msg">(entry.message.as_str())</span>
                        </div>
                    }
                    if entries.is_empty() {
                        <div class="log-empty">
                            "No log entries"
                            if level != "ALL" { " at " (level.as_str()) " level" }
                        </div>
                    }
                </div>
            </div>
        </div>
    })
}

// ── Health ──

fn state_color(state: &str) -> &'static str {
    match state {
        "closed" => "var(--green)",
        "open" => "var(--red)",
        "half_open" => "var(--yellow)",
        _ => "var(--text-muted)",
    }
}

fn state_label(state: &str) -> &str {
    match state {
        "closed" => "Healthy",
        "open" => "Open",
        "half_open" => "Half-Open",
        other => other,
    }
}

#[shard("/dashboard/_/health")]
pub async fn health_tab(cx: &Cx, active: bool) -> Result<impl View> {
    // Read by the timeline so that times render in the browser's locale.
    let clock = signal(cx, || 0usize);

    Ok(view! {
        if active {
            (live! {
                loop {
                    let token = emit! { health_view(clock: &clock) }?;
                    if !connected(cx) || !wait(cx, 10).await {
                        break Ok(token);
                    }
                }
            })
        }
    })
}

#[component]
async fn health_view<'a>(cx: &Cx, clock: &'a Signal<usize>) -> Result<impl View> {
    let timeline = &state(cx).health_timeline;
    let events = timeline.get_all();
    let current: BTreeMap<String, String> = timeline.get_current_states().into_iter().collect();

    Ok(view! {
        <div class="health-timeline">
            <div class="section-label">"Health Timeline"</div>
            if current.is_empty() {
                <div class="playground-meta">"No backends tracked yet. State changes appear after 10 seconds."</div>
            }
            <div class="ht-backends">
                for (name, status) in &current {
                    let own: Vec<_> = events.iter().filter(|e| &e.backend == name).collect();
                    <div class="ht-backend">
                        <div class="ht-backend-header">
                            <span class="ht-backend-name">(name.as_str())</span>
                            <span class="ht-state-badge" style=(format!("background:{};color:#000", state_color(status)))>
                                (state_label(status))
                            </span>
                        </div>
                        <div class="ht-events">
                            for event in &own {
                                let seconds = event.timestamp.to_string();
                                let utc = chrono::DateTime::from_timestamp(event.timestamp as i64, 0)
                                    .map(|t| t.format("%H:%M:%S").to_string())
                                    .unwrap_or_default();
                                <div class="ht-event">
                                    <span class="ht-event-dot" style=(format!("background:{}", state_color(&event.state)))></span>
                                    <span class="ht-event-time">
                                        $({
                                            let _clock = clock.get();
                                            raw!("new Date(Number(${seconds}.toString()) * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' })", utc)
                                        })
                                    </span>
                                    <span class="ht-event-state">(state_label(&event.state))</span>
                                </div>
                            }
                            if own.is_empty() {
                                <div class="ht-no-events">"No state changes recorded"</div>
                            }
                        </div>
                    </div>
                }
            </div>
        </div>
    })
}

// ── Sessions ──

#[shard("/dashboard/_/sessions")]
pub async fn sessions_tab(cx: &Cx, active: bool) -> Result<impl View> {
    Ok(view! {
        if active {
            (live! {
                loop {
                    let token = emit! { sessions_view() }?;
                    if !connected(cx) || !wait(cx, 10).await {
                        break Ok(token);
                    }
                }
            })
        }
    })
}

fn age(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
    }
}

#[component]
async fn sessions_view(cx: &Cx) -> Result<impl View> {
    let state = state(cx);
    let clients = state.oauth_server.as_ref().map(|s| s.list_clients()).unwrap_or_default();
    let caches = state.tool_index.as_ref().map(|i| i.list_caches()).unwrap_or_default();

    Ok(view! {
        <div class="session-viewer">
            <div class="session-section">
                <div class="section-label">"OAuth Clients (" (clients.len()) ")"</div>
                if clients.is_empty() {
                    <div class="playground-meta">"No registered clients"</div>
                } else {
                    <table class="session-table">
                        <thead><tr><th>"Client ID"</th><th>"Name"</th></tr></thead>
                        <tbody>
                            for (id, name) in &clients {
                                <tr><td class="session-mono">(id.as_str())</td><td>(name.as_str())</td></tr>
                            }
                        </tbody>
                    </table>
                }
            </div>
            <div class="session-section">
                <div class="section-label">"Tool Index Caches (" (caches.len()) ")"</div>
                if caches.is_empty() {
                    <div class="playground-meta">"No cached indexes"</div>
                } else {
                    <table class="session-table">
                        <thead><tr><th>"User"</th><th>"Tools"</th><th>"Age"</th></tr></thead>
                        <tbody>
                            for (user, tools, secs) in &caches {
                                <tr><td class="session-mono">(user.as_str())</td><td>(*tools)</td><td>(age(*secs))</td></tr>
                            }
                        </tbody>
                    </table>
                }
            </div>
        </div>
    })
}
