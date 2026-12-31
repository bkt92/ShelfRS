use std::collections::HashMap;

use axum::body::Body;
use axum::extract::{Form, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use shelf_auth::hash_password;
use shelf_core::{constants, escape::escape_xml, iso_languages, mime::mime_for_extension, validation, Pagination};
use shelf_db::BookFilter;

use crate::auth::{require_api_user, require_html_user, require_html_user_or_anon, MaybeConnectInfo};
use crate::state::AppState;
use crate::templates::{render_books_grid_page, render_theme_layout};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/page/{page}", get(home_page))
        .route("/table", get(book_table))
        .route("/ajax/listbooks", get(ajax_listbooks))
        .route("/ajax/table_settings", post(ajax_noop_ok))
        .route("/ajax/view", post(ajax_noop_ok))
        .route("/ajax/toggleread/{book_id}", post(ajax_toggleread))
        .route("/ajax/togglearchived/{book_id}", post(ajax_togglearchived))
        .route("/ajax/bookmark/{book_id}/{book_format}", post(ajax_bookmark))
        .route("/author", get(list_authors_page))
        .route("/publisher", get(list_publishers_page))
        .route("/category", get(list_categories_page))
        .route("/series", get(list_series_page))
        .route("/ratings", get(list_ratings_page))
        .route("/formats", get(list_formats_page))
        .route("/language", get(list_languages_page))
        .route("/hot", get(list_hot_page))
        .route("/rated", get(list_rated_page))
        .route("/discover", get(list_discover_page))
        .route("/readbooks", get(list_read_page))
        .route("/unreadbooks", get(list_unread_page))
        .route("/archived", get(list_archived_page))
        .route("/downloadlist", get(list_downloads_page))
        .route("/get_authors_json", get(get_authors_json))
        .route("/get_publishers_json", get(get_publishers_json))
        .route("/get_tags_json", get(get_tags_json))
        .route("/get_series_json", get(get_series_json))
        .route("/get_languages_json", get(get_languages_json))
        .route("/show/{book_id}/{book_format}", get(show_book_format))
        .route("/show/{book_id}/{book_format}/{anyname}", get(show_book_format_named))
        .route("/download/{book_id}/{book_format}/{anyname}", get(download_book_named))
        .route("/read/{book_id}/{book_format}", get(read_book))
        .route("/ajax/getcomic/{book_id}/{book_format}/{page}", get(ajax_get_comic))
        .route("/get_matching_tags", get(get_matching_tags))
        .route("/cover/{book_id}/{resolution}", get(get_cover_res))
        .route("/series_cover/{series_id}", get(get_series_cover))
        .route("/series_cover/{series_id}/{resolution}", get(get_series_cover_res))
        .route("/send/{book_id}/{book_format}/{convert}", post(send_book_email))
        .route("/reset-password/{token}", get(reset_password_form).post(reset_password_submit))
        .route("/register", get(register_form).post(register_submit))
        .route("/me", get(profile_form).post(profile_submit))
        .route("/stats", get(stats_page))
        .route("/robots.txt", get(robots_txt))
}

#[derive(Deserialize, Default)]
pub struct ListQuery {
    pub page: Option<usize>,
    pub sort: Option<String>,
    pub stored: Option<i64>,
    pub q: Option<String>,
    pub search: Option<String>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
    pub format: Option<String>,
}

async fn ajax_noop_ok() -> Response {
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn robots_txt() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from("User-agent: *\nDisallow: /\n"))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn home_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(page): Path<usize>,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, ci.0, &format!("/page/{page}")) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let per_page = cfg.config_books_per_page.max(1) as usize;
    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    f.offset = page.saturating_sub(1) * per_page;
    f.limit = per_page;
    let (books, total) = state
        .current_calibre_db()
        .and_then(|db| db.query_books_full(&f).ok())
        .unwrap_or_default();
    let pag = Pagination::new(page.max(1), per_page, total);
    Html(render_books_grid_page(&cfg, "Books", &user, &shelves, "", &books, &pag, "/")).into_response()
}

