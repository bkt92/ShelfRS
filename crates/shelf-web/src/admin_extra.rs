use std::collections::HashMap;

use axum::body::Body;
use axum::extract::{Form, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rand::RngCore;
use serde::Deserialize;

use shelf_core::{constants, escape::escape_xml};

use crate::auth::{json_error, require_api_user, require_html_user, MaybeConnectInfo};
use crate::state::AppState;
use crate::templates::render_theme_layout;

/// Covers remaining 43 `cps/admin.py` routes.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin", get(admin_redirect))
        .route("/shutdown", post(admin_shutdown))
        .route("/metadata_backup", post(admin_metadata_backup))
        .route("/ajax/updateThumbnails", post(admin_update_thumbnails))
        .route("/admin/ajaxdbconfig", post(admin_ajax_ok))
        .route("/admin/viewconfig", get(admin_viewconfig_get).post(admin_viewconfig_post))
        .route("/ajax/getlocale", get(ajax_get_locale))
        .route("/ajax/getdefaultlanguage", get(ajax_get_default_language))
        .route("/ajax/editlistusers/{param}", post(ajax_edit_list_users))
        .route("/ajax/user_table_settings", post(admin_ajax_ok))
        .route("/ajax/loaddialogtexts/{element_id}", post(ajax_load_dialog_texts))
        .route("/ajax/domainlist/{allow}", get(ajax_domain_list))
        .route("/ajax/adddomain/{allow}", post(ajax_add_domain))
        .route("/ajax/editdomain/{allow}", post(ajax_edit_domain))
        .route("/ajax/deletedomain", post(ajax_delete_domain))
        .route("/ajax/listrestriction/{res_type}", get(ajax_list_restriction_default))
        .route("/ajax/listrestriction/{res_type}/{user_id}", get(ajax_list_restriction))
        .route("/ajax/addrestriction/{res_type}", post(ajax_add_restriction_default))
        .route("/ajax/addrestriction/{res_type}/{user_id}", post(ajax_add_restriction))
        .route("/ajax/editrestriction/{res_type}", post(ajax_edit_restriction_default))
        .route("/ajax/editrestriction/{res_type}/{user_id}", post(ajax_edit_restriction))
        .route("/ajax/deleterestriction/{res_type}", post(ajax_delete_restriction_default))
        .route("/ajax/deleterestriction/{res_type}/{user_id}", post(ajax_delete_restriction))
        .route("/ajax/restrictionelements/{res_type}", get(ajax_restriction_elements_default))
        .route("/ajax/restrictionelements/{res_type}/{user_id}", get(ajax_restriction_elements))
        .route("/ajax/fullsync", post(ajax_fullsync_all))
        .route("/ajax/fullsync/{userid}", post(ajax_fullsync_user))
        .route("/ajax/pathchooser/", get(ajax_path_chooser))
        .route("/ajax/simulatedbchange", post(ajax_simulate_db_change))
        .route("/admin/mailsettings", get(admin_mailsettings_get).post(admin_mailsettings_post))
        .route("/admin/scheduledtasks", get(admin_scheduledtasks_get).post(admin_scheduledtasks_post))
        .route("/admin/resetpassword/{user_id}", post(admin_reset_password))
        .route("/admin/logfile", get(admin_logfile))
        .route("/ajax/log/{logtype}", get(ajax_log))
        .route("/admin/logdownload/{logtype}", get(admin_log_download))
        .route("/admin/debug", get(admin_debug))
        .route("/get_update_status", get(get_update_status))
        .route("/get_updater_status", get(get_update_status).post(get_update_status))
        .route("/import_ldap_users", post(import_ldap_users))
        .route("/ajax/canceltask", post(ajax_cancel_task))
}

fn require_admin_api(state: &AppState, headers: &HeaderMap, ci: MaybeConnectInfo) -> Result<shelf_db::User, Response> {
    let user = require_api_user(state, headers, ci.0)?;
    if !user.is_admin() {
        return Err(json_error(StatusCode::FORBIDDEN, "Admin permission required"));
    }
    Ok(user)
}

