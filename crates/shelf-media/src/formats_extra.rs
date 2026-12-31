use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::Command;

use regex::Regex;
use zip::ZipArchive;

use crate::BookMeta;

/// Parse DOCX metadata from `docProps/core.xml` inside the ZIP container.
pub fn parse_docx(path: &Path) -> Option<BookMeta> {
    let file = File::open(path).ok()?;
    let mut zip = ZipArchive::new(file).ok()?;
    let mut entry = zip.by_name("docProps/core.xml").ok()?;
    let mut xml = String::new();
    entry.read_to_string(&mut xml).ok()?;

    let mut meta = BookMeta::default();
    if let Some(t) = xml_tag(&xml, "dc:title") {
        meta.title = t;
    }
    if let Some(a) = xml_tag(&xml, "dc:creator") {
        meta.authors.push(a);
    }
    if let Some(d) = xml_tag(&xml, "dc:description") {
        meta.description = d;
    }
    if let Some(kw) = xml_tag(&xml, "cp:keywords") {
        for tag in kw.split([',', ';']) {
            let clean = tag.trim();
            if !clean.is_empty() {
                meta.tags.push(clean.to_string());
            }
        }
    }
    if let Some(dt) = xml_tag(&xml, "dcterms:created") {
        meta.pubdate = Some(dt);
    }
    Some(meta)
}

/// Parse RTF `\info` metadata (`\title`, `\author`, `\subject`, `\keywords`).
pub fn parse_rtf(path: &Path) -> Option<BookMeta> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(65_536)]);
    if !text.trim_start().starts_with("{\\rtf") {
        return None;
    }
    let mut meta = BookMeta::default();
    if let Some(t) = rtf_field(&text, "title") {
        meta.title = t;
    }
    if let Some(a) = rtf_field(&text, "author") {
        meta.authors.push(a);
    }
    if let Some(s) = rtf_field(&text, "subject") {
        meta.description = s;
    }
    if let Some(k) = rtf_field(&text, "keywords") {
        for tag in k.split([',', ';']) {
            let clean = tag.trim();
            if !clean.is_empty() {
                meta.tags.push(clean.to_string());
            }
        }
    }
    Some(meta)
}

fn rtf_field(text: &str, name: &str) -> Option<String> {
    let re = Regex::new(&format!(r"\{{\\{name}\s+([^}}]+)\}}")).ok()?;
    re.captures(text)
        .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
        .filter(|s| !s.is_empty())
}

/// Parse MP4/M4A/M4B iTunes metadata atoms (`©nam`, `©ART`, `©gen`, `©day`, `covr`).
pub fn parse_m4a(path: &Path) -> Option<BookMeta> {
    let data = std::fs::read(path).ok()?;
    let mut meta = BookMeta::default();
    if let Some(s) = find_mp4_text_atom(&data, b"\xa9nam") {
        meta.title = s;
    }
    if let Some(s) = find_mp4_text_atom(&data, b"\xa9ART") {
        meta.authors.push(s);
    }
    if let Some(s) = find_mp4_text_atom(&data, b"\xa9gen") {
        meta.tags.push(s);
    }
    if let Some(s) = find_mp4_text_atom(&data, b"\xa9day") {
        meta.pubdate = Some(s);
    }
    if let Some(s) = find_mp4_text_atom(&data, b"desc") {
        meta.description = s;
    }
    if let Some(cov) = find_mp4_data_atom(&data, b"covr") {
        meta.cover = Some(cov);
    }
    Some(meta)
}

