use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;

use shelf_core::{constants, escape::unquote_plus, mime::mime_for_extension, Pagination};
use shelf_db::{BookFilter, IndexKind, User};

use crate::auth::{json_error, require_opds_user, MaybeConnectInfo};
use crate::state::AppState;
use crate::templates::{
    letter_entries, named_entries, render_calibre_companion_json, render_opds_feed,
    render_opds_index, render_osd_xml, OpdsNavEntry,
};

#[derive(Deserialize, Default)]
pub struct OpdsQuery {
    pub offset: Option<usize>,
    pub query: Option<String>,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/opds", get(feed_index))
        .route("/opds/", get(feed_index))
        .route("/opds/osd", get(feed_osd))
        .route("/opds/search", get(feed_normal_search))
        .route("/opds/search/{*query}", get(feed_cc_search))
        .route("/opds/books", get(feed_booksindex))
        .route("/opds/books/letter/{letter}", get(feed_letter_books))
        .route("/opds/new", get(feed_new))
        .route("/opds/discover", get(feed_discover))
        .route("/opds/rated", get(feed_best_rated))
        .route("/opds/hot", get(feed_hot))
        .route("/opds/author", get(feed_authorindex))
        .route("/opds/author/letter/{letter}", get(feed_letter_author))
        .route("/opds/author/{id}", get(feed_author))
        .route("/opds/publisher", get(feed_publisherindex))
        .route("/opds/publisher/{id}", get(feed_publisher))
        .route("/opds/category", get(feed_categoryindex))
        .route("/opds/category/letter/{letter}", get(feed_letter_category))
        .route("/opds/category/{id}", get(feed_category))
        .route("/opds/series", get(feed_seriesindex))
        .route("/opds/series/letter/{letter}", get(feed_letter_series))
        .route("/opds/series/{id}", get(feed_series))
        .route("/opds/ratings", get(feed_ratingindex))
        .route("/opds/ratings/{id}", get(feed_ratings))
        .route("/opds/formats", get(feed_formatindex))
        .route("/opds/formats/{format}", get(feed_format))
        .route("/opds/language", get(feed_languagesindex))
        .route("/opds/language/", get(feed_languagesindex))
        .route("/opds/language/{id}", get(feed_languages))
        .route("/opds/shelfindex", get(feed_shelfindex))
        .route("/opds/shelf/{id}", get(feed_shelf))
        .route("/opds/send-to-device", get(feed_send_to_device))
        .route("/opds/readbooks", get(feed_read_books))
        .route("/opds/unreadbooks", get(feed_unread_books))
        .route("/opds/download/{book_id}/{book_format}", get(opds_download_link))
        .route("/opds/download/{book_id}/{book_format}/", get(opds_download_link))
        .route("/opds/cover/{book_id}", get(feed_get_cover))
        .route("/opds/thumb_240_240/{book_id}", get(feed_get_cover_medium))
        .route("/opds/cover_240_240/{book_id}", get(feed_get_cover_medium))
        .route("/opds/cover_90_90/{book_id}", get(feed_get_cover_small))
        .route("/ajax/book/{uuid}", get(get_metadata_calibre_companion_root))
        .route("/ajax/book/{uuid}/{library}", get(get_metadata_calibre_companion))
        .route("/opds/stats", get(get_database_stats))
}

fn xml_response(body: String, content_type: &str) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn atom_response(xml: String) -> Response {
    xml_response(xml, "application/atom+xml; charset=utf-8")
}

fn books_per_page(state: &AppState) -> usize {
    state.config.read().config_books_per_page.max(1) as usize
}

fn instance_name(state: &AppState) -> String {
    state.config.read().config_calibre_web_title.clone()
}

fn check_vis(user: &User, flag: i64) -> bool {
    flag == constants::SIDEBAR_RECENT || constants::has_flag(user.sidebar_view, flag)
}

fn peer_addr(ci: MaybeConnectInfo) -> Option<std::net::SocketAddr> {
    ci.0
}

