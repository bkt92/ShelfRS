use once_cell::sync::Lazy;
use regex::Regex;

/// Strip regular whitespace and special zero-width/BOM/null characters.
/// Mirrors `cps/string_helper.py:strip_whitespaces`.
pub fn strip_whitespaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '\0' | '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}')
    })
}

/// Calibre-compatible `title_sort` implementation.
/// Mirrors `cps/db.py:title_sort`.
pub fn title_sort(title: &str, pattern: &str) -> String {
    let re = Regex::new(&format!("(?i){pattern}")).ok();
    if let Some(re) = re {
        if let Some(m) = re.captures(title) {
            if let Some(prep) = m.get(1) {
                let full_len = m.get(0).map(|x| x.end()).unwrap_or(prep.end());
                let rest = &title[full_len..];
                let sorted = format!("{rest}, {}", prep.as_str());
                return strip_whitespaces(&sorted).to_string();
            }
        }
    }
    strip_whitespaces(title).to_string()
}

/// Convert author name to Calibre's `Last, First` sort format (`authors.sort`).
/// Preserves names already containing `,` and keeps common suffixes (Jr., Sr., II, III, IV, PhD, MD)
/// attached to the surname segment.
pub fn default_author_sort(author: &str) -> String {
    let clean = strip_whitespaces(author);
    if clean.is_empty() || clean.contains(',') {
        return clean.to_string();
    }
    let parts: Vec<&str> = clean.split_whitespace().collect();
    if parts.len() < 2 {
        return clean.to_string();
    }
    let is_suffix = |s: &str| {
        matches!(
            s.trim_end_matches('.').to_ascii_lowercase().as_str(),
            "jr" | "sr" | "ii" | "iii" | "iv" | "v" | "phd" | "md"
        )
    };
    let last_idx = if parts.len() >= 3 && is_suffix(parts[parts.len() - 1]) {
        parts.len() - 2
    } else {
        parts.len() - 1
    };
    let first = parts[..last_idx].join(" ");
    let last = parts[last_idx..].join(" ");
    format!("{last}, {first}")
}

/// Join multiple author sort strings with `" & "` matching Calibre's `books.author_sort`.
pub fn default_authors_sort(authors: &[String]) -> String {
    authors
        .iter()
        .map(|a| default_author_sort(a))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" & ")
}

/// Default `title_sort` using compiled regex for `DEFAULT_TITLE_REGEX`.
pub fn default_title_sort(title: &str) -> String {
    static DEFAULT_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(&format!("(?i){}", crate::constants::DEFAULT_TITLE_REGEX))
            .expect("valid default title regex")
    });
    if let Some(m) = DEFAULT_RE.captures(title) {
        if let Some(prep) = m.get(1) {
            let full_len = m.get(0).map(|x| x.end()).unwrap_or(prep.end());
            let rest = &title[full_len..];
            let sorted = format!("{rest}, {}", prep.as_str());
            return strip_whitespaces(&sorted).to_string();
        }
    }
    strip_whitespaces(title).to_string()
}

/// Truncate long titles/words similar to `cps/jinjia.py:shortentitle_filter`.
pub fn shorten_title(s: &str, nchar: usize) -> String {
    let mut res = String::new();
    let mut suml = 0usize;
    let nchar = nchar.max(4);
    for word in s.split_whitespace() {
        if suml >= 60 {
            res.push_str("...");
            break;
        }
        let len = word.chars().count();
        if len > nchar {
            let truncated: String = word.chars().take(nchar - 3).collect();
            res.push_str(&truncated);
            res.push_str("[..] ");
            suml += nchar + 3;
        } else {
            res.push_str(word);
            res.push(' ');
            suml += len + 1;
        }
    }
    res.trim().to_string()
}