fn find_mp4_data_atom(data: &[u8], tag: &[u8; 4]) -> Option<Vec<u8>> {
    let pos = data.windows(4).position(|w| w == tag)?;
    if pos + 16 > data.len() {
        return None;
    }
    // Look for nested "data" atom within the next 16 bytes
    let search_end = (pos + 32).min(data.len());
    let drel = data[pos + 4..search_end].windows(4).position(|w| w == b"data")?;
    let dpos = pos + 4 + drel;
    if dpos < 4 || dpos + 12 > data.len() {
        return None;
    }
    let size = u32::from_be_bytes([data[dpos - 4], data[dpos - 3], data[dpos - 2], data[dpos - 1]]) as usize;
    if size <= 16 {
        return None;
    }
    let start = dpos + 12;
    let end = (dpos - 4 + size).min(data.len());
    if start < end {
        Some(data[start..end].to_vec())
    } else {
        None
    }
}

fn find_mp4_text_atom(data: &[u8], tag: &[u8; 4]) -> Option<String> {
    let bytes = find_mp4_data_atom(data, tag)?;
    let s = String::from_utf8_lossy(&bytes).trim_matches('\0').trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

/// Parse FLAC `VORBIS_COMMENT` metadata block (block type 4).
pub fn parse_flac(path: &Path) -> Option<BookMeta> {
    let data = std::fs::read(path).ok()?;
    if data.len() < 4 || &data[0..4] != b"fLaC" {
        return None;
    }
    let mut cursor = 4usize;
    let mut meta = BookMeta::default();
    while cursor + 4 <= data.len() {
        let header = data[cursor];
        let is_last = (header & 0x80) != 0;
        let block_type = header & 0x7F;
        let len = ((data[cursor + 1] as usize) << 16)
            | ((data[cursor + 2] as usize) << 8)
            | (data[cursor + 3] as usize);
        cursor += 4;
        if cursor + len > data.len() {
            break;
        }
        if block_type == 4 {
            parse_vorbis_comments(&data[cursor..cursor + len], &mut meta);
        }
        cursor += len;
        if is_last {
            break;
        }
    }
    Some(meta)
}

/// Parse OGG Vorbis comment header packet (`\x03vorbis`).
pub fn parse_ogg(path: &Path) -> Option<BookMeta> {
    let data = std::fs::read(path).ok()?;
    if data.len() < 16 || &data[0..4] != b"OggS" {
        return None;
    }
    let mut meta = BookMeta::default();
    if let Some(pos) = data.windows(7).position(|w| w == b"\x03vorbis") {
        let start = pos + 7;
        let end = (start + 64 * 1024).min(data.len());
        parse_vorbis_comments(&data[start..end], &mut meta);
    }
    Some(meta)
}

fn parse_vorbis_comments(buf: &[u8], meta: &mut BookMeta) {
    if buf.len() < 8 {
        return;
    }
    let vendor_len = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let mut pos = 4 + vendor_len;
    if pos + 4 > buf.len() {
        return;
    }
    let count = u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
    pos += 4;
    for _ in 0..count.min(256) {
        if pos + 4 > buf.len() {
            break;
        }
        let len = u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
        pos += 4;
        if pos + len > buf.len() {
            break;
        }
        let kv = String::from_utf8_lossy(&buf[pos..pos + len]);
        pos += len;
        if let Some((k, v)) = kv.split_once('=') {
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            match k.trim().to_ascii_uppercase().as_str() {
                "TITLE" => meta.title = val.to_string(),
                "ARTIST" | "ALBUMARTIST" | "AUTHOR" => {
                    if !meta.authors.iter().any(|x| x == val) {
                        meta.authors.push(val.to_string());
                    }
                }
                "GENRE" => meta.tags.push(val.to_string()),
                "DATE" | "YEAR" => meta.pubdate = Some(val.to_string()),
                "DESCRIPTION" | "COMMENT" => meta.description = val.to_string(),
                _ => {}
            }
        }
    }
}

/// Validate DJVU magic header (`AT&TFORM`).
pub fn parse_djvu(path: &Path) -> Option<BookMeta> {
    let mut f = File::open(path).ok()?;
    let mut magic = [0u8; 8];
    f.read_exact(&mut magic).ok()?;
    if &magic != b"AT&TFORM" {
        return None;
    }
    Some(BookMeta::default())
}

/// Extract first image cover from a `.cb7` (7-Zip) comic archive using system `7z` CLI if available.
pub fn parse_cb7(path: &Path) -> Option<BookMeta> {
    let mut meta = BookMeta::default();
    let list_out = Command::new("7z").args(["l", "-slt"]).arg(path).output().ok()?;
    if !list_out.status.success() {
        return Some(meta);
    }
    let listing = String::from_utf8_lossy(&list_out.stdout);
    let mut images: Vec<String> = listing
        .lines()
        .filter_map(|l| l.strip_prefix("Path = "))
        .filter(|n| {
            let lower = n.to_ascii_lowercase();
            ["jpg", "jpeg", "png", "webp", "gif"]
                .iter()
                .any(|ext| lower.ends_with(&format!(".{ext}")))
        })
        .map(String::from)
        .collect();
    images.sort();
    if let Some(first) = images.first() {
        if let Ok(out) = Command::new("7z").args(["e", "-so"]).arg(path).arg(first).output() {
            if out.status.success() && !out.stdout.is_empty() {
                meta.cover = Some(out.stdout);
            }
        }
    }
    Some(meta)
}

fn xml_tag(xml: &str, tag: &str) -> Option<String> {
    let re = Regex::new(&format!(r"(?is)<{tag}[^>]*>(.*?)</{tag}>")).ok()?;
    re.captures(xml)
        .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::write::SimpleFileOptions;

    #[test]
    fn test_parse_docx_metadata() {
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut w = zip::ZipWriter::new(tmp.reopen().unwrap());
            w.start_file("docProps/core.xml", SimpleFileOptions::default()).unwrap();
            w.write_all(br#"<cp:coreProperties><dc:title>Rust Handbook</dc:title><dc:creator>Ferris</dc:creator><cp:keywords>rust, systems</cp:keywords></cp:coreProperties>"#).unwrap();
            w.finish().unwrap();
        }
        let m = parse_docx(tmp.path()).unwrap();
        assert_eq!(m.title, "Rust Handbook");
        assert_eq!(m.authors, vec!["Ferris"]);
        assert_eq!(m.tags, vec!["rust", "systems"]);
    }

    #[test]
    fn test_parse_rtf_metadata() {
        let tmp = NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), br"{\rtf1{\info{\title Snow Crash}{\author Neal Stephenson}}hello}").unwrap();
        let m = parse_rtf(tmp.path()).unwrap();
        assert_eq!(m.title, "Snow Crash");
        assert_eq!(m.authors, vec!["Neal Stephenson"]);
    }

    #[test]
    fn test_parse_flac_vorbis_comment() {
        let mut vc = Vec::new();
        let vendor = b"test";
        vc.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        vc.extend_from_slice(vendor);
        let comments = ["TITLE=The Martian", "ARTIST=Andy Weir", "GENRE=Sci-Fi"];
        vc.extend_from_slice(&(comments.len() as u32).to_le_bytes());
        for c in comments {
            vc.extend_from_slice(&(c.len() as u32).to_le_bytes());
            vc.extend_from_slice(c.as_bytes());
        }
        let mut flac = b"fLaC".to_vec();
        flac.push(0x84); // last block + type 4 (VORBIS_COMMENT)
        let l = vc.len();
        flac.extend_from_slice(&[((l >> 16) & 0xff) as u8, ((l >> 8) & 0xff) as u8, (l & 0xff) as u8]);
        flac.extend_from_slice(&vc);

        let tmp = NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), &flac).unwrap();
        let m = parse_flac(tmp.path()).unwrap();
        assert_eq!(m.title, "The Martian");
        assert_eq!(m.authors, vec!["Andy Weir"]);
        assert_eq!(m.tags, vec!["Sci-Fi"]);
    }

    #[test]
    fn test_parse_djvu_magic() {
        let tmp = NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"AT&TFORM\x00\x00\x00\x10DJVM").unwrap();
        assert!(parse_djvu(tmp.path()).is_some());
    }
}
