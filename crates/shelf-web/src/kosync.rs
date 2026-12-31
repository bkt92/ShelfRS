use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;

use shelf_services::md5_hex;

use crate::auth::{json_error, require_api_user, MaybeConnectInfo};
use crate::state::AppState;

/// Native Rust port of `koreader-sync-server` (`app/controllers/1/syncs_controller.lua`).
/// Uses `app.db` (`kosync_user` & `kosync_progress`) — zero Redis/Docker required.
/// Mounted at both root (default KOReader custom sync server URL) and `/kosync/*`.
pub fn router() -> Router<AppState> {
    Router::new()
        // Root routes (1:1 with koreader-sync-server)
        .route("/healthcheck", get(healthcheck))
        .route("/users/create", post(create_user))
        .route("/users/auth", get(auth_user))
        .route("/users/me", delete(delete_user))
        .route("/users/password", put(update_password))
        .route("/syncs/progress", put(update_progress))
        .route("/syncs/progress/{document}", get(get_progress))
        // `/kosync` prefix aliases
        .route("/kosync/healthcheck", get(healthcheck))
        .route("/kosync/users/create", post(create_user))
        .route("/kosync/users/auth", get(auth_user))
        .route("/kosync/users/me", delete(delete_user))
        .route("/kosync/users/password", put(update_password))
        .route("/kosync/syncs/progress", put(update_progress))
        .route("/kosync/syncs/progress/{document}", get(get_progress))
        // Calibre-Web UI integration endpoints
        .route("/api/v1/kosync/me", get(ui_kosync_me).delete(ui_kosync_delete))
        .route("/api/v1/kosync/setup", post(ui_kosync_setup))
        .route("/api/v1/kosync/devices", post(ui_kosync_add_device))
        .route("/api/v1/kosync/devices/{id}", axum::routing::patch(ui_kosync_rename_device).delete(ui_kosync_revoke_device))
        .route("/api/v1/kosync/send-to-device", post(ui_kosync_create_send_shelf))
        .route("/api/v1/kosync/link", post(ui_kosync_link_document))
        .route("/api/v1/kosync/link/{document}", delete(ui_kosync_unlink_document))
        .route("/api/v1/kosync/progress/unlinked", delete(ui_kosync_clear_unlinked))
        .route("/api/v1/kosync/progress/{document}", delete(ui_kosync_delete_progress))
}

fn kosync_error(status: StatusCode, code: u16, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({ "code": code, "message": message })),
    )
        .into_response()
}

fn is_valid_field(s: &str) -> bool {
    !s.is_empty()
}

fn is_valid_key_field(s: &str) -> bool {
    !s.is_empty() && !s.contains(':')
}

fn is_servable_document(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg_attr(not(test), allow(dead_code))]
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn extract_auth(headers: &HeaderMap) -> Option<(String, String)> {
    let user = headers.get("x-auth-user")?.to_str().ok()?.trim().to_string();
    let key = headers.get("x-auth-key")?.to_str().ok()?.trim().to_string();
    if is_valid_key_field(&user) && is_valid_field(&key) {
        Some((user, key))
    } else {
        None
    }
}

fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<std::net::SocketAddr>,
) -> Option<(String, String)> {
    if !state.app_db.kosync_enabled() {
        return None;
    }
    let Some((user, key)) = extract_auth(headers) else {
        tracing::warn!(
            has_user = headers.contains_key("x-auth-user"),
            has_key = headers.contains_key("x-auth-key"),
            "kosync auth rejected: missing or invalid auth headers"
        );
        return None;
    };
    let client_ip = crate::auth::resolve_client_ip(state, headers, peer);
    let now_ts = chrono::Utc::now().timestamp();
    let ban_cfg = state.app_db.ipban_config();
    let whitelisted = crate::auth::ip_is_whitelisted(&client_ip, &ban_cfg.whitelist);
    if ban_cfg.enabled && !whitelisted && state.app_db.ipban_check_banned(&client_ip, now_ts).is_some() {
        return None;
    }
    if state.app_db.kosync_authorize_key(&user, &key, None) {
        state.app_db.ipban_record_success(&client_ip, now_ts);
        Some((user, key))
    } else {
        tracing::warn!(
            user = %user,
            ip = %client_ip,
            key_len = key.len(),
            has_upper = key.bytes().any(|b| b.is_ascii_uppercase()),
            "kosync auth rejected: key did not match account or device password"
        );
        if ban_cfg.enabled && !whitelisted {
            let _ = state.app_db.ipban_record_failure(&client_ip, &user, &ban_cfg, now_ts);
        }
        None
    }
}

