use chrono::Utc;
use shelf_core::iso_languages::normalize_lang3;
use shelf_core::string_helper::{default_author_sort, default_authors_sort, default_title_sort};
use shelf_core::CwResult;

use crate::calibre_db::CalibreDb;
use crate::sqlite::SqlValue;

#[derive(Debug, Clone, Default)]
pub struct BookUpdate {
    pub title: String,
    pub authors: Vec<String>,
    pub tags: Vec<String>,
    pub series: Option<String>,
    pub series_index: f64,
    pub publisher: Option<String>,
    pub languages: Vec<String>,
    pub rating: Option<i64>,
    pub comments: Option<String>,
    pub pubdate: Option<String>,
}

impl CalibreDb {
    pub fn connection_ref(&self) -> &crate::sqlite::Connection {
        &self.conn
    }

    fn calibre_now() -> String {
        Utc::now().format("%Y-%m-%d %H:%M:%S%.6f+00:00").to_string()
    }

    fn mark_metadata_dirtied(&self, book_id: i64) {
        let _ = self.conn.execute(
            "INSERT OR IGNORE INTO metadata_dirtied (book) VALUES (?)",
            &[SqlValue::Integer(book_id)],
        );
    }

    fn mark_book_modified(&self, book_id: i64) {
        let now = Self::calibre_now();
        let _ = self.conn.execute(
            "UPDATE books SET last_modified = ? WHERE id = ?",
            &[SqlValue::Text(now), SqlValue::Integer(book_id)],
        );
        self.mark_metadata_dirtied(book_id);
    }

    fn mark_annotations_dirtied(&self, book_id: i64) {
        let _ = self.conn.execute(
            "INSERT OR IGNORE INTO annotations_dirtied (book) VALUES (?)",
            &[SqlValue::Integer(book_id)],
        );
    }

    /// Insert a new book into Calibre's `metadata.db` with linked metadata.
    pub fn insert_book(&self, meta: &BookUpdate, path: &str, format: &str, filename_stem: &str, size: i64, has_cover: bool) -> CwResult<i64> {
        let now = Self::calibre_now();
        let sort = default_title_sort(&meta.title);
        let author_sort = default_authors_sort(&meta.authors);
        let uuid = uuid::Uuid::new_v4().to_string();
        let pubdate = meta.pubdate.clone().unwrap_or_else(|| now.clone());

        let book_id = self.conn.execute_insert(
            "INSERT INTO books (title, sort, timestamp, pubdate, series_index, author_sort, path, uuid, has_cover, last_modified) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                SqlValue::Text(meta.title.clone()),
                SqlValue::Text(sort),
                SqlValue::Text(now.clone()),
                SqlValue::Text(pubdate),
                SqlValue::Float(if meta.series_index > 0.0 { meta.series_index } else { 1.0 }),
                SqlValue::Text(author_sort),
                SqlValue::Text(path.to_string()),
                SqlValue::Text(uuid),
                SqlValue::Integer(if has_cover { 1 } else { 0 }),
                SqlValue::Text(now),
            ],
        )?;

