import { createSignal, onMount, onCleanup, For, Show } from "solid-js";

interface HealthEvent {
  timestamp: number;
  backend: string;
  state: string;
}

interface TimelineData {
  events: HealthEvent[];
  current: Record<string, string>;
}

function stateColor(state: string): string {
  switch (state) {
    case "closed": return "var(--green)";
    case "open": return "var(--red)";
    case "half_open": return "var(--yellow)";
    default: return "var(--text-muted)";
  }
}

function stateLabel(state: string): string {
  switch (state) {
    case "closed": return "Healthy";
    case "open": return "Open";
    case "half_open": return "Half-Open";
    default: return state;
  }
}

function fmtTime(ts: number): string {
  const d = new Date(ts * 1000);
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

export default function HealthTimeline() {
  const [data, setData] = createSignal<TimelineData>({ events: [], current: {} });

  async function load() {
    try {
      const res = await fetch("/api/health-timeline");
      if (res.ok) setData(await res.json());
    } catch {}
  }

  onMount(() => {
    load();
    const interval = setInterval(load, 10000);
    onCleanup(() => clearInterval(interval));
  });

  function backends() {
    return Object.entries(data().current);
  }

  function eventsForBackend(name: string) {
    return data().events.filter((e) => e.backend === name);
  }

  return (
    <div class="health-timeline">
      <div class="section-label">Health Timeline</div>

      <Show when={backends().length === 0}>
        <div class="playground-meta">No backends tracked yet. State changes appear after 10 seconds.</div>
      </Show>

      <div class="ht-backends">
        <For each={backends()}>
          {([name, state]) => (
            <div class="ht-backend">
              <div class="ht-backend-header">
                <span class="ht-backend-name">{name}</span>
                <span class="ht-state-badge" style={{ background: stateColor(state), color: "#000" }}>
                  {stateLabel(state)}
                </span>
              </div>
              <div class="ht-events">
                <For each={eventsForBackend(name)}>
                  {(event) => (
                    <div class="ht-event">
                      <span class="ht-event-dot" style={{ background: stateColor(event.state) }} />
                      <span class="ht-event-time">{fmtTime(event.timestamp)}</span>
                      <span class="ht-event-state">{stateLabel(event.state)}</span>
                    </div>
                  )}
                </For>
                <Show when={eventsForBackend(name).length === 0}>
                  <div class="ht-no-events">No state changes recorded</div>
                </Show>
              </div>
            </div>
          )}
        </For>
      </div>
    </div>
  );
}