fn require_admin_html(state: &AppState, headers: &HeaderMap, ci: MaybeConnectInfo, next: &str) -> Result<shelf_db::User, Response> {
    let user = require_html_user(state, headers, ci.0, next)?;
    if !user.is_admin() {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    Ok(user)
}

async fn admin_redirect() -> Response {
    Redirect::to("/admin/view").into_response()
}

async fn admin_ajax_ok(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn admin_shutdown(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    Json(serde_json::json!({ "ok": true, "message": "Shutdown requested (send SIGTERM to stop server)" })).into_response()
}

async fn admin_metadata_backup(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    let user = match require_admin_api(&state, &headers, ci) { Ok(u) => u, Err(r) => return r };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let task_id = state.tasks.enqueue(&user.name, "Metadata Backup", "Writing metadata.opf files");
    let worker = state.tasks.clone();
    let id_ret = task_id.clone();
    tokio::task::spawn_blocking(move || {
        worker.mark_running(&task_id, 10);
        let filter = shelf_db::BookFilter { limit: 500, ..Default::default() };
        let Ok((books, _)) = db.query_books_full(&filter) else {
            worker.mark_failed(&task_id, "Failed querying library");
            return;
        };
        let mut written = 0usize;
        for b in &books {
            let authors: Vec<String> = b.authors.iter().map(|a| a.name.clone()).collect();
            let tags: Vec<String> = b.tags.iter().map(|t| t.name.clone()).collect();
            let opf = shelf_services::generate_opf_xml(&shelf_services::OpfMetadata {
                uuid: &b.uuid,
                title: &b.title,
                title_sort: &b.sort,
                authors: &authors,
                tags: &tags,
                series: b.series.as_ref().map(|s| s.name.as_str()),
                series_index: b.series_index,
                publisher: b.publishers.first().map(|p| p.name.as_str()),
                languages: &b.languages,
                description: b.comments.as_deref(),
                pubdate: &b.pubdate,
                rating: b.rating,
            });
            let dir = db.library_dir().join(&b.path);
            if dir.is_dir() && std::fs::write(dir.join("metadata.opf"), opf).is_ok() {
                written += 1;
            }
        }
        worker.mark_finished(&task_id, &format!("Backed up {written} metadata.opf file(s)"));
    });
    Json(serde_json::json!({ "ok": true, "task_id": id_ret })).into_response()
}

async fn admin_update_thumbnails(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    let user = match require_admin_api(&state, &headers, ci) { Ok(u) => u, Err(r) => return r };
    let Some(db) = state.current_calibre_db() else {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, "Calibre database not configured");
    };
    let id = state.tasks.enqueue(&user.name, "Thumbnails", "Generating cover thumbnails");
    let id_ret = id.clone();
    let worker = state.tasks.clone();
    let cache_root = std::env::temp_dir().join("shelfrs-cache");
    tokio::task::spawn_blocking(move || {
        worker.mark_running(&id, 5);
        let books = db
            .query_books_full(&shelf_db::BookFilter { limit: 5000, ..Default::default() })
            .map(|(v, _)| v)
            .unwrap_or_default();
        let total = books.len().max(1);
        let mut generated = 0usize;
        for (idx, b) in books.iter().enumerate() {
            if worker.is_cancelled(&id) {
                worker.mark_failed(&id, "Cancelled");
                return;
            }
            if b.has_cover {
                let cover = db.library_dir().join(&b.path).join("cover.jpg");
                if cover.is_file() {
                    for res in ["sm", "md", "lg"] {
                        let _ = shelf_media::thumbnail::get_or_create_thumbnail(&cover, &cache_root, b.id, res);
                    }
                    generated += 1;
                }
            }
            worker.mark_running(&id, ((idx + 1) * 100 / total).min(99) as u8);
        }
        worker.mark_finished(&id, &format!("Processed {generated} cover thumbnail set(s)"));
    });
    Json(serde_json::json!({ "ok": true, "task_id": id_ret })).into_response()
}

async fn admin_viewconfig_get(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<HashMap<String, String>>) -> Response {
    let user = match require_admin_html(&state, &headers, ci, "/admin/viewconfig") { Ok(u) => u, Err(r) => return r };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let banner = if q.get("saved").map(|s| s == "1").unwrap_or(false) {
        r#"<div class="alert alert-success alert-dismissible fade show shadow-sm"><i class="bi bi-check-circle me-2"></i>UI settings saved.<button type="button" class="btn-close" data-bs-dismiss="alert"></button></div>"#
    } else {
        ""
    };
    let mut loc_opts = String::new();
    for (code, label) in [("en", "English"), ("vi", "Tiếng Việt"), ("de", "Deutsch"), ("fr", "Français"), ("es", "Español"), ("zh_Hans_CN", "简体中文"), ("ja", "日本語")] {
        let sel = if cfg.config_default_locale == code { " selected" } else { "" };
        loc_opts.push_str(&format!(r#"<option value="{code}"{sel}>{label} ({code})</option>"#));
    }
    let body = format!(
        r#"{banner}
<div class="d-flex justify-content-between align-items-center mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-palette me-2 text-primary"></i>UI &amp; Default User Settings</h2>
  <a class="btn btn-outline-secondary btn-sm" href="/admin/view"><i class="bi bi-arrow-left me-1"></i>Back to Admin</a>
</div>
<div class="card border-0 shadow-sm"><div class="card-body">
<form method="POST" action="/admin/viewconfig" class="row g-3">
  <div class="col-md-4"><label class="form-label">Default Locale</label><select class="form-select" name="config_default_locale">{loc_opts}</select></div>
  <div class="col-md-4"><label class="form-label">Default Language</label><input class="form-control" name="config_default_language" value="{}" placeholder="all"></div>
  <div class="col-md-4"><label class="form-label">Default Role Bitmask</label><input class="form-control" type="number" name="config_default_role" value="{}"></div>
  <div class="col-12 d-flex justify-content-end gap-2">
    <a class="btn btn-outline-secondary" href="/admin/view">Cancel</a>
    <button class="btn btn-primary" type="submit"><i class="bi bi-save me-1"></i>Save UI Settings</button>
  </div>
</form></div></div>"#,
        escape_xml(&cfg.config_default_language),
        cfg.config_default_role,
    );
    Html(render_theme_layout(&cfg, "View Config", Some(&user), &shelves, "", &body)).into_response()
}

async fn admin_viewconfig_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_html(&state, &headers, ci, "/admin/viewconfig") { return r; }
    let mut cfg = state.config.read().clone();
    if let Some(v) = form.get("config_default_locale") { cfg.config_default_locale = v.trim().to_string(); }
    if let Some(v) = form.get("config_default_language") { cfg.config_default_language = v.trim().to_string(); }
    if let Some(v) = form.get("config_default_role").and_then(|s| s.parse().ok()) { cfg.config_default_role = v; }
    let _ = state.app_db.save_config(&cfg);
    *state.config.write() = cfg;
    Redirect::to("/admin/viewconfig?saved=1").into_response()
}

async fn ajax_get_locale(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    Json(serde_json::json!([
        { "value": "en", "text": "English" },
        { "value": "vi", "text": "Vietnamese" },
        { "value": "de", "text": "German" },
        { "value": "fr", "text": "French" },
        { "value": "es", "text": "Spanish" },
        { "value": "ja", "text": "Japanese" },
        { "value": "zh_Hans_CN", "text": "Chinese (Simplified)" }
    ]))
    .into_response()
}

async fn ajax_get_default_language(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let mut items = vec![serde_json::json!({ "value": "all", "text": "Show all" })];
    if let Some(db) = state.current_calibre_db() {
        for l in db.list_languages().unwrap_or_default() {
            items.push(serde_json::json!({ "value": l.name, "text": shelf_core::iso_languages::language_name(&l.name) }));
        }
    }
    Json(items).into_response()
}

async fn ajax_edit_list_users(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(param): Path<String>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let Some(uid) = form.get("pk").and_then(|s| s.parse::<i64>().ok()) else {
        return json_error(StatusCode::BAD_REQUEST, "Missing pk");
    };
    let val = form.get("value").map(|s| s.trim()).unwrap_or("");
    let Some(u) = state.app_db.find_user_by_id(uid).ok().flatten() else {
        return json_error(StatusCode::NOT_FOUND, "User not found");
    };
    let (mut email, mut kindle, mut locale, mut lang, mut role) =
        (u.email, u.kindle_mail, u.locale, u.default_language, u.role);
    match param.as_str() {
        "email" => email = val.to_string(),
        "kindle_mail" => kindle = val.to_string(),
        "locale" => locale = val.to_string(),
        "default_language" => lang = val.to_string(),
        "role" => if let Ok(r) = val.parse::<i64>() { role = r; },
        _ => {}
    }
    let _ = state.app_db.update_user_admin(uid, &email, role, &kindle, &locale, &lang, u.sidebar_view, &u.denied_tags, &u.allowed_tags, None);
    Json(serde_json::json!({ "success": true })).into_response()
}

async fn ajax_load_dialog_texts(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(element_id): Path<String>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    Json(serde_json::json!({ "id": element_id, "text": "" })).into_response()
}

async fn ajax_domain_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(allow): Path<i64>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let rows: Vec<_> = state
        .app_db
        .get_registration_domains(allow)
        .unwrap_or_default()
        .into_iter()
        .map(|(id, domain)| serde_json::json!({ "id": id, "domain": domain }))
        .collect();
    Json(rows).into_response()
}

async fn ajax_add_domain(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(allow): Path<i64>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let domain = form.get("domainname").map(|s| s.trim()).unwrap_or("");
    if domain.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Missing domainname");
    }
    let id = state.app_db.add_registration_domain(domain, allow).unwrap_or(0);
    Json(serde_json::json!({ "success": true, "id": id })).into_response()
}

