use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use axum::body::to_bytes;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;

use shelf_auth::hash_password;
use shelf_core::constants;
use shelf_services::{gdrive, https_request, oauth};

use crate::auth::{
    current_user, json_error, require_api_user, require_html_user, set_session_cookie,
    MaybeConnectInfo,
};
use crate::state::AppState;

const GDRIVE_SECRETS_FILE: &str = "client_secrets.json";
const GDRIVE_CREDENTIALS_FILE: &str = "gdrive_credentials";
const MAX_PROXY_BODY: usize = 2 * 1024 * 1024;

/// Covers remaining 29 `cps/kobo.py` routes, 2 `cps/kobo_auth.py` aliases,
/// 5 `cps/gdrive.py` routes, 4 `cps/oauth_bb.py` routes, and `/post`.
pub fn router() -> Router<AppState> {
    Router::new()
        // kobo_auth.py exact routes + aliases
        .route("/generate_auth_token/{user_id}", get(generate_token_get))
        .route("/deleteauthtoken/{user_id}", post(delete_token_post))
        .route("/kobo_auth/deleteauthtoken/{user_id}", post(delete_token_post))
        // Kobo shelf/tag sync
        .route("/kobo/{auth_token}/v1/library/tags", post(kobo_create_tag).delete(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/library/tags/{tag_id}", delete(kobo_delete_tag).put(kobo_update_tag))
        .route("/kobo/{auth_token}/v1/library/tags/{tag_id}/items", post(kobo_tag_add_items))
        .route("/kobo/{auth_token}/v1/library/tags/{tag_id}/items/delete", post(kobo_tag_del_items))
        // Kobo library/store/auth proxy endpoints
        .route("/kobo/{auth_token}/v1/library/{dummy}", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty).delete(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/library/{dummy}/preview", post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/user/loyalty/benefits", get(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/user/loyalty/{dummy}", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/analytics/{dummy}", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/assets", get(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/affiliate", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/auth/refresh", post(kobo_auth_proxy))
        .route("/kobo/{auth_token}/v1/auth/device", post(kobo_auth_proxy))
        .route("/kobo/{auth_token}/v1/products", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/dailydeal", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/deals", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/featured/", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/featured/{dummy}", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/books/external/{dummy}", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/books/series/{dummy}", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/books/{dummy}", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/books/{dummy}/", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/{dummy}/prices", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/{dummy}/recommendations", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/{dummy}/nextread", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        .route("/kobo/{auth_token}/v1/products/{dummy}/reviews", get(kobo_proxy_or_empty).post(kobo_proxy_or_empty))
        // Google Drive routes (cps/gdrive.py exact `/gdrive/*` prefix + legacy aliases)
        .route("/gdrive/authenticate", get(gdrive_authenticate))
        .route("/gdrive/callback", get(gdrive_callback))
        .route("/gdrive/watch/subscribe", get(gdrive_watch_subscribe))
        .route("/gdrive/watch/revoke", get(gdrive_watch_revoke))
        .route("/gdrive/watch/callback", get(gdrive_watch_callback).post(gdrive_watch_callback))
        .route("/authenticate", get(gdrive_authenticate))
        .route("/callback", get(gdrive_callback))
        .route("/watch/subscribe", get(gdrive_watch_subscribe))
        .route("/watch/revoke", get(gdrive_watch_revoke))
        .route("/watch/callback", get(gdrive_watch_callback).post(gdrive_watch_callback))
        // OAuth2 routes (cps/oauth_bb.py)
        .route("/link/github", get(oauth_link_github))
        .route("/unlink/github", get(oauth_unlink_github))
        .route("/link/google", get(oauth_link_google))
        .route("/unlink/google", get(oauth_unlink_google))
        // Custom OAuth2 / OIDC (Authelia, Authentik, Keycloak, etc.)
        .route("/auth/oidc/login", get(oidc_login_start))
        .route("/auth/oidc/callback", get(oidc_callback))
        .route("/link/custom", get(oidc_link_start))
        .route("/unlink/custom", get(oidc_unlink_html))
        .route("/api/v1/auth/oidc/status", get(oidc_user_status))
        .route("/api/v1/auth/oidc/link", delete(oidc_unlink_api))
        .route("/api/v1/admin/oidc", get(admin_get_oidc).put(admin_save_oidc))
        .route("/api/v1/admin/oidc/discover", post(admin_discover_oidc))
        // cw_login post redirect helper
        .route("/post", get(post_login_redirect))
}

fn kobo_store_path(uri_path: &str, query: Option<&str>) -> String {
    // Strip leading `/kobo/<auth_token>` so `/kobo/abc/v1/products` -> `/v1/products`.
    let stripped = uri_path
        .strip_prefix("/kobo/")
        .and_then(|rest| rest.find('/').map(|idx| &rest[idx..]))
        .unwrap_or("/");
    match query.filter(|q| !q.is_empty()) {
        Some(q) => format!("{stripped}?{q}"),
        None => stripped.to_string(),
    }
}

fn is_hop_by_hop(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailers"
            | "transfer-encoding"
            | "upgrade"
            | "content-encoding"
            | "content-length"
            | "host"
    )
}

async fn forward_to_kobo_store(req: Request, auth_fallback: bool) -> Response {
    let method = req.method().clone();
    let path = kobo_store_path(req.uri().path(), req.uri().query());

    if method == Method::GET {
        let target = format!("https://storeapi.kobo.com{path}");
        if let Ok(hv) = HeaderValue::from_str(&target) {
            let mut resp = StatusCode::TEMPORARY_REDIRECT.into_response();
            resp.headers_mut().insert(header::LOCATION, hv);
            return resp;
        }
    }

    let (parts, body) = req.into_parts();
    let body_bytes = to_bytes(body, MAX_PROXY_BODY).await.unwrap_or_default();
    let fwd_headers: Vec<(String, String)> = parts
        .headers
        .iter()
        .filter(|(k, _)| !is_hop_by_hop(k.as_str()))
        .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.to_string(), s.to_string())))
        .collect();

    let method_str = method.to_string();
    let result = tokio::task::spawn_blocking(move || {
        let refs: Vec<(&str, &str)> = fwd_headers
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let payload = if body_bytes.is_empty() {
            None
        } else {
            Some(body_bytes.as_ref())
        };
        https_request(&method_str, "storeapi.kobo.com", &path, &refs, payload)
    })
    .await;

    match result {
        Ok(Ok(upstream)) => {
            let status = StatusCode::from_u16(upstream.status).unwrap_or(StatusCode::BAD_GATEWAY);
            let mut resp = (status, upstream.body).into_response();
            for (k, v) in upstream.headers {
                if is_hop_by_hop(&k) {
                    continue;
                }
                if let (Ok(hn), Ok(hv)) = (
                    HeaderName::from_bytes(k.as_bytes()),
                    HeaderValue::from_str(&v),
                ) {
                    resp.headers_mut().insert(hn, hv);
                }
            }
            resp
        }
        _ => {
            if auth_fallback {
                kobo_local_auth_response()
            } else {
                Json(serde_json::json!({})).into_response()
            }
        }
    }
}

fn kobo_local_auth_response() -> Response {
    let user_key = uuid::Uuid::new_v4().to_string();
    Json(serde_json::json!({
        "AccessToken": user_key,
        "RefreshToken": user_key,
        "TokenType": "Bearer",
        "TrackingId": user_key,
        "UserKey": user_key
    }))
    .into_response()
}

/// Mirror `cps/kobo.py:redirect_or_proxy_request`.
async fn kobo_proxy_or_empty(State(state): State<AppState>, req: Request) -> Response {
    if state.config.read().config_kobo_proxy {
        forward_to_kobo_store(req, false).await
    } else {
        Json(serde_json::json!({})).into_response()
    }
}

async fn kobo_auth_proxy(State(state): State<AppState>, req: Request) -> Response {
    if state.config.read().config_kobo_proxy {
        forward_to_kobo_store(req, true).await
    } else {
        kobo_local_auth_response()
    }
}

async fn post_login_redirect() -> Response {
    Redirect::to("/").into_response()
}

// ---------- Google Drive (cps/gdrive.py) ----------

fn gdrive_secrets_path() -> PathBuf {
    PathBuf::from(GDRIVE_SECRETS_FILE)
}

fn gdrive_credentials_path() -> PathBuf {
    PathBuf::from(GDRIVE_CREDENTIALS_FILE)
}

async fn gdrive_authenticate(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/authenticate") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Admin required");
    }
    match gdrive::load_client_secrets(&gdrive_secrets_path()) {
        Ok(secrets) => Redirect::to(&gdrive::build_gdrive_auth_url(&secrets)).into_response(),
        Err(e) => json_error(StatusCode::PRECONDITION_FAILED, e.to_string()),
    }
}

