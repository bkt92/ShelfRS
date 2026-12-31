use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use shelf_core::binary_helper::{
    resolve_binary_path, SUPPORTED_CALIBRE_BINARIES, SUPPORTED_KEPUBIFY_BINARIES,
    SUPPORTED_UNRAR_BINARIES,
};
use shelf_core::{CwError, CwResult};

const CALIBREDB_LOCK_RETRY_TIMEOUT: Duration = Duration::from_secs(30);
const CALIBREDB_LOCK_RETRY_DELAY: Duration = Duration::from_secs(1);

/// Resolve `ebook-convert` executable from either explicit converter path or Calibre binaries dir.
pub fn resolve_converter_bin(converter_path: &str, binaries_dir: &str) -> Option<PathBuf> {
    let trimmed = converter_path.trim();
    if !trimmed.is_empty() {
        let p = Path::new(trimmed);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
        if let Some(found) = resolve_binary_path(trimmed, &[SUPPORTED_CALIBRE_BINARIES[0]]) {
            return Some(found);
        }
    }
    if !binaries_dir.trim().is_empty() {
        return resolve_binary_path(binaries_dir.trim(), &[SUPPORTED_CALIBRE_BINARIES[0]]);
    }
    None
}

/// Resolve `calibredb` executable from Calibre binaries directory.
pub fn resolve_calibredb_bin(binaries_dir: &str) -> Option<PathBuf> {
    resolve_binary_path(binaries_dir.trim(), &[SUPPORTED_CALIBRE_BINARIES[1]])
}

/// Resolve `kepubify` executable from configured path or directory.
pub fn resolve_kepubify_bin(kepubify_path: &str) -> Option<PathBuf> {
    resolve_binary_path(kepubify_path.trim(), SUPPORTED_KEPUBIFY_BINARIES)
}

fn boko_input_format(ext: &str) -> Option<boko::Format> {
    match ext.trim().to_ascii_lowercase().as_str() {
        "epub" | "kepub" => Some(boko::Format::Epub),
        "kfx" => Some(boko::Format::Kfx),
        "azw3" | "kf8" => Some(boko::Format::Azw3),
        "mobi" | "azw" => Some(boko::Format::Mobi),
        _ => None,
    }
}

fn boko_output_format(ext: &str) -> Option<boko::Format> {
    match ext.trim().to_ascii_lowercase().as_str() {
        "epub" => Some(boko::Format::Epub),
        "kfx" => Some(boko::Format::Kfx),
        "azw3" => Some(boko::Format::Azw3),
        "md" | "markdown" => Some(boko::Format::Markdown),
        _ => None,
    }
}

/// Formats supported natively by the built-in `boko` Rust library engine
/// (reads EPUB/KFX/AZW3/MOBI; writes KFX/AZW3/EPUB/Markdown).
pub fn boko_supports_conversion(from_ext: &str, to_ext: &str) -> bool {
    let src = from_ext.trim().to_ascii_lowercase();
    let dst = to_ext.trim().to_ascii_lowercase();
    src != dst && boko_input_format(&src).is_some() && boko_output_format(&dst).is_some()
}

/// Convert an ebook in-process using the built-in `boko` library (no external binary required).
pub fn convert_with_boko(input: &Path, from_ext: &str, output: &Path, to_ext: &str) -> CwResult<()> {
    let in_fmt = boko_input_format(from_ext).ok_or_else(|| {
        CwError::Validation(format!("boko cannot read format '{from_ext}'"))
    })?;
    let out_fmt = boko_output_format(to_ext).ok_or_else(|| {
        CwError::Validation(format!("boko cannot write format '{to_ext}'"))
    })?;
    let book = boko::Book::open_format(input, in_fmt)
        .map_err(|e| CwError::Internal(format!("boko failed opening {}: {e}", input.display())))?;
    let mut out_file = std::fs::File::create(output)
        .map_err(|e| CwError::Internal(format!("Cannot create output {}: {e}", output.display())))?;
    if let Err(e) = book.export(out_fmt, &mut out_file) {
        let _ = std::fs::remove_file(output);
        return Err(CwError::Internal(format!("boko export to {to_ext} failed: {e}")));
    }
    Ok(())
}

/// Resolve `unrar` executable from configured path or directory.
pub fn resolve_unrar_bin(unrar_path: &str) -> Option<PathBuf> {
    resolve_binary_path(unrar_path.trim(), SUPPORTED_UNRAR_BINARIES)
}