fn serve_book_filter(state: &AppState, self_path: &str, filter: &BookFilter, offset: usize) -> Response {
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let mut f = filter.clone();
    let cfg = state.config.read().clone();
    if f.allowed_tags.is_empty() {
        f.allowed_tags = cfg.list_allowed_tags();
    }
    if f.denied_tags.is_empty() {
        f.denied_tags = cfg.list_denied_tags();
    }
    f.restricted_column_id = cfg.config_restricted_column;
    if f.allowed_column_values.is_empty() {
        f.allowed_column_values = cfg.list_allowed_column_values();
    }
    if f.denied_column_values.is_empty() {
        f.denied_column_values = cfg.list_denied_column_values();
    }
    let limit = books_per_page(state);
    f.offset = offset;
    f.limit = limit;
    match db.query_books_full(&f) {
        Ok((books, total)) => {
            let page = (offset / limit) + 1;
            let pag = Pagination::new(page, limit, total);
            atom_response(render_opds_feed(
                &instance_name(state),
                self_path,
                &books,
                &[],
                Some(&pag),
            ))
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_index(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    atom_response(render_opds_index(&instance_name(&state), &user))
}

async fn feed_osd(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_opds_user(&state, &headers, peer_addr(ci)) {
        return r;
    }
    xml_response(
        render_osd_xml(&instance_name(&state), "en-EN"),
        "application/opensearchdescription+xml; charset=utf-8",
    )
}

async fn feed_cc_search(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(raw_query): Path<String>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let q = unquote_plus(&raw_query).trim().to_string();
    let mut f = BookFilter::for_user(&user);
    f.search = Some(q);
    f.sort = "abc".into();
    serve_book_filter(&state, "/opds/search", &f, 0)
}

async fn feed_normal_search(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = BookFilter::for_user(&user);
    f.search = q.query.map(|s| s.trim().to_string());
    f.sort = "abc".into();
    serve_book_filter(&state, "/opds/search", &f, q.offset.unwrap_or(0))
}

async fn feed_booksindex(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_opds_user(&state, &headers, peer_addr(ci)) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_letter_index(IndexKind::Books) {
        Ok(letters) => atom_response(render_opds_feed(
            &instance_name(&state),
            "/opds/books",
            &[],
            &letter_entries(&letters, "/opds/books/letter"),
            None,
        )),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_letter_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(letter): Path<String>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = BookFilter::for_user(&user);
    f.letter = Some(letter.clone());
    f.sort = "abc".into();
    serve_book_filter(&state, &format!("/opds/books/letter/{letter}"), &f, q.offset.unwrap_or(0))
}

async fn feed_new(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_RECENT) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut f = BookFilter::for_user(&user);
    f.sort = "new".into();
    serve_book_filter(&state, "/opds/new", &f, q.offset.unwrap_or(0))
}

async fn feed_discover(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_RANDOM) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut f = BookFilter::for_user(&user);
    f.random = true;
    serve_book_filter(&state, "/opds/discover", &f, 0)
}

async fn feed_best_rated(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_BEST_RATED) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut f = BookFilter::for_user(&user);
    f.min_rating = Some(9);
    f.sort = "new".into();
    serve_book_filter(&state, "/opds/rated", &f, q.offset.unwrap_or(0))
}

async fn feed_hot(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_HOT) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let offset = q.offset.unwrap_or(0);
    let limit = books_per_page(&state);
    let ids = state.app_db.list_hot_book_ids(offset, limit).unwrap_or_default();
    let mut f = BookFilter::for_user(&user);
    f.include_ids = Some(ids);
    f.sort = "stored".into();
    serve_book_filter(&state, "/opds/hot", &f, 0)
}