async fn gdrive_callback(Query(params): Query<HashMap<String, String>>) -> Response {
    let Some(code) = params.get("code").filter(|s| !s.is_empty()).cloned() else {
        return json_error(StatusCode::FORBIDDEN, "Missing authorization code");
    };
    let res = tokio::task::spawn_blocking(move || {
        let secrets = gdrive::load_client_secrets(&gdrive_secrets_path())?;
        let token_json = gdrive::exchange_gdrive_code(&secrets, &code)?;
        std::fs::write(gdrive_credentials_path(), token_json)
            .map_err(|e| shelf_core::CwError::Internal(format!("Failed saving gdrive_credentials: {e}")))?;
        Ok::<(), shelf_core::CwError>(())
    })
    .await;
    if let Ok(Err(e)) = res {
        tracing::error!("Google Drive callback error: {e}");
    }
    Redirect::to("/admin/dbconfig").into_response()
}

async fn gdrive_watch_subscribe(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/watch/subscribe") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Admin required");
    }
    let existing = state.config.read().config_google_drive_watch_changes_response.clone();
    if existing.trim().is_empty() || existing.trim() == "{}" {
        let res = tokio::task::spawn_blocking(|| {
            let secrets = gdrive::load_client_secrets(&gdrive_secrets_path())?;
            let token = gdrive::refresh_gdrive_access_token(&secrets, &gdrive_credentials_path())?;
            let webhook = secrets
                .redirect_uri
                .trim_end_matches('/')
                .replace("/gdrive/callback", "/gdrive/watch/callback");
            let channel_id = uuid::Uuid::new_v4().to_string();
            let exp_ms = (chrono::Utc::now().timestamp() + 604_800) * 1000;
            gdrive::start_watch_channel(&token, &channel_id, &webhook, exp_ms)
        })
        .await;
        match res {
            Ok(Ok(watch_json)) => {
                let mut cfg = state.config.write();
                cfg.config_google_drive_watch_changes_response = watch_json;
                let _ = state.app_db.save_config(&cfg);
            }
            Ok(Err(e)) => {
                tracing::error!("Google Drive watch subscribe failed: {e}");
                return json_error(StatusCode::BAD_GATEWAY, e.to_string());
            }
            Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }
    Redirect::to("/admin/dbconfig").into_response()
}

