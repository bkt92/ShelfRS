use std::fs::File;
use std::io::Read;
use std::path::Path;

use once_cell::sync::Lazy;
use regex::Regex;
use zip::ZipArchive;

use crate::BookMeta;

/// Parse EPUB container.xml + OPF metadata (including series, identifiers/ISBN, rights, source,
/// numeric XML entities, nested tags in titles) + optional cover image (resolving `../`).
pub fn parse_epub(path: &Path) -> Option<BookMeta> {
    let file = File::open(path).ok()?;
    let mut zip = ZipArchive::new(file).ok()?;

    let container_xml = read_zip_text(&mut zip, "META-INF/container.xml")?;
    let opf_path = extract_attr(&container_xml, "full-path")?;
    let opf_xml = read_zip_text(&mut zip, &opf_path)?;
    let opf_dir = opf_path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");

    let mut meta = BookMeta::default();
    if let Some(title) = extract_tag_text(&opf_xml, "dc:title")
        .or_else(|| extract_tag_text(&opf_xml, "title"))
    {
        meta.title = clean_xml_text(&title);
    }
    meta.authors = extract_all_tag_texts(&opf_xml, "dc:creator")
        .into_iter()
        .map(|s| clean_xml_text(&s))
        .filter(|s| !s.is_empty())
        .collect();
    if let Some(desc) = extract_tag_text(&opf_xml, "dc:description") {
        meta.description = crate::clean_html::clean_html(&decode_xml_entities(&desc));
    }
    meta.tags = extract_all_tag_texts(&opf_xml, "dc:subject")
        .into_iter()
        .map(|s| clean_xml_text(&s))
        .filter(|s| !s.is_empty())
        .collect();
    meta.languages = extract_all_tag_texts(&opf_xml, "dc:language")
        .into_iter()
        .map(|s| clean_xml_text(&s))
        .filter(|s| !s.is_empty())
        .collect();
    meta.publisher = extract_tag_text(&opf_xml, "dc:publisher")
        .map(|s| clean_xml_text(&s))
        .filter(|s| !s.is_empty());
    meta.pubdate = extract_tag_text(&opf_xml, "dc:date")
        .map(|s| clean_xml_text(&s))
        .filter(|s| !s.is_empty());
    meta.rights = extract_tag_text(&opf_xml, "dc:rights")
        .map(|s| clean_xml_text(&s))
        .filter(|s| !s.is_empty());
    meta.source = extract_tag_text(&opf_xml, "dc:source")
        .map(|s| clean_xml_text(&s))
        .filter(|s| !s.is_empty());

    // Identifiers (`dc:identifier` with optional `opf:scheme` / `id` refinement)
    parse_identifiers(&opf_xml, &mut meta);

    // Series info: EPUB 2 `calibre:series` / `calibre:series_index`, or EPUB 3 `belongs-to-collection`
    parse_series(&opf_xml, &mut meta);

    // Cover image referenced in manifest (normalizing relative `../` paths)
    if let Some(cover_href) = find_cover_href(&opf_xml) {
        let resolved = normalize_zip_path(opf_dir, &cover_href);
        meta.cover = read_zip_bytes(&mut zip, &resolved)
            .or_else(|| read_zip_bytes(&mut zip, &cover_href));
    }

    Some(meta)
}

fn parse_identifiers(opf_xml: &str, meta: &mut BookMeta) {
    static IDENT_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?is)<dc:identifier\b([^>]*)>(.*?)</dc:identifier>").unwrap());
    static REFINE_SCHEME_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?is)<meta\b[^>]*refines\s*=\s*["']#([^"']+)["'][^>]*property\s*=\s*["']identifier-type["'][^>]*>(.*?)</meta>"#)
            .unwrap()
    });

    let mut refined_schemes = std::collections::HashMap::new();
    for caps in REFINE_SCHEME_RE.captures_iter(opf_xml) {
        refined_schemes.insert(caps[1].to_string(), clean_xml_text(&caps[2]).to_ascii_lowercase());
    }

    for caps in IDENT_RE.captures_iter(opf_xml) {
        let attrs = &caps[1];
        let val = clean_xml_text(&caps[2]);
        if val.is_empty() {
            continue;
        }
        let scheme = extract_attr(attrs, "opf:scheme")
            .or_else(|| extract_attr(attrs, "scheme"))
            .or_else(|| {
                let id = extract_attr(attrs, "id")?;
                refined_schemes.get(&id).cloned()
            });
        crate::record_identifier(meta, &val, scheme.as_deref());
    }
}

