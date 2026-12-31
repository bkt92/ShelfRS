use std::path::{Path, PathBuf};

#[cfg(windows)]
pub const SUPPORTED_UNRAR_BINARIES: &[&str] = &["unRAR.exe", "unrar.exe"];
#[cfg(not(windows))]
pub const SUPPORTED_UNRAR_BINARIES: &[&str] = &["unrar", "unrar-free", "unrar-nonfree"];

#[cfg(windows)]
pub const SUPPORTED_KEPUBIFY_BINARIES: &[&str] = &["kepubify-windows-64Bit.exe"];
#[cfg(not(windows))]
pub const SUPPORTED_KEPUBIFY_BINARIES: &[&str] =
    &["kepubify-linux-64bit", "kepubify-linux-32bit", "kepubify"];

#[cfg(windows)]
pub const SUPPORTED_CALIBRE_BINARIES: &[&str] = &["ebook-convert.exe", "calibredb.exe"];
#[cfg(not(windows))]
pub const SUPPORTED_CALIBRE_BINARIES: &[&str] = &["ebook-convert", "calibredb"];

/// Resolve an executable binary from a configured path or directory.
/// Mirrors `cps/binary_helper.py:resolve_binary_path`.
pub fn resolve_binary_path(configured_path: &str, binary_names: &[&str]) -> Option<PathBuf> {
    if configured_path.is_empty() {
        return None;
    }

    let path = Path::new(configured_path);
    if path.is_file() && is_executable(path) {
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let name = real
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        if binary_names.iter().any(|b| b.to_lowercase() == name) {
            return Some(path.to_path_buf());
        }
        return None;
    }

    if path.is_dir() {
        for binary_name in binary_names {
            let candidate = path.join(binary_name);
            if candidate.is_file() && is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }

    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| (m.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub fn autodetect_calibre_dir() -> String {
    let candidates = ["/opt/calibre", "/usr/local/bin", "/usr/bin"];
    for dir in candidates {
        let p = Path::new(dir);
        if SUPPORTED_CALIBRE_BINARIES
            .iter()
            .all(|b| p.join(b).is_file() && is_executable(&p.join(b)))
        {
            return dir.to_string();
        }
    }
    String::new()
}

pub fn autodetect_unrar_dir() -> String {
    let candidates = ["/usr/bin", "/usr/local/bin"];
    for dir in candidates {
        if resolve_binary_path(dir, SUPPORTED_UNRAR_BINARIES).is_some() {
            return dir.to_string();
        }
    }
    String::new()
}

pub fn autodetect_kepubify_dir() -> String {
    let candidates = ["/opt/kepubify", "/usr/local/bin", "/usr/bin"];
    for dir in candidates {
        if resolve_binary_path(dir, SUPPORTED_KEPUBIFY_BINARIES).is_some() {
            return dir.to_string();
        }
    }
    String::new()
}