async fn gdrive_watch_revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/watch/revoke") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Admin required");
    }
    let stored = state.config.read().config_google_drive_watch_changes_response.clone();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&stored) {
        if let (Some(id), Some(res_id)) = (
            v.get("id").and_then(|x| x.as_str()).map(String::from),
            v.get("resourceId").and_then(|x| x.as_str()).map(String::from),
        ) {
            let _ = tokio::task::spawn_blocking(move || {
                let secrets = gdrive::load_client_secrets(&gdrive_secrets_path())?;
                let token = gdrive::refresh_gdrive_access_token(&secrets, &gdrive_credentials_path())?;
                gdrive::stop_watch_channel(&token, &id, &res_id)
            })
            .await;
        }
    }
    {
        let mut cfg = state.config.write();
        cfg.config_google_drive_watch_changes_response = "{}".into();
        let _ = state.app_db.save_config(&cfg);
    }
    Redirect::to("/admin/dbconfig").into_response()
}

async fn gdrive_watch_callback(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let stored = state.config.read().config_google_drive_watch_changes_response.clone();
    if stored.trim().is_empty() || stored.trim() == "{}" {
        return (StatusCode::OK, "").into_response();
    }
    let tok = headers.get("x-goog-channel-token").and_then(|v| v.to_str().ok());
    let cid = headers.get("x-goog-channel-id").and_then(|v| v.to_str().ok());
    let rid = headers.get("x-goog-resource-id").and_then(|v| v.to_str().ok());
    if !gdrive::validate_watch_headers(&stored, tok, cid, rid) {
        return json_error(StatusCode::FORBIDDEN, "Unknown Google Drive channel");
    }
    let res_state = headers
        .get("x-goog-resource-state")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !matches!(res_state, "change" | "changed" | "update") {
        return (StatusCode::OK, "").into_response();
    }
    let Some(dir) = state.config.read().config_calibre_dir.clone() else {
        return (StatusCode::SERVICE_UNAVAILABLE, "Calibre dir not configured").into_response();
    };
    let db_path = PathBuf::from(&dir).join("metadata.db");
    let sync = tokio::task::spawn_blocking(move || {
        let secrets = gdrive::load_client_secrets(&gdrive_secrets_path())?;
        let token = gdrive::refresh_gdrive_access_token(&secrets, &gdrive_credentials_path())?;
        gdrive::sync_metadata_db_from_drive(&token, &db_path)
    })
    .await;
    match sync {
        Ok(Ok(true)) => {
            if let Ok(reloaded) = shelf_db::CalibreDb::open(&dir) {
                *state.calibre_db.write() = Some(reloaded);
            }
            (StatusCode::OK, "").into_response()
        }
        Ok(Ok(false)) => (StatusCode::OK, "").into_response(),
        _ => (StatusCode::SERVICE_UNAVAILABLE, "Google Drive sync failed").into_response(),
    }
}

// ---------- OAuth2 (cps/oauth_bb.py) ----------

fn request_base_url(headers: &HeaderMap) -> String {
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(',').next().unwrap_or(s).trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("localhost:8083");
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(',').next().unwrap_or(s).trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("http");
    format!("{proto}://{host}")
}

// ---------- Custom OAuth2 / OIDC (Authelia, Authentik, Keycloak, etc.) ----------

const OIDC_CONFIG_KEY: &str = "custom_oauth_config";
const OIDC_PROVIDER_NAME: &str = "custom";

struct OidcPendingState {
    redirect_uri: String,
    code_verifier: Option<String>,
    next: String,
    link_user_id: Option<i64>,
    created_at: Instant,
}

