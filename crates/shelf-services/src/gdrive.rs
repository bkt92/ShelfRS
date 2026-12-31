use std::path::Path;

use serde::{Deserialize, Serialize};
use url::form_urlencoded;

use shelf_core::{CwError, CwResult};

use crate::http_client::https_request;

pub const GDRIVE_WATCH_CALLBACK_TOKEN: &str = "target=calibreweb-watch_files";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GDriveClientSecrets {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
}

/// Load Google Drive OAuth2 credentials from Calibre-Web's `client_secrets.json`.
pub fn load_client_secrets(path: &Path) -> CwResult<GDriveClientSecrets> {
    let raw = std::fs::read_to_string(path).map_err(|e| {
        CwError::Config(format!(
            "Google Drive client_secrets.json not found at {}: {e}",
            path.display()
        ))
    })?;
    parse_client_secrets(&raw)
}

pub fn parse_client_secrets(raw: &str) -> CwResult<GDriveClientSecrets> {
    let v: serde_json::Value = serde_json::from_str(raw)
        .map_err(|e| CwError::Config(format!("Invalid client_secrets.json: {e}")))?;
    let sec = v
        .get("web")
        .or_else(|| v.get("installed"))
        .ok_or_else(|| CwError::Config("client_secrets.json missing 'web' section".into()))?;
    let client_id = sec
        .get("client_id")
        .and_then(|x| x.as_str())
        .ok_or_else(|| CwError::Config("client_secrets.json missing client_id".into()))?
        .to_string();
    let client_secret = sec
        .get("client_secret")
        .and_then(|x| x.as_str())
        .ok_or_else(|| CwError::Config("client_secrets.json missing client_secret".into()))?
        .to_string();
    let redirect_uri = sec
        .get("redirect_uris")
        .and_then(|x| x.as_array())
        .and_then(|a| a.first())
        .and_then(|x| x.as_str())
        .unwrap_or("http://localhost:8083/gdrive/callback")
        .to_string();
    Ok(GDriveClientSecrets {
        client_id,
        client_secret,
        redirect_uri,
    })
}

pub fn build_gdrive_auth_url(secrets: &GDriveClientSecrets) -> String {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    ser.append_pair("client_id", &secrets.client_id)
        .append_pair("redirect_uri", &secrets.redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", "https://www.googleapis.com/auth/drive")
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?{}",
        ser.finish()
    )
}

pub fn exchange_gdrive_code(secrets: &GDriveClientSecrets, code: &str) -> CwResult<String> {
    let form = form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", &secrets.client_id)
        .append_pair("client_secret", &secrets.client_secret)
        .append_pair("code", code)
        .append_pair("redirect_uri", &secrets.redirect_uri)
        .append_pair("grant_type", "authorization_code")
        .finish();
    let resp = https_request(
        "POST",
        "oauth2.googleapis.com",
        "/token",
        &[
            ("Accept", "application/json"),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        Some(form.as_bytes()),
    )?;
    if resp.status >= 400 {
        return Err(CwError::Internal(format!(
            "Google Drive token exchange failed: HTTP {} {}",
            resp.status,
            resp.body_string()
        )));
    }
    Ok(resp.body_string())
}

pub fn refresh_gdrive_access_token(
    secrets: &GDriveClientSecrets,
    credentials_path: &Path,
) -> CwResult<String> {
    let raw = std::fs::read_to_string(credentials_path)
        .map_err(|e| CwError::Config(format!("Google Drive credentials missing: {e}")))?;
    let creds: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| CwError::Config(format!("Invalid Google Drive credentials JSON: {e}")))?;
    if let Some(refresh_token) = creds.get("refresh_token").and_then(|v| v.as_str()) {
        let form = form_urlencoded::Serializer::new(String::new())
            .append_pair("client_id", &secrets.client_id)
            .append_pair("client_secret", &secrets.client_secret)
            .append_pair("refresh_token", refresh_token)
            .append_pair("grant_type", "refresh_token")
            .finish();
        let resp = https_request(
            "POST",
            "oauth2.googleapis.com",
            "/token",
            &[
                ("Accept", "application/json"),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            Some(form.as_bytes()),
        )?;
        if resp.status < 400 {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp.body_string()) {
                if let Some(tok) = v.get("access_token").and_then(|x| x.as_str()) {
                    return Ok(tok.to_string());
                }
            }
        }
    }
    creds
        .get("access_token")
        .and_then(|v| v.as_str())
        .map(String::from)
        .ok_or_else(|| CwError::Unauthorized("No valid Google Drive access token".into()))
}

