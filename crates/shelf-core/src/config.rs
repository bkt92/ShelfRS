use serde::{Deserialize, Serialize};

use crate::constants::*;

/// Application settings stored in `app.db` `settings` table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub id: i64,
    pub mail_server: String,
    pub mail_port: i64,
    pub mail_use_ssl: i64,
    pub mail_login: String,
    pub mail_password_e: Option<String>,
    pub mail_from: String,
    pub mail_size: i64,
    pub mail_server_type: i64,
    pub mail_gmail_token: String,

    pub config_calibre_dir: Option<String>,
    pub config_calibre_uuid: Option<String>,
    pub config_calibre_split: bool,
    pub config_calibre_split_dir: Option<String>,
    pub config_port: u16,
    pub config_external_port: u16,
    pub config_kobo_sync_limit: i64,
    pub config_certfile: Option<String>,
    pub config_keyfile: Option<String>,
    pub config_trustedhosts: String,
    pub config_calibre_web_title: String,
    pub config_books_per_page: i64,
    pub config_random_books: i64,
    pub config_authors_max: i64,
    pub config_read_column: i64,
    pub config_title_regex: String,
    pub config_theme: i64,

    pub config_log_level: i64,
    pub config_logfile: String,
    pub config_access_log: i64,
    pub config_access_logfile: String,

    pub config_uploading: i64,
    pub config_anonbrowse: i64,
    pub config_public_reg: i64,
    pub config_remote_login: bool,
    pub config_kobo_sync: bool,

    pub config_default_role: i64,
    pub config_default_show: i64,
    pub config_default_language: String,
    pub config_default_locale: String,
    pub config_columns_to_ignore: Option<String>,

    pub config_denied_tags: String,
    pub config_allowed_tags: String,
    pub config_restricted_column: i64,
    pub config_denied_column_value: String,
    pub config_allowed_column_value: String,

    pub config_use_google_drive: bool,
    pub config_google_drive_folder: Option<String>,
    pub config_google_drive_watch_changes_response: String,

    pub config_use_goodreads: bool,
    pub config_goodreads_api_key: Option<String>,
    pub config_googlebooks_api_key: String,
    pub config_register_email: bool,
    pub config_login_type: i64,

    pub config_kobo_proxy: bool,

    pub config_kepubifypath: Option<String>,
    pub config_converterpath: Option<String>,
    pub config_binariesdir: Option<String>,
    pub config_calibre: Option<String>,
    pub config_rarfile_location: Option<String>,
    pub config_upload_formats: String,
    pub config_unicode_filename: bool,
    pub config_embed_metadata: bool,

    pub config_updatechannel: i64,

    pub config_reverse_proxy_login_header_name: Option<String>,
    pub config_reverse_proxy_use_shared_secret: bool,
    pub config_reverse_proxy_login_secret_header_name: String,
    pub config_reverse_proxy_login_header_secret_e: Option<String>,
    pub config_reverse_proxy_trusted_ips: String,
    pub config_allow_reverse_proxy_header_login: bool,

    pub config_ldap_provider_url: String,
    pub config_ldap_port: u16,
    pub config_ldap_authentication: i64,
    pub config_ldap_encryption: i64,
    pub config_ldap_cacert_path: String,
    pub config_ldap_cert_path: String,
    pub config_ldap_key_path: String,
    pub config_ldap_dn: String,
    pub config_ldap_user_object: String,
    pub config_ldap_member_user_object: String,
    pub config_ldap_openldap: bool,
    pub config_ldap_group_object_filter: String,
    pub config_ldap_group_members_field: String,
    pub config_ldap_group_name: String,
    pub config_ldap_serv_username: String,
    pub config_ldap_serv_password_e: Option<String>,

    pub schedule_start_time: i64,
    pub schedule_duration: i64,
    pub schedule_generate_book_covers: bool,
    pub schedule_generate_series_covers: bool,
    pub schedule_reconnect: bool,
    pub schedule_metadata_backup: bool,

    pub config_password_policy: bool,
    pub config_password_min_length: usize,
    pub config_password_number: bool,
    pub config_password_lower: bool,
    pub config_password_upper: bool,
    pub config_password_character: bool,
    pub config_password_special: bool,
    pub config_session: i64,
    pub config_ratelimiter: bool,
    pub config_limiter_uri: String,
    pub config_limiter_options: String,
    pub config_check_extensions: bool,

    pub db_configured: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            id: 1,
            mail_server: DEFAULT_MAIL_SERVER.to_string(),
            mail_port: 25,
            mail_use_ssl: 0,
            mail_login: "mail@example.com".to_string(),
            mail_password_e: None,
            mail_from: "automailer <mail@example.com>".to_string(),
            mail_size: 25 * 1024 * 1024,
            mail_server_type: 0,
            mail_gmail_token: "{}".to_string(),

            config_calibre_dir: None,
            config_calibre_uuid: None,
            config_calibre_split: false,
            config_calibre_split_dir: None,
            config_port: DEFAULT_PORT,
            config_external_port: DEFAULT_PORT,
            config_kobo_sync_limit: DEFAULT_KOBO_SYNC_LIMIT,
            config_certfile: None,
            config_keyfile: None,
            config_trustedhosts: String::new(),
            config_calibre_web_title: "ShelfRS".to_string(),
            config_books_per_page: 60,
            config_random_books: 4,
            config_authors_max: 0,
            config_read_column: 0,
            config_title_regex: DEFAULT_TITLE_REGEX.to_string(),
            config_theme: 0,

            config_log_level: DEFAULT_LOG_LEVEL,
            config_logfile: DEFAULT_LOG_FILE.to_string(),
            config_access_log: 0,
            config_access_logfile: DEFAULT_ACCESS_LOG.to_string(),

            config_uploading: 0,
            config_anonbrowse: 0,
            config_public_reg: 0,
            config_remote_login: false,
            config_kobo_sync: false,

            config_default_role: 0,
            config_default_show: ADMIN_USER_SIDEBAR,
            config_default_language: "all".to_string(),
            config_default_locale: "en".to_string(),
            config_columns_to_ignore: None,

            config_denied_tags: String::new(),
            config_allowed_tags: String::new(),
            config_restricted_column: 0,
            config_denied_column_value: String::new(),
            config_allowed_column_value: String::new(),

            config_use_google_drive: false,
            config_google_drive_folder: None,
            config_google_drive_watch_changes_response: "{}".to_string(),

            config_use_goodreads: false,
            config_goodreads_api_key: None,
            config_googlebooks_api_key: String::new(),
            config_register_email: false,
            config_login_type: LOGIN_STANDARD,

            config_kobo_proxy: false,

            config_kepubifypath: None,
            config_converterpath: None,
            config_binariesdir: None,
            config_calibre: None,
            config_rarfile_location: None,
            config_upload_formats: EXTENSIONS_UPLOAD.join(","),
            config_unicode_filename: false,
            config_embed_metadata: true,

            config_updatechannel: UPDATE_STABLE,

            config_reverse_proxy_login_header_name: None,
            config_reverse_proxy_use_shared_secret: false,
            config_reverse_proxy_login_secret_header_name: String::new(),
            config_reverse_proxy_login_header_secret_e: None,
            config_reverse_proxy_trusted_ips: "127.0.0.1,::1".to_string(),
            config_allow_reverse_proxy_header_login: false,

            config_ldap_provider_url: "example.org".to_string(),
            config_ldap_port: 389,
            config_ldap_authentication: 0,
            config_ldap_encryption: 0,
            config_ldap_cacert_path: String::new(),
            config_ldap_cert_path: String::new(),
            config_ldap_key_path: String::new(),
            config_ldap_dn: "dc=example,dc=org".to_string(),
            config_ldap_user_object: "uid=%s".to_string(),
            config_ldap_member_user_object: String::new(),
            config_ldap_openldap: true,
            config_ldap_group_object_filter: "(&(objectclass=posixGroup)(cn=%s))".to_string(),
            config_ldap_group_members_field: "memberUid".to_string(),
            config_ldap_group_name: "calibreweb".to_string(),
            config_ldap_serv_username: "cn=admin,dc=example,dc=org".to_string(),
            config_ldap_serv_password_e: None,

            schedule_start_time: 4,
            schedule_duration: 10,
            schedule_generate_book_covers: false,
            schedule_generate_series_covers: false,
            schedule_reconnect: false,
            schedule_metadata_backup: false,

            config_password_policy: true,
            config_password_min_length: 8,
            config_password_number: true,
            config_password_lower: true,
            config_password_upper: true,
            config_password_character: true,
            config_password_special: true,
            config_session: 1,
            config_ratelimiter: true,
            config_limiter_uri: String::new(),
            config_limiter_options: String::new(),
            config_check_extensions: true,

            db_configured: false,
        }
    }
}

