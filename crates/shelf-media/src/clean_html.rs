use once_cell::sync::Lazy;
use regex::Regex;

/// Sanitize untrusted HTML descriptions by stripping scripts, iframes, objects,
/// event handler attributes (`on*`), and `javascript:` URIs.
/// Mirrors `cps/clean_html.py`.
pub fn clean_html(input: &str) -> String {
    static SCRIPT_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?is)<script[^>]*>.*?</script>").unwrap());
    static STYLE_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?is)<style[^>]*>.*?</style>").unwrap());
    static DANGEROUS_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(
            r"(?is)<iframe[^>]*>.*?</iframe>|<object[^>]*>.*?</object>|<embed[^>]*>.*?</embed>|<form[^>]*>.*?</form>|<(?:iframe|object|embed|form|meta|link)[^>]*/?>",
        )
        .unwrap()
    });
    static EVENT_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"(?i)\s+on[a-z]+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)"#).unwrap());
    static JS_URI_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"(?i)(href|src)\s*=\s*["']?\s*javascript:[^"'\s>]*["']?"#).unwrap());

    let s = SCRIPT_RE.replace_all(input, "");
    let s = STYLE_RE.replace_all(&s, "");
    let s = DANGEROUS_RE.replace_all(&s, "");
    let s = EVENT_RE.replace_all(&s, "");
    JS_URI_RE.replace_all(&s, r#"$1="""#).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_html_strips_xss() {
        let dirty = r#"<p onclick="alert(1)">Hello</p><script>evil()</script><a href="javascript:alert(2)">x</a>"#;
        let cleaned = clean_html(dirty);
        assert!(cleaned.contains("<p>Hello</p>"));
        assert!(!cleaned.contains("script"));
        assert!(!cleaned.contains("onclick"));
        assert!(!cleaned.contains("javascript:"));
    }
}
