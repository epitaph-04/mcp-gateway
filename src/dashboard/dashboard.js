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

    // ── Server-Sent Events push ──
    function connect() {
        var es = new EventSource('/api/stream');
        es.addEventListener('update', function(e) {
            var d = JSON.parse(e.data);
            updateStats(d);
            updateBackends(d.backends);
            updateAudit(d.audit.events);
        });
        es.onerror = function() {
            // On error/disconnect, close and reconnect after 3 s.
            es.close();
            setTimeout(connect, 3000);
        };
    }
    connect();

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
        .then(function() { closeAddModal(); })
        .catch(function(err) { alert('Error: ' + err.message); });
    };

    window.removeBackend = function(name) {
        if (!confirm('Remove backend "' + name + '"?')) return;
        fetch('/api/backends/' + encodeURIComponent(name), { method: 'DELETE' })
        .then(function(r) {
            if (!r.ok) return r.json().then(function(d) { throw new Error(d.error || 'Failed to remove backend'); });
            return r.json();
        })
        .catch(function(err) { alert('Error: ' + err.message); });
    };
})();
