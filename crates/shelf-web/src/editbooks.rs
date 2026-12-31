use std::collections::HashMap;
use std::path::Path;

use axum::extract::{Form, Multipart, Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};

use shelf_core::{constants, escape::escape_xml};
use shelf_db::BookUpdate;
use shelf_media::converter::{
    convert_ebook, convert_epub_to_kepub, embed_metadata, extract_cbr_cover,
    resolve_calibredb_bin, resolve_converter_bin, resolve_kepubify_bin,
};
use shelf_media::uploader::{calibre_safe_filename, is_allowed_upload_extension};
use shelf_media::{clean_html::clean_html, embed_metadata_native, extract_metadata, EmbedMetadata, EmbedOutcome};

use crate::auth::{json_error, require_api_user, require_html_user, MaybeConnectInfo};
use crate::state::AppState;
use crate::templates::render_theme_layout;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/upload",
            post(upload_book).layer(axum::extract::DefaultBodyLimit::max(512 * 1024 * 1024)),
        )
        .route("/admin/book/{book_id}", get(edit_book_form).post(edit_book_submit))
        .route("/admin/book/convert/{book_id}", post(convert_book))
        .route("/admin/book/uploadcover/{book_id}", post(upload_cover))
        .route("/delete/{book_id}", post(delete_book))
        .route("/delete/{book_id}/{book_format}", post(delete_book_format))
        .route("/ajax/deletebook", post(ajax_delete_book))
}

async fn upload_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    mut multipart: Multipart,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if !user.can_upload() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Upload permission required");
    }
    let cfg = state.config.read().clone();
    if cfg.config_uploading != 1 && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Uploading is disabled");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };

    let mut uploaded_ids = Vec::new();
    while let Ok(Some(field)) = multipart.next_field().await {
        let Some(orig_name) = field.file_name().map(String::from) else {
            continue;
        };
        if !is_allowed_upload_extension(&orig_name, &cfg.config_upload_formats) {
            return json_error(StatusCode::BAD_REQUEST, format!("Extension not allowed: {orig_name}"));
        }
        let ext = Path::new(&orig_name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let Ok(bytes) = field.bytes().await else {
            return json_error(StatusCode::BAD_REQUEST, "Failed reading upload payload");
        };

        let Ok(tmp) = tempfile::Builder::new().suffix(&format!(".{ext}")).tempfile() else {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Temp file error");
        };
        if std::fs::write(tmp.path(), &bytes).is_err() {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed writing temp file");
        }

        let mut meta = extract_metadata(tmp.path(), &ext);
        if ext == "cbr" && meta.cover.is_none() {
            if let Some(unrar_dir) = cfg.config_rarfile_location.as_deref() {
                meta.cover = extract_cbr_cover(unrar_dir, tmp.path());
            }
        }
        let update = BookUpdate {
            title: meta.title.clone(),
            authors: meta.authors.clone(),
            tags: meta.tags.clone(),
            series: meta.series.clone(),
            series_index: meta.series_index,
            publisher: meta.publisher.clone(),
            languages: meta.languages.clone(),
            rating: None,
            comments: if meta.description.is_empty() { None } else { Some(meta.description.clone()) },
            pubdate: meta.pubdate.clone(),
        };

        let first_author = meta.authors.first().map(|s| s.as_str()).unwrap_or("Unknown");
        let ascii_names = cfg.config_unicode_filename;
        let author_dir = calibre_safe_filename(first_author, 96, ascii_names);
        let title_dir = calibre_safe_filename(&meta.title, 96, ascii_names);
        let title_stem = format!(
            "{} - {}",
            calibre_safe_filename(&meta.title, 42, ascii_names),
            calibre_safe_filename(first_author, 42, ascii_names),
        );
        let temp_rel = format!("{author_dir}/{title_dir}");
        let book_id = match db.insert_book(&update, &temp_rel, &ext, &title_stem, bytes.len() as i64, meta.cover.is_some()) {
            Ok(id) => id,
            Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        };

        let final_rel = format!("{author_dir}/{title_dir} ({book_id})");
        let final_dir = db.library_dir().join(&final_rel);
        if std::fs::create_dir_all(&final_dir).is_err() {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Cannot create library folder");
        }
        let dest_file = final_dir.join(format!("{title_stem}.{ext}"));
        if std::fs::write(&dest_file, &bytes).is_err() {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Cannot write book file");
        }
        if let Some(ref cover_bytes) = meta.cover {
            let _ = std::fs::write(final_dir.join("cover.jpg"), cover_bytes);
        }
        let _ = db.update_book_path(book_id, &final_rel);
        if meta.isbn.is_some() || !meta.identifiers.is_empty() {
            let idents: Vec<(String, String)> = meta
                .identifiers
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let _ = db.set_book_identifiers(book_id, meta.isbn.as_deref(), &idents);
        }
        write_metadata_opf(&db, book_id);
        let task_id = state.tasks.enqueue(&user.name, "Upload", &format!("Uploaded {}", meta.title));
        state.tasks.mark_finished(&task_id, &format!("Book #{book_id} added"));
        uploaded_ids.push(book_id);
    }

    if uploaded_ids.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "No valid ebook file uploaded");
    }
    let first_id = uploaded_ids[0];
    Json(serde_json::json!({
        "ok": true,
        "book_ids": uploaded_ids,
        "location": format!("/admin/book/{first_id}")
    }))
    .into_response()
}

