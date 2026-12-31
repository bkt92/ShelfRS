use std::path::Path;

use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use shelf_core::{constants, AppConfig, CwError, CwResult};

use crate::models::{RemoteAuthToken, Shelf, User};
use crate::sqlite::{Connection, SqlValue};

/// Manages Calibre-Web's `app.db` (users, settings, sessions, shelves, kobo sync).
#[derive(Clone)]
pub struct AppDb {
    conn: Connection,
}

const APP_DB_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS user (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name VARCHAR(64) UNIQUE,
    email VARCHAR(120) UNIQUE DEFAULT '',
    role SMALLINT DEFAULT 0,
    password VARCHAR,
    kindle_mail VARCHAR(120) DEFAULT '',
    locale VARCHAR(2) DEFAULT 'en',
    sidebar_view INTEGER DEFAULT 1,
    default_language VARCHAR(3) DEFAULT 'all',
    denied_tags VARCHAR DEFAULT '',
    allowed_tags VARCHAR DEFAULT '',
    denied_column_value VARCHAR DEFAULT '',
    allowed_column_value VARCHAR DEFAULT '',
    view_settings JSON DEFAULT '{}',
    kobo_only_shelves_sync INTEGER DEFAULT 0,
    is_child BOOLEAN DEFAULT 0,
    check_uploads BOOLEAN DEFAULT 1
);

CREATE TABLE IF NOT EXISTS oauthProvider (
    id INTEGER PRIMARY KEY,
    provider_name VARCHAR,
    oauth_client_id VARCHAR,
    oauth_client_secret VARCHAR,
    active BOOLEAN
);

CREATE TABLE IF NOT EXISTS user_session (
    id INTEGER PRIMARY KEY,
    user_id INTEGER REFERENCES user(id),
    session_key VARCHAR DEFAULT '',
    random VARCHAR DEFAULT '',
    expiry INTEGER
);

CREATE TABLE IF NOT EXISTS shelf (
    id INTEGER PRIMARY KEY,
    uuid VARCHAR,
    name VARCHAR,
    is_public INTEGER DEFAULT 0,
    user_id INTEGER REFERENCES user(id),
    kobo_sync BOOLEAN DEFAULT 0,
    created DATETIME,
    last_modified DATETIME
);

CREATE TABLE IF NOT EXISTS book_shelf_link (
    id INTEGER PRIMARY KEY,
    book_id INTEGER,
    "order" INTEGER,
    shelf INTEGER REFERENCES shelf(id),
    date_added DATETIME
);

CREATE TABLE IF NOT EXISTS shelf_archive (
    id INTEGER PRIMARY KEY,
    uuid VARCHAR,
    user_id INTEGER REFERENCES user(id),
    last_modified DATETIME
);