        self.apply_book_relations(book_id, meta)?;
        self.add_book_format(book_id, format, filename_stem, size)?;
        self.mark_metadata_dirtied(book_id);
        Ok(book_id)
    }

    pub fn update_book_path(&self, book_id: i64, path: &str) -> CwResult<()> {
        self.conn.execute(
            "UPDATE books SET path = ? WHERE id = ?",
            &[SqlValue::Text(path.to_string()), SqlValue::Integer(book_id)],
        )?;
        self.mark_book_modified(book_id);
        Ok(())
    }

    pub fn update_book_cover_flag(&self, book_id: i64, has_cover: bool) -> CwResult<()> {
        let now = Self::calibre_now();
        self.conn.execute(
            "UPDATE books SET has_cover = ?, last_modified = ? WHERE id = ?",
            &[SqlValue::Integer(if has_cover { 1 } else { 0 }), SqlValue::Text(now), SqlValue::Integer(book_id)],
        )?;
        self.mark_metadata_dirtied(book_id);
        Ok(())
    }

    pub fn add_book_format(&self, book_id: i64, format: &str, filename_stem: &str, size: i64) -> CwResult<()> {
        let upper = format.trim().to_ascii_uppercase();
        let existing = self.conn.query_one(
            "SELECT id FROM data WHERE book = ? AND upper(format) = ? LIMIT 1",
            &[SqlValue::Integer(book_id), SqlValue::Text(upper.clone())],
        )?;
        if let Some(r) = existing {
            let id = r[0].as_i64().unwrap_or(0);
            self.conn.execute(
                "UPDATE data SET name = ?, uncompressed_size = ? WHERE id = ?",
                &[SqlValue::Text(filename_stem.to_string()), SqlValue::Integer(size), SqlValue::Integer(id)],
            )?;
        } else {
            self.conn.execute(
                "INSERT INTO data (book, format, uncompressed_size, name) VALUES (?, ?, ?, ?)",
                &[
                    SqlValue::Integer(book_id),
                    SqlValue::Text(upper),
                    SqlValue::Integer(size),
                    SqlValue::Text(filename_stem.to_string()),
                ],
            )?;
        }
        Ok(())
    }

    pub fn update_book_metadata(&self, book_id: i64, meta: &BookUpdate) -> CwResult<()> {
        let now = Self::calibre_now();
        let sort = default_title_sort(&meta.title);
        let author_sort = default_authors_sort(&meta.authors);
        self.conn.execute(
            "UPDATE books SET title = ?, sort = ?, author_sort = ?, series_index = ?, last_modified = ? WHERE id = ?",
            &[
                SqlValue::Text(meta.title.clone()),
                SqlValue::Text(sort),
                SqlValue::Text(author_sort),
                SqlValue::Float(if meta.series_index > 0.0 { meta.series_index } else { 1.0 }),
                SqlValue::Text(now),
                SqlValue::Integer(book_id),
            ],
        )?;
        if let Some(ref pd) = meta.pubdate {
            if !pd.trim().is_empty() {
                let _ = self.conn.execute(
                    "UPDATE books SET pubdate = ? WHERE id = ?",
                    &[SqlValue::Text(pd.trim().to_string()), SqlValue::Integer(book_id)],
                );
            }
        }
        self.apply_book_relations(book_id, meta)?;
        self.mark_metadata_dirtied(book_id);
        Ok(())
    }

    fn apply_book_relations(&self, book_id: i64, meta: &BookUpdate) -> CwResult<()> {
        // Authors
        self.conn.execute("DELETE FROM books_authors_link WHERE book = ?", &[SqlValue::Integer(book_id)])?;
        for name in &meta.authors {
            let clean = name.trim();
            if clean.is_empty() { continue; }
            let aid = self.get_or_create_named("authors", clean, true)?;
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO books_authors_link (book, author) VALUES (?, ?)",
                &[SqlValue::Integer(book_id), SqlValue::Integer(aid)],
            );
        }

        // Tags
        self.conn.execute("DELETE FROM books_tags_link WHERE book = ?", &[SqlValue::Integer(book_id)])?;
        for name in &meta.tags {
            let clean = name.trim();
            if clean.is_empty() { continue; }
            let tid = self.get_or_create_named("tags", clean, false)?;
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO books_tags_link (book, tag) VALUES (?, ?)",
                &[SqlValue::Integer(book_id), SqlValue::Integer(tid)],
            );
        }

        // Series
        self.conn.execute("DELETE FROM books_series_link WHERE book = ?", &[SqlValue::Integer(book_id)])?;
        if let Some(ref s) = meta.series {
            let clean = s.trim();
            if !clean.is_empty() {
                let sid = self.get_or_create_named("series", clean, true)?;
                let _ = self.conn.execute(
                    "INSERT OR IGNORE INTO books_series_link (book, series) VALUES (?, ?)",
                    &[SqlValue::Integer(book_id), SqlValue::Integer(sid)],
                );
            }
        }

        // Publisher
        self.conn.execute("DELETE FROM books_publishers_link WHERE book = ?", &[SqlValue::Integer(book_id)])?;
        if let Some(ref p) = meta.publisher {
            let clean = p.trim();
            if !clean.is_empty() {
                let pid = self.get_or_create_named("publishers", clean, true)?;
                let _ = self.conn.execute(
                    "INSERT OR IGNORE INTO books_publishers_link (book, publisher) VALUES (?, ?)",
                    &[SqlValue::Integer(book_id), SqlValue::Integer(pid)],
                );
            }
        }

        // Languages
        self.conn.execute("DELETE FROM books_languages_link WHERE book = ?", &[SqlValue::Integer(book_id)])?;
        for (idx, code) in meta.languages.iter().enumerate() {
            let clean = code.trim().to_ascii_lowercase();
            if clean.is_empty() { continue; }
            let lid = self.get_or_create_language(&clean)?;
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO books_languages_link (book, lang_code, item_order) VALUES (?, ?, ?)",
                &[SqlValue::Integer(book_id), SqlValue::Integer(lid), SqlValue::Integer(idx as i64)],
            );
        }

        // Rating (Calibre CHECK constraint: 0 <= rating <= 10)
        self.conn.execute("DELETE FROM books_ratings_link WHERE book = ?", &[SqlValue::Integer(book_id)])?;
        if let Some(rating) = meta.rating.filter(|&r| (1..=10).contains(&r)) {
            let rid = self.get_or_create_rating(rating)?;
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO books_ratings_link (book, rating) VALUES (?, ?)",
                &[SqlValue::Integer(book_id), SqlValue::Integer(rid)],
            );
        }

        // Comments
        self.conn.execute("DELETE FROM comments WHERE book = ?", &[SqlValue::Integer(book_id)])?;
        if let Some(ref c) = meta.comments {
            if !c.trim().is_empty() {
                self.conn.execute(
                    "INSERT INTO comments (book, text) VALUES (?, ?)",
                    &[SqlValue::Integer(book_id), SqlValue::Text(c.clone())],
                )?;
            }
        }
        Ok(())
    }

    fn get_or_create_named(&self, table: &str, name: &str, has_sort: bool) -> CwResult<i64> {
        let sel = format!("SELECT id FROM {table} WHERE lower(name) = lower(?) LIMIT 1");
        if let Some(r) = self.conn.query_one(&sel, &[SqlValue::Text(name.to_string())])? {
            return Ok(r[0].as_i64().unwrap_or(0));
        }
        // Real Calibre metadata.db schema: only `authors` has a `link` column;
        // `series` and `publishers` have `(name, sort)`; `tags` has `(name)`.
        if table == "authors" {
            let sort = default_author_sort(name);
            self.conn.execute_insert(
                "INSERT INTO authors (name, sort, link) VALUES (?, ?, '')",
                &[SqlValue::Text(name.to_string()), SqlValue::Text(sort)],
            )
        } else if has_sort {
            let sort = default_title_sort(name);
            let ins = format!("INSERT INTO {table} (name, sort) VALUES (?, ?)");
            self.conn.execute_insert(&ins, &[SqlValue::Text(name.to_string()), SqlValue::Text(sort)])
        } else {
            let ins = format!("INSERT INTO {table} (name) VALUES (?)");
            self.conn.execute_insert(&ins, &[SqlValue::Text(name.to_string())])
        }
    }

    fn get_or_create_language(&self, code: &str) -> CwResult<i64> {
        let canonical = normalize_lang3(code);
        if let Some(r) = self.conn.query_one(
            "SELECT id FROM languages WHERE lower(lang_code) = lower(?) LIMIT 1",
            &[SqlValue::Text(canonical.clone())],
        )? {
            return Ok(r[0].as_i64().unwrap_or(0));
        }
        self.conn.execute_insert(
            "INSERT INTO languages (lang_code) VALUES (?)",
            &[SqlValue::Text(canonical)],
        )
    }

    fn get_or_create_rating(&self, rating: i64) -> CwResult<i64> {
        let clamped = rating.clamp(0, 10);
        if let Some(r) = self.conn.query_one(
            "SELECT id FROM ratings WHERE rating = ? LIMIT 1",
            &[SqlValue::Integer(clamped)],
        )? {
            return Ok(r[0].as_i64().unwrap_or(0));
        }
        self.conn.execute_insert(
            "INSERT INTO ratings (rating) VALUES (?)",
            &[SqlValue::Integer(clamped)],
        )
    }

    pub fn delete_book_format(&self, book_id: i64, format: &str) -> CwResult<bool> {
        if let Ok(Some((path, _))) = self.resolve_book_file(book_id, format) {
            let _ = std::fs::remove_file(path);
        }
        let changed = self.conn.execute(
            "DELETE FROM data WHERE book = ? AND upper(format) = upper(?)",
            &[SqlValue::Integer(book_id), SqlValue::Text(format.to_string())],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_book(&self, book_id: i64) -> CwResult<bool> {
        if let Some(book) = self.get_book(book_id)? {
            let book_dir = self.books_dir.join(&book.path);
            if let (Ok(base), Ok(real)) = (
                std::fs::canonicalize(&self.books_dir),
                std::fs::canonicalize(&book_dir),
            ) {
                if real.starts_with(base) && real != self.books_dir && real.is_dir() {
                    let _ = std::fs::remove_dir_all(real);
                }
            }
        }
        for table in [
            "books_authors_link",
            "books_tags_link",
            "books_series_link",
            "books_publishers_link",
            "books_ratings_link",
            "books_languages_link",
            "comments",
            "data",
            "identifiers",
        ] {
            let sql = format!("DELETE FROM {table} WHERE book = ?");
            let _ = self.conn.execute(&sql, &[SqlValue::Integer(book_id)]);
        }
        let changed = self.conn.execute("DELETE FROM books WHERE id = ?", &[SqlValue::Integer(book_id)])?;
        Ok(changed > 0)
    }

    /// Update a Calibre custom column (`custom_column_<id>`) value for a given book.
    pub fn set_custom_column_value(&self, book_id: i64, col_id: i64, datatype: &str, value: &str) -> CwResult<()> {
        let table = format!("custom_column_{col_id}");
        let link_table = format!("books_custom_column_{col_id}_link");
        let clean = value.trim();
        if matches!(datatype, "bool" | "int" | "float" | "datetime" | "comments") {
            let _ = self.conn.execute(&format!("DELETE FROM {table} WHERE book = ?"), &[SqlValue::Integer(book_id)]);
            if clean.is_empty() {
                self.mark_book_modified(book_id);
                return Ok(());
            }
            let val = match datatype {
                "bool" => SqlValue::Integer(if matches!(clean.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on") { 1 } else { 0 }),
                "int" => SqlValue::Integer(clean.parse().unwrap_or(0)),
                "float" => SqlValue::Float(clean.parse().unwrap_or(0.0)),
                _ => SqlValue::Text(clean.to_string()),
            };
            self.conn.execute(
                &format!("INSERT INTO {table} (book, value) VALUES (?, ?)"),
                &[SqlValue::Integer(book_id), val],
            )?;
        } else {
            let _ = self.conn.execute(&format!("DELETE FROM {link_table} WHERE book = ?"), &[SqlValue::Integer(book_id)]);
            for item in clean.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let val_id = if let Some(r) = self.conn.query_one(
                    &format!("SELECT id FROM {table} WHERE value = ? LIMIT 1"),
                    &[SqlValue::Text(item.to_string())],
                )? {
                    r[0].as_i64().unwrap_or(0)
                } else {
                    self.conn.execute_insert(
                        &format!("INSERT INTO {table} (value) VALUES (?)"),
                        &[SqlValue::Text(item.to_string())],
                    )?
                };
                let _ = self.conn.execute(
                    &format!("INSERT OR IGNORE INTO {link_table} (book, value) VALUES (?, ?)"),
                    &[SqlValue::Integer(book_id), SqlValue::Integer(val_id)],
                );
            }
        }
        self.mark_book_modified(book_id);
        Ok(())
    }

    /// Persist extracted or edited ISBN and identifiers (`identifiers` table + `books.isbn`).
    pub fn set_book_identifiers(
        &self,
        book_id: i64,
        isbn: Option<&str>,
        identifiers: &[(String, String)],
    ) -> CwResult<()> {
        if let Some(code) = isbn.map(str::trim).filter(|s| !s.is_empty()) {
            if self.has_legacy_book_isbn {
                let _ = self.conn.execute(
                    "UPDATE books SET isbn = ? WHERE id = ?",
                    &[SqlValue::Text(code.to_string()), SqlValue::Integer(book_id)],
                );
            }
            let _ = self.conn.execute(
                "DELETE FROM identifiers WHERE book = ? AND lower(type) = 'isbn'",
                &[SqlValue::Integer(book_id)],
            );
            let _ = self.conn.execute(
                "INSERT INTO identifiers (book, type, val) VALUES (?, 'isbn', ?)",
                &[SqlValue::Integer(book_id), SqlValue::Text(code.to_string())],
            );
        }
        for (raw_type, raw_val) in identifiers {
            let id_type = raw_type.trim().to_ascii_lowercase();
            let id_val = raw_val.trim();
            if id_type.is_empty() || id_val.is_empty() {
                continue;
            }
            let _ = self.conn.execute(
                "DELETE FROM identifiers WHERE book = ? AND lower(type) = ?",
                &[SqlValue::Integer(book_id), SqlValue::Text(id_type.clone())],
            );
            let _ = self.conn.execute(
                "INSERT INTO identifiers (book, type, val) VALUES (?, ?, ?)",
                &[
                    SqlValue::Integer(book_id),
                    SqlValue::Text(id_type),
                    SqlValue::Text(id_val.to_string()),
                ],
            );
        }
        self.mark_book_modified(book_id);
        Ok(())
    }

    /// Mirror web reader reading progress into Calibre's `last_read_positions` table.
    pub fn upsert_calibre_last_read_position(
        &self,
        book_id: i64,
        format: &str,
        user: &str,
        device: &str,
        cfi: &str,
        pos_frac: f64,
    ) {
        let fmt = format.trim().to_ascii_uppercase();
        if fmt.is_empty() || cfi.trim().is_empty() {
            return;
        }
        let epoch = Utc::now().timestamp_millis() as f64 / 1000.0;
        let _ = self.conn.execute(
            "INSERT INTO last_read_positions (book, format, user, device, cfi, epoch, pos_frac) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(user, device, book, format) DO UPDATE SET \
             cfi = excluded.cfi, epoch = excluded.epoch, pos_frac = excluded.pos_frac",
            &[
                SqlValue::Integer(book_id),
                SqlValue::Text(fmt),
                SqlValue::Text(user.to_string()),
                SqlValue::Text(device.to_string()),
                SqlValue::Text(cfi.to_string()),
                SqlValue::Float(epoch),
                SqlValue::Float(pos_frac.clamp(0.0, 1.0)),
            ],
        );
    }

    /// Mirror a web reader highlight/note into Calibre's `annotations` table (FTS triggers update automatically).
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_calibre_highlight(
        &self,
        book_id: i64,
        format: &str,
        user: &str,
        annot_id: &str,
        cfi: &str,
        text: &str,
        note: &str,
        color: &str,
        style: &str,
    ) {
        let fmt = format.trim().to_ascii_uppercase();
        if fmt.is_empty() || annot_id.trim().is_empty() {
            return;
        }
        let now_f = Utc::now().timestamp_millis() as f64 / 1000.0;
        let now_iso = Utc::now().to_rfc3339();
        let style_json = if style == "underline" {
            serde_json::json!({ "kind": "decoration", "which": "underline" })
        } else {
            serde_json::json!({ "kind": "color", "which": color })
        };
        let annot_data = serde_json::json!({
            "type": "highlight",
            "uuid": annot_id,
            "highlighted_text": text,
            "notes": note,
            "style": style_json,
            "start_cfi": cfi,
            "timestamp": now_iso,
        })
        .to_string();
        let searchable = format!("{text} {note}").trim().to_string();
        let _ = self.conn.execute(
            "INSERT INTO annotations (book, format, user_type, user, timestamp, annot_id, annot_type, annot_data, searchable_text) \
             VALUES (?, ?, 'web', ?, ?, ?, 'highlight', ?, ?) \
             ON CONFLICT(book, user_type, user, format, annot_type, annot_id) DO UPDATE SET \
             timestamp = excluded.timestamp, annot_data = excluded.annot_data, searchable_text = excluded.searchable_text",
            &[
                SqlValue::Integer(book_id),
                SqlValue::Text(fmt),
                SqlValue::Text(user.to_string()),
                SqlValue::Float(now_f),
                SqlValue::Text(annot_id.to_string()),
                SqlValue::Text(annot_data),
                SqlValue::Text(searchable),
            ],
        );
        self.mark_annotations_dirtied(book_id);
    }

    /// Delete a mirrored web reader highlight from Calibre's `annotations` table.
    pub fn delete_calibre_highlight(&self, book_id: i64, user: &str, annot_id: &str) {
        let _ = self.conn.execute(
            "DELETE FROM annotations WHERE book = ? AND user_type = 'web' AND user = ? AND annot_type = 'highlight' AND annot_id = ?",
            &[
                SqlValue::Integer(book_id),
                SqlValue::Text(user.to_string()),
                SqlValue::Text(annot_id.to_string()),
            ],
        );
        self.mark_annotations_dirtied(book_id);
    }
}
