use base64::engine::general_purpose::STANDARD;
use base64::Engine;

/// Parse an HTTP `Authorization: Basic <b64>` header into `(username, password)`.
pub fn parse_basic_auth(header_value: &str) -> Option<(String, String)> {
    let trimmed = header_value.trim();
    let encoded = trimmed
        .strip_prefix("Basic ")
        .or_else(|| trimmed.strip_prefix("basic "))?;
    let decoded = STANDARD.decode(encoded.trim()).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    let (user, pass) = text.split_once(':')?;
    Some((user.to_string(), pass.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_basic_auth() {
        let hdr = format!("Basic {}", STANDARD.encode("admin:secret:123"));
        assert_eq!(
            parse_basic_auth(&hdr),
            Some(("admin".into(), "secret:123".into()))
        );
        assert!(parse_basic_auth("Bearer abc").is_none());
    }
}