async fn ajax_edit_domain(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(allow): Path<i64>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let Some(id) = form.get("pk").and_then(|s| s.parse::<i64>().ok()) else {
        return json_error(StatusCode::BAD_REQUEST, "Missing pk");
    };
    let domain = form.get("value").map(|s| s.trim()).unwrap_or("");
    let _ = state.app_db.update_registration_domain(id, domain, allow);
    Json(serde_json::json!({ "success": true })).into_response()
}

async fn ajax_delete_domain(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    if let Some(id) = form.get("domainid").and_then(|s| s.parse::<i64>().ok()) {
        let _ = state.app_db.delete_registration_domain(id);
    }
    Json(serde_json::json!({ "success": true })).into_response()
}

async fn ajax_list_restriction_default(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Path(res_type): Path<i64>) -> Response {
    ajax_list_restriction(State(state), headers, ci, Path((res_type, 0))).await
}

async fn ajax_list_restriction(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((_res_type, user_id)): Path<(i64, i64)>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    if user_id > 0 {
        if let Ok(Some(u)) = state.app_db.find_user_by_id(user_id) {
            return Json(serde_json::json!({ "allowed_tags": u.allowed_tags, "denied_tags": u.denied_tags })).into_response();
        }
    }
    let cfg = state.config.read().clone();
    Json(serde_json::json!({ "allowed_tags": cfg.config_allowed_tags, "denied_tags": cfg.config_denied_tags })).into_response()
}

