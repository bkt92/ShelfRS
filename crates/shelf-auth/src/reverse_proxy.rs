use std::net::IpAddr;

use subtle::ConstantTimeEq;

/// Mirrors `cps/reverse_proxy_auth.py:is_valid_header_name`.
pub fn is_valid_header_name(header_name: &str) -> bool {
    let trimmed = header_name.trim();
    !trimmed.is_empty()
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Mirrors `cps/reverse_proxy_auth.py:is_shared_secret_valid` (constant-time).
pub fn is_shared_secret_valid(provided: Option<&str>, expected: Option<&str>) -> bool {
    let (Some(p), Some(e)) = (provided, expected) else {
        return false;
    };
    p.as_bytes().ct_eq(e.as_bytes()).into()
}

/// Mirrors `cps/reverse_proxy_auth.py:is_trusted_proxy_source` with IPv4/IPv6 CIDR support.
pub fn is_trusted_proxy_source(remote_addr: &str, trusted_config: &str) -> bool {
    let Ok(remote_ip) = remote_addr.trim().parse::<IpAddr>() else {
        return false;
    };
    for entry in trusted_config.split(',') {
        let val = entry.trim();
        if val.is_empty() {
            continue;
        }
        if ip_in_cidr(remote_ip, val) {
            return true;
        }
    }
    false
}

fn ip_in_cidr(ip: IpAddr, entry: &str) -> bool {
    if let Some((net_str, prefix_str)) = entry.split_once('/') {
        let (Ok(net_ip), Ok(prefix)) = (net_str.parse::<IpAddr>(), prefix_str.parse::<u8>()) else {
            return false;
        };
        match (ip, net_ip) {
            (IpAddr::V4(a), IpAddr::V4(b)) if prefix <= 32 => {
                if prefix == 0 {
                    return true;
                }
                let mask = u32::MAX << (32 - prefix);
                (u32::from(a) & mask) == (u32::from(b) & mask)
            }
            (IpAddr::V6(a), IpAddr::V6(b)) if prefix <= 128 => {
                if prefix == 0 {
                    return true;
                }
                let mask = u128::MAX << (128 - prefix);
                (u128::from(a) & mask) == (u128::from(b) & mask)
            }
            _ => false,
        }
    } else {
        entry.parse::<IpAddr>().map(|target| target == ip).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_trusted_proxy_cidr() {
        assert!(is_trusted_proxy_source("127.0.0.1", "127.0.0.1,::1"));
        assert!(is_trusted_proxy_source("10.0.5.42", "10.0.0.0/8"));
        assert!(!is_trusted_proxy_source("192.168.1.10", "10.0.0.0/8,127.0.0.1"));
        assert!(is_trusted_proxy_source("::1", "127.0.0.1,::1"));
        assert!(is_trusted_proxy_source("fd00::123", "fd00::/8"));
    }

    #[test]
    fn test_header_name_and_secret() {
        assert!(is_valid_header_name("X-Remote-User"));
        assert!(!is_valid_header_name("Bad Header!"));
        assert!(is_shared_secret_valid(Some("abc"), Some("abc")));
        assert!(!is_shared_secret_valid(Some("abc"), Some("abd")));
    }
}