async fn edit_book_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(book_id): AxumPath<i64>,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, &format!("/admin/book/{book_id}")) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.can_edit() && !user.is_admin() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(book) = db.get_book(book_id).ok().flatten() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let authors = book.authors.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(" & ");
    let tags = book.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ");
    let series = book.series.as_ref().map(|s| s.name.as_str()).unwrap_or("");
    let publisher = book.publishers.first().map(|p| p.name.as_str()).unwrap_or("");
    let langs = book.languages.join(", ");
    let comments = book.comments.as_deref().unwrap_or("");
    let custom_cols = db.get_custom_columns(cfg.config_read_column).unwrap_or_default();
    let custom_vals: std::collections::HashMap<String, String> = db
        .get_custom_column_values(book_id, cfg.config_read_column)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let mut custom_inputs = String::new();
    for c in &custom_cols {
        let val = custom_vals.get(&c.name).map(|s| s.as_str()).unwrap_or("");
        custom_inputs.push_str(&format!(
            r#"<div class="col-md-4"><label class="form-label">{}</label><input class="form-control" name="custom_column_{}" value="{}"></div>"#,
            escape_xml(&c.name),
            c.id,
            escape_xml(val)
        ));
    }
    let body = format!(
        r#"<div class="card border-0 shadow-sm"><div class="card-body">
<h2 class="h4 mb-3">Edit Book: {}</h2>
<form method="POST" action="/admin/book/{book_id}" class="row g-3">
  <div class="col-md-6"><label class="form-label">Title</label><input class="form-control" name="title" value="{}" required></div>
  <div class="col-md-6"><label class="form-label">Authors (&amp;-separated)</label><input class="form-control" name="authors" value="{}"></div>
  <div class="col-md-6"><label class="form-label">Tags (comma-separated)</label><input class="form-control" name="tags" value="{}"></div>
  <div class="col-md-4"><label class="form-label">Series</label><input class="form-control" name="series" value="{}"></div>
  <div class="col-md-2"><label class="form-label">Series Index</label><input class="form-control" name="series_index" value="{}"></div>
  <div class="col-md-4"><label class="form-label">Publisher</label><input class="form-control" name="publisher" value="{}"></div>
  <div class="col-md-4"><label class="form-label">Languages</label><input class="form-control" name="languages" value="{}"></div>
  <div class="col-md-4"><label class="form-label">Rating (0-10)</label><input class="form-control" type="number" min="0" max="10" name="rating" value="{}"></div>
  {custom_inputs}
  <div class="col-12"><label class="form-label">Description</label><textarea class="form-control" rows="5" name="comments">{}</textarea></div>
  <div class="col-12 d-flex gap-2">
    <button class="btn btn-primary" type="submit">Save</button>
    <a class="btn btn-outline-secondary" href="/book/{book_id}">Cancel</a>
  </div>
</form>
<hr/>
<h3 class="h5 mb-2">Convert Format (Calibre ebook-convert / kepubify)</h3>
<form method="POST" action="/admin/book/convert/{book_id}" class="row g-2 align-items-end mb-3">
  <div class="col-auto">
    <label class="form-label small">From</label>
    <select class="form-select form-select-sm" name="book_format_from">{}</select>
  </div>
  <div class="col-auto">
    <label class="form-label small">To</label>
    <select class="form-select form-select-sm" name="book_format_to">{}</select>
  </div>
  <div class="col-auto"><button class="btn btn-outline-primary btn-sm" type="submit">Convert</button></div>
</form>
<hr/>
<form method="POST" action="/delete/{book_id}" onsubmit="return confirm('Delete this book?');">
  <button class="btn btn-danger btn-sm" type="submit">Delete Book</button>
</form></div></div>"#,
        escape_xml(&book.title),
        escape_xml(&book.title),
        escape_xml(&authors),
        escape_xml(&tags),
        escape_xml(series),
        book.series_index,
        escape_xml(publisher),
        escape_xml(&langs),
        book.rating.unwrap_or(0),
        escape_xml(comments),
        book.formats
            .iter()
            .map(|f| format!(
                "<option value=\"{}\">{}</option>",
                escape_xml(&f.format.to_ascii_lowercase()),
                escape_xml(&f.format)
            ))
            .collect::<Vec<_>>()
            .join(""),
        constants::EXTENSIONS_CONVERT_TO
            .iter()
            .chain(std::iter::once(&"kepub"))
            .map(|f| format!("<option value=\"{f}\">{}</option>", f.to_ascii_uppercase()))
            .collect::<Vec<_>>()
            .join(""),
    );
    Html(render_theme_layout(&cfg, "Edit Book", Some(&user), &shelves, "", &body)).into_response()
}

