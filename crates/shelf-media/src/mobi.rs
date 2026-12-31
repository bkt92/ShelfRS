use std::fs;
use std::path::Path;

use crate::BookMeta;

/// Parse PalmDB / MOBI / AZW / AZW3 header and EXTH metadata records.
/// Mirrors `cps/mobi.py` for title, author, publisher, description, subject/tags, and language.
pub fn parse_mobi(path: &Path) -> Option<BookMeta> {
    let data = fs::read(path).ok()?;
    if data.len() < 86 {
        return None;
    }

    let mut meta = BookMeta::default();

    // Check PalmDB header record count at offset 76
    let num_records = u16::from_be_bytes([data[76], data[77]]) as usize;
    if num_records == 0 || data.len() < 78 + num_records * 8 {
        return None;
    }
    let rec0_offset = u32::from_be_bytes([data[78], data[79], data[80], data[81]]) as usize;
    if rec0_offset + 24 > data.len() {
        return None;
    }

    let rec0 = &data[rec0_offset..];
    if rec0.len() < 16 {
        return None;
    }

    // Look for "MOBI" identifier at rec0 + 16
    let mut first_image_idx: Option<usize> = None;
    let mut cover_offset: Option<usize> = None;
    let mut thumb_offset: Option<usize> = None;
    let mut kf8_boundary_idx: Option<usize> = None;

    if rec0.len() >= 20 && &rec0[16..20] == b"MOBI" {
        let mobi_hdr_len = read_u32(rec0, 20)? as usize;
        // Text encoding at rec0+28 (1252 = Windows-1252, 65001 = UTF-8)
        let text_encoding = read_u32(rec0, 28).unwrap_or(65001);
        let decode_text = |bytes: &[u8]| decode_mobi_text(bytes, text_encoding);

        // Full title offset/length at rec0+84 / rec0+88
        if rec0.len() >= 92 {
            let full_name_off = read_u32(rec0, 84)? as usize;
            let full_name_len = read_u32(rec0, 88)? as usize;
            if full_name_len > 0 {
                if let Some(end) = full_name_off.checked_add(full_name_len).filter(|&e| e <= rec0.len()) {
                    meta.title = decode_text(&rec0[full_name_off..end]).trim().to_string();
                }
            }
        }
        // MOBI header locale fallback at rec0+92 (Windows LCID; low byte is primary language)
        let header_locale = read_u32(rec0, 92).unwrap_or(0);
        // First image record index at rec0+108 (0xFFFFFFFF means no images)
        if rec0.len() >= 112 {
            if let Some(idx) = read_u32(rec0, 108) {
                if idx != u32::MAX {
                    first_image_idx = Some(idx as usize);
                }
            }
        }

        // EXTH flag at rec0+128 bit 0x40
        let has_exth = rec0.len() >= 132 && (read_u32(rec0, 128).unwrap_or(0) & 0x40) != 0;
        let exth_off = 16usize.saturating_add(mobi_hdr_len);
        if has_exth && exth_off.saturating_add(12) <= rec0.len() && &rec0[exth_off..exth_off + 4] == b"EXTH" {
            let count = read_u32(rec0, exth_off + 8).unwrap_or(0) as usize;
            let mut cursor = exth_off + 12;
            for _ in 0..count {
                if cursor.saturating_add(8) > rec0.len() {
                    break;
                }
                let rec_type = read_u32(rec0, cursor).unwrap_or(0);
                let rec_len = read_u32(rec0, cursor + 4).unwrap_or(0) as usize;
                let Some(record_end) = cursor.checked_add(rec_len).filter(|&e| e <= rec0.len()) else {
                    break;
                };
                if rec_len < 8 {
                    break;
                }
                let payload = &rec0[cursor + 8..record_end];
                match rec_type {
                    121 if payload.len() >= 4 => {
                        let v = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                        if v != u32::MAX {
                            kf8_boundary_idx = Some(v as usize);
                        }
                    }
                    201 if payload.len() >= 4 => {
                        let v = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                        if v != u32::MAX {
                            cover_offset = Some(v as usize);
                        }
                    }
                    202 if payload.len() >= 4 => {
                        let v = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                        if v != u32::MAX {
                            thumb_offset = Some(v as usize);
                        }
                    }
                    _ => {
                        let text = decode_text(payload).trim().to_string();
                        match rec_type {
                            100 if !text.is_empty() && !meta.authors.contains(&text) => {
                                meta.authors.push(text);
                            }
                            101 if !text.is_empty() => meta.publisher = Some(text),
                            103 if !text.is_empty() => {
                                meta.description = crate::clean_html::clean_html(&text);
                            }
                            104 if !text.is_empty() => {
                                crate::record_identifier(&mut meta, &text, Some("isbn"));
                            }
                            105 if !text.is_empty() => {
                                for subj in text.split(';') {
                                    let s = subj.trim().to_string();
                                    if !s.is_empty() && !meta.tags.contains(&s) {
                                        meta.tags.push(s);
                                    }
                                }
                            }
                            106 if !text.is_empty() => meta.pubdate = Some(text),
                            109 if !text.is_empty() => meta.rights = Some(text),
                            112 if !text.is_empty() => meta.source = Some(text),
                            113 if !text.is_empty() => {
                                crate::record_identifier(&mut meta, &text, Some("asin"));
                            }
                            503 if !text.is_empty() => meta.title = text,
                            524 if !text.is_empty() && !meta.languages.contains(&text) => {
                                meta.languages.push(text);
                            }
                            _ => {}
                        }
                    }
                }
                cursor = record_end;
            }
        }

        if meta.languages.is_empty() {
            if let Some(lang) = lcid_to_iso(header_locale) {
                meta.languages.push(lang.to_string());
            }
        }
    }

    // Extract cover image from PalmDB image record (`first_image_index + EXTH 201` or `202`).
    // For dual-format MOBI+KF8 files, also try the KF8 header after EXTH 121 BOUNDARY if needed.
    meta.cover = extract_cover_from_records(&data, num_records, first_image_idx, cover_offset, thumb_offset)
        .or_else(|| {
            let boundary = kf8_boundary_idx?;
            let kf8_off = record_offset(&data, num_records, boundary)?;
            let kf8_rec = data.get(kf8_off..)?;
            if kf8_rec.len() < 112 || &kf8_rec[16..20] != b"MOBI" {
                return None;
            }
            let kf8_first_img = read_u32(kf8_rec, 108).filter(|&v| v != u32::MAX).map(|v| v as usize);
            extract_cover_from_records(&data, num_records, kf8_first_img, cover_offset, thumb_offset)
        });

    // Fallback to PalmDB database name (first 32 bytes, NUL-terminated)
    if meta.title.is_empty() {
        let end = data[..32].iter().position(|&b| b == 0).unwrap_or(32);
        let name = String::from_utf8_lossy(&data[..end]).trim().to_string();
        if !name.is_empty() {
            meta.title = name;
        }
    }

    Some(meta)
}