pub fn start_watch_channel(
    access_token: &str,
    channel_id: &str,
    webhook_address: &str,
    expiration_ms: i64,
) -> CwResult<String> {
    let start_resp = https_request(
        "GET",
        "www.googleapis.com",
        "/drive/v3/changes/startPageToken",
        &[("Authorization", &format!("Bearer {access_token}"))],
        None,
    )?;
    if start_resp.status >= 400 {
        return Err(CwError::Internal(format!(
            "Drive startPageToken failed: HTTP {}",
            start_resp.status
        )));
    }
    let start_val: serde_json::Value = serde_json::from_str(&start_resp.body_string())
        .map_err(|e| CwError::Internal(e.to_string()))?;
    let page_token = start_val
        .get("startPageToken")
        .and_then(|v| v.as_str())
        .unwrap_or("1");

    let body = serde_json::json!({
        "id": channel_id,
        "type": "web_hook",
        "address": webhook_address,
        "token": GDRIVE_WATCH_CALLBACK_TOKEN,
        "expiration": expiration_ms,
    })
    .to_string();
    let path = format!("/drive/v3/changes/watch?pageToken={page_token}");
    let auth_hdr = format!("Bearer {access_token}");
    let resp = https_request(
        "POST",
        "www.googleapis.com",
        &path,
        &[
            ("Authorization", &auth_hdr),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
        ],
        Some(body.as_bytes()),
    )?;
    if resp.status >= 400 {
        return Err(CwError::Internal(format!(
            "Drive watch subscribe failed: HTTP {} {}",
            resp.status,
            resp.body_string()
        )));
    }
    Ok(resp.body_string())
}

pub fn stop_watch_channel(access_token: &str, channel_id: &str, resource_id: &str) -> CwResult<()> {
    let body = serde_json::json!({
        "id": channel_id,
        "resourceId": resource_id,
    })
    .to_string();
    let auth_hdr = format!("Bearer {access_token}");
    let _ = https_request(
        "POST",
        "www.googleapis.com",
        "/drive/v3/channels/stop",
        &[
            ("Authorization", &auth_hdr),
            ("Content-Type", "application/json"),
        ],
        Some(body.as_bytes()),
    )?;
    Ok(())
}

/// Download updated `metadata.db` from Google Drive if MD5 differs from `local_db_path`.
pub fn sync_metadata_db_from_drive(access_token: &str, local_db_path: &Path) -> CwResult<bool> {
    let auth_hdr = format!("Bearer {access_token}");
    let q: String = form_urlencoded::byte_serialize(b"name='metadata.db' and trashed=false").collect();
    let list_path = format!("/drive/v3/files?q={q}&fields=files(id,md5Checksum)&pageSize=1");
    let list_resp = https_request(
        "GET",
        "www.googleapis.com",
        &list_path,
        &[("Authorization", &auth_hdr), ("Accept", "application/json")],
        None,
    )?;
    if list_resp.status >= 400 {
        return Err(CwError::Internal(format!(
            "Drive file list failed: HTTP {}",
            list_resp.status
        )));
    }
    let val: serde_json::Value = serde_json::from_str(&list_resp.body_string())
        .map_err(|e| CwError::Internal(e.to_string()))?;
    let Some(file) = val.get("files").and_then(|f| f.as_array()).and_then(|a| a.first()) else {
        return Err(CwError::NotFound("metadata.db not found on Google Drive".into()));
    };
    let file_id = file
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| CwError::Internal("Drive file missing id".into()))?;
    let remote_md5 = file.get("md5Checksum").and_then(|v| v.as_str()).unwrap_or("");

    if let Ok(local_bytes) = std::fs::read(local_db_path) {
        let local_md5 = format!("{:x}", md5_digest(&local_bytes));
        if !remote_md5.is_empty() && remote_md5.eq_ignore_ascii_case(&local_md5) {
            return Ok(false);
        }
    }

    let dl_path = format!("/drive/v3/files/{file_id}?alt=media");
    let dl_resp = https_request("GET", "www.googleapis.com", &dl_path, &[("Authorization", &auth_hdr)], None)?;
    if dl_resp.status >= 400 {
        return Err(CwError::Internal(format!(
            "Drive download failed: HTTP {}",
            dl_resp.status
        )));
    }
    let tmp_path = local_db_path.with_extension("db.gdrive.tmp");
    std::fs::write(&tmp_path, &dl_resp.body)
        .map_err(|e| CwError::Internal(format!("Write temp db failed: {e}")))?;
    std::fs::rename(&tmp_path, local_db_path)
        .map_err(|e| CwError::Internal(format!("Replace metadata.db failed: {e}")))?;
    Ok(true)
}

