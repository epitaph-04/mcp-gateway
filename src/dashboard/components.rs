use dioxus::prelude::*;

use crate::backend::BackendStatus;
use crate::dashboard::audit_buffer::AuditEvent;
use crate::gateway::MetricsSnapshot;

/// Props for the full dashboard page.
#[derive(Props, Clone, PartialEq)]
pub struct DashboardProps {
    pub backends: Vec<BackendStatus>,
    pub metrics: MetricsSnapshot,
    pub audit_events: Vec<AuditEvent>,
    pub uptime_secs: u64,
}

// We need PartialEq for BackendStatus, AuditEvent, MetricsSnapshot
// when used in Dioxus props. Implement via wrapper approach.

impl PartialEq for BackendStatus {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.transport_type == other.transport_type
            && self.circuit_state == other.circuit_state
            && self.healthy == other.healthy
    }
}

impl PartialEq for AuditEvent {
    fn eq(&self, other: &Self) -> bool {
        self.timestamp == other.timestamp
            && self.event_type == other.event_type
            && self.subject == other.subject
            && self.target == other.target
            && self.backend == other.backend
    }
}

impl PartialEq for MetricsSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.tool_call_total == other.tool_call_total
            && self.tool_call_success == other.tool_call_success
            && self.tool_call_failure == other.tool_call_failure
            && self.connected_backends == other.connected_backends
            && self.healthy_backends == other.healthy_backends
    }
}

