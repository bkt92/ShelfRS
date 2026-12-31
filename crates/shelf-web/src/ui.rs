use std::collections::HashMap;

use axum::extract::{Form, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::NaiveDateTime;
use rand::RngCore;
use serde::Deserialize;

use shelf_auth::verify_password;
use shelf_core::{escape::escape_xml, redirect::safe_redirect_target, Pagination};
use shelf_db::BookFilter;

use crate::auth::{
    clear_session_cookie, extract_cookie, require_html_user, require_html_user_or_anon,
    set_session_cookie, MaybeConnectInfo,
};
use crate::state::AppState;
use crate::templates::{
    render_adv_search_page, render_book_detail_page, render_books_grid_page, render_login_page,
    render_theme_layout,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/classic", get(home))
        .route("/book/{book_id}", get(book_detail))
        .route("/login", get(login_form).post(login_submit))
        .route("/logout", get(logout_html))
        .route("/search", get(search_books))
        .route("/advsearch", get(adv_search_form).post(adv_search_submit))
        .route("/simpleshelf/{shelf_id}", get(simple_shelf))
        .route("/shelf/{shelf_id}", get(view_shelf_default))
        .route("/shelf/{shelf_id}/{sort_param}", get(view_shelf_sort))
        .route("/shelf/{shelf_id}/{sort_param}/{page}", get(view_shelf_page))
        .route("/shelf/add/{shelf_id}/{book_id}", post(shelf_add_book))
        .route("/shelf/remove/{shelf_id}/{book_id}", post(shelf_remove_book))
        .route("/shelf/massadd/{shelf_id}", post(shelf_mass_add))
        .route("/shelf/massremove/{shelf_id}", post(shelf_mass_remove))
        .route("/shelf/create", post(shelf_create))
        .route("/shelf/edit/{shelf_id}", post(shelf_edit))
        .route("/shelf/delete/{shelf_id}", post(shelf_delete))
        .route("/shelf/order/{shelf_id}", post(shelf_order))
        .route("/remote/login", get(remote_login))
        .route("/verify/{token}", get(verify_token_form).post(verify_token_submit))
        .route("/ajax/verify_token", post(ajax_verify_token))
}

fn peer(ci: MaybeConnectInfo) -> Option<std::net::SocketAddr> {
    ci.0
}

#[derive(Deserialize, Default)]
pub struct PageQuery {
    pub page: Option<usize>,
    pub query: Option<String>,
    pub sort: Option<String>,
    pub next: Option<String>,
}

async fn home(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<PageQuery>,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, peer(ci), "/") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let page = q.page.unwrap_or(1).max(1);
    let per_page = cfg.config_books_per_page.max(1) as usize;
    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    f.sort = q.sort.unwrap_or_else(|| "new".into());
    f.offset = (page - 1) * per_page;
    f.limit = per_page;

    let (books, total) = state
        .current_calibre_db()
        .and_then(|db| db.query_books_full(&f).ok())
        .unwrap_or_default();
    let pag = Pagination::new(page, per_page, total);
    Html(render_books_grid_page(
        &cfg,
        "Books",
        &user,
        &shelves,
        "",
        &books,
        &pag,
        "/",
    ))
    .into_response()
}

async fn book_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(book_id): Path<i64>,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, peer(ci), &format!("/book/{book_id}")) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let Some(db) = state.current_calibre_db() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(book) = db.get_book(book_id).ok().flatten() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let custom_cols = db.get_custom_column_values(book_id, cfg.config_read_column).unwrap_or_default();
    let mut html = render_book_detail_page(&cfg, &user, &shelves, &book);
    if !custom_cols.is_empty() {
        let mut cc_html = String::from("<div class=\"card border-0 shadow-sm mt-3\"><div class=\"card-body\"><h3 class=\"h6\">Custom Columns</h3><dl class=\"row mb-0\">");
        for (name, val) in custom_cols {
            cc_html.push_str(&format!(
                "<dt class=\"col-sm-3\">{}</dt><dd class=\"col-sm-9\">{}</dd>",
                escape_xml(&name),
                escape_xml(&val)
            ));
        }
        cc_html.push_str("</dl></div></div>");
        html = html.replace("</main>", &format!("{cc_html}</main>"));
    }
    Html(html).into_response()
}