/// Safely relocate a book's directory and rename its format files to match updated title/author,
/// mirroring `cps/helper.py:update_dir_structure`. Logs and keeps the old path on any error/collision.
pub(crate) fn relocate_book_dir_on_metadata_change(
    db: &shelf_db::CalibreDb,
    book_id: i64,
    cfg: &shelf_core::AppConfig,
) {
    let Ok(Some(book)) = db.get_book(book_id) else {
        return;
    };
    let first_author = book
        .authors
        .first()
        .map(|a| a.name.as_str())
        .unwrap_or("Unknown");
    let ascii_names = cfg.config_unicode_filename;
    let new_author_dir = calibre_safe_filename(first_author, 96, ascii_names);
    let new_title_dir = calibre_safe_filename(&book.title, 96, ascii_names);
    let new_rel = format!("{new_author_dir}/{new_title_dir} ({book_id})");
    let new_stem = format!(
        "{} - {}",
        calibre_safe_filename(&book.title, 42, ascii_names),
        calibre_safe_filename(first_author, 42, ascii_names),
    );

    let lib_dir = db.library_dir();
    let old_dir = lib_dir.join(&book.path);
    if !old_dir.is_dir() {
        return;
    }

    let mut active_dir = old_dir.clone();
    if book.path != new_rel {
        let new_dir = lib_dir.join(&new_rel);
        if !new_dir.exists() {
            if let Some(parent) = new_dir.parent() {
                if std::fs::create_dir_all(parent).is_ok() {
                    if std::fs::rename(&old_dir, &new_dir).is_ok() {
                        let _ = db.update_book_path(book_id, &new_rel);
                        // Remove old author folder if now empty (safe: `remove_dir` refuses non-empty dirs)
                        if let Some(old_parent) = old_dir.parent() {
                            if old_parent != lib_dir {
                                let _ = std::fs::remove_dir(old_parent);
                            }
                        }
                        active_dir = new_dir;
                    } else {
                        tracing::warn!(book_id, from = %old_dir.display(), to = %new_dir.display(), "Failed relocating book folder");
                    }
                }
            }
        }
    }

    // Rename format files inside the active folder when stem changes.
    for fmt in &book.formats {
        if fmt.name == new_stem {
            continue;
        }
        let ext = fmt.format.to_ascii_lowercase();
        let old_file = active_dir.join(format!("{}.{}", fmt.name, ext));
        let new_file = active_dir.join(format!("{}.{}", new_stem, ext));
        if old_file.is_file() && !new_file.exists() {
            if std::fs::rename(&old_file, &new_file).is_ok() {
                let size = std::fs::metadata(&new_file)
                    .map(|m| m.len() as i64)
                    .unwrap_or(fmt.uncompressed_size);
                let _ = db.add_book_format(book_id, &fmt.format, &new_stem, size);
            }
        }
    }
}