CREATE TABLE IF NOT EXISTS book_read_link (
    id INTEGER PRIMARY KEY,
    book_id INTEGER,
    user_id INTEGER REFERENCES user(id),
    read_status INTEGER NOT NULL DEFAULT 0,
    last_modified DATETIME,
    last_time_started_reading DATETIME,
    times_started_reading INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS bookmark (
    id INTEGER PRIMARY KEY,
    user_id INTEGER REFERENCES user(id),
    book_id INTEGER,
    format VARCHAR COLLATE NOCASE,
    bookmark_key VARCHAR
);

CREATE TABLE IF NOT EXISTS archived_book (
    id INTEGER PRIMARY KEY,
    user_id INTEGER REFERENCES user(id),
    book_id INTEGER,
    is_archived BOOLEAN,
    last_modified DATETIME
);

CREATE TABLE IF NOT EXISTS kobo_synced_books (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER REFERENCES user(id),
    book_id INTEGER
);

CREATE TABLE IF NOT EXISTS kobo_reading_state (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER REFERENCES user(id),
    book_id INTEGER,
    last_modified DATETIME,
    priority_timestamp DATETIME
);

CREATE TABLE IF NOT EXISTS kobo_bookmark (
    id INTEGER PRIMARY KEY,
    kobo_reading_state_id INTEGER REFERENCES kobo_reading_state(id),
    last_modified DATETIME,
    location_source VARCHAR,
    location_type VARCHAR,
    location_value VARCHAR,
    progress_percent FLOAT,
    content_source_progress_percent FLOAT
);

CREATE TABLE IF NOT EXISTS kobo_statistics (
    id INTEGER PRIMARY KEY,
    kobo_reading_state_id INTEGER REFERENCES kobo_reading_state(id),
    last_modified DATETIME,
    remaining_time_minutes INTEGER,
    spent_reading_minutes INTEGER
);

CREATE TABLE IF NOT EXISTS downloads (
    id INTEGER PRIMARY KEY,
    book_id INTEGER,
    user_id INTEGER REFERENCES user(id)
);

CREATE TABLE IF NOT EXISTS registration (
    id INTEGER PRIMARY KEY,
    domain VARCHAR,
    allow INTEGER
);

CREATE TABLE IF NOT EXISTS remote_auth_token (
    id INTEGER PRIMARY KEY,
    auth_token VARCHAR UNIQUE,
    user_id INTEGER REFERENCES user(id),
    verified BOOLEAN DEFAULT 0,
    expiration DATETIME,
    token_type INTEGER DEFAULT 0,
    request_ip VARCHAR,
    request_user_agent VARCHAR
);

CREATE TABLE IF NOT EXISTS thumbnail (
    id INTEGER PRIMARY KEY,
    entity_id INTEGER,
    uuid VARCHAR UNIQUE,
    format VARCHAR DEFAULT 'jpeg',
    type SMALLINT DEFAULT 1,
    resolution SMALLINT DEFAULT 1,
    filename VARCHAR,
    generated_at DATETIME,
    expiration DATETIME
);

CREATE TABLE IF NOT EXISTS flask_settings (
    id INTEGER PRIMARY KEY,
    flask_session_key BLOB
);

CREATE TABLE IF NOT EXISTS settings (
    id INTEGER PRIMARY KEY,
    mail_server VARCHAR DEFAULT 'mail.example.org',
    mail_port INTEGER DEFAULT 25,
    mail_use_ssl SMALLINT DEFAULT 0,
    mail_login VARCHAR DEFAULT 'mail@example.com',
    mail_password_e VARCHAR,
    mail_password VARCHAR,
    mail_from VARCHAR DEFAULT 'automailer <mail@example.com>',
    mail_size INTEGER DEFAULT 26214400,
    mail_server_type SMALLINT DEFAULT 0,
    mail_gmail_token JSON DEFAULT '{}',
    config_calibre_dir VARCHAR,
    config_calibre_uuid VARCHAR,
    config_calibre_split BOOLEAN DEFAULT 0,
    config_calibre_split_dir VARCHAR,
    config_port INTEGER DEFAULT 8083,
    config_external_port INTEGER DEFAULT 8083,
    config_kobo_sync_limit INTEGER DEFAULT 100,
    config_certfile VARCHAR,
    config_keyfile VARCHAR,
    config_trustedhosts VARCHAR DEFAULT '',
    config_calibre_web_title VARCHAR DEFAULT 'ShelfRS',
    config_books_per_page INTEGER DEFAULT 60,
    config_random_books INTEGER DEFAULT 4,
    config_authors_max INTEGER DEFAULT 0,
    config_read_column INTEGER DEFAULT 0,
    config_title_regex VARCHAR,
    config_theme INTEGER DEFAULT 0,
    config_log_level SMALLINT DEFAULT 20,
    config_logfile VARCHAR DEFAULT 'calibre-web.log',
    config_access_log SMALLINT DEFAULT 0,
    config_access_logfile VARCHAR DEFAULT 'access.log',
    config_uploading SMALLINT DEFAULT 0,
    config_anonbrowse SMALLINT DEFAULT 0,
    config_public_reg SMALLINT DEFAULT 0,
    config_remote_login BOOLEAN DEFAULT 0,
    config_kobo_sync BOOLEAN DEFAULT 0,
    config_default_role SMALLINT DEFAULT 0,
    config_default_show SMALLINT DEFAULT 262143,
    config_default_language VARCHAR(3) DEFAULT 'all',
    config_default_locale VARCHAR(2) DEFAULT 'en',
    config_columns_to_ignore VARCHAR,
    config_denied_tags VARCHAR DEFAULT '',
    config_allowed_tags VARCHAR DEFAULT '',
    config_restricted_column SMALLINT DEFAULT 0,
    config_denied_column_value VARCHAR DEFAULT '',
    config_allowed_column_value VARCHAR DEFAULT '',
    config_use_google_drive BOOLEAN DEFAULT 0,
    config_google_drive_folder VARCHAR,
    config_google_drive_watch_changes_response JSON DEFAULT '{}',
    config_use_goodreads BOOLEAN DEFAULT 0,
    config_goodreads_api_key VARCHAR,
    config_googlebooks_api_key VARCHAR DEFAULT '',
    config_register_email BOOLEAN DEFAULT 0,
    config_login_type INTEGER DEFAULT 0,
    config_kobo_proxy BOOLEAN DEFAULT 0,
    config_kepubifypath VARCHAR,
    config_converterpath VARCHAR,
    config_binariesdir VARCHAR,
    config_calibre VARCHAR,
    config_rarfile_location VARCHAR,
    config_upload_formats VARCHAR,
    config_unicode_filename BOOLEAN DEFAULT 0,
    config_embed_metadata BOOLEAN DEFAULT 1,
    config_updatechannel INTEGER DEFAULT 0,
    config_reverse_proxy_login_header_name VARCHAR,
    config_reverse_proxy_use_shared_secret BOOLEAN DEFAULT 0,
    config_reverse_proxy_login_secret_header_name VARCHAR DEFAULT '',
    config_reverse_proxy_login_header_secret_e VARCHAR DEFAULT '',
    config_reverse_proxy_trusted_ips VARCHAR DEFAULT '127.0.0.1,::1',
    config_allow_reverse_proxy_header_login BOOLEAN DEFAULT 0,
    config_ldap_provider_url VARCHAR DEFAULT 'example.org',
    config_ldap_port SMALLINT DEFAULT 389,
    config_ldap_authentication SMALLINT DEFAULT 0,
    config_ldap_serv_username VARCHAR DEFAULT 'cn=admin,dc=example,dc=org',
    config_ldap_serv_password_e VARCHAR,
    config_ldap_serv_password VARCHAR,
    config_ldap_encryption SMALLINT DEFAULT 0,
    config_ldap_cacert_path VARCHAR DEFAULT '',
    config_ldap_cert_path VARCHAR DEFAULT '',
    config_ldap_key_path VARCHAR DEFAULT '',
    config_ldap_dn VARCHAR DEFAULT 'dc=example,dc=org',
    config_ldap_user_object VARCHAR DEFAULT 'uid=%s',
    config_ldap_member_user_object VARCHAR DEFAULT '',
    config_ldap_openldap BOOLEAN DEFAULT 1,
    config_ldap_group_object_filter VARCHAR DEFAULT '(&(objectclass=posixGroup)(cn=%s))',
    config_ldap_group_members_field VARCHAR DEFAULT 'memberUid',
    config_ldap_group_name VARCHAR DEFAULT 'calibreweb',
    schedule_start_time INTEGER DEFAULT 4,
    schedule_duration INTEGER DEFAULT 10,
    schedule_generate_book_covers BOOLEAN DEFAULT 0,
    schedule_generate_series_covers BOOLEAN DEFAULT 0,
    schedule_reconnect BOOLEAN DEFAULT 0,
    schedule_metadata_backup BOOLEAN DEFAULT 0,
    config_password_policy BOOLEAN DEFAULT 1,
    config_password_min_length INTEGER DEFAULT 8,
    config_password_number BOOLEAN DEFAULT 1,
    config_password_lower BOOLEAN DEFAULT 1,
    config_password_upper BOOLEAN DEFAULT 1,
    config_password_character BOOLEAN DEFAULT 1,
    config_password_special BOOLEAN DEFAULT 1,
    config_session INTEGER DEFAULT 1,
    config_ratelimiter BOOLEAN DEFAULT 1,
    config_limiter_uri VARCHAR DEFAULT '',
    config_limiter_options VARCHAR DEFAULT '',
    config_check_extensions BOOLEAN DEFAULT 1
);

CREATE TABLE IF NOT EXISTS cw_rs_settings (
    key VARCHAR PRIMARY KEY,
    value VARCHAR NOT NULL
);

CREATE TABLE IF NOT EXISTS cw_rs_ip_bans (
    ip TEXT PRIMARY KEY,
    failed_attempts INTEGER NOT NULL DEFAULT 0,
    first_failed_at INTEGER NOT NULL DEFAULT 0,
    last_failed_at INTEGER NOT NULL DEFAULT 0,
    last_username TEXT NOT NULL DEFAULT '',
    banned_until INTEGER NOT NULL DEFAULT 0,
    reason TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS cw_rs_annotations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    book_id INTEGER NOT NULL,
    format VARCHAR NOT NULL,
    cfi VARCHAR NOT NULL,
    text VARCHAR NOT NULL DEFAULT '',
    note VARCHAR NOT NULL DEFAULT '',
    color VARCHAR NOT NULL DEFAULT 'yellow',
    style VARCHAR NOT NULL DEFAULT 'highlight',
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_cw_rs_ann_user_book ON cw_rs_annotations (user_id, book_id, format);

CREATE TABLE IF NOT EXISTS cw_library (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_id INTEGER UNIQUE,
    name VARCHAR NOT NULL DEFAULT '',
    icon VARCHAR NOT NULL DEFAULT '',
    is_private BOOLEAN DEFAULT 0,
    starts_until INTEGER DEFAULT 0,
    created_at DATETIME
);

CREATE TABLE IF NOT EXISTS cw_library_book (
    library_id INTEGER NOT NULL,
    book_id INTEGER NOT NULL,
    state VARCHAR NOT NULL,
    by_user_id INTEGER,
    at DATETIME,
    PRIMARY KEY (library_id, book_id)
);
CREATE INDEX IF NOT EXISTS idx_cw_lib_book_id ON cw_library_book (book_id);

CREATE TABLE IF NOT EXISTS cw_library_access (
    user_id INTEGER NOT NULL,
    library_id INTEGER NOT NULL,
    PRIMARY KEY (user_id, library_id)
);

CREATE TABLE IF NOT EXISTS cw_child_approver (
    child_id INTEGER NOT NULL,
    user_id INTEGER NOT NULL,
    PRIMARY KEY (child_id, user_id)
);

CREATE TABLE IF NOT EXISTS cw_library_trust (
    user_id INTEGER NOT NULL,
    from_user_id INTEGER NOT NULL,
    PRIMARY KEY (user_id, from_user_id)
);

CREATE TABLE IF NOT EXISTS kosync_device_password (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    username VARCHAR NOT NULL,
    name VARCHAR NOT NULL DEFAULT 'KOReader device',
    auth_key VARCHAR NOT NULL,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER,
    last_device VARCHAR NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_kosync_dev_pw_user ON kosync_device_password (user_id);

CREATE TABLE IF NOT EXISTS kosync_document_link (
    document VARCHAR PRIMARY KEY,
    book_id INTEGER NOT NULL,
    format VARCHAR NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_kosync_doc_link_book ON kosync_document_link (book_id);

CREATE TABLE IF NOT EXISTS cw_custom_font (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name VARCHAR NOT NULL,
    family VARCHAR NOT NULL,
    filename VARCHAR NOT NULL UNIQUE,
    format VARCHAR NOT NULL,
    size_bytes INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    weight INTEGER NOT NULL DEFAULT 400,
    style VARCHAR NOT NULL DEFAULT 'normal'
);

CREATE TABLE IF NOT EXISTS cw_reader_bg (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name VARCHAR NOT NULL,
    filename VARCHAR NOT NULL UNIQUE,
    size_bytes INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS cw_dictionary (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name VARCHAR NOT NULL,
    format VARCHAR NOT NULL,
    filename VARCHAR NOT NULL UNIQUE,
    index_path VARCHAR NOT NULL DEFAULT '',
    entries_count INTEGER NOT NULL DEFAULT 0,
    size_bytes INTEGER NOT NULL DEFAULT 0,
    enabled BOOLEAN DEFAULT 1,
    priority INTEGER NOT NULL DEFAULT 100,
    created_at INTEGER NOT NULL
);
"#;

impl AppDb {
    pub fn open<P: AsRef<Path>>(path: P) -> CwResult<Self> {
        let conn = Connection::open(path)?;
        // Enable WAL + memory/page cache tuning for faster concurrent reads/writes.
        let _ = conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA cache_size=-32000;
             PRAGMA temp_store=MEMORY;
             PRAGMA mmap_size=134217728;",
        );
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Directory containing `app.db` (or a temp fallback for `:memory:` DBs),
    /// used to store uploaded custom fonts, reader backgrounds, and dictionaries.
    pub fn assets_dir(&self) -> std::path::PathBuf {
        if let Ok(rows) = self.conn.query_rows("PRAGMA database_list", &[]) {
            for r in rows {
                if r.get(1).and_then(|v| v.as_string()).as_deref() == Some("main") {
                    if let Some(file) = r.get(2).and_then(|v| v.as_string()) {
                        if !file.is_empty() && file != ":memory:" {
                            let p = std::path::Path::new(&file);
                            if let Some(parent) = p.parent() {
                                if !parent.as_os_str().is_empty() {
                                    return parent.join("reader_assets");
                                }
                                return std::path::PathBuf::from("reader_assets");
                            }
                        }
                    }
                }
            }
        }
        std::env::temp_dir().join("shelfrs-reader-assets")
    }

    fn init_schema(&self) -> CwResult<()> {
        self.conn.execute_batch(APP_DB_SCHEMA)?;
        self.migrate_missing_columns();

        // Ensure default registration wildcard exists
        if let Some(row) = self.conn.query_one("SELECT COUNT(*) FROM registration", &[])? {
            if row[0].as_i64().unwrap_or(0) == 0 {
                self.conn.execute(
                    "INSERT INTO registration (domain, allow) VALUES ('%.%', 1)",
                    &[],
                )?;
            }
        }

        // Ensure settings row exists
        if let Some(row) = self.conn.query_one("SELECT COUNT(*) FROM settings", &[])? {
            if row[0].as_i64().unwrap_or(0) == 0 {
                self.conn.execute(
                    "INSERT INTO settings (config_title_regex, config_upload_formats) VALUES (?, ?)",
                    &[
                        SqlValue::Text(constants::DEFAULT_TITLE_REGEX.to_string()),
                        SqlValue::Text(constants::EXTENSIONS_UPLOAD.join(",")),
                    ],
                )?;
            }
        }

        // Clean expired remote login tokens (type != 1)
        let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        let _ = self.conn.execute(
            "DELETE FROM remote_auth_token WHERE expiration < ? AND token_type != 1",
            &[SqlValue::Text(now)],
        );

        Ok(())
    }

    /// Idempotently add any missing columns to older Python Calibre-Web `app.db` files.
    /// Mirrors `cps/ub.py:migrate_Database` and `cps/config_sql.py:_migrate_table`.
    fn migrate_missing_columns(&self) {
        let Ok(ref_conn) = Connection::open(":memory:") else {
            return;
        };
        if ref_conn.execute_batch(APP_DB_SCHEMA).is_err() {
            return;
        }
        let Ok(tables) = ref_conn.query_rows(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            &[],
        ) else {
            return;
        };
        for row in tables {
            let Some(table) = row[0].as_string() else {
                continue;
            };
            let Ok(cols) = ref_conn.query_rows(&format!("PRAGMA table_info('{table}')"), &[]) else {
                continue;
            };
            let defs: Vec<(String, String)> = cols
                .into_iter()
                .filter_map(|r| {
                    let name = r.get(1)?.as_string()?;
                    let col_type = r.get(2).and_then(|v| v.as_string()).unwrap_or_default();
                    let default_val = r.get(4).and_then(|v| v.as_string());
                    let typedef = match default_val {
                        Some(d) => format!("{col_type} DEFAULT {d}"),
                        None => col_type,
                    };
                    Some((name, typedef))
                })
                .collect();
            let refs: Vec<(&str, &str)> = defs
                .iter()
                .map(|(n, t)| (n.as_str(), t.as_str()))
                .collect();
            self.ensure_columns(&table, &refs);
        }
    }

    fn ensure_columns(&self, table: &str, cols: &[(&str, &str)]) {
        let Ok(rows) = self.conn.query_rows(&format!("PRAGMA table_info('{table}')"), &[]) else {
            return;
        };
        let existing: std::collections::HashSet<String> = rows
            .into_iter()
            .filter_map(|r| r.get(1).and_then(|v| v.as_string()))
            .collect();
        for (name, typedef) in cols {
            if !existing.contains(*name) {
                let sql = format!("ALTER TABLE {table} ADD COLUMN {name} {typedef}");
                if let Err(e) = self.conn.execute(&sql, &[]) {
                    tracing::warn!("Schema migration failed ({sql}): {e}");
                }
            }
        }
    }

    pub fn ensure_default_users_with<F>(&self, hash_fn: F) -> CwResult<()>
    where
        F: FnOnce() -> CwResult<String>,
    {
        if let Some(row) = self.conn.query_one("SELECT COUNT(*) FROM user", &[])? {
            if row[0].as_i64().unwrap_or(0) == 0 {
                let admin_password_hash = hash_fn()?;
                // Admin user
                self.conn.execute(
                    "INSERT INTO user (name, email, role, password, sidebar_view, locale, default_language, view_settings) VALUES (?, ?, ?, ?, ?, 'en', 'all', '{}')",
                    &[
                        SqlValue::Text("admin".into()),
                        SqlValue::Text("admin@example.org".into()),
                        SqlValue::Integer(constants::ADMIN_USER_ROLES),
                        SqlValue::Text(admin_password_hash),
                        SqlValue::Integer(constants::ADMIN_USER_SIDEBAR),
                    ],
                )?;
                // Guest/Anonymous user
                self.conn.execute(
                    "INSERT INTO user (name, email, role, password, sidebar_view, locale, default_language, view_settings) VALUES ('Guest', 'no@email', ?, '', 1, 'en', 'all', '{}')",
                    &[SqlValue::Integer(constants::ROLE_ANONYMOUS)],
                )?;
            }
        }
        Ok(())
    }

    pub fn ensure_default_users(&self, admin_password_hash: &str) -> CwResult<()> {
        self.ensure_default_users_with(|| Ok(admin_password_hash.to_string()))
    }

    pub fn get_or_create_session_key(&self, generate: impl FnOnce() -> Vec<u8>) -> CwResult<Vec<u8>> {
        if let Some(row) = self
            .conn
            .query_one("SELECT flask_session_key FROM flask_settings LIMIT 1", &[])?
        {
            if let Some(bytes) = row[0].as_blob() {
                if !bytes.is_empty() {
                    return Ok(bytes.to_vec());
                }
            }
        }
        let key = generate();
        self.conn.execute(
            "INSERT INTO flask_settings (flask_session_key) VALUES (?)",
            &[SqlValue::Blob(key.clone())],
        )?;
        Ok(key)
    }

    pub fn load_config(&self) -> CwResult<AppConfig> {
        let mut cfg = AppConfig::default();
        let sql = r#"
            SELECT id, mail_server, mail_port, mail_use_ssl, mail_login, mail_password_e,
                   mail_from, mail_size, mail_server_type, mail_gmail_token,
                   config_calibre_dir, config_calibre_uuid, config_calibre_split, config_calibre_split_dir,
                   config_port, config_external_port, config_kobo_sync_limit,
                   config_certfile, config_keyfile, config_trustedhosts, config_calibre_web_title,
                   config_books_per_page, config_random_books, config_authors_max, config_read_column,
                   config_title_regex, config_theme, config_log_level, config_logfile,
                   config_access_log, config_access_logfile, config_uploading, config_anonbrowse,
                   config_public_reg, config_remote_login, config_kobo_sync, config_default_role,
                   config_default_show, config_default_language, config_default_locale,
                   config_columns_to_ignore, config_denied_tags, config_allowed_tags,
                   config_restricted_column, config_denied_column_value, config_allowed_column_value,
                   config_use_google_drive, config_google_drive_folder,
                   config_use_goodreads, config_goodreads_api_key, config_googlebooks_api_key,
                   config_register_email, config_login_type, config_kobo_proxy,
                   config_kepubifypath, config_converterpath, config_binariesdir, config_calibre,
                   config_rarfile_location, config_upload_formats, config_unicode_filename,
                   config_embed_metadata, config_updatechannel,
                   config_password_policy, config_password_min_length, config_password_number,
                   config_password_lower, config_password_upper, config_password_character,
                   config_password_special, config_session, config_ratelimiter,
                   config_limiter_uri, config_limiter_options, config_check_extensions,
                   config_reverse_proxy_login_header_name, config_reverse_proxy_use_shared_secret,
                   config_reverse_proxy_login_secret_header_name, config_reverse_proxy_login_header_secret_e,
                   config_reverse_proxy_trusted_ips, config_allow_reverse_proxy_header_login,
                   config_ldap_provider_url, config_ldap_port, config_ldap_encryption,
                   config_ldap_dn, config_ldap_user_object, config_ldap_serv_username,
                   config_ldap_serv_password_e, schedule_start_time, schedule_duration,
                   schedule_generate_book_covers, schedule_generate_series_covers,
                   schedule_reconnect, schedule_metadata_backup,
                   config_google_drive_watch_changes_response,
                   config_ldap_authentication, config_ldap_cacert_path, config_ldap_cert_path,
                   config_ldap_key_path, config_ldap_member_user_object, config_ldap_openldap,
                   config_ldap_group_object_filter, config_ldap_group_members_field, config_ldap_group_name
            FROM settings LIMIT 1
        "#;

        if let Some(r) = self.conn.query_one(sql, &[])? {
            cfg.id = r[0].as_i64().unwrap_or(1);
            if let Some(v) = r[1].as_str() { cfg.mail_server = v.into(); }
            if let Some(v) = r[2].as_i64() { cfg.mail_port = v; }
            if let Some(v) = r[3].as_i64() { cfg.mail_use_ssl = v; }
            if let Some(v) = r[4].as_str() { cfg.mail_login = v.into(); }
            cfg.mail_password_e = r[5].as_string();
            if let Some(v) = r[6].as_str() { cfg.mail_from = v.into(); }
            if let Some(v) = r[7].as_i64() { cfg.mail_size = v; }
            if let Some(v) = r[8].as_i64() { cfg.mail_server_type = v; }
            if let Some(v) = r[9].as_str() { cfg.mail_gmail_token = v.into(); }
            cfg.config_calibre_dir = r[10].as_string();
            cfg.config_calibre_uuid = r[11].as_string();
            cfg.config_calibre_split = r[12].as_bool().unwrap_or(false);
            cfg.config_calibre_split_dir = r[13].as_string();
            if let Some(v) = r[14].as_i64() { cfg.config_port = v as u16; }
            if let Some(v) = r[15].as_i64() { cfg.config_external_port = v as u16; }
            if let Some(v) = r[16].as_i64() { cfg.config_kobo_sync_limit = v; }
            cfg.config_certfile = r[17].as_string();
            cfg.config_keyfile = r[18].as_string();
            if let Some(v) = r[19].as_str() { cfg.config_trustedhosts = v.into(); }
            if let Some(v) = r[20].as_str() { cfg.config_calibre_web_title = v.into(); }
            if let Some(v) = r[21].as_i64() { cfg.config_books_per_page = v; }
            if let Some(v) = r[22].as_i64() { cfg.config_random_books = v; }
            if let Some(v) = r[23].as_i64() { cfg.config_authors_max = v; }
            if let Some(v) = r[24].as_i64() { cfg.config_read_column = v; }
            if let Some(v) = r[25].as_str() { cfg.config_title_regex = v.into(); }
            if let Some(v) = r[26].as_i64() { cfg.config_theme = v; }
            if let Some(v) = r[27].as_i64() { cfg.config_log_level = v; }
            if let Some(v) = r[28].as_str() { cfg.config_logfile = v.into(); }
            if let Some(v) = r[29].as_i64() { cfg.config_access_log = v; }
            if let Some(v) = r[30].as_str() { cfg.config_access_logfile = v.into(); }
            if let Some(v) = r[31].as_i64() { cfg.config_uploading = v; }
            if let Some(v) = r[32].as_i64() { cfg.config_anonbrowse = v; }
            if let Some(v) = r[33].as_i64() { cfg.config_public_reg = v; }
            cfg.config_remote_login = r[34].as_bool().unwrap_or(false);
            cfg.config_kobo_sync = r[35].as_bool().unwrap_or(false);
            if let Some(v) = r[36].as_i64() { cfg.config_default_role = v; }
            if let Some(v) = r[37].as_i64() { cfg.config_default_show = v; }
            if let Some(v) = r[38].as_str() { cfg.config_default_language = v.into(); }
            if let Some(v) = r[39].as_str() { cfg.config_default_locale = v.into(); }
            cfg.config_columns_to_ignore = r[40].as_string();
            if let Some(v) = r[41].as_str() { cfg.config_denied_tags = v.into(); }
            if let Some(v) = r[42].as_str() { cfg.config_allowed_tags = v.into(); }
            if let Some(v) = r[43].as_i64() { cfg.config_restricted_column = v; }
            if let Some(v) = r[44].as_str() { cfg.config_denied_column_value = v.into(); }
            if let Some(v) = r[45].as_str() { cfg.config_allowed_column_value = v.into(); }
            cfg.config_use_google_drive = r[46].as_bool().unwrap_or(false);
            cfg.config_google_drive_folder = r[47].as_string();
            cfg.config_use_goodreads = r[48].as_bool().unwrap_or(false);
            cfg.config_goodreads_api_key = r[49].as_string();
            if let Some(v) = r[50].as_str() { cfg.config_googlebooks_api_key = v.into(); }
            cfg.config_register_email = r[51].as_bool().unwrap_or(false);
            if let Some(v) = r[52].as_i64() { cfg.config_login_type = v; }
            cfg.config_kobo_proxy = r[53].as_bool().unwrap_or(false);
            cfg.config_kepubifypath = r[54].as_string();
            cfg.config_converterpath = r[55].as_string();
            cfg.config_binariesdir = r[56].as_string();
            cfg.config_calibre = r[57].as_string();
            cfg.config_rarfile_location = r[58].as_string();
            if let Some(v) = r[59].as_str() { cfg.config_upload_formats = v.into(); }
            cfg.config_unicode_filename = r[60].as_bool().unwrap_or(false);
            cfg.config_embed_metadata = r[61].as_bool().unwrap_or(true);
            if let Some(v) = r[62].as_i64() { cfg.config_updatechannel = v; }
            cfg.config_password_policy = r[63].as_bool().unwrap_or(true);
            if let Some(v) = r[64].as_i64() { cfg.config_password_min_length = v.max(0) as usize; }
            cfg.config_password_number = r[65].as_bool().unwrap_or(true);
            cfg.config_password_lower = r[66].as_bool().unwrap_or(true);
            cfg.config_password_upper = r[67].as_bool().unwrap_or(true);
            cfg.config_password_character = r[68].as_bool().unwrap_or(true);
            cfg.config_password_special = r[69].as_bool().unwrap_or(true);
            if let Some(v) = r[70].as_i64() { cfg.config_session = v; }
            cfg.config_ratelimiter = r[71].as_bool().unwrap_or(true);
            if let Some(v) = r[72].as_str() { cfg.config_limiter_uri = v.into(); }
            if let Some(v) = r[73].as_str() { cfg.config_limiter_options = v.into(); }
            cfg.config_check_extensions = r[74].as_bool().unwrap_or(true);
            cfg.config_reverse_proxy_login_header_name = r[75].as_string();
            cfg.config_reverse_proxy_use_shared_secret = r[76].as_bool().unwrap_or(false);
            if let Some(v) = r[77].as_str() { cfg.config_reverse_proxy_login_secret_header_name = v.into(); }
            cfg.config_reverse_proxy_login_header_secret_e = r[78].as_string();
            if let Some(v) = r[79].as_str() { cfg.config_reverse_proxy_trusted_ips = v.into(); }
            cfg.config_allow_reverse_proxy_header_login = r[80].as_bool().unwrap_or(false);
            if let Some(v) = r[81].as_str() { cfg.config_ldap_provider_url = v.into(); }
            if let Some(v) = r[82].as_i64() { cfg.config_ldap_port = v as u16; }
            if let Some(v) = r[83].as_i64() { cfg.config_ldap_encryption = v; }
            if let Some(v) = r[84].as_str() { cfg.config_ldap_dn = v.into(); }
            if let Some(v) = r[85].as_str() { cfg.config_ldap_user_object = v.into(); }
            if let Some(v) = r[86].as_str() { cfg.config_ldap_serv_username = v.into(); }
            cfg.config_ldap_serv_password_e = r[87].as_string();
            if let Some(v) = r[88].as_i64() { cfg.schedule_start_time = v; }
            if let Some(v) = r[89].as_i64() { cfg.schedule_duration = v; }
            cfg.schedule_generate_book_covers = r[90].as_bool().unwrap_or(false);
            cfg.schedule_generate_series_covers = r[91].as_bool().unwrap_or(false);
            cfg.schedule_reconnect = r[92].as_bool().unwrap_or(false);
            cfg.schedule_metadata_backup = r[93].as_bool().unwrap_or(false);
            if let Some(v) = r[94].as_str() { cfg.config_google_drive_watch_changes_response = v.into(); }
            if let Some(v) = r[95].as_i64() { cfg.config_ldap_authentication = v; }
            if let Some(v) = r[96].as_str() { cfg.config_ldap_cacert_path = v.into(); }
            if let Some(v) = r[97].as_str() { cfg.config_ldap_cert_path = v.into(); }
            if let Some(v) = r[98].as_str() { cfg.config_ldap_key_path = v.into(); }
            if let Some(v) = r[99].as_str() { cfg.config_ldap_member_user_object = v.into(); }
            cfg.config_ldap_openldap = r[100].as_bool().unwrap_or(true);
            if let Some(v) = r[101].as_str() { cfg.config_ldap_group_object_filter = v.into(); }
            if let Some(v) = r[102].as_str() { cfg.config_ldap_group_members_field = v.into(); }
            if let Some(v) = r[103].as_str() { cfg.config_ldap_group_name = v.into(); }
        }

        cfg.refresh_db_configured();
        Ok(cfg)
    }

    pub fn set_calibre_dir(&self, dir: &str, uuid: Option<&str>) -> CwResult<()> {
        self.conn.execute(
            "UPDATE settings SET config_calibre_dir = ?, config_calibre_uuid = COALESCE(?, config_calibre_uuid)",
            &[
                SqlValue::Text(dir.to_string()),
                uuid.map(|u| SqlValue::Text(u.to_string())).unwrap_or(SqlValue::Null),
            ],
        )?;
        Ok(())
    }

    pub fn find_user_by_name(&self, name: &str) -> CwResult<Option<User>> {
        let row = self.conn.query_one(
            "SELECT id, name, email, role, password, kindle_mail, locale, sidebar_view, default_language, denied_tags, allowed_tags, denied_column_value, allowed_column_value, view_settings, kobo_only_shelves_sync, COALESCE(is_child, 0), COALESCE(check_uploads, 1) FROM user WHERE lower(name) = lower(?) LIMIT 1",
            &[SqlValue::Text(name.to_string())],
        )?;
        Ok(row.map(row_to_user))
    }

    pub fn find_user_by_email(&self, email: &str) -> CwResult<Option<User>> {
        let trimmed = email.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let row = self.conn.query_one(
            "SELECT id, name, email, role, password, kindle_mail, locale, sidebar_view, default_language, denied_tags, allowed_tags, denied_column_value, allowed_column_value, view_settings, kobo_only_shelves_sync, COALESCE(is_child, 0), COALESCE(check_uploads, 1) FROM user WHERE lower(email) = lower(?) LIMIT 1",
            &[SqlValue::Text(trimmed.to_string())],
        )?;
        Ok(row.map(row_to_user))
    }

    pub fn update_user_role(&self, user_id: i64, role: i64) -> CwResult<()> {
        self.conn.execute(
            "UPDATE user SET role = ? WHERE id = ?",
            &[SqlValue::Integer(role), SqlValue::Integer(user_id)],
        )?;
        Ok(())
    }

    pub fn find_user_by_id(&self, id: i64) -> CwResult<Option<User>> {
        let row = self.conn.query_one(
            "SELECT id, name, email, role, password, kindle_mail, locale, sidebar_view, default_language, denied_tags, allowed_tags, denied_column_value, allowed_column_value, view_settings, kobo_only_shelves_sync, COALESCE(is_child, 0), COALESCE(check_uploads, 1) FROM user WHERE id = ? LIMIT 1",
            &[SqlValue::Integer(id)],
        )?;
        Ok(row.map(row_to_user))
    }

    pub fn anonymous_user(&self) -> CwResult<Option<User>> {
        let row = self.conn.query_one(
            "SELECT id, name, email, role, password, kindle_mail, locale, sidebar_view, default_language, denied_tags, allowed_tags, denied_column_value, allowed_column_value, view_settings, kobo_only_shelves_sync, COALESCE(is_child, 0), COALESCE(check_uploads, 1) FROM user WHERE (role & ?) = ? LIMIT 1",
            &[
                SqlValue::Integer(constants::ROLE_ANONYMOUS),
                SqlValue::Integer(constants::ROLE_ANONYMOUS),
            ],
        )?;
        Ok(row.map(row_to_user))
    }

    pub fn update_user_password(&self, username: &str, password_hash: &str) -> CwResult<bool> {
        let changed = self.conn.execute(
            "UPDATE user SET password = ? WHERE lower(name) = lower(?)",
            &[
                SqlValue::Text(password_hash.to_string()),
                SqlValue::Text(username.to_string()),
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn store_user_session(&self, user_id: i64, session_key: &str, random: &str) -> CwResult<()> {
        let expiry = (Utc::now() + Duration::days(31)).timestamp();
        self.conn.execute(
            "INSERT INTO user_session (user_id, session_key, random, expiry) VALUES (?, ?, ?, ?)",
            &[
                SqlValue::Integer(user_id),
                SqlValue::Text(session_key.to_string()),
                SqlValue::Text(random.to_string()),
                SqlValue::Integer(expiry),
            ],
        )?;
        Ok(())
    }

    pub fn check_user_session(&self, user_id: i64, session_key: &str, random: &str) -> CwResult<bool> {
        let row = self.conn.query_one(
            "SELECT id, expiry FROM user_session WHERE user_id = ? AND session_key = ? AND random = ? LIMIT 1",
            &[
                SqlValue::Integer(user_id),
                SqlValue::Text(session_key.to_string()),
                SqlValue::Text(random.to_string()),
            ],
        )?;
        let Some(r) = row else {
            return Ok(false);
        };
        let id = r[0].as_i64().unwrap_or(0);
        let expiry = r[1].as_i64().unwrap_or(0);
        let now = Utc::now().timestamp();
        if expiry > 0 && expiry < now {
            let _ = self.delete_user_session(user_id, session_key);
            return Ok(false);
        }
        let new_expiry = (Utc::now() + Duration::days(31)).timestamp();
        if new_expiry - expiry > 86_400 {
            let _ = self.conn.execute(
                "UPDATE user_session SET expiry = ? WHERE id = ?",
                &[SqlValue::Integer(new_expiry), SqlValue::Integer(id)],
            );
        }
        Ok(true)
    }

    pub fn delete_user_session(&self, user_id: i64, session_key: &str) -> CwResult<()> {
        self.conn.execute(
            "DELETE FROM user_session WHERE user_id = ? AND session_key = ?",
            &[SqlValue::Integer(user_id), SqlValue::Text(session_key.to_string())],
        )?;
        Ok(())
    }

    pub fn delete_other_user_sessions(&self, user_id: i64, keep_session_key: &str) -> CwResult<usize> {
        let n = self.conn.execute(
            "DELETE FROM user_session WHERE user_id = ? AND session_key != ?",
            &[SqlValue::Integer(user_id), SqlValue::Text(keep_session_key.to_string())],
        )?;
        Ok(n.max(0) as usize)
    }

    pub fn record_download(&self, book_id: i64, user_id: i64) -> CwResult<()> {
        let exists = self.conn.query_one(
            "SELECT 1 FROM downloads WHERE user_id = ? AND book_id = ? LIMIT 1",
            &[SqlValue::Integer(user_id), SqlValue::Integer(book_id)],
        )?;
        if exists.is_none() {
            self.conn.execute(
                "INSERT INTO downloads (book_id, user_id) VALUES (?, ?)",
                &[SqlValue::Integer(book_id), SqlValue::Integer(user_id)],
            )?;
        }
        Ok(())
    }

    pub fn list_hot_book_ids(&self, offset: usize, limit: usize) -> CwResult<Vec<i64>> {
        let rows = self.conn.query_rows(
            "SELECT book_id FROM downloads GROUP BY book_id ORDER BY COUNT(book_id) DESC LIMIT ? OFFSET ?",
            &[SqlValue::Integer(limit as i64), SqlValue::Integer(offset as i64)],
        )?;
        Ok(rows.into_iter().filter_map(|r| r[0].as_i64()).collect())
    }

    pub fn delete_download(&self, book_id: i64) -> CwResult<()> {
        self.conn.execute(
            "DELETE FROM downloads WHERE book_id = ?",
            &[SqlValue::Integer(book_id)],
        )?;
        Ok(())
    }

    pub fn get_read_book_ids(&self, user_id: i64) -> CwResult<Vec<i64>> {
        let rows = self.conn.query_rows(
            "SELECT book_id FROM book_read_link WHERE user_id = ? AND read_status = ?",
            &[
                SqlValue::Integer(user_id),
                SqlValue::Integer(constants::READ_STATUS_FINISHED),
            ],
        )?;
        Ok(rows.into_iter().filter_map(|r| r[0].as_i64()).collect())
    }

    pub fn get_shelf_for_user(&self, shelf_id: i64, user_id: i64, is_anonymous: bool) -> CwResult<Option<Shelf>> {
        let row = if is_anonymous {
            self.conn.query_one(
                "SELECT id, uuid, name, is_public, user_id, kobo_sync FROM shelf WHERE id = ? AND is_public = 1 LIMIT 1",
                &[SqlValue::Integer(shelf_id)],
            )?
        } else {
            self.conn.query_one(
                "SELECT id, uuid, name, is_public, user_id, kobo_sync FROM shelf WHERE id = ? AND (user_id = ? OR is_public = 1) LIMIT 1",
                &[SqlValue::Integer(shelf_id), SqlValue::Integer(user_id)],
            )?
        };
        Ok(row.map(|r| Shelf {
            id: r[0].as_i64().unwrap_or(0),
            uuid: r[1].as_string().unwrap_or_default(),
            name: r[2].as_string().unwrap_or_default(),
            is_public: r[3].as_bool().unwrap_or(false),
            user_id: r[4].as_i64().unwrap_or(0),
            kobo_sync: r[5].as_bool().unwrap_or(false),
        }))
    }

    pub fn get_shelf_book_ids(&self, shelf_id: i64) -> CwResult<Vec<i64>> {
        let rows = self.conn.query_rows(
            "SELECT book_id FROM book_shelf_link WHERE shelf = ? ORDER BY \"order\" ASC, id ASC",
            &[SqlValue::Integer(shelf_id)],
        )?;
        Ok(rows.into_iter().filter_map(|r| r[0].as_i64()).collect())
    }

    pub fn add_book_to_shelf(&self, shelf_id: i64, book_id: i64) -> CwResult<bool> {
        let exists = self.conn.query_one(
            "SELECT 1 FROM book_shelf_link WHERE shelf = ? AND book_id = ? LIMIT 1",
            &[SqlValue::Integer(shelf_id), SqlValue::Integer(book_id)],
        )?;
        if exists.is_some() {
            return Ok(false);
        }
        let max_order = self
            .conn
            .query_one(
                "SELECT COALESCE(MAX(\"order\"), 0) FROM book_shelf_link WHERE shelf = ?",
                &[SqlValue::Integer(shelf_id)],
            )?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);
        let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        self.conn.execute(
            "INSERT INTO book_shelf_link (book_id, \"order\", shelf, date_added) VALUES (?, ?, ?, ?)",
            &[
                SqlValue::Integer(book_id),
                SqlValue::Integer(max_order + 1),
                SqlValue::Integer(shelf_id),
                SqlValue::Text(now.clone()),
            ],
        )?;
        let _ = self.conn.execute(
            "UPDATE shelf SET last_modified = ? WHERE id = ?",
            &[SqlValue::Text(now), SqlValue::Integer(shelf_id)],
        );
        Ok(true)
    }

    pub fn remove_book_from_shelf(&self, shelf_id: i64, book_id: i64) -> CwResult<bool> {
        let changed = self.conn.execute(
            "DELETE FROM book_shelf_link WHERE shelf = ? AND book_id = ?",
            &[SqlValue::Integer(shelf_id), SqlValue::Integer(book_id)],
        )?;
        if changed > 0 {
            let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
            let _ = self.conn.execute(
                "UPDATE shelf SET last_modified = ? WHERE id = ?",
                &[SqlValue::Text(now), SqlValue::Integer(shelf_id)],
            );
        }
        Ok(changed > 0)
    }

    pub fn update_shelf(&self, shelf_id: i64, name: &str, is_public: bool, kobo_sync: bool) -> CwResult<bool> {
        let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        let changed = self.conn.execute(
            "UPDATE shelf SET name = ?, is_public = ?, kobo_sync = ?, last_modified = ? WHERE id = ?",
            &[
                SqlValue::Text(name.to_string()),
                SqlValue::Integer(if is_public { 1 } else { 0 }),
                SqlValue::Integer(if kobo_sync { 1 } else { 0 }),
                SqlValue::Text(now),
                SqlValue::Integer(shelf_id),
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_shelf(&self, shelf_id: i64, user_id: i64) -> CwResult<bool> {
        if let Some(row) = self.conn.query_one(
            "SELECT uuid FROM shelf WHERE id = ? LIMIT 1",
            &[SqlValue::Integer(shelf_id)],
        )? {
            let uuid = row[0].as_string().unwrap_or_default();
            let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
            let _ = self.conn.execute(
                "INSERT INTO shelf_archive (uuid, user_id, last_modified) VALUES (?, ?, ?)",
                &[SqlValue::Text(uuid), SqlValue::Integer(user_id), SqlValue::Text(now)],
            );
        }
        self.conn.execute(
            "DELETE FROM book_shelf_link WHERE shelf = ?",
            &[SqlValue::Integer(shelf_id)],
        )?;
        let changed = self.conn.execute(
            "DELETE FROM shelf WHERE id = ?",
            &[SqlValue::Integer(shelf_id)],
        )?;
        Ok(changed > 0)
    }

    pub fn reorder_shelf(&self, shelf_id: i64, ordered_book_ids: &[i64]) -> CwResult<()> {
        for (idx, book_id) in ordered_book_ids.iter().enumerate() {
            self.conn.execute(
                "UPDATE book_shelf_link SET \"order\" = ? WHERE shelf = ? AND book_id = ?",
                &[
                    SqlValue::Integer((idx + 1) as i64),
                    SqlValue::Integer(shelf_id),
                    SqlValue::Integer(*book_id),
                ],
            )?;
        }
        let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        let _ = self.conn.execute(
            "UPDATE shelf SET last_modified = ? WHERE id = ?",
            &[SqlValue::Text(now), SqlValue::Integer(shelf_id)],
        );
        Ok(())
    }

    pub fn create_remote_auth_token(
        &self,
        token: &str,
        request_ip: &str,
        request_user_agent: &str,
    ) -> CwResult<RemoteAuthToken> {
        let exp = (Utc::now() + Duration::minutes(10))
            .naive_utc()
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let id = self.conn.execute_insert(
            "INSERT INTO remote_auth_token (auth_token, verified, expiration, token_type, request_ip, request_user_agent) VALUES (?, 0, ?, 0, ?, ?)",
            &[
                SqlValue::Text(token.to_string()),
                SqlValue::Text(exp.clone()),
                SqlValue::Text(request_ip.to_string()),
                SqlValue::Text(request_user_agent.to_string()),
            ],
        )?;
        Ok(RemoteAuthToken {
            id,
            auth_token: token.to_string(),
            user_id: None,
            verified: false,
            expiration: exp,
            token_type: 0,
            request_ip: request_ip.to_string(),
            request_user_agent: request_user_agent.to_string(),
        })
    }

    pub fn get_remote_auth_token(&self, token: &str) -> CwResult<Option<RemoteAuthToken>> {
        let row = self.conn.query_one(
            "SELECT id, auth_token, user_id, verified, expiration, token_type, request_ip, request_user_agent FROM remote_auth_token WHERE auth_token = ? LIMIT 1",
            &[SqlValue::Text(token.to_string())],
        )?;
        Ok(row.map(|r| RemoteAuthToken {
            id: r[0].as_i64().unwrap_or(0),
            auth_token: r[1].as_string().unwrap_or_default(),
            user_id: r[2].as_i64(),
            verified: r[3].as_bool().unwrap_or(false),
            expiration: r[4].as_string().unwrap_or_default(),
            token_type: r[5].as_i64().unwrap_or(0),
            request_ip: r[6].as_string().unwrap_or_default(),
            request_user_agent: r[7].as_string().unwrap_or_default(),
        }))
    }

    pub fn verify_remote_auth_token(&self, token: &str, user_id: i64) -> CwResult<bool> {
        let changed = self.conn.execute(
            "UPDATE remote_auth_token SET user_id = ?, verified = 1 WHERE auth_token = ? AND verified = 0",
            &[SqlValue::Integer(user_id), SqlValue::Text(token.to_string())],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_remote_auth_token(&self, token: &str) -> CwResult<()> {
        self.conn.execute(
            "DELETE FROM remote_auth_token WHERE auth_token = ?",
            &[SqlValue::Text(token.to_string())],
        )?;
        Ok(())
    }

    pub fn list_shelves_for_user(&self, user_id: i64) -> CwResult<Vec<Shelf>> {
        let rows = self.conn.query_rows(
            "SELECT id, uuid, name, is_public, user_id, kobo_sync FROM shelf WHERE user_id = ? OR is_public = 1 ORDER BY name",
            &[SqlValue::Integer(user_id)],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| Shelf {
                id: r[0].as_i64().unwrap_or(0),
                uuid: r[1].as_string().unwrap_or_default(),
                name: r[2].as_string().unwrap_or_default(),
                is_public: r[3].as_bool().unwrap_or(false),
                user_id: r[4].as_i64().unwrap_or(0),
                kobo_sync: r[5].as_bool().unwrap_or(false),
            })
            .collect())
    }

    pub fn create_shelf(&self, user_id: i64, name: &str, is_public: bool) -> CwResult<Shelf> {
        let uuid = uuid::Uuid::new_v4().to_string();
        let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        let id = self.conn.execute_insert(
            "INSERT INTO shelf (uuid, name, is_public, user_id, kobo_sync, created, last_modified) VALUES (?, ?, ?, ?, 0, ?, ?)",
            &[
                SqlValue::Text(uuid.clone()),
                SqlValue::Text(name.to_string()),
                SqlValue::Integer(if is_public { 1 } else { 0 }),
                SqlValue::Integer(user_id),
                SqlValue::Text(now.clone()),
                SqlValue::Text(now),
            ],
        )?;
        Ok(Shelf {
            id,
            uuid,
            name: name.to_string(),
            is_public,
            user_id,
            kobo_sync: false,
        })
    }

    pub fn list_users(&self) -> CwResult<Vec<User>> {
        let rows = self.conn.query_rows(
            "SELECT id, name, email, role, password, kindle_mail, locale, sidebar_view, default_language, denied_tags, allowed_tags, denied_column_value, allowed_column_value, view_settings, kobo_only_shelves_sync, COALESCE(is_child, 0), COALESCE(check_uploads, 1) FROM user ORDER BY id",
            &[],
        )?;
        Ok(rows.into_iter().map(row_to_user).collect())
    }

    pub fn create_user(
        &self,
        name: &str,
        email: &str,
        password_hash: &str,
        role: i64,
        locale: &str,
        default_language: &str,
        sidebar_view: i64,
    ) -> CwResult<i64> {
        self.conn.execute_insert(
            "INSERT INTO user (name, email, role, password, kindle_mail, locale, sidebar_view, default_language, denied_tags, allowed_tags, denied_column_value, allowed_column_value, view_settings, kobo_only_shelves_sync) VALUES (?, ?, ?, ?, '', ?, ?, ?, '', '', '', '', '{}', 0)",
            &[
                SqlValue::Text(name.to_string()),
                SqlValue::Text(email.to_string()),
                SqlValue::Integer(role),
                SqlValue::Text(password_hash.to_string()),
                SqlValue::Text(locale.to_string()),
                SqlValue::Integer(sidebar_view),
                SqlValue::Text(default_language.to_string()),
            ],
        )
    }

    pub fn update_user_profile(
        &self,
        user_id: i64,
        email: &str,
        kindle_mail: &str,
        locale: &str,
        default_language: &str,
        password_hash: Option<&str>,
    ) -> CwResult<()> {
        if let Some(hash) = password_hash {
            self.conn.execute(
                "UPDATE user SET email = ?, kindle_mail = ?, locale = ?, default_language = ?, password = ? WHERE id = ?",
                &[
                    SqlValue::Text(email.to_string()),
                    SqlValue::Text(kindle_mail.to_string()),
                    SqlValue::Text(locale.to_string()),
                    SqlValue::Text(default_language.to_string()),
                    SqlValue::Text(hash.to_string()),
                    SqlValue::Integer(user_id),
                ],
            )?;
        } else {
            self.conn.execute(
                "UPDATE user SET email = ?, kindle_mail = ?, locale = ?, default_language = ? WHERE id = ?",
                &[
                    SqlValue::Text(email.to_string()),
                    SqlValue::Text(kindle_mail.to_string()),
                    SqlValue::Text(locale.to_string()),
                    SqlValue::Text(default_language.to_string()),
                    SqlValue::Integer(user_id),
                ],
            )?;
        }
        Ok(())
    }

    pub fn update_user_admin(
        &self,
        user_id: i64,
        email: &str,
        role: i64,
        kindle_mail: &str,
        locale: &str,
        default_language: &str,
        sidebar_view: i64,
        denied_tags: &str,
        allowed_tags: &str,
        password_hash: Option<&str>,
    ) -> CwResult<()> {
        self.update_user_profile(user_id, email, kindle_mail, locale, default_language, password_hash)?;
        self.conn.execute(
            "UPDATE user SET role = ?, sidebar_view = ?, denied_tags = ?, allowed_tags = ? WHERE id = ?",
            &[
                SqlValue::Integer(role),
                SqlValue::Integer(sidebar_view),
                SqlValue::Text(denied_tags.to_string()),
                SqlValue::Text(allowed_tags.to_string()),
                SqlValue::Integer(user_id),
            ],
        )?;
        Ok(())
    }

    pub fn delete_user(&self, user_id: i64) -> CwResult<bool> {
        let _ = self.conn.execute("DELETE FROM user_session WHERE user_id = ?", &[SqlValue::Integer(user_id)]);
        let _ = self.conn.execute("DELETE FROM downloads WHERE user_id = ?", &[SqlValue::Integer(user_id)]);
        let _ = self.conn.execute("DELETE FROM book_read_link WHERE user_id = ?", &[SqlValue::Integer(user_id)]);
        let _ = self.conn.execute("DELETE FROM archived_book WHERE user_id = ?", &[SqlValue::Integer(user_id)]);
        let _ = self.conn.execute("DELETE FROM remote_auth_token WHERE user_id = ?", &[SqlValue::Integer(user_id)]);
        let changed = self.conn.execute("DELETE FROM user WHERE id = ?", &[SqlValue::Integer(user_id)])?;
        Ok(changed > 0)
    }

    pub fn toggle_read_book(&self, user_id: i64, book_id: i64) -> CwResult<bool> {
        let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        if let Some(row) = self.conn.query_one(
            "SELECT id, read_status FROM book_read_link WHERE user_id = ? AND book_id = ? LIMIT 1",
            &[SqlValue::Integer(user_id), SqlValue::Integer(book_id)],
        )? {
            let id = row[0].as_i64().unwrap_or(0);
            let cur = row[1].as_i64().unwrap_or(0);
            let next = if cur == constants::READ_STATUS_FINISHED {
                constants::READ_STATUS_UNREAD
            } else {
                constants::READ_STATUS_FINISHED
            };
            self.conn.execute(
                "UPDATE book_read_link SET read_status = ?, last_modified = ? WHERE id = ?",
                &[SqlValue::Integer(next), SqlValue::Text(now), SqlValue::Integer(id)],
            )?;
            Ok(next == constants::READ_STATUS_FINISHED)
        } else {
            self.conn.execute(
                "INSERT INTO book_read_link (book_id, user_id, read_status, last_modified, times_started_reading) VALUES (?, ?, ?, ?, 1)",
                &[
                    SqlValue::Integer(book_id),
                    SqlValue::Integer(user_id),
                    SqlValue::Integer(constants::READ_STATUS_FINISHED),
                    SqlValue::Text(now),
                ],
            )?;
            Ok(true)
        }
    }

    pub fn toggle_archived_book(&self, user_id: i64, book_id: i64) -> CwResult<bool> {
        let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        if let Some(row) = self.conn.query_one(
            "SELECT id, is_archived FROM archived_book WHERE user_id = ? AND book_id = ? LIMIT 1",
            &[SqlValue::Integer(user_id), SqlValue::Integer(book_id)],
        )? {
            let id = row[0].as_i64().unwrap_or(0);
            let next = !row[1].as_bool().unwrap_or(false);
            self.conn.execute(
                "UPDATE archived_book SET is_archived = ?, last_modified = ? WHERE id = ?",
                &[SqlValue::Integer(if next { 1 } else { 0 }), SqlValue::Text(now), SqlValue::Integer(id)],
            )?;
            Ok(next)
        } else {
            self.conn.execute(
                "INSERT INTO archived_book (user_id, book_id, is_archived, last_modified) VALUES (?, ?, 1, ?)",
                &[SqlValue::Integer(user_id), SqlValue::Integer(book_id), SqlValue::Text(now)],
            )?;
            Ok(true)
        }
    }

    pub fn get_archived_book_ids(&self, user_id: i64) -> CwResult<Vec<i64>> {
        let rows = self.conn.query_rows(
            "SELECT book_id FROM archived_book WHERE user_id = ? AND is_archived = 1",
            &[SqlValue::Integer(user_id)],
        )?;
        Ok(rows.into_iter().filter_map(|r| r[0].as_i64()).collect())
    }

    pub fn get_download_book_ids(&self, user_id: i64) -> CwResult<Vec<i64>> {
        let rows = self.conn.query_rows(
            "SELECT book_id FROM downloads WHERE user_id = ? ORDER BY id DESC",
            &[SqlValue::Integer(user_id)],
        )?;
        Ok(rows.into_iter().filter_map(|r| r[0].as_i64()).collect())
    }

    pub fn save_bookmark(&self, user_id: i64, book_id: i64, format: &str, key: &str) -> CwResult<()> {
        if let Some(row) = self.conn.query_one(
            "SELECT id FROM bookmark WHERE user_id = ? AND book_id = ? AND lower(format) = lower(?) LIMIT 1",
            &[SqlValue::Integer(user_id), SqlValue::Integer(book_id), SqlValue::Text(format.to_string())],
        )? {
            let id = row[0].as_i64().unwrap_or(0);
            self.conn.execute(
                "UPDATE bookmark SET bookmark_key = ? WHERE id = ?",
                &[SqlValue::Text(key.to_string()), SqlValue::Integer(id)],
            )?;
        } else {
            self.conn.execute(
                "INSERT INTO bookmark (user_id, book_id, format, bookmark_key) VALUES (?, ?, ?, ?)",
                &[
                    SqlValue::Integer(user_id),
                    SqlValue::Integer(book_id),
                    SqlValue::Text(format.to_uppercase()),
                    SqlValue::Text(key.to_string()),
                ],
            )?;
        }
        Ok(())
    }

    pub fn get_bookmark(&self, user_id: i64, book_id: i64, format: &str) -> CwResult<Option<String>> {
        let row = self.conn.query_one(
            "SELECT bookmark_key FROM bookmark WHERE user_id = ? AND book_id = ? AND lower(format) = lower(?) LIMIT 1",
            &[SqlValue::Integer(user_id), SqlValue::Integer(book_id), SqlValue::Text(format.to_string())],
        )?;
        Ok(row.and_then(|r| r[0].as_string()))
    }

    pub fn save_config(&self, cfg: &AppConfig) -> CwResult<()> {
        self.conn.execute(
            "UPDATE settings SET \
             mail_server = ?, mail_port = ?, mail_use_ssl = ?, mail_login = ?, \
             mail_password_e = COALESCE(?, mail_password_e), mail_from = ?, mail_size = ?, \
             mail_server_type = ?, mail_gmail_token = ?, \
             config_calibre_dir = COALESCE(?, config_calibre_dir), \
             config_calibre_uuid = COALESCE(?, config_calibre_uuid), \
             config_calibre_split = ?, config_calibre_split_dir = COALESCE(?, config_calibre_split_dir), \
             config_port = ?, config_external_port = ?, config_kobo_sync_limit = ?, \
             config_certfile = COALESCE(?, config_certfile), config_keyfile = COALESCE(?, config_keyfile), \
             config_trustedhosts = ?, config_calibre_web_title = ?, \
             config_books_per_page = ?, config_random_books = ?, config_authors_max = ?, \
             config_read_column = ?, config_title_regex = ?, config_theme = ?, \
             config_log_level = ?, config_logfile = ?, config_access_log = ?, config_access_logfile = ?, \
             config_uploading = ?, config_anonbrowse = ?, config_public_reg = ?, \
             config_remote_login = ?, config_kobo_sync = ?, config_default_role = ?, \
             config_default_show = ?, config_default_language = ?, config_default_locale = ?, \
             config_columns_to_ignore = COALESCE(?, config_columns_to_ignore), \
             config_denied_tags = ?, config_allowed_tags = ?, \
             config_restricted_column = ?, config_denied_column_value = ?, config_allowed_column_value = ?, \
             config_use_google_drive = ?, config_google_drive_folder = COALESCE(?, config_google_drive_folder), \
             config_google_drive_watch_changes_response = ?, \
             config_use_goodreads = ?, config_goodreads_api_key = COALESCE(?, config_goodreads_api_key), \
             config_googlebooks_api_key = ?, config_register_email = ?, config_login_type = ?, \
             config_kobo_proxy = ?, \
             config_kepubifypath = COALESCE(?, config_kepubifypath), \
             config_converterpath = COALESCE(?, config_converterpath), \
             config_binariesdir = COALESCE(?, config_binariesdir), \
             config_calibre = COALESCE(?, config_calibre), \
             config_rarfile_location = COALESCE(?, config_rarfile_location), \
             config_upload_formats = ?, config_unicode_filename = ?, config_embed_metadata = ?, \
             config_updatechannel = ?, \
             config_reverse_proxy_login_header_name = COALESCE(?, config_reverse_proxy_login_header_name), \
             config_reverse_proxy_use_shared_secret = ?, \
             config_reverse_proxy_login_secret_header_name = ?, \
             config_reverse_proxy_login_header_secret_e = COALESCE(?, config_reverse_proxy_login_header_secret_e), \
             config_reverse_proxy_trusted_ips = ?, config_allow_reverse_proxy_header_login = ?, \
             config_ldap_provider_url = ?, config_ldap_port = ?, config_ldap_authentication = ?, \
             config_ldap_serv_username = ?, config_ldap_serv_password_e = COALESCE(?, config_ldap_serv_password_e), \
             config_ldap_encryption = ?, config_ldap_cacert_path = ?, config_ldap_cert_path = ?, \
             config_ldap_key_path = ?, config_ldap_dn = ?, config_ldap_user_object = ?, \
             config_ldap_member_user_object = ?, config_ldap_openldap = ?, \
             config_ldap_group_object_filter = ?, config_ldap_group_members_field = ?, config_ldap_group_name = ?, \
             schedule_start_time = ?, schedule_duration = ?, \
             schedule_generate_book_covers = ?, schedule_generate_series_covers = ?, \
             schedule_reconnect = ?, schedule_metadata_backup = ?, \
             config_password_policy = ?, config_password_min_length = ?, \
             config_password_number = ?, config_password_lower = ?, config_password_upper = ?, \
             config_password_character = ?, config_password_special = ?, \
             config_session = ?, config_ratelimiter = ?, \
             config_limiter_uri = ?, config_limiter_options = ?, config_check_extensions = ? \
             WHERE id = (SELECT id FROM settings LIMIT 1)",
            &[
                SqlValue::Text(cfg.mail_server.clone()),
                SqlValue::Integer(cfg.mail_port),
                SqlValue::Integer(cfg.mail_use_ssl),
                SqlValue::Text(cfg.mail_login.clone()),
                cfg.mail_password_e.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Text(cfg.mail_from.clone()),
                SqlValue::Integer(cfg.mail_size),
                SqlValue::Integer(cfg.mail_server_type),
                SqlValue::Text(cfg.mail_gmail_token.clone()),
                cfg.config_calibre_dir.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                cfg.config_calibre_uuid.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Integer(if cfg.config_calibre_split { 1 } else { 0 }),
                cfg.config_calibre_split_dir.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Integer(cfg.config_port as i64),
                SqlValue::Integer(cfg.config_external_port as i64),
                SqlValue::Integer(cfg.config_kobo_sync_limit),
                cfg.config_certfile.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                cfg.config_keyfile.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Text(cfg.config_trustedhosts.clone()),
                SqlValue::Text(cfg.config_calibre_web_title.clone()),
                SqlValue::Integer(cfg.config_books_per_page),
                SqlValue::Integer(cfg.config_random_books),
                SqlValue::Integer(cfg.config_authors_max),
                SqlValue::Integer(cfg.config_read_column),
                SqlValue::Text(cfg.config_title_regex.clone()),
                SqlValue::Integer(cfg.config_theme),
                SqlValue::Integer(cfg.config_log_level),
                SqlValue::Text(cfg.config_logfile.clone()),
                SqlValue::Integer(cfg.config_access_log),
                SqlValue::Text(cfg.config_access_logfile.clone()),
                SqlValue::Integer(cfg.config_uploading),
                SqlValue::Integer(cfg.config_anonbrowse),
                SqlValue::Integer(cfg.config_public_reg),
                SqlValue::Integer(if cfg.config_remote_login { 1 } else { 0 }),
                SqlValue::Integer(if cfg.config_kobo_sync { 1 } else { 0 }),
                SqlValue::Integer(cfg.config_default_role),
                SqlValue::Integer(cfg.config_default_show),
                SqlValue::Text(cfg.config_default_language.clone()),
                SqlValue::Text(cfg.config_default_locale.clone()),
                cfg.config_columns_to_ignore.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Text(cfg.config_denied_tags.clone()),
                SqlValue::Text(cfg.config_allowed_tags.clone()),
                SqlValue::Integer(cfg.config_restricted_column),
                SqlValue::Text(cfg.config_denied_column_value.clone()),
                SqlValue::Text(cfg.config_allowed_column_value.clone()),
                SqlValue::Integer(if cfg.config_use_google_drive { 1 } else { 0 }),
                cfg.config_google_drive_folder.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Text(cfg.config_google_drive_watch_changes_response.clone()),
                SqlValue::Integer(if cfg.config_use_goodreads { 1 } else { 0 }),
                cfg.config_goodreads_api_key.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Text(cfg.config_googlebooks_api_key.clone()),
                SqlValue::Integer(if cfg.config_register_email { 1 } else { 0 }),
                SqlValue::Integer(cfg.config_login_type),
                SqlValue::Integer(if cfg.config_kobo_proxy { 1 } else { 0 }),
                cfg.config_kepubifypath.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                cfg.config_converterpath.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                cfg.config_binariesdir.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                cfg.config_calibre.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                cfg.config_rarfile_location.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Text(cfg.config_upload_formats.clone()),
                SqlValue::Integer(if cfg.config_unicode_filename { 1 } else { 0 }),
                SqlValue::Integer(if cfg.config_embed_metadata { 1 } else { 0 }),
                SqlValue::Integer(cfg.config_updatechannel),
                cfg.config_reverse_proxy_login_header_name.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Integer(if cfg.config_reverse_proxy_use_shared_secret { 1 } else { 0 }),
                SqlValue::Text(cfg.config_reverse_proxy_login_secret_header_name.clone()),
                cfg.config_reverse_proxy_login_header_secret_e.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Text(cfg.config_reverse_proxy_trusted_ips.clone()),
                SqlValue::Integer(if cfg.config_allow_reverse_proxy_header_login { 1 } else { 0 }),
                SqlValue::Text(cfg.config_ldap_provider_url.clone()),
                SqlValue::Integer(cfg.config_ldap_port as i64),
                SqlValue::Integer(cfg.config_ldap_authentication),
                SqlValue::Text(cfg.config_ldap_serv_username.clone()),
                cfg.config_ldap_serv_password_e.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null),
                SqlValue::Integer(cfg.config_ldap_encryption),
                SqlValue::Text(cfg.config_ldap_cacert_path.clone()),
                SqlValue::Text(cfg.config_ldap_cert_path.clone()),
                SqlValue::Text(cfg.config_ldap_key_path.clone()),
                SqlValue::Text(cfg.config_ldap_dn.clone()),
                SqlValue::Text(cfg.config_ldap_user_object.clone()),
                SqlValue::Text(cfg.config_ldap_member_user_object.clone()),
                SqlValue::Integer(if cfg.config_ldap_openldap { 1 } else { 0 }),
                SqlValue::Text(cfg.config_ldap_group_object_filter.clone()),
                SqlValue::Text(cfg.config_ldap_group_members_field.clone()),
                SqlValue::Text(cfg.config_ldap_group_name.clone()),
                SqlValue::Integer(cfg.schedule_start_time),
                SqlValue::Integer(cfg.schedule_duration),
                SqlValue::Integer(if cfg.schedule_generate_book_covers { 1 } else { 0 }),
                SqlValue::Integer(if cfg.schedule_generate_series_covers { 1 } else { 0 }),
                SqlValue::Integer(if cfg.schedule_reconnect { 1 } else { 0 }),
                SqlValue::Integer(if cfg.schedule_metadata_backup { 1 } else { 0 }),
                SqlValue::Integer(if cfg.config_password_policy { 1 } else { 0 }),
                SqlValue::Integer(cfg.config_password_min_length as i64),
                SqlValue::Integer(if cfg.config_password_number { 1 } else { 0 }),
                SqlValue::Integer(if cfg.config_password_lower { 1 } else { 0 }),
                SqlValue::Integer(if cfg.config_password_upper { 1 } else { 0 }),
                SqlValue::Integer(if cfg.config_password_character { 1 } else { 0 }),
                SqlValue::Integer(if cfg.config_password_special { 1 } else { 0 }),
                SqlValue::Integer(cfg.config_session),
                SqlValue::Integer(if cfg.config_ratelimiter { 1 } else { 0 }),
                SqlValue::Text(cfg.config_limiter_uri.clone()),
                SqlValue::Text(cfg.config_limiter_options.clone()),
                SqlValue::Integer(if cfg.config_check_extensions { 1 } else { 0 }),
            ],
        )?;
        Ok(())
    }

    pub fn get_or_create_kobo_token(&self, user_id: i64, token: &str) -> CwResult<String> {
        if let Some(row) = self.conn.query_one(
            "SELECT auth_token FROM remote_auth_token WHERE user_id = ? AND token_type = 1 LIMIT 1",
            &[SqlValue::Integer(user_id)],
        )? {
            if let Some(existing) = row[0].as_string() {
                if !existing.is_empty() {
                    return Ok(existing);
                }
            }
        }
        let exp = (Utc::now() + Duration::days(3650))
            .naive_utc()
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        self.conn.execute(
            "INSERT INTO remote_auth_token (auth_token, user_id, verified, expiration, token_type, request_ip, request_user_agent) VALUES (?, ?, 1, ?, 1, '', 'kobo')",
            &[SqlValue::Text(token.to_string()), SqlValue::Integer(user_id), SqlValue::Text(exp)],
        )?;
        Ok(token.to_string())
    }

    pub fn find_user_by_kobo_token(&self, token: &str) -> CwResult<Option<User>> {
        let Some(row) = self.conn.query_one(
            "SELECT user_id FROM remote_auth_token WHERE auth_token = ? AND token_type = 1 LIMIT 1",
            &[SqlValue::Text(token.to_string())],
        )? else {
            return Ok(None);
        };
        let Some(uid) = row[0].as_i64() else {
            return Ok(None);
        };
        self.find_user_by_id(uid)
    }

    pub fn delete_kobo_token(&self, user_id: i64) -> CwResult<()> {
        self.conn.execute(
            "DELETE FROM remote_auth_token WHERE user_id = ? AND token_type = 1",
            &[SqlValue::Integer(user_id)],
        )?;
        Ok(())
    }

    pub fn get_kobo_synced_book_ids(&self, user_id: i64) -> CwResult<Vec<i64>> {
        let rows = self.conn.query_rows(
            "SELECT book_id FROM kobo_synced_books WHERE user_id = ?",
            &[SqlValue::Integer(user_id)],
        )?;
        Ok(rows.into_iter().filter_map(|r| r[0].as_i64()).collect())
    }

    pub fn mark_kobo_synced(&self, user_id: i64, book_id: i64) -> CwResult<()> {
        let exists = self.conn.query_one(
            "SELECT 1 FROM kobo_synced_books WHERE user_id = ? AND book_id = ? LIMIT 1",
            &[SqlValue::Integer(user_id), SqlValue::Integer(book_id)],
        )?;
        if exists.is_none() {
            self.conn.execute(
                "INSERT INTO kobo_synced_books (user_id, book_id) VALUES (?, ?)",
                &[SqlValue::Integer(user_id), SqlValue::Integer(book_id)],
            )?;
        }
        Ok(())
    }

    pub fn clear_kobo_synced(&self, user_id: i64) -> CwResult<()> {
        self.conn.execute(
            "DELETE FROM kobo_synced_books WHERE user_id = ?",
            &[SqlValue::Integer(user_id)],
        )?;
        Ok(())
    }

    pub fn clear_all_kobo_synced(&self) -> CwResult<i32> {
        self.conn.execute("DELETE FROM kobo_synced_books", &[])
    }

    pub fn get_registration_domains(&self, allow: i64) -> CwResult<Vec<(i64, String)>> {
        let rows = self.conn.query_rows(
            "SELECT id, domain FROM registration WHERE allow = ? ORDER BY domain",
            &[SqlValue::Integer(allow)],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| (r[0].as_i64().unwrap_or(0), r[1].as_string().unwrap_or_default()))
            .collect())
    }

    pub fn add_registration_domain(&self, domain: &str, allow: i64) -> CwResult<i64> {
        self.conn.execute_insert(
            "INSERT INTO registration (domain, allow) VALUES (?, ?)",
            &[SqlValue::Text(domain.to_string()), SqlValue::Integer(allow)],
        )
    }

    pub fn update_registration_domain(&self, id: i64, domain: &str, allow: i64) -> CwResult<bool> {
        let changed = self.conn.execute(
            "UPDATE registration SET domain = ?, allow = ? WHERE id = ?",
            &[SqlValue::Text(domain.to_string()), SqlValue::Integer(allow), SqlValue::Integer(id)],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_registration_domain(&self, id: i64) -> CwResult<bool> {
        let changed = self.conn.execute(
            "DELETE FROM registration WHERE id = ?",
            &[SqlValue::Integer(id)],
        )?;
        Ok(changed > 0)
    }

    pub fn update_user_tag_restrictions(&self, user_id: i64, allowed_tags: &str, denied_tags: &str) -> CwResult<()> {
        self.conn.execute(
            "UPDATE user SET allowed_tags = ?, denied_tags = ? WHERE id = ?",
            &[
                SqlValue::Text(allowed_tags.to_string()),
                SqlValue::Text(denied_tags.to_string()),
                SqlValue::Integer(user_id),
            ],
        )?;
        Ok(())
    }

    pub fn update_global_tag_restrictions(&self, allowed_tags: &str, denied_tags: &str) -> CwResult<()> {
        self.conn.execute(
            "UPDATE settings SET config_allowed_tags = ?, config_denied_tags = ? WHERE id = (SELECT id FROM settings LIMIT 1)",
            &[
                SqlValue::Text(allowed_tags.to_string()),
                SqlValue::Text(denied_tags.to_string()),
            ],
        )?;
        Ok(())
    }

    pub fn ping(&self) -> CwResult<()> {
        self.conn
            .query_one("SELECT 1", &[])?
            .ok_or_else(|| CwError::Database("app.db ping returned no rows".into()))?;
        Ok(())
    }

    /// Clean expired remote login tokens and expired user sessions.
    /// Mirrors `cps/tasks/clean.py` and `cps/services/background_scheduler.py`.
    pub fn cleanup_expired(&self) -> CwResult<(i32, i32)> {
        let now_str = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        let tokens = self.conn.execute(
            "DELETE FROM remote_auth_token WHERE expiration < ? AND token_type != 1",
            &[SqlValue::Text(now_str)],
        )?;
        let now_ts = Utc::now().timestamp();
        let sessions = self.conn.execute(
            "DELETE FROM user_session WHERE expiry > 0 AND expiry < ?",
            &[SqlValue::Integer(now_ts)],
        )?;
        Ok((tokens, sessions))
    }

    pub fn get_oauth_provider(&self, provider_name: &str) -> CwResult<Option<(i64, String, String, bool)>> {
        self.ensure_default_oauth_providers()?;
        let row = self.conn.query_one(
            "SELECT id, oauth_client_id, oauth_client_secret, active FROM oauthProvider WHERE lower(provider_name) = lower(?) LIMIT 1",
            &[SqlValue::Text(provider_name.to_string())],
        )?;
        Ok(row.map(|r| {
            (
                r[0].as_i64().unwrap_or(0),
                r[1].as_string().unwrap_or_default(),
                r[2].as_string().unwrap_or_default(),
                r[3].as_bool().unwrap_or(false),
            )
        }))
    }

    pub fn ensure_default_oauth_providers(&self) -> CwResult<()> {
        if let Some(row) = self.conn.query_one("SELECT COUNT(*) FROM oauthProvider", &[])? {
            if row[0].as_i64().unwrap_or(0) == 0 {
                self.conn.execute(
                    "INSERT INTO oauthProvider (provider_name, oauth_client_id, oauth_client_secret, active) VALUES ('github', '', '', 0)",
                    &[],
                )?;
                self.conn.execute(
                    "INSERT INTO oauthProvider (provider_name, oauth_client_id, oauth_client_secret, active) VALUES ('google', '', '', 0)",
                    &[],
                )?;
            }
        }
        Ok(())
    }

    fn ensure_oauth_link_table(&self) -> CwResult<()> {
        // Mirrors Flask-Dance's `flask_dance_oauth` / `oauth` link table created on demand in Python.
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS flask_dance_oauth (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                provider VARCHAR(50) NOT NULL,
                created_at DATETIME NOT NULL,
                token JSON NOT NULL,
                provider_user_id VARCHAR(256) NOT NULL,
                user_id INTEGER REFERENCES user(id),
                UNIQUE(provider, provider_user_id)
            );",
        )
    }

    pub fn find_user_by_oauth(&self, provider_id: i64, provider_user_id: &str) -> CwResult<Option<User>> {
        self.ensure_oauth_link_table()?;
        let row = self.conn.query_one(
            "SELECT user_id FROM flask_dance_oauth WHERE provider = ? AND provider_user_id = ? LIMIT 1",
            &[
                SqlValue::Text(provider_id.to_string()),
                SqlValue::Text(provider_user_id.to_string()),
            ],
        )?;
        let Some(uid) = row.and_then(|r| r[0].as_i64()) else {
            return Ok(None);
        };
        self.find_user_by_id(uid)
    }

    pub fn upsert_oauth_link(
        &self,
        provider_id: i64,
        provider_user_id: &str,
        user_id: i64,
        token_json: &str,
    ) -> CwResult<()> {
        self.ensure_oauth_link_table()?;
        let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        let pid = provider_id.to_string();
        if let Some(row) = self.conn.query_one(
            "SELECT id FROM flask_dance_oauth WHERE provider = ? AND provider_user_id = ? LIMIT 1",
            &[SqlValue::Text(pid.clone()), SqlValue::Text(provider_user_id.to_string())],
        )? {
            let id = row[0].as_i64().unwrap_or(0);
            self.conn.execute(
                "UPDATE flask_dance_oauth SET user_id = ?, token = ?, created_at = ? WHERE id = ?",
                &[
                    SqlValue::Integer(user_id),
                    SqlValue::Text(token_json.to_string()),
                    SqlValue::Text(now),
                    SqlValue::Integer(id),
                ],
            )?;
        } else {
            self.conn.execute(
                "INSERT INTO flask_dance_oauth (provider, created_at, token, provider_user_id, user_id) VALUES (?, ?, ?, ?, ?)",
                &[
                    SqlValue::Text(pid),
                    SqlValue::Text(now),
                    SqlValue::Text(token_json.to_string()),
                    SqlValue::Text(provider_user_id.to_string()),
                    SqlValue::Integer(user_id),
                ],
            )?;
        }
        Ok(())
    }

    pub fn unlink_oauth_provider(&self, provider_id: i64, user_id: i64) -> CwResult<bool> {
        self.ensure_oauth_link_table()?;
        let changed = self.conn.execute(
            "DELETE FROM flask_dance_oauth WHERE provider = ? AND user_id = ?",
            &[SqlValue::Text(provider_id.to_string()), SqlValue::Integer(user_id)],
        )?;
        Ok(changed > 0)
    }

    pub fn ensure_oauth_provider_row(&self, provider_name: &str) -> CwResult<i64> {
        self.ensure_default_oauth_providers()?;
        if let Some(row) = self.conn.query_one(
            "SELECT id FROM oauthProvider WHERE lower(provider_name) = lower(?) LIMIT 1",
            &[SqlValue::Text(provider_name.to_string())],
        )? {
            return Ok(row[0].as_i64().unwrap_or(0));
        }
        self.conn.execute_insert(
            "INSERT INTO oauthProvider (provider_name, oauth_client_id, oauth_client_secret, active) VALUES (?, '', '', 0)",
            &[SqlValue::Text(provider_name.to_string())],
        )
    }

    pub fn is_oauth_linked(&self, provider_id: i64, user_id: i64) -> CwResult<bool> {
        self.ensure_oauth_link_table()?;
        let row = self.conn.query_one(
            "SELECT 1 FROM flask_dance_oauth WHERE provider = ? AND user_id = ? LIMIT 1",
            &[SqlValue::Text(provider_id.to_string()), SqlValue::Integer(user_id)],
        )?;
        Ok(row.is_some())
    }

    // ---------- KOReader Sync Server (`kosync_user` & `kosync_progress`) ----------

    fn ensure_kosync_tables(&self) -> CwResult<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS kosync_user (
                username TEXT PRIMARY KEY,
                auth_key TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS kosync_progress (
                username TEXT NOT NULL,
                document TEXT NOT NULL,
                progress TEXT NOT NULL,
                percentage REAL NOT NULL,
                device TEXT NOT NULL,
                device_id TEXT,
                timestamp INTEGER NOT NULL,
                PRIMARY KEY (username, document)
            );",
        )
    }

    pub fn kosync_create_user(&self, username: &str, auth_key: &str) -> CwResult<bool> {
        self.ensure_kosync_tables()?;
        let now = Utc::now().timestamp();
        let changed = self.conn.execute(
            "INSERT OR IGNORE INTO kosync_user (username, auth_key, created_at) VALUES (?, ?, ?)",
            &[
                SqlValue::Text(username.to_string()),
                SqlValue::Text(auth_key.to_string()),
                SqlValue::Integer(now),
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn kosync_upsert_user(&self, username: &str, auth_key: &str) -> CwResult<()> {
        self.ensure_kosync_tables()?;
        let now = Utc::now().timestamp();
        self.conn.execute(
            "INSERT INTO kosync_user (username, auth_key, created_at) VALUES (?, ?, ?) \
             ON CONFLICT(username) DO UPDATE SET auth_key = excluded.auth_key",
            &[
                SqlValue::Text(username.to_string()),
                SqlValue::Text(auth_key.to_string()),
                SqlValue::Integer(now),
            ],
        )?;
        Ok(())
    }

    pub fn kosync_get_auth_key(&self, username: &str) -> CwResult<Option<String>> {
        self.ensure_kosync_tables()?;
        let row = self.conn.query_one(
            "SELECT auth_key FROM kosync_user WHERE username = ? LIMIT 1",
            &[SqlValue::Text(username.to_string())],
        )?;
        Ok(row.and_then(|r| r[0].as_string()))
    }

    /// Update password key atomically only when `current_key` matches.
    pub fn kosync_update_password(&self, username: &str, current_key: &str, new_key: &str) -> CwResult<bool> {
        self.ensure_kosync_tables()?;
        let changed = self.conn.execute(
            "UPDATE kosync_user SET auth_key = ? WHERE username = ? AND auth_key = ?",
            &[
                SqlValue::Text(new_key.to_string()),
                SqlValue::Text(username.to_string()),
                SqlValue::Text(current_key.to_string()),
            ],
        )?;
        Ok(changed > 0)
    }

    /// Delete KOReader account & all its reading progress.
    /// Returns: `Ok(Some(true))` = deleted, `Ok(Some(false))` = wrong key, `Ok(None)` = account absent (orphans cleaned).
    pub fn kosync_delete_user(&self, username: &str, current_key: &str) -> CwResult<Option<bool>> {
        self.ensure_kosync_tables()?;
        let Some(stored) = self.kosync_get_auth_key(username)? else {
            let _ = self.conn.execute(
                "DELETE FROM kosync_progress WHERE username = ?",
                &[SqlValue::Text(username.to_string())],
            );
            return Ok(None);
        };
        if !constant_time_eq(stored.as_bytes(), current_key.as_bytes()) {
            return Ok(Some(false));
        }
        let _ = self.conn.execute(
            "DELETE FROM kosync_progress WHERE username = ?",
            &[SqlValue::Text(username.to_string())],
        );
        self.conn.execute(
            "DELETE FROM kosync_user WHERE username = ?",
            &[SqlValue::Text(username.to_string())],
        )?;
        Ok(Some(true))
    }

    /// Force-delete a KOReader account for a logged-in Calibre-Web user.
    pub fn kosync_delete_user_unchecked(&self, username: &str) -> CwResult<bool> {
        self.ensure_kosync_tables()?;
        let _ = self.conn.execute(
            "DELETE FROM kosync_progress WHERE username = ?",
            &[SqlValue::Text(username.to_string())],
        );
        let changed = self.conn.execute(
            "DELETE FROM kosync_user WHERE username = ?",
            &[SqlValue::Text(username.to_string())],
        )?;
        Ok(changed > 0)
    }

    pub fn kosync_put_progress(
        &self,
        username: &str,
        auth_key: &str,
        document: &str,
        progress: &str,
        percentage: f64,
        device: &str,
        device_id: Option<&str>,
    ) -> CwResult<Option<i64>> {
        self.ensure_kosync_tables()?;
        let Some(stored) = self.kosync_get_auth_key(username)? else {
            return Ok(None);
        };
        if !constant_time_eq(stored.as_bytes(), auth_key.as_bytes()) {
            return Ok(None);
        }
        let ts = Utc::now().timestamp();
        self.conn.execute(
            "INSERT INTO kosync_progress (username, document, progress, percentage, device, device_id, timestamp) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(username, document) DO UPDATE SET \
               progress = excluded.progress, \
               percentage = excluded.percentage, \
               device = excluded.device, \
               device_id = COALESCE(excluded.device_id, kosync_progress.device_id), \
               timestamp = excluded.timestamp",
            &[
                SqlValue::Text(username.to_string()),
                SqlValue::Text(document.to_string()),
                SqlValue::Text(progress.to_string()),
                SqlValue::Float(percentage),
                SqlValue::Text(device.to_string()),
                device_id.map(|s| SqlValue::Text(s.to_string())).unwrap_or(SqlValue::Null),
                SqlValue::Integer(ts),
            ],
        )?;
        Ok(Some(ts))
    }

    pub fn kosync_get_progress(&self, username: &str, document: &str) -> CwResult<Option<(String, f64, String, Option<String>, i64)>> {
        self.ensure_kosync_tables()?;
        let row = self.conn.query_one(
            "SELECT progress, percentage, device, device_id, timestamp FROM kosync_progress WHERE username = ? AND document = ? LIMIT 1",
            &[SqlValue::Text(username.to_string()), SqlValue::Text(document.to_string())],
        )?;
        Ok(row.map(|r| {
            (
                r[0].as_string().unwrap_or_default(),
                r[1].as_f64().unwrap_or(0.0),
                r[2].as_string().unwrap_or_default(),
                r[3].as_string(),
                r[4].as_i64().unwrap_or(0),
            )
        }))
    }

    pub fn kosync_list_progress(&self, username: &str) -> CwResult<Vec<(String, String, f64, String, Option<String>, i64)>> {
        self.ensure_kosync_tables()?;
        let rows = self.conn.query_rows(
            "SELECT document, progress, percentage, device, device_id, timestamp FROM kosync_progress WHERE username = ? ORDER BY timestamp DESC LIMIT 200",
            &[SqlValue::Text(username.to_string())],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                (
                    r[0].as_string().unwrap_or_default(),
                    r[1].as_string().unwrap_or_default(),
                    r[2].as_f64().unwrap_or(0.0),
                    r[3].as_string().unwrap_or_default(),
                    r[4].as_string(),
                    r[5].as_i64().unwrap_or(0),
                )
            })
            .collect())
    }

    pub fn kosync_enabled(&self) -> bool {
        match self.get_extra_setting("kosync_enabled").ok().flatten().as_deref() {
            Some("0") | Some("false") => false,
            _ => true,
        }
    }

    pub fn set_kosync_enabled(&self, enabled: bool) -> CwResult<()> {
        self.set_extra_setting("kosync_enabled", if enabled { "1" } else { "0" })
    }

    /// Authorize a KOSync request against either the legacy account password (`kosync_user`)
    /// or any active per-device sync password (`kosync_device_password`).
    pub fn kosync_authorize_key(&self, username: &str, auth_key: &str, device: Option<&str>) -> bool {
        let auth_key_norm = auth_key.trim().to_ascii_lowercase();
        let user_trim = username.trim();
        if let Ok(Some(stored)) = self.kosync_get_auth_key(user_trim) {
            let stored_norm = stored.trim().to_ascii_lowercase();
            if constant_time_eq(stored_norm.as_bytes(), auth_key_norm.as_bytes()) {
                return true;
            }
        }
        let Ok(rows) = self.conn.query_rows(
            "SELECT id, auth_key FROM kosync_device_password WHERE username = ? COLLATE NOCASE",
            &[SqlValue::Text(user_trim.to_string())],
        ) else {
            return false;
        };
        for r in rows {
            let id = r[0].as_i64().unwrap_or(0);
            let stored = r[1].as_string().unwrap_or_default();
            let stored_norm = stored.trim().to_ascii_lowercase();
            if constant_time_eq(stored_norm.as_bytes(), auth_key_norm.as_bytes()) {
                let ts = Utc::now().timestamp();
                let dev = device.unwrap_or("").trim().to_string();
                if dev.is_empty() {
                    let _ = self.conn.execute(
                        "UPDATE kosync_device_password SET last_used_at = ? WHERE id = ?",
                        &[SqlValue::Integer(ts), SqlValue::Integer(id)],
                    );
                } else {
                    let _ = self.conn.execute(
                        "UPDATE kosync_device_password SET last_used_at = ?, last_device = ? WHERE id = ?",
                        &[SqlValue::Integer(ts), SqlValue::Text(dev), SqlValue::Integer(id)],
                    );
                }
                return true;
            }
        }
        false
    }

    pub fn kosync_has_any_auth(&self, user_id: i64, username: &str) -> bool {
        if self.kosync_get_auth_key(username).ok().flatten().is_some() {
            return true;
        }
        self.conn
            .query_one(
                "SELECT 1 FROM kosync_device_password WHERE user_id = ? LIMIT 1",
                &[SqlValue::Integer(user_id)],
            )
            .ok()
            .flatten()
            .is_some()
    }

    pub fn kosync_add_device_password(
        &self,
        user_id: i64,
        username: &str,
        name: &str,
        auth_key: &str,
    ) -> CwResult<(i64, i64)> {
        let ts = Utc::now().timestamp();
        let clean_name = {
            let s = name.trim();
            if s.is_empty() { "KOReader device" } else { s }
        };
        let id = self.conn.execute_insert(
            "INSERT INTO kosync_device_password (user_id, username, name, auth_key, created_at, last_device) \
             VALUES (?, ?, ?, ?, ?, '')",
            &[
                SqlValue::Integer(user_id),
                SqlValue::Text(username.to_string()),
                SqlValue::Text(clean_name.to_string()),
                SqlValue::Text(auth_key.to_string()),
                SqlValue::Integer(ts),
            ],
        )?;
        Ok((id, ts))
    }

    pub fn kosync_list_device_passwords(&self, user_id: i64) -> CwResult<Vec<serde_json::Value>> {
        let rows = self.conn.query_rows(
            "SELECT id, name, created_at, last_used_at, COALESCE(last_device, '') \
             FROM kosync_device_password WHERE user_id = ? ORDER BY created_at DESC, id DESC",
            &[SqlValue::Integer(user_id)],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "id": r[0].as_i64().unwrap_or(0),
                    "name": r[1].as_string().unwrap_or_default(),
                    "created_at": r[2].as_i64().unwrap_or(0),
                    "last_used_at": match &r[3] {
                        SqlValue::Integer(n) => serde_json::json!(n),
                        _ => serde_json::Value::Null,
                    },
                    "last_device": r[4].as_string().unwrap_or_default(),
                })
            })
            .collect())
    }

    pub fn kosync_rename_device_password(&self, user_id: i64, id: i64, name: &str) -> CwResult<bool> {
        let clean = name.trim();
        if clean.is_empty() {
            return Ok(false);
        }
        let changed = self.conn.execute(
            "UPDATE kosync_device_password SET name = ? WHERE id = ? AND user_id = ?",
            &[SqlValue::Text(clean.to_string()), SqlValue::Integer(id), SqlValue::Integer(user_id)],
        )?;
        Ok(changed > 0)
    }

    pub fn kosync_revoke_device_password(&self, user_id: i64, id: i64) -> CwResult<bool> {
        let changed = self.conn.execute(
            "DELETE FROM kosync_device_password WHERE id = ? AND user_id = ?",
            &[SqlValue::Integer(id), SqlValue::Integer(user_id)],
        )?;
        Ok(changed > 0)
    }

    pub fn kosync_put_progress_unchecked(
        &self,
        username: &str,
        document: &str,
        progress: &str,
        percentage: f64,
        device: &str,
        device_id: Option<&str>,
    ) -> CwResult<i64> {
        self.ensure_kosync_tables()?;
        let ts = Utc::now().timestamp();
        self.conn.execute(
            "INSERT INTO kosync_progress (username, document, progress, percentage, device, device_id, timestamp) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(username, document) DO UPDATE SET \
               progress = excluded.progress, \
               percentage = excluded.percentage, \
               device = excluded.device, \
               device_id = COALESCE(excluded.device_id, kosync_progress.device_id), \
               timestamp = excluded.timestamp",
            &[
                SqlValue::Text(username.to_string()),
                SqlValue::Text(document.to_string()),
                SqlValue::Text(progress.to_string()),
                SqlValue::Float(percentage),
                SqlValue::Text(device.to_string()),
                device_id.map(|s| SqlValue::Text(s.to_string())).unwrap_or(SqlValue::Null),
                SqlValue::Integer(ts),
            ],
        )?;
        Ok(ts)
    }

    pub fn kosync_link_document(&self, document: &str, book_id: i64, format: &str) {
        let ts = Utc::now().timestamp();
        let _ = self.conn.execute(
            "INSERT INTO kosync_document_link (document, book_id, format, updated_at) \
             VALUES (?, ?, ?, ?) \
             ON CONFLICT(document) DO UPDATE SET \
               book_id = excluded.book_id, format = excluded.format, updated_at = excluded.updated_at",
            &[
                SqlValue::Text(document.to_string()),
                SqlValue::Integer(book_id),
                SqlValue::Text(format.to_ascii_lowercase()),
                SqlValue::Integer(ts),
            ],
        );
    }

    pub fn kosync_find_book_by_document(&self, document: &str) -> Option<i64> {
        self.conn
            .query_one(
                "SELECT book_id FROM kosync_document_link WHERE document = ? LIMIT 1",
                &[SqlValue::Text(document.to_string())],
            )
            .ok()
            .flatten()
            .and_then(|r| r[0].as_i64())
    }

    pub fn kosync_unlink_document(&self, document: &str) -> CwResult<bool> {
        let changed = self.conn.execute(
            "DELETE FROM kosync_document_link WHERE document = ?",
            &[SqlValue::Text(document.to_string())],
        )?;
        Ok(changed > 0)
    }

    pub fn kosync_delete_progress(&self, username: &str, document: &str) -> CwResult<bool> {
        self.ensure_kosync_tables()?;
        let changed = self.conn.execute(
            "DELETE FROM kosync_progress WHERE username = ? AND document = ?",
            &[
                SqlValue::Text(username.to_string()),
                SqlValue::Text(document.to_string()),
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn kosync_delete_unlinked_progress(&self, username: &str) -> CwResult<usize> {
        self.ensure_kosync_tables()?;
        let changed = self.conn.execute(
            "DELETE FROM kosync_progress \
             WHERE username = ? \
               AND document NOT IN (SELECT document FROM kosync_document_link)",
            &[SqlValue::Text(username.to_string())],
        )?;
        Ok(changed.max(0) as usize)
    }

    pub fn kosync_latest_progress_for_book(
        &self,
        username: &str,
        book_id: i64,
        primary_doc: Option<&str>,
    ) -> Option<(String, f64, String, Option<String>, i64)> {
        self.ensure_kosync_tables().ok()?;
        let mut docs: Vec<String> = self
            .conn
            .query_rows(
                "SELECT document FROM kosync_document_link WHERE book_id = ?",
                &[SqlValue::Integer(book_id)],
            )
            .unwrap_or_default()
            .into_iter()
            .filter_map(|r| r[0].as_string())
            .collect();
        if let Some(p) = primary_doc {
            if !docs.iter().any(|d| d == p) {
                docs.push(p.to_string());
            }
        }
        let mut best: Option<(String, f64, String, Option<String>, i64)> = None;
        for doc in docs {
            if let Ok(Some(row)) = self.kosync_get_progress(username, &doc) {
                match best {
                    Some((_, _, _, _, old_ts)) if old_ts >= row.4 => {}
                    _ => best = Some(row),
                }
            }
        }
        best
    }

    pub fn kosync_documents_map(&self) -> std::collections::HashMap<String, i64> {
        self.conn
            .query_rows("SELECT document, book_id FROM kosync_document_link", &[])
            .unwrap_or_default()
            .into_iter()
            .map(|r| (r[0].as_string().unwrap_or_default(), r[1].as_i64().unwrap_or(0)))
            .collect()
    }

    pub fn set_book_read_progress_status(&self, user_id: i64, book_id: i64, percentage: f64) {
        let status = if percentage >= 0.99 {
            constants::READ_STATUS_FINISHED
        } else if percentage > 0.0 {
            constants::READ_STATUS_IN_PROGRESS
        } else {
            return;
        };
        let now = Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string();
        if let Ok(Some(row)) = self.conn.query_one(
            "SELECT id, read_status FROM book_read_link WHERE user_id = ? AND book_id = ? LIMIT 1",
            &[SqlValue::Integer(user_id), SqlValue::Integer(book_id)],
        ) {
            let id = row[0].as_i64().unwrap_or(0);
            let cur = row[1].as_i64().unwrap_or(0);
            // Do not downgrade Finished back to In Progress automatically
            if cur == constants::READ_STATUS_FINISHED && status != constants::READ_STATUS_FINISHED {
                return;
            }
            let _ = self.conn.execute(
                "UPDATE book_read_link SET read_status = ?, last_modified = ? WHERE id = ?",
                &[SqlValue::Integer(status), SqlValue::Text(now), SqlValue::Integer(id)],
            );
        } else {
            let _ = self.conn.execute(
                "INSERT INTO book_read_link (book_id, user_id, read_status, last_modified, last_time_started_reading, times_started_reading) \
                 VALUES (?, ?, ?, ?, ?, 1)",
                &[
                    SqlValue::Integer(book_id),
                    SqlValue::Integer(user_id),
                    SqlValue::Integer(status),
                    SqlValue::Text(now.clone()),
                    SqlValue::Text(now),
                ],
            );
        }
    }

    /// Return `{book_id: percent (0..=100)}` combining KOSync progress and Kobo bookmarks.
    pub fn reading_progress_for_books(
        &self,
        user_id: i64,
        username: &str,
        book_ids: &[i64],
    ) -> std::collections::HashMap<i64, f64> {
        use std::collections::{HashMap, HashSet};
        let wanted: HashSet<i64> = book_ids.iter().copied().collect();
        let mut best: HashMap<i64, (f64, i64)> = HashMap::new();
        if wanted.is_empty() {
            return HashMap::new();
        }

        // 1) KOSync progress mapped via kosync_document_link (or literal numeric book_id)
        let doc_map = self.kosync_documents_map();
        if let Ok(rows) = self.kosync_list_progress(username) {
            for (doc, _prog, pct, _dev, _did, ts) in rows {
                let bid_opt = doc_map
                    .get(&doc)
                    .copied()
                    .or_else(|| doc.parse::<i64>().ok());
                if let Some(bid) = bid_opt {
                    if wanted.contains(&bid) {
                        let p = (pct * 100.0).clamp(0.0, 100.0);
                        match best.get(&bid) {
                            Some(&(_, old_ts)) if old_ts >= ts => {}
                            _ => {
                                best.insert(bid, (p, ts));
                            }
                        }
                    }
                }
            }
        }

        // 2) Kobo bookmarks (progress_percent already 0..=100)
        if let Ok(rows) = self.conn.query_rows(
            "SELECT krs.book_id, kb.progress_percent, kb.last_modified \
             FROM kobo_reading_state krs \
             JOIN kobo_bookmark kb ON kb.kobo_reading_state_id = krs.id \
             WHERE krs.user_id = ? AND kb.progress_percent IS NOT NULL",
            &[SqlValue::Integer(user_id)],
        ) {
            for r in rows {
                let bid = r[0].as_i64().unwrap_or(0);
                if !wanted.contains(&bid) {
                    continue;
                }
                let p = r[1].as_f64().unwrap_or(0.0).clamp(0.0, 100.0);
                let ts = r[2]
                    .as_string()
                    .and_then(|s| chrono::NaiveDateTime::parse_from_str(&s[..s.len().min(19)], "%Y-%m-%d %H:%M:%S").ok())
                    .map(|dt| dt.and_utc().timestamp())
                    .unwrap_or(0);
                match best.get(&bid) {
                    Some(&(_, old_ts)) if old_ts >= ts => {}
                    _ => {
                        best.insert(bid, (p, ts));
                    }
                }
            }
        }

        best.into_iter()
            .map(|(bid, (p, _))| (bid, (p * 10.0).round() / 10.0))
            .collect()
    }

    pub fn kosync_connected_devices(&self, username: &str) -> Vec<serde_json::Value> {
        use std::collections::{HashMap, HashSet};
        let rows = self.kosync_list_progress(username).unwrap_or_default();
        let mut map: HashMap<String, (String, Option<String>, i64, HashSet<String>)> = HashMap::new();
        for (doc, _prog, _pct, device, device_id, ts) in rows {
            let key = device_id.clone().unwrap_or_else(|| device.clone());
            let entry = map
                .entry(key)
                .or_insert_with(|| (device.clone(), device_id.clone(), ts, HashSet::new()));
            if ts > entry.2 {
                entry.2 = ts;
                entry.0 = device;
            }
            entry.3.insert(doc);
        }
        let mut list: Vec<_> = map
            .into_values()
            .map(|(device, device_id, last_sync, docs)| {
                let is_web = device_id.as_deref() == Some("shelf-web");
                serde_json::json!({
                    "device": device,
                    "device_id": device_id,
                    "is_web": is_web,
                    "last_sync": last_sync,
                    "books": docs.len(),
                })
            })
            .collect();
        list.sort_by(|a, b| b["last_sync"].as_i64().cmp(&a["last_sync"].as_i64()));
        list
    }

    pub fn get_send_to_device_shelf(&self, user_id: i64) -> CwResult<Option<Shelf>> {
        let shelves = self.list_shelves_for_user(user_id)?;
        Ok(shelves
            .into_iter()
            .find(|s| s.user_id == user_id && s.name.eq_ignore_ascii_case("Send to device")))
    }

    pub fn ensure_send_to_device_shelf(&self, user_id: i64) -> CwResult<Shelf> {
        if let Some(existing) = self.get_send_to_device_shelf(user_id)? {
            return Ok(existing);
        }
        self.create_shelf(user_id, "Send to device", false)
    }

    pub fn get_extra_setting(&self, key: &str) -> CwResult<Option<String>> {
        let row = self.conn.query_one(
            "SELECT value FROM cw_rs_settings WHERE key = ? LIMIT 1",
            &[SqlValue::Text(key.to_string())],
        )?;
        Ok(row.and_then(|r| r[0].as_string()))
    }

    pub fn set_extra_setting(&self, key: &str, value: &str) -> CwResult<()> {
        self.conn.execute(
            "INSERT INTO cw_rs_settings (key, value) VALUES (?, ?) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            &[SqlValue::Text(key.to_string()), SqlValue::Text(value.to_string())],
        )?;
        Ok(())
    }

    /// Global default ebook conversion engine: `"auto"` (default), `"calibre"`, or `"boko"`.
    pub fn default_convert_engine(&self) -> String {
        match self.get_extra_setting("default_convert_engine").ok().flatten().as_deref() {
            Some("calibre") => "calibre".into(),
            Some("boko") => "boko".into(),
            _ => "auto".into(),
        }
    }

    pub fn set_default_convert_engine(&self, engine: &str) -> CwResult<String> {
        let norm = match engine.trim().to_ascii_lowercase().as_str() {
            "calibre" => "calibre",
            "boko" => "boko",
            _ => "auto",
        };
        self.set_extra_setting("default_convert_engine", norm)?;
        Ok(norm.to_string())
    }

    /// Optional public base URL (e.g. `https://books.example.com`) used when
    /// generating external links for OPDS, Kobo, KOReader/Readest, and OAuth callbacks.
    pub fn public_url(&self) -> String {
        let raw = self
            .get_extra_setting("public_url")
            .ok()
            .flatten()
            .unwrap_or_default();
        normalize_public_url(&raw).unwrap_or_default()
    }

    pub fn set_public_url(&self, url: &str) -> CwResult<String> {
        let norm = normalize_public_url(url)?;
        self.set_extra_setting("public_url", &norm)?;
        Ok(norm)
    }

    // ---------- IP Ban (failed-login protection, auto-unban) ----------

    pub fn ipban_config(&self) -> IpBanConfig {
        let get = |k: &str| self.get_extra_setting(k).ok().flatten();
        let enabled = get("ipban_enabled").map(|v| v != "0").unwrap_or(true);
        let max_attempts = get("ipban_max_attempts")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(5)
            .clamp(1, 100);
        let duration_hours = get("ipban_duration_hours")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(24)
            .clamp(1, 720);
        let window_minutes = get("ipban_window_minutes")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(30)
            .clamp(1, 1440);
        let trust_cloudflare = get("ipban_trust_cloudflare").map(|v| v == "1").unwrap_or(false);
        let whitelist = get("ipban_whitelist").unwrap_or_default();
        IpBanConfig {
            enabled,
            max_attempts,
            duration_hours,
            window_minutes,
            trust_cloudflare,
            whitelist,
        }
    }

    pub fn set_ipban_config(&self, cfg: &IpBanConfig) -> CwResult<IpBanConfig> {
        let norm = IpBanConfig {
            enabled: cfg.enabled,
            max_attempts: cfg.max_attempts.clamp(1, 100),
            duration_hours: cfg.duration_hours.clamp(1, 720),
            window_minutes: cfg.window_minutes.clamp(1, 1440),
            trust_cloudflare: cfg.trust_cloudflare,
            whitelist: cfg.whitelist.trim().to_string(),
        };
        self.set_extra_setting("ipban_enabled", if norm.enabled { "1" } else { "0" })?;
        self.set_extra_setting("ipban_max_attempts", &norm.max_attempts.to_string())?;
        self.set_extra_setting("ipban_duration_hours", &norm.duration_hours.to_string())?;
        self.set_extra_setting("ipban_window_minutes", &norm.window_minutes.to_string())?;
        self.set_extra_setting("ipban_trust_cloudflare", if norm.trust_cloudflare { "1" } else { "0" })?;
        self.set_extra_setting("ipban_whitelist", &norm.whitelist)?;
        Ok(norm)
    }

    /// Returns `Some(remaining_seconds)` if `ip` is currently banned.
    /// Automatically deletes expired bans so they self-release after the configured duration.
    pub fn ipban_check_banned(&self, ip: &str, now_ts: i64) -> Option<i64> {
        let ip = ip.trim();
        if ip.is_empty() || ip == "unknown" {
            return None;
        }
        let row = self
            .conn
            .query_one(
                "SELECT banned_until FROM cw_rs_ip_bans WHERE ip = ? LIMIT 1",
                &[SqlValue::Text(ip.to_string())],
            )
            .ok()??;
        let banned_until = row[0].as_i64().unwrap_or(0);
        if banned_until > now_ts {
            Some(banned_until - now_ts)
        } else if banned_until > 0 {
            // Ban expired: auto-unban cleanly.
            let _ = self.conn.execute(
                "DELETE FROM cw_rs_ip_bans WHERE ip = ?",
                &[SqlValue::Text(ip.to_string())],
            );
            None
        } else {
            None
        }
    }

    /// Records a failed login attempt for `ip`. Returns `Some(banned_until)` if the IP is now banned.
    pub fn ipban_record_failure(
        &self,
        ip: &str,
        username: &str,
        cfg: &IpBanConfig,
        now_ts: i64,
    ) -> Option<i64> {
        let ip = ip.trim();
        if !cfg.enabled || ip.is_empty() || ip == "unknown" {
            return None;
        }
        let window_secs = cfg.window_minutes.max(1) * 60;
        let existing = self
            .conn
            .query_one(
                "SELECT failed_attempts, first_failed_at, banned_until FROM cw_rs_ip_bans WHERE ip = ? LIMIT 1",
                &[SqlValue::Text(ip.to_string())],
            )
            .ok()
            .flatten();

        let (attempts, first_failed_at) = match existing {
            Some(r) => {
                let prev_attempts = r[0].as_i64().unwrap_or(0);
                let prev_first = r[1].as_i64().unwrap_or(now_ts);
                let prev_banned = r[2].as_i64().unwrap_or(0);
                if prev_banned > now_ts {
                    return Some(prev_banned);
                }
                if prev_banned > 0 || now_ts - prev_first > window_secs {
                    (1, now_ts)
                } else {
                    (prev_attempts + 1, prev_first)
                }
            }
            None => (1, now_ts),
        };

        let (banned_until, reason) = if attempts >= cfg.max_attempts {
            (
                now_ts + cfg.duration_hours.max(1) * 3600,
                format!("Too many failed logins ({attempts} attempts)"),
            )
        } else {
            (0, String::new())
        };

        let uname = username.trim().chars().take(64).collect::<String>();
        let _ = self.conn.execute(
            "INSERT INTO cw_rs_ip_bans (ip, failed_attempts, first_failed_at, last_failed_at, last_username, banned_until, reason) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(ip) DO UPDATE SET \
               failed_attempts = excluded.failed_attempts, \
               first_failed_at = excluded.first_failed_at, \
               last_failed_at = excluded.last_failed_at, \
               last_username = excluded.last_username, \
               banned_until = excluded.banned_until, \
               reason = excluded.reason",
            &[
                SqlValue::Text(ip.to_string()),
                SqlValue::Integer(attempts),
                SqlValue::Integer(first_failed_at),
                SqlValue::Integer(now_ts),
                SqlValue::Text(uname),
                SqlValue::Integer(banned_until),
                SqlValue::Text(reason),
            ],
        );
        if banned_until > now_ts {
            Some(banned_until)
        } else {
            None
        }
    }

    /// Clears non-banned failure counters for `ip` after a successful login.
    pub fn ipban_record_success(&self, ip: &str, now_ts: i64) {
        let ip = ip.trim();
        if ip.is_empty() || ip == "unknown" {
            return;
        }
        let _ = self.conn.execute(
            "DELETE FROM cw_rs_ip_bans WHERE ip = ? AND banned_until <= ?",
            &[SqlValue::Text(ip.to_string()), SqlValue::Integer(now_ts)],
        );
    }

    /// Prunes expired bans and stale failure rows, then returns all active bans and recent watches.
    pub fn ipban_list(&self, now_ts: i64) -> CwResult<Vec<IpBanEntry>> {
        let _ = self.conn.execute(
            "DELETE FROM cw_rs_ip_bans WHERE (banned_until > 0 AND banned_until <= ?) OR (banned_until = 0 AND last_failed_at < ?)",
            &[SqlValue::Integer(now_ts), SqlValue::Integer(now_ts - 86_400)],
        );
        let rows = self.conn.query_rows(
            "SELECT ip, failed_attempts, first_failed_at, last_failed_at, last_username, banned_until, reason \
             FROM cw_rs_ip_bans \
             ORDER BY CASE WHEN banned_until > ? THEN 0 ELSE 1 END, banned_until DESC, last_failed_at DESC",
            &[SqlValue::Integer(now_ts)],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let banned_until = r[5].as_i64().unwrap_or(0);
                IpBanEntry {
                    ip: r[0].as_string().unwrap_or_default(),
                    failed_attempts: r[1].as_i64().unwrap_or(0),
                    first_failed_at: r[2].as_i64().unwrap_or(0),
                    last_failed_at: r[3].as_i64().unwrap_or(0),
                    last_username: r[4].as_string().unwrap_or_default(),
                    banned_until,
                    reason: r[6].as_string().unwrap_or_default(),
                    is_banned: banned_until > now_ts,
                }
            })
            .collect())
    }

    pub fn ipban_manual_ban(
        &self,
        ip: &str,
        duration_hours: i64,
        reason: &str,
        now_ts: i64,
    ) -> CwResult<()> {
        let ip = ip.trim();
        let parsed: std::net::IpAddr = ip
            .parse()
            .map_err(|_| CwError::Validation("Invalid IP address".into()))?;
        let norm_ip = match parsed {
            std::net::IpAddr::V6(v6) => v6
                .to_ipv4_mapped()
                .map(std::net::IpAddr::V4)
                .unwrap_or(std::net::IpAddr::V6(v6)),
            v4 => v4,
        }
        .to_string();
        let banned_until = now_ts + duration_hours.clamp(1, 720) * 3600;
        let reason_txt = if reason.trim().is_empty() {
            "Manually banned by admin".to_string()
        } else {
            reason.trim().chars().take(120).collect()
        };
        self.conn.execute(
            "INSERT INTO cw_rs_ip_bans (ip, failed_attempts, first_failed_at, last_failed_at, last_username, banned_until, reason) \
             VALUES (?, 0, ?, ?, '', ?, ?) \
             ON CONFLICT(ip) DO UPDATE SET \
               last_failed_at = excluded.last_failed_at, \
               banned_until = excluded.banned_until, \
               reason = excluded.reason",
            &[
                SqlValue::Text(norm_ip),
                SqlValue::Integer(now_ts),
                SqlValue::Integer(now_ts),
                SqlValue::Integer(banned_until),
                SqlValue::Text(reason_txt),
            ],
        )?;
        Ok(())
    }

    pub fn ipban_unban(&self, ip: &str) -> CwResult<bool> {
        let n = self.conn.execute(
            "DELETE FROM cw_rs_ip_bans WHERE ip = ?",
            &[SqlValue::Text(ip.trim().to_string())],
        )?;
        Ok(n > 0)
    }

    pub fn ipban_clear_all(&self) -> CwResult<usize> {
        let n = self.conn.execute("DELETE FROM cw_rs_ip_bans", &[])?;
        Ok(n.max(0) as usize)
    }

    pub fn list_annotations(
        &self,
        user_id: i64,
        book_id: i64,
        format: &str,
    ) -> CwResult<Vec<serde_json::Value>> {
        let rows = self.conn.query_rows(
            "SELECT id, book_id, format, cfi, text, note, color, style, created_at \
             FROM cw_rs_annotations WHERE user_id = ? AND book_id = ? AND lower(format) = lower(?) \
             ORDER BY created_at DESC, id DESC",
            &[
                SqlValue::Integer(user_id),
                SqlValue::Integer(book_id),
                SqlValue::Text(format.to_string()),
            ],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "id": r[0].as_i64().unwrap_or(0),
                    "book_id": r[1].as_i64().unwrap_or(0),
                    "format": r[2].as_string().unwrap_or_default(),
                    "cfi": r[3].as_string().unwrap_or_default(),
                    "text": r[4].as_string().unwrap_or_default(),
                    "note": r[5].as_string().unwrap_or_default(),
                    "color": r[6].as_string().unwrap_or_else(|| "yellow".into()),
                    "style": r[7].as_string().unwrap_or_else(|| "highlight".into()),
                    "created_at": r[8].as_i64().unwrap_or(0),
                })
            })
            .collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_annotation(
        &self,
        user_id: i64,
        book_id: i64,
        format: &str,
        cfi: &str,
        text: &str,
        note: &str,
        color: &str,
        style: &str,
    ) -> CwResult<i64> {
        let ts = chrono::Utc::now().timestamp();
        self.conn.execute(
            "INSERT INTO cw_rs_annotations (user_id, book_id, format, cfi, text, note, color, style, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                SqlValue::Integer(user_id),
                SqlValue::Integer(book_id),
                SqlValue::Text(format.to_ascii_lowercase()),
                SqlValue::Text(cfi.to_string()),
                SqlValue::Text(text.to_string()),
                SqlValue::Text(note.to_string()),
                SqlValue::Text(color.to_string()),
                SqlValue::Text(style.to_string()),
                SqlValue::Integer(ts),
            ],
        )?;
        let id = self
            .conn
            .query_one("SELECT last_insert_rowid()", &[])?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);
        Ok(id)
    }

    pub fn get_annotation_by_id(
        &self,
        id: i64,
        user_id: i64,
    ) -> CwResult<Option<(i64, String, String, String)>> {
        let row = self.conn.query_one(
            "SELECT book_id, format, cfi, text FROM cw_rs_annotations WHERE id = ? AND user_id = ? LIMIT 1",
            &[SqlValue::Integer(id), SqlValue::Integer(user_id)],
        )?;
        Ok(row.map(|r| {
            (
                r[0].as_i64().unwrap_or(0),
                r[1].as_string().unwrap_or_default(),
                r[2].as_string().unwrap_or_default(),
                r[3].as_string().unwrap_or_default(),
            )
        }))
    }

    pub fn update_annotation(
        &self,
        id: i64,
        user_id: i64,
        note: &str,
        color: &str,
        style: &str,
    ) -> CwResult<bool> {
        let changed = self.conn.execute(
            "UPDATE cw_rs_annotations SET note = ?, color = ?, style = ? WHERE id = ? AND user_id = ?",
            &[
                SqlValue::Text(note.to_string()),
                SqlValue::Text(color.to_string()),
                SqlValue::Text(style.to_string()),
                SqlValue::Integer(id),
                SqlValue::Integer(user_id),
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_annotation(&self, id: i64, user_id: i64) -> CwResult<bool> {
        let changed = self.conn.execute(
            "DELETE FROM cw_rs_annotations WHERE id = ? AND user_id = ?",
            &[SqlValue::Integer(id), SqlValue::Integer(user_id)],
        )?;
        Ok(changed > 0)
    }

    // ---------- Custom Reader Fonts ----------

    pub fn add_custom_font(
        &self,
        name: &str,
        family: &str,
        filename: &str,
        format: &str,
        size_bytes: i64,
        weight: i64,
        style: &str,
    ) -> CwResult<i64> {
        let ts = Utc::now().timestamp();
        let norm_style = if style.eq_ignore_ascii_case("italic") || style.eq_ignore_ascii_case("oblique") {
            "italic"
        } else {
            "normal"
        };
        self.conn.execute_insert(
            "INSERT INTO cw_custom_font (name, family, filename, format, size_bytes, created_at, weight, style) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                SqlValue::Text(name.trim().to_string()),
                SqlValue::Text(family.trim().to_string()),
                SqlValue::Text(filename.to_string()),
                SqlValue::Text(format.to_ascii_lowercase()),
                SqlValue::Integer(size_bytes),
                SqlValue::Integer(ts),
                SqlValue::Integer(weight),
                SqlValue::Text(norm_style.to_string()),
            ],
        )
    }

    pub fn list_custom_fonts(&self) -> CwResult<Vec<serde_json::Value>> {
        let rows = self.conn.query_rows(
            "SELECT id, name, family, filename, format, size_bytes, created_at, \
                    COALESCE(weight, 400), COALESCE(style, 'normal') \
             FROM cw_custom_font \
             ORDER BY lower(name) ASC, CASE COALESCE(style, 'normal') WHEN 'normal' THEN 0 ELSE 1 END, COALESCE(weight, 400) ASC, id ASC",
            &[],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let fname = r[3].as_string().unwrap_or_default();
                serde_json::json!({
                    "id": r[0].as_i64().unwrap_or(0),
                    "name": r[1].as_string().unwrap_or_default(),
                    "family": r[2].as_string().unwrap_or_default(),
                    "filename": fname,
                    "url": format!("/fonts/{fname}"),
                    "format": r[4].as_string().unwrap_or_default(),
                    "size_bytes": r[5].as_i64().unwrap_or(0),
                    "created_at": r[6].as_i64().unwrap_or(0),
                    "weight": r[7].as_i64().unwrap_or(400),
                    "style": r[8].as_string().unwrap_or_else(|| "normal".into()),
                })
            })
            .collect())
    }

    pub fn delete_custom_font(&self, id: i64) -> CwResult<Option<String>> {
        let fname = self
            .conn
            .query_one(
                "SELECT filename FROM cw_custom_font WHERE id = ? LIMIT 1",
                &[SqlValue::Integer(id)],
            )?
            .and_then(|r| r[0].as_string());
        if fname.is_some() {
            self.conn.execute(
                "DELETE FROM cw_custom_font WHERE id = ?",
                &[SqlValue::Integer(id)],
            )?;
        }
        Ok(fname)
    }

    pub fn delete_custom_font_family(&self, family: &str) -> CwResult<Vec<String>> {
        let rows = self.conn.query_rows(
            "SELECT filename FROM cw_custom_font WHERE family = ?",
            &[SqlValue::Text(family.to_string())],
        )?;
        let files: Vec<String> = rows
            .into_iter()
            .filter_map(|r| r[0].as_string())
            .collect();
        if !files.is_empty() {
            self.conn.execute(
                "DELETE FROM cw_custom_font WHERE family = ?",
                &[SqlValue::Text(family.to_string())],
            )?;
        }
        Ok(files)
    }

    // ---------- Custom Reader Backgrounds ----------

    pub fn add_reader_bg(&self, name: &str, filename: &str, size_bytes: i64) -> CwResult<i64> {
        let ts = Utc::now().timestamp();
        self.conn.execute_insert(
            "INSERT INTO cw_reader_bg (name, filename, size_bytes, created_at) VALUES (?, ?, ?, ?)",
            &[
                SqlValue::Text(name.trim().to_string()),
                SqlValue::Text(filename.to_string()),
                SqlValue::Integer(size_bytes),
                SqlValue::Integer(ts),
            ],
        )
    }

    pub fn list_reader_bgs(&self) -> CwResult<Vec<serde_json::Value>> {
        let rows = self.conn.query_rows(
            "SELECT id, name, filename, size_bytes, created_at \
             FROM cw_reader_bg ORDER BY lower(name) ASC, id ASC",
            &[],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let fname = r[2].as_string().unwrap_or_default();
                serde_json::json!({
                    "id": r[0].as_i64().unwrap_or(0),
                    "name": r[1].as_string().unwrap_or_default(),
                    "filename": fname,
                    "url": format!("/reader-bg/{fname}"),
                    "size_bytes": r[3].as_i64().unwrap_or(0),
                    "created_at": r[4].as_i64().unwrap_or(0),
                })
            })
            .collect())
    }

    pub fn delete_reader_bg(&self, id: i64) -> CwResult<Option<String>> {
        let fname = self
            .conn
            .query_one(
                "SELECT filename FROM cw_reader_bg WHERE id = ? LIMIT 1",
                &[SqlValue::Integer(id)],
            )?
            .and_then(|r| r[0].as_string());
        if fname.is_some() {
            self.conn.execute(
                "DELETE FROM cw_reader_bg WHERE id = ?",
                &[SqlValue::Integer(id)],
            )?;
        }
        Ok(fname)
    }

    // ---------- Offline Dictionaries (MDX / BGL / JSON) ----------

    #[allow(clippy::too_many_arguments)]
    pub fn add_dictionary(
        &self,
        name: &str,
        format: &str,
        filename: &str,
        index_path: &str,
        entries_count: i64,
        size_bytes: i64,
    ) -> CwResult<i64> {
        let ts = Utc::now().timestamp();
        self.conn.execute_insert(
            "INSERT INTO cw_dictionary (name, format, filename, index_path, entries_count, size_bytes, enabled, priority, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, 1, 100, ?)",
            &[
                SqlValue::Text(name.trim().to_string()),
                SqlValue::Text(format.to_ascii_lowercase()),
                SqlValue::Text(filename.to_string()),
                SqlValue::Text(index_path.to_string()),
                SqlValue::Integer(entries_count),
                SqlValue::Integer(size_bytes),
                SqlValue::Integer(ts),
            ],
        )
    }

    pub fn list_dictionaries(&self, only_enabled: bool) -> CwResult<Vec<serde_json::Value>> {
        let sql = if only_enabled {
            "SELECT id, name, format, filename, index_path, entries_count, size_bytes, COALESCE(enabled, 1), priority, created_at \
             FROM cw_dictionary WHERE COALESCE(enabled, 1) = 1 ORDER BY priority ASC, lower(name) ASC, id ASC"
        } else {
            "SELECT id, name, format, filename, index_path, entries_count, size_bytes, COALESCE(enabled, 1), priority, created_at \
             FROM cw_dictionary ORDER BY priority ASC, lower(name) ASC, id ASC"
        };
        let rows = self.conn.query_rows(sql, &[])?;
        Ok(rows
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "id": r[0].as_i64().unwrap_or(0),
                    "name": r[1].as_string().unwrap_or_default(),
                    "format": r[2].as_string().unwrap_or_default(),
                    "filename": r[3].as_string().unwrap_or_default(),
                    "index_path": r[4].as_string().unwrap_or_default(),
                    "entries_count": r[5].as_i64().unwrap_or(0),
                    "size_bytes": r[6].as_i64().unwrap_or(0),
                    "enabled": r[7].as_i64().unwrap_or(1) != 0,
                    "priority": r[8].as_i64().unwrap_or(100),
                    "created_at": r[9].as_i64().unwrap_or(0),
                })
            })
            .collect())
    }

    pub fn update_dictionary(
        &self,
        id: i64,
        name: Option<&str>,
        enabled: Option<bool>,
        priority: Option<i64>,
    ) -> CwResult<bool> {
        let Some(row) = self.conn.query_one(
            "SELECT name, COALESCE(enabled, 1), priority FROM cw_dictionary WHERE id = ? LIMIT 1",
            &[SqlValue::Integer(id)],
        )? else {
            return Ok(false);
        };
        let new_name = name.map(|s| s.trim().to_string()).unwrap_or_else(|| row[0].as_string().unwrap_or_default());
        let new_enabled = enabled.map(|b| if b { 1 } else { 0 }).unwrap_or_else(|| row[1].as_i64().unwrap_or(1));
        let new_priority = priority.unwrap_or_else(|| row[2].as_i64().unwrap_or(100));
        let changed = self.conn.execute(
            "UPDATE cw_dictionary SET name = ?, enabled = ?, priority = ? WHERE id = ?",
            &[
                SqlValue::Text(new_name),
                SqlValue::Integer(new_enabled),
                SqlValue::Integer(new_priority),
                SqlValue::Integer(id),
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_dictionary(&self, id: i64) -> CwResult<Option<(String, String)>> {
        let row = self.conn.query_one(
            "SELECT filename, index_path FROM cw_dictionary WHERE id = ? LIMIT 1",
            &[SqlValue::Integer(id)],
        )?;
        let Some(r) = row else {
            return Ok(None);
        };
        let fname = r[0].as_string().unwrap_or_default();
        let ipath = r[1].as_string().unwrap_or_default();
        self.conn.execute("DELETE FROM cw_dictionary WHERE id = ?", &[SqlValue::Integer(id)])?;
        Ok(Some((fname, ipath)))
    }

    // ---------- Performance Settings (SMB / NFS) ----------

    pub fn network_share_mode(&self) -> bool {
        matches!(
            self.get_extra_setting("network_share_mode").ok().flatten().as_deref(),
            Some("1") | Some("true")
        )
    }

    pub fn set_network_share_mode(&self, on: bool) -> CwResult<()> {
        self.set_extra_setting("network_share_mode", if on { "1" } else { "0" })
    }

    pub fn local_cover_cache(&self) -> bool {
        match self.get_extra_setting("local_cover_cache").ok().flatten().as_deref() {
            Some("0") | Some("false") => false,
            Some("1") | Some("true") => true,
            _ => self.network_share_mode(),
        }
    }

    pub fn set_local_cover_cache(&self, on: bool) -> CwResult<()> {
        self.set_extra_setting("local_cover_cache", if on { "1" } else { "0" })
    }

    pub fn async_book_relocate(&self) -> bool {
        match self.get_extra_setting("async_book_relocate").ok().flatten().as_deref() {
            Some("0") | Some("false") => false,
            _ => true,
        }
    }

    pub fn set_async_book_relocate(&self, on: bool) -> CwResult<()> {
        self.set_extra_setting("async_book_relocate", if on { "1" } else { "0" })
    }

    // ---------- Local SQLite FTS5 Full-Text Search Index ----------

    pub fn fts_index_path(&self) -> std::path::PathBuf {
        let dir = self.assets_dir();
        let _ = std::fs::create_dir_all(&dir);
        dir.join("fts_index.sqlite")
    }

    pub fn open_fts_conn(&self) -> CwResult<Connection> {
        let conn = Connection::open(self.fts_index_path())?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE VIRTUAL TABLE IF NOT EXISTS books_fts USING fts5(
                 book_id UNINDEXED,
                 title,
                 authors,
                 content,
                 tokenize='unicode61'
             );",
        )?;
        Ok(conn)
    }

    pub fn fts_upsert_book(&self, book_id: i64, title: &str, authors: &str, content: &str) -> CwResult<()> {
        let conn = self.open_fts_conn()?;
        conn.execute("DELETE FROM books_fts WHERE book_id = ?", &[SqlValue::Integer(book_id)])?;
        conn.execute(
            "INSERT INTO books_fts (book_id, title, authors, content) VALUES (?, ?, ?, ?)",
            &[
                SqlValue::Integer(book_id),
                SqlValue::Text(title.to_string()),
                SqlValue::Text(authors.to_string()),
                SqlValue::Text(content.to_string()),
            ],
        )?;
        Ok(())
    }

    pub fn fts_delete_book(&self, book_id: i64) {
        if let Ok(conn) = self.open_fts_conn() {
            let _ = conn.execute("DELETE FROM books_fts WHERE book_id = ?", &[SqlValue::Integer(book_id)]);
        }
    }

    pub fn fts_indexed_ids(&self) -> std::collections::HashSet<i64> {
        let Ok(conn) = self.open_fts_conn() else {
            return std::collections::HashSet::new();
        };
        conn.query_rows("SELECT DISTINCT book_id FROM books_fts", &[])
            .unwrap_or_default()
            .into_iter()
            .filter_map(|r| r[0].as_i64())
            .collect()
    }

    pub fn fts_stats(&self) -> (usize, u64) {
        let count = self
            .open_fts_conn()
            .ok()
            .and_then(|c| c.query_one("SELECT COUNT(*) FROM books_fts", &[]).ok().flatten())
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0) as usize;
        let bytes = std::fs::metadata(self.fts_index_path())
            .map(|m| m.len())
            .unwrap_or(0);
        (count, bytes)
    }

    pub fn fts_clear(&self) -> CwResult<()> {
        let conn = self.open_fts_conn()?;
        conn.execute("DELETE FROM books_fts", &[])?;
        let _ = conn.execute_batch("VACUUM;");
        Ok(())
    }

    pub fn fts_search(&self, raw_query: &str, limit: usize) -> CwResult<Vec<serde_json::Value>> {
        // Safely quote user tokens for FTS5 MATCH so punctuation never throws syntax errors
        let tokens: Vec<String> = raw_query
            .split_whitespace()
            .map(|t| t.replace('"', "").trim().to_string())
            .filter(|t| !t.is_empty())
            .map(|t| format!("\"{t}\"*"))
            .collect();
        if tokens.is_empty() {
            return Ok(Vec::new());
        }
        let match_expr = tokens.join(" ");
        let conn = self.open_fts_conn()?;
        let rows = conn.query_rows(
            "SELECT book_id, title, authors, \
                    snippet(books_fts, 3, '<mark>', '</mark>', '…', 20), \
                    bm25(books_fts) \
             FROM books_fts WHERE books_fts MATCH ? \
             ORDER BY bm25(books_fts) ASC LIMIT ?",
            &[SqlValue::Text(match_expr), SqlValue::Integer(limit.clamp(1, 100) as i64)],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "book_id": r[0].as_i64().unwrap_or(0),
                    "title": r[1].as_string().unwrap_or_default(),
                    "authors": r[2].as_string().unwrap_or_default(),
                    "snippet": r[3].as_string().unwrap_or_default(),
                    "score": r[4].as_f64().unwrap_or(0.0),
                })
            })
            .collect())
    }

    pub fn get_reading_goal(&self, user_id: i64, year: i32) -> Option<i64> {
        let key = format!("reading_goal:{user_id}:{year}");
        self.get_extra_setting(&key)
            .ok()
            .flatten()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|&n| (1..=1000).contains(&n))
    }

    pub fn set_reading_goal(&self, user_id: i64, year: i32, target: Option<i64>) -> CwResult<Option<i64>> {
        let key = format!("reading_goal:{user_id}:{year}");
        match target {
            Some(n) => {
                let clamped = n.clamp(1, 1000);
                self.set_extra_setting(&key, &clamped.to_string())?;
                Ok(Some(clamped))
            }
            None => {
                self.conn.execute(
                    "DELETE FROM cw_rs_settings WHERE key = ?",
                    &[SqlValue::Text(key)],
                )?;
                Ok(None)
            }
        }
    }

    /// Personal reading statistics & streak summary (inspired by CWA `reading_stats.py` / `recap.py`).
    pub fn reading_stats(&self, user_id: i64, username: &str) -> CwResult<serde_json::Value> {
        use chrono::{Datelike, NaiveDate, TimeZone};
        use std::collections::{BTreeMap, HashMap, HashSet};

        let today = Utc::now().date_naive();
        let current_year = today.year();
        let since_day = today - Duration::days(364);

        let parse_day = |raw: &str| -> Option<NaiveDate> {
            let s = raw.trim();
            if s.len() >= 10 {
                NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d").ok()
            } else {
                None
            }
        };

        let read_rows = self.conn.query_rows(
            "SELECT book_id, read_status, last_modified, last_time_started_reading \
             FROM book_read_link WHERE user_id = ?",
            &[SqlValue::Integer(user_id)],
        )?;

        let mut finished = 0i64;
        let mut in_progress = 0i64;
        let mut finished_this_year = 0i64;
        let mut finished_by_month_map: HashMap<String, i64> = HashMap::new();
        let mut activity_map: BTreeMap<String, i64> = BTreeMap::new();
        let mut active_days: HashSet<NaiveDate> = HashSet::new();
        let mut recent_items: Vec<(String, i64, String)> = Vec::new();

        for r in read_rows {
            let book_id = r[0].as_i64().unwrap_or(0);
            let status = r[1].as_i64().unwrap_or(0);
            let lm = r[2].as_string().unwrap_or_default();
            let started = r[3].as_string().unwrap_or_default();

            if let Some(d) = parse_day(&lm) {
                if status != constants::READ_STATUS_UNREAD && d <= today {
                    active_days.insert(d);
                    if d >= since_day {
                        *activity_map.entry(d.format("%Y-%m-%d").to_string()).or_insert(0) += 1;
                    }
                }
                if status == constants::READ_STATUS_FINISHED {
                    finished += 1;
                    if d.year() == current_year {
                        finished_this_year += 1;
                    }
                    *finished_by_month_map
                        .entry(d.format("%Y-%m").to_string())
                        .or_insert(0) += 1;
                }
            } else if status == constants::READ_STATUS_FINISHED {
                finished += 1;
            }

            if status == constants::READ_STATUS_IN_PROGRESS {
                in_progress += 1;
            }

            if let Some(d) = parse_day(&started) {
                if d <= today {
                    active_days.insert(d);
                    if d >= since_day {
                        *activity_map.entry(d.format("%Y-%m-%d").to_string()).or_insert(0) += 1;
                    }
                }
            }

            if status != constants::READ_STATUS_UNREAD {
                recent_items.push((lm, book_id, status_label(status).to_string()));
            }
        }

        let archived = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM archived_book WHERE user_id = ? AND is_archived = 1",
                &[SqlValue::Integer(user_id)],
            )?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);

        let bookmarks = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM bookmark WHERE user_id = ?",
                &[SqlValue::Integer(user_id)],
            )?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);

        let downloads = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM downloads WHERE user_id = ?",
                &[SqlValue::Integer(user_id)],
            )?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);

        let shelves = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM shelf WHERE user_id = ?",
                &[SqlValue::Integer(user_id)],
            )?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);

        let ann_rows = self.conn.query_rows(
            "SELECT note, created_at FROM cw_rs_annotations WHERE user_id = ?",
            &[SqlValue::Integer(user_id)],
        )?;
        let highlights = ann_rows.len() as i64;
        let mut notes = 0i64;
        for r in ann_rows {
            if !r[0].as_string().unwrap_or_default().trim().is_empty() {
                notes += 1;
            }
            if let Some(ts) = r[1].as_i64() {
                if let Some(dt) = Utc.timestamp_opt(ts, 0).single() {
                    let d = dt.date_naive();
                    if d <= today {
                        active_days.insert(d);
                        if d >= since_day {
                            *activity_map.entry(d.format("%Y-%m-%d").to_string()).or_insert(0) += 1;
                        }
                    }
                }
            }
        }

        // KOSync progress timestamps (best-effort if table exists)
        let mut kosync_docs = 0i64;
        if let Ok(krows) = self.conn.query_rows(
            "SELECT timestamp FROM kosync_progress WHERE username = ?",
            &[SqlValue::Text(username.to_string())],
        ) {
            kosync_docs = krows.len() as i64;
            for r in krows {
                if let Some(ts) = r[0].as_i64() {
                    if let Some(dt) = Utc.timestamp_opt(ts, 0).single() {
                        let d = dt.date_naive();
                        if d <= today {
                            active_days.insert(d);
                            if d >= since_day {
                                *activity_map.entry(d.format("%Y-%m-%d").to_string()).or_insert(0) += 1;
                            }
                        }
                    }
                }
            }
        }

        // Compute current & longest streak
        let mut sorted_days: Vec<NaiveDate> = active_days.iter().copied().collect();
        sorted_days.sort();
        let mut longest = 0i64;
        let mut run = 0i64;
        let mut prev: Option<NaiveDate> = None;
        for d in sorted_days {
            if let Some(p) = prev {
                if (d - p).num_days() == 1 {
                    run += 1;
                } else {
                    run = 1;
                }
            } else {
                run = 1;
            }
            if run > longest {
                longest = run;
            }
            prev = Some(d);
        }

        let mut current_streak = 0i64;
        let mut cursor = if active_days.contains(&today) {
            today
        } else {
            today - Duration::days(1)
        };
        while active_days.contains(&cursor) {
            current_streak += 1;
            cursor -= Duration::days(1);
        }

        // Build last 12 months array
        let mut months = Vec::with_capacity(12);
        let mut y = today.year();
        let mut m = today.month() as i32;
        for _ in 0..12 {
            months.push(format!("{y:04}-{m:02}"));
            if m == 1 {
                y -= 1;
                m = 12;
            } else {
                m -= 1;
            }
        }
        months.reverse();
        let finished_by_month: Vec<serde_json::Value> = months
            .into_iter()
            .map(|ym| {
                let c = *finished_by_month_map.get(&ym).unwrap_or(&0);
                serde_json::json!({ "month": ym, "count": c })
            })
            .collect();

        recent_items.sort_by(|a, b| b.0.cmp(&a.0));
        recent_items.truncate(8);
        let recent: Vec<serde_json::Value> = recent_items
            .into_iter()
            .map(|(ts, book_id, status)| {
                serde_json::json!({
                    "book_id": book_id,
                    "status": status,
                    "timestamp": ts,
                })
            })
            .collect();

        let goal_target = self.get_reading_goal(user_id, current_year);

        Ok(serde_json::json!({
            "finished": finished,
            "in_progress": in_progress,
            "archived": archived,
            "bookmarks": bookmarks,
            "highlights": highlights,
            "notes": notes,
            "downloads": downloads,
            "shelves": shelves,
            "kosync_docs": kosync_docs,
            "active_days_year": activity_map.len(),
            "streak": {
                "current": current_streak,
                "longest": longest,
                "today": active_days.contains(&today),
            },
            "goal": {
                "year": current_year,
                "target": goal_target,
                "finished": finished_this_year,
            },
            "finished_by_month": finished_by_month,
            "activity_days": activity_map,
            "recent": recent,
        }))
    }
}

