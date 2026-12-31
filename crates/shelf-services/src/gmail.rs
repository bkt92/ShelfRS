use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::Deserialize;
use url::form_urlencoded;

use shelf_core::{CwError, CwResult};

use crate::http_client::https_request;
use crate::smtp::{build_mime_message, EmailAttachment};

pub const GMAIL_SCOPES: &str =
    "openid https://www.googleapis.com/auth/gmail.send https://www.googleapis.com/auth/userinfo.email";

#[derive(Debug, Clone, Deserialize)]
pub struct GmailToken {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
}

#[derive(Debug, Clone)]
pub struct GmailOAuthExchange {
    pub access_token: String,
    pub refresh_token: String,
    pub email: String,
}

/// Build the Google OAuth2 authorization URL for Gmail send access (`access_type=offline`).
pub fn build_gmail_auth_url(client_id: &str, redirect_uri: &str, state: &str) -> String {
    let qs: String = form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client_id.trim())
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", GMAIL_SCOPES)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("state", state)
        .finish();
    format!("https://accounts.google.com/o/oauth2/v2/auth?{qs}")
}

/// Exchange an OAuth2 authorization code for Gmail tokens and fetch the sender's email address.
pub fn exchange_gmail_code(
    client_id: &str,
    client_secret: &str,
    redirect_uri: &str,
    code: &str,
) -> CwResult<GmailOAuthExchange> {
    let body: String = form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client_id.trim())
        .append_pair("client_secret", client_secret.trim())
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("code", code)
        .append_pair("grant_type", "authorization_code")
        .finish();
    let resp = https_request(
        "POST",
        "oauth2.googleapis.com",
        "/token",
        &[("Content-Type", "application/x-www-form-urlencoded")],
        Some(body.as_bytes()),
    )?;
    let resp_body = resp.body_string();
    if !(200..300).contains(&resp.status) {
        return Err(CwError::Internal(format!(
            "Google OAuth code exchange failed (HTTP {}): {}",
            resp.status,
            resp_body.trim()
        )));
    }
    let val: serde_json::Value = serde_json::from_str(&resp_body)
        .map_err(|e| CwError::Internal(format!("Invalid OAuth token JSON: {e}")))?;
    let access_token = val
        .get("access_token")
        .and_then(|v| v.as_str())
        .map(String::from)
        .ok_or_else(|| CwError::Internal("Missing access_token in OAuth response".into()))?;
    let refresh_token = val
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let email = fetch_gmail_userinfo(&access_token).unwrap_or_default();
    Ok(GmailOAuthExchange {
        access_token,
        refresh_token,
        email,
    })
}

fn fetch_gmail_userinfo(access_token: &str) -> CwResult<String> {
    let auth = format!("Bearer {access_token}");
    let resp = https_request(
        "GET",
        "www.googleapis.com",
        "/oauth2/v2/userinfo",
        &[("Authorization", auth.as_str())],
        None,
    )?;
    if !(200..300).contains(&resp.status) {
        return Err(CwError::Internal(format!(
            "Failed fetching Gmail userinfo (HTTP {})",
            resp.status
        )));
    }
    let val: serde_json::Value = serde_json::from_str(&resp.body_string())
        .map_err(|e| CwError::Internal(format!("Invalid userinfo JSON: {e}")))?;
    Ok(val
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string())
}

/// Send an email via Gmail REST API using an OAuth2 refresh token stored in `settings.mail_gmail_token`.
/// Uses the shared `https_request` client so chunked transfer-encoding responses are decoded properly.
pub fn send_gmail_oauth(
    token_json: &str,
    from: &str,
    to: &str,
    subject: &str,
    body_text: &str,
    attachment: Option<&EmailAttachment>,
) -> CwResult<()> {
    let tok: GmailToken = serde_json::from_str(token_json)
        .map_err(|e| CwError::Config(format!("Invalid Gmail OAuth token JSON: {e}")))?;
    if tok.client_id.trim().is_empty()
        || tok.client_secret.trim().is_empty()
        || tok.refresh_token.trim().is_empty()
    {
        return Err(CwError::Config(
            "Gmail OAuth token JSON is missing client_id, client_secret, or refresh_token".into(),
        ));
    }
    let access_token = refresh_access_token(&tok)?;
    let raw_mime = build_mime_message(from, to, subject, body_text, attachment);
    let raw_b64 = URL_SAFE_NO_PAD.encode(raw_mime.as_bytes());
    let payload = serde_json::json!({ "raw": raw_b64 }).to_string();
    let auth = format!("Bearer {access_token}");

    let resp = https_request(
        "POST",
        "gmail.googleapis.com",
        "/gmail/v1/users/me/messages/send",
        &[
            ("Content-Type", "application/json"),
            ("Authorization", auth.as_str()),
        ],
        Some(payload.as_bytes()),
    )?;
    let resp_body = resp.body_string();
    if !(200..300).contains(&resp.status) {
        return Err(CwError::Internal(format!(
            "Gmail API returned HTTP {}: {}",
            resp.status,
            resp_body.trim()
        )));
    }
    Ok(())
}

fn refresh_access_token(tok: &GmailToken) -> CwResult<String> {
    let body: String = form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", &tok.client_id)
        .append_pair("client_secret", &tok.client_secret)
        .append_pair("refresh_token", &tok.refresh_token)
        .append_pair("grant_type", "refresh_token")
        .finish();
    let resp = https_request(
        "POST",
        "oauth2.googleapis.com",
        "/token",
        &[("Content-Type", "application/x-www-form-urlencoded")],
        Some(body.as_bytes()),
    )?;
    let resp_body = resp.body_string();
    if !(200..300).contains(&resp.status) {
        return Err(CwError::Internal(format!(
            "Gmail OAuth token refresh failed (HTTP {}): {}",
            resp.status,
            resp_body.trim()
        )));
    }
    let val: serde_json::Value = serde_json::from_str(&resp_body)
        .map_err(|e| CwError::Internal(format!("Invalid OAuth response JSON: {e}")))?;
    val.get("access_token")
        .and_then(|v| v.as_str())
        .map(String::from)
        .ok_or_else(|| CwError::Internal("Missing access_token in OAuth response".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_invalid_gmail_token_json_returns_config_error() {
        let res = send_gmail_oauth("{}", "a@b.com", "c@d.com", "hi", "body", None);
        assert!(res.is_err());
    }

    #[test]
    fn test_build_gmail_auth_url_contains_required_params() {
        let url = build_gmail_auth_url(
            "my-client-id.apps.googleusercontent.com",
            "http://127.0.0.1:8083/api/v1/admin/mail/gmail/callback",
            "abc123",
        );
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(url.contains("access_type=offline"));
        assert!(url.contains("prompt=consent"));
        assert!(url.contains("gmail.send"));
        assert!(url.contains("state=abc123"));
    }
}
