use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{Duration, Utc};
use hmac::{Hmac, KeyInit, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionPayload {
    pub user_id: i64,
    pub session_key: String,
    pub random: String,
    pub exp: i64,
}

/// HMAC-SHA256 signed session cookie manager.
#[derive(Clone)]
pub struct SessionManager {
    secret: Vec<u8>,
}

impl SessionManager {
    pub fn new(secret: Vec<u8>) -> Self {
        Self { secret }
    }

    pub fn secret(&self) -> &[u8] {
        &self.secret
    }

    pub fn create_token(&self, user_id: i64) -> (String, SessionPayload) {
        let mut key_bytes = [0u8; 16];
        let mut rnd_bytes = [0u8; 16];
        rand::rng().fill_bytes(&mut key_bytes);
        rand::rng().fill_bytes(&mut rnd_bytes);

        let payload = SessionPayload {
            user_id,
            session_key: hex::encode(key_bytes),
            random: hex::encode(rnd_bytes),
            exp: (Utc::now() + Duration::days(31)).timestamp(),
        };

        let json = serde_json::to_vec(&payload).unwrap_or_default();
        let data_b64 = URL_SAFE_NO_PAD.encode(json);
        let sig = self.sign(data_b64.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig);
        (format!("{data_b64}.{sig_b64}"), payload)
    }

    pub fn verify_token(&self, token: &str) -> Option<SessionPayload> {
        let (data_b64, sig_b64) = token.split_once('.')?;
        let provided_sig = URL_SAFE_NO_PAD.decode(sig_b64).ok()?;
        let expected_sig = self.sign(data_b64.as_bytes());
        if !bool::from(provided_sig.ct_eq(&expected_sig)) {
            return None;
        }
        let json = URL_SAFE_NO_PAD.decode(data_b64).ok()?;
        let payload: SessionPayload = serde_json::from_slice(&json).ok()?;
        if payload.exp < Utc::now().timestamp() {
            return None;
        }
        Some(payload)
    }

    fn sign(&self, data: &[u8]) -> Vec<u8> {
        let mut mac = <HmacSha256 as KeyInit>::new_from_slice(&self.secret)
            .expect("HMAC accepts any key length");
        mac.update(data);
        mac.finalize().into_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_token_roundtrip() {
        let mgr = SessionManager::new(b"test-secret-key".to_vec());
        let (token, payload) = mgr.create_token(42);
        let parsed = mgr.verify_token(&token).expect("valid token");
        assert_eq!(parsed.user_id, 42);
        assert_eq!(parsed.session_key, payload.session_key);
        assert!(mgr.verify_token(&format!("{token}x")).is_none());
    }
}
