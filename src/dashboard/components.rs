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
                <style>{STYLES}</style>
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
                            "Live · 5s"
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

                <script>{SCRIPT}</script>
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
// Static assets (CSS, JS)
// ---------------------------------------------------------------------------

const STYLES: &str = r#"
*, *::before, *::after { margin: 0; padding: 0; box-sizing: border-box; }

:root {
    --bg:          #0a0b0f;
    --surface:     #111318;
    --surface-2:   #191c23;
    --border:      #1e2330;
    --border-2:    #252c3a;
    --text:        #d4d8e2;
    --text-muted:  #5a6278;
    --text-dim:    #8892a4;
    --accent:      #4f7ef8;
    --accent-dim:  #1a2a5e;
    --green:       #34d17a;
    --green-dim:   #0d2b1a;
    --yellow:      #f0b429;
    --yellow-dim:  #2a1f00;
    --red:         #f05252;
    --red-dim:     #2e0f0f;
    --blue:        #4f7ef8;
    --blue-dim:    #0d1d4a;
    --radius-sm:   4px;
    --radius:      8px;
    --radius-lg:   12px;
    --shadow:      0 1px 3px rgba(0,0,0,0.4), 0 4px 16px rgba(0,0,0,0.3);
}

body {
    font-family: -apple-system, BlinkMacSystemFont, 'Inter', 'Segoe UI', sans-serif;
    background: var(--bg);
    color: var(--text);
    min-height: 100vh;
    font-size: 14px;
    line-height: 1.5;
    -webkit-font-smoothing: antialiased;
}

/* ── Top bar ── */
.topbar {
    position: sticky;
    top: 0;
    z-index: 100;
    background: rgba(10, 11, 15, 0.85);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    border-bottom: 1px solid var(--border);
    padding: 0 28px;
    height: 52px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
}
.topbar-left { display: flex; align-items: center; gap: 10px; }
.logo-icon {
    width: 28px; height: 28px;
    background: linear-gradient(135deg, #4f7ef8 0%, #7c5ef8 100%);
    border-radius: 7px;
    display: flex; align-items: center; justify-content: center;
    flex-shrink: 0;
}
.logo-icon svg { display: block; }
.topbar-title { font-size: 14px; font-weight: 600; color: #e8eaf2; letter-spacing: -0.01em; }
.topbar-subtitle { font-size: 12px; color: var(--text-muted); margin-top: 1px; }
.topbar-right { display: flex; align-items: center; gap: 18px; }
.live-badge { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-dim); }
.live-dot {
    width: 7px; height: 7px;
    background: var(--green);
    border-radius: 50%;
    box-shadow: 0 0 0 0 rgba(52,209,122,0.4);
    animation: livepulse 2.4s ease-in-out infinite;
}
@keyframes livepulse {
    0%   { box-shadow: 0 0 0 0 rgba(52,209,122,0.5); }
    60%  { box-shadow: 0 0 0 6px rgba(52,209,122,0); }
    100% { box-shadow: 0 0 0 0 rgba(52,209,122,0); }
}
.uptime-pill {
    font-size: 12px;
    color: var(--text-dim);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 20px;
    padding: 3px 10px;
    font-variant-numeric: tabular-nums;
}

/* ── Layout ── */
.container { max-width: 1280px; margin: 0 auto; padding: 28px; }
.page-section { margin-bottom: 32px; }
.section-label {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-muted);
    margin-bottom: 12px;
}

/* ── Stat cards ── */
.stats-grid {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: 12px;
}
@media (max-width: 1100px) { .stats-grid { grid-template-columns: repeat(3, 1fr); } }
@media (max-width: 700px)  { .stats-grid { grid-template-columns: 1fr 1fr; } }

.stat-card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    padding: 20px 22px 18px;
    position: relative;
    overflow: hidden;
    transition: border-color 0.15s;
}
.stat-card::before {
    content: '';
    position: absolute;
    top: 0; left: 0; right: 0;
    height: 2px;
    background: linear-gradient(90deg, transparent, var(--accent-color, var(--border-2)), transparent);
    opacity: 0.6;
}
.stat-card:hover { border-color: var(--border-2); }
.stat-card.c-green  { --accent-color: var(--green); }
.stat-card.c-yellow { --accent-color: var(--yellow); }
.stat-card.c-red    { --accent-color: var(--red); }
.stat-card.c-blue   { --accent-color: var(--blue); }
.stat-icon {
    width: 32px; height: 32px;
    border-radius: var(--radius-sm);
    display: flex; align-items: center; justify-content: center;
    margin-bottom: 14px;
    background: var(--surface-2);
}
.stat-icon svg { opacity: 0.75; }
.stat-label {
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
    margin-bottom: 5px;
}
.stat-value {
    font-size: 26px;
    font-weight: 700;
    letter-spacing: -0.02em;
    line-height: 1;
    color: #e8eaf2;
    font-variant-numeric: tabular-nums;
}
.stat-value.c-green  { color: var(--green); }
.stat-value.c-yellow { color: var(--yellow); }
.stat-value.c-red    { color: var(--red); }

