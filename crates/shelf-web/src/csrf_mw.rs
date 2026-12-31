use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::{header, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use regex::Regex;
use std::sync::LazyLock;

use crate::auth::{csrf_token_for_headers, extract_cookie, verify_csrf_token_for_headers};
use crate::state::AppState;

static POST_FORM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(<form\b[^>]*\bmethod\s*=\s*["']?post["']?[^>]*>)"#).unwrap());

const MAX_CSRF_FORM_BYTES: usize = 1024 * 1024; // 1 MiB cap for URL-encoded form inspection
const MAX_HTML_INJECT_BYTES: usize = 4 * 1024 * 1024;

/// Paths exempt from CSRF enforcement (mirrors Flask-WTF exemptions in Python Calibre-Web).
fn is_csrf_exempt_path(path: &str) -> bool {
    path.starts_with("/api/v1/")
        || path.starts_with("/opds")
        || path.starts_with("/kobo/")
        || path == "/health"
        || path == "/login"
        || path == "/register"
        || path == "/remote/login"
        || path == "/watch/callback"
        || path == "/gdrive/watch/callback"
        || path == "/healthcheck"
        || path.starts_with("/users/")
        || path.starts_with("/syncs/")
        || path.starts_with("/kosync/")
}

fn is_same_origin(headers: &axum::http::HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let stripped = origin
            .strip_prefix("https://")
            .or_else(|| origin.strip_prefix("http://"))
            .unwrap_or(origin);
        return stripped.eq_ignore_ascii_case(host);
    }
    if let Some(referer) = headers.get(header::REFERER).and_then(|v| v.to_str().ok()) {
        let stripped = referer
            .strip_prefix("https://")
            .or_else(|| referer.strip_prefix("http://"))
            .unwrap_or(referer);
        let ref_host = stripped.split('/').next().unwrap_or(stripped);
        return ref_host.eq_ignore_ascii_case(host);
    }
    false
}

/// Inject `<meta name="csrf-token">`, hidden `csrf_token` inputs into every POST `<form>`,
/// and a tiny same-origin `fetch` header hook into rendered HTML responses.
pub fn inject_csrf_into_html(html: &str, token: &str) -> String {
    let mut out = if let Some(pos) = html.find("</head>") {
        let mut s = String::with_capacity(html.len() + 512);
        s.push_str(&html[..pos]);
        s.push_str(r#"<meta name="csrf-token" content=""#);
        s.push_str(token);
        s.push_str(r#"">"#);
        s.push_str(&html[pos..]);
        s
    } else {
        html.to_string()
    };

    // Fast path: skip regex scan when there are no forms or no POST hint in the HTML.
    if out.contains("<form") && (out.contains("post") || out.contains("POST")) && POST_FORM_RE.is_match(&out) {
        let hidden = format!(r#"$1<input type="hidden" name="csrf_token" value="{token}">"#);
        out = POST_FORM_RE.replace_all(&out, hidden.as_str()).into_owned();
    }

    if let Some(pos) = out.rfind("</body>") {
        let script = r#"<script>(function(){var m=document.querySelector('meta[name="csrf-token"]');if(!m||!window.fetch)return;var t=m.content,f=window.fetch;window.fetch=function(u,o){o=o||{};var md=(o.method||'GET').toUpperCase();if(md!=='GET'&&md!=='HEAD'&&md!=='OPTIONS'){var h=new Headers(o.headers||{});if(!h.has('X-CSRFToken'))h.set('X-CSRFToken',t);o.headers=h;}return f(u,o);};})();</script>"#;
        out.insert_str(pos, script);
    }

    out
}

fn extract_form_csrf_token(body: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(body).ok()?;
    for pair in s.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "csrf_token" {
                return Some(shelf_core::escape::unquote_plus(v));
            }
        }
    }
    None
}

/// Middleware enforcing CSRF protection on cookie-authenticated browser mutations
/// while injecting CSRF tokens into rendered HTML forms and `<meta>`.
pub async fn csrf_middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let req_headers = req.headers().clone();
    let csrf_tok = csrf_token_for_headers(&state, &req_headers);

    let is_mutation = matches!(method, Method::POST | Method::PUT | Method::DELETE | Method::PATCH);
    let has_session_cookie = extract_cookie(&req_headers, &state.cookie_name).is_some();
    let has_basic_auth = req_headers.contains_key(header::AUTHORIZATION);

    let req = if is_mutation && has_session_cookie && !has_basic_auth && !is_csrf_exempt_path(&path) {
        // Fast path: valid `X-CSRFToken` header.
        if verify_csrf_token_for_headers(&state, &req_headers, None) {
            req
        } else {
            let ct = req_headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ct.starts_with("application/x-www-form-urlencoded") {
                let (parts, body) = req.into_parts();
                let Ok(bytes) = to_bytes(body, MAX_CSRF_FORM_BYTES).await else {
                    return (StatusCode::PAYLOAD_TOO_LARGE, "Form body too large").into_response();
                };
                let form_tok = extract_form_csrf_token(&bytes);
                if !verify_csrf_token_for_headers(&state, &req_headers, form_tok.as_deref()) {
                    return (StatusCode::FORBIDDEN, "CSRF token missing or invalid").into_response();
                }
                Request::from_parts(parts, Body::from(bytes))
            } else {
                // For multipart uploads or JSON AJAX calls from browser forms without X-CSRFToken,
                // require same-origin Origin/Referer header so we don't buffer large uploads.
                if !is_same_origin(&req_headers) {
                    return (StatusCode::FORBIDDEN, "CSRF token missing or invalid").into_response();
                }
                req
            }
        }
    } else {
        req
    };

    let resp = next.run(req).await;

    let is_html = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|ct| ct.to_ascii_lowercase().starts_with("text/html"))
        .unwrap_or(false);

    if is_html && resp.status().is_success() {
        let (mut parts, body) = resp.into_parts();
        if let Ok(bytes) = to_bytes(body, MAX_HTML_INJECT_BYTES).await {
            if let Ok(html) = std::str::from_utf8(&bytes) {
                let injected = inject_csrf_into_html(html, &csrf_tok);
                parts.headers.remove(header::CONTENT_LENGTH);
                return Response::from_parts(parts, Body::from(injected));
            }
            return Response::from_parts(parts, Body::from(bytes));
        }
        return (StatusCode::INTERNAL_SERVER_ERROR, "HTML response too large").into_response();
    }

    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inject_csrf_into_html() {
        let src = r#"<html><head><title>T</title></head><body><form action="/x" method="post"><button>Go</button></form><form method="get"></form></body></html>"#;
        let out = inject_csrf_into_html(src, "tok-123");
        assert!(out.contains(r#"<meta name="csrf-token" content="tok-123">"#));
        assert!(out.contains(r#"<input type="hidden" name="csrf_token" value="tok-123">"#));
        assert_eq!(out.matches(r#"<meta name="csrf-token" content="tok-123">"#).count(), 1);
        assert_eq!(out.matches(r#"<input type="hidden" name="csrf_token" value="tok-123">"#).count(), 1); // 1 POST form (GET untouched)
    }

    #[test]
    fn test_extract_form_csrf_token() {
        assert_eq!(
            extract_form_csrf_token(b"name=foo&csrf_token=abc%2B123&x=1").as_deref(),
            Some("abc+123")
        );
        assert_eq!(extract_form_csrf_token(b"name=foo&bar=baz"), None);
    }

    #[test]
    fn test_csrf_exempt_paths() {
        assert!(is_csrf_exempt_path("/opds/books"));
        assert!(is_csrf_exempt_path("/kobo/abc/v1/library/sync"));
        assert!(is_csrf_exempt_path("/api/v1/login"));
        assert!(!is_csrf_exempt_path("/shelf/create"));
        assert!(!is_csrf_exempt_path("/admin/config"));
    }
}
