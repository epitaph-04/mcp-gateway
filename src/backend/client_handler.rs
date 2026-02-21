use rmcp::model::*;
use rmcp::service::{NotificationContext, RoleClient};

/// Cache invalidation signal types sent from backend notifications.
#[derive(Debug, Clone)]
pub enum CacheInvalidation {
    ToolListChanged(String),
    ResourceListChanged(String),
    PromptListChanged(String),
}

/// ClientHandler implementation for backend MCP connections.
/// Receives notifications from backend servers and forwards cache invalidation signals.
pub struct BackendClientHandler {
    pub backend_name: String,
    pub invalidation_tx: tokio::sync::mpsc::Sender<CacheInvalidation>,
}

impl rmcp::ClientHandler for BackendClientHandler {
    fn get_info(&self) -> ClientInfo {
        ClientInfo {
            meta: None,
            protocol_version: ProtocolVersion::default(),
            capabilities: ClientCapabilities::default(),
            client_info: Implementation {
                name: "mcp-gateway".to_string(),
                title: None,
                version: env!("CARGO_PKG_VERSION").to_string(),
                description: None,
                icons: None,
                website_url: None,
            },
        }
    }

    fn on_tool_list_changed(
        &self,
        _context: NotificationContext<RoleClient>,
    ) -> impl std::future::Future<Output = ()> + Send + '_ {
        async {
            let _ = self
                .invalidation_tx
                .send(CacheInvalidation::ToolListChanged(
                    self.backend_name.clone(),
                ))
                .await;
            tracing::info!(
                backend = %self.backend_name,
                "Tool list changed notification received"
            );
        }
    }

    fn on_resource_list_changed(
        &self,
        _context: NotificationContext<RoleClient>,
    ) -> impl std::future::Future<Output = ()> + Send + '_ {
        async {
            let _ = self
                .invalidation_tx
                .send(CacheInvalidation::ResourceListChanged(
                    self.backend_name.clone(),
                ))
                .await;
            tracing::info!(
                backend = %self.backend_name,
                "Resource list changed notification received"
            );
        }
    }

    fn on_prompt_list_changed(
        &self,
        _context: NotificationContext<RoleClient>,
    ) -> impl std::future::Future<Output = ()> + Send + '_ {
        async {
            let _ = self
                .invalidation_tx
                .send(CacheInvalidation::PromptListChanged(
                    self.backend_name.clone(),
                ))
                .await;
            tracing::info!(
                backend = %self.backend_name,
                "Prompt list changed notification received"
            );
        }
    }

    fn on_logging_message(
        &self,
        params: LoggingMessageNotificationParam,
        _context: NotificationContext<RoleClient>,
    ) -> impl std::future::Future<Output = ()> + Send + '_ {
        async move {
            match params.level {
                LoggingLevel::Error | LoggingLevel::Critical | LoggingLevel::Alert | LoggingLevel::Emergency => {
                    tracing::error!(
                        backend = %self.backend_name,
                        logger = ?params.logger,
                        "Backend log: {}",
                        params.data
                    );
                }
                LoggingLevel::Warning => {
                    tracing::warn!(
                        backend = %self.backend_name,
                        logger = ?params.logger,
                        "Backend log: {}",
                        params.data
                    );
                }
                _ => {
                    tracing::info!(
                        backend = %self.backend_name,
                        logger = ?params.logger,
                        "Backend log: {}",
                        params.data
                    );
                }
            }
        }
    }
}
