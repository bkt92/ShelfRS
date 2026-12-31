//! Pure-Rust metadata embedding (no `calibredb` binary required) for:
//! - EPUB / KEPUB (rewrites OPF `<metadata>` and cover image atomically; `mimetype` stored first)
//! - PDF (lossless incremental update appending UTF-16BE `/Info` dictionary + `xref` + `trailer`)
//! - MP3 (ID3v2.3 writer with UTF-16LE frames + `APIC` cover art)
//! - FLAC (`VORBIS_COMMENT` + `PICTURE` metadata block writer)
//!
//! Other formats (e.g. MOBI/AZW/AZW3/M4A/M4B/OGG/OPUS) return `EmbedOutcome::Unsupported` so
//! callers can seamlessly fall back to `calibredb embed_metadata` when available.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use shelf_core::{CwError, CwResult};

#[derive(Debug, Clone, Default)]
pub struct EmbedMetadata {
    pub title: String,
    pub authors: Vec<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub series: Option<String>,
    pub series_index: f64,
    pub languages: Vec<String>,
    pub pubdate: Option<String>,
    pub isbn: Option<String>,
    pub identifiers: HashMap<String, String>,
    pub rights: Option<String>,
    pub source: Option<String>,
    pub cover: Option<Vec<u8>>,
    pub cover_mime: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedOutcome {
    Embedded { method: &'static str },
    Unsupported,
}

/// Attempt to embed metadata into an ebook or audiobook natively in pure Rust.
pub fn embed_metadata_native(
    path: &Path,
    extension: &str,
    meta: &EmbedMetadata,
) -> CwResult<EmbedOutcome> {
    let ext = extension.trim_start_matches('.').to_ascii_lowercase();
    match ext.as_str() {
        "epub" | "kepub" => {
            embed_epub_metadata(path, meta)?;
            Ok(EmbedOutcome::Embedded { method: "rust-epub" })
        }
        "pdf" => {
            embed_pdf_metadata(path, meta)?;
            Ok(EmbedOutcome::Embedded { method: "rust-pdf" })
        }
        "mp3" => {
            embed_mp3_metadata(path, meta)?;
            Ok(EmbedOutcome::Embedded { method: "rust-id3v2" })
        }
        "flac" => {
            embed_flac_metadata(path, meta)?;
            Ok(EmbedOutcome::Embedded { method: "rust-flac" })
        }
        _ => Ok(EmbedOutcome::Unsupported),
    }
}

fn temp_sibling(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("book");
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    path.with_file_name(format!(".{name}.{pid}.{nanos}.tmp"))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> CwResult<()> {
    let tmp = temp_sibling(path);
    {
        let mut f = File::create(&tmp)
            .map_err(|e| CwError::Internal(format!("Create temp file failed: {e}")))?;
        f.write_all(bytes)
            .map_err(|e| CwError::Internal(format!("Write temp file failed: {e}")))?;
        let _ = f.sync_all();
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        CwError::Internal(format!("Replace file failed: {e}"))
    })
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn detect_image_mime(bytes: &[u8], hint: Option<&str>) -> (&'static str, &'static str) {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return ("image/png", "png");
    }
    if bytes.starts_with(b"GIF8") {
        return ("image/gif", "gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return ("image/webp", "webp");
    }
    if let Some(h) = hint {
        let hl = h.to_ascii_lowercase();
        if hl.contains("png") {
            return ("image/png", "png");
        }
        if hl.contains("webp") {
            return ("image/webp", "webp");
        }
        if hl.contains("gif") {
            return ("image/gif", "gif");
        }
    }
    ("image/jpeg", "jpg")
}

// ============================================================================
// EPUB / KEPUB writer (pure Rust via `zip`)
// ============================================================================

pub fn embed_epub_metadata(path: &Path, meta: &EmbedMetadata) -> CwResult<()> {
    let src_file = File::open(path)
        .map_err(|e| CwError::Internal(format!("Open EPUB failed: {e}")))?;
    let mut archive = ZipArchive::new(src_file)
        .map_err(|e| CwError::Internal(format!("Read EPUB ZIP failed: {e}")))?;

    let container_xml = read_zip_string(&mut archive, "META-INF/container.xml")
        .ok_or_else(|| CwError::Internal("EPUB missing META-INF/container.xml".into()))?;
    let opf_path = Regex::new(r#"(?i)full-path\s*=\s*["']([^"']+)["']"#)
        .unwrap()
        .captures(&container_xml)
        .and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
        .ok_or_else(|| CwError::Internal("EPUB container.xml missing full-path".into()))?;
    let opf_dir = opf_path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let orig_opf = read_zip_string(&mut archive, &opf_path)
        .ok_or_else(|| CwError::Internal(format!("EPUB missing OPF '{opf_path}'")))?;

    let (updated_opf, cover_replacement) = update_epub_opf(&orig_opf, opf_dir, meta)?;

    // Write to a sibling temp file, keeping `mimetype` FIRST and STORED (EPUB spec).
    let tmp = temp_sibling(path);
    {
        let out_file = File::create(&tmp)
            .map_err(|e| CwError::Internal(format!("Create temp EPUB failed: {e}")))?;
        let mut writer = ZipWriter::new(out_file);

        let mut mimetype_written = false;
        if let Ok(mut mt) = archive.by_name("mimetype") {
            let mut buf = Vec::new();
            let _ = mt.read_to_end(&mut buf);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            writer
                .start_file("mimetype", opts)
                .map_err(|e| CwError::Internal(e.to_string()))?;
            writer
                .write_all(&buf)
                .map_err(|e| CwError::Internal(e.to_string()))?;
            mimetype_written = true;
        }
        if !mimetype_written {
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            writer
                .start_file("mimetype", opts)
                .map_err(|e| CwError::Internal(e.to_string()))?;
            writer
                .write_all(b"application/epub+zip")
                .map_err(|e| CwError::Internal(e.to_string()))?;
        }

        let replace_cover_zip_path = cover_replacement.as_ref().map(|(zp, _, _)| zp.as_str());
        let mut cover_written = false;

        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| CwError::Internal(e.to_string()))?;
            let name = entry.name().to_string();
            if name == "mimetype" || entry.is_dir() {
                continue;
            }
            if name == opf_path {
                let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
                writer
                    .start_file(&name, opts)
                    .map_err(|e| CwError::Internal(e.to_string()))?;
                writer
                    .write_all(updated_opf.as_bytes())
                    .map_err(|e| CwError::Internal(e.to_string()))?;
                continue;
            }
            if let Some(target_zp) = replace_cover_zip_path {
                if name == target_zp {
                    if let Some((_, bytes, _)) = &cover_replacement {
                        let opts = SimpleFileOptions::default()
                            .compression_method(CompressionMethod::Stored);
                        writer
                            .start_file(&name, opts)
                            .map_err(|e| CwError::Internal(e.to_string()))?;
                        writer
                            .write_all(bytes)
                            .map_err(|e| CwError::Internal(e.to_string()))?;
                        cover_written = true;
                    }
                    continue;
                }
            }
            let mut buf = Vec::new();
            entry
                .read_to_end(&mut buf)
                .map_err(|e| CwError::Internal(e.to_string()))?;
            let method = if name.ends_with(".jpg")
                || name.ends_with(".jpeg")
                || name.ends_with(".png")
                || name.ends_with(".webp")
                || name.ends_with(".gif")
            {
                CompressionMethod::Stored
            } else {
                CompressionMethod::Deflated
            };
            let opts = SimpleFileOptions::default().compression_method(method);
            writer
                .start_file(&name, opts)
                .map_err(|e| CwError::Internal(e.to_string()))?;
            writer
                .write_all(&buf)
                .map_err(|e| CwError::Internal(e.to_string()))?;
        }

        if let Some((zp, bytes, _)) = &cover_replacement {
            if !cover_written {
                let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
                writer
                    .start_file(zp, opts)
                    .map_err(|e| CwError::Internal(e.to_string()))?;
                writer
                    .write_all(bytes)
                    .map_err(|e| CwError::Internal(e.to_string()))?;
            }
        }

        writer
            .finish()
            .map_err(|e| CwError::Internal(format!("Finish EPUB ZIP failed: {e}")))?;
    }

    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        CwError::Internal(format!("Replace EPUB failed: {e}"))
    })
}