fn status_label(status: i64) -> &'static str {
    match status {
        constants::READ_STATUS_FINISHED => "finished",
        constants::READ_STATUS_IN_PROGRESS => "reading",
        _ => "unread",
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn row_to_user(r: Vec<SqlValue>) -> User {
    User {
        id: r[0].as_i64().unwrap_or(0),
        name: r[1].as_string().unwrap_or_default(),
        email: r[2].as_string().unwrap_or_default(),
        role: r[3].as_i64().unwrap_or(0),
        password: r[4].as_string().unwrap_or_default(),
        kindle_mail: r[5].as_string().unwrap_or_default(),
        locale: r[6].as_string().unwrap_or_else(|| "en".into()),
        sidebar_view: r[7].as_i64().unwrap_or(1),
        default_language: r[8].as_string().unwrap_or_else(|| "all".into()),
        denied_tags: r[9].as_string().unwrap_or_default(),
        allowed_tags: r[10].as_string().unwrap_or_default(),
        denied_column_value: r[11].as_string().unwrap_or_default(),
        allowed_column_value: r[12].as_string().unwrap_or_default(),
        view_settings: r[13].as_string().unwrap_or_else(|| "{}".into()),
        kobo_only_shelves_sync: r[14].as_i64().unwrap_or(0),
        is_child: r.get(15).and_then(|v| v.as_i64()).unwrap_or(0) != 0,
        check_uploads: r.get(16).and_then(|v| v.as_i64()).unwrap_or(1) != 0,
    }
}

/// Configuration for failed-login IP banning.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpBanConfig {
    pub enabled: bool,
    pub max_attempts: i64,
    pub duration_hours: i64,
    pub window_minutes: i64,
    pub trust_cloudflare: bool,
    pub whitelist: String,
}

