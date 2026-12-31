use serde::{Deserialize, Serialize};

use crate::http_client::https_request;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub status: bool,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub release_url: Option<String>,
    pub release_notes: Option<String>,
    pub error: Option<String>,
}

/// Check GitHub Releases API for newer Calibre-Web versions (mirrors `cps/updater.py`).
pub fn check_github_update(current_version: &str) -> UpdateStatus {
    match https_request(
        "GET",
        "api.github.com",
        "/repos/janeczku/calibre-web/releases/latest",
        &[("Accept", "application/vnd.github+json")],
        None,
    ) {
        Ok(resp) if resp.status < 400 => parse_release_json(current_version, &resp.body_string()),
        Ok(resp) => UpdateStatus {
            status: false,
            current_version: current_version.to_string(),
            latest_version: None,
            update_available: false,
            release_url: None,
            release_notes: None,
            error: Some(format!("GitHub API returned HTTP {}", resp.status)),
        },
        Err(e) => UpdateStatus {
            status: false,
            current_version: current_version.to_string(),
            latest_version: None,
            update_available: false,
            release_url: None,
            release_notes: None,
            error: Some(e.to_string()),
        },
    }
}

pub fn parse_release_json(current_version: &str, json_str: &str) -> UpdateStatus {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return UpdateStatus {
            status: false,
            current_version: current_version.to_string(),
            latest_version: None,
            update_available: false,
            release_url: None,
            release_notes: None,
            error: Some("Invalid GitHub release JSON".into()),
        };
    };
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .map(|s| s.trim_start_matches('v').to_string());
    let available = tag
        .as_deref()
        .map(|latest| is_newer_version(current_version, latest))
        .unwrap_or(false);
    UpdateStatus {
        status: true,
        current_version: current_version.to_string(),
        latest_version: tag,
        update_available: available,
        release_url: v.get("html_url").and_then(|x| x.as_str()).map(String::from),
        release_notes: v.get("body").and_then(|x| x.as_str()).map(|s| s.chars().take(1000).collect()),
        error: None,
    }
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse().ok())
            .collect()
    };
    parse(candidate) > parse(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_updater_version_compare_and_parse() {
        assert!(is_newer_version("0.6.28", "0.6.29"));
        assert!(is_newer_version("0.6.28", "v0.7.0"));
        assert!(!is_newer_version("0.6.28", "0.6.28"));
        assert!(!is_newer_version("0.6.28", "0.6.20"));

        let st = parse_release_json("0.6.28", r#"{"tag_name":"0.6.29","html_url":"https://github.com/x","body":"Fixes"}"#);
        assert!(st.status);
        assert!(st.update_available);
        assert_eq!(st.latest_version.as_deref(), Some("0.6.29"));
    }
}
