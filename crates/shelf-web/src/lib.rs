pub mod admin;
pub mod admin_extra;
pub mod auth;
pub mod basic;
pub mod csrf_mw;
pub mod editbooks;
pub mod editbooks_extra;
pub mod i18n_cache;
pub mod integrations;
pub mod kobo;
pub mod kosync;
pub mod opds;
pub mod perf_fts;
pub mod perf_mw;
pub mod rate_limit;
pub mod reader_assets;
pub mod routes;
pub mod scheduler;
pub mod spa;
pub mod spa_api;
pub mod state;
pub mod templates;
pub mod ui;
pub mod web_extra;

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::extract::Request;
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as HyperBuilder;
use hyper_util::service::TowerToHyperService;
use rustls::ServerConfig;
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::TlsAcceptor;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

pub use state::AppState;

/// Build the full Calibre-Web Axum router (API v1, OPDS XML, Basic & Theme UI, Edit/Upload, Admin, Kobo Sync).
pub fn build_router(state: AppState) -> Router {
    let static_dir = shelf_core::static_dir();
    let rl_state = state.clone();

    Router::new()
        .route("/health", get(routes::health))
        .route("/api/v1/info", get(routes::info))
        .route("/api/v1/login", post(routes::login))
        .route("/api/v1/logout", post(routes::logout))
        .route("/api/v1/me", get(routes::me))
        .route("/api/v1/books", get(routes::list_books))
        .route("/api/v1/books/{id}", get(routes::get_book))
        .route("/api/v1/authors", get(routes::list_authors))
        .route("/api/v1/tags", get(routes::list_tags))
        .route("/api/v1/series", get(routes::list_series))
        .route("/api/v1/shelves", get(routes::list_shelves).post(routes::create_shelf))
        .route("/cover/{book_id}", get(routes::get_cover))
        .route("/download/{book_id}/{format}", get(routes::download_book))
        .merge(opds::router())
        .merge(spa::router())
        .merge(spa_api::router())
        .merge(basic::router())
        .merge(ui::router())
        .merge(web_extra::router())
        .merge(editbooks::router())
        .merge(editbooks_extra::router())
        .merge(admin::router())
        .merge(admin_extra::router())
        .merge(kobo::router())
        .merge(kosync::router())
        .merge(reader_assets::router())
        .merge(perf_fts::router())
        .merge(integrations::router())
        .nest_service("/static", ServeDir::new(static_dir))
        .fallback(spa::spa_fallback)
        .layer(middleware::from_fn(spa::spa_page_middleware))
        .layer(middleware::from_fn_with_state(rl_state.clone(), csrf_mw::csrf_middleware))
        .layer(middleware::from_fn_with_state(rl_state.clone(), rate_limit_middleware))
        .layer(middleware::from_fn(perf_mw::compression_and_cache_middleware))
        .layer(middleware::from_fn_with_state(rl_state, security_headers))
        .layer(axum::extract::DefaultBodyLimit::max(25 * 1024 * 1024))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Strip reverse-proxy `X-Script-Name` prefix before routing so Calibre-Web works under subpaths (e.g. `/calibre-web`).
fn rewrite_script_name(mut req: Request) -> Request {
    let prefix = req
        .headers()
        .get("x-script-name")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty() && s.starts_with('/'));
    if let Some(ref p) = prefix {
        let path_and_query = req
            .uri()
            .path_and_query()
            .map(|pq| pq.as_str())
            .unwrap_or("/");
        if let Some(stripped) = path_and_query.strip_prefix(p.as_str()) {
            let new_pq = if stripped.is_empty() {
                "/"
            } else if stripped.starts_with('/') {
                stripped
            } else {
                path_and_query
            };
            if let Ok(new_uri) = new_pq.parse::<Uri>() {
                *req.uri_mut() = new_uri;
            }
        }
    }
    req
}

