use std::collections::HashMap;

use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};

use shelf_core::string_helper::default_title_sort;
use shelf_db::BookUpdate;

use crate::auth::{json_error, require_api_user, MaybeConnectInfo};
use crate::state::AppState;

/// Covers remaining 10 `cps/editbooks.py` routes + 4 `cps/search_metadata.py` routes.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/ajax/getcustomenum/{c_id}", get(ajax_get_custom_enum))
        .route("/ajax/editbooks/{param}", post(ajax_edit_books_inline))
        .route("/ajax/editselectedbooks", post(ajax_edit_selected_books))
        .route("/ajax/sort_value/{field}/{bookid}", get(ajax_sort_value))
        .route("/ajax/simulatemerge", post(ajax_simulate_merge))
        .route("/ajax/displayselectedbooks", post(ajax_display_selected_books))
        .route("/ajax/archiveselectedbooks", post(ajax_archive_selected_books))
        .route("/ajax/readselectedbooks", post(ajax_read_selected_books))
        .route("/ajax/mergebooks", post(ajax_merge_books))
        .route("/ajax/xchange", post(ajax_xchange))
        .route("/metadata/provider", get(metadata_providers_get).post(metadata_providers_post))
        .route("/metadata/provider/{prov_name}", post(metadata_provider_toggle))
        .route("/metadata/search", post(metadata_search))
}

fn require_edit(state: &AppState, headers: &HeaderMap, ci: MaybeConnectInfo) -> Result<shelf_db::User, Response> {
    let user = require_api_user(state, headers, ci.0)?;
    if !user.can_edit() && !user.is_admin() {
        return Err(json_error(StatusCode::FORBIDDEN, "Edit permission required"));
    }
    Ok(user)
}

async fn ajax_get_custom_enum(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(_c_id): Path<i64>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    Json(serde_json::json!([])).into_response()
}

async fn ajax_edit_books_inline(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(param): Path<String>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_edit(&state, &headers, ci) { return r; }
    let Some(book_id) = form.get("pk").and_then(|s| s.parse::<i64>().ok()) else {
        return json_error(StatusCode::BAD_REQUEST, "Missing pk");
    };
    let val = form.get("value").map(|s| s.trim()).unwrap_or("");
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Some(book) = db.get_book(book_id).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Book not found");
    };
    let mut update = BookUpdate {
        title: book.title,
        authors: book.authors.into_iter().map(|a| a.name).collect(),
        tags: book.tags.into_iter().map(|t| t.name).collect(),
        series: book.series.map(|s| s.name),
        series_index: book.series_index,
        publisher: book.publishers.into_iter().next().map(|p| p.name),
        languages: book.languages,
        rating: book.rating,
        comments: book.comments,
        pubdate: Some(book.pubdate),
    };
    match param.as_str() {
        "title" => update.title = val.to_string(),
        "authors" => update.authors = val.split('&').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        "tags" => update.tags = val.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        "series" => update.series = if val.is_empty() { None } else { Some(val.to_string()) },
        "series_index" => update.series_index = val.parse().unwrap_or(1.0),
        "publishers" | "publisher" => update.publisher = if val.is_empty() { None } else { Some(val.to_string()) },
        "languages" => update.languages = val.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        "rating" => update.rating = val.parse().ok(),
        "comments" => update.comments = Some(val.to_string()),
        _ => {}
    }
    match db.update_book_metadata(book_id, &update) {
        Ok(()) => Json(serde_json::json!({ "success": true, "newValue": val })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn ajax_edit_selected_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<serde_json::Value>,
) -> Response {
    if let Err(r) = require_edit(&state, &headers, ci) { return r; }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let ids: Vec<i64> = body
        .get("selections")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    let mut updated = 0usize;
    for id in ids {
        if let Some(book) = db.get_book(id).ok().flatten() {
            let mut update = BookUpdate {
                title: body.get("title").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from).unwrap_or(book.title),
                authors: book.authors.into_iter().map(|a| a.name).collect(),
                tags: book.tags.into_iter().map(|t| t.name).collect(),
                series: book.series.map(|s| s.name),
                series_index: book.series_index,
                publisher: book.publishers.into_iter().next().map(|p| p.name),
                languages: book.languages,
                rating: book.rating,
                comments: book.comments,
                pubdate: Some(book.pubdate),
            };
            if let Some(s) = body.get("series").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                update.series = Some(s.to_string());
            }
            if let Some(p) = body.get("publisher").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                update.publisher = Some(p.to_string());
            }
            if db.update_book_metadata(id, &update).is_ok() {
                updated += 1;
            }
        }
    }
    Json(serde_json::json!({ "success": true, "updated": updated })).into_response()
}

async fn ajax_sort_value(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((field, book_id)): Path<(String, i64)>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Some(book) = db.get_book(book_id).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Book not found");
    };
    let value = match field.as_str() {
        "title" => default_title_sort(&book.title),
        "author" => book.author_sort,
        _ => book.sort,
    };
    Json(serde_json::json!({ "sort": value })).into_response()
}

async fn ajax_simulate_merge(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<serde_json::Value>,
) -> Response {
    if let Err(r) = require_edit(&state, &headers, ci) { return r; }
    let ids: Vec<i64> = body
        .get("Merge_books")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let mut from_titles = Vec::new();
    let mut to_title = String::new();
    for (idx, id) in ids.iter().enumerate() {
        if let Some(b) = db.get_book(*id).ok().flatten() {
            if idx == 0 {
                to_title = b.title;
            } else {
                from_titles.push(b.title);
            }
        }
    }
    Json(serde_json::json!({ "to": to_title, "from": from_titles })).into_response()
}

