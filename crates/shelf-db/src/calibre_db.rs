use std::path::{Path, PathBuf};

use shelf_core::{CwError, CwResult};

use crate::models::{
    Book, BookFilter, BookFormat, BookIdentifier, BookSummary, CustomColumn, DbStats, LetterItem,
    NamedItem,
};
use crate::sqlite::{Connection, SqlValue};

/// Manages Calibre's `metadata.db` library database with drop-in SQL compatibility.
#[derive(Clone)]
pub struct CalibreDb {
    pub(crate) conn: Connection,
    pub(crate) library_dir: PathBuf,
    pub(crate) books_dir: PathBuf,
    pub(crate) has_legacy_book_isbn: bool,
    pub(crate) has_legacy_book_lccn: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum IndexKind {
    Books,
    Authors,
    Tags,
    Series,
}

impl CalibreDb {
    pub fn open<P: AsRef<Path>>(library_dir: P) -> CwResult<Self> {
        let dir = library_dir.as_ref().to_path_buf();
        let db_path = dir.join("metadata.db");
        if !db_path.is_file() {
            return Err(CwError::NotFound(format!(
                "metadata.db not found at {}",
                db_path.display()
            )));
        }
        let conn = Connection::open(&db_path)?;
        conn.register_calibre_functions()?;
        // Read-safe SQLite tuning (keeps desktop Calibre journal_mode untouched).
        let _ = conn.execute_batch(
            "PRAGMA cache_size=-32000;
             PRAGMA temp_store=MEMORY;
             PRAGMA mmap_size=268435456;",
        );
        let book_columns: Vec<String> = conn
            .query_rows("PRAGMA table_info(books)", &[])
            .map(|rows| {
                rows.iter()
                    .filter_map(|r| r.get(1).and_then(|v| v.as_string()))
                    .collect()
            })
            .unwrap_or_default();
        let has_legacy_book_isbn = book_columns.iter().any(|name| name == "isbn");
        let has_legacy_book_lccn = book_columns.iter().any(|name| name == "lccn");
        Ok(Self {
            conn,
            library_dir: dir.clone(),
            books_dir: dir,
            has_legacy_book_isbn,
            has_legacy_book_lccn,
        })
    }

    /// Column list for selecting `isbn`/`lccn` from `books`, falling back to empty
    /// literals on modern Calibre schemas where they live only in `identifiers`.
    fn book_isbn_lccn_columns(&self) -> String {
        let isbn = if self.has_legacy_book_isbn { "isbn" } else { "'' AS isbn" };
        let lccn = if self.has_legacy_book_lccn { "lccn" } else { "'' AS lccn" };
        format!("{isbn}, {lccn}")
    }

    /// Open a split Calibre library where `metadata.db` lives in `db_dir` and book files live in `books_dir`.
    pub fn open_split<P: AsRef<Path>, Q: AsRef<Path>>(db_dir: P, books_dir: Q) -> CwResult<Self> {
        let mut db = Self::open(db_dir)?;
        db.books_dir = books_dir.as_ref().to_path_buf();
        Ok(db)
    }

    /// Apply SQLite PRAGMAs safe and fast for libraries stored on SMB / NFS network shares
    /// (disables mmap to avoid SIGBUS/hangs, raises read cache to 64 MB, lengthens busy timeout).
    pub fn apply_network_share_pragmas(&self, network_share_mode: bool) {
        let sql = if network_share_mode {
            "PRAGMA mmap_size=0;
             PRAGMA cache_size=-64000;
             PRAGMA busy_timeout=15000;
             PRAGMA temp_store=MEMORY;"
        } else {
            "PRAGMA mmap_size=268435456;
             PRAGMA cache_size=-32000;
             PRAGMA busy_timeout=5000;
             PRAGMA temp_store=MEMORY;"
        };
        let _ = self.conn.execute_batch(sql);
    }

    /// Directory containing `metadata.db`.
    pub fn metadata_dir(&self) -> &Path {
        &self.library_dir
    }

    /// Directory containing ebook files (differs from `metadata_dir` when split library is enabled).
    pub fn library_dir(&self) -> &Path {
        &self.books_dir
    }

    pub fn is_split(&self) -> bool {
        self.books_dir != self.library_dir
    }

    pub fn library_uuid(&self) -> CwResult<Option<String>> {
        let row = self
            .conn
            .query_one("SELECT uuid FROM library_id LIMIT 1", &[])?;
        Ok(row.and_then(|r| r[0].as_string()))
    }

    pub fn count_books(&self) -> CwResult<usize> {
        let row = self.conn.query_one("SELECT COUNT(*) FROM books", &[])?;
        Ok(row.and_then(|r| r[0].as_i64()).unwrap_or(0) as usize)
    }