fn check_enabled(state: &AppState) -> Option<Response> {
    if !state.app_db.kosync_enabled() {
        Some(kosync_error(
            StatusCode::FORBIDDEN,
            2005,
            "KOReader sync is disabled by administrator.",
        ))
    } else {
        None
    }
}

async fn healthcheck() -> Response {
    Json(serde_json::json!({ "state": "OK" })).into_response()
}

#[derive(Deserialize)]
struct CreateUserBody {
    username: Option<String>,
    password: Option<String>,
}

async fn create_user(
    State(state): State<AppState>,
    Json(body): Json<CreateUserBody>,
) -> Response {
    if state.config.read().config_public_reg != 1 {
        return kosync_error(
            StatusCode::PAYMENT_REQUIRED,
            2005,
            "User registration is disabled.",
        );
    }
    let username = body.username.as_deref().unwrap_or("");
    let password = body.password.as_deref().unwrap_or("");
    if !is_valid_key_field(username) || !is_valid_field(password) {
        return kosync_error(StatusCode::FORBIDDEN, 2003, "Invalid request");
    }
    match state.app_db.kosync_create_user(username, password) {
        Ok(true) => (
            StatusCode::CREATED,
            Json(serde_json::json!({ "username": username })),
        )
            .into_response(),
        Ok(false) => kosync_error(
            StatusCode::PAYMENT_REQUIRED,
            2002,
            "Username is already registered.",
        ),
        Err(_) => kosync_error(StatusCode::BAD_GATEWAY, 2000, "Unknown server error."),
    }
}

async fn auth_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Some(r) = check_enabled(&state) {
        return r;
    }
    if authorize(&state, &headers, ci.0).is_some() {
        Json(serde_json::json!({ "authorized": "OK" })).into_response()
    } else {
        kosync_error(StatusCode::UNAUTHORIZED, 2001, "Unauthorized")
    }
}

async fn delete_user(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some((user, key)) = extract_auth(&headers) else {
        return kosync_error(StatusCode::UNAUTHORIZED, 2001, "Unauthorized");
    };
    match state.app_db.kosync_delete_user(&user, &key) {
        Ok(Some(true)) => Json(serde_json::json!({ "deleted": true })).into_response(),
        Ok(Some(false)) => kosync_error(StatusCode::UNAUTHORIZED, 2001, "Unauthorized"),
        Ok(None) => kosync_error(StatusCode::NOT_FOUND, 2006, "Account not found."),
        Err(_) => kosync_error(StatusCode::BAD_GATEWAY, 2000, "Unknown server error."),
    }
}

#[derive(Deserialize)]
struct UpdatePasswordBody {
    password: Option<String>,
}

async fn update_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpdatePasswordBody>,
) -> Response {
    let Some((user, current_key)) = extract_auth(&headers) else {
        return kosync_error(StatusCode::UNAUTHORIZED, 2001, "Unauthorized");
    };
    let Some(new_key) = body.password.as_deref().filter(|s| is_valid_field(s)) else {
        return kosync_error(StatusCode::FORBIDDEN, 2003, "Invalid request");
    };
    match state.app_db.kosync_update_password(&user, &current_key, new_key) {
        Ok(true) => Json(serde_json::json!({ "updated": true })).into_response(),
        Ok(false) => kosync_error(StatusCode::UNAUTHORIZED, 2001, "Unauthorized"),
        Err(_) => kosync_error(StatusCode::BAD_GATEWAY, 2000, "Unknown server error."),
    }
}

