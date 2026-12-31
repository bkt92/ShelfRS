use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rand::RngCore;

use shelf_core::mime::mime_for_extension;
use shelf_db::{Book, BookFilter, User};
use shelf_services::SyncToken;

use crate::auth::{json_error, require_api_user, MaybeConnectInfo};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/kobo_auth/generate_auth_token/{user_id}", post(generate_auth_token))
        .route("/kobo_auth/delete_auth_token/{user_id}", post(delete_auth_token))
        .route("/kobo/{auth_token}/v1/initialization", get(kobo_initialization))
        .route("/kobo/{auth_token}/v1/library/sync", get(kobo_library_sync))
        .route("/kobo/{auth_token}/v1/library/{book_uuid}/metadata", get(kobo_book_metadata))
        .route("/kobo/{auth_token}/v1/library/{book_uuid}/state", get(kobo_book_state).put(kobo_book_state))
        .route("/kobo/{auth_token}/v1/user/profile", get(kobo_empty_obj).post(kobo_empty_obj))
        .route("/kobo/{auth_token}/v1/user/wishlist", get(kobo_empty_obj).post(kobo_empty_obj))
        .route("/kobo/{auth_token}/v1/user/recommendations", get(kobo_empty_obj).post(kobo_empty_obj))
        .route("/kobo/{auth_token}/v1/analytics/gettests", get(kobo_empty_obj).post(kobo_empty_obj))
        .route("/kobo/{auth_token}/v1/deals", get(kobo_empty_list))
        .route("/kobo/{auth_token}/download/{book_id}/{book_format}", get(kobo_download))
        .route("/kobo/{auth_token}/{book_uuid}/{width}/{height}/{is_greyscale}/image.jpg", get(kobo_cover_short))
        .route("/kobo/{auth_token}/{book_uuid}/{width}/{height}/{quality}/{is_greyscale}/image.jpg", get(kobo_cover_full))
}

fn require_kobo_user(state: &AppState, token: &str) -> Result<User, Response> {
    if !state.config.read().config_kobo_sync {
        return Err(json_error(StatusCode::FORBIDDEN, "Kobo sync disabled"));
    }
    state
        .app_db
        .find_user_by_kobo_token(token)
        .ok()
        .flatten()
        .ok_or_else(|| json_error(StatusCode::UNAUTHORIZED, "Invalid Kobo auth token"))
}