async fn ajax_display_selected_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<serde_json::Value>,
) -> Response {
    if let Err(r) = require_edit(&state, &headers, ci) { return r; }
    let ids: Vec<i64> = body
        .get("selections")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    let mut titles = Vec::new();
    if let Some(db) = state.current_calibre_db() {
        for id in ids {
            if let Some(b) = db.get_book(id).ok().flatten() {
                titles.push(serde_json::json!({ "id": b.id, "title": b.title }));
            }
        }
    }
    Json(serde_json::json!({ "books": titles })).into_response()
}

async fn ajax_archive_selected_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    let ids: Vec<i64> = body
        .get("selections")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    for id in ids {
        let _ = state.app_db.toggle_archived_book(user.id, id);
    }
    Json(serde_json::json!({ "success": true })).into_response()
}

async fn ajax_read_selected_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    let ids: Vec<i64> = body
        .get("selections")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    for id in ids {
        let _ = state.app_db.toggle_read_book(user.id, id);
    }
    Json(serde_json::json!({ "success": true })).into_response()
}

async fn ajax_merge_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<serde_json::Value>,
) -> Response {
    if let Err(r) = require_edit(&state, &headers, ci) { return r; }
    let ids: Vec<i64> = body
        .get("Merge_books")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    if ids.len() < 2 {
        return json_error(StatusCode::BAD_REQUEST, "Select at least two books to merge");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let target_id = ids[0];
    let Some(target) = db.get_book(target_id).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Target book not found");
    };
    for src_id in &ids[1..] {
        if let Some(src) = db.get_book(*src_id).ok().flatten() {
            for fmt in src.formats {
                let lower = fmt.format.to_ascii_lowercase();
                if let Ok(Some((src_file, fname))) = db.resolve_book_file(*src_id, &lower) {
                    let dest = db.library_dir().join(&target.path).join(&fname);
                    if std::fs::copy(&src_file, &dest).is_ok() {
                        let stem = std::path::Path::new(&fname)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("book");
                        let _ = db.add_book_format(target_id, &lower, stem, fmt.uncompressed_size);
                    }
                }
            }
            let _ = db.delete_book(*src_id);
        }
    }
    Json(serde_json::json!({ "success": true, "target": target_id })).into_response()
}

async fn ajax_xchange(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_edit(&state, &headers, ci) { return r; }
    let Some(book_id) = form.get("bookid").and_then(|s| s.parse::<i64>().ok()) else {
        return json_error(StatusCode::BAD_REQUEST, "Missing bookid");
    };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Some(book) = db.get_book(book_id).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Book not found");
    };
    let new_authors = vec![book.title.clone()];
    let update = BookUpdate {
        title: book.authors.iter().map(|a| a.name.clone()).collect::<Vec<_>>().join(" & "),
        authors: new_authors,
        tags: book.tags.into_iter().map(|t| t.name).collect(),
        series: book.series.map(|s| s.name),
        series_index: book.series_index,
        publisher: book.publishers.into_iter().next().map(|p| p.name),
        languages: book.languages,
        rating: book.rating,
        comments: book.comments,
        pubdate: Some(book.pubdate),
    };
    match db.update_book_metadata(book_id, &update) {
        Ok(()) => Json(serde_json::json!({ "success": true, "title": update.title })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn active_metadata_providers() -> &'static parking_lot::RwLock<std::collections::HashSet<String>> {
    static ACTIVE: std::sync::LazyLock<parking_lot::RwLock<std::collections::HashSet<String>>> =
        std::sync::LazyLock::new(|| {
            let mut set = std::collections::HashSet::new();
            set.insert("google".to_string());
            parking_lot::RwLock::new(set)
        });
    &ACTIVE
}

async fn metadata_providers_get(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let active = active_metadata_providers().read();
    let payload: Vec<_> = shelf_services::list_metadata_providers()
        .into_iter()
        .map(|p| {
            let is_active = p.enabled && (active.contains(&p.id) || p.include_in_all);
            serde_json::json!({
                "name": p.name,
                "id": p.id,
                "version": p.version,
                "description": p.description,
                "kind": p.kind,
                "active": is_active,
            })
        })
        .collect();
    Json(payload).into_response()
}

async fn metadata_providers_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    if let Some(prov) = form.get("provider").map(|s| s.trim().to_ascii_lowercase()) {
        let mut active = active_metadata_providers().write();
        if !active.remove(&prov) {
            active.insert(prov);
        }
    }
    let active = active_metadata_providers().read().iter().cloned().collect::<Vec<_>>();
    Json(serde_json::json!({ "active": active })).into_response()
}

async fn metadata_provider_toggle(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(prov_name): Path<String>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let key = prov_name.trim().to_ascii_lowercase();
    let is_active = {
        let mut active = active_metadata_providers().write();
        if active.contains(&key) {
            active.remove(&key);
            false
        } else {
            active.insert(key.clone());
            true
        }
    };
    Json(serde_json::json!({ "provider": key, "active": is_active })).into_response()
}

async fn metadata_search(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let query = form.get("query").map(|s| s.trim().to_string()).unwrap_or_default();
    if query.is_empty() {
        return Json(serde_json::json!([])).into_response();
    }
    let provider = form.get("provider").map(|s| s.trim().to_string()).unwrap_or_else(|| "google".into());
    let api_key = state.config.read().config_googlebooks_api_key.clone();
    let res = tokio::task::spawn_blocking(move || shelf_services::search_metadata_provider(&provider, &query, &api_key)).await;
    match res {
        Ok(Ok(records)) => Json(records).into_response(),
        Ok(Err(e)) => Json(serde_json::json!({ "error": e.to_string(), "items": [] })).into_response(),
        Err(e) => Json(serde_json::json!({ "error": e.to_string(), "items": [] })).into_response(),
    }
}
