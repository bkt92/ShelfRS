use std::collections::HashMap;

use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use sysinfo::System;

use shelf_auth::hash_password;
use shelf_core::{constants, escape::escape_xml};
use shelf_db::CalibreDb;

use crate::auth::{json_error, require_api_user, require_html_user, MaybeConnectInfo};
use crate::state::AppState;
use crate::templates::render_theme_layout;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin/view", get(admin_view))
        .route("/admin/alive", get(admin_alive))
        .route("/admin/config", get(admin_config_form).post(admin_config_save))
        .route("/admin/ajaxconfig", post(admin_config_save))
        .route("/admin/dbconfig", get(admin_dbconfig_form).post(admin_dbconfig_save))
        .route("/admin/usertable", get(admin_user_table))
        .route("/ajax/listusers", get(ajax_list_users))
        .route("/admin/user/new", get(admin_user_new_form).post(admin_user_new_submit))
        .route("/admin/user/{user_id}", get(admin_user_edit_form).post(admin_user_edit_submit))
        .route("/ajax/deleteuser", post(ajax_delete_user))
        .route("/tasks", get(tasks_page))
        .route("/ajax/tasks", get(ajax_tasks))
        .route("/tasks/cancel/{task_id}", post(cancel_task))
        .route("/ajax/emailstat", get(ajax_emailstat))
        .route("/reconnect", get(public_reconnect))
        .route("/admin/reconnect", post(admin_reconnect))
}

#[derive(serde::Deserialize, Default)]
struct SavedQuery {
    saved: Option<String>,
}

fn saved_banner(saved: Option<&str>, msg: &str) -> String {
    if saved == Some("1") {
        format!(
            r#"<div class="alert alert-success alert-dismissible fade show shadow-sm" role="alert"><i class="bi bi-check-circle me-2"></i>{}<button type="button" class="btn-close" data-bs-dismiss="alert" aria-label="Close"></button></div>"#,
            escape_xml(msg)
        )
    } else {
        String::new()
    }
}

