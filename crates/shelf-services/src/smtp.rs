use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use native_tls::{TlsConnector, TlsStream};

use shelf_core::{CwError, CwResult};

pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    /// `0` = plain SMTP, `1` = STARTTLS (e.g. port 587), `2` = implicit SSL/TLS (e.g. port 465).
    pub use_ssl: i64,
    pub login: String,
    pub password: String,
    pub from: String,
}

pub struct EmailAttachment {
    pub filename: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

enum SmtpStream {
    Plain(TcpStream),
    Tls(TlsStream<TcpStream>),
}

impl Read for SmtpStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            SmtpStream::Plain(s) => s.read(buf),
            SmtpStream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for SmtpStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            SmtpStream::Plain(s) => s.write(buf),
            SmtpStream::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            SmtpStream::Plain(s) => s.flush(),
            SmtpStream::Tls(s) => s.flush(),
        }
    }
}

/// Send an email with an optional attachment over plain SMTP, STARTTLS, or implicit SSL/TLS.
pub fn send_smtp_email(
    cfg: &SmtpConfig,
    to: &str,
    subject: &str,
    body_text: &str,
    attachment: Option<&EmailAttachment>,
) -> CwResult<()> {
    let host = cfg.host.trim();
    let addr = format!("{host}:{}", cfg.port)
        .to_socket_addrs()
        .map_err(|e| CwError::Internal(format!("SMTP DNS error: {e}")))?
        .next()
        .ok_or_else(|| CwError::Internal("SMTP host resolved to no addresses".into()))?;

    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(15))
        .map_err(|e| CwError::Internal(format!("SMTP connect failed: {e}")))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(30)));

    let mut reader = if cfg.use_ssl == 2 {
        let connector = TlsConnector::new()
            .map_err(|e| CwError::Internal(format!("TLS init failed: {e}")))?;
        let tls = connector
            .connect(host, tcp)
            .map_err(|e| CwError::Internal(format!("SMTP TLS handshake failed: {e}")))?;
        BufReader::new(SmtpStream::Tls(tls))
    } else {
        BufReader::new(SmtpStream::Plain(tcp))
    };

    expect_code(&mut reader, &[220])?;
    send_cmd(reader.get_mut(), "EHLO shelfrs")?;
    expect_code(&mut reader, &[250])?;

    if cfg.use_ssl == 1 {
        send_cmd(reader.get_mut(), "STARTTLS")?;
        expect_code(&mut reader, &[220])?;
        let inner = reader.into_inner();
        let SmtpStream::Plain(raw_tcp) = inner else {
            return Err(CwError::Internal("Unexpected TLS state during STARTTLS".into()));
        };
        let connector = TlsConnector::new()
            .map_err(|e| CwError::Internal(format!("TLS init failed: {e}")))?;
        let tls = connector
            .connect(host, raw_tcp)
            .map_err(|e| CwError::Internal(format!("SMTP STARTTLS handshake failed: {e}")))?;
        reader = BufReader::new(SmtpStream::Tls(tls));
        send_cmd(reader.get_mut(), "EHLO shelfrs")?;
        expect_code(&mut reader, &[250])?;
    }

    if !cfg.login.trim().is_empty() && !cfg.password.is_empty() {
        let auth_raw = format!("\0{}\0{}", cfg.login.trim(), cfg.password);
        let auth_b64 = STANDARD.encode(auth_raw.as_bytes());
        send_cmd(reader.get_mut(), &format!("AUTH PLAIN {auth_b64}"))?;
        expect_code(&mut reader, &[235])?;
    }

    let from_addr = extract_email_addr(&cfg.from);
    let to_addr = extract_email_addr(to);
    send_cmd(reader.get_mut(), &format!("MAIL FROM:<{from_addr}>"))?;
    expect_code(&mut reader, &[250])?;
    send_cmd(reader.get_mut(), &format!("RCPT TO:<{to_addr}>"))?;
    expect_code(&mut reader, &[250, 251])?;
    send_cmd(reader.get_mut(), "DATA")?;
    expect_code(&mut reader, &[354])?;

    let msg = build_mime_message(&cfg.from, to, subject, body_text, attachment);
    for line in msg.lines() {
        let escaped = if line.starts_with('.') {
            format!(".{line}")
        } else {
            line.to_string()
        };
        reader
            .get_mut()
            .write_all(format!("{escaped}\r\n").as_bytes())
            .map_err(|e| CwError::Internal(e.to_string()))?;
    }
    reader
        .get_mut()
        .write_all(b".\r\n")
        .map_err(|e| CwError::Internal(e.to_string()))?;
    reader
        .get_mut()
        .flush()
        .map_err(|e| CwError::Internal(e.to_string()))?;
    expect_code(&mut reader, &[250])?;

    let _ = send_cmd(reader.get_mut(), "QUIT");
    Ok(())
}

