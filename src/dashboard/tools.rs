//! The Tools tab: browse every tool by backend.

use std::collections::BTreeMap;

use serde_json::Value;
use topcoat::Result;
use topcoat::context::Cx;
use topcoat::runtime::{Event, Signal, connected, shard, signal};
use topcoat::view::{View, component, emit, live, view};

use super::playground::{auth_controls, await_login};
use super::view_cache::ViewCache;
use super::{session, state};
use crate::gateway::ToolMetric;

type Groups = BTreeMap<String, Vec<Value>>;

#[derive(Default, Clone)]
struct Listing {
    /// Which `(refresh, token)` this listing was loaded for.
    loaded_for: Option<(usize, String)>,
    groups: Groups,
    error: String,
}

/// Loaded tools are kept so that filtering and expanding do not call backends.
static LISTINGS: ViewCache<Listing> = ViewCache::new();

async fn listing(cx: &Cx, view: &str, refresh: usize, token: String) -> Listing {
    let mut listing = LISTINGS.load(view);
    let key = (refresh, token);
    if key.1.is_empty() || listing.loaded_for.as_ref() == Some(&key) {
        return listing;
    }
    match super::actions::grouped_tools(state(cx), &key.1).await {
        Ok(groups) => {
            listing.groups = groups;
            listing.error.clear();
        }
        Err(message) => listing.error = message,
    }
    listing.loaded_for = Some(key);
    LISTINGS.store(view, listing.clone());
    listing
}

#[shard("/dashboard/_/tools")]
pub async fn tools_tab(cx: &Cx, active: bool) -> Result<impl View> {
    Ok(view! {
        if active {
            tools_panel()
        }
    })
}

// A component, so its signals are dropped when the tab is left and
// start fresh when it is opened again.
#[component]
async fn tools_panel(cx: &Cx) -> Result<impl View> {
    let view_id = signal(cx, || uuid::Uuid::new_v4().to_string());
    let refresh = signal(cx, || 0usize);
    let filter = signal(cx, String::new);
    // Backends the user has closed, each written as `|name|`; all start open.
    let collapsed = signal(cx, String::new);
    let open_tool = signal(cx, String::new);

    Ok(view! {
        (live! {
            loop {
                let logins = session::logins(cx);
                let token = signal(&cx.keyed(logins), || session::token(cx));
                let requested = refresh.get();
                let listing = listing(cx, &view_id.get(), requested, token.get_untracked()).await;
                let needle = filter.get().to_lowercase();
                let groups: Vec<(&String, Vec<&Value>)> = listing
                    .groups
                    .iter()
                    .map(|(name, tools)| {
                        let matches = |t: &&Value| {
                            ["name", "description"]
                                .iter()
                                .any(|k| t[*k].as_str().unwrap_or_default().to_lowercase().contains(&needle))
                        };
                        (name, tools.iter().filter(matches).collect::<Vec<_>>())
                    })
                    .filter(|(_, tools)| !tools.is_empty())
                    .collect();
                let metrics = state(cx).metrics.snapshot().per_tool;
                let emitted = emit! {
                    <div class="tool-explorer">
                        <div class="playground-auth">
                            auth_controls(token: &token, changed: &refresh, clearable: false)
                            <button class="btn-sm btn-accent"
                                :disabled=$(if token.get().is_empty() { true } else { refresh.get() != requested })
                                @click=$(|_e| {
                                    // Reloading opens every backend again.
                                    collapsed.set("".to_owned());
                                    refresh.increment();
                                })
                            >$(if refresh.get() != requested { "..." } else { "Refresh" })</button>
                        </div>
                        if !listing.groups.is_empty() {
                            <input type="text" id="tool-filter" class="playground-query-input" placeholder="Filter tools..."
                                :value=$(filter.get()) @input=$(|e: Event| filter.set(e.target.value))>
                        }
                        if !listing.error.is_empty() {
                            <div class="playground-error">(listing.error.as_str())</div>
                        }
                        <div class="explorer-backends">
                            #[key((*name).clone())]
                            for (name, tools) in &groups {
                                backend_group(
                                    name: name,
                                    tools: tools,
                                    metrics: &metrics,
                                    collapsed: &collapsed,
                                    open_tool: &open_tool,
                                )
                            }
                        </div>
                    </div>
                }?;
                if !connected(cx) || !await_login(cx, logins).await {
                    break Ok(emitted);
                }
            }
        })
    })
}

