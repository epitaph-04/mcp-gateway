use leptos::prelude::*;

use crate::backend::BackendStatus;
use crate::dashboard::audit_buffer::AuditEvent;
use crate::gateway::MetricsSnapshot;

/// Props for the full dashboard page.
pub struct DashboardProps {
    pub backends: Vec<BackendStatus>,
    pub metrics: MetricsSnapshot,
    pub audit_events: Vec<AuditEvent>,
    pub uptime_secs: u64,
}

// ---------------------------------------------------------------------------
// Render entry point
// ---------------------------------------------------------------------------

/// Render the full dashboard HTML page as a String.
pub fn render_dashboard(props: &DashboardProps) -> String {
    let backends = props.backends.clone();
    let metrics = props.metrics.clone();
    let audit_events = props.audit_events.clone();
    let uptime_secs = props.uptime_secs;

    let html = view! {
        <DashboardPage
            backends=backends
            metrics=metrics
            audit_events=audit_events
            uptime_secs=uptime_secs
        />
    }
    .to_html();

    format!("<!DOCTYPE html>{html}")
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn format_uptime(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("{}d {}h {}m", days, hours, mins)
    } else if hours > 0 {
        format!("{}h {}m", hours, mins)
    } else {
        format!("{}m", mins)
    }
}

fn format_number(n: u64) -> String {
    let s = n.to_string();
    let mut result = String::new();
    for (i, c) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            result.push(',');
        }
        result.push(c);
    }
    result.chars().rev().collect()
}

fn truncate_target(s: &str, max: usize) -> String {
    if s.len() > max {
        format!("{}\u{2026}", &s[..max])
    } else {
        s.to_string()
    }
}

// ---------------------------------------------------------------------------
// Top-level page component
// ---------------------------------------------------------------------------

