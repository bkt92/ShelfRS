//! Tiny shared SDK for standalone Rust metadata scraper plugins.
//! Communicates via JSON on stdin -> JSON on stdout with zero dependency on `shelfrs`.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use native_tls::TlsConnector;
use regex::Regex;
use serde::{Deserialize, Serialize};
use url::{form_urlencoded, Url};

#[derive(Debug, Deserialize)]
pub struct PluginRequest {
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default)]
    pub config: serde_json::Value,
}

fn default_limit() -> usize {
    10
}

#[derive(Debug, Serialize, Default)]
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

#[derive(Debug, Serialize)]
struct PluginResponse {
    items: Vec<MetaRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub fn run_plugin<F>(handler: F)
where
    F: FnOnce(&PluginRequest) -> Result<Vec<MetaRecord>, String>,
{
    let mut raw = String::new();
    let _ = io::stdin().read_to_string(&mut raw);
    let req: PluginRequest = match serde_json::from_str(raw.trim()) {
        Ok(r) => r,
        Err(e) => {
            emit(PluginResponse {
                items: Vec::new(),
                error: Some(format!("Invalid request JSON: {e}")),
            });
            return;
        }
    };
    if req.query.trim().is_empty() {
        emit(PluginResponse {
            items: Vec::new(),
            error: None,
        });
        return;
    }
    match handler(&req) {
        Ok(items) => emit(PluginResponse { items, error: None }),
        Err(err) => emit(PluginResponse {
            items: Vec::new(),
            error: Some(err),
        }),
    }
}

fn emit(resp: PluginResponse) {
    if let Ok(json) = serde_json::to_string(&resp) {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{json}");
        let _ = out.flush();
    }
}

pub fn url_encode(s: &str) -> String {
    form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

pub fn strip_html_tags(input: &str) -> String {
    let re = Regex::new(r"(?s)<[^>]+>").unwrap();
    let ws = Regex::new(r"\s+").unwrap();
    let unescaped = html_unescape(&re.replace_all(input, " "));
    ws.replace_all(&unescaped, " ").trim().to_string()
}

pub fn html_unescape(raw: &str) -> String {
    let mut s = raw
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ");
    if s.contains("&#") {
        let re = Regex::new(r"&#(x[0-9a-fA-F]+|[0-9]+);").unwrap();
        s = re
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

pub fn https_get_html(url_str: &str, accept_lang: &str) -> Result<String, String> {
    https_get(url_str, "text/html,application/xhtml+xml", accept_lang)
}

pub fn https_get_json(url_str: &str, accept_lang: &str) -> Result<String, String> {
    https_get(url_str, "application/json", accept_lang)
}

fn https_get(url_str: &str, accept: &str, accept_lang: &str) -> Result<String, String> {
    let mut current = url_str.trim().to_string();
    for _ in 0..5 {
        let parsed = Url::parse(&current).map_err(|e| format!("Invalid URL: {e}"))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| "URL missing host".to_string())?
            .to_string();
        let port = parsed.port().unwrap_or(443);
        let mut path = parsed.path().to_string();
        if path.is_empty() {
            path.push('/');
        }
        if let Some(q) = parsed.query() {
            path.push('?');
            path.push_str(q);
        }

        let addr = format!("{host}:{port}")
            .to_socket_addrs()
            .map_err(|e| format!("DNS lookup failed for {host}: {e}"))?
            .next()
            .ok_or_else(|| format!("{host} resolved to no addresses"))?;
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10))
            .map_err(|e| format!("Connect failed: {e}"))?;
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(12)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));

        let connector = TlsConnector::new().map_err(|e| format!("TLS init failed: {e}"))?;
        let mut tls = connector
            .connect(&host, tcp)
            .map_err(|e| format!("TLS handshake failed: {e}"))?;

        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0\r\nAccept: {accept}\r\nAccept-Language: {accept_lang}\r\nConnection: close\r\n\r\n"
        );
        tls.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
        tls.flush().map_err(|e| e.to_string())?;

        let mut raw = Vec::new();
        tls.read_to_end(&mut raw).map_err(|e| e.to_string())?;

        let sep = b"\r\n\r\n";
        let Some(pos) = raw.windows(sep.len()).position(|w| w == sep) else {
            return Err("Malformed HTTP response".to_string());
        };
        let head = String::from_utf8_lossy(&raw[..pos]);
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(502);
        let mut is_chunked = false;
        let mut location = None;
        for line in head.lines().skip(1) {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("transfer-encoding")
                    && v.to_ascii_lowercase().contains("chunked")
                {
                    is_chunked = true;
                } else if k.trim().eq_ignore_ascii_case("location") {
                    location = Some(v.trim().to_string());
                }
            }
        }
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if let Some(loc) = location {
                if let Ok(next_url) = parsed.join(&loc) {
                    current = next_url.to_string();
                    continue;
                }
            }
        }
        if !(200..300).contains(&status) {
            return Err(format!("{host} returned HTTP {status}"));
        }
        let body_bytes = &raw[pos + sep.len()..];
        let body = if is_chunked {
            decode_chunked(body_bytes)
        } else {
            body_bytes.to_vec()
        };
        return Ok(String::from_utf8_lossy(&body).into_owned());
    }
    Err("Too many redirects".to_string())
}

fn decode_chunked(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < input.len() {
        let Some(rel_end) = input[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = String::from_utf8_lossy(&input[pos..pos + rel_end]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_hex, 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        pos += rel_end + 2;
        if pos + size > input.len() {
            out.extend_from_slice(&input[pos..]);
            break;
        }
        out.extend_from_slice(&input[pos..pos + size]);
        pos += size + 2;
    }
    out
}
