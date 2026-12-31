use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use native_tls::{TlsConnector, TlsStream};

use shelf_core::{CwError, CwResult};

#[derive(Debug, Clone)]
pub struct LdapConfig {
    pub host: String,
    pub port: u16,
    /// `0` = plain LDAP, `1` = implicit TLS (LDAPS).
    pub encryption: i64,
    pub dn: String,
    pub user_object: String,
    pub service_username: String,
    pub service_password: String,
}

enum LdapStream {
    Plain(TcpStream),
    Tls(TlsStream<TcpStream>),
}

impl Read for LdapStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            LdapStream::Plain(s) => s.read(buf),
            LdapStream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for LdapStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            LdapStream::Plain(s) => s.write(buf),
            LdapStream::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            LdapStream::Plain(s) => s.flush(),
            LdapStream::Tls(s) => s.flush(),
        }
    }
}

/// Authenticate a user via LDAPv3 Simple Bind (`RFC 4511` BER encoding).
/// Mirrors `cps/services/simpleldap.py:bind_user`.
pub fn ldap_simple_bind(cfg: &LdapConfig, username: &str, password: &str) -> CwResult<bool> {
    if password.is_empty() || cfg.host.trim().is_empty() {
        return Ok(false);
    }
    let user_filter = cfg.user_object.replace("%s", username.trim());
    let bind_dn = if user_filter.contains('=') {
        format!("{user_filter},{}", cfg.dn.trim())
    } else {
        format!("uid={},{}", username.trim(), cfg.dn.trim())
    };
    ldap_bind_dn(cfg, &bind_dn, password)
}

pub fn ldap_bind_dn(cfg: &LdapConfig, bind_dn: &str, password: &str) -> CwResult<bool> {
    let host = cfg.host.trim();
    let addr = format!("{host}:{}", cfg.port)
        .to_socket_addrs()
        .map_err(|e| CwError::Internal(format!("LDAP DNS error: {e}")))?
        .next()
        .ok_or_else(|| CwError::Internal("LDAP host resolved to no addresses".into()))?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10))
        .map_err(|e| CwError::Internal(format!("LDAP connect failed: {e}")))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));

    let mut stream = if cfg.encryption == 1 || cfg.port == 636 {
        let connector = TlsConnector::new()
            .map_err(|e| CwError::Internal(format!("LDAP TLS init failed: {e}")))?;
        let tls = connector
            .connect(host, tcp)
            .map_err(|e| CwError::Internal(format!("LDAP TLS handshake failed: {e}")))?;
        LdapStream::Tls(tls)
    } else {
        LdapStream::Plain(tcp)
    };

    let packet = encode_bind_request(1, bind_dn, password);
    stream
        .write_all(&packet)
        .map_err(|e| CwError::Internal(format!("LDAP write failed: {e}")))?;
    stream
        .flush()
        .map_err(|e| CwError::Internal(format!("LDAP flush failed: {e}")))?;

    let mut resp = [0u8; 512];
    let n = stream
        .read(&mut resp)
        .map_err(|e| CwError::Internal(format!("LDAP read failed: {e}")))?;
    let _ = stream.write_all(&encode_unbind_request(2));
    Ok(parse_bind_response_code(&resp[..n]) == Some(0))
}

/// Encode an LDAPv3 BindRequest (message ID + version 3 + DN + simple auth password).
pub fn encode_bind_request(msg_id: u32, dn: &str, password: &str) -> Vec<u8> {
    let mut body = Vec::new();
    // version = INTEGER 3
    body.extend_from_slice(&[0x02, 0x01, 0x03]);
    // name = OCTET STRING (dn)
    push_ber_tlv(&mut body, 0x04, dn.as_bytes());
    // authentication = [0] IMPLICIT OCTET STRING (simple password)
    push_ber_tlv(&mut body, 0x80, password.as_bytes());

    let mut msg = Vec::new();
    msg.extend_from_slice(&[0x02, 0x01, msg_id as u8]);
    push_ber_tlv(&mut msg, 0x60, &body);

    let mut full = Vec::new();
    push_ber_tlv(&mut full, 0x30, &msg);
    full
}

fn encode_unbind_request(msg_id: u32) -> Vec<u8> {
    let mut msg = Vec::new();
    msg.extend_from_slice(&[0x02, 0x01, msg_id as u8, 0x42, 0x00]);
    let mut full = Vec::new();
    push_ber_tlv(&mut full, 0x30, &msg);
    full
}

/// Parse resultCode ENUMERATED inside LDAPv3 BindResponse (APPLICATION 1 = 0x61).
pub fn parse_bind_response_code(bytes: &[u8]) -> Option<u8> {
    let pos = bytes.iter().position(|&b| b == 0x61)?;
    let slice = &bytes[pos + 1..];
    let (_len, after_len) = read_ber_len(slice)?;
    if after_len.len() >= 3 && after_len[0] == 0x0A && after_len[1] == 0x01 {
        Some(after_len[2])
    } else {
        None
    }
}

fn push_ber_tlv(out: &mut Vec<u8>, tag: u8, value: &[u8]) {
    out.push(tag);
    let len = value.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xFF) as u8);
    }
    out.extend_from_slice(value);
}

fn read_ber_len(bytes: &[u8]) -> Option<(usize, &[u8])> {
    let first = *bytes.first()?;
    if first < 0x80 {
        Some((first as usize, &bytes[1..]))
    } else {
        let count = (first & 0x7F) as usize;
        if count == 0 || bytes.len() < 1 + count {
            return None;
        }
        let mut len = 0usize;
        for &b in &bytes[1..1 + count] {
            len = (len << 8) | (b as usize);
        }
        Some((len, &bytes[1 + count..]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ldap_ber_bind_encode_and_parse_response() {
        let pkt = encode_bind_request(1, "uid=alice,dc=example,dc=org", "secret");
        assert_eq!(pkt[0], 0x30);
        assert!(pkt.windows(b"uid=alice,dc=example,dc=org".len()).any(|w| w == b"uid=alice,dc=example,dc=org"));

        // Mock BindResponse with resultCode = 0 (success)
        let ok_resp = [0x30, 0x0C, 0x02, 0x01, 0x01, 0x61, 0x07, 0x0A, 0x01, 0x00, 0x04, 0x00, 0x04, 0x00];
        assert_eq!(parse_bind_response_code(&ok_resp), Some(0));

        // Mock BindResponse with resultCode = 49 (invalidCredentials)
        let err_resp = [0x30, 0x0C, 0x02, 0x01, 0x01, 0x61, 0x07, 0x0A, 0x01, 0x31, 0x04, 0x00, 0x04, 0x00];
        assert_eq!(parse_bind_response_code(&err_resp), Some(49));
    }
}