#[component]
fn DashboardPage(
    backends: Vec<BackendStatus>,
    metrics: MetricsSnapshot,
    audit_events: Vec<AuditEvent>,
    uptime_secs: u64,
) -> impl IntoView {
    let total_backends = metrics.connected_backends;
    let healthy_backends = metrics.healthy_backends;
    let tool_calls = metrics.tool_call_total;
    let success_rate = if tool_calls > 0 {
        (metrics.tool_call_success as f64 / tool_calls as f64) * 100.0
    } else {
        100.0
    };
    let failures = metrics.tool_call_failure;
    let uptime_display = format_uptime(uptime_secs);

    let healthy_class = if healthy_backends < total_backends {
        " c-yellow"
    } else {
        " c-green"
    };
    let failure_card_class = if failures > 0 { " c-red" } else { "" };
    let failure_val_class = if failures > 0 { " c-red" } else { "" };

    let backends_count = total_backends.to_string();
    let tool_calls_fmt = format_number(tool_calls);
    let success_rate_fmt = format!("{:.1}%", success_rate);
    let failures_fmt = format_number(failures);

    let backends_empty = backends.is_empty();
    let audit_empty = audit_events.is_empty();

    let backend_rows = backends
        .into_iter()
        .map(|b| view! { <BackendRow backend=b /> })
        .collect_view();

    let audit_rows = audit_events
        .into_iter()
        .map(|e| view! { <AuditRow event=e /> })
        .collect_view();

    view! {
        <html lang="en">
            <head>
                <meta charset="UTF-8" />
                <meta name="viewport" content="width=device-width, initial-scale=1.0" />
                <title>"MCP Gateway"</title>
                <link rel="stylesheet" href="/dashboard.css" />
            </head>
            <body>
                // ── Top bar ──
                <div class="topbar">
                    <div class="topbar-left">
                        <div class="logo-icon">
                            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                <circle cx="8" cy="8" r="3" fill="white" />
                                <path d="M8 1v2M8 13v2M1 8h2M13 8h2" stroke="white" stroke-width="1.5" stroke-linecap="round" opacity="0.6" />
                                <path d="M3.05 3.05l1.41 1.41M11.54 11.54l1.41 1.41M3.05 12.95l1.41-1.41M11.54 4.46l1.41-1.41" stroke="white" stroke-width="1.2" stroke-linecap="round" opacity="0.35" />
                            </svg>
                        </div>
                        <div>
                            <div class="topbar-title">"MCP Gateway"</div>
                            <div class="topbar-subtitle">"Model Context Protocol"</div>
                        </div>
                    </div>
                    <div class="topbar-right">
                        <div class="live-badge">
                            <span class="live-dot" />
                            "Live"
                        </div>
                        <div class="uptime-pill" id="uptime-display">
                            {format!("Up {}", uptime_display)}
                        </div>
                    </div>
                </div>

                <div class="container">
                    // ── Stats ──
                    <div class="page-section">
                        <div class="section-label">"Overview"</div>
                        <div class="stats-grid" id="stats-grid">
                            <StatCard id="stat-backends" label="Backends" value=total_backends.to_string() value_class="" card_class="">
                                <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                    <rect x="1" y="3" width="14" height="10" rx="2" stroke="#8892a4" stroke-width="1.3" fill="none" />
                                    <path d="M5 8h6M5 6h2M5 10h3" stroke="#8892a4" stroke-width="1.2" stroke-linecap="round" />
                                </svg>
                            </StatCard>
                            <StatCard id="stat-healthy" label="Healthy" value=format!("{}/{}", healthy_backends, total_backends) value_class=healthy_class card_class=" c-green">
                                <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                    <path d="M3 8.5l3 3 7-7" stroke="#34d17a" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
                                </svg>
                            </StatCard>
                            <StatCard id="stat-tool-calls" label="Tool Calls" value=tool_calls_fmt value_class="" card_class=" c-blue">
                                <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                    <path d="M2 12l4-4 3 3 5-7" stroke="#4f7ef8" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none" />
                                </svg>
                            </StatCard>
                            <StatCard id="stat-success-rate" label="Success Rate" value=success_rate_fmt value_class=" c-green" card_class=" c-green">
                                <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                    <circle cx="8" cy="8" r="6" stroke="#34d17a" stroke-width="1.3" fill="none" />
                                    <path d="M5 8l2 2 4-4" stroke="#34d17a" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
                                </svg>
                            </StatCard>
                            <StatCard id="stat-failures" label="Failures" value=failures_fmt value_class=failure_val_class card_class=failure_card_class>
                                <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                    <path d="M8 3v5M8 11v1" stroke="#f05252" stroke-width="1.5" stroke-linecap="round" />
                                    <circle cx="8" cy="8" r="6.5" stroke="#f05252" stroke-width="1.3" fill="none" />
                                </svg>
                            </StatCard>
                        </div>
                    </div>

                    // ── Backends table ──
                    <div class="page-section">
                        <div class="section-label">"Backends"</div>
                        <div class="panel">
                            <div class="panel-head">
                                <div class="panel-title">
                                    <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
                                        <rect x="1" y="2" width="12" height="10" rx="2" stroke="currentColor" stroke-width="1.2" fill="none" />
                                        <path d="M4 7h6M4 5h2M4 9h3" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" />
                                    </svg>
                                    "Backends"
                                    <span class="panel-count" id="backends-count">{backends_count}</span>
                                </div>
                                <button class="btn btn-primary btn-sm" onclick="openAddModal()">
                                    <svg width="10" height="10" viewBox="0 0 10 10" fill="none">
                                        <path d="M5 1v8M1 5h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
                                    </svg>
                                    "Add Backend"
                                </button>
                            </div>
                            <table id="backends-table">
                                <thead>
                                    <tr>
                                        <th>"Name"</th>
                                        <th>"Transport"</th>
                                        <th>"Circuit"</th>
                                        <th>"Health"</th>
                                        <th />
                                    </tr>
                                </thead>
                                <tbody id="backends-tbody">
                                    {if backends_empty {
                                        view! {
                                            <tr>
                                                <td colspan="5">
                                                    <div class="empty-state">
                                                        <div class="empty-state-icon">
                                                            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                                                <rect x="1" y="2" width="14" height="12" rx="2" stroke="currentColor" stroke-width="1.2" />
                                                                <path d="M4 6h8M4 9h5" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" />
                                                            </svg>
                                                        </div>
                                                        "No backends configured"
                                                    </div>
                                                </td>
                                            </tr>
                                        }.into_any()
                                    } else {
                                        backend_rows.into_any()
                                    }}
                                </tbody>
                            </table>
                        </div>
                    </div>

                    // ── Audit log ──
                    <div class="page-section">
                        <div class="section-label">"Activity"</div>
                        <div class="panel">
                            <div class="panel-head">
                                <div class="panel-title">
                                    <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
                                        <path d="M2 4h10M2 7h7M2 10h5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
                                    </svg>
                                    "Recent Activity"
                                </div>
                            </div>
                            <table id="audit-table">
                                <thead>
                                    <tr>
                                        <th>"Time"</th>
                                        <th>"Event"</th>
                                        <th>"User"</th>
                                        <th>"Target"</th>
                                        <th>"Backend"</th>
                                    </tr>
                                </thead>
                                <tbody id="audit-tbody">
                                    {if audit_empty {
                                        view! {
                                            <tr>
                                                <td colspan="5">
                                                    <div class="empty-state">
                                                        <div class="empty-state-icon">
                                                            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                                                <path d="M2 4h12M2 8h9M2 12h6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
                                                            </svg>
                                                        </div>
                                                        "No recent activity"
                                                    </div>
                                                </td>
                                            </tr>
                                        }.into_any()
                                    } else {
                                        audit_rows.into_any()
                                    }}
                                </tbody>
                            </table>
                        </div>
                    </div>
                </div>

                // ── Add Backend Modal ──
                <div class="modal-overlay" id="add-modal">
                    <div class="modal">
                        <div class="modal-header">
                            <h2>"Add Backend"</h2>
                            <button class="modal-close" onclick="closeAddModal()" aria-label="Close">
                                "\u{00D7}"
                            </button>
                        </div>
                        <div class="modal-body">
                            <FormGroup label="Name" for_id="backend-name">
                                <input type="text" id="backend-name" placeholder="my-backend" autocomplete="off" spellcheck="false" />
                            </FormGroup>
                            <FormGroup label="Transport Type" for_id="transport-type">
                                <select id="transport-type" onchange="toggleTransportFields()">
                                    <option value="http">"HTTP"</option>
                                    <option value="stdio">"Stdio"</option>
                                </select>
                            </FormGroup>
                            <div class="http-fields" id="http-fields">
                                <FormGroup label="URL" for_id="backend-url">
                                    <input type="text" id="backend-url" placeholder="http://localhost:9090/mcp" spellcheck="false" />
                                </FormGroup>
                            </div>
                            <div class="stdio-fields" id="stdio-fields">
                                <FormGroup label="Command" for_id="backend-command">
                                    <input type="text" id="backend-command" placeholder="npx" spellcheck="false" />
                                </FormGroup>
                                <FormGroup label="Args (comma-separated)" for_id="backend-args">
                                    <input type="text" id="backend-args" placeholder="-y,@modelcontextprotocol/server-everything" spellcheck="false" />
                                </FormGroup>
                                <FormGroup label="Env (KEY=VALUE, one per line)" for_id="backend-env">
                                    <textarea id="backend-env" placeholder="NODE_ENV=production" spellcheck="false" />
                                </FormGroup>
                            </div>
                            <FormGroup label="Health Check Interval (seconds)" for_id="health-interval">
                                <input type="number" id="health-interval" value="30" min="1" />
                            </FormGroup>
                        </div>
                        <div class="form-actions">
                            <button class="btn btn-ghost" onclick="closeAddModal()">"Cancel"</button>
                            <button class="btn btn-primary" onclick="submitAddBackend()">"Add Backend"</button>
                        </div>
                    </div>
                </div>

                <script src="/dashboard.js" />
            </body>
        </html>
    }
}

