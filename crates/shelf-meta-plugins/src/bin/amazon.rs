use std::collections::HashSet;

use regex::Regex;
use shelf_meta_plugins::{
    html_unescape, https_get_html, run_plugin, strip_html_tags, url_encode, MetaRecord,
};

fn upgrade_amazon_cover(raw: &str) -> String {
    let url = html_unescape(raw).trim().to_string();
    if url.is_empty() || url.contains("grey-pixel") || url.contains("transparent-pixel") {
        return String::new();
    }
    // Strip Amazon thumbnail resize token e.g. `._AC_UY218_.jpg` -> `.jpg`
    let resize_re = Regex::new(r"\._[A-Z0-9_,]+_\.(jpg|jpeg|png|webp)$").unwrap();
    resize_re.replace(&url, ".$1").into_owned()
}

fn parse_authors(raw: &str) -> Vec<String> {
    let text = strip_html_tags(raw);
    let head = text.split('|').next().unwrap_or(&text);
    let mut authors = Vec::new();
    for part in head.split(',') {
        let cleaned = part
            .trim()
            .trim_start_matches("by ")
            .trim_start_matches("and ")
            .trim()
            .to_string();
        if cleaned.is_empty()
            || cleaned.eq_ignore_ascii_case("et al.")
            || cleaned.eq_ignore_ascii_case("et al")
            || cleaned.len() < 2
        {
            continue;
        }
        if !authors.iter().any(|a: &String| a.eq_ignore_ascii_case(&cleaned)) {
            authors.push(cleaned);
        }
        if authors.len() >= 5 {
            break;
        }
    }
    authors
}

