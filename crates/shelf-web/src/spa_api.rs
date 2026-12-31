use std::path::Path;

use axum::extract::{Multipart, Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sysinfo::System;

use shelf_auth::hash_password;
use shelf_core::{constants, AppConfig, Pagination};
use shelf_db::{BookFilter, BookUpdate, CalibreDb};
use shelf_media::converter::extract_cbr_cover;
use shelf_media::extract_metadata;
use shelf_media::uploader::{calibre_safe_filename, is_allowed_upload_extension};

use crate::auth::{
    csrf_token_for_headers, json_error, require_api_user, MaybeConnectInfo,
};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/bootstrap", get(bootstrap))
        .route("/api/v1/catalog", get(catalog))
        .route("/api/v1/facets/{kind}", get(facets))
        .route("/api/v1/suggest/{kind}", get(suggest))
        .route("/api/v1/books/{id}", put(update_book).delete(delete_book))
        .route("/api/v1/books/{id}/toggle-read", post(toggle_read))
        .route("/api/v1/books/{id}/toggle-archived", post(toggle_archived))
        .route("/api/v1/books/bulk", post(bulk_books))
        .route(
            "/api/v1/upload",
            post(upload_json).layer(axum::extract::DefaultBodyLimit::max(512 * 1024 * 1024)),
        )
        .route("/api/v1/shelves/{id}", put(update_shelf).delete(delete_shelf))
        .route("/api/v1/shelves/{id}/books/{book_id}", post(add_book_to_shelf).delete(remove_book_from_shelf))
        .route("/api/v1/profile", put(update_profile))
        .route("/api/v1/me/sessions/revoke-others", post(revoke_other_sessions))
        .route("/api/v1/tasks", get(list_tasks))
        .route("/api/v1/tasks/{id}/cancel", post(cancel_task))
        .route("/api/v1/admin/overview", get(admin_overview))
        .route("/api/v1/admin/config", get(admin_get_config).put(admin_save_config))
        .route("/api/v1/admin/dbconfig", post(admin_save_dbconfig))
        .route("/api/v1/admin/users", get(admin_list_users).post(admin_create_user))
        .route("/api/v1/admin/users/{id}", put(admin_update_user).delete(admin_delete_user))
        .route("/api/v1/i18n/{locale}", get(get_i18n_catalog))
        .route("/api/v1/languages", get(list_iso_languages))
        .route("/api/v1/admin/domains", get(admin_list_domains).post(admin_add_domain))
        .route("/api/v1/admin/duplicates", get(admin_find_duplicates))
        .route("/api/v1/stats", get(library_and_reading_stats))
        .route("/api/v1/stats/goal", put(save_reading_goal))
        .route("/api/v1/books/{id}/libraries", get(get_book_libraries))
        .route("/api/v1/libraries/add", post(libraries_add))
        .route("/api/v1/libraries/{id}/remove", post(libraries_remove))
        .route("/api/v1/libraries/own", axum::routing::patch(libraries_toggle_own_private))
        .route("/api/v1/libraries/offers", get(libraries_get_offers).post(libraries_answer_offers))
        .route("/api/v1/libraries/trust/{user_id}", put(libraries_trust_on).delete(libraries_trust_off))
        .route("/api/v1/libraries/child-uploads", get(libraries_get_child_uploads).post(libraries_answer_child_uploads))
        .route("/api/v1/libraries/my-uploads", get(libraries_get_my_uploads))
        .route("/api/v1/admin/libraries", get(admin_list_libraries).post(admin_create_library))
        .route("/api/v1/admin/libraries/settings", put(admin_save_library_settings))
        .route("/api/v1/admin/libraries/{id}", put(admin_update_library).delete(admin_delete_library))
        .route("/api/v1/admin/domains/{id}", axum::routing::delete(admin_delete_domain))
        .route("/api/v1/admin/restrictions", get(admin_get_restrictions).put(admin_save_restrictions))
        .route("/api/v1/admin/logs", get(admin_get_logs))
        .route("/api/v1/admin/mail/test", post(admin_test_mail))
        .route("/api/v1/admin/mail/gmail/auth-url", post(admin_gmail_auth_url))
        .route("/api/v1/admin/mail/gmail/callback", get(admin_gmail_callback))
        .route("/api/v1/admin/mail/gmail/disconnect", post(admin_gmail_disconnect))
        .route("/api/v1/remote-login", post(create_remote_login_token))
        .route("/api/v1/books/{id}/cover", post(upload_book_cover))
        .route("/api/v1/books/{id}/cover-url", post(apply_book_cover_url))
        .route("/api/v1/books/{id}/convert", post(convert_book_json))
        .route("/api/v1/books/{id}/custom-columns", get(get_book_custom_columns).put(save_book_custom_columns))
        .route("/api/v1/books/{id}/bookmark/{format}", get(get_book_bookmark).post(save_book_bookmark))
        .route("/api/v1/books/{id}/sync-progress/{format}", get(get_sync_progress).post(save_sync_progress))
        .route("/api/v1/books/{id}/annotations", get(list_book_annotations).post(create_book_annotation))
        .route("/api/v1/books/{id}/annotations/export", get(export_book_annotations))
        .route("/api/v1/books/{id}/annotations/{ann_id}", put(update_book_annotation).delete(delete_book_annotation))
        .route("/api/v1/metadata/providers", get(metadata_providers_json))
        .route("/api/v1/metadata/search", post(metadata_search_json))
        .route("/api/v1/admin/metadata/settings", get(admin_get_metadata_settings).put(admin_save_metadata_settings))
        .route("/api/v1/admin/taxonomy/{kind}", get(admin_list_taxonomy).post(admin_create_taxonomy))
        .route("/api/v1/admin/taxonomy/{kind}/{id}", put(admin_rename_taxonomy).delete(admin_delete_taxonomy))
        .route("/api/v1/admin/taxonomy/{kind}/{id}/books", get(admin_list_taxonomy_books).post(admin_assign_taxonomy_books))
        .route("/api/v1/admin/taxonomy/{kind}/{id}/books/{book_id}", delete(admin_unassign_taxonomy_book))
        .route("/api/v1/admin/ipban", get(admin_get_ipban).delete(admin_clear_ipban))
        .route("/api/v1/admin/ipban/config", put(admin_save_ipban_config))
        .route("/api/v1/admin/ipban/ban", post(admin_manual_ipban))
        .route("/api/v1/admin/ipban/unban", post(admin_unban_ip))
}

fn require_admin(state: &AppState, headers: &HeaderMap, ci: MaybeConnectInfo) -> Result<shelf_db::User, Response> {
    let user = require_api_user(state, headers, ci.0)?;
    if !user.is_admin() {
        return Err(json_error(StatusCode::FORBIDDEN, "Admin permission required"));
    }
    Ok(user)
}

#[derive(Serialize)]
struct SafeConfigView {
    mail_server: String,
    mail_port: i64,
    mail_use_ssl: i64,
    mail_login: String,
    mail_from: String,
    mail_server_type: i64,
    mail_gmail_token: String,
    mail_configured: bool,

    config_calibre_dir: String,
    config_calibre_split: bool,
    config_calibre_split_dir: String,
    config_port: u16,
    config_external_port: u16,
    config_certfile: String,
    config_keyfile: String,
    config_trustedhosts: String,
    config_calibre_web_title: String,
    public_url: String,
    config_books_per_page: i64,
    config_random_books: i64,
    config_authors_max: i64,
    config_read_column: i64,
    config_restricted_column: i64,
    config_title_regex: String,
    config_theme: i64,
    config_uploading: bool,
    config_anonbrowse: bool,
    config_public_reg: bool,
    config_remote_login: bool,
    config_kobo_sync: bool,
    config_kobo_proxy: bool,
    config_kobo_sync_limit: i64,
    config_default_role: i64,
    config_default_language: String,
    config_default_locale: String,
    config_googlebooks_api_key: String,
    config_login_type: i64,
    config_binariesdir: String,
    config_converterpath: String,
    config_kepubifypath: String,
    config_rarfile_location: String,
    default_convert_engine: String,
    kosync_enabled: bool,
    config_upload_formats: String,
    config_unicode_filename: bool,
    config_embed_metadata: bool,
    config_check_extensions: bool,
    config_ratelimiter: bool,
    config_password_policy: bool,
    config_password_min_length: usize,
    config_password_number: bool,
    config_password_lower: bool,
    config_password_upper: bool,
    config_password_special: bool,
    config_allow_reverse_proxy_header_login: bool,
    config_reverse_proxy_login_header_name: String,
    config_reverse_proxy_trusted_ips: String,
    config_ldap_provider_url: String,
    config_ldap_port: u16,
    config_ldap_encryption: i64,
    config_ldap_dn: String,
    config_ldap_user_object: String,
    config_ldap_serv_username: String,
    config_ldap_group_name: String,
    config_ldap_group_members_field: String,
    config_ldap_openldap: bool,
    schedule_start_time: i64,
    schedule_duration: i64,
    schedule_generate_book_covers: bool,
    schedule_generate_series_covers: bool,
    schedule_reconnect: bool,
    schedule_metadata_backup: bool,
    db_configured: bool,
}

impl From<&AppConfig> for SafeConfigView {
    fn from(c: &AppConfig) -> Self {
        Self {
            mail_server: c.mail_server.clone(),
            mail_port: c.mail_port,
            mail_use_ssl: c.mail_use_ssl,
            mail_login: c.mail_login.clone(),
            mail_from: c.mail_from.clone(),
            mail_server_type: c.mail_server_type,
            mail_gmail_token: c.mail_gmail_token.clone(),
            mail_configured: c.mail_server_configured(),
            config_calibre_dir: c.config_calibre_dir.clone().unwrap_or_default(),
            config_calibre_split: c.config_calibre_split,
            config_calibre_split_dir: c.config_calibre_split_dir.clone().unwrap_or_default(),
            config_port: c.config_port,
            config_external_port: c.config_external_port,
            config_certfile: c.config_certfile.clone().unwrap_or_default(),
            config_keyfile: c.config_keyfile.clone().unwrap_or_default(),
            config_trustedhosts: c.config_trustedhosts.clone(),
            config_calibre_web_title: c.config_calibre_web_title.clone(),
            public_url: String::new(),
            config_books_per_page: c.config_books_per_page,
            config_random_books: c.config_random_books,
            config_authors_max: c.config_authors_max,
            config_read_column: c.config_read_column,
            config_restricted_column: c.config_restricted_column,
            config_title_regex: c.config_title_regex.clone(),
            config_theme: c.config_theme,
            config_uploading: c.config_uploading == 1,
            config_anonbrowse: c.config_anonbrowse == 1,
            config_public_reg: c.config_public_reg == 1,
            config_remote_login: c.config_remote_login,
            config_kobo_sync: c.config_kobo_sync,
            config_kobo_proxy: c.config_kobo_proxy,
            config_kobo_sync_limit: c.config_kobo_sync_limit,
            config_default_role: c.config_default_role,
            config_default_language: c.config_default_language.clone(),
            config_default_locale: c.config_default_locale.clone(),
            config_googlebooks_api_key: c.config_googlebooks_api_key.clone(),
            config_login_type: c.config_login_type,
            config_binariesdir: c.config_binariesdir.clone().unwrap_or_default(),
            config_converterpath: c.config_converterpath.clone().unwrap_or_default(),
            config_kepubifypath: c.config_kepubifypath.clone().unwrap_or_default(),
            config_rarfile_location: c.config_rarfile_location.clone().unwrap_or_default(),
            default_convert_engine: "auto".into(),
            kosync_enabled: true,
            config_upload_formats: c.config_upload_formats.clone(),
            config_unicode_filename: c.config_unicode_filename,
            config_embed_metadata: c.config_embed_metadata,
            config_check_extensions: c.config_check_extensions,
            config_ratelimiter: c.config_ratelimiter,
            config_password_policy: c.config_password_policy,
            config_password_min_length: c.config_password_min_length,
            config_password_number: c.config_password_number,
            config_password_lower: c.config_password_lower,
            config_password_upper: c.config_password_upper,
            config_password_special: c.config_password_special,
            config_allow_reverse_proxy_header_login: c.config_allow_reverse_proxy_header_login,
            config_reverse_proxy_login_header_name: c.config_reverse_proxy_login_header_name.clone().unwrap_or_default(),
            config_reverse_proxy_trusted_ips: c.config_reverse_proxy_trusted_ips.clone(),
            config_ldap_provider_url: c.config_ldap_provider_url.clone(),
            config_ldap_port: c.config_ldap_port,
            config_ldap_encryption: c.config_ldap_encryption,
            config_ldap_dn: c.config_ldap_dn.clone(),
            config_ldap_user_object: c.config_ldap_user_object.clone(),
            config_ldap_serv_username: c.config_ldap_serv_username.clone(),
            config_ldap_group_name: c.config_ldap_group_name.clone(),
            config_ldap_group_members_field: c.config_ldap_group_members_field.clone(),
            config_ldap_openldap: c.config_ldap_openldap,
            schedule_start_time: c.schedule_start_time,
            schedule_duration: c.schedule_duration,
            schedule_generate_book_covers: c.schedule_generate_book_covers,
            schedule_generate_series_covers: c.schedule_generate_series_covers,
            schedule_reconnect: c.schedule_reconnect,
            schedule_metadata_backup: c.schedule_metadata_backup,
            db_configured: c.db_configured,
        }
    }
}

