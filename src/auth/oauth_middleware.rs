use std::sync::Arc;

use axum::extract::Request;
use axum::extract::State;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::AuthenticatedUser;
use super::oauth_server::OAuthServer;
use super::revocation::TokenBlacklist;

/// Shared state for the auth middleware layer.
#[derive(Clone)]
pub struct AuthState {
    pub oauth_server: Arc<OAuthServer>,
    pub token_blacklist: Arc<TokenBlacklist>,
}

/// Bearer token validation middleware for the OAuth proxy server.
pub async fn oauth_bearer_middleware(
    State(state): State<AuthState>,
    mut request: Request,
    next: Next,
) -> Response {
    let token = request
        .headers()
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .map(|t| t.to_string());

    let token = match token {
        Some(t) => t,
        None => {
            return unauthorized_response(&state.oauth_server.issuer);
        }
    };

    // Check token blacklist before JWT validation
    if state.token_blacklist.is_revoked(None, &token) {
        tracing::warn!("Revoked token used");
        return unauthorized_response(&state.oauth_server.issuer);
    }

    match state.oauth_server.validate_jwt(&token) {
        Ok((subject, email, scopes, claims)) => {
            request.extensions_mut().insert(AuthenticatedUser {
                subject,
                email,
                scopes,
                roles: Vec::new(),
                claims,
                token: Some(token),
            });
            next.run(request).await
        }
        Err(e) => {
            tracing::warn!(error = %e, "OAuth JWT validation failed");
            unauthorized_response(&state.oauth_server.issuer)
        }
    }
}

fn unauthorized_response(issuer: &str) -> Response {
    let www_authenticate = format!(
        r#"Bearer resource_metadata="{}/.well-known/oauth-protected-resource""#,
        issuer
    );

    (
        StatusCode::UNAUTHORIZED,
        [(http::header::WWW_AUTHENTICATE, www_authenticate)],
        "Unauthorized",
    )
        .into_response()
}
