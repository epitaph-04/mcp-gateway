use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Form;
use axum::Json;
use rmcp::transport::auth::{AuthorizationMetadata, ClientRegistrationRequest, ClientRegistrationResponse};
use serde::Deserialize;

use super::oauth_server::OAuthServer;

/// GET /.well-known/oauth-protected-resource (RFC 9728)
pub async fn resource_metadata_handler(
    State(server): State<Arc<OAuthServer>>,
) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "resource": server.issuer,
        "authorization_servers": [server.issuer],
        "scopes_supported": server.config.scopes_supported,
        "bearer_methods_supported": ["header"]
    }))
}

/// GET /.well-known/oauth-authorization-server (RFC 8414)
pub async fn metadata_handler(
    State(server): State<Arc<OAuthServer>>,
) -> Json<AuthorizationMetadata> {
    let mut additional_fields = HashMap::new();
    additional_fields.insert(
        "grant_types_supported".to_string(),
        serde_json::json!(["authorization_code", "refresh_token"]),
    );
    additional_fields.insert(
        "token_endpoint_auth_methods_supported".to_string(),
        serde_json::json!(["none"]),
    );
    additional_fields.insert(
        "code_challenge_methods_supported".to_string(),
        serde_json::json!(["S256"]),
    );

    let metadata = AuthorizationMetadata {
        issuer: Some(server.issuer.clone()),
        authorization_endpoint: format!("{}/oauth/authorize", server.issuer),
        token_endpoint: format!("{}/oauth/token", server.issuer),
        registration_endpoint: Some(format!("{}/oauth/register", server.issuer)),
        scopes_supported: Some(server.config.scopes_supported.clone()),
        response_types_supported: Some(vec!["code".to_string()]),
        jwks_uri: None,
        additional_fields,
    };

    Json(metadata)
}

/// POST /oauth/register (RFC 7591)
pub async fn register_handler(
    State(server): State<Arc<OAuthServer>>,
    Json(req): Json<ClientRegistrationRequest>,
) -> Response {
    if req.redirect_uris.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "invalid_client_metadata",
                "error_description": "redirect_uris is required"
            })),
        )
            .into_response();
    }

    let client = server.register_client(
        req.client_name.clone(),
        req.redirect_uris.clone(),
        Some(req.grant_types.clone()),
        Some(req.response_types.clone()),
        Some(req.token_endpoint_auth_method.clone()),
    );

    tracing::info!(
        client_id = %client.client_id,
        client_name = %client.client_name,
        "Registered new OAuth client"
    );

    let resp = ClientRegistrationResponse {
        client_id: client.client_id,
        client_secret: None,
        client_name: Some(client.client_name),
        redirect_uris: client.redirect_uris,
        additional_fields: HashMap::new(),
    };

    (StatusCode::CREATED, Json(resp)).into_response()
}

#[derive(Debug, Deserialize)]
pub struct AuthorizeParams {
    pub client_id: Option<String>,
    pub redirect_uri: Option<String>,
    pub response_type: Option<String>,
    pub scope: Option<String>,
    pub state: Option<String>,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
}