async fn bootstrap(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let cfg = state.config.read().clone();
    let user = crate::auth::current_user(&state, &headers, ci.0).or_else(|| {
        if cfg.config_anonbrowse == 1 {
            state.app_db.anonymous_user().ok().flatten()
        } else {
            None
        }
    });
    let shelves = user
        .as_ref()
        .and_then(|u| state.app_db.list_shelves_for_user(u.id).ok())
        .unwrap_or_default();
    let read_ids = user
        .as_ref()
        .filter(|u| !u.is_anonymous())
        .and_then(|u| state.app_db.get_read_book_ids(u.id).ok())
        .unwrap_or_default();
    let archived_ids = user
        .as_ref()
        .filter(|u| !u.is_anonymous())
        .and_then(|u| state.app_db.get_archived_book_ids(u.id).ok())
        .unwrap_or_default();
    let stats = state.current_calibre_db().and_then(|db| db.count_stats().ok());
    let csrf = csrf_token_for_headers(&state, &headers);
    let libraries = user
        .as_ref()
        .map(|u| state.app_db.library_choices_for_user(u))
        .unwrap_or_default();
    let library_targets = user
        .as_ref()
        .filter(|u| !u.is_anonymous())
        .map(|u| state.app_db.library_targets_for_user(u))
        .unwrap_or_default();
    let personal_libraries_enabled = state.app_db.libraries_personal_enabled();
    let default_library_view = state.app_db.libraries_default_view();
    let default_library = user
        .as_ref()
        .filter(|u| {
            !u.is_anonymous()
                && (u.is_child() || (personal_libraries_enabled && default_library_view == "own"))
        })
        .and_then(|u| state.app_db.own_library(u.id).ok().flatten())
        .filter(|l| libraries.iter().any(|c| c.id == l.id))
        .map(|l| l.id);
    let library_offers = user
        .as_ref()
        .filter(|u| !u.is_anonymous() && !u.is_child())
        .and_then(|u| state.app_db.list_offers_for_user(u.id).ok())
        .map(|v| v.len())
        .unwrap_or(0);
    let child_uploads_pending = user
        .as_ref()
        .filter(|u| !u.is_anonymous() && !u.is_child())
        .and_then(|u| state.app_db.list_child_uploads_for_user(u).ok())
        .map(|v| v.len())
        .unwrap_or(0);
    let uploads_checked = user
        .as_ref()
        .map(|u| u.is_child() && u.check_uploads)
        .unwrap_or(false);

    let display_title = match cfg.config_calibre_web_title.trim() {
        "" | "Calibre-Web" => "ShelfRS",
        other => other,
    };

    let oidc = crate::integrations::load_oidc_config(&state);

    Json(serde_json::json!({
        "info": {
            "title": display_title,
            "public_url": state.app_db.public_url(),
            "version": constants::STABLE_VERSION,
            "theme": cfg.config_theme,
            "books_per_page": cfg.config_books_per_page,
            "anon_browse": cfg.config_anonbrowse == 1,
            "uploading": cfg.config_uploading == 1,
            "public_reg": cfg.config_public_reg == 1,
            "remote_login": cfg.config_remote_login,
            "kobo_sync": cfg.config_kobo_sync,
            "mail_configured": cfg.mail_server_configured(),
            "db_configured": cfg.db_configured,
            "default_locale": cfg.config_default_locale,
            "upload_formats": cfg.config_upload_formats,
            "default_convert_engine": state.app_db.default_convert_engine(),
            "oidc": {
                "enabled": oidc.enabled,
                "provider_name": oidc.provider_name,
                "hide_password_login": oidc.hide_password_login,
            },
        },
        "user": user,
        "shelves": shelves,
        "stats": stats,
        "read_ids": read_ids,
        "archived_ids": archived_ids,
        "libraries": libraries,
        "library_targets": library_targets,
        "default_library": default_library,
        "default_library_view": default_library_view,
        "library_offers": library_offers,
        "child_uploads_pending": child_uploads_pending,
        "uploads_checked": uploads_checked,
        "personal_libraries_enabled": personal_libraries_enabled,
        "csrf_token": csrf,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
struct CatalogQuery {
    page: Option<usize>,
    per_page: Option<usize>,
    sort: Option<String>,
    q: Option<String>,
    list: Option<String>,
    author_id: Option<i64>,
    author_ids: Option<String>,
    tag_id: Option<i64>,
    tag_ids: Option<String>,
    series_id: Option<i64>,
    series_ids: Option<String>,
    publisher_id: Option<i64>,
    publisher_ids: Option<String>,
    rating_id: Option<i64>,
    language_id: Option<i64>,
    language_ids: Option<String>,
    format: Option<String>,
    shelf_id: Option<i64>,
    missing_cover: Option<bool>,
    has_cover: Option<bool>,
    has_description: Option<bool>,
    has_isbn: Option<bool>,
    has_tags: Option<bool>,
    has_series: Option<bool>,
    has_language: Option<bool>,
    unrated: Option<bool>,
    recent_days: Option<i64>,
    added_since: Option<String>,
    added_until: Option<String>,
    modified_since: Option<String>,
    modified_until: Option<String>,
    pubdate_since: Option<String>,
    pubdate_until: Option<String>,
    min_size_mb: Option<f64>,
    max_size_mb: Option<f64>,
    min_rating: Option<i64>,
    library_id: Option<String>,
}

async fn catalog(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<CatalogQuery>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let cfg = state.config.read().clone();
    let page = q.page.unwrap_or(1).max(1);
    let per_page = q.per_page.unwrap_or(cfg.config_books_per_page.max(1) as usize).clamp(1, 200);

    let mut f = BookFilter::for_user_and_config(&user, &cfg);
    let chosen_lib_raw = q
        .library_id
        .as_deref()
        .or_else(|| headers.get("x-cw-library").and_then(|v| v.to_str().ok()));
    let chosen_library_id: Option<i64> = match chosen_lib_raw {
        Some("all") | Some("0") | Some("") | None => None,
        Some(s) => s.parse::<i64>().ok().filter(|&id| id > 0),
    };
    f.library_filter = state.app_db.library_filter_for_user(&user, chosen_library_id);
    f.search = q.q.filter(|s| !s.trim().is_empty());
    f.sort = q.sort.unwrap_or_else(|| "new".into());
    let parse_ids = |raw: Option<String>| -> Vec<i64> {
        let mut out = Vec::new();
        if let Some(s) = raw {
            for part in s.split(',') {
                if let Ok(id) = part.trim().parse::<i64>() {
                    if id > 0 && !out.contains(&id) {
                        out.push(id);
                    }
                }
            }
        }
        out
    };
    f.author_id = q.author_id;
    f.author_ids = parse_ids(q.author_ids);
    f.tag_id = q.tag_id;
    f.tag_ids = parse_ids(q.tag_ids);
    f.series_id = q.series_id;
    f.series_ids = parse_ids(q.series_ids);
    f.publisher_id = q.publisher_id;
    f.publisher_ids = parse_ids(q.publisher_ids);
    f.rating_id = q.rating_id;
    f.language_id = q.language_id;
    f.language_ids = parse_ids(q.language_ids);
    f.format = q.format.filter(|s| !s.trim().is_empty());
    f.missing_cover = q.missing_cover.unwrap_or(false);
    f.has_cover = q.has_cover;
    f.has_description = q.has_description;
    f.has_isbn = q.has_isbn;
    f.has_tags = q.has_tags;
    f.has_series = q.has_series;
    f.has_language = q.has_language;
    f.unrated = q.unrated.unwrap_or(false);
    f.recent_days = q.recent_days.filter(|&d| d > 0 && d <= 3650);
    f.added_since = q.added_since;
    f.added_until = q.added_until;
    f.modified_since = q.modified_since;
    f.modified_until = q.modified_until;
    f.pubdate_since = q.pubdate_since;
    f.pubdate_until = q.pubdate_until;
    f.min_size_bytes = q
        .min_size_mb
        .filter(|&v| v > 0.0)
        .map(|v| (v * 1024.0 * 1024.0).round() as i64);
    f.max_size_bytes = q
        .max_size_mb
        .filter(|&v| v > 0.0)
        .map(|v| (v * 1024.0 * 1024.0).round() as i64);
    if let Some(mr) = q.min_rating.filter(|&r| r > 0) {
        f.min_rating = Some(mr);
    }
    f.offset = (page - 1) * per_page;
    f.limit = per_page;

    if let Some(sid) = q.shelf_id {
        if let Ok(Some(shelf)) = state.app_db.get_shelf_for_user(sid, user.id, user.is_anonymous()) {
            f.include_ids = Some(state.app_db.get_shelf_book_ids(shelf.id).unwrap_or_default());
        } else {
            return json_error(StatusCode::NOT_FOUND, "Shelf not found");
        }
    }

    match q.list.as_deref() {
        Some("hot") => {
            f.include_ids = Some(state.app_db.list_hot_book_ids(0, 200).unwrap_or_default());
            f.sort = "stored".into();
        }
        Some("rated") => f.min_rating = Some(9),
        Some("discover") => f.random = true,
        Some("read") if !user.is_anonymous() => {
            f.include_ids = Some(state.app_db.get_read_book_ids(user.id).unwrap_or_default());
        }
        Some("unread") if !user.is_anonymous() => {
            f.exclude_ids = Some(state.app_db.get_read_book_ids(user.id).unwrap_or_default());
        }
        Some("archived") if !user.is_anonymous() => {
            f.include_ids = Some(state.app_db.get_archived_book_ids(user.id).unwrap_or_default());
        }
        Some("downloads") if !user.is_anonymous() => {
            f.include_ids = Some(state.app_db.get_download_book_ids(user.id).unwrap_or_default());
            f.sort = "stored".into();
        }
        _ => {}
    }

    match db.query_books_full(&f) {
        Ok((books, total)) => {
            let pag = Pagination::new(page, per_page, total);
            let reading_progress = if !user.is_anonymous() {
                let ids: Vec<i64> = books.iter().map(|b| b.id).collect();
                state.app_db.reading_progress_for_books(user.id, &user.name, &ids)
            } else {
                std::collections::HashMap::new()
            };
            Json(serde_json::json!({
                "items": books,
                "page": pag.page,
                "per_page": pag.per_page,
                "total": pag.total_count,
                "pages": pag.pages(),
                "reading_progress": reading_progress,
            }))
            .into_response()
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn facets(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(kind): AxumPath<String>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let val = match kind.as_str() {
        "authors" => serde_json::to_value(db.list_authors().unwrap_or_default()),
        "tags" => serde_json::to_value(db.list_tags().unwrap_or_default()),
        "series" => serde_json::to_value(db.list_series().unwrap_or_default()),
        "publishers" => serde_json::to_value(db.list_publishers(0, 500).map(|(v, _)| v).unwrap_or_default()),
        "languages" => {
            let items: Vec<_> = db
                .list_languages()
                .unwrap_or_default()
                .into_iter()
                .map(|n| {
                    serde_json::json!({
                        "id": n.id,
                        "code": n.name,
                        "name": shelf_core::iso_languages::language_name(&n.name),
                        "count": n.count
                    })
                })
                .collect();
            Ok(serde_json::Value::Array(items))
        }
        "ratings" => {
            let items: Vec<_> = db
                .list_ratings()
                .unwrap_or_default()
                .into_iter()
                .map(|(id, rating, count)| {
                    serde_json::json!({
                        "id": id,
                        "name": format!("{} Stars", rating / 2),
                        "rating": rating,
                        "count": count
                    })
                })
                .collect();
            Ok(serde_json::Value::Array(items))
        }
        "formats" => {
            let items: Vec<_> = db
                .list_formats()
                .unwrap_or_default()
                .into_iter()
                .map(|(fmt, count)| serde_json::json!({ "id": fmt, "name": fmt, "count": count }))
                .collect();
            Ok(serde_json::Value::Array(items))
        }
        _ => return json_error(StatusCode::NOT_FOUND, "Unknown facet kind"),
    };
    Json(val.unwrap_or(serde_json::json!([]))).into_response()
}

#[derive(Deserialize, Default)]
struct SuggestQuery {
    q: Option<String>,
}

async fn suggest(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(kind): AxumPath<String>,
    Query(q): Query<SuggestQuery>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return Json(serde_json::json!([])).into_response();
    };
    let raw = q.q.unwrap_or_default();
    let raw_trimmed = raw.trim();
    let needle = shelf_core::string_helper::fold_search(raw_trimmed);
    let list = match kind.as_str() {
        "authors" => db.list_authors().unwrap_or_default(),
        "tags" => db.list_tags().unwrap_or_default(),
        "series" => db.list_series().unwrap_or_default(),
        "publishers" => db.list_publishers(0, 500).map(|(v, _)| v).unwrap_or_default(),
        _ => return Json(serde_json::json!([])).into_response(),
    };
    let mut names: Vec<String> = list
        .into_iter()
        .map(|n| n.name)
        .filter(|name| {
            needle.is_empty()
                || shelf_core::string_helper::fuzzy_search_match(name, raw_trimmed)
        })
        .collect();
    if !needle.is_empty() {
        names.sort_by_key(|name| {
            let folded = shelf_core::string_helper::fold_search(name);
            if folded == needle {
                0
            } else if folded.starts_with(&needle) {
                1
            } else if folded.contains(&needle) {
                2
            } else {
                3
            }
        });
    }
    let out: Vec<String> = names.into_iter().take(20).collect();
    Json(out).into_response()
}

#[derive(Deserialize)]
struct BookUpdateBody {
    title: String,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    series: Option<String>,
    #[serde(default)]
    series_index: f64,
    publisher: Option<String>,
    #[serde(default)]
    languages: Vec<String>,
    rating: Option<i64>,
    comments: Option<String>,
    pubdate: Option<String>,
}

async fn update_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<BookUpdateBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.can_edit() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Edit permission required");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let upd = BookUpdate {
        title: body.title.trim().to_string(),
        authors: body.authors,
        tags: body.tags,
        series: body.series.filter(|s| !s.trim().is_empty()),
        series_index: if body.series_index > 0.0 { body.series_index } else { 1.0 },
        publisher: body.publisher.filter(|s| !s.trim().is_empty()),
        languages: body.languages,
        rating: body.rating,
        comments: body.comments.map(|c| shelf_media::clean_html::clean_html(&c)),
        pubdate: body.pubdate,
    };
    if let Err(e) = db.update_book_metadata(id, &upd) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let cfg = state.config.read().clone();
    if state.app_db.async_book_relocate() || state.app_db.network_share_mode() {
        let db_bg = db.clone();
        let cfg_bg = cfg.clone();
        let st_bg = state.clone();
        let user_bg = user.name.clone();
        let title_bg = upd.title.clone();
        let tid = state.tasks.enqueue(&user_bg, "Metadata Sync", &format!("Updating files for {title_bg}"));
        tokio::task::spawn_blocking(move || {
            crate::editbooks::relocate_book_dir_on_metadata_change(&db_bg, id, &cfg_bg);
            crate::editbooks::enqueue_embed_metadata_task(&st_bg, &user_bg, id, &db_bg, &cfg_bg);
            st_bg.tasks.mark_finished(&tid, "Folder & OPF synced in background");
        });
    } else {
        crate::editbooks::relocate_book_dir_on_metadata_change(&db, id, &cfg);
        crate::editbooks::enqueue_embed_metadata_task(&state, &user.name, id, &db, &cfg);
    }
    match db.get_book(id) {
        Ok(Some(book)) => Json(book).into_response(),
        _ => json_error(StatusCode::NOT_FOUND, "Book not found"),
    }
}

async fn delete_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.can_delete() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Delete permission required");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.delete_book(id) {
        Ok(true) => {
            let _ = state.app_db.delete_download(id);
            state.app_db.delete_library_book_refs(id);
            state.app_db.fts_delete_book(id);
            crate::perf_fts::invalidate_cached_cover(&state, id);
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Book not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn toggle_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    match state.app_db.toggle_read_book(user.id, id) {
        Ok(read) => Json(serde_json::json!({ "read": read })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn toggle_archived(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    match state.app_db.toggle_archived_book(user.id, id) {
        Ok(archived) => Json(serde_json::json!({ "archived": archived })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct BulkBooksBody {
    action: String,
    book_ids: Vec<i64>,
    value: Option<String>,
    shelf_id: Option<i64>,
}

async fn bulk_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<BulkBooksBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let mut affected = 0usize;
    match body.action.as_str() {
        "toggle_read" => {
            for id in body.book_ids {
                if state.app_db.toggle_read_book(user.id, id).is_ok() { affected += 1; }
            }
        }
        "toggle_archived" => {
            for id in body.book_ids {
                if state.app_db.toggle_archived_book(user.id, id).is_ok() { affected += 1; }
            }
        }
        "add_to_shelf" => {
            let Some(sid) = body.shelf_id else {
                return json_error(StatusCode::BAD_REQUEST, "Missing shelf_id");
            };
            if let Ok(Some(shelf)) = state.app_db.get_shelf_for_user(sid, user.id, false) {
                if shelf.user_id == user.id || user.is_admin() {
                    for id in body.book_ids {
                        if state.app_db.add_book_to_shelf(sid, id).is_ok() { affected += 1; }
                    }
                }
            }
        }
        "add_tag" => {
            if !user.can_edit() && !user.is_admin() {
                return json_error(StatusCode::FORBIDDEN, "Edit permission required");
            }
            let tag = body.value.unwrap_or_default().trim().to_string();
            if tag.is_empty() {
                return json_error(StatusCode::BAD_REQUEST, "Missing tag value");
            }
            if let Some(db) = state.current_calibre_db() {
                for id in body.book_ids {
                    if let Ok(Some(b)) = db.get_book(id) {
                        let mut tags: Vec<String> = b.tags.into_iter().map(|t| t.name).collect();
                        if !tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                            tags.push(tag.clone());
                        }
                        let upd = BookUpdate {
                            title: b.title,
                            authors: b.authors.into_iter().map(|a| a.name).collect(),
                            tags,
                            series: b.series.map(|s| s.name),
                            series_index: b.series_index,
                            publisher: b.publishers.first().map(|p| p.name.clone()),
                            languages: b.languages,
                            rating: b.rating,
                            comments: b.comments,
                            pubdate: Some(b.pubdate),
                        };
                        if db.update_book_metadata(id, &upd).is_ok() { affected += 1; }
                    }
                }
            }
        }
        "delete" => {
            if !user.can_delete() && !user.is_admin() {
                return json_error(StatusCode::FORBIDDEN, "Delete permission required");
            }
            if let Some(db) = state.current_calibre_db() {
                for id in body.book_ids {
                    if db.delete_book(id).unwrap_or(false) {
                        let _ = state.app_db.delete_download(id);
                        affected += 1;
                    }
                }
            }
        }
        _ => return json_error(StatusCode::BAD_REQUEST, "Unknown bulk action"),
    }
    Json(serde_json::json!({ "ok": true, "affected": affected })).into_response()
}

async fn upload_json(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    mut multipart: Multipart,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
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

    let mut book_ids = Vec::new();
    let mut pending_approval = Vec::new();
    let mut errors = Vec::new();
    while let Ok(Some(field)) = multipart.next_field().await {
        let Some(orig_name) = field.file_name().map(String::from) else {
            continue;
        };
        if !is_allowed_upload_extension(&orig_name, &cfg.config_upload_formats) {
            errors.push(format!("Extension not allowed: {orig_name}"));
            continue;
        }
        let ext = Path::new(&orig_name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let Ok(bytes) = field.bytes().await else {
            errors.push(format!("Failed reading {orig_name}"));
            continue;
        };
        let Ok(tmp) = tempfile::Builder::new().suffix(&format!(".{ext}")).tempfile() else {
            errors.push(format!("Temp file error for {orig_name}"));
            continue;
        };
        if std::fs::write(tmp.path(), &bytes).is_err() {
            errors.push(format!("Failed writing temp file for {orig_name}"));
            continue;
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
            Err(e) => {
                errors.push(format!("{orig_name}: {e}"));
                continue;
            }
        };
        let final_rel = format!("{author_dir}/{title_dir} ({book_id})");
        let final_dir = db.library_dir().join(&final_rel);
        if std::fs::create_dir_all(&final_dir).is_err() {
            errors.push(format!("Cannot create folder for {orig_name}"));
            continue;
        }
        if std::fs::write(final_dir.join(format!("{title_stem}.{ext}")), &bytes).is_err() {
            errors.push(format!("Cannot save {orig_name}"));
            continue;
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
        crate::editbooks::write_metadata_opf(&db, book_id);
        crate::perf_fts::enqueue_fts_index_book(&state, &user.name, book_id);
        let held = state.app_db.record_user_upload(&user, book_id).unwrap_or(false);
        if held {
            pending_approval.push(book_id);
            let tid = state.tasks.enqueue(&user.name, "Upload", &format!("Uploaded {} (awaiting approval)", meta.title));
            state.tasks.mark_finished(&tid, &format!("Book #{book_id} waiting for adult approval"));
        } else {
            let tid = state.tasks.enqueue(&user.name, "Upload", &format!("Uploaded {}", meta.title));
            state.tasks.mark_finished(&tid, &format!("Book #{book_id} added"));
            book_ids.push(book_id);
        }
    }

    let books = db.get_books_batch(&book_ids).unwrap_or_default();
    Json(serde_json::json!({
        "ok": errors.is_empty() || !book_ids.is_empty() || !pending_approval.is_empty(),
        "book_ids": book_ids,
        "pending_approval": pending_approval,
        "books": books,
        "errors": errors,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct UpdateShelfBody {
    name: String,
    #[serde(default)]
    is_public: bool,
    #[serde(default)]
    kobo_sync: bool,
}

async fn update_shelf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<UpdateShelfBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let Some(shelf) = state.app_db.get_shelf_for_user(id, user.id, false).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Shelf not found");
    };
    if shelf.user_id != user.id && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Forbidden");
    }
    if (shelf.is_public || body.is_public) && !user.can_edit_shelves() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Public shelf permission required");
    }
    let _ = state.app_db.update_shelf(id, body.name.trim(), body.is_public, body.kobo_sync);
    Json(serde_json::json!({ "ok": true })).into_response()
}


async fn delete_shelf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let Some(shelf) = state.app_db.get_shelf_for_user(id, user.id, false).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Shelf not found");
    };
    if shelf.user_id != user.id && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Forbidden");
    }
    if shelf.is_public && !user.can_edit_shelves() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Public shelf permission required");
    }
    let _ = state.app_db.delete_shelf(id, user.id);
    Json(serde_json::json!({ "ok": true })).into_response()
}


async fn add_book_to_shelf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((shelf_id, book_id)): AxumPath<(i64, i64)>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let Some(shelf) = state.app_db.get_shelf_for_user(shelf_id, user.id, false).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Shelf not found");
    };
    if shelf.user_id != user.id && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Forbidden");
    }
    let _ = state.app_db.add_book_to_shelf(shelf_id, book_id);
    Json(serde_json::json!({ "ok": true })).into_response()
}


async fn remove_book_from_shelf(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((shelf_id, book_id)): AxumPath<(i64, i64)>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let Some(shelf) = state.app_db.get_shelf_for_user(shelf_id, user.id, false).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Shelf not found");
    };
    if shelf.user_id != user.id && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Forbidden");
    }
    let _ = state.app_db.remove_book_from_shelf(shelf_id, book_id);
    Json(serde_json::json!({ "ok": true })).into_response()
}


#[derive(Deserialize)]
struct ProfileBody {
    email: Option<String>,
    kindle_mail: Option<String>,
    locale: Option<String>,
    default_language: Option<String>,
    password: Option<String>,
}

async fn update_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<ProfileBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Login required"),
    };
    let email = body.email.as_deref().map(str::trim).unwrap_or(&user.email);
    let kindle = body.kindle_mail.as_deref().map(str::trim).unwrap_or(&user.kindle_mail);
    let locale = body.locale.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&user.locale);
    let lang = body.default_language.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&user.default_language);
    let pw_raw = body.password.as_deref().filter(|s| !s.is_empty());
    if pw_raw.is_some() && !user.can_passwd() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Password change permission required");
    }
    let pw_hash = pw_raw.and_then(|p| hash_password(p).ok());
    if let Err(e) = state.app_db.update_user_profile(user.id, email, kindle, locale, lang, pw_hash.as_deref()) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let updated = state.app_db.find_user_by_id(user.id).ok().flatten();
    Json(serde_json::json!({ "ok": true, "user": updated })).into_response()
}

