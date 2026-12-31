use std::io::Write;

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use flate2::write::GzEncoder;
use flate2::Compression;

const MIN_COMPRESS_BYTES: usize = 1024;
const MAX_COMPRESS_BYTES: usize = 4 * 1024 * 1024;

fn is_compressible_content_type(ct: &str) -> bool {
    let lower = ct.to_ascii_lowercase();
    lower.starts_with("text/")
        || lower.starts_with("application/javascript")
        || lower.starts_with("application/json")
        || lower.starts_with("application/xml")
        || lower.starts_with("application/atom+xml")
        || lower.starts_with("image/svg+xml")
}

/// Add browser `Cache-Control` for `/static/*` and fast `gzip` compression for text/JSON/CSS/JS/OPDS responses.
pub async fn compression_and_cache_middleware(req: Request, next: Next) -> Response {
    let is_static = req.uri().path().starts_with("/static/");
    let accepts_gzip = req
        .headers()
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase().contains("gzip"))
        .unwrap_or(false);

    let mut resp = next.run(req).await;

    if is_static && resp.status().is_success() && !resp.headers().contains_key(header::CACHE_CONTROL) {
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=86400"),
        );
    }

    if !accepts_gzip
        || resp.status() != StatusCode::OK
        || resp.headers().contains_key(header::CONTENT_ENCODING)
    {
        return resp;
    }

    let compressible = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(is_compressible_content_type)
        .unwrap_or(false);
    if !compressible {
        return resp;
    }

    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_COMPRESS_BYTES).await else {
        return Response::from_parts(parts, Body::empty());
    };
    if bytes.len() < MIN_COMPRESS_BYTES {
        return Response::from_parts(parts, Body::from(bytes));
    }

    let mut encoder = GzEncoder::new(Vec::with_capacity(bytes.len() / 3), Compression::fast());
    if encoder.write_all(&bytes).is_ok() {
        if let Ok(gz) = encoder.finish() {
            if gz.len() < bytes.len() {
                parts.headers.insert(
                    header::CONTENT_ENCODING,
                    HeaderValue::from_static("gzip"),
                );
                parts.headers.insert(
                    header::VARY,
                    HeaderValue::from_static("Accept-Encoding"),
                );
                parts.headers.remove(header::CONTENT_LENGTH);
                return Response::from_parts(parts, Body::from(gz));
            }
        }
    }

    Response::from_parts(parts, Body::from(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compressible_types() {
        assert!(is_compressible_content_type("text/html; charset=utf-8"));
        assert!(is_compressible_content_type("text/css"));
        assert!(is_compressible_content_type("application/javascript"));
        assert!(is_compressible_content_type("application/json"));
        assert!(is_compressible_content_type("application/atom+xml; charset=utf-8"));
        assert!(!is_compressible_content_type("image/jpeg"));
        assert!(!is_compressible_content_type("application/epub+zip"));
    }
}
