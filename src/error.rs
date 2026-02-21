use rmcp::model::ErrorCode;

#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    #[error("Backend not found: {0}")]
    BackendNotFound(String),

    #[error("Backend unhealthy: {0}")]
    BackendUnhealthy(String),

    #[error("Invalid namespaced name: {0}")]
    InvalidNamespacedName(String),

    #[error("Rate limited: {0}")]
    RateLimited(String),

    #[error("Authentication required")]
    AuthRequired,

    #[error("Forbidden: {0}")]
    Forbidden(String),

    #[error("Backend error: {0}")]
    BackendServiceError(#[from] rmcp::ServiceError),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl From<GatewayError> for rmcp::ErrorData {
    fn from(err: GatewayError) -> Self {
        match &err {
            GatewayError::BackendNotFound(_) => {
                rmcp::ErrorData::new(ErrorCode::METHOD_NOT_FOUND, err.to_string(), None)
            }
            GatewayError::BackendUnhealthy(_) => {
                rmcp::ErrorData::new(ErrorCode::INTERNAL_ERROR, err.to_string(), None)
            }
            GatewayError::InvalidNamespacedName(_) => {
                rmcp::ErrorData::invalid_params(err.to_string(), None)
            }
            GatewayError::RateLimited(_) => {
                rmcp::ErrorData::new(ErrorCode::INTERNAL_ERROR, err.to_string(), None)
            }
            GatewayError::AuthRequired => {
                rmcp::ErrorData::new(ErrorCode::INVALID_REQUEST, err.to_string(), None)
            }
            GatewayError::Forbidden(_) => {
                rmcp::ErrorData::new(ErrorCode::INVALID_REQUEST, err.to_string(), None)
            }
            GatewayError::BackendServiceError(_) => {
                rmcp::ErrorData::new(ErrorCode::INTERNAL_ERROR, err.to_string(), None)
            }
            GatewayError::Internal(_) => {
                rmcp::ErrorData::new(ErrorCode::INTERNAL_ERROR, err.to_string(), None)
            }
        }
    }
}