fn read_zip_string(zip: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let mut entry = zip.by_name(name).ok()?;
    let mut s = String::new();
    entry.read_to_string(&mut s).ok()?;
    Some(s)
}

fn find_cover_manifest_item(opf: &str) -> Option<(String, String)> {
    // Returns (id, href)
    let item_re = Regex::new(r#"(?is)<item\s+([^>]*?)/?>"#).ok()?;
    let id_re = Regex::new(r#"(?i)id\s*=\s*["']([^"']+)["']"#).ok()?;
    let href_re = Regex::new(r#"(?i)href\s*=\s*["']([^"']+)["']"#).ok()?;
    let props_re = Regex::new(r#"(?i)properties\s*=\s*["'][^"']*cover-image[^"']*["']"#).ok()?;
    let media_re = Regex::new(r#"(?i)media-type\s*=\s*["']image/[^"']+["']"#).ok()?;

    // 1. EPUB 3 `properties="cover-image"`
    for caps in item_re.captures_iter(opf) {
        let attrs = &caps[1];
        if props_re.is_match(attrs) {
            if let (Some(id), Some(href)) = (id_re.captures(attrs), href_re.captures(attrs)) {
                return Some((id[1].to_string(), href[1].to_string()));
            }
        }
    }
    // 2. EPUB 2 `<meta name="cover" content="cover-id"/>`
    if let Ok(meta_re) = Regex::new(r#"(?is)<meta\s+[^>]*name\s*=\s*["']cover["'][^>]*>"#) {
        let content_re = Regex::new(r#"(?i)content\s*=\s*["']([^"']+)["']"#).ok()?;
        if let Some(m) = meta_re.find(opf) {
            if let Some(cid) = content_re.captures(m.as_str()).map(|c| c[1].to_string()) {
                for caps in item_re.captures_iter(opf) {
                    let attrs = &caps[1];
                    if !media_re.is_match(attrs) {
                        continue;
                    }
                    if let (Some(id), Some(href)) = (id_re.captures(attrs), href_re.captures(attrs)) {
                        if id[1] == cid {
                            return Some((id[1].to_string(), href[1].to_string()));
                        }
                    }
                }
            }
        }
    }
    None
}

fn update_epub_opf(
    opf: &str,
    opf_dir: &str,
    meta: &EmbedMetadata,
) -> CwResult<(String, Option<(String, Vec<u8>, &'static str)>)> {
    let meta_re = Regex::new(r"(?is)(<metadata\b[^>]*>)(.*?)(</metadata>)").unwrap();
    let Some(caps) = meta_re.captures(opf) else {
        return Err(CwError::Internal("EPUB OPF missing <metadata> block".into()));
    };
    let open_tag = caps[1].to_string();
    let mut inner = caps[2].to_string();
    let close_tag = caps[3].to_string();
    let meta_range = caps.get(0).unwrap().range();

    // Strip tags we manage so we don't accumulate duplicates across saves.
    for tag in [
        "dc:title",
        "dc:creator",
        "dc:publisher",
        "dc:description",
        "dc:subject",
        "dc:language",
        "dc:date",
        "dc:rights",
        "dc:source",
    ] {
        let pat = format!(r"(?is)\s*<{tag}\b[^>]*>.*?</{tag}>");
        inner = Regex::new(&pat).unwrap().replace_all(&inner, "").into_owned();
    }
    // Remove only identifiers whose scheme we are rewriting (preserving package unique-identifier / UUID).
    let mut managed_schemes: Vec<String> = meta
        .identifiers
        .keys()
        .map(|k| k.trim().to_ascii_lowercase())
        .filter(|k| !k.is_empty() && k != "uuid")
        .collect();
    if meta.isbn.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false)
        && !managed_schemes.iter().any(|s| s == "isbn")
    {
        managed_schemes.push("isbn".to_string());
    }
    if !managed_schemes.is_empty() {
        let id_re = Regex::new(r#"(?is)\s*<dc:identifier\b([^>]*)>(.*?)</dc:identifier>"#).unwrap();
        let scheme_re = Regex::new(r#"(?i)\b(?:opf:)?scheme\s*=\s*["']([^"']+)["']"#).unwrap();
        inner = id_re
            .replace_all(&inner, |caps: &regex::Captures| {
                let attrs = &caps[1];
                let scheme = scheme_re
                    .captures(attrs)
                    .map(|c| c[1].trim().to_ascii_lowercase())
                    .unwrap_or_default();
                let val_lower = caps[2].trim().to_ascii_lowercase();
                let is_managed = (!scheme.is_empty() && managed_schemes.iter().any(|s| s == &scheme))
                    || (managed_schemes.iter().any(|s| s == "isbn")
                        && (val_lower.starts_with("urn:isbn:") || val_lower.starts_with("isbn:")));
                if is_managed {
                    String::new()
                } else {
                    caps[0].to_string()
                }
            })
            .into_owned();
    }
    for name in ["calibre:series", "calibre:series_index"] {
        let pat = format!(
            r#"(?is)\s*<meta\b[^>]*name\s*=\s*["']{name}["'][^>]*(?:/>|>\s*</meta>)"#
        );
        inner = Regex::new(&pat).unwrap().replace_all(&inner, "").into_owned();
    }

    let mut additions = String::new();
    if !meta.title.trim().is_empty() {
        additions.push_str(&format!(
            "\n    <dc:title>{}</dc:title>",
            xml_escape(meta.title.trim())
        ));
    }
    for author in &meta.authors {
        let a = author.trim();
        if !a.is_empty() {
            additions.push_str(&format!(
                "\n    <dc:creator opf:role=\"aut\">{}</dc:creator>",
                xml_escape(a)
            ));
        }
    }
    if let Some(pub_name) = meta.publisher.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        additions.push_str(&format!(
            "\n    <dc:publisher>{}</dc:publisher>",
            xml_escape(pub_name)
        ));
    }
    if let Some(desc) = meta.description.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        additions.push_str(&format!(
            "\n    <dc:description>{}</dc:description>",
            xml_escape(desc)
        ));
    }
    for tag in &meta.tags {
        let t = tag.trim();
        if !t.is_empty() {
            additions.push_str(&format!("\n    <dc:subject>{}</dc:subject>", xml_escape(t)));
        }
    }
    for lang in &meta.languages {
        let l = lang.trim();
        if !l.is_empty() {
            additions.push_str(&format!("\n    <dc:language>{}</dc:language>", xml_escape(l)));
        }
    }
    if let Some(pd) = meta.pubdate.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        additions.push_str(&format!("\n    <dc:date>{}</dc:date>", xml_escape(pd)));
    }
    if let Some(rights) = meta.rights.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        additions.push_str(&format!("\n    <dc:rights>{}</dc:rights>", xml_escape(rights)));
    }
    if let Some(source) = meta.source.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        additions.push_str(&format!("\n    <dc:source>{}</dc:source>", xml_escape(source)));
    }
    if let Some(isbn) = meta.isbn.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        additions.push_str(&format!(
            "\n    <dc:identifier opf:scheme=\"ISBN\">{}</dc:identifier>",
            xml_escape(isbn)
        ));
    }
    let mut id_keys: Vec<&String> = meta.identifiers.keys().collect();
    id_keys.sort();
    for key in id_keys {
        let kl = key.trim().to_ascii_lowercase();
        if kl.is_empty() || kl == "uuid" || (kl == "isbn" && meta.isbn.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false)) {
            continue;
        }
        let val = meta.identifiers[key].trim();
        if !val.is_empty() {
            additions.push_str(&format!(
                "\n    <dc:identifier opf:scheme=\"{}\">{}</dc:identifier>",
                xml_escape(&kl.to_ascii_uppercase()),
                xml_escape(val)
            ));
        }
    }
    if let Some(series) = meta.series.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        additions.push_str(&format!(
            "\n    <meta name=\"calibre:series\" content=\"{}\"/>",
            xml_escape(series)
        ));
        let idx = if meta.series_index > 0.0 {
            meta.series_index
        } else {
            1.0
        };
        additions.push_str(&format!(
            "\n    <meta name=\"calibre:series_index\" content=\"{idx}\"/>"
        ));
    }

    // Handle cover replacement or addition
    let mut cover_replacement: Option<(String, Vec<u8>, &'static str)> = None;
    let mut add_manifest_item: Option<String> = None;
    if let Some(cover_bytes) = meta.cover.as_ref().filter(|b| !b.is_empty()) {
        let (mime, ext) = detect_image_mime(cover_bytes, meta.cover_mime.as_deref());
        if let Some((_cover_id, cover_href)) = find_cover_manifest_item(opf) {
            let zip_path = if opf_dir.is_empty() {
                cover_href
            } else {
                format!("{opf_dir}/{cover_href}")
            };
            cover_replacement = Some((zip_path, cover_bytes.clone(), mime));
        } else {
            let href = format!("cw_cover.{ext}");
            let zip_path = if opf_dir.is_empty() {
                href.clone()
            } else {
                format!("{opf_dir}/{href}")
            };
            let cover_meta_re =
                Regex::new(r#"(?is)\s*<meta\b[^>]*name\s*=\s*["']cover["'][^>]*(?:/>|>\s*</meta>)"#)
                    .unwrap();
            inner = cover_meta_re.replace_all(&inner, "").into_owned();
            additions.push_str("\n    <meta name=\"cover\" content=\"cw-cover-image\"/>");
            add_manifest_item = Some(format!(
                "\n    <item id=\"cw-cover-image\" href=\"{href}\" media-type=\"{mime}\" properties=\"cover-image\"/>"
            ));
            cover_replacement = Some((zip_path, cover_bytes.clone(), mime));
        }
    }

    // Ensure `xmlns:opf` exists if we emit `opf:role`
    let fixed_open = if !open_tag.contains("xmlns:opf") && !opf.contains("xmlns:opf") && additions.contains("opf:role") {
        open_tag.replacen(
            "<metadata",
            "<metadata xmlns:opf=\"http://www.idpf.org/2007/opf\"",
            1,
        )
    } else {
        open_tag
    };

    let new_meta_block = format!("{fixed_open}{inner}{additions}\n  {close_tag}");
    let mut updated = String::with_capacity(opf.len() + new_meta_block.len());
    updated.push_str(&opf[..meta_range.start]);
    updated.push_str(&new_meta_block);
    updated.push_str(&opf[meta_range.end..]);

    if let Some(item_xml) = add_manifest_item {
        if let Some(pos) = updated.rfind("</manifest>") {
            updated.insert_str(pos, &format!("{item_xml}\n  "));
        }
    }

    Ok((updated, cover_replacement))
}

// ============================================================================
// PDF writer (pure Rust lossless incremental update + UTF-16BE `/Info`)
// ============================================================================

fn encode_pdf_utf16be_hex(s: &str) -> String {
    let mut out = String::with_capacity(2 + (s.len() + 2) * 4);
    out.push_str("<FEFF");
    for code in s.encode_utf16() {
        out.push_str(&format!("{code:04X}"));
    }
    out.push('>');
    out
}

fn pdf_mod_date_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Howard Hinnant's civil-from-days algorithm (UTC, zero deps)
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("D:{year:04}{m:02}{d:02}{hour:02}{min:02}{sec:02}Z")
}

pub fn embed_pdf_metadata(path: &Path, meta: &EmbedMetadata) -> CwResult<()> {
    let mut data = fs::read(path)
        .map_err(|e| CwError::Internal(format!("Read PDF failed: {e}")))?;
    if !data.starts_with(b"%PDF-") {
        return Err(CwError::Internal("Not a valid PDF file".into()));
    }
    let tail_start = data.len().saturating_sub(65_536);
    let tail = String::from_utf8_lossy(&data[tail_start..]);

    if tail.contains("/Encrypt") {
        return Err(CwError::Internal(
            "Encrypted PDF metadata embedding requires calibredb".into(),
        ));
    }

    let startxref_re = Regex::new(r"(?s)startxref\s+(\d+)\s*%%EOF").unwrap();
    let prev_xref = startxref_re
        .captures_iter(&tail)
        .last()
        .and_then(|c| c[1].parse::<usize>().ok())
        .ok_or_else(|| CwError::Internal("PDF missing startxref marker".into()))?;

    let trailer_re = Regex::new(r"(?s)trailer\s*<<(.*?)>>").unwrap();
    let Some(trailer_caps) = trailer_re.captures_iter(&tail).last() else {
        return Err(CwError::Internal(
            "PDF uses xref stream only; use calibredb for this PDF".into(),
        ));
    };
    let trailer_dict = &trailer_caps[1];

    let size_re = Regex::new(r"/Size\s+(\d+)").unwrap();
    let old_size = size_re
        .captures(trailer_dict)
        .and_then(|c| c[1].parse::<usize>().ok())
        .ok_or_else(|| CwError::Internal("PDF trailer missing /Size".into()))?;

    let root_re = Regex::new(r"/Root\s+(\d+\s+\d+\s+R)").unwrap();
    let root_ref = root_re
        .captures(trailer_dict)
        .map(|c| c[1].to_string())
        .ok_or_else(|| CwError::Internal("PDF trailer missing /Root".into()))?;

    let info_obj_num = old_size;
    let new_size = old_size + 1;

    if !data.ends_with(b"\n") && !data.ends_with(b"\r") {
        data.push(b'\n');
    }

    let mut info_fields = String::new();
    if !meta.title.trim().is_empty() {
        info_fields.push_str(&format!("/Title {}\n", encode_pdf_utf16be_hex(meta.title.trim())));
    }
    let authors_str = meta
        .authors
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    if !authors_str.is_empty() {
        info_fields.push_str(&format!("/Author {}\n", encode_pdf_utf16be_hex(&authors_str)));
    }
    if let Some(desc) = meta.description.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        info_fields.push_str(&format!("/Subject {}\n", encode_pdf_utf16be_hex(desc)));
    }
    let tags_str = meta
        .tags
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    if !tags_str.is_empty() {
        info_fields.push_str(&format!("/Keywords {}\n", encode_pdf_utf16be_hex(&tags_str)));
    }
    let isbn_val = meta
        .isbn
        .as_deref()
        .or_else(|| meta.identifiers.get("isbn").map(String::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(isbn) = isbn_val {
        info_fields.push_str(&format!("/ISBN {}\n", encode_pdf_utf16be_hex(isbn)));
    }
    if let Some(rights) = meta.rights.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        info_fields.push_str(&format!("/Rights {}\n", encode_pdf_utf16be_hex(rights)));
    }
    if let Some(source) = meta.source.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        info_fields.push_str(&format!("/Source {}\n", encode_pdf_utf16be_hex(source)));
    }
    info_fields.push_str(&format!(
        "/Creator {}\n/Producer {}\n/ModDate ({})\n",
        encode_pdf_utf16be_hex("ShelfRS"),
        encode_pdf_utf16be_hex("ShelfRS"),
        pdf_mod_date_now()
    ));

    let info_offset = data.len();
    let info_obj = format!("{info_obj_num} 0 obj\n<<\n{info_fields}>>\nendobj\n");
    data.extend_from_slice(info_obj.as_bytes());

    let new_xref_offset = data.len();
    let xref_and_trailer = format!(
        "xref\n{info_obj_num} 1\n{info_offset:010} 00000 n \ntrailer\n<< /Size {new_size} /Root {root_ref} /Info {info_obj_num} 0 R /Prev {prev_xref} >>\nstartxref\n{new_xref_offset}\n%%EOF\n"
    );
    data.extend_from_slice(xref_and_trailer.as_bytes());

    atomic_write(path, &data)
}

