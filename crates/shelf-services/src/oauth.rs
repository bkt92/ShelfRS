use std::time::Duration;

use base64::engine::general_purpose::{STANDARD as BASE64_STD, URL_SAFE_NO_PAD};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::form_urlencoded;

use shelf_core::{CwError, CwResult};

use crate::http_client::{https_request, request_url};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthUserInfo {
    pub provider_user_id: String,
    pub login: String,
    pub email: String,
    pub token_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcProviderConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_provider_name")]
    pub provider_name: String,
    #[serde(default)]
    pub issuer_url: String,
    #[serde(default)]
    pub authorization_url: String,
    #[serde(default)]
    pub token_url: String,
    #[serde(default)]
    pub userinfo_url: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret_enc: String,
    #[serde(default)]
    pub redirect_uri_override: String,
    #[serde(default = "default_scopes")]
    pub scopes: String,
    #[serde(default = "default_username_claim")]
    pub username_claim: String,
    #[serde(default = "default_email_claim")]
    pub email_claim: String,
    #[serde(default = "default_groups_claim")]
    pub groups_claim: String,
    #[serde(default)]
    pub admin_group: String,
    #[serde(default)]
    pub allowed_group: String,
    #[serde(default = "default_true")]
    pub auto_create_user: bool,
    #[serde(default = "default_true")]
    pub use_pkce: bool,
    #[serde(default = "default_token_auth_method")]
    pub token_auth_method: String,
    #[serde(default)]
    pub hide_password_login: bool,
}

fn default_provider_name() -> String {
    "Authelia".into()
}
fn default_scopes() -> String {
    "openid profile email groups".into()
}
fn default_username_claim() -> String {
    "preferred_username".into()
}
fn default_email_claim() -> String {
    "email".into()
}
fn default_groups_claim() -> String {
    "groups".into()
}
fn default_token_auth_method() -> String {
    "client_secret_basic".into()
}
fn default_true() -> bool {
    true
}

impl Default for OidcProviderConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider_name: default_provider_name(),
            issuer_url: String::new(),
            authorization_url: String::new(),
            token_url: String::new(),
            userinfo_url: String::new(),
            client_id: String::new(),
            client_secret_enc: String::new(),
            redirect_uri_override: String::new(),
            scopes: default_scopes(),
            username_claim: default_username_claim(),
            email_claim: default_email_claim(),
            groups_claim: default_groups_claim(),
            admin_group: String::new(),
            allowed_group: String::new(),
            auto_create_user: true,
            use_pkce: true,
            token_auth_method: default_token_auth_method(),
            hide_password_login: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcDiscovery {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub userinfo_endpoint: String,
    pub scopes_supported: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcUserInfo {
    pub provider_user_id: String,
    pub username: String,
    pub email: String,
    pub email_verified: bool,
    pub groups: Vec<String>,
    pub token_json: String,
}

pub fn pkce_s256_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub fn parse_oidc_discovery(json_str: &str) -> CwResult<OidcDiscovery> {
    let v: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| CwError::Internal(format!("Invalid OIDC discovery JSON: {e}")))?;
    let str_field = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let authorization_endpoint = str_field("authorization_endpoint");
    let token_endpoint = str_field("token_endpoint");
    if authorization_endpoint.is_empty() || token_endpoint.is_empty() {
        return Err(CwError::Internal(
            "Discovery document missing authorization_endpoint or token_endpoint".into(),
        ));
    }
    let scopes_supported = v
        .get("scopes_supported")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|i| i.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    Ok(OidcDiscovery {
        issuer: str_field("issuer"),
        authorization_endpoint,
        token_endpoint,
        userinfo_endpoint: str_field("userinfo_endpoint"),
        scopes_supported,
    })
}