#[component]
async fn backend_group<'a>(
    cx: &Cx,
    name: &'a str,
    tools: &'a [&'a Value],
    metrics: &'a [ToolMetric],
    collapsed: &'a Signal<String>,
    open_tool: &'a Signal<String>,
) -> Result<impl View> {
    let marker = format!("|{name}|");
    let expanded = !collapsed.get().contains(&marker);

    Ok(view! {
        <div class="explorer-backend" id=(format!("backend-{name}"))>
            <div class="explorer-backend-header" @click=$(|_e| {
                let current = collapsed.get();
                collapsed.set(raw!("new ${current}.constructor(${current}.toString().includes(${marker}.toString()) ? ${current}.toString().replace(${marker}.toString(), '') : ${current}.toString() + ${marker}.toString())", current));
            })>
                <span class="explorer-chevron">(if expanded { "\u{25BE}" } else { "\u{25B8}" })</span>
                <span class="explorer-backend-name">(name)</span>
                <span class="explorer-tool-count">(tools.len()) " tools"</span>
            </div>
            if expanded {
                <div class="explorer-tools">
                    #[key(tool["name"].as_str().unwrap_or_default().to_owned())]
                    for tool in tools {
                        tool_row(tool: tool, metrics: metrics, open_tool: open_tool)
                    }
                </div>
            }
        </div>
    })
}

#[component]
async fn tool_row<'a>(
    cx: &Cx,
    tool: &'a Value,
    metrics: &'a [ToolMetric],
    open_tool: &'a Signal<String>,
) -> Result<impl View> {
    let name = tool["name"].as_str().unwrap_or_default().to_owned();
    let open = open_tool.get() == name;
    let metric = metrics.iter().find(|m| format!("{}__{}", m.backend, m.tool) == name);
    let properties = tool["input_schema"]["properties"].as_object();
    let required: Vec<&str> = tool["input_schema"]["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();

    Ok(view! {
        <div class="explorer-tool" id=(format!("tool-{name}"))>
            <div class="explorer-tool-row" @click=$(|_e| {
                open_tool.set(if open_tool.get() == name { "".to_owned() } else { name.to_owned() })
            })>
                <span class="explorer-tool-name">(tool["short_name"].as_str().unwrap_or_default())</span>
                <span class="explorer-tool-desc">(tool["description"].as_str().unwrap_or_default())</span>
            </div>
            if open {
                <div class="explorer-tool-detail">
                    if let Some(m) = metric {
                        let success = if m.calls > 0 {
                            format!("{:.0}%", m.successes as f64 / m.calls as f64 * 100.0)
                        } else {
                            "-".to_owned()
                        };
                        let latency = if m.avg_latency_ms > 0.0 {
                            format!("{:.1}ms", m.avg_latency_ms)
                        } else {
                            "-".to_owned()
                        };
                        <div class="explorer-stats">
                            <span>"Calls: " <strong>(m.calls)</strong></span>
                            <span>"Success: " <strong>(success)</strong></span>
                            <span>"Avg: " <strong>(latency)</strong></span>
                        </div>
                    }
                    <div class="explorer-schema">
                        <div class="explorer-schema-title">"Parameters"</div>
                        match properties {
                            Some(properties) => {
                                for (key, schema) in properties {
                                    <div class="explorer-param">
                                        <span class="explorer-param-name">(key.as_str())</span>
                                        <span class="field-type">"(" (schema["type"].as_str().unwrap_or("any")) ")"</span>
                                        if required.contains(&key.as_str()) { <span class="field-required">"*"</span> }
                                        if let Some(description) = schema["description"].as_str() {
                                            <span class="field-desc">" \u{2014} " (description)</span>
                                        }
                                    </div>
                                }
                            },
                            None => <div class="field-desc">"No parameters"</div>,
                        }
                    </div>
                </div>
            }
        </div>
    })
}