/* ── Panel ── */
.panel {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    overflow: hidden;
}
.panel-head {
    padding: 14px 20px;
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
}
.panel-title {
    font-size: 13px;
    font-weight: 600;
    color: #cdd2de;
    display: flex;
    align-items: center;
    gap: 8px;
}
.panel-title svg { opacity: 0.55; }
.panel-count {
    font-size: 11px;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: 20px;
    padding: 2px 8px;
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
}

/* ── Table ── */
table { width: 100%; border-collapse: collapse; }
thead th {
    text-align: left;
    padding: 9px 20px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
    background: rgba(0,0,0,0.18);
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
}
tbody tr { transition: background 0.1s; }
tbody tr:hover { background: rgba(255,255,255,0.018); }
td {
    padding: 11px 20px;
    border-bottom: 1px solid rgba(255,255,255,0.035);
    font-size: 13px;
    color: var(--text);
    vertical-align: middle;
}
tr:last-child td { border-bottom: none; }

code {
    font-family: 'SF Mono', 'Fira Code', 'Consolas', monospace;
    background: var(--surface-2);
    border: 1px solid var(--border);
    padding: 2px 7px;
    border-radius: var(--radius-sm);
    font-size: 12px;
    color: #7baaf7;
    letter-spacing: 0.01em;
}
.mono {
    font-family: 'SF Mono', 'Fira Code', 'Consolas', monospace;
    font-size: 12px;
    color: var(--text-dim);
}

/* ── Badges ── */
.badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 9px;
    border-radius: 20px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.02em;
    white-space: nowrap;
    border: 1px solid transparent;
}
.badge-dot { width: 5px; height: 5px; border-radius: 50%; flex-shrink: 0; }

.badge-healthy   { background: var(--green-dim);  color: var(--green);  border-color: rgba(52,209,122,0.15); }
.badge-healthy .badge-dot { background: var(--green); }
.badge-unhealthy { background: var(--red-dim);    color: var(--red);    border-color: rgba(240,82,82,0.15); }
.badge-unhealthy .badge-dot { background: var(--red); }

.badge-closed   { background: var(--green-dim);  color: var(--green);  border-color: rgba(52,209,122,0.12); }
.badge-open     { background: var(--red-dim);    color: var(--red);    border-color: rgba(240,82,82,0.12); }
.badge-halfopen { background: var(--yellow-dim); color: var(--yellow); border-color: rgba(240,180,41,0.12); }

.badge-tool     { background: var(--green-dim);  color: var(--green);  border-color: rgba(52,209,122,0.12); }
.badge-resource { background: var(--blue-dim);   color: var(--blue);   border-color: rgba(79,126,248,0.12); }
.badge-prompt   { background: var(--yellow-dim); color: var(--yellow); border-color: rgba(240,180,41,0.12); }

/* ── Empty state ── */
.empty-state {
    padding: 40px 20px;
    text-align: center;
    color: var(--text-muted);
    font-size: 13px;
}
.empty-state-icon {
    width: 36px; height: 36px;
    background: var(--surface-2);
    border-radius: 50%;
    display: flex; align-items: center; justify-content: center;
    margin: 0 auto 10px;
    opacity: 0.5;
}