async fn list_tasks(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let tasks: Vec<_> = if user.is_admin() {
        state.tasks.list()
    } else {
        state.tasks.list().into_iter().filter(|t| t.user == user.name).collect()
    };
    Json(tasks).into_response()
}

async fn cancel_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    Json(serde_json::json!({ "ok": state.tasks.cancel(&id) })).into_response()
}

async fn admin_overview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let stats = state.current_calibre_db().and_then(|db| db.count_stats().ok());
    let users = state.app_db.list_users().unwrap_or_default();
    let cfg = state.config.read().clone();
    let mut sys = System::new();
    sys.refresh_memory();
    let mem_mb = sys.used_memory() / (1024 * 1024);
    let mut cfg_view = SafeConfigView::from(&cfg);
    cfg_view.public_url = state.app_db.public_url();
    cfg_view.default_convert_engine = state.app_db.default_convert_engine();
    cfg_view.kosync_enabled = state.app_db.kosync_enabled();
    let default_admin_password = users
        .iter()
        .find(|u| u.name.eq_ignore_ascii_case("admin"))
        .map(|u| shelf_auth::verify_password(constants::DEFAULT_PASSWORD, &u.password))
        .unwrap_or(false);
    Json(serde_json::json!({
        "version": constants::STABLE_VERSION,
        "engine": "rust",
        "memory_mb": mem_mb,
        "stats": stats,
        "users_count": users.len(),
        "users": users,
        "config": cfg_view,
        "tasks_count": state.tasks.list().len(),
        "default_admin_password": default_admin_password,
    }))
    .into_response()
}

async fn admin_get_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let cfg = state.config.read().clone();
    let mut cfg_view = SafeConfigView::from(&cfg);
    cfg_view.public_url = state.app_db.public_url();
    cfg_view.default_convert_engine = state.app_db.default_convert_engine();
    cfg_view.kosync_enabled = state.app_db.kosync_enabled();
    Json(cfg_view).into_response()
}

async fn admin_save_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<serde_json::Value>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let mut cfg = state.config.read().clone();
    let str_f = |k: &str| body.get(k).and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let i64_f = |k: &str| body.get(k).and_then(|v| v.as_i64());
    let bool_f = |k: &str| body.get(k).and_then(|v| v.as_bool());

    if let Some(v) = str_f("config_calibre_web_title") { cfg.config_calibre_web_title = v; }
    if let Some(v) = i64_f("config_port") { cfg.config_port = v.clamp(1, 65535) as u16; }
    if let Some(v) = i64_f("config_external_port") { cfg.config_external_port = v.clamp(1, 65535) as u16; }
    if let Some(v) = str_f("config_certfile") { cfg.config_certfile = Some(v); }
    if let Some(v) = str_f("config_keyfile") { cfg.config_keyfile = Some(v); }
    if let Some(v) = str_f("config_trustedhosts") { cfg.config_trustedhosts = v; }
    if let Some(v) = bool_f("config_ratelimiter") { cfg.config_ratelimiter = v; }
    if let Some(v) = i64_f("config_theme") { cfg.config_theme = v; }
    if let Some(v) = str_f("config_default_locale") { cfg.config_default_locale = v; }
    if let Some(v) = str_f("config_default_language") { cfg.config_default_language = v; }
    if let Some(v) = i64_f("config_books_per_page") { cfg.config_books_per_page = v.clamp(1, 200); }
    if let Some(v) = i64_f("config_random_books") { cfg.config_random_books = v.max(0); }
    if let Some(v) = i64_f("config_authors_max") { cfg.config_authors_max = v.max(0); }
    if let Some(v) = i64_f("config_read_column") { cfg.config_read_column = v.max(0); }
    if let Some(v) = i64_f("config_restricted_column") { cfg.config_restricted_column = v.max(0); }
    if let Some(v) = str_f("config_title_regex") { cfg.config_title_regex = v; }
    if let Some(v) = bool_f("config_anonbrowse") { cfg.config_anonbrowse = if v { 1 } else { 0 }; }
    if let Some(v) = bool_f("config_uploading") { cfg.config_uploading = if v { 1 } else { 0 }; }
    if let Some(v) = bool_f("config_public_reg") { cfg.config_public_reg = if v { 1 } else { 0 }; }
    if let Some(v) = bool_f("config_remote_login") { cfg.config_remote_login = v; }
    if let Some(v) = bool_f("config_kobo_sync") { cfg.config_kobo_sync = v; }
    if let Some(v) = bool_f("config_kobo_proxy") { cfg.config_kobo_proxy = v; }
    if let Some(v) = i64_f("config_kobo_sync_limit") { cfg.config_kobo_sync_limit = v.max(1); }
    if let Some(v) = i64_f("config_default_role") {
        cfg.config_default_role = v & !constants::ROLE_ANONYMOUS;
    }
    if let Some(v) = bool_f("config_embed_metadata") { cfg.config_embed_metadata = v; }
    if let Some(v) = bool_f("config_unicode_filename") { cfg.config_unicode_filename = v; }
    if let Some(v) = bool_f("config_check_extensions") { cfg.config_check_extensions = v; }
    if let Some(v) = str_f("config_upload_formats") { cfg.config_upload_formats = v; }
    if let Some(v) = str_f("config_googlebooks_api_key") { cfg.config_googlebooks_api_key = v; }
    if let Some(v) = str_f("config_binariesdir") { cfg.config_binariesdir = Some(v); }
    if let Some(v) = str_f("config_converterpath") { cfg.config_converterpath = Some(v); }
    if let Some(v) = str_f("config_kepubifypath") { cfg.config_kepubifypath = Some(v); }
    if let Some(v) = str_f("config_rarfile_location") { cfg.config_rarfile_location = Some(v); }
    if let Some(v) = i64_f("config_login_type") { cfg.config_login_type = v; }
    if let Some(v) = bool_f("config_password_policy") { cfg.config_password_policy = v; }
    if let Some(v) = i64_f("config_password_min_length") { cfg.config_password_min_length = v.max(4) as usize; }
    if let Some(v) = bool_f("config_password_number") { cfg.config_password_number = v; }
    if let Some(v) = bool_f("config_password_lower") { cfg.config_password_lower = v; }
    if let Some(v) = bool_f("config_password_upper") { cfg.config_password_upper = v; }
    if let Some(v) = bool_f("config_password_special") { cfg.config_password_special = v; }
    if let Some(v) = bool_f("config_allow_reverse_proxy_header_login") { cfg.config_allow_reverse_proxy_header_login = v; }
    if let Some(v) = str_f("config_reverse_proxy_login_header_name") { cfg.config_reverse_proxy_login_header_name = Some(v); }
    if let Some(v) = str_f("config_reverse_proxy_trusted_ips") { cfg.config_reverse_proxy_trusted_ips = v; }
    if let Some(v) = str_f("config_ldap_provider_url") { cfg.config_ldap_provider_url = v; }
    if let Some(v) = i64_f("config_ldap_port") { cfg.config_ldap_port = v.clamp(1, 65535) as u16; }
    if let Some(v) = i64_f("config_ldap_encryption") { cfg.config_ldap_encryption = v; }
    if let Some(v) = str_f("config_ldap_dn") { cfg.config_ldap_dn = v; }
    if let Some(v) = str_f("config_ldap_user_object") { cfg.config_ldap_user_object = v; }
    if let Some(v) = str_f("config_ldap_serv_username") { cfg.config_ldap_serv_username = v; }
    if let Some(pw) = str_f("config_ldap_serv_password").filter(|s| !s.is_empty()) {
        if let Ok(enc) = state.fernet.encrypt(pw.as_bytes()) { cfg.config_ldap_serv_password_e = Some(enc); }
    }
    if let Some(v) = str_f("config_ldap_group_name") { cfg.config_ldap_group_name = v; }
    if let Some(v) = str_f("config_ldap_group_members_field") { cfg.config_ldap_group_members_field = v; }
    if let Some(v) = bool_f("config_ldap_openldap") { cfg.config_ldap_openldap = v; }
    if let Some(v) = str_f("mail_server") { cfg.mail_server = v; }
    if let Some(v) = i64_f("mail_port") { cfg.mail_port = v; }
    if let Some(v) = i64_f("mail_use_ssl") { cfg.mail_use_ssl = v; }
    if let Some(v) = str_f("mail_login") { cfg.mail_login = v; }
    if let Some(v) = str_f("mail_from") { cfg.mail_from = v; }
    if let Some(v) = i64_f("mail_server_type") { cfg.mail_server_type = v; }
    if let Some(v) = str_f("mail_gmail_token") { cfg.mail_gmail_token = if v.is_empty() { "{}".into() } else { v }; }
    if let Some(pw) = str_f("mail_password").filter(|s| !s.is_empty()) {
        if let Ok(enc) = state.fernet.encrypt(pw.as_bytes()) { cfg.mail_password_e = Some(enc); }
    }
    if let Some(v) = i64_f("schedule_start_time") { cfg.schedule_start_time = v.clamp(0, 23); }
    if let Some(v) = i64_f("schedule_duration") { cfg.schedule_duration = v.clamp(1, 24); }
    if let Some(v) = bool_f("schedule_reconnect") { cfg.schedule_reconnect = v; }
    if let Some(v) = bool_f("schedule_metadata_backup") { cfg.schedule_metadata_backup = v; }
    if let Some(v) = bool_f("schedule_generate_book_covers") { cfg.schedule_generate_book_covers = v; }
    if let Some(v) = bool_f("schedule_generate_series_covers") { cfg.schedule_generate_series_covers = v; }

    if let Some(pu) = str_f("public_url") {
        if let Err(e) = state.app_db.set_public_url(&pu) {
            return json_error(StatusCode::BAD_REQUEST, e.to_string());
        }
    }
    if let Err(e) = state.app_db.save_config(&cfg) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    if let Some(eng) = str_f("default_convert_engine") {
        let _ = state.app_db.set_default_convert_engine(&eng);
    }
    if let Some(ko) = bool_f("kosync_enabled") {
        let _ = state.app_db.set_kosync_enabled(ko);
    }
    let mut view = SafeConfigView::from(&cfg);
    view.public_url = state.app_db.public_url();
    view.default_convert_engine = state.app_db.default_convert_engine();
    view.kosync_enabled = state.app_db.kosync_enabled();
    *state.config.write() = cfg;
    Json(serde_json::json!({ "ok": true, "config": view })).into_response()
}