fn oidc_pending_states() -> &'static Mutex<HashMap<String, OidcPendingState>> {
    static MAP: OnceLock<Mutex<HashMap<String, OidcPendingState>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn load_oidc_config(state: &AppState) -> oauth::OidcProviderConfig {
    state
        .app_db
        .get_extra_setting(OIDC_CONFIG_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_oidc_config(state: &AppState, cfg: &oauth::OidcProviderConfig) -> Result<(), String> {
    let json = serde_json::to_string(cfg).map_err(|e| e.to_string())?;
    state
        .app_db
        .set_extra_setting(OIDC_CONFIG_KEY, &json)
        .map_err(|e| e.to_string())
}

fn effective_redirect_uri(headers: &HeaderMap, cfg: &oauth::OidcProviderConfig) -> String {
    let ov = cfg.redirect_uri_override.trim();
    if !ov.is_empty() {
        return ov.to_string();
    }
    format!("{}/auth/oidc/callback", request_base_url(headers))
}

fn safe_next_path(raw: Option<&str>) -> String {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return "/".into();
    };
    if s.starts_with('/') && !s.starts_with("//") && !s.contains('\\') {
        s.to_string()
    } else {
        "/".into()
    }
}

fn random_token_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::RngCore::fill_bytes(&mut rand::rng(), &mut buf);
    hex::encode(buf)
}

fn require_admin_api(state: &AppState, headers: &HeaderMap, ci: MaybeConnectInfo) -> Result<shelf_db::User, Response> {
    let u = require_api_user(state, headers, ci.0)?;
    if !u.is_admin() {
        return Err(json_error(StatusCode::FORBIDDEN, "Admin permission required"));
    }
    Ok(u)
}

fn oidc_config_json(cfg: &oauth::OidcProviderConfig, callback_url: &str) -> serde_json::Value {
    serde_json::json!({
        "enabled": cfg.enabled,
        "provider_name": cfg.provider_name,
        "issuer_url": cfg.issuer_url,
        "authorization_url": cfg.authorization_url,
        "token_url": cfg.token_url,
        "userinfo_url": cfg.userinfo_url,
        "client_id": cfg.client_id,
        "has_client_secret": !cfg.client_secret_enc.is_empty(),
        "redirect_uri_override": cfg.redirect_uri_override,
        "callback_url": callback_url,
        "scopes": cfg.scopes,
        "username_claim": cfg.username_claim,
        "email_claim": cfg.email_claim,
        "groups_claim": cfg.groups_claim,
        "admin_group": cfg.admin_group,
        "allowed_group": cfg.allowed_group,
        "auto_create_user": cfg.auto_create_user,
        "use_pkce": cfg.use_pkce,
        "token_auth_method": cfg.token_auth_method,
        "hide_password_login": cfg.hide_password_login,
    })
}

fn start_oidc_flow(
    state: &AppState,
    headers: &HeaderMap,
    next: String,
    link_user_id: Option<i64>,
) -> Response {
    let cfg = load_oidc_config(state);
    if !cfg.enabled {
        return Redirect::to("/login?error=oauth_disabled").into_response();
    }
    if cfg.client_id.trim().is_empty() || cfg.authorization_url.trim().is_empty() || cfg.token_url.trim().is_empty() {
        return Redirect::to("/login?error=oauth_config").into_response();
    }
    let redirect_uri = effective_redirect_uri(headers, &cfg);
    let state_tok = random_token_hex(24);
    let (code_verifier, code_challenge) = if cfg.use_pkce {
        let v = random_token_hex(32);
        let c = oauth::pkce_s256_challenge(&v);
        (Some(v), Some(c))
    } else {
        (None, None)
    };
    let auth_url = match oauth::build_oidc_authorize_url(
        &cfg,
        &redirect_uri,
        &state_tok,
        code_challenge.as_deref(),
    ) {
        Ok(u) => u,
        Err(e) => {
            tracing::error!("OIDC authorize URL error: {e}");
            return Redirect::to("/login?error=oauth_config").into_response();
        }
    };
    if let Ok(mut map) = oidc_pending_states().lock() {
        map.retain(|_, v| v.created_at.elapsed().as_secs() < 600);
        map.insert(
            state_tok,
            OidcPendingState {
                redirect_uri,
                code_verifier,
                next,
                link_user_id,
                created_at: Instant::now(),
            },
        );
    }
    Redirect::to(&auth_url).into_response()
}

async fn oidc_login_start(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let next = safe_next_path(params.get("next").map(String::as_str));
    start_oidc_flow(&state, &headers, next, None)
}

async fn oidc_link_start(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/me") {
        Ok(u) => u,
        Err(r) => return r,
    };
    start_oidc_flow(&state, &headers, "/me?oauth=linked".into(), Some(user.id))
}

async fn oidc_unlink_html(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/me") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Ok(pid) = state.app_db.ensure_oauth_provider_row(OIDC_PROVIDER_NAME) {
        let _ = state.app_db.unlink_oauth_provider(pid, user.id);
    }
    Redirect::to("/me").into_response()
}