/// Convert an ebook format using Calibre's `ebook-convert` binary.
/// Mirrors `cps/tasks/convert.py`.
pub fn convert_ebook(converter_bin: &Path, input: &Path, output: &Path) -> CwResult<()> {
    if !converter_bin.is_file() {
        return Err(CwError::Config(format!(
            "Calibre ebook-convert not found at {}",
            converter_bin.display()
        )));
    }
    let out = Command::new(converter_bin)
        .arg(input)
        .arg(output)
        .output()
        .map_err(|e| CwError::Internal(format!("Failed to run ebook-convert: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(CwError::Internal(format!(
            "ebook-convert exited with status {}: {}",
            out.status,
            stderr.trim()
        )));
    }
    Ok(())
}

/// Convert EPUB to KEPUB using `kepubify` (`kepubify <input> -o <output_dir> -i`).
/// Mirrors `cps/tasks/convert.py:_convert_kepubify`.
pub fn convert_epub_to_kepub(kepubify_bin: &Path, input: &Path, output_dir: &Path, target_path: &Path) -> CwResult<()> {
    if !kepubify_bin.is_file() {
        return Err(CwError::Config(format!(
            "kepubify binary not found at {}",
            kepubify_bin.display()
        )));
    }
    let out = Command::new(kepubify_bin)
        .arg(input)
        .arg("-o")
        .arg(output_dir)
        .arg("-i")
        .output()
        .map_err(|e| CwError::Internal(format!("Failed to run kepubify: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(CwError::Internal(format!(
            "kepubify exited with status {}: {}",
            out.status,
            stderr.trim()
        )));
    }

    // kepubify names output `<stem>.kepub.epub`; move/rename to `<target_path>` if needed.
    if !target_path.is_file() {
        let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("book");
        let generated = output_dir.join(format!("{stem}.kepub.epub"));
        let generated_alt = output_dir.join(format!("{stem}.kepub"));
        if generated.is_file() {
            std::fs::rename(&generated, target_path)
                .or_else(|_| std::fs::copy(&generated, target_path).map(|_| ()))?;
        } else if generated_alt.is_file() && generated_alt != target_path {
            std::fs::rename(&generated_alt, target_path)
                .or_else(|_| std::fs::copy(&generated_alt, target_path).map(|_| ()))?;
        }
    }
    Ok(())
}

/// Run `calibredb` with lock retry matching `cps/embed_helper.py:run_calibredb`.
pub fn run_calibredb(calibredb_bin: &Path, args: &[&str], override_db_path: Option<&Path>) -> CwResult<String> {
    if !calibredb_bin.is_file() {
        return Err(CwError::Config(format!(
            "calibredb not found at {}",
            calibredb_bin.display()
        )));
    }
    let deadline = Instant::now() + CALIBREDB_LOCK_RETRY_TIMEOUT;
    loop {
        let mut cmd = Command::new(calibredb_bin);
        cmd.args(args);
        if let Some(db_path) = override_db_path {
            cmd.env("CALIBRE_OVERRIDE_DATABASE_PATH", db_path);
        }
        let out = cmd
            .output()
            .map_err(|e| CwError::Internal(format!("Failed to run calibredb: {e}")))?;
        let stderr = String::from_utf8_lossy(&out.stderr);
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
        }
        let lock_busy = stderr.contains("calibre-server") && !stderr.contains("Traceback");
        if !lock_busy || Instant::now() >= deadline {
            return Err(CwError::Internal(format!(
                "calibredb exited with status {}: {}",
                out.status,
                stderr.trim()
            )));
        }
        std::thread::sleep(CALIBREDB_LOCK_RETRY_DELAY);
    }
}

/// Embed latest metadata from `metadata.db` back into ebook files via `calibredb embed_metadata`.
pub fn embed_metadata(binaries_dir: &str, library_dir: &Path, book_id: i64, override_db_path: Option<&Path>) -> CwResult<()> {
    let Some(bin) = resolve_calibredb_bin(binaries_dir) else {
        return Err(CwError::Config("calibredb binary is not configured".into()));
    };
    let lib = library_dir.to_string_lossy();
    let id_str = book_id.to_string();
    run_calibredb(
        &bin,
        &["embed_metadata", "--with-library", &lib, &id_str],
        override_db_path,
    )?;
    Ok(())
}

/// Extract first image cover from a `.cbr` (RAR) archive using `unrar` binary.
pub fn extract_cbr_cover(unrar_dir: &str, cbr_path: &Path) -> Option<Vec<u8>> {
    extract_cbr_page(unrar_dir, cbr_path, 0).map(|(bytes, _)| bytes)
}