pub fn discover_oidc(issuer_url: &str) -> CwResult<OidcDiscovery> {
    let base = issuer_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(CwError::Config("Issuer URL is required".into()));
    }
    let well_known = if base.ends_with("/.well-known/openid-configuration") {
        base.to_string()
    } else {
        format!("{base}/.well-known/openid-configuration")
    };
    let resp = request_url(
        "GET",
        &well_known,
        &[("Accept", "application/json")],
        None,
        Duration::from_secs(12),
    )?;
    if resp.status >= 400 {
        return Err(CwError::Internal(format!(
            "OIDC discovery failed (HTTP {}) at {well_known}",
            resp.status
        )));
    }
    parse_oidc_discovery(&resp.body_string())
}

pub fn build_oidc_authorize_url(
    cfg: &OidcProviderConfig,
    redirect_uri: &str,
    state: &str,
    code_challenge: Option<&str>,
) -> CwResult<String> {
    let auth_base = cfg.authorization_url.trim();
    if auth_base.is_empty() {
        return Err(CwError::Config("Authorization URL is not configured".into()));
    }
    let sep = if auth_base.contains('?') { '&' } else { '?' };
    let mut ser = form_urlencoded::Serializer::new(String::new());
    let scopes = if cfg.scopes.trim().is_empty() {
        "openid profile email"
    } else {
        cfg.scopes.trim()
    };
    ser.append_pair("client_id", cfg.client_id.trim())
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", scopes)
        .append_pair("state", state);
    if let Some(challenge) = code_challenge.filter(|s| !s.is_empty()) {
        ser.append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
    }
    Ok(format!("{auth_base}{sep}{}", ser.finish()))
}