async fn oidc_user_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let cfg = load_oidc_config(&state);
    let linked = if user.is_anonymous() {
        false
    } else {
        state
            .app_db
            .ensure_oauth_provider_row(OIDC_PROVIDER_NAME)
            .ok()
            .and_then(|pid| state.app_db.is_oauth_linked(pid, user.id).ok())
            .unwrap_or(false)
    };
    Json(serde_json::json!({
        "enabled": cfg.enabled,
        "provider_name": cfg.provider_name,
        "linked": linked,
    }))
    .into_response()
}

async fn oidc_unlink_api(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return json_error(StatusCode::UNAUTHORIZED, "Authentication required");
    }
    if let Ok(pid) = state.app_db.ensure_oauth_provider_row(OIDC_PROVIDER_NAME) {
        let _ = state.app_db.unlink_oauth_provider(pid, user.id);
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn oidc_callback(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if let Some(err) = params.get("error").filter(|s| !s.is_empty()) {
        tracing::warn!(
            "OIDC callback error: {err} ({})",
            params.get("error_description").map(String::as_str).unwrap_or("")
        );
        return Redirect::to("/login?error=oauth").into_response();
    }
    let Some(code) = params.get("code").filter(|s| !s.is_empty()).cloned() else {
        return Redirect::to("/login?error=oauth").into_response();
    };
    let Some(st_key) = params.get("state").filter(|s| !s.is_empty()) else {
        return Redirect::to("/login?error=oauth_state").into_response();
    };
    let pending = oidc_pending_states()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(st_key));
    let Some(pending) = pending.filter(|p| p.created_at.elapsed().as_secs() < 600) else {
        return Redirect::to("/login?error=oauth_state").into_response();
    };

    let cfg = load_oidc_config(&state);
    if !cfg.enabled {
        return Redirect::to("/login?error=oauth_disabled").into_response();
    }
    let client_secret = if cfg.client_secret_enc.is_empty() {
        String::new()
    } else {
        match state.fernet.decrypt(&cfg.client_secret_enc) {
            Ok(b) => String::from_utf8(b).unwrap_or_default(),
            Err(e) => {
                tracing::error!("Failed decrypting OIDC client secret: {e}");
                return Redirect::to("/login?error=oauth_config").into_response();
            }
        }
    };

    let cfg_clone = cfg.clone();
    let redir = pending.redirect_uri.clone();
    let verifier = pending.code_verifier.clone();
    let exchanged = tokio::task::spawn_blocking(move || {
        oauth::exchange_oidc_code(
            &cfg_clone,
            &client_secret,
            &code,
            &redir,
            verifier.as_deref(),
        )
    })
    .await;

    let user_info = match exchanged {
        Ok(Ok(info)) => info,
        Ok(Err(e)) => {
            tracing::error!("OIDC code exchange failed: {e}");
            return Redirect::to("/login?error=oauth").into_response();
        }
        Err(e) => {
            tracing::error!("OIDC task join failed: {e}");
            return Redirect::to("/login?error=oauth").into_response();
        }
    };

    let allowed_group = cfg.allowed_group.trim();
    if !allowed_group.is_empty()
        && !user_info
            .groups
            .iter()
            .any(|g| g.eq_ignore_ascii_case(allowed_group))
    {
        tracing::warn!(
            "OIDC user '{}' denied: not in required group '{allowed_group}'",
            user_info.username
        );
        return Redirect::to("/login?error=oauth_group").into_response();
    }

    let is_admin_group = {
        let ag = cfg.admin_group.trim();
        !ag.is_empty() && user_info.groups.iter().any(|g| g.eq_ignore_ascii_case(ag))
    };

    let provider_id = match state.app_db.ensure_oauth_provider_row(OIDC_PROVIDER_NAME) {
        Ok(id) => id,
        Err(e) => {
            tracing::error!("Failed ensuring oauthProvider row: {e}");
            return Redirect::to("/login?error=oauth").into_response();
        }
    };

    // Explicit link request from logged-in user profile
    if let Some(link_uid) = pending.link_user_id {
        if let Ok(Some(existing)) = state
            .app_db
            .find_user_by_oauth(provider_id, &user_info.provider_user_id)
        {
            if existing.id != link_uid {
                return Redirect::to("/me?oauth=conflict").into_response();
            }
        }
        let _ = state.app_db.upsert_oauth_link(
            provider_id,
            &user_info.provider_user_id,
            link_uid,
            &user_info.token_json,
        );
        return Redirect::to(&pending.next).into_response();
    }

    // 1. Existing linked user
    let target_user = if let Ok(Some(existing)) = state
        .app_db
        .find_user_by_oauth(provider_id, &user_info.provider_user_id)
    {
        if existing.is_anonymous() {
            return Redirect::to("/login?error=oauth_unlinked").into_response();
        }
        if is_admin_group && !existing.is_admin() {
            let _ = state
                .app_db
                .update_user_role(existing.id, existing.role | constants::ROLE_ADMIN);
        }
        Some(existing)
    } else {
        // 2. Auto-match existing local user by username or verified email
        let matched = state
            .app_db
            .find_user_by_name(&user_info.username)
            .ok()
            .flatten()
            .filter(|u| !u.is_anonymous())
            .or_else(|| {
                if user_info.email_verified && !user_info.email.is_empty() {
                    state
                        .app_db
                        .find_user_by_email(&user_info.email)
                        .ok()
                        .flatten()
                        .filter(|u| !u.is_anonymous())
                } else {
                    None
                }
            });

        if let Some(existing) = matched {
            let _ = state.app_db.upsert_oauth_link(
                provider_id,
                &user_info.provider_user_id,
                existing.id,
                &user_info.token_json,
            );
            if is_admin_group && !existing.is_admin() {
                let _ = state
                    .app_db
                    .update_user_role(existing.id, existing.role | constants::ROLE_ADMIN);
            }
            Some(existing)
        } else if cfg.auto_create_user {
            // 3. Auto-provision new local user
            let mut desired = user_info
                .username
                .chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '@'))
                .collect::<String>();
            if desired.is_empty() {
                desired = format!("sso_{}", &random_token_hex(4));
            }
            if state
                .app_db
                .find_user_by_name(&desired)
                .ok()
                .flatten()
                .is_some()
            {
                desired = format!("{desired}_{}", &random_token_hex(3));
            }
            let app_cfg = state.config.read().clone();
            let mut role = app_cfg.config_default_role & !constants::ROLE_ANONYMOUS;
            if is_admin_group {
                role |= constants::ROLE_ADMIN;
            }
            let random_pw = random_token_hex(24);
            let pw_hash = match hash_password(&random_pw) {
                Ok(h) => h,
                Err(_) => return Redirect::to("/login?error=oauth").into_response(),
            };
            let email = if user_info.email.is_empty() {
                format!("{desired}@oidc.local")
            } else {
                user_info.email.clone()
            };
            match state.app_db.create_user(
                &desired,
                &email,
                &pw_hash,
                role,
                &app_cfg.config_default_locale,
                &app_cfg.config_default_language,
                constants::SIDEBAR_RECENT
                    | constants::SIDEBAR_AUTHOR
                    | constants::SIDEBAR_SERIES
                    | constants::SIDEBAR_CATEGORY
                    | constants::SIDEBAR_LANGUAGE
                    | constants::SIDEBAR_PUBLISHER
                    | constants::SIDEBAR_RATING
                    | constants::SIDEBAR_FORMAT,
            ) {
                Ok(uid) => {
                    let _ = state.app_db.upsert_oauth_link(
                        provider_id,
                        &user_info.provider_user_id,
                        uid,
                        &user_info.token_json,
                    );
                    state.app_db.find_user_by_id(uid).ok().flatten()
                }
                Err(e) => {
                    tracing::error!("Failed creating OIDC user '{desired}': {e}");
                    return Redirect::to("/login?error=oauth").into_response();
                }
            }
        } else {
            None
        }
    };

    let Some(user) = target_user else {
        return Redirect::to("/login?error=oauth_unlinked").into_response();
    };

    let cookie = match set_session_cookie(&state, user.id) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut resp = Redirect::to(&pending.next).into_response();
    resp.headers_mut().insert(header::SET_COOKIE, cookie);
    resp
}