/// GET /oauth/authorize — redirects to upstream OIDC provider
pub async fn authorize_get(
    State(server): State<Arc<OAuthServer>>,
    Query(params): Query<AuthorizeParams>,
) -> Response {
    // Validate required params
    let client_id = match &params.client_id {
        Some(id) => id,
        None => {
            return (
                StatusCode::BAD_REQUEST,
                "Missing required parameter: client_id",
            )
                .into_response();
        }
    };

    let redirect_uri = match &params.redirect_uri {
        Some(uri) => uri,
        None => {
            return (
                StatusCode::BAD_REQUEST,
                "Missing required parameter: redirect_uri",
            )
                .into_response();
        }
    };

    let response_type = params.response_type.as_deref().unwrap_or("");
    if response_type != "code" {
        return (
            StatusCode::BAD_REQUEST,
            "Unsupported response_type. Only 'code' is supported.",
        )
            .into_response();
    }

    let code_challenge = match &params.code_challenge {
        Some(c) => c,
        None => {
            return (StatusCode::BAD_REQUEST, "Missing required parameter: code_challenge")
                .into_response();
        }
    };

    let code_challenge_method = params.code_challenge_method.as_deref().unwrap_or("S256");
    if code_challenge_method != "S256" {
        return (
            StatusCode::BAD_REQUEST,
            "Unsupported code_challenge_method. Only 'S256' is supported.",
        )
            .into_response();
    }

    let scope = params.scope.as_deref().unwrap_or("");
    let state = params.state.as_deref().unwrap_or("");

    // Begin authorization flow → get upstream redirect URL
    tracing::info!(
        client_id = %client_id,
        redirect_uri = %redirect_uri,
        registered_clients = server.client_count(),
        "Authorize request received"
    );
    match server.begin_authorization(client_id, redirect_uri, scope, code_challenge, state) {
        Ok(upstream_url) => Redirect::to(&upstream_url).into_response(),
        Err(e) => {
            tracing::error!(error = %e, client_id = %client_id, "Failed to begin authorization");
            (StatusCode::BAD_REQUEST, e).into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

/// GET /oauth/callback — handles redirect back from upstream OIDC provider
pub async fn callback_handler(
    State(server): State<Arc<OAuthServer>>,
    Query(params): Query<CallbackParams>,
) -> Response {
    // Check for upstream errors
    if let Some(error) = &params.error {
        let description = params.error_description.as_deref().unwrap_or("Unknown error");
        tracing::error!(error = %error, description = %description, "Upstream authorization failed");
        return (
            StatusCode::BAD_REQUEST,
            format!("Upstream authorization failed: {} - {}", error, description),
        )
            .into_response();
    }

    let upstream_code = match &params.code {
        Some(c) => c,
        None => {
            return (StatusCode::BAD_REQUEST, "Missing 'code' parameter from upstream")
                .into_response();
        }
    };

    let gateway_state = match &params.state {
        Some(s) => s,
        None => {
            return (StatusCode::BAD_REQUEST, "Missing 'state' parameter from upstream")
                .into_response();
        }
    };

    // Complete the authorization: exchange upstream code for tokens, create gateway code
    tracing::info!("Callback received from upstream, exchanging code for tokens");
    match server.complete_authorization(gateway_state, upstream_code).await {
        Ok((mcp_redirect_uri, gateway_code, mcp_state)) => {
            tracing::info!(gateway_code = %gateway_code, "Authorization complete, redirecting to MCP client");
            let separator = if mcp_redirect_uri.contains('?') { "&" } else { "?" };
            let mut redirect_url = format!(
                "{}{}code={}",
                mcp_redirect_uri, separator, gateway_code
            );
            if !mcp_state.is_empty() {
                redirect_url.push_str(&format!("&state={}", mcp_state));
            }
            Redirect::to(&redirect_url).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to complete authorization callback");
            (StatusCode::BAD_REQUEST, e).into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct TokenRequest {
    pub grant_type: Option<String>,
    pub code: Option<String>,
    pub redirect_uri: Option<String>,
    pub client_id: Option<String>,
    pub code_verifier: Option<String>,
    pub refresh_token: Option<String>,
}

/// POST /oauth/token — token endpoint
pub async fn token_handler(
    State(server): State<Arc<OAuthServer>>,
    Form(req): Form<TokenRequest>,
) -> Response {
    let grant_type = req.grant_type.as_deref().unwrap_or("");
    tracing::info!(grant_type = %grant_type, "Token request received");

    match grant_type {
        "authorization_code" => {
            let code = match &req.code {
                Some(c) => c.as_str(),
                None => {
                    return token_error("invalid_request", "Missing 'code' parameter");
                }
            };
            let client_id = match &req.client_id {
                Some(c) => c.as_str(),
                None => {
                    return token_error("invalid_request", "Missing 'client_id' parameter");
                }
            };
            let redirect_uri = match &req.redirect_uri {
                Some(u) => u.as_str(),
                None => {
                    return token_error("invalid_request", "Missing 'redirect_uri' parameter");
                }
            };
            let code_verifier = match &req.code_verifier {
                Some(v) => v.as_str(),
                None => {
                    return token_error("invalid_request", "Missing 'code_verifier' parameter");
                }
            };

            match server.exchange_code(code, client_id, redirect_uri, code_verifier) {
                Ok(tokens) => {
                    tracing::info!(client_id = %client_id, "Token exchange successful");
                    let mut resp = serde_json::json!({
                        "access_token": tokens.access_token,
                        "token_type": tokens.token_type,
                    });
                    if let Some(expires_in) = tokens.expires_in {
                        resp["expires_in"] = serde_json::json!(expires_in);
                    }
                    if let Some(ref refresh_token) = tokens.refresh_token {
                        resp["refresh_token"] = serde_json::json!(refresh_token);
                    }
                    if let Some(ref scope) = tokens.scope {
                        resp["scope"] = serde_json::json!(scope);
                    }
                    Json(resp).into_response()
                }
                Err(e) => {
                    tracing::error!(error = %e, client_id = %client_id, "Token exchange failed");
                    token_error("invalid_grant", &e)
                }
            }
        }
        "refresh_token" => {
            let refresh_token = match &req.refresh_token {
                Some(t) => t.as_str(),
                None => {
                    return token_error("invalid_request", "Missing 'refresh_token' parameter");
                }
            };
            let client_id = match &req.client_id {
                Some(c) => c.as_str(),
                None => {
                    return token_error("invalid_request", "Missing 'client_id' parameter");
                }
            };

            match server.proxy_refresh(refresh_token, client_id).await {
                Ok(tokens) => {
                    let mut resp = serde_json::json!({
                        "access_token": tokens.access_token,
                        "token_type": tokens.token_type,
                    });
                    if let Some(expires_in) = tokens.expires_in {
                        resp["expires_in"] = serde_json::json!(expires_in);
                    }
                    if let Some(ref refresh_token) = tokens.refresh_token {
                        resp["refresh_token"] = serde_json::json!(refresh_token);
                    }
                    if let Some(ref scope) = tokens.scope {
                        resp["scope"] = serde_json::json!(scope);
                    }
                    Json(resp).into_response()
                }
                Err(e) => token_error("invalid_grant", &e),
            }
        }
        _ => token_error("unsupported_grant_type", "Only 'authorization_code' and 'refresh_token' are supported"),
    }
}

fn token_error(error: &str, description: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({
            "error": error,
            "error_description": description
        })),
    )
        .into_response()
}