async fn render_entity_list_page(
    state: AppState,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    title: &str,
    route_base: &str,
    items: Vec<(String, String, i64)>,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, ci.0, route_base) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let mut html = format!(r#"<h2 class="h4 mb-3">{}</h2><div class="row row-cols-1 row-cols-md-2 row-cols-lg-3 g-2">"#, escape_xml(title));
    for (name, href, count) in items {
        html.push_str(&format!(
            r#"<div class="col"><a href="{href}" class="list-group-item list-group-item-action d-flex justify-content-between align-items-center p-2 bg-body rounded shadow-sm text-decoration-none"><span>{}</span><span class="badge bg-secondary rounded-pill">{count}</span></a></div>"#,
            escape_xml(&name)
        ));
    }
    html.push_str("</div>");
    Html(render_theme_layout(&cfg, title, Some(&user), &shelves, "", &html)).into_response()
}

async fn render_filtered_books(
    state: AppState,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    title: &str,
    base: &str,
    mut f: BookFilter,
    page: usize,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, ci.0, base) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let per_page = cfg.config_books_per_page.max(1) as usize;
    let uf = BookFilter::for_user_and_config(&user, &cfg);
    f.language = uf.language;
    f.allowed_tags = uf.allowed_tags;
    f.denied_tags = uf.denied_tags;
    f.restricted_column_id = uf.restricted_column_id;
    f.allowed_column_values = uf.allowed_column_values;
    f.denied_column_values = uf.denied_column_values;
    f.offset = page.saturating_sub(1) * per_page;
    f.limit = per_page;
    let (books, total) = state
        .current_calibre_db()
        .and_then(|db| db.query_books_full(&f).ok())
        .unwrap_or_default();
    let pag = Pagination::new(page.max(1), per_page, total);
    Html(render_books_grid_page(&cfg, title, &user, &shelves, "", &books, &pag, base)).into_response()
}

async fn list_authors_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Some(id) = q.stored {
        let f = BookFilter { author_id: Some(id), sort: "new".into(), ..Default::default() };
        return render_filtered_books(state, headers, ci, "Author", &format!("/author?stored={id}"), f, q.page.unwrap_or(1)).await;
    }
    let items = state.current_calibre_db().and_then(|db| db.list_authors().ok()).unwrap_or_default()
        .into_iter().map(|n| (n.name, format!("/author?stored={}", n.id), n.count)).collect();
    render_entity_list_page(state, headers, ci, "Authors", "/author", items).await
}

async fn list_publishers_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Some(id) = q.stored {
        let f = BookFilter { publisher_id: Some(id), sort: "new".into(), ..Default::default() };
        return render_filtered_books(state, headers, ci, "Publisher", &format!("/publisher?stored={id}"), f, q.page.unwrap_or(1)).await;
    }
    let items = state.current_calibre_db().and_then(|db| db.list_publishers(0, 500).ok()).map(|(v, _)| v).unwrap_or_default()
        .into_iter().map(|n| (n.name, format!("/publisher?stored={}", n.id), n.count)).collect();
    render_entity_list_page(state, headers, ci, "Publishers", "/publisher", items).await
}

async fn list_categories_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Some(id) = q.stored {
        let f = BookFilter { tag_id: Some(id), sort: "new".into(), ..Default::default() };
        return render_filtered_books(state, headers, ci, "Category", &format!("/category?stored={id}"), f, q.page.unwrap_or(1)).await;
    }
    let items = state.current_calibre_db().and_then(|db| db.list_tags().ok()).unwrap_or_default()
        .into_iter().map(|n| (n.name, format!("/category?stored={}", n.id), n.count)).collect();
    render_entity_list_page(state, headers, ci, "Categories", "/category", items).await
}

async fn list_series_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Some(id) = q.stored {
        let f = BookFilter { series_id: Some(id), sort: "series".into(), ..Default::default() };
        return render_filtered_books(state, headers, ci, "Series", &format!("/series?stored={id}"), f, q.page.unwrap_or(1)).await;
    }
    let items = state.current_calibre_db().and_then(|db| db.list_series().ok()).unwrap_or_default()
        .into_iter().map(|n| (n.name, format!("/series?stored={}", n.id), n.count)).collect();
    render_entity_list_page(state, headers, ci, "Series", "/series", items).await
}