fn decode_mobi_text(bytes: &[u8], text_encoding: u32) -> String {
    if text_encoding == 1252 {
        decode_cp1252(bytes)
    } else {
        match std::str::from_utf8(bytes) {
            Ok(s) => s.to_string(),
            Err(_) => decode_cp1252(bytes),
        }
    }
}

/// Exact Windows-1252 decoder (0x80..=0x9F mapped per Microsoft CP1252 table, rest ISO-8859-1).
fn decode_cp1252(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
        '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}',
        '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
        '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            0x80..=0x9F => out.push(HIGH[(b - 0x80) as usize]),
            _ => out.push(b as char),
        }
    }
    out
}

fn lcid_to_iso(lcid: u32) -> Option<&'static str> {
    if lcid == 0 {
        return None;
    }
    match lcid & 0x3FF {
        0x04 => Some("zh"),
        0x07 => Some("de"),
        0x09 => Some("en"),
        0x0A => Some("es"),
        0x0C => Some("fr"),
        0x10 => Some("it"),
        0x11 => Some("ja"),
        0x12 => Some("ko"),
        0x13 => Some("nl"),
        0x15 => Some("pl"),
        0x16 => Some("pt"),
        0x19 => Some("ru"),
        0x2A => Some("vi"),
        _ => None,
    }
}

#[inline]
fn record_offset(data: &[u8], num_records: usize, idx: usize) -> Option<usize> {
    if idx >= num_records {
        return None;
    }
    let entry_off = 78 + idx * 8;
    read_u32(data, entry_off).map(|v| v as usize)
}

fn read_record_slice(data: &[u8], num_records: usize, idx: usize) -> Option<&[u8]> {
    let start = record_offset(data, num_records, idx)?;
    let end = if idx + 1 < num_records {
        record_offset(data, num_records, idx + 1)?
    } else {
        data.len()
    };
    if start >= end || end > data.len() {
        return None;
    }
    Some(&data[start..end])
}