// ---------------------------------------------------------------------------
// Sub-components
// ---------------------------------------------------------------------------

#[component]
fn StatCard(
    id: &'static str,
    label: &'static str,
    value: String,
    value_class: &'static str,
    card_class: &'static str,
    children: Children,
) -> impl IntoView {
    let card_cls = format!("stat-card{}", card_class);
    let val_cls = format!("stat-value{}", value_class);
    view! {
        <div class=card_cls>
            <div class="stat-icon">{children()}</div>
            <div class="stat-label">{label}</div>
            <div class=val_cls id=id>{value}</div>
        </div>
    }
}

#[component]
fn FormGroup(label: &'static str, for_id: &'static str, children: Children) -> impl IntoView {
    view! {
        <div class="form-group">
            <label for=for_id>{label}</label>
            {children()}
        </div>
    }
}

#[component]
fn BackendRow(backend: BackendStatus) -> impl IntoView {
    let circuit_class = match backend.circuit_state.as_str() {
        "Closed" => "badge badge-closed",
        "Open" => "badge badge-open",
        _ => "badge badge-halfopen",
    };
    let remove_js = format!("removeBackend('{}')", backend.name);

    view! {
        <tr>
            <td style="font-weight:500;color:#cdd2de;">{backend.name.clone()}</td>
            <td><code>{backend.transport_type}</code></td>
            <td><span class=circuit_class>{backend.circuit_state}</span></td>
            <td>
                {if backend.healthy {
                    view! {
                        <span class="badge badge-healthy">
                            <span class="badge-dot" />
                            "Healthy"
                        </span>
                    }
                } else {
                    view! {
                        <span class="badge badge-unhealthy">
                            <span class="badge-dot" />
                            "Down"
                        </span>
                    }
                }}
            </td>
            <td style="text-align:right;">
                <button class="btn btn-danger btn-sm" onclick=remove_js>"Remove"</button>
            </td>
        </tr>
    }
}

#[component]
fn AuditRow(event: AuditEvent) -> impl IntoView {
    let time = event.timestamp.format("%H:%M:%S").to_string();
    let (badge_class, badge_label) = match event.event_type.as_str() {
        "tool_call" => ("badge badge-tool", "tool call".to_string()),
        "resource_read" => ("badge badge-resource", "resource".to_string()),
        "prompt_get" => ("badge badge-prompt", "prompt".to_string()),
        other => ("badge", other.to_string()),
    };
    let target = truncate_target(&event.target, 32);

    view! {
        <tr>
            <td class="mono">{time}</td>
            <td><span class=badge_class>{badge_label}</span></td>
            <td style="color:#cdd2de;">{event.subject}</td>
            <td class="mono">{target}</td>
            <td style="color:#8892a4;">{event.backend}</td>
        </tr>
    }
}

// ---------------------------------------------------------------------------
// Static assets (CSS, JS) are served as separate files via /dashboard.css
// and /dashboard.js routes defined in mod.rs.
// ---------------------------------------------------------------------------