impl AppConfig {
    pub fn book_path(&self) -> Option<&str> {
        if self.config_calibre_split {
            self.config_calibre_split_dir.as_deref()
        } else {
            self.config_calibre_dir.as_deref()
        }
    }

    pub fn refresh_db_configured(&mut self) {
        self.db_configured = self
            .config_calibre_dir
            .as_deref()
            .filter(|d| !d.is_empty())
            .map(|d| std::path::Path::new(d).join("metadata.db").is_file())
            .unwrap_or(false);
    }

    pub fn mail_server_configured(&self) -> bool {
        (self.mail_server != DEFAULT_MAIL_SERVER && !self.mail_server.trim().is_empty() && self.mail_server_type == 0)
            || (self.mail_gmail_token != "{}"
                && !self.mail_gmail_token.trim().is_empty()
                && self.mail_server_type == 1)
    }

    pub fn list_denied_tags(&self) -> Vec<String> {
        split_csv(&self.config_denied_tags)
    }

    pub fn list_allowed_tags(&self) -> Vec<String> {
        split_csv(&self.config_allowed_tags)
    }

    pub fn list_denied_column_values(&self) -> Vec<String> {
        split_csv(&self.config_denied_column_value)
    }

    pub fn list_allowed_column_values(&self) -> Vec<String> {
        split_csv(&self.config_allowed_column_value)
    }
}

pub fn split_csv(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(crate::string_helper::strip_whitespaces)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}
