import { createSignal, onMount, onCleanup, For, Show } from "solid-js";

interface LogEntry {
  timestamp: string;
  level: string;
  message: string;
  target: string;
}

const LEVELS = ["ALL", "INFO", "WARN", "ERROR"];

export default function LogViewer() {
  const [entries, setEntries] = createSignal<LogEntry[]>([]);
  const [filter, setFilter] = createSignal("ALL");
  const [autoScroll, setAutoScroll] = createSignal(true);
  let containerRef: HTMLDivElement | undefined;

  async function loadLogs() {
    try {
      const res = await fetch("/api/logs");
      if (res.ok) {
        const data = await res.json();
        setEntries(data.entries);
        if (autoScroll() && containerRef) {
          setTimeout(() => containerRef!.scrollTop = containerRef!.scrollHeight, 10);
        }
      }
    } catch {}
  }

  onMount(() => {
    loadLogs();
    const interval = setInterval(loadLogs, 3000);
    onCleanup(() => clearInterval(interval));
  });

  function filtered() {
    const f = filter();
    if (f === "ALL") return entries();
    return entries().filter((e) => e.level === f);
  }

  function levelClass(level: string): string {
    switch (level) {
      case "ERROR": return "log-error";
      case "WARN": return "log-warn";
      case "INFO": return "log-info";
      default: return "log-debug";
    }
  }

  return (
    <div class="log-viewer">
      <div class="log-controls">
        <div class="log-filters">
          {LEVELS.map((l) => (
            <button
              class={`log-filter-btn${filter() === l ? " active" : ""}`}
              onClick={() => setFilter(l)}
            >
              {l}
            </button>
          ))}
        </div>
        <label class="log-autoscroll">
          <input type="checkbox" checked={autoScroll()} onChange={(e) => setAutoScroll(e.currentTarget.checked)} />
          Auto-scroll
        </label>
        <span class="playground-meta">{filtered().length} entries</span>
      </div>
      <div class="log-container" ref={containerRef}>
        <For each={filtered()}>
          {(entry) => (
            <div class={`log-entry ${levelClass(entry.level)}`}>
              <span class="log-time">{entry.timestamp.slice(11, 23)}</span>
              <span class={`log-level ${levelClass(entry.level)}`}>{entry.level.padEnd(5)}</span>
              <span class="log-target">{entry.target}</span>
              <span class="log-msg">{entry.message}</span>
            </div>
          )}
        </For>
        <Show when={filtered().length === 0}>
          <div class="log-empty">No log entries{filter() !== "ALL" ? ` at ${filter()} level` : ""}</div>
        </Show>
      </div>
    </div>
  );
}