async fn admin_get_oidc(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) {
        return r;
    }
    let cfg = load_oidc_config(&state);
    let cb = format!("{}/auth/oidc/callback", request_base_url(&headers));
    Json(oidc_config_json(&cfg, &cb)).into_response()
}

async fn admin_save_oidc(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<serde_json::Value>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) {
        return r;
    }
    let mut cfg = load_oidc_config(&state);
    let str_f = |k: &str| body.get(k).and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let bool_f = |k: &str| body.get(k).and_then(|v| v.as_bool());

    if let Some(v) = bool_f("enabled") { cfg.enabled = v; }
    if let Some(v) = str_f("provider_name") {
        cfg.provider_name = if v.is_empty() { "Authelia".into() } else { v };
    }
    if let Some(v) = str_f("issuer_url") { cfg.issuer_url = v; }
    if let Some(v) = str_f("authorization_url") { cfg.authorization_url = v; }
    if let Some(v) = str_f("token_url") { cfg.token_url = v; }
    if let Some(v) = str_f("userinfo_url") { cfg.userinfo_url = v; }
    if let Some(v) = str_f("client_id") { cfg.client_id = v; }
    if let Some(v) = str_f("redirect_uri_override") { cfg.redirect_uri_override = v; }
    if let Some(v) = str_f("scopes") {
        cfg.scopes = if v.is_empty() { "openid profile email groups".into() } else { v };
    }
    if let Some(v) = str_f("username_claim") {
        cfg.username_claim = if v.is_empty() { "preferred_username".into() } else { v };
    }
    if let Some(v) = str_f("email_claim") {
        cfg.email_claim = if v.is_empty() { "email".into() } else { v };
    }
    if let Some(v) = str_f("groups_claim") {
        cfg.groups_claim = if v.is_empty() { "groups".into() } else { v };
    }
    if let Some(v) = str_f("admin_group") { cfg.admin_group = v; }
    if let Some(v) = str_f("allowed_group") { cfg.allowed_group = v; }
    if let Some(v) = bool_f("auto_create_user") { cfg.auto_create_user = v; }
    if let Some(v) = bool_f("use_pkce") { cfg.use_pkce = v; }
    if let Some(v) = str_f("token_auth_method") {
        cfg.token_auth_method = if v.eq_ignore_ascii_case("client_secret_post") {
            "client_secret_post".into()
        } else {
            "client_secret_basic".into()
        };
    }
    if let Some(v) = bool_f("hide_password_login") { cfg.hide_password_login = v; }
    if let Some(secret) = str_f("client_secret").filter(|s| !s.is_empty()) {
        match state.fernet.encrypt(secret.as_bytes()) {
            Ok(enc) => cfg.client_secret_enc = enc,
            Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }
    if bool_f("clear_client_secret") == Some(true) {
        cfg.client_secret_enc.clear();
    }

    if let Err(e) = save_oidc_config(&state, &cfg) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let cb = format!("{}/auth/oidc/callback", request_base_url(&headers));
    Json(serde_json::json!({ "ok": true, "config": oidc_config_json(&cfg, &cb) })).into_response()
}