async fn feed_authorindex(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_AUTHOR) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_letter_index(IndexKind::Authors) {
        Ok(letters) => atom_response(render_opds_feed(
            &instance_name(&state),
            "/opds/author",
            &[],
            &letter_entries(&letters, "/opds/author/letter"),
            None,
        )),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_letter_author(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(letter): Path<String>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_AUTHOR) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let offset = q.offset.unwrap_or(0);
    let limit = books_per_page(&state);
    match db.list_entities_by_letter(IndexKind::Authors, &letter, offset, limit) {
        Ok((items, total)) => {
            let pag = Pagination::new((offset / limit) + 1, limit, total);
            atom_response(render_opds_feed(
                &instance_name(&state),
                &format!("/opds/author/letter/{letter}"),
                &[],
                &named_entries(&items, "/opds/author"),
                Some(&pag),
            ))
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_author(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = BookFilter::for_user(&user);
    f.author_id = Some(id);
    f.sort = "new".into();
    serve_book_filter(&state, &format!("/opds/author/{id}"), &f, q.offset.unwrap_or(0))
}

async fn feed_publisherindex(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_PUBLISHER) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let offset = q.offset.unwrap_or(0);
    let limit = books_per_page(&state);
    match db.list_publishers(offset, limit) {
        Ok((items, total)) => {
            let pag = Pagination::new((offset / limit) + 1, limit, total);
            atom_response(render_opds_feed(
                &instance_name(&state),
                "/opds/publisher",
                &[],
                &named_entries(&items, "/opds/publisher"),
                Some(&pag),
            ))
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_publisher(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = BookFilter::for_user(&user);
    f.publisher_id = Some(id);
    f.sort = "new".into();
    serve_book_filter(&state, &format!("/opds/publisher/{id}"), &f, q.offset.unwrap_or(0))
}

async fn feed_categoryindex(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_CATEGORY) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_letter_index(IndexKind::Tags) {
        Ok(letters) => atom_response(render_opds_feed(
            &instance_name(&state),
            "/opds/category",
            &[],
            &letter_entries(&letters, "/opds/category/letter"),
            None,
        )),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_letter_category(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(letter): Path<String>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_CATEGORY) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let offset = q.offset.unwrap_or(0);
    let limit = books_per_page(&state);
    match db.list_entities_by_letter(IndexKind::Tags, &letter, offset, limit) {
        Ok((items, total)) => {
            let pag = Pagination::new((offset / limit) + 1, limit, total);
            atom_response(render_opds_feed(
                &instance_name(&state),
                &format!("/opds/category/letter/{letter}"),
                &[],
                &named_entries(&items, "/opds/category"),
                Some(&pag),
            ))
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_category(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = BookFilter::for_user(&user);
    f.tag_id = Some(id);
    f.sort = "new".into();
    serve_book_filter(&state, &format!("/opds/category/{id}"), &f, q.offset.unwrap_or(0))
}

async fn feed_seriesindex(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_SERIES) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_letter_index(IndexKind::Series) {
        Ok(letters) => atom_response(render_opds_feed(
            &instance_name(&state),
            "/opds/series",
            &[],
            &letter_entries(&letters, "/opds/series/letter"),
            None,
        )),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_letter_series(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(letter): Path<String>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_SERIES) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let offset = q.offset.unwrap_or(0);
    let limit = books_per_page(&state);
    match db.list_entities_by_letter(IndexKind::Series, &letter, offset, limit) {
        Ok((items, total)) => {
            let pag = Pagination::new((offset / limit) + 1, limit, total);
            atom_response(render_opds_feed(
                &instance_name(&state),
                &format!("/opds/series/letter/{letter}"),
                &[],
                &named_entries(&items, "/opds/series"),
                Some(&pag),
            ))
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_series(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = BookFilter::for_user(&user);
    f.series_id = Some(id);
    f.sort = "series".into();
    serve_book_filter(&state, &format!("/opds/series/{id}"), &f, q.offset.unwrap_or(0))
}

async fn feed_ratingindex(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_RATING) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_ratings() {
        Ok(rows) => {
            let items: Vec<OpdsNavEntry> = rows
                .into_iter()
                .map(|(id, rating, count)| OpdsNavEntry {
                    title: format!("{} Stars", rating / 2),
                    href: format!("/opds/ratings/{id}"),
                    summary: Some(format!("{count} book(s)")),
                })
                .collect();
            atom_response(render_opds_feed(
                &instance_name(&state),
                "/opds/ratings",
                &[],
                &items,
                None,
            ))
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_ratings(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = BookFilter::for_user(&user);
    f.rating_id = Some(id);
    f.sort = "new".into();
    serve_book_filter(&state, &format!("/opds/ratings/{id}"), &f, q.offset.unwrap_or(0))
}

async fn feed_formatindex(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_FORMAT) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_formats() {
        Ok(rows) => {
            let items: Vec<OpdsNavEntry> = rows
                .into_iter()
                .map(|(fmt, count)| OpdsNavEntry {
                    title: fmt.clone(),
                    href: format!("/opds/formats/{fmt}"),
                    summary: Some(format!("{count} book(s)")),
                })
                .collect();
            atom_response(render_opds_feed(
                &instance_name(&state),
                "/opds/formats",
                &[],
                &items,
                None,
            ))
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_format(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(format): Path<String>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = BookFilter::for_user(&user);
    f.format = Some(format.clone());
    f.sort = "new".into();
    serve_book_filter(&state, &format!("/opds/formats/{format}"), &f, q.offset.unwrap_or(0))
}

async fn feed_languagesindex(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_LANGUAGE) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.list_languages() {
        Ok(items) => atom_response(render_opds_feed(
            &instance_name(&state),
            "/opds/language",
            &[],
            &named_entries(&items, "/opds/language"),
            None,
        )),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_languages(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = BookFilter::for_user(&user);
    f.language_id = Some(id);
    f.sort = "new".into();
    serve_book_filter(&state, &format!("/opds/language/{id}"), &f, q.offset.unwrap_or(0))
}

async fn feed_shelfindex(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    match state.app_db.list_shelves_for_user(user.id) {
        Ok(shelves) => {
            let items: Vec<OpdsNavEntry> = shelves
                .into_iter()
                .map(|s| OpdsNavEntry {
                    title: if s.is_public {
                        format!("{} (Public)", s.name)
                    } else {
                        s.name
                    },
                    href: format!("/opds/shelf/{}", s.id),
                    summary: None,
                })
                .collect();
            atom_response(render_opds_feed(
                &instance_name(&state),
                "/opds/shelfindex",
                &[],
                &items,
                None,
            ))
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn feed_shelf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(id): Path<i64>,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelf = state
        .app_db
        .get_shelf_for_user(id, user.id, user.is_anonymous())
        .ok()
        .flatten();
    let Some(shelf) = shelf else {
        return atom_response(render_opds_feed(
            &instance_name(&state),
            &format!("/opds/shelf/{id}"),
            &[],
            &[],
            None,
        ));
    };
    let ids = state.app_db.get_shelf_book_ids(shelf.id).unwrap_or_default();
    let mut f = BookFilter::for_user(&user);
    f.include_ids = Some(ids);
    f.sort = "stored".into();
    serve_book_filter(&state, &format!("/opds/shelf/{id}"), &f, q.offset.unwrap_or(0))
}

async fn feed_send_to_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelf = state
        .app_db
        .get_send_to_device_shelf(user.id)
        .ok()
        .flatten();
    let Some(shelf) = shelf else {
        return atom_response(render_opds_feed(
            &format!("{} — Send to device", instance_name(&state)),
            "/opds/send-to-device",
            &[],
            &[],
            None,
        ));
    };
    let ids = state.app_db.get_shelf_book_ids(shelf.id).unwrap_or_default();
    let mut f = BookFilter::for_user(&user);
    f.include_ids = Some(ids);
    f.sort = "stored".into();
    f.library_filter = state.app_db.library_filter_for_user(&user, None);
    serve_book_filter(&state, "/opds/send-to-device", &f, q.offset.unwrap_or(0))
}

async fn feed_read_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_READ_AND_UNREAD) || user.is_anonymous() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ids = state.app_db.get_read_book_ids(user.id).unwrap_or_default();
    let mut f = BookFilter::for_user(&user);
    f.include_ids = Some(ids);
    f.sort = "new".into();
    serve_book_filter(&state, "/opds/readbooks", &f, q.offset.unwrap_or(0))
}

async fn feed_unread_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<OpdsQuery>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !check_vis(&user, constants::SIDEBAR_READ_AND_UNREAD) || user.is_anonymous() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ids = state.app_db.get_read_book_ids(user.id).unwrap_or_default();
    let mut f = BookFilter::for_user(&user);
    f.exclude_ids = Some(ids);
    f.sort = "new".into();
    serve_book_filter(&state, "/opds/unreadbooks", &f, q.offset.unwrap_or(0))
}

async fn opds_download_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((book_id, book_format)): Path<(i64, String)>,
) -> Response {
    let user = match require_opds_user(&state, &headers, peer_addr(ci)) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.can_download() && !user.is_admin() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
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

async fn feed_get_cover_medium(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(book_id): Path<i64>,
) -> Response {
    feed_get_cover_sized(state, headers, ci, book_id, "md").await
}

async fn feed_get_cover_small(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(book_id): Path<i64>,
) -> Response {
    feed_get_cover_sized(state, headers, ci, book_id, "sm").await
}

async fn feed_get_cover(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(book_id): Path<i64>,
) -> Response {
    feed_get_cover_sized(state, headers, ci, book_id, "og").await
}

async fn feed_get_cover_sized(
    state: AppState,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    book_id: i64,
    resolution: &str,
) -> Response {
    if let Err(r) = require_opds_user(&state, &headers, peer_addr(ci)) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let orig = match db.resolve_cover_file(book_id) {
        Ok(Some(p)) => p,
        _ => shelf_core::static_dir().join("generic_cover.jpg"),
    };
    let path = shelf_media::thumbnail::get_or_create_thumbnail(
        &orig,
        &shelf_core::cache_dir(),
        book_id,
        resolution,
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

async fn get_metadata_calibre_companion_root(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(uuid): Path<String>,
) -> Response {
    get_metadata_calibre_companion(State(state), headers, ci, Path((uuid, String::new()))).await
}

async fn get_metadata_calibre_companion(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((uuid, _library)): Path<(String, String)>,
) -> Response {
    if let Err(r) = require_opds_user(&state, &headers, peer_addr(ci)) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.get_book_by_uuid(&uuid) {
        Ok(Some(book)) => Json(render_calibre_companion_json(&book)).into_response(),
        Ok(None) => "".into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn get_database_stats(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_opds_user(&state, &headers, peer_addr(ci)) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.count_stats() {
        Ok(stats) => Json(stats).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
