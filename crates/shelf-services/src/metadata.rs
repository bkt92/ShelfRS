use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use native_tls::TlsConnector;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;

use shelf_core::{CwError, CwResult};

/// Normalized metadata search result matching `cps/services/Metadata.py:MetaRecord`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaRecord {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub url: String,
    pub source: String,
    pub cover: String,
    pub description: String,
    pub publisher: String,
    pub published_date: String,
    pub rating: i64,
    pub tags: Vec<String>,
    pub languages: Vec<String>,
}

/// Query Google Books API over HTTPS (`native-tls`) and map results to `MetaRecord`.
/// Mirrors `cps/metadata_provider/google.py`.
pub fn search_google_books(query: &str, api_key: &str) -> CwResult<Vec<MetaRecord>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let encoded: String = form_urlencoded::byte_serialize(q.as_bytes()).collect();
    let mut path = format!("/books/v1/volumes?q={encoded}&maxResults=10");
    if !api_key.trim().is_empty() {
        let k: String = form_urlencoded::byte_serialize(api_key.trim().as_bytes()).collect();
        path.push_str(&format!("&key={k}"));
    }

    let body = https_get_json("www.googleapis.com", &path)?;
    Ok(parse_google_books_json(&body))
}

/// Dispatch metadata search across hot-reloaded plugins first, falling back to built-in Rust providers:
/// `all` (Open Library + Google Books), `openlibrary`, `google`, `amazon`, `douban`, `comicvine`, `scholar`.
pub fn search_metadata_provider(provider: &str, query: &str, api_key: &str) -> CwResult<Vec<MetaRecord>> {
    let mut keys = std::collections::HashMap::new();
    if !api_key.trim().is_empty() {
        keys.insert("*".to_string(), api_key.trim().to_string());
    }
    search_metadata_provider_with_keys(provider, query, &keys, &std::collections::HashSet::new())
}

/// Dispatch metadata search with per-provider API keys and optional disabled overrides.
pub fn search_metadata_provider_with_keys(
    provider: &str,
    query: &str,
    api_keys: &std::collections::HashMap<String, String>,
    disabled_override: &std::collections::HashSet<String>,
) -> CwResult<Vec<MetaRecord>> {
    if let Some(res) = crate::metadata_plugins::search_via_plugins_with_keys(
        provider,
        query,
        api_keys,
        disabled_override,
    ) {
        return res;
    }
    let key_for = |id: &str| -> String {
        api_keys
            .get(id)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| api_keys.get("*"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let pnorm = provider.trim().to_ascii_lowercase();
    if pnorm != "all" && disabled_override.contains(&pnorm) {
        return Err(CwError::Internal(format!(
            "Metadata provider '{provider}' is disabled"
        )));
    }
    match pnorm.as_str() {
        "openlibrary" | "open library" => search_openlibrary(query),
        "all" => {
            let mut items = Vec::new();
            let mut errs = Vec::new();
            if !disabled_override.contains("openlibrary") {
                match search_openlibrary(query) {
                    Ok(mut ol) => items.append(&mut ol),
                    Err(e) => errs.push(format!("Open Library: {e}")),
                }
            }
            if !disabled_override.contains("google")
                && !disabled_override.contains("google_books")
            {
                let gk = key_for("google_books");
                let gk = if gk.is_empty() { key_for("google") } else { gk };
                match search_google_books(query, &gk) {
                    Ok(mut gb) => items.append(&mut gb),
                    Err(e) => errs.push(format!("Google Books: {e}")),
                }
            }
            if items.is_empty() && !errs.is_empty() {
                return Err(CwError::Internal(errs.join(" | ")));
            }
            Ok(items)
        }
        "google" | "google books" | "google_books" | "google_atom" | "" => {
            let gk = key_for("google_books");
            let gk = if gk.is_empty() { key_for("google") } else { gk };
            let gk = if gk.is_empty() { key_for("google_atom") } else { gk };
            search_google_books(query, &gk)
        }
        "douban" => search_douban(query),
        "comicvine" => search_comicvine(query, &key_for("comicvine")),
        "amazon" => search_amazon(query),
        "scholar" => search_scholar(query),
        _ => search_openlibrary(query),
    }
}

/// Query Open Library Search API (free, no API key required, works well for Vietnamese & international books).
pub fn search_openlibrary(query: &str) -> CwResult<Vec<MetaRecord>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let encoded: String = form_urlencoded::byte_serialize(q.as_bytes()).collect();
    let path = format!("/search.json?q={encoded}&limit=12");
    let body = https_get_json("openlibrary.org", &path)?;
    Ok(parse_openlibrary_json(&body))
}

pub fn parse_openlibrary_json(json_str: &str) -> Vec<MetaRecord> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return Vec::new();
    };
    let Some(docs) = val.get("docs").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    docs.iter()
        .filter_map(|doc| {
            let key = doc.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let title = doc.get("title").and_then(|v| v.as_str())?.trim().to_string();
            if title.is_empty() {
                return None;
            }
            let authors = doc
                .get("author_name")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let publisher = doc
                .get("publisher")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let published_date = doc
                .get("first_publish_year")
                .and_then(|v| v.as_i64())
                .map(|y| y.to_string())
                .unwrap_or_default();
            let cover = doc
                .get("cover_i")
                .and_then(|v| v.as_i64())
                .map(|cid| format!("https://covers.openlibrary.org/b/id/{cid}-L.jpg"))
                .unwrap_or_default();
            let rating = doc
                .get("ratings_average")
                .and_then(|v| v.as_f64())
                .map(|r| (r * 2.0).round().clamp(0.0, 10.0) as i64)
                .unwrap_or(0);
            let tags = doc
                .get("subject")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).take(8).collect())
                .unwrap_or_default();
            let languages = doc
                .get("language")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).take(3).collect())
                .unwrap_or_default();
            let id = if key.is_empty() { title.clone() } else { key.clone() };
            let url = if key.is_empty() {
                String::new()
            } else {
                format!("https://openlibrary.org{key}")
            };
            Some(MetaRecord {
                id,
                title,
                authors,
                url,
                source: "Open Library".into(),
                cover,
                description: doc
                    .get("first_sentence")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first())
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                publisher,
                published_date,
                rating,
                tags,
                languages,
            })
        })
        .collect()
}

