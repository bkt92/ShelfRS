use std::fs::File;
use std::io::Read;
use std::path::Path;

use zip::ZipArchive;

use crate::BookMeta;

const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif"];

/// Extract first image as cover from CBZ/CBT comic archives.
/// Mirrors `cps/comic.py`.
pub fn parse_comic(path: &Path, ext: &str) -> Option<BookMeta> {
    let mut meta = BookMeta::default();
    match ext {
        "cbz" => {
            let file = File::open(path).ok()?;
            let mut zip = ZipArchive::new(file).ok()?;
            let mut pages: Vec<String> = (0..zip.len())
                .filter_map(|i| zip.by_index(i).ok().map(|e| e.name().to_string()))
                .filter(|n| is_image_name(n))
                .collect();
            pages.sort();
            if let Some(first) = pages.first() {
                if let Ok(mut entry) = zip.by_name(first) {
                    let mut buf = Vec::new();
                    if entry.read_to_end(&mut buf).is_ok() {
                        meta.cover = Some(buf);
                    }
                }
            }
        }
        "cbt" => {
            let file = File::open(path).ok()?;
            let mut archive = tar::Archive::new(file);
            for entry in archive.entries().ok()?.flatten() {
                let p = entry.path().ok()?.to_string_lossy().to_string();
                if is_image_name(&p) {
                    let mut buf = Vec::new();
                    let mut e = entry;
                    if e.read_to_end(&mut buf).is_ok() {
                        meta.cover = Some(buf);
                        break;
                    }
                }
            }
        }
        _ => {}
    }
    Some(meta)
}

fn is_image_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    IMAGE_EXTS.iter().any(|ext| lower.ends_with(&format!(".{ext}")))
}

/// Extract a specific 0-indexed page image from a CBZ or CBT archive.
pub fn get_comic_page(path: &Path, ext: &str, page: usize) -> Option<(Vec<u8>, &'static str)> {
    match ext.to_ascii_lowercase().as_str() {
        "cbz" => {
            let file = File::open(path).ok()?;
            let mut zip = ZipArchive::new(file).ok()?;
            let mut pages: Vec<String> = (0..zip.len())
                .filter_map(|i| zip.by_index(i).ok().map(|e| e.name().to_string()))
                .filter(|n| is_image_name(n))
                .collect();
            pages.sort();
            let name = pages.get(page)?;
            let mut entry = zip.by_name(name).ok()?;
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).ok()?;
            Some((buf, image_mime(name)))
        }
        "cbt" => {
            let file = File::open(path).ok()?;
            let mut archive = tar::Archive::new(file);
            let mut idx = 0usize;
            for entry in archive.entries().ok()?.flatten() {
                let p = entry.path().ok()?.to_string_lossy().to_string();
                if is_image_name(&p) {
                    if idx == page {
                        let mut buf = Vec::new();
                        let mut e = entry;
                        e.read_to_end(&mut buf).ok()?;
                        return Some((buf, image_mime(&p)));
                    }
                    idx += 1;
                }
            }
            None
        }
        _ => None,
    }
}

fn image_mime(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else {
        "image/jpeg"
    }
}