#[derive(Deserialize)]
struct ProgressBody {
    document: Option<String>,
    percentage: Option<f64>,
    progress: Option<String>,
    device: Option<String>,
    device_id: Option<String>,
}

async fn update_progress(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<ProgressBody>,
) -> Response {
    if let Some(r) = check_enabled(&state) {
        return r;
    }
    let Some((user, key)) = extract_auth(&headers) else {
        return kosync_error(StatusCode::UNAUTHORIZED, 2001, "Unauthorized");
    };
    let client_ip = crate::auth::resolve_client_ip(&state, &headers, ci.0);
    let now_ts = chrono::Utc::now().timestamp();
    let ban_cfg = state.app_db.ipban_config();
    let whitelisted = crate::auth::ip_is_whitelisted(&client_ip, &ban_cfg.whitelist);
    if !state.app_db.kosync_authorize_key(&user, &key, body.device.as_deref()) {
        tracing::warn!(
            user = %user,
            ip = %client_ip,
            device = ?body.device,
            key_len = key.len(),
            has_upper = key.bytes().any(|b| b.is_ascii_uppercase()),
            "kosync progress update rejected: key did not match account or device password"
        );
        if ban_cfg.enabled && !whitelisted {
            let _ = state.app_db.ipban_record_failure(&client_ip, &user, &ban_cfg, now_ts);
        }
        return kosync_error(StatusCode::UNAUTHORIZED, 2001, "Unauthorized");
    }
    state.app_db.ipban_record_success(&client_ip, now_ts);
    let doc = body.document.as_deref().unwrap_or("");
    if !is_valid_key_field(doc) {
        return kosync_error(
            StatusCode::FORBIDDEN,
            2004,
            "Field 'document' not provided.",
        );
    }
    if !is_servable_document(doc) {
        return kosync_error(
            StatusCode::FORBIDDEN,
            2007,
            "Field 'document' contains characters the read route cannot serve.",
        );
    }
    let (Some(percentage), Some(progress), Some(device)) = (
        body.percentage,
        body.progress.as_deref(),
        body.device.as_deref(),
    ) else {
        return kosync_error(StatusCode::FORBIDDEN, 2003, "Invalid request");
    };
    match state.app_db.kosync_put_progress_unchecked(
        &user,
        doc,
        progress,
        percentage,
        device,
        body.device_id.as_deref(),
    ) {
        Ok(timestamp) => {
            // Update Calibre-Web reading status when this document is linked to a known book.
            if let Some(book_id) = state.app_db.kosync_find_book_by_document(doc) {
                if let Ok(Some(u)) = state.app_db.find_user_by_name(&user) {
                    state.app_db.set_book_read_progress_status(u.id, book_id, percentage);
                }
            }
            Json(serde_json::json!({
                "document": doc,
                "timestamp": timestamp,
            }))
            .into_response()
        }
        Err(_) => kosync_error(StatusCode::BAD_GATEWAY, 2000, "Unknown server error."),
    }
}

async fn get_progress(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(doc): Path<String>,
) -> Response {
    if let Some(r) = check_enabled(&state) {
        return r;
    }
    let Some((user, _)) = authorize(&state, &headers, ci.0) else {
        return kosync_error(StatusCode::UNAUTHORIZED, 2001, "Unauthorized");
    };
    if !is_valid_key_field(&doc) {
        return kosync_error(
            StatusCode::FORBIDDEN,
            2004,
            "Field 'document' not provided.",
        );
    }
    let result = if let Some(book_id) = state.app_db.kosync_find_book_by_document(&doc) {
        Ok(state.app_db.kosync_latest_progress_for_book(&user, book_id, Some(&doc)))
    } else {
        state.app_db.kosync_get_progress(&user, &doc)
    };
    match result {
        Ok(Some((progress, percentage, device, device_id, timestamp))) => {
            let mut obj = serde_json::Map::new();
            obj.insert("document".into(), serde_json::Value::String(doc));
            obj.insert("progress".into(), serde_json::Value::String(progress));
            obj.insert("percentage".into(), serde_json::json!(percentage));
            obj.insert("device".into(), serde_json::Value::String(device));
            if let Some(did) = device_id {
                obj.insert("device_id".into(), serde_json::Value::String(did));
            }
            obj.insert("timestamp".into(), serde_json::json!(timestamp));
            Json(serde_json::Value::Object(obj)).into_response()
        }
        Ok(None) => Json(serde_json::json!({})).into_response(),
        Err(_) => kosync_error(StatusCode::BAD_GATEWAY, 2000, "Unknown server error."),
    }
}