pub fn search_douban(query: &str) -> CwResult<Vec<MetaRecord>> {
    let encoded: String = form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
    let body = https_get_json("api.douban.com", &format!("/v2/book/search?q={encoded}&count=10"))?;
    Ok(parse_douban_json(&body))
}

pub fn parse_douban_json(json_str: &str) -> Vec<MetaRecord> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return Vec::new();
    };
    let Some(books) = val.get("books").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    books
        .iter()
        .filter_map(|b| {
            let id = b.get("id").and_then(|v| v.as_str())?.to_string();
            let title = b.get("title").and_then(|v| v.as_str())?.to_string();
            let authors = b.get("author").and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let tags = b.get("tags").and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.get("name").and_then(|n| n.as_str()).map(String::from)).collect())
                .unwrap_or_default();
            Some(MetaRecord {
                id,
                title,
                authors,
                url: b.get("alt").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                source: "Douban".into(),
                cover: b.get("image").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                description: b.get("summary").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                publisher: b.get("publisher").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                published_date: b.get("pubdate").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                rating: b.get("rating").and_then(|r| r.get("average")).and_then(|v| v.as_str()).and_then(|s| s.parse::<f64>().ok()).map(|r| r.round() as i64).unwrap_or(0),
                tags,
                languages: vec!["zho".into()],
            })
        })
        .collect()
}

pub fn search_comicvine(query: &str, api_key: &str) -> CwResult<Vec<MetaRecord>> {
    let encoded: String = form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
    let path = format!("/api/search/?api_key={}&format=json&resources=issue&query={encoded}", api_key.trim());
    let body = https_get_json("comicvine.gamespot.com", &path)?;
    Ok(parse_comicvine_json(&body))
}