// ============================================================================
// MP3 ID3v2.3 writer (pure Rust UTF-16LE + APIC cover art)
// ============================================================================

fn encode_synchsafe(val: u32) -> [u8; 4] {
    [
        ((val >> 21) & 0x7F) as u8,
        ((val >> 14) & 0x7F) as u8,
        ((val >> 7) & 0x7F) as u8,
        (val & 0x7F) as u8,
    ]
}

fn synchsafe_u32(b: &[u8]) -> u32 {
    ((b[0] as u32) << 21) | ((b[1] as u32) << 14) | ((b[2] as u32) << 7) | (b[3] as u32)
}

fn id3_text_frame(id: &[u8; 4], text: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(3 + text.len() * 2);
    payload.push(1); // UTF-16 with BOM (ID3v2.3 universal Unicode support)
    payload.extend_from_slice(&[0xFF, 0xFE]); // LE BOM
    for code in text.encode_utf16() {
        payload.extend_from_slice(&code.to_le_bytes());
    }
    let mut out = Vec::with_capacity(10 + payload.len());
    out.extend_from_slice(id);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&payload);
    out
}

fn id3_txxx_frame(desc: &str, value: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(6 + (desc.len() + value.len()) * 2);
    payload.push(1); // UTF-16 with BOM
    payload.extend_from_slice(&[0xFF, 0xFE]);
    for code in desc.encode_utf16() {
        payload.extend_from_slice(&code.to_le_bytes());
    }
    payload.extend_from_slice(&[0x00, 0x00]); // NUL terminator
    payload.extend_from_slice(&[0xFF, 0xFE]);
    for code in value.encode_utf16() {
        payload.extend_from_slice(&code.to_le_bytes());
    }
    let mut out = Vec::with_capacity(10 + payload.len());
    out.extend_from_slice(b"TXXX");
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&payload);
    out
}