#[derive(Deserialize)]
struct DiscoverReq {
    issuer_url: String,
}

async fn admin_discover_oidc(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<DiscoverReq>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) {
        return r;
    }
    let issuer = body.issuer_url;
    let res = tokio::task::spawn_blocking(move || oauth::discover_oidc(&issuer)).await;
    match res {
        Ok(Ok(disc)) => Json(disc).into_response(),
        Ok(Err(e)) => json_error(StatusCode::BAD_GATEWAY, e.to_string()),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn oauth_link_provider(
    state: AppState,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    params: HashMap<String, String>,
    provider_name: &'static str,
) -> Response {
    if state.config.read().config_login_type != constants::LOGIN_OAUTH {
        return json_error(StatusCode::NOT_FOUND, "OAuth login is not enabled");
    }
    let Some((provider_id, client_id, client_secret, active)) = state
        .app_db
        .get_oauth_provider(provider_name)
        .ok()
        .flatten()
    else {
        return json_error(StatusCode::NOT_FOUND, "OAuth provider not found");
    };
    if !active || client_id.trim().is_empty() || client_secret.trim().is_empty() {
        return json_error(
            StatusCode::PRECONDITION_FAILED,
            format!("OAuth provider '{provider_name}' is not configured"),
        );
    }

    let redirect_uri = format!("{}/link/{provider_name}", request_base_url(&headers));
    let Some(code) = params.get("code").filter(|s| !s.is_empty()).cloned() else {
        let state_tok = uuid::Uuid::new_v4().to_string();
        let auth_url = if provider_name == "github" {
            oauth::build_github_authorize_url(&client_id, &redirect_uri, &state_tok)
        } else {
            oauth::build_google_authorize_url(&client_id, &redirect_uri, &state_tok)
        };
        return Redirect::to(&auth_url).into_response();
    };

    let info = tokio::task::spawn_blocking(move || {
        if provider_name == "github" {
            oauth::exchange_github_code(&client_id, &client_secret, &code, &redirect_uri)
        } else {
            oauth::exchange_google_code(&client_id, &client_secret, &code, &redirect_uri)
        }
    })
    .await;

    let Ok(Ok(user_info)) = info else {
        return Redirect::to("/login?error=oauth").into_response();
    };

    let caller = current_user(&state, &headers, ci.0).filter(|u| !u.is_anonymous());
    if let Ok(Some(existing)) = state
        .app_db
        .find_user_by_oauth(provider_id, &user_info.provider_user_id)
    {
        if let Some(ref c) = caller {
            if c.id != existing.id {
                return json_error(
                    StatusCode::CONFLICT,
                    format!("This {provider_name} account is already linked to a different user"),
                );
            }
        }
        let cookie = match set_session_cookie(&state, existing.id) {
            Ok(c) => c,
            Err(r) => return r,
        };
        let mut resp = Redirect::to("/").into_response();
        resp.headers_mut().insert(header::SET_COOKIE, cookie);
        return resp;
    }

    if let Some(c) = caller {
        let _ = state.app_db.upsert_oauth_link(
            provider_id,
            &user_info.provider_user_id,
            c.id,
            &user_info.token_json,
        );
        return Redirect::to("/me").into_response();
    }

    Redirect::to("/login?error=oauth_unlinked").into_response()
}

async fn oauth_unlink_provider(
    state: AppState,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    provider_name: &'static str,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/me") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Ok(Some((provider_id, _, _, _))) = state.app_db.get_oauth_provider(provider_name) {
        let _ = state.app_db.unlink_oauth_provider(provider_id, user.id);
    }
    Redirect::to("/me").into_response()
}