async fn list_ratings_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Some(id) = q.stored {
        let f = BookFilter { rating_id: Some(id), sort: "new".into(), ..Default::default() };
        return render_filtered_books(state, headers, ci, "Ratings", &format!("/ratings?stored={id}"), f, q.page.unwrap_or(1)).await;
    }
    let items = state.current_calibre_db().and_then(|db| db.list_ratings().ok()).unwrap_or_default()
        .into_iter().map(|(id, rating, count)| (format!("{} Stars", rating / 2), format!("/ratings?stored={id}"), count)).collect();
    render_entity_list_page(state, headers, ci, "Ratings", "/ratings", items).await
}

async fn list_formats_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Some(ref fmt) = q.format {
        let f = BookFilter { format: Some(fmt.clone()), sort: "new".into(), ..Default::default() };
        return render_filtered_books(state, headers, ci, &format!("Format: {fmt}"), &format!("/formats?format={fmt}"), f, q.page.unwrap_or(1)).await;
    }
    let items = state.current_calibre_db().and_then(|db| db.list_formats().ok()).unwrap_or_default()
        .into_iter().map(|(fmt, count)| (fmt.clone(), format!("/formats?format={fmt}"), count)).collect();
    render_entity_list_page(state, headers, ci, "Formats", "/formats", items).await
}

async fn list_languages_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Some(id) = q.stored {
        let f = BookFilter { language_id: Some(id), sort: "new".into(), ..Default::default() };
        return render_filtered_books(state, headers, ci, "Language", &format!("/language?stored={id}"), f, q.page.unwrap_or(1)).await;
    }
    let items = state.current_calibre_db().and_then(|db| db.list_languages().ok()).unwrap_or_default()
        .into_iter().map(|n| (iso_languages::language_name(&n.name), format!("/language?stored={}", n.id), n.count)).collect();
    render_entity_list_page(state, headers, ci, "Languages", "/language", items).await
}

async fn list_hot_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    let ids = state.app_db.list_hot_book_ids(0, 200).unwrap_or_default();
    let f = BookFilter { include_ids: Some(ids), sort: "stored".into(), ..Default::default() };
    render_filtered_books(state, headers, ci, "Hot Books", "/hot", f, q.page.unwrap_or(1)).await
}

async fn list_rated_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    let f = BookFilter { min_rating: Some(9), sort: "new".into(), ..Default::default() };
    render_filtered_books(state, headers, ci, "Best Rated Books", "/rated", f, q.page.unwrap_or(1)).await
}

async fn list_discover_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    let f = BookFilter { random: true, ..Default::default() };
    render_filtered_books(state, headers, ci, "Discover Books", "/discover", f, 1).await
}

async fn list_read_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/readbooks") { Ok(u) => u, Err(r) => return r };
    let ids = state.app_db.get_read_book_ids(user.id).unwrap_or_default();
    let f = BookFilter { include_ids: Some(ids), sort: "new".into(), ..Default::default() };
    render_filtered_books(state, headers, ci, "Read Books", "/readbooks", f, q.page.unwrap_or(1)).await
}

async fn list_unread_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/unreadbooks") { Ok(u) => u, Err(r) => return r };
    let ids = state.app_db.get_read_book_ids(user.id).unwrap_or_default();
    let f = BookFilter { exclude_ids: Some(ids), sort: "new".into(), ..Default::default() };
    render_filtered_books(state, headers, ci, "Unread Books", "/unreadbooks", f, q.page.unwrap_or(1)).await
}

async fn list_archived_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/archived") { Ok(u) => u, Err(r) => return r };
    let ids = state.app_db.get_archived_book_ids(user.id).unwrap_or_default();
    let f = BookFilter { include_ids: Some(ids), sort: "new".into(), ..Default::default() };
    render_filtered_books(state, headers, ci, "Archived Books", "/archived", f, q.page.unwrap_or(1)).await
}

async fn list_downloads_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/downloadlist") { Ok(u) => u, Err(r) => return r };
    let ids = state.app_db.get_download_book_ids(user.id).unwrap_or_default();
    let f = BookFilter { include_ids: Some(ids), sort: "stored".into(), ..Default::default() };
    render_filtered_books(state, headers, ci, "Downloaded Books", "/downloadlist", f, q.page.unwrap_or(1)).await
}

