/// Escape text for safe inclusion in XML / Atom / HTML elements and attributes.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escape text for safe inclusion inside a JSON string value (without outer quotes).
pub fn escape_json_str(input: &str) -> String {
    serde_json::to_string(input)
        .map(|s| s[1..s.len() - 1].to_string())
        .unwrap_or_default()
}

/// Percent-decode application/x-www-form-urlencoded strings (`+` -> space).
pub fn unquote_plus(input: &str) -> String {
    let mut bytes = Vec::with_capacity(input.len());
    let raw = input.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        match raw[i] {
            b'+' => {
                bytes.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < raw.len() => {
                let hex = &input[i + 1..i + 3];
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    bytes.push(b);
                    i += 3;
                    continue;
                }
                bytes.push(raw[i]);
                i += 1;
            }
            b => {
                bytes.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_escape_xml() {
        assert_eq!(escape_xml("<a href=\"x\">&'y'</a>"), "&lt;a href=&quot;x&quot;&gt;&amp;&#x27;y&#x27;&lt;/a&gt;");
    }

    #[test]
    fn test_unquote_plus() {
        assert_eq!(unquote_plus("hello+world%20%26+rust"), "hello world & rust");
    }
}