fn locale_options(selected: &str) -> String {
    let locales = [
        ("en", "English (en)"),
        ("vi", "Tiếng Việt (vi)"),
        ("de", "Deutsch (de)"),
        ("fr", "Français (fr)"),
        ("es", "Español (es)"),
        ("zh_Hans_CN", "简体中文 (zh_Hans_CN)"),
        ("ja", "日本語 (ja)"),
        ("ru", "Русский (ru)"),
        ("pt_BR", "Português (pt_BR)"),
        ("it", "Italiano (it)"),
    ];
    let mut out = String::new();
    let mut matched = false;
    for (code, label) in locales {
        let sel = if code == selected {
            matched = true;
            " selected"
        } else {
            ""
        };
        out.push_str(&format!(r#"<option value="{code}"{sel}>{label}</option>"#));
    }
    if !matched && !selected.is_empty() {
        let esc = escape_xml(selected);
        out.push_str(&format!(r#"<option value="{esc}" selected>{esc}</option>"#));
    }
    out
}

fn require_admin_html(
    state: &AppState,
    headers: &HeaderMap,
    ci: MaybeConnectInfo,
    next: &str,
) -> Result<shelf_db::User, Response> {
    let user = require_html_user(state, headers, ci.0, next)?;
    if !user.is_admin() {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    Ok(user)
}

fn require_admin_api(
    state: &AppState,
    headers: &HeaderMap,
    ci: MaybeConnectInfo,
) -> Result<shelf_db::User, Response> {
    let user = require_api_user(state, headers, ci.0)?;
    if !user.is_admin() {
        return Err(json_error(StatusCode::FORBIDDEN, "Admin permission required"));
    }
    Ok(user)
}

async fn admin_alive() -> Response {
    Json(serde_json::json!({ "alive": true, "engine": "rust" })).into_response()
}

async fn admin_view(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_admin_html(&state, &headers, ci, "/admin/view") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let stats = state.current_calibre_db().and_then(|db| db.count_stats().ok());
    let users = state.app_db.list_users().unwrap_or_default();
    let mut sys = System::new();
    sys.refresh_memory();
    let mem_mb = sys.used_memory() / (1024 * 1024);

    let mut user_rows = String::new();
    for u in users.iter().take(6) {
        let role_badge = if u.is_admin() {
            r#"<span class="badge bg-warning-subtle text-warning-emphasis">Admin</span>"#
        } else if u.is_anonymous() {
            r#"<span class="badge bg-secondary-subtle text-secondary-emphasis">Guest</span>"#
        } else {
            r#"<span class="badge bg-primary-subtle text-primary-emphasis">User</span>"#
        };
        user_rows.push_str(&format!(
            r#"<tr><td><a href="/admin/user/{}" class="text-decoration-none fw-medium">{}</a></td><td class="text-muted small">{}</td><td>{role_badge}</td></tr>"#,
            u.id,
            escape_xml(&u.name),
            escape_xml(&u.email),
        ));
    }

    let db_status = if cfg.db_configured {
        format!(
            r#"<span class="badge bg-success-subtle text-success-emphasis"><i class="bi bi-check-circle me-1"></i>Connected</span> <span class="text-muted small ms-1">{}</span>"#,
            escape_xml(cfg.config_calibre_dir.as_deref().unwrap_or(""))
        )
    } else {
        r#"<span class="badge bg-danger-subtle text-danger-emphasis"><i class="bi bi-exclamation-triangle me-1"></i>Not Configured</span>"#.to_string()
    };

    let mail_status = if cfg.mail_server_configured() {
        if cfg.mail_server_type == 1 {
            "Gmail OAuth2".to_string()
        } else {
            format!("{}:{}", cfg.mail_server, cfg.mail_port)
        }
    } else {
        "Not configured".to_string()
    };

    let theme_name = if cfg.config_theme == 1 { "caliBlur (Dark)" } else { "Standard (Light)" };

    let body = format!(
        r#"<div class="d-flex justify-content-between align-items-center mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-shield-lock me-2 text-primary"></i>Administration</h2>
  <span class="badge bg-body border text-body">Rust Engine v{}</span>
</div>
<div id="adminActionAlert" class="d-none"></div>
<div class="row g-3 mb-4">
  <div class="col-6 col-lg-3"><div class="card border-0 shadow-sm h-100"><div class="card-body"><div class="text-muted small">Books</div><div class="fs-3 fw-bold">{}</div></div></div></div>
  <div class="col-6 col-lg-3"><div class="card border-0 shadow-sm h-100"><div class="card-body"><div class="text-muted small">Users</div><div class="fs-3 fw-bold">{}</div></div></div></div>
  <div class="col-6 col-lg-3"><div class="card border-0 shadow-sm h-100"><div class="card-body"><div class="text-muted small">Memory Used</div><div class="fs-3 fw-bold">{mem_mb} MB</div></div></div></div>
  <div class="col-6 col-lg-3"><div class="card border-0 shadow-sm h-100"><div class="card-body"><div class="text-muted small">Theme</div><div class="fs-6 fw-bold mt-2">{theme_name}</div></div></div></div>
</div>
<div class="row g-3">
  <div class="col-12 col-lg-6">
    <div class="card border-0 shadow-sm h-100">
      <div class="card-header bg-transparent border-0 pt-3 pb-0"><h3 class="h5 mb-0"><i class="bi bi-people me-2"></i>Users</h3></div>
      <div class="card-body">
        <div class="table-responsive mb-3"><table class="table table-sm table-hover align-middle mb-0">
          <thead><tr><th>Name</th><th>Email</th><th>Role</th></tr></thead>
          <tbody>{user_rows}</tbody>
        </table></div>
        <div class="d-flex gap-2">
          <a class="btn btn-outline-primary btn-sm flex-fill" href="/admin/usertable"><i class="bi bi-pencil-square me-1"></i>Edit Users</a>
          <a class="btn btn-primary btn-sm flex-fill" href="/admin/user/new"><i class="bi bi-person-plus me-1"></i>Add User</a>
        </div>
      </div>
    </div>
  </div>
  <div class="col-12 col-lg-6">
    <div class="card border-0 shadow-sm h-100">
      <div class="card-header bg-transparent border-0 pt-3 pb-0"><h3 class="h5 mb-0"><i class="bi bi-gear me-2"></i>Configuration</h3></div>
      <div class="card-body d-flex flex-column gap-2">
        <div class="small mb-1"><strong>Database:</strong> {db_status}</div>
        <div class="small mb-2"><strong>Mail:</strong> <span class="text-muted">{}</span></div>
        <a class="btn btn-outline-secondary btn-sm text-start" href="/admin/config"><i class="bi bi-sliders me-2"></i>Basic &amp; Feature Configuration</a>
        <a class="btn btn-outline-secondary btn-sm text-start" href="/admin/dbconfig"><i class="bi bi-database me-2"></i>Calibre Database Configuration</a>
        <a class="btn btn-outline-secondary btn-sm text-start" href="/admin/viewconfig"><i class="bi bi-palette me-2"></i>UI &amp; Default User Settings</a>
        <a class="btn btn-outline-secondary btn-sm text-start" href="/admin/mailsettings"><i class="bi bi-envelope me-2"></i>Email Server Settings</a>
        <a class="btn btn-outline-secondary btn-sm text-start" href="/admin/scheduledtasks"><i class="bi bi-clock-history me-2"></i>Scheduled Tasks</a>
      </div>
    </div>
  </div>
  <div class="col-12">
    <div class="card border-0 shadow-sm">
      <div class="card-header bg-transparent border-0 pt-3 pb-0"><h3 class="h5 mb-0"><i class="bi bi-tools me-2"></i>Maintenance &amp; Tools</h3></div>
      <div class="card-body d-flex flex-wrap gap-2">
        <button type="button" class="btn btn-outline-primary btn-sm" onclick="adminPost('/admin/reconnect','Database reconnected.')"><i class="bi bi-arrow-repeat me-1"></i>Reconnect DB</button>
        <button type="button" class="btn btn-outline-secondary btn-sm" onclick="adminPost('/metadata_backup','Metadata OPF backup queued.')"><i class="bi bi-file-earmark-code me-1"></i>Backup Metadata OPF</button>
        <button type="button" class="btn btn-outline-secondary btn-sm" onclick="adminPost('/ajax/updateThumbnails','Thumbnail refresh queued.')"><i class="bi bi-images me-1"></i>Refresh Thumbnails</button>
        <button type="button" class="btn btn-outline-secondary btn-sm" onclick="adminPost('/ajax/fullsync','Kobo full sync triggered for all users.')"><i class="bi bi-phone me-1"></i>Trigger Kobo Full Sync</button>
        <button type="button" class="btn btn-outline-info btn-sm" onclick="checkUpdate()"><i class="bi bi-cloud-arrow-down me-1"></i>Check Updates</button>
        <a class="btn btn-outline-secondary btn-sm" href="/tasks"><i class="bi bi-list-task me-1"></i>Background Tasks</a>
        <a class="btn btn-outline-secondary btn-sm" href="/admin/logfile"><i class="bi bi-journal-text me-1"></i>View Logs</a>
        <a class="btn btn-outline-secondary btn-sm" href="/admin/debug"><i class="bi bi-bug me-1"></i>Debug Info</a>
      </div>
    </div>
  </div>
</div>
<script>
function showAdminAlert(kind, msg){{
  var el=document.getElementById('adminActionAlert');
  el.className='alert alert-'+kind+' alert-dismissible fade show shadow-sm';
  el.innerHTML=msg+'<button type="button" class="btn-close" data-bs-dismiss="alert"></button>';
}}
function adminPost(url, okMsg){{
  fetch(url,{{method:'POST'}}).then(r=>r.json()).then(d=>{{
    if(d.error) showAdminAlert('danger', d.error);
    else showAdminAlert('success', okMsg + (d.task_id?' (Task: '+d.task_id.slice(0,8)+')':''));
  }}).catch(e=>showAdminAlert('danger', 'Request failed: '+e));
}}
function checkUpdate(){{
  fetch('/get_update_status').then(r=>r.json()).then(d=>{{
    if(d.error) showAdminAlert('warning', 'Update check: '+d.error);
    else if(d.update_available) showAdminAlert('info', 'Update available: v'+d.latest_version+' (current v'+d.current_version+')');
    else showAdminAlert('success', 'Up to date (v'+d.current_version+')');
  }}).catch(e=>showAdminAlert('danger', 'Check failed: '+e));
}}
</script>"#,
        constants::STABLE_VERSION,
        stats.map(|s| s.books).unwrap_or(0),
        users.len(),
        escape_xml(&mail_status),
    );
    Html(render_theme_layout(&cfg, "Admin", Some(&user), &shelves, "", &body)).into_response()
}

async fn admin_config_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<SavedQuery>,
) -> Response {
    let user = match require_admin_html(&state, &headers, ci, "/admin/config") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let chk = |b: bool| if b { "checked" } else { "" };
    let sel_i = |cur: i64, val: i64| if cur == val { " selected" } else { "" };
    let banner = saved_banner(q.saved.as_deref(), "Configuration saved successfully.");

    let body = format!(
        r##"{banner}
<div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-sliders me-2 text-primary"></i>Basic &amp; Feature Configuration</h2>
  <a class="btn btn-outline-secondary btn-sm" href="/admin/view"><i class="bi bi-arrow-left me-1"></i>Back to Admin</a>
</div>
<form method="POST" action="/admin/config">
  <div class="accordion shadow-sm" id="configAccordion">
    <div class="accordion-item">
      <h2 class="accordion-header"><button class="accordion-button" type="button" data-bs-toggle="collapse" data-bs-target="#secServer"><i class="bi bi-hdd-network me-2"></i>Server Configuration</button></h2>
      <div id="secServer" class="accordion-collapse collapse show" data-bs-parent="#configAccordion">
        <div class="accordion-body row g-3">
          <div class="col-md-6"><label class="form-label">Library Title</label><input class="form-control" name="config_calibre_web_title" value="{}"></div>
          <div class="col-md-3"><label class="form-label">Server Port</label><input class="form-control" type="number" name="config_port" value="{}"></div>
          <div class="col-md-3"><label class="form-label">External Port</label><input class="form-control" type="number" name="config_external_port" value="{}"></div>
          <div class="col-md-6"><label class="form-label">SSL Certfile (PEM)</label><input class="form-control" name="config_certfile" value="{}" placeholder="/path/to/cert.pem"></div>
          <div class="col-md-6"><label class="form-label">SSL Keyfile (PEM)</label><input class="form-control" name="config_keyfile" value="{}" placeholder="/path/to/key.pem"></div>
          <div class="col-md-8"><label class="form-label">Trusted Hosts</label><input class="form-control" name="config_trustedhosts" value="{}"></div>
          <div class="col-md-4 d-flex align-items-end"><div class="form-check form-switch mb-2"><input class="form-check-input" type="checkbox" name="config_ratelimiter" id="swRL" {}><label class="form-check-label" for="swRL">Enable Rate Limiter</label></div></div>
        </div>
      </div>
    </div>

    <div class="accordion-item">
      <h2 class="accordion-header"><button class="accordion-button collapsed" type="button" data-bs-toggle="collapse" data-bs-target="#secUI"><i class="bi bi-palette me-2"></i>UI &amp; Display Settings</button></h2>
      <div id="secUI" class="accordion-collapse collapse" data-bs-parent="#configAccordion">
        <div class="accordion-body row g-3">
          <div class="col-md-4"><label class="form-label">Theme</label>
            <select class="form-select" name="config_theme">
              <option value="0"{}>Standard (Light)</option>
              <option value="1"{}>caliBlur (Dark)</option>
            </select>
          </div>
          <div class="col-md-4"><label class="form-label">Default Locale</label>
            <select class="form-select" name="config_default_locale">{}</select>
          </div>
          <div class="col-md-4"><label class="form-label">Default Language</label><input class="form-control" name="config_default_language" value="{}"></div>
          <div class="col-md-3"><label class="form-label">Books Per Page</label><input class="form-control" type="number" min="1" max="200" name="config_books_per_page" value="{}"></div>
          <div class="col-md-3"><label class="form-label">Random Books</label><input class="form-control" type="number" min="0" name="config_random_books" value="{}"></div>
          <div class="col-md-3"><label class="form-label">Max Authors on Detail</label><input class="form-control" type="number" min="0" name="config_authors_max" value="{}"></div>
          <div class="col-md-3"><label class="form-label">Read Custom Column ID</label><input class="form-control" type="number" min="0" name="config_read_column" value="{}"></div>
          <div class="col-md-6"><label class="form-label">Title Sort Regex</label><input class="form-control font-monospace" name="config_title_regex" value="{}"></div>
          <div class="col-md-6"><label class="form-label">Restricted Custom Column ID</label><input class="form-control" type="number" min="0" name="config_restricted_column" value="{}"></div>
        </div>
      </div>
    </div>

    <div class="accordion-item">
      <h2 class="accordion-header"><button class="accordion-button collapsed" type="button" data-bs-toggle="collapse" data-bs-target="#secFeatures"><i class="bi bi-toggles me-2"></i>Features, Uploads &amp; Kobo</button></h2>
      <div id="secFeatures" class="accordion-collapse collapse" data-bs-parent="#configAccordion">
        <div class="accordion-body row g-3">
          <div class="col-12 d-flex flex-wrap gap-4">
            <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_anonbrowse" id="swAnon" {}><label class="form-check-label" for="swAnon">Anonymous Browsing</label></div>
            <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_uploading" id="swUp" {}><label class="form-check-label" for="swUp">Enable Uploading</label></div>
            <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_public_reg" id="swReg" {}><label class="form-check-label" for="swReg">Public Registration</label></div>
            <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_remote_login" id="swMagic" {}><label class="form-check-label" for="swMagic">Magic Link Login</label></div>
            <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_kobo_sync" id="swKobo" {}><label class="form-check-label" for="swKobo">Enable Kobo Sync</label></div>
            <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_kobo_proxy" id="swKoboP" {}><label class="form-check-label" for="swKoboP">Proxy Kobo Store API</label></div>
            <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_embed_metadata" id="swEmbed" {}><label class="form-check-label" for="swEmbed">Embed Metadata (calibredb)</label></div>
            <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_unicode_filename" id="swUni" {}><label class="form-check-label" for="swUni">Unicode Filenames</label></div>
            <div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_check_extensions" id="swExt" {}><label class="form-check-label" for="swExt">Check Upload Extensions</label></div>
          </div>
          <div class="col-md-6"><label class="form-label">Allowed Upload Formats</label><input class="form-control font-monospace" name="config_upload_formats" value="{}"></div>
          <div class="col-md-3"><label class="form-label">Kobo Sync Limit</label><input class="form-control" type="number" min="1" name="config_kobo_sync_limit" value="{}"></div>
          <div class="col-md-3"><label class="form-label">Google Books API Key</label><input class="form-control" type="password" name="config_googlebooks_api_key" value="{}"></div>
        </div>
      </div>
    </div>

    <div class="accordion-item">
      <h2 class="accordion-header"><button class="accordion-button collapsed" type="button" data-bs-toggle="collapse" data-bs-target="#secBin"><i class="bi bi-terminal me-2"></i>External Binaries</button></h2>
      <div id="secBin" class="accordion-collapse collapse" data-bs-parent="#configAccordion">
        <div class="accordion-body row g-3">
          <div class="col-md-6"><label class="form-label">Calibre Binaries Directory</label><input class="form-control font-monospace" name="config_binariesdir" value="{}" placeholder="/usr/bin"></div>
          <div class="col-md-6"><label class="form-label">Converter Executable (ebook-convert)</label><input class="form-control font-monospace" name="config_converterpath" value="{}"></div>
          <div class="col-md-6"><label class="form-label">Kepubify Path</label><input class="form-control font-monospace" name="config_kepubifypath" value="{}"></div>
          <div class="col-md-6"><label class="form-label">UnRAR Path</label><input class="form-control font-monospace" name="config_rarfile_location" value="{}"></div>
        </div>
      </div>
    </div>

    <div class="accordion-item">
      <h2 class="accordion-header"><button class="accordion-button collapsed" type="button" data-bs-toggle="collapse" data-bs-target="#secSec"><i class="bi bi-shield-check me-2"></i>Security, Login &amp; Reverse Proxy</button></h2>
      <div id="secSec" class="accordion-collapse collapse" data-bs-parent="#configAccordion">
        <div class="accordion-body row g-3">
          <div class="col-md-4"><label class="form-label">Login Mode</label>
            <select class="form-select" name="config_login_type">
              <option value="0"{}>Standard (Database)</option>
              <option value="1"{}>LDAP</option>
              <option value="2"{}>OAuth2 (GitHub/Google)</option>
            </select>
          </div>
          <div class="col-md-4"><label class="form-label">Min Password Length</label><input class="form-control" type="number" min="4" name="config_password_min_length" value="{}"></div>
          <div class="col-md-4 d-flex align-items-end"><div class="form-check form-switch mb-2"><input class="form-check-input" type="checkbox" name="config_password_policy" id="swPwPol" {}><label class="form-check-label" for="swPwPol">Enforce Password Policy</label></div></div>
          <div class="col-12 d-flex flex-wrap gap-4">
            <div class="form-check"><input class="form-check-input" type="checkbox" name="config_password_number" id="pwN" {}><label class="form-check-label" for="pwN">Require Digit</label></div>
            <div class="form-check"><input class="form-check-input" type="checkbox" name="config_password_lower" id="pwL" {}><label class="form-check-label" for="pwL">Require Lowercase</label></div>
            <div class="form-check"><input class="form-check-input" type="checkbox" name="config_password_upper" id="pwU" {}><label class="form-check-label" for="pwU">Require Uppercase</label></div>
            <div class="form-check"><input class="form-check-input" type="checkbox" name="config_password_special" id="pwS" {}><label class="form-check-label" for="pwS">Require Special Char</label></div>
          </div>
          <hr class="my-2"/>
          <div class="col-12"><div class="form-check form-switch"><input class="form-check-input" type="checkbox" name="config_allow_reverse_proxy_header_login" id="swRP" {}><label class="form-check-label" for="swRP">Allow Reverse Proxy Header Login</label></div></div>
          <div class="col-md-6"><label class="form-label">Proxy Login Header Name</label><input class="form-control" name="config_reverse_proxy_login_header_name" value="{}" placeholder="X-Remote-User"></div>
          <div class="col-md-6"><label class="form-label">Trusted Proxy IPs / CIDRs</label><input class="form-control" name="config_reverse_proxy_trusted_ips" value="{}"></div>
        </div>
      </div>
    </div>

    <div class="accordion-item">
      <h2 class="accordion-header"><button class="accordion-button collapsed" type="button" data-bs-toggle="collapse" data-bs-target="#secLdap"><i class="bi bi-diagram-3 me-2"></i>LDAP Authentication</button></h2>
      <div id="secLdap" class="accordion-collapse collapse" data-bs-parent="#configAccordion">
        <div class="accordion-body row g-3">
          <div class="col-md-6"><label class="form-label">LDAP Server URL</label><input class="form-control" name="config_ldap_provider_url" value="{}"></div>
          <div class="col-md-3"><label class="form-label">Port</label><input class="form-control" type="number" name="config_ldap_port" value="{}"></div>
          <div class="col-md-3"><label class="form-label">Encryption</label>
            <select class="form-select" name="config_ldap_encryption">
              <option value="0"{}>None (Plain)</option>
              <option value="1"{}>LDAPS / TLS</option>
            </select>
          </div>
          <div class="col-md-6"><label class="form-label">Base DN</label><input class="form-control" name="config_ldap_dn" value="{}"></div>
          <div class="col-md-6"><label class="form-label">User Object Filter</label><input class="form-control" name="config_ldap_user_object" value="{}"></div>
          <div class="col-md-6"><label class="form-label">Service Bind DN</label><input class="form-control" name="config_ldap_serv_username" value="{}"></div>
          <div class="col-md-6"><label class="form-label">Service Bind Password (optional)</label><input class="form-control" type="password" name="config_ldap_serv_password"></div>
          <div class="col-md-4"><label class="form-label">Group Name</label><input class="form-control" name="config_ldap_group_name" value="{}"></div>
          <div class="col-md-4"><label class="form-label">Group Members Field</label><input class="form-control" name="config_ldap_group_members_field" value="{}"></div>
          <div class="col-md-4 d-flex align-items-end"><div class="form-check form-switch mb-2"><input class="form-check-input" type="checkbox" name="config_ldap_openldap" id="swOpenLdap" {}><label class="form-check-label" for="swOpenLdap">OpenLDAP Mode</label></div></div>
        </div>
      </div>
    </div>
  </div>
  <div class="d-flex justify-content-end gap-2 mt-3">
    <a class="btn btn-outline-secondary" href="/admin/view">Cancel</a>
    <button class="btn btn-primary" type="submit"><i class="bi bi-save me-1"></i>Save Configuration</button>
  </div>
</form>"##,
        escape_xml(&cfg.config_calibre_web_title),
        cfg.config_port,
        cfg.config_external_port,
        escape_xml(cfg.config_certfile.as_deref().unwrap_or("")),
        escape_xml(cfg.config_keyfile.as_deref().unwrap_or("")),
        escape_xml(&cfg.config_trustedhosts),
        chk(cfg.config_ratelimiter),
        sel_i(cfg.config_theme, 0),
        sel_i(cfg.config_theme, 1),
        locale_options(&cfg.config_default_locale),
        escape_xml(&cfg.config_default_language),
        cfg.config_books_per_page,
        cfg.config_random_books,
        cfg.config_authors_max,
        cfg.config_read_column,
        escape_xml(&cfg.config_title_regex),
        cfg.config_restricted_column,
        chk(cfg.config_anonbrowse == 1),
        chk(cfg.config_uploading == 1),
        chk(cfg.config_public_reg == 1),
        chk(cfg.config_remote_login),
        chk(cfg.config_kobo_sync),
        chk(cfg.config_kobo_proxy),
        chk(cfg.config_embed_metadata),
        chk(cfg.config_unicode_filename),
        chk(cfg.config_check_extensions),
        escape_xml(&cfg.config_upload_formats),
        cfg.config_kobo_sync_limit,
        escape_xml(&cfg.config_googlebooks_api_key),
        escape_xml(cfg.config_binariesdir.as_deref().unwrap_or("")),
        escape_xml(cfg.config_converterpath.as_deref().unwrap_or("")),
        escape_xml(cfg.config_kepubifypath.as_deref().unwrap_or("")),
        escape_xml(cfg.config_rarfile_location.as_deref().unwrap_or("")),
        sel_i(cfg.config_login_type, 0),
        sel_i(cfg.config_login_type, 1),
        sel_i(cfg.config_login_type, 2),
        cfg.config_password_min_length,
        chk(cfg.config_password_policy),
        chk(cfg.config_password_number),
        chk(cfg.config_password_lower),
        chk(cfg.config_password_upper),
        chk(cfg.config_password_special),
        chk(cfg.config_allow_reverse_proxy_header_login),
        escape_xml(cfg.config_reverse_proxy_login_header_name.as_deref().unwrap_or("")),
        escape_xml(&cfg.config_reverse_proxy_trusted_ips),
        escape_xml(&cfg.config_ldap_provider_url),
        cfg.config_ldap_port,
        sel_i(cfg.config_ldap_encryption, 0),
        sel_i(cfg.config_ldap_encryption, 1),
        escape_xml(&cfg.config_ldap_dn),
        escape_xml(&cfg.config_ldap_user_object),
        escape_xml(&cfg.config_ldap_serv_username),
        escape_xml(&cfg.config_ldap_group_name),
        escape_xml(&cfg.config_ldap_group_members_field),
        chk(cfg.config_ldap_openldap),
    );
    Html(render_theme_layout(&cfg, "Configuration", Some(&user), &shelves, "", &body)).into_response()
}

async fn admin_config_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_html(&state, &headers, ci, "/admin/config") {
        return r;
    }
    let mut cfg = state.config.read().clone();
    if let Some(t) = form.get("config_calibre_web_title") { cfg.config_calibre_web_title = t.trim().to_string(); }
    if let Some(v) = form.get("config_port").and_then(|s| s.parse::<u16>().ok()) { cfg.config_port = v; }
    if let Some(v) = form.get("config_external_port").and_then(|s| s.parse::<u16>().ok()) { cfg.config_external_port = v; }
    if let Some(v) = form.get("config_certfile") { cfg.config_certfile = Some(v.trim().to_string()); }
    if let Some(v) = form.get("config_keyfile") { cfg.config_keyfile = Some(v.trim().to_string()); }
    if let Some(v) = form.get("config_trustedhosts") { cfg.config_trustedhosts = v.trim().to_string(); }
    cfg.config_ratelimiter = form.contains_key("config_ratelimiter");

    if let Some(v) = form.get("config_theme").and_then(|s| s.parse::<i64>().ok()) { cfg.config_theme = v; }
    if let Some(v) = form.get("config_default_locale") { cfg.config_default_locale = v.trim().to_string(); }
    if let Some(v) = form.get("config_default_language") { cfg.config_default_language = v.trim().to_string(); }
    if let Some(v) = form.get("config_books_per_page").and_then(|s| s.parse::<i64>().ok()) { cfg.config_books_per_page = v.clamp(1, 200); }
    if let Some(v) = form.get("config_random_books").and_then(|s| s.parse::<i64>().ok()) { cfg.config_random_books = v.max(0); }
    if let Some(v) = form.get("config_authors_max").and_then(|s| s.parse::<i64>().ok()) { cfg.config_authors_max = v.max(0); }
    if let Some(v) = form.get("config_read_column").and_then(|s| s.parse::<i64>().ok()) { cfg.config_read_column = v.max(0); }
    if let Some(v) = form.get("config_restricted_column").and_then(|s| s.parse::<i64>().ok()) { cfg.config_restricted_column = v.max(0); }
    if let Some(v) = form.get("config_title_regex") { cfg.config_title_regex = v.to_string(); }

    cfg.config_anonbrowse = if form.contains_key("config_anonbrowse") { 1 } else { 0 };
    cfg.config_uploading = if form.contains_key("config_uploading") { 1 } else { 0 };
    cfg.config_public_reg = if form.contains_key("config_public_reg") { 1 } else { 0 };
    cfg.config_remote_login = form.contains_key("config_remote_login");
    cfg.config_kobo_sync = form.contains_key("config_kobo_sync");
    cfg.config_kobo_proxy = form.contains_key("config_kobo_proxy");
    cfg.config_embed_metadata = form.contains_key("config_embed_metadata");
    cfg.config_unicode_filename = form.contains_key("config_unicode_filename");
    cfg.config_check_extensions = form.contains_key("config_check_extensions");
    if let Some(v) = form.get("config_upload_formats") { cfg.config_upload_formats = v.trim().to_string(); }
    if let Some(v) = form.get("config_kobo_sync_limit").and_then(|s| s.parse::<i64>().ok()) { cfg.config_kobo_sync_limit = v.max(1); }
    if let Some(v) = form.get("config_googlebooks_api_key") { cfg.config_googlebooks_api_key = v.trim().to_string(); }

    if let Some(v) = form.get("config_binariesdir") { cfg.config_binariesdir = Some(v.trim().to_string()); }
    if let Some(v) = form.get("config_converterpath") { cfg.config_converterpath = Some(v.trim().to_string()); }
    if let Some(v) = form.get("config_kepubifypath") { cfg.config_kepubifypath = Some(v.trim().to_string()); }
    if let Some(v) = form.get("config_rarfile_location") { cfg.config_rarfile_location = Some(v.trim().to_string()); }

    if let Some(v) = form.get("config_login_type").and_then(|s| s.parse::<i64>().ok()) { cfg.config_login_type = v; }
    if let Some(v) = form.get("config_password_min_length").and_then(|s| s.parse::<usize>().ok()) { cfg.config_password_min_length = v.max(4); }
    cfg.config_password_policy = form.contains_key("config_password_policy");
    cfg.config_password_number = form.contains_key("config_password_number");
    cfg.config_password_lower = form.contains_key("config_password_lower");
    cfg.config_password_upper = form.contains_key("config_password_upper");
    cfg.config_password_special = form.contains_key("config_password_special");
    cfg.config_allow_reverse_proxy_header_login = form.contains_key("config_allow_reverse_proxy_header_login");
    if let Some(v) = form.get("config_reverse_proxy_login_header_name") { cfg.config_reverse_proxy_login_header_name = Some(v.trim().to_string()); }
    if let Some(v) = form.get("config_reverse_proxy_trusted_ips") { cfg.config_reverse_proxy_trusted_ips = v.trim().to_string(); }

    if let Some(v) = form.get("config_ldap_provider_url") { cfg.config_ldap_provider_url = v.trim().to_string(); }
    if let Some(v) = form.get("config_ldap_port").and_then(|s| s.parse::<u16>().ok()) { cfg.config_ldap_port = v; }
    if let Some(v) = form.get("config_ldap_encryption").and_then(|s| s.parse::<i64>().ok()) { cfg.config_ldap_encryption = v; }
    if let Some(v) = form.get("config_ldap_dn") { cfg.config_ldap_dn = v.trim().to_string(); }
    if let Some(v) = form.get("config_ldap_user_object") { cfg.config_ldap_user_object = v.trim().to_string(); }
    if let Some(v) = form.get("config_ldap_serv_username") { cfg.config_ldap_serv_username = v.trim().to_string(); }
    if let Some(pw) = form.get("config_ldap_serv_password").filter(|s| !s.is_empty()) {
        if let Ok(enc) = state.fernet.encrypt(pw.as_bytes()) {
            cfg.config_ldap_serv_password_e = Some(enc);
        }
    }
    if let Some(v) = form.get("config_ldap_group_name") { cfg.config_ldap_group_name = v.trim().to_string(); }
    if let Some(v) = form.get("config_ldap_group_members_field") { cfg.config_ldap_group_members_field = v.trim().to_string(); }
    cfg.config_ldap_openldap = form.contains_key("config_ldap_openldap");

    let _ = state.app_db.save_config(&cfg);
    *state.config.write() = cfg;
    Redirect::to("/admin/config?saved=1").into_response()
}

async fn admin_dbconfig_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Query(q): Query<SavedQuery>,
) -> Response {
    let user = match require_admin_html(&state, &headers, ci, "/admin/dbconfig") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let dir = cfg.config_calibre_dir.as_deref().unwrap_or("");
    let split_dir = cfg.config_calibre_split_dir.as_deref().unwrap_or("");
    let book_count = state.current_calibre_db().and_then(|db| db.count_stats().ok()).map(|s| s.books).unwrap_or(0);
    let banner = saved_banner(q.saved.as_deref(), "Database configuration updated & reconnected.");
    let status_badge = if cfg.db_configured {
        format!(r#"<span class="badge bg-success-subtle text-success-emphasis">Connected ({book_count} books)</span>"#)
    } else {
        r#"<span class="badge bg-danger-subtle text-danger-emphasis">Not Connected</span>"#.to_string()
    };

    let body = format!(
        r#"{banner}
<div class="d-flex justify-content-between align-items-center mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-database me-2 text-primary"></i>Database Configuration</h2>
  <a class="btn btn-outline-secondary btn-sm" href="/admin/view"><i class="bi bi-arrow-left me-1"></i>Back to Admin</a>
</div>
<div class="card border-0 shadow-sm"><div class="card-body">
  <div class="mb-3">Status: {status_badge}</div>
  <form method="POST" action="/admin/dbconfig" class="row g-3">
    <div class="col-12"><label class="form-label">Calibre Database Directory (contains <code>metadata.db</code>)</label>
      <input class="form-control font-monospace" name="config_calibre_dir" value="{}" required>
    </div>
    <div class="col-12"><div class="form-check form-switch">
      <input class="form-check-input" type="checkbox" name="config_calibre_split" id="swSplit" {}>
      <label class="form-check-label" for="swSplit">Split Library (store book files separately from metadata.db)</label>
    </div></div>
    <div class="col-12"><label class="form-label">Split Books Directory (optional)</label>
      <input class="form-control font-monospace" name="config_calibre_split_dir" value="{}">
    </div>
    <div class="col-12 d-flex gap-2">
      <button class="btn btn-primary" type="submit"><i class="bi bi-save me-1"></i>Save &amp; Connect</button>
    </div>
  </form>
</div></div>"#,
        escape_xml(dir),
        if cfg.config_calibre_split { "checked" } else { "" },
        escape_xml(split_dir),
    );
    Html(render_theme_layout(&cfg, "DB Config", Some(&user), &shelves, "", &body)).into_response()
}

async fn admin_dbconfig_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_html(&state, &headers, ci, "/admin/dbconfig") {
        return r;
    }
    let Some(dir) = form.get("config_calibre_dir").map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return json_error(StatusCode::BAD_REQUEST, "Missing database directory");
    };
    let is_split = form.contains_key("config_calibre_split");
    let split_dir = form
        .get("config_calibre_split_dir")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let db = match (is_split, split_dir.as_deref()) {
        (true, Some(bd)) => CalibreDb::open_split(dir, bd),
        _ => CalibreDb::open(dir),
    };
    let db = match db {
        Ok(d) => d,
        Err(e) => return json_error(StatusCode::BAD_REQUEST, e.to_string()),
    };
    let uuid = db.library_uuid().ok().flatten();
    *state.calibre_db.write() = Some(db);
    {
        let mut cfg = state.config.write();
        cfg.config_calibre_dir = Some(dir.to_string());
        cfg.config_calibre_uuid = uuid;
        cfg.config_calibre_split = is_split;
        cfg.config_calibre_split_dir = split_dir;
        cfg.refresh_db_configured();
        let _ = state.app_db.save_config(&cfg);
    }
    Redirect::to("/admin/dbconfig?saved=1").into_response()
}

async fn admin_user_table(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
) -> Response {
    let user = match require_admin_html(&state, &headers, ci, "/admin/usertable") {
        Ok(u) => u,
        Err(r) => return r,
    };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let users = state.app_db.list_users().unwrap_or_default();
    let mut rows = String::new();
    for u in users {
        let mut badges = Vec::new();
        if u.is_admin() { badges.push(r#"<span class="badge bg-warning-subtle text-warning-emphasis">Admin</span>"#); }
        if u.can_download() { badges.push(r#"<span class="badge bg-info-subtle text-info-emphasis">Download</span>"#); }
        if u.can_upload() { badges.push(r#"<span class="badge bg-success-subtle text-success-emphasis">Upload</span>"#); }
        if u.can_edit() { badges.push(r#"<span class="badge bg-primary-subtle text-primary-emphasis">Edit</span>"#); }
        if u.is_anonymous() { badges.push(r#"<span class="badge bg-secondary-subtle text-secondary-emphasis">Guest</span>"#); }
        rows.push_str(&format!(
            r#"<tr><td><a href="/admin/user/{}" class="fw-medium text-decoration-none">{}</a></td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            u.id,
            escape_xml(&u.name),
            escape_xml(&u.email),
            escape_xml(&u.locale),
            badges.join(" ")
        ));
    }
    let body = format!(
        r#"<div class="d-flex justify-content-between align-items-center mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-people me-2 text-primary"></i>Users</h2>
  <div class="d-flex gap-2">
    <a class="btn btn-outline-secondary btn-sm" href="/admin/view"><i class="bi bi-arrow-left me-1"></i>Back</a>
    <a class="btn btn-primary btn-sm" href="/admin/user/new"><i class="bi bi-person-plus me-1"></i>New User</a>
  </div>
</div>
<div class="card border-0 shadow-sm"><div class="table-responsive"><table class="table table-hover align-middle mb-0">
<thead><tr><th>Name</th><th>Email</th><th>Locale</th><th>Permissions</th></tr></thead>
<tbody>{rows}</tbody></table></div></div>"#
    );
    Html(render_theme_layout(&cfg, "Users", Some(&user), &shelves, "", &body)).into_response()
}

async fn ajax_list_users(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let users = state.app_db.list_users().unwrap_or_default();
    Json(serde_json::json!({ "total": users.len(), "rows": users })).into_response()
}

async fn admin_user_new_form(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    let user = match require_admin_html(&state, &headers, ci, "/admin/user/new") { Ok(u) => u, Err(r) => return r };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let body = format!(
        r#"<div class="d-flex justify-content-between align-items-center mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-person-plus me-2 text-primary"></i>New User</h2>
  <a class="btn btn-outline-secondary btn-sm" href="/admin/usertable"><i class="bi bi-arrow-left me-1"></i>Back</a>
</div>
<div class="card border-0 shadow-sm"><div class="card-body">
<form method="POST" action="/admin/user/new" class="row g-3">
  <div class="col-md-4"><label class="form-label">Username</label><input class="form-control" name="name" required></div>
  <div class="col-md-4"><label class="form-label">Email</label><input class="form-control" type="email" name="email" required></div>
  <div class="col-md-4"><label class="form-label">Password</label><input class="form-control" type="password" name="password" required></div>
  <div class="col-md-4"><label class="form-label">Locale</label><select class="form-select" name="locale">{}</select></div>
  <div class="col-12"><label class="form-label d-block">Permissions</label><div class="d-flex flex-wrap gap-3">
    <div class="form-check"><input class="form-check-input" type="checkbox" name="admin_role" id="nrAdmin"><label class="form-check-label" for="nrAdmin">Admin</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="download_role" id="nrDl" checked><label class="form-check-label" for="nrDl">Download</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="upload_role" id="nrUp"><label class="form-check-label" for="nrUp">Upload</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="edit_role" id="nrEdit"><label class="form-check-label" for="nrEdit">Edit</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="delete_role" id="nrDel"><label class="form-check-label" for="nrDel">Delete Books</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="viewer_role" id="nrView" checked><label class="form-check-label" for="nrView">Viewer</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="passwd_role" id="nrPw" checked><label class="form-check-label" for="nrPw">Change Password</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="edit_shelf_role" id="nrSh" checked><label class="form-check-label" for="nrSh">Edit Shelves</label></div>
  </div></div>
  <div class="col-12"><button class="btn btn-primary" type="submit"><i class="bi bi-check-lg me-1"></i>Create User</button></div>
</form></div></div>"#,
        locale_options(&cfg.config_default_locale),
    );
    Html(render_theme_layout(&cfg, "New User", Some(&user), &shelves, "", &body)).into_response()
}

async fn admin_user_new_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_html(&state, &headers, ci, "/admin/user/new") { return r; }
    let name = form.get("name").map(|s| s.trim()).unwrap_or("");
    let email = form.get("email").map(|s| s.trim()).unwrap_or("");
    let password = form.get("password").map(|s| s.as_str()).unwrap_or("");
    if name.is_empty() || password.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Username and password required");
    }
    let keys: Vec<String> = form.keys().cloned().collect();
    let role = constants::selected_roles(&keys);
    let Ok(hash) = hash_password(password) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let cfg = state.config.read().clone();
    let locale = form.get("locale").map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or(&cfg.config_default_locale);
    let _ = state.app_db.create_user(name, email, &hash, role, locale, &cfg.config_default_language, cfg.config_default_show);
    Redirect::to("/admin/usertable").into_response()
}

async fn admin_user_edit_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(user_id): Path<i64>,
) -> Response {
    let admin = match require_admin_html(&state, &headers, ci, &format!("/admin/user/{user_id}")) { Ok(u) => u, Err(r) => return r };
    let Some(target) = state.app_db.find_user_by_id(user_id).ok().flatten() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let shelves = state.app_db.list_shelves_for_user(admin.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let rchk = |flag: i64| if constants::has_flag(target.role, flag) { "checked" } else { "" };
    let del_btn = if target.id != admin.id && !target.is_anonymous() {
        format!(
            r#"<button type="button" class="btn btn-outline-danger ms-auto" onclick="if(confirm('Delete user?'))fetch('/ajax/deleteuser',{{method:'POST',headers:{{'Content-Type':'application/x-www-form-urlencoded'}},body:'userid={user_id}'}}).then(()=>location='/admin/usertable')"><i class="bi bi-trash me-1"></i>Delete User</button>"#
        )
    } else {
        String::new()
    };

    let body = format!(
        r#"<div class="d-flex justify-content-between align-items-center mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-person-gear me-2 text-primary"></i>Edit User: {}</h2>
  <a class="btn btn-outline-secondary btn-sm" href="/admin/usertable"><i class="bi bi-arrow-left me-1"></i>Back</a>
</div>
<div class="card border-0 shadow-sm"><div class="card-body">
<form method="POST" action="/admin/user/{user_id}" class="row g-3">
  <div class="col-md-4"><label class="form-label">Email</label><input class="form-control" name="email" value="{}"></div>
  <div class="col-md-4"><label class="form-label">Kindle / eReader Mail</label><input class="form-control" name="kindle_mail" value="{}"></div>
  <div class="col-md-4"><label class="form-label">New Password (optional)</label><input class="form-control" type="password" name="password"></div>
  <div class="col-md-4"><label class="form-label">Locale</label><select class="form-select" name="locale">{}</select></div>
  <div class="col-md-4"><label class="form-label">Default Language</label><input class="form-control" name="default_language" value="{}"></div>
  <div class="col-md-6"><label class="form-label">Allowed Tags (comma-separated)</label><input class="form-control" name="allowed_tags" value="{}"></div>
  <div class="col-md-6"><label class="form-label">Denied Tags (comma-separated)</label><input class="form-control" name="denied_tags" value="{}"></div>
  <div class="col-12"><label class="form-label d-block">Permissions</label><div class="d-flex flex-wrap gap-3">
    <div class="form-check"><input class="form-check-input" type="checkbox" name="admin_role" id="erAdmin" {}><label class="form-check-label" for="erAdmin">Admin</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="download_role" id="erDl" {}><label class="form-check-label" for="erDl">Download</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="upload_role" id="erUp" {}><label class="form-check-label" for="erUp">Upload</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="edit_role" id="erEdit" {}><label class="form-check-label" for="erEdit">Edit</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="delete_role" id="erDel" {}><label class="form-check-label" for="erDel">Delete Books</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="viewer_role" id="erView" {}><label class="form-check-label" for="erView">Viewer</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="passwd_role" id="erPw" {}><label class="form-check-label" for="erPw">Change Password</label></div>
    <div class="form-check"><input class="form-check-input" type="checkbox" name="edit_shelf_role" id="erSh" {}><label class="form-check-label" for="erSh">Edit Shelves</label></div>
  </div></div>
  <div class="col-12 d-flex gap-2"><button class="btn btn-primary" type="submit"><i class="bi bi-save me-1"></i>Save User</button>{del_btn}</div>
</form></div></div>"#,
        escape_xml(&target.name),
        escape_xml(&target.email),
        escape_xml(&target.kindle_mail),
        locale_options(&target.locale),
        escape_xml(&target.default_language),
        escape_xml(&target.allowed_tags),
        escape_xml(&target.denied_tags),
        rchk(constants::ROLE_ADMIN),
        rchk(constants::ROLE_DOWNLOAD),
        rchk(constants::ROLE_UPLOAD),
        rchk(constants::ROLE_EDIT),
        rchk(constants::ROLE_DELETE_BOOKS),
        rchk(constants::ROLE_VIEWER),
        rchk(constants::ROLE_PASSWD),
        rchk(constants::ROLE_EDIT_SHELFS),
    );
    Html(render_theme_layout(&cfg, "Edit User", Some(&admin), &shelves, "", &body)).into_response()
}

async fn admin_user_edit_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(user_id): Path<i64>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = require_admin_html(&state, &headers, ci, &format!("/admin/user/{user_id}")) { return r; }
    let Some(target) = state.app_db.find_user_by_id(user_id).ok().flatten() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let email = form.get("email").map(|s| s.trim()).unwrap_or(&target.email);
    let kindle_mail = form.get("kindle_mail").map(|s| s.trim()).unwrap_or(&target.kindle_mail);
    let locale = form.get("locale").map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or(&target.locale);
    let default_lang = form.get("default_language").map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or(&target.default_language);
    let allowed = form.get("allowed_tags").map(|s| s.trim()).unwrap_or(&target.allowed_tags);
    let denied = form.get("denied_tags").map(|s| s.trim()).unwrap_or(&target.denied_tags);
    let role = if let Some(explicit) = form.get("role").and_then(|s| s.parse::<i64>().ok()) {
        explicit
    } else {
        let keys: Vec<String> = form.keys().cloned().collect();
        let mut r = constants::selected_roles(&keys);
        if target.is_anonymous() {
            r |= constants::ROLE_ANONYMOUS;
        }
        r
    };
    let pw_hash = form.get("password").filter(|s| !s.is_empty()).and_then(|p| hash_password(p).ok());
    let _ = state.app_db.update_user_admin(
        user_id, email, role, kindle_mail, locale, default_lang, target.sidebar_view, denied, allowed, pw_hash.as_deref(),
    );
    Redirect::to("/admin/usertable").into_response()
}

async fn ajax_delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let admin = match require_admin_api(&state, &headers, ci) { Ok(u) => u, Err(r) => return r };
    let Some(uid) = form.get("userid").and_then(|s| s.parse::<i64>().ok()) else {
        return json_error(StatusCode::BAD_REQUEST, "Missing userid");
    };
    if uid == admin.id {
        return json_error(StatusCode::BAD_REQUEST, "Cannot delete current admin user");
    }
    let _ = state.app_db.delete_user(uid);
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn tasks_page(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    let user = match require_html_user(&state, &headers, ci.0, "/tasks") { Ok(u) => u, Err(r) => return r };
    let shelves = state.app_db.list_shelves_for_user(user.id).unwrap_or_default();
    let cfg = state.config.read().clone();
    let list = state.tasks.list();
    let mut rows = String::new();
    for t in &list {
        let badge = match t.status.as_str() {
            "Finished" => "bg-success-subtle text-success-emphasis",
            "Running" => "bg-primary-subtle text-primary-emphasis",
            "Failed" | "Cancelled" => "bg-danger-subtle text-danger-emphasis",
            _ => "bg-secondary-subtle text-secondary-emphasis",
        };
        rows.push_str(&format!(
            r#"<tr><td class="fw-medium">{}</td><td>{}</td><td><span class="badge {badge}">{}</span></td><td><div class="progress" style="height:16px;min-width:90px;"><div class="progress-bar" style="width:{}%">{}%</div></div></td><td class="small text-muted">{}</td></tr>"#,
            escape_xml(&t.name),
            escape_xml(&t.user),
            t.status.as_str(),
            t.progress,
            t.progress,
            escape_xml(&t.message)
        ));
    }
    if rows.is_empty() {
        rows.push_str(r#"<tr><td colspan="5" class="text-center text-muted py-4">No background tasks yet.</td></tr>"#);
    }
    let body = format!(
        r#"<div class="d-flex justify-content-between align-items-center mb-3">
  <h2 class="h4 mb-0"><i class="bi bi-list-task me-2 text-primary"></i>Background Tasks</h2>
  <button type="button" class="btn btn-outline-secondary btn-sm" onclick="location.reload()"><i class="bi bi-arrow-clockwise me-1"></i>Refresh</button>
</div>
<div class="card border-0 shadow-sm"><div class="table-responsive"><table class="table table-hover align-middle mb-0">
<thead><tr><th>Task</th><th>User</th><th>Status</th><th>Progress</th><th>Message</th></tr></thead>
<tbody>{rows}</tbody></table></div></div>"#
    );
    Html(render_theme_layout(&cfg, "Tasks", Some(&user), &shelves, "", &body)).into_response()
}

async fn ajax_tasks(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    Json(state.tasks.list()).into_response()
}

async fn cancel_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    ci: MaybeConnectInfo,
    Path(task_id): Path<String>,
) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    let ok = state.tasks.cancel(&task_id);
    Json(serde_json::json!({ "ok": ok })).into_response()
}

async fn ajax_emailstat(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_api_user(&state, &headers, ci.0) { return r; }
    Json(state.tasks.list()).into_response()
}

fn do_reconnect(state: &AppState) -> Result<(), String> {
    let cfg = state.config.read().clone();
    let dir = cfg.config_calibre_dir.unwrap_or_default();
    if dir.is_empty() {
        return Err("Calibre directory not configured".into());
    }
    let db = if cfg.config_calibre_split {
        if let Some(ref bd) = cfg.config_calibre_split_dir {
            CalibreDb::open_split(&dir, bd)
        } else {
            CalibreDb::open(&dir)
        }
    } else {
        CalibreDb::open(&dir)
    }
    .map_err(|e| e.to_string())?;
    *state.calibre_db.write() = Some(db);
    Ok(())
}

async fn public_reconnect(State(state): State<AppState>) -> Response {
    if !state.reconnect_enabled {
        return StatusCode::NOT_FOUND.into_response();
    }
    match do_reconnect(&state) {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn admin_reconnect(State(state): State<AppState>, headers: HeaderMap, ci: MaybeConnectInfo) -> Response {
    if let Err(r) = require_admin_api(&state, &headers, ci) { return r; }
    match do_reconnect(&state) {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}