fn id3_comment_frame(text: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(10 + text.len() * 2);
    payload.push(1); // UTF-16 with BOM
    payload.extend_from_slice(b"eng");
    payload.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x00]); // empty short desc + null
    payload.extend_from_slice(&[0xFF, 0xFE]);
    for code in text.encode_utf16() {
        payload.extend_from_slice(&code.to_le_bytes());
    }
    let mut out = Vec::with_capacity(10 + payload.len());
    out.extend_from_slice(b"COMM");
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&payload);
    out
}

fn id3_apic_frame(cover_bytes: &[u8], mime: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(4 + mime.len() + cover_bytes.len());
    payload.push(0); // ISO-8859-1 MIME/desc
    payload.extend_from_slice(mime.as_bytes());
    payload.push(0); // NUL terminator
    payload.push(3); // Picture type: front cover
    payload.push(0); // empty description
    payload.extend_from_slice(cover_bytes);

    let mut out = Vec::with_capacity(10 + payload.len());
    out.extend_from_slice(b"APIC");
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&payload);
    out
}

pub fn embed_mp3_metadata(path: &Path, meta: &EmbedMetadata) -> CwResult<()> {
    let data = fs::read(path)
        .map_err(|e| CwError::Internal(format!("Read MP3 failed: {e}")))?;
    // Skip existing ID3v2 tag if present (preserving raw audio frames verbatim)
    let audio_start = if data.len() >= 10 && &data[0..3] == b"ID3" {
        let flags = data[5];
        let tag_size = synchsafe_u32(&data[6..10]) as usize;
        let footer = if (flags & 0x10) != 0 { 10 } else { 0 };
        (10 + tag_size + footer).min(data.len())
    } else {
        0
    };

    let mut frames = Vec::new();
    if !meta.title.trim().is_empty() {
        frames.extend_from_slice(&id3_text_frame(b"TIT2", meta.title.trim()));
    }
    let authors_str = meta
        .authors
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    if !authors_str.is_empty() {
        frames.extend_from_slice(&id3_text_frame(b"TPE1", &authors_str));
    }
    if let Some(series) = meta.series.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        frames.extend_from_slice(&id3_text_frame(b"TALB", series));
    }
    if let Some(pub_name) = meta.publisher.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        frames.extend_from_slice(&id3_text_frame(b"TPUB", pub_name));
    }
    let tags_str = meta
        .tags
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    if !tags_str.is_empty() {
        frames.extend_from_slice(&id3_text_frame(b"TCON", &tags_str));
    }
    if let Some(pd) = meta.pubdate.as_deref().map(str::trim).filter(|s| s.len() >= 4) {
        let year = &pd[..4];
        if year.chars().all(|c| c.is_ascii_digit()) {
            frames.extend_from_slice(&id3_text_frame(b"TYER", year));
        }
    }
    if let Some(lang) = meta.languages.first().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        frames.extend_from_slice(&id3_text_frame(b"TLAN", lang));
    }
    if let Some(desc) = meta.description.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        frames.extend_from_slice(&id3_comment_frame(desc));
    }
    if let Some(rights) = meta.rights.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        frames.extend_from_slice(&id3_text_frame(b"TCOP", rights));
    }
    if let Some(source) = meta.source.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        frames.extend_from_slice(&id3_text_frame(b"TSRC", source));
    }
    if let Some(isbn) = meta.isbn.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        frames.extend_from_slice(&id3_txxx_frame("ISBN", isbn));
    }
    let mut id_keys: Vec<&String> = meta.identifiers.keys().collect();
    id_keys.sort();
    for key in id_keys {
        let kl = key.trim().to_ascii_lowercase();
        if kl.is_empty() || (kl == "isbn" && meta.isbn.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false)) {
            continue;
        }
        let val = meta.identifiers[key].trim();
        if !val.is_empty() {
            frames.extend_from_slice(&id3_txxx_frame(&kl.to_ascii_uppercase(), val));
        }
    }
    if let Some(cover_bytes) = meta.cover.as_ref().filter(|b| !b.is_empty()) {
        let (mime, _) = detect_image_mime(cover_bytes, meta.cover_mime.as_deref());
        frames.extend_from_slice(&id3_apic_frame(cover_bytes, mime));
    }

    let mut out = Vec::with_capacity(10 + frames.len() + (data.len() - audio_start));
    out.extend_from_slice(b"ID3\x03\x00\x00");
    out.extend_from_slice(&encode_synchsafe(frames.len() as u32));
    out.extend_from_slice(&frames);
    out.extend_from_slice(&data[audio_start..]);

    atomic_write(path, &out)
}

