use std::path::Path;

use shelf_core::constants;

/// Validate upload extension against allowed extensions list.
pub fn is_allowed_upload_extension(filename: &str, allowed_csv: &str) -> bool {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext.is_empty() {
        return false;
    }
    if allowed_csv.trim().is_empty() {
        return constants::EXTENSIONS_UPLOAD.contains(&ext.as_str());
    }
    allowed_csv
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .any(|s| s == ext)
}

/// Fold Vietnamese and common Latin accented characters to ASCII for Calibre-compatible paths.
fn transliterate_to_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ'
            | 'ă' | 'ằ' | 'ắ' | 'ặ' | 'ẳ' | 'ẵ' | 'ä' | 'å' | 'ā' | 'ą' => out.push('a'),
            'À' | 'Á' | 'Ạ' | 'Ả' | 'Ã' | 'Â' | 'Ầ' | 'Ấ' | 'Ậ' | 'Ẩ' | 'Ẫ'
            | 'Ă' | 'Ằ' | 'Ắ' | 'Ặ' | 'Ẳ' | 'Ẵ' | 'Ä' | 'Å' | 'Ā' | 'Ą' => out.push('A'),
            'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ'
            | 'ë' | 'ē' | 'ė' | 'ę' => out.push('e'),
            'È' | 'É' | 'Ẹ' | 'Ẻ' | 'Ẽ' | 'Ê' | 'Ề' | 'Ế' | 'Ệ' | 'Ể' | 'Ễ'
            | 'Ë' | 'Ē' | 'Ė' | 'Ę' => out.push('E'),
            'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' | 'î' | 'ï' | 'ī' => out.push('i'),
            'Ì' | 'Í' | 'Ị' | 'Ỉ' | 'Ĩ' | 'Î' | 'Ï' | 'Ī' => out.push('I'),
            'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ'
            | 'ơ' | 'ờ' | 'ớ' | 'ợ' | 'ở' | 'ỡ' | 'ö' | 'ø' | 'ō' => out.push('o'),
            'Ò' | 'Ó' | 'Ọ' | 'Ỏ' | 'Õ' | 'Ô' | 'Ồ' | 'Ố' | 'Ộ' | 'Ổ' | 'Ỗ'
            | 'Ơ' | 'Ờ' | 'Ớ' | 'Ợ' | 'Ở' | 'Ỡ' | 'Ö' | 'Ø' | 'Ō' => out.push('O'),
            'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ'
            | 'û' | 'ü' | 'ū' => out.push('u'),
            'Ù' | 'Ú' | 'Ụ' | 'Ủ' | 'Ũ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ự' | 'Ử' | 'Ữ'
            | 'Û' | 'Ü' | 'Ū' => out.push('U'),
            'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' | 'ÿ' => out.push('y'),
            'Ỳ' | 'Ý' | 'Ỵ' | 'Ỷ' | 'Ỹ' | 'Ÿ' => out.push('Y'),
            'đ' => out.push('d'),
            'Đ' => out.push('D'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'Ç' | 'Ć' | 'Č' => out.push('C'),
            'ñ' | 'ń' => out.push('n'),
            'Ñ' | 'Ń' => out.push('N'),
            'ś' | 'š' => out.push('s'),
            'Ś' | 'Š' => out.push('S'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            'Ź' | 'Ż' | 'Ž' => out.push('Z'),
            'ł' => out.push('l'),
            'Ł' => out.push('L'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'Æ' => out.push_str("AE"),
            'œ' => out.push_str("oe"),
            'Œ' => out.push_str("OE"),
            '–' | '—' => out.push('-'),
            '‘' | '’' => out.push('\''),
            '“' | '”' => out.push('"'),
            '…' => out.push_str("..."),
            _ if ch.is_ascii() => out.push(ch),
            _ => out.push('_'),
        }
    }
    out
}

/// Calibre-compatible filename sanitizer mirroring `cps/helper.py:get_valid_filename`.
/// When `transliterate_ascii` is `true`, Vietnamese & Latin accents are folded to ASCII
/// and length is capped at `max_bytes` UTF-8 bytes so paths stay safe across Linux/Windows.
pub fn calibre_safe_filename(input: &str, max_bytes: usize, transliterate_ascii: bool) -> String {
    let base = if transliterate_ascii {
        transliterate_to_ascii(input)
    } else {
        input.to_string()
    };
    let cleaned: String = base
        .chars()
        .filter(|&c| c != '\0')
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '+' | '?' | '"' | '<' | '>' => '_',
            '|' => ',',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    // Truncate cleanly on a UTF-8 char boundary up to `max_bytes`
    let mut end = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    let result = trimmed[..end].trim().trim_end_matches('.');
    if result.is_empty() {
        "book".to_string()
    } else {
        result.to_string()
    }
}

/// Sanitize filename component for Calibre library directory layout.
pub fn safe_filename(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "book".to_string()
    } else {
        trimmed.chars().take(96).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_upload_helpers() {
        assert!(is_allowed_upload_extension("Dune.epub", ""));
        assert!(!is_allowed_upload_extension("evil.exe", ""));
        assert_eq!(safe_filename("../../bad:name?.epub"), "_.._bad_name_.epub");
        assert_eq!(
            calibre_safe_filename("Đàn ông sao hỏa", 96, true),
            "Dan ong sao hoa"
        );
        assert!(calibre_safe_filename("A very long Vietnamese title: Đàn ông sao hỏa", 20, true).len() <= 20);
    }
}