async fn login_form(State(state): State<AppState>, Query(q): Query<PageQuery>) -> Response {
    let cfg = state.config.read().clone();
    let next = q.next.unwrap_or_else(|| "/".into());
    Html(render_login_page(&cfg, &next, None)).into_response()
}

async fn login_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: crate::auth::MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let username = form.get("username").map(|s| s.trim()).unwrap_or("");
    let password = form.get("password").map(|s| s.as_str()).unwrap_or("");
    let next_raw = form.get("next").map(|s| s.as_str());
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost");
    let host_url = format!("http://{host}/");
    let target = safe_redirect_target(&host_url, next_raw, "/").to_string();

    let cfg = state.config.read().clone();
    let client_ip = crate::auth::resolve_client_ip(&state, &headers, ci.0);
    let now_ts = chrono::Utc::now().timestamp();
    let ban_cfg = state.app_db.ipban_config();
    let whitelisted = crate::auth::ip_is_whitelisted(&client_ip, &ban_cfg.whitelist);
    if ban_cfg.enabled && !whitelisted {
        if let Some(rem) = state.app_db.ipban_check_banned(&client_ip, now_ts) {
            let msg = format!(
                "Your IP ({client_ip}) is temporarily banned. Try again in {}.",
                crate::auth::format_ban_remaining(rem)
            );
            return (StatusCode::FORBIDDEN, Html(render_login_page(&cfg, &target, Some(&msg)))).into_response();
        }
    }
    // Handle Forgot Password submission via SMTP
    if form.get("forgot").map(|s| s == "forgot").unwrap_or(false) {
        if let Ok(Some(u)) = state.app_db.find_user_by_name(username) {
            if !u.is_anonymous() && !u.email.trim().is_empty() && cfg.mail_server_configured() {
                let mut raw = [0u8; 16];
                rand::rng().fill_bytes(&mut raw);
                let token = hex::encode(raw);
                let _ = state.app_db.create_remote_auth_token(&token, "forgot-pw", "");
                let _ = state.app_db.verify_remote_auth_token(&token, u.id);
                let smtp_pw = cfg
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
                    password: smtp_pw,
                    from: cfg.mail_from.clone(),
                };
                let reset_url = format!("{host_url}reset-password/{token}");
                let email_to = u.email.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = shelf_services::send_smtp_email(
                        &smtp_cfg,
                        &email_to,
                        "Calibre-Web Password Reset",
                        &format!("Reset your password here:\n{reset_url}"),
                        None,
                    );
                });
            }
        }
        return Html(render_login_page(
            &cfg,
            &target,
            Some("If the account exists and mail is configured, a reset link has been sent."),
        ))
        .into_response();
    }

    let user = if cfg.config_login_type == shelf_core::constants::LOGIN_LDAP {
        let ldap_pw = cfg
            .config_ldap_serv_password_e
            .as_deref()
            .and_then(|enc| state.fernet.decrypt(enc).ok())
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        let ldap_cfg = shelf_services::LdapConfig {
            host: cfg.config_ldap_provider_url.clone(),
            port: cfg.config_ldap_port,
            encryption: cfg.config_ldap_encryption,
            dn: cfg.config_ldap_dn.clone(),
            user_object: cfg.config_ldap_user_object.clone(),
            service_username: cfg.config_ldap_serv_username.clone(),
            service_password: ldap_pw,
        };
        let u_name = username.to_string();
        let p_str = password.to_string();
        let ldap_ok = tokio::task::spawn_blocking(move || shelf_services::ldap_simple_bind(&ldap_cfg, &u_name, &p_str))
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(false);
        if ldap_ok {
            if let Some(u) = state.app_db.find_user_by_name(username).ok().flatten() {
                u
            } else {
                let dummy_hash = shelf_auth::hash_password(&uuid::Uuid::new_v4().to_string()).unwrap_or_default();
                let uid = state.app_db.create_user(
                    username,
                    &format!("{username}@{}", cfg.config_ldap_provider_url),
                    &dummy_hash,
                    cfg.config_default_role,
                    &cfg.config_default_locale,
                    &cfg.config_default_language,
                    cfg.config_default_show,
                ).unwrap_or(0);
                match state.app_db.find_user_by_id(uid).ok().flatten() {
                    Some(u) => u,
                    None => {
                        return (StatusCode::UNAUTHORIZED, Html(render_login_page(&cfg, &target, Some("LDAP user provisioning failed")))).into_response();
                    }
                }
            }
        } else {
            if ban_cfg.enabled && !whitelisted {
                if let Some(until) = state.app_db.ipban_record_failure(&client_ip, username, &ban_cfg, now_ts) {
                    let msg = format!(
                        "Too many failed login attempts. IP banned for {}.",
                        crate::auth::format_ban_remaining((until - now_ts).max(1))
                    );
                    return (StatusCode::FORBIDDEN, Html(render_login_page(&cfg, &target, Some(&msg)))).into_response();
                }
            }
            return (StatusCode::UNAUTHORIZED, Html(render_login_page(&cfg, &target, Some("Wrong Username or Password")))).into_response();
        }
    } else {
        match state.app_db.find_user_by_name(username) {
            Ok(Some(u)) if !u.is_anonymous() && verify_password(password, &u.password) => u,
            _ => {
                if ban_cfg.enabled && !whitelisted {
                    if let Some(until) = state.app_db.ipban_record_failure(&client_ip, username, &ban_cfg, now_ts) {
                        let msg = format!(
                            "Too many failed login attempts. IP banned for {}.",
                            crate::auth::format_ban_remaining((until - now_ts).max(1))
                        );
                        return (StatusCode::FORBIDDEN, Html(render_login_page(&cfg, &target, Some(&msg)))).into_response();
                    }
                }
                return (
                    StatusCode::UNAUTHORIZED,
                    Html(render_login_page(
                        &cfg,
                        &target,
                        Some("Wrong Username or Password"),
                    )),
                )
                    .into_response();
            }
        }
    };
    state.app_db.ipban_record_success(&client_ip, now_ts);

    let cookie = match set_session_cookie(&state, &headers, user.id) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut resp = Redirect::to(&target).into_response();
    resp.headers_mut().append(header::SET_COOKIE, cookie);
    resp
}