// ---------- Calibre-Web SPA UI integration ----------

async fn ui_kosync_me(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let base_url = state.effective_base_url(&headers);
    let enabled = state.app_db.kosync_enabled();
    let registered = state.app_db.kosync_has_any_auth(user.id, &user.name);
    let legacy_registered = state
        .app_db
        .kosync_get_auth_key(&user.name)
        .ok()
        .flatten()
        .is_some();
    let passwords = state.app_db.kosync_list_device_passwords(user.id).unwrap_or_default();
    let devices = state.app_db.kosync_connected_devices(&user.name);
    let doc_map = state.app_db.kosync_documents_map();
    let raw_progress = state.app_db.kosync_list_progress(&user.name).unwrap_or_default();
    let book_ids: Vec<i64> = raw_progress
        .iter()
        .filter_map(|(doc, _, _, _, _, _)| doc_map.get(doc).copied())
        .collect();
    let titles_map: std::collections::HashMap<i64, String> = state
        .current_calibre_db()
        .map(|db| {
            db.get_books_batch(&book_ids)
                .unwrap_or_default()
                .into_iter()
                .map(|b| (b.id, b.title))
                .collect()
        })
        .unwrap_or_default();
    let mut seen_books = std::collections::HashSet::new();
    let progress: Vec<_> = raw_progress
        .into_iter()
        .filter_map(|(document, progress, percentage, device, device_id, timestamp)| {
            let book_id = doc_map.get(&document).copied();
            // Deduplicate multiple hashes linked to the same book (keep newest, since raw_progress is sorted DESC).
            if let Some(bid) = book_id {
                if !seen_books.insert(bid) {
                    return None;
                }
            }
            let title = book_id.and_then(|id| titles_map.get(&id).cloned());
            Some(serde_json::json!({
                "document": document,
                "book_id": book_id,
                "title": title,
                "progress": progress,
                "percentage": percentage,
                "device": device,
                "device_id": device_id,
                "timestamp": timestamp,
            }))
        })
        .collect();
    let send_shelf = state.app_db.get_send_to_device_shelf(user.id).ok().flatten();
    let send_books = send_shelf
        .as_ref()
        .map(|s| state.app_db.get_shelf_book_ids(s.id).unwrap_or_default().len())
        .unwrap_or(0);
    Json(serde_json::json!({
        "enabled": enabled,
        "server_url": base_url,
        "sync_url": format!("{base_url}/kosync"),
        "opds_send_url": format!("{base_url}/opds/send-to-device"),
        "send_shelf": send_shelf.map(|s| serde_json::json!({ "id": s.id, "name": s.name, "books": send_books })),
        "username": user.name,
        "registered": registered,
        "legacy_registered": legacy_registered,
        "passwords": passwords,
        "devices": devices,
        "progress": progress,
    }))
    .into_response()
}

fn random_sync_password() -> String {
    let raw = uuid::Uuid::new_v4().simple().to_string();
    format!("{}-{}-{}", &raw[0..4], &raw[4..8], &raw[8..12])
}

#[derive(Deserialize)]
struct DeviceNameBody {
    #[serde(default)]
    name: String,
}