async fn ajax_add_restriction_default(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Path(res_type): Path<i64>, Form(form): Form<HashMap<String, String>>) -> Response {
    ajax_add_restriction(State(state), headers, ci, Path((res_type, 0)), Form(form)).await
}
async fn ajax_add_restriction(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((res_type, user_id)): Path<(i64, i64)>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let elem = form.get("Element").map(|s| s.trim()).unwrap_or("");
    if !elem.is_empty() {
        if user_id > 0 {
            if let Ok(Some(u)) = state.app_db.find_user_by_id(user_id) {
                let mut allowed: Vec<String> = u.allowed_tags.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect();
                let mut denied: Vec<String> = u.denied_tags.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect();
                if res_type == 0 {
                    if !allowed.iter().any(|x| x == elem) { allowed.push(elem.to_string()); }
                } else if !denied.iter().any(|x| x == elem) {
                    denied.push(elem.to_string());
                }
                let _ = state.app_db.update_user_tag_restrictions(user_id, &allowed.join(","), &denied.join(","));
            }
        } else {
            let mut cfg = state.config.write();
            let mut allowed: Vec<String> = cfg.config_allowed_tags.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect();
            let mut denied: Vec<String> = cfg.config_denied_tags.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect();
            if res_type == 0 {
                if !allowed.iter().any(|x| x == elem) { allowed.push(elem.to_string()); }
            } else if !denied.iter().any(|x| x == elem) {
                denied.push(elem.to_string());
            }
            cfg.config_allowed_tags = allowed.join(",");
            cfg.config_denied_tags = denied.join(",");
            let _ = state.app_db.update_global_tag_restrictions(&cfg.config_allowed_tags, &cfg.config_denied_tags);
        }
    }
    Json(serde_json::json!({ "success": true })).into_response()
}
async fn ajax_edit_restriction_default(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Path(res_type): Path<i64>, Form(form): Form<HashMap<String, String>>) -> Response {
    ajax_edit_restriction(State(state), headers, ci, Path((res_type, 0)), Form(form)).await
}
async fn ajax_edit_restriction(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((res_type, user_id)): Path<(i64, i64)>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let old_val = form.get("old_value").or_else(|| form.get("pk")).map(|s| s.trim()).unwrap_or("");
    let new_val = form.get("value").or_else(|| form.get("Element")).map(|s| s.trim()).unwrap_or("");
    if !new_val.is_empty() {
        let replace_in = |csv: &str| -> String {
            let mut items: Vec<String> = csv.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect();
            if let Some(pos) = items.iter().position(|x| x == old_val) {
                items[pos] = new_val.to_string();
            } else if !items.contains(&new_val.to_string()) {
                items.push(new_val.to_string());
            }
            items.join(",")
        };
        if user_id > 0 {
            if let Ok(Some(u)) = state.app_db.find_user_by_id(user_id) {
                let (allowed, denied) = if res_type == 0 {
                    (replace_in(&u.allowed_tags), u.denied_tags.clone())
                } else {
                    (u.allowed_tags.clone(), replace_in(&u.denied_tags))
                };
                let _ = state.app_db.update_user_tag_restrictions(user_id, &allowed, &denied);
            }
        } else {
            let mut cfg = state.config.write();
            if res_type == 0 {
                cfg.config_allowed_tags = replace_in(&cfg.config_allowed_tags);
            } else {
                cfg.config_denied_tags = replace_in(&cfg.config_denied_tags);
            }
            let _ = state.app_db.update_global_tag_restrictions(&cfg.config_allowed_tags, &cfg.config_denied_tags);
        }
    }
    Json(serde_json::json!({ "success": true })).into_response()
}
async fn ajax_delete_restriction_default(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Path(res_type): Path<i64>, Form(form): Form<HashMap<String, String>>) -> Response {
    ajax_delete_restriction(State(state), headers, ci, Path((res_type, 0)), Form(form)).await
}
async fn ajax_delete_restriction(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path((res_type, user_id)): Path<(i64, i64)>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let elem = form.get("Element").map(|s| s.trim()).unwrap_or("");
    if !elem.is_empty() {
        if user_id > 0 {
            if let Ok(Some(u)) = state.app_db.find_user_by_id(user_id) {
                let mut allowed: Vec<String> = u.allowed_tags.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect();
                let mut denied: Vec<String> = u.denied_tags.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect();
                if res_type == 0 {
                    allowed.retain(|x| x != elem);
                } else {
                    denied.retain(|x| x != elem);
                }
                let _ = state.app_db.update_user_tag_restrictions(user_id, &allowed.join(","), &denied.join(","));
            }
        } else {
            let mut cfg = state.config.write();
            let mut allowed: Vec<String> = cfg.config_allowed_tags.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect();
            let mut denied: Vec<String> = cfg.config_denied_tags.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect();
            if res_type == 0 {
                allowed.retain(|x| x != elem);
            } else {
                denied.retain(|x| x != elem);
            }
            cfg.config_allowed_tags = allowed.join(",");
            cfg.config_denied_tags = denied.join(",");
            let _ = state.app_db.update_global_tag_restrictions(&cfg.config_allowed_tags, &cfg.config_denied_tags);
        }
    }
    Json(serde_json::json!({ "success": true })).into_response()
}
async fn ajax_restriction_elements_default(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Path(res_type): Path<i64>) -> Response {
    ajax_restriction_elements(State(state), headers, ci, Path((res_type, 0))).await
}
async fn ajax_restriction_elements(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Path((_res_type, _user_id)): Path<(i64, i64)>) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let tags: Vec<_> = state.current_calibre_db().and_then(|db| db.list_tags().ok()).unwrap_or_default()
        .into_iter().map(|t| serde_json::json!({ "id": t.id, "name": t.name })).collect();
    Json(tags).into_response()
}

