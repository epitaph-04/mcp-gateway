//! The dashboard: server-rendered Topcoat views mounted inside the gateway's
//! axum router. There is no separate app or hand-written script file; browser
//! state lives in Topcoat signals.
//!
//! Each tab is a shard that renders only while it is selected. Tabs that show
//! changing data keep a `live!` region that the server re-emits over the
//! runtime's WebSocket.

mod actions;
pub mod collectors;
mod config_editor;
mod format;
mod monitoring;
mod overview;
mod playground;
mod session;
mod tools;
mod view_cache;

pub use actions::DashboardState;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::any_service;
use topcoat::Result;
use topcoat::asset::{Asset, AssetBundle, RouterBuilderAssetExt, asset};
use topcoat::context::{Cx, context};
use topcoat::cookie::CookieLayer;
use topcoat::router::tower::TowerService;
use topcoat::router::{RouterBuilderDiscoverExt, page};
use topcoat::runtime::{RuntimeLayer, connected, shard, signal};
use topcoat::view::{View, emit, live, view};

const STYLES: Asset = asset!("./styles.css");

/// The dashboard under `/dashboard`.
pub fn router(state: DashboardState) -> Router {
    let bundle = match AssetBundle::load() {
        Ok(bundle) => bundle,
        Err(e) => {
            tracing::error!(
                error = %e,
                "Dashboard UI disabled: asset bundle not found. Run `topcoat asset bundle`."
            );
            return Router::new();
        }
    };

    let ui = topcoat::router::Router::builder()
        .discover()
        .assets(bundle)
        .with(state)
        .with(Arc::new(session::Sessions::default()))
        .layer(CookieLayer::new())
        .layer(RuntimeLayer::new())
        .build();
    let ui = TowerService::new(ui);

    Router::new()
        .route("/dashboard", any_service(ui.clone()))
        .route("/dashboard/{*rest}", any_service(ui.clone()))
        .route("/_topcoat/{*rest}", any_service(ui))
}

fn state(cx: &Cx) -> &DashboardState {
    context(cx)
}

/// Wait until a live view has something new to show. Returns `false` when the
/// gateway is shutting down and the view should stop.
async fn next_tick(
    cx: &Cx,
    changed: &mut tokio::sync::broadcast::Receiver<()>,
    every: Duration,
) -> bool {
    tokio::select! {
        _ = state(cx).cancel.cancelled() => false,
        _ = changed.recv() => true,
        _ = tokio::time::sleep(every) => true,
    }
}

const TABS: [(&str, &str); 8] = [
    ("overview", "Overview"),
    ("search", "Search"),
    ("tools", "Tools"),
    ("analytics", "Analytics"),
    ("logs", "Logs"),
    ("health", "Health"),
    ("sessions", "Sessions"),
    ("config", "Config"),
];

#[page("/dashboard")]
async fn dashboard(cx: &Cx) -> Result<impl View> {
    session::ensure(cx);

    let tab = signal(cx, || "overview".to_owned());
    let backend_modal = signal(cx, || false);
    let route_modal = signal(cx, || false);
    let restarting = signal(cx, || false);

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="UTF-8">
                <meta name="viewport" content="width=device-width, initial-scale=1.0">
                <title>"MCP Gateway"</title>
                <link rel="stylesheet" href=(STYLES)>
                topcoat::runtime::script()
            </head>
            <body>
                <div id="app" :hidden=$(restarting.get())>
                    top_bar()
                    <div class="tab-bar">
                        for (id, label) in TABS {
                            let id = id.to_owned();
                            <button
                                :class=$(if tab.get() == id { "tab-btn active" } else { "tab-btn" })
                                @click=$(|_e| tab.set(id.to_owned()))
                            >(label)</button>
                        }
                    </div>
                    <div class="container">
                        overview::overview_tab(
                            active: $(tab.get() == "overview"),
                            backend_modal: backend_modal.clone(),
                            route_modal: route_modal.clone(),
                            restarting: restarting.clone(),
                        )
                        playground::search_tab(active: $(tab.get() == "search"))
                        tools::tools_tab(active: $(tab.get() == "tools"))
                        monitoring::analytics_tab(active: $(tab.get() == "analytics"))
                        monitoring::logs_tab(active: $(tab.get() == "logs"))
                        monitoring::health_tab(active: $(tab.get() == "health"))
                        monitoring::sessions_tab(active: $(tab.get() == "sessions"))
                        config_editor::config_tab(active: $(tab.get() == "config"))
                    </div>
                    overview::add_backend_modal(open: &backend_modal)
                    overview::add_route_modal(open: &route_modal)
                </div>
                // The wrapper carries `hidden`; an inline `display` would override it.
                <div :hidden=$(!restarting.get())>
                    <div style="display:flex;align-items:center;justify-content:center;height:100vh;color:#8892a4;font-family:sans-serif;">
                        "Restarting\u{2026}"
                    </div>
                </div>
            </body>
        </html>
    })
}

#[shard("/dashboard/_/top-bar")]
async fn top_bar(cx: &Cx) -> Result<impl View> {
    Ok(live! {
        let mut changed = state(cx).notify_tx.subscribe();
        loop {
            let token = emit! {
                <div class="topbar">
                    <div class="topbar-left">
                        <div class="logo-icon">
                            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                                <circle cx="8" cy="8" r="3" fill="white"></circle>
                                <path d="M8 1v2M8 13v2M1 8h2M13 8h2" stroke="white" stroke-width="1.5" stroke-linecap="round" opacity="0.6"></path>
                                <path d="M3.05 3.05l1.41 1.41M11.54 11.54l1.41 1.41M3.05 12.95l1.41-1.41M11.54 4.46l1.41-1.41" stroke="white" stroke-width="1.2" stroke-linecap="round" opacity="0.35"></path>
                            </svg>
                        </div>
                        <div>
                            <div class="topbar-title">"MCP Gateway"</div>
                            <div class="topbar-subtitle">"Model Context Protocol"</div>
                        </div>
                    </div>
                    <div class="topbar-right">
                        <div class="live-badge">
                            <span class="live-dot"></span>
                            "Live"
                        </div>
                        <div class="uptime-pill">"Up " (format::uptime(state(cx).start_time.elapsed().as_secs()))</div>
                    </div>
                </div>
            }?;
            if !connected(cx) || !next_tick(cx, &mut changed, Duration::from_secs(15)).await {
                break Ok(token);
            }
        }
    })
}
