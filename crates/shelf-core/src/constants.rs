use std::collections::HashMap;
use std::path::PathBuf;

pub const STABLE_VERSION: &str = "0.6.28";
pub const DEFAULT_SETTINGS_FILE: &str = "app.db";
pub const DEFAULT_GDRIVE_FILE: &str = "gdrive.db";
pub const DEFAULT_MAIL_SERVER: &str = "mail.example.org";
pub const DEFAULT_PASSWORD: &str = "admin123";
pub const DEFAULT_PORT: u16 = 8083;
pub const DEFAULT_KOBO_SYNC_LIMIT: i64 = 100;
pub const MAX_KOBO_SYNC_LIMIT: i64 = 1000;
pub const DEFAULT_LOG_LEVEL: i64 = 20; // logging.INFO
pub const DEFAULT_LOG_FILE: &str = "calibre-web.log";
pub const DEFAULT_ACCESS_LOG: &str = "access.log";
pub const DEFAULT_TITLE_REGEX: &str = concat!(
    r"^(A|The|An|Der|Die|Das|Den|Ein|Eine",
    r"|Einen|Dem|Des|Einem|Eines|Le|La|Les|L'|Un|Une|Du|Au|Aux)(\s+|')"
);

// Role bitflags (must match cps/constants.py)
pub const ROLE_USER: i64 = 0;
pub const ROLE_ADMIN: i64 = 1 << 0;
pub const ROLE_DOWNLOAD: i64 = 1 << 1;
pub const ROLE_UPLOAD: i64 = 1 << 2;
pub const ROLE_EDIT: i64 = 1 << 3;
pub const ROLE_PASSWD: i64 = 1 << 4;
pub const ROLE_ANONYMOUS: i64 = 1 << 5;
pub const ROLE_EDIT_SHELFS: i64 = 1 << 6;
pub const ROLE_DELETE_BOOKS: i64 = 1 << 7;
pub const ROLE_VIEWER: i64 = 1 << 8;

pub const ADMIN_USER_ROLES: i64 = ROLE_ADMIN
    | ROLE_DOWNLOAD
    | ROLE_UPLOAD
    | ROLE_EDIT
    | ROLE_PASSWD
    | ROLE_EDIT_SHELFS
    | ROLE_DELETE_BOOKS
    | ROLE_VIEWER;

// Sidebar visibility bitflags (must match cps/constants.py)
pub const DETAIL_RANDOM: i64 = 1 << 0;
pub const SIDEBAR_LANGUAGE: i64 = 1 << 1;
pub const SIDEBAR_SERIES: i64 = 1 << 2;
pub const SIDEBAR_CATEGORY: i64 = 1 << 3;
pub const SIDEBAR_HOT: i64 = 1 << 4;
pub const SIDEBAR_RANDOM: i64 = 1 << 5;
pub const SIDEBAR_AUTHOR: i64 = 1 << 6;
pub const SIDEBAR_BEST_RATED: i64 = 1 << 7;
pub const SIDEBAR_READ_AND_UNREAD: i64 = 1 << 8;
pub const SIDEBAR_RECENT: i64 = 1 << 9;
pub const SIDEBAR_SORTED: i64 = 1 << 10;
pub const MATURE_CONTENT: i64 = 1 << 11;
pub const SIDEBAR_PUBLISHER: i64 = 1 << 12;
pub const SIDEBAR_RATING: i64 = 1 << 13;
pub const SIDEBAR_FORMAT: i64 = 1 << 14;
pub const SIDEBAR_ARCHIVED: i64 = 1 << 15;
pub const SIDEBAR_DOWNLOAD: i64 = 1 << 16;
pub const SIDEBAR_LIST: i64 = 1 << 17;

pub const ADMIN_USER_SIDEBAR: i64 = (SIDEBAR_LIST << 1) - 1;

// Update channels
pub const UPDATE_STABLE: i64 = 0;
pub const AUTO_UPDATE_STABLE: i64 = 1 << 0;
pub const UPDATE_NIGHTLY: i64 = 1 << 1;
pub const AUTO_UPDATE_NIGHTLY: i64 = 1 << 2;

// Login types
pub const LOGIN_STANDARD: i64 = 0;
pub const LOGIN_LDAP: i64 = 1;
pub const LOGIN_OAUTH: i64 = 2;

// LDAP auth modes
pub const LDAP_AUTH_ANONYMOUS: i64 = 0;
pub const LDAP_AUTH_UNAUTHENTICATE: i64 = 1;
pub const LDAP_AUTH_SIMPLE: i64 = 0;

// Thumbnail types & resolutions
pub const THUMBNAIL_TYPE_COVER: i64 = 1;
pub const THUMBNAIL_TYPE_SERIES: i64 = 2;
pub const THUMBNAIL_TYPE_AUTHOR: i64 = 3;