#[derive(Deserialize)]
struct DbConfigBody {
    config_calibre_dir: String,
    #[serde(default)]
    config_calibre_split: bool,
    config_calibre_split_dir: Option<String>,
}

async fn admin_save_dbconfig(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<DbConfigBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let dir = body.config_calibre_dir.trim();
    if dir.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Missing database directory");
    }
    let split_dir = body.config_calibre_split_dir.filter(|s| !s.trim().is_empty());
    let db = match (body.config_calibre_split, split_dir.as_deref()) {
        (true, Some(bd)) => CalibreDb::open_split(dir, bd.trim()),
        _ => CalibreDb::open(dir),
    };
    let db = match db {
        Ok(d) => d,
        Err(e) => return json_error(StatusCode::BAD_REQUEST, e.to_string()),
    };
    let uuid = db.library_uuid().ok().flatten();
    let count = db.count_books().unwrap_or(0);
    *state.calibre_db.write() = Some(db);
    {
        let mut cfg = state.config.write();
        cfg.config_calibre_dir = Some(dir.to_string());
        cfg.config_calibre_uuid = uuid;
        cfg.config_calibre_split = body.config_calibre_split;
        cfg.config_calibre_split_dir = split_dir;
        cfg.refresh_db_configured();
        let _ = state.app_db.save_config(&cfg);
    }
    Json(serde_json::json!({ "ok": true, "book_count": count })).into_response()
}

async fn admin_list_users(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    Json(state.app_db.list_users().unwrap_or_default()).into_response()
}

#[derive(Deserialize)]
struct CreateUserBody {
    name: String,
    email: String,
    password: String,
    role: i64,
    locale: Option<String>,
    default_language: Option<String>,
    is_child: Option<bool>,
    check_uploads: Option<bool>,
    library_access: Option<Vec<i64>>,
    approvers: Option<Vec<i64>>,
}

async fn admin_create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<CreateUserBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    if body.name.trim().is_empty() || body.password.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Username and password required");
    }
    let Ok(hash) = hash_password(&body.password) else {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Password hash error");
    };
    let cfg = state.config.read().clone();
    let locale = body.locale.as_deref().unwrap_or(&cfg.config_default_locale);
    let lang = body.default_language.as_deref().unwrap_or(&cfg.config_default_language);
    match state.app_db.create_user(body.name.trim(), body.email.trim(), &hash, body.role, locale, lang, cfg.config_default_show) {
        Ok(id) => {
            let max_book_id = state.current_calibre_db().map(|db| db.highest_book_id()).unwrap_or(0);
            let is_child = body.is_child.unwrap_or(false);
            let check_uploads = body.check_uploads.unwrap_or(true);
            if is_child {
                let _ = state.app_db.set_user_child(id, true, check_uploads, max_book_id);
                if let Some(ref acc) = body.library_access {
                    let _ = state.app_db.set_child_access(id, acc);
                }
                if let Some(ref appr) = body.approvers {
                    let _ = state.app_db.set_child_approvers(id, appr);
                }
            } else if state.app_db.libraries_personal_enabled() {
                let _ = state.app_db.ensure_personal_library(id, max_book_id);
            }
            (StatusCode::CREATED, Json(serde_json::json!({ "ok": true, "id": id }))).into_response()
        }
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Deserialize)]
struct UpdateUserBody {
    email: Option<String>,
    kindle_mail: Option<String>,
    locale: Option<String>,
    default_language: Option<String>,
    role: Option<i64>,
    allowed_tags: Option<String>,
    denied_tags: Option<String>,
    password: Option<String>,
    is_child: Option<bool>,
    check_uploads: Option<bool>,
    library_access: Option<Vec<i64>>,
    approvers: Option<Vec<i64>>,
}

async fn admin_update_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<UpdateUserBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let Some(target) = state.app_db.find_user_by_id(id).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "User not found");
    };
    let email = body.email.as_deref().unwrap_or(&target.email);
    let kindle = body.kindle_mail.as_deref().unwrap_or(&target.kindle_mail);
    let locale = body.locale.as_deref().unwrap_or(&target.locale);
    let lang = body.default_language.as_deref().unwrap_or(&target.default_language);
    let role = body.role.unwrap_or(target.role);
    let allowed = body.allowed_tags.as_deref().unwrap_or(&target.allowed_tags);
    let denied = body.denied_tags.as_deref().unwrap_or(&target.denied_tags);
    let pw_hash = body.password.as_deref().filter(|s| !s.is_empty()).and_then(|p| hash_password(p).ok());
    if let Err(e) = state.app_db.update_user_admin(id, email, role, kindle, locale, lang, target.sidebar_view, denied, allowed, pw_hash.as_deref()) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    if body.is_child.is_some() || body.check_uploads.is_some() {
        let max_book_id = state.current_calibre_db().map(|db| db.highest_book_id()).unwrap_or(0);
        let is_child = body.is_child.unwrap_or(target.is_child);
        let check_uploads = body.check_uploads.unwrap_or(target.check_uploads);
        let _ = state.app_db.set_user_child(id, is_child, check_uploads, max_book_id);
    }
    if let Some(ref acc) = body.library_access {
        let _ = state.app_db.set_child_access(id, acc);
    }
    if let Some(ref appr) = body.approvers {
        let _ = state.app_db.set_child_approvers(id, appr);
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}


async fn admin_delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let admin = match require_admin(&state, &headers, ci) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if id == admin.id {
        return json_error(StatusCode::BAD_REQUEST, "Cannot delete current admin user");
    }
    state.app_db.forget_user_libraries(id);
    let _ = state.app_db.delete_user(id);
    Json(serde_json::json!({ "ok": true })).into_response()
}


async fn list_iso_languages(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) {
        return r;
    }
    let mut map: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for (code, name) in shelf_core::iso_languages::all_languages() {
        map.insert((*code).to_string(), (*name).to_string());
    }
    if let Some(db) = state.current_calibre_db() {
        if let Ok(existing) = db.list_languages() {
            for item in existing {
                let code = item.name.trim().to_ascii_lowercase();
                if !code.is_empty() && !map.contains_key(&code) {
                    map.insert(code.clone(), shelf_core::iso_languages::language_name(&code));
                }
            }
        }
    }
    let mut list: Vec<serde_json::Value> = map
        .into_iter()
        .map(|(code, name)| serde_json::json!({ "code": code, "name": name }))
        .collect();
    list.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .cmp(b["name"].as_str().unwrap_or(""))
    });
    Json(list).into_response()
}

async fn get_i18n_catalog(AxumPath(locale): AxumPath<String>) -> Response {
    let cat = crate::i18n_cache::catalog_for_locale(&locale);
    Json(cat.entries()).into_response()
}

