use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::backend::BackendManager;
use crate::config::{self, GatewayConfig};

/// Start watching the config file for changes.
///
/// On modification, reloads the config and applies backend changes
/// (add/remove/update) at runtime. Other config changes (rate limits,
/// policies, tenants, server settings) are logged as requiring restart.
pub fn start_config_watcher(
    config_path: PathBuf,
    current_config: GatewayConfig,
    backend_manager: Arc<BackendManager>,
    cancel: CancellationToken,
) {
    tokio::spawn(async move {
        let (tx, mut rx) = mpsc::channel::<()>(16);

        // Set up file watcher
        let watched_path = config_path.clone();
        let mut watcher: RecommendedWatcher = match notify::recommended_watcher(
            move |res: Result<Event, notify::Error>| {
                if let Ok(event) = res {
                    if matches!(
                        event.kind,
                        EventKind::Modify(_) | EventKind::Create(_)
                    ) {
                        let _ = tx.blocking_send(());
                    }
                }
            },
        ) {
            Ok(w) => w,
            Err(e) => {
                tracing::error!(error = %e, "Failed to create file watcher; hot reload disabled");
                return;
            }
        };

        if let Err(e) = watcher.watch(watched_path.as_ref(), RecursiveMode::NonRecursive) {
            tracing::error!(error = %e, "Failed to watch config file; hot reload disabled");
            return;
        }

        tracing::info!(path = %config_path.display(), "Config file watcher started");

        let mut prev_config = current_config;

        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                Some(()) = rx.recv() => {
                    // Debounce: wait 500ms then drain pending events
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    while rx.try_recv().is_ok() {}

                    tracing::info!("Config file changed, reloading...");
                    match config::load_config(&config_path) {
                        Ok(new_config) => {
                            apply_backend_changes(&backend_manager, &prev_config, &new_config).await;
                            log_non_reloadable_changes(&prev_config, &new_config);
                            prev_config = new_config;
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "Failed to reload config; keeping current");
                        }
                    }
                }
            }
        }

        drop(watcher);
    });
}

/// Apply backend additions, removals, and updates dynamically.
async fn apply_backend_changes(
    manager: &Arc<BackendManager>,
    old: &GatewayConfig,
    new: &GatewayConfig,
) {
    let old_names: std::collections::HashSet<&str> =
        old.backends.iter().map(|b| b.name.as_str()).collect();
    let new_names: std::collections::HashSet<&str> =
        new.backends.iter().map(|b| b.name.as_str()).collect();

    // Remove backends no longer in config
    for name in old_names.difference(&new_names) {
        match manager.remove_backend(name).await {
            Ok(()) => tracing::info!(backend = %name, "Hot reload: removed backend"),
            Err(e) => tracing::error!(backend = %name, error = %e, "Hot reload: failed to remove backend"),
        }
    }

    // Add new backends
    for name in new_names.difference(&old_names) {
        if let Some(config) = new.backends.iter().find(|b| b.name.as_str() == *name) {
            match manager.add_backend(config.clone()).await {
                Ok(()) => tracing::info!(backend = %name, "Hot reload: added backend"),
                Err(e) => tracing::error!(backend = %name, error = %e, "Hot reload: failed to add backend"),
            }
        }
    }

    // Update existing backends if config changed
    for name in old_names.intersection(&new_names) {
        let old_cfg = old.backends.iter().find(|b| b.name.as_str() == *name);
        let new_cfg = new.backends.iter().find(|b| b.name.as_str() == *name);
        if let (Some(old_b), Some(new_b)) = (old_cfg, new_cfg) {
            // Simple change detection via serialization
            let old_yaml = serde_yaml::to_string(old_b).unwrap_or_default();
            let new_yaml = serde_yaml::to_string(new_b).unwrap_or_default();
            if old_yaml != new_yaml {
                match manager.update_backend(new_b.clone()).await {
                    Ok(()) => tracing::info!(backend = %name, "Hot reload: updated backend"),
                    Err(e) => tracing::error!(backend = %name, error = %e, "Hot reload: failed to update backend"),
                }
            }
        }
    }
}

/// Log warnings for config sections that require a restart.
fn log_non_reloadable_changes(old: &GatewayConfig, new: &GatewayConfig) {
    if old.server.host != new.server.host || old.server.port != new.server.port {
        tracing::warn!("Server host/port changed — restart required to apply");
    }
    if serde_yaml::to_string(&old.rate_limit).ok() != serde_yaml::to_string(&new.rate_limit).ok() {
        tracing::warn!("Rate limit config changed — restart required to apply");
    }
    if serde_yaml::to_string(&old.authorization).ok() != serde_yaml::to_string(&new.authorization).ok() {
        tracing::warn!("Authorization policies changed — restart required to apply");
    }
    if serde_yaml::to_string(&old.tenants).ok() != serde_yaml::to_string(&new.tenants).ok() {
        tracing::warn!("Tenant config changed — restart required to apply");
    }
}