fn is_combining_mark(ch: char) -> bool {
    matches!(ch as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Fold a character to its diacritic-free (mostly ASCII) lowercase equivalent.
/// Returns a `&'static str` because a few letters expand (`ß` → `ss`, `æ` → `ae`, ...).
fn fold_char(ch: char) -> &'static str {
    match ch {
        'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ' | 'ắ' | 'ặ'
        | 'ẳ' | 'ẵ' | 'ä' | 'å' | 'ā' | 'ą' => "a",
        'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' | 'ë' | 'ē' | 'ė' | 'ę' => "e",
        'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' | 'î' | 'ï' | 'ī' | 'į' => "i",
        'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ' | 'ớ' | 'ợ'
        | 'ở' | 'ỡ' | 'ö' | 'ø' | 'ō' => "o",
        'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' | 'û' | 'ü' | 'ū' => "u",
        'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' | 'ÿ' => "y",
        'đ' => "d",
        'ç' | 'ć' | 'č' => "c",
        'ñ' | 'ń' | 'ň' => "n",
        'ś' | 'š' => "s",
        'ź' | 'ż' | 'ž' => "z",
        'ł' => "l",
        'ř' => "r",
        'ť' | 'ţ' => "t",
        'ğ' => "g",
        'ķ' => "k",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        _ => return "",
    }
}

fn push_folded_char(out: &mut String, ch: char) -> bool {
    if is_combining_mark(ch) {
        return false;
    }
    if ch.is_whitespace() {
        return false;
    }
    match fold_char(ch) {
        "" => out.push(ch),
        mapped => out.push_str(mapped),
    }
    true
}

/// Fold text for case- and diacritic-insensitive search (Vietnamese-aware).
/// Lowercases, strips combining marks and Latin/Vietnamese diacritics (`đ` → `d`),
/// and collapses/trims whitespace.
pub fn fold_search(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pending_space = false;
    for ch in input.chars().flat_map(char::to_lowercase) {
        if is_combining_mark(ch) {
            continue;
        }
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        push_folded_char(&mut out, ch);
    }
    out
}

fn alphanumeric_only(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

fn split_alnum_tokens(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Tokenize a search query into folded alphanumeric tokens (fewer than 1 token falls
/// back to the whole folded query).
pub fn search_tokens(input: &str) -> Vec<String> {
    let folded = fold_search(input);
    if folded.is_empty() {
        return Vec::new();
    }
    let tokens: Vec<String> = split_alnum_tokens(&folded)
        .into_iter()
        .map(|t| t.to_string())
        .collect();
    if tokens.is_empty() {
        vec![folded]
    } else {
        tokens
    }
}

fn levenshtein_bounded(a: &[char], b: &[char], max: usize) -> usize {
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        let mut row_min = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            row_min = row_min.min(cur[j]);
        }
        if row_min > max {
            return max + 1;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Edit distance between two strings over Unicode scalar values.
pub fn levenshtein(a: &str, b: &str) -> usize {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    levenshtein_bounded(&ac, &bc, ac.len().max(bc.len()))
}

/// Accent/case-insensitive substring match; also matches when only punctuation or
/// spacing differs (e.g. `spider-man` vs `spider man`, ISBN with/without dashes).
pub fn search_contains(haystack: &str, needle: &str) -> bool {
    let needle_folded = fold_search(needle);
    if needle_folded.is_empty() {
        return true;
    }
    let hay_folded = fold_search(haystack);
    if hay_folded.contains(&needle_folded) {
        return true;
    }
    let needle_compact = alphanumeric_only(&needle_folded);
    if needle_compact.is_empty() {
        return false;
    }
    alphanumeric_only(&hay_folded).contains(&needle_compact)
}

/// Accent/case-insensitive substring match plus token-wise fuzzy matching
/// (small edit distances for tokens of 4+ characters).
pub fn fuzzy_search_match(haystack: &str, needle: &str) -> bool {
    let needle_folded = fold_search(needle);
    if needle_folded.is_empty() {
        return true;
    }
    let hay_folded = fold_search(haystack);
    if hay_folded.contains(&needle_folded) {
        return true;
    }
    let needle_compact = alphanumeric_only(&needle_folded);
    if !needle_compact.is_empty() && alphanumeric_only(&hay_folded).contains(&needle_compact) {
        return true;
    }
    let hay_tokens: Vec<Vec<char>> = split_alnum_tokens(&hay_folded)
        .into_iter()
        .map(|t| t.chars().collect())
        .collect();
    for tok in split_alnum_tokens(&needle_folded) {
        let tok_chars: Vec<char> = tok.chars().collect();
        let len = tok_chars.len();
        let max_dist = if len <= 3 {
            0
        } else if len <= 5 {
            1
        } else {
            2
        };
        let matched = if max_dist == 0 {
            hay_folded.contains(tok)
        } else {
            hay_tokens.iter().any(|ht| {
                ht.len().abs_diff(len) <= max_dist
                    && levenshtein_bounded(&tok_chars, ht, max_dist) <= max_dist
            })
        };
        if !matched {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_whitespaces() {
        assert_eq!(strip_whitespaces("\u{feff} \u{200b}hello\0\n"), "hello");
        assert_eq!(strip_whitespaces("  abc  "), "abc");
    }

    #[test]
    fn test_title_sort() {
        assert_eq!(default_title_sort("The Hobbit"), "Hobbit, The");
        assert_eq!(default_title_sort("A Tale of Two Cities"), "Tale of Two Cities, A");
        assert_eq!(default_title_sort("Dune"), "Dune");
    }

    #[test]
    fn test_author_sort() {
        assert_eq!(default_author_sort("John Gray"), "Gray, John");
        assert_eq!(default_author_sort("Martin Luther King Jr."), "King Jr., Martin Luther");
        assert_eq!(default_author_sort("Gray, John"), "Gray, John");
        assert_eq!(default_author_sort("Plato"), "Plato");
        assert_eq!(
            default_authors_sort(&["John Gray".into(), "Frank Herbert".into()]),
            "Gray, John & Herbert, Frank"
        );
    }

    #[test]
    fn test_shorten_title() {
        assert_eq!(shorten_title("Short Title", 20), "Short Title");
        assert_eq!(
            shorten_title("Supercalifragilisticexpialidocious Book", 10),
            "Superca[..] Book"
        );
    }

    #[test]
    fn test_fold_search_vietnamese() {
        assert_eq!(fold_search("Truyện Kiều"), "truyen kieu");
        assert_eq!(fold_search("Nguyễn Du"), "nguyen du");
        assert_eq!(fold_search("Đà Nẵng"), "da nang");
        assert_eq!(fold_search("  Hà   Nội  "), "ha noi");
        // NFD decomposed input (combining marks stripped)
        assert_eq!(fold_search("Truye\u{0302}\u{0323}n"), "truyen");
        // Non-Latin scripts are preserved
        assert_eq!(fold_search("日本語"), "日本語");
    }

    #[test]
    fn test_search_match_accent_and_fuzzy() {
        assert!(search_contains("Truyện Kiều", "truyen kieu"));
        assert!(search_contains("Nguyễn Du", "nguyen du"));
        assert!(search_contains("Đà Nẵng", "da nang"));
        assert!(search_contains("Spider-Man", "spider man"));
        assert!(search_contains("9780441172719", "978-0441-172719"));
        assert!(fuzzy_search_match("Truyện Kiều", "truyen kieeu"));
        assert!(fuzzy_search_match("Frank Herbert", "harbert"));
        assert!(fuzzy_search_match("Nguyễn Du", "nguyen"));
        assert!(!fuzzy_search_match("Dune", "xyz"));
        assert_eq!(levenshtein("herbert", "harbert"), 1);
        assert_eq!(search_tokens("Truyện-Kiều"), vec!["truyen", "kieu"]);
    }
}
