use axum::body::Body;
use axum::extract::{Path, Request};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

use crate::state::AppState;

include!(concat!(env!("OUT_DIR"), "/embedded_spa.rs"));

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(serve_index))
        .route("/app", get(serve_index))
        .route("/app/{*rest}", get(serve_index))
        .route("/assets/{*path}", get(serve_asset))
        .route("/vendor/{*path}", get(serve_vendor))
        .route("/favicon.svg", get(serve_favicon))
}

/// Returns true for browser-facing HTML page paths that must always render the embedded SPA
/// instead of legacy SSR templates, keeping backend JSON/file/protocol endpoints untouched.
pub fn is_spa_page_path(path: &str) -> bool {
    let p = if path.len() > 1 { path.trim_end_matches('/') } else { path };
    matches!(
        p,
        "/" | "/app"
            | "/classic"
            | "/login"
            | "/register"
            | "/me"
            | "/stats"
            | "/tasks"
            | "/search"
            | "/advsearch"
            | "/table"
            | "/author"
            | "/publisher"
            | "/category"
            | "/series"
            | "/ratings"
            | "/formats"
            | "/language"
            | "/hot"
            | "/rated"
            | "/discover"
            | "/readbooks"
            | "/unreadbooks"
            | "/archived"
            | "/downloadlist"
            | "/remote/login"
            | "/admin"
            | "/admin/view"
            | "/admin/config"
            | "/admin/dbconfig"
            | "/admin/usertable"
            | "/admin/user/new"
            | "/admin/viewconfig"
            | "/admin/mailsettings"
            | "/admin/scheduledtasks"
            | "/admin/logfile"
            | "/admin/libraries"
            | "/admin/metadata"
            | "/admin/taxonomy"
            | "/admin/duplicates"
            | "/admin/reader"
            | "/admin/perf"
            | "/admin/stats"
    ) || p.starts_with("/app/")
        || p.starts_with("/book/")
        || p.starts_with("/read/")
        || p.starts_with("/page/")
        || p.starts_with("/shelf/")
        || p.starts_with("/simpleshelf/")
        || p.starts_with("/verify/")
        || p.starts_with("/reset-password/")
        || p.starts_with("/admin/user/")
        || p.starts_with("/admin/book/")
}

fn is_backend_only_prefix(path: &str) -> bool {
    path.starts_with("/api/")
        || path.starts_with("/ajax/")
        || path.starts_with("/opds")
        || path.starts_with("/kobo")
        || path.starts_with("/kosync")
        || path.starts_with("/users/")
        || path.starts_with("/syncs/")
        || path.starts_with("/static/")
        || path.starts_with("/assets/")
        || path.starts_with("/vendor/")
        || path == "/favicon.svg"
        || path.starts_with("/fonts/")
        || path.starts_with("/reader-bg/")
        || path.starts_with("/cover/")
        || path.starts_with("/series_cover/")
        || path.starts_with("/download/")
        || path.starts_with("/show/")
        || path.starts_with("/gdrive/")
        || path.starts_with("/metadata/")
}

/// Intercepts legacy SSR GET page routes and serves the embedded Svelte 5 SPA uniformly.
pub async fn spa_page_middleware(req: Request, next: Next) -> Response {
    if (req.method() == Method::GET || req.method() == Method::HEAD)
        && is_spa_page_path(req.uri().path())
    {
        return serve_index().await;
    }
    next.run(req).await
}

/// Fallback handler: returns embedded SPA for unknown browser GET routes, 404 for backend paths.
pub async fn spa_fallback(req: Request) -> Response {
    if (req.method() == Method::GET || req.method() == Method::HEAD)
        && !is_backend_only_prefix(req.uri().path())
    {
        return serve_index().await;
    }
    StatusCode::NOT_FOUND.into_response()
}

pub async fn serve_index() -> Response {
    match get_embedded_asset("/index.html") {
        Some((mime, bytes)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, HeaderValue::from_static(mime))
            .header(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"))
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        None => (
            StatusCode::NOT_FOUND,
            "Frontend dist not embedded (run `npm --prefix frontend run build`)",
        )
            .into_response(),
    }
}

async fn serve_asset(Path(path): Path<String>) -> Response {
    let key = format!("/assets/{path}");
    match get_embedded_asset(&key) {
        Some((mime, bytes)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, HeaderValue::from_static(mime))
            .header(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            )
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_vendor(Path(path): Path<String>) -> Response {
    let key = format!("/vendor/{path}");
    match get_embedded_asset(&key) {
        Some((mime, bytes)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, HeaderValue::from_static(mime))
            .header(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=86400"),
            )
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_favicon() -> Response {
    match get_embedded_asset("/favicon.svg") {
        Some((_, bytes)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, HeaderValue::from_static("image/svg+xml"))
            .header(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=604800"),
            )
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_spa_index_present() {
        let idx = get_embedded_asset("/index.html").expect("index.html embedded");
        assert!(idx.0.starts_with("text/html"));
        let html = std::str::from_utf8(idx.1).unwrap();
        assert!(html.contains("<div id=\"app\"></div>"));
        let pdf_js = get_embedded_asset("/vendor/pdfjs/pdf.mjs").expect("pdf.mjs embedded");
        assert!(pdf_js.0.starts_with("application/javascript"));
        let pdf_worker = get_embedded_asset("/vendor/pdfjs/pdf.worker.mjs")
            .expect("pdf.worker.mjs embedded");
        assert!(pdf_worker.0.starts_with("application/javascript"));
    }

    #[test]
    fn test_spa_page_path_routing() {
        assert!(is_spa_page_path("/"));
        assert!(is_spa_page_path("/admin/logfile"));
        assert!(is_spa_page_path("/admin/config/"));
        assert!(is_spa_page_path("/book/42"));
        assert!(is_spa_page_path("/admin/book/42"));
        assert!(is_spa_page_path("/classic"));
        assert!(is_spa_page_path("/tasks"));
        assert!(is_spa_page_path("/me"));
        assert!(is_spa_page_path("/remote/login"));
        assert!(!is_spa_page_path("/api/v1/admin/logs"));
        assert!(!is_spa_page_path("/admin/logdownload/0"));
        assert!(!is_spa_page_path("/admin/debug"));
        assert!(!is_spa_page_path("/admin/alive"));
        assert!(!is_spa_page_path("/basic"));
        assert!(!is_spa_page_path("/opds/"));
        assert!(is_spa_page_path("/read/1/epub"));
        assert!(!is_spa_page_path("/show/1/epub"));
        assert!(!is_spa_page_path("/logout"));
        assert!(!is_spa_page_path("/static/favicon.ico"));
    }
}
