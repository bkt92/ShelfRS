use std::fs;
use std::path::Path;

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::Aes128;
use base64::engine::general_purpose::URL_SAFE;
use base64::Engine;
use chrono::Utc;
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::Sha256;
use subtle::ConstantTimeEq;

use shelf_core::{CwError, CwResult};

type HmacSha256 = Hmac<Sha256>;

/// Fernet-compatible symmetric encryption (version 0x80, AES-128-CBC + PKCS7 + HMAC-SHA256).
/// Matches Python `cryptography.fernet.Fernet` used by Calibre-Web `.key` / `app.db`.
#[derive(Clone)]
pub struct Fernet {
    signing_key: [u8; 16],
    encryption_key: [u8; 16],
}

impl Fernet {
    pub fn from_key_b64(key_b64: &str) -> CwResult<Self> {
        let raw = URL_SAFE
            .decode(key_b64.trim())
            .map_err(|e| CwError::Crypto(format!("Invalid Fernet base64 key: {e}")))?;
        if raw.len() != 32 {
            return Err(CwError::Crypto(format!(
                "Fernet key must decode to 32 bytes, got {}",
                raw.len()
            )));
        }
        let mut signing_key = [0u8; 16];
        let mut encryption_key = [0u8; 16];
        signing_key.copy_from_slice(&raw[..16]);
        encryption_key.copy_from_slice(&raw[16..]);
        Ok(Self {
            signing_key,
            encryption_key,
        })
    }

    pub fn generate_key_b64() -> String {
        let mut raw = [0u8; 32];
        rand::rng().fill_bytes(&mut raw);
        URL_SAFE.encode(raw)
    }

    pub fn load_or_create_key_file<P: AsRef<Path>>(key_dir: P) -> CwResult<Self> {
        let key_file = key_dir.as_ref().join(".key");
        if key_file.is_file() {
            if let Ok(contents) = fs::read_to_string(&key_file) {
                if let Ok(f) = Self::from_key_b64(&contents) {
                    return Ok(f);
                }
            }
        }
        let key = Self::generate_key_b64();
        fs::write(&key_file, key.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&key_file, fs::Permissions::from_mode(0o600));
        }
        Self::from_key_b64(&key)
    }

    pub fn encrypt(&self, plaintext: &[u8]) -> CwResult<String> {
        let ts = Utc::now().timestamp() as u64;
        let mut iv = [0u8; 16];
        rand::rng().fill_bytes(&mut iv);
        let ciphertext = aes128_cbc_encrypt(&self.encryption_key, &iv, plaintext);

        let mut token = Vec::with_capacity(1 + 8 + 16 + ciphertext.len() + 32);
        token.push(0x80);
        token.extend_from_slice(&ts.to_be_bytes());
        token.extend_from_slice(&iv);
        token.extend_from_slice(&ciphertext);

        let mut mac = <HmacSha256 as KeyInit>::new_from_slice(&self.signing_key)
            .map_err(|e| CwError::Crypto(format!("HMAC init error: {e}")))?;
        mac.update(&token);
        let tag = mac.finalize().into_bytes();
        token.extend_from_slice(&tag);

        Ok(URL_SAFE.encode(token))
    }

    pub fn decrypt(&self, token_b64: &str) -> CwResult<Vec<u8>> {
        let raw = URL_SAFE
            .decode(token_b64.trim())
            .map_err(|e| CwError::Crypto(format!("Invalid Fernet token base64: {e}")))?;
        if raw.len() < 1 + 8 + 16 + 16 + 32 {
            return Err(CwError::Crypto("Fernet token too short".into()));
        }
        if raw[0] != 0x80 {
            return Err(CwError::Crypto("Unsupported Fernet version".into()));
        }

        let payload_len = raw.len() - 32;
        let (payload, tag) = raw.split_at(payload_len);

        let mut mac = <HmacSha256 as KeyInit>::new_from_slice(&self.signing_key)
            .map_err(|e| CwError::Crypto(format!("HMAC init error: {e}")))?;
        mac.update(payload);
        let expected_tag = mac.finalize().into_bytes();
        if !bool::from(expected_tag.ct_eq(tag)) {
            return Err(CwError::Crypto("Invalid Fernet HMAC signature".into()));
        }

        let mut iv = [0u8; 16];
        iv.copy_from_slice(&payload[9..25]);
        let ciphertext = &payload[25..];
        aes128_cbc_decrypt(&self.encryption_key, &iv, ciphertext)
    }
}

fn aes128_cbc_encrypt(key: &[u8; 16], iv: &[u8; 16], plaintext: &[u8]) -> Vec<u8> {
    let cipher = Aes128::new(key.into());
    let pad_len = 16 - (plaintext.len() % 16);
    let mut buf = Vec::with_capacity(plaintext.len() + pad_len);
    buf.extend_from_slice(plaintext);
    buf.resize(plaintext.len() + pad_len, pad_len as u8);

    let mut prev = *iv;
    for chunk in buf.chunks_exact_mut(16) {
        for i in 0..16 {
            chunk[i] ^= prev[i];
        }
        let block: &mut [u8; 16] = chunk.try_into().expect("chunk len is 16");
        cipher.encrypt_block(block.into());
        prev.copy_from_slice(block);
    }
    buf
}

fn aes128_cbc_decrypt(key: &[u8; 16], iv: &[u8; 16], ciphertext: &[u8]) -> CwResult<Vec<u8>> {
    if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err(CwError::Crypto("Invalid CBC ciphertext length".into()));
    }
    let cipher = Aes128::new(key.into());
    let mut out = ciphertext.to_vec();
    let mut prev = *iv;
    for chunk in out.chunks_exact_mut(16) {
        let mut next_prev = [0u8; 16];
        next_prev.copy_from_slice(chunk);
        let block: &mut [u8; 16] = chunk.try_into().expect("chunk len is 16");
        cipher.decrypt_block(block.into());
        for i in 0..16 {
            block[i] ^= prev[i];
        }
        prev = next_prev;
    }

    let pad_len = *out.last().unwrap_or(&0) as usize;
    if pad_len == 0 || pad_len > 16 || pad_len > out.len() {
        return Err(CwError::Crypto("Invalid PKCS7 padding".into()));
    }
    if !out[out.len() - pad_len..].iter().all(|&b| b as usize == pad_len) {
        return Err(CwError::Crypto("Invalid PKCS7 padding bytes".into()));
    }
    out.truncate(out.len() - pad_len);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fernet_roundtrip() {
        let key = Fernet::generate_key_b64();
        let f = Fernet::from_key_b64(&key).unwrap();
        let msg = b"super-secret-smtp-password";
        let token = f.encrypt(msg).unwrap();
        let decrypted = f.decrypt(&token).unwrap();
        assert_eq!(decrypted, msg);
    }

    #[test]
    fn test_fernet_tamper_detected() {
        let key = Fernet::generate_key_b64();
        let f = Fernet::from_key_b64(&key).unwrap();
        let mut token = f.encrypt(b"hello").unwrap();
        token.pop();
        token.push('A');
        assert!(f.decrypt(&token).is_err());
    }
}
