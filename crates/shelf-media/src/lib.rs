pub mod audio;
pub mod clean_html;
pub mod comic;
pub mod converter;
pub mod dict;
pub mod embed;
pub mod epub;
pub mod fb2;
pub mod formats_extra;
pub mod kfx;
pub mod mobi;
pub mod pdf;
pub mod text_extract;
pub mod thumbnail;
pub mod uploader;

pub use embed::{embed_metadata_native, EmbedMetadata, EmbedOutcome};

use std::collections::HashMap;
use serde::{Deserialize, Serialize};

/// Extracted ebook metadata mirroring `cps/constants.py:BookMeta`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BookMeta {
    pub title: String,
    pub authors: Vec<String>,
    pub description: String,
    pub tags: Vec<String>,
    pub series: Option<String>,
    pub series_index: f64,
    pub languages: Vec<String>,
    pub publisher: Option<String>,
    pub pubdate: Option<String>,
    pub isbn: Option<String>,
    pub identifiers: HashMap<String, String>,
    pub rights: Option<String>,
    pub source: Option<String>,
    pub cover: Option<Vec<u8>>,
    pub extension: String,
}

/// Normalize a potential ISBN-10 / ISBN-13 string (strips `urn:isbn:`, `ISBN:`, hyphens, spaces).
pub fn normalize_isbn(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    let stripped = lower
        .strip_prefix("urn:isbn:")
        .or_else(|| lower.strip_prefix("isbn:"))
        .unwrap_or(&lower)
        .trim();
    let compact: String = stripped
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '-')
        .collect();
    let is_isbn10 = compact.len() == 10
        && compact[..9].chars().all(|c| c.is_ascii_digit())
        && (compact.as_bytes()[9].is_ascii_digit() || compact.as_bytes()[9].eq_ignore_ascii_case(&b'x'));
    let is_isbn13 = compact.len() == 13 && compact.chars().all(|c| c.is_ascii_digit());
    if is_isbn10 || is_isbn13 {
        Some(compact.to_ascii_uppercase())
    } else {
        None
    }
}

/// Record an identifier into `meta.identifiers` (and `meta.isbn` when it is a valid ISBN).
pub fn record_identifier(meta: &mut BookMeta, raw_value: &str, scheme_hint: Option<&str>) {
    let val = raw_value.trim();
    if val.is_empty() {
        return;
    }
    let hint = scheme_hint.unwrap_or("").trim().to_ascii_lowercase();
    let lower = val.to_ascii_lowercase();
    if hint == "isbn" || lower.starts_with("urn:isbn:") || lower.starts_with("isbn:") || normalize_isbn(val).is_some() {
        if let Some(isbn) = normalize_isbn(val) {
            // Prefer ISBN-13 over ISBN-10 if both appear
            let replace = match meta.isbn.as_deref() {
                None => true,
                Some(prev) => isbn.len() > prev.len(),
            };
            if replace {
                meta.isbn = Some(isbn.clone());
                meta.identifiers.insert("isbn".to_string(), isbn);
            }
            return;
        }
    }
    if let Some(rest) = lower.strip_prefix("urn:uuid:") {
        if !rest.is_empty() {
            meta.identifiers.entry("uuid".to_string()).or_insert_with(|| val[9..].trim().to_string());
        }
        return;
    }
    if !hint.is_empty() {
        let key = match hint.as_str() {
            "mobi-asin" => "asin",
            other => other,
        };
        meta.identifiers.entry(key.to_string()).or_insert_with(|| val.to_string());
    } else if let Some((k, v)) = val.split_once(':') {
        let kl = k.trim().to_ascii_lowercase();
        let vt = v.trim();
        if !kl.is_empty() && !vt.is_empty() && kl.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') && kl != "http" && kl != "https" && kl != "urn" {
            let key = if kl == "mobi-asin" { "asin" } else { kl.as_str() };
            meta.identifiers.entry(key.to_string()).or_insert_with(|| vt.to_string());
        }
    }
}

/// Dispatch metadata extraction by file extension.
pub fn extract_metadata(path: &std::path::Path, extension: &str) -> BookMeta {
    let ext = extension.trim_start_matches('.').to_ascii_lowercase();
    let mut meta = match ext.as_str() {
        "epub" | "kepub" => epub::parse_epub(path).unwrap_or_default(),
        "mobi" | "azw" | "azw3" | "prc" => mobi::parse_mobi(path).unwrap_or_default(),
        "kfx" => kfx::parse_kfx(path).unwrap_or_default(),
        "pdf" => pdf::parse_pdf(path).unwrap_or_default(),
        "mp3" => audio::parse_mp3(path).unwrap_or_default(),
        "m4a" | "m4b" => formats_extra::parse_m4a(path).unwrap_or_default(),
        "ogg" | "opus" => formats_extra::parse_ogg(path).unwrap_or_default(),
        "flac" => formats_extra::parse_flac(path).unwrap_or_default(),
        "docx" => formats_extra::parse_docx(path).unwrap_or_default(),
        "rtf" => formats_extra::parse_rtf(path).unwrap_or_default(),
        "djvu" | "djv" => formats_extra::parse_djvu(path).unwrap_or_default(),
        "cb7" => formats_extra::parse_cb7(path).unwrap_or_default(),
        "fb2" => fb2::parse_fb2(path).unwrap_or_default(),
        "cbz" | "cbt" => comic::parse_comic(path, &ext).unwrap_or_default(),
        _ => BookMeta::default(),
    };
    if meta.title.trim().is_empty() {
        meta.title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_string();
    }
    if meta.authors.is_empty() {
        meta.authors.push("Unknown".into());
    }
    if meta.series_index <= 0.0 {
        meta.series_index = 1.0;
    }
    meta.extension = ext;
    meta
}
