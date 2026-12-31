use std::path::Path;

use crate::BookMeta;

/// Parse Kindle KFX (`.kfx`) metadata and cover using the built-in `boko` crate.
pub fn parse_kfx(path: &Path) -> Option<BookMeta> {
    let book = boko::Book::open_format(path, boko::Format::Kfx).ok()?;
    let m = book.metadata();
    let mut meta = BookMeta::default();

    meta.title = m.title.trim().to_string();
    meta.authors = m
        .authors
        .iter()
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect();
    if let Some(desc) = m.description.as_deref() {
        meta.description = crate::clean_html::clean_html(desc);
    }
    meta.tags = m
        .subjects
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if let Some(ref coll) = m.collection {
        let name = coll.name.trim();
        if !name.is_empty() {
            meta.series = Some(name.to_string());
            if let Some(pos) = coll.position {
                if pos > 0.0 {
                    meta.series_index = pos;
                }
            }
        }
    }
    let lang = m.language.trim();
    if !lang.is_empty() {
        meta.languages.push(lang.to_string());
    }
    meta.publisher = m
        .publisher
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    meta.pubdate = m
        .date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    meta.rights = m
        .rights
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let ident = m.identifier.trim();
    if !ident.is_empty() {
        crate::record_identifier(&mut meta, ident, None);
    }

    if let Some(ref cover_path) = m.cover_image {
        if let Ok(bytes) = book.load_asset(cover_path) {
            if !bytes.is_empty() {
                meta.cover = Some(bytes);
            }
        }
    }

    Some(meta)
}