async fn ajax_fullsync_all(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let cleared = state.app_db.clear_all_kobo_synced().unwrap_or(0);
    Json(serde_json::json!({ "ok": true, "cleared": cleared })).into_response()
}

async fn ajax_fullsync_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(userid): Path<i64>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let _ = state.app_db.clear_kobo_synced(userid);
    Json(serde_json::json!({ "ok": true })).into_response()
}

#[derive(Deserialize, Default)]
struct PathQuery {
    path: Option<String>,
    folderonly: Option<bool>,
}

async fn ajax_path_chooser(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<PathQuery>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let folder_only = q.folderonly.unwrap_or(false);
    let raw = q.path.unwrap_or_default();
    let trimmed = raw.trim();

    let (dir_path, prefix) = if trimmed.is_empty() {
        let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/"));
        (cwd, String::new())
    } else {
        let pb = std::path::PathBuf::from(trimmed);
        if pb.is_dir() && (trimmed.ends_with('/') || !trimmed.contains('/')) {
            (pb, String::new())
        } else if pb.is_dir() {
            (pb, String::new())
        } else {
            let parent = pb
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| std::path::PathBuf::from(if trimmed.starts_with('/') { "/" } else { "." }));
            let pfx = pb
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            (parent, pfx)
        }
    };

    let resolved_dir = std::fs::canonicalize(&dir_path).unwrap_or(dir_path.clone());
    let cwd_str = resolved_dir.to_string_lossy().to_string();
    let parent_str = resolved_dir
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "/".into());
    let has_metadata_db = resolved_dir.join("metadata.db").is_file();

    let mut entries = Vec::new();
    let mut folders = Vec::new();
    let mut files = Vec::new();

    if let Ok(rd) = std::fs::read_dir(&resolved_dir) {
        for e in rd.flatten() {
            let Some(name) = e.file_name().to_str().map(String::from) else {
                continue;
            };
            if !prefix.is_empty() && !name.to_ascii_lowercase().starts_with(&prefix) {
                continue;
            }
            let full = e.path();
            let is_dir = full.is_dir();
            if folder_only && !is_dir {
                continue;
            }
            let full_str = full.to_string_lossy().to_string();
            if is_dir {
                folders.push(name.clone());
            } else {
                files.push(name.clone());
            }
            entries.push(serde_json::json!({
                "name": name,
                "path": full_str,
                "is_dir": is_dir,
            }));
        }
    }

    folders.sort_by_key(|a| a.to_ascii_lowercase());
    files.sort_by_key(|a| a.to_ascii_lowercase());
    entries.sort_by(|a, b| {
        let da = a.get("is_dir").and_then(|v| v.as_bool()).unwrap_or(false);
        let db = b.get("is_dir").and_then(|v| v.as_bool()).unwrap_or(false);
        db.cmp(&da).then_with(|| {
            let na = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
            let nb = b.get("name").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
            na.cmp(&nb)
        })
    });
    entries.truncate(200);

    Json(serde_json::json!({
        "cwd": cwd_str,
        "parent": parent_str,
        "has_metadata_db": has_metadata_db,
        "folders": folders,
        "files": files,
        "entries": entries,
    }))
    .into_response()
}