fn is_supported_image(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    // JPEG
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return true;
    }
    // PNG
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return true;
    }
    // GIF
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return true;
    }
    // WebP
    if &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return true;
    }
    false
}

fn extract_cover_from_records(
    data: &[u8],
    num_records: usize,
    first_image_idx: Option<usize>,
    cover_offset: Option<usize>,
    thumb_offset: Option<usize>,
) -> Option<Vec<u8>> {
    let base = first_image_idx?;
    for rel in [cover_offset, thumb_offset].into_iter().flatten() {
        let Some(rec_idx) = base.checked_add(rel) else {
            continue;
        };
        if let Some(slice) = read_record_slice(data, num_records, rec_idx) {
            if is_supported_image(slice) {
                return Some(slice.to_vec());
            }
        }
    }
    None
}

#[inline]
fn read_u32(buf: &[u8], off: usize) -> Option<u32> {
    if off + 4 > buf.len() {
        None
    } else {
        Some(u32::from_be_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_parse_mobi_exth_metadata() {
        let mut buf = vec![0u8; 86];
        buf[..4].copy_from_slice(b"Dune");
        buf[76..78].copy_from_slice(&1u16.to_be_bytes());
        buf[78..82].copy_from_slice(&86u32.to_be_bytes());

        // Minimal Record 0: 16B PalmDOC + 232B MOBI header + EXTH
        let mut rec0 = vec![0u8; 16 + 232];
        rec0[16..20].copy_from_slice(b"MOBI");
        rec0[20..24].copy_from_slice(&232u32.to_be_bytes());
        rec0[128..132].copy_from_slice(&0x40u32.to_be_bytes()); // EXTH flag

        let mut exth = Vec::new();
        exth.extend_from_slice(b"EXTH");
        exth.extend_from_slice(&0u32.to_be_bytes()); // length placeholder
        exth.extend_from_slice(&2u32.to_be_bytes()); // 2 records
        // Author (100)
        let author = b"Frank Herbert";
        exth.extend_from_slice(&100u32.to_be_bytes());
        exth.extend_from_slice(&((8 + author.len()) as u32).to_be_bytes());
        exth.extend_from_slice(author);
        // Updated title (503)
        let title = b"Dune Chronicles";
        exth.extend_from_slice(&503u32.to_be_bytes());
        exth.extend_from_slice(&((8 + title.len()) as u32).to_be_bytes());
        exth.extend_from_slice(title);
        let exth_len = exth.len() as u32;
        exth[4..8].copy_from_slice(&exth_len.to_be_bytes());

        rec0.extend_from_slice(&exth);
        buf.extend_from_slice(&rec0);

        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), &buf).unwrap();

        let meta = parse_mobi(tmp.path()).expect("parsed mobi");
        assert_eq!(meta.title, "Dune Chronicles");
        assert_eq!(meta.authors, vec!["Frank Herbert"]);
    }

    #[test]
    fn test_parse_mobi_exth_cover() {
        let fake_jpeg: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 0];
        let mut rec0 = vec![0u8; 16 + 232];
        rec0[16..20].copy_from_slice(b"MOBI");
        rec0[20..24].copy_from_slice(&232u32.to_be_bytes());
        rec0[108..112].copy_from_slice(&1u32.to_be_bytes()); // first_image_index = 1
        rec0[128..132].copy_from_slice(&0x40u32.to_be_bytes()); // EXTH flag

        let mut exth = Vec::new();
        exth.extend_from_slice(b"EXTH");
        exth.extend_from_slice(&0u32.to_be_bytes());
        exth.extend_from_slice(&1u32.to_be_bytes());
        exth.extend_from_slice(&201u32.to_be_bytes()); // cover offset
        exth.extend_from_slice(&12u32.to_be_bytes());
        exth.extend_from_slice(&0u32.to_be_bytes()); // offset 0 -> record 1
        let exth_len = exth.len() as u32;
        exth[4..8].copy_from_slice(&exth_len.to_be_bytes());
        rec0.extend_from_slice(&exth);

        // PalmDB header (78 bytes) + 2 record entries (16 bytes)
        let rec0_off = 78 + 2 * 8;
        let rec1_off = rec0_off + rec0.len();
        let mut buf = vec![0u8; rec0_off];
        buf[..4].copy_from_slice(b"Book");
        buf[76..78].copy_from_slice(&2u16.to_be_bytes());
        buf[78..82].copy_from_slice(&(rec0_off as u32).to_be_bytes());
        buf[86..90].copy_from_slice(&(rec1_off as u32).to_be_bytes());
        buf.extend_from_slice(&rec0);
        buf.extend_from_slice(fake_jpeg);

        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), &buf).unwrap();

        let meta = parse_mobi(tmp.path()).expect("parsed mobi with cover");
        assert_eq!(meta.cover.as_deref(), Some(fake_jpeg));
    }

    #[test]
    fn test_parse_mobi_cp1252_and_subject_split() {
        let mut rec0 = vec![0u8; 16 + 232];
        rec0[16..20].copy_from_slice(b"MOBI");
        rec0[20..24].copy_from_slice(&232u32.to_be_bytes());
        rec0[28..32].copy_from_slice(&1252u32.to_be_bytes()); // CP1252
        rec0[92..96].copy_from_slice(&0x0409u32.to_be_bytes()); // en-US fallback
        rec0[128..132].copy_from_slice(&0x40u32.to_be_bytes());

        let mut exth = Vec::new();
        exth.extend_from_slice(b"EXTH");
        exth.extend_from_slice(&0u32.to_be_bytes());
        exth.extend_from_slice(&6u32.to_be_bytes());
        // Title "Café — Résumé" in CP1252
        let title_cp1252: &[u8] = b"Caf\xE9 \x97 R\xE9sum\xE9";
        exth.extend_from_slice(&503u32.to_be_bytes());
        exth.extend_from_slice(&((8 + title_cp1252.len()) as u32).to_be_bytes());
        exth.extend_from_slice(title_cp1252);
        // Semicolon-separated tags
        let tags = b"Fiction; Sci-Fi ; Fiction; Classic";
        exth.extend_from_slice(&105u32.to_be_bytes());
        exth.extend_from_slice(&((8 + tags.len()) as u32).to_be_bytes());
        exth.extend_from_slice(tags);
        // ISBN (104)
        let isbn = b"978-0-441-17271-9";
        exth.extend_from_slice(&104u32.to_be_bytes());
        exth.extend_from_slice(&((8 + isbn.len()) as u32).to_be_bytes());
        exth.extend_from_slice(isbn);
        // Rights (109)
        let rights = b"Copyright 1965";
        exth.extend_from_slice(&109u32.to_be_bytes());
        exth.extend_from_slice(&((8 + rights.len()) as u32).to_be_bytes());
        exth.extend_from_slice(rights);
        // Source (112)
        let source = b"calibre:source";
        exth.extend_from_slice(&112u32.to_be_bytes());
        exth.extend_from_slice(&((8 + source.len()) as u32).to_be_bytes());
        exth.extend_from_slice(source);
        // ASIN (113)
        let asin = b"B00B7NPRY8";
        exth.extend_from_slice(&113u32.to_be_bytes());
        exth.extend_from_slice(&((8 + asin.len()) as u32).to_be_bytes());
        exth.extend_from_slice(asin);
        let exth_len = exth.len() as u32;
        exth[4..8].copy_from_slice(&exth_len.to_be_bytes());
        rec0.extend_from_slice(&exth);

        let rec0_off = 78 + 8;
        let mut buf = vec![0u8; rec0_off];
        buf[..4].copy_from_slice(b"Book");
        buf[76..78].copy_from_slice(&1u16.to_be_bytes());
        buf[78..82].copy_from_slice(&(rec0_off as u32).to_be_bytes());
        buf.extend_from_slice(&rec0);

        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), &buf).unwrap();

        let meta = parse_mobi(tmp.path()).expect("parsed cp1252 mobi");
        assert_eq!(meta.title, "Café — Résumé");
        assert_eq!(meta.tags, vec!["Fiction", "Sci-Fi", "Classic"]);
        assert_eq!(meta.languages, vec!["en"]);
        assert_eq!(meta.isbn.as_deref(), Some("9780441172719"));
        assert_eq!(meta.identifiers.get("isbn").map(String::as_str), Some("9780441172719"));
        assert_eq!(meta.identifiers.get("asin").map(String::as_str), Some("B00B7NPRY8"));
        assert_eq!(meta.rights.as_deref(), Some("Copyright 1965"));
        assert_eq!(meta.source.as_deref(), Some("calibre:source"));
    }
}
