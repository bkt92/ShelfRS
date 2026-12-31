use hmac::Hmac;
use pbkdf2::pbkdf2;
use rand::RngCore;
use sha2::Sha256;
use subtle::ConstantTimeEq;

use shelf_core::{CwError, CwResult};

const DEFAULT_ITERATIONS: u32 = 600_000;
const SALT_LEN: usize = 16;

/// Hash a password in Werkzeug-compatible `pbkdf2:sha256:<iterations>$<salt>$<hex_hash>` format.
pub fn hash_password(password: &str) -> CwResult<String> {
    hash_password_with_iterations(password, DEFAULT_ITERATIONS)
}

pub fn hash_password_with_iterations(password: &str, iterations: u32) -> CwResult<String> {
    let mut salt_bytes = [0u8; SALT_LEN];
    rand::rng().fill_bytes(&mut salt_bytes);
    let salt = hex::encode(salt_bytes);
    let mut dk = [0u8; 32];
    pbkdf2::<Hmac<Sha256>>(password.as_bytes(), salt.as_bytes(), iterations, &mut dk)
        .map_err(|e| CwError::Crypto(format!("PBKDF2 error: {e}")))?;
    Ok(format!("pbkdf2:sha256:{iterations}${salt}${}", hex::encode(dk)))
}

/// Verify a password against a stored Werkzeug `pbkdf2:sha256` or `scrypt` hash using constant-time comparison.
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    if stored_hash.starts_with("scrypt:") {
        return crate::scrypt_verify::verify_scrypt(password, stored_hash);
    }
    let mut parts = stored_hash.split('$');
    let (Some(method), Some(salt), Some(expected_hex), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };

    let Some(rest) = method.strip_prefix("pbkdf2:sha256:") else {
        return false;
    };
    let Ok(iterations) = rest.parse::<u32>() else {
        return false;
    };
    if iterations == 0 {
        return false;
    }

    let Ok(expected) = hex::decode(expected_hex) else {
        return false;
    };
    let mut derived = vec![0u8; expected.len()];
    if pbkdf2::<Hmac<Sha256>>(password.as_bytes(), salt.as_bytes(), iterations, &mut derived)
        .is_err()
    {
        return false;
    }

    derived.ct_eq(&expected).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hash_and_verify() {
        let h = hash_password_with_iterations("Admin!23", 10_000).unwrap();
        assert!(h.starts_with("pbkdf2:sha256:10000$"));
        assert!(verify_password("Admin!23", &h));
        assert!(!verify_password("wrong", &h));
    }

    #[test]
    fn test_invalid_hash_rejected() {
        assert!(!verify_password("abc", ""));
        assert!(!verify_password("abc", "scrypt:bad$salt$hash"));
    }
}