/* ── Buttons ── */
.btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 7px 14px;
    border-radius: var(--radius);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    border: 1px solid transparent;
    transition: background 0.12s, border-color 0.12s;
    letter-spacing: 0.01em;
    white-space: nowrap;
}
.btn-primary { background: var(--accent); color: #fff; border-color: rgba(255,255,255,0.08); }
.btn-primary:hover { background: #6b93fa; }
.btn-danger { background: transparent; color: var(--red); border-color: rgba(240,82,82,0.3); }
.btn-danger:hover { background: var(--red-dim); border-color: rgba(240,82,82,0.5); }
.btn-ghost { background: transparent; color: var(--text-dim); border-color: var(--border); }
.btn-ghost:hover { background: var(--surface-2); color: var(--text); }
.btn-sm { padding: 4px 10px; font-size: 11px; border-radius: 6px; }

/* ── Modal ── */
.modal-overlay {
    display: none;
    position: fixed;
    inset: 0;
    background: rgba(0,0,0,0.65);
    backdrop-filter: blur(4px);
    -webkit-backdrop-filter: blur(4px);
    z-index: 200;
    justify-content: center;
    align-items: center;
    padding: 20px;
}
.modal-overlay.active { display: flex; }
.modal {
    background: var(--surface);
    border: 1px solid var(--border-2);
    border-radius: var(--radius-lg);
    width: 480px;
    max-width: 100%;
    max-height: 90vh;
    overflow-y: auto;
    box-shadow: var(--shadow), 0 0 0 1px rgba(255,255,255,0.04) inset;
}
.modal-header {
    padding: 20px 24px 16px;
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
}
.modal-header h2 { font-size: 15px; font-weight: 600; color: #e8eaf2; }
.modal-close {
    width: 28px; height: 28px;
    border-radius: 6px;
    background: transparent;
    border: none;
    cursor: pointer;
    color: var(--text-muted);
    display: flex; align-items: center; justify-content: center;
    font-size: 18px; line-height: 1;
    transition: background 0.1s, color 0.1s;
}
.modal-close:hover { background: var(--surface-2); color: var(--text); }
.modal-body { padding: 20px 24px; }
.form-group { margin-bottom: 14px; }
.form-group label {
    display: block;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-dim);
    margin-bottom: 5px;
    letter-spacing: 0.02em;
}
.form-group input,
.form-group select,
.form-group textarea {
    width: 100%;
    padding: 8px 11px;
    background: var(--bg);
    border: 1px solid var(--border-2);
    border-radius: var(--radius);
    color: var(--text);
    font-size: 13px;
    font-family: inherit;
    transition: border-color 0.12s;
    outline: none;
}
.form-group input:focus,
.form-group select:focus,
.form-group textarea:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px rgba(79,126,248,0.15);
}
.form-group textarea { min-height: 64px; resize: vertical; }
.form-group select { appearance: none; cursor: pointer; }
.form-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 16px 24px;
    border-top: 1px solid var(--border);
}
.http-fields, .stdio-fields { display: none; }
"#;

