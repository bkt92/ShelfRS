use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use native_tls::TlsConnector;

use shelf_core::{CwError, CwResult};

#[derive(Debug, Clone)]
pub struct HttpsResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpsResponse {
    pub fn body_string(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Minimal HTTP/1.1 over TLS client built on `native-tls` (zero extra crates).
pub fn https_request(
    method: &str,
    host: &str,
    path: &str,
    extra_headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> CwResult<HttpsResponse> {
    let addr = format!("{host}:443")
        .to_socket_addrs()
        .map_err(|e| CwError::Internal(format!("DNS lookup failed for {host}: {e}")))?
        .next()
        .ok_or_else(|| CwError::Internal(format!("{host} resolved to no addresses")))?;

    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10))
        .map_err(|e| CwError::Internal(format!("HTTPS connect failed: {e}")))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));

    let connector = TlsConnector::new()
        .map_err(|e| CwError::Internal(format!("TLS init failed: {e}")))?;
    let mut tls = connector
        .connect(host, tcp)
        .map_err(|e| CwError::Internal(format!("TLS handshake failed: {e}")))?;

    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Calibre-Web-RS\r\nConnection: close\r\n"
    );
    for (k, v) in extra_headers {
        if k.contains('\r') || k.contains('\n') || v.contains('\r') || v.contains('\n') {
            continue;
        }
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(payload) = body {
        req.push_str(&format!("Content-Length: {}\r\n\r\n", payload.len()));
        tls.write_all(req.as_bytes())
            .map_err(|e| CwError::Internal(e.to_string()))?;
        tls.write_all(payload)
            .map_err(|e| CwError::Internal(e.to_string()))?;
    } else {
        req.push_str("\r\n");
        tls.write_all(req.as_bytes())
            .map_err(|e| CwError::Internal(e.to_string()))?;
    }
    tls.flush().map_err(|e| CwError::Internal(e.to_string()))?;

    let mut raw = Vec::new();
    tls.read_to_end(&mut raw)
        .map_err(|e| CwError::Internal(e.to_string()))?;

    parse_http_response(&raw)
}

/// Perform an HTTP or HTTPS request to a full URL (supports custom ports and follows redirects for GET/HEAD).
pub fn request_url(
    method: &str,
    url_str: &str,
    extra_headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> CwResult<HttpsResponse> {
    let mut current = url_str.trim().to_string();
    let can_redirect = method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD");
    for _ in 0..5 {
        let parsed = url::Url::parse(&current)
            .map_err(|e| CwError::Internal(format!("Invalid URL '{current}': {e}")))?;
        let scheme = parsed.scheme().to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(CwError::Internal(format!(
                "Unsupported URL scheme '{scheme}' in '{current}'"
            )));
        }
        let is_https = scheme == "https";
        let host = parsed
            .host_str()
            .ok_or_else(|| CwError::Internal(format!("URL missing host: {current}")))?
            .to_string();
        let default_port = if is_https { 443 } else { 80 };
        let port = parsed.port().unwrap_or(default_port);
        let host_for_header = if port == default_port {
            host.clone()
        } else {
            format!("{host}:{port}")
        };
        let mut path = parsed.path().to_string();
        if path.is_empty() {
            path.push('/');
        }
        if let Some(q) = parsed.query() {
            path.push('?');
            path.push_str(q);
        }

        let connect_host = host.trim_start_matches('[').trim_end_matches(']');
        let addr = (connect_host, port)
            .to_socket_addrs()
            .map_err(|e| CwError::Internal(format!("DNS lookup failed for {host}: {e}")))?
            .next()
            .ok_or_else(|| CwError::Internal(format!("{host} resolved to no addresses")))?;

        let tcp = TcpStream::connect_timeout(&addr, timeout.min(Duration::from_secs(10)))
            .map_err(|e| CwError::Internal(format!("Connect failed for {host}:{port}: {e}")))?;
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout.min(Duration::from_secs(10))));

        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host_for_header}\r\nUser-Agent: ShelfRS/0.6.28\r\nConnection: close\r\n"
        );
        for (k, v) in extra_headers {
            if k.contains('\r') || k.contains('\n') || v.contains('\r') || v.contains('\n') {
                continue;
            }
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if let Some(payload) = body {
            req.push_str(&format!("Content-Length: {}\r\n\r\n", payload.len()));
        } else {
            req.push_str("\r\n");
        }

        let mut raw = Vec::new();
        if is_https {
            let connector = TlsConnector::new()
                .map_err(|e| CwError::Internal(format!("TLS init failed: {e}")))?;
            let tls_domain = host.trim_start_matches('[').trim_end_matches(']');
            let mut tls = connector
                .connect(tls_domain, tcp)
                .map_err(|e| CwError::Internal(format!("TLS handshake failed: {e}")))?;
            tls.write_all(req.as_bytes())
                .map_err(|e| CwError::Internal(e.to_string()))?;
            if let Some(payload) = body {
                tls.write_all(payload)
                    .map_err(|e| CwError::Internal(e.to_string()))?;
            }
            tls.flush().map_err(|e| CwError::Internal(e.to_string()))?;
            tls.read_to_end(&mut raw)
                .map_err(|e| CwError::Internal(e.to_string()))?;
        } else {
            let mut stream = tcp;
            stream
                .write_all(req.as_bytes())
                .map_err(|e| CwError::Internal(e.to_string()))?;
            if let Some(payload) = body {
                stream
                    .write_all(payload)
                    .map_err(|e| CwError::Internal(e.to_string()))?;
            }
            stream.flush().map_err(|e| CwError::Internal(e.to_string()))?;
            stream
                .read_to_end(&mut raw)
                .map_err(|e| CwError::Internal(e.to_string()))?;
        }

        let resp = parse_http_response(&raw)?;
        if can_redirect && matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            if let Some(loc) = resp.header("location") {
                if let Ok(next_url) = parsed.join(loc) {
                    current = next_url.to_string();
                    continue;
                }
            }
        }
        return Ok(resp);
    }
    Err(CwError::Internal("Too many HTTP redirects".into()))
}