/// Render the full dashboard HTML page.
pub fn render_dashboard(props: &DashboardProps) -> String {
    let backends = &props.backends;
    let metrics = &props.metrics;
    let audit_events = &props.audit_events;
    let uptime_secs = props.uptime_secs;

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

    // Build backends table rows
    let backend_rows: String = backends
        .iter()
        .map(|b| {
            let health_indicator = if b.healthy {
                r#"<span class="health-dot healthy"></span> healthy"#
            } else {
                r#"<span class="health-dot unhealthy"></span> down"#
            };
            let circuit_class = match b.circuit_state.as_str() {
                "Closed" => "circuit-closed",
                "Open" => "circuit-open",
                "HalfOpen" => "circuit-half-open",
                _ => "",
            };
            format!(
                r#"<tr>
                    <td>{name}</td>
                    <td><code>{transport}</code></td>
                    <td><span class="circuit-badge {circuit_class}">{circuit_state}</span></td>
                    <td>{health}</td>
                    <td><button class="btn btn-danger btn-sm" onclick="removeBackend('{name}')">Remove</button></td>
                </tr>"#,
                name = b.name,
                transport = b.transport_type,
                circuit_class = circuit_class,
                circuit_state = b.circuit_state,
                health = health_indicator
            )
        })
        .collect();

    // Build audit event rows
    let audit_rows: String = audit_events
        .iter()
        .map(|e| {
            let time = e.timestamp.format("%H:%M:%S").to_string();
            let event_class = match e.event_type.as_str() {
                "tool_call" => "event-tool",
                "resource_read" => "event-resource",
                "prompt_get" => "event-prompt",
                _ => "",
            };
            format!(
                r#"<tr>
                    <td class="mono">{}</td>
                    <td><span class="event-badge {}">{}</span></td>
                    <td>{}</td>
                    <td class="mono">{}</td>
                    <td>{}</td>
                </tr>"#,
                time, event_class, e.event_type, e.subject, truncate_target(&e.target, 32), e.backend
            )
        })
        .collect();

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>MCP Gateway Dashboard</title>
    <style>
        * {{ margin: 0; padding: 0; box-sizing: border-box; }}
        body {{
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
            background: #0f1117;
            color: #e1e4e8;
            min-height: 100vh;
        }}
        .header {{
            background: #161b22;
            border-bottom: 1px solid #30363d;
            padding: 16px 24px;
            display: flex;
            justify-content: space-between;
            align-items: center;
        }}
        .header h1 {{
            font-size: 20px;
            font-weight: 600;
            color: #f0f6fc;
        }}
        .header .meta {{
            font-size: 13px;
            color: #8b949e;
        }}
        .header .meta .refresh-dot {{
            display: inline-block;
            width: 8px;
            height: 8px;
            background: #3fb950;
            border-radius: 50%;
            margin-right: 6px;
            animation: pulse 2s infinite;
        }}
        @keyframes pulse {{
            0%, 100% {{ opacity: 1; }}
            50% {{ opacity: 0.4; }}
        }}
        .container {{ max-width: 1200px; margin: 0 auto; padding: 24px; }}
        .stats-grid {{
            display: grid;
            grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
            gap: 16px;
            margin-bottom: 24px;
        }}
        .stat-card {{
            background: #161b22;
            border: 1px solid #30363d;
            border-radius: 8px;
            padding: 20px;
        }}
        .stat-card .label {{
            font-size: 12px;
            text-transform: uppercase;
            letter-spacing: 0.5px;
            color: #8b949e;
            margin-bottom: 8px;
        }}
        .stat-card .value {{
            font-size: 28px;
            font-weight: 700;
            color: #f0f6fc;
        }}
        .stat-card .value.success {{ color: #3fb950; }}
        .stat-card .value.warning {{ color: #d29922; }}
        .stat-card .value.danger {{ color: #f85149; }}
        .section {{
            background: #161b22;
            border: 1px solid #30363d;
            border-radius: 8px;
            margin-bottom: 24px;
            overflow: hidden;
        }}
        .section-header {{
            padding: 16px 20px;
            border-bottom: 1px solid #30363d;
            font-size: 14px;
            font-weight: 600;
            color: #f0f6fc;
            display: flex;
            justify-content: space-between;
            align-items: center;
        }}
        table {{
            width: 100%;
            border-collapse: collapse;
        }}
        th {{
            text-align: left;
            padding: 10px 20px;
            font-size: 12px;
            text-transform: uppercase;
            letter-spacing: 0.5px;
            color: #8b949e;
            background: #0d1117;
            border-bottom: 1px solid #30363d;
        }}
        td {{
            padding: 12px 20px;
            border-bottom: 1px solid #21262d;
            font-size: 14px;
        }}
        tr:last-child td {{ border-bottom: none; }}
        code {{
            background: #0d1117;
            padding: 2px 6px;
            border-radius: 4px;
            font-size: 13px;
            color: #79c0ff;
        }}
        .mono {{ font-family: 'SF Mono', Monaco, monospace; font-size: 13px; }}
        .health-dot {{
            display: inline-block;
            width: 8px;
            height: 8px;
            border-radius: 50%;
            margin-right: 6px;
        }}
        .health-dot.healthy {{ background: #3fb950; }}
        .health-dot.unhealthy {{ background: #f85149; }}
        .circuit-badge {{
            display: inline-block;
            padding: 2px 8px;
            border-radius: 12px;
            font-size: 12px;
            font-weight: 500;
        }}
        .circuit-closed {{ background: #0d2818; color: #3fb950; }}
        .circuit-open {{ background: #3d1114; color: #f85149; }}
        .circuit-half-open {{ background: #2d2000; color: #d29922; }}
        .event-badge {{
            display: inline-block;
            padding: 2px 8px;
            border-radius: 12px;
            font-size: 12px;
            font-weight: 500;
        }}
        .event-tool {{ background: #0d2818; color: #3fb950; }}
        .event-resource {{ background: #0c2d6b; color: #79c0ff; }}
        .event-prompt {{ background: #2d2000; color: #d29922; }}
        .empty-state {{
            padding: 32px 20px;
            text-align: center;
            color: #8b949e;
            font-size: 14px;
        }}
        /* Button styles */
        .btn {{
            display: inline-block;
            padding: 6px 14px;
            border: 1px solid #30363d;
            border-radius: 6px;
            font-size: 13px;
            font-weight: 500;
            cursor: pointer;
            text-decoration: none;
            transition: background 0.15s;
        }}
        .btn-primary {{
            background: #238636;
            color: #fff;
            border-color: #2ea043;
        }}
        .btn-primary:hover {{ background: #2ea043; }}
        .btn-danger {{
            background: #da3633;
            color: #fff;
            border-color: #f85149;
        }}
        .btn-danger:hover {{ background: #f85149; }}
        .btn-cancel {{
            background: #21262d;
            color: #c9d1d9;
            border-color: #30363d;
        }}
        .btn-cancel:hover {{ background: #30363d; }}
        .btn-sm {{
            padding: 4px 10px;
            font-size: 12px;
        }}
        /* Modal styles */
        .modal-overlay {{
            display: none;
            position: fixed;
            top: 0; left: 0; right: 0; bottom: 0;
            background: rgba(0,0,0,0.6);
            z-index: 1000;
            justify-content: center;
            align-items: center;
        }}
        .modal-overlay.active {{
            display: flex;
        }}
        .modal {{
            background: #161b22;
            border: 1px solid #30363d;
            border-radius: 12px;
            padding: 24px;
            width: 480px;
            max-width: 90vw;
            max-height: 90vh;
            overflow-y: auto;
        }}
        .modal h2 {{
            font-size: 18px;
            margin-bottom: 16px;
            color: #f0f6fc;
        }}
        .form-group {{
            margin-bottom: 14px;
        }}
        .form-group label {{
            display: block;
            font-size: 13px;
            font-weight: 500;
            color: #c9d1d9;
            margin-bottom: 4px;
        }}
        .form-group input,
        .form-group select,
        .form-group textarea {{
            width: 100%;
            padding: 8px 10px;
            background: #0d1117;
            border: 1px solid #30363d;
            border-radius: 6px;
            color: #e1e4e8;
            font-size: 14px;
            font-family: inherit;
        }}
        .form-group textarea {{
            min-height: 60px;
            resize: vertical;
        }}
        .form-actions {{
            display: flex;
            justify-content: flex-end;
            gap: 8px;
            margin-top: 18px;
        }}
        .http-fields, .stdio-fields {{
            display: none;
        }}
    </style>
</head>
<body>
    <div class="header">
        <h1>MCP Gateway Dashboard</h1>
        <div class="meta">
            <span class="refresh-dot"></span>Auto-refresh 5s &middot; Uptime: {uptime_display}
        </div>
    </div>
    <div class="container">
        <div class="stats-grid" id="stats-grid">
            <div class="stat-card">
                <div class="label">Backends</div>
                <div class="value" id="stat-backends">{total_backends}</div>
            </div>
            <div class="stat-card">
                <div class="label">Healthy</div>
                <div class="value{healthy_class}" id="stat-healthy">{healthy_backends}/{total_backends}</div>
            </div>
            <div class="stat-card">
                <div class="label">Tool Calls</div>
                <div class="value" id="stat-tool-calls">{tool_calls_fmt}</div>
            </div>
            <div class="stat-card">
                <div class="label">Success Rate</div>
                <div class="value success" id="stat-success-rate">{success_rate:.1}%</div>
            </div>
            <div class="stat-card">
                <div class="label">Failures</div>
                <div class="value{failure_class}" id="stat-failures">{failures}</div>
            </div>
        </div>

        <div class="section">
            <div class="section-header">
                <span>Backends</span>
                <button class="btn btn-primary btn-sm" onclick="openAddModal()">+ Add Backend</button>
            </div>
            <table id="backends-table">
                <thead>
                    <tr>
                        <th>Name</th>
                        <th>Transport</th>
                        <th>Circuit</th>
                        <th>Health</th>
                        <th>Actions</th>
                    </tr>
                </thead>
                <tbody id="backends-tbody">
                    {backend_rows_or_empty}
                </tbody>
            </table>
        </div>

        <div class="section">
            <div class="section-header">Recent Activity</div>
            <table id="audit-table">
                <thead>
                    <tr>
                        <th>Time</th>
                        <th>Event</th>
                        <th>User</th>
                        <th>Target</th>
                        <th>Backend</th>
                    </tr>
                </thead>
                <tbody id="audit-tbody">
                    {audit_rows_or_empty}
                </tbody>
            </table>
        </div>
    </div>

    <!-- Add Backend Modal -->
    <div class="modal-overlay" id="add-modal">
        <div class="modal">
            <h2>Add Backend</h2>
            <div class="form-group">
                <label for="backend-name">Name</label>
                <input type="text" id="backend-name" placeholder="my-backend">
            </div>
            <div class="form-group">
                <label for="transport-type">Transport Type</label>
                <select id="transport-type" onchange="toggleTransportFields()">
                    <option value="http">HTTP</option>
                    <option value="stdio">Stdio</option>
                </select>
            </div>
            <div class="http-fields" id="http-fields">
                <div class="form-group">
                    <label for="backend-url">URL</label>
                    <input type="text" id="backend-url" placeholder="http://localhost:9090/mcp">
                </div>
            </div>
            <div class="stdio-fields" id="stdio-fields">
                <div class="form-group">
                    <label for="backend-command">Command</label>
                    <input type="text" id="backend-command" placeholder="npx">
                </div>
                <div class="form-group">
                    <label for="backend-args">Args (comma-separated)</label>
                    <input type="text" id="backend-args" placeholder="-y,@modelcontextprotocol/server-everything">
                </div>
                <div class="form-group">
                    <label for="backend-env">Env (KEY=VALUE, one per line)</label>
                    <textarea id="backend-env" placeholder="NODE_ENV=production"></textarea>
                </div>
            </div>
            <div class="form-group">
                <label for="health-interval">Health Check Interval (seconds)</label>
                <input type="number" id="health-interval" value="30" min="1">
            </div>
            <div class="form-actions">
                <button class="btn btn-cancel" onclick="closeAddModal()">Cancel</button>
                <button class="btn btn-primary" onclick="submitAddBackend()">Add Backend</button>
            </div>
        </div>
    </div>

    <script>
    (function() {{
        function fmt(n) {{
            return n.toString().replace(/\B(?=(\d{{3}})+(?!\d))/g, ",");
        }}
        function updateStats(d) {{
            var el;
            el = document.getElementById('stat-backends');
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
        }}
        function circuitClass(state) {{
            if (state === 'Closed') return 'circuit-closed';
            if (state === 'Open') return 'circuit-open';
            return 'circuit-half-open';
        }}
        function updateBackends(backends) {{
            var tbody = document.getElementById('backends-tbody');
            if (!tbody) return;
            if (backends.length === 0) {{
                tbody.innerHTML = '<tr><td colspan="5" class="empty-state">No backends configured</td></tr>';
                return;
            }}
            var html = '';
            backends.forEach(function(b) {{
                var healthDot = b.healthy
                    ? '<span class="health-dot healthy"></span> healthy'
                    : '<span class="health-dot unhealthy"></span> down';
                html += '<tr>'
                    + '<td>' + b.name + '</td>'
                    + '<td><code>' + b.transport_type + '</code></td>'
                    + '<td><span class="circuit-badge ' + circuitClass(b.circuit_state) + '">' + b.circuit_state + '</span></td>'
                    + '<td>' + healthDot + '</td>'
                    + '<td><button class="btn btn-danger btn-sm" onclick="removeBackend(\'' + b.name + '\')">Remove</button></td>'
                    + '</tr>';
            }});
            tbody.innerHTML = html;
        }}
        function eventClass(t) {{
            if (t === 'tool_call') return 'event-tool';
            if (t === 'resource_read') return 'event-resource';
            return 'event-prompt';
        }}
        function truncate(s, n) {{ return s.length > n ? s.substring(0, n) + '...' : s; }}
        function updateAudit(events) {{
            var tbody = document.getElementById('audit-tbody');
            if (!tbody) return;
            if (events.length === 0) {{
                tbody.innerHTML = '<tr><td colspan="5" class="empty-state">No recent activity</td></tr>';
                return;
            }}
            var html = '';
            events.forEach(function(e) {{
                var t = new Date(e.timestamp);
                var time = ('0'+t.getHours()).slice(-2) + ':' + ('0'+t.getMinutes()).slice(-2) + ':' + ('0'+t.getSeconds()).slice(-2);
                html += '<tr>'
                    + '<td class="mono">' + time + '</td>'
                    + '<td><span class="event-badge ' + eventClass(e.event_type) + '">' + e.event_type + '</span></td>'
                    + '<td>' + e.subject + '</td>'
                    + '<td class="mono">' + truncate(e.target, 32) + '</td>'
                    + '<td>' + e.backend + '</td>'
                    + '</tr>';
            }});
            tbody.innerHTML = html;
        }}
        function refresh() {{
            fetch('/api/status')
                .then(function(r) {{ return r.json(); }})
                .then(function(d) {{
                    updateStats(d);
                    updateBackends(d.backends);
                }})
                .catch(function() {{}});
            fetch('/api/audit')
                .then(function(r) {{ return r.json(); }})
                .then(function(d) {{
                    updateAudit(d.events);
                }})
                .catch(function() {{}});
        }}
        setInterval(refresh, 5000);

        // Backend management functions
        window.openAddModal = function() {{
            document.getElementById('add-modal').classList.add('active');
            document.getElementById('backend-name').value = '';
            document.getElementById('transport-type').value = 'http';
            document.getElementById('backend-url').value = '';
            document.getElementById('backend-command').value = '';
            document.getElementById('backend-args').value = '';
            document.getElementById('backend-env').value = '';
            document.getElementById('health-interval').value = '30';
            toggleTransportFields();
        }};

        window.closeAddModal = function() {{
            document.getElementById('add-modal').classList.remove('active');
        }};

        window.toggleTransportFields = function() {{
            var type = document.getElementById('transport-type').value;
            document.getElementById('http-fields').style.display = type === 'http' ? 'block' : 'none';
            document.getElementById('stdio-fields').style.display = type === 'stdio' ? 'block' : 'none';
        }};
        // Initialize transport field visibility
        toggleTransportFields();

        window.submitAddBackend = function() {{
            var name = document.getElementById('backend-name').value.trim();
            if (!name) {{ alert('Name is required'); return; }}

            var type = document.getElementById('transport-type').value;
            var body = {{
                name: name,
                health_check_interval_secs: parseInt(document.getElementById('health-interval').value) || 30
            }};

            if (type === 'http') {{
                var url = document.getElementById('backend-url').value.trim();
                if (!url) {{ alert('URL is required for HTTP transport'); return; }}
                body.transport = {{ type: 'http', url: url }};
            }} else {{
                var command = document.getElementById('backend-command').value.trim();
                if (!command) {{ alert('Command is required for Stdio transport'); return; }}
                var argsStr = document.getElementById('backend-args').value.trim();
                var args = argsStr ? argsStr.split(',').map(function(s) {{ return s.trim(); }}) : [];
                var envStr = document.getElementById('backend-env').value.trim();
                var env = {{}};
                if (envStr) {{
                    envStr.split('\n').forEach(function(line) {{
                        var parts = line.split('=');
                        if (parts.length >= 2) {{
                            env[parts[0].trim()] = parts.slice(1).join('=').trim();
                        }}
                    }});
                }}
                body.transport = {{ type: 'stdio', command: command, args: args, env: env }};
            }}

            fetch('/api/backends', {{
                method: 'POST',
                headers: {{ 'Content-Type': 'application/json' }},
                body: JSON.stringify(body)
            }})
            .then(function(r) {{
                if (!r.ok) return r.json().then(function(d) {{ throw new Error(d.error || 'Failed to add backend'); }});
                return r.json();
            }})
            .then(function() {{
                closeAddModal();
                refresh();
            }})
            .catch(function(err) {{
                alert('Error: ' + err.message);
            }});
        }};

        window.removeBackend = function(name) {{
            if (!confirm('Remove backend "' + name + '"?')) return;
            fetch('/api/backends/' + encodeURIComponent(name), {{
                method: 'DELETE'
            }})
            .then(function(r) {{
                if (!r.ok) return r.json().then(function(d) {{ throw new Error(d.error || 'Failed to remove backend'); }});
                return r.json();
            }})
            .then(function() {{
                refresh();
            }})
            .catch(function(err) {{
                alert('Error: ' + err.message);
            }});
        }};
    }})();
    </script>
</body>
</html>"##,
        uptime_display = uptime_display,
        total_backends = total_backends,
        healthy_class = if healthy_backends < total_backends { " warning" } else { "" },
        healthy_backends = healthy_backends,
        tool_calls_fmt = format_number(tool_calls),
        success_rate = success_rate,
        failure_class = if failures > 0 { " danger" } else { "" },
        failures = failures,
        backend_rows_or_empty = if backend_rows.is_empty() {
            r#"<tr><td colspan="5" class="empty-state">No backends configured</td></tr>"#.to_string()
        } else {
            backend_rows
        },
        audit_rows_or_empty = if audit_rows.is_empty() {
            r#"<tr><td colspan="5" class="empty-state">No recent activity</td></tr>"#.to_string()
        } else {
            audit_rows
        },
    )
}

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
        format!("{}...", &s[..max])
    } else {
        s.to_string()
    }
}
