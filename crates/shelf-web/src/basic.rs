use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;
use serde::Deserialize;

use shelf_core::Pagination;
use shelf_db::BookFilter;

use crate::auth::{require_html_user_or_anon, MaybeConnectInfo};
use crate::state::AppState;
use crate::templates::{render_basic_detail, render_basic_index};

#[derive(Deserialize, Default)]
pub struct BasicQuery {
    pub query: Option<String>,
    pub page: Option<usize>,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/basic", get(basic_index))
        .route("/basic_book/{book_id}", get(basic_book))
}

async fn basic_index(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<BasicQuery>,
) -> Response {
    let peer = ci.0;
    let user = match require_html_user_or_anon(&state, &headers, peer, "/basic") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let Some(db) = state.current_calibre_db() else {
        return Redirect::to("/").into_response();
    };
    let term = q.query.unwrap_or_default();
    let page = q.page.unwrap_or(1).max(1);
    let limit = 15usize;
    let cfg = state.config.read().clone();
    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    f.search = Some(term.clone());
    f.sort = "new".into();
    f.offset = (page - 1) * limit;
    f.limit = limit;

    let (books, total) = db.query_books_full(&f).unwrap_or_default();
    let pag = Pagination::new(page, limit, total);
    let instance = state.config.read().config_calibre_web_title.clone();
    Html(render_basic_index(&instance, &user, &term, &books, &pag)).into_response()
}

async fn basic_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(book_id): Path<i64>,
) -> Response {
    let peer = ci.0;
    let user = match require_html_user_or_anon(&state, &headers, peer, &format!("/basic_book/{book_id}")) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let Some(db) = state.current_calibre_db() else {
        return Redirect::to("/basic").into_response();
    };
    match db.get_book(book_id).ok().flatten() {
        Some(book) => {
            let instance = state.config.read().config_calibre_web_title.clone();
            Html(render_basic_detail(&instance, &user, &book)).into_response()
        }
        None => Redirect::to("/basic").into_response(),
    }
}