fn extract_amazon_details(html: &str) -> (String, String, Vec<String>, Vec<String>) {
    let mut description = String::new();
    let desc_re = Regex::new(
        r#"(?s)id="bookDescription_feature_div".*?<div[^>]*data-a-expander-name="book_description_expander"[^>]*>(.*?)</div>\s*<div[^>]*class="a-expander-header"#,
    )
    .ok();
    let desc_fallback_re =
        Regex::new(r#"(?s)id="bookDescription_feature_div"(.*?)</noscript>"#).ok();
    let raw_desc = desc_re
        .as_ref()
        .and_then(|re| re.captures(html).map(|c| c[1].to_string()))
        .or_else(|| {
            desc_fallback_re
                .as_ref()
                .and_then(|re| re.captures(html).map(|c| c[1].to_string()))
        });
    if let Some(raw) = raw_desc {
        // Strip hidden "Read more"/"Read less" script/style boilerplate
        let clean = Regex::new(r"(?is)<(script|style)[^>]*>.*?</(script|style)>")
            .unwrap()
            .replace_all(&raw, "");
        description = strip_html_tags(&clean);
    }

    let mut tags = Vec::new();
    if let Ok(bc_re) = Regex::new(r#"(?s)id="wayfinding-breadcrumbs_feature_div"(.*?)</div>\s*</div>"#) {
        if let Some(caps) = bc_re.captures(html) {
            if let Ok(a_re) = Regex::new(r#"<a[^>]*>([^<]+)</a>"#) {
                let mut seen = HashSet::new();
                for ac in a_re.captures_iter(&caps[1]) {
                    let t = strip_html_tags(&ac[1]);
                    let low = t.to_ascii_lowercase();
                    if t.is_empty()
                        || matches!(
                            low.as_str(),
                            "books" | "kindle store" | "kindle ebooks" | "audible books & originals" | "audible audiobooks"
                        )
                    {
                        continue;
                    }
                    if seen.insert(low) {
                        tags.push(t);
                    }
                    if tags.len() >= 8 {
                        break;
                    }
                }
            }
        }
    }

    let publisher = Regex::new(
        r#"Publisher\s*&rlm;\s*:\s*&lrm;\s*</span>\s*<span>([^<]+)</span>"#,
    )
    .ok()
    .and_then(|re| re.captures(html).map(|c| html_unescape(&c[1])))
    .or_else(|| {
        Regex::new(r#"(?s)id="rpi-attribute-book_details-publisher".*?rpi-attribute-value[^>]*>(.*?)</div>"#)
            .ok()
            .and_then(|re| re.captures(html).map(|c| strip_html_tags(&c[1])))
    })
    .map(|s| s.split(';').next().unwrap_or(&s).trim().to_string())
    .unwrap_or_default();

    let languages = Regex::new(
        r#"Language\s*&rlm;\s*:\s*&lrm;\s*</span>\s*<span>([^<]+)</span>"#,
    )
    .ok()
    .and_then(|re| re.captures(html).map(|c| html_unescape(&c[1]).trim().to_string()))
    .filter(|s| !s.is_empty())
    .map(|s| vec![s])
    .unwrap_or_default();

    (description, publisher, tags, languages)
}

fn main() {
    run_plugin(|req| {
        let domain = req
            .config
            .get("domain")
            .and_then(|v| v.as_str())
            .unwrap_or("com")
            .trim()
            .trim_start_matches('.');
        let fetch_details = req
            .config
            .get("fetch_details")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let max_details = req
            .config
            .get("max_details")
            .and_then(|v| v.as_u64())
            .unwrap_or(5) as usize;
        let base = format!("https://www.amazon.{domain}");
        let url = format!("{base}/s?k={}&i=stripbooks", url_encode(&req.query));
        let html = https_get_html(&url, "en-US,en;q=0.9")?;

        let h2_re = Regex::new(r#"(?s)<h2[^>]*>(.*?)</h2>"#).map_err(|e| e.to_string())?;
        let link_re = Regex::new(r#"<a[^>]+href="([^"]*/dp/([A-Z0-9]{10})[^"]*)""#)
            .map_err(|e| e.to_string())?;
        let img_re = Regex::new(r#"<img[^>]+class="[^"]*s-image[^"]*"[^>]+src="([^"]+)""#)
            .map_err(|e| e.to_string())?;
        let by_re =
            Regex::new(r#"(?s)>by\s*</span>(.*?)</div>"#).map_err(|e| e.to_string())?;
        let rating_re =
            Regex::new(r#"([0-5](?:\.[0-9])?) out of 5 stars"#).map_err(|e| e.to_string())?;
        let date_re = Regex::new(r#"a-color-secondary a-text-normal">([^<]+)</span>"#)
            .map_err(|e| e.to_string())?;

        let mut seen = HashSet::new();
        let mut items = Vec::new();
        let limit = req.limit.clamp(1, 20);

        for card in html.split(r#"data-component-type="s-search-result""#).skip(1) {
            let Some(link_caps) = link_re.captures(card) else {
                continue;
            };
            let asin = link_caps[2].to_string();
            let raw_href = html_unescape(&link_caps[1]);
            let clean_href = raw_href.split("/ref=").next().unwrap_or(&raw_href);
            let full_url = if clean_href.starts_with("http") {
                clean_href.to_string()
            } else {
                format!("{base}{clean_href}")
            };
            let title = h2_re
                .captures(card)
                .map(|c| strip_html_tags(&c[1]))
                .unwrap_or_default();
            if title.len() < 2 {
                continue;
            }
            if !seen.insert(asin.clone()) {
                continue;
            }

            let cover = img_re
                .captures(card)
                .map(|c| upgrade_amazon_cover(&c[1]))
                .unwrap_or_default();

            let authors = by_re
                .captures(card)
                .map(|c| parse_authors(&c[1]))
                .unwrap_or_default();

            let rating = rating_re
                .captures(card)
                .and_then(|c| c[1].parse::<f64>().ok())
                .map(|r| (r * 2.0).round().clamp(0.0, 10.0) as i64)
                .unwrap_or(0);

            let published_date = date_re
                .captures(card)
                .map(|c| strip_html_tags(&c[1]))
                .unwrap_or_default();

            items.push(MetaRecord {
                id: asin,
                title,
                authors,
                url: full_url,
                source: "Amazon".to_string(),
                cover,
                published_date,
                rating,
                ..Default::default()
            });
            if items.len() >= limit {
                break;
            }
        }

        // Enrich top results in parallel with description, tags, publisher, and language from /dp/{ASIN}
        if fetch_details && max_details > 0 && !items.is_empty() {
            let take = items.len().min(max_details);
            let urls: Vec<String> = items[..take]
                .iter()
                .map(|it| format!("{base}/dp/{}", it.id))
                .collect();
            let details: Vec<Option<(String, String, Vec<String>, Vec<String>)>> =
                std::thread::scope(|s| {
                    let handles: Vec<_> = urls
                        .iter()
                        .map(|u| {
                            s.spawn(move || {
                                https_get_html(u, "en-US,en;q=0.9")
                                    .ok()
                                    .map(|h| extract_amazon_details(&h))
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().ok().flatten())
                        .collect()
                });
            for (item, det) in items[..take].iter_mut().zip(details.into_iter()) {
                if let Some((desc, pub_name, tags, langs)) = det {
                    if !desc.is_empty() {
                        item.description = desc;
                    }
                    if !pub_name.is_empty() {
                        item.publisher = pub_name;
                    }
                    if !tags.is_empty() {
                        item.tags = tags;
                    }
                    if !langs.is_empty() {
                        item.languages = langs;
                    }
                }
            }
        }

        Ok(items)
    });
}