/// Validate Google Drive push notification headers against stored watch response JSON.
pub fn validate_watch_headers(
    stored_channel_json: &str,
    token_hdr: Option<&str>,
    channel_id_hdr: Option<&str>,
    resource_id_hdr: Option<&str>,
) -> bool {
    if token_hdr != Some(GDRIVE_WATCH_CALLBACK_TOKEN) {
        return false;
    }
    let Ok(channel) = serde_json::from_str::<serde_json::Value>(stored_channel_json) else {
        return false;
    };
    let expected_id = channel.get("id").and_then(|v| v.as_str());
    let expected_res = channel.get("resourceId").and_then(|v| v.as_str());
    expected_id.is_some()
        && expected_res.is_some()
        && channel_id_hdr == expected_id
        && resource_id_hdr == expected_res
}

/// Tiny pure-Rust MD5 (RFC 1321) helper (used for Drive `md5Checksum` and KOReader auth keys).
pub fn md5_hex(data: &[u8]) -> String {
    format!("{:032x}", md5_digest(data))
}

/// Tiny pure-Rust MD5 (RFC 1321) solely for comparing Drive `md5Checksum` metadata.
fn md5_digest(data: &[u8]) -> u128 {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: [u32; 64] = std::array::from_fn(|i| {
        (((i + 1) as f64).sin().abs() * 4294967296.0).floor() as u32
    });
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) = (0x6745_2301u32, 0xefcd_ab89u32, 0x98ba_dcfeu32, 0x1032_5476u32);
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let tmp = d;
            d = c;
            c = b;
            b = b.wrapping_add(a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]).rotate_left(S[i]));
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    u128::from_be_bytes(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_md5_hex_matches_rfc1321() {
        assert_eq!(md5_hex(b"a1b2-c3d4-e5f6"), "aeb3847793bc687fdc3deac8449a966d");
        assert_eq!(md5_hex(b"123456"), "e10adc3949ba59abbe56e057f20f883e");
    }

    #[test]
    fn test_gdrive_secrets_and_watch_validation() {
        let json = r#"{"web":{"client_id":"cid","client_secret":"sec","redirect_uris":["http://x/gdrive/callback"]}}"#;
        let s = parse_client_secrets(json).unwrap();
        assert_eq!(s.client_id, "cid");
        let url = build_gdrive_auth_url(&s);
        assert!(url.contains("accounts.google.com/o/oauth2/v2/auth"));
        assert!(url.contains("client_id=cid"));

        let stored = r#"{"id":"ch-1","resourceId":"res-1"}"#;
        assert!(validate_watch_headers(stored, Some(GDRIVE_WATCH_CALLBACK_TOKEN), Some("ch-1"), Some("res-1")));
        assert!(!validate_watch_headers(stored, Some("wrong"), Some("ch-1"), Some("res-1")));
        assert!(!validate_watch_headers(stored, Some(GDRIVE_WATCH_CALLBACK_TOKEN), Some("ch-2"), Some("res-1")));

        // RFC 1321 empty string MD5 vector
        assert_eq!(format!("{:032x}", md5_digest(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(format!("{:032x}", md5_digest(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
    }
}
