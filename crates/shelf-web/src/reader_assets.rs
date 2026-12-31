use std::path::{Path, PathBuf};

use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;

use shelf_db::{Connection, SqlValue};
use shelf_media::dict::parse_dictionary_file;

use crate::auth::{json_error, require_api_user, MaybeConnectInfo};
use crate::state::AppState;

const MAX_FONT_BYTES: usize = 25 * 1024 * 1024;
const MAX_BG_BYTES: usize = 15 * 1024 * 1024;
const MAX_DICT_BYTES: usize = 250 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    let upload_routes = Router::new()
        .route("/api/v1/admin/fonts", post(admin_upload_font))
        .route("/api/v1/admin/reader-backgrounds", post(admin_upload_bg))
        .route("/api/v1/admin/dictionaries", post(admin_upload_dictionary))
        .layer(DefaultBodyLimit::max(MAX_DICT_BYTES));

    Router::new()
        // Public/authenticated asset serving
        .route("/fonts/{filename}", get(serve_font))
        .route("/reader-bg/{filename}", get(serve_bg))
        // Reader listing & dictionary lookup APIs
        .route("/api/v1/fonts", get(list_fonts))
        .route("/api/v1/reader-backgrounds", get(list_bgs))
        .route("/api/v1/dict/list", get(list_enabled_dicts))
        .route("/api/v1/dict/lookup", get(dict_lookup))
        // Admin management APIs
        .route("/api/v1/admin/fonts/family/{family}", delete(admin_delete_font_family))
        .route("/api/v1/admin/fonts/{id}", delete(admin_delete_font))
        .route("/api/v1/admin/reader-backgrounds/{id}", delete(admin_delete_bg))
        .route("/api/v1/admin/dictionaries", get(admin_list_dictionaries))
        .route("/api/v1/admin/dictionaries/{id}", patch(admin_update_dictionary).delete(admin_delete_dictionary))
        .merge(upload_routes)
}

fn require_admin(state: &AppState, headers: &HeaderMap, ci: MaybeConnectInfo) -> Result<shelf_db::User, Response> {
    let user = require_api_user(state, headers, ci.0)?;
    if !user.is_admin() {
        return Err(json_error(StatusCode::FORBIDDEN, "Admin permission required"));
    }
    Ok(user)
}

fn is_safe_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

fn slug_family(raw: &str) -> String {
    let s: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { ' ' })
        .collect();
    let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        "Custom Font".to_string()
    } else {
        collapsed
    }
}

/// Deterministic CSS `@font-face` family identifier so all weight/style variants
/// of the same font family share a single CSS `font-family`.
fn css_family_for(display_name: &str) -> String {
    let slug: String = display_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if slug.is_empty() {
        "ShelfCustom_font".to_string()
    } else {
        format!("ShelfCustom_{slug}")
    }
}

