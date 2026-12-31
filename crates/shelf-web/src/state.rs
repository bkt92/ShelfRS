use std::sync::Arc;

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
}
