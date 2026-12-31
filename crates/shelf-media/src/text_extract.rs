//! Pure-Rust ebook text extractor for local SQLite FTS5 full-text search.
//! Supports: EPUB/KEPUB, FB2, TXT, MD, HTML/HTM, and PDF (FlateDecode Tj/TJ streams).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use flate2::read::ZlibDecoder;
use regex::Regex;
use zip::ZipArchive;

/// Default maximum plain-text bytes indexed per book to keep FTS DB compact and snappy.
pub const MAX_EXTRACTED_TEXT_BYTES: usize = 2 * 1024 * 1024;

/// Extract plain searchable text from a book file by format extension.
pub fn extract_book_text(path: &Path, format: &str, max_bytes: usize) -> String {
    let ext = format.trim_start_matches('.').to_ascii_lowercase();
    let raw = match ext.as_str() {
        "epub" | "kepub" => extract_epub_text(path, max_bytes),
        "fb2" => std::fs::read(path)
            .ok()
            .map(|b| strip_markup_to_text(&String::from_utf8_lossy(&b)))
            .unwrap_or_default(),
        "txt" | "md" | "markdown" => std::fs::read(path)
            .ok()
            .map(|b| normalize_whitespace(&String::from_utf8_lossy(&b)))
            .unwrap_or_default(),
        "html" | "htm" | "xhtml" => std::fs::read(path)
            .ok()
            .map(|b| strip_markup_to_text(&String::from_utf8_lossy(&b)))
            .unwrap_or_default(),
        "pdf" => extract_pdf_text(path, max_bytes),
        _ => String::new(),
    };
    truncate_utf8(&raw, max_bytes)
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn decode_basic_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
}

fn normalize_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_markup_to_text(raw: &str) -> String {
    let mut s = raw.to_string();
    if let Ok(re) = Regex::new(r"(?is)<(script|style|head|svg)[^>]*>.*?</(script|style|head|svg)>") {
        s = re.replace_all(&s, " ").into_owned();
    }
    if let Ok(re) = Regex::new(r"<[^>]+>") {
        s = re.replace_all(&s, " ").into_owned();
    }
    normalize_whitespace(&decode_basic_entities(&s))
}

fn extract_epub_text(path: &Path, max_bytes: usize) -> String {
    let Ok(file) = File::open(path) else {
        return String::new();
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return String::new();
    };
    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| {
            let entry = zip.by_index(i).ok()?;
            let name = entry.name().to_string();
            let lower = name.to_ascii_lowercase();
            let is_doc = lower.ends_with(".xhtml") || lower.ends_with(".html") || lower.ends_with(".htm");
            let skip = lower.contains("toc.") || lower.contains("nav.");
            if is_doc && !skip { Some(name) } else { None }
        })
        .collect();
    names.sort();

    let mut out = String::new();
    for name in names {
        if out.len() >= max_bytes {
            break;
        }
        let Ok(mut entry) = zip.by_name(&name) else {
            continue;
        };
        let mut buf = String::new();
        if entry.read_to_string(&mut buf).is_ok() {
            let txt = strip_markup_to_text(&buf);
            if !txt.is_empty() {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(&txt);
            }
        }
    }
    out
}

fn extract_pdf_literal_strings(stream_text: &str, out: &mut String, max_bytes: usize) {
    let bytes = stream_text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && out.len() < max_bytes {
        if bytes[i] == b'(' {
            i += 1;
            let mut depth = 1usize;
            let mut chunk = Vec::new();
            while i < bytes.len() && depth > 0 {
                let b = bytes[i];
                if b == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                    match bytes[i] {
                        b'n' => chunk.push(b'\n'),
                        b'r' => chunk.push(b'\r'),
                        b't' => chunk.push(b'\t'),
                        other => chunk.push(other),
                    }
                } else if b == b'(' {
                    depth += 1;
                    chunk.push(b);
                } else if b == b')' {
                    depth -= 1;
                    if depth > 0 {
                        chunk.push(b);
                    }
                } else {
                    chunk.push(b);
                }
                i += 1;
            }
            if !chunk.is_empty() {
                let piece = String::from_utf8_lossy(&chunk);
                if piece.chars().any(|c| c.is_alphanumeric()) {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(piece.trim());
                }
            }
        } else {
            i += 1;
        }
    }
}

fn extract_pdf_text(path: &Path, max_bytes: usize) -> String {
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    let mut out = String::new();
    let mut pos = 0usize;
    while pos < bytes.len() && out.len() < max_bytes {
        let Some(rel_start) = bytes[pos..].windows(6).position(|w| w == b"stream") else {
            break;
        };
        let s_start = pos + rel_start + 6;
        let data_start = if bytes.get(s_start) == Some(&b'\r') && bytes.get(s_start + 1) == Some(&b'\n') {
            s_start + 2
        } else if bytes.get(s_start) == Some(&b'\n') || bytes.get(s_start) == Some(&b'\r') {
            s_start + 1
        } else {
            pos = s_start;
            continue;
        };
        let Some(rel_end) = bytes[data_start..].windows(9).position(|w| w == b"endstream") else {
            break;
        };
        let stream_data = &bytes[data_start..data_start + rel_end];
        let trimmed = stream_data.strip_suffix(b"\r\n").or_else(|| stream_data.strip_suffix(b"\n")).unwrap_or(stream_data);
        pos = data_start + rel_end + 9;

        // Try zlib inflate first (FlateDecode), otherwise inspect raw if it contains Tj/TJ
        let mut inflated = Vec::new();
        let mut dec = ZlibDecoder::new(trimmed);
        let text_bytes: &[u8] = if dec.read_to_end(&mut inflated).is_ok() && !inflated.is_empty() {
            &inflated
        } else {
            trimmed
        };
        if text_bytes.windows(2).any(|w| w == b"Tj" || w == b"TJ") {
            let txt = String::from_utf8_lossy(text_bytes);
            extract_pdf_literal_strings(&txt, &mut out, max_bytes);
        }
    }
    normalize_whitespace(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::write::SimpleFileOptions;

    #[test]
    fn test_strip_markup_and_extract_epub() {
        let mut tmp = NamedTempFile::new().unwrap();
        {
            let mut z = zip::ZipWriter::new(&mut tmp);
            z.start_file("OEBPS/ch1.xhtml", SimpleFileOptions::default()).unwrap();
            z.write_all(b"<html><head><style>p{color:red}</style></head><body><h1>Xin ch&agrave;o</h1><p>Arrakis desert planet Dune.</p></body></html>").unwrap();
            z.finish().unwrap();
        }
        let text = extract_book_text(tmp.path(), "epub", 10_000);
        assert!(text.contains("Arrakis desert planet Dune."));
        assert!(!text.contains("color:red"));
    }

    #[test]
    fn test_extract_txt() {
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(b"Hello   world\n\nRust full text search!").unwrap();
        let text = extract_book_text(tmp.path(), "txt", 10_000);
        assert_eq!(text, "Hello world Rust full text search!");
    }
}