/// Active ban or recent failed-attempt tracking row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpBanEntry {
    pub ip: String,
    pub failed_attempts: i64,
    pub first_failed_at: i64,
    pub last_failed_at: i64,
    pub last_username: String,
    pub banned_until: i64,
    pub reason: String,
    pub is_banned: bool,
}

fn normalize_public_url(raw: &str) -> CwResult<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.chars().any(|c| c.is_whitespace()) {
        return Err(CwError::Validation(
            "Public URL must not contain whitespace".into(),
        ));
    }
    let (scheme, rest) = if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("https://") {
        ("https://", &trimmed[8..])
    } else if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("http://") {
        ("http://", &trimmed[7..])
    } else {
        return Err(CwError::Validation(
            "Public URL must start with http:// or https://".into(),
        ));
    };
    let host = rest.split('/').next().unwrap_or("").trim();
    if host.is_empty() {
        return Err(CwError::Validation(
            "Public URL must include a valid hostname".into(),
        ));
    }
    Ok(format!("{scheme}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_app_db_init_and_sessions() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();
        db.ensure_default_users("pbkdf2:sha256:1000$salt$hash").unwrap();

        let admin = db.find_user_by_name("ADMIN").unwrap().expect("admin exists");
        assert!(admin.is_admin());
        assert!(!admin.is_anonymous());

        let guest = db.anonymous_user().unwrap().expect("guest exists");
        assert!(guest.is_anonymous());

        db.store_user_session(admin.id, "sess-1", "rnd-1").unwrap();
        assert!(db.check_user_session(admin.id, "sess-1", "rnd-1").unwrap());
        assert!(!db.check_user_session(admin.id, "sess-1", "wrong").unwrap());
        db.delete_user_session(admin.id, "sess-1").unwrap();
        assert!(!db.check_user_session(admin.id, "sess-1", "rnd-1").unwrap());

        let cfg = db.load_config().unwrap();
        assert_eq!(cfg.config_port, 8083);
        assert_eq!(cfg.config_books_per_page, 60);
    }

    #[test]
    fn test_legacy_migration_and_full_config_roundtrip() {
        let tmp = NamedTempFile::new().unwrap();
        // Simulate a minimal legacy Python app.db missing newer columns.
        {
            let conn = Connection::open(tmp.path()).unwrap();
            conn.execute_batch(
                "CREATE TABLE user (id INTEGER PRIMARY KEY, name VARCHAR(64), email VARCHAR(120), role SMALLINT DEFAULT 0, password VARCHAR, kindle_mail VARCHAR(120) DEFAULT '', locale VARCHAR(2) DEFAULT 'en', sidebar_view INTEGER DEFAULT 1, default_language VARCHAR(3) DEFAULT 'all', denied_tags VARCHAR DEFAULT '', allowed_tags VARCHAR DEFAULT '');
                 CREATE TABLE user_session (id INTEGER PRIMARY KEY, user_id INTEGER, session_key VARCHAR DEFAULT '');
                 CREATE TABLE remote_auth_token (id INTEGER PRIMARY KEY, auth_token VARCHAR UNIQUE, user_id INTEGER, verified BOOLEAN DEFAULT 0, expiration DATETIME, token_type INTEGER DEFAULT 0);
                 CREATE TABLE shelf (id INTEGER PRIMARY KEY, uuid VARCHAR, name VARCHAR, is_public INTEGER DEFAULT 0, user_id INTEGER);
                 CREATE TABLE book_read_link (id INTEGER PRIMARY KEY, book_id INTEGER, user_id INTEGER, read_status INTEGER DEFAULT 0, last_modified DATETIME);
                 CREATE TABLE settings (id INTEGER PRIMARY KEY, config_title_regex VARCHAR, config_upload_formats VARCHAR);
                 INSERT INTO settings (config_title_regex, config_upload_formats) VALUES ('^The ', 'epub');",
            )
            .unwrap();
        }

        let db = AppDb::open(tmp.path()).unwrap();
        let mut cfg = db.load_config().unwrap();
        cfg.config_calibre_split = true;
        cfg.config_calibre_split_dir = Some("/split/books".into());
        cfg.config_certfile = Some("/etc/ssl/cert.pem".into());
        cfg.config_keyfile = Some("/etc/ssl/key.pem".into());
        cfg.config_restricted_column = 2;
        cfg.config_allowed_column_value = "public,safe".into();
        cfg.config_denied_column_value = "adult".into();
        cfg.config_ldap_provider_url = "ldap.example.local".into();
        cfg.config_ldap_port = 636;
        cfg.config_ldap_authentication = 1;
        cfg.config_ldap_encryption = 2;
        cfg.config_ldap_cacert_path = "/ca.pem".into();
        cfg.config_ldap_cert_path = "/cert.pem".into();
        cfg.config_ldap_key_path = "/key.pem".into();
        cfg.config_ldap_member_user_object = "memberOf=%s".into();
        cfg.config_ldap_openldap = false;
        cfg.config_ldap_group_object_filter = "(cn=%s)".into();
        cfg.config_ldap_group_members_field = "uniqueMember".into();
        cfg.config_ldap_group_name = "readers".into();
        cfg.schedule_reconnect = true;
        cfg.schedule_metadata_backup = true;
        cfg.config_google_drive_watch_changes_response = "{\"id\":\"w1\"}".into();
        cfg.config_password_number = false;
        cfg.config_check_extensions = false;
        db.save_config(&cfg).unwrap();

        let reloaded = db.load_config().unwrap();
        assert!(reloaded.config_calibre_split);
        assert_eq!(reloaded.config_calibre_split_dir.as_deref(), Some("/split/books"));
        assert_eq!(reloaded.config_certfile.as_deref(), Some("/etc/ssl/cert.pem"));
        assert_eq!(reloaded.config_restricted_column, 2);
        assert_eq!(reloaded.config_allowed_column_value, "public,safe");
        assert_eq!(reloaded.config_denied_column_value, "adult");
        assert_eq!(reloaded.config_ldap_provider_url, "ldap.example.local");
        assert_eq!(reloaded.config_ldap_port, 636);
        assert_eq!(reloaded.config_ldap_authentication, 1);
        assert_eq!(reloaded.config_ldap_encryption, 2);
        assert_eq!(reloaded.config_ldap_cacert_path, "/ca.pem");
        assert_eq!(reloaded.config_ldap_cert_path, "/cert.pem");
        assert_eq!(reloaded.config_ldap_key_path, "/key.pem");
        assert_eq!(reloaded.config_ldap_member_user_object, "memberOf=%s");
        assert!(!reloaded.config_ldap_openldap);
        assert_eq!(reloaded.config_ldap_group_object_filter, "(cn=%s)");
        assert_eq!(reloaded.config_ldap_group_members_field, "uniqueMember");
        assert_eq!(reloaded.config_ldap_group_name, "readers");
        assert!(reloaded.schedule_reconnect);
        assert!(reloaded.schedule_metadata_backup);
        assert_eq!(reloaded.config_google_drive_watch_changes_response, "{\"id\":\"w1\"}");
        assert!(!reloaded.config_password_number);
        assert!(!reloaded.config_check_extensions);
    }

    #[test]
    fn test_oauth_provider_link_and_unlink() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();
        db.ensure_default_users("hash").unwrap();
        let admin = db.find_user_by_name("admin").unwrap().unwrap();

        let (gh_id, _, _, active) = db.get_oauth_provider("github").unwrap().unwrap();
        assert!(!active);
        assert!(db.find_user_by_oauth(gh_id, "gh-42").unwrap().is_none());

        db.upsert_oauth_link(gh_id, "gh-42", admin.id, "{\"access_token\":\"t\"}").unwrap();
        let linked = db.find_user_by_oauth(gh_id, "gh-42").unwrap().unwrap();
        assert_eq!(linked.id, admin.id);

        assert!(db.unlink_oauth_provider(gh_id, admin.id).unwrap());
        assert!(db.find_user_by_oauth(gh_id, "gh-42").unwrap().is_none());
    }

    #[test]
    fn test_kosync_lifecycle() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();

        assert!(db.kosync_create_user("reader", "md5key1").unwrap());
        assert!(!db.kosync_create_user("reader", "md5key2").unwrap());
        assert_eq!(db.kosync_get_auth_key("reader").unwrap().as_deref(), Some("md5key1"));

        // Wrong key rejected on progress write
        assert!(db.kosync_put_progress("reader", "bad", "doc_1", "/p/1", 0.42, "Kobo", Some("d1")).unwrap().is_none());
        let ts = db.kosync_put_progress("reader", "md5key1", "doc_1", "/p/1", 0.42, "Kobo", Some("d1")).unwrap();
        assert!(ts.is_some());

        let (prog, pct, dev, did, _) = db.kosync_get_progress("reader", "doc_1").unwrap().unwrap();
        assert_eq!(prog, "/p/1");
        assert!((pct - 0.42).abs() < 1e-6);
        assert_eq!(dev, "Kobo");
        assert_eq!(did.as_deref(), Some("d1"));

        // Password change preserves progress
        assert!(!db.kosync_update_password("reader", "wrong", "md5key2").unwrap());
        assert!(db.kosync_update_password("reader", "md5key1", "md5key2").unwrap());
        assert!(db.kosync_get_progress("reader", "doc_1").unwrap().is_some());

        // Wrong key delete refused; valid key deletes user + progress; retry returns None
        assert_eq!(db.kosync_delete_user("reader", "md5key1").unwrap(), Some(false));
        assert_eq!(db.kosync_delete_user("reader", "md5key2").unwrap(), Some(true));
        assert_eq!(db.kosync_delete_user("reader", "md5key2").unwrap(), None);
        assert!(db.kosync_list_progress("reader").unwrap().is_empty());
    }

    #[test]
    fn test_reading_stats_and_goal() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();
        db.ensure_default_users("hash").unwrap();
        let admin = db.find_user_by_name("admin").unwrap().unwrap();

        assert!(db.toggle_read_book(admin.id, 10).unwrap());
        let _ = db
            .create_annotation(admin.id, 10, "epub", "epubcfi(/6/2)", "quoted", "my note", "yellow", "highlight")
            .unwrap();
        let year = chrono::Datelike::year(&chrono::Utc::now().date_naive());
        assert_eq!(db.set_reading_goal(admin.id, year, Some(24)).unwrap(), Some(24));

        let stats = db.reading_stats(admin.id, &admin.name).unwrap();
        assert_eq!(stats["finished"], 1);
        assert_eq!(stats["highlights"], 1);
        assert_eq!(stats["notes"], 1);
        assert_eq!(stats["goal"]["target"], 24);
        assert_eq!(stats["goal"]["finished"], 1);
        assert_eq!(stats["streak"]["current"], 1);
        assert_eq!(stats["streak"]["longest"], 1);
        assert_eq!(stats["finished_by_month"].as_array().unwrap().len(), 12);

        assert_eq!(db.set_reading_goal(admin.id, year, None).unwrap(), None);
        let stats2 = db.reading_stats(admin.id, &admin.name).unwrap();
        assert!(stats2["goal"]["target"].is_null());
    }

    #[test]
    fn test_kosync_device_passwords_and_progress_map() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();
        db.ensure_default_users("hash").unwrap();
        let admin = db.find_user_by_name("admin").unwrap().unwrap();

        assert!(db.kosync_enabled());
        db.set_kosync_enabled(false).unwrap();
        assert!(!db.kosync_enabled());
        db.set_kosync_enabled(true).unwrap();

        let (dev_id, _) = db
            .kosync_add_device_password(admin.id, &admin.name, "Kobo Libra 2", "devkey1")
            .unwrap();
        assert!(db.kosync_has_any_auth(admin.id, &admin.name));
        assert!(db.kosync_authorize_key(&admin.name, "devkey1", Some("Kobo")));
        assert!(db.kosync_authorize_key(&admin.name, "DEVKEY1", Some("Kobo")));
        assert!(db.kosync_authorize_key("Admin", "devkey1", Some("Kobo")));
        assert!(!db.kosync_authorize_key(&admin.name, "wrong", Some("Kobo")));

        assert!(db.kosync_rename_device_password(admin.id, dev_id, "Boox Poke 5").unwrap());
        let list = db.kosync_list_device_passwords(admin.id).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["name"], "Boox Poke 5");
        assert_eq!(list[0]["last_device"], "Kobo");

        // Document link + progress map
        db.kosync_link_document("abc123md5", 42, "epub");
        assert_eq!(db.kosync_find_book_by_document("abc123md5"), Some(42));
        db.kosync_link_document("readest_alt_hash", 42, "epub");
        assert!(db.kosync_unlink_document("readest_alt_hash").unwrap());
        assert_eq!(db.kosync_find_book_by_document("readest_alt_hash"), None);
        let _ = db
            .kosync_put_progress_unchecked(&admin.name, "abc123md5", "/c/1", 0.57, "Kobo", Some("kobo-1"))
            .unwrap();
        let latest = db.kosync_latest_progress_for_book(&admin.name, 42, Some("other_hash")).unwrap();
        assert!((latest.1 - 0.57).abs() < 0.001);

        // Delete single unlinked progress & bulk clear unlinked (keeps linked abc123md5)
        let _ = db
            .kosync_put_progress_unchecked(&admin.name, "orphan_1", "/c/1", 0.1, "Readest", None)
            .unwrap();
        let _ = db
            .kosync_put_progress_unchecked(&admin.name, "orphan_2", "/c/2", 0.2, "Readest", None)
            .unwrap();
        assert!(db.kosync_delete_progress(&admin.name, "orphan_1").unwrap());
        assert_eq!(db.kosync_delete_unlinked_progress(&admin.name).unwrap(), 1);
        assert!(db.kosync_get_progress(&admin.name, "abc123md5").unwrap().is_some());
        assert!(db.kosync_get_progress(&admin.name, "orphan_2").unwrap().is_none());
        let prog = db.reading_progress_for_books(admin.id, &admin.name, &[42, 99]);
        assert_eq!(prog.get(&42).copied(), Some(57.0));
        assert!(prog.get(&99).is_none());

        let devs = db.kosync_connected_devices(&admin.name);
        assert_eq!(devs.len(), 1);
        assert_eq!(devs[0]["books"], 1);

        let shelf = db.ensure_send_to_device_shelf(admin.id).unwrap();
        assert_eq!(shelf.name, "Send to device");
        assert_eq!(db.ensure_send_to_device_shelf(admin.id).unwrap().id, shelf.id);

        assert!(db.kosync_revoke_device_password(admin.id, dev_id).unwrap());
        assert!(!db.kosync_authorize_key(&admin.name, "devkey1", None));
    }

    #[test]
    fn test_fts5_search_and_perf_settings() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();

        assert!(!db.network_share_mode());
        assert!(!db.local_cover_cache());
        assert!(db.async_book_relocate());
        db.set_network_share_mode(true).unwrap();
        assert!(db.local_cover_cache()); // defaults to true under network_share_mode
        db.set_async_book_relocate(false).unwrap();
        assert!(!db.async_book_relocate());

        db.fts_upsert_book(1, "Dune", "Frank Herbert", "Fear is the mind killer on Arrakis desert planet.").unwrap();
        db.fts_upsert_book(2, "Truyện Kiều", "Nguyễn Du", "Trăm năm trong cõi người ta, chữ tài chữ mệnh khéo là ghét nhau.").unwrap();

        let hits = db.fts_search("Arrakis killer", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["book_id"], 1);
        assert!(hits[0]["snippet"].as_str().unwrap().contains("<mark>"));

        let vi_hits = db.fts_search("người ta", 10).unwrap();
        assert_eq!(vi_hits.len(), 1);
        assert_eq!(vi_hits[0]["book_id"], 2);

        let (cnt, _) = db.fts_stats();
        assert_eq!(cnt, 2);
        db.fts_delete_book(1);
        let (cnt2, _) = db.fts_stats();
        assert_eq!(cnt2, 1);
        db.fts_clear().unwrap();
        let _ = std::fs::remove_file(db.fts_index_path());
    }

    #[test]
    fn test_public_url_setting_validation() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();

        assert_eq!(db.public_url(), "");
        assert_eq!(
            db.set_public_url("  HTTPS://Books.Example.com/// ").unwrap(),
            "https://Books.Example.com"
        );
        assert_eq!(db.public_url(), "https://Books.Example.com");
        assert_eq!(
            db.set_public_url("http://192.168.1.10:8083/").unwrap(),
            "http://192.168.1.10:8083"
        );
        assert_eq!(db.set_public_url("   ").unwrap(), "");
        assert!(db.set_public_url("books.example.com").is_err());
        assert!(db.set_public_url("https://").is_err());
        assert!(db.set_public_url("https://bad host.local").is_err());
    }

    #[test]
    fn test_ipban_lifecycle_and_auto_unban() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();

        let cfg = IpBanConfig {
            enabled: true,
            max_attempts: 3,
            duration_hours: 24,
            window_minutes: 30,
            trust_cloudflare: false,
            whitelist: String::new(),
        };
        let saved = db.set_ipban_config(&cfg).unwrap();
        assert_eq!(saved.max_attempts, 3);
        assert_eq!(saved.duration_hours, 24);

        let t0 = 1_700_000_000;
        assert_eq!(db.ipban_record_failure("203.0.113.5", "admin", &saved, t0), None);
        assert_eq!(db.ipban_record_failure("203.0.113.5", "admin", &saved, t0 + 10), None);
        assert_eq!(db.ipban_check_banned("203.0.113.5", t0 + 20), None);
        let until = db.ipban_record_failure("203.0.113.5", "admin", &saved, t0 + 30).unwrap();
        assert_eq!(until, t0 + 30 + 24 * 3600);
        assert!(db.ipban_check_banned("203.0.113.5", t0 + 60).is_some());
        assert_eq!(db.ipban_list(t0 + 60).unwrap().len(), 1);
        // Auto-unbans cleanly after 24h
        assert_eq!(db.ipban_check_banned("203.0.113.5", until), None);
        assert_eq!(db.ipban_list(until).unwrap().len(), 0);
        // Success clears non-banned counter
        assert_eq!(db.ipban_record_failure("203.0.113.6", "bob", &saved, t0), None);
        db.ipban_record_success("203.0.113.6", t0 + 5);
        assert_eq!(db.ipban_list(t0 + 5).unwrap().len(), 0);
    }

    #[test]
    fn test_delete_other_user_sessions() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();
        let uid = db
            .create_user("alice", "alice@example.com", "hash", 0, "en", "all", 0)
            .unwrap();
        db.store_user_session(uid, "sess-keep", "r1").unwrap();
        db.store_user_session(uid, "sess-old1", "r2").unwrap();
        db.store_user_session(uid, "sess-old2", "r3").unwrap();
        assert_eq!(db.delete_other_user_sessions(uid, "sess-keep").unwrap(), 2);
        assert!(db.check_user_session(uid, "sess-keep", "r1").unwrap());
        assert!(!db.check_user_session(uid, "sess-old1", "r2").unwrap());
    }
}