/// Write/refresh Calibre-compatible `metadata.opf` inside the book's folder.
pub(crate) fn write_metadata_opf(db: &shelf_db::CalibreDb, book_id: i64) {
    let Ok(Some(book)) = db.get_book(book_id) else {
        return;
    };
    let dir = db.library_dir().join(&book.path);
    if !dir.is_dir() {
        return;
    }
    let authors: Vec<String> = book.authors.iter().map(|a| a.name.clone()).collect();
    let tags: Vec<String> = book.tags.iter().map(|t| t.name.clone()).collect();
    let opf = shelf_services::generate_opf_xml(&shelf_services::OpfMetadata {
        uuid: &book.uuid,
        title: &book.title,
        title_sort: &book.sort,
        authors: &authors,
        tags: &tags,
        series: book.series.as_ref().map(|s| s.name.as_str()),
        series_index: book.series_index,
        publisher: book.publishers.first().map(|p| p.name.as_str()),
        languages: &book.languages,
        description: book.comments.as_deref(),
        pubdate: &book.pubdate,
        rating: book.rating,
    });
    let _ = std::fs::write(dir.join("metadata.opf"), opf);
}

/// Enqueue a background task that embeds metadata from `metadata.db` back into the book's files.
/// Uses pure-Rust writers first for EPUB/KEPUB/PDF/MP3/FLAC (no `calibredb` needed), and falls back
/// to `calibredb embed_metadata` only for formats not yet handled natively (e.g. MOBI/AZW/AZW3/M4A/OGG).
pub(crate) fn enqueue_embed_metadata_task(
    state: &AppState,
    user_name: &str,
    book_id: i64,
    db: &shelf_db::CalibreDb,
    cfg: &shelf_core::AppConfig,
) {
    if !cfg.config_embed_metadata {
        return;
    }
    write_metadata_opf(db, book_id);
    let Ok(Some(book)) = db.get_book(book_id) else {
        return;
    };
    let mut files: Vec<(std::path::PathBuf, String)> = Vec::new();
    for f in &book.formats {
        if let Ok(Some((path, _))) = db.resolve_book_file(book_id, &f.format) {
            files.push((path, f.format.to_ascii_lowercase()));
        }
    }
    if files.is_empty() {
        return;
    }
    let cover = db
        .resolve_cover_file(book_id)
        .ok()
        .flatten()
        .and_then(|p| std::fs::read(p).ok());
    let embed_meta = EmbedMetadata {
        title: book.title.clone(),
        authors: book.authors.iter().map(|a| a.name.clone()).collect(),
        publisher: book.publishers.first().map(|p| p.name.clone()),
        description: book.comments.clone(),
        tags: book.tags.iter().map(|t| t.name.clone()).collect(),
        series: book.series.as_ref().map(|s| s.name.clone()),
        series_index: book.series_index,
        languages: book.languages.clone(),
        pubdate: if book.pubdate.trim().is_empty() {
            None
        } else {
            Some(book.pubdate.clone())
        },
        isbn: {
            let s = book.isbn.trim();
            if s.is_empty() {
                book.identifiers
                    .iter()
                    .find(|i| i.id_type.eq_ignore_ascii_case("isbn"))
                    .map(|i| i.val.clone())
            } else {
                Some(s.to_string())
            }
        },
        identifiers: book
            .identifiers
            .iter()
            .map(|i| (i.id_type.to_ascii_lowercase(), i.val.clone()))
            .collect(),
        rights: None,
        source: None,
        cover,
        cover_mime: Some("image/jpeg".to_string()),
    };

    let bins = cfg.config_binariesdir.clone().unwrap_or_default();
    let has_calibredb = resolve_calibredb_bin(&bins).is_some();
    let lib_dir = db.library_dir().to_path_buf();
    let override_db = if db.is_split() {
        Some(db.metadata_dir().join("metadata.db"))
    } else {
        None
    };
    let task_id = state
        .tasks
        .enqueue(user_name, "Embed Metadata", &format!("Book #{book_id}"));
    let worker = state.tasks.clone();
    tokio::task::spawn_blocking(move || {
        worker.mark_running(&task_id, 20);
        let mut embedded = Vec::new();
        let mut needs_calibredb = Vec::new();
        let mut errors = Vec::new();

        for (path, fmt) in &files {
            match embed_metadata_native(path, fmt, &embed_meta) {
                Ok(EmbedOutcome::Embedded { method }) => embedded.push(format!("{fmt} ({method})")),
                Ok(EmbedOutcome::Unsupported) => needs_calibredb.push(fmt.clone()),
                Err(e) => {
                    errors.push(format!("{fmt}: {e}"));
                    needs_calibredb.push(fmt.clone());
                }
            }
        }

        if !needs_calibredb.is_empty() && has_calibredb {
            match embed_metadata(&bins, &lib_dir, book_id, override_db.as_deref()) {
                Ok(()) => embedded.push(format!("{} (calibredb)", needs_calibredb.join(", "))),
                Err(e) => errors.push(format!("calibredb: {e}")),
            }
        }

        if !embedded.is_empty() {
            let mut msg = format!("Embedded: {}", embedded.join(", "));
            if !errors.is_empty() {
                msg.push_str(&format!(" | warnings: {}", errors.join("; ")));
            }
            worker.mark_finished(&task_id, &msg);
        } else if !errors.is_empty() {
            worker.mark_failed(&task_id, &errors.join("; "));
        } else {
            worker.mark_finished(
                &task_id,
                &format!(
                    "Skipped unsupported formats (install calibredb for: {})",
                    needs_calibredb.join(", ")
                ),
            );
        }
    });
}

