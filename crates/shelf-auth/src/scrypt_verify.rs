use hmac::Hmac;
use pbkdf2::pbkdf2;
use sha2::Sha256;
use subtle::ConstantTimeEq;

/// Verify a Werkzeug 3 `scrypt:<n>:<r>:<p>$<salt>$<hex_hash>` password hash (RFC 7914).
/// Enables drop-in compatibility with existing Python Calibre-Web `app.db` files created on Werkzeug 3+.
pub fn verify_scrypt(password: &str, stored_hash: &str) -> bool {
    let mut parts = stored_hash.split('$');
    let (Some(method), Some(salt), Some(expected_hex), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };

    let Some(rest) = method.strip_prefix("scrypt:") else {
        return false;
    };
    let mut params = rest.split(':');
    let (Some(n_str), Some(r_str), Some(p_str), None) =
        (params.next(), params.next(), params.next(), params.next())
    else {
        return false;
    };
    let (Ok(n), Ok(r), Ok(p)) = (
        n_str.parse::<usize>(),
        r_str.parse::<usize>(),
        p_str.parse::<usize>(),
    ) else {
        return false;
    };
    if n < 2 || !n.is_power_of_two() || r == 0 || p == 0 || r > 64 || p > 16 || n > (1 << 20) {
        return false;
    }

    let Ok(expected) = hex::decode(expected_hex) else {
        return false;
    };
    if expected.is_empty() || expected.len() > 256 {
        return false;
    }

    let Some(derived) = scrypt_raw(password.as_bytes(), salt.as_bytes(), n, r, p, expected.len())
    else {
        return false;
    };
    derived.ct_eq(&expected).into()
}

pub fn scrypt_raw(
    password: &[u8],
    salt: &[u8],
    n: usize,
    r: usize,
    p: usize,
    dk_len: usize,
) -> Option<Vec<u8>> {
    let block_size = 128 * r;
    let mut b = vec![0u8; p * block_size];
    pbkdf2::<Hmac<Sha256>>(password, salt, 1, &mut b).ok()?;

    let mut v = vec![0u32; n * 32 * r];
    let mut x = vec![0u32; 32 * r];
    let mut y = vec![0u32; 32 * r];
    let mut t = [0u32; 16];

    for chunk in b.chunks_exact_mut(block_size) {
        for (dst, src) in x.iter_mut().zip(chunk.chunks_exact(4)) {
            *dst = u32::from_le_bytes([src[0], src[1], src[2], src[3]]);
        }
        romix(&mut x, &mut y, &mut v, &mut t, n, r);
        for (src, dst) in x.iter().zip(chunk.chunks_exact_mut(4)) {
            dst.copy_from_slice(&src.to_le_bytes());
        }
    }

    let mut dk = vec![0u8; dk_len];
    pbkdf2::<Hmac<Sha256>>(password, &b, 1, &mut dk).ok()?;
    Some(dk)
}

fn romix(x: &mut [u32], y: &mut [u32], v: &mut [u32], t: &mut [u32; 16], n: usize, r: usize) {
    let words = 32 * r;
    for i in 0..n {
        v[i * words..(i + 1) * words].copy_from_slice(x);
        block_mix(x, y, t, r);
        x.copy_from_slice(y);
    }
    let mask = n - 1;
    for _ in 0..n {
        let j = (x[(2 * r - 1) * 16] as usize) & mask;
        let vj = &v[j * words..(j + 1) * words];
        for (xi, &vji) in x.iter_mut().zip(vj.iter()) {
            *xi ^= vji;
        }
        block_mix(x, y, t, r);
        x.copy_from_slice(y);
    }
}

fn block_mix(b: &[u32], y: &mut [u32], t: &mut [u32; 16], r: usize) {
    let two_r = 2 * r;
    t.copy_from_slice(&b[(two_r - 1) * 16..two_r * 16]);
    for i in 0..two_r {
        let bi = &b[i * 16..(i + 1) * 16];
        for k in 0..16 {
            t[k] ^= bi[k];
        }
        salsa20_8(t);
        let dest = if i % 2 == 0 {
            i / 2
        } else {
            r + i / 2
        };
        y[dest * 16..(dest + 1) * 16].copy_from_slice(t);
    }
}

