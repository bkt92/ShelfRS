use std::collections::HashMap;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};

const CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_CACHE_ENTRIES: usize = 512;

static BASIC_CACHE: Lazy<Mutex<HashMap<[u8; 32], Instant>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

fn cache_key(username: &str, password: &str, stored_hash: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(username.to_ascii_lowercase().as_bytes());
    hasher.update(b":");
    hasher.update(password.as_bytes());
    hasher.update(b":");
    hasher.update(stored_hash.as_bytes());
    hasher.finalize().into()
}

/// Verify password with a 60s in-memory cache keyed by SHA-256(user:pass:stored_hash).
/// Dramatically accelerates repeated OPDS HTTP Basic Auth requests without weakening storage security.
pub fn verify_password_cached(username: &str, password: &str, stored_hash: &str) -> bool {
    let key = cache_key(username, password, stored_hash);
    let now = Instant::now();
    {
        let mut cache = BASIC_CACHE.lock();
        if let Some(&exp) = cache.get(&key) {
            if exp > now {
                return true;
            }
            cache.remove(&key);
        }
    }
    let ok = crate::password::verify_password(password, stored_hash);
    if ok {
        let mut cache = BASIC_CACHE.lock();
        if cache.len() >= MAX_CACHE_ENTRIES {
            cache.retain(|_, &mut exp| exp > now);
            if cache.len() >= MAX_CACHE_ENTRIES {
                cache.clear();
            }
        }
        cache.insert(key, now + CACHE_TTL);
    }
    ok
}