    pub fn count_stats(&self) -> CwResult<DbStats> {
        let books = self.count_books()?;
        let authors = self
            .conn
            .query_one("SELECT COUNT(*) FROM authors", &[])?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0) as usize;
        let categories = self
            .conn
            .query_one("SELECT COUNT(*) FROM tags", &[])?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0) as usize;
        let series = self
            .conn
            .query_one("SELECT COUNT(*) FROM series", &[])?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0) as usize;
        Ok(DbStats {
            books,
            authors,
            categories,
            series,
        })
    }

    pub fn get_custom_columns(&self, read_column_id: i64) -> CwResult<Vec<CustomColumn>> {
        let rows = self.conn.query_rows(
            "SELECT id, label, name, datatype, is_multiple FROM custom_columns \
             WHERE datatype NOT IN ('composite', 'series') ORDER BY name",
            &[],
        )?;
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                let id = r[0].as_i64().unwrap_or(0);
                if read_column_id > 0 && id == read_column_id {
                    return None;
                }
                Some(CustomColumn {
                    id,
                    label: r[1].as_string().unwrap_or_default(),
                    name: r[2].as_string().unwrap_or_default(),
                    datatype: r[3].as_string().unwrap_or_default(),
                    is_multiple: r[4].as_bool().unwrap_or(false),
                })
            })
            .collect())
    }

    /// Read actual values of Calibre custom columns (`custom_column_<id>`) for a given book.
    pub fn get_custom_column_values(&self, book_id: i64, read_column_id: i64) -> CwResult<Vec<(String, String)>> {
        let cols = self.get_custom_columns(read_column_id)?;
        let mut out = Vec::new();
        for c in cols {
            let table = format!("custom_column_{}", c.id);
            let link_table = format!("books_custom_column_{}_link", c.id);
            let value_sql = if matches!(c.datatype.as_str(), "bool" | "int" | "float" | "datetime" | "comments") {
                format!("SELECT value FROM {table} WHERE book = ?")
            } else {
                format!(
                    "SELECT v.value FROM {table} v JOIN {link_table} l ON l.value = v.id WHERE l.book = ?"
                )
            };
            if let Ok(rows) = self.conn.query_rows(&value_sql, &[SqlValue::Integer(book_id)]) {
                let vals: Vec<String> = rows
                    .into_iter()
                    .filter_map(|r| match &r[0] {
                        SqlValue::Null => None,
                        SqlValue::Integer(v) if c.datatype == "bool" => {
                            Some(if *v != 0 { "Yes".into() } else { "No".into() })
                        }
                        SqlValue::Integer(v) if c.datatype == "rating" => {
                            Some(format!("{} Stars", v / 2))
                        }
                        other => other.as_string().filter(|s| !s.trim().is_empty()),
                    })
                    .collect();
                if !vals.is_empty() {
                    out.push((c.name, vals.join(", ")));
                }
            }
        }
        Ok(out)
    }

    pub fn list_books(
        &self,
        page: usize,
        per_page: usize,
        sort: Option<&str>,
        search: Option<&str>,
    ) -> CwResult<(Vec<BookSummary>, usize)> {
        let per_page = per_page.clamp(1, 200);
        let offset = page.saturating_sub(1) * per_page;

        let filter = BookFilter {
            sort: sort.unwrap_or("new").to_string(),
            search: search.map(String::from),
            offset,
            limit: per_page,
            ..Default::default()
        };
        let (books, total) = self.query_books_full(&filter)?;
        let summaries = books
            .into_iter()
            .map(|b| BookSummary {
                id: b.id,
                title: b.title,
                sort: b.sort,
                author_sort: b.author_sort,
                series_index: b.series_index,
                has_cover: b.has_cover,
                path: b.path,
                uuid: b.uuid,
                timestamp: b.timestamp,
                pubdate: b.pubdate,
                last_modified: b.last_modified,
            })
            .collect();
        Ok((summaries, total))
    }

    /// Full drop-in Calibre SQL query supporting user visibility rules, OPDS filters,
    /// full-text LIKE search across metadata tables, advanced search fields, and sorting.
    pub fn query_books_full(&self, f: &BookFilter) -> CwResult<(Vec<Book>, usize)> {
        let mut clauses: Vec<String> = Vec::new();
        let mut params: Vec<SqlValue> = Vec::new();

        // Language visibility (user.default_language)
        if let Some(ref lang) = f.language {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_languages_link bll JOIN languages la ON la.id = bll.lang_code WHERE bll.book = b.id AND lower(la.lang_code) = lower(?))".into(),
            );
            params.push(SqlValue::Text(lang.clone()));
        }

        // Allowed tags (user.allowed_tags)
        if !f.allowed_tags.is_empty() {
            let ph = placeholders(f.allowed_tags.len());
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM books_tags_link btl JOIN tags t ON t.id = btl.tag WHERE btl.book = b.id AND t.name IN ({ph}))"
            ));
            for tag in &f.allowed_tags {
                params.push(SqlValue::Text(tag.clone()));
            }
        }

        // Denied tags (user.denied_tags)
        if !f.denied_tags.is_empty() {
            let ph = placeholders(f.denied_tags.len());
            clauses.push(format!(
                "NOT EXISTS (SELECT 1 FROM books_tags_link btl JOIN tags t ON t.id = btl.tag WHERE btl.book = b.id AND t.name IN ({ph}))"
            ));
            for tag in &f.denied_tags {
                params.push(SqlValue::Text(tag.clone()));
            }
        }

        // Restricted custom column filtering (config_restricted_column + allowed/denied_column_value)
        if f.restricted_column_id > 0 && (!f.allowed_column_values.is_empty() || !f.denied_column_values.is_empty()) {
            let col_tbl = format!("custom_column_{}", f.restricted_column_id);
            let lnk_tbl = format!("books_custom_column_{}_link", f.restricted_column_id);
            let is_direct = self
                .conn
                .query_one(
                    "SELECT datatype FROM custom_columns WHERE id = ? LIMIT 1",
                    &[SqlValue::Integer(f.restricted_column_id)],
                )
                .ok()
                .flatten()
                .and_then(|r| r[0].as_string())
                .map(|dt| matches!(dt.as_str(), "bool" | "int" | "float" | "datetime" | "comments"))
                .unwrap_or(false);
            if !f.allowed_column_values.is_empty() {
                let ph = placeholders(f.allowed_column_values.len());
                if is_direct {
                    clauses.push(format!(
                        "EXISTS (SELECT 1 FROM {col_tbl} v WHERE v.book = b.id AND CAST(v.value AS TEXT) IN ({ph}))"
                    ));
                } else {
                    clauses.push(format!(
                        "EXISTS (SELECT 1 FROM {lnk_tbl} l JOIN {col_tbl} v ON v.id = l.value WHERE l.book = b.id AND CAST(v.value AS TEXT) IN ({ph}))"
                    ));
                }
                for v in &f.allowed_column_values {
                    params.push(SqlValue::Text(v.clone()));
                }
            }
            if !f.denied_column_values.is_empty() {
                let ph = placeholders(f.denied_column_values.len());
                if is_direct {
                    clauses.push(format!(
                        "NOT EXISTS (SELECT 1 FROM {col_tbl} v WHERE v.book = b.id AND CAST(v.value AS TEXT) IN ({ph}))"
                    ));
                } else {
                    clauses.push(format!(
                        "NOT EXISTS (SELECT 1 FROM {lnk_tbl} l JOIN {col_tbl} v ON v.id = l.value WHERE l.book = b.id AND CAST(v.value AS TEXT) IN ({ph}))"
                    ));
                }
                for v in &f.denied_column_values {
                    params.push(SqlValue::Text(v.clone()));
                }
            }
        }

        // Letter filter ("00" means all)
        if let Some(ref letter) = f.letter {
            if letter != "00" && !letter.is_empty() {
                clauses.push("upper(b.sort) LIKE upper(?)".into());
                params.push(SqlValue::Text(format!("{letter}%")));
            }
        }

        if let Some(author_id) = f.author_id {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_authors_link bal WHERE bal.book = b.id AND bal.author = ?)".into(),
            );
            params.push(SqlValue::Integer(author_id));
        }
        if !f.author_ids.is_empty() {
            let ph = placeholders(f.author_ids.len());
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM books_authors_link bal WHERE bal.book = b.id AND bal.author IN ({ph}))"
            ));
            for &id in &f.author_ids {
                params.push(SqlValue::Integer(id));
            }
        }

        if let Some(publisher_id) = f.publisher_id {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_publishers_link bpl WHERE bpl.book = b.id AND bpl.publisher = ?)".into(),
            );
            params.push(SqlValue::Integer(publisher_id));
        }
        if !f.publisher_ids.is_empty() {
            let ph = placeholders(f.publisher_ids.len());
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM books_publishers_link bpl WHERE bpl.book = b.id AND bpl.publisher IN ({ph}))"
            ));
            for &id in &f.publisher_ids {
                params.push(SqlValue::Integer(id));
            }
        }

        if let Some(tag_id) = f.tag_id {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_tags_link btl WHERE btl.book = b.id AND btl.tag = ?)".into(),
            );
            params.push(SqlValue::Integer(tag_id));
        }
        if !f.tag_ids.is_empty() {
            let ph = placeholders(f.tag_ids.len());
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM books_tags_link btl WHERE btl.book = b.id AND btl.tag IN ({ph}))"
            ));
            for &id in &f.tag_ids {
                params.push(SqlValue::Integer(id));
            }
        }

        if let Some(series_id) = f.series_id {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_series_link bsl WHERE bsl.book = b.id AND bsl.series = ?)".into(),
            );
            params.push(SqlValue::Integer(series_id));
        }
        if !f.series_ids.is_empty() {
            let ph = placeholders(f.series_ids.len());
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM books_series_link bsl WHERE bsl.book = b.id AND bsl.series IN ({ph}))"
            ));
            for &id in &f.series_ids {
                params.push(SqlValue::Integer(id));
            }
        }

        if let Some(rating_id) = f.rating_id {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_ratings_link brl WHERE brl.book = b.id AND brl.rating = ?)".into(),
            );
            params.push(SqlValue::Integer(rating_id));
        }

        if let Some(min_rating) = f.min_rating {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_ratings_link brl JOIN ratings r ON r.id = brl.rating WHERE brl.book = b.id AND r.rating > ?)".into(),
            );
            params.push(SqlValue::Integer(min_rating));
        }

        if f.unrated {
            clauses.push(
                "NOT EXISTS (SELECT 1 FROM books_ratings_link brl JOIN ratings r ON r.id = brl.rating WHERE brl.book = b.id AND r.rating > 0)".into(),
            );
        }

        if f.missing_cover {
            clauses.push("COALESCE(b.has_cover, 0) = 0".into());
        }
        if let Some(has_cover) = f.has_cover {
            clauses.push(if has_cover {
                "COALESCE(b.has_cover, 0) != 0".into()
            } else {
                "COALESCE(b.has_cover, 0) = 0".into()
            });
        }

        let push_presence = |clauses: &mut Vec<String>, flag: Option<bool>, sql: &str| {
            if let Some(want) = flag {
                clauses.push(if want {
                    format!("({sql})")
                } else {
                    format!("NOT ({sql})")
                });
            }
        };
        push_presence(
            &mut clauses,
            f.has_description,
            "EXISTS (SELECT 1 FROM comments c WHERE c.book = b.id AND trim(COALESCE(c.text, '')) != '')",
        );
        let has_isbn_sql = if self.has_legacy_book_isbn {
            "trim(COALESCE(b.isbn, '')) != '' OR EXISTS (SELECT 1 FROM identifiers i WHERE i.book = b.id AND lower(i.type) IN ('isbn', 'isbn13', 'isbn10') AND trim(COALESCE(i.val, '')) != '')"
        } else {
            "EXISTS (SELECT 1 FROM identifiers i WHERE i.book = b.id AND lower(i.type) IN ('isbn', 'isbn13', 'isbn10') AND trim(COALESCE(i.val, '')) != '')"
        };
        push_presence(&mut clauses, f.has_isbn, has_isbn_sql);
        push_presence(
            &mut clauses,
            f.has_tags,
            "EXISTS (SELECT 1 FROM books_tags_link btl WHERE btl.book = b.id)",
        );
        push_presence(
            &mut clauses,
            f.has_series,
            "EXISTS (SELECT 1 FROM books_series_link bsl WHERE bsl.book = b.id)",
        );
        push_presence(
            &mut clauses,
            f.has_language,
            "EXISTS (SELECT 1 FROM books_languages_link bll WHERE bll.book = b.id)",
        );

        if let Some(days) = f.recent_days.filter(|&d| d > 0) {
            let cutoff = (chrono::Utc::now() - chrono::Duration::days(days))
                .format("%Y-%m-%d %H:%M:%S")
                .to_string();
            clauses.push("b.timestamp >= ?".into());
            params.push(SqlValue::Text(cutoff));
        }
        let date_filters = [
            ("substr(COALESCE(b.timestamp, ''), 1, 10) >= ?", f.added_since.as_deref()),
            ("substr(COALESCE(b.timestamp, ''), 1, 10) <= ?", f.added_until.as_deref()),
            ("substr(COALESCE(b.last_modified, ''), 1, 10) >= ?", f.modified_since.as_deref()),
            ("substr(COALESCE(b.last_modified, ''), 1, 10) <= ?", f.modified_until.as_deref()),
            ("substr(COALESCE(b.pubdate, ''), 1, 10) >= ?", f.pubdate_since.as_deref()),
            ("substr(COALESCE(b.pubdate, ''), 1, 10) <= ?", f.pubdate_until.as_deref()),
        ];
        for (sql, value) in date_filters {
            if let Some(v) = value.map(str::trim).filter(|s| !s.is_empty()) {
                clauses.push(sql.into());
                params.push(SqlValue::Text(v.to_string()));
            }
        }
        let size_expr = "COALESCE((SELECT MAX(d.uncompressed_size) FROM data d WHERE d.book = b.id), 0)";
        if let Some(min_bytes) = f.min_size_bytes.filter(|&v| v > 0) {
            clauses.push(format!("{size_expr} >= ?"));
            params.push(SqlValue::Integer(min_bytes));
        }
        if let Some(max_bytes) = f.max_size_bytes.filter(|&v| v > 0) {
            clauses.push(format!("{size_expr} <= ?"));
            params.push(SqlValue::Integer(max_bytes));
        }

        if let Some(language_id) = f.language_id {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_languages_link bll WHERE bll.book = b.id AND bll.lang_code = ?)".into(),
            );
            params.push(SqlValue::Integer(language_id));
        }
        if !f.language_ids.is_empty() {
            let ph = placeholders(f.language_ids.len());
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM books_languages_link bll WHERE bll.book = b.id AND bll.lang_code IN ({ph}))"
            ));
            for &id in &f.language_ids {
                params.push(SqlValue::Integer(id));
            }
        }

        if let Some(ref fmt) = f.format {
            clauses.push(
                "EXISTS (SELECT 1 FROM data d WHERE d.book = b.id AND upper(d.format) = upper(?))".into(),
            );
            params.push(SqlValue::Text(fmt.clone()));
        }

        // General search across Calibre tables (accent-insensitive + token-wise fuzzy)
        if let Some(q) = f.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let tokens = shelf_core::string_helper::search_tokens(q);
            if !tokens.is_empty() {
                let mut token_clauses: Vec<String> = Vec::new();
                let mut token_params: Vec<SqlValue> = Vec::new();
                for tok in &tokens {
                    let mut parts: Vec<&str> = vec![
                        "search_match(b.title, ?)",
                        "search_match(b.author_sort, ?)",
                    ];
                    if self.has_legacy_book_isbn {
                        parts.push("search_contains(b.isbn, ?)");
                    }
                    parts.extend([
                        "EXISTS (SELECT 1 FROM identifiers i WHERE i.book = b.id AND lower(i.type) IN ('isbn', 'isbn13', 'isbn10') AND search_contains(i.val, ?))",
                        "EXISTS (SELECT 1 FROM books_authors_link bal JOIN authors a ON a.id = bal.author WHERE bal.book = b.id AND search_match(a.name, ?))",
                        "EXISTS (SELECT 1 FROM books_tags_link btl JOIN tags t ON t.id = btl.tag WHERE btl.book = b.id AND search_match(t.name, ?))",
                        "EXISTS (SELECT 1 FROM books_series_link bsl JOIN series s ON s.id = bsl.series WHERE bsl.book = b.id AND search_match(s.name, ?))",
                        "EXISTS (SELECT 1 FROM books_publishers_link bpl JOIN publishers p ON p.id = bpl.publisher WHERE bpl.book = b.id AND search_match(p.name, ?))",
                        "EXISTS (SELECT 1 FROM comments c WHERE c.book = b.id AND search_contains(c.text, ?))",
                    ]);
                    let placeholder_count = parts.len();
                    token_clauses.push(format!("({})", parts.join(" OR ")));
                    for _ in 0..placeholder_count {
                        token_params.push(SqlValue::Text(tok.clone()));
                    }
                }
                clauses.push(format!("({})", token_clauses.join(" AND ")));
                params.extend(token_params);
            }
        }

        // Field-specific advanced search filters
        if let Some(v) = f.title_search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push("search_match(b.title, ?)".into());
            params.push(SqlValue::Text(v.to_string()));
        }
        if let Some(v) = f.author_search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_authors_link bal JOIN authors a ON a.id = bal.author WHERE bal.book = b.id AND search_match(a.name, ?))".into(),
            );
            params.push(SqlValue::Text(v.to_string()));
        }
        if let Some(v) = f.publisher_search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_publishers_link bpl JOIN publishers p ON p.id = bpl.publisher WHERE bpl.book = b.id AND search_match(p.name, ?))".into(),
            );
            params.push(SqlValue::Text(v.to_string()));
        }
        if let Some(v) = f.tag_search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_tags_link btl JOIN tags t ON t.id = btl.tag WHERE btl.book = b.id AND search_match(t.name, ?))".into(),
            );
            params.push(SqlValue::Text(v.to_string()));
        }
        if let Some(v) = f.series_search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push(
                "EXISTS (SELECT 1 FROM books_series_link bsl JOIN series s ON s.id = bsl.series WHERE bsl.book = b.id AND search_match(s.name, ?))".into(),
            );
            params.push(SqlValue::Text(v.to_string()));
        }
        if let Some(v) = f.comments_search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push(
                "EXISTS (SELECT 1 FROM comments c WHERE c.book = b.id AND search_contains(c.text, ?))".into(),
            );
            params.push(SqlValue::Text(v.to_string()));
        }

        // Explicit ID inclusion (shelves, hot books, read books)
        if let Some(ref ids) = f.include_ids {
            if ids.is_empty() {
                return Ok((Vec::new(), 0));
            }
            let ph = placeholders(ids.len());
            clauses.push(format!("b.id IN ({ph})"));
            for id in ids {
                params.push(SqlValue::Integer(*id));
            }
        }

        // Explicit ID exclusion (unread books)
        if let Some(ref ids) = f.exclude_ids {
            if !ids.is_empty() {
                let ph = placeholders(ids.len());
                clauses.push(format!("b.id NOT IN ({ph})"));
                for id in ids {
                    params.push(SqlValue::Integer(*id));
                }
            }
        }

        // Virtual library visibility & top-bar library switcher (CWA-style)
        if let Some(ref lf) = f.library_filter {
            push_library_filter_sql(lf, true, &mut clauses, &mut params);
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };

        let count_sql = format!("SELECT COUNT(*) FROM books b {where_sql}");
        let total = self
            .conn
            .query_one(&count_sql, &params)?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0) as usize;

        let limit = f.limit.clamp(1, 500);
        let preserve_order = f.sort == "stored" && f.include_ids.is_some();

        let order_sql = if f.random || f.sort == "random" {
            "ORDER BY random()".to_string()
        } else {
            match f.sort.as_str() {
                "old" | "idasc" => "ORDER BY b.timestamp ASC, b.id ASC".into(),
                "modnew" => "ORDER BY b.last_modified DESC, b.id DESC".into(),
                "modold" => "ORDER BY b.last_modified ASC, b.id ASC".into(),
                "abc" => "ORDER BY b.sort COLLATE NOCASE ASC, b.id ASC".into(),
                "zyx" => "ORDER BY b.sort COLLATE NOCASE DESC, b.id DESC".into(),
                "authaz" => "ORDER BY b.author_sort COLLATE NOCASE ASC, b.sort COLLATE NOCASE ASC, b.id ASC".into(),
                "authza" => "ORDER BY b.author_sort COLLATE NOCASE DESC, b.sort COLLATE NOCASE ASC, b.id ASC".into(),
                "pubnew" => "ORDER BY b.pubdate DESC, b.sort COLLATE NOCASE ASC, b.id DESC".into(),
                "pubold" => "ORDER BY b.pubdate ASC, b.sort COLLATE NOCASE ASC, b.id ASC".into(),
                "series" | "seriesasc" => "ORDER BY COALESCE((SELECT s.sort FROM books_series_link bsl JOIN series s ON s.id = bsl.series WHERE bsl.book = b.id LIMIT 1), 'zzzzzzzz') COLLATE NOCASE ASC, b.series_index ASC, b.sort COLLATE NOCASE ASC, b.id ASC".into(),
                "seriesdesc" => "ORDER BY COALESCE((SELECT s.sort FROM books_series_link bsl JOIN series s ON s.id = bsl.series WHERE bsl.book = b.id LIMIT 1), '') COLLATE NOCASE DESC, b.series_index DESC, b.sort COLLATE NOCASE ASC, b.id DESC".into(),
                "rating" | "ratingdesc" => "ORDER BY COALESCE((SELECT r.rating FROM books_ratings_link brl JOIN ratings r ON r.id = brl.rating WHERE brl.book = b.id LIMIT 1), -1) DESC, b.sort COLLATE NOCASE ASC, b.id DESC".into(),
                "ratingasc" => "ORDER BY COALESCE((SELECT r.rating FROM books_ratings_link brl JOIN ratings r ON r.id = brl.rating WHERE brl.book = b.id LIMIT 1), 99) ASC, b.sort COLLATE NOCASE ASC, b.id ASC".into(),
                "sizelarge" => "ORDER BY COALESCE((SELECT MAX(d.uncompressed_size) FROM data d WHERE d.book = b.id), 0) DESC, b.id DESC".into(),
                "sizesmall" => "ORDER BY COALESCE((SELECT MIN(d.uncompressed_size) FROM data d WHERE d.book = b.id), 0) ASC, b.id ASC".into(),
                "stored" => "ORDER BY b.id ASC".into(),
                _ => "ORDER BY b.timestamp DESC, b.id DESC".into(),
            }
        };

        let id_sql = if preserve_order {
            format!("SELECT b.id FROM books b {where_sql}")
        } else {
            format!(
                "SELECT b.id FROM books b {where_sql} {order_sql} LIMIT {} OFFSET {}",
                limit, f.offset
            )
        };

        let mut id_list: Vec<i64> = self
            .conn
            .query_rows(&id_sql, &params)?
            .into_iter()
            .filter_map(|r| r[0].as_i64())
            .collect();

        if preserve_order {
            if let Some(ref desired) = f.include_ids {
                let mut ordered = Vec::with_capacity(id_list.len());
                for id in desired {
                    if id_list.contains(id) {
                        ordered.push(*id);
                    }
                }
                id_list = ordered
                    .into_iter()
                    .skip(f.offset)
                    .take(limit)
                    .collect();
            }
        }

        let books = self.get_books_batch(&id_list)?;
        Ok((books, total))
    }

    /// Batch-load full `Book` records and all relations in ~10 SQL queries total
    /// instead of 10*N queries (eliminates the N+1 bottleneck on book grids & OPDS feeds).
    pub fn get_books_batch(&self, id_list: &[i64]) -> CwResult<Vec<Book>> {
        use std::collections::HashMap;
        if id_list.is_empty() {
            return Ok(Vec::new());
        }
        let ph = placeholders(id_list.len());
        let params: Vec<SqlValue> = id_list.iter().map(|&id| SqlValue::Integer(id)).collect();

        let mut base_map: HashMap<i64, Book> = HashMap::with_capacity(id_list.len());
        let isbn_cols = self.book_isbn_lccn_columns();
        let book_sql = format!(
            "SELECT id, title, sort, author_sort, timestamp, pubdate, series_index, {isbn_cols}, path, uuid, has_cover, last_modified FROM books WHERE id IN ({ph})"
        );
        for r in self.conn.query_rows(&book_sql, &params)? {
            let id = r[0].as_i64().unwrap_or(0);
            base_map.insert(
                id,
                Book {
                    id,
                    title: r[1].as_string().unwrap_or_default(),
                    sort: r[2].as_string().unwrap_or_default(),
                    author_sort: r[3].as_string().unwrap_or_default(),
                    timestamp: r[4].as_string().unwrap_or_default(),
                    pubdate: r[5].as_string().unwrap_or_default(),
                    series_index: r[6].as_f64().unwrap_or(1.0),
                    isbn: r[7].as_string().unwrap_or_default(),
                    lccn: r[8].as_string().unwrap_or_default(),
                    path: r[9].as_string().unwrap_or_default(),
                    uuid: r[10].as_string().unwrap_or_default(),
                    has_cover: r[11].as_bool().unwrap_or(false),
                    last_modified: r[12].as_string().unwrap_or_default(),
                    authors: Vec::new(),
                    tags: Vec::new(),
                    series: None,
                    publishers: Vec::new(),
                    languages: Vec::new(),
                    rating: None,
                    comments: None,
                    formats: Vec::new(),
                    identifiers: Vec::new(),
                },
            );
        }

        let auth_sql = format!(
            "SELECT l.book, a.id, a.name FROM authors a JOIN books_authors_link l ON l.author = a.id WHERE l.book IN ({ph}) ORDER BY a.sort, a.name"
        );
        for x in self.conn.query_rows(&auth_sql, &params)? {
            if let Some(b) = base_map.get_mut(&x[0].as_i64().unwrap_or(0)) {
                b.authors.push(NamedItem {
                    id: x[1].as_i64().unwrap_or(0),
                    name: x[2].as_string().unwrap_or_default(),
                    count: 1,
                });
            }
        }

        let tag_sql = format!(
            "SELECT l.book, t.id, t.name FROM tags t JOIN books_tags_link l ON l.tag = t.id WHERE l.book IN ({ph}) ORDER BY t.name"
        );
        for x in self.conn.query_rows(&tag_sql, &params)? {
            if let Some(b) = base_map.get_mut(&x[0].as_i64().unwrap_or(0)) {
                b.tags.push(NamedItem {
                    id: x[1].as_i64().unwrap_or(0),
                    name: x[2].as_string().unwrap_or_default(),
                    count: 1,
                });
            }
        }

        let ser_sql = format!(
            "SELECT l.book, s.id, s.name FROM series s JOIN books_series_link l ON l.series = s.id WHERE l.book IN ({ph})"
        );
        for x in self.conn.query_rows(&ser_sql, &params)? {
            if let Some(b) = base_map.get_mut(&x[0].as_i64().unwrap_or(0)) {
                if b.series.is_none() {
                    b.series = Some(NamedItem {
                        id: x[1].as_i64().unwrap_or(0),
                        name: x[2].as_string().unwrap_or_default(),
                        count: 1,
                    });
                }
            }
        }

        let pub_sql = format!(
            "SELECT l.book, p.id, p.name FROM publishers p JOIN books_publishers_link l ON l.publisher = p.id WHERE l.book IN ({ph}) ORDER BY p.name"
        );
        for x in self.conn.query_rows(&pub_sql, &params)? {
            if let Some(b) = base_map.get_mut(&x[0].as_i64().unwrap_or(0)) {
                b.publishers.push(NamedItem {
                    id: x[1].as_i64().unwrap_or(0),
                    name: x[2].as_string().unwrap_or_default(),
                    count: 1,
                });
            }
        }

        let lang_sql = format!(
            "SELECT l.book, la.lang_code FROM languages la JOIN books_languages_link l ON l.lang_code = la.id WHERE l.book IN ({ph}) ORDER BY l.item_order"
        );
        for x in self.conn.query_rows(&lang_sql, &params)? {
            if let Some(b) = base_map.get_mut(&x[0].as_i64().unwrap_or(0)) {
                if let Some(code) = x[1].as_string() {
                    b.languages.push(code);
                }
            }
        }

        let rat_sql = format!(
            "SELECT l.book, r.rating FROM ratings r JOIN books_ratings_link l ON l.rating = r.id WHERE l.book IN ({ph})"
        );
        for x in self.conn.query_rows(&rat_sql, &params)? {
            if let Some(b) = base_map.get_mut(&x[0].as_i64().unwrap_or(0)) {
                if b.rating.is_none() {
                    b.rating = x[1].as_i64();
                }
            }
        }

        let cmt_sql = format!("SELECT book, text FROM comments WHERE book IN ({ph})");
        for x in self.conn.query_rows(&cmt_sql, &params)? {
            if let Some(b) = base_map.get_mut(&x[0].as_i64().unwrap_or(0)) {
                if b.comments.is_none() {
                    b.comments = x[1].as_string();
                }
            }
        }

        let fmt_sql = format!(
            "SELECT book, id, format, uncompressed_size, name FROM data WHERE book IN ({ph}) ORDER BY format"
        );
        for x in self.conn.query_rows(&fmt_sql, &params)? {
            if let Some(b) = base_map.get_mut(&x[0].as_i64().unwrap_or(0)) {
                b.formats.push(BookFormat {
                    id: x[1].as_i64().unwrap_or(0),
                    format: x[2].as_string().unwrap_or_default(),
                    uncompressed_size: x[3].as_i64().unwrap_or(0),
                    name: x[4].as_string().unwrap_or_default(),
                });
            }
        }

        let id_sql = format!(
            "SELECT book, type, val FROM identifiers WHERE book IN ({ph}) ORDER BY type"
        );
        for x in self.conn.query_rows(&id_sql, &params)? {
            if let Some(b) = base_map.get_mut(&x[0].as_i64().unwrap_or(0)) {
                b.identifiers.push(BookIdentifier {
                    id_type: x[1].as_string().unwrap_or_default(),
                    val: x[2].as_string().unwrap_or_default(),
                });
            }
        }

        for b in base_map.values_mut() {
            fill_isbn_lccn_from_identifiers(b);
        }

        let mut books = Vec::with_capacity(id_list.len());
        for id in id_list {
            if let Some(b) = base_map.remove(id) {
                books.push(b);
            }
        }
        Ok(books)
    }

    pub fn get_book_by_uuid(&self, uuid: &str) -> CwResult<Option<Book>> {
        let Some(row) = self.conn.query_one(
            "SELECT id FROM books WHERE uuid = ? LIMIT 1",
            &[SqlValue::Text(uuid.to_string())],
        )? else {
            return Ok(None);
        };
        let id = row[0].as_i64().unwrap_or(0);
        self.get_book(id)
    }

    pub fn get_book(&self, book_id: i64) -> CwResult<Option<Book>> {
        let isbn_cols = self.book_isbn_lccn_columns();
        let sql = format!(
            "SELECT id, title, sort, author_sort, timestamp, pubdate, series_index, {isbn_cols}, path, uuid, has_cover, last_modified FROM books WHERE id = ? LIMIT 1"
        );
        let Some(r) = self
            .conn
            .query_one(&sql, &[SqlValue::Integer(book_id)])?
        else {
            return Ok(None);
        };

        let authors = self
            .conn
            .query_rows(
                "SELECT a.id, a.name FROM authors a JOIN books_authors_link l ON l.author = a.id WHERE l.book = ? ORDER BY a.sort, a.name",
                &[SqlValue::Integer(book_id)],
            )?
            .into_iter()
            .map(|x| NamedItem {
                id: x[0].as_i64().unwrap_or(0),
                name: x[1].as_string().unwrap_or_default(),
                count: 1,
            })
            .collect();

        let tags = self
            .conn
            .query_rows(
                "SELECT t.id, t.name FROM tags t JOIN books_tags_link l ON l.tag = t.id WHERE l.book = ? ORDER BY t.name",
                &[SqlValue::Integer(book_id)],
            )?
            .into_iter()
            .map(|x| NamedItem {
                id: x[0].as_i64().unwrap_or(0),
                name: x[1].as_string().unwrap_or_default(),
                count: 1,
            })
            .collect();

        let series = self
            .conn
            .query_one(
                "SELECT s.id, s.name FROM series s JOIN books_series_link l ON l.series = s.id WHERE l.book = ? LIMIT 1",
                &[SqlValue::Integer(book_id)],
            )?
            .map(|x| NamedItem {
                id: x[0].as_i64().unwrap_or(0),
                name: x[1].as_string().unwrap_or_default(),
                count: 1,
            });

        let publishers = self
            .conn
            .query_rows(
                "SELECT p.id, p.name FROM publishers p JOIN books_publishers_link l ON l.publisher = p.id WHERE l.book = ? ORDER BY p.name",
                &[SqlValue::Integer(book_id)],
            )?
            .into_iter()
            .map(|x| NamedItem {
                id: x[0].as_i64().unwrap_or(0),
                name: x[1].as_string().unwrap_or_default(),
                count: 1,
            })
            .collect();

        let languages = self
            .conn
            .query_rows(
                "SELECT la.lang_code FROM languages la JOIN books_languages_link l ON l.lang_code = la.id WHERE l.book = ? ORDER BY l.item_order",
                &[SqlValue::Integer(book_id)],
            )?
            .into_iter()
            .filter_map(|x| x[0].as_string())
            .collect();

        let rating = self
            .conn
            .query_one(
                "SELECT r.rating FROM ratings r JOIN books_ratings_link l ON l.rating = r.id WHERE l.book = ? LIMIT 1",
                &[SqlValue::Integer(book_id)],
            )?
            .and_then(|x| x[0].as_i64());

        let comments = self
            .conn
            .query_one(
                "SELECT text FROM comments WHERE book = ? LIMIT 1",
                &[SqlValue::Integer(book_id)],
            )?
            .and_then(|x| x[0].as_string());

        let formats = self
            .conn
            .query_rows(
                "SELECT id, format, uncompressed_size, name FROM data WHERE book = ? ORDER BY format",
                &[SqlValue::Integer(book_id)],
            )?
            .into_iter()
            .map(|x| BookFormat {
                id: x[0].as_i64().unwrap_or(0),
                format: x[1].as_string().unwrap_or_default(),
                uncompressed_size: x[2].as_i64().unwrap_or(0),
                name: x[3].as_string().unwrap_or_default(),
            })
            .collect();

        let identifiers: Vec<BookIdentifier> = self
            .conn
            .query_rows(
                "SELECT type, val FROM identifiers WHERE book = ? ORDER BY type",
                &[SqlValue::Integer(book_id)],
            )?
            .into_iter()
            .map(|x| BookIdentifier {
                id_type: x[0].as_string().unwrap_or_default(),
                val: x[1].as_string().unwrap_or_default(),
            })
            .collect();

        let mut isbn = r[7].as_string().unwrap_or_default();
        let mut lccn = r[8].as_string().unwrap_or_default();
        if isbn.trim().is_empty() {
            isbn = find_identifier_value(&identifiers, &["isbn", "isbn13", "isbn10"])
                .unwrap_or_default();
        }
        if lccn.trim().is_empty() {
            lccn = find_identifier_value(&identifiers, &["lccn"]).unwrap_or_default();
        }

        Ok(Some(Book {
            id: r[0].as_i64().unwrap_or(0),
            title: r[1].as_string().unwrap_or_default(),
            sort: r[2].as_string().unwrap_or_default(),
            author_sort: r[3].as_string().unwrap_or_default(),
            timestamp: r[4].as_string().unwrap_or_default(),
            pubdate: r[5].as_string().unwrap_or_default(),
            series_index: r[6].as_f64().unwrap_or(1.0),
            isbn,
            lccn,
            path: r[9].as_string().unwrap_or_default(),
            uuid: r[10].as_string().unwrap_or_default(),
            has_cover: r[11].as_bool().unwrap_or(false),
            last_modified: r[12].as_string().unwrap_or_default(),
            authors,
            tags,
            series,
            publishers,
            languages,
            rating,
            comments,
            formats,
            identifiers,
        }))
    }

    pub fn list_authors(&self) -> CwResult<Vec<NamedItem>> {
        let rows = self.conn.query_rows(
            "SELECT a.id, a.name, COUNT(l.book) FROM authors a LEFT JOIN books_authors_link l ON l.author = a.id GROUP BY a.id ORDER BY a.sort, a.name",
            &[],
        )?;
        Ok(rows_to_named_items(rows))
    }

    pub fn list_tags(&self) -> CwResult<Vec<NamedItem>> {
        let rows = self.conn.query_rows(
            "SELECT t.id, t.name, COUNT(l.book) FROM tags t LEFT JOIN books_tags_link l ON l.tag = t.id GROUP BY t.id ORDER BY t.name",
            &[],
        )?;
        Ok(rows_to_named_items(rows))
    }

    pub fn list_series(&self) -> CwResult<Vec<NamedItem>> {
        let rows = self.conn.query_rows(
            "SELECT s.id, s.name, COUNT(l.book) FROM series s LEFT JOIN books_series_link l ON l.series = s.id GROUP BY s.id ORDER BY s.sort, s.name",
            &[],
        )?;
        Ok(rows_to_named_items(rows))
    }

    pub fn list_publishers(&self, offset: usize, limit: usize) -> CwResult<(Vec<NamedItem>, usize)> {
        let total = self
            .conn
            .query_one("SELECT COUNT(DISTINCT publisher) FROM books_publishers_link", &[])?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0) as usize;
        let rows = self.conn.query_rows(
            "SELECT p.id, p.name, COUNT(l.book) FROM publishers p JOIN books_publishers_link l ON l.publisher = p.id GROUP BY p.id ORDER BY p.sort, p.name LIMIT ? OFFSET ?",
            &[SqlValue::Integer(limit as i64), SqlValue::Integer(offset as i64)],
        )?;
        Ok((rows_to_named_items(rows), total))
    }

    /// Scan the Calibre library for potential duplicate books (inspired by CWA `cps/duplicates.py`).
    /// Groups books by exact normalized ISBN first, then by normalized `title + first author`.
    pub fn find_duplicate_books(&self) -> CwResult<Vec<serde_json::Value>> {
        let isbn_expr = if self.has_legacy_book_isbn {
            "COALESCE(NULLIF(trim(b.isbn), ''), (SELECT i.val FROM identifiers i WHERE i.book = b.id AND lower(i.type) IN ('isbn', 'isbn13', 'isbn10') ORDER BY CASE lower(i.type) WHEN 'isbn' THEN 0 WHEN 'isbn13' THEN 1 ELSE 2 END LIMIT 1), '')"
        } else {
            "COALESCE((SELECT i.val FROM identifiers i WHERE i.book = b.id AND lower(i.type) IN ('isbn', 'isbn13', 'isbn10') ORDER BY CASE lower(i.type) WHEN 'isbn' THEN 0 WHEN 'isbn13' THEN 1 ELSE 2 END LIMIT 1), '')"
        };
        let sql = format!(
            "SELECT b.id, b.title, {isbn_expr}, COALESCE(b.has_cover, 0), \
                    COALESCE((SELECT a.name FROM books_authors_link bal JOIN authors a ON a.id = bal.author WHERE bal.book = b.id ORDER BY bal.id ASC LIMIT 1), ''), \
                    COALESCE((SELECT group_concat(upper(d.format), ',') FROM data d WHERE d.book = b.id), ''), \
                    COALESCE((SELECT MAX(d.uncompressed_size) FROM data d WHERE d.book = b.id), 0) \
             FROM books b ORDER BY b.id ASC"
        );
        let rows = self.conn.query_rows(&sql, &[])?;

        let normalize = |s: &str| -> String {
            s.chars()
                .filter(|c| c.is_alphanumeric() || c.is_whitespace())
                .flat_map(|c| c.to_lowercase())
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };

        use std::collections::{HashMap, HashSet};
        let mut by_isbn: HashMap<String, Vec<serde_json::Value>> = HashMap::new();
        let mut by_title_author: HashMap<String, Vec<serde_json::Value>> = HashMap::new();
        let mut seen_isbn_pairs: HashSet<i64> = HashSet::new();

        for r in rows {
            let id = r[0].as_i64().unwrap_or(0);
            let title = r[1].as_string().unwrap_or_default();
            let raw_isbn = r[2].as_string().unwrap_or_default();
            let has_cover = r[3].as_i64().unwrap_or(0) != 0;
            let author = r[4].as_string().unwrap_or_default();
            let formats = r[5].as_string().unwrap_or_default();
            let max_size = r[6].as_i64().unwrap_or(0);

            let entry = serde_json::json!({
                "id": id,
                "title": title,
                "author": author,
                "isbn": raw_isbn,
                "has_cover": has_cover,
                "formats": if formats.is_empty() { Vec::<String>::new() } else { formats.split(',').map(String::from).collect() },
                "max_size": max_size,
            });

            let isbn_norm: String = raw_isbn
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_uppercase();
            if isbn_norm.len() == 10 || isbn_norm.len() == 13 {
                by_isbn.entry(isbn_norm).or_default().push(entry.clone());
            }

            let t_norm = normalize(&title);
            let a_norm = normalize(&author);
            if !t_norm.is_empty() {
                let key = format!("{t_norm}||{a_norm}");
                by_title_author.entry(key).or_default().push(entry);
            }
        }

        let mut groups = Vec::new();
        let mut isbn_keys: Vec<_> = by_isbn.keys().cloned().collect();
        isbn_keys.sort();
        for k in isbn_keys {
            if let Some(books) = by_isbn.remove(&k) {
                if books.len() >= 2 {
                    for b in &books {
                        if let Some(id) = b.get("id").and_then(|v| v.as_i64()) {
                            seen_isbn_pairs.insert(id);
                        }
                    }
                    groups.push(serde_json::json!({
                        "reason": "isbn",
                        "key": k,
                        "books": books,
                    }));
                }
            }
        }

        let mut ta_keys: Vec<_> = by_title_author.keys().cloned().collect();
        ta_keys.sort();
        for k in ta_keys {
            if let Some(books) = by_title_author.remove(&k) {
                if books.len() >= 2 {
                    let all_already_grouped = books.iter().all(|b| {
                        b.get("id")
                            .and_then(|v| v.as_i64())
                            .map(|id| seen_isbn_pairs.contains(&id))
                            .unwrap_or(false)
                    });
                    if !all_already_grouped {
                        groups.push(serde_json::json!({
                            "reason": "title_author",
                            "key": k,
                            "books": books,
                        }));
                    }
                }
            }
        }

        Ok(groups)
    }

    pub fn list_ratings(&self) -> CwResult<Vec<(i64, i64, i64)>> {
        let rows = self.conn.query_rows(
            "SELECT r.id, r.rating, COUNT(l.book) FROM ratings r JOIN books_ratings_link l ON l.rating = r.id GROUP BY r.id ORDER BY r.rating",
            &[],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                (
                    r[0].as_i64().unwrap_or(0),
                    r[1].as_i64().unwrap_or(0),
                    r[2].as_i64().unwrap_or(0),
                )
            })
            .collect())
    }

    pub fn list_formats(&self) -> CwResult<Vec<(String, i64)>> {
        let rows = self.conn.query_rows(
            "SELECT upper(format), COUNT(book) FROM data GROUP BY upper(format) ORDER BY upper(format)",
            &[],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| (r[0].as_string().unwrap_or_default(), r[1].as_i64().unwrap_or(0)))
            .collect())
    }

    pub fn list_languages(&self) -> CwResult<Vec<NamedItem>> {
        let rows = self.conn.query_rows(
            "SELECT la.id, la.lang_code, COUNT(l.book) FROM languages la JOIN books_languages_link l ON l.lang_code = la.id GROUP BY la.id ORDER BY la.lang_code",
            &[],
        )?;
        Ok(rows_to_named_items(rows))
    }

    pub fn highest_book_id(&self) -> i64 {
        self.conn
            .query_one("SELECT COALESCE(MAX(id), 0) FROM books", &[])
            .ok()
            .flatten()
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0)
    }

    // ---------- Admin Taxonomy CRUD & Book Assignment ----------

    fn taxonomy_meta(kind: &str) -> Option<TaxonomyMeta> {
        match kind {
            "authors" => Some(TaxonomyMeta {
                table: "authors",
                link_table: "books_authors_link",
                fk_col: "author",
                val_col: "name",
                has_sort: true,
                single_per_book: false,
                is_rating: false,
                is_lang: false,
            }),
            "tags" => Some(TaxonomyMeta {
                table: "tags",
                link_table: "books_tags_link",
                fk_col: "tag",
                val_col: "name",
                has_sort: false,
                single_per_book: false,
                is_rating: false,
                is_lang: false,
            }),
            "series" => Some(TaxonomyMeta {
                table: "series",
                link_table: "books_series_link",
                fk_col: "series",
                val_col: "name",
                has_sort: true,
                single_per_book: true,
                is_rating: false,
                is_lang: false,
            }),
            "publishers" => Some(TaxonomyMeta {
                table: "publishers",
                link_table: "books_publishers_link",
                fk_col: "publisher",
                val_col: "name",
                has_sort: true,
                single_per_book: true,
                is_rating: false,
                is_lang: false,
            }),
            "languages" => Some(TaxonomyMeta {
                table: "languages",
                link_table: "books_languages_link",
                fk_col: "lang_code",
                val_col: "lang_code",
                has_sort: false,
                single_per_book: false,
                is_rating: false,
                is_lang: true,
            }),
            "ratings" => Some(TaxonomyMeta {
                table: "ratings",
                link_table: "books_ratings_link",
                fk_col: "rating",
                val_col: "rating",
                has_sort: false,
                single_per_book: true,
                is_rating: true,
                is_lang: false,
            }),
            _ => None,
        }
    }

    pub fn list_taxonomy_admin(&self, kind: &str) -> CwResult<Vec<NamedItem>> {
        let Some(m) = Self::taxonomy_meta(kind) else {
            return Err(CwError::Validation(format!("Unknown taxonomy kind: {kind}")));
        };
        let order = if m.is_rating {
            format!("t.{} ASC", m.val_col)
        } else {
            format!("lower(t.{}) ASC, t.id ASC", m.val_col)
        };
        let sql = format!(
            "SELECT t.id, t.{val}, COUNT(l.book) \
             FROM {tbl} t LEFT JOIN {lnk} l ON l.{fk} = t.id \
             GROUP BY t.id ORDER BY {order}",
            val = m.val_col,
            tbl = m.table,
            lnk = m.link_table,
            fk = m.fk_col,
        );
        let rows = self.conn.query_rows(&sql, &[])?;
        Ok(rows
            .into_iter()
            .map(|r| NamedItem {
                id: r[0].as_i64().unwrap_or(0),
                name: match &r[1] {
                    SqlValue::Integer(n) => n.to_string(),
                    _ => r[1].as_string().unwrap_or_default(),
                },
                count: r[2].as_i64().unwrap_or(0),
            })
            .collect())
    }

    fn normalize_taxonomy_val(m: &TaxonomyMeta, raw: &str) -> CwResult<SqlValue> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(CwError::Validation("Value cannot be empty".into()));
        }
        if m.is_rating {
            let n: i64 = trimmed
                .parse()
                .map_err(|_| CwError::Validation("Rating must be a number (1-5 stars or 2-10)".into()))?;
            let calibre_val = if (1..=5).contains(&n) { n * 2 } else { n };
            if !(2..=10).contains(&calibre_val) || calibre_val % 2 != 0 {
                return Err(CwError::Validation("Rating must be 1-5 stars (2, 4, 6, 8, or 10)".into()));
            }
            Ok(SqlValue::Integer(calibre_val))
        } else if m.is_lang {
            Ok(SqlValue::Text(trimmed.to_ascii_lowercase()))
        } else {
            Ok(SqlValue::Text(trimmed.to_string()))
        }
    }

    fn find_taxonomy_existing(&self, m: &TaxonomyMeta, val: &SqlValue) -> Option<i64> {
        match val {
            SqlValue::Integer(n) => self
                .conn
                .query_one(
                    &format!("SELECT id FROM {} WHERE {} = ? LIMIT 1", m.table, m.val_col),
                    &[SqlValue::Integer(*n)],
                )
                .ok()
                .flatten()
                .and_then(|r| r[0].as_i64()),
            SqlValue::Text(s) => self
                .conn
                .query_one(
                    &format!(
                        "SELECT id FROM {} WHERE lower({}) = lower(?) LIMIT 1",
                        m.table, m.val_col
                    ),
                    &[SqlValue::Text(s.clone())],
                )
                .ok()
                .flatten()
                .and_then(|r| r[0].as_i64()),
            _ => None,
        }
    }

    pub fn create_taxonomy_item(&self, kind: &str, raw_value: &str) -> CwResult<(i64, bool)> {
        let Some(m) = Self::taxonomy_meta(kind) else {
            return Err(CwError::Validation(format!("Unknown taxonomy kind: {kind}")));
        };
        let val = Self::normalize_taxonomy_val(&m, raw_value)?;
        if let Some(existing) = self.find_taxonomy_existing(&m, &val) {
            return Ok((existing, false));
        }
        let id = if m.has_sort {
            let sort_val = val.as_string().unwrap_or_default();
            self.conn.execute_insert(
                &format!(
                    "INSERT INTO {} ({}, sort) VALUES (?, ?)",
                    m.table, m.val_col
                ),
                &[val, SqlValue::Text(sort_val)],
            )?
        } else {
            self.conn.execute_insert(
                &format!("INSERT INTO {} ({}) VALUES (?)", m.table, m.val_col),
                &[val],
            )?
        };
        Ok((id, true))
    }

    /// Rename a taxonomy item; if the target value already exists, merges all book links
    /// into the existing row and deletes the old row. Returns `(final_id, merged, affected_books)`.
    pub fn rename_taxonomy_item(
        &self,
        kind: &str,
        id: i64,
        raw_value: &str,
    ) -> CwResult<(i64, bool, usize)> {
        let Some(m) = Self::taxonomy_meta(kind) else {
            return Err(CwError::Validation(format!("Unknown taxonomy kind: {kind}")));
        };
        let val = Self::normalize_taxonomy_val(&m, raw_value)?;
        let exists = self
            .conn
            .query_one(
                &format!("SELECT id FROM {} WHERE id = ? LIMIT 1", m.table),
                &[SqlValue::Integer(id)],
            )?
            .is_some();
        if !exists {
            return Err(CwError::NotFound(format!("{kind} #{id} not found")));
        }

        let affected_books: Vec<i64> = self
            .conn
            .query_rows(
                &format!("SELECT book FROM {} WHERE {} = ?", m.link_table, m.fk_col),
                &[SqlValue::Integer(id)],
            )?
            .into_iter()
            .filter_map(|r| r[0].as_i64())
            .collect();

        if let Some(target_id) = self.find_taxonomy_existing(&m, &val) {
            if target_id != id {
                // Merge links from `id` into `target_id` without violating UNIQUE constraints
                for &bid in &affected_books {
                    let already = self
                        .conn
                        .query_one(
                            &format!(
                                "SELECT 1 FROM {} WHERE book = ? AND {} = ? LIMIT 1",
                                m.link_table, m.fk_col
                            ),
                            &[SqlValue::Integer(bid), SqlValue::Integer(target_id)],
                        )?
                        .is_some();
                    if !already {
                        if m.single_per_book {
                            let _ = self.conn.execute(
                                &format!("DELETE FROM {} WHERE book = ?", m.link_table),
                                &[SqlValue::Integer(bid)],
                            );
                        }
                        let _ = self.conn.execute(
                            &format!(
                                "INSERT OR IGNORE INTO {} (book, {}) VALUES (?, ?)",
                                m.link_table, m.fk_col
                            ),
                            &[SqlValue::Integer(bid), SqlValue::Integer(target_id)],
                        );
                    }
                }
                let _ = self.conn.execute(
                    &format!("DELETE FROM {} WHERE {} = ?", m.link_table, m.fk_col),
                    &[SqlValue::Integer(id)],
                );
                let _ = self.conn.execute(
                    &format!("DELETE FROM {} WHERE id = ?", m.table),
                    &[SqlValue::Integer(id)],
                );
                self.touch_books_modified(&affected_books);
                return Ok((target_id, true, affected_books.len()));
            }
        }

        if m.has_sort {
            let sort_val = val.as_string().unwrap_or_default();
            self.conn.execute(
                &format!(
                    "UPDATE {} SET {} = ?, sort = ? WHERE id = ?",
                    m.table, m.val_col
                ),
                &[val, SqlValue::Text(sort_val), SqlValue::Integer(id)],
            )?;
        } else {
            self.conn.execute(
                &format!("UPDATE {} SET {} = ? WHERE id = ?", m.table, m.val_col),
                &[val, SqlValue::Integer(id)],
            )?;
        }
        self.touch_books_modified(&affected_books);
        Ok((id, false, affected_books.len()))
    }

    pub fn delete_taxonomy_item(&self, kind: &str, id: i64) -> CwResult<usize> {
        let Some(m) = Self::taxonomy_meta(kind) else {
            return Err(CwError::Validation(format!("Unknown taxonomy kind: {kind}")));
        };
        let affected_books: Vec<i64> = self
            .conn
            .query_rows(
                &format!("SELECT book FROM {} WHERE {} = ?", m.link_table, m.fk_col),
                &[SqlValue::Integer(id)],
            )?
            .into_iter()
            .filter_map(|r| r[0].as_i64())
            .collect();
        self.conn.execute(
            &format!("DELETE FROM {} WHERE {} = ?", m.link_table, m.fk_col),
            &[SqlValue::Integer(id)],
        )?;
        let deleted = self.conn.execute(
            &format!("DELETE FROM {} WHERE id = ?", m.table),
            &[SqlValue::Integer(id)],
        )?;
        if deleted == 0 {
            return Err(CwError::NotFound(format!("{kind} #{id} not found")));
        }
        self.touch_books_modified(&affected_books);
        Ok(affected_books.len())
    }

    pub fn list_taxonomy_books(&self, kind: &str, id: i64, limit: usize) -> CwResult<Vec<serde_json::Value>> {
        let Some(m) = Self::taxonomy_meta(kind) else {
            return Err(CwError::Validation(format!("Unknown taxonomy kind: {kind}")));
        };
        let rows = self.conn.query_rows(
            &format!(
                "SELECT b.id, b.title, COALESCE(b.has_cover, 0), \
                 COALESCE((SELECT GROUP_CONCAT(a.name, ', ') FROM books_authors_link bal JOIN authors a ON a.id = bal.author WHERE bal.book = b.id), '') \
                 FROM {lnk} l JOIN books b ON b.id = l.book \
                 WHERE l.{fk} = ? ORDER BY lower(b.title) ASC LIMIT ?",
                lnk = m.link_table,
                fk = m.fk_col,
            ),
            &[SqlValue::Integer(id), SqlValue::Integer(limit.clamp(1, 500) as i64)],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "id": r[0].as_i64().unwrap_or(0),
                    "title": r[1].as_string().unwrap_or_default(),
                    "has_cover": r[2].as_i64().unwrap_or(0) != 0,
                    "authors": r[3].as_string().unwrap_or_default(),
                })
            })
            .collect())
    }

    pub fn assign_books_to_taxonomy(&self, kind: &str, id: i64, book_ids: &[i64]) -> CwResult<usize> {
        let Some(m) = Self::taxonomy_meta(kind) else {
            return Err(CwError::Validation(format!("Unknown taxonomy kind: {kind}")));
        };
        let mut count = 0usize;
        for &bid in book_ids {
            if bid <= 0 {
                continue;
            }
            if m.single_per_book {
                let _ = self.conn.execute(
                    &format!("DELETE FROM {} WHERE book = ?", m.link_table),
                    &[SqlValue::Integer(bid)],
                );
            }
            let changed = self.conn.execute(
                &format!(
                    "INSERT OR IGNORE INTO {} (book, {}) VALUES (?, ?)",
                    m.link_table, m.fk_col
                ),
                &[SqlValue::Integer(bid), SqlValue::Integer(id)],
            )?;
            if changed > 0 {
                count += 1;
            }
        }
        self.touch_books_modified(book_ids);
        Ok(count)
    }

    pub fn unassign_book_from_taxonomy(&self, kind: &str, id: i64, book_id: i64) -> CwResult<bool> {
        let Some(m) = Self::taxonomy_meta(kind) else {
            return Err(CwError::Validation(format!("Unknown taxonomy kind: {kind}")));
        };
        let changed = self.conn.execute(
            &format!("DELETE FROM {} WHERE book = ? AND {} = ?", m.link_table, m.fk_col),
            &[SqlValue::Integer(book_id), SqlValue::Integer(id)],
        )?;
        if changed > 0 {
            self.touch_books_modified(&[book_id]);
        }
        Ok(changed > 0)
    }

    fn touch_books_modified(&self, book_ids: &[i64]) {
        if book_ids.is_empty() {
            return;
        }
        let now = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let ph = placeholders(book_ids.len());
        let mut params = Vec::with_capacity(book_ids.len() + 1);
        params.push(SqlValue::Text(now));
        for &id in book_ids {
            params.push(SqlValue::Integer(id));
        }
        let _ = self.conn.execute(
            &format!("UPDATE books SET last_modified = ? WHERE id IN ({ph})"),
            &params,
        );
    }

    /// Check whether `book_id` is visible under the security rules of `lf`
    /// (ignoring `lf.chosen`, matching CWA's single-book access semantics).
    pub fn can_see_book(&self, book_id: i64, lf: &crate::models::LibraryFilter) -> bool {
        let mut clauses = vec!["b.id = ?".to_string()];
        let mut params = vec![SqlValue::Integer(book_id)];
        push_library_filter_sql(lf, false, &mut clauses, &mut params);
        let sql = format!("SELECT 1 FROM books b WHERE {} LIMIT 1", clauses.join(" AND "));
        self.conn
            .query_one(&sql, &params)
            .ok()
            .flatten()
            .is_some()
    }

    /// Check whether `book_id` is visible under both security rules and the chosen library scope.
    pub fn can_see_book_in_scope(&self, book_id: i64, lf: &crate::models::LibraryFilter) -> bool {
        let mut clauses = vec!["b.id = ?".to_string()];
        let mut params = vec![SqlValue::Integer(book_id)];
        push_library_filter_sql(lf, true, &mut clauses, &mut params);
        let sql = format!("SELECT 1 FROM books b WHERE {} LIMIT 1", clauses.join(" AND "));
        self.conn
            .query_one(&sql, &params)
            .ok()
            .flatten()
            .is_some()
    }

    /// Count how many books in `metadata.db` belong to a virtual library hold spec.
    pub fn library_book_count(&self, hold: &crate::models::LibraryHoldSql) -> usize {
        let mut params = Vec::new();
        let expr = hold_sql_expr(hold, &mut params);
        let sql = format!("SELECT COUNT(*) FROM books b WHERE {expr}");
        self.conn
            .query_one(&sql, &params)
            .ok()
            .flatten()
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0) as usize
    }

    /// Rich library statistics & metadata health summary (inspired by CWA stats/recap).
    pub fn library_stats(&self) -> CwResult<serde_json::Value> {
        let counts = self.count_stats()?;
        let publishers = self
            .conn
            .query_one("SELECT COUNT(*) FROM publishers", &[])?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0) as usize;

        let file_totals = self
            .conn
            .query_one(
                "SELECT COUNT(*), COALESCE(SUM(uncompressed_size), 0) FROM data",
                &[],
            )?
            .unwrap_or_default();
        let total_files = file_totals.first().and_then(|v| v.as_i64()).unwrap_or(0);
        let total_bytes = file_totals.get(1).and_then(|v| v.as_i64()).unwrap_or(0);

        // Format distribution (count + total bytes)
        let format_rows = self.conn.query_rows(
            "SELECT upper(format), COUNT(book), COALESCE(SUM(uncompressed_size), 0) \
             FROM data GROUP BY upper(format) ORDER BY COUNT(book) DESC, upper(format) ASC",
            &[],
        )?;
        let formats: Vec<serde_json::Value> = format_rows
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "format": r[0].as_string().unwrap_or_default(),
                    "count": r[1].as_i64().unwrap_or(0),
                    "bytes": r[2].as_i64().unwrap_or(0),
                })
            })
            .collect();

        // Language distribution mapped through ISO 639-2 helper
        let lang_rows = self.conn.query_rows(
            "SELECT la.lang_code, COUNT(l.book) \
             FROM languages la JOIN books_languages_link l ON l.lang_code = la.id \
             GROUP BY la.id ORDER BY COUNT(l.book) DESC, la.lang_code ASC",
            &[],
        )?;
        let languages: Vec<serde_json::Value> = lang_rows
            .into_iter()
            .map(|r| {
                let code = r[0].as_string().unwrap_or_default();
                let name = shelf_core::iso_languages::language_name(&code);
                serde_json::json!({
                    "code": code,
                    "name": name,
                    "count": r[1].as_i64().unwrap_or(0),
                })
            })
            .collect();

        // Rating distribution (Calibre stores 2,4,6,8,10 for 1..5 stars)
        let rating_rows = self.conn.query_rows(
            "SELECT r.rating, COUNT(l.book) \
             FROM ratings r JOIN books_ratings_link l ON l.rating = r.id \
             GROUP BY r.rating",
            &[],
        )?;
        let mut star_buckets = [0i64; 5];
        let mut rated_total = 0i64;
        for r in rating_rows {
            let val = r[0].as_i64().unwrap_or(0);
            let cnt = r[1].as_i64().unwrap_or(0);
            let stars = ((val + 1) / 2).clamp(1, 5) as usize;
            if val > 0 {
                star_buckets[stars - 1] += cnt;
                rated_total += cnt;
            }
        }
        let ratings: Vec<serde_json::Value> = (1..=5)
            .rev()
            .map(|s| {
                serde_json::json!({
                    "stars": s,
                    "count": star_buckets[s - 1],
                })
            })
            .collect();
        let unrated = (counts.books as i64 - rated_total).max(0);

        // Metadata completeness / health
        let with_cover = self
            .conn
            .query_one("SELECT COUNT(*) FROM books WHERE COALESCE(has_cover, 0) != 0", &[])?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);
        let with_description = self
            .conn
            .query_one(
                "SELECT COUNT(DISTINCT book) FROM comments WHERE trim(COALESCE(text, '')) != ''",
                &[],
            )?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);
        let with_isbn_sql = if self.has_legacy_book_isbn {
            "SELECT COUNT(*) FROM books b WHERE trim(COALESCE(b.isbn, '')) != '' \
             OR EXISTS (SELECT 1 FROM identifiers i WHERE i.book = b.id AND lower(i.type) IN ('isbn', 'isbn13', 'isbn10') AND trim(COALESCE(i.val, '')) != '')".to_string()
        } else {
            "SELECT COUNT(*) FROM books b WHERE EXISTS (SELECT 1 FROM identifiers i WHERE i.book = b.id AND lower(i.type) IN ('isbn', 'isbn13', 'isbn10') AND trim(COALESCE(i.val, '')) != '')".to_string()
        };
        let with_isbn = self
            .conn
            .query_one(&with_isbn_sql, &[])?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);
        let with_tags = self
            .conn
            .query_one("SELECT COUNT(DISTINCT book) FROM books_tags_link", &[])?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0);
        let total_b = counts.books as i64;

        // Top authors, tags, series
        let top_authors: Vec<serde_json::Value> = self
            .conn
            .query_rows(
                "SELECT a.id, a.name, COUNT(l.book) FROM authors a \
                 JOIN books_authors_link l ON l.author = a.id \
                 GROUP BY a.id ORDER BY COUNT(l.book) DESC, a.name COLLATE NOCASE ASC LIMIT 10",
                &[],
            )?
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "id": r[0].as_i64().unwrap_or(0),
                    "name": r[1].as_string().unwrap_or_default(),
                    "count": r[2].as_i64().unwrap_or(0),
                })
            })
            .collect();

        let top_tags: Vec<serde_json::Value> = self
            .conn
            .query_rows(
                "SELECT t.id, t.name, COUNT(l.book) FROM tags t \
                 JOIN books_tags_link l ON l.tag = t.id \
                 GROUP BY t.id ORDER BY COUNT(l.book) DESC, t.name COLLATE NOCASE ASC LIMIT 12",
                &[],
            )?
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "id": r[0].as_i64().unwrap_or(0),
                    "name": r[1].as_string().unwrap_or_default(),
                    "count": r[2].as_i64().unwrap_or(0),
                })
            })
            .collect();

        let top_series: Vec<serde_json::Value> = self
            .conn
            .query_rows(
                "SELECT s.id, s.name, COUNT(l.book) FROM series s \
                 JOIN books_series_link l ON l.series = s.id \
                 GROUP BY s.id ORDER BY COUNT(l.book) DESC, s.name COLLATE NOCASE ASC LIMIT 10",
                &[],
            )?
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "id": r[0].as_i64().unwrap_or(0),
                    "name": r[1].as_string().unwrap_or_default(),
                    "count": r[2].as_i64().unwrap_or(0),
                })
            })
            .collect();

        // Books added per month (last 12 months)
        let added_rows = self.conn.query_rows(
            "SELECT substr(timestamp, 1, 7) AS ym, COUNT(*) FROM books \
             WHERE timestamp IS NOT NULL AND length(timestamp) >= 7 \
             GROUP BY ym ORDER BY ym DESC LIMIT 36",
            &[],
        )?;
        let mut added_map = std::collections::HashMap::new();
        for r in added_rows {
            if let Some(ym) = r[0].as_string() {
                added_map.insert(ym, r[1].as_i64().unwrap_or(0));
            }
        }
        let added_by_month: Vec<serde_json::Value> = last_n_months(12)
            .into_iter()
            .map(|m| {
                let c = *added_map.get(&m).unwrap_or(&0);
                serde_json::json!({ "month": m, "count": c })
            })
            .collect();

        // Publication decade breakdown (valid years > 101)
        let pub_rows = self.conn.query_rows(
            "SELECT (CAST(substr(pubdate, 1, 4) AS INTEGER) / 10) * 10 AS decade, COUNT(*) \
             FROM books WHERE pubdate IS NOT NULL AND length(pubdate) >= 4 \
             AND CAST(substr(pubdate, 1, 4) AS INTEGER) >= 1800 \
             AND CAST(substr(pubdate, 1, 4) AS INTEGER) <= 2100 \
             GROUP BY decade ORDER BY decade ASC",
            &[],
        )?;
        let decades: Vec<serde_json::Value> = pub_rows
            .into_iter()
            .map(|r| {
                serde_json::json!({
                    "decade": r[0].as_i64().unwrap_or(0),
                    "count": r[1].as_i64().unwrap_or(0),
                })
            })
            .collect();

        // Duplicate summary
        let dup_groups = self.find_duplicate_books().unwrap_or_default();
        let dup_extra: usize = dup_groups
            .iter()
            .filter_map(|g| g.get("books").and_then(|b| b.as_array()).map(|a| a.len().saturating_sub(1)))
            .sum();

        Ok(serde_json::json!({
            "overview": {
                "books": counts.books,
                "authors": counts.authors,
                "tags": counts.categories,
                "series": counts.series,
                "publishers": publishers,
                "total_files": total_files,
                "total_bytes": total_bytes,
            },
            "formats": formats,
            "languages": languages,
            "ratings": ratings,
            "unrated": unrated,
            "health": {
                "with_cover": with_cover,
                "missing_cover": (total_b - with_cover).max(0),
                "with_description": with_description,
                "missing_description": (total_b - with_description).max(0),
                "with_isbn": with_isbn,
                "missing_isbn": (total_b - with_isbn).max(0),
                "with_tags": with_tags,
                "missing_tags": (total_b - with_tags).max(0),
            },
            "top_authors": top_authors,
            "top_tags": top_tags,
            "top_series": top_series,
            "added_by_month": added_by_month,
            "decades": decades,
            "duplicates": {
                "groups": dup_groups.len(),
                "duplicates": dup_extra,
            },
        }))
    }

    pub fn list_letter_index(&self, kind: IndexKind) -> CwResult<Vec<LetterItem>> {
        let sql = match kind {
            IndexKind::Books => {
                "SELECT DISTINCT upper(substr(sort, 1, 1)) AS ch FROM books WHERE sort IS NOT NULL AND sort != '' ORDER BY ch"
            }
            IndexKind::Authors => {
                "SELECT DISTINCT upper(substr(a.sort, 1, 1)) AS ch FROM authors a JOIN books_authors_link l ON l.author = a.id WHERE a.sort IS NOT NULL AND a.sort != '' ORDER BY ch"
            }
            IndexKind::Tags => {
                "SELECT DISTINCT upper(substr(t.name, 1, 1)) AS ch FROM tags t JOIN books_tags_link l ON l.tag = t.id WHERE t.name IS NOT NULL AND t.name != '' ORDER BY ch"
            }
            IndexKind::Series => {
                "SELECT DISTINCT upper(substr(s.sort, 1, 1)) AS ch FROM series s JOIN books_series_link l ON l.series = s.id WHERE s.sort IS NOT NULL AND s.sort != '' ORDER BY ch"
            }
        };
        let mut items = vec![LetterItem {
            id: "00".into(),
            name: "All".into(),
        }];
        for row in self.conn.query_rows(sql, &[])? {
            if let Some(ch) = row[0].as_string() {
                if !ch.is_empty() {
                    items.push(LetterItem {
                        id: ch.clone(),
                        name: ch,
                    });
                }
            }
        }
        Ok(items)
    }

    pub fn list_entities_by_letter(
        &self,
        kind: IndexKind,
        letter: &str,
        offset: usize,
        limit: usize,
    ) -> CwResult<(Vec<NamedItem>, usize)> {
        let all = letter == "00" || letter.is_empty();
        let (table, link_table, link_col, sort_col, name_col) = match kind {
            IndexKind::Authors => ("authors", "books_authors_link", "author", "sort", "name"),
            IndexKind::Tags => ("tags", "books_tags_link", "tag", "name", "name"),
            IndexKind::Series => ("series", "books_series_link", "series", "sort", "name"),
            IndexKind::Books => return Ok((Vec::new(), 0)),
        };

        let (where_sql, params) = if all {
            ("", Vec::new())
        } else {
            (
                "WHERE upper(e.{sort}) LIKE upper(?)",
                vec![SqlValue::Text(format!("{letter}%"))],
            )
        };
        let where_sql = where_sql.replace("{sort}", sort_col);

        let count_sql = format!(
            "SELECT COUNT(DISTINCT e.id) FROM {table} e JOIN {link_table} l ON l.{link_col} = e.id {where_sql}"
        );
        let total = self
            .conn
            .query_one(&count_sql, &params)?
            .and_then(|r| r[0].as_i64())
            .unwrap_or(0) as usize;

        let mut query_params = params;
        query_params.push(SqlValue::Integer(limit as i64));
        query_params.push(SqlValue::Integer(offset as i64));

        let sql = format!(
            "SELECT e.id, e.{name_col}, COUNT(l.book) FROM {table} e \
             JOIN {link_table} l ON l.{link_col} = e.id {where_sql} \
             GROUP BY e.id ORDER BY e.{sort_col}, e.{name_col} LIMIT ? OFFSET ?"
        );
        let rows = self.conn.query_rows(&sql, &query_params)?;
        Ok((rows_to_named_items(rows), total))
    }

    /// Resolve a book file path safely preventing directory traversal.
    pub fn resolve_book_file(&self, book_id: i64, format: &str) -> CwResult<Option<(PathBuf, String)>> {
        let fmt = format.trim().to_ascii_uppercase();
        let Some(row) = self.conn.query_one(
            "SELECT b.path, d.name, d.format FROM books b JOIN data d ON d.book = b.id WHERE b.id = ? AND upper(d.format) = ? LIMIT 1",
            &[SqlValue::Integer(book_id), SqlValue::Text(fmt)],
        )? else {
            return Ok(None);
        };
        let book_path = row[0].as_string().unwrap_or_default();
        let file_name = row[1].as_string().unwrap_or_default();
        let actual_fmt = row[2].as_string().unwrap_or_default().to_ascii_lowercase();
        let filename = format!("{file_name}.{actual_fmt}");

        let candidate = self.books_dir.join(&book_path).join(&filename);
        if let (Ok(base), Ok(real)) = (
            std::fs::canonicalize(&self.books_dir),
            std::fs::canonicalize(&candidate),
        ) {
            if real.starts_with(base) && real.is_file() {
                return Ok(Some((real, filename)));
            }
        }
        Ok(None)
    }

    pub fn resolve_cover_file(&self, book_id: i64) -> CwResult<Option<PathBuf>> {
        let Some(row) = self.conn.query_one(
            "SELECT path, has_cover FROM books WHERE id = ? LIMIT 1",
            &[SqlValue::Integer(book_id)],
        )? else {
            return Ok(None);
        };
        let book_path = row[0].as_string().unwrap_or_default();
        let has_cover = row[1].as_bool().unwrap_or(false);
        if !has_cover {
            return Ok(None);
        }
        let candidate = self.books_dir.join(&book_path).join("cover.jpg");
        if let (Ok(base), Ok(real)) = (
            std::fs::canonicalize(&self.books_dir),
            std::fs::canonicalize(&candidate),
        ) {
            if real.starts_with(base) && real.is_file() {
                return Ok(Some(real));
            }
        }
        Ok(None)
    }
}