async fn logout_html(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(token) = extract_cookie(&headers, &state.cookie_name) {
        if let Some(payload) = state.sessions.verify_token(token) {
            let _ = state
                .app_db
                .delete_user_session(payload.user_id, &payload.session_key);
        }
    }
    let mut resp = Redirect::to("/login").into_response();
    resp.headers_mut()
        .append(header::SET_COOKIE, clear_session_cookie(&state, &headers));
    resp
}

async fn search_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<PageQuery>,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, peer(ci), "/search") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let term = q.query.unwrap_or_default();
    let page = q.page.unwrap_or(1).max(1);
    let cfg = state.config.read().clone();
    let per_page = cfg.config_books_per_page.max(1) as usize;
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();

    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    f.search = Some(term.clone());
    f.sort = q.sort.unwrap_or_else(|| "new".into());
    f.offset = (page - 1) * per_page;
    f.limit = per_page;

    let (books, total) = state
        .current_calibre_db()
        .and_then(|db| db.query_books_full(&f).ok())
        .unwrap_or_default();
    let pag = Pagination::new(page, per_page, total);
    let base = format!("/search?query={}", escape_xml(&term));
    Html(render_books_grid_page(
        &cfg,
        &format!("Search: {term}"),
        &user,
        &shelves,
        &term,
        &books,
        &pag,
        &base,
    ))
    .into_response()
}