async fn oauth_link_github(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    oauth_link_provider(state, headers, ci, params, "github").await
}

async fn oauth_unlink_github(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    oauth_unlink_provider(state, headers, ci, "github").await
}

async fn oauth_link_google(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    oauth_link_provider(state, headers, ci, params, "google").await
}

async fn oauth_unlink_google(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    oauth_unlink_provider(state, headers, ci, "google").await
}

// ---------- Kobo Auth & Tag CRUD ----------

async fn generate_token_get(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(user_id): Path<i64>,
) -> Response {
    let caller = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if caller.id != user_id && !caller.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Forbidden");
    }
    let mut raw = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::rng(), &mut raw);
    let candidate = hex::encode(raw);
    match state.app_db.get_or_create_kobo_token(user_id, &candidate) {
        Ok(token) => Json(serde_json::json!({ "token": token, "api_endpoint": format!("/kobo/{token}") })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn delete_token_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(user_id): Path<i64>,
) -> Response {
    let caller = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if caller.id != user_id && !caller.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Forbidden");
    }
    let _ = state.app_db.delete_kobo_token(user_id);
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn kobo_create_tag(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let Some(user) = state.app_db.find_user_by_kobo_token(&token).ok().flatten() else {
        return json_error(StatusCode::UNAUTHORIZED, "Invalid Kobo token");
    };
    let name = body.get("Name").and_then(|v| v.as_str()).unwrap_or("New Shelf");
    match state.app_db.create_shelf(user.id, name, false) {
        Ok(s) => (StatusCode::CREATED, Json(serde_json::json!({ "Id": s.uuid, "Name": s.name }))).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn kobo_update_tag(
    State(state): State<AppState>,
    Path((token, tag_id)): Path<(String, String)>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let Some(user) = state.app_db.find_user_by_kobo_token(&token).ok().flatten() else {
        return json_error(StatusCode::UNAUTHORIZED, "Invalid Kobo token");
    };
    if let Some(shelf) = state.app_db.list_shelves_for_user(user.id).unwrap_or_default().into_iter().find(|s| s.uuid == tag_id) {
        let name = body.get("Name").and_then(|v| v.as_str()).unwrap_or(&shelf.name);
        let _ = state.app_db.update_shelf(shelf.id, name, shelf.is_public, shelf.kobo_sync);
    }
    Json(serde_json::json!({})).into_response()
}

async fn kobo_delete_tag(
    State(state): State<AppState>,
    Path((token, tag_id)): Path<(String, String)>,
) -> Response {
    let Some(user) = state.app_db.find_user_by_kobo_token(&token).ok().flatten() else {
        return json_error(StatusCode::UNAUTHORIZED, "Invalid Kobo token");
    };
    if let Some(shelf) = state.app_db.list_shelves_for_user(user.id).unwrap_or_default().into_iter().find(|s| s.uuid == tag_id) {
        let _ = state.app_db.delete_shelf(shelf.id, user.id);
    }
    Json(serde_json::json!({})).into_response()
}

async fn kobo_tag_add_items(
    State(state): State<AppState>,
    Path((token, tag_id)): Path<(String, String)>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let Some(user) = state.app_db.find_user_by_kobo_token(&token).ok().flatten() else {
        return json_error(StatusCode::UNAUTHORIZED, "Invalid Kobo token");
    };
    if let (Some(shelf), Some(db)) = (
        state.app_db.list_shelves_for_user(user.id).unwrap_or_default().into_iter().find(|s| s.uuid == tag_id),
        state.current_calibre_db(),
    ) {
        if let Some(items) = body.get("Items").and_then(|v| v.as_array()) {
            for item in items {
                if let Some(uuid) = item.get("RevisionId").and_then(|v| v.as_str()) {
                    if let Ok(Some(book)) = db.get_book_by_uuid(uuid) {
                        let _ = state.app_db.add_book_to_shelf(shelf.id, book.id);
                    }
                }
            }
        }
    }
    StatusCode::CREATED.into_response()
}

async fn kobo_tag_del_items(
    State(state): State<AppState>,
    Path((token, tag_id)): Path<(String, String)>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let Some(user) = state.app_db.find_user_by_kobo_token(&token).ok().flatten() else {
        return json_error(StatusCode::UNAUTHORIZED, "Invalid Kobo token");
    };
    if let (Some(shelf), Some(db)) = (
        state.app_db.list_shelves_for_user(user.id).unwrap_or_default().into_iter().find(|s| s.uuid == tag_id),
        state.current_calibre_db(),
    ) {
        if let Some(items) = body.get("Items").and_then(|v| v.as_array()) {
            for item in items {
                if let Some(uuid) = item.get("RevisionId").and_then(|v| v.as_str()) {
                    if let Ok(Some(book)) = db.get_book_by_uuid(uuid) {
                        let _ = state.app_db.remove_book_from_shelf(shelf.id, book.id);
                    }
                }
            }
        }
    }
    StatusCode::OK.into_response()
}
