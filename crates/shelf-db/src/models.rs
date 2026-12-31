use serde::{Deserialize, Serialize};

use shelf_core::constants;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub role: i64,
    #[serde(skip_serializing)]
    pub password: String,
    pub kindle_mail: String,
    pub locale: String,
    pub sidebar_view: i64,
    pub default_language: String,
    pub denied_tags: String,
    pub allowed_tags: String,
    pub denied_column_value: String,
    pub allowed_column_value: String,
    pub view_settings: String,
    pub kobo_only_shelves_sync: i64,
    #[serde(default)]
    pub is_child: bool,
    #[serde(default = "default_true")]
    pub check_uploads: bool,
}

fn default_true() -> bool {
    true
}

impl User {
    pub fn has_role(&self, flag: i64) -> bool {
        constants::has_flag(self.role, flag)
    }

    pub fn is_admin(&self) -> bool {
        self.has_role(constants::ROLE_ADMIN)
    }

    pub fn is_anonymous(&self) -> bool {
        self.has_role(constants::ROLE_ANONYMOUS)
    }

    pub fn is_child(&self) -> bool {
        self.is_child && !self.is_admin()
    }

    pub fn can_download(&self) -> bool {
        self.has_role(constants::ROLE_DOWNLOAD)
    }

    pub fn can_upload(&self) -> bool {
        self.has_role(constants::ROLE_UPLOAD)
    }

    pub fn can_edit(&self) -> bool {
        self.has_role(constants::ROLE_EDIT)
    }

    pub fn can_delete(&self) -> bool {
        self.has_role(constants::ROLE_DELETE_BOOKS)
    }

    pub fn can_view(&self) -> bool {
        self.has_role(constants::ROLE_VIEWER)
    }

    pub fn can_passwd(&self) -> bool {
        self.has_role(constants::ROLE_PASSWD)
    }

