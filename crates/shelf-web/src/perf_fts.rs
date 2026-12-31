use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use shelf_db::BookFilter;
use shelf_media::text_extract::{extract_book_text, MAX_EXTRACTED_TEXT_BYTES};

use crate::auth::{json_error, require_api_user, MaybeConnectInfo};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/search/fts", get(search_fts))
        .route("/api/v1/admin/perf", get(admin_get_perf).put(admin_save_perf))
        .route("/api/v1/admin/perf/warm-covers", post(admin_warm_covers))
        .route("/api/v1/admin/perf/clear-covers", post(admin_clear_covers))
        .route("/api/v1/admin/fts/reindex", post(admin_reindex_fts))
        .route("/api/v1/admin/fts/clear", post(admin_clear_fts))
}

fn require_admin(state: &AppState, headers: &HeaderMap, ci: MaybeConnectInfo) -> Result<shelf_db::User, Response> {
    let user = require_api_user(state, headers, ci.0)?;
    if !user.is_admin() {
        return Err(json_error(StatusCode::FORBIDDEN, "Admin permission required"));
    }
    Ok(user)
}

// =========================================================================
// Local Cover Cache (keeps catalog browsing fast on SMB / NFS shares)
// =========================================================================

pub fn cover_cache_dir(state: &AppState) -> PathBuf {
    let dir = state.app_db.assets_dir().join("cover_cache");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn cached_cover_path(state: &AppState, book_id: i64) -> PathBuf {
    cover_cache_dir(state).join(format!("{book_id}.jpg"))
}

pub fn invalidate_cached_cover(state: &AppState, book_id: i64) {
    let p = cached_cover_path(state, book_id);
    if p.is_file() {
        let _ = std::fs::remove_file(p);
    }
}

/// Resolve a book cover using local SSD cache when `local_cover_cache` (or `network_share_mode`) is enabled.
/// On cache miss, copies the cover from the library (e.g. SMB/NFS) atomically once.
pub fn resolve_cover_cached(state: &AppState, db: &shelf_db::CalibreDb, book_id: i64) -> PathBuf {
    if state.app_db.local_cover_cache() {
        let cache_p = cached_cover_path(state, book_id);
        if cache_p.is_file() {
            return cache_p;
        }
        if let Ok(Some(src)) = db.resolve_cover_file(book_id) {
            if let Ok(bytes) = std::fs::read(&src) {
                let tmp = cache_p.with_extension("tmp");
                if std::fs::write(&tmp, &bytes).is_ok() {
                    let _ = std::fs::rename(&tmp, &cache_p);
                    if cache_p.is_file() {
                        return cache_p;
                    }
                }
            }
            return src;
        }
        return shelf_core::static_dir().join("generic_cover.jpg");
    }
    db.resolve_cover_file(book_id)
        .ok()
        .flatten()
        .unwrap_or_else(|| shelf_core::static_dir().join("generic_cover.jpg"))
}

fn cache_stats(dir: &Path) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    files += 1;
                    bytes += meta.len();
                }
            }
        }
    }
    (files, bytes)
}

// =========================================================================
// Full-Text Search API & Background Indexer
// =========================================================================

/// Enqueue a background task to extract and index a single book into FTS5.
pub fn enqueue_fts_index_book(state: &AppState, username: &str, book_id: i64) {
    let Some(db) = state.current_calibre_db() else {
        return;
    };
    let app_db = state.app_db.clone();
    let tasks = state.tasks.clone();
    let user = username.to_string();
    tokio::task::spawn_blocking(move || {
        let Ok(Some(book)) = db.get_book(book_id) else {
            return;
        };
        let preferred = ["epub", "kepub", "fb2", "txt", "md", "html", "htm", "pdf"];
        let mut chosen: Option<(PathBuf, String)> = None;
        for fmt in preferred {
            if let Ok(Some(res)) = db.resolve_book_file(book_id, fmt) {
                chosen = Some(res);
                break;
            }
        }
        let Some((path, fmt)) = chosen else {
            return;
        };
        let text = extract_book_text(&path, &fmt, MAX_EXTRACTED_TEXT_BYTES);
        if text.trim().is_empty() {
            return;
        }
        let authors = book.authors.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        let tid = tasks.enqueue(&user, "FTS Index", &format!("Indexing {}", book.title));
        match app_db.fts_upsert_book(book_id, &book.title, &authors, &text) {
            Ok(()) => tasks.mark_finished(&tid, &format!("Indexed {} chars", text.len())),
            Err(e) => tasks.mark_failed(&tid, &e.to_string()),
        }
    });
}

