import { createSignal } from "solid-js";

export default function AddRouteModal(props: { open: boolean; onClose: () => void }) {
  const [path, setPath] = createSignal("");
  const [backends, setBackends] = createSignal("");
  const [description, setDescription] = createSignal("");

  function reset() {
    setPath("");
    setBackends("");
    setDescription("");
  }

  function submit() {
    const p = path().trim();
    if (!p || p[0] !== "/") { alert("Path must start with /"); return; }
    const b = backends().trim();
    if (!b) { alert("At least one backend is required"); return; }
    const list = b.split(",").map((s) => s.trim()).filter(Boolean);
    const desc = description().trim() || null;

    fetch("/api/routes", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ path: p, backends: list, description: desc }),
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
          <h2>Add Route</h2>
          <button class="modal-close" onClick={props.onClose}>{"\u00D7"}</button>
        </div>
        <div class="modal-body">
          <div class="form-group">
            <label for="route-path">Path</label>
            <input id="route-path" type="text" placeholder="/mcp/custom" value={path()} onInput={(e) => setPath(e.currentTarget.value)} autocomplete="off" spellcheck={false} />
          </div>
          <div class="form-group">
            <label for="route-backends">Backends (comma-separated)</label>
            <input id="route-backends" type="text" placeholder="backend1,backend2" value={backends()} onInput={(e) => setBackends(e.currentTarget.value)} autocomplete="off" spellcheck={false} />
          </div>
          <div class="form-group">
            <label for="route-description">Description (optional)</label>
            <input id="route-description" type="text" placeholder="Custom route" value={description()} onInput={(e) => setDescription(e.currentTarget.value)} autocomplete="off" spellcheck={false} />
          </div>
        </div>
        <div class="form-actions">
          <button class="btn btn-ghost" onClick={props.onClose}>Cancel</button>
          <button class="btn btn-primary" onClick={submit}>Add Route</button>
        </div>
      </div>
    </div>
  );
}
