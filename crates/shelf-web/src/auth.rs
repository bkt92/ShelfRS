use std::convert::Infallible;
use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde::Serialize;

/// Optional peer socket address extractor compatible with both TCP listeners and unit tests.
#[derive(Debug, Clone, Copy)]
pub struct MaybeConnectInfo(pub Option<SocketAddr>);

impl<S: Send + Sync> FromRequestParts<S> for MaybeConnectInfo {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let addr = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(a)| *a);
        Ok(MaybeConnectInfo(addr))
    }
}

use shelf_auth::{
    is_shared_secret_valid, is_trusted_proxy_source, is_valid_header_name, parse_basic_auth,
    verify_password_cached,
};
use shelf_db::User;

use crate::state::AppState;

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

pub fn json_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(ErrorBody { error: msg.into() })).into_response()
}

pub fn extract_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    for val in headers.get_all(header::COOKIE) {
        let Ok(cookie_hdr) = val.to_str() else {
            continue;
        };
        for pair in cookie_hdr.split(';') {
            let trimmed = pair.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == name {
                    return Some(v.trim());
                }
            }
        }
    }
    None
}

/// Resolve user from reverse proxy header when enabled and trusted.
/// Mirrors `cps/usermanagement.py:load_user_from_reverse_proxy_header`.
pub fn user_from_reverse_proxy(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> Option<User> {
    let cfg = state.config.read().clone();
    if !cfg.config_allow_reverse_proxy_header_login {
        return None;
    }
    let remote_ip = peer.map(|p| p.ip().to_string()).or_else(|| {
        headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .map(String::from)
    })?;
    if !is_trusted_proxy_source(&remote_ip, &cfg.config_reverse_proxy_trusted_ips) {
        return None;
    }
    let login_header = cfg.config_reverse_proxy_login_header_name.as_deref()?;
    if !is_valid_header_name(login_header) {
        return None;
    }
    if cfg.config_reverse_proxy_use_shared_secret {
        let secret_header = cfg.config_reverse_proxy_login_secret_header_name.trim();
        if !is_valid_header_name(secret_header) {
            return None;
        }
        let provided = headers
            .get(secret_header)
            .and_then(|v| v.to_str().ok());
        let expected_enc = cfg.config_reverse_proxy_login_header_secret_e.as_deref()?;
        let expected_bytes = state.fernet.decrypt(expected_enc).ok()?;
        let expected = String::from_utf8(expected_bytes).ok()?;
        if !is_shared_secret_valid(provided, Some(&expected)) {
            return None;
        }
    }
    let username = headers.get(login_header)?.to_str().ok()?.trim();
    if username.is_empty() {
        return None;
    }
    let user = state.app_db.find_user_by_name(username).ok().flatten()?;
    if user.is_anonymous() {
        return None;
    }
    Some(user)
}

/// Resolve user from session cookie (`user_session` table check).
pub fn user_from_cookie(state: &AppState, headers: &HeaderMap) -> Option<User> {
    let token = extract_cookie(headers, &state.cookie_name)?;
    let payload = state.sessions.verify_token(token)?;
    let valid = state
        .app_db
        .check_user_session(payload.user_id, &payload.session_key, &payload.random)
        .ok()?;
    if !valid {
        return None;
    }
    state.app_db.find_user_by_id(payload.user_id).ok().flatten()
}

/// Resolve user from HTTP Basic Auth header.
pub fn user_from_basic_auth(state: &AppState, headers: &HeaderMap) -> Option<User> {
    let auth_hdr = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (username, password) = parse_basic_auth(auth_hdr)?;
    let user = state.app_db.find_user_by_name(&username).ok().flatten()?;
    if user.name.eq_ignore_ascii_case("guest") {
        return if state.config.read().config_anonbrowse == 1 {
            Some(user)
        } else {
            None
        };
    }
    if verify_password_cached(&username, &password, &user.password) {
        Some(user)
    } else {
        tracing::warn!("OPDS Basic Auth failed for user '{}'", username);
        None
    }
}

pub fn current_user(state: &AppState, headers: &HeaderMap, peer: Option<SocketAddr>) -> Option<User> {
    user_from_cookie(state, headers)
        .or_else(|| user_from_reverse_proxy(state, headers, peer))
        .or_else(|| user_from_basic_auth(state, headers))
}

/// Require authenticated user (or Guest if `config_anonbrowse == 1`) for JSON API.
pub fn require_api_user(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> Result<User, Response> {
    if let Some(u) = current_user(state, headers, peer) {
        return Ok(u);
    }
    if state.config.read().config_anonbrowse == 1 {
        if let Ok(Some(anon)) = state.app_db.anonymous_user() {
            return Ok(anon);
        }
    }
    Err(json_error(StatusCode::UNAUTHORIZED, "Authentication required"))
}

/// Require HTTP Basic Auth (or reverse proxy / cookie / Guest) for OPDS routes.
/// Mirrors `cps/usermanagement.py:requires_basic_auth_if_no_ano`.
pub fn require_opds_user(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> Result<User, Response> {
    if let Some(u) = user_from_basic_auth(state, headers) {
        return Ok(u);
    }
    if let Some(u) = user_from_reverse_proxy(state, headers, peer) {
        return Ok(u);
    }
    if let Some(u) = user_from_cookie(state, headers) {
        return Ok(u);
    }
    if state.config.read().config_anonbrowse == 1 {
        if let Ok(Some(anon)) = state.app_db.anonymous_user() {
            return Ok(anon);
        }
    }
    let mut resp = (StatusCode::UNAUTHORIZED, "Authentication required").into_response();
    resp.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"Calibre-Web\""),
    );
    Err(resp)
}

/// Require authenticated user (or Guest if `config_anonbrowse == 1`) for HTML routes.
pub fn require_html_user_or_anon(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
    next: &str,
) -> Result<User, Response> {
    if let Some(u) = current_user(state, headers, peer) {
        return Ok(u);
    }
    if state.config.read().config_anonbrowse == 1 {
        if let Ok(Some(anon)) = state.app_db.anonymous_user() {
            return Ok(anon);
        }
    }
    let encoded_next = next.replace(' ', "%20");
    Err(Redirect::to(&format!("/login?next={encoded_next}")).into_response())
}

pub fn require_html_user(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
    next: &str,
) -> Result<User, Response> {
    if let Some(u) = current_user(state, headers, peer) {
        if !u.is_anonymous() {
            return Ok(u);
        }
    }
    let encoded_next = next.replace(' ', "%20");
    Err(Redirect::to(&format!("/login?next={encoded_next}")).into_response())
}

pub fn set_session_cookie(state: &AppState, user_id: i64) -> Result<HeaderValue, Response> {
    let (token, payload) = state.sessions.create_token(user_id);
    if let Err(e) = state
        .app_db
        .store_user_session(user_id, &payload.session_key, &payload.random)
    {
        return Err(json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()));
    }
    let cookie = format!(
        "{}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2678400",
        state.cookie_name
    );
    HeaderValue::from_str(&cookie)
        .map_err(|_| json_error(StatusCode::INTERNAL_SERVER_ERROR, "Invalid cookie header"))
}

pub fn clear_session_cookie(state: &AppState) -> HeaderValue {
    let cookie = format!(
        "{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0",
        state.cookie_name
    );
    HeaderValue::from_str(&cookie).expect("valid clear cookie header")
}

/// Generate a stateless HMAC-SHA256 CSRF token bound to the caller's session cookie (or `"anon"`).
pub fn csrf_token_for_headers(state: &AppState, headers: &HeaderMap) -> String {
    let binding = extract_cookie(headers, &state.cookie_name).unwrap_or("anon");
    shelf_auth::generate_csrf_token(state.sessions.secret(), binding)
}

/// Validate a CSRF token from form data or `X-CSRFToken` header.
pub fn verify_csrf_token_for_headers(state: &AppState, headers: &HeaderMap, form_token: Option<&str>) -> bool {
    let candidate = form_token
        .filter(|s| !s.is_empty())
        .or_else(|| headers.get("x-csrftoken").and_then(|v| v.to_str().ok()));
    let Some(tok) = candidate else {
        return false;
    };
    let binding = extract_cookie(headers, &state.cookie_name).unwrap_or("anon");
    shelf_auth::verify_csrf_token(state.sessions.secret(), binding, tok)
}