fn send_cmd(writer: &mut SmtpStream, cmd: &str) -> CwResult<()> {
    writer
        .write_all(format!("{cmd}\r\n").as_bytes())
        .map_err(|e| CwError::Internal(format!("SMTP write failed: {e}")))?;
    writer
        .flush()
        .map_err(|e| CwError::Internal(format!("SMTP flush failed: {e}")))
}

fn expect_code(reader: &mut BufReader<SmtpStream>, allowed: &[u16]) -> CwResult<String> {
    let mut full = String::new();
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| CwError::Internal(format!("SMTP read failed: {e}")))?;
        if n == 0 {
            return Err(CwError::Internal("SMTP connection closed unexpectedly".into()));
        }
        full.push_str(&line);
        let bytes = line.as_bytes();
        if bytes.len() >= 4 && bytes[3] == b' ' {
            let code = std::str::from_utf8(&bytes[..3])
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            if allowed.contains(&code) {
                return Ok(full);
            }
            return Err(CwError::Internal(format!("SMTP unexpected reply: {}", full.trim())));
        }
    }
}

fn extract_email_addr(raw: &str) -> &str {
    if let Some(start) = raw.find('<') {
        if let Some(end) = raw[start + 1..].find('>') {
            return raw[start + 1..start + 1 + end].trim();
        }
    }
    raw.trim()
}

pub fn build_mime_message(
    from: &str,
    to: &str,
    subject: &str,
    body_text: &str,
    attachment: Option<&EmailAttachment>,
) -> String {
    let boundary = "----CalibreWebRsMimeBoundary";
    let mut out = format!(
        "From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\n"
    );
    if let Some(att) = attachment {
        out.push_str(&format!(
            "Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n\
             --{boundary}\r\nContent-Type: text/plain; charset=\"utf-8\"\r\n\r\n{body_text}\r\n\
             --{boundary}\r\nContent-Type: {}; name=\"{}\"\r\n\
             Content-Transfer-Encoding: base64\r\n\
             Content-Disposition: attachment; filename=\"{}\"\r\n\r\n",
            att.mime_type, att.filename, att.filename
        ));
        let b64 = STANDARD.encode(&att.bytes);
        for chunk in b64.as_bytes().chunks(76) {
            out.push_str(&String::from_utf8_lossy(chunk));
            out.push_str("\r\n");
        }
        out.push_str(&format!("--{boundary}--\r\n"));
    } else {
        out.push_str(&format!(
            "Content-Type: text/plain; charset=\"utf-8\"\r\n\r\n{body_text}\r\n"
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn test_smtp_send_against_mock_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(sock.try_clone().unwrap());
            sock.write_all(b"220 mock ready\r\n").unwrap();
            let mut got_data = String::new();
            let mut in_data = false;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                if in_data {
                    if line.trim() == "." {
                        sock.write_all(b"250 queued\r\n").unwrap();
                        in_data = false;
                    } else {
                        got_data.push_str(&line);
                    }
                } else if line.starts_with("EHLO") {
                    sock.write_all(b"250 mock ok\r\n").unwrap();
                } else if line.starts_with("MAIL FROM") || line.starts_with("RCPT TO") {
                    sock.write_all(b"250 ok\r\n").unwrap();
                } else if line.starts_with("DATA") {
                    sock.write_all(b"354 go ahead\r\n").unwrap();
                    in_data = true;
                } else if line.starts_with("QUIT") {
                    sock.write_all(b"221 bye\r\n").unwrap();
                    break;
                }
            }
            got_data
        });

        let cfg = SmtpConfig {
            host: "127.0.0.1".into(),
            port,
            use_ssl: 0,
            login: String::new(),
            password: String::new(),
            from: "Calibre-Web <noreply@example.org>".into(),
        };
        let att = EmailAttachment {
            filename: "dune.epub".into(),
            mime_type: "application/epub+zip".into(),
            bytes: b"EPUBDATA".to_vec(),
        };
        send_smtp_email(&cfg, "reader@kindle.com", "Dune", "Sent by ShelfRS", Some(&att)).unwrap();
        let data = handle.join().unwrap();
        assert!(data.contains("Subject: Dune"));
        assert!(data.contains("dune.epub"));
    }
}