const SCRIPT: &str = r#"
(function() {
    function fmt(n) {
        return n.toString().replace(/\B(?=(\d{3})+(?!\d))/g, ",");
    }
    function updateStats(d) {
        var el;
        el = document.getElementById('stat-backends');
        if (el) el.textContent = d.total_backends;
        el = document.getElementById('backends-count');
        if (el) el.textContent = d.total_backends;
        el = document.getElementById('stat-healthy');
        if (el) el.textContent = d.healthy_backends + '/' + d.total_backends;
        el = document.getElementById('stat-tool-calls');
        if (el) el.textContent = fmt(d.metrics.tool_call_total);
        var rate = d.metrics.tool_call_total > 0
            ? ((d.metrics.tool_call_success / d.metrics.tool_call_total) * 100).toFixed(1) + '%'
            : '100.0%';
        el = document.getElementById('stat-success-rate');
        if (el) el.textContent = rate;
        el = document.getElementById('stat-failures');
        if (el) el.textContent = fmt(d.metrics.tool_call_failure);
    }
    function circuitClass(state) {
        if (state === 'Closed') return 'badge-closed';
        if (state === 'Open') return 'badge-open';
        return 'badge-halfopen';
    }
    function updateBackends(backends) {
        var tbody = document.getElementById('backends-tbody');
        if (!tbody) return;
        if (backends.length === 0) {
            tbody.innerHTML = '<tr><td colspan="5"><div class="empty-state"><div class="empty-state-icon"><svg width="16" height="16" viewBox="0 0 16 16" fill="none"><rect x="1" y="2" width="14" height="12" rx="2" stroke="currentColor" stroke-width="1.2"/><path d="M4 6h8M4 9h5" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"/></svg></div>No backends configured</div></td></tr>';
            return;
        }
        var html = '';
        backends.forEach(function(b) {
            var healthBadge = b.healthy
                ? '<span class="badge badge-healthy"><span class="badge-dot"></span>Healthy</span>'
                : '<span class="badge badge-unhealthy"><span class="badge-dot"></span>Down</span>';
            html += '<tr>'
                + '<td style="font-weight:500;color:#cdd2de;">' + b.name + '</td>'
                + '<td><code>' + b.transport_type + '</code></td>'
                + '<td><span class="badge ' + circuitClass(b.circuit_state) + '">' + b.circuit_state + '</span></td>'
                + '<td>' + healthBadge + '</td>'
                + '<td style="text-align:right;"><button class="btn btn-danger btn-sm" onclick="removeBackend(\'' + b.name + '\')">Remove</button></td>'
                + '</tr>';
        });
        tbody.innerHTML = html;
    }
    function eventClass(t) {
        if (t === 'tool_call') return 'badge-tool';
        if (t === 'resource_read') return 'badge-resource';
        return 'badge-prompt';
    }
    function eventLabel(t) {
        if (t === 'tool_call') return 'tool call';
        if (t === 'resource_read') return 'resource';
        if (t === 'prompt_get') return 'prompt';
        return t;
    }
    function truncate(s, n) { return s.length > n ? s.substring(0, n) + '\u2026' : s; }
    function updateAudit(events) {
        var tbody = document.getElementById('audit-tbody');
        if (!tbody) return;
        if (events.length === 0) {
            tbody.innerHTML = '<tr><td colspan="5"><div class="empty-state"><div class="empty-state-icon"><svg width="16" height="16" viewBox="0 0 16 16" fill="none"><path d="M2 4h12M2 8h9M2 12h6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/></svg></div>No recent activity</div></td></tr>';
            return;
        }
        var html = '';
        events.forEach(function(e) {
            var t = new Date(e.timestamp);
            var time = ('0'+t.getHours()).slice(-2) + ':' + ('0'+t.getMinutes()).slice(-2) + ':' + ('0'+t.getSeconds()).slice(-2);
            html += '<tr>'
                + '<td class="mono">' + time + '</td>'
                + '<td><span class="badge ' + eventClass(e.event_type) + '">' + eventLabel(e.event_type) + '</span></td>'
                + '<td style="color:#cdd2de;">' + e.subject + '</td>'
                + '<td class="mono">' + truncate(e.target, 32) + '</td>'
                + '<td style="color:#8892a4;">' + e.backend + '</td>'
                + '</tr>';
        });
        tbody.innerHTML = html;
    }
    function refresh() {
        fetch('/api/status')
            .then(function(r) { return r.json(); })
            .then(function(d) {
                updateStats(d);
                updateBackends(d.backends);
            })
            .catch(function() {});
        fetch('/api/audit')
            .then(function(r) { return r.json(); })
            .then(function(d) { updateAudit(d.events); })
            .catch(function() {});
    }
    setInterval(refresh, 5000);

    window.openAddModal = function() {
        document.getElementById('add-modal').classList.add('active');
        document.getElementById('backend-name').value = '';
        document.getElementById('transport-type').value = 'http';
        document.getElementById('backend-url').value = '';
        document.getElementById('backend-command').value = '';
        document.getElementById('backend-args').value = '';
        document.getElementById('backend-env').value = '';
        document.getElementById('health-interval').value = '30';
        toggleTransportFields();
        setTimeout(function() { document.getElementById('backend-name').focus(); }, 50);
    };
    window.closeAddModal = function() {
        document.getElementById('add-modal').classList.remove('active');
    };
    document.getElementById('add-modal').addEventListener('click', function(e) {
        if (e.target === this) closeAddModal();
    });
    document.addEventListener('keydown', function(e) {
        if (e.key === 'Escape') closeAddModal();
    });
    window.toggleTransportFields = function() {
        var type = document.getElementById('transport-type').value;
        document.getElementById('http-fields').style.display = type === 'http' ? 'block' : 'none';
        document.getElementById('stdio-fields').style.display = type === 'stdio' ? 'block' : 'none';
    };
    toggleTransportFields();

    window.submitAddBackend = function() {
        var name = document.getElementById('backend-name').value.trim();
        if (!name) { alert('Name is required'); return; }
        var type = document.getElementById('transport-type').value;
        var body = {
            name: name,
            health_check_interval_secs: parseInt(document.getElementById('health-interval').value) || 30
        };
        if (type === 'http') {
            var url = document.getElementById('backend-url').value.trim();
            if (!url) { alert('URL is required for HTTP transport'); return; }
            body.transport = { type: 'http', url: url };
        } else {
            var command = document.getElementById('backend-command').value.trim();
            if (!command) { alert('Command is required for Stdio transport'); return; }
            var argsStr = document.getElementById('backend-args').value.trim();
            var args = argsStr ? argsStr.split(',').map(function(s) { return s.trim(); }) : [];
            var envStr = document.getElementById('backend-env').value.trim();
            var env = {};
            if (envStr) {
                envStr.split('\n').forEach(function(line) {
                    var parts = line.split('=');
                    if (parts.length >= 2) {
                        env[parts[0].trim()] = parts.slice(1).join('=').trim();
                    }
                });
            }
            body.transport = { type: 'stdio', command: command, args: args, env: env };
        }
        fetch('/api/backends', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify(body)
        })
        .then(function(r) {
            if (!r.ok) return r.json().then(function(d) { throw new Error(d.error || 'Failed to add backend'); });
            return r.json();
        })
        .then(function() { closeAddModal(); refresh(); })
        .catch(function(err) { alert('Error: ' + err.message); });
    };

    window.removeBackend = function(name) {
        if (!confirm('Remove backend "' + name + '"?')) return;
        fetch('/api/backends/' + encodeURIComponent(name), { method: 'DELETE' })
        .then(function(r) {
            if (!r.ok) return r.json().then(function(d) { throw new Error(d.error || 'Failed to remove backend'); });
            return r.json();
        })
        .then(function() { refresh(); })
        .catch(function(err) { alert('Error: ' + err.message); });
    };
})();
"#;