fn hold_sql_expr(h: &crate::models::LibraryHoldSql, params: &mut Vec<SqlValue>) -> String {
    let mut parts = Vec::new();
    if !h.added_ids.is_empty() {
        let ph = placeholders(h.added_ids.len());
        parts.push(format!("b.id IN ({ph})"));
        for &id in &h.added_ids {
            params.push(SqlValue::Integer(id));
        }
    }
    if h.starts_until > 0 {
        if h.blocked_ids.is_empty() {
            parts.push("b.id <= ?".to_string());
            params.push(SqlValue::Integer(h.starts_until));
        } else {
            let ph = placeholders(h.blocked_ids.len());
            parts.push(format!("(b.id <= ? AND b.id NOT IN ({ph}))"));
            params.push(SqlValue::Integer(h.starts_until));
            for &id in &h.blocked_ids {
                params.push(SqlValue::Integer(id));
            }
        }
    }
    if parts.is_empty() {
        "0".to_string()
    } else if parts.len() == 1 {
        parts.remove(0)
    } else {
        format!("({})", parts.join(" OR "))
    }
}

fn push_library_filter_sql(
    lf: &crate::models::LibraryFilter,
    include_chosen: bool,
    clauses: &mut Vec<String>,
    params: &mut Vec<SqlValue>,
) {
    if let Some(ref allow) = lf.allow_any {
        if allow.is_empty() {
            clauses.push("0".to_string());
        } else {
            let exprs: Vec<String> = allow.iter().map(|h| hold_sql_expr(h, params)).collect();
            clauses.push(format!("({})", exprs.join(" OR ")));
        }
    } else if !lf.private_holds.is_empty() {
        let priv_exprs: Vec<String> = lf.private_holds.iter().map(|h| hold_sql_expr(h, params)).collect();
        let mut or_parts = vec![format!("NOT ({})", priv_exprs.join(" OR "))];
        for h in &lf.public_holds {
            or_parts.push(hold_sql_expr(h, params));
        }
        if !lf.own_offered_ids.is_empty() {
            let ph = placeholders(lf.own_offered_ids.len());
            or_parts.push(format!("b.id IN ({ph})"));
            for &id in &lf.own_offered_ids {
                params.push(SqlValue::Integer(id));
            }
        }
        clauses.push(format!("({})", or_parts.join(" OR ")));
    }

    if include_chosen {
        if let Some(ref chosen) = lf.chosen {
            clauses.push(hold_sql_expr(chosen, params));
        }
    }
}