    pub fn can_edit_shelves(&self) -> bool {
        self.has_role(constants::ROLE_EDIT_SHELFS)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NamedItem {
    pub id: i64,
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookFormat {
    pub id: i64,
    pub format: String,
    pub uncompressed_size: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookIdentifier {
    pub id_type: String,
    pub val: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Book {
    pub id: i64,
    pub title: String,
    pub sort: String,
    pub author_sort: String,
    pub timestamp: String,
    pub pubdate: String,
    pub series_index: f64,
    pub isbn: String,
    pub lccn: String,
    pub path: String,
    pub uuid: String,
    pub has_cover: bool,
    pub last_modified: String,
    pub authors: Vec<NamedItem>,
    pub tags: Vec<NamedItem>,
    pub series: Option<NamedItem>,
    pub publishers: Vec<NamedItem>,
    pub languages: Vec<String>,
    pub rating: Option<i64>,
    pub comments: Option<String>,
    pub formats: Vec<BookFormat>,
    pub identifiers: Vec<BookIdentifier>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookSummary {
    pub id: i64,
    pub title: String,
    pub sort: String,
    pub author_sort: String,
    pub series_index: f64,
    pub has_cover: bool,
    pub path: String,
    pub uuid: String,
    pub timestamp: String,
    pub pubdate: String,
    pub last_modified: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shelf {
    pub id: i64,
    pub uuid: String,
    pub name: String,
    pub is_public: bool,
    pub user_id: i64,
    pub kobo_sync: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteAuthToken {
    pub id: i64,
    pub auth_token: String,
    pub user_id: Option<i64>,
    pub verified: bool,
    pub expiration: String,
    pub token_type: i64,
    pub request_ip: String,
    pub request_user_agent: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomColumn {
    pub id: i64,
    pub label: String,
    pub name: String,
    pub datatype: String,
    pub is_multiple: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbStats {
    pub books: usize,
    pub authors: usize,
    pub categories: usize,
    pub series: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LetterItem {
    pub id: String,
    pub name: String,
}

/// Filter options mirroring `calibre_db.common_filters()` for drop-in user visibility.
/// SQL specification for the set of books held by a single virtual library
/// (`cw_library` + `cw_library_book`), without modifying Calibre's `metadata.db`.
#[derive(Debug, Clone, Default)]
pub struct LibraryHoldSql {
    /// Books with `id <= starts_until` start in this library unless overridden.
    pub starts_until: i64,
    /// Explicit `state = 'added'` book IDs.
    pub added_ids: Vec<i64>,
    /// Book IDs with any non-added override (`removed`, `offered`, `declined`).
    pub blocked_ids: Vec<i64>,
}

/// Combined visibility + active-library filter compiled into `CalibreDb` queries.
#[derive(Debug, Clone, Default)]
pub struct LibraryFilter {
    /// Security restriction for child accounts: book must be in at least one of these holds.
    /// `Some(vec![])` means NO books visible.
    pub allow_any: Option<Vec<LibraryHoldSql>>,
    /// Security restriction for non-admin adults: hide books held ONLY by `private_holds`
    /// (unless also in `public_holds` or in `own_offered_ids`).
    pub private_holds: Vec<LibraryHoldSql>,
    pub public_holds: Vec<LibraryHoldSql>,
    pub own_offered_ids: Vec<i64>,
    /// View-only filter from top-bar library switcher (ignored by single-book access checks).
    pub chosen: Option<LibraryHoldSql>,
}

#[derive(Debug, Clone, Default)]
pub struct BookFilter {
    pub language: Option<String>,
    pub allowed_tags: Vec<String>,
    pub denied_tags: Vec<String>,
    pub restricted_column_id: i64,
    pub allowed_column_values: Vec<String>,
    pub denied_column_values: Vec<String>,
    pub library_filter: Option<LibraryFilter>,
    pub letter: Option<String>,
    pub author_id: Option<i64>,
    pub author_ids: Vec<i64>,
    pub publisher_id: Option<i64>,
    pub publisher_ids: Vec<i64>,
    pub tag_id: Option<i64>,
    pub tag_ids: Vec<i64>,
    pub series_id: Option<i64>,
    pub series_ids: Vec<i64>,
    pub rating_id: Option<i64>,
    pub min_rating: Option<i64>,
    pub unrated: bool,
    pub missing_cover: bool,
    pub has_cover: Option<bool>,
    pub has_description: Option<bool>,
    pub has_isbn: Option<bool>,
    pub has_tags: Option<bool>,
    pub has_series: Option<bool>,
    pub has_language: Option<bool>,
    pub recent_days: Option<i64>,
    pub added_since: Option<String>,
    pub added_until: Option<String>,
    pub modified_since: Option<String>,
    pub modified_until: Option<String>,
    pub pubdate_since: Option<String>,
    pub pubdate_until: Option<String>,
    pub min_size_bytes: Option<i64>,
    pub max_size_bytes: Option<i64>,
    pub language_id: Option<i64>,
    pub language_ids: Vec<i64>,
    pub format: Option<String>,
    pub search: Option<String>,
    pub title_search: Option<String>,
    pub author_search: Option<String>,
    pub publisher_search: Option<String>,
    pub tag_search: Option<String>,
    pub series_search: Option<String>,
    pub comments_search: Option<String>,
    pub include_ids: Option<Vec<i64>>,
    pub exclude_ids: Option<Vec<i64>>,
    pub sort: String,
    pub random: bool,
    pub offset: usize,
    pub limit: usize,
}

impl BookFilter {
    pub fn for_user(user: &User) -> Self {
        let lang = user.default_language.trim();
        let language = if !lang.is_empty() && !lang.eq_ignore_ascii_case("all") {
            Some(lang.to_string())
        } else {
            None
        };
        let allowed_tags = user
            .allowed_tags
            .split(',')
            .map(shelf_core::string_helper::strip_whitespaces)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        let denied_tags = user
            .denied_tags
            .split(',')
            .map(shelf_core::string_helper::strip_whitespaces)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        Self {
            language,
            allowed_tags,
            denied_tags,
            restricted_column_id: 0,
            allowed_column_values: user
                .allowed_column_value
                .split(',')
                .map(shelf_core::string_helper::strip_whitespaces)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
            denied_column_values: user
                .denied_column_value
                .split(',')
                .map(shelf_core::string_helper::strip_whitespaces)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
            sort: "new".into(),
            limit: 60,
            ..Default::default()
        }
    }

    /// Build a `BookFilter` combining user-level and global `AppConfig` restrictions
    /// matching Python `calibre_db.common_filters()`.
    pub fn for_user_and_config(user: &User, cfg: &shelf_core::AppConfig) -> Self {
        let mut f = Self::for_user(user);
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
        f
    }
}

impl Book {
    pub fn atom_timestamp(&self) -> String {
        let ts = self.last_modified.trim();
        if ts.len() >= 19 {
            format!("{}T{}+00:00", &ts[..10], &ts[11..19])
        } else if !ts.is_empty() {
            ts.to_string()
        } else {
            "2000-01-01T00:00:00+00:00".to_string()
        }
    }

    pub fn atom_pubdate(&self) -> String {
        let ts = self.pubdate.trim();
        if ts.len() >= 19 {
            format!("{}T{}+00:00", &ts[..10], &ts[11..19])
        } else {
            "2000-01-01T00:00:00+00:00".to_string()
        }
    }
}
