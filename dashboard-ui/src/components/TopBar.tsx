import { fmtUptime } from "../utils";

export default function TopBar(props: { uptime_secs: number }) {
  return (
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
          <div class="topbar-title">MCP Gateway</div>
          <div class="topbar-subtitle">Model Context Protocol</div>
        </div>
      </div>
      <div class="topbar-right">
        <div class="live-badge">
          <span class="live-dot" />
          Live
        </div>
        <div class="uptime-pill">Up {fmtUptime(props.uptime_secs)}</div>
      </div>
    </div>
  );
}