fn last_n_months(count: usize) -> Vec<String> {
    use chrono::Datelike;
    let today = chrono::Utc::now().date_naive();
    let mut y = today.year();
    let mut m = today.month() as i32;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(format!("{y:04}-{m:02}"));
        if m == 1 {
            y -= 1;
            m = 12;
        } else {
            m -= 1;
        }
    }
    out.reverse();
    out
}

fn rows_to_named_items(rows: Vec<Vec<SqlValue>>) -> Vec<NamedItem> {
    rows.into_iter()
        .map(|r| NamedItem {
            id: r[0].as_i64().unwrap_or(0),
            name: r[1].as_string().unwrap_or_default(),
            count: r[2].as_i64().unwrap_or(0),
        })
        .collect()
}

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(", ")
}

fn find_identifier_value(ids: &[BookIdentifier], id_types: &[&str]) -> Option<String> {
    for id_type in id_types {
        if let Some(found) = ids
            .iter()
            .find(|i| i.id_type.eq_ignore_ascii_case(id_type) && !i.val.trim().is_empty())
        {
            return Some(found.val.clone());
        }
    }
    None
}

fn fill_isbn_lccn_from_identifiers(b: &mut Book) {
    if b.isbn.trim().is_empty() {
        b.isbn = find_identifier_value(&b.identifiers, &["isbn", "isbn13", "isbn10"])
            .unwrap_or_default();
    }
    if b.lccn.trim().is_empty() {
        b.lccn = find_identifier_value(&b.identifiers, &["lccn"]).unwrap_or_default();
    }
}

