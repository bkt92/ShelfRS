use std::fs;
use std::path::Path;

use crate::BookMeta;

/// Parse MP3 ID3v2 (TIT2, TPE1, TCON, TYER/TDRC, APIC cover art) with ID3v1 fallback.
/// Mirrors `cps/audio.py` without external dependencies.
pub fn parse_mp3(path: &Path) -> Option<BookMeta> {
    let data = fs::read(path).ok()?;
    let mut meta = BookMeta::default();

    if data.len() >= 10 && &data[0..3] == b"ID3" {
        let major_ver = data[3];
        let tag_size = synchsafe_u32(&data[6..10]) as usize;
        let end = (10 + tag_size).min(data.len());
        let mut cursor = 10usize;

        while cursor + 10 <= end {
            let id = &data[cursor..cursor + 4];
            if id == [0, 0, 0, 0] || !id.iter().all(|b| b.is_ascii_alphanumeric()) {
                break;
            }
            let frame_size = if major_ver == 4 {
                synchsafe_u32(&data[cursor + 4..cursor + 8]) as usize
            } else {
                u32::from_be_bytes([
                    data[cursor + 4],
                    data[cursor + 5],
                    data[cursor + 6],
                    data[cursor + 7],
                ]) as usize
            };
            cursor += 10;
            if frame_size == 0 || cursor + frame_size > end {
                break;
            }
            let payload = &data[cursor..cursor + frame_size];
            cursor += frame_size;

            match id {
                b"TIT2" => {
                    if let Some(s) = decode_id3_text(payload) {
                        meta.title = s;
                    }
                }
                b"TPE1" | b"TPE2" => {
                    if let Some(s) = decode_id3_text(payload) {
                        if !meta.authors.contains(&s) {
                            meta.authors.push(s);
                        }
                    }
                }
                b"TCON" => {
                    if let Some(s) = decode_id3_text(payload) {
                        meta.tags.push(s);
                    }
                }
                b"TYER" | b"TDRC" => {
                    if let Some(s) = decode_id3_text(payload) {
                        meta.pubdate = Some(s);
                    }
                }
                b"APIC" if meta.cover.is_none() => {
                    meta.cover = extract_apic_image(payload);
                }
                _ => {}
            }
        }
    }

    // Fallback to ID3v1 (last 128 bytes starting with "TAG")
    if data.len() >= 128 {
        let tail = &data[data.len() - 128..];
        if &tail[0..3] == b"TAG" {
            if meta.title.is_empty() {
                let t = decode_id3v1_str(&tail[3..33]);
                if !t.is_empty() {
                    meta.title = t;
                }
            }
            if meta.authors.is_empty() {
                let a = decode_id3v1_str(&tail[33..63]);
                if !a.is_empty() {
                    meta.authors.push(a);
                }
            }
            if meta.pubdate.is_none() {
                let y = decode_id3v1_str(&tail[93..97]);
                if !y.is_empty() {
                    meta.pubdate = Some(y);
                }
            }
        }
    }

    Some(meta)
}

#[inline]
fn synchsafe_u32(bytes: &[u8]) -> u32 {
    ((bytes[0] as u32) << 21)
        | ((bytes[1] as u32) << 14)
        | ((bytes[2] as u32) << 7)
        | (bytes[3] as u32)
}

fn decode_id3_text(payload: &[u8]) -> Option<String> {
    if payload.is_empty() {
        return None;
    }
    let encoding = payload[0];
    let body = &payload[1..];
    let text = match encoding {
        0 | 3 => String::from_utf8_lossy(body).into_owned(),
        1 | 2 => decode_utf16(body),
        _ => String::from_utf8_lossy(body).into_owned(),
    };
    let clean = text.trim_matches('\0').trim().to_string();
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn decode_utf16(bytes: &[u8]) -> String {
    let (big_endian, slice) = if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        (true, &bytes[2..])
    } else if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        (false, &bytes[2..])
    } else {
        (false, bytes)
    };
    let units: Vec<u16> = slice
        .chunks_exact(2)
        .map(|c| {
            if big_endian {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_id3v1_str(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

fn extract_apic_image(payload: &[u8]) -> Option<Vec<u8>> {
    if payload.len() < 4 {
        return None;
    }
    let encoding = payload[0];
    // Skip MIME string (NUL-terminated)
    let mime_end = payload[1..].iter().position(|&b| b == 0)?;
    let mut pos = 1 + mime_end + 1;
    // Skip picture type byte
    if pos >= payload.len() {
        return None;
    }
    pos += 1;
    // Skip description (NUL-terminated; double NUL for UTF-16)
    if encoding == 1 || encoding == 2 {
        while pos + 1 < payload.len() {
            if payload[pos] == 0 && payload[pos + 1] == 0 {
                pos += 2;
                break;
            }
            pos += 2;
        }
    } else {
        let desc_end = payload[pos..].iter().position(|&b| b == 0)?;
        pos += desc_end + 1;
    }
    if pos < payload.len() {
        Some(payload[pos..].to_vec())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_parse_mp3_id3v2_and_cover() {
        let mut frames = Vec::new();
        let add_text = |out: &mut Vec<u8>, id: &[u8; 4], text: &str| {
            let mut payload = vec![3u8]; // UTF-8
            payload.extend_from_slice(text.as_bytes());
            out.extend_from_slice(id);
            out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&payload);
        };
        add_text(&mut frames, b"TIT2", "Project Hail Mary");
        add_text(&mut frames, b"TPE1", "Andy Weir");
        add_text(&mut frames, b"TCON", "Sci-Fi");
        add_text(&mut frames, b"TDRC", "2021");

        // APIC frame with fake JPEG
        let mut apic = vec![0u8];
        apic.extend_from_slice(b"image/jpeg\0");
        apic.push(3); // front cover
        apic.push(0); // empty description
        apic.extend_from_slice(b"JPEGCOVER");
        frames.extend_from_slice(b"APIC");
        frames.extend_from_slice(&(apic.len() as u32).to_be_bytes());
        frames.extend_from_slice(&[0, 0]);
        frames.extend_from_slice(&apic);

        let sz = frames.len() as u32;
        let sync = [
            ((sz >> 21) & 0x7f) as u8,
            ((sz >> 14) & 0x7f) as u8,
            ((sz >> 7) & 0x7f) as u8,
            (sz & 0x7f) as u8,
        ];
        let mut file_bytes = b"ID3\x03\x00\x00".to_vec();
        file_bytes.extend_from_slice(&sync);
        file_bytes.extend_from_slice(&frames);

        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), &file_bytes).unwrap();
        let meta = parse_mp3(tmp.path()).expect("parsed mp3");
        assert_eq!(meta.title, "Project Hail Mary");
        assert_eq!(meta.authors, vec!["Andy Weir"]);
        assert_eq!(meta.tags, vec!["Sci-Fi"]);
        assert_eq!(meta.pubdate.as_deref(), Some("2021"));
        assert_eq!(meta.cover.as_deref(), Some(b"JPEGCOVER".as_slice()));
    }
}
