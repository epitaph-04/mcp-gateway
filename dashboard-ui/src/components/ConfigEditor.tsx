import { createSignal, onMount, Show } from "solid-js";

export default function ConfigEditor() {
  const [content, setContent] = createSignal("");
  const [saving, setSaving] = createSignal(false);
  const [message, setMessage] = createSignal("");
  const [error, setError] = createSignal("");

  async function load() {
    try {
      const res = await fetch("/api/config");
      if (res.ok) setContent(await res.text());
    } catch {}
  }

  async function save() {
    setSaving(true);
    setMessage("");
    setError("");
    try {
      const res = await fetch("/api/config", {
        method: "PUT",
        headers: { "Content-Type": "text/yaml" },
        body: content(),
      });
      const data = await res.json();
      if (res.ok) {
        setMessage(data.message || "Saved");
      } else {
        setError(data.error || "Save failed");
      }
    } catch (e: any) {
      setError(e.message || "Network error");
    } finally {
      setSaving(false);
    }
  }

  onMount(load);

  return (
    <div class="config-editor">
      <div class="config-header">
        <div class="section-label">Configuration</div>
        <div class="config-actions">
          <button class="btn-sm" onClick={load}>Reload</button>
          <button class="btn-sm btn-accent" onClick={save} disabled={saving()}>
            {saving() ? "Saving..." : "Save"}
          </button>
        </div>
      </div>

      <Show when={error()}>
        <div class="playground-error">{error()}</div>
      </Show>
      <Show when={message()}>
        <div class="config-success">{message()}</div>
      </Show>

      <textarea
        class="config-textarea"
        value={content()}
        onInput={(e) => setContent(e.currentTarget.value)}
        spellcheck={false}
      />
    </div>
  );
}