async fn book_table(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, ci.0, "/table") { Ok(u) => u, Err(r) => return r };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    f.limit = 100;
    let (books, total) = state.current_calibre_db().and_then(|db| db.query_books_full(&f).ok()).unwrap_or_default();
    let mut rows = String::new();
    for b in &books {
        let authors = b.authors.iter().map(|a| escape_xml(&a.name)).collect::<Vec<_>>().join(", ");
        let tags = b.tags.iter().map(|t| escape_xml(&t.name)).collect::<Vec<_>>().join(", ");
        let fmts = b.formats.iter().map(|fm| escape_xml(&fm.format)).collect::<Vec<_>>().join(", ");
        rows.push_str(&format!(
            "<tr><td><a href=\"/book/{}\">{}</a></td><td>{authors}</td><td>{tags}</td><td>{fmts}</td></tr>",
            b.id, escape_xml(&b.title)
        ));
    }
    let body = format!(
        r#"<h2 class="h4 mb-3">Books Table ({total})</h2>
<div class="table-responsive"><table class="table table-striped table-hover bg-body shadow-sm">
<thead><tr><th>Title</th><th>Authors</th><th>Tags</th><th>Formats</th></tr></thead>
<tbody>{rows}</tbody></table></div>"#
    );
    Html(render_theme_layout(&cfg, "Books Table", Some(&user), &shelves, "", &body)).into_response()
}