fn parse_series(opf_xml: &str, meta: &mut BookMeta) {
    static CALIBRE_SERIES_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?is)<meta\b[^>]*name\s*=\s*["']calibre:series["'][^>]*content\s*=\s*["']([^"']+)["']"#)
            .unwrap()
    });
    static CALIBRE_SERIES_IDX_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?is)<meta\b[^>]*name\s*=\s*["']calibre:series_index["'][^>]*content\s*=\s*["']([^"']+)["']"#)
            .unwrap()
    });
    static COLLECTION_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?is)<meta\b([^>]*property\s*=\s*["']belongs-to-collection["'][^>]*)>(.*?)</meta>"#)
            .unwrap()
    });
    static GROUP_POS_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?is)<meta\b[^>]*refines\s*=\s*["']#([^"']+)["'][^>]*property\s*=\s*["']group-position["'][^>]*>(.*?)</meta>"#)
            .unwrap()
    });

    if let Some(caps) = CALIBRE_SERIES_RE.captures(opf_xml) {
        let name = clean_xml_text(&caps[1]);
        if !name.is_empty() {
            meta.series = Some(name);
            if let Some(ic) = CALIBRE_SERIES_IDX_RE.captures(opf_xml) {
                if let Ok(idx) = ic[1].trim().parse::<f64>() {
                    if idx > 0.0 {
                        meta.series_index = idx;
                    }
                }
            }
            return;
        }
    }

    if let Some(caps) = COLLECTION_RE.captures(opf_xml) {
        let attrs = &caps[1];
        let name = clean_xml_text(&caps[2]);
        if !name.is_empty() {
            meta.series = Some(name);
            if let Some(coll_id) = extract_attr(attrs, "id") {
                for pos_caps in GROUP_POS_RE.captures_iter(opf_xml) {
                    if pos_caps[1] == coll_id {
                        if let Ok(idx) = clean_xml_text(&pos_caps[2]).parse::<f64>() {
                            if idx > 0.0 {
                                meta.series_index = idx;
                            }
                        }
                        break;
                    }
                }
            }
        }
    }
}

fn normalize_zip_path(base_dir: &str, href: &str) -> String {
    let joined = if base_dir.is_empty() || href.starts_with('/') {
        href.trim_start_matches('/').to_string()
    } else {
        format!("{base_dir}/{href}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn read_zip_text(zip: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let mut entry = zip.by_name(name).ok()?;
    let mut s = String::new();
    entry.read_to_string(&mut s).ok()?;
    Some(s)
}

fn read_zip_bytes(zip: &mut ZipArchive<File>, name: &str) -> Option<Vec<u8>> {
    let mut entry = zip.by_name(name).ok()?;
    let mut buf = Vec::new();
    entry.read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn extract_attr(xml: &str, attr: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"(?i)\b{}\s*=\s*["']([^"']+)["']"#, regex::escape(attr))).ok()?;
    re.captures(xml)
        .and_then(|c| c.get(1).map(|m| decode_xml_entities(m.as_str())))
}

fn extract_tag_text(xml: &str, tag: &str) -> Option<String> {
    let re = Regex::new(&format!(r"(?is)<{tag}\b[^>]*>(.*?)</{tag}>")).ok()?;
    re.captures(xml)
        .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
        .filter(|s| !s.is_empty())
}

fn extract_all_tag_texts(xml: &str, tag: &str) -> Vec<String> {
    let Ok(re) = Regex::new(&format!(r"(?is)<{tag}\b[^>]*>(.*?)</{tag}>")) else {
        return Vec::new();
    };
    re.captures_iter(xml)
        .filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect()
}

fn find_cover_href(opf_xml: &str) -> Option<String> {
    static META_COVER: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?i)<meta[^>]*name=["']cover["'][^>]*content=["']([^"']+)["']"#).unwrap()
    });
    static ITEM_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)<item\s+[^>]*>"#).unwrap());

    let cover_id = META_COVER
        .captures(opf_xml)
        .and_then(|c| c.get(1).map(|m| m.as_str().to_string()));

    for m in ITEM_RE.find_iter(opf_xml) {
        let tag = m.as_str();
        let matches_id = cover_id
            .as_deref()
            .and_then(|id| extract_attr(tag, "id").map(|item_id| item_id == id))
            .unwrap_or(false);
        let is_cover_prop = tag.contains("cover-image");
        if matches_id || is_cover_prop {
            if let Some(href) = extract_attr(tag, "href") {
                return Some(href);
            }
        }
    }
    None
}

