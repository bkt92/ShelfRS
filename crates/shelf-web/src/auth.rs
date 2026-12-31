use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};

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

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
        v4 => v4,
    }
}

fn parse_header_ip(headers: &HeaderMap, name: &str) -> Option<IpAddr> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .and_then(|s| s.parse::<IpAddr>().ok())
        .map(normalize_ip)
}

/// Resolves the real client IP while defending against spoofed headers.
/// Only trusts Cloudflare/proxy headers when the direct socket peer matches
/// `config_reverse_proxy_trusted_ips`.
pub fn resolve_client_ip(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> String {
    let trusted_ips = state.config.read().config_reverse_proxy_trusted_ips.clone();
    let trust_cf = state.app_db.ipban_config().trust_cloudflare;
    let peer_ip = peer.map(|p| normalize_ip(p.ip()));

    let peer_trusted = match peer_ip {
        Some(ip) => is_trusted_proxy_source(&ip.to_string(), &trusted_ips),
        None => true,
    };

    if peer_trusted {
        if trust_cf {
            if let Some(ip) = parse_header_ip(headers, "cf-connecting-ip") {
                return ip.to_string();
            }
            if let Some(ip) = parse_header_ip(headers, "true-client-ip") {
                return ip.to_string();
            }
        }
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            let ips: Vec<IpAddr> = xff
                .split(',')
                .filter_map(|s| s.trim().parse::<IpAddr>().ok().map(normalize_ip))
                .collect();
            // Walk right-to-left skipping trusted proxy hops to resist client spoofing.
            if let Some(ip) = ips
                .iter()
                .rev()
                .find(|ip| !is_trusted_proxy_source(&ip.to_string(), &trusted_ips))
                .or_else(|| ips.first())
            {
                return ip.to_string();
            }
        }
        if let Some(ip) = parse_header_ip(headers, "x-real-ip") {
            return ip.to_string();
        }
    }

    peer_ip
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "unknown".into())
}

pub fn format_ban_remaining(secs: i64) -> String {
    let s = secs.max(1);
    let h = s / 3600;
    let m = (s % 3600) / 60;
    if h > 0 && m > 0 {
        format!("{h}h {m}m")
    } else if h > 0 {
        format!("{h}h")
    } else if m > 0 {
        format!("{m}m")
    } else {
        format!("{s}s")
    }
}

pub fn ip_is_whitelisted(ip: &str, whitelist: &str) -> bool {
    !whitelist.trim().is_empty() && is_trusted_proxy_source(ip, whitelist)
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

/// Returns `true` when the request appears to be over HTTPS (forwarded proto,
/// configured HTTPS Public URL, or native TLS cert/key configured).
pub fn is_https_request(state: &AppState, headers: &HeaderMap) -> bool {
    if let Some(proto) = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(',').next().unwrap_or(s).trim())
    {
        if proto.eq_ignore_ascii_case("https") {
            return true;
        }
    }
    if state.app_db.public_url().starts_with("https://") {
        // Only mark cookie Secure when forwarded proto isn't explicitly plain HTTP
        // (allows LAN testing over http://192.168.x.x even when public_url is set).
        let explicit_http = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.split(',').next().unwrap_or(s).trim().eq_ignore_ascii_case("http"))
            .unwrap_or(false);
        if !explicit_http {
            let host = headers
                .get(header::HOST)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let is_local_host = host.starts_with("127.0.0.1")
                || host.starts_with("localhost")
                || host.starts_with("[::1]");
            if !is_local_host {
                return true;
            }
        }
    }
    let cfg = state.config.read();
    let has_cert = cfg.config_certfile.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
    let has_key = cfg.config_keyfile.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
    has_cert && has_key
}

/// Resolve user from HTTP Basic Auth header (records IP Ban failures on bad credentials).
pub fn user_from_basic_auth(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> Option<User> {
    let auth_hdr = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (username, password) = parse_basic_auth(auth_hdr)?;
    let client_ip = resolve_client_ip(state, headers, peer);
    let now_ts = chrono::Utc::now().timestamp();
    let ban_cfg = state.app_db.ipban_config();
    let whitelisted = ip_is_whitelisted(&client_ip, &ban_cfg.whitelist);
    if ban_cfg.enabled && !whitelisted && state.app_db.ipban_check_banned(&client_ip, now_ts).is_some() {
        return None;
    }
    let user = match state.app_db.find_user_by_name(&username).ok().flatten() {
        Some(u) => u,
        None => {
            if ban_cfg.enabled && !whitelisted {
                let _ = state.app_db.ipban_record_failure(&client_ip, &username, &ban_cfg, now_ts);
            }
            return None;
        }
    };
    if user.name.eq_ignore_ascii_case("guest") {
        return if state.config.read().config_anonbrowse == 1 {
            Some(user)
        } else {
            None
        };
    }
    if verify_password_cached(&username, &password, &user.password) {
        state.app_db.ipban_record_success(&client_ip, now_ts);
        Some(user)
    } else {
        tracing::warn!("OPDS Basic Auth failed for user '{}' from {}", username, client_ip);
        if ban_cfg.enabled && !whitelisted {
            let _ = state.app_db.ipban_record_failure(&client_ip, &username, &ban_cfg, now_ts);
        }
        None
    }
}

pub fn current_user(state: &AppState, headers: &HeaderMap, peer: Option<SocketAddr>) -> Option<User> {
    user_from_cookie(state, headers)
        .or_else(|| user_from_reverse_proxy(state, headers, peer))
        .or_else(|| user_from_basic_auth(state, headers, peer))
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
    if let Some(u) = user_from_basic_auth(state, headers, peer) {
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

pub fn set_session_cookie(
    state: &AppState,
    headers: &HeaderMap,
    user_id: i64,
) -> Result<HeaderValue, Response> {
    let (token, payload) = state.sessions.create_token(user_id);
    if let Err(e) = state
        .app_db
        .store_user_session(user_id, &payload.session_key, &payload.random)
    {
        return Err(json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()));
    }
    let secure = if is_https_request(state, headers) { "; Secure" } else { "" };
    let cookie = format!(
        "{}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2678400{secure}",
        state.cookie_name
    );
    HeaderValue::from_str(&cookie)
        .map_err(|_| json_error(StatusCode::INTERNAL_SERVER_ERROR, "Invalid cookie header"))
}

pub fn clear_session_cookie(state: &AppState, headers: &HeaderMap) -> HeaderValue {
    let secure = if is_https_request(state, headers) { "; Secure" } else { "" };
    let cookie = format!(
        "{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}",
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