async fn admin_find_duplicates(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    match db.find_duplicate_books() {
        Ok(groups) => {
            let total_duplicates: usize = groups
                .iter()
                .filter_map(|g| g.get("books").and_then(|b| b.as_array()).map(|a| a.len().saturating_sub(1)))
                .sum();
            Json(serde_json::json!({
                "total_groups": groups.len(),
                "total_duplicates": total_duplicates,
                "groups": groups,
            }))
            .into_response()
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn library_and_reading_stats(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let cfg = state.config.read().clone();
    let user = crate::auth::current_user(&state, &headers, ci.0).or_else(|| {
        if cfg.config_anonbrowse == 1 {
            state.app_db.anonymous_user().ok().flatten()
        } else {
            None
        }
    });
    let Some(user) = user else {
        return json_error(StatusCode::UNAUTHORIZED, "Authentication required");
    };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };

    let library = match db.library_stats() {
        Ok(v) => v,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };

    let reading = if !user.is_anonymous() {
        match state.app_db.reading_stats(user.id, &user.name) {
            Ok(mut val) => {
                // Enrich recent activity with book title/author/has_cover
                if let Some(arr) = val.get_mut("recent").and_then(|v| v.as_array_mut()) {
                    let ids: Vec<i64> = arr
                        .iter()
                        .filter_map(|it| it.get("book_id").and_then(|b| b.as_i64()))
                        .collect();
                    let books_map: std::collections::HashMap<i64, _> = db
                        .get_books_batch(&ids)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|b| (b.id, b))
                        .collect();
                    for item in arr.iter_mut() {
                        if let (Some(bid), Some(obj)) = (
                            item.get("book_id").and_then(|b| b.as_i64()),
                            item.as_object_mut(),
                        ) {
                            if let Some(book) = books_map.get(&bid) {
                                obj.insert("title".into(), serde_json::json!(book.title));
                                obj.insert(
                                    "authors".into(),
                                    serde_json::json!(book.authors.iter().map(|a| a.name.clone()).collect::<Vec<_>>()),
                                );
                                obj.insert("has_cover".into(), serde_json::json!(book.has_cover));
                            }
                        }
                    }
                }
                Some(val)
            }
            Err(_) => None,
        }
    } else {
        None
    };

    Json(serde_json::json!({
        "library": library,
        "reading": reading,
        "app": {
            "title": cfg.config_calibre_web_title,
            "version": constants::STABLE_VERSION,
        }
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ReadingGoalPayload {
    target: Option<i64>,
}

async fn save_reading_goal(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(payload): Json<ReadingGoalPayload>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return json_error(StatusCode::UNAUTHORIZED, "Sign in to set a reading goal");
    }
    let year = chrono::Datelike::year(&chrono::Utc::now().date_naive());
    match state.app_db.set_reading_goal(user.id, year, payload.target) {
        Ok(saved) => Json(serde_json::json!({ "ok": true, "year": year, "target": saved })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn admin_list_domains(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let allowed: Vec<_> = state
        .app_db
        .get_registration_domains(1)
        .unwrap_or_default()
        .into_iter()
        .map(|(id, domain)| serde_json::json!({ "id": id, "domain": domain, "allow": 1 }))
        .collect();
    let denied: Vec<_> = state
        .app_db
        .get_registration_domains(0)
        .unwrap_or_default()
        .into_iter()
        .map(|(id, domain)| serde_json::json!({ "id": id, "domain": domain, "allow": 0 }))
        .collect();
    Json(serde_json::json!({ "allowed": allowed, "denied": denied })).into_response()
}

#[derive(Deserialize)]
struct DomainBody {
    domain: String,
    allow: i64,
}

async fn admin_add_domain(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<DomainBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let d = body.domain.trim();
    if d.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Domain cannot be empty");
    }
    let allow = if body.allow == 1 { 1 } else { 0 };
    match state.app_db.add_registration_domain(d, allow) {
        Ok(id) => (StatusCode::CREATED, Json(serde_json::json!({ "ok": true, "id": id }))).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn admin_delete_domain(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let _ = state.app_db.delete_registration_domain(id);
    Json(serde_json::json!({ "ok": true })).into_response()
}


async fn admin_get_restrictions(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let cfg = state.config.read().clone();
    Json(serde_json::json!({
        "allowed_tags": cfg.config_allowed_tags,
        "denied_tags": cfg.config_denied_tags,
        "restricted_column": cfg.config_restricted_column,
        "allowed_column_value": cfg.config_allowed_column_value,
        "denied_column_value": cfg.config_denied_column_value,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct RestrictionsBody {
    allowed_tags: String,
    denied_tags: String,
    allowed_column_value: Option<String>,
    denied_column_value: Option<String>,
}

async fn admin_save_restrictions(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<RestrictionsBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let mut cfg = state.config.write();
    cfg.config_allowed_tags = body.allowed_tags.trim().to_string();
    cfg.config_denied_tags = body.denied_tags.trim().to_string();
    if let Some(v) = body.allowed_column_value {
        cfg.config_allowed_column_value = v.trim().to_string();
    }
    if let Some(v) = body.denied_column_value {
        cfg.config_denied_column_value = v.trim().to_string();
    }
    if let Err(e) = state.app_db.save_config(&cfg) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}


async fn upload_book_cover(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
    mut multipart: Multipart,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !(user.can_edit() && user.can_upload()) && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Edit and upload permissions required");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Some(book) = db.get_book(id).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Book not found");
    };
    let mut saved = false;
    while let Ok(Some(field)) = multipart.next_field().await {
        if let Ok(bytes) = field.bytes().await {
            if !bytes.is_empty() {
                let dir = db.library_dir().join(&book.path);
                let _ = std::fs::create_dir_all(&dir);
                if std::fs::write(dir.join("cover.jpg"), &bytes).is_ok() {
                    crate::perf_fts::invalidate_cached_cover(&state, id);
                    let _ = db.update_book_cover_flag(id, true);
                    saved = true;
                    break;
                }
            }
        }
    }
    if saved {
        Json(serde_json::json!({ "ok": true })).into_response()
    } else {
        json_error(StatusCode::BAD_REQUEST, "No image file provided")
    }
}

#[derive(Deserialize)]
struct CoverUrlBody {
    url: String,
}

/// Reject loopback, private, link-local, multicast, unspecified, and CGNAT addresses (SSRF guard,
/// inspired by `cps/cw_advocate`).
fn is_public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let oct = v4.octets();
            let is_cgnat = oct[0] == 100 && (oct[1] & 0b1100_0000) == 64;
            let is_reserved = oct[0] >= 240;
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || is_cgnat
                || is_reserved)
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ip(std::net::IpAddr::V4(mapped));
            }
            let seg0 = v6.segments()[0];
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_ula
                || is_link_local)
        }
    }
}

fn validate_external_cover_url(raw_url: &str) -> Result<(String, String), &'static str> {
    use std::net::ToSocketAddrs;
    let parsed = url::Url::parse(raw_url).map_err(|_| "Invalid cover URL")?;
    if parsed.scheme() != "https" {
        return Err("Only HTTPS cover URLs are supported");
    }
    let host = parsed.host_str().ok_or("Cover URL missing host")?;
    let host_l = host.to_ascii_lowercase();
    if host_l.is_empty()
        || host_l == "localhost"
        || host_l.ends_with(".localhost")
        || host_l.ends_with(".local")
        || host_l.ends_with(".internal")
    {
        return Err("Blocked internal cover host");
    }
    let port = parsed.port().unwrap_or(443);
    if port != 443 {
        return Err("Only standard HTTPS port 443 is allowed for cover URLs");
    }
    if let Ok(ip) = host.trim_matches(|c| c == '[' || c == ']').parse::<std::net::IpAddr>() {
        if !is_public_ip(ip) {
            return Err("Blocked non-public IP address for cover URL");
        }
    } else {
        let addrs: Vec<_> = (host, port)
            .to_socket_addrs()
            .map_err(|_| "Cover host failed DNS lookup")?
            .collect();
        if addrs.is_empty() {
            return Err("Cover host resolved to no addresses");
        }
        if addrs.iter().any(|a| !is_public_ip(a.ip())) {
            return Err("Cover host resolves to a blocked non-public IP");
        }
    }
    let mut path_part = parsed.path().to_string();
    if path_part.is_empty() {
        path_part.push('/');
    }
    if let Some(q) = parsed.query() {
        path_part.push('?');
        path_part.push_str(q);
    }
    Ok((host.to_string(), path_part))
}

async fn apply_book_cover_url(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<CoverUrlBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !(user.can_edit() && user.can_upload()) && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Edit and upload permissions required");
    }
    let raw_url = body.url.trim().to_string();
    let (host, path_part) = match tokio::task::spawn_blocking(move || validate_external_cover_url(&raw_url)).await {
        Ok(Ok(pair)) => pair,
        Ok(Err(msg)) => return json_error(StatusCode::BAD_REQUEST, msg),
        Err(_) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Cover URL validation failed"),
    };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Some(book) = db.get_book(id).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Book not found");
    };
    let fetched = tokio::task::spawn_blocking(move || {
        shelf_services::https_request(
            "GET",
            &host,
            &path_part,
            &[("User-Agent", "Calibre-Web-RS/1.0.1")],
            None,
        )
    })
    .await;
    let Ok(Ok(resp)) = fetched else {
        return json_error(StatusCode::BAD_GATEWAY, "Failed downloading cover image");
    };
    if !(200..300).contains(&resp.status) || resp.body.len() < 128 {
        return json_error(StatusCode::BAD_GATEWAY, format!("Cover host returned HTTP {}", resp.status));
    }
    if resp.body.len() > 15 * 1024 * 1024 {
        return json_error(StatusCode::PAYLOAD_TOO_LARGE, "Cover image exceeds 15 MB limit");
    }
    let valid_img = resp.body.starts_with(&[0xFF, 0xD8, 0xFF])
        || resp.body.starts_with(&[0x89, b'P', b'N', b'G'])
        || resp.body.starts_with(b"GIF8")
        || (resp.body.len() >= 12 && &resp.body[0..4] == b"RIFF" && &resp.body[8..12] == b"WEBP");
    if !valid_img {
        return json_error(StatusCode::BAD_REQUEST, "Downloaded file is not a valid image");
    }
    let dir = db.library_dir().join(&book.path);
    let _ = std::fs::create_dir_all(&dir);
    if std::fs::write(dir.join("cover.jpg"), &resp.body).is_err() {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Cannot write cover.jpg");
    }
    crate::perf_fts::invalidate_cached_cover(&state, id);
    let _ = db.update_book_cover_flag(id, true);
    Json(serde_json::json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct ConvertBody {
    from_format: String,
    to_format: String,
    #[serde(default)]
    engine: Option<String>,
}

async fn convert_book_json(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<ConvertBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.can_edit() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Edit permission required");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let Some((src_path, book_title)) = db.resolve_book_file(id, &body.from_format).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "Source format not found");
    };
    let target_ext = body.to_format.trim().to_ascii_lowercase();
    let from_ext = body.from_format.trim().to_ascii_lowercase();
    if target_ext.is_empty() || target_ext == from_ext {
        return json_error(StatusCode::BAD_REQUEST, "Choose a different target format");
    }
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("book")
        .to_string();
    let dst_path = src_path.with_extension(&target_ext);
    let out_dir = src_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| db.library_dir().to_path_buf());
    let cfg = state.config.read().clone();
    let engine = match body
        .engine
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("boko") => "boko".to_string(),
        Some("calibre") => "calibre".to_string(),
        Some("auto") => "auto".to_string(),
        _ => state.app_db.default_convert_engine(),
    };
    let task_id = state.tasks.enqueue(
        &user.name,
        "Convert",
        &format!("Converting '{book_title}' ({from_ext} -> {target_ext}) [{engine}]"),
    );
    let task_ret = task_id.clone();
    let worker = state.tasks.clone();

    tokio::task::spawn_blocking(move || {
        worker.mark_running(&task_id, 15);
        let conv_path = cfg.config_converterpath.as_deref().unwrap_or("");
        let bins_dir = cfg.config_binariesdir.as_deref().unwrap_or("");
        let kepub_path = cfg.config_kepubifypath.as_deref().unwrap_or("");
        let boko_ok = shelf_media::converter::boko_supports_conversion(&from_ext, &target_ext);

        let (used_engine, res) = match engine.as_str() {
            "boko" => {
                if !boko_ok {
                    worker.mark_failed(
                        &task_id,
                        &format!("boko does not support {from_ext} -> {target_ext} (supported: epub/kfx/azw3/mobi -> kfx/azw3/epub/md)"),
                    );
                    return;
                }
                ("boko (built-in)", shelf_media::converter::convert_with_boko(&src_path, &from_ext, &dst_path, &target_ext))
            }
            "calibre" => {
                if target_ext == "kepub" && from_ext == "epub" {
                    if let Some(bin) = shelf_media::converter::resolve_kepubify_bin(kepub_path) {
                        ("kepubify", shelf_media::converter::convert_epub_to_kepub(&bin, &src_path, &out_dir, &dst_path))
                    } else if let Some(bin) = shelf_media::converter::resolve_converter_bin(conv_path, bins_dir) {
                        ("ebook-convert", shelf_media::converter::convert_ebook(&bin, &src_path, &dst_path))
                    } else {
                        worker.mark_failed(&task_id, "Neither kepubify nor ebook-convert binary found");
                        return;
                    }
                } else {
                    let Some(bin) = shelf_media::converter::resolve_converter_bin(conv_path, bins_dir) else {
                        worker.mark_failed(&task_id, "ebook-convert binary not found");
                        return;
                    };
                    ("ebook-convert", shelf_media::converter::convert_ebook(&bin, &src_path, &dst_path))
                }
            }
            _ => {
                // Auto: kepubify for epub->kepub, built-in boko for supported pairs, else ebook-convert.
                if target_ext == "kepub" && from_ext == "epub" {
                    if let Some(bin) = shelf_media::converter::resolve_kepubify_bin(kepub_path) {
                        ("kepubify", shelf_media::converter::convert_epub_to_kepub(&bin, &src_path, &out_dir, &dst_path))
                    } else if let Some(bin) = shelf_media::converter::resolve_converter_bin(conv_path, bins_dir) {
                        ("ebook-convert", shelf_media::converter::convert_ebook(&bin, &src_path, &dst_path))
                    } else {
                        worker.mark_failed(&task_id, "Neither kepubify nor ebook-convert binary found");
                        return;
                    }
                } else if boko_ok {
                    ("boko (built-in)", shelf_media::converter::convert_with_boko(&src_path, &from_ext, &dst_path, &target_ext))
                } else {
                    let Some(bin) = shelf_media::converter::resolve_converter_bin(conv_path, bins_dir) else {
                        worker.mark_failed(&task_id, "ebook-convert binary not found");
                        return;
                    };
                    ("ebook-convert", shelf_media::converter::convert_ebook(&bin, &src_path, &dst_path))
                }
            }
        };
        match res {
            Ok(()) => {
                let size = std::fs::metadata(&dst_path).map(|m| m.len() as i64).unwrap_or(0);
                let _ = db.add_book_format(id, &target_ext, &stem, size);
                worker.mark_finished(&task_id, &format!("Converted to {} via {used_engine}", target_ext.to_uppercase()));
            }
            Err(e) => worker.mark_failed(&task_id, &e.to_string()),
        }
    });

    Json(serde_json::json!({ "ok": true, "task_id": task_ret })).into_response()
}

const METADATA_SETTINGS_KEY: &str = "metadata_settings";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MetadataSettings {
    #[serde(default = "default_meta_provider")]
    default_provider: String,
    #[serde(default)]
    fallback_order: Vec<String>,
    #[serde(default)]
    fallback_customized: bool,
    #[serde(default)]
    api_keys_enc: std::collections::HashMap<String, String>,
    #[serde(default)]
    disabled_providers: Vec<String>,
}

fn default_meta_provider() -> String {
    "all".to_string()
}

