//! Per-browser state kept on the server: the playground bearer token, and the
//! OAuth login that obtains one (authorization code with PKCE).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use topcoat::Result;
use topcoat::context::{Cx, context};
use topcoat::cookie::{Cookie, Cookies, SameSite, cookies};
use topcoat::router::request::headers;
use topcoat::router::{page, query_params};
use topcoat::view::{View, view};

use super::state;

const COOKIE: &str = "mcp_dashboard_session";
const MAX_SESSIONS: usize = 1000;

#[derive(Default, Clone)]
struct Session {
    token: String,
    /// Bumped by each OAuth login so open views pick up the new token.
    logins: usize,
    pending: Option<PendingLogin>,
}

#[derive(Clone)]
struct PendingLogin {
    state: String,
    verifier: String,
    client_id: String,
    redirect_uri: String,
}

#[derive(Default)]
pub struct Sessions(Mutex<HashMap<String, Session>>);

impl Sessions {
    fn update(&self, id: &str, change: impl FnOnce(&mut Session)) {
        let mut sessions = self.0.lock().unwrap();
        if sessions.len() >= MAX_SESSIONS && !sessions.contains_key(id) {
            sessions.clear();
        }
        change(sessions.entry(id.to_owned()).or_default());
    }

    fn get(&self, id: &str) -> Session {
        self.0.lock().unwrap().get(id).cloned().unwrap_or_default()
    }
}

fn sessions(cx: &Cx) -> &Sessions {
    context::<Arc<Sessions>>(cx)
}

/// The session id, or an empty string for a request without one.
fn id(cx: &Cx) -> String {
    cookies(cx).get(COOKIE).map(|c| c.value().to_owned()).unwrap_or_default()
}

/// Give the browser a session cookie if it has none.
pub fn ensure(cx: &Cx) {
    if id(cx).is_empty() {
        cookies(cx).add(
            Cookie::build((COOKIE, uuid::Uuid::new_v4().to_string()))
                .path("/")
                .http_only(true)
                .same_site(SameSite::Lax)
                .build(),
        );
    }
}

pub fn token(cx: &Cx) -> String {
    sessions(cx).get(&id(cx)).token
}

pub fn logins(cx: &Cx) -> usize {
    sessions(cx).get(&id(cx)).logins
}

pub fn set_token(cx: &Cx, token: String) {
    let id = id(cx);
    if !id.is_empty() {
        sessions(cx).update(&id, |s| s.token = token);
    }
}

fn origin(cx: &Cx) -> String {
    let header = |name| headers(cx).get(name).and_then(|v| v.to_str().ok());
    let scheme = header("x-forwarded-proto").unwrap_or("http");
    format!("{scheme}://{}", header("host").unwrap_or("localhost"))
}

/// Register a public client and send the popup to the gateway's authorize endpoint.
#[page("/dashboard/oauth/start")]
async fn oauth_start(cx: &Cx) -> Result<impl View> {
    ensure(cx);
    let id = id(cx);

    let Some(server) = state(cx).oauth_server.as_ref() else {
        return Ok(view! { oauth_message(color: "red", message: "OAuth is not enabled on this gateway".into()) });
    };

    let redirect_uri = format!("{}/dashboard/oauth/callback", origin(cx));
    let client = server.register_client(
        "Dashboard".into(),
        vec![redirect_uri.clone()],
        Some(vec!["authorization_code".into()]),
        Some(vec!["code".into()]),
        Some("none".into()),
    );
    let verifier = format!("{}{}", uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let login = PendingLogin {
        state: uuid::Uuid::new_v4().to_string(),
        verifier,
        client_id: client.client_id,
        redirect_uri,
    };
    let url = format!(
        "/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&code_challenge={challenge}&code_challenge_method=S256&state={}",
        login.client_id,
        urlencoding::encode(&login.redirect_uri),
        login.state,
    );
    sessions(cx).update(&id, |s| s.pending = Some(login));

    Err(topcoat::router::error::redirect(url).into())
}

#[query_params]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[page("/dashboard/oauth/callback")]
async fn oauth_callback(cx: &Cx) -> Result<impl View> {
    let (color, message) = match finish_login(cx) {
        Ok(()) => ("green", "\u{2713} Logged in! You can close this window.".to_owned()),
        Err(message) => ("red", message),
    };
    Ok(view! { oauth_message(color: color, message: message) })
}

fn finish_login(cx: &Cx) -> std::result::Result<(), String> {
    let query = query_params::<CallbackQuery>(cx).map_err(|e| e.to_string())?;
    if let Some(error) = &query.error {
        return Err(format!("OAuth error: {error}"));
    }
    let code = query.code.as_deref().ok_or("No authorization code received")?;

    let id = id(cx);
    let login = sessions(cx)
        .get(&id)
        .pending
        .filter(|p| Some(p.state.as_str()) == query.state.as_deref())
        .ok_or("Missing PKCE verifier or client ID. Please try again.")?;
    let server = state(cx).oauth_server.as_ref().ok_or("OAuth is not enabled on this gateway")?;
    let tokens = server
        .exchange_code(code, &login.client_id, &login.redirect_uri, &login.verifier)
        .map_err(|e| format!("Token exchange failed: {e}"))?;

    sessions(cx).update(&id, |s| {
        s.token = tokens.access_token;
        s.logins += 1;
        s.pending = None;
    });
    Ok(())
}

#[topcoat::view::component]
async fn oauth_message(cx: &Cx, color: &'static str, message: String) -> Result<impl View> {
    Ok(view! {
        <!DOCTYPE html>
        <html>
            <head><title>"OAuth Callback"</title></head>
            <body><p style=(format!("color:{color}"))>(message)</p></body>
        </html>
    })
}