pub fn parse_comicvine_json(json_str: &str) -> Vec<MetaRecord> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return Vec::new();
    };
    let Some(items) = val.get("results").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let id = item.get("id")?.to_string();
            let title = item.get("name").or_else(|| item.get("volume").and_then(|v| v.get("name"))).and_then(|v| v.as_str())?.to_string();
            Some(MetaRecord {
                id,
                title,
                authors: Vec::new(),
                url: item.get("site_detail_url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                source: "ComicVine".into(),
                cover: item.get("image").and_then(|i| i.get("medium_url")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                description: item.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                publisher: String::new(),
                published_date: item.get("cover_date").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                rating: 0,
                tags: vec!["Comics".into()],
                languages: Vec::new(),
            })
        })
        .collect()
}

pub fn search_amazon(query: &str) -> CwResult<Vec<MetaRecord>> {
    let encoded: String = form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
    let html = https_get_json("www.amazon.com", &format!("/s?k={encoded}&i=stripbooks"))?;
    Ok(parse_generic_html_results(&html, "Amazon", "https://www.amazon.com"))
}

pub fn search_scholar(query: &str) -> CwResult<Vec<MetaRecord>> {
    let encoded: String = form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
    let html = https_get_json("scholar.google.com", &format!("/scholar?q={encoded}"))?;
    Ok(parse_generic_html_results(&html, "Scholar", "https://scholar.google.com"))
}

fn parse_generic_html_results(html: &str, source: &str, base_url: &str) -> Vec<MetaRecord> {
    let mut out = Vec::new();
    let mut idx = 0usize;
    for segment in html.split("href=\"").skip(1).take(100) {
        let Some((href, rest)) = segment.split_once('"') else { continue };
        let Some(title_start) = rest.find('>') else { continue };
        let Some(title_end) = rest[title_start + 1..].find("</a>") else { continue };
        let raw_title = &rest[title_start + 1..title_start + 1 + title_end];
        let title: String = raw_title
            .split('<')
            .filter_map(|p| p.split('>').last())
            .collect::<String>()
            .trim()
            .to_string();
        if title.len() < 3 || (!href.contains("/dp/") && !href.contains("/ksiazka/") && !href.starts_with("http")) {
            continue;
        }
        let url = if href.starts_with("http") {
            href.to_string()
        } else {
            format!("{base_url}{href}")
        };
        idx += 1;
        out.push(MetaRecord {
            id: format!("{source}-{idx}"),
            title,
            authors: Vec::new(),
            url,
            source: source.to_string(),
            cover: String::new(),
            description: String::new(),
            publisher: String::new(),
            published_date: String::new(),
            rating: 0,
            tags: Vec::new(),
            languages: Vec::new(),
        });
        if out.len() >= 10 {
            break;
        }
    }
    out
}

pub fn parse_google_books_json(json_str: &str) -> Vec<MetaRecord> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return Vec::new();
    };
    let Some(items) = val.get("items").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let id = item.get("id").and_then(|v| v.as_str())?.to_string();
            let info = item.get("volumeInfo")?;
            let title = info.get("title").and_then(|v| v.as_str())?.to_string();
            let authors = info
                .get("authors")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let tags = info
                .get("categories")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let cover = info
                .get("imageLinks")
                .and_then(|il| il.get("thumbnail").or_else(|| il.get("smallThumbnail")))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .replace("http://", "https://");
            let rating = info
                .get("averageRating")
                .and_then(|v| v.as_f64())
                .map(|r| (r * 2.0).round() as i64)
                .unwrap_or(0);
            let languages = info
                .get("language")
                .and_then(|v| v.as_str())
                .map(|l| vec![l.to_string()])
                .unwrap_or_default();

            Some(MetaRecord {
                id,
                title,
                authors,
                url: info
                    .get("infoLink")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                source: "Google Books".into(),
                cover,
                description: info
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                publisher: info
                    .get("publisher")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                published_date: info
                    .get("publishedDate")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                rating,
                tags,
                languages,
            })
        })
        .collect()
}

