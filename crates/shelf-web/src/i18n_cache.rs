use std::collections::HashMap;
use std::sync::Arc;

use once_cell::sync::Lazy;
use parking_lot::RwLock;

use shelf_core::i18n::Catalog;

static CATALOGS: Lazy<RwLock<HashMap<String, Arc<Catalog>>>> =
    Lazy::new(|| RwLock::new(HashMap::new()));

/// Load and cache a gettext `.po` catalog from `cps/translations/<locale>/LC_MESSAGES/messages.po`.
pub fn catalog_for_locale(locale: &str) -> Arc<Catalog> {
    let key = shelf_core::i18n::normalize_locale(locale);
    if key.is_empty() || key == "en" {
        return Arc::new(Catalog::default());
    }
    if let Some(existing) = CATALOGS.read().get(&key) {
        return Arc::clone(existing);
    }
    let dir = shelf_core::translations_dir();
    let loaded = Arc::new(Catalog::load_for_locale(&dir, &key));
    CATALOGS.write().insert(key, Arc::clone(&loaded));
    loaded
}

/// Translate a UI string using the cached `.po` catalog for the given locale.
pub fn tr<'a>(catalog: &'a Catalog, msgid: &'a str) -> &'a str {
    catalog.tr(msgid)
}