/// Perform an HTTPS GET to a full URL (upgrading `http://` to `https://` when following redirects).
pub fn https_get_url(
    url_str: &str,
    extra_headers: &[(&str, &str)],
    timeout: Duration,
) -> CwResult<HttpsResponse> {
    let mut current = url_str.trim().to_string();
    for _ in 0..5 {
        let parsed = url::Url::parse(&current)
            .map_err(|e| CwError::Internal(format!("Invalid URL '{current}': {e}")))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| CwError::Internal(format!("URL missing host: {current}")))?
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
            .map_err(|e| CwError::Internal(format!("DNS lookup failed for {host}: {e}")))?
            .next()
            .ok_or_else(|| CwError::Internal(format!("{host} resolved to no addresses")))?;

        let tcp = TcpStream::connect_timeout(&addr, timeout.min(Duration::from_secs(10)))
            .map_err(|e| CwError::Internal(format!("HTTPS connect failed: {e}")))?;
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout.min(Duration::from_secs(10))));

        let connector = TlsConnector::new()
            .map_err(|e| CwError::Internal(format!("TLS init failed: {e}")))?;
        let mut tls = connector
            .connect(&host, tcp)
            .map_err(|e| CwError::Internal(format!("TLS handshake failed: {e}")))?;

        let mut req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Mozilla/5.0 (X11; Linux x86_64) Calibre-Web-RS/0.6.28\r\nConnection: close\r\n"
        );
        for (k, v) in extra_headers {
            if k.contains('\r') || k.contains('\n') || v.contains('\r') || v.contains('\n') {
                continue;
            }
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        tls.write_all(req.as_bytes())
            .map_err(|e| CwError::Internal(e.to_string()))?;
        tls.flush().map_err(|e| CwError::Internal(e.to_string()))?;

        let mut raw = Vec::new();
        tls.read_to_end(&mut raw)
            .map_err(|e| CwError::Internal(e.to_string()))?;
        let resp = parse_http_response(&raw)?;
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            if let Some(loc) = resp.header("location") {
                if let Ok(next_url) = parsed.join(loc) {
                    current = next_url.to_string();
                    continue;
                }
            }
        }
        return Ok(resp);
    }
    Err(CwError::Internal("Too many HTTP redirects".into()))
}

pub fn parse_http_response(raw: &[u8]) -> CwResult<HttpsResponse> {
    let sep = b"\r\n\r\n";
    let Some(pos) = raw.windows(sep.len()).position(|w| w == sep) else {
        return Err(CwError::Internal("Malformed HTTP response".into()));
    };
    let head = String::from_utf8_lossy(&raw[..pos]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(502);

    let mut headers = Vec::new();
    let mut is_chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
            headers.push((key, val));
        }
    }

    let body_bytes = &raw[pos + sep.len()..];
    let body = if is_chunked {
        decode_chunked_bytes(body_bytes)
    } else {
        body_bytes.to_vec()
    };

    Ok(HttpsResponse {
        status,
        headers,
        body,
    })
}

pub fn decode_chunked_bytes(input: &[u8]) -> Vec<u8> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_http_response_chunked() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n3\r\n:1}\r\n0\r\n\r\n";
        let resp = parse_http_response(raw).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.header("content-type"), Some("application/json"));
        assert_eq!(resp.body_string(), "{\"a\":1}");
    }
}
