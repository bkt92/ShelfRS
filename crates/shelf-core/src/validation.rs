use once_cell::sync::Lazy;
use regex::Regex;

use crate::config::AppConfig;
use crate::error::{CwError, CwResult};
use crate::string_helper::strip_whitespaces;

static EMAIL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^[\w.!#$%&'*+/=?^_`{|}~-]+@[\w](?:[\w-]{0,61}[\w])?(?:\.[\w](?:[\w-]{0,61}[\w])?)*$")
        .expect("valid email regex")
});

/// Validate comma-separated email addresses.
/// Mirrors `cps/helper.py:valid_email`.
pub fn valid_email(emails: &str) -> CwResult<String> {
    let mut out = Vec::new();
    for part in emails.split(',') {
        let email = strip_whitespaces(part);
        if email.is_empty() {
            continue;
        }
        if !EMAIL_RE.is_match(email) {
            return Err(CwError::Validation("Invalid Email address format".into()));
        }
        out.push(email.to_string());
    }
    Ok(out.join(","))
}

/// Validate password against configured password policy.
/// Mirrors `cps/helper.py:valid_password`.
pub fn valid_password(password: &str, config: &AppConfig) -> CwResult<()> {
    if !config.config_password_policy {
        return Ok(());
    }
    if config.config_password_min_length > 0
        && password.chars().count() < config.config_password_min_length
    {
        return Err(CwError::Validation(
            "Password doesn't comply with password validation rules".into(),
        ));
    }
    if config.config_password_number && !password.chars().any(|c| c.is_ascii_digit()) {
        return Err(CwError::Validation(
            "Password doesn't comply with password validation rules".into(),
        ));
    }
    if config.config_password_lower && !password.chars().any(|c| c.is_lowercase()) {
        return Err(CwError::Validation(
            "Password doesn't comply with password validation rules".into(),
        ));
    }
    if config.config_password_upper && !password.chars().any(|c| c.is_uppercase()) {
        return Err(CwError::Validation(
            "Password doesn't comply with password validation rules".into(),
        ));
    }
    if config.config_password_character && !password.chars().any(|c| c.is_alphabetic()) {
        return Err(CwError::Validation(
            "Password doesn't comply with password validation rules".into(),
        ));
    }
    if config.config_password_special
        && !password
            .chars()
            .any(|c| !c.is_alphabetic() && !c.is_whitespace() && !c.is_ascii_digit())
    {
        return Err(CwError::Validation(
            "Password doesn't comply with password validation rules".into(),
        ));
    }
    Ok(())
}

/// Check an email domain against Calibre-Web wildcard patterns (`%` = `.*`, `_` = `.`).
/// Mirrors `cps/helper.py:check_valid_domain`.
pub fn check_valid_domain(email: &str, allowed_patterns: &[String], denied_patterns: &[String]) -> bool {
    let Some((_, domain)) = email.trim().rsplit_once('@') else {
        return false;
    };
    let domain_lower = domain.to_ascii_lowercase();
    let matches_sql_like = |pat: &str| -> bool {
        let mut rx = String::from("^");
        for ch in pat.trim().to_ascii_lowercase().chars() {
            match ch {
                '%' => rx.push_str(".*"),
                '_' => rx.push('.'),
                c => rx.push_str(&regex::escape(&c.to_string())),
            }
        }
        rx.push('$');
        Regex::new(&rx).map(|r| r.is_match(&domain_lower)).unwrap_or(false)
    };
    if denied_patterns.iter().any(|p| matches_sql_like(p)) {
        return false;
    }
    if allowed_patterns.is_empty() {
        return true;
    }
    allowed_patterns.iter().any(|p| matches_sql_like(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_check_valid_domain() {
        assert!(check_valid_domain("a@example.com", &["%.%".into()], &[]));
        assert!(!check_valid_domain("a@blocked.com", &["%.%".into()], &["blocked.com".into()]));
        assert!(check_valid_domain("a@sub.corp.org", &["%.corp.org".into()], &[]));
        assert!(!check_valid_domain("a@gmail.com", &["%.corp.org".into()], &[]));
    }

    #[test]
    fn test_valid_email() {
        assert_eq!(valid_email("a@example.com, b@test.org").unwrap(), "a@example.com,b@test.org");
        assert!(valid_email("not-an-email").is_err());
    }

    #[test]
    fn test_valid_password() {
        let cfg = AppConfig::default();
        assert!(valid_password("Strong!1", &cfg).is_ok());
        assert!(valid_password("weak", &cfg).is_err());
        assert!(valid_password("NoSpecial1", &cfg).is_err());
    }
}