#[derive(Deserialize)]
struct FtsQuery {
    q: String,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    library_id: Option<String>,
}

async fn search_fts(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<FtsQuery>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let needle = q.q.trim().to_string();
    if needle.is_empty() {
        return Json(serde_json::json!({ "query": "", "items": [] })).into_response();
    }
    let limit = q.limit.unwrap_or(30).clamp(1, 100);
    let chosen_library_id: Option<i64> = match q.library_id.as_deref() {
        Some("all") | Some("0") | Some("") | None => None,
        Some(s) => s.parse::<i64>().ok().filter(|&id| id > 0),
    };
    let scan_limit = if chosen_library_id.is_some() {
        (limit * 5).clamp(limit * 2, 400)
    } else {
        limit * 2
    };
    let raw_hits = match state.app_db.fts_search(&needle, scan_limit) {
        Ok(v) => v,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };

    // Enforce user library, visibility permissions & active search scope
    let db_opt = state.current_calibre_db();
    let lf = state.app_db.library_filter_for_user(&user, chosen_library_id);
    let mut items = Vec::new();
    for hit in raw_hits {
        let bid = hit["book_id"].as_i64().unwrap_or(0);
        if let (Some(ref db), Some(ref filter)) = (&db_opt, &lf) {
            if !db.can_see_book_in_scope(bid, filter) {
                continue;
            }
        }
        items.push(hit);
        if items.len() >= limit {
            break;
        }
    }

    Json(serde_json::json!({
        "query": needle,
        "items": items,
    }))
    .into_response()
}

// =========================================================================
// Admin Performance & FTS Endpoints
// =========================================================================

async fn admin_get_perf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let (cover_files, cover_bytes) = cache_stats(&cover_cache_dir(&state));
    let (fts_books, fts_bytes) = state.app_db.fts_stats();
    let total_books = state
        .current_calibre_db()
        .and_then(|db| db.count_books().ok())
        .unwrap_or(0);

    Json(serde_json::json!({
        "network_share_mode": state.app_db.network_share_mode(),
        "local_cover_cache": state.app_db.local_cover_cache(),
        "async_book_relocate": state.app_db.async_book_relocate(),
        "cover_cache": {
            "files": cover_files,
            "bytes": cover_bytes,
        },
        "fts": {
            "indexed_books": fts_books,
            "total_books": total_books,
            "db_bytes": fts_bytes,
        }
    }))
    .into_response()
}

#[derive(Deserialize)]
struct PerfSettingsBody {
    network_share_mode: Option<bool>,
    local_cover_cache: Option<bool>,
    async_book_relocate: Option<bool>,
}

async fn admin_save_perf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<PerfSettingsBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    if let Some(nsm) = body.network_share_mode {
        let _ = state.app_db.set_network_share_mode(nsm);
        if let Some(db) = state.current_calibre_db() {
            db.apply_network_share_pragmas(nsm);
        }
    }
    if let Some(lcc) = body.local_cover_cache {
        let _ = state.app_db.set_local_cover_cache(lcc);
    }
    if let Some(abr) = body.async_book_relocate {
        let _ = state.app_db.set_async_book_relocate(abr);
    }
    Json(serde_json::json!({
        "ok": true,
        "network_share_mode": state.app_db.network_share_mode(),
        "local_cover_cache": state.app_db.local_cover_cache(),
        "async_book_relocate": state.app_db.async_book_relocate(),
    }))
    .into_response()
}

