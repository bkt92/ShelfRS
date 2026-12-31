use std::collections::{HashMap, HashSet};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use shelf_core::CwResult;

use crate::app_db::AppDb;
use crate::models::{LibraryFilter, LibraryHoldSql, User};
use crate::sqlite::SqlValue;

pub const STATE_ADDED: &str = "added";
pub const STATE_REMOVED: &str = "removed";
pub const STATE_OFFERED: &str = "offered";
pub const STATE_DECLINED: &str = "declined";

const SETTING_PERSONAL: &str = "libraries_personal_enabled";
const SETTING_DEFAULT_VIEW: &str = "libraries_default_view";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryRow {
    pub id: i64,
    pub owner_id: Option<i64>,
    pub name: String,
    pub icon: String,
    pub is_private: bool,
    pub starts_until: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryInfo {
    pub id: i64,
    pub name: String,
    pub icon: String,
    /// `"own"`, `"shared"`, or `"person"`.
    pub kind: String,
    pub is_private: bool,
    pub can_change: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asks: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryOfferRow {
    pub library_id: i64,
    pub book_id: i64,
    pub state: String,
    pub by_user_id: Option<i64>,
    pub by_user_name: String,
    pub child_id: Option<i64>,
    pub child_name: String,
    pub at: String,
}

fn now_ts() -> String {
    Utc::now().naive_utc().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn row_to_lib(r: Vec<SqlValue>) -> LibraryRow {
    LibraryRow {
        id: r[0].as_i64().unwrap_or(0),
        owner_id: match &r[1] {
            SqlValue::Integer(n) => Some(*n),
            _ => None,
        },
        name: r[2].as_string().unwrap_or_default(),
        icon: r[3].as_string().unwrap_or_default(),
        is_private: r[4].as_i64().unwrap_or(0) != 0,
        starts_until: r[5].as_i64().unwrap_or(0),
    }
}

impl AppDb {
    pub fn libraries_personal_enabled(&self) -> bool {
        self.get_extra_setting(SETTING_PERSONAL)
            .ok()
            .flatten()
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    }

    /// Returns `"all"` or `"own"` (default `"own"`).
    pub fn libraries_default_view(&self) -> String {
        match self
            .get_extra_setting(SETTING_DEFAULT_VIEW)
            .ok()
            .flatten()
            .map(|v| v.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("all") => "all".to_string(),
            _ => "own".to_string(),
        }
    }

    pub fn set_libraries_default_view(&self, view: &str) -> CwResult<()> {
        let norm = if view.trim().eq_ignore_ascii_case("all") {
            "all"
        } else {
            "own"
        };
        self.set_extra_setting(SETTING_DEFAULT_VIEW, norm)
    }

    pub fn set_libraries_personal_enabled(&self, on: bool, max_book_id: i64) -> CwResult<()> {
        self.set_extra_setting(SETTING_PERSONAL, if on { "1" } else { "0" })?;
        let users = self.list_users()?;
        for u in users {
            if u.is_anonymous() || u.is_child() {
                continue;
            }
            if on {
                self.ensure_personal_library(u.id, max_book_id)?;
            } else if let Some(lib) = self.own_library(u.id)? {
                self.delete_library(lib.id)?;
            }
        }
        Ok(())
    }

    pub fn ensure_personal_library(&self, user_id: i64, starts_until: i64) -> CwResult<LibraryRow> {
        if let Some(existing) = self.own_library(user_id)? {
            return Ok(existing);
        }
        let id = self.connection().execute_insert(
            "INSERT INTO cw_library (owner_id, name, icon, is_private, starts_until, created_at) \
             VALUES (?, '', '', 0, ?, ?)",
            &[
                SqlValue::Integer(user_id),
                SqlValue::Integer(starts_until),
                SqlValue::Text(now_ts()),
            ],
        )?;
        Ok(LibraryRow {
            id,
            owner_id: Some(user_id),
            name: String::new(),
            icon: String::new(),
            is_private: false,
            starts_until,
        })
    }

    pub fn get_library(&self, library_id: i64) -> CwResult<Option<LibraryRow>> {
        let row = self.connection().query_one(
            "SELECT id, owner_id, name, icon, COALESCE(is_private, 0), COALESCE(starts_until, 0) \
             FROM cw_library WHERE id = ? LIMIT 1",
            &[SqlValue::Integer(library_id)],
        )?;
        Ok(row.map(row_to_lib))
    }

    pub fn own_library(&self, user_id: i64) -> CwResult<Option<LibraryRow>> {
        let row = self.connection().query_one(
            "SELECT id, owner_id, name, icon, COALESCE(is_private, 0), COALESCE(starts_until, 0) \
             FROM cw_library WHERE owner_id = ? LIMIT 1",
            &[SqlValue::Integer(user_id)],
        )?;
        Ok(row.map(row_to_lib))
    }

    pub fn list_all_libraries(&self) -> CwResult<Vec<LibraryRow>> {
        let rows = self.connection().query_rows(
            "SELECT id, owner_id, name, icon, COALESCE(is_private, 0), COALESCE(starts_until, 0) \
             FROM cw_library ORDER BY id ASC",
            &[],
        )?;
        Ok(rows.into_iter().map(row_to_lib).collect())
    }

    pub fn list_shared_libraries(&self) -> CwResult<Vec<LibraryRow>> {
        let rows = self.connection().query_rows(
            "SELECT id, owner_id, name, icon, COALESCE(is_private, 0), COALESCE(starts_until, 0) \
             FROM cw_library WHERE owner_id IS NULL ORDER BY lower(name) ASC, id ASC",
            &[],
        )?;
        Ok(rows.into_iter().map(row_to_lib).collect())
    }

    pub fn create_shared_library(&self, name: &str, icon: &str) -> CwResult<LibraryRow> {
        let clean_name = name.trim();
        let clean_icon = icon.trim();
        let id = self.connection().execute_insert(
            "INSERT INTO cw_library (owner_id, name, icon, is_private, starts_until, created_at) \
             VALUES (NULL, ?, ?, 0, 0, ?)",
            &[
                SqlValue::Text(clean_name.to_string()),
                SqlValue::Text(clean_icon.to_string()),
                SqlValue::Text(now_ts()),
            ],
        )?;
        Ok(LibraryRow {
            id,
            owner_id: None,
            name: clean_name.to_string(),
            icon: clean_icon.to_string(),
            is_private: false,
            starts_until: 0,
        })
    }

    pub fn update_shared_library(&self, id: i64, name: &str, icon: &str) -> CwResult<bool> {
        let changed = self.connection().execute(
            "UPDATE cw_library SET name = ?, icon = ? WHERE id = ? AND owner_id IS NULL",
            &[
                SqlValue::Text(name.trim().to_string()),
                SqlValue::Text(icon.trim().to_string()),
                SqlValue::Integer(id),
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn set_library_private(&self, user_id: i64, is_private: bool) -> CwResult<bool> {
        let changed = self.connection().execute(
            "UPDATE cw_library SET is_private = ? WHERE owner_id = ?",
            &[SqlValue::Integer(if is_private { 1 } else { 0 }), SqlValue::Integer(user_id)],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_library(&self, library_id: i64) -> CwResult<bool> {
        let _ = self.connection().execute(
            "DELETE FROM cw_library_book WHERE library_id = ?",
            &[SqlValue::Integer(library_id)],
        );
        let _ = self.connection().execute(
            "DELETE FROM cw_library_access WHERE library_id = ?",
            &[SqlValue::Integer(library_id)],
        );
        let changed = self.connection().execute(
            "DELETE FROM cw_library WHERE id = ?",
            &[SqlValue::Integer(library_id)],
        )?;
        Ok(changed > 0)
    }

    pub fn set_user_child(
        &self,
        user_id: i64,
        is_child: bool,
        check_uploads: bool,
        max_book_id: i64,
    ) -> CwResult<()> {
        let prev = self.find_user_by_id(user_id)?;
        self.connection().execute(
            "UPDATE user SET is_child = ?, check_uploads = ? WHERE id = ?",
            &[
                SqlValue::Integer(if is_child { 1 } else { 0 }),
                SqlValue::Integer(if check_uploads { 1 } else { 0 }),
                SqlValue::Integer(user_id),
            ],
        )?;
        let was_child = prev.as_ref().map(|u| u.is_child).unwrap_or(false);
        let is_anon = prev.as_ref().map(|u| u.is_anonymous()).unwrap_or(true);
        if is_anon {
            return Ok(());
        }
        if was_child != is_child {
            if let Some(old_lib) = self.own_library(user_id)? {
                self.delete_library(old_lib.id)?;
            }
            let _ = self.connection().execute(
                "DELETE FROM cw_library_access WHERE user_id = ?",
                &[SqlValue::Integer(user_id)],
            );
            let _ = self.connection().execute(
                "DELETE FROM cw_child_approver WHERE child_id = ? OR user_id = ?",
                &[SqlValue::Integer(user_id), SqlValue::Integer(user_id)],
            );
            if is_child {
                // Child starts with an EMPTY personal library
                self.ensure_personal_library(user_id, 0)?;
            } else if self.libraries_personal_enabled() {
                // Adult starts with all existing books
                self.ensure_personal_library(user_id, max_book_id)?;
            }
        } else if is_child && self.own_library(user_id)?.is_none() {
            self.ensure_personal_library(user_id, 0)?;
        }
        Ok(())
    }

    pub fn get_child_access(&self, child_id: i64) -> CwResult<Vec<i64>> {
        let rows = self.connection().query_rows(
            "SELECT library_id FROM cw_library_access WHERE user_id = ? ORDER BY library_id ASC",
            &[SqlValue::Integer(child_id)],
        )?;
        Ok(rows.into_iter().map(|r| r[0].as_i64().unwrap_or(0)).collect())
    }

    pub fn set_child_access(&self, child_id: i64, library_ids: &[i64]) -> CwResult<()> {
        self.connection().execute(
            "DELETE FROM cw_library_access WHERE user_id = ?",
            &[SqlValue::Integer(child_id)],
        )?;
        let shared: HashSet<i64> = self.list_shared_libraries()?.into_iter().map(|l| l.id).collect();
        for &lid in library_ids {
            if shared.contains(&lid) {
                self.connection().execute(
                    "INSERT OR IGNORE INTO cw_library_access (user_id, library_id) VALUES (?, ?)",
                    &[SqlValue::Integer(child_id), SqlValue::Integer(lid)],
                )?;
            }
        }
        Ok(())
    }

    pub fn get_child_approvers(&self, child_id: i64) -> CwResult<Vec<i64>> {
        let rows = self.connection().query_rows(
            "SELECT user_id FROM cw_child_approver WHERE child_id = ? ORDER BY user_id ASC",
            &[SqlValue::Integer(child_id)],
        )?;
        Ok(rows.into_iter().map(|r| r[0].as_i64().unwrap_or(0)).collect())
    }

    pub fn set_child_approvers(&self, child_id: i64, user_ids: &[i64]) -> CwResult<()> {
        self.connection().execute(
            "DELETE FROM cw_child_approver WHERE child_id = ?",
            &[SqlValue::Integer(child_id)],
        )?;
        for &uid in user_ids {
            if uid != child_id {
                self.connection().execute(
                    "INSERT OR IGNORE INTO cw_child_approver (child_id, user_id) VALUES (?, ?)",
                    &[SqlValue::Integer(child_id), SqlValue::Integer(uid)],
                )?;
            }
        }
        Ok(())
    }

    pub fn set_library_trust(&self, user_id: i64, from_user_id: i64, on: bool) -> CwResult<()> {
        if on {
            self.connection().execute(
                "INSERT OR IGNORE INTO cw_library_trust (user_id, from_user_id) VALUES (?, ?)",
                &[SqlValue::Integer(user_id), SqlValue::Integer(from_user_id)],
            )?;
            // Auto-accept pending offers from this trusted person
            if let Some(mine) = self.own_library(user_id)? {
                self.connection().execute(
                    "UPDATE cw_library_book SET state = ?, at = ? \
                     WHERE library_id = ? AND by_user_id = ? AND state = ?",
                    &[
                        SqlValue::Text(STATE_ADDED.into()),
                        SqlValue::Text(now_ts()),
                        SqlValue::Integer(mine.id),
                        SqlValue::Integer(from_user_id),
                        SqlValue::Text(STATE_OFFERED.into()),
                    ],
                )?;
            }
        } else {
            self.connection().execute(
                "DELETE FROM cw_library_trust WHERE user_id = ? AND from_user_id = ?",
                &[SqlValue::Integer(user_id), SqlValue::Integer(from_user_id)],
            )?;
        }
        Ok(())
    }

    pub fn list_library_trusted(&self, user_id: i64) -> CwResult<Vec<(i64, String)>> {
        let rows = self.connection().query_rows(
            "SELECT u.id, u.name FROM cw_library_trust t JOIN user u ON u.id = t.from_user_id \
             WHERE t.user_id = ? ORDER BY lower(u.name) ASC",
            &[SqlValue::Integer(user_id)],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| (r[0].as_i64().unwrap_or(0), r[1].as_string().unwrap_or_default()))
            .collect())
    }

    fn trusted_owner_ids(&self, sender_id: i64) -> HashSet<i64> {
        self.connection()
            .query_rows(
                "SELECT user_id FROM cw_library_trust WHERE from_user_id = ?",
                &[SqlValue::Integer(sender_id)],
            )
            .unwrap_or_default()
            .into_iter()
            .map(|r| r[0].as_i64().unwrap_or(0))
            .collect()
    }

    pub fn library_hold_spec(&self, lib: &LibraryRow) -> CwResult<LibraryHoldSql> {
        let rows = self.connection().query_rows(
            "SELECT book_id, state FROM cw_library_book WHERE library_id = ?",
            &[SqlValue::Integer(lib.id)],
        )?;
        let mut added_ids = Vec::new();
        let mut blocked_ids = Vec::new();
        for r in rows {
            let bid = r[0].as_i64().unwrap_or(0);
            let st = r[1].as_string().unwrap_or_default();
            if st == STATE_ADDED {
                added_ids.push(bid);
            } else {
                blocked_ids.push(bid);
            }
        }
        Ok(LibraryHoldSql {
            starts_until: lib.starts_until,
            added_ids,
            blocked_ids,
        })
    }

    pub fn library_holds_book(&self, lib: &LibraryRow, book_id: i64) -> bool {
        let row = self
            .connection()
            .query_one(
                "SELECT state FROM cw_library_book WHERE library_id = ? AND book_id = ? LIMIT 1",
                &[SqlValue::Integer(lib.id), SqlValue::Integer(book_id)],
            )
            .ok()
            .flatten();
        match row.and_then(|r| r[0].as_string()) {
            Some(st) => st == STATE_ADDED,
            None => lib.starts_until > 0 && book_id <= lib.starts_until,
        }
    }

    fn user_names_map(&self) -> HashMap<i64, User> {
        self.list_users()
            .unwrap_or_default()
            .into_iter()
            .map(|u| (u.id, u))
            .collect()
    }

    pub fn library_display_name(&self, lib: &LibraryRow, users: &HashMap<i64, User>) -> String {
        match lib.owner_id {
            None => lib.name.clone(),
            Some(uid) => users
                .get(&uid)
                .map(|u| u.name.clone())
                .unwrap_or_else(|| format!("User #{uid}")),
        }
    }

    pub fn may_change_library(&self, user: &User, lib: &LibraryRow, users: &HashMap<i64, User>) -> bool {
        if user.is_anonymous() {
            return false;
        }
        if lib.owner_id == Some(user.id) {
            return true;
        }
        if user.is_child() {
            return false;
        }
        if user.is_admin() {
            return true;
        }
        match lib.owner_id {
            None => true, // any adult can edit shared libraries
            Some(uid) => users.get(&uid).map(|u| u.is_child()).unwrap_or(false),
        }
    }

    pub fn library_choices_for_user(&self, user: &User) -> Vec<LibraryInfo> {
        let all = self.list_all_libraries().unwrap_or_default();
        if all.is_empty() {
            return Vec::new();
        }
        let users = self.user_names_map();
        let allowed_set: HashSet<i64> = if user.is_child() {
            self.get_child_access(user.id).unwrap_or_default().into_iter().collect()
        } else {
            HashSet::new()
        };

        let mut list: Vec<(u8, String, LibraryInfo)> = Vec::new();
        for lib in all {
            let visible = if user.is_child() {
                lib.owner_id == Some(user.id) || (lib.owner_id.is_none() && allowed_set.contains(&lib.id))
            } else if user.is_anonymous() {
                lib.owner_id.is_none()
            } else {
                lib.owner_id.is_none()
                    || lib.owner_id == Some(user.id)
                    || !lib.is_private
                    || user.is_admin()
            };
            if !visible {
                continue;
            }
            let kind = match lib.owner_id {
                None => "shared",
                Some(uid) if uid == user.id => "own",
                Some(_) => "person",
            };
            let order = match kind {
                "own" => 0,
                "shared" => 1,
                _ => 2,
            };
            let name = self.library_display_name(&lib, &users);
            list.push((
                order,
                name.to_lowercase(),
                LibraryInfo {
                    id: lib.id,
                    name,
                    icon: lib.icon.clone(),
                    kind: kind.to_string(),
                    is_private: lib.is_private,
                    can_change: self.may_change_library(user, &lib, &users),
                    asks: None,
                },
            ));
        }
        list.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        list.into_iter().map(|x| x.2).collect()
    }

    pub fn library_targets_for_user(&self, user: &User) -> Vec<LibraryInfo> {
        if user.is_anonymous() {
            return Vec::new();
        }
        let all = self.list_all_libraries().unwrap_or_default();
        let users = self.user_names_map();
        let trusted = self.trusted_owner_ids(user.id);

        let mut list: Vec<(u8, String, LibraryInfo)> = Vec::new();
        for lib in all {
            if user.is_child() && lib.owner_id != Some(user.id) {
                continue;
            }
            let can_change = self.may_change_library(user, &lib, &users);
            let asks = !can_change && lib.owner_id.map(|oid| !trusted.contains(&oid)).unwrap_or(false);
            let kind = match lib.owner_id {
                None => "shared",
                Some(uid) if uid == user.id => "own",
                Some(_) => "person",
            };
            let order = match kind {
                "own" => 0,
                "shared" => 1,
                _ => 2,
            };
            let name = self.library_display_name(&lib, &users);
            list.push((
                order,
                name.to_lowercase(),
                LibraryInfo {
                    id: lib.id,
                    name,
                    icon: lib.icon.clone(),
                    kind: kind.to_string(),
                    is_private: lib.is_private,
                    can_change,
                    asks: Some(asks),
                },
            ));
        }
        list.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        list.into_iter().map(|x| x.2).collect()
    }

    /// Build the SQL visibility + active library filter for `user`.
    /// Returns `None` when there are no restrictions and no active library filter.
    pub fn library_filter_for_user(
        &self,
        user: &User,
        chosen_library_id: Option<i64>,
    ) -> Option<LibraryFilter> {
        let all = self.list_all_libraries().ok()?;
        if all.is_empty() && !user.is_child() {
            return None;
        }

        let mut lf = LibraryFilter::default();
        let mut has_constraint = false;

        if user.is_child() {
            let allowed_shared: HashSet<i64> = self
                .get_child_access(user.id)
                .unwrap_or_default()
                .into_iter()
                .collect();
            let mut allow_holds = Vec::new();
            for lib in &all {
                if lib.owner_id == Some(user.id)
                    || (lib.owner_id.is_none() && allowed_shared.contains(&lib.id))
                {
                    if let Ok(h) = self.library_hold_spec(lib) {
                        allow_holds.push(h);
                    }
                }
            }
            lf.allow_any = Some(allow_holds);
            has_constraint = true;
        } else if !user.is_admin() {
            let private_others: Vec<&LibraryRow> = all
                .iter()
                .filter(|l| l.is_private && l.owner_id != Some(user.id))
                .collect();
            if !private_others.is_empty() {
                for l in &private_others {
                    if let Ok(h) = self.library_hold_spec(l) {
                        lf.private_holds.push(h);
                    }
                }
                for l in &all {
                    if !(l.is_private && l.owner_id != Some(user.id)) {
                        if let Ok(h) = self.library_hold_spec(l) {
                            lf.public_holds.push(h);
                        }
                    }
                }
                if let Ok(Some(mine)) = self.own_library(user.id) {
                    let offered_rows = self
                        .connection()
                        .query_rows(
                            "SELECT book_id FROM cw_library_book WHERE library_id = ? AND state = ?",
                            &[SqlValue::Integer(mine.id), SqlValue::Text(STATE_OFFERED.into())],
                        )
                        .unwrap_or_default();
                    lf.own_offered_ids = offered_rows
                        .into_iter()
                        .map(|r| r[0].as_i64().unwrap_or(0))
                        .collect();
                }
                has_constraint = true;
            }
        }

        // Top-bar chosen library (only narrows list view; reject unauthorized IDs)
        if let Some(cid) = chosen_library_id {
            let choices: HashSet<i64> = self
                .library_choices_for_user(user)
                .into_iter()
                .map(|c| c.id)
                .collect();
            if choices.contains(&cid) {
                if let Some(lib) = all.iter().find(|l| l.id == cid) {
                    if let Ok(h) = self.library_hold_spec(lib) {
                        lf.chosen = Some(h);
                        has_constraint = true;
                    }
                }
            } else {
                lf.allow_any = Some(Vec::new());
                has_constraint = true;
            }
        }

        if has_constraint { Some(lf) } else { None }
    }

    pub fn book_libraries_for_user(&self, book_id: i64, user: &User) -> Vec<LibraryInfo> {
        let choices = self.library_choices_for_user(user);
        let mut out = Vec::new();
        for c in choices {
            if let Ok(Some(lib)) = self.get_library(c.id) {
                if self.library_holds_book(&lib, book_id) {
                    out.push(c);
                }
            }
        }
        out
    }

    /// Put `book_ids` into `library_ids` (or offer when owner requires approval).
    /// Returns `(added_lib_ids, offered_lib_ids)`.
    pub fn put_books_in_libraries(
        &self,
        user: &User,
        book_ids: &[i64],
        library_ids: &[i64],
    ) -> CwResult<(Vec<i64>, Vec<i64>)> {
        let targets: HashMap<i64, LibraryInfo> = self
            .library_targets_for_user(user)
            .into_iter()
            .map(|t| (t.id, t))
            .collect();
        let ts = now_ts();
        let mut added = Vec::new();
        let mut offered = Vec::new();
        for &lid in library_ids {
            let Some(info) = targets.get(&lid) else {
                continue;
            };
            let asks = info.asks.unwrap_or(false);
            let state = if asks { STATE_OFFERED } else { STATE_ADDED };
            if asks {
                offered.push(lid);
            } else {
                added.push(lid);
            }
            for &bid in book_ids {
                self.connection().execute(
                    "INSERT INTO cw_library_book (library_id, book_id, state, by_user_id, at) \
                     VALUES (?, ?, ?, ?, ?) \
                     ON CONFLICT(library_id, book_id) DO UPDATE SET \
                       state = excluded.state, by_user_id = excluded.by_user_id, at = excluded.at",
                    &[
                        SqlValue::Integer(lid),
                        SqlValue::Integer(bid),
                        SqlValue::Text(state.to_string()),
                        SqlValue::Integer(user.id),
                        SqlValue::Text(ts.clone()),
                    ],
                )?;
            }
        }
        Ok((added, offered))
    }

    pub fn remove_books_from_library(
        &self,
        user: &User,
        book_ids: &[i64],
        library_id: i64,
    ) -> CwResult<bool> {
        let Some(lib) = self.get_library(library_id)? else {
            return Ok(false);
        };
        let users = self.user_names_map();
        if !self.may_change_library(user, &lib, &users) {
            return Ok(false);
        }
        let ts = now_ts();
        for &bid in book_ids {
            self.connection().execute(
                "INSERT INTO cw_library_book (library_id, book_id, state, by_user_id, at) \
                 VALUES (?, ?, ?, ?, ?) \
                 ON CONFLICT(library_id, book_id) DO UPDATE SET \
                   state = excluded.state, by_user_id = excluded.by_user_id, at = excluded.at",
                &[
                    SqlValue::Integer(library_id),
                    SqlValue::Integer(bid),
                    SqlValue::Text(STATE_REMOVED.to_string()),
                    SqlValue::Integer(user.id),
                    SqlValue::Text(ts.clone()),
                ],
            )?;
        }
        Ok(true)
    }

    /// Record a freshly uploaded book for `user`.
    /// Returns `true` if held for adult approval (child account with `check_uploads`).
    pub fn record_user_upload(&self, user: &User, book_id: i64) -> CwResult<bool> {
        let ts = now_ts();
        if user.is_child() {
            let child_lib = self.ensure_personal_library(user.id, 0)?;
            let state = if user.check_uploads { STATE_OFFERED } else { STATE_ADDED };
            self.connection().execute(
                "INSERT INTO cw_library_book (library_id, book_id, state, by_user_id, at) \
                 VALUES (?, ?, ?, ?, ?) \
                 ON CONFLICT(library_id, book_id) DO UPDATE SET \
                   state = excluded.state, by_user_id = excluded.by_user_id, at = excluded.at",
                &[
                    SqlValue::Integer(child_lib.id),
                    SqlValue::Integer(book_id),
                    SqlValue::Text(state.to_string()),
                    SqlValue::Integer(user.id),
                    SqlValue::Text(ts),
                ],
            )?;
            return Ok(user.check_uploads);
        }
        if let Some(mine) = self.own_library(user.id)? {
            self.connection().execute(
                "INSERT OR REPLACE INTO cw_library_book (library_id, book_id, state, by_user_id, at) \
                 VALUES (?, ?, ?, ?, ?)",
                &[
                    SqlValue::Integer(mine.id),
                    SqlValue::Integer(book_id),
                    SqlValue::Text(STATE_ADDED.to_string()),
                    SqlValue::Integer(user.id),
                    SqlValue::Text(ts),
                ],
            )?;
        }
        Ok(false)
    }

    pub fn list_offers_for_user(&self, user_id: i64) -> CwResult<Vec<LibraryOfferRow>> {
        let Some(mine) = self.own_library(user_id)? else {
            return Ok(Vec::new());
        };
        let rows = self.connection().query_rows(
            "SELECT lb.library_id, lb.book_id, lb.state, lb.by_user_id, COALESCE(u.name, ''), COALESCE(lb.at, '') \
             FROM cw_library_book lb LEFT JOIN user u ON u.id = lb.by_user_id \
             WHERE lb.library_id = ? AND lb.state = ? ORDER BY lb.at DESC, lb.book_id DESC",
            &[SqlValue::Integer(mine.id), SqlValue::Text(STATE_OFFERED.into())],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| LibraryOfferRow {
                library_id: r[0].as_i64().unwrap_or(0),
                book_id: r[1].as_i64().unwrap_or(0),
                state: r[2].as_string().unwrap_or_default(),
                by_user_id: match &r[3] {
                    SqlValue::Integer(n) => Some(*n),
                    _ => None,
                },
                by_user_name: r[4].as_string().unwrap_or_default(),
                child_id: None,
                child_name: String::new(),
                at: r[5].as_string().unwrap_or_default(),
            })
            .collect())
    }

    pub fn answer_offers(&self, user_id: i64, book_ids: &[i64], accept: bool) -> CwResult<usize> {
        let Some(mine) = self.own_library(user_id)? else {
            return Ok(0);
        };
        let next_state = if accept { STATE_ADDED } else { STATE_DECLINED };
        let ts = now_ts();
        let mut count = 0usize;
        for &bid in book_ids {
            let changed = self.connection().execute(
                "UPDATE cw_library_book SET state = ?, at = ? \
                 WHERE library_id = ? AND book_id = ? AND state = ?",
                &[
                    SqlValue::Text(next_state.into()),
                    SqlValue::Text(ts.clone()),
                    SqlValue::Integer(mine.id),
                    SqlValue::Integer(bid),
                    SqlValue::Text(STATE_OFFERED.into()),
                ],
            )?;
            count += changed as usize;
        }
        Ok(count)
    }

    pub fn approver_child_ids(&self, user: &User) -> HashSet<i64> {
        if user.is_anonymous() || user.is_child() {
            return HashSet::new();
        }
        if user.is_admin() {
            return self
                .list_users()
                .unwrap_or_default()
                .into_iter()
                .filter(|u| u.is_child())
                .map(|u| u.id)
                .collect();
        }
        self.connection()
            .query_rows(
                "SELECT ca.child_id FROM cw_child_approver ca JOIN user u ON u.id = ca.child_id \
                 WHERE ca.user_id = ? AND COALESCE(u.is_child, 0) = 1",
                &[SqlValue::Integer(user.id)],
            )
            .unwrap_or_default()
            .into_iter()
            .map(|r| r[0].as_i64().unwrap_or(0))
            .collect()
    }

    pub fn list_child_uploads_for_user(&self, user: &User) -> CwResult<Vec<LibraryOfferRow>> {
        let children = self.approver_child_ids(user);
        if children.is_empty() {
            return Ok(Vec::new());
        }
        let rows = self.connection().query_rows(
            "SELECT lb.library_id, lb.book_id, lb.state, lb.by_user_id, l.owner_id, u.name, COALESCE(lb.at, '') \
             FROM cw_library_book lb \
             JOIN cw_library l ON l.id = lb.library_id \
             JOIN user u ON u.id = l.owner_id \
             WHERE COALESCE(u.is_child, 0) = 1 AND lb.state = ? \
             ORDER BY lb.at DESC, lb.book_id DESC",
            &[SqlValue::Text(STATE_OFFERED.into())],
        )?;
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                let child_id = r[4].as_i64().unwrap_or(0);
                if !children.contains(&child_id) {
                    return None;
                }
                Some(LibraryOfferRow {
                    library_id: r[0].as_i64().unwrap_or(0),
                    book_id: r[1].as_i64().unwrap_or(0),
                    state: r[2].as_string().unwrap_or_default(),
                    by_user_id: match &r[3] {
                        SqlValue::Integer(n) => Some(*n),
                        _ => None,
                    },
                    by_user_name: String::new(),
                    child_id: Some(child_id),
                    child_name: r[5].as_string().unwrap_or_default(),
                    at: r[6].as_string().unwrap_or_default(),
                })
            })
            .collect())
    }

    pub fn answer_child_uploads(
        &self,
        approver: &User,
        child_id: i64,
        book_ids: &[i64],
        accept: bool,
    ) -> CwResult<usize> {
        if !self.approver_child_ids(approver).contains(&child_id) {
            return Ok(0);
        }
        let Some(child_lib) = self.own_library(child_id)? else {
            return Ok(0);
        };
        let next_state = if accept { STATE_ADDED } else { STATE_DECLINED };
        let ts = now_ts();
        let mut count = 0usize;
        for &bid in book_ids {
            let changed = self.connection().execute(
                "UPDATE cw_library_book SET state = ?, by_user_id = ?, at = ? \
                 WHERE library_id = ? AND book_id = ? AND state = ?",
                &[
                    SqlValue::Text(next_state.into()),
                    SqlValue::Integer(approver.id),
                    SqlValue::Text(ts.clone()),
                    SqlValue::Integer(child_lib.id),
                    SqlValue::Integer(bid),
                    SqlValue::Text(STATE_OFFERED.into()),
                ],
            )?;
            count += changed as usize;
        }
        Ok(count)
    }

    pub fn list_my_child_uploads(&self, child_id: i64) -> CwResult<Vec<LibraryOfferRow>> {
        let Some(mine) = self.own_library(child_id)? else {
            return Ok(Vec::new());
        };
        let rows = self.connection().query_rows(
            "SELECT lb.library_id, lb.book_id, lb.state, lb.by_user_id, COALESCE(u.name, ''), COALESCE(lb.at, '') \
             FROM cw_library_book lb LEFT JOIN user u ON u.id = lb.by_user_id \
             WHERE lb.library_id = ? AND lb.state IN (?, ?) ORDER BY lb.at DESC, lb.book_id DESC LIMIT 30",
            &[
                SqlValue::Integer(mine.id),
                SqlValue::Text(STATE_OFFERED.into()),
                SqlValue::Text(STATE_DECLINED.into()),
            ],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| LibraryOfferRow {
                library_id: r[0].as_i64().unwrap_or(0),
                book_id: r[1].as_i64().unwrap_or(0),
                state: r[2].as_string().unwrap_or_default(),
                by_user_id: match &r[3] {
                    SqlValue::Integer(n) => Some(*n),
                    _ => None,
                },
                by_user_name: r[4].as_string().unwrap_or_default(),
                child_id: Some(child_id),
                child_name: String::new(),
                at: r[5].as_string().unwrap_or_default(),
            })
            .collect())
    }

    pub fn delete_library_book_refs(&self, book_id: i64) {
        let _ = self.connection().execute(
            "DELETE FROM cw_library_book WHERE book_id = ?",
            &[SqlValue::Integer(book_id)],
        );
    }

    pub fn forget_user_libraries(&self, user_id: i64) {
        if let Ok(Some(lib)) = self.own_library(user_id) {
            let _ = self.delete_library(lib.id);
        }
        let _ = self.connection().execute(
            "DELETE FROM cw_library_access WHERE user_id = ?",
            &[SqlValue::Integer(user_id)],
        );
        let _ = self.connection().execute(
            "DELETE FROM cw_library_trust WHERE user_id = ? OR from_user_id = ?",
            &[SqlValue::Integer(user_id), SqlValue::Integer(user_id)],
        );
        let _ = self.connection().execute(
            "DELETE FROM cw_child_approver WHERE child_id = ? OR user_id = ?",
            &[SqlValue::Integer(user_id), SqlValue::Integer(user_id)],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_personal_shared_and_child_libraries_lifecycle() {
        let tmp = NamedTempFile::new().unwrap();
        let db = AppDb::open(tmp.path()).unwrap();
        db.ensure_default_users("hash").unwrap();
        let admin = db.find_user_by_name("admin").unwrap().unwrap();
        let alice_id = db.create_user("alice", "a@x.com", "hash", 0, "en", "all", 1).unwrap();
        let bob_id = db.create_user("bob", "b@x.com", "hash", 0, "en", "all", 1).unwrap();
        let kid_id = db.create_user("kid", "k@x.com", "hash", 0, "en", "all", 1).unwrap();

        db.set_libraries_personal_enabled(true, 100).unwrap();
        db.set_user_child(kid_id, true, true, 100).unwrap();
        db.set_child_approvers(kid_id, &[alice_id]).unwrap();

        let kids_shared = db.create_shared_library("Kids", "🧸").unwrap();
        db.set_child_access(kid_id, &[kids_shared.id]).unwrap();

        let alice = db.find_user_by_id(alice_id).unwrap().unwrap();
        let bob = db.find_user_by_id(bob_id).unwrap().unwrap();
        let kid = db.find_user_by_id(kid_id).unwrap().unwrap();

        // Alice marks her library private and adds book 200 exclusively
        let alice_lib = db.own_library(alice_id).unwrap().unwrap();
        assert_eq!(alice_lib.starts_until, 100);
        assert!(db.set_library_private(alice_id, true).unwrap());
        let (added, _) = db.put_books_in_libraries(&alice, &[200], &[alice_lib.id]).unwrap();
        assert_eq!(added, vec![alice_lib.id]);

        // Bob cannot see Alice's private library in choices, and gets a private exclusion filter
        let bob_choices = db.library_choices_for_user(&bob);
        assert!(!bob_choices.iter().any(|c| c.id == alice_lib.id));
        let bob_filter = db.library_filter_for_user(&bob, None).unwrap();
        assert_eq!(bob_filter.private_holds.len(), 1);

        // Bob offers book 201 to Alice (asks = true) -> Alice accepts
        let (a2, o2) = db.put_books_in_libraries(&bob, &[201], &[alice_lib.id]).unwrap();
        assert!(a2.is_empty());
        assert_eq!(o2, vec![alice_lib.id]);
        assert_eq!(db.list_offers_for_user(alice_id).unwrap().len(), 1);
        assert_eq!(db.answer_offers(alice_id, &[201], true).unwrap(), 1);
        assert!(db.library_holds_book(&alice_lib, 201));

        // Kid starts empty, sees only own + Kids shared library
        let kid_lib = db.own_library(kid_id).unwrap().unwrap();
        assert_eq!(kid_lib.starts_until, 0);
        let kid_choices = db.library_choices_for_user(&kid);
        assert_eq!(kid_choices.len(), 2);

        // Kid uploads book 300 -> held for approval until Alice (approver) accepts
        assert!(db.record_user_upload(&kid, 300).unwrap());
        assert!(!db.library_holds_book(&kid_lib, 300));
        assert_eq!(db.list_child_uploads_for_user(&bob).unwrap().len(), 0);
        assert_eq!(db.list_child_uploads_for_user(&alice).unwrap().len(), 1);
        assert_eq!(db.list_child_uploads_for_user(&admin).unwrap().len(), 1);
        assert_eq!(db.answer_child_uploads(&alice, kid_id, &[300], true).unwrap(), 1);
        assert!(db.library_holds_book(&kid_lib, 300));

        // Unauthorized chosen_library_id returns empty allow_any (never leaks or widens silently)
        let bob_bad = db.library_filter_for_user(&bob, Some(alice_lib.id)).unwrap();
        assert_eq!(bob_bad.allow_any.as_ref().map(|v| v.len()), Some(0));

        let other_shared = db.create_shared_library("Adults Only", "🔒").unwrap();
        let kid_bad = db.library_filter_for_user(&kid, Some(other_shared.id)).unwrap();
        assert_eq!(kid_bad.allow_any.as_ref().map(|v| v.len()), Some(0));

        // Admin has full access when searching across all libraries, and can target any library
        assert!(db.library_filter_for_user(&admin, None).is_none());
        assert!(db.library_filter_for_user(&admin, Some(alice_lib.id)).unwrap().chosen.is_some());
    }
}