/// Detect `(base_family_name, css_weight, css_style)` from a font filename stem.
/// `css_weight == 0` denotes a variable font (`font-weight: 100 900`).
fn parse_font_variant(stem: &str) -> (String, i64, &'static str) {
    // Strip bracketed variable tags like `[wght]`, `[opsz,wght]`
    let mut cleaned = stem.replace('[', " ").replace(']', " ");
    let lower_full = cleaned.to_ascii_lowercase();
    let is_variable = lower_full.contains("variablefont") || lower_full.contains("wght");

    // Split on separators and CamelCase boundaries while preserving original text for family name
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in cleaned.chars() {
        if ch == '-' || ch == '_' || ch == ' ' || ch == '.' || ch == ',' {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }

    // Also split CamelCase suffixes from the tail token if needed (e.g. `LoraBoldItalic`)
    let style_suffixes: &[(&str, Option<i64>, Option<&'static str>)] = &[
        ("bolditalic", Some(700), Some("italic")),
        ("boldoblique", Some(700), Some("italic")),
        ("semibolditalic", Some(600), Some("italic")),
        ("demibolditalic", Some(600), Some("italic")),
        ("extrabolditalic", Some(800), Some("italic")),
        ("ultrabolditalic", Some(800), Some("italic")),
        ("extralightitalic", Some(200), Some("italic")),
        ("ultralightitalic", Some(200), Some("italic")),
        ("mediumitalic", Some(500), Some("italic")),
        ("lightitalic", Some(300), Some("italic")),
        ("thinitalic", Some(100), Some("italic")),
        ("blackitalic", Some(900), Some("italic")),
        ("heavyitalic", Some(800), Some("italic")),
        ("bookitalic", Some(400), Some("italic")),
        ("regularitalic", Some(400), Some("italic")),
        ("semibold", Some(600), None),
        ("demibold", Some(600), None),
        ("extrabold", Some(800), None),
        ("ultrabold", Some(800), None),
        ("extralight", Some(200), None),
        ("ultralight", Some(200), None),
        ("xlight", Some(200), None),
        ("xbold", Some(800), None),
        ("hairline", Some(100), None),
        ("thin", Some(100), None),
        ("light", Some(300), None),
        ("regular", Some(400), None),
        ("normal", Some(400), None),
        ("roman", Some(400), None),
        ("book", Some(400), None),
        ("text", Some(400), None),
        ("medium", Some(500), None),
        ("demi", Some(600), None),
        ("bold", Some(700), None),
        ("heavy", Some(800), None),
        ("black", Some(900), None),
        ("ultra", Some(900), None),
        ("italic", None, Some("italic")),
        ("oblique", None, Some("italic")),
        ("ital", None, Some("italic")),
    ];

    let mut weight: Option<i64> = None;
    let mut style: &'static str = "normal";

    // Peel matching variant/optical-size tokens from the right side of the token list
    let mut keep_end = tokens.len();
    while keep_end >= 1 {
        let tok_low = tokens[keep_end - 1].to_ascii_lowercase();
        if keep_end > 1 {
            if matches!(tok_low.as_str(), "variablefont" | "wght" | "opsz" | "wdth" | "vf" | "it") {
                if tok_low == "it" {
                    style = "italic";
                }
                keep_end -= 1;
                continue;
            }
            // Optical size tags like `18pt`, `24pt`, `72pt`
            if tok_low.ends_with("pt")
                && tok_low.len() >= 3
                && tok_low[..tok_low.len() - 2].bytes().all(|b| b.is_ascii_digit())
            {
                keep_end -= 1;
                continue;
            }
            if let Some((_, w, s)) = style_suffixes.iter().find(|(k, _, _)| *k == tok_low) {
                if let Some(wv) = w {
                    weight.get_or_insert(*wv);
                }
                if let Some(sv) = s {
                    style = *sv;
                }
                keep_end -= 1;
                continue;
            }
        }
        // Handle concatenated final token like `LoraBoldItalic` (only strip if leftover is >= 2 chars)
        let mut matched_tail = false;
        for (pat, w, s) in style_suffixes {
            if tok_low.len() > pat.len() + 1 && tok_low.ends_with(pat) {
                let cut = tokens[keep_end - 1].len() - pat.len();
                tokens[keep_end - 1].truncate(cut);
                if let Some(wv) = w {
                    weight.get_or_insert(*wv);
                }
                if let Some(sv) = s {
                    style = *sv;
                }
                matched_tail = true;
                break;
            }
        }
        if matched_tail {
            continue;
        }
        break;
    }

    // Also drop trailing optical size like `Literata 18pt` left after variant stripping
    while keep_end > 1 {
        let tok_low = tokens[keep_end - 1].to_ascii_lowercase();
        if tok_low.ends_with("pt")
            && tok_low.len() >= 3
            && tok_low[..tok_low.len() - 2].bytes().all(|b| b.is_ascii_digit())
        {
            keep_end -= 1;
        } else {
            break;
        }
    }

    cleaned = tokens[..keep_end].join(" ");
    let base_name = slug_family(&cleaned);
    let final_weight = if is_variable && weight.is_none() {
        0
    } else {
        weight.unwrap_or(400)
    };
    (base_name, final_weight, style)
}

fn sub_dir(state: &AppState, kind: &str) -> PathBuf {
    let d = state.app_db.assets_dir().join(kind);
    let _ = std::fs::create_dir_all(&d);
    d
}

// =========================================================================
// Custom Fonts
// =========================================================================

async fn list_fonts(State(state): State<AppState>) -> Response {
    match state.app_db.list_custom_fonts() {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn serve_font(State(state): State<AppState>, AxumPath(filename): AxumPath<String>) -> Response {
    if !is_safe_filename(&filename) {
        return json_error(StatusCode::BAD_REQUEST, "Invalid font filename");
    }
    let path = sub_dir(&state, "fonts").join(&filename);
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return json_error(StatusCode::NOT_FOUND, "Font not found");
    };
    let ext = Path::new(&filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "otf" => "font/otf",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        bytes,
    )
        .into_response()
}

async fn admin_upload_font(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    mut mp: Multipart,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let t0 = std::time::Instant::now();
    let mut custom_name = String::new();
    let mut override_weight: Option<i64> = None;
    let mut override_style: Option<String> = None;
    let mut file_info: Option<(String, Vec<u8>)> = None;

    loop {
        let field = match mp.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => {
                tracing::warn!(error = %e, "Font multipart parse error");
                return json_error(e.status(), format!("Failed reading upload: {}", e.body_text()));
            }
        };
        let fname = field.name().unwrap_or("").to_string();
        if fname == "name" {
            if let Ok(txt) = field.text().await {
                custom_name = txt.trim().to_string();
            }
        } else if fname == "weight" {
            if let Ok(txt) = field.text().await {
                override_weight = txt.trim().parse::<i64>().ok();
            }
        } else if fname == "style" {
            if let Ok(txt) = field.text().await {
                let s = txt.trim().to_ascii_lowercase();
                if s == "italic" || s == "normal" {
                    override_style = Some(s);
                }
            }
        } else if fname == "file" || fname == "font" {
            let orig = field.file_name().unwrap_or("font.ttf").to_string();
            let data = match field.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!(file = %orig, error = %e, "Failed reading uploaded font bytes");
                    return json_error(e.status(), format!("Failed reading uploaded font: {}", e.body_text()));
                }
            };
            if data.len() > MAX_FONT_BYTES {
                return json_error(StatusCode::PAYLOAD_TOO_LARGE, "Font file exceeds 25 MB limit");
            }
            file_info = Some((orig, data.to_vec()));
        }
    }

    let Some((orig_name, bytes)) = file_info else {
        return json_error(StatusCode::BAD_REQUEST, "No font file provided");
    };
    let ext = Path::new(&orig_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "ttf" | "otf" | "woff" | "woff2") {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Unsupported font format (allowed: .ttf, .otf, .woff, .woff2)",
        );
    }
    let stem = Path::new(&orig_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Custom Font");
    let (auto_name, auto_weight, auto_style) = parse_font_variant(stem);
    let display_name = if custom_name.is_empty() {
        auto_name
    } else {
        slug_family(&custom_name)
    };
    let weight = override_weight.unwrap_or(auto_weight);
    let style = override_style.unwrap_or_else(|| auto_style.to_string());
    let family = css_family_for(&display_name);
    let stored_name = format!("{}.{}", uuid::Uuid::new_v4().simple(), ext);
    let dest = sub_dir(&state, "fonts").join(&stored_name);
    if let Err(e) = tokio::fs::write(&dest, &bytes).await {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, format!("Failed saving font: {e}"));
    }
    match state.app_db.add_custom_font(
        &display_name,
        &family,
        &stored_name,
        &ext,
        bytes.len() as i64,
        weight,
        &style,
    ) {
        Ok(id) => {
            tracing::info!(
                id,
                name = %display_name,
                family = %family,
                weight,
                style = %style,
                bytes = bytes.len(),
                elapsed_ms = t0.elapsed().as_millis() as u64,
                "Uploaded custom font"
            );
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "ok": true,
                    "id": id,
                    "name": display_name,
                    "family": family,
                    "url": format!("/fonts/{stored_name}"),
                    "format": ext,
                    "weight": weight,
                    "style": style,
                })),
            )
                .into_response()
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(&dest).await;
            json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
        }
    }
}

