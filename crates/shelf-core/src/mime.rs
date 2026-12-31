/// Map ebook/audio/web file extensions to MIME types matching `cps/__init__.py`.
pub fn mime_for_extension(ext: &str) -> &'static str {
    let clean = ext.trim_start_matches('.').to_ascii_lowercase();
    match clean.as_str() {
        "xhtml" => "application/xhtml+xml",
        "epub" | "kepub" => "application/epub+zip",
        "fb2" => "application/fb2+zip",
        "mobi" | "azw" | "azw3" => "application/x-mobipocket-ebook",
        "prc" => "application/octet-stream",
        "pdf" => "application/pdf",
        "txt" => "text/plain; charset=utf-8",
        "html" | "htm" => "text/html; charset=utf-8",
        "xml" => "application/xml",
        "cbr" => "application/x-cbr",
        "cbz" => "application/x-cbz",
        "cbt" => "application/x-tar",
        "cb7" => "application/x-7z-compressed",
        "djv" | "djvu" => "image/vnd.djvu",
        "mpeg" => "application/mpeg",
        "mp3" => "audio/mpeg",
        "m4a" | "m4b" => "audio/x-m4a",
        "aac" => "audio/x-hx-aac-adts",
        "ac3" => "audio/vnd.dolby.dd-raw",
        "asf" => "video/x-ms-asf",
        "ogg" => "audio/ogg",
        "oga" => "application/ogg",
        "opus" => "audio/opus",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "css" => "text/css",
        "js" => "text/javascript",
        "lit" => "application/x-ms-reader",
        "rtf" => "text/rtf",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

pub fn mime_for_path(path: &str) -> String {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let mapped = mime_for_extension(ext);
    if mapped != "application/octet-stream" {
        return mapped.to_string();
    }
    mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string()
}