pub fn decode_jwt_payload(jwt: &str) -> Option<serde_json::Value> {
    let mut parts = jwt.split('.');
    let _header = parts.next()?;
    let payload_b64 = parts.next()?;
    let _sig = parts.next()?;
    let bytes = URL_SAFE_NO_PAD.decode(payload_b64.trim_end_matches('=')).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn rfc6749_encode(s: &str) -> String {
    form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

pub fn exchange_oidc_code(
    cfg: &OidcProviderConfig,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: Option<&str>,
) -> CwResult<OidcUserInfo> {
    let token_url = cfg.token_url.trim();
    if token_url.is_empty() {
        return Err(CwError::Config("Token URL is not configured".into()));
    }
    let use_basic = !cfg.token_auth_method.eq_ignore_ascii_case("client_secret_post");
    let mut form_ser = form_urlencoded::Serializer::new(String::new());
    form_ser
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", code)
        .append_pair("redirect_uri", redirect_uri);
    if let Some(v) = code_verifier.filter(|s| !s.is_empty()) {
        form_ser.append_pair("code_verifier", v);
    }
    if !use_basic {
        form_ser.append_pair("client_id", cfg.client_id.trim());
        if !client_secret.is_empty() {
            form_ser.append_pair("client_secret", client_secret);
        }
    }
    let form = form_ser.finish();

    let basic_header = if use_basic {
        let creds = format!(
            "{}:{}",
            rfc6749_encode(cfg.client_id.trim()),
            rfc6749_encode(client_secret)
        );
        Some(format!("Basic {}", BASE64_STD.encode(creds.as_bytes())))
    } else {
        None
    };

    let mut hdrs: Vec<(&str, &str)> = vec![
        ("Accept", "application/json"),
        ("Content-Type", "application/x-www-form-urlencoded"),
    ];
    if let Some(ref b) = basic_header {
        hdrs.push(("Authorization", b.as_str()));
    }

    let tok_resp = request_url(
        "POST",
        token_url,
        &hdrs,
        Some(form.as_bytes()),
        Duration::from_secs(15),
    )?;
    if tok_resp.status >= 400 {
        let body_preview: String = tok_resp.body_string().chars().take(300).collect();
        return Err(CwError::Unauthorized(format!(
            "OAuth2 token exchange failed (HTTP {}): {body_preview}",
            tok_resp.status
        )));
    }
    let token_json = tok_resp.body_string();
    let tok_val: serde_json::Value = serde_json::from_str(&token_json)
        .map_err(|e| CwError::Unauthorized(format!("Invalid token JSON: {e}")))?;
    let access_token = tok_val
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let id_token = tok_val
        .get("id_token")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let mut merged = serde_json::Map::new();
    if !id_token.is_empty() {
        if let Some(serde_json::Value::Object(claims)) = decode_jwt_payload(id_token) {
            for (k, v) in claims {
                merged.insert(k, v);
            }
        }
    }

    let userinfo_url = cfg.userinfo_url.trim();
    if !userinfo_url.is_empty() && !access_token.is_empty() {
        let auth_hdr = format!("Bearer {access_token}");
        let user_resp = request_url(
            "GET",
            userinfo_url,
            &[("Accept", "application/json"), ("Authorization", &auth_hdr)],
            None,
            Duration::from_secs(15),
        )?;
        if user_resp.status >= 400 {
            if merged.is_empty() {
                return Err(CwError::Unauthorized(format!(
                    "OAuth2 userinfo failed: HTTP {}",
                    user_resp.status
                )));
            }
        } else if let Ok(serde_json::Value::Object(ui_claims)) =
            serde_json::from_str::<serde_json::Value>(&user_resp.body_string())
        {
            for (k, v) in ui_claims {
                merged.insert(k, v);
            }
        }
    }

    if merged.is_empty() {
        return Err(CwError::Unauthorized(
            "OAuth2 provider returned neither id_token claims nor userinfo".into(),
        ));
    }

    // Store minimal token metadata (avoid bloating DB with raw oversized id_token if needed)
    let stored_token = serde_json::json!({
        "token_type": tok_val.get("token_type").and_then(|v| v.as_str()).unwrap_or("Bearer"),
        "scope": tok_val.get("scope").and_then(|v| v.as_str()).unwrap_or(""),
        "has_access_token": !access_token.is_empty(),
        "has_id_token": !id_token.is_empty(),
    })
    .to_string();

    parse_oidc_userinfo(&serde_json::Value::Object(merged), cfg, stored_token)
}

pub fn parse_oidc_userinfo(
    v: &serde_json::Value,
    cfg: &OidcProviderConfig,
    token_json: String,
) -> CwResult<OidcUserInfo> {
    let get_str = |key: &str| -> String {
        if key.is_empty() {
            return String::new();
        }
        v.get(key)
            .and_then(|x| match x {
                serde_json::Value::String(s) => Some(s.trim().to_string()),
                serde_json::Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .unwrap_or_default()
    };

    let sub = {
        let s = get_str("sub");
        if !s.is_empty() {
            s
        } else {
            get_str("id")
        }
    };
    if sub.is_empty() {
        return Err(CwError::Unauthorized(
            "OAuth2/OIDC user response missing 'sub' (or 'id') claim".into(),
        ));
    }

    let email_key = if cfg.email_claim.trim().is_empty() {
        "email"
    } else {
        cfg.email_claim.trim()
    };
    let email = get_str(email_key);
    let email_verified = v
        .get("email_verified")
        .and_then(|x| x.as_bool())
        .unwrap_or(true);

    let user_key = if cfg.username_claim.trim().is_empty() {
        "preferred_username"
    } else {
        cfg.username_claim.trim()
    };
    let mut username = get_str(user_key);
    if username.is_empty() {
        username = get_str("preferred_username");
    }
    if username.is_empty() && !email.is_empty() {
        username = email.split('@').next().unwrap_or("").trim().to_string();
    }
    if username.is_empty() {
        username = get_str("name");
    }
    if username.is_empty() {
        username = sub.clone();
    }

    let groups_key = if cfg.groups_claim.trim().is_empty() {
        "groups"
    } else {
        cfg.groups_claim.trim()
    };
    let groups = match v.get(groups_key) {
        Some(serde_json::Value::Array(arr)) => arr
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect(),
        Some(serde_json::Value::String(s)) => s
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect(),
        _ => Vec::new(),
    };

    Ok(OidcUserInfo {
        provider_user_id: sub,
        username,
        email,
        email_verified,
        groups,
        token_json,
    })
}

pub fn build_github_authorize_url(client_id: &str, redirect_uri: &str, state: &str) -> String {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    ser.append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", "read:user user:email")
        .append_pair("state", state);
    format!("https://github.com/login/oauth/authorize?{}", ser.finish())
}

pub fn build_google_authorize_url(client_id: &str, redirect_uri: &str, state: &str) -> String {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    ser.append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", "https://www.googleapis.com/auth/userinfo.email")
        .append_pair("access_type", "online")
        .append_pair("state", state);
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?{}",
        ser.finish()
    )
}

pub fn exchange_github_code(
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
) -> CwResult<OAuthUserInfo> {
    let form = form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client_id)
        .append_pair("client_secret", client_secret)
        .append_pair("code", code)
        .append_pair("redirect_uri", redirect_uri)
        .finish();
    let tok_resp = https_request(
        "POST",
        "github.com",
        "/login/oauth/access_token",
        &[
            ("Accept", "application/json"),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        Some(form.as_bytes()),
    )?;
    if tok_resp.status >= 400 {
        return Err(CwError::Unauthorized(format!(
            "GitHub token exchange failed: HTTP {}",
            tok_resp.status
        )));
    }
    let token_json = tok_resp.body_string();
    let tok_val: serde_json::Value = serde_json::from_str(&token_json)
        .map_err(|e| CwError::Unauthorized(format!("Invalid GitHub token JSON: {e}")))?;
    let access_token = tok_val
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| CwError::Unauthorized("Missing access_token in GitHub response".into()))?;

    let auth_hdr = format!("Bearer {access_token}");
    let user_resp = https_request(
        "GET",
        "api.github.com",
        "/user",
        &[("Accept", "application/json"), ("Authorization", &auth_hdr)],
        None,
    )?;
    if user_resp.status >= 400 {
        return Err(CwError::Unauthorized(format!(
            "GitHub /user failed: HTTP {}",
            user_resp.status
        )));
    }
    parse_github_user(&user_resp.body_string(), token_json)
}

pub fn parse_github_user(json_str: &str, token_json: String) -> CwResult<OAuthUserInfo> {
    let v: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| CwError::Unauthorized(format!("Invalid GitHub user JSON: {e}")))?;
    let id = v
        .get("id")
        .map(|x| x.to_string().trim_matches('"').to_string())
        .filter(|s| !s.is_empty() && s != "null")
        .ok_or_else(|| CwError::Unauthorized("GitHub user missing id".into()))?;
    Ok(OAuthUserInfo {
        provider_user_id: id,
        login: v.get("login").and_then(|x| x.as_str()).unwrap_or("").into(),
        email: v.get("email").and_then(|x| x.as_str()).unwrap_or("").into(),
        token_json,
    })
}

pub fn exchange_google_code(
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
) -> CwResult<OAuthUserInfo> {
    let form = form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client_id)
        .append_pair("client_secret", client_secret)
        .append_pair("code", code)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("grant_type", "authorization_code")
        .finish();
    let tok_resp = https_request(
        "POST",
        "oauth2.googleapis.com",
        "/token",
        &[
            ("Accept", "application/json"),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        Some(form.as_bytes()),
    )?;
    if tok_resp.status >= 400 {
        return Err(CwError::Unauthorized(format!(
            "Google token exchange failed: HTTP {}",
            tok_resp.status
        )));
    }
    let token_json = tok_resp.body_string();
    let tok_val: serde_json::Value = serde_json::from_str(&token_json)
        .map_err(|e| CwError::Unauthorized(format!("Invalid Google token JSON: {e}")))?;
    let access_token = tok_val
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| CwError::Unauthorized("Missing access_token in Google response".into()))?;

    let auth_hdr = format!("Bearer {access_token}");
    let user_resp = https_request(
        "GET",
        "www.googleapis.com",
        "/oauth2/v2/userinfo",
        &[("Accept", "application/json"), ("Authorization", &auth_hdr)],
        None,
    )?;
    if user_resp.status >= 400 {
        return Err(CwError::Unauthorized(format!(
            "Google userinfo failed: HTTP {}",
            user_resp.status
        )));
    }
    parse_google_user(&user_resp.body_string(), token_json)
}