async fn ajax_listbooks(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<ListQuery>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    let Some(db) = state.current_calibre_db() else {
        return Json(serde_json::json!({ "total": 0, "rows": [] })).into_response();
    };
    let cfg = state.config.read().clone();
    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    f.search = q.search;
    f.sort = q.sort.unwrap_or_else(|| "new".into());
    f.offset = q.offset.unwrap_or(0);
    f.limit = q.limit.unwrap_or(25).clamp(1, 200);
    match db.query_books_full(&f) {
        Ok((books, total)) => Json(serde_json::json!({ "total": total, "rows": books })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn get_authors_json(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let raw = q.q.unwrap_or_default();
    let term = shelf_core::string_helper::fold_search(raw.trim());
    let items: Vec<_> = state.current_calibre_db().and_then(|db| db.list_authors().ok()).unwrap_or_default()
        .into_iter().filter(|n| term.is_empty() || shelf_core::string_helper::fuzzy_search_match(&n.name, raw.trim()))
        .map(|n| serde_json::json!({ "name": n.name })).collect();
    Json(items).into_response()
}

async fn get_publishers_json(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let raw = q.q.unwrap_or_default();
    let term = shelf_core::string_helper::fold_search(raw.trim());
    let items: Vec<_> = state.current_calibre_db().and_then(|db| db.list_publishers(0, 500).ok()).map(|(v, _)| v).unwrap_or_default()
        .into_iter().filter(|n| term.is_empty() || shelf_core::string_helper::fuzzy_search_match(&n.name, raw.trim()))
        .map(|n| serde_json::json!({ "name": n.name })).collect();
    Json(items).into_response()
}

async fn get_tags_json(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let raw = q.q.unwrap_or_default();
    let term = shelf_core::string_helper::fold_search(raw.trim());
    let items: Vec<_> = state.current_calibre_db().and_then(|db| db.list_tags().ok()).unwrap_or_default()
        .into_iter().filter(|n| term.is_empty() || shelf_core::string_helper::fuzzy_search_match(&n.name, raw.trim()))
        .map(|n| serde_json::json!({ "name": n.name })).collect();
    Json(items).into_response()
}

async fn get_series_json(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<ListQuery>) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let raw = q.q.unwrap_or_default();
    let term = shelf_core::string_helper::fold_search(raw.trim());
    let items: Vec<_> = state.current_calibre_db().and_then(|db| db.list_series().ok()).unwrap_or_default()
        .into_iter().filter(|n| term.is_empty() || shelf_core::string_helper::fuzzy_search_match(&n.name, raw.trim()))
        .map(|n| serde_json::json!({ "name": n.name })).collect();
    Json(items).into_response()
}

async fn get_languages_json(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let items: Vec<_> = state.current_calibre_db().and_then(|db| db.list_languages().ok()).unwrap_or_default()
        .into_iter().map(|n| serde_json::json!({ "name": iso_languages::language_name(&n.name), "code": n.name })).collect();
    Json(items).into_response()
}

async fn ajax_toggleread(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(book_id): Path<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if user.is_anonymous() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match state.app_db.toggle_read_book(user.id, book_id) {
        Ok(read) => Json(serde_json::json!({ "read": read })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn ajax_togglearchived(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(book_id): Path<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if user.is_anonymous() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match state.app_db.toggle_archived_book(user.id, book_id) {
        Ok(archived) => Json(serde_json::json!({ "archived": archived })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn ajax_bookmark(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, book_format)): Path<(i64, String)>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if user.is_anonymous() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let key = form.get("bookmark").map(|s| s.as_str()).unwrap_or("");
    let _ = state.app_db.save_bookmark(user.id, book_id, &book_format, key);
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn show_book_format_named(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, book_format, _anyname)): Path<(i64, String, String)>,
) -> Response {
    show_book_format(State(state), headers, ci, Path((book_id, book_format))).await
}

async fn show_book_format(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, book_format)): Path<(i64, String)>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if !user.can_view() && !user.can_download() && !user.is_admin() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some((path, filename)) = db.resolve_book_file(book_id, &book_format).ok().flatten() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(&path).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime_for_extension(&book_format))
            .header(
                header::CONTENT_DISPOSITION,
                crate::routes::content_disposition("inline", &filename),
            )
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn download_book_named(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, format, _anyname)): Path<(i64, String, String)>,
) -> Response {
    crate::routes::download_book(State(state), headers, ci, Path((book_id, format))).await
}

/// Built-in browser reader reusing Calibre-Web's existing JS/CSS assets in `cps/static/`.
async fn read_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, book_format)): Path<(i64, String)>,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, ci.0, &format!("/read/{book_id}/{book_format}")) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.can_view() && !user.is_admin() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let lower = book_format.to_ascii_lowercase();
    let src = format!("/show/{book_id}/{lower}");
    let bookmark = state.app_db.get_bookmark(user.id, book_id, &lower).ok().flatten().unwrap_or_default();
    let html = match lower.as_str() {
        "epub" | "kepub" => format!(
            r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>EPUB Reader</title>
<link rel="stylesheet" href="/static/css/reader.css">
<script src="/static/js/libs/jquery.min.js"></script>
<script src="/static/js/libs/epub.min.js"></script></head>
<body style="margin:0;height:100vh;display:flex;flex-direction:column;">
<div style="padding:8px;background:#222;color:#fff;display:flex;gap:12px;align-items:center;">
  <a href="/book/{book_id}" style="color:#fff;">&larr; Back</a>
  <button id="prev">Prev</button><button id="next">Next</button>
</div>
<div id="viewer" style="flex:1;"></div>
<script>
const book = ePub("{src}");
const rendition = book.renderTo("viewer", {{ width: "100%", height: "100%" }});
const bm = "{}";
rendition.display(bm || undefined);
document.getElementById("prev").onclick = () => rendition.prev();
document.getElementById("next").onclick = () => rendition.next();
rendition.on("relocated", loc => {{
  fetch("/ajax/bookmark/{book_id}/{lower}", {{
    method: "POST",
    headers: {{"Content-Type":"application/x-www-form-urlencoded"}},
    body: "bookmark=" + encodeURIComponent(loc.start.cfi)
  }});
}});
</script></body></html>"#,
            escape_xml(&bookmark)
        ),
        "pdf" => format!(
            r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>PDF Reader</title></head>
<body style="margin:0;height:100vh;display:flex;flex-direction:column;">
<div style="padding:8px;background:#222;color:#fff;"><a href="/book/{book_id}" style="color:#fff;">&larr; Back</a></div>
<iframe src="{src}" style="flex:1;border:none;width:100%;"></iframe></body></html>"#
        ),
        "mp3" | "m4a" | "m4b" | "ogg" | "opus" | "wav" | "flac" => format!(
            r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Audio Player</title>
<link rel="stylesheet" href="/static/css/libs/bootstrap5.min.css"></head>
<body class="p-4"><a href="/book/{book_id}" class="btn btn-outline-secondary mb-3">&larr; Back</a>
<div><audio controls style="width:100%;" src="{src}"></audio></div></body></html>"#
        ),
        _ => format!(
            r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Text Reader</title>
<link rel="stylesheet" href="/static/css/text.css"></head>
<body style="margin:0;"><div style="padding:8px;background:#222;color:#fff;">
<a href="/book/{book_id}" style="color:#fff;">&larr; Back</a></div>
<iframe src="{src}" style="width:100%;height:calc(100vh - 40px);border:none;"></iframe></body></html>"#
        ),
    };
    Html(html).into_response()
}