struct TaxonomyMeta {
    table: &'static str,
    link_table: &'static str,
    fk_col: &'static str,
    val_col: &'static str,
    has_sort: bool,
    single_per_book: bool,
    is_rating: bool,
    is_lang: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn seed_test_library(dir: &Path) {
        let conn = Connection::open(dir.join("metadata.db")).unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE library_id (id INTEGER PRIMARY KEY, uuid TEXT NOT NULL);
            INSERT INTO library_id VALUES (1, 'lib-uuid-123');
            CREATE TABLE books (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL, sort TEXT, timestamp TEXT DEFAULT '2025-01-01 10:00:00',
                pubdate TEXT DEFAULT '2024-06-01 00:00:00', series_index REAL DEFAULT 1.0,
                author_sort TEXT, isbn TEXT DEFAULT '', lccn TEXT DEFAULT '',
                path TEXT NOT NULL DEFAULT '', flags INTEGER DEFAULT 1, uuid TEXT,
                has_cover BOOL DEFAULT 0, last_modified TEXT DEFAULT '2025-01-02 12:00:00'
            );
            CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT, sort TEXT, link TEXT DEFAULT '');
            CREATE TABLE tags (id INTEGER PRIMARY KEY, name TEXT, link TEXT DEFAULT '');
            CREATE TABLE series (id INTEGER PRIMARY KEY, name TEXT, sort TEXT, link TEXT DEFAULT '');
            CREATE TABLE publishers (id INTEGER PRIMARY KEY, name TEXT, sort TEXT, link TEXT DEFAULT '');
            CREATE TABLE ratings (id INTEGER PRIMARY KEY, rating INTEGER, link TEXT DEFAULT '');
            CREATE TABLE languages (id INTEGER PRIMARY KEY, lang_code TEXT, link TEXT DEFAULT '');
            CREATE TABLE comments (id INTEGER PRIMARY KEY, book INTEGER, text TEXT);
            CREATE TABLE identifiers (id INTEGER PRIMARY KEY, type TEXT, val TEXT, book INTEGER);
            CREATE TABLE data (id INTEGER PRIMARY KEY, book INTEGER, format TEXT, uncompressed_size INTEGER, name TEXT);
            CREATE TABLE custom_columns (id INTEGER PRIMARY KEY, label TEXT, name TEXT, datatype TEXT, is_multiple BOOL DEFAULT 0);
            CREATE TABLE books_authors_link (id INTEGER PRIMARY KEY, book INTEGER, author INTEGER);
            CREATE TABLE books_tags_link (id INTEGER PRIMARY KEY, book INTEGER, tag INTEGER);
            CREATE TABLE books_series_link (id INTEGER PRIMARY KEY, book INTEGER, series INTEGER);
            CREATE TABLE books_publishers_link (id INTEGER PRIMARY KEY, book INTEGER, publisher INTEGER);
            CREATE TABLE books_ratings_link (id INTEGER PRIMARY KEY, book INTEGER, rating INTEGER);
            CREATE TABLE books_languages_link (id INTEGER PRIMARY KEY, book INTEGER, lang_code INTEGER, item_order INTEGER DEFAULT 0);

