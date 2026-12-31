use url::Url;

/// Checks whether a redirect target URL is safe (same scheme/host as request host URL).
/// Mirrors `cps/redirect.py:is_safe_url`.
pub fn is_safe_url(host_url: &str, target: &str) -> bool {
    let Ok(ref_url) = Url::parse(host_url) else {
        return false;
    };
    let Ok(test_url) = ref_url.join(target) else {
        return false;
    };
    matches!(test_url.scheme(), "http" | "https") && test_url.host_str() == ref_url.host_str() && test_url.port_or_known_default() == ref_url.port_or_known_default()
}

pub fn safe_redirect_target<'a>(host_url: &str, next: Option<&'a str>, fallback: &'a str) -> &'a str {
    match next {
        Some(target) if !target.is_empty() && is_safe_url(host_url, target) => target,
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_safe_url() {
        assert!(is_safe_url("http://localhost:8083/", "/books/1"));
        assert!(!is_safe_url("http://localhost:8083/", "https://evil.example/phish"));
        assert!(!is_safe_url("http://localhost:8083/", "javascript:alert(1)"));
    }
}
