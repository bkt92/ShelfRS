use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

/// Stateless HMAC-SHA256 CSRF token bound to the caller's session cookie (or `"anon"`).
pub fn generate_csrf_token(secret: &[u8], session_binding: &str) -> String {
    let mut mac = <HmacSha256 as hmac::KeyInit>::new_from_slice(secret)
        .expect("HMAC accepts any key length");
    mac.update(b"csrf:");
    mac.update(session_binding.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

pub fn verify_csrf_token(secret: &[u8], session_binding: &str, token: &str) -> bool {
    let expected = generate_csrf_token(secret, session_binding);
    expected.as_bytes().ct_eq(token.trim().as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_csrf_roundtrip() {
        let secret = b"session-secret-32-bytes";
        let tok = generate_csrf_token(secret, "sess-abc");
        assert!(verify_csrf_token(secret, "sess-abc", &tok));
        assert!(!verify_csrf_token(secret, "sess-other", &tok));
        assert!(!verify_csrf_token(secret, "sess-abc", "tampered"));
    }
}