async fn ajax_simulate_db_change(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let dir = form.get("config_calibre_dir").map(|s| s.trim()).unwrap_or("");
    let exists = std::path::Path::new(dir).join("metadata.db").is_file();
    Json(serde_json::json!({ "valid": exists })).into_response()
}

async fn admin_mailsettings_get(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<HashMap<String, String>>) -> Response {
    let user = match require_admin_html(&state, &headers, ci, "/admin/mailsettings") { Ok(u) => u, Err(r) => return r };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let banner = if q.get("saved").map(|s| s == "1").unwrap_or(false) {
        r#"<div class="alert alert-success alert-dismissible fade show shadow-sm"><i class="bi bi-check-circle me-2"></i>Email settings saved.<button type="button" class="btn-close" data-bs-dismiss="alert"></button></div>"#
    } else {
        ""
    };
    let sel_i = |cur: i64, val: i64| if cur == val { " selected" } else { "" };
    let body = format!(
        r#"{banner}
<div class="d-flex justify-content-between align-items-center mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-envelope me-2 text-primary"></i>Email Server Settings</h2>
  <a class="btn btn-outline-secondary btn-sm" href="/admin/view"><i class="bi bi-arrow-left me-1"></i>Back to Admin</a>
</div>
<div class="card border-0 shadow-sm"><div class="card-body">
<form method="POST" action="/admin/mailsettings" class="row g-3">
  <div class="col-md-6"><label class="form-label">Mail Server Type</label>
    <select class="form-select" name="mail_server_type">
      <option value="0"{}>SMTP Server</option>
      <option value="1"{}>Gmail API (OAuth2)</option>
    </select>
  </div>
  <div class="col-md-6"><label class="form-label">Encryption</label>
    <select class="form-select" name="mail_use_ssl">
      <option value="0"{}>None (Plain)</option>
      <option value="1"{}>STARTTLS (587)</option>
      <option value="2"{}>SSL/TLS (465)</option>
    </select>
  </div>
  <div class="col-md-8"><label class="form-label">SMTP Host</label><input class="form-control" name="mail_server" value="{}"></div>
  <div class="col-md-4"><label class="form-label">SMTP Port</label><input class="form-control" type="number" name="mail_port" value="{}"></div>
  <div class="col-md-6"><label class="form-label">Login / Username</label><input class="form-control" name="mail_login" value="{}"></div>
  <div class="col-md-6"><label class="form-label">Password (leave blank to keep)</label><input class="form-control" type="password" name="mail_password"></div>
  <div class="col-12"><label class="form-label">From Address</label><input class="form-control" name="mail_from" value="{}"></div>
  <div class="col-12"><label class="form-label">Gmail OAuth2 Token JSON (only for Gmail mode)</label><textarea class="form-control font-monospace" name="mail_gmail_token" rows="3">{}</textarea></div>
  <div class="col-12 d-flex justify-content-end gap-2">
    <a class="btn btn-outline-secondary" href="/admin/view">Cancel</a>
    <button class="btn btn-primary" type="submit"><i class="bi bi-save me-1"></i>Save Mail Settings</button>
  </div>
</form></div></div>"#,
        sel_i(cfg.mail_server_type, 0),
        sel_i(cfg.mail_server_type, 1),
        sel_i(cfg.mail_use_ssl, 0),
        sel_i(cfg.mail_use_ssl, 1),
        sel_i(cfg.mail_use_ssl, 2),
        escape_xml(&cfg.mail_server),
        cfg.mail_port,
        escape_xml(&cfg.mail_login),
        escape_xml(&cfg.mail_from),
        escape_xml(&cfg.mail_gmail_token),
    );
    Html(render_theme_layout(&cfg, "Mail Settings", Some(&user), &shelves, "", &body)).into_response()
}