async fn register_form(State(state): State<AppState>) -> Response {
    let cfg = state.config.read().clone();
    if cfg.config_public_reg != 1 {
        return StatusCode::FORBIDDEN.into_response();
    }
    let body = r#"<div class="row justify-content-center"><div class="col-12 col-lg-6">
<div class="card border-0 shadow-sm"><div class="card-body p-4">
<h2 class="h4 mb-3">Register</h2>
<form method="POST" action="/register">
  <div class="mb-3"><label class="form-label">Username</label><input class="form-control" name="name" required></div>
  <div class="mb-3"><label class="form-label">Email</label><input class="form-control" type="email" name="email" required></div>
  <div class="mb-3"><label class="form-label">Password</label><input class="form-control" type="password" name="password" required></div>
  <button class="btn btn-primary" type="submit">Register</button>
</form></div></div></div></div>"#;
    Html(render_theme_layout(&cfg, "Register", None, &[], "", body)).into_response()
}

async fn register_submit(
    State(state): State<AppState>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let cfg = state.config.read().clone();
    if cfg.config_public_reg != 1 {
        return StatusCode::FORBIDDEN.into_response();
    }
    let name = form.get("name").map(|s| s.trim()).unwrap_or("");
    let email = form.get("email").map(|s| s.trim()).unwrap_or("");
    let password = form.get("password").map(|s| s.as_str()).unwrap_or("");
    if name.is_empty() || validation::valid_email(email).is_err() || validation::valid_password(password, &cfg).is_err() {
        return (StatusCode::BAD_REQUEST, "Invalid registration input").into_response();
    }
    let allowed: Vec<String> = state.app_db.get_registration_domains(1).unwrap_or_default().into_iter().map(|(_, d)| d).collect();
    let denied: Vec<String> = state.app_db.get_registration_domains(0).unwrap_or_default().into_iter().map(|(_, d)| d).collect();
    if !validation::check_valid_domain(email, &allowed, &denied) {
        return (StatusCode::FORBIDDEN, "Email domain is not allowed for registration").into_response();
    }
    if state.app_db.find_user_by_name(name).ok().flatten().is_some() {
        return (StatusCode::CONFLICT, "Username already exists").into_response();
    }
    let Ok(hash) = hash_password(password) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let _ = state.app_db.create_user(
        name,
        email,
        &hash,
        cfg.config_default_role,
        &cfg.config_default_locale,
        &cfg.config_default_language,
        cfg.config_default_show,
    );
    Redirect::to("/login").into_response()
}

async fn profile_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/me") { Ok(u) => u, Err(r) => return r };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let body = format!(
        r#"<div class="card border-0 shadow-sm"><div class="card-body">
<h2 class="h4 mb-3">Profile: {}</h2>
<form method="POST" action="/me" class="row g-3">
  <div class="col-md-6"><label class="form-label">Email</label><input class="form-control" name="email" value="{}"></div>
  <div class="col-md-6"><label class="form-label">Send to eReader Email</label><input class="form-control" name="kindle_mail" value="{}"></div>
  <div class="col-md-4"><label class="form-label">Locale</label><input class="form-control" name="locale" value="{}"></div>
  <div class="col-md-4"><label class="form-label">Default Language</label><input class="form-control" name="default_language" value="{}"></div>
  <div class="col-md-4"><label class="form-label">New Password (optional)</label><input class="form-control" type="password" name="password"></div>
  <div class="col-12"><button class="btn btn-primary" type="submit">Save Profile</button></div>
</form></div></div>"#,
        escape_xml(&user.name),
        escape_xml(&user.email),
        escape_xml(&user.kindle_mail),
        escape_xml(&user.locale),
        escape_xml(&user.default_language),
    );
    Html(render_theme_layout(&cfg, "Profile", Some(&user), &shelves, "", &body)).into_response()
}

