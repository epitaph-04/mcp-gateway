//! The Config tab: view, validate and save the YAML file.

use topcoat::Result;
use topcoat::context::Cx;
use topcoat::runtime::{Event, procedure, shard, signal};
use topcoat::view::{View, component, view};

use super::state;

async fn read_config(cx: &Cx) -> std::io::Result<String> {
    tokio::fs::read_to_string(&state(cx).config_path).await
}

/// `(loaded, content)`; a failed read leaves the editor unchanged.
#[procedure("/dashboard/_/load-config")]
async fn load_config(cx: &Cx) -> Result<(bool, String)> {
    Ok(match read_config(cx).await {
        Ok(content) => (true, content),
        Err(_) => (false, String::new()),
    })
}

/// `(saved, message)`.
#[procedure("/dashboard/_/save-config")]
async fn save_config(cx: &Cx, content: String) -> Result<(bool, String)> {
    Ok(match super::actions::save_config_text(state(cx), &content).await {
        Ok(message) => (true, message),
        Err(message) => (false, message),
    })
}

#[shard("/dashboard/_/config")]
pub async fn config_tab(cx: &Cx, active: bool) -> Result<impl View> {
    Ok(view! {
        if active {
            config_panel()
        }
    })
}

// A component, so its signals are dropped when the tab is left and
// start fresh when it is opened again.
#[component]
async fn config_panel(cx: &Cx) -> Result<impl View> {
    let initial = read_config(cx).await.unwrap_or_default();
    let content = signal(cx, || initial);
    let saving = signal(cx, || false);
    let message = signal(cx, String::new);
    let error = signal(cx, String::new);

    Ok(view! {
        <div class="config-editor">
            <div class="config-header">
                <div class="section-label">"Configuration"</div>
                <div class="config-actions">
                    <button class="btn-sm" @click=$(async |_e| {
                        let loaded = load_config().await;
                        if loaded.0 { content.set(loaded.1.to_owned()) }
                    })>"Reload"</button>
                    <button
                        class="btn-sm btn-accent"
                        :disabled=$(saving.get())
                        @click=$(async |_e| {
                            saving.set(true);
                            message.set("".to_owned());
                            error.set("".to_owned());
                            let outcome = save_config(content.get()).await;
                            if outcome.0 {
                                message.set(outcome.1.to_owned());
                            } else {
                                error.set(outcome.1.to_owned());
                            }
                            saving.set(false);
                        })
                    >$(if saving.get() { "Saving..." } else { "Save" })</button>
                </div>
            </div>
            <div class="playground-error" :hidden=$(error.get().is_empty())>$(error.get())</div>
            <div class="config-success" :hidden=$(message.get().is_empty())>$(message.get())</div>
            <textarea class="config-textarea" spellcheck="false"
                :value=$(content.get()) @input=$(|e: Event| content.set(e.target.value))></textarea>
        </div>
    })
}
