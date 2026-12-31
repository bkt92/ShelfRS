use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Kobo sync token matching `cps/services/SyncToken.py` (base64 JSON `x-kobo-synctoken`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncToken {
    #[serde(default = "default_ts")]
    pub books_last_modified: String,
    #[serde(default = "default_ts")]
    pub books_last_created: String,
    #[serde(default = "default_ts")]
    pub reading_state_last_modified: String,
    #[serde(default = "default_ts")]
    pub tags_last_modified: String,
    #[serde(default)]
    pub raw_kobo_store_token: String,
}

fn default_ts() -> String {
    "2000-01-01T00:00:00Z".into()
}

impl Default for SyncToken {
    fn default() -> Self {
        Self {
            books_last_modified: default_ts(),
            books_last_created: default_ts(),
            reading_state_last_modified: default_ts(),
            tags_last_modified: default_ts(),
            raw_kobo_store_token: String::new(),
        }
    }
}

impl SyncToken {
    pub fn from_header(header: Option<&str>) -> Self {
        let Some(raw) = header.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::default();
        };
        let normalized = raw.trim_end_matches('=');
        URL_SAFE_NO_PAD
            .decode(normalized)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn to_header(&self) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        URL_SAFE_NO_PAD.encode(json)
    }

    pub fn touch_now(&mut self) {
        let now: DateTime<Utc> = Utc::now();
        let ts = now.format("%Y-%m-%dT%H:%M:%SZ").to_string();
        self.books_last_modified = ts.clone();
        self.books_last_created = ts.clone();
        self.reading_state_last_modified = ts.clone();
        self.tags_last_modified = ts;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sync_token_roundtrip() {
        let mut t = SyncToken::default();
        t.touch_now();
        let encoded = t.to_header();
        let decoded = SyncToken::from_header(Some(&encoded));
        assert_eq!(decoded.books_last_modified, t.books_last_modified);
    }
}