async fn adv_search_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, peer(ci), "/advsearch") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    Html(render_adv_search_page(&cfg, &user, &shelves)).into_response()
}

async fn adv_search_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, peer(ci), "/advsearch") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let cfg = state.config.read().clone();
    let per_page = cfg.config_books_per_page.max(1) as usize;
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();

    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    f.title_search = form.get("title").cloned();
    f.author_search = form.get("author").cloned();
    f.publisher_search = form.get("publisher").cloned();
    f.series_search = form.get("series").cloned();
    f.tag_search = form.get("include_tag").cloned();
    f.comments_search = form.get("comment").cloned();
    f.limit = per_page;

    let (books, total) = state
        .current_calibre_db()
        .and_then(|db| db.query_books_full(&f).ok())
        .unwrap_or_default();
    let pag = Pagination::new(1, per_page, total);
    Html(render_books_grid_page(
        &cfg,
        "Advanced Search Results",
        &user,
        &shelves,
        "",
        &books,
        &pag,
        "/advsearch",
    ))
    .into_response()
}

async fn view_shelf_default(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(shelf_id): Path<i64>,
) -> Response {
    view_shelf_impl(state, headers, ci, shelf_id, "stored".into(), 1).await
}

async fn view_shelf_sort(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((shelf_id, sort_param)): Path<(i64, String)>,
) -> Response {
    view_shelf_impl(state, headers, ci, shelf_id, sort_param, 1).await
}

async fn view_shelf_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((shelf_id, sort_param, page)): Path<(i64, String, usize)>,
) -> Response {
    view_shelf_impl(state, headers, ci, shelf_id, sort_param, page).await
}

async fn simple_shelf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(shelf_id): Path<i64>,
) -> Response {
    view_shelf_impl(state, headers, ci, shelf_id, "stored".into(), 1).await
}

async fn view_shelf_impl(
    state: AppState,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    shelf_id: i64,
    sort_param: String,
    page: usize,
) -> Response {
    let user = match require_html_user_or_anon(&state, &headers, peer(ci), &format!("/shelf/{shelf_id}")) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let Some(shelf) = state
        .app_db
        .get_shelf_for_user(shelf_id, user.id, user.is_anonymous())
        .ok()
        .flatten()
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let cfg = state.config.read().clone();
    let per_page = cfg.config_books_per_page.max(1) as usize;
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let ids = state.app_db.get_shelf_book_ids(shelf.id).unwrap_or_default();

    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    f.include_ids = Some(ids);
    f.sort = sort_param.clone();
    f.offset = page.saturating_sub(1) * per_page;
    f.limit = per_page;

    let (books, total) = state
        .current_calibre_db()
        .and_then(|db| db.query_books_full(&f).ok())
        .unwrap_or_default();
    let pag = Pagination::new(page.max(1), per_page, total);
    let base = format!("/shelf/{shelf_id}/{sort_param}");
    Html(render_books_grid_page(
        &cfg,
        &format!("Shelf: {}", shelf.name),
        &user,
        &shelves,
        "",
        &books,
        &pag,
        &base,
    ))
    .into_response()
}