// ============================================================================
// FLAC Vorbis Comment + PICTURE writer (pure Rust)
// ============================================================================

fn build_vorbis_comment_block(meta: &EmbedMetadata) -> Vec<u8> {
    let mut comments: Vec<String> = Vec::new();
    if !meta.title.trim().is_empty() {
        comments.push(format!("TITLE={}", meta.title.trim()));
    }
    for a in &meta.authors {
        let trimmed = a.trim();
        if !trimmed.is_empty() {
            comments.push(format!("ARTIST={trimmed}"));
        }
    }
    if let Some(series) = meta.series.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        comments.push(format!("ALBUM={series}"));
    }
    if let Some(pub_name) = meta.publisher.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        comments.push(format!("ORGANIZATION={pub_name}"));
    }
    if let Some(desc) = meta.description.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        comments.push(format!("DESCRIPTION={desc}"));
    }
    for tag in &meta.tags {
        let t = tag.trim();
        if !t.is_empty() {
            comments.push(format!("GENRE={t}"));
        }
    }
    if let Some(pd) = meta.pubdate.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        comments.push(format!("DATE={pd}"));
    }
    for lang in &meta.languages {
        let l = lang.trim();
        if !l.is_empty() {
            comments.push(format!("LANGUAGE={l}"));
        }
    }
    if let Some(isbn) = meta.isbn.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        comments.push(format!("ISBN={isbn}"));
    }
    let mut id_keys: Vec<&String> = meta.identifiers.keys().collect();
    id_keys.sort();
    for key in id_keys {
        let kl = key.trim().to_ascii_lowercase();
        if kl.is_empty() || (kl == "isbn" && meta.isbn.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false)) {
            continue;
        }
        let val = meta.identifiers[key].trim();
        if !val.is_empty() {
            comments.push(format!("{}={val}", kl.to_ascii_uppercase()));
        }
    }
    if let Some(rights) = meta.rights.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        comments.push(format!("COPYRIGHT={rights}"));
    }
    if let Some(source) = meta.source.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        comments.push(format!("SOURCE={source}"));
    }

    let vendor = b"ShelfRS";
    let mut buf = Vec::new();
    buf.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    buf.extend_from_slice(vendor);
    buf.extend_from_slice(&(comments.len() as u32).to_le_bytes());
    for c in comments {
        buf.extend_from_slice(&(c.len() as u32).to_le_bytes());
        buf.extend_from_slice(c.as_bytes());
    }
    buf
}