fn clean_xml_text(input: &str) -> String {
    static TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<[^>]+>").unwrap());
    static WS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
    let stripped = TAG_RE.replace_all(input, "");
    let decoded = decode_xml_entities(&stripped);
    WS_RE.replace_all(&decoded, " ").trim().to_string()
}

fn decode_xml_entities(input: &str) -> String {
    let mut s = input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    if s.contains("&#") {
        static NUM_RE: Lazy<Regex> =
            Lazy::new(|| Regex::new(r"&#(x[0-9a-fA-F]+|[0-9]+);").unwrap());
        s = NUM_RE
            .replace_all(&s, |caps: &regex::Captures| {
                let tok = &caps[1];
                let code = if let Some(hex) = tok.strip_prefix('x') {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    tok.parse::<u32>().ok()
                };
                code.and_then(char::from_u32)
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| caps[0].to_string())
            })
            .into_owned();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::write::SimpleFileOptions;

    #[test]
    fn test_parse_epub_metadata_and_cover() {
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut w = zip::ZipWriter::new(tmp.reopen().unwrap());
            let opts = SimpleFileOptions::default();
            w.start_file("META-INF/container.xml", opts).unwrap();
            w.write_all(br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#).unwrap();
            w.start_file("OEBPS/content.opf", opts).unwrap();
            w.write_all(br##"<package><metadata>
                <dc:title>Dune &amp; <i>Messiah</i> &#x2014; Vol. 1</dc:title>
                <dc:creator>Frank Herbert</dc:creator>
                <dc:subject>Sci-Fi</dc:subject>
                <dc:language>eng</dc:language>
                <dc:identifier opf:scheme="ISBN">978-0-441-17271-9</dc:identifier>
                <dc:identifier opf:scheme="ASIN">B00B7NPRY8</dc:identifier>
                <dc:rights>All rights reserved</dc:rights>
                <dc:source>https://example.org/book</dc:source>
                <meta property="belongs-to-collection" id="c1">Dune Saga</meta>
                <meta refines="#c1" property="group-position">2.5</meta>
                <meta name="cover" content="cover-img"/>
            </metadata><manifest>
                <item id="cover-img" href="text/../images/cover.jpg" media-type="image/jpeg"/>
            </manifest></package>"##).unwrap();
            w.start_file("OEBPS/images/cover.jpg", opts).unwrap();
            w.write_all(b"JPEGDATA").unwrap();
            w.finish().unwrap();
        }

        let meta = parse_epub(tmp.path()).expect("parsed epub");
        assert_eq!(meta.title, "Dune & Messiah — Vol. 1");
        assert_eq!(meta.authors, vec!["Frank Herbert"]);
        assert_eq!(meta.tags, vec!["Sci-Fi"]);
        assert_eq!(meta.languages, vec!["eng"]);
        assert_eq!(meta.isbn.as_deref(), Some("9780441172719"));
        assert_eq!(meta.identifiers.get("asin").map(String::as_str), Some("B00B7NPRY8"));
        assert_eq!(meta.rights.as_deref(), Some("All rights reserved"));
        assert_eq!(meta.source.as_deref(), Some("https://example.org/book"));
        assert_eq!(meta.series.as_deref(), Some("Dune Saga"));
        assert_eq!(meta.series_index, 2.5);
        assert_eq!(meta.cover.as_deref(), Some(b"JPEGDATA".as_slice()));
    }
}