async fn profile_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/me") { Ok(u) => u, Err(r) => return r };
    let email = form.get("email").map(|s| s.trim()).unwrap_or(&user.email);
    let kindle_mail = form.get("kindle_mail").map(|s| s.trim()).unwrap_or(&user.kindle_mail);
    let locale = form.get("locale").map(|s| s.trim()).unwrap_or(&user.locale);
    let default_language = form.get("default_language").map(|s| s.trim()).unwrap_or(&user.default_language);
    let new_pw = form.get("password").map(|s| s.as_str()).filter(|s| !s.is_empty());
    let pw_hash = new_pw.and_then(|p| hash_password(p).ok());
    let _ = state.app_db.update_user_profile(user.id, email, kindle_mail, locale, default_language, pw_hash.as_deref());
    Redirect::to("/me").into_response()
}

async fn ajax_get_comic(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, book_format, page)): Path<(i64, String, usize)>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let Some(db) = state.current_calibre_db() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some((path, _)) = db.resolve_book_file(book_id, &book_format).ok().flatten() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if book_format.eq_ignore_ascii_case("cbr") {
        let unrar_dir = state.config.read().config_rarfile_location.clone().unwrap_or_default();
        if let Some((bytes, mime)) = shelf_media::converter::extract_cbr_page(&unrar_dir, &path, page) {
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
        return StatusCode::NOT_FOUND.into_response();
    }
    match shelf_media::comic::get_comic_page(&path, &book_format, page) {
        Some((bytes, mime)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn get_matching_tags(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<ListQuery>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let raw = q.q.unwrap_or_default();
    let term = shelf_core::string_helper::fold_search(raw.trim());
    let items: Vec<String> = state
        .current_calibre_db()
        .and_then(|db| db.list_tags().ok())
        .unwrap_or_default()
        .into_iter()
        .map(|n| n.name)
        .filter(|n| term.is_empty() || shelf_core::string_helper::fuzzy_search_match(n, raw.trim()))
        .collect();
    Json(items).into_response()
}

async fn get_cover_res(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, resolution)): Path<(i64, String)>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let orig = state
        .current_calibre_db()
        .map(|db| crate::perf_fts::resolve_cover_cached(&state, &db, book_id))
        .unwrap_or_else(|| shelf_core::static_dir().join("generic_cover.jpg"));
    let path = shelf_media::thumbnail::get_or_create_thumbnail(
        &orig,
        &shelf_core::cache_dir(),
        book_id,
        &resolution,
    );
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

async fn get_series_cover(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(series_id): Path<i64>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    let path = state
        .current_calibre_db()
        .and_then(|db| {
            let f = BookFilter { series_id: Some(series_id), limit: 1, ..Default::default() };
            let (books, _) = db.query_books_full(&f).ok()?;
            books.first().and_then(|b| db.resolve_cover_file(b.id).ok().flatten())
        })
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

async fn get_series_cover_res(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((series_id, _resolution)): Path<(i64, String)>,
) -> Response {
    get_series_cover(State(state), headers, ci, Path(series_id)).await
}

async fn send_book_email(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, book_format, _convert)): Path<(i64, String, i64)>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) { Ok(u) => u, Err(r) => return r };
    if user.kindle_mail.trim().is_empty() {
        return Json(serde_json::json!({ "type": "danger", "message": "No eReader email address configured in profile" })).into_response();
    }
    let cfg = state.config.read().clone();
    if !cfg.mail_server_configured() {
        return Json(serde_json::json!({ "type": "danger", "message": "SMTP mail server is not configured" })).into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return Json(serde_json::json!({ "type": "danger", "message": "Calibre database not configured" })).into_response();
    };
    let Some((file_path, filename)) = db.resolve_book_file(book_id, &book_format).ok().flatten() else {
        return Json(serde_json::json!({ "type": "danger", "message": "Requested book format not found" })).into_response();
    };
    let title = db.get_book(book_id).ok().flatten().map(|b| b.title).unwrap_or_else(|| filename.clone());
    let smtp_password = cfg
        .mail_password_e
        .as_deref()
        .and_then(|enc| state.fernet.decrypt(enc).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let smtp_cfg = shelf_services::SmtpConfig {
        host: cfg.mail_server.clone(),
        port: cfg.mail_port as u16,
        use_ssl: cfg.mail_use_ssl,
        login: cfg.mail_login.clone(),
        password: smtp_password,
        from: cfg.mail_from.clone(),
    };
    let to_addr = user.kindle_mail.clone();
    let to_addr_resp = to_addr.clone();
    let mime = mime_for_extension(&book_format).to_string();
    let task_id = state.tasks.enqueue(&user.name, "Email", &format!("Sending '{title}' ({filename}) to {to_addr}"));
    let worker = state.tasks.clone();
    tokio::task::spawn_blocking(move || {
        worker.mark_running(&task_id, 25);
        match std::fs::read(&file_path) {
            Ok(bytes) => {
                let att = shelf_services::EmailAttachment { filename, mime_type: mime, bytes };
                let res = if cfg.mail_server_type == 1
                    && !cfg.mail_gmail_token.trim().is_empty()
                    && cfg.mail_gmail_token.trim() != "{}"
                {
                    shelf_services::send_gmail_oauth(
                        &cfg.mail_gmail_token,
                        &smtp_cfg.from,
                        &to_addr,
                        &title,
                        "Sent by ShelfRS",
                        Some(&att),
                    )
                } else {
                    shelf_services::send_smtp_email(
                        &smtp_cfg,
                        &to_addr,
                        &title,
                        "Sent by ShelfRS",
                        Some(&att),
                    )
                };
                match res {
                    Ok(()) => worker.mark_finished(&task_id, &format!("Email sent to {to_addr}")),
                    Err(e) => worker.mark_failed(&task_id, &e.to_string()),
                }
            }
            Err(e) => worker.mark_failed(&task_id, &e.to_string()),
        }
    });
    Json(serde_json::json!({ "type": "success", "message": format!("Book queued to send to {to_addr_resp}") })).into_response()
}

async fn reset_password_form(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Response {
    let cfg = state.config.read().clone();
    let body = format!(
        r#"<div class="row justify-content-center"><div class="col-12 col-lg-6">
<div class="card border-0 shadow-sm"><div class="card-body p-4">
<h2 class="h4 mb-3">Reset Password</h2>
<form method="POST" action="/reset-password/{}">
  <div class="mb-3"><label class="form-label">New Password</label><input class="form-control" type="password" name="password" required></div>
  <button class="btn btn-primary" type="submit">Reset Password</button>
</form></div></div></div></div>"#,
        escape_xml(&token)
    );
    Html(render_theme_layout(&cfg, "Reset Password", None, &[], "", &body)).into_response()
}

async fn reset_password_submit(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let cfg = state.config.read().clone();
    let Some(t) = state.app_db.get_remote_auth_token(&token).ok().flatten() else {
        return (StatusCode::NOT_FOUND, "Reset token not found").into_response();
    };
    let Some(uid) = t.user_id else {
        return (StatusCode::BAD_REQUEST, "Invalid reset token").into_response();
    };
    let password = form.get("password").map(|s| s.as_str()).unwrap_or("");
    if validation::valid_password(password, &cfg).is_err() {
        return (StatusCode::BAD_REQUEST, "Password doesn't comply with password policy").into_response();
    }
    if let Ok(Some(user)) = state.app_db.find_user_by_id(uid) {
        if let Ok(hash) = hash_password(password) {
            let _ = state.app_db.update_user_password(&user.name, &hash);
        }
    }
    let _ = state.app_db.delete_remote_auth_token(&token);
    Redirect::to("/login").into_response()
}

async fn stats_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, ci.0, "/stats") { Ok(u) => u, Err(r) => return r };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let stats = state.current_calibre_db().and_then(|db| db.count_stats().ok());
    let (books, authors, categories, series) = stats
        .map(|s| (s.books, s.authors, s.categories, s.series))
        .unwrap_or((0, 0, 0, 0));
    let body = format!(
        r#"<div class="card border-0 shadow-sm"><div class="card-body">
<h2 class="h4 mb-3">About / Statistics</h2>
<ul class="list-group list-group-flush">
  <li class="list-group-item d-flex justify-content-between"><span>Calibre-Web Engine</span><strong>Rust {}</strong></li>
  <li class="list-group-item d-flex justify-content-between"><span>Books</span><strong>{books}</strong></li>
  <li class="list-group-item d-flex justify-content-between"><span>Authors</span><strong>{authors}</strong></li>
  <li class="list-group-item d-flex justify-content-between"><span>Categories / Tags</span><strong>{categories}</strong></li>
  <li class="list-group-item d-flex justify-content-between"><span>Series</span><strong>{series}</strong></li>
</ul></div></div>"#,
        constants::STABLE_VERSION
    );
    Html(render_theme_layout(&cfg, "About", Some(&user), &shelves, "", &body)).into_response()
}