pub fn parse_google_user(json_str: &str, token_json: String) -> CwResult<OAuthUserInfo> {
    let v: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| CwError::Unauthorized(format!("Invalid Google user JSON: {e}")))?;
    let id = v
        .get("id")
        .and_then(|x| x.as_str())
        .map(String::from)
        .ok_or_else(|| CwError::Unauthorized("Google user missing id".into()))?;
    let email = v.get("email").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let login = v
        .get("name")
        .and_then(|x| x.as_str())
        .map(String::from)
        .unwrap_or_else(|| email.clone());
    Ok(OAuthUserInfo {
        provider_user_id: id,
        login,
        email,
        token_json,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_oauth_urls_and_parsers() {
        let gh = build_github_authorize_url("cid", "http://localhost/link/github", "st1");
        assert!(gh.contains("https://github.com/login/oauth/authorize?"));
        assert!(gh.contains("client_id=cid"));
        assert!(gh.contains("state=st1"));

        let gg = build_google_authorize_url("gid", "http://localhost/link/google", "st2");
        assert!(gg.contains("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(gg.contains("client_id=gid"));

        let gu = parse_github_user(r#"{"id":12345,"login":"octo","email":"o@x.com"}"#, "{}".into()).unwrap();
        assert_eq!(gu.provider_user_id, "12345");
        assert_eq!(gu.login, "octo");

        let gou = parse_google_user(r#"{"id":"abc","email":"g@x.com"}"#, "{}".into()).unwrap();
        assert_eq!(gou.provider_user_id, "abc");
        assert_eq!(gou.email, "g@x.com");
    }

    #[test]
    fn test_oidc_pkce_discovery_and_claims() {
        // RFC 7636 Appendix B test vector
        assert_eq!(
            pkce_s256_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );

        let disc = parse_oidc_discovery(
            r#"{
                "issuer": "https://auth.example.com",
                "authorization_endpoint": "https://auth.example.com/api/oidc/authorization",
                "token_endpoint": "https://auth.example.com/api/oidc/token",
                "userinfo_endpoint": "https://auth.example.com/api/oidc/userinfo",
                "scopes_supported": ["openid", "profile", "email", "groups"]
            }"#,
        )
        .unwrap();
        assert_eq!(disc.authorization_endpoint, "https://auth.example.com/api/oidc/authorization");
        assert_eq!(disc.scopes_supported.len(), 4);

        let cfg = OidcProviderConfig {
            enabled: true,
            authorization_url: disc.authorization_endpoint,
            token_url: disc.token_endpoint,
            userinfo_url: disc.userinfo_endpoint,
            client_id: "shelfrs".into(),
            ..Default::default()
        };
        let url = build_oidc_authorize_url(&cfg, "https://books.example.com/auth/oidc/callback", "s123", Some("ch456")).unwrap();
        assert!(url.contains("code_challenge=ch456"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("client_id=shelfrs"));

        let payload = URL_SAFE_NO_PAD.encode(r#"{"sub":"u-1","preferred_username":"alice","email":"alice@example.com","email_verified":true,"groups":["admins","readers"]}"#);
        let jwt = format!("hdr.{payload}.sig");
        let claims = decode_jwt_payload(&jwt).unwrap();
        let u = parse_oidc_userinfo(&claims, &cfg, "{}".into()).unwrap();
        assert_eq!(u.provider_user_id, "u-1");
        assert_eq!(u.username, "alice");
        assert_eq!(u.email, "alice@example.com");
        assert!(u.email_verified);
        assert_eq!(u.groups, vec!["admins", "readers"]);
    }
}
