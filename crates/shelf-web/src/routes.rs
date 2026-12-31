use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

use shelf_auth::verify_password;
use shelf_core::{constants, Pagination};

use crate::auth::{
    clear_session_cookie, current_user, extract_cookie, format_ban_remaining, ip_is_whitelisted,
    json_error, require_api_user, resolve_client_ip, set_session_cookie, MaybeConnectInfo,
};
use crate::state::AppState;

fn peer(ci: MaybeConnectInfo) -> Option<std::net::SocketAddr> {
    ci.0
}

pub async fn health(State(state): State<AppState>) -> Response {
    let app_db_ok = state.app_db.ping().is_ok();
    let calibre_books = state
        .current_calibre_db()
        .and_then(|db| db.count_books().ok());
    Json(serde_json::json!({
        "status": if app_db_ok { "ok" } else { "degraded" },
        "engine": "rust",
        "version": constants::STABLE_VERSION,
        "app_db": app_db_ok,
        "calibre_db_configured": calibre_books.is_some(),
        "book_count": calibre_books,
    }))
    .into_response()
}

pub async fn info(State(state): State<AppState>) -> Response {
    let cfg = state.config.read();
    Json(serde_json::json!({
        "title": cfg.config_calibre_web_title,
        "version": constants::STABLE_VERSION,
        "anon_browse": cfg.config_anonbrowse == 1,
        "uploading": cfg.config_uploading == 1,
        "kobo_sync": cfg.config_kobo_sync,
        "db_configured": cfg.db_configured,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<LoginRequest>,
) -> Response {
    let client_ip = resolve_client_ip(&state, &headers, peer(ci));
    let now_ts = chrono::Utc::now().timestamp();
    let ban_cfg = state.app_db.ipban_config();
    let whitelisted = ip_is_whitelisted(&client_ip, &ban_cfg.whitelist);
    if ban_cfg.enabled && !whitelisted {
        if let Some(rem) = state.app_db.ipban_check_banned(&client_ip, now_ts) {
            let mut resp = json_error(
                StatusCode::FORBIDDEN,
                format!("Your IP ({client_ip}) is temporarily banned. Try again in {}.", format_ban_remaining(rem)),
            );
            if let Ok(v) = HeaderValue::from_str(&rem.to_string()) {
                resp.headers_mut().insert(header::RETRY_AFTER, v);
            }
            return resp;
        }
    }

    let user = match state.app_db.find_user_by_name(&body.username) {
        Ok(Some(u)) if !u.is_anonymous() => u,
        _ => {
            if ban_cfg.enabled && !whitelisted {
                if let Some(until) = state.app_db.ipban_record_failure(&client_ip, &body.username, &ban_cfg, now_ts) {
                    tracing::warn!("IP banned after failed logins: {} (user={})", client_ip, body.username);
                    let rem = (until - now_ts).max(1);
                    return json_error(
                        StatusCode::FORBIDDEN,
                        format!("Too many failed login attempts. IP banned for {}.", format_ban_remaining(rem)),
                    );
                }
            }
            return json_error(StatusCode::UNAUTHORIZED, "Invalid username or password");
        }
    };

    if !verify_password(&body.password, &user.password) {
        if ban_cfg.enabled && !whitelisted {
            if let Some(until) = state.app_db.ipban_record_failure(&client_ip, &body.username, &ban_cfg, now_ts) {
                tracing::warn!("IP banned after failed logins: {} (user={})", client_ip, body.username);
                let rem = (until - now_ts).max(1);
                return json_error(
                    StatusCode::FORBIDDEN,
                    format!("Too many failed login attempts. IP banned for {}.", format_ban_remaining(rem)),
                );
            }
        }
        return json_error(StatusCode::UNAUTHORIZED, "Invalid username or password");
    }

    state.app_db.ipban_record_success(&client_ip, now_ts);

    let cookie = match set_session_cookie(&state, &headers, user.id) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut resp = Json(serde_json::json!({ "user": user })).into_response();
    resp.headers_mut().append(header::SET_COOKIE, cookie);
    resp
}

pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(token) = extract_cookie(&headers, &state.cookie_name) {
        if let Some(payload) = state.sessions.verify_token(token) {
            let _ = state
                .app_db
                .delete_user_session(payload.user_id, &payload.session_key);
        }
    }
    let mut resp = Json(serde_json::json!({ "ok": true })).into_response();
    resp.headers_mut()
        .append(header::SET_COOKIE, clear_session_cookie(&state, &headers));
    resp
}

pub async fn me(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    match require_api_user(&state, &headers, peer(ci)) {
        Ok(u) => Json(serde_json::json!({ "user": u })).into_response(),
        Err(resp) => resp,
    }
}

#[derive(Deserialize)]
pub struct BooksQuery {
    pub page: Option<usize>,
    pub per_page: Option<usize>,
    pub sort: Option<String>,
    pub q: Option<String>,
}

pub async fn list_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(query): Query<BooksQuery>,
) -> Response {
    if let Err(resp) = require_api_user(&state, &headers, peer(ci)) {
        return resp;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let default_per_page = state.config.read().config_books_per_page.max(1) as usize;
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(default_per_page).clamp(1, 200);

    match db.list_books(page, per_page, query.sort.as_deref(), query.q.as_deref()) {
        Ok((books, total)) => {
            let pag = Pagination::new(page, per_page, total);
            Json(serde_json::json!({
                "items": books,
                "page": pag.page,
                "per_page": pag.per_page,
                "total": pag.total_count,
                "pages": pag.pages(),
            }))
            .into_response()
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn get_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, peer(ci)) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    if let Some(lf) = state.app_db.library_filter_for_user(&user, None) {
        if !db.can_see_book(id, &lf) {
            return json_error(StatusCode::NOT_FOUND, "Book not found");
        }
    }
    match db.get_book(id) {
        Ok(Some(book)) => Json(book).into_response(),
        Ok(None) => json_error(StatusCode::NOT_FOUND, "Book not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn list_authors(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(resp) = require_api_user(&state, &headers, peer(ci)) {
        return resp;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_authors() {
        Ok(items) => Json(items).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn list_tags(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(resp) = require_api_user(&state, &headers, peer(ci)) {
        return resp;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_tags() {
        Ok(items) => Json(items).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn list_series(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(resp) = require_api_user(&state, &headers, peer(ci)) {
        return resp;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_series() {
        Ok(items) => Json(items).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn list_shelves(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, peer(ci)) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    match state.app_db.list_shelves_for_user(user.id) {
        Ok(items) => Json(items).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct CreateShelfRequest {
    pub name: String,
    #[serde(default)]
    pub is_public: bool,
}

pub async fn create_shelf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<CreateShelfRequest>,
) -> Response {
    let user = match current_user(&state, &headers, peer(ci)) {
        Some(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Authentication required"),
    };
    let name = body.name.trim();
    if name.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Shelf name cannot be empty");
    }
    if body.is_public && !user.can_edit_shelves() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Public shelf permission required");
    }
    match state.app_db.create_shelf(user.id, name, body.is_public) {
        Ok(shelf) => (StatusCode::CREATED, Json(shelf)).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn get_cover(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(book_id): Path<i64>,
) -> Response {
    if let Err(resp) = require_api_user(&state, &headers, peer(ci)) {
        return resp;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let path = crate::perf_fts::resolve_cover_cached(&state, &db, book_id);
    let etag = tokio::fs::metadata(&path).await.ok().map(|m| {
        let secs = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("\"{}-{secs}\"", m.len())
    });
    if let Some(ref tag) = etag {
        if headers
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            .map(|s| s == tag.as_str())
            .unwrap_or(false)
        {
            return Response::builder()
                .status(StatusCode::NOT_MODIFIED)
                .header(header::ETAG, tag.as_str())
                .header(header::CACHE_CONTROL, "public, max-age=86400")
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response());
        }
    }
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            let mut builder = Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "image/jpeg")
                .header(header::CACHE_CONTROL, "public, max-age=86400");
            if let Some(ref tag) = etag {
                builder = builder.header(header::ETAG, tag.as_str());
            }
            builder
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(_) => json_error(StatusCode::NOT_FOUND, "Cover not found"),
    }
}

/// Build an RFC 5987 / RFC 6266 compliant `Content-Disposition` header value
/// so non-ASCII filenames (Vietnamese, CJK, etc.) never trigger HTTP 500 `InvalidHeaderValue`.
pub fn content_disposition(disposition: &str, filename: &str) -> String {
    let ascii_fallback: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii() && !c.is_ascii_control() && !matches!(c, '"' | '\\') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut encoded = String::with_capacity(filename.len() * 2);
    for b in filename.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("{disposition}; filename=\"{ascii_fallback}\"; filename*=UTF-8''{encoded}")
}

pub async fn download_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, format)): Path<(i64, String)>,
) -> Response {
    let user = match require_api_user(&state, &headers, peer(ci)) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if !user.can_download() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Download permission required");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Some((path, filename)) = db.resolve_book_file(book_id, &format).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Book format not found");
    };
    let mime = shelf_core::mime::mime_for_extension(&format);
    let _ = state.app_db.record_download(book_id, user.id);

    match tokio::fs::read(&path).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(
                header::CONTENT_DISPOSITION,
                content_disposition("attachment", &filename),
            )
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(_) => json_error(StatusCode::NOT_FOUND, "Book file unreadable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_content_disposition_unicode_filename() {
        let v = content_disposition("attachment", "Đàn ông sao hỏa.epub");
        assert!(v.is_ascii(), "header must be pure ASCII: {v}");
        assert!(axum::http::HeaderValue::from_str(&v).is_ok());
        assert!(v.contains("filename*=UTF-8''"));
        assert!(v.contains("%C4%90"));
    }
}
