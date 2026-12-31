use shelf_meta_plugins::{https_get_json, run_plugin, strip_html_tags, url_encode, MetaRecord};

fn main() {
    run_plugin(|req| {
        let limit = req.limit.clamp(1, 20);
        let url = format!(
            "https://api.crossref.org/works?query={}&rows={limit}",
            url_encode(&req.query)
        );
        let body = https_get_json(&url, "en-US,en;q=0.9")?;
        let val: serde_json::Value =
            serde_json::from_str(&body).map_err(|e| format!("Invalid CrossRef JSON: {e}"))?;
        let Some(raw_items) = val
            .get("message")
            .and_then(|m| m.get("items"))
            .and_then(|v| v.as_array())
        else {
            return Ok(Vec::new());
        };

        let mut items = Vec::new();
        for item in raw_items.iter().take(limit) {
            let title = item
                .get("title")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .map(strip_html_tags)
                .unwrap_or_default();
            if title.is_empty() {
                continue;
            }
            let doi = item
                .get("DOI")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let authors = item
                .get("author")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|a| {
                            let given = a.get("given").and_then(|v| v.as_str()).unwrap_or("").trim();
                            let family = a.get("family").and_then(|v| v.as_str()).unwrap_or("").trim();
                            let full = format!("{given} {family}").trim().to_string();
                            if !full.is_empty() {
                                Some(full)
                            } else {
                                a.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string())
                            }
                        })
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let publisher = item
                .get("publisher")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let published_date = item
                .get("issued")
                .or_else(|| item.get("created"))
                .and_then(|d| d.get("date-parts"))
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_array())
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|p| p.as_i64())
                        .map(|n| format!("{n:02}"))
                        .collect::<Vec<_>>()
                        .join("-")
                })
                .unwrap_or_default();
            let description = item
                .get("abstract")
                .and_then(|v| v.as_str())
                .map(strip_html_tags)
                .unwrap_or_default();
            let tags = item
                .get("subject")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .take(8)
                        .collect()
                })
                .unwrap_or_default();
            let url = item
                .get("URL")
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or_else(|| {
                    if doi.is_empty() {
                        String::new()
                    } else {
                        format!("https://doi.org/{doi}")
                    }
                });
            let id = if doi.is_empty() { title.clone() } else { doi };
            items.push(MetaRecord {
                id,
                title,
                authors,
                url,
                source: "Scholar (CrossRef)".to_string(),
                description,
                publisher,
                published_date,
                tags,
                ..Default::default()
            });
        }
        Ok(items)
    });
}