async fn admin_delete_font(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state.app_db.delete_custom_font(id) {
        Ok(Some(fname)) => {
            if is_safe_filename(&fname) {
                let _ = tokio::fs::remove_file(sub_dir(&state, "fonts").join(fname)).await;
            }
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(None) => json_error(StatusCode::NOT_FOUND, "Font not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn admin_delete_font_family(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(family): AxumPath<String>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state.app_db.delete_custom_font_family(&family) {
        Ok(files) => {
            for fname in &files {
                if is_safe_filename(fname) {
                    let _ = tokio::fs::remove_file(sub_dir(&state, "fonts").join(fname)).await;
                }
            }
            Json(serde_json::json!({ "ok": true, "deleted": files.len() })).into_response()
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// =========================================================================
// Custom Reader Backgrounds
// =========================================================================

async fn list_bgs(State(state): State<AppState>) -> Response {
    match state.app_db.list_reader_bgs() {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn serve_bg(State(state): State<AppState>, AxumPath(filename): AxumPath<String>) -> Response {
    if !is_safe_filename(&filename) {
        return json_error(StatusCode::BAD_REQUEST, "Invalid background filename");
    }
    let path = sub_dir(&state, "backgrounds").join(&filename);
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return json_error(StatusCode::NOT_FOUND, "Background not found");
    };
    let ext = Path::new(&filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "application/octet-stream",
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        bytes,
    )
        .into_response()
}

async fn admin_upload_bg(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    mut mp: Multipart,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let mut custom_name = String::new();
    let mut file_info: Option<(String, Vec<u8>)> = None;

    while let Ok(Some(field)) = mp.next_field().await {
        let fname = field.name().unwrap_or("").to_string();
        if fname == "name" {
            if let Ok(txt) = field.text().await {
                custom_name = txt.trim().to_string();
            }
        } else if fname == "file" || fname == "background" || fname == "image" {
            let orig = field.file_name().unwrap_or("bg.png").to_string();
            let Ok(data) = field.bytes().await else {
                return json_error(StatusCode::BAD_REQUEST, "Failed reading background image");
            };
            if data.len() > MAX_BG_BYTES {
                return json_error(StatusCode::PAYLOAD_TOO_LARGE, "Background image exceeds 15 MB limit");
            }
            file_info = Some((orig, data.to_vec()));
        }
    }

    let Some((orig_name, bytes)) = file_info else {
        return json_error(StatusCode::BAD_REQUEST, "No image file provided");
    };
    let ext = Path::new(&orig_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Unsupported image format (allowed: .png, .jpg, .jpeg, .webp)",
        );
    }
    let stem = Path::new(&orig_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Background");
    let display_name = if custom_name.is_empty() {
        slug_family(stem)
    } else {
        slug_family(&custom_name)
    };
    let stored_name = format!("{}.{}", uuid::Uuid::new_v4().simple(), ext);
    let dest = sub_dir(&state, "backgrounds").join(&stored_name);
    if let Err(e) = tokio::fs::write(&dest, &bytes).await {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, format!("Failed saving background: {e}"));
    }
    match state
        .app_db
        .add_reader_bg(&display_name, &stored_name, bytes.len() as i64)
    {
        Ok(id) => (
            StatusCode::CREATED,
            Json(serde_json::json!({
                "ok": true,
                "id": id,
                "name": display_name,
                "url": format!("/reader-bg/{stored_name}"),
            })),
        )
            .into_response(),
        Err(e) => {
            let _ = tokio::fs::remove_file(&dest).await;
            json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
        }
    }
}

async fn admin_delete_bg(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state.app_db.delete_reader_bg(id) {
        Ok(Some(fname)) => {
            if is_safe_filename(&fname) {
                let _ = tokio::fs::remove_file(sub_dir(&state, "backgrounds").join(fname)).await;
            }
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(None) => json_error(StatusCode::NOT_FOUND, "Background not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// =========================================================================
// Offline Dictionaries (MDX / BGL / JSON -> per-dict SQLite index)
// =========================================================================

fn build_sqlite_index(src_path: &Path, format: &str, idx_path: &Path) -> shelf_core::CwResult<(String, usize)> {
    let conn = Connection::open(idx_path)?;
    conn.execute_batch(
        "PRAGMA journal_mode=OFF;
         PRAGMA synchronous=OFF;
         CREATE TABLE entries (
             headword_lc TEXT NOT NULL,
             headword TEXT NOT NULL,
             definition TEXT NOT NULL
         );
         BEGIN TRANSACTION;",
    )?;

    let mut parse_err: Option<String> = None;
    let info = match parse_dictionary_file(src_path, format, |hw, def| {
        if parse_err.is_some() {
            return;
        }
        let hw_lc = hw.to_lowercase();
        if let Err(e) = conn.execute(
            "INSERT INTO entries (headword_lc, headword, definition) VALUES (?, ?, ?)",
            &[
                SqlValue::Text(hw_lc),
                SqlValue::Text(hw.to_string()),
                SqlValue::Text(def.to_string()),
            ],
        ) {
            parse_err = Some(e.to_string());
        }
    }) {
        Ok(info) => info,
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK;");
            drop(conn);
            let _ = std::fs::remove_file(idx_path);
            return Err(e);
        }
    };

    if let Some(err) = parse_err {
        let _ = conn.execute_batch("ROLLBACK;");
        drop(conn);
        let _ = std::fs::remove_file(idx_path);
        return Err(shelf_core::CwError::Internal(err));
    }

    conn.execute_batch(
        "COMMIT;
         CREATE INDEX idx_entries_hw ON entries (headword_lc);",
    )?;
    Ok((info.title, info.entries))
}

fn query_sqlite_index(idx_path: &Path, word: &str, limit: usize) -> Vec<(String, String)> {
    let Ok(conn) = Connection::open(idx_path) else {
        return Vec::new();
    };
    let lower = word.trim().to_lowercase();
    if lower.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();
    if let Ok(rows) = conn.query_rows(
        "SELECT headword, definition FROM entries WHERE headword_lc = ? LIMIT ?",
        &[SqlValue::Text(lower.clone()), SqlValue::Integer(limit as i64)],
    ) {
        for r in rows {
            results.push((
                r[0].as_string().unwrap_or_default(),
                r[1].as_string().unwrap_or_default(),
            ));
        }
    }
    if results.is_empty() {
        let pattern = format!("{lower}%");
        if let Ok(rows) = conn.query_rows(
            "SELECT headword, definition FROM entries WHERE headword_lc LIKE ? ORDER BY length(headword_lc) ASC LIMIT ?",
            &[SqlValue::Text(pattern), SqlValue::Integer(limit.min(3) as i64)],
        ) {
            for r in rows {
                results.push((
                    r[0].as_string().unwrap_or_default(),
                    r[1].as_string().unwrap_or_default(),
                ));
            }
        }
    }
    results
}

async fn list_enabled_dicts(State(state): State<AppState>) -> Response {
    let items: Vec<_> = state
        .app_db
        .list_dictionaries(true)
        .unwrap_or_default()
        .into_iter()
        .map(|d| {
            serde_json::json!({
                "id": d["id"],
                "name": d["name"],
                "format": d["format"],
                "entries_count": d["entries_count"],
            })
        })
        .collect();
    Json(serde_json::json!({ "items": items })).into_response()
}

#[derive(Deserialize)]
struct DictLookupQuery {
    q: String,
    #[serde(default)]
    dict_id: Option<i64>,
}

async fn dict_lookup(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<DictLookupQuery>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) {
        return r;
    }
    let word = q.q.trim().to_string();
    if word.is_empty() {
        return Json(serde_json::json!({ "word": "", "results": [] })).into_response();
    }
    let dicts = state.app_db.list_dictionaries(true).unwrap_or_default();
    let targets: Vec<_> = dicts
        .into_iter()
        .filter(|d| q.dict_id.map(|id| d["id"].as_i64() == Some(id)).unwrap_or(true))
        .collect();

    let results = tokio::task::spawn_blocking(move || {
        let mut groups = Vec::new();
        for d in targets {
            let Some(ipath) = d["index_path"].as_str() else { continue };
            let p = Path::new(ipath);
            if !p.is_file() {
                continue;
            }
            let hits = query_sqlite_index(p, &word, 4);
            if !hits.is_empty() {
                let entries: Vec<_> = hits
                    .into_iter()
                    .map(|(hw, def)| serde_json::json!({ "headword": hw, "html": def }))
                    .collect();
                groups.push(serde_json::json!({
                    "dict_id": d["id"],
                    "dict_name": d["name"],
                    "format": d["format"],
                    "entries": entries,
                }));
            }
        }
        groups
    })
    .await
    .unwrap_or_default();

    Json(serde_json::json!({ "word": q.q.trim(), "results": results })).into_response()
}

async fn admin_list_dictionaries(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state.app_db.list_dictionaries(false) {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn admin_upload_dictionary(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    mut mp: Multipart,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let mut custom_name = String::new();
    let mut file_info: Option<(String, Vec<u8>)> = None;

    while let Ok(Some(field)) = mp.next_field().await {
        let fname = field.name().unwrap_or("").to_string();
        if fname == "name" {
            if let Ok(txt) = field.text().await {
                custom_name = txt.trim().to_string();
            }
        } else if fname == "file" || fname == "dictionary" {
            let orig = field.file_name().unwrap_or("dict.mdx").to_string();
            let Ok(data) = field.bytes().await else {
                return json_error(StatusCode::BAD_REQUEST, "Failed reading dictionary file");
            };
            if data.len() > MAX_DICT_BYTES {
                return json_error(StatusCode::PAYLOAD_TOO_LARGE, "Dictionary file exceeds 250 MB limit");
            }
            file_info = Some((orig, data.to_vec()));
        }
    }

    let Some((orig_name, bytes)) = file_info else {
        return json_error(StatusCode::BAD_REQUEST, "No dictionary file provided");
    };
    let ext = Path::new(&orig_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "mdx" | "bgl" | "json") {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Unsupported dictionary format (allowed: .mdx, .bgl, .json)",
        );
    }

    let dir = sub_dir(&state, "dictionaries");
    let uid = uuid::Uuid::new_v4().simple().to_string();
    let stored_name = format!("{uid}.{ext}");
    let src_path = dir.join(&stored_name);
    let idx_path = dir.join(format!("{uid}.sqlite"));
    let size_bytes = bytes.len() as i64;

    if let Err(e) = tokio::fs::write(&src_path, &bytes).await {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, format!("Failed saving dictionary: {e}"));
    }

    let src_clone = src_path.clone();
    let idx_clone = idx_path.clone();
    let ext_clone = ext.clone();
    let parsed = tokio::task::spawn_blocking(move || build_sqlite_index(&src_clone, &ext_clone, &idx_clone))
        .await;

    let (detected_title, entries_count) = match parsed {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => {
            let _ = tokio::fs::remove_file(&src_path).await;
            let _ = tokio::fs::remove_file(&idx_path).await;
            return json_error(StatusCode::BAD_REQUEST, e.to_string());
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(&src_path).await;
            let _ = tokio::fs::remove_file(&idx_path).await;
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, format!("Index task failed: {e}"));
        }
    };

    if entries_count == 0 {
        let _ = tokio::fs::remove_file(&src_path).await;
        let _ = tokio::fs::remove_file(&idx_path).await;
        return json_error(StatusCode::BAD_REQUEST, "No dictionary entries found in file");
    }

    let stem = Path::new(&orig_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Dictionary");
    let final_name = if !custom_name.is_empty() {
        custom_name
    } else if !detected_title.is_empty() {
        detected_title
    } else {
        stem.to_string()
    };

    match state.app_db.add_dictionary(
        &final_name,
        &ext,
        &stored_name,
        &idx_path.to_string_lossy(),
        entries_count as i64,
        size_bytes,
    ) {
        Ok(id) => (
            StatusCode::CREATED,
            Json(serde_json::json!({
                "ok": true,
                "id": id,
                "name": final_name,
                "format": ext,
                "entries_count": entries_count,
            })),
        )
            .into_response(),
        Err(e) => {
            let _ = tokio::fs::remove_file(&src_path).await;
            let _ = tokio::fs::remove_file(&idx_path).await;
            json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
        }
    }
}

#[derive(Deserialize)]
struct UpdateDictBody {
    name: Option<String>,
    enabled: Option<bool>,
    priority: Option<i64>,
}

async fn admin_update_dictionary(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<UpdateDictBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state
        .app_db
        .update_dictionary(id, body.name.as_deref(), body.enabled, body.priority)
    {
        Ok(true) => Json(serde_json::json!({ "ok": true })).into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Dictionary not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn admin_delete_dictionary(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state.app_db.delete_dictionary(id) {
        Ok(Some((fname, ipath))) => {
            if is_safe_filename(&fname) {
                let _ = tokio::fs::remove_file(sub_dir(&state, "dictionaries").join(fname)).await;
            }
            if !ipath.is_empty() {
                let _ = tokio::fs::remove_file(ipath).await;
            }
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(None) => json_error(StatusCode::NOT_FOUND, "Dictionary not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_font_variant_grouping() {
        assert_eq!(parse_font_variant("Merriweather-Regular"), ("Merriweather".into(), 400, "normal"));
        assert_eq!(parse_font_variant("Merriweather-Bold"), ("Merriweather".into(), 700, "normal"));
        assert_eq!(parse_font_variant("Merriweather-Italic"), ("Merriweather".into(), 400, "italic"));
        assert_eq!(parse_font_variant("Merriweather-BoldItalic"), ("Merriweather".into(), 700, "italic"));
        assert_eq!(parse_font_variant("Merriweather-Bold-Italic"), ("Merriweather".into(), 700, "italic"));
        assert_eq!(parse_font_variant("Literata_18pt-SemiBoldItalic"), ("Literata".into(), 600, "italic"));
        assert_eq!(parse_font_variant("LoraBoldItalic"), ("Lora".into(), 700, "italic"));
        assert_eq!(parse_font_variant("Inter-VariableFont_opsz,wght"), ("Inter".into(), 0, "normal"));
        assert_eq!(parse_font_variant("Inter-Italic-VariableFont_opsz,wght"), ("Inter".into(), 0, "italic"));
        assert_eq!(css_family_for("Merriweather"), css_family_for("merriweather"));
        assert_eq!(css_family_for("Source Serif"), "ShelfCustom_sourceserif");
    }
}
