use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use parking_lot::Mutex;

const WINDOW: Duration = Duration::from_secs(60);

static BUCKETS: Lazy<Mutex<HashMap<String, VecDeque<Instant>>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

/// Sliding-window rate limiter (returns `true` if allowed, `false` if limit exceeded).
pub fn check_rate_limit(key: &str, max_per_minute: usize) -> bool {
    let now = Instant::now();
    let mut map = BUCKETS.lock();
    let queue = map.entry(key.to_string()).or_default();
    while let Some(&front) = queue.front() {
        if now.duration_since(front) >= WINDOW {
            queue.pop_front();
        } else {
            break;
        }
    }
    if queue.len() >= max_per_minute {
        return false;
    }
    queue.push_back(now);
    if map.len() > 2048 {
        map.retain(|_, q| q.back().map(|&t| now.duration_since(t) < WINDOW).unwrap_or(false));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rate_limit_blocks_after_cap() {
        let key = "test-ip-limit-check";
        assert!(check_rate_limit(key, 2));
        assert!(check_rate_limit(key, 2));
        assert!(!check_rate_limit(key, 2));
    }
}