async fn generate_auth_token(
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
    rand::rng().fill_bytes(&mut raw);
    let candidate = hex::encode(raw);
    match state.app_db.get_or_create_kobo_token(user_id, &candidate) {
        Ok(token) => Json(serde_json::json!({
            "token": token,
            "api_endpoint": format!("/kobo/{token}")
        }))
        .into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn delete_auth_token(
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

async fn kobo_empty_obj() -> Response {
    Json(serde_json::json!({})).into_response()
}

async fn kobo_empty_list() -> Response {
    Json(serde_json::json!([])).into_response()
}

async fn kobo_initialization(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Response {
    if let Err(r) = require_kobo_user(&state, &token) { return r; }
    Json(serde_json::json!({
        "Resources": {
            "library_sync": format!("/kobo/{token}/v1/library/sync"),
            "library_metadata": format!("/kobo/{token}/v1/library/{{Ids}}/metadata"),
            "image_host": format!("/kobo/{token}"),
            "image_url_template": format!("/kobo/{token}/{{ImageId}}/{{Width}}/{{Height}}/false/image.jpg"),
            "image_url_quality_template": format!("/kobo/{token}/{{ImageId}}/{{Width}}/{{Height}}/{{Quality}}/{{IsGreyscale}}/image.jpg"),
            "user_profile": format!("/kobo/{token}/v1/user/profile"),
            "user_wishlist": format!("/kobo/{token}/v1/user/wishlist"),
            "user_recommendations": format!("/kobo/{token}/v1/user/recommendations"),
            "analytics_gettests": format!("/kobo/{token}/v1/analytics/gettests"),
            "kobo_store": "https://storeapi.kobo.com"
        }
    }))
    .into_response()
}

fn book_to_kobo_metadata(book: &Book, token: &str) -> serde_json::Value {
    let download_urls: Vec<serde_json::Value> = book
        .formats
        .iter()
        .filter(|f| matches!(f.format.to_ascii_lowercase().as_str(), "kepub" | "epub" | "pdf" | "cbr" | "cbz"))
        .map(|f| {
            let lower = f.format.to_ascii_lowercase();
            serde_json::json!({
                "Format": f.format.to_ascii_uppercase(),
                "Size": f.uncompressed_size,
                "Url": format!("/kobo/{token}/download/{}/{lower}", book.id),
                "Platform": "Generic",
                "DrmType": "None"
            })
        })
        .collect();

    serde_json::json!({
        "CrossRevisionId": book.uuid,
        "CurrentDisplayPrice": { "CurrencyCode": "USD", "TotalAmount": 0 },
        "Description": book.comments.clone().unwrap_or_default(),
        "DownloadUrls": download_urls,
        "EntitlementId": book.uuid,
        "ExternalIds": [],
        "Genre": book.tags.first().map(|t| t.name.clone()).unwrap_or_default(),
        "IsEligibleForKoboLove": false,
        "IsInternetArchive": false,
        "IsPreOrder": false,
        "IsSocialEnabled": false,
        "Language": book.languages.first().cloned().unwrap_or_else(|| "en".into()),
        "Publisher": {
            "Imprint": "",
            "Name": book.publishers.first().map(|p| p.name.clone()).unwrap_or_default()
        },
        "RevisionId": book.uuid,
        "Title": book.title,
        "WorkId": book.uuid,
        "ContributorRoles": book.authors.iter().map(|a| serde_json::json!({ "Name": a.name })).collect::<Vec<_>>(),
        "Series": book.series.as_ref().map(|s| serde_json::json!({
            "Name": s.name,
            "Number": book.series_index.to_string(),
            "NumberFloat": book.series_index
        })),
        "CoverImageId": book.uuid,
    })
}

async fn kobo_library_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(token): Path<String>,
) -> Response {
    let user = match require_kobo_user(&state, &token) { Ok(u) => u, Err(r) => return r };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let mut sync_token = SyncToken::from_header(
        headers.get("x-kobo-synctoken").and_then(|v| v.to_str().ok()),
    );
    let already_synced = state.app_db.get_kobo_synced_book_ids(user.id).unwrap_or_default();
    let sync_limit = state.config.read().config_kobo_sync_limit.clamp(1, 1000) as usize;

    let cfg = state.config.read().clone();
    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    f.exclude_ids = Some(already_synced);
    f.sort = "old".into();
    f.limit = sync_limit;
    let (books, _total) = db.query_books_full(&f).unwrap_or_default();

    let mut results = Vec::new();
    for b in &books {
        let _ = state.app_db.mark_kobo_synced(user.id, b.id);
        let ts = b.atom_timestamp();
        results.push(serde_json::json!({
            "NewEntitlement": {
                "BookEntitlement": {
                    "ActivePeriod": { "From": ts },
                    "CrossRevisionId": b.uuid,
                    "Id": b.uuid,
                    "IsHiddenFromArchive": false,
                    "IsLocked": false,
                    "IsRemoved": false,
                    "OriginCategory": "Imported",
                    "RevisionId": b.uuid,
                    "Status": "Active"
                },
                "BookMetadata": book_to_kobo_metadata(b, &token),
                "ReadingState": {
                    "EntitlementId": b.uuid,
                    "Created": ts,
                    "LastModified": ts,
                    "StatusInfo": { "LastModified": ts, "Status": "ReadyToRead", "TimesStartedReading": 0 }
                }
            }
        }));
    }

    sync_token.touch_now();
    let mut resp = Json(results).into_response();
    if let Ok(val) = HeaderValue::from_str(&sync_token.to_header()) {
        resp.headers_mut().insert("x-kobo-synctoken", val);
    }
    resp.headers_mut()
        .insert("x-kobo-sync", HeaderValue::from_static("done"));
    resp
}

async fn kobo_book_metadata(
    State(state): State<AppState>,
    Path((token, book_uuid)): Path<(String, String)>,
) -> Response {
    if let Err(r) = require_kobo_user(&state, &token) { return r; }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.get_book_by_uuid(&book_uuid).ok().flatten() {
        Some(book) => Json(vec![book_to_kobo_metadata(&book, &token)]).into_response(),
        None => json_error(StatusCode::NOT_FOUND, "Book not found"),
    }
}

async fn kobo_book_state(
    State(state): State<AppState>,
    Path((token, book_uuid)): Path<(String, String)>,
) -> Response {
    if let Err(r) = require_kobo_user(&state, &token) { return r; }
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    Json(serde_json::json!({
        "RequestResult": "Success",
        "UpdateResults": [{
            "EntitlementId": book_uuid,
            "CurrentBookmarkResult": { "Result": "Success" },
            "StatisticsResult": { "Result": "Success" },
            "StatusInfoResult": { "Result": "Success" }
        }],
        "Timestamp": now
    }))
    .into_response()
}

async fn kobo_download(
    State(state): State<AppState>,
    Path((token, book_id, book_format)): Path<(String, i64, String)>,
) -> Response {
    let user = match require_kobo_user(&state, &token) { Ok(u) => u, Err(r) => return r };
    let Some(db) = state.current_calibre_db() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let lower = book_format.to_ascii_lowercase();
    let Some((path, filename)) = db.resolve_book_file(book_id, &lower).ok().flatten() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let _ = state.app_db.record_download(book_id, user.id);
    match tokio::fs::read(&path).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime_for_extension(&lower))
            .header(
                header::CONTENT_DISPOSITION,
                crate::routes::content_disposition("attachment", &filename),
            )
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn kobo_cover_short(
    State(state): State<AppState>,
    Path((token, book_uuid, _w, _h, _g)): Path<(String, String, u32, u32, String)>,
) -> Response {
    serve_kobo_cover(state, &token, &book_uuid).await
}

async fn kobo_cover_full(
    State(state): State<AppState>,
    Path((token, book_uuid, _w, _h, _q, _g)): Path<(String, String, u32, u32, String, String)>,
) -> Response {
    serve_kobo_cover(state, &token, &book_uuid).await
}

async fn serve_kobo_cover(state: AppState, token: &str, book_uuid: &str) -> Response {
    if let Err(r) = require_kobo_user(&state, token) { return r; }
    let Some(db) = state.current_calibre_db() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let path = db
        .get_book_by_uuid(book_uuid)
        .ok()
        .flatten()
        .and_then(|b| db.resolve_cover_file(b.id).ok().flatten())
        .unwrap_or_else(|| shelf_core::static_dir().join("generic_cover.jpg"));
    match tokio::fs::read(&path).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, "public, max-age=86400")
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