/// Extract a 0-indexed image page from a `.cbr` (RAR) archive using `unrar`.
pub fn extract_cbr_page(unrar_dir: &str, cbr_path: &Path, page: usize) -> Option<(Vec<u8>, &'static str)> {
    let bin = resolve_unrar_bin(unrar_dir)?;
    let list_out = Command::new(&bin)
        .arg("vb")
        .arg(cbr_path)
        .output()
        .ok()?;
    if !list_out.status.success() {
        return None;
    }
    let listing = String::from_utf8_lossy(&list_out.stdout);
    let mut images: Vec<&str> = listing
        .lines()
        .map(str::trim)
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            ["jpg", "jpeg", "png", "webp", "gif"]
                .iter()
                .any(|ext| l.ends_with(&format!(".{ext}")))
        })
        .collect();
    images.sort();
    let target = *images.get(page)?;
    let img_out = Command::new(&bin)
        .args(["p", "-inul"])
        .arg(cbr_path)
        .arg(target)
        .output()
        .ok()?;
    if img_out.status.success() && !img_out.stdout.is_empty() {
        let lower = target.to_ascii_lowercase();
        let mime = if lower.ends_with(".png") {
            "image/png"
        } else if lower.ends_with(".webp") {
            "image/webp"
        } else if lower.ends_with(".gif") {
            "image/gif"
        } else {
            "image/jpeg"
        };
        Some((img_out.stdout, mime))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_missing_binaries_returns_none() {
        assert!(resolve_converter_bin("", "").is_none());
        assert!(resolve_calibredb_bin("/nonexistent/dir").is_none());
        assert!(resolve_kepubify_bin("/nonexistent/kepubify").is_none());
        assert!(resolve_unrar_bin("/nonexistent/unrar").is_none());
    }

    #[test]
    fn test_boko_supported_conversions() {
        assert!(boko_supports_conversion("epub", "kfx"));
        assert!(boko_supports_conversion("epub", "azw3"));
        assert!(boko_supports_conversion("kfx", "epub"));
        assert!(boko_supports_conversion("mobi", "epub"));
        assert!(boko_supports_conversion("azw3", "md"));
        assert!(!boko_supports_conversion("pdf", "epub"));
        assert!(!boko_supports_conversion("epub", "pdf"));
        assert!(!boko_supports_conversion("epub", "txt"));
        assert!(!boko_supports_conversion("epub", "epub"));
    }

    #[test]
    fn test_boko_builtin_epub_convert_roundtrip() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("sample.epub");
        {
            let f = std::fs::File::create(&epub_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let stored = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            let deflated = zip::write::SimpleFileOptions::default();
            zw.start_file("mimetype", stored).unwrap();
            zw.write_all(b"application/epub+zip").unwrap();
            zw.start_file("META-INF/container.xml", deflated).unwrap();
            zw.write_all(br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
            zw.start_file("OEBPS/content.opf", deflated).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:uuid:11111111-1111-1111-1111-111111111111</dc:identifier><dc:title>Boko Test</dc:title><dc:language>en</dc:language><dc:creator>Tester</dc:creator></metadata><manifest><item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/></manifest><spine toc="ncx"><itemref idref="ch1"/></spine></package>"#).unwrap();
            zw.start_file("OEBPS/toc.ncx", deflated).unwrap();
            zw.write_all(br#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head/><docTitle><text>Boko Test</text></docTitle><navMap><navPoint id="n1" playOrder="1"><navLabel><text>Chapter 1</text></navLabel><content src="ch1.xhtml"/></navPoint></navMap></ncx>"#).unwrap();
            zw.start_file("OEBPS/ch1.xhtml", deflated).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Ch1</title></head><body><h1>Chapter 1</h1><p>Hello from built-in boko!</p></body></html>"#).unwrap();
            zw.finish().unwrap();
        }
        let kfx_out = dir.path().join("sample.kfx");
        convert_with_boko(&epub_path, "epub", &kfx_out, "kfx").unwrap();
        assert!(std::fs::metadata(&kfx_out).unwrap().len() > 0);

        let azw3_out = dir.path().join("sample.azw3");
        convert_with_boko(&epub_path, "epub", &azw3_out, "azw3").unwrap();
        assert!(std::fs::metadata(&azw3_out).unwrap().len() > 0);

        let md_out = dir.path().join("sample.md");
        convert_with_boko(&epub_path, "epub", &md_out, "md").unwrap();
        let md = std::fs::read_to_string(&md_out).unwrap();
        assert!(md.contains("Hello from built-in boko!"));
    }
}