async fn admin_warm_covers(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let admin = match require_admin(&state, &headers, ci) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let _ = state.app_db.set_local_cover_cache(true);
    let tid = state.tasks.enqueue(&admin.name, "Cover Cache", "Warming local cover cache");
    let st = state.clone();
    let tid_c = tid.clone();
    tokio::task::spawn_blocking(move || {
        let f = BookFilter { limit: 100_000, ..Default::default() };
        let books = db.query_books_full(&f).map(|(b, _)| b).unwrap_or_default();
        let total = books.len().max(1);
        let mut cached = 0usize;
        for (i, b) in books.iter().enumerate() {
            if !b.has_cover {
                continue;
            }
            let dst = cached_cover_path(&st, b.id);
            if !dst.is_file() {
                if let Ok(Some(src)) = db.resolve_cover_file(b.id) {
                    if let Ok(bytes) = std::fs::read(&src) {
                        let tmp = dst.with_extension("tmp");
                        if std::fs::write(&tmp, &bytes).is_ok() {
                            let _ = std::fs::rename(&tmp, &dst);
                            cached += 1;
                        }
                    }
                }
            }
            if i % 20 == 0 {
                let pct = ((i as f32 / total as f32) * 100.0).clamp(0.0, 99.0) as u8;
                st.tasks.mark_running(&tid_c, pct);
            }
        }
        st.tasks.mark_finished(&tid_c, &format!("Cached {cached} new cover(s) locally"));
    });

    Json(serde_json::json!({ "ok": true, "task_id": tid })).into_response()
}

async fn admin_clear_covers(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let dir = cover_cache_dir(&state);
    let mut removed = 0usize;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            if std::fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
    }
    Json(serde_json::json!({ "ok": true, "removed": removed })).into_response()
}

#[derive(Deserialize, Default)]
struct ReindexBody {
    #[serde(default)]
    force: bool,
}

async fn admin_reindex_fts(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    body: Option<Json<ReindexBody>>,
) -> Response {
    let admin = match require_admin(&state, &headers, ci) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let force = body.map(|b| b.force).unwrap_or(false);
    let tid = state.tasks.enqueue(
        &admin.name,
        "FTS Index",
        if force { "Rebuilding full-text search index" } else { "Indexing unindexed books" },
    );
    let app_db = state.app_db.clone();
    let tasks = state.tasks.clone();
    let tid_c = tid.clone();

    tokio::task::spawn_blocking(move || {
        if force {
            let _ = app_db.fts_clear();
        }
        let existing = if force {
            std::collections::HashSet::new()
        } else {
            app_db.fts_indexed_ids()
        };
        let f = BookFilter { limit: 100_000, ..Default::default() };
        let books = db.query_books_full(&f).map(|(b, _)| b).unwrap_or_default();
        let total = books.len().max(1);
        let preferred = ["epub", "kepub", "fb2", "txt", "md", "html", "htm", "pdf"];
        let mut indexed = 0usize;
        let mut skipped = 0usize;

        for (i, b) in books.iter().enumerate() {
            if existing.contains(&b.id) {
                skipped += 1;
                continue;
            }
            let mut chosen: Option<(PathBuf, String)> = None;
            for fmt in preferred {
                if let Ok(Some(res)) = db.resolve_book_file(b.id, fmt) {
                    chosen = Some(res);
                    break;
                }
            }
            if let Some((path, fmt)) = chosen {
                let text = extract_book_text(&path, &fmt, MAX_EXTRACTED_TEXT_BYTES);
                if !text.trim().is_empty() {
                    let authors = b.authors.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
                    if app_db.fts_upsert_book(b.id, &b.title, &authors, &text).is_ok() {
                        indexed += 1;
                    }
                }
            }
            if i % 10 == 0 {
                let pct = ((i as f32 / total as f32) * 100.0).clamp(0.0, 99.0) as u8;
                tasks.mark_running(&tid_c, pct);
            }
        }
        tasks.mark_finished(&tid_c, &format!("Indexed {indexed} book(s), skipped {skipped}"));
    });

    Json(serde_json::json!({ "ok": true, "task_id": tid })).into_response()
}

async fn admin_clear_fts(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state.app_db.fts_clear() {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