async fn shelf_add_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((shelf_id, book_id)): Path<(i64, i64)>,
) -> Response {
    let user = match require_html_user(&state, &headers, peer(ci), "/") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Ok(Some(shelf)) = state.app_db.get_shelf_for_user(shelf_id, user.id, false) {
        if shelf.user_id == user.id || user.is_admin() {
            let _ = state.app_db.add_book_to_shelf(shelf_id, book_id);
        }
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn shelf_remove_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((shelf_id, book_id)): Path<(i64, i64)>,
) -> Response {
    let user = match require_html_user(&state, &headers, peer(ci), "/") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Ok(Some(shelf)) = state.app_db.get_shelf_for_user(shelf_id, user.id, false) {
        if shelf.user_id == user.id || user.is_admin() {
            let _ = state.app_db.remove_book_from_shelf(shelf_id, book_id);
        }
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct MassShelfBody {
    book_ids: Vec<i64>,
}

async fn shelf_mass_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(shelf_id): Path<i64>,
    Json(body): Json<MassShelfBody>,
) -> Response {
    let user = match require_html_user(&state, &headers, peer(ci), "/") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Ok(Some(shelf)) = state.app_db.get_shelf_for_user(shelf_id, user.id, false) {
        if shelf.user_id == user.id || user.is_admin() {
            for id in body.book_ids {
                let _ = state.app_db.add_book_to_shelf(shelf_id, id);
            }
        }
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn shelf_mass_remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(shelf_id): Path<i64>,
    Json(body): Json<MassShelfBody>,
) -> Response {
    let user = match require_html_user(&state, &headers, peer(ci), "/") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Ok(Some(shelf)) = state.app_db.get_shelf_for_user(shelf_id, user.id, false) {
        if shelf.user_id == user.id || user.is_admin() {
            for id in body.book_ids {
                let _ = state.app_db.remove_book_from_shelf(shelf_id, id);
            }
        }
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn shelf_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let user = match require_html_user(&state, &headers, peer(ci), "/") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let name = form.get("title").map(|s| s.trim()).unwrap_or("");
    let is_public = form.contains_key("is_public");
    if is_public && !user.can_edit_shelves() && !user.is_admin() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !name.is_empty() {
        if let Ok(shelf) = state.app_db.create_shelf(user.id, name, is_public) {
            return Redirect::to(&format!("/shelf/{}", shelf.id)).into_response();
        }
    }
    Redirect::to("/").into_response()
}

async fn shelf_edit(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(shelf_id): Path<i64>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let user = match require_html_user(&state, &headers, peer(ci), "/") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Ok(Some(shelf)) = state.app_db.get_shelf_for_user(shelf_id, user.id, false) {
        if shelf.user_id == user.id || user.is_admin() {
            let name = form.get("title").map(|s| s.trim()).unwrap_or(&shelf.name);
            let is_public = form.contains_key("is_public");
            if (shelf.is_public || is_public) && !user.can_edit_shelves() && !user.is_admin() {
                return StatusCode::FORBIDDEN.into_response();
            }
            let kobo_sync = form.contains_key("kobo_sync");
            let _ = state.app_db.update_shelf(shelf_id, name, is_public, kobo_sync);
        }
    }
    Redirect::to(&format!("/shelf/{shelf_id}")).into_response()
}

async fn shelf_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(shelf_id): Path<i64>,
) -> Response {
    let user = match require_html_user(&state, &headers, peer(ci), "/") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Ok(Some(shelf)) = state.app_db.get_shelf_for_user(shelf_id, user.id, false) {
        if shelf.user_id == user.id || user.is_admin() {
            if shelf.is_public && !user.can_edit_shelves() && !user.is_admin() {
                return StatusCode::FORBIDDEN.into_response();
            }
            let _ = state.app_db.delete_shelf(shelf_id, user.id);
        }
    }
    Redirect::to("/").into_response()
}

#[derive(Deserialize)]
struct OrderBody {
    book_ids: Vec<i64>,
}

async fn shelf_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(shelf_id): Path<i64>,
    Json(body): Json<OrderBody>,
) -> Response {
    let user = match require_html_user(&state, &headers, peer(ci), "/") {
        Ok(u) => u,
        Err(r) => return r,
    };
    if let Ok(Some(shelf)) = state.app_db.get_shelf_for_user(shelf_id, user.id, false) {
        if shelf.user_id == user.id || user.is_admin() {
            let _ = state.app_db.reorder_shelf(shelf_id, &body.book_ids);
        }
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

fn token_is_expired(expiration: &str) -> bool {
    let trimmed = expiration.trim();
    let parsed = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S%.f"));
    match parsed {
        Ok(dt) => dt < chrono::Utc::now().naive_utc(),
        Err(_) => false,
    }
}

async fn remote_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let cfg = state.config.read().clone();
    if !cfg.config_remote_login {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut raw = [0u8; 16];
    rand::rng().fill_bytes(&mut raw);
    let token = hex::encode(raw);
    let ip = ci.0.map(|a| a.ip().to_string()).unwrap_or_default();
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let _ = state.app_db.create_remote_auth_token(&token, &ip, &ua);
    let body = format!(
        r#"<div class="card border-0 shadow-sm"><div class="card-body">
  <h2>Remote Login</h2>
  <p>Open the verification link on an already logged-in device:</p>
  <p><a href="/verify/{t}">/verify/{t}</a></p>
  <p class="text-muted small">Token: <code>{t}</code></p>
</div></div>"#,
        t = escape_xml(&token)
    );
    Html(render_theme_layout(&cfg, "Login", None, &[], "", &body)).into_response()
}

async fn verify_token_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(token): Path<String>,
) -> Response {
    let cfg = state.config.read().clone();
    if !cfg.config_remote_login {
        return StatusCode::FORBIDDEN.into_response();
    }
    let user = match require_html_user(&state, &headers, peer(ci), &format!("/verify/{token}")) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let Some(t) = state.app_db.get_remote_auth_token(&token).ok().flatten() else {
        return Redirect::to("/").into_response();
    };
    if token_is_expired(&t.expiration) {
        let _ = state.app_db.delete_remote_auth_token(&token);
        return Redirect::to("/").into_response();
    }
    let body = format!(
        r#"<div class="card border-0 shadow-sm"><div class="card-body">
  <h2>Verify Remote Login</h2>
  <p>Approve login request from <code>{}</code> ({})?</p>
  <form method="POST" action="/verify/{}">
    <button type="submit" class="btn btn-primary">Approve Login</button>
  </form>
</div></div>"#,
        escape_xml(&t.request_ip),
        escape_xml(&t.request_user_agent),
        escape_xml(&token)
    );
    Html(render_theme_layout(&cfg, "Verify Login", Some(&user), &[], "", &body)).into_response()
}

async fn verify_token_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(token): Path<String>,
) -> Response {
    if !state.config.read().config_remote_login {
        return StatusCode::FORBIDDEN.into_response();
    }
    let user = match require_html_user(&state, &headers, peer(ci), &format!("/verify/{token}")) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let _ = state.app_db.verify_remote_auth_token(&token, user.id);
    Redirect::to("/").into_response()
}

async fn ajax_verify_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if !state.config.read().config_remote_login {
        return Json(serde_json::json!({ "status": "error", "message": "Forbidden" })).into_response();
    }
    let token = form.get("token").map(|s| s.as_str()).unwrap_or("");
    let Some(t) = state.app_db.get_remote_auth_token(token).ok().flatten() else {
        return Json(serde_json::json!({ "status": "error", "message": "Token not found" })).into_response();
    };
    if token_is_expired(&t.expiration) {
        let _ = state.app_db.delete_remote_auth_token(token);
        return Json(serde_json::json!({ "status": "error", "message": "Token has expired" })).into_response();
    }
    if !t.verified {
        return Json(serde_json::json!({ "status": "not_verified" })).into_response();
    }
    let Some(user_id) = t.user_id else {
        return Json(serde_json::json!({ "status": "error", "message": "Invalid token user" })).into_response();
    };
    let _ = state.app_db.delete_remote_auth_token(token);
    let cookie = match set_session_cookie(&state, &headers, user_id) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut resp = Json(serde_json::json!({ "status": "success" })).into_response();
    resp.headers_mut().append(header::SET_COOKIE, cookie);
    resp
}