async fn edit_book_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(book_id): AxumPath<i64>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, &format!("/admin/book/{book_id}")) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.can_edit() && !user.is_admin() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let update = BookUpdate {
        title: form.get("title").map(|s| s.trim().to_string()).unwrap_or_default(),
        authors: form
            .get("authors")
            .map(|s| s.split('&').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
            .unwrap_or_default(),
        tags: form
            .get("tags")
            .map(|s| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
            .unwrap_or_default(),
        series: form.get("series").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        series_index: form.get("series_index").and_then(|s| s.parse().ok()).unwrap_or(1.0),
        publisher: form.get("publisher").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        languages: form
            .get("languages")
            .map(|s| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
            .unwrap_or_default(),
        rating: form.get("rating").and_then(|s| s.parse().ok()).filter(|&r| r > 0),
        comments: form.get("comments").map(|s| clean_html(s)).filter(|s| !s.trim().is_empty()),
        pubdate: form.get("pubdate").cloned(),
    };
    if let Err(e) = db.update_book_metadata(book_id, &update) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let cfg = state.config.read().clone();
    // Save edited Calibre custom column values (`custom_column_<id>`)
    if let Ok(cols) = db.get_custom_columns(cfg.config_read_column) {
        for c in cols {
            let key = format!("custom_column_{}", c.id);
            if let Some(val) = form.get(&key) {
                let _ = db.set_custom_column_value(book_id, c.id, &c.datatype, val);
            }
        }
    }
    relocate_book_dir_on_metadata_change(&db, book_id, &cfg);
    enqueue_embed_metadata_task(&state, &user.name, book_id, &db, &cfg);
    Redirect::to(&format!("/book/{book_id}")).into_response()
}

async fn upload_cover(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(book_id): AxumPath<i64>,
    mut multipart: Multipart,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if !user.can_edit() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Edit permission required");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Some(book) = db.get_book(book_id).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Book not found");
    };
    while let Ok(Some(field)) = multipart.next_field().await {
        if let Ok(bytes) = field.bytes().await {
            if !bytes.is_empty() {
                let cover_path = db.library_dir().join(&book.path).join("cover.jpg");
                let _ = std::fs::write(cover_path, &bytes);
                let _ = db.update_book_cover_flag(book_id, true);
                return Json(serde_json::json!({ "ok": true })).into_response();
            }
        }
    }
    json_error(StatusCode::BAD_REQUEST, "No cover image provided")
}