fn build_flac_picture_block(cover_bytes: &[u8], mime: &str) -> Vec<u8> {
    let mut buf = Vec::with_capacity(32 + mime.len() + cover_bytes.len());
    buf.extend_from_slice(&3u32.to_be_bytes()); // front cover
    buf.extend_from_slice(&(mime.len() as u32).to_be_bytes());
    buf.extend_from_slice(mime.as_bytes());
    buf.extend_from_slice(&0u32.to_be_bytes()); // description length
    buf.extend_from_slice(&0u32.to_be_bytes()); // width
    buf.extend_from_slice(&0u32.to_be_bytes()); // height
    buf.extend_from_slice(&0u32.to_be_bytes()); // color depth
    buf.extend_from_slice(&0u32.to_be_bytes()); // indexed colors
    buf.extend_from_slice(&(cover_bytes.len() as u32).to_be_bytes());
    buf.extend_from_slice(cover_bytes);
    buf
}

pub fn embed_flac_metadata(path: &Path, meta: &EmbedMetadata) -> CwResult<()> {
    let data = fs::read(path)
        .map_err(|e| CwError::Internal(format!("Read FLAC failed: {e}")))?;
    if data.len() < 4 || &data[0..4] != b"fLaC" {
        return Err(CwError::Internal("Not a valid FLAC file".into()));
    }

    let replace_picture = meta.cover.as_ref().map(|b| !b.is_empty()).unwrap_or(false);
    let mut kept_blocks: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut cursor = 4usize;

    while cursor + 4 <= data.len() {
        let hdr = data[cursor];
        let is_last = (hdr & 0x80) != 0;
        let block_type = hdr & 0x7F;
        let len = ((data[cursor + 1] as usize) << 16)
            | ((data[cursor + 2] as usize) << 8)
            | (data[cursor + 3] as usize);
        cursor += 4;
        if cursor + len > data.len() {
            return Err(CwError::Internal("Truncated FLAC metadata block".into()));
        }
        let body = &data[cursor..cursor + len];
        cursor += len;

        // Drop old VORBIS_COMMENT (4), PADDING (1), and (if replacing cover) PICTURE (6)
        let skip = block_type == 4 || block_type == 1 || (replace_picture && block_type == 6);
        if !skip {
            kept_blocks.push((block_type, body.to_vec()));
        }
        if is_last {
            break;
        }
    }
    let audio_frames = &data[cursor..];

    kept_blocks.push((4, build_vorbis_comment_block(meta)));
    if let Some(cover_bytes) = meta.cover.as_ref().filter(|b| !b.is_empty()) {
        let (mime, _) = detect_image_mime(cover_bytes, meta.cover_mime.as_deref());
        kept_blocks.push((6, build_flac_picture_block(cover_bytes, mime)));
    }

    let mut out = Vec::with_capacity(data.len() + 1024);
    out.extend_from_slice(b"fLaC");
    let total = kept_blocks.len();
    for (idx, (btype, body)) in kept_blocks.into_iter().enumerate() {
        if body.len() > 0x00FF_FFFF {
            return Err(CwError::Internal("FLAC metadata block exceeds 16 MB".into()));
        }
        let flag = if idx + 1 == total { 0x80 } else { 0x00 };
        out.push(flag | (btype & 0x7F));
        let len = body.len() as u32;
        out.push(((len >> 16) & 0xFF) as u8);
        out.push(((len >> 8) & 0xFF) as u8);
        out.push((len & 0xFF) as u8);
        out.extend_from_slice(&body);
    }
    out.extend_from_slice(audio_frames);

    atomic_write(path, &out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_epub_embed_roundtrip() {
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut w = ZipWriter::new(tmp.reopen().unwrap());
            w.start_file("mimetype", SimpleFileOptions::default().compression_method(CompressionMethod::Stored)).unwrap();
            w.write_all(b"application/epub+zip").unwrap();
            w.start_file("META-INF/container.xml", SimpleFileOptions::default()).unwrap();
            w.write_all(br#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#).unwrap();
            w.start_file("OEBPS/content.opf", SimpleFileOptions::default()).unwrap();
            w.write_all(br#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Old</dc:title></metadata><manifest></manifest><spine></spine></package>"#).unwrap();
            w.finish().unwrap();
        }
        let fake_png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
        let mut idents = HashMap::new();
        idents.insert("asin".into(), "B00B7NPRY8".into());
        let meta = EmbedMetadata {
            title: "Cát bụi".into(),
            authors: vec!["Frank Herbert".into()],
            publisher: Some("NXB Trẻ".into()),
            tags: vec!["Sci-Fi".into(), "Classic".into()],
            languages: vec!["vie".into()],
            series: Some("Dune Saga".into()),
            series_index: 1.0,
            isbn: Some("9780441172719".into()),
            identifiers: idents,
            rights: Some("Copyright 1965".into()),
            source: Some("calibre-web".into()),
            cover: Some(fake_png.clone()),
            ..Default::default()
        };
        let outcome = embed_metadata_native(tmp.path(), "epub", &meta).unwrap();
        assert_eq!(outcome, EmbedOutcome::Embedded { method: "rust-epub" });

        let parsed = crate::epub::parse_epub(tmp.path()).expect("re-parsed epub");
        assert_eq!(parsed.title, "Cát bụi");
        assert_eq!(parsed.authors, vec!["Frank Herbert"]);
        assert_eq!(parsed.publisher.as_deref(), Some("NXB Trẻ"));
        assert_eq!(parsed.tags, vec!["Sci-Fi", "Classic"]);
        assert_eq!(parsed.series.as_deref(), Some("Dune Saga"));
        assert_eq!(parsed.series_index, 1.0);
        assert_eq!(parsed.isbn.as_deref(), Some("9780441172719"));
        assert_eq!(parsed.identifiers.get("asin").map(String::as_str), Some("B00B7NPRY8"));
        assert_eq!(parsed.rights.as_deref(), Some("Copyright 1965"));
        assert_eq!(parsed.source.as_deref(), Some("calibre-web"));
        assert_eq!(parsed.cover.as_deref(), Some(fake_png.as_slice()));
    }

    #[test]
    fn test_pdf_incremental_embed() {
        let minimal_pdf = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\nxref\n0 3\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \ntrailer\n<< /Size 3 /Root 1 0 R >>\nstartxref\n110\n%%EOF\n";
        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), minimal_pdf).unwrap();

        let meta = EmbedMetadata {
            title: "Đắc Nhân Tâm".into(),
            authors: vec!["Dale Carnegie".into()],
            tags: vec!["Self-help".into()],
            isbn: Some("9780671027032".into()),
            rights: Some("Public / Licensed".into()),
            source: Some("calibre-web".into()),
            ..Default::default()
        };
        let outcome = embed_metadata_native(tmp.path(), "pdf", &meta).unwrap();
        assert_eq!(outcome, EmbedOutcome::Embedded { method: "rust-pdf" });

        let out = String::from_utf8_lossy(&fs::read(tmp.path()).unwrap()).into_owned();
        assert!(out.contains("/Prev 110"));
        assert!(out.contains("/Info 3 0 R"));
        assert!(out.contains("/Size 4"));
        assert!(out.contains("/Title <FEFF"));
        assert!(out.contains("/ISBN <FEFF"));
        assert!(out.contains("/Rights <FEFF"));
        assert!(out.contains("/Source <FEFF"));
        assert!(out.trim_end().ends_with("%%EOF"));
    }

    #[test]
    fn test_mp3_embed_roundtrip() {
        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), b"\xFF\xFB\x90\x00AUDIOFRAME").unwrap();
        let fake_jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4];
        let meta = EmbedMetadata {
            title: "Nhà Giả Kim".into(),
            authors: vec!["Paulo Coelho".into()],
            tags: vec!["Novel".into()],
            pubdate: Some("1988-01-01".into()),
            cover: Some(fake_jpg.clone()),
            ..Default::default()
        };
        let outcome = embed_metadata_native(tmp.path(), "mp3", &meta).unwrap();
        assert_eq!(outcome, EmbedOutcome::Embedded { method: "rust-id3v2" });

        let raw = fs::read(tmp.path()).unwrap();
        assert!(raw.ends_with(b"AUDIOFRAME"));
        let parsed = crate::audio::parse_mp3(tmp.path()).expect("re-parsed mp3");
        assert_eq!(parsed.title, "Nhà Giả Kim");
        assert_eq!(parsed.authors, vec!["Paulo Coelho"]);
        assert_eq!(parsed.tags, vec!["Novel"]);
        assert_eq!(parsed.pubdate.as_deref(), Some("1988"));
        assert_eq!(parsed.cover.as_deref(), Some(fake_jpg.as_slice()));
    }

    #[test]
    fn test_flac_embed_roundtrip() {
        let mut flac = b"fLaC".to_vec();
        // STREAMINFO block (is_last=1, type=0, length=4)
        flac.extend_from_slice(&[0x80, 0x00, 0x00, 0x04, 1, 2, 3, 4]);
        flac.extend_from_slice(b"FLACAUDIO");

        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), &flac).unwrap();

        let meta = EmbedMetadata {
            title: "Sapiens".into(),
            authors: vec!["Yuval Noah Harari".into()],
            tags: vec!["History".into()],
            cover: Some(vec![0xFF, 0xD8, 0xFF, 0xE0, 9, 8, 7, 6]),
            ..Default::default()
        };
        let outcome = embed_metadata_native(tmp.path(), "flac", &meta).unwrap();
        assert_eq!(outcome, EmbedOutcome::Embedded { method: "rust-flac" });

        let raw = fs::read(tmp.path()).unwrap();
        assert!(raw.starts_with(b"fLaC"));
        assert!(raw.ends_with(b"FLACAUDIO"));
        let parsed = crate::formats_extra::parse_flac(tmp.path()).expect("re-parsed flac");
        assert_eq!(parsed.title, "Sapiens");
        assert_eq!(parsed.authors, vec!["Yuval Noah Harari"]);
        assert_eq!(parsed.tags, vec!["History"]);
    }
}
