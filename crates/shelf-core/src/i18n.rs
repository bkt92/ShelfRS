use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Lightweight gettext `.po` catalog loader reusing Calibre-Web's existing
/// `cps/translations/<locale>/LC_MESSAGES/messages.po` files directly.
#[derive(Debug, Default, Clone)]
pub struct Catalog {
    entries: HashMap<String, String>,
}

/// Normalize common BCP-47 / POSIX locale aliases to match `assets/translations/<locale>`.
pub fn normalize_locale(locale: &str) -> String {
    let clean = locale.trim().replace('-', "_");
    if clean.is_empty() {
        return String::new();
    }
    let lower = clean.to_ascii_lowercase();
    match lower.as_str() {
        "en" | "en_us" | "en_gb" | "en_au" | "en_ca" => "en".to_string(),
        "zh" | "zh_cn" | "zh_sg" | "zh_hans" | "zh_hans_cn" | "zh_hans_sg" => {
            "zh_Hans_CN".to_string()
        }
        "zh_tw" | "zh_hk" | "zh_mo" | "zh_hant" | "zh_hant_tw" | "zh_hant_hk" => {
            "zh_Hant_TW".to_string()
        }
        "pt_br" => "pt_BR".to_string(),
        "pt" | "pt_pt" => "pt".to_string(),
        "nb" | "nn" | "nb_no" | "nn_no" | "no_no" => "no".to_string(),
        _ if lower.starts_with("en_") => "en".to_string(),
        _ => clean,
    }
}

impl Catalog {
    pub fn load_for_locale(translations_dir: &Path, locale: &str) -> Self {
        let normalized = normalize_locale(locale);
        if normalized.is_empty() || normalized == "en" {
            return Self::default();
        }
        let candidates: Vec<String> = {
            let mut list = vec![normalized.clone()];
            if let Some((base, _)) = normalized.split_once('_') {
                if !base.is_empty() && base != "en" && !list.iter().any(|c| c == base) {
                    list.push(base.to_string());
                }
                let lower_base = base.to_ascii_lowercase();
                if lower_base != base && !lower_base.is_empty() && !list.iter().any(|c| c == &lower_base) {
                    list.push(lower_base);
                }
            }
            list
        };
        for cand in candidates {
            let path = translations_dir
                .join(&cand)
                .join("LC_MESSAGES")
                .join("messages.po");
            if let Ok(content) = fs::read_to_string(path) {
                return Self::parse_po(&content);
            }
        }
        Self::default()
    }

    pub fn parse_po(input: &str) -> Self {
        let mut entries = HashMap::new();
        let mut cur_id: Option<String> = None;
        let mut cur_str: Option<String> = None;
        let mut in_id = false;
        let mut in_str = false;

        let flush = |id: &mut Option<String>, st: &mut Option<String>, map: &mut HashMap<String, String>| {
            if let (Some(k), Some(v)) = (id.take(), st.take()) {
                if !k.is_empty() && !v.is_empty() {
                    map.insert(k, v);
                }
            }
        };

        for raw in input.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                flush(&mut cur_id, &mut cur_str, &mut entries);
                in_id = false;
                in_str = false;
                continue;
            }
            if let Some(rest) = line.strip_prefix("msgid ") {
                flush(&mut cur_id, &mut cur_str, &mut entries);
                cur_id = Some(unquote_po(rest));
                in_id = true;
                in_str = false;
            } else if let Some(rest) = line.strip_prefix("msgstr ") {
                cur_str = Some(unquote_po(rest));
                in_id = false;
                in_str = true;
            } else if line.starts_with('"') {
                let piece = unquote_po(line);
                if in_id {
                    if let Some(ref mut k) = cur_id {
                        k.push_str(&piece);
                    }
                } else if in_str {
                    if let Some(ref mut v) = cur_str {
                        v.push_str(&piece);
                    }
                }
            }
        }
        flush(&mut cur_id, &mut cur_str, &mut entries);
        Self { entries }
    }

    pub fn tr<'a>(&'a self, msgid: &'a str) -> &'a str {
        self.entries.get(msgid).map(String::as_str).unwrap_or(msgid)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &HashMap<String, String> {
        &self.entries
    }
}

fn unquote_po(s: &str) -> String {
    let trimmed = s.trim();
    let inner = trimmed
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .unwrap_or(trimmed);
    inner
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_po_and_translate() {
        let po = r#"
msgid "Books"
msgstr "Sách"

msgid "Login"
msgstr "Đăng nhập"
"#;
        let cat = Catalog::parse_po(po);
        assert_eq!(cat.tr("Books"), "Sách");
        assert_eq!(cat.tr("Login"), "Đăng nhập");
        assert_eq!(cat.tr("Missing"), "Missing");
    }

    #[test]
    fn test_normalize_locale_aliases() {
        assert_eq!(normalize_locale("zh-CN"), "zh_Hans_CN");
        assert_eq!(normalize_locale("zh_TW"), "zh_Hant_TW");
        assert_eq!(normalize_locale("pt-br"), "pt_BR");
        assert_eq!(normalize_locale("nb-NO"), "no");
        assert_eq!(normalize_locale("en-US"), "en");
        assert_eq!(normalize_locale("vi"), "vi");
    }
}
