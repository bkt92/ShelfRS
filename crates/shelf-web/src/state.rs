use std::sync::Arc;

use axum::http::{header, HeaderMap};
use parking_lot::RwLock;

use shelf_auth::{Fernet, SessionManager};
use shelf_core::AppConfig;
use shelf_db::{AppDb, CalibreDb};
use shelf_services::TaskWorker;

#[derive(Clone)]
pub struct AppState {
    pub app_db: AppDb,
    pub calibre_db: Arc<RwLock<Option<CalibreDb>>>,
    pub config: Arc<RwLock<AppConfig>>,
    pub fernet: Fernet,
    pub sessions: SessionManager,
    pub cookie_name: String,
    pub tasks: TaskWorker,
    pub reconnect_enabled: bool,
}

impl AppState {
    pub fn current_calibre_db(&self) -> Option<CalibreDb> {
        self.calibre_db.read().clone()
    }

    /// Returns the configured Public URL (without trailing slash) if set,
    /// otherwise derives the base URL from forwarded/host request headers.
    pub fn effective_base_url(&self, headers: &HeaderMap) -> String {
        let configured = self.app_db.public_url();
        if !configured.is_empty() {
            return configured;
        }
        let host = headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
            .and_then(|v| v.to_str().ok())
            .map(|s| s.split(',').next().unwrap_or(s).trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("localhost:8083");
        let proto = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.split(',').next().unwrap_or(s).trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("http");
        format!("{proto}://{host}")
    }
}
