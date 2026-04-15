import { createSignal, Show } from "solid-js";

export default function AddBackendModal(props: { open: boolean; onClose: () => void }) {
  const [transport, setTransport] = createSignal("http");
  const [name, setName] = createSignal("");
  const [url, setUrl] = createSignal("");
  const [command, setCommand] = createSignal("");
  const [args, setArgs] = createSignal("");
  const [env, setEnv] = createSignal("");
  const [healthInterval, setHealthInterval] = createSignal(30);

  function reset() {
    setTransport("http");
    setName("");
    setUrl("");
    setCommand("");
    setArgs("");
    setEnv("");
    setHealthInterval(30);
  }

  function submit() {
    const n = name().trim();
    if (!n) { alert("Name is required"); return; }

    const body: any = {
      name: n,
      health_check_interval_secs: healthInterval(),
    };

    if (transport() === "http") {
      const u = url().trim();
      if (!u) { alert("URL is required for HTTP transport"); return; }
      body.transport = { type: "http", url: u };
    } else {
      const cmd = command().trim();
      if (!cmd) { alert("Command is required for Stdio transport"); return; }
      const a = args().trim() ? args().split(",").map((s) => s.trim()) : [];
      const envMap: Record<string, string> = {};
      if (env().trim()) {
        env().split("\n").forEach((line) => {
          const idx = line.indexOf("=");
          if (idx > 0) envMap[line.slice(0, idx).trim()] = line.slice(idx + 1).trim();
        });
      }
      body.transport = { type: "stdio", command: cmd, args: a, env: envMap };
    }

    fetch("/api/backends", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    })
      .then((r) => {
        if (!r.ok) return r.json().then((d: any) => { throw new Error(d.error || "Failed"); });
        reset();
        props.onClose();
      })
      .catch((err) => alert("Error: " + err.message));
  }

  function onOverlayClick(e: MouseEvent) {
    if (e.target === e.currentTarget) props.onClose();
  }

  return (
    <div class={`modal-overlay${props.open ? " active" : ""}`} onClick={onOverlayClick}>
      <div class="modal">
        <div class="modal-header">
          <h2>Add Backend</h2>
          <button class="modal-close" onClick={props.onClose}>{"\u00D7"}</button>
        </div>
        <div class="modal-body">
          <div class="form-group">
            <label for="backend-name">Name</label>
            <input id="backend-name" type="text" placeholder="my-backend" value={name()} onInput={(e) => setName(e.currentTarget.value)} autocomplete="off" spellcheck={false} />
          </div>
          <div class="form-group">
            <label for="transport-type">Transport Type</label>
            <select id="transport-type" value={transport()} onChange={(e) => setTransport(e.currentTarget.value)}>
              <option value="http">HTTP</option>
              <option value="stdio">Stdio</option>
            </select>
          </div>
          <Show when={transport() === "http"}>
            <div class="form-group">
              <label for="backend-url">URL</label>
              <input id="backend-url" type="text" placeholder="http://localhost:9090/mcp" value={url()} onInput={(e) => setUrl(e.currentTarget.value)} spellcheck={false} />
            </div>
          </Show>
          <Show when={transport() === "stdio"}>
            <div class="form-group">
              <label for="backend-command">Command</label>
              <input id="backend-command" type="text" placeholder="npx" value={command()} onInput={(e) => setCommand(e.currentTarget.value)} spellcheck={false} />
            </div>
            <div class="form-group">
              <label for="backend-args">Args (comma-separated)</label>
              <input id="backend-args" type="text" placeholder="-y,@modelcontextprotocol/server-everything" value={args()} onInput={(e) => setArgs(e.currentTarget.value)} spellcheck={false} />
            </div>
            <div class="form-group">
              <label for="backend-env">Env (KEY=VALUE, one per line)</label>
              <textarea id="backend-env" placeholder="NODE_ENV=production" value={env()} onInput={(e) => setEnv(e.currentTarget.value)} spellcheck={false} />
            </div>
          </Show>
          <div class="form-group">
            <label for="health-interval">Health Check Interval (seconds)</label>
            <input id="health-interval" type="number" min="1" value={healthInterval()} onInput={(e) => setHealthInterval(parseInt(e.currentTarget.value) || 30)} />
          </div>
        </div>
        <div class="form-actions">
          <button class="btn btn-ghost" onClick={props.onClose}>Cancel</button>
          <button class="btn btn-primary" onClick={submit}>Add Backend</button>
        </div>
      </div>
    </div>
  );
}