            INSERT INTO authors VALUES (1, 'Frank Herbert', 'Herbert, Frank', '');
            INSERT INTO tags VALUES (1, 'Sci-Fi', ''), (2, 'Restricted', '');
            INSERT INTO series VALUES (1, 'Dune Chronicles', 'Dune Chronicles', '');
            INSERT INTO publishers VALUES (1, 'Chilton', 'Chilton', '');
            INSERT INTO ratings VALUES (1, 10, '');
            INSERT INTO languages VALUES (1, 'eng', '');
            INSERT INTO books VALUES (1, 'Dune', 'Dune', '2025-01-01 10:00:00', '1965-08-01 00:00:00', 1.0, 'Herbert, Frank', '9780441172719', '', 'Frank Herbert/Dune (1)', 1, 'uuid-dune-1', 0, '2025-01-02 12:00:00');
            INSERT INTO books VALUES (2, 'Secret Book', 'Secret Book', '2025-01-03 10:00:00', '2025-01-03 00:00:00', 1.0, 'Herbert, Frank', '', '', 'Frank Herbert/Secret (2)', 1, 'uuid-secret-2', 0, '2025-01-04 12:00:00');
            INSERT INTO books_authors_link VALUES (1, 1, 1), (2, 2, 1);
            INSERT INTO books_tags_link VALUES (1, 1, 1), (2, 2, 2);
            INSERT INTO books_series_link VALUES (1, 1, 1);
            INSERT INTO books_publishers_link VALUES (1, 1, 1);
            INSERT INTO books_ratings_link VALUES (1, 1, 1);
            INSERT INTO books_languages_link VALUES (1, 1, 1, 0), (2, 2, 1, 0);
            INSERT INTO comments VALUES (1, 1, 'Arrakis desert planet');
            INSERT INTO data VALUES (1, 1, 'EPUB', 12345, 'Dune - Frank Herbert');
            "#,
        ).unwrap();
    }

    #[test]
    fn test_dropin_calibre_queries_and_tag_filters() {
        let dir = TempDir::new().unwrap();
        seed_test_library(dir.path());
        let db = CalibreDb::open(dir.path()).unwrap();

        let stats = db.count_stats().unwrap();
        assert_eq!(stats.books, 2);
        assert_eq!(stats.authors, 1);
        assert_eq!(stats.categories, 2);
        assert_eq!(stats.series, 1);

        // Denied tag filter hides book 2
        let f = BookFilter {
            denied_tags: vec!["Restricted".into()],
            limit: 60,
            ..Default::default()
        };
        let (books, total) = db.query_books_full(&f).unwrap();
        assert_eq!(total, 1);
        assert_eq!(books[0].title, "Dune");
        assert_eq!(books[0].authors[0].name, "Frank Herbert");
        assert_eq!(books[0].formats[0].format, "EPUB");

        // Search matches comment text
        let sf = BookFilter {
            search: Some("Arrakis".into()),
            limit: 60,
            ..Default::default()
        };
        let (found, count) = db.query_books_full(&sf).unwrap();
        assert_eq!(count, 1);
        assert_eq!(found[0].id, 1);

        // UUID lookup
        let by_uuid = db.get_book_by_uuid("uuid-dune-1").unwrap().unwrap();
        assert_eq!(by_uuid.id, 1);

        // Letter index
        let letters = db.list_letter_index(IndexKind::Books).unwrap();
        assert_eq!(letters.len(), 3); // 00, D, S
    }

    #[test]
    fn test_search_accent_insensitive_and_fuzzy() {
        let dir = TempDir::new().unwrap();
        seed_test_library(dir.path());
        let conn = Connection::open(dir.path().join("metadata.db")).unwrap();
        conn.execute_batch(
            r#"
            INSERT INTO books VALUES (3, 'Truyện Kiều', 'Truyện Kiều', '2025-01-05 10:00:00', '2025-01-05 00:00:00', 1.0, 'Du, Nguyễn', '', '', 'Nguyễn Du/Truyện Kiều (3)', 1, 'uuid-kieu-3', 0, '2025-01-06 12:00:00');
            INSERT INTO authors VALUES (2, 'Nguyễn Du', 'Du, Nguyễn', '');
            INSERT INTO tags VALUES (3, 'Văn học', '');
            INSERT INTO series VALUES (2, 'Việt Nam', 'Việt Nam', '');
            INSERT INTO publishers VALUES (2, 'Nhà xuất bản Đà Nẵng', 'Nhà xuất bản Đà Nẵng', '');
            INSERT INTO books_authors_link VALUES (3, 3, 2);
            INSERT INTO books_tags_link VALUES (3, 3, 3);
            INSERT INTO books_series_link VALUES (2, 3, 2);
            INSERT INTO books_publishers_link VALUES (2, 3, 2);
            INSERT INTO comments VALUES (2, 3, 'Truyện thơ Nôm');
            "#,
        )
        .unwrap();
        let db = CalibreDb::open(dir.path()).unwrap();

        let search = |q: &str| {
            let f = BookFilter {
                search: Some(q.to_string()),
                limit: 60,
                ..Default::default()
            };
            db.query_books_full(&f).unwrap()
        };

        let (books, total) = search("truyen kieu");
        assert_eq!(total, 1);
        assert_eq!(books[0].id, 3);

        let (books, total) = search("nguyen du");
        assert_eq!(total, 1);
        assert_eq!(books[0].id, 3);

        let (books, total) = search("Truyện Kiều");
        assert_eq!(total, 1);
        assert_eq!(books[0].id, 3);

        let (books, total) = search("da nang");
        assert_eq!(total, 1);
        assert_eq!(books[0].id, 3);

        let (books, total) = search("kieu nguyen");
        assert_eq!(total, 1);
        assert_eq!(books[0].id, 3);

        // Fuzzy typo against author name "Frank Herbert"
        let (books, total) = search("harbert");
        assert_eq!(total, 2);
        assert!(books.iter().all(|b| b.author_sort.contains("Herbert")));
    }

    #[test]
    fn test_real_calibre_schema_write_and_restricted_columns() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("metadata.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE books (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL DEFAULT 'Unknown' COLLATE NOCASE, sort TEXT COLLATE NOCASE, timestamp TIMESTAMP, pubdate TIMESTAMP, series_index REAL NOT NULL DEFAULT 1.0, author_sort TEXT COLLATE NOCASE, isbn TEXT DEFAULT '', lccn TEXT DEFAULT '', path TEXT NOT NULL DEFAULT '', flags INTEGER NOT NULL DEFAULT 1, uuid TEXT, has_cover BOOL DEFAULT 0, last_modified TIMESTAMP NOT NULL DEFAULT '2000-01-01 00:00:00+00:00');
             CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, sort TEXT, link TEXT NOT NULL DEFAULT '');
             CREATE TABLE tags (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
             CREATE TABLE publishers (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, sort TEXT);
             CREATE TABLE series (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, sort TEXT);
             CREATE TABLE ratings (id INTEGER PRIMARY KEY, rating INTEGER CHECK(rating > -1 AND rating < 11) UNIQUE);
             CREATE TABLE languages (id INTEGER PRIMARY KEY, lang_code TEXT NOT NULL UNIQUE);
             CREATE TABLE comments (id INTEGER PRIMARY KEY, book INTEGER NOT NULL UNIQUE, text TEXT NOT NULL);
             CREATE TABLE identifiers (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, type TEXT NOT NULL, val TEXT NOT NULL, UNIQUE(book, type));
             CREATE TABLE data (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, format TEXT NOT NULL, uncompressed_size INTEGER NOT NULL, name TEXT NOT NULL, UNIQUE(book, format));
             CREATE TABLE books_authors_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, author INTEGER NOT NULL, UNIQUE(book, author));
             CREATE TABLE books_tags_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, tag INTEGER NOT NULL, UNIQUE(book, tag));
             CREATE TABLE books_publishers_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, publisher INTEGER NOT NULL, UNIQUE(book, publisher));
             CREATE TABLE books_series_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, series INTEGER NOT NULL, UNIQUE(book, series));
             CREATE TABLE books_ratings_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, rating INTEGER NOT NULL, UNIQUE(book, rating));
             CREATE TABLE books_languages_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, lang_code INTEGER NOT NULL, item_order INTEGER NOT NULL DEFAULT 0, UNIQUE(book, lang_code));
             CREATE TABLE custom_columns (id INTEGER PRIMARY KEY, label TEXT, name TEXT, datatype TEXT, is_multiple BOOL DEFAULT 0);
             CREATE TABLE custom_column_1 (id INTEGER PRIMARY KEY, value TEXT NOT NULL UNIQUE);
             CREATE TABLE books_custom_column_1_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, value INTEGER NOT NULL, UNIQUE(book, value));
             CREATE TABLE custom_column_2 (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, value BOOL NOT NULL);
             INSERT INTO custom_columns (id, label, name, datatype, is_multiple) VALUES (1, 'tier', 'Tier', 'text', 0);
             INSERT INTO custom_columns (id, label, name, datatype, is_multiple) VALUES (2, 'approved', 'Approved', 'bool', 0);",
        )
        .unwrap();

        let db = CalibreDb::open(dir.path()).unwrap();
        let meta = crate::calibre_write::BookUpdate {
            title: "The Parity Book".into(),
            authors: vec!["Alice".into()],
            tags: vec!["NewTag".into()],
            series: Some("NewSeries".into()),
            series_index: 2.0,
            publisher: Some("NewPub".into()),
            languages: vec!["vie".into()],
            rating: Some(8),
            comments: Some("Notes".into()),
            pubdate: Some("2026-01-01 00:00:00".into()),
        };
        let b1 = db.insert_book(&meta, "Alice/Parity (1)", "EPUB", "Parity", 1234, false).unwrap();
        let mut meta2 = meta.clone();
        meta2.title = "Second Book".into();
        let b2 = db.insert_book(&meta2, "Alice/Second (2)", "EPUB", "Second", 5678, false).unwrap();

        // Set link-table custom column #1 (text) and direct custom column #2 (bool)
        db.set_custom_column_value(b1, 1, "text", "public").unwrap();
        db.set_custom_column_value(b2, 1, "text", "restricted").unwrap();
        db.set_custom_column_value(b1, 2, "bool", "1").unwrap();
        db.set_custom_column_value(b2, 2, "bool", "0").unwrap();

        let f_link = BookFilter {
            restricted_column_id: 1,
            allowed_column_values: vec!["public".into()],
            ..Default::default()
        };
        let (rows, total) = db.query_books_full(&f_link).unwrap();
        assert_eq!(total, 1);
        assert_eq!(rows[0].id, b1);

        let f_direct = BookFilter {
            restricted_column_id: 2,
            allowed_column_values: vec!["1".into()],
            ..Default::default()
        };
        let (rows2, total2) = db.query_books_full(&f_direct).unwrap();
        assert_eq!(total2, 1);
        assert_eq!(rows2[0].id, b1);

        // Verify extended sort modes execute cleanly and order deterministically
        for mode in [
            "new", "old", "modnew", "modold", "abc", "zyx",
            "authaz", "authza", "pubnew", "pubold",
            "series", "seriesdesc", "ratingdesc", "ratingasc",
            "sizelarge", "sizesmall", "random", "stored",
        ] {
            let f = BookFilter {
                sort: mode.into(),
                limit: 10,
                ..Default::default()
            };
            let (rows, cnt) = db.query_books_full(&f).unwrap();
            assert_eq!(cnt, 2, "sort mode {mode} count");
            assert_eq!(rows.len(), 2, "sort mode {mode} len");
        }
        let (by_title, _) = db.query_books_full(&BookFilter { sort: "abc".into(), limit: 10, ..Default::default() }).unwrap();
        assert_eq!(by_title[0].title, "The Parity Book");
        let (by_title_desc, _) = db.query_books_full(&BookFilter { sort: "zyx".into(), limit: 10, ..Default::default() }).unwrap();
        assert_eq!(by_title_desc[0].title, "Second Book");

        // Verify smart filters (unrated, missing_cover, recent_days)
        let (_, unrated_cnt) = db.query_books_full(&BookFilter { unrated: true, limit: 10, ..Default::default() }).unwrap();
        assert_eq!(unrated_cnt, 0);
        let (_, nocover_cnt) = db.query_books_full(&BookFilter { missing_cover: true, limit: 10, ..Default::default() }).unwrap();
        assert_eq!(nocover_cnt, 2);
        let (_, recent_cnt) = db.query_books_full(&BookFilter { recent_days: Some(30), limit: 10, ..Default::default() }).unwrap();
        assert_eq!(recent_cnt, 2);

        // Verify CWA-style duplicate scanner detects title+author duplicates and unrated count updates
        let dup_meta = crate::calibre_write::BookUpdate {
            title: "Second Book!".into(),
            authors: vec!["Alice".into()],
            ..Default::default()
        };
        let _ = db.insert_book(&dup_meta, "Alice/Second Dup (3)", "EPUB", "SecondDup", 999, false).unwrap();
        let (_, unrated_after) = db.query_books_full(&BookFilter { unrated: true, limit: 10, ..Default::default() }).unwrap();
        assert_eq!(unrated_after, 1);
        let groups = db.find_duplicate_books().unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0]["reason"], "title_author");
        assert_eq!(groups[0]["books"].as_array().unwrap().len(), 2);

        // Verify library_stats returns accurate aggregates & health metrics
        let stats = db.library_stats().unwrap();
        assert_eq!(stats["overview"]["books"], 3);
        assert_eq!(stats["health"]["missing_cover"], 3);
        assert_eq!(stats["unrated"], 1);
        assert_eq!(stats["duplicates"]["groups"], 1);
        assert_eq!(stats["duplicates"]["duplicates"], 1);
        assert_eq!(stats["added_by_month"].as_array().unwrap().len(), 12);
        assert!(!stats["formats"].as_array().unwrap().is_empty());
    }

    #[test]
    fn test_modern_calibre_schema_without_books_isbn_columns() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("metadata.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE books (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL DEFAULT 'Unknown' COLLATE NOCASE, sort TEXT COLLATE NOCASE, timestamp TIMESTAMP, pubdate TIMESTAMP, series_index REAL NOT NULL DEFAULT 1.0, author_sort TEXT COLLATE NOCASE, path TEXT NOT NULL DEFAULT '', uuid TEXT, has_cover BOOL DEFAULT 0, last_modified TIMESTAMP NOT NULL DEFAULT '2000-01-01 00:00:00+00:00');
             CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, sort TEXT, link TEXT NOT NULL DEFAULT '');
             CREATE TABLE tags (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
             CREATE TABLE publishers (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, sort TEXT);
             CREATE TABLE series (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, sort TEXT);
             CREATE TABLE ratings (id INTEGER PRIMARY KEY, rating INTEGER);
             CREATE TABLE languages (id INTEGER PRIMARY KEY, lang_code TEXT NOT NULL UNIQUE);
             CREATE TABLE comments (id INTEGER PRIMARY KEY, book INTEGER NOT NULL UNIQUE, text TEXT NOT NULL);
             CREATE TABLE identifiers (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, type TEXT NOT NULL, val TEXT NOT NULL, UNIQUE(book, type));
             CREATE TABLE data (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, format TEXT NOT NULL, uncompressed_size INTEGER NOT NULL, name TEXT NOT NULL, UNIQUE(book, format));
             CREATE TABLE books_authors_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, author INTEGER NOT NULL, UNIQUE(book, author));
             CREATE TABLE books_tags_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, tag INTEGER NOT NULL, UNIQUE(book, tag));
             CREATE TABLE books_publishers_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, publisher INTEGER NOT NULL, UNIQUE(book, publisher));
             CREATE TABLE books_series_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, series INTEGER NOT NULL, UNIQUE(book, series));
             CREATE TABLE books_ratings_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, rating INTEGER NOT NULL, UNIQUE(book, rating));
             CREATE TABLE books_languages_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, lang_code INTEGER NOT NULL, item_order INTEGER NOT NULL DEFAULT 0, UNIQUE(book, lang_code));
             CREATE TABLE custom_columns (id INTEGER PRIMARY KEY, label TEXT, name TEXT, datatype TEXT, is_multiple BOOL DEFAULT 0);
             INSERT INTO books (id, title, sort, author_sort, path, uuid) VALUES (1, 'Dune', 'Dune', 'Herbert, Frank', 'Frank Herbert/Dune (1)', 'uuid-1');
             INSERT INTO books (id, title, sort, author_sort, path, uuid) VALUES (2, 'Dune Clone', 'Dune Clone', 'Herbert, Frank', 'Frank Herbert/Dune Clone (2)', 'uuid-2');
             INSERT INTO identifiers (book, type, val) VALUES (1, 'isbn', '9780441172719'), (2, 'isbn', '9780441172719');
             INSERT INTO authors (id, name, sort) VALUES (1, 'Frank Herbert', 'Herbert, Frank');
             INSERT INTO books_authors_link (book, author) VALUES (1, 1), (2, 1);",
        ).unwrap();

        let db = CalibreDb::open(dir.path()).unwrap();
        assert!(!db.has_legacy_book_isbn);

        let book = db.get_book(1).unwrap().unwrap();
        assert_eq!(book.isbn, "9780441172719");

        let batch = db.get_books_batch(&[1, 2]).unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0].isbn, "9780441172719");

        let (found, total) = db
            .query_books_full(&BookFilter {
                search: Some("9780441172719".into()),
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(total, 2);
        assert_eq!(found.len(), 2);

        let (_, all) = db
            .query_books_full(&BookFilter {
                search: Some("Dune".into()),
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(all, 2);

        let groups = db.find_duplicate_books().unwrap();
        assert!(!groups.is_empty());

        db.set_book_identifiers(1, Some("9781111111111"), &[]).unwrap();
        let updated = db.get_book(1).unwrap().unwrap();
        assert_eq!(updated.isbn, "9781111111111");

        let stats = db.library_stats().unwrap();
        assert_eq!(stats["health"]["with_isbn"], 2);
    }

    #[test]
    fn test_extended_metadata_filters() {
        let dir = TempDir::new().unwrap();
        seed_test_library(dir.path());
        let db = CalibreDb::open(dir.path()).unwrap();

        let count = |f: BookFilter| db.query_books_full(&f).unwrap().1;
        let base = || BookFilter { limit: 60, ..Default::default() };

        assert_eq!(count(BookFilter { has_cover: Some(true), ..base() }), 0);
        assert_eq!(count(BookFilter { has_cover: Some(false), ..base() }), 2);
        assert_eq!(count(BookFilter { has_description: Some(true), ..base() }), 1);
        assert_eq!(count(BookFilter { has_description: Some(false), ..base() }), 1);
        assert_eq!(count(BookFilter { has_isbn: Some(true), ..base() }), 1);
        assert_eq!(count(BookFilter { has_isbn: Some(false), ..base() }), 1);
        assert_eq!(count(BookFilter { has_tags: Some(true), ..base() }), 2);
        assert_eq!(count(BookFilter { has_tags: Some(false), ..base() }), 0);
        assert_eq!(count(BookFilter { has_series: Some(true), ..base() }), 1);
        assert_eq!(count(BookFilter { has_series: Some(false), ..base() }), 1);
        assert_eq!(count(BookFilter { has_language: Some(true), ..base() }), 2);
        assert_eq!(count(BookFilter { has_language: Some(false), ..base() }), 0);
        assert_eq!(
            count(BookFilter { added_since: Some("2025-01-02".into()), ..base() }),
            1
        );
        assert_eq!(
            count(BookFilter { modified_until: Some("2025-01-02".into()), ..base() }),
            1
        );
        assert_eq!(
            count(BookFilter { pubdate_since: Some("2025-01-01".into()), ..base() }),
            1
        );
        assert_eq!(count(BookFilter { min_size_bytes: Some(10_000), ..base() }), 1);
        assert_eq!(count(BookFilter { max_size_bytes: Some(100), ..base() }), 1);
        assert_eq!(
            count(BookFilter {
                has_tags: Some(true),
                min_size_bytes: Some(10_000),
                ..base()
            }),
            1
        );
    }

    #[test]
    fn test_standard_calibre_schema_with_triggers_full_write_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("metadata.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.register_calibre_functions().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE books ( id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL DEFAULT 'Unknown' COLLATE NOCASE, sort TEXT COLLATE NOCASE, timestamp TIMESTAMP DEFAULT CURRENT_TIMESTAMP, pubdate TIMESTAMP DEFAULT CURRENT_TIMESTAMP, series_index REAL NOT NULL DEFAULT 1.0, author_sort TEXT COLLATE NOCASE, path TEXT NOT NULL DEFAULT "", uuid TEXT, has_cover BOOL DEFAULT 0, last_modified TIMESTAMP NOT NULL DEFAULT "2000-01-01 00:00:00+00:00");
            CREATE TABLE authors ( id INTEGER PRIMARY KEY, name TEXT NOT NULL COLLATE NOCASE, sort TEXT COLLATE NOCASE, link TEXT NOT NULL DEFAULT "", UNIQUE(name));
            CREATE TABLE tags (id INTEGER PRIMARY KEY, name TEXT NOT NULL COLLATE NOCASE, link TEXT NOT NULL DEFAULT "", UNIQUE(name));
            CREATE TABLE series (id INTEGER PRIMARY KEY, name TEXT NOT NULL COLLATE NOCASE, sort TEXT COLLATE NOCASE, link TEXT NOT NULL DEFAULT "", UNIQUE(name));
            CREATE TABLE publishers (id INTEGER PRIMARY KEY, name TEXT NOT NULL COLLATE NOCASE, sort TEXT COLLATE NOCASE, link TEXT NOT NULL DEFAULT "", UNIQUE(name));
            CREATE TABLE ratings (id INTEGER PRIMARY KEY, rating INTEGER CHECK(rating > -1 AND rating < 11), link TEXT NOT NULL DEFAULT "", UNIQUE(rating));
            CREATE TABLE languages (id INTEGER PRIMARY KEY, lang_code TEXT NOT NULL COLLATE NOCASE, link TEXT NOT NULL DEFAULT "", UNIQUE(lang_code));
            CREATE TABLE comments (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, text TEXT NOT NULL COLLATE NOCASE, UNIQUE(book));
            CREATE TABLE identifiers (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, type TEXT NOT NULL DEFAULT "isbn" COLLATE NOCASE, val TEXT NOT NULL COLLATE NOCASE, UNIQUE(book, type));
            CREATE TABLE data (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, format TEXT NOT NULL COLLATE NOCASE, uncompressed_size INTEGER NOT NULL, name TEXT NOT NULL, UNIQUE(book, format));
            CREATE TABLE books_authors_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, author INTEGER NOT NULL, UNIQUE(book, author));
            CREATE TABLE books_tags_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, tag INTEGER NOT NULL, UNIQUE(book, tag));
            CREATE TABLE books_series_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, series INTEGER NOT NULL, UNIQUE(book, series));
            CREATE TABLE books_publishers_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, publisher INTEGER NOT NULL, UNIQUE(book));
            CREATE TABLE books_ratings_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, rating INTEGER NOT NULL, UNIQUE(book, rating));
            CREATE TABLE books_languages_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, lang_code INTEGER NOT NULL, item_order INTEGER NOT NULL DEFAULT 0, UNIQUE(book, lang_code));
            CREATE TABLE custom_columns (id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT NOT NULL, name TEXT NOT NULL, datatype TEXT NOT NULL, mark_for_delete BOOL DEFAULT 0 NOT NULL, editable BOOL DEFAULT 1 NOT NULL, display TEXT DEFAULT "{}" NOT NULL, is_multiple BOOL DEFAULT 0 NOT NULL, normalized BOOL NOT NULL, UNIQUE(label));
            CREATE TABLE custom_column_1 (id INTEGER PRIMARY KEY, value TEXT NOT NULL UNIQUE);
            CREATE TABLE books_custom_column_1_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, value INTEGER NOT NULL, UNIQUE(book, value));
            CREATE TABLE custom_column_2 (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, value BOOL NOT NULL);
            CREATE TABLE metadata_dirtied (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, UNIQUE(book));
            CREATE TABLE annotations_dirtied (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, UNIQUE(book));
            CREATE TABLE annotations (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, format TEXT NOT NULL COLLATE NOCASE, user_type TEXT NOT NULL, user TEXT NOT NULL, timestamp REAL NOT NULL, annot_id TEXT NOT NULL, annot_type TEXT NOT NULL, annot_data TEXT NOT NULL, searchable_text TEXT NOT NULL DEFAULT "", UNIQUE(book, user_type, user, format, annot_type, annot_id));
            CREATE TABLE last_read_positions (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, format TEXT NOT NULL COLLATE NOCASE, user TEXT NOT NULL, device TEXT NOT NULL, cfi TEXT NOT NULL, epoch REAL NOT NULL, pos_frac REAL NOT NULL DEFAULT 0, UNIQUE(user, device, book, format));
            CREATE TABLE conversion_options (id INTEGER PRIMARY KEY, format TEXT NOT NULL COLLATE NOCASE, book INTEGER, data BLOB NOT NULL, UNIQUE(format, book));
            CREATE TABLE books_plugin_data (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, name TEXT NOT NULL, val TEXT NOT NULL, UNIQUE(book, name));
            CREATE TABLE books_pages_link (book INTEGER PRIMARY KEY, pages INTEGER DEFAULT 0 NOT NULL, algorithm INTEGER DEFAULT 0 NOT NULL, format TEXT DEFAULT '' NOT NULL COLLATE NOCASE, format_size INTEGER DEFAULT 0 NOT NULL, timestamp TIMESTAMP DEFAULT CURRENT_TIMESTAMP, needs_scan INTEGER NOT NULL DEFAULT 0 CHECK(needs_scan IN (0, 1)));
            CREATE TRIGGER books_insert_trg AFTER INSERT ON books BEGIN UPDATE books SET sort=title_sort(NEW.title), uuid=uuid4() WHERE id=NEW.id; END;
            CREATE TRIGGER books_update_trg AFTER UPDATE ON books BEGIN UPDATE books SET sort=title_sort(NEW.title) WHERE id=NEW.id AND OLD.title <> NEW.title; END;
            CREATE TRIGGER books_delete_trg AFTER DELETE ON books BEGIN DELETE FROM books_authors_link WHERE book=OLD.id; DELETE FROM books_publishers_link WHERE book=OLD.id; DELETE FROM books_ratings_link WHERE book=OLD.id; DELETE FROM books_series_link WHERE book=OLD.id; DELETE FROM books_tags_link WHERE book=OLD.id; DELETE FROM books_languages_link WHERE book=OLD.id; DELETE FROM data WHERE book=OLD.id; DELETE FROM last_read_positions WHERE book=OLD.id; DELETE FROM annotations WHERE book=OLD.id; DELETE FROM comments WHERE book=OLD.id; DELETE FROM conversion_options WHERE book=OLD.id; DELETE FROM books_plugin_data WHERE book=OLD.id; DELETE FROM identifiers WHERE book=OLD.id; END;
            CREATE TRIGGER books_pages_link_create_trigger AFTER INSERT ON books FOR EACH ROW BEGIN INSERT INTO books_pages_link(book) VALUES(NEW.id); END;
            CREATE TRIGGER series_insert_trg AFTER INSERT ON series BEGIN UPDATE series SET sort=title_sort(NEW.name) WHERE id=NEW.id; END;
            CREATE TRIGGER series_update_trg AFTER UPDATE ON series BEGIN UPDATE series SET sort=title_sort(NEW.name) WHERE id=NEW.id; END;
            INSERT INTO custom_columns (id, label, name, datatype, is_multiple, normalized) VALUES (1, 'tier', 'Tier', 'text', 0, 0);
            INSERT INTO custom_columns (id, label, name, datatype, is_multiple, normalized) VALUES (2, 'approved', 'Approved', 'bool', 0, 0);
            "#,
        )
        .unwrap();

        let db = CalibreDb::open(dir.path()).unwrap();
        assert!(!db.has_legacy_book_isbn);
        assert!(!db.has_legacy_book_lccn);

        let meta = crate::calibre_write::BookUpdate {
            title: "The Hobbit".into(),
            authors: vec!["Tolkien, J.R.R.".into()],
            tags: vec!["Fantasy".into()],
            series: Some("Middle-earth".into()),
            series_index: 1.0,
            publisher: Some("Allen & Unwin".into()),
            languages: vec!["eng".into()],
            rating: Some(10),
            comments: Some("There and back again".into()),
            pubdate: Some("1937-09-21 00:00:00+00:00".into()),
        };
        let book_id = db
            .insert_book(&meta, "Tolkien, J.R.R./Hobbit (1)", "EPUB", "The Hobbit", 12345, false)
            .unwrap();
        assert!(book_id > 0);

        let book = db.get_book(book_id).unwrap().unwrap();
        assert_eq!(book.title, "The Hobbit");
        assert_eq!(book.sort, "Hobbit, The");
        assert!(!book.uuid.is_empty());
        assert_eq!(book.authors[0].name, "Tolkien, J.R.R.");
        assert_eq!(book.formats.len(), 1);

        let pages = db
            .conn
            .query_one("SELECT book FROM books_pages_link WHERE book = ?", &[SqlValue::Integer(book_id)])
            .unwrap();
        assert!(pages.is_some());

        db.set_book_identifiers(book_id, Some("9780048230706"), &[("goodreads".into(), "5907".into())])
            .unwrap();
        let book = db.get_book(book_id).unwrap().unwrap();
        assert_eq!(book.isbn, "9780048230706");
        assert!(book.identifiers.iter().any(|i| i.id_type == "goodreads"));

        db.set_custom_column_value(book_id, 1, "text", "public").unwrap();
        db.set_custom_column_value(book_id, 2, "bool", "1").unwrap();
        let get_cc = db.get_custom_column_values(book_id, 0).unwrap();
        assert_eq!(get_cc.len(), 2);

        let mut updated = meta.clone();
        updated.title = "The Lord of the Rings".into();
        db.update_book_metadata(book_id, &updated).unwrap();
        let book = db.get_book(book_id).unwrap().unwrap();
        assert_eq!(book.title, "The Lord of the Rings");
        assert_eq!(book.sort, "Lord of the Rings, The");

        db.upsert_calibre_last_read_position(book_id, "EPUB", "admin", "web", "epubcfi(/6/2)", 0.4);
        db.upsert_calibre_highlight(book_id, "EPUB", "admin", "hl-1", "epubcfi(/6/4)", "text", "note", "yellow", "highlight");
        let ann = db
            .conn
            .query_one("SELECT searchable_text FROM annotations WHERE annot_id = 'hl-1'", &[])
            .unwrap();
        assert_eq!(ann.unwrap()[0].as_string().unwrap(), "text note");
        db.delete_calibre_highlight(book_id, "admin", "hl-1");

        let (books, total) = db
            .query_books_full(&BookFilter {
                search: Some("Middle-earth".into()),
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(books[0].id, book_id);

        let stats = db.library_stats().unwrap();
        assert_eq!(stats["overview"]["books"], 1);
        assert_eq!(stats["health"]["with_isbn"], 1);

        assert!(db.delete_book(book_id).unwrap());
        assert!(db.get_book(book_id).unwrap().is_none());
        let integrity = db
            .conn
            .query_one("PRAGMA integrity_check", &[])
            .unwrap()
            .unwrap()[0]
            .as_string()
            .unwrap();
        assert_eq!(integrity, "ok");
    }

    #[test]
    fn test_admin_taxonomy_crud_merge_and_assign() {
        let dir = tempfile::tempdir().unwrap();
        seed_test_library(dir.path());
        let db = CalibreDb::open(dir.path()).unwrap();

        // Create tag + assign to both books
        let (new_tag_id, created) = db.create_taxonomy_item("tags", "Classic").unwrap();
        assert!(created);
        assert_eq!(db.assign_books_to_taxonomy("tags", new_tag_id, &[1, 2]).unwrap(), 2);
        assert_eq!(db.list_taxonomy_books("tags", new_tag_id, 50).unwrap().len(), 2);

        // Rename author -> all linked books reflect new name
        let (renamed_aid, merged, affected) = db.rename_taxonomy_item("authors", 1, "F. Herbert").unwrap();
        assert_eq!(renamed_aid, 1);
        assert!(!merged);
        assert_eq!(affected, 2);
        assert_eq!(db.get_book(1).unwrap().unwrap().authors[0].name, "F. Herbert");
        assert_eq!(db.get_book(2).unwrap().unwrap().authors[0].name, "F. Herbert");

        // Rename "Classic" into existing "Sci-Fi" (id 1) -> merges and removes duplicate row
        let (merged_id, was_merged, _) = db.rename_taxonomy_item("tags", new_tag_id, "Sci-Fi").unwrap();
        assert!(was_merged);
        assert_eq!(merged_id, 1);
        assert_eq!(db.list_taxonomy_books("tags", 1, 50).unwrap().len(), 2);

        // Delete tag "Sci-Fi" -> unlinked from all books, books remain
        let removed_from = db.delete_taxonomy_item("tags", 1).unwrap();
        assert_eq!(removed_from, 2);
        assert!(db.get_book(1).unwrap().is_some());
        assert!(db.get_book(1).unwrap().unwrap().tags.is_empty());

        // Create rating (4 stars -> 8) and assign
        let (rid, r_created) = db.create_taxonomy_item("ratings", "4").unwrap();
        assert!(r_created);
        assert_eq!(db.assign_books_to_taxonomy("ratings", rid, &[2]).unwrap(), 1);
        assert_eq!(db.get_book(2).unwrap().unwrap().rating, Some(8));
        assert!(db.unassign_book_from_taxonomy("ratings", rid, 2).unwrap());
        assert_eq!(db.get_book(2).unwrap().unwrap().rating, None);
    }
}