async fn convert_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(book_id): AxumPath<i64>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if !user.can_edit() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Edit permission required");
    }
    let from_fmt = form.get("book_format_from").map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let to_fmt = form.get("book_format_to").map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let cfg = state.config.read().clone();
    let converter_path = cfg.config_converterpath.clone().unwrap_or_default();
    let binaries_dir = cfg.config_binariesdir.clone().unwrap_or_default();
    let kepubify_path = cfg.config_kepubifypath.clone().unwrap_or_default();
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Some((input_path, filename)) = db.resolve_book_file(book_id, &from_fmt).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Source format not found");
    };
    let stem = Path::new(&filename).file_stem().and_then(|s| s.to_str()).unwrap_or("book").to_string();
    let out_path = input_path.with_extension(&to_fmt);
    let out_dir = out_path.parent().map(Path::to_path_buf).unwrap_or_else(|| db.library_dir().to_path_buf());
    let task_id = state.tasks.enqueue(&user.name, "Convert", &format!("{filename} -> {to_fmt}"));
    let worker = state.tasks.clone();
    let use_kepubify = from_fmt == "epub" && to_fmt == "kepub";
    let default_engine = state.app_db.default_convert_engine();
    tokio::task::spawn_blocking(move || {
        worker.mark_running(&task_id, 20);
        let res = if use_kepubify {
            if let Some(kbin) = resolve_kepubify_bin(&kepubify_path) {
                convert_epub_to_kepub(&kbin, &input_path, &out_dir, &out_path)
            } else if let Some(cbin) = resolve_converter_bin(&converter_path, &binaries_dir) {
                convert_ebook(&cbin, &input_path, &out_path)
            } else {
                Err(shelf_core::CwError::Config("Neither kepubify nor ebook-convert binary found".into()))
            }
        } else if default_engine != "calibre" && shelf_media::converter::boko_supports_conversion(&from_fmt, &to_fmt) {
            shelf_media::converter::convert_with_boko(&input_path, &from_fmt, &out_path, &to_fmt)
        } else if let Some(cbin) = resolve_converter_bin(&converter_path, &binaries_dir) {
            convert_ebook(&cbin, &input_path, &out_path)
        } else {
            Err(shelf_core::CwError::Config("Calibre ebook-convert binary not configured or missing".into()))
        };
        match res {
            Ok(()) => {
                let size = std::fs::metadata(&out_path).map(|m| m.len() as i64).unwrap_or(0);
                let _ = db.add_book_format(book_id, &to_fmt, &stem, size);
                worker.mark_finished(&task_id, "Conversion complete");
            }
            Err(e) => worker.mark_failed(&task_id, &e.to_string()),
        }
    });
    Json(serde_json::json!({ "ok": true, "message": "Conversion queued" })).into_response()
}

async fn delete_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(book_id): AxumPath<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if !user.can_delete() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Delete permission required");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let _ = db.delete_book(book_id);
    let _ = state.app_db.delete_download(book_id);
    Redirect::to("/").into_response()
}

async fn delete_book_format(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((book_id, book_format)): AxumPath<(i64, String)>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if !user.can_delete() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Delete permission required");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let _ = db.delete_book_format(book_id, &book_format);
    Redirect::to(&format!("/admin/book/{book_id}")).into_response()
}

async fn ajax_delete_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if !user.can_delete() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Delete permission required");
    }
    let Some(book_id) = form.get("bookid").and_then(|s| s.parse::<i64>().ok()) else {
        return json_error(StatusCode::BAD_REQUEST, "Missing bookid");
    };
    if let Some(db) = state.current_calibre_db() {
        let _ = db.delete_book(book_id);
        let _ = state.app_db.delete_download(book_id);
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}