async fn admin_mailsettings_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_html(&state, &headers, ci, "/admin/mailsettings") { return r; }
    let mut cfg = state.config.read().clone();
    if let Some(v) = form.get("mail_server") { cfg.mail_server = v.trim().to_string(); }
    if let Some(v) = form.get("mail_port").and_then(|s| s.parse().ok()) { cfg.mail_port = v; }
    if let Some(v) = form.get("mail_use_ssl").and_then(|s| s.parse().ok()) { cfg.mail_use_ssl = v; }
    if let Some(v) = form.get("mail_login") { cfg.mail_login = v.trim().to_string(); }
    if let Some(v) = form.get("mail_from") { cfg.mail_from = v.trim().to_string(); }
    if let Some(v) = form.get("mail_server_type").and_then(|s| s.parse().ok()) { cfg.mail_server_type = v; }
    if let Some(v) = form.get("mail_gmail_token") {
        let trimmed = v.trim();
        cfg.mail_gmail_token = if trimmed.is_empty() { "{}".into() } else { trimmed.to_string() };
    }
    if let Some(pw) = form.get("mail_password").filter(|s| !s.is_empty()) {
        if let Ok(enc) = state.fernet.encrypt(pw.as_bytes()) {
            cfg.mail_password_e = Some(enc);
        }
    }
    let _ = state.app_db.save_config(&cfg);
    *state.config.write() = cfg;
    Redirect::to("/admin/mailsettings?saved=1").into_response()
}

async fn admin_scheduledtasks_get(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Query(q): Query<HashMap<String, String>>) -> Response {
    let user = match require_admin_html(&state, &headers, ci, "/admin/scheduledtasks") { Ok(u) => u, Err(r) => return r };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let banner = if q.get("saved").map(|s| s == "1").unwrap_or(false) {
        r#"<div class="alert alert-success alert-dismissible fade show shadow-sm"><i class="bi bi-check-circle me-2"></i>Schedule settings saved.<button type="button" class="btn-close" data-bs-dismiss="alert"></button></div>"#
    } else {
        ""
    };
    let chk = |b: bool| if b { "checked" } else { "" };
    let body = format!(
        r#"{banner}
<div class="d-flex justify-content-between align-items-center mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-clock-history me-2 text-primary"></i>Scheduled Tasks</h2>
  <a class="btn btn-outline-secondary btn-sm" href="/admin/view"><i class="bi bi-arrow-left me-1"></i>Back to Admin</a>
</div>
<div class="card border-0 shadow-sm"><div class="card-body">
<form method="POST" action="/admin/scheduledtasks" class="row g-3">
  <div class="col-md-4"><label class="form-label">Start Hour (0-23)</label><input class="form-control" type="number" min="0" max="23" name="schedule_start_time" value="{}"></div>
  <div class="col-md-4"><label class="form-label">Duration (hours)</label><input class="form-control" type="number" min="1" max="24" name="schedule_duration" value="{}"></div>
  <div class="col-12 d-flex flex-column gap-2">
    <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="schedule_reconnect" id="scRec" value="on" {}><label class="form-check-label" for="scRec">Reconnect Calibre Database</label></div>
    <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="schedule_metadata_backup" id="scMeta" value="on" {}><label class="form-check-label" for="scMeta">Backup Metadata (metadata.opf)</label></div>
    <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="schedule_generate_book_covers" id="scThumb" value="on" {}><label class="form-check-label" for="scThumb">Generate Book Cover Thumbnails</label></div>
    <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="schedule_generate_series_covers" id="scSer" value="on" {}><label class="form-check-label" for="scSer">Generate Series Covers</label></div>
  </div>
  <div class="col-12 d-flex justify-content-end gap-2">
    <a class="btn btn-outline-secondary" href="/admin/view">Cancel</a>
    <button class="btn btn-primary" type="submit"><i class="bi bi-save me-1"></i>Save Schedule</button>
  </div>
</form></div></div>"#,
        cfg.schedule_start_time,
        cfg.schedule_duration,
        chk(cfg.schedule_reconnect),
        chk(cfg.schedule_metadata_backup),
        chk(cfg.schedule_generate_book_covers),
        chk(cfg.schedule_generate_series_covers),
    );
    Html(render_theme_layout(&cfg, "Scheduled Tasks", Some(&user), &shelves, "", &body)).into_response()
}

async fn admin_scheduledtasks_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_html(&state, &headers, ci, "/admin/scheduledtasks") { return r; }
    let mut cfg = state.config.read().clone();
    if let Some(v) = form.get("schedule_start_time").and_then(|s| s.parse::<i64>().ok()) {
        cfg.schedule_start_time = v.clamp(0, 23);
    }
    if let Some(v) = form.get("schedule_duration").and_then(|s| s.parse::<i64>().ok()) {
        cfg.schedule_duration = v.clamp(1, 24);
    }
    cfg.schedule_reconnect = form.contains_key("schedule_reconnect");
    cfg.schedule_metadata_backup = form.contains_key("schedule_metadata_backup");
    cfg.schedule_generate_book_covers = form.contains_key("schedule_generate_book_covers");
    cfg.schedule_generate_series_covers = form.contains_key("schedule_generate_series_covers");
    let _ = state.app_db.save_config(&cfg);
    *state.config.write() = cfg;
    Redirect::to("/admin/scheduledtasks?saved=1").into_response()
}

