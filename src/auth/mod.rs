pub mod jwks;
pub mod oauth_handlers;
pub mod oauth_middleware;
pub mod oauth_server;
pub mod policy;
pub mod revocation;

use serde::{Deserialize, Serialize};

/// Authenticated user identity extracted from a valid JWT.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthenticatedUser {
    pub subject: String,
    pub email: Option<String>,
    pub scopes: Vec<String>,
    pub roles: Vec<String>,
    /// The raw JWT access token, for forwarding to downstream backends.
    #[serde(skip)]
    pub token: Option<String>,
}
