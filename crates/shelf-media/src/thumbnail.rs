use std::path::{Path, PathBuf};
use std::process::Command;

/// Resize & cache a book cover thumbnail to disk using ImageMagick `convert` if installed,
/// falling back cleanly to the original cover path when ImageMagick is unavailable.
/// Mirrors `cps/tasks/thumbnail.py`.
pub fn get_or_create_thumbnail(
    original_cover: &Path,
    cache_root: &Path,
    book_id: i64,
    resolution: &str,
) -> PathBuf {
    let (size_arg, key) = match resolution.trim().to_ascii_lowercase().as_str() {
        "sm" | "small" | "90" => ("90x135>", "sm"),
        "md" | "medium" | "240" => ("240x360>", "md"),
        "lg" | "large" | "480" => ("480x720>", "lg"),
        _ => return original_cover.to_path_buf(),
    };
    if !original_cover.is_file() {
        return original_cover.to_path_buf();
    }
    let thumb_dir = cache_root.join("thumbnails");
    let thumb_path = thumb_dir.join(format!("cover_{book_id}_{key}.jpg"));
    if thumb_path.is_file() {
        if let (Ok(orig_m), Ok(th_m)) = (
            std::fs::metadata(original_cover).and_then(|m| m.modified()),
            std::fs::metadata(&thumb_path).and_then(|m| m.modified()),
        ) {
            if th_m >= orig_m {
                return thumb_path;
            }
        } else {
            return thumb_path;
        }
    }
    if std::fs::create_dir_all(&thumb_dir).is_err() {
        return original_cover.to_path_buf();
    }
    let status = Command::new("convert")
        .arg(original_cover)
        .args(["-thumbnail", size_arg, "-strip", "-quality", "85"])
        .arg(&thumb_path)
        .status();
    if matches!(status, Ok(s) if s.success()) && thumb_path.is_file() {
        thumb_path
    } else {
        original_cover.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_unknown_resolution_returns_original() {
        let dir = TempDir::new().unwrap();
        let orig = dir.path().join("cover.jpg");
        std::fs::write(&orig, b"IMG").unwrap();
        assert_eq!(get_or_create_thumbnail(&orig, dir.path(), 1, "og"), orig);
    }
}