#[inline]
fn salsa20_8(x: &mut [u32; 16]) {
    let mut z = *x;
    for _ in 0..4 {
        z[4] ^= z[0].wrapping_add(z[12]).rotate_left(7);
        z[8] ^= z[4].wrapping_add(z[0]).rotate_left(9);
        z[12] ^= z[8].wrapping_add(z[4]).rotate_left(13);
        z[0] ^= z[12].wrapping_add(z[8]).rotate_left(18);

        z[9] ^= z[5].wrapping_add(z[1]).rotate_left(7);
        z[13] ^= z[9].wrapping_add(z[5]).rotate_left(9);
        z[1] ^= z[13].wrapping_add(z[9]).rotate_left(13);
        z[5] ^= z[1].wrapping_add(z[13]).rotate_left(18);

        z[14] ^= z[10].wrapping_add(z[6]).rotate_left(7);
        z[2] ^= z[14].wrapping_add(z[10]).rotate_left(9);
        z[6] ^= z[2].wrapping_add(z[14]).rotate_left(13);
        z[10] ^= z[6].wrapping_add(z[2]).rotate_left(18);

        z[3] ^= z[15].wrapping_add(z[11]).rotate_left(7);
        z[7] ^= z[3].wrapping_add(z[15]).rotate_left(9);
        z[11] ^= z[7].wrapping_add(z[3]).rotate_left(13);
        z[15] ^= z[11].wrapping_add(z[7]).rotate_left(18);

        z[1] ^= z[0].wrapping_add(z[3]).rotate_left(7);
        z[2] ^= z[1].wrapping_add(z[0]).rotate_left(9);
        z[3] ^= z[2].wrapping_add(z[1]).rotate_left(13);
        z[0] ^= z[3].wrapping_add(z[2]).rotate_left(18);

        z[6] ^= z[5].wrapping_add(z[4]).rotate_left(7);
        z[7] ^= z[6].wrapping_add(z[5]).rotate_left(9);
        z[4] ^= z[7].wrapping_add(z[6]).rotate_left(13);
        z[5] ^= z[4].wrapping_add(z[7]).rotate_left(18);

        z[11] ^= z[10].wrapping_add(z[9]).rotate_left(7);
        z[8] ^= z[11].wrapping_add(z[10]).rotate_left(9);
        z[9] ^= z[8].wrapping_add(z[11]).rotate_left(13);
        z[10] ^= z[9].wrapping_add(z[8]).rotate_left(18);

        z[12] ^= z[15].wrapping_add(z[14]).rotate_left(7);
        z[13] ^= z[12].wrapping_add(z[15]).rotate_left(9);
        z[14] ^= z[13].wrapping_add(z[12]).rotate_left(13);
        z[15] ^= z[14].wrapping_add(z[13]).rotate_left(18);
    }
    for i in 0..16 {
        x[i] = x[i].wrapping_add(z[i]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rfc7914_scrypt_vector() {
        // RFC 7914 Section 12 test vector: password="password", salt="NaCl", N=1024, r=8, p=16
        let dk = scrypt_raw(b"password", b"NaCl", 1024, 8, 16, 64).unwrap();
        let expected = concat!(
            "fdbabe1c9d3472007856e7190d01e9fe7c6ad7cbc8237830e77376634b373162",
            "2eaf30d92e22a3886ff109279d9830dac727afb94a83ee6d8360cbdfa2cc0640"
        );
        assert_eq!(hex::encode(&dk), expected);

        let werkzeug_fmt = format!("scrypt:1024:8:16$NaCl${expected}");
        assert!(verify_scrypt("password", &werkzeug_fmt));
        assert!(!verify_scrypt("wrong", &werkzeug_fmt));
    }
}