pub const COVER_THUMBNAIL_ORIGINAL: i64 = 0;
pub const COVER_THUMBNAIL_SMALL: i64 = 1;
pub const COVER_THUMBNAIL_MEDIUM: i64 = 2;
pub const COVER_THUMBNAIL_LARGE: i64 = 4;

// Read statuses
pub const READ_STATUS_UNREAD: i64 = 0;
pub const READ_STATUS_FINISHED: i64 = 1;
pub const READ_STATUS_IN_PROGRESS: i64 = 2;

// Supported extensions
pub const EXTENSIONS_AUDIO: &[&str] = &["mp3", "mp4", "ogg", "opus", "wav", "flac", "m4a", "m4b"];

pub const EXTENSIONS_CONVERT_FROM: &[&str] = &[
    "pdf", "epub", "mobi", "azw3", "docx", "rtf", "fb2", "lit", "lrf", "txt", "htmlz", "odt",
    "cbz", "cbr", "prc",
];

pub const EXTENSIONS_CONVERT_TO: &[&str] = &[
    "pdf", "epub", "mobi", "azw3", "docx", "rtf", "fb2", "lit", "lrf", "txt", "htmlz", "odt",
];

pub const EXTENSIONS_UPLOAD: &[&str] = &[
    "txt", "pdf", "epub", "kepub", "mobi", "azw", "azw3", "cbr", "cbz", "cbt", "cb7", "djvu",
    "djv", "prc", "doc", "docx", "fb2", "html", "rtf", "lit", "odt", "mp3", "mp4", "ogg", "opus",
    "wav", "flac", "m4a", "m4b",
];

#[inline]
pub fn has_flag(value: i64, bit_flag: i64) -> bool {
    (value & bit_flag) == bit_flag
}

pub fn all_roles() -> HashMap<&'static str, i64> {
    HashMap::from([
        ("admin_role", ROLE_ADMIN),
        ("download_role", ROLE_DOWNLOAD),
        ("upload_role", ROLE_UPLOAD),
        ("edit_role", ROLE_EDIT),
        ("passwd_role", ROLE_PASSWD),
        ("edit_shelf_role", ROLE_EDIT_SHELFS),
        ("delete_role", ROLE_DELETE_BOOKS),
        ("viewer_role", ROLE_VIEWER),
    ])
}

pub fn selected_roles(keys: &[String]) -> i64 {
    let roles = all_roles();
    keys.iter()
        .filter_map(|k| roles.get(k.as_str()).copied())
        .fold(0, |acc, r| acc | r)
}

pub fn default_port() -> u16 {
    match std::env::var("CALIBRE_PORT") {
        Ok(val) => val.parse::<u16>().unwrap_or_else(|_| {
            eprintln!(
                "Environment variable CALIBRE_PORT has invalid value ({val}), falling back to default ({DEFAULT_PORT})"
            );
            DEFAULT_PORT
        }),
        Err(_) => DEFAULT_PORT,
    }
}

pub fn base_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CALIBRE_BASE_DIR") {
        return PathBuf::from(dir);
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CALIBRE_DBPATH") {
        return PathBuf::from(dir);
    }
    base_dir()
}

pub fn static_dir() -> PathBuf {
    base_dir().join("assets").join("static")
}

pub fn translations_dir() -> PathBuf {
    base_dir().join("assets").join("translations")
}

pub fn cache_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CACHE_DIRECTORY").or_else(|_| std::env::var("CACHE_DIR")) {
        return PathBuf::from(dir);
    }
    base_dir().join("assets").join("cache")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_admin_roles_exclude_anonymous() {
        assert!(has_flag(ADMIN_USER_ROLES, ROLE_ADMIN));
        assert!(has_flag(ADMIN_USER_ROLES, ROLE_DOWNLOAD));
        assert!(has_flag(ADMIN_USER_ROLES, ROLE_VIEWER));
        assert!(!has_flag(ADMIN_USER_ROLES, ROLE_ANONYMOUS));
    }

    #[test]
    fn test_selected_roles() {
        let keys = vec!["admin_role".to_string(), "download_role".to_string()];
        assert_eq!(selected_roles(&keys), ROLE_ADMIN | ROLE_DOWNLOAD);
    }

    #[test]
    fn test_sidebar_mask() {
        assert!(has_flag(ADMIN_USER_SIDEBAR, DETAIL_RANDOM));
        assert!(has_flag(ADMIN_USER_SIDEBAR, SIDEBAR_LIST));
        assert_eq!(ADMIN_USER_SIDEBAR, (1 << 18) - 1);
    }
}
