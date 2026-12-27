//! The Search tab: semantic tool search and execution with a bearer token.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Map, Value};
use topcoat::Result;
use topcoat::context::Cx;
use topcoat::runtime::{Event, Signal, connected, procedure, shard, signal};
use topcoat::view::{View, component, emit, live, view};

use super::view_cache::ViewCache;
use super::{session, state};

/// What one mounted Search tab is showing.
#[derive(Default, Clone)]
struct Search {
    run: usize,
    results: Vec<Value>,
    elapsed_ms: u64,
    error: String,
    /// Tool name to its last execution: `(failed, elapsed_ms, pretty JSON)`.
    executions: HashMap<String, (bool, u64, String)>,
}

static SEARCHES: ViewCache<Search> = ViewCache::new();

#[procedure("/dashboard/_/save-token")]
pub async fn save_token(cx: &Cx, token: String) -> Result<bool> {
    session::set_token(cx, token);
    Ok(true)
}

/// Keep a live region open so a token from the OAuth popup appears on its own.
pub async fn await_login(cx: &Cx, seen: usize) -> bool {
    loop {
        tokio::select! {
            _ = state(cx).cancel.cancelled() => return false,
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        if session::logins(cx) != seen {
            return true;
        }
    }
}

/// The token field, its status and the OAuth login button.
#[component]
pub async fn auth_controls<'a>(
    cx: &Cx,
    token: &'a Signal<String>,
    changed: &'a Signal<usize>,
    clearable: bool,
) -> Result<impl View> {
    Ok(view! {
        <input type="text" class="playground-token-input" placeholder="Paste Bearer token..."
            :value=$(token.get())
            @input=$(async |e: Event| {
                let value = e.target.value;
                token.set(value.to_owned());
                save_token(value.to_owned()).await;
                changed.increment();
            })>
        <span class="auth-ok" :hidden=$(token.get().is_empty())>"\u{2713}"</span>
        if clearable {
            <button class="btn-sm btn-muted" :hidden=$(token.get().is_empty()) @click=$(async |_e| {
                token.set("".to_owned());
                save_token("".to_owned()).await;
            })>"Clear"</button>
        }
        <button class="btn-sm btn-accent" :hidden=$(!token.get().is_empty()) @click=$(|_e| {
            raw!("window.open('/dashboard/oauth/start', '_blank', 'width=500,height=700')", ());
        })>"Login with OAuth"</button>
    })
}

async fn run_search(cx: &Cx, search: &mut Search, token: &str, query: &str, limit: usize) {
    search.error.clear();
    if token.is_empty() || query.is_empty() {
        return;
    }
    match super::actions::search_tools(state(cx), token, query, limit).await {
        Ok((results, elapsed_ms)) => {
            search.results = results.iter().filter_map(|r| serde_json::to_value(r).ok()).collect();
            search.elapsed_ms = elapsed_ms;
        }
        Err(message) => search.error = message,
    }
}

#[shard("/dashboard/_/search")]
pub async fn search_tab(cx: &Cx, active: bool) -> Result<impl View> {
    Ok(view! {
        if active {
            search_panel()
        }
    })
}

