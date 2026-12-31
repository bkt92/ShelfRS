use std::fs;
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use regex::Regex;

use crate::BookMeta;

/// Parse FictionBook2 (`.fb2`) metadata and optional embedded base64 cover.
/// Mirrors `cps/fb2.py`.
pub fn parse_fb2(path: &Path) -> Option<BookMeta> {
    let xml = fs::read_to_string(path).ok()?;
    let mut meta = BookMeta::default();

    let title_re = Regex::new(r"(?is)<book-title[^>]*>(.*?)</book-title>").ok()?;
    if let Some(c) = title_re.captures(&xml) {
        meta.title = c[1].trim().to_string();
    }

    let author_re = Regex::new(r"(?is)<author[^>]*>(.*?)</author>").ok()?;
    let first_re = Regex::new(r"(?is)<first-name[^>]*>(.*?)</first-name>").ok()?;
    let last_re = Regex::new(r"(?is)<last-name[^>]*>(.*?)</last-name>").ok()?;
    for c in author_re.captures_iter(&xml) {
        let block = &c[1];
        let first = first_re
            .captures(block)
            .and_then(|m| m.get(1).map(|x| x.as_str().trim()))
            .unwrap_or("");
        let last = last_re
            .captures(block)
            .and_then(|m| m.get(1).map(|x| x.as_str().trim()))
            .unwrap_or("");
        let full = format!("{first} {last}").trim().to_string();
        if !full.is_empty() {
            meta.authors.push(full);
        }
    }

    let genre_re = Regex::new(r"(?is)<genre[^>]*>(.*?)</genre>").ok()?;
    for c in genre_re.captures_iter(&xml) {
        let g = c[1].trim();
        if !g.is_empty() {
            meta.tags.push(g.to_string());
        }
    }

    let lang_re = Regex::new(r"(?is)<lang[^>]*>(.*?)</lang>").ok()?;
    if let Some(c) = lang_re.captures(&xml) {
        meta.languages.push(c[1].trim().to_string());
    }

    let bin_re = Regex::new(r"(?is)<binary[^>]*>(.*?)</binary>").ok()?;
    if let Some(c) = bin_re.captures(&xml) {
        let compact: String = c[1].chars().filter(|ch| !ch.is_whitespace()).collect();
        if let Ok(bytes) = STANDARD.decode(compact) {
            meta.cover = Some(bytes);
        }
    }

    Some(meta)
}