async fn ui_kosync_add_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<DeviceNameBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    if !state.app_db.kosync_enabled() {
        return json_error(StatusCode::CONFLICT, "KOReader sync is disabled by administrator");
    }
    let pw = random_sync_password();
    let md5_key = md5_hex(pw.as_bytes());
    let name = if body.name.trim().is_empty() { "KOReader device" } else { body.name.trim() };
    match state.app_db.kosync_add_device_password(user.id, &user.name, name, &md5_key) {
        Ok((id, created_at)) => (
            StatusCode::CREATED,
            [(header::CACHE_CONTROL, "no-store")],
            Json(serde_json::json!({
                "ok": true,
                "id": id,
                "name": name,
                "password": pw,
                "created_at": created_at,
            })),
        )
            .into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn ui_kosync_rename_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
    Json(body): Json<DeviceNameBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    match state.app_db.kosync_rename_device_password(user.id, id, &body.name) {
        Ok(true) => Json(serde_json::json!({ "ok": true })).into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Device password not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn ui_kosync_revoke_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    match state.app_db.kosync_revoke_device_password(user.id, id) {
        Ok(true) => Json(serde_json::json!({ "ok": true })).into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Device password not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct LinkDocBody {
    document: String,
    book_id: i64,
    #[serde(default)]
    format: Option<String>,
}

async fn ui_kosync_link_document(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<LinkDocBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let doc = body.document.trim();
    if !is_servable_document(doc) {
        return json_error(StatusCode::BAD_REQUEST, "Invalid document hash");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Ok(Some(book)) = db.get_book(body.book_id) else {
        return json_error(StatusCode::NOT_FOUND, "Book not found");
    };
    let fmt = body
        .format
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .or_else(|| book.formats.first().map(|f| f.format.to_ascii_lowercase()))
        .unwrap_or_else(|| "epub".to_string());
    state.app_db.kosync_link_document(doc, book.id, &fmt);
    if let Ok(Some((_, pct, _, _, _))) = state.app_db.kosync_get_progress(&user.name, doc) {
        state.app_db.set_book_read_progress_status(user.id, book.id, pct);
    }
    Json(serde_json::json!({
        "ok": true,
        "document": doc,
        "book_id": book.id,
        "title": book.title,
        "format": fmt,
    }))
    .into_response()
}

async fn ui_kosync_unlink_document(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(document): Path<String>,
) -> Response {
    let _user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    match state.app_db.kosync_unlink_document(document.trim()) {
        Ok(ok) => Json(serde_json::json!({ "ok": ok })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn ui_kosync_delete_progress(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(document): Path<String>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    match state.app_db.kosync_delete_progress(&user.name, document.trim()) {
        Ok(ok) => Json(serde_json::json!({ "ok": ok })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn ui_kosync_clear_unlinked(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    match state.app_db.kosync_delete_unlinked_progress(&user.name) {
        Ok(deleted) => Json(serde_json::json!({ "ok": true, "deleted": deleted })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn ui_kosync_create_send_shelf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    match state.app_db.ensure_send_to_device_shelf(user.id) {
        Ok(shelf) => {
            let books = state.app_db.get_shelf_book_ids(shelf.id).unwrap_or_default().len();
            Json(serde_json::json!({
                "ok": true,
                "shelf": { "id": shelf.id, "name": shelf.name, "books": books },
            }))
            .into_response()
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct SetupKosyncBody {
    password: String,
}

async fn ui_kosync_setup(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<SetupKosyncBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let pw = body.password.trim();
    if pw.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Password cannot be empty");
    }
    // KOReader client sends lowercase MD5 hex of the password as `x-auth-key`.
    let md5_key = md5_hex(pw.as_bytes());
    if let Err(e) = state.app_db.kosync_upsert_user(&user.name, &md5_key) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    Json(serde_json::json!({ "ok": true, "username": user.name })).into_response()
}

async fn ui_kosync_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let _ = state.app_db.kosync_delete_user_unchecked(&user.name);
    Json(serde_json::json!({ "ok": true })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_document_and_key_validation() {
        assert!(is_servable_document("0b229176d4e8db7f6d2b5a4952368d7a"));
        assert!(is_servable_document("book_123"));
        assert!(!is_servable_document("bad-doc-id"));
        assert!(!is_servable_document("bad:doc"));
        assert!(!is_servable_document(""));
        assert!(is_valid_key_field("alice"));
        assert!(!is_valid_key_field("alice:bob"));
        assert!(ct_eq(b"abcdef", b"abcdef"));
        assert!(!ct_eq(b"abcdef", b"abcdeg"));
    }
}
