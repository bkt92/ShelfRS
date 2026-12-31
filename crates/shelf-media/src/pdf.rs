use std::fs;
use std::path::Path;

use regex::Regex;

use crate::BookMeta;

/// Lightweight PDF `/Info` dictionary metadata extractor (`/Title`, `/Author`, `/Subject`).
pub fn parse_pdf(path: &Path) -> Option<BookMeta> {
    let bytes = fs::read(path).ok()?;
    let limit = bytes.len().min(256 * 1024);
    let head = String::from_utf8_lossy(&bytes[..limit]);
    let tail_start = bytes.len().saturating_sub(64 * 1024);
    let tail = String::from_utf8_lossy(&bytes[tail_start..]);
    let text = format!("{head}\n{tail}");

    let mut meta = BookMeta::default();
    if let Some(title) = extract_pdf_str(&text, "Title") {
        meta.title = title;
    }
    if let Some(author) = extract_pdf_str(&text, "Author") {
        for part in author.split([',', ';']) {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                meta.authors.push(trimmed.to_string());
            }
        }
    }
    if let Some(subject) = extract_pdf_str(&text, "Subject") {
        meta.description = subject;
    }
    Some(meta)
}

fn extract_pdf_str(text: &str, key: &str) -> Option<String> {
    let re = Regex::new(&format!(r"/{key}\s*\(([^()\\]*(?:\\.[^()\\]*)*)\)")).ok()?;
    re.captures(text).and_then(|c| {
        let raw = c.get(1)?.as_str();
        let unescaped = raw
            .replace("\\(", "(")
            .replace("\\)", ")")
            .replace("\\\\", "\\");
        let trimmed = unescaped.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_parse_pdf_info_dict() {
        let sample = b"%PDF-1.4\n1 0 obj << /Title (Neuromancer) /Author (William Gibson) /Subject (Cyberpunk) >> endobj\n";
        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), sample).unwrap();
        let meta = parse_pdf(tmp.path()).expect("parsed pdf");
        assert_eq!(meta.title, "Neuromancer");
        assert_eq!(meta.authors, vec!["William Gibson"]);
        assert_eq!(meta.description, "Cyberpunk");
    }
}