// A component, so its signals are dropped when the tab is left and
// start fresh when it is opened again.
#[component]
async fn search_panel(cx: &Cx) -> Result<impl View> {
    let view_id = signal(cx, || uuid::Uuid::new_v4().to_string());
    let query = signal(cx, String::new);
    let limit = signal(cx, || "3".to_owned());
    // `run` asks for a new search; `refresh` only redraws the results.
    let run = signal(cx, || 0usize);
    let refresh = signal(cx, || 0usize);
    let token_edits = signal(cx, || 0usize);
    let expanded = signal(cx, String::new);
    let args = signal(cx, || "{}".to_owned());
    let executing = signal(cx, String::new);

    Ok(view! {
        (live! {
            loop {
                let logins = session::logins(cx);
                // A login creates a fresh signal holding the new token.
                let token = signal(&cx.keyed(logins), || session::token(cx));
                let view = view_id.get();
                let mut search = SEARCHES.load(&view);
                let requested = run.get();
                let _redraw = refresh.get();
                if requested != search.run {
                    search.run = requested;
                    let limit = limit.get_untracked().parse().unwrap_or(3);
                    run_search(cx, &mut search, &token.get_untracked(), &query.get_untracked(), limit).await;
                    SEARCHES.store(&view, search.clone());
                }
                let emitted = emit! {
                    <div class="playground">
                        <div class="playground-auth">
                            auth_controls(token: &token, changed: &token_edits, clearable: true)
                        </div>
                        <div class="playground-search">
                            <input type="text" class="playground-query-input" placeholder="Describe what you want to do..."
                                :value=$(query.get())
                                @input=$(|e: Event| query.set(e.target.value))
                                @keydown=$(|e: Event| if e.key == "Enter" {
                                    if !token.get().is_empty() {
                                        if !query.get().is_empty() { run.increment() }
                                    }
                                })>
                            <select class="playground-limit" @change=$(|e: Event| limit.set(e.target.value))>
                                <option value="3">"Top 3"</option>
                                <option value="5">"Top 5"</option>
                                <option value="10">"Top 10"</option>
                            </select>
                            <button class="btn-sm btn-accent"
                                :disabled=$(if token.get().is_empty() { true } else { run.get() != requested })
                                @click=$(|_e| if !query.get().is_empty() { run.increment() })
                            >$(if run.get() != requested { "..." } else { "Search" })</button>
                        </div>
                        if !search.error.is_empty() {
                            <div class="playground-error">(search.error.as_str())</div>
                        }
                        if !search.results.is_empty() {
                            <div class="playground-meta">(search.results.len()) " results in " (search.elapsed_ms) "ms"</div>
                            <div class="playground-results">
                                #[key(result["name"].as_str().unwrap_or_default().to_owned())]
                                for result in &search.results {
                                    result_card(
                                        result: result,
                                        execution: search.executions.get(result["name"].as_str().unwrap_or_default()),
                                        view_id: &view_id,
                                        expanded: &expanded,
                                        args: &args,
                                        executing: &executing,
                                        refresh: &refresh,
                                    )
                                }
                            </div>
                        }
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
async fn result_card<'a>(
    cx: &Cx,
    result: &'a Value,
    execution: Option<&'a (bool, u64, String)>,
    view_id: &'a Signal<String>,
    expanded: &'a Signal<String>,
    args: &'a Signal<String>,
    executing: &'a Signal<String>,
    refresh: &'a Signal<usize>,
) -> Result<impl View> {
    let name = result["name"].as_str().unwrap_or_default().to_owned();
    let score = result["score"].as_f64().unwrap_or_default();
    let score_class = if score >= 0.6 {
        "result-score score-green"
    } else if score >= 0.3 {
        "result-score score-yellow"
    } else {
        "result-score score-red"
    };
    let open = expanded.get() == name;
    let schema = &result["input_schema"];
    let properties = schema["properties"].as_object().cloned().unwrap_or_default();
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let id = format!("result-{name}");

    Ok(view! {
        <div class="result-card" id=(&id)>
            <div class="result-header">
                <span class="result-name">(name.as_str())</span>
                <span class=(score_class)>(format!("{score:.3}"))</span>
            </div>
            <div class="result-desc">(result["description"].as_str().unwrap_or_default())</div>
            <div class="result-actions">
                <button class="btn-xs" @click=$(|_e| {
                    args.set("{}".to_owned());
                    expanded.set(if expanded.get() == name { "".to_owned() } else { name.to_owned() });
                })>(if open { "Hide" } else { "Parameters" })</button>
                <button class="btn-xs btn-accent"
                    :disabled=$(executing.get() == name)
                    @click=$(|_e| {
                        if expanded.get() != name {
                            args.set("{}".to_owned());
                            expanded.set(name.to_owned());
                        }
                    })
                >$(if executing.get() == name { "Running..." } else { "Execute" })</button>
            </div>
            if open {
                <div class="exec-form" id=(format!("{id}-form"))>
                    for (key, property) in &properties {
                        let kind = property["type"].as_str().unwrap_or("any");
                        let description = property["description"].as_str().unwrap_or_default();
                        let field = key.clone();
                        <div class="exec-field"
                            @input=$(|e: Event| {
                                let _value = e.target.value;
                                let current = args.get();
                                args.set(raw!("new ${current}.constructor(JSON.stringify({ ...JSON.parse(${current}.toString()), [${field}.toString()]: ${_value}.toString() }))", current));
                            })>
                            <label>
                                (key.as_str()) " " <span class="field-type">"(" (kind) ")"</span>
                                if required.contains(&key.as_str()) { <span class="field-required">"*"</span> }
                            </label>
                            if !description.is_empty() { <div class="field-desc">(description)</div> }
                            if kind == "object" || kind == "array" {
                                <textarea rows="3" id=(format!("{id}-{key}")) placeholder=(format!("JSON {kind}"))></textarea>
                            } else {
                                <input id=(format!("{id}-{key}"))
                                    type=(if kind == "integer" || kind == "number" { "number" } else { "text" })
                                    placeholder=(if description.is_empty() { key.as_str() } else { description })>
                            }
                        </div>
                    }
                    <button class="btn-sm btn-accent"
                        :disabled=$(executing.get() == name)
                        @click=$(async |_e| {
                            executing.set(name.to_owned());
                            execute(view_id.get(), name.to_owned(), args.get()).await;
                            executing.set("".to_owned());
                            refresh.increment();
                        })
                    >$(if executing.get() == name { "Running..." } else { "Run" })</button>
                </div>
                if let Some((failed, elapsed_ms, output)) = execution {
                    <div class=(if *failed { "exec-result exec-error" } else { "exec-result exec-success" })>
                        <div class="exec-timing">(*elapsed_ms) "ms"</div>
                        <pre>(output.as_str())</pre>
                    </div>
                }
            }
        </div>
    })
}

/// Convert the form's strings to the types the tool's schema asks for.
fn arguments(schema: &Value, raw: &str) -> Map<String, Value> {
    let fields: Map<String, Value> = serde_json::from_str(raw).unwrap_or_default();
    fields
        .into_iter()
        .filter_map(|(key, value)| {
            let text = value.as_str().filter(|s| !s.is_empty())?.to_owned();
            let parsed = match schema["properties"][&key]["type"].as_str() {
                Some("integer") => text.parse::<i64>().map(Value::from).ok(),
                Some("number") => text
                    .parse::<i64>()
                    .map(Value::from)
                    .ok()
                    .or_else(|| text.parse::<f64>().ok().map(Value::from)),
                Some("object" | "array") => serde_json::from_str(&text).ok(),
                _ => None,
            };
            Some((key, parsed.unwrap_or(Value::String(text))))
        })
        .collect()
}

#[procedure("/dashboard/_/execute")]
async fn execute(cx: &Cx, view_id: String, name: String, raw_args: String) -> Result<bool> {
    let mut search = SEARCHES.load(&view_id);
    let Some(schema) = search.results.iter().find(|r| r["name"] == name.as_str()).map(|r| r["input_schema"].clone())
    else {
        return Ok(false);
    };
    let token = session::token(cx);
    let (result, elapsed_ms) =
        super::actions::execute_tool(state(cx), &token, &name, arguments(&schema, &raw_args)).await;
    let (failed, output) = match result {
        Ok(value) => (false, value),
        Err(message) => (true, Value::String(message)),
    };
    let output = serde_json::to_string_pretty(&output).unwrap_or_default();
    search.executions.insert(name, (failed, elapsed_ms, output));
    SEARCHES.store(&view_id, search);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_follow_the_schema_types() {
        let schema = serde_json::json!({"properties": {
            "n": {"type": "integer"}, "f": {"type": "number"},
            "o": {"type": "object"}, "s": {"type": "string"}
        }});
        let parsed = arguments(&schema, r#"{"n":"3","f":"1.5","o":"{\"a\":1}","s":"7","empty":""}"#);
        assert_eq!(Value::Object(parsed), serde_json::json!({"n": 3, "f": 1.5, "o": {"a": 1}, "s": "7"}));
    }
}