fn https_get_json(host: &str, path: &str) -> CwResult<String> {
    let addr = format!("{host}:443")
        .to_socket_addrs()
        .map_err(|e| CwError::Internal(format!("DNS lookup failed: {e}")))?
        .next()
        .ok_or_else(|| CwError::Internal("Host resolved to no addresses".into()))?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10))
        .map_err(|e| CwError::Internal(format!("HTTPS connect failed: {e}")))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
    let connector = TlsConnector::new()
        .map_err(|e| CwError::Internal(format!("TLS init failed: {e}")))?;
    let mut tls = connector
        .connect(host, tcp)
        .map_err(|e| CwError::Internal(format!("TLS handshake failed: {e}")))?;

    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Calibre-Web-RS/0.6.28\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    tls.write_all(req.as_bytes())
        .map_err(|e| CwError::Internal(e.to_string()))?;
    tls.flush().map_err(|e| CwError::Internal(e.to_string()))?;

    let mut raw = Vec::new();
    tls.read_to_end(&mut raw)
        .map_err(|e| CwError::Internal(e.to_string()))?;
    let text = String::from_utf8_lossy(&raw);
    let Some((headers, body)) = text.split_once("\r\n\r\n") else {
        return Err(CwError::Internal("Malformed HTTP response".into()));
    };
    let status = headers
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(500);
    let decoded = if headers.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        decode_chunked(body)
    } else {
        body.to_string()
    };
    if !(200..300).contains(&status) {
        let hint = if status == 429 && host.contains("googleapis") {
            " (rate-limited — add a Google Books API key or switch provider to Open Library)"
        } else {
            ""
        };
        return Err(CwError::Internal(format!("{host} returned HTTP {status}{hint}")));
    }
    Ok(decoded)
}

fn decode_chunked(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    loop {
        let Some((len_line, after)) = rest.split_once("\r\n") else {
            break;
        };
        let len_hex = len_line.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(len_hex, 16) else {
            break;
        };
        if len == 0 || after.len() < len {
            break;
        }
        out.push_str(&after[..len]);
        rest = after[len..].strip_prefix("\r\n").unwrap_or(&after[len..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_google_books_json() {
        let sample = r#"{
            "items": [{
                "id": "abc123",
                "volumeInfo": {
                    "title": "Dune",
                    "authors": ["Frank Herbert"],
                    "publisher": "Chilton",
                    "publishedDate": "1965",
                    "description": "Arrakis",
                    "categories": ["Fiction"],
                    "averageRating": 4.5,
                    "language": "en",
                    "imageLinks": { "thumbnail": "http://books.google.com/cover.jpg" }
                }
            }]
        }"#;
        let records = parse_google_books_json(sample);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].title, "Dune");
        assert_eq!(records[0].rating, 9);
        assert!(records[0].cover.starts_with("https://"));
    }

    #[test]
    fn test_decode_chunked() {
        assert_eq!(decode_chunked("5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n"), "hello world");
    }

    #[test]
    fn test_parse_douban_and_comicvine_json() {
        let douban = r#"{"books":[{"id":"d1","title":"三体","author":["刘慈欣"],"publisher":"重庆出版社","pubdate":"2008","summary":"Sci-Fi","rating":{"average":"8.9"},"tags":[{"name":"科幻"}]}]}"#;
        let dr = parse_douban_json(douban);
        assert_eq!(dr.len(), 1);
        assert_eq!(dr[0].source, "Douban");
        assert_eq!(dr[0].rating, 9);

        let cv = r#"{"results":[{"id":42,"name":"Saga #1","site_detail_url":"https://cv/1","image":{"medium_url":"https://cv/img.jpg"}}]}"#;
        let cr = parse_comicvine_json(cv);
        assert_eq!(cr.len(), 1);
        assert_eq!(cr[0].title, "Saga #1");
    }

    #[test]
    fn test_parse_openlibrary_json() {
        let sample = r#"{"docs":[{"key":"/works/OL1W","title":"Đàn ông sao hỏa","author_name":["John Gray"],"publisher":["NXB TP HCM"],"first_publish_year":2010,"cover_i":12345,"ratings_average":4.2,"subject":["Psychology"],"language":["vie"]}]}"#;
        let res = parse_openlibrary_json(sample);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].source, "Open Library");
        assert_eq!(res[0].cover, "https://covers.openlibrary.org/b/id/12345-L.jpg");
        assert_eq!(res[0].rating, 8);
        assert_eq!(res[0].languages, vec!["vie"]);
    }
}