/// Sliding-window rate limiter & IP ban enforcement for auth, OPDS, Kobo, and KOSync endpoints.
async fn rate_limit_middleware(
    axum::extract::State(state): axum::extract::State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    let is_auth_or_sync = path == "/login"
        || path == "/api/v1/login"
        || path == "/register"
        || path == "/api/v1/register"
        || path == "/remote/login"
        || path == "/ajax/verify_remote_login"
        || path.starts_with("/opds")
        || path.starts_with("/kobo/")
        || path.starts_with("/kosync");

    if is_auth_or_sync {
        let peer = req
            .extensions()
            .get::<axum::extract::ConnectInfo<SocketAddr>>()
            .map(|axum::extract::ConnectInfo(a)| *a);
        let client = auth::resolve_client_ip(&state, req.headers(), peer);

        let ban_cfg = state.app_db.ipban_config();
        if ban_cfg.enabled && !auth::ip_is_whitelisted(&client, &ban_cfg.whitelist) {
            let now_ts = chrono::Utc::now().timestamp();
            if let Some(rem) = state.app_db.ipban_check_banned(&client, now_ts) {
                let msg = format!(
                    "IP temporarily banned. Try again in {}.",
                    auth::format_ban_remaining(rem)
                );
                let mut resp = if path.starts_with("/api/") {
                    auth::json_error(StatusCode::FORBIDDEN, msg)
                } else {
                    (StatusCode::FORBIDDEN, msg).into_response()
                };
                if let Ok(v) = HeaderValue::from_str(&rem.to_string()) {
                    resp.headers_mut().insert(header::RETRY_AFTER, v);
                }
                return resp;
            }
        }

        let enabled = state.config.read().config_ratelimiter;
        if enabled {
            let limit = if path == "/login" || path == "/api/v1/login" {
                Some(20)
            } else if path == "/register"
                || path == "/api/v1/register"
                || path == "/remote/login"
                || path == "/ajax/verify_remote_login"
            {
                Some(10)
            } else if path.starts_with("/opds") || path.starts_with("/kobo/") {
                Some(120)
            } else {
                None
            };
            if let Some(max_per_min) = limit {
                let bucket = format!("{client}:{}", path.split('/').nth(1).unwrap_or(""));
                if !rate_limit::check_rate_limit(&bucket, max_per_min) {
                    let mut resp =
                        (StatusCode::TOO_MANY_REQUESTS, "Rate limit exceeded").into_response();
                    resp.headers_mut()
                        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
                    return resp;
                }
            }
        }
    }
    next.run(req).await
}

async fn security_headers(
    axum::extract::State(state): axum::extract::State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let is_https = auth::is_https_request(&state, req.headers());
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    if is_https {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000"),
        );
    }
    resp
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("Shutdown signal received — stopping ShelfRS gracefully");
}

pub async fn serve(state: AppState, addr: SocketAddr) -> shelf_core::CwResult<()> {
    scheduler::spawn_scheduler(state.clone());
    let app = tower::ServiceBuilder::new()
        .map_request(rewrite_script_name)
        .service(build_router(state));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| shelf_core::CwError::Internal(format!("Bind failed on {addr}: {e}")))?;
    tracing::info!("Calibre-Web Rust server listening on http://{addr}");
    axum::serve(
        listener,
        axum::ServiceExt::<Request>::into_make_service_with_connect_info::<SocketAddr>(app),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .map_err(|e| shelf_core::CwError::Internal(format!("Server error: {e}")))?;
    Ok(())
}

/// Serve HTTPS natively using `rustls` when `-c`/`-k` or `config_certfile`/`config_keyfile` are configured.
pub async fn serve_tls(
    state: AppState,
    addr: SocketAddr,
    cert_path: &Path,
    key_path: &Path,
) -> shelf_core::CwResult<()> {
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(cert_path)
        .map_err(|e| shelf_core::CwError::Config(format!("Cannot read certfile {}: {e}", cert_path.display())))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| shelf_core::CwError::Config(format!("Invalid certfile PEM: {e}")))?;
    let key = PrivateKeyDer::from_pem_file(key_path)
        .map_err(|e| shelf_core::CwError::Config(format!("Cannot read keyfile {}: {e}", key_path.display())))?;

    let mut tls_cfg = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| shelf_core::CwError::Config(format!("TLS protocol error: {e}")))?
    .with_no_client_auth()
    .with_single_cert(certs, key)
    .map_err(|e| shelf_core::CwError::Config(format!("TLS config error: {e}")))?;
    tls_cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let acceptor = TlsAcceptor::from(Arc::new(tls_cfg));
    scheduler::spawn_scheduler(state.clone());

    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| shelf_core::CwError::Internal(format!("Bind failed on {addr}: {e}")))?;
    tracing::info!("Calibre-Web Rust server listening on https://{addr}");

    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    loop {
        let accepted = tokio::select! {
            _ = &mut shutdown => break,
            res = listener.accept() => res,
        };
        let Ok((stream, peer)) = accepted else {
            continue;
        };
        let acceptor = acceptor.clone();
        let app = app.clone();
        tokio::spawn(async move {
            let Ok(tls_stream) = acceptor.accept(stream).await else {
                return;
            };
            let io = TokioIo::new(tls_stream);
            let svc = TowerToHyperService::new(
                tower::ServiceBuilder::new().service_fn(move |mut req: hyper::Request<hyper::body::Incoming>| {
                    let mut app = app.clone();
                    req.extensions_mut().insert(axum::extract::ConnectInfo(peer));
                    async move {
                        let (parts, body) = req.into_parts();
                        let req = rewrite_script_name(axum::http::Request::from_parts(parts, axum::body::Body::new(body)));
                        tower::Service::call(&mut app, req).await
                    }
                }),
            );
            let _ = HyperBuilder::new(TokioExecutor::new())
                .serve_connection(io, svc)
                .await;
        });
    }
    Ok(())
}