fn recommended_fallback_order(providers: &[serde_json::Value], primary: &str) -> Vec<String> {
    let mut order: Vec<String> = providers
        .iter()
        .filter(|p| {
            let enabled = p["enabled"].as_bool().unwrap_or(false);
            let id = p["id"].as_str().unwrap_or("");
            enabled && !id.is_empty() && id != primary
        })
        .filter_map(|p| {
            let id = p["id"].as_str()?.to_string();
            let in_all = p["include_in_all"].as_bool().unwrap_or(false);
            Some((if in_all { 0 } else { 1 }, id))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    // Put in_all providers first, preserving manifest priority order
    let in_all_ids: Vec<String> = providers
        .iter()
        .filter(|p| {
            p["enabled"].as_bool().unwrap_or(false) && p["include_in_all"].as_bool().unwrap_or(false)
        })
        .filter_map(|p| p["id"].as_str().map(String::from))
        .filter(|id| id != primary)
        .collect();
    let extra_ids: Vec<String> = order
        .drain(..)
        .filter(|id| !in_all_ids.contains(id))
        .collect();
    let mut combined = in_all_ids;
    combined.extend(extra_ids);
    combined
}

fn effective_fallback_order(
    settings: &MetadataSettings,
    providers: &[serde_json::Value],
    primary: &str,
) -> Vec<String> {
    if !settings.fallback_customized && settings.fallback_order.is_empty() {
        recommended_fallback_order(providers, primary)
    } else {
        settings
            .fallback_order
            .iter()
            .filter(|id| id.as_str() != primary)
            .cloned()
            .collect()
    }
}

impl Default for MetadataSettings {
    fn default() -> Self {
        Self {
            default_provider: default_meta_provider(),
            fallback_order: Vec::new(),
            fallback_customized: false,
            api_keys_enc: std::collections::HashMap::new(),
            disabled_providers: Vec::new(),
        }
    }
}

fn load_metadata_settings(state: &AppState) -> MetadataSettings {
    state
        .app_db
        .get_extra_setting(METADATA_SETTINGS_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_metadata_settings(state: &AppState, s: &MetadataSettings) -> Result<(), String> {
    let json = serde_json::to_string(s).map_err(|e| e.to_string())?;
    state
        .app_db
        .set_extra_setting(METADATA_SETTINGS_KEY, &json)
        .map_err(|e| e.to_string())
}

fn decrypt_meta_api_keys(
    state: &AppState,
    settings: &MetadataSettings,
) -> std::collections::HashMap<String, String> {
    let mut keys = std::collections::HashMap::new();
    for (id, enc) in &settings.api_keys_enc {
        if enc.trim().is_empty() {
            continue;
        }
        if let Ok(bytes) = state.fernet.decrypt(enc) {
            if let Ok(plain) = String::from_utf8(bytes) {
                if !plain.trim().is_empty() {
                    keys.insert(id.to_ascii_lowercase(), plain.trim().to_string());
                }
            }
        }
    }
    // Bridge legacy `config_googlebooks_api_key` cleanly
    let legacy = state.config.read().config_googlebooks_api_key.trim().to_string();
    if !legacy.is_empty() {
        for gid in ["google", "google_books", "google_atom"] {
            keys.entry(gid.to_string()).or_insert_with(|| legacy.clone());
        }
    }
    keys
}

fn build_provider_views(
    state: &AppState,
    settings: &MetadataSettings,
) -> Vec<serde_json::Value> {
    let disabled: std::collections::HashSet<String> = settings
        .disabled_providers
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();
    let legacy_gb = !state.config.read().config_googlebooks_api_key.trim().is_empty();
    shelf_services::list_metadata_providers()
        .into_iter()
        .map(|p| {
            let id_low = p.id.to_ascii_lowercase();
            let has_own = settings
                .api_keys_enc
                .get(&id_low)
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            let has_api_key = has_own
                || (legacy_gb && matches!(id_low.as_str(), "google" | "google_books" | "google_atom"));
            let effective_enabled =
                p.enabled && !disabled.contains(&id_low) && (!p.requires_api_key || has_api_key);
            serde_json::json!({
                "id": p.id,
                "name": p.name,
                "version": p.version,
                "description": p.description,
                "manifest_enabled": p.enabled,
                "enabled": effective_enabled,
                "include_in_all": p.include_in_all,
                "requires_api_key": p.requires_api_key,
                "has_api_key": has_api_key,
                "capabilities": p.capabilities,
                "touched_fields": p.touched_fields,
                "kind": p.kind,
            })
        })
        .collect()
}

fn effective_default_provider(
    settings: &MetadataSettings,
    providers: &[serde_json::Value],
) -> String {
    let raw = settings.default_provider.trim().to_ascii_lowercase();
    let enabled_ids: Vec<&str> = providers
        .iter()
        .filter(|p| p["enabled"].as_bool().unwrap_or(false))
        .filter_map(|p| p["id"].as_str())
        .collect();
    let has_enabled_in_all = providers.iter().any(|p| {
        p["enabled"].as_bool().unwrap_or(false) && p["include_in_all"].as_bool().unwrap_or(false)
    });
    if raw.is_empty() || raw == "all" {
        if has_enabled_in_all || enabled_ids.is_empty() {
            "all".to_string()
        } else {
            enabled_ids[0].to_string()
        }
    } else if enabled_ids.contains(&raw.as_str()) {
        raw
    } else if has_enabled_in_all || enabled_ids.is_empty() {
        "all".to_string()
    } else {
        enabled_ids[0].to_string()
    }
}

async fn metadata_providers_json(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) {
        return r;
    }
    let plugins_dir = shelf_services::resolve_plugins_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let settings = load_metadata_settings(&state);
    let items = build_provider_views(&state, &settings);
    let default_provider = effective_default_provider(&settings, &items);
    let fallback_order = effective_fallback_order(&settings, &items, &default_provider);
    Json(serde_json::json!({
        "plugins_dir": plugins_dir,
        "default_provider": default_provider,
        "fallback_order": fallback_order,
        "items": items
    }))
    .into_response()
}

async fn admin_get_metadata_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let plugins_dir = shelf_services::resolve_plugins_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let settings = load_metadata_settings(&state);
    let providers = build_provider_views(&state, &settings);
    let default_provider = effective_default_provider(&settings, &providers);
    let fallback_order = effective_fallback_order(&settings, &providers, &default_provider);
    Json(serde_json::json!({
        "plugins_dir": plugins_dir,
        "default_provider": default_provider,
        "fallback_order": fallback_order,
        "disabled_providers": settings.disabled_providers,
        "providers": providers,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
struct SaveMetaSettingsBody {
    default_provider: Option<String>,
    fallback_order: Option<Vec<String>>,
    disabled_providers: Option<Vec<String>>,
    api_keys: Option<std::collections::HashMap<String, String>>,
    clear_api_keys: Option<Vec<String>>,
}

async fn admin_save_metadata_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<SaveMetaSettingsBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let mut settings = load_metadata_settings(&state);
    if let Some(dp) = body.default_provider {
        let norm = dp.trim().to_ascii_lowercase();
        settings.default_provider = if norm.is_empty() { "all".into() } else { norm };
    }
    if let Some(order) = body.fallback_order {
        let mut dedup = Vec::new();
        for item in order {
            let k = item.trim().to_ascii_lowercase();
            if !k.is_empty() && k != "all" && !dedup.contains(&k) {
                dedup.push(k);
            }
        }
        settings.fallback_order = dedup;
        settings.fallback_customized = true;
    }
    if let Some(dis) = body.disabled_providers {
        let mut dedup = Vec::new();
        for item in dis {
            let k = item.trim().to_ascii_lowercase();
            if !k.is_empty() && !dedup.contains(&k) {
                dedup.push(k);
            }
        }
        settings.disabled_providers = dedup;
    }
    let mut synced_google_key: Option<Option<String>> = None;
    if let Some(clears) = body.clear_api_keys {
        for id in clears {
            let k = id.trim().to_ascii_lowercase();
            settings.api_keys_enc.remove(&k);
            if matches!(k.as_str(), "google" | "google_books" | "google_atom") {
                synced_google_key = Some(None);
            }
        }
    }
    if let Some(keys) = body.api_keys {
        for (id, raw_val) in keys {
            let k = id.trim().to_ascii_lowercase();
            let v = raw_val.trim();
            if k.is_empty() || v.is_empty() {
                continue;
            }
            match state.fernet.encrypt(v.as_bytes()) {
                Ok(enc) => {
                    settings.api_keys_enc.insert(k.clone(), enc);
                    if matches!(k.as_str(), "google" | "google_books" | "google_atom") {
                        synced_google_key = Some(Some(v.to_string()));
                    }
                }
                Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
            }
        }
    }
    // Auto-disable any provider that requires an API key if no key is stored
    let after_keys_views = build_provider_views(&state, &settings);
    for pv in &after_keys_views {
        let req_key = pv["requires_api_key"].as_bool().unwrap_or(false);
        let has_key = pv["has_api_key"].as_bool().unwrap_or(false);
        if req_key && !has_key {
            if let Some(id) = pv["id"].as_str() {
                let id_low = id.to_ascii_lowercase();
                if !settings.disabled_providers.contains(&id_low) {
                    settings.disabled_providers.push(id_low);
                }
            }
        }
    }

    // Auto-heal default_provider if it was disabled or if "all" has no enabled sources left
    let preview_providers = build_provider_views(&state, &settings);
    settings.default_provider = effective_default_provider(&settings, &preview_providers);
    if settings.default_provider != "all" {
        settings
            .fallback_order
            .retain(|x| x != &settings.default_provider);
    }

    if let Err(e) = save_metadata_settings(&state, &settings) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    // Keep legacy `config_googlebooks_api_key` in sync cleanly
    if let Some(new_gk) = synced_google_key {
        let mut cfg = state.config.read().clone();
        cfg.config_googlebooks_api_key = new_gk.unwrap_or_default();
        let _ = state.app_db.save_config(&cfg);
        *state.config.write() = cfg;
    }
    let plugins_dir = shelf_services::resolve_plugins_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let providers = build_provider_views(&state, &settings);
    Json(serde_json::json!({
        "ok": true,
        "plugins_dir": plugins_dir,
        "default_provider": settings.default_provider,
        "fallback_order": settings.fallback_order,
        "disabled_providers": settings.disabled_providers,
        "providers": providers,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct MetaSearchBody {
    provider: Option<String>,
    query: String,
    allow_fallback: Option<bool>,
}

async fn metadata_search_json(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<MetaSearchBody>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) {
        return r;
    }
    let query = body.query.trim().to_string();
    if query.is_empty() {
        return Json(serde_json::json!({
            "items": [],
            "used_provider": "",
            "fallback_used": false,
            "attempted": []
        }))
        .into_response();
    }
    let settings = load_metadata_settings(&state);
    let api_keys = decrypt_meta_api_keys(&state, &settings);
    let mut disabled: std::collections::HashSet<String> = settings
        .disabled_providers
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();
    let provider_views = build_provider_views(&state, &settings);
    let mut missing_required_key: std::collections::HashSet<String> = std::collections::HashSet::new();
    for pv in &provider_views {
        if pv["requires_api_key"].as_bool().unwrap_or(false)
            && !pv["has_api_key"].as_bool().unwrap_or(false)
        {
            if let Some(id) = pv["id"].as_str() {
                let id_low = id.to_ascii_lowercase();
                missing_required_key.insert(id_low.clone());
                disabled.insert(id_low);
            }
        }
    }
    let resolved_default = effective_default_provider(&settings, &provider_views);
    let primary = body
        .provider
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| resolved_default.clone());
    let allow_fallback = body.allow_fallback.unwrap_or(true);
    if !allow_fallback && missing_required_key.contains(&primary) {
        return json_error(
            StatusCode::BAD_REQUEST,
            format!("Provider '{primary}' requires an API key before it can be enabled and used."),
        );
    }
    let mut plan = Vec::new();
    if primary == "all" || !disabled.contains(&primary) || !allow_fallback {
        plan.push(primary.clone());
    }
    if allow_fallback {
        let fb_list = effective_fallback_order(&settings, &provider_views, &primary);
        for fb in &fb_list {
            let norm = fb.trim().to_ascii_lowercase();
            if !norm.is_empty() && !plan.contains(&norm) && !disabled.contains(&norm) {
                plan.push(norm);
            }
        }
        if plan.is_empty() {
            plan.push(resolved_default.clone());
        }
    }

    let res = tokio::task::spawn_blocking(move || {
        let mut attempted = Vec::new();
        let mut last_err: Option<String> = None;
        for cand in plan {
            attempted.push(cand.clone());
            match shelf_services::search_metadata_provider_with_keys(
                &cand,
                &query,
                &api_keys,
                &disabled,
            ) {
                Ok(items) if !items.is_empty() => {
                    let fallback_used = cand != primary;
                    return Ok((items, cand, fallback_used, attempted));
                }
                Ok(_) => {
                    // Empty result: try next fallback provider if available
                }
                Err(e) => {
                    last_err = Some(format!("{cand}: {e}"));
                }
            }
        }
        if let Some(err) = last_err {
            Err(err)
        } else {
            Ok((Vec::new(), primary, false, attempted))
        }
    })
    .await;

    match res {
        Ok(Ok((items, used_provider, fallback_used, attempted))) => Json(serde_json::json!({
            "items": items,
            "used_provider": used_provider,
            "fallback_used": fallback_used,
            "attempted": attempted,
        }))
        .into_response(),
        Ok(Err(e)) => json_error(StatusCode::BAD_GATEWAY, e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn admin_list_taxonomy(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(kind): AxumPath<String>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let k = kind.trim().to_ascii_lowercase();
    match db.list_taxonomy_admin(&k) {
        Ok(items) => {
            let payload: Vec<serde_json::Value> = items
                .into_iter()
                .map(|it| {
                    let display = match k.as_str() {
                        "languages" => shelf_core::iso_languages::language_name(&it.name),
                        "ratings" => {
                            let stars = (it.name.parse::<i64>().unwrap_or(0) / 2).clamp(0, 5);
                            format!("{} ({stars}★)", "★".repeat(stars as usize))
                        }
                        _ => it.name.clone(),
                    };
                    serde_json::json!({
                        "id": it.id,
                        "name": display,
                        "raw": it.name,
                        "count": it.count,
                    })
                })
                .collect();
            Json(serde_json::json!({ "kind": k, "items": payload })).into_response()
        }
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Deserialize)]
struct TaxonomyValueBody {
    value: String,
}

async fn admin_create_taxonomy(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(kind): AxumPath<String>,
    Json(body): Json<TaxonomyValueBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let k = kind.trim().to_ascii_lowercase();
    match db.create_taxonomy_item(&k, &body.value) {
        Ok((id, created)) => (
            if created { StatusCode::CREATED } else { StatusCode::OK },
            Json(serde_json::json!({ "ok": true, "id": id, "created": created })),
        )
            .into_response(),
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn admin_rename_taxonomy(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((kind, id)): AxumPath<(String, i64)>,
    Json(body): Json<TaxonomyValueBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let k = kind.trim().to_ascii_lowercase();
    match db.rename_taxonomy_item(&k, id, &body.value) {
        Ok((final_id, merged, affected)) => Json(serde_json::json!({
            "ok": true,
            "id": final_id,
            "merged": merged,
            "affected_books": affected,
        }))
        .into_response(),
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn admin_delete_taxonomy(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((kind, id)): AxumPath<(String, i64)>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let k = kind.trim().to_ascii_lowercase();
    match db.delete_taxonomy_item(&k, id) {
        Ok(affected) => Json(serde_json::json!({ "ok": true, "affected_books": affected })).into_response(),
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn admin_list_taxonomy_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((kind, id)): AxumPath<(String, i64)>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let k = kind.trim().to_ascii_lowercase();
    match db.list_taxonomy_books(&k, id, 200) {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Deserialize)]
struct TaxonomyAssignBody {
    book_ids: Vec<i64>,
}

async fn admin_assign_taxonomy_books(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((kind, id)): AxumPath<(String, i64)>,
    Json(body): Json<TaxonomyAssignBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let k = kind.trim().to_ascii_lowercase();
    match db.assign_books_to_taxonomy(&k, id, &body.book_ids) {
        Ok(affected) => Json(serde_json::json!({ "ok": true, "affected": affected })).into_response(),
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn admin_unassign_taxonomy_book(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((kind, id, book_id)): AxumPath<(String, i64, i64)>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let k = kind.trim().to_ascii_lowercase();
    match db.unassign_book_from_taxonomy(&k, id, book_id) {
        Ok(removed) => Json(serde_json::json!({ "ok": true, "removed": removed })).into_response(),
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn get_book_custom_columns(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) {
        return r;
    }
    let Some(db) = state.current_calibre_db() else {
        return Json(serde_json::json!([])).into_response();
    };
    let read_col = state.config.read().config_read_column;
    let cols = db.get_custom_columns(read_col).unwrap_or_default();
    let vals = db.get_custom_column_values(id, read_col).unwrap_or_default();
    let out: Vec<_> = cols
        .into_iter()
        .map(|c| {
            let v = vals
                .iter()
                .find(|(n, _)| n == &c.name)
                .map(|(_, val)| val.clone())
                .unwrap_or_default();
            serde_json::json!({
                "id": c.id,
                "label": c.label,
                "name": c.name,
                "datatype": c.datatype,
                "value": v,
            })
        })
        .collect();
    Json(out).into_response()
}

#[derive(Deserialize)]
struct CustomColUpdateItem {
    id: i64,
    datatype: String,
    value: String,
}

async fn save_book_custom_columns(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
    Json(items): Json<Vec<CustomColUpdateItem>>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !user.can_edit() && !user.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "Edit permission required");
    }
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    for item in items {
        if let Err(e) = db.set_custom_column_value(id, item.id, &item.datatype, &item.value) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
        }
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

#[derive(Deserialize, Default)]
struct LogQuery {
    #[serde(rename = "type")]
    log_type: Option<i64>,
}

async fn admin_get_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<LogQuery>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let log_type = q.log_type.unwrap_or(0);
    let cfg = state.config.read().clone();
    let path = if log_type == 1 {
        cfg.config_access_logfile.clone()
    } else {
        cfg.config_logfile.clone()
    };
    const MAX_TAIL_BYTES: u64 = 512 * 1024;
    if path.trim().is_empty() {
        return Json(serde_json::json!({
            "log": "",
            "log_type": log_type,
            "path": path,
            "exists": false,
            "size": 0,
            "truncated": false,
        }))
        .into_response();
    }
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() => {
            let size = meta.len();
            let (content, truncated) = if size > MAX_TAIL_BYTES {
                use std::io::{Read, Seek, SeekFrom};
                match std::fs::File::open(&path) {
                    Ok(mut f) => {
                        let _ = f.seek(SeekFrom::End(-(MAX_TAIL_BYTES as i64)));
                        let mut buf = Vec::with_capacity(MAX_TAIL_BYTES as usize);
                        let _ = f.read_to_end(&mut buf);
                        (String::from_utf8_lossy(&buf).into_owned(), true)
                    }
                    Err(_) => (String::new(), false),
                }
            } else {
                (std::fs::read_to_string(&path).unwrap_or_default(), false)
            };
            Json(serde_json::json!({
                "log": content,
                "log_type": log_type,
                "path": path,
                "exists": true,
                "size": size,
                "truncated": truncated,
            }))
            .into_response()
        }
        _ => Json(serde_json::json!({
            "log": "",
            "log_type": log_type,
            "path": path,
            "exists": false,
            "size": 0,
            "truncated": false,
        }))
        .into_response(),
    }
}

async fn create_remote_login_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let cfg = state.config.read().clone();
    if !cfg.config_remote_login {
        return json_error(StatusCode::FORBIDDEN, "Remote login is disabled");
    }
    let mut raw = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::rng(), &mut raw);
    let token = hex::encode(raw);
    let ip = ci.0.map(|a| a.ip().to_string()).unwrap_or_default();
    let ua = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if let Err(e) = state.app_db.create_remote_auth_token(&token, &ip, &ua) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    Json(serde_json::json!({
        "token": token,
        "verify_url": format!("/verify/{token}"),
    }))
    .into_response()
}

fn gmail_oauth_states() -> &'static std::sync::Mutex<std::collections::HashMap<String, (String, std::time::Instant)>> {
    static STATES: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (String, std::time::Instant)>>> =
        std::sync::OnceLock::new();
    STATES.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn derive_gmail_redirect_uri(state: &AppState, headers: &HeaderMap) -> String {
    let configured = state.app_db.public_url();
    if !configured.is_empty() {
        return format!("{configured}/api/v1/admin/mail/gmail/callback");
    }
    if let Some(origin) = headers.get(axum::http::header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let trimmed = origin.trim_end_matches('/');
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return format!("{trimmed}/api/v1/admin/mail/gmail/callback");
        }
    }
    format!("{}/api/v1/admin/mail/gmail/callback", state.effective_base_url(headers))
}

#[derive(Deserialize)]
struct TestMailPayload {
    to: String,
}

async fn admin_test_mail(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<TestMailPayload>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let to_addr = body.to.trim().to_string();
    if to_addr.is_empty() || !to_addr.contains('@') {
        return json_error(StatusCode::BAD_REQUEST, "Enter a valid recipient email address");
    }
    let cfg = state.config.read().clone();
    if !cfg.mail_server_configured() {
        return json_error(
            StatusCode::BAD_REQUEST,
            if cfg.mail_server_type == 1 {
                "Gmail OAuth2 is not connected yet"
            } else {
                "SMTP mail server is not configured"
            },
        );
    }
    let smtp_password = cfg
        .mail_password_e
        .as_deref()
        .and_then(|enc| state.fernet.decrypt(enc).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let smtp_cfg = shelf_services::SmtpConfig {
        host: cfg.mail_server.clone(),
        port: cfg.mail_port.clamp(1, 65535) as u16,
        use_ssl: cfg.mail_use_ssl,
        login: cfg.mail_login.clone(),
        password: smtp_password,
        from: cfg.mail_from.clone(),
    };
    let use_gmail = cfg.mail_server_type == 1
        && !cfg.mail_gmail_token.trim().is_empty()
        && cfg.mail_gmail_token.trim() != "{}";
    let gmail_token = cfg.mail_gmail_token.clone();
    let from = cfg.mail_from.clone();
    let res = tokio::task::spawn_blocking(move || {
        if use_gmail {
            shelf_services::send_gmail_oauth(
                &gmail_token,
                &from,
                &to_addr,
                "ShelfRS — Gmail OAuth2 Test",
                "Your Gmail API (OAuth2) email configuration is working.",
                None,
            )
        } else {
            shelf_services::send_smtp_email(
                &smtp_cfg,
                &to_addr,
                "ShelfRS — SMTP Test",
                "Your SMTP email configuration is working.",
                None,
            )
        }
    })
    .await;
    match res {
        Ok(Ok(())) => Json(serde_json::json!({ "ok": true, "message": "Test email sent successfully" })).into_response(),
        Ok(Err(e)) => json_error(StatusCode::BAD_GATEWAY, e.to_string()),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize, Default)]
struct GmailAuthUrlPayload {
    client_id: Option<String>,
    client_secret: Option<String>,
}

async fn admin_gmail_auth_url(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<GmailAuthUrlPayload>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let mut cfg = state.config.read().clone();
    let mut tok_obj = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&cfg.mail_gmail_token)
        .unwrap_or_default();

    let client_id = body
        .client_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| tok_obj.get("client_id").and_then(|v| v.as_str()).map(String::from))
        .unwrap_or_default();
    let client_secret = body
        .client_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| tok_obj.get("client_secret").and_then(|v| v.as_str()).map(String::from))
        .unwrap_or_default();

    if client_id.is_empty() || client_secret.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Client ID and Client Secret are required");
    }

    tok_obj.insert("client_id".into(), serde_json::Value::String(client_id.clone()));
    tok_obj.insert("client_secret".into(), serde_json::Value::String(client_secret));
    tok_obj.insert(
        "token_uri".into(),
        serde_json::Value::String("https://oauth2.googleapis.com/token".into()),
    );
    cfg.mail_gmail_token = serde_json::to_string(&tok_obj).unwrap_or_else(|_| "{}".into());
    let _ = state.app_db.save_config(&cfg);
    *state.config.write() = cfg;

    let redirect_uri = derive_gmail_redirect_uri(&state, &headers);
    let mut raw = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::rng(), &mut raw);
    let oauth_state = hex::encode(raw);
    if let Ok(mut map) = gmail_oauth_states().lock() {
        map.retain(|_, (_, ts)| ts.elapsed().as_secs() < 600);
        map.insert(oauth_state.clone(), (redirect_uri.clone(), std::time::Instant::now()));
    }
    let url = shelf_services::build_gmail_auth_url(&client_id, &redirect_uri, &oauth_state);
    Json(serde_json::json!({ "url": url, "redirect_uri": redirect_uri })).into_response()
}

#[derive(Deserialize, Default)]
struct GmailCallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

fn encode_query_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

async fn admin_gmail_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<GmailCallbackQuery>,
) -> Response {
    if require_admin(&state, &headers, ci).is_err() {
        return axum::response::Redirect::to("/admin/mailsettings?gmail=error").into_response();
    }
    if let Some(err) = q.error.filter(|s| !s.is_empty()) {
        let encoded = encode_query_value(&err);
        return axum::response::Redirect::to(&format!("/admin/mailsettings?gmail=error&msg={encoded}")).into_response();
    }
    let Some(code) = q.code.filter(|s| !s.is_empty()) else {
        return axum::response::Redirect::to("/admin/mailsettings?gmail=error&msg=Missing+authorization+code").into_response();
    };
    let Some(st_key) = q.state.filter(|s| !s.is_empty()) else {
        return axum::response::Redirect::to("/admin/mailsettings?gmail=error&msg=Missing+OAuth+state").into_response();
    };
    let saved_entry = gmail_oauth_states()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&st_key));
    let Some((redirect_uri, _)) = saved_entry.filter(|(_, ts)| ts.elapsed().as_secs() < 600) else {
        return axum::response::Redirect::to("/admin/mailsettings?gmail=error&msg=Invalid+or+expired+OAuth+state").into_response();
    };

    let mut cfg = state.config.read().clone();
    let tok_obj = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&cfg.mail_gmail_token)
        .unwrap_or_default();
    let client_id = tok_obj.get("client_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let client_secret = tok_obj.get("client_secret").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if client_id.is_empty() || client_secret.is_empty() {
        return axum::response::Redirect::to("/admin/mailsettings?gmail=error&msg=Missing+OAuth+client+credentials").into_response();
    }

    let cid = client_id.clone();
    let csec = client_secret.clone();
    let redir = redirect_uri.clone();
    let exchanged = tokio::task::spawn_blocking(move || {
        shelf_services::exchange_gmail_code(&cid, &csec, &redir, &code)
    })
    .await;

    let Ok(Ok(ex)) = exchanged else {
        let msg = match exchanged {
            Ok(Err(e)) => e.to_string(),
            Err(e) => e.to_string(),
            _ => "OAuth exchange failed".into(),
        };
        let encoded = encode_query_value(&msg);
        return axum::response::Redirect::to(&format!("/admin/mailsettings?gmail=error&msg={encoded}")).into_response();
    };

    let prev_refresh = tok_obj.get("refresh_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let refresh_token = if ex.refresh_token.is_empty() { prev_refresh } else { ex.refresh_token };
    if refresh_token.is_empty() {
        return axum::response::Redirect::to("/admin/mailsettings?gmail=error&msg=Google+did+not+return+a+refresh_token").into_response();
    }

    let email = ex.email;
    let stored = serde_json::json!({
        "token": ex.access_token,
        "refresh_token": refresh_token,
        "token_uri": "https://oauth2.googleapis.com/token",
        "client_id": client_id,
        "client_secret": client_secret,
        "scopes": shelf_services::GMAIL_SCOPES.split_whitespace().collect::<Vec<_>>(),
        "email": &email,
    });
    cfg.mail_gmail_token = stored.to_string();
    cfg.mail_server_type = 1;
    if cfg.mail_from.trim().is_empty() && !email.is_empty() {
        cfg.mail_from = email;
    }
    let _ = state.app_db.save_config(&cfg);
    *state.config.write() = cfg;
    axum::response::Redirect::to("/admin/mailsettings?gmail=connected").into_response()
}

async fn admin_gmail_disconnect(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let mut cfg = state.config.read().clone();
    cfg.mail_gmail_token = "{}".into();
    if let Err(e) = state.app_db.save_config(&cfg) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    *state.config.write() = cfg;
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn get_book_bookmark(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((book_id, format)): AxumPath<(i64, String)>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return Json(serde_json::json!({ "bookmark": "" })).into_response();
    }
    let bm = state
        .app_db
        .get_bookmark(user.id, book_id, &format.to_ascii_lowercase())
        .ok()
        .flatten()
        .unwrap_or_default();
    Json(serde_json::json!({ "bookmark": bm })).into_response()
}

#[derive(Deserialize)]
struct BookmarkPayload {
    bookmark: String,
}

async fn save_book_bookmark(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((book_id, format)): AxumPath<(i64, String)>,
    Json(body): Json<BookmarkPayload>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return json_error(StatusCode::UNAUTHORIZED, "Sign in to save reading progress");
    }
    let _ = state
        .app_db
        .save_bookmark(user.id, book_id, &format.to_ascii_lowercase(), &body.bookmark);
    Json(serde_json::json!({ "ok": true })).into_response()
}

/// Compute partial MD5 with configurable first offset (`256` for KOReader LuaJIT, `0` for Readest).
fn partial_md5_with_start(path: &Path, first_offset: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let mut samples = Vec::with_capacity(12 * 1024);
    let mut buf = [0u8; 1024];
    for i in -1i32..=10 {
        let offset = if i < 0 { first_offset } else { 1024u64 << (2 * i as u32) };
        if file.seek(SeekFrom::Start(offset)).is_err() {
            break;
        }
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        samples.extend_from_slice(&buf[..n]);
    }
    if samples.is_empty() {
        return None;
    }
    Some(shelf_services::md5_hex(&samples))
}

/// Compute KOReader's exact `partialMD5` document hash (1024-byte samples at 256, 1024 * 4^i for i=0..10).
fn koreader_partial_md5(path: &Path) -> Option<String> {
    partial_md5_with_start(path, 256)
}

/// Compute Readest's `partialMD5` variant (first sample starts at offset 0 instead of 256).
fn readest_partial_md5(path: &Path) -> Option<String> {
    partial_md5_with_start(path, 0)
}

/// Compute and auto-link both KOReader (`offset 256`) and Readest (`offset 0`) partial MD5 hashes.
fn book_sync_hashes_and_link(state: &AppState, book_id: i64, format: &str) -> Vec<String> {
    let Some(db) = state.current_calibre_db() else {
        return Vec::new();
    };
    let Ok(Some((path, _))) = db.resolve_book_file(book_id, format) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(ko) = koreader_partial_md5(&path) {
        state.app_db.kosync_link_document(&ko, book_id, format);
        out.push(ko);
    }
    if let Some(rd) = readest_partial_md5(&path) {
        state.app_db.kosync_link_document(&rd, book_id, format);
        if !out.contains(&rd) {
            out.push(rd);
        }
    }
    out
}

async fn get_sync_progress(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((book_id, format)): AxumPath<(i64, String)>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return Json(serde_json::json!({
            "bookmark": "",
            "partial_md5": null,
            "kosync_enabled": false,
            "kosync": null,
        }))
        .into_response();
    }
    let fmt = format.to_ascii_lowercase();
    let bookmark = state
        .app_db
        .get_bookmark(user.id, book_id, &fmt)
        .ok()
        .flatten()
        .unwrap_or_default();
    let hashes = book_sync_hashes_and_link(&state, book_id, &fmt);
    let partial_md5 = hashes.first().cloned();
    let kosync_enabled = state.app_db.kosync_enabled()
        && state.app_db.kosync_has_any_auth(user.id, &user.name);
    let kosync = if kosync_enabled {
        state
            .app_db
            .kosync_latest_progress_for_book(&user.name, book_id, partial_md5.as_deref())
            .map(|(progress, percentage, device, device_id, timestamp)| {
                serde_json::json!({
                    "progress": progress,
                    "percentage": percentage,
                    "device": device,
                    "device_id": device_id,
                    "timestamp": timestamp,
                })
            })
    } else {
        None
    };
    Json(serde_json::json!({
        "bookmark": bookmark,
        "partial_md5": partial_md5,
        "kosync_enabled": kosync_enabled,
        "kosync": kosync,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct SyncProgressPayload {
    bookmark: String,
    #[serde(default)]
    percentage: f64,
}

async fn save_sync_progress(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((book_id, format)): AxumPath<(i64, String)>,
    Json(body): Json<SyncProgressPayload>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return json_error(StatusCode::UNAUTHORIZED, "Sign in to save reading progress");
    }
    let fmt = format.to_ascii_lowercase();
    let _ = state.app_db.save_bookmark(user.id, book_id, &fmt, &body.bookmark);
    if let Some(db) = state.current_calibre_db() {
        db.upsert_calibre_last_read_position(
            book_id,
            &fmt,
            &user.name,
            "shelfrs",
            &body.bookmark,
            body.percentage,
        );
    }
    let mut synced_kosync = false;
    let pct = body.percentage.clamp(0.0, 1.0);
    state.app_db.set_book_read_progress_status(user.id, book_id, pct);
    let hashes = book_sync_hashes_and_link(&state, book_id, &fmt);
    if let Some(doc_md5) = hashes.first() {
        if state.app_db.kosync_enabled() && state.app_db.kosync_has_any_auth(user.id, &user.name) {
            if state
                .app_db
                .kosync_put_progress_unchecked(
                    &user.name,
                    doc_md5,
                    &body.bookmark,
                    pct,
                    "ShelfRS",
                    Some("shelf-web"),
                )
                .is_ok()
            {
                synced_kosync = true;
            }
        }
    }
    Json(serde_json::json!({ "ok": true, "synced_kosync": synced_kosync })).into_response()
}

#[derive(Deserialize, Default)]
struct AnnQuery {
    format: Option<String>,
}

async fn list_book_annotations(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(book_id): AxumPath<i64>,
    Query(q): Query<AnnQuery>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return Json(serde_json::json!([])).into_response();
    }
    let fmt = q.format.as_deref().unwrap_or("epub");
    match state.app_db.list_annotations(user.id, book_id, fmt) {
        Ok(items) => Json(items).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct CreateAnnPayload {
    format: String,
    cfi: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    color: String,
    #[serde(default)]
    style: String,
}

async fn create_book_annotation(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(book_id): AxumPath<i64>,
    Json(body): Json<CreateAnnPayload>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return json_error(StatusCode::UNAUTHORIZED, "Sign in to save highlights");
    }
    let color = match body.color.as_str() {
        "green" | "blue" | "pink" | "yellow" => body.color.as_str(),
        _ => "yellow",
    };
    let style = if body.style == "underline" { "underline" } else { "highlight" };
    match state.app_db.create_annotation(
        user.id,
        book_id,
        &body.format,
        &body.cfi,
        &body.text,
        &body.note,
        color,
        style,
    ) {
        Ok(id) => {
            if let Some(db) = state.current_calibre_db() {
                db.upsert_calibre_highlight(
                    book_id,
                    &body.format,
                    &user.name,
                    &format!("cw-{id}"),
                    &body.cfi,
                    &body.text,
                    &body.note,
                    color,
                    style,
                );
            }
            (StatusCode::CREATED, Json(serde_json::json!({
                "id": id,
                "book_id": book_id,
                "format": body.format.to_ascii_lowercase(),
                "cfi": body.cfi,
                "text": body.text,
                "note": body.note,
                "color": color,
                "style": style,
            }))).into_response()
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct UpdateAnnPayload {
    #[serde(default)]
    note: String,
    #[serde(default)]
    color: String,
    #[serde(default)]
    style: String,
}

async fn update_book_annotation(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((_book_id, ann_id)): AxumPath<(i64, i64)>,
    Json(body): Json<UpdateAnnPayload>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return json_error(StatusCode::UNAUTHORIZED, "Sign in required");
    }
    let color = match body.color.as_str() {
        "green" | "blue" | "pink" | "yellow" => body.color.as_str(),
        _ => "yellow",
    };
    let style = if body.style == "underline" { "underline" } else { "highlight" };
    match state.app_db.update_annotation(ann_id, user.id, &body.note, color, style) {
        Ok(true) => {
            if let (Some(db), Ok(Some((b_id, fmt, cfi, text)))) = (
                state.current_calibre_db(),
                state.app_db.get_annotation_by_id(ann_id, user.id),
            ) {
                db.upsert_calibre_highlight(
                    b_id,
                    &fmt,
                    &user.name,
                    &format!("cw-{ann_id}"),
                    &cfi,
                    &text,
                    &body.note,
                    color,
                    style,
                );
            }
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Annotation not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// =========================================================================
async fn delete_book_annotation(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath((book_id, ann_id)): AxumPath<(i64, i64)>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if user.is_anonymous() {
        return json_error(StatusCode::UNAUTHORIZED, "Sign in required");
    }
    match state.app_db.delete_annotation(ann_id, user.id) {
        Ok(true) => {
            if let Some(db) = state.current_calibre_db() {
                db.delete_calibre_highlight(book_id, &user.name, &format!("cw-{ann_id}"));
            }
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Annotation not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize, Default)]
struct ExportAnnQuery {
    format: Option<String>,
    book_format: Option<String>,
}

async fn export_book_annotations(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(book_id): AxumPath<i64>,
    Query(q): Query<ExportAnnQuery>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Sign in required"),
    };
    let book_title = state
        .current_calibre_db()
        .and_then(|db| db.get_book(book_id).ok().flatten())
        .map(|b| b.title)
        .unwrap_or_else(|| format!("Book #{book_id}"));
    let items = state
        .app_db
        .list_annotations(user.id, book_id, q.book_format.as_deref().unwrap_or("epub"))
        .unwrap_or_default();
    let kind = q.format.as_deref().unwrap_or("md").to_ascii_lowercase();
    if kind == "csv" {
        let csv_esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let mut out = String::from("color,style,text,note,cfi,created_at\n");
        for it in &items {
            out.push_str(&format!(
                "{},{},{},{},{},{}\n",
                csv_esc(it["color"].as_str().unwrap_or("")),
                csv_esc(it["style"].as_str().unwrap_or("")),
                csv_esc(it["text"].as_str().unwrap_or("")),
                csv_esc(it["note"].as_str().unwrap_or("")),
                csv_esc(it["cfi"].as_str().unwrap_or("")),
                it["created_at"].as_i64().unwrap_or(0),
            ));
        }
        return (
            StatusCode::OK,
            [
                (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"highlights.csv\"",
                ),
            ],
            out,
        )
            .into_response();
    }
    let mut md = format!("# Highlights — {book_title}\n\n");
    for it in &items {
        let text = it["text"].as_str().unwrap_or("").trim();
        let note = it["note"].as_str().unwrap_or("").trim();
        let color = it["color"].as_str().unwrap_or("yellow");
        if !text.is_empty() {
            md.push_str(&format!("> {text}\n"));
        }
        if !note.is_empty() {
            md.push_str(&format!("\n*Note ({color}):* {note}\n"));
        }
        md.push_str("\n---\n\n");
    }
    (
        StatusCode::OK,
        [
            (axum::http::header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
            (
                axum::http::header::CONTENT_DISPOSITION,
                "attachment; filename=\"highlights.md\"",
            ),
        ],
        md,
    )
        .into_response()
}

// =========================================================================
// Virtual Libraries, Shared Libraries & Children's Accounts (CWA-style)
// =========================================================================

async fn get_book_libraries(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(book_id): AxumPath<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let in_libraries = state.app_db.book_libraries_for_user(book_id, &user);
    let targets = if user.is_anonymous() {
        Vec::new()
    } else {
        state.app_db.library_targets_for_user(&user)
    };
    Json(serde_json::json!({
        "in_libraries": in_libraries,
        "targets": targets,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct LibraryBooksPayload {
    book_ids: Vec<i64>,
    #[serde(default)]
    library_ids: Vec<i64>,
}

async fn libraries_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<LibraryBooksPayload>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Sign in required"),
    };
    if body.book_ids.is_empty() || body.library_ids.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "book_ids and library_ids required");
    }
    match state.app_db.put_books_in_libraries(&user, &body.book_ids, &body.library_ids) {
        Ok((added, offered)) => Json(serde_json::json!({
            "ok": true,
            "added": added,
            "offered": offered,
        }))
        .into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn libraries_remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(library_id): AxumPath<i64>,
    Json(body): Json<LibraryBooksPayload>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Sign in required"),
    };
    if body.book_ids.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "book_ids required");
    }
    match state.app_db.remove_books_from_library(&user, &body.book_ids, library_id) {
        Ok(true) => Json(serde_json::json!({ "ok": true })).into_response(),
        Ok(false) => json_error(StatusCode::FORBIDDEN, "Cannot modify this library"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct OwnPrivacyBody {
    is_private: bool,
}

async fn libraries_toggle_own_private(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<OwnPrivacyBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() && !u.is_child() => u,
        _ => return json_error(StatusCode::FORBIDDEN, "Only adult accounts have private libraries"),
    };
    match state.app_db.set_library_private(user.id, body.is_private) {
        Ok(true) => Json(serde_json::json!({ "ok": true, "is_private": body.is_private })).into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "You do not have a personal library yet"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn libraries_get_offers(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() && !u.is_child() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Sign in required"),
    };
    let rows = state.app_db.list_offers_for_user(user.id).unwrap_or_default();
    let trusted: Vec<_> = state
        .app_db
        .list_library_trusted(user.id)
        .unwrap_or_default()
        .into_iter()
        .map(|(id, name)| serde_json::json!({ "id": id, "name": name }))
        .collect();
    let books_map: std::collections::HashMap<i64, _> = state
        .current_calibre_db()
        .map(|db| {
            let ids: Vec<i64> = rows.iter().map(|r| r.book_id).collect();
            db.get_books_batch(&ids)
                .unwrap_or_default()
                .into_iter()
                .map(|b| (b.id, b))
                .collect()
        })
        .unwrap_or_default();
    let items: Vec<_> = rows
        .into_iter()
        .filter_map(|r| {
            let book = books_map.get(&r.book_id)?;
            Some(serde_json::json!({
                "book_id": r.book_id,
                "title": book.title,
                "authors": book.authors.iter().map(|a| a.name.clone()).collect::<Vec<_>>(),
                "has_cover": book.has_cover,
                "from_id": r.by_user_id,
                "from_name": r.by_user_name,
                "at": r.at,
            }))
        })
        .collect();
    Json(serde_json::json!({ "items": items, "trusted": trusted })).into_response()
}

#[derive(Deserialize)]
struct AnswerOffersBody {
    book_ids: Vec<i64>,
    accept: bool,
    child_id: Option<i64>,
}

async fn libraries_answer_offers(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<AnswerOffersBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() && !u.is_child() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Sign in required"),
    };
    match state.app_db.answer_offers(user.id, &body.book_ids, body.accept) {
        Ok(answered) => Json(serde_json::json!({ "ok": true, "answered": answered })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn libraries_trust_on(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(from_user_id): AxumPath<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() && !u.is_child() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Sign in required"),
    };
    let _ = state.app_db.set_library_trust(user.id, from_user_id, true);
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn libraries_trust_off(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(from_user_id): AxumPath<i64>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() && !u.is_child() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Sign in required"),
    };
    let _ = state.app_db.set_library_trust(user.id, from_user_id, false);
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn libraries_get_child_uploads(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() && !u.is_child() => u,
        _ => return json_error(StatusCode::FORBIDDEN, "Adult account required"),
    };
    let rows = state.app_db.list_child_uploads_for_user(&user).unwrap_or_default();
    let books_map: std::collections::HashMap<i64, _> = state
        .current_calibre_db()
        .map(|db| {
            let ids: Vec<i64> = rows.iter().map(|r| r.book_id).collect();
            db.get_books_batch(&ids)
                .unwrap_or_default()
                .into_iter()
                .map(|b| (b.id, b))
                .collect()
        })
        .unwrap_or_default();
    let items: Vec<_> = rows
        .into_iter()
        .filter_map(|r| {
            let book = books_map.get(&r.book_id)?;
            Some(serde_json::json!({
                "book_id": r.book_id,
                "title": book.title,
                "authors": book.authors.iter().map(|a| a.name.clone()).collect::<Vec<_>>(),
                "has_cover": book.has_cover,
                "child_id": r.child_id,
                "child_name": r.child_name,
                "at": r.at,
            }))
        })
        .collect();
    Json(serde_json::json!({ "items": items })).into_response()
}

async fn libraries_answer_child_uploads(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<AnswerOffersBody>,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() && !u.is_child() => u,
        _ => return json_error(StatusCode::FORBIDDEN, "Adult account required"),
    };
    let Some(child_id) = body.child_id else {
        return json_error(StatusCode::BAD_REQUEST, "child_id required");
    };
    match state.app_db.answer_child_uploads(&user, child_id, &body.book_ids, body.accept) {
        Ok(answered) => Json(serde_json::json!({ "ok": true, "answered": answered })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn libraries_get_my_uploads(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Sign in required"),
    };
    if !user.is_child() {
        return Json(serde_json::json!({ "items": [] })).into_response();
    }
    let rows = state.app_db.list_my_child_uploads(user.id).unwrap_or_default();
    let books_map: std::collections::HashMap<i64, _> = state
        .current_calibre_db()
        .map(|db| {
            let ids: Vec<i64> = rows.iter().map(|r| r.book_id).collect();
            db.get_books_batch(&ids)
                .unwrap_or_default()
                .into_iter()
                .map(|b| (b.id, b))
                .collect()
        })
        .unwrap_or_default();
    let items: Vec<_> = rows
        .into_iter()
        .filter_map(|r| {
            let book = books_map.get(&r.book_id)?;
            Some(serde_json::json!({
                "book_id": r.book_id,
                "title": book.title,
                "state": r.state,
                "reviewed_by": if r.state == "declined" { r.by_user_name } else { String::new() },
                "at": r.at,
            }))
        })
        .collect();
    Json(serde_json::json!({ "items": items })).into_response()
}

// ---------- Admin Library Management ----------

async fn admin_list_libraries(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let db_opt = state.current_calibre_db();
    let shared: Vec<_> = state
        .app_db
        .list_shared_libraries()
        .unwrap_or_default()
        .into_iter()
        .map(|l| {
            let count = db_opt
                .as_ref()
                .and_then(|db| state.app_db.library_hold_spec(&l).ok().map(|h| db.library_book_count(&h)))
                .unwrap_or(0);
            serde_json::json!({
                "id": l.id,
                "name": l.name,
                "icon": l.icon,
                "count": count,
            })
        })
        .collect();

    let people: Vec<_> = state
        .app_db
        .list_users()
        .unwrap_or_default()
        .into_iter()
        .filter(|u| !u.is_anonymous())
        .map(|u| {
            let own = state.app_db.own_library(u.id).ok().flatten();
            let own_count = own.as_ref().and_then(|l| {
                db_opt
                    .as_ref()
                    .and_then(|db| state.app_db.library_hold_spec(l).ok().map(|h| db.library_book_count(&h)))
            });
            serde_json::json!({
                "id": u.id,
                "name": u.name,
                "is_admin": u.is_admin(),
                "is_child": u.is_child(),
                "check_uploads": u.check_uploads,
                "is_private": own.as_ref().map(|l| l.is_private).unwrap_or(false),
                "has_own_library": own.is_some(),
                "own_count": own_count,
                "library_access": state.app_db.get_child_access(u.id).unwrap_or_default(),
                "approvers": state.app_db.get_child_approvers(u.id).unwrap_or_default(),
            })
        })
        .collect();

    Json(serde_json::json!({
        "personal_enabled": state.app_db.libraries_personal_enabled(),
        "default_view": state.app_db.libraries_default_view(),
        "shared": shared,
        "people": people,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct LibSettingsBody {
    #[serde(default)]
    personal_enabled: Option<bool>,
    #[serde(default)]
    default_view: Option<String>,
}

async fn admin_save_library_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<LibSettingsBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    if let Some(on) = body.personal_enabled {
        let max_id = state.current_calibre_db().map(|db| db.highest_book_id()).unwrap_or(0);
        if let Err(e) = state.app_db.set_libraries_personal_enabled(on, max_id) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
        }
    }
    if let Some(ref view) = body.default_view {
        if let Err(e) = state.app_db.set_libraries_default_view(view) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
        }
    }
    Json(serde_json::json!({
        "ok": true,
        "personal_enabled": state.app_db.libraries_personal_enabled(),
        "default_view": state.app_db.libraries_default_view(),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct SharedLibBody {
    name: String,
    #[serde(default)]
    icon: String,
}

async fn admin_create_library(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<SharedLibBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let name = body.name.trim();
    if name.is_empty() || name.len() > 60 {
        return json_error(StatusCode::BAD_REQUEST, "Library name must be 1–60 characters");
    }
    match state.app_db.create_shared_library(name, &body.icon) {
        Ok(lib) => (StatusCode::CREATED, Json(serde_json::json!({ "ok": true, "library": lib }))).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn admin_update_library(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<SharedLibBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let name = body.name.trim();
    if name.is_empty() || name.len() > 60 {
        return json_error(StatusCode::BAD_REQUEST, "Library name must be 1–60 characters");
    }
    match state.app_db.update_shared_library(id, name, &body.icon) {
        Ok(true) => Json(serde_json::json!({ "ok": true })).into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Shared library not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn admin_delete_library(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state.app_db.delete_library(id) {
        Ok(true) => Json(serde_json::json!({ "ok": true })).into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Library not found"),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// ---------- Admin IP Ban ----------

async fn admin_get_ipban(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let now_ts = chrono::Utc::now().timestamp();
    let cfg = state.app_db.ipban_config();
    let trusted_proxy_ips = state.config.read().config_reverse_proxy_trusted_ips.clone();
    let your_ip = crate::auth::resolve_client_ip(&state, &headers, ci.0);
    let peer_ip = ci.0.map(|a| a.ip().to_string()).unwrap_or_default();
    let entries = state.app_db.ipban_list(now_ts).unwrap_or_default();
    Json(serde_json::json!({
        "config": cfg,
        "trusted_proxy_ips": trusted_proxy_ips,
        "your_ip": your_ip,
        "peer_ip": peer_ip,
        "now_ts": now_ts,
        "entries": entries,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct IpBanConfigBody {
    enabled: bool,
    max_attempts: i64,
    duration_hours: i64,
    window_minutes: i64,
    #[serde(default)]
    trust_cloudflare: bool,
    #[serde(default)]
    whitelist: String,
    trusted_proxy_ips: Option<String>,
}

async fn admin_save_ipban_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<IpBanConfigBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let next = shelf_db::IpBanConfig {
        enabled: body.enabled,
        max_attempts: body.max_attempts,
        duration_hours: body.duration_hours,
        window_minutes: body.window_minutes,
        trust_cloudflare: body.trust_cloudflare,
        whitelist: body.whitelist,
    };
    let saved = match state.app_db.set_ipban_config(&next) {
        Ok(c) => c,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    if let Some(trusted) = body.trusted_proxy_ips {
        let mut cfg = state.config.read().clone();
        cfg.config_reverse_proxy_trusted_ips = trusted.trim().to_string();
        if let Err(e) = state.app_db.save_config(&cfg) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
        }
        *state.config.write() = cfg;
    }
    let your_ip = crate::auth::resolve_client_ip(&state, &headers, ci.0);
    let trusted_proxy_ips = state.config.read().config_reverse_proxy_trusted_ips.clone();
    Json(serde_json::json!({
        "ok": true,
        "config": saved,
        "trusted_proxy_ips": trusted_proxy_ips,
        "your_ip": your_ip,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct IpBanManualBody {
    ip: String,
    duration_hours: Option<i64>,
    #[serde(default)]
    reason: String,
}

async fn admin_manual_ipban(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<IpBanManualBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    let now_ts = chrono::Utc::now().timestamp();
    let default_hours = state.app_db.ipban_config().duration_hours;
    let hours = body.duration_hours.unwrap_or(default_hours).clamp(1, 720);
    match state.app_db.ipban_manual_ban(&body.ip, hours, &body.reason, now_ts) {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Deserialize)]
struct IpBanIpBody {
    ip: String,
}

async fn admin_unban_ip(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Json(body): Json<IpBanIpBody>,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state.app_db.ipban_unban(&body.ip) {
        Ok(ok) => Json(serde_json::json!({ "ok": ok })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn revoke_other_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_api_user(&state, &headers, ci.0) {
        Ok(u) if !u.is_anonymous() => u,
        _ => return json_error(StatusCode::UNAUTHORIZED, "Authentication required"),
    };
    let Some(token) = crate::auth::extract_cookie(&headers, &state.cookie_name) else {
        return json_error(StatusCode::BAD_REQUEST, "No active session cookie");
    };
    let Some(payload) = state.sessions.verify_token(token) else {
        return json_error(StatusCode::UNAUTHORIZED, "Invalid session");
    };
    match state
        .app_db
        .delete_other_user_sessions(user.id, &payload.session_key)
    {
        Ok(revoked) => Json(serde_json::json!({ "ok": true, "revoked": revoked })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn admin_clear_ipban(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    if let Err(r) = require_admin(&state, &headers, ci) {
        return r;
    }
    match state.app_db.ipban_clear_all() {
        Ok(cleared) => Json(serde_json::json!({ "ok": true, "cleared": cleared })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