async fn admin_reset_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(user_id): Path<i64>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let mut raw = [0u8; 16];
    rand::rng().fill_bytes(&mut raw);
    let token = hex::encode(raw);
    let _ = state.app_db.create_remote_auth_token(&token, "admin", "password-reset");
    let _ = state.app_db.verify_remote_auth_token(&token, user_id);
    Json(serde_json::json!({ "ok": true, "reset_url": format!("/reset-password/{token}") })).into_response()
}

async fn admin_logfile(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    let user = match require_admin_html(&state, &headers, ci, "/admin/logfile") { Ok(u) => u, Err(r) => return r };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let log_text = std::fs::read_to_string(&cfg.config_logfile).unwrap_or_else(|_| "(Log file not found or stdout logging active)".into());
    let body = format!(
        r#"<div class="card border-0 shadow-sm"><div class="card-body">
<div class="d-flex justify-content-between mb-2"><h2 class="h4">Logfile</h2><a class="btn btn-sm btn-outline-primary" href="/admin/logdownload/0">Download</a></div>
<pre class="bg-dark text-light p-3 rounded" style="max-height:70vh;overflow:auto;">{}</pre></div></div>"#,
        escape_xml(&log_text)
    );
    Html(render_theme_layout(&cfg, "Logfile", Some(&user), &shelves, "", &body)).into_response()
}

async fn ajax_log(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Path(logtype): Path<i64>) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let cfg = state.config.read().clone();
    let path = if logtype == 1 { &cfg.config_access_logfile } else { &cfg.config_logfile };
    let text = std::fs::read_to_string(path).unwrap_or_default();
    Json(serde_json::json!({ "log": text })).into_response()
}

async fn admin_log_download(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo, Path(logtype): Path<i64>) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let cfg = state.config.read().clone();
    let path = if logtype == 1 { &cfg.config_access_logfile } else { &cfg.config_logfile };
    let bytes = std::fs::read(path).unwrap_or_default();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CONTENT_DISPOSITION, "attachment; filename=\"calibre-web.log\"")
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn admin_debug(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let cfg = state.config.read().clone();
    Json(serde_json::json!({
        "engine": "rust",
        "version": constants::STABLE_VERSION,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "calibre_dir": cfg.config_calibre_dir,
        "binaries_dir": cfg.config_binariesdir,
        "converter_path": cfg.config_converterpath,
        "kepubify_path": cfg.config_kepubifypath,
        "builtin_boko": "0.6.0",
        "unrar_path": cfg.config_rarfile_location,
    }))
    .into_response()
}

async fn get_update_status(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let status = tokio::task::spawn_blocking(|| {
        shelf_services::check_github_update(constants::STABLE_VERSION)
    })
    .await
    .unwrap_or_else(|e| shelf_services::UpdateStatus {
        status: false,
        current_version: constants::STABLE_VERSION.to_string(),
        latest_version: None,
        update_available: false,
        release_url: None,
        release_notes: None,
        error: Some(e.to_string()),
    });
    Json(status).into_response()
}

async fn import_ldap_users(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let cfg = state.config.read().clone();
    if cfg.config_login_type != constants::LOGIN_LDAP {
        return Json(serde_json::json!({
            "ok": false,
            "message": "LDAP login mode is not active (set config_login_type=1)"
        }))
        .into_response();
    }
    let serv_pw = cfg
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
        service_password: serv_pw.clone(),
    };
    let dn = cfg.config_ldap_serv_username.clone();
    let res = tokio::task::spawn_blocking(move || {
        shelf_services::ldap_simple_bind(&ldap_cfg, &dn, &serv_pw)
    })
    .await;
    match res {
        Ok(Ok(true)) => Json(serde_json::json!({
            "ok": true,
            "host": cfg.config_ldap_provider_url,
            "port": cfg.config_ldap_port,
            "dn": cfg.config_ldap_dn,
            "message": "LDAP service bind succeeded; users auto-provision on /login"
        }))
        .into_response(),
        Ok(Ok(false)) => Json(serde_json::json!({
            "ok": false,
            "message": "LDAP service bind rejected (check service DN/password)"
        }))
        .into_response(),
        Ok(Err(e)) => Json(serde_json::json!({
            "ok": false,
            "message": format!("LDAP connection failed: {e}")
        }))
        .into_response(),
        Err(e) => Json(serde_json::json!({ "ok": false, "message": e.to_string() })).into_response(),
    }
}

async fn ajax_cancel_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let id = form.get("task_id").map(|s| s.as_str()).unwrap_or("");
    Json(serde_json::json!({ "ok": state.tasks.cancel(id) })).into_response()
}
