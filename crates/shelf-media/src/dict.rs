//! Pure-Rust dictionary parsers for popular offline formats:
//! - **MDict `.mdx`** (v1.2 and v2.0; uncompressed, LZO1X-1, and zlib blocks)
//! - **Babylon `.bgl`** (gzip TLV stream; metadata + headwords + definitions)
//! - **JSON** glossary (`{"word": "def"}` or `[{"word": "...", "definition": "..."}]`)
//!
//! Entries are emitted via callback so callers can stream them directly into a
//! fast per-dictionary SQLite index without keeping huge dictionaries in RAM.

use std::io::Read;
use std::path::Path;

use flate2::read::{GzDecoder, ZlibDecoder};
use regex::Regex;
use shelf_core::{CwError, CwResult};

/// Parsed dictionary metadata returned alongside entry count.
#[derive(Debug, Clone, Default)]
pub struct ParsedDictInfo {
    pub title: String,
    pub format: String,
    pub entries: usize,
}

/// Parse a dictionary file by extension (`mdx`, `bgl`, `json`), calling `on_entry(headword, definition_html)`
/// for every valid entry. Returns detected title and total entry count.
pub fn parse_dictionary_file<F>(
    path: &Path,
    format: &str,
    mut on_entry: F,
) -> CwResult<ParsedDictInfo>
where
    F: FnMut(&str, &str),
{
    let bytes = std::fs::read(path)
        .map_err(|e| CwError::Internal(format!("Cannot read dictionary file: {e}")))?;
    let ext = format.trim_start_matches('.').to_ascii_lowercase();
    match ext.as_str() {
        "mdx" => parse_mdx_bytes(&bytes, &mut on_entry),
        "bgl" => parse_bgl_bytes(&bytes, &mut on_entry),
        "json" => parse_json_dict_bytes(&bytes, &mut on_entry),
        other => Err(CwError::Validation(format!(
            "Unsupported dictionary format '.{other}' (use .mdx, .bgl, or .json)"
        ))),
    }
}

/// Sanitize dictionary HTML so it is safe to render in the reader popup.
/// Keeps clean formatting tags (`b`, `i`, `em`, `strong`, `br`, `p`, `div`, `span`, `ul`, `ol`, `li`, `font`, `sup`, `sub`, `table`, `tr`, `td`, `th`)
/// and strips `<script>`, `<style>`, `<iframe>`, event handlers (`on*`), and `javascript:` links.
pub fn sanitize_dict_html(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.is_empty() {
        return s;
    }
    if let Ok(re) = Regex::new(r"(?is)<(script|style|iframe|object|embed)[^>]*>.*?</(script|style|iframe|object|embed)>") {
        s = re.replace_all(&s, "").into_owned();
    }
    if let Ok(re) = Regex::new(r"(?is)<(script|style|iframe|object|embed)[^>]*/?>") {
        s = re.replace_all(&s, "").into_owned();
    }
    if let Ok(re) = Regex::new(r#"(?i)\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#) {
        s = re.replace_all(&s, "").into_owned();
    }
    if let Ok(re) = Regex::new(r#"(?i)(href|src)\s*=\s*(?:"\s*javascript:[^"]*"|'\s*javascript:[^']*'|javascript:[^\s>]+)"#) {
        s = re.replace_all(&s, r##"$1="#""##).into_owned();
    }
    s
}

// =========================================================================
// Pure-Rust LZO1X-1 decompressor (for MDict compression type 0x01)
// =========================================================================

fn decompress_lzo1x(input: &[u8], expected_len: usize) -> CwResult<Vec<u8>> {
    let mut out = Vec::with_capacity(expected_len.min(64 * 1024 * 1024));
    let mut ip = 0usize;

    let need = |idx: usize, len: usize| -> CwResult<()> {
        if idx >= len {
            Err(CwError::Internal("Truncated LZO1X stream".into()))
        } else {
            Ok(())
        }
    };

    if input.is_empty() {
        return Ok(out);
    }

    let mut t: usize;
    let mut goto_first_literal_run = false;
    let mut goto_match_done = false;
    let mut goto_match = false;
    let mut goto_copy_match = false;
    let mut m_pos: usize = 0;

    if input[ip] > 17 {
        t = (input[ip] - 17) as usize;
        ip += 1;
        if t < 4 {
            // match_next
            for _ in 0..t {
                need(ip, input.len())?;
                out.push(input[ip]);
                ip += 1;
            }
            need(ip, input.len())?;
            t = input[ip] as usize;
            ip += 1;
            goto_match = true;
        } else {
            for _ in 0..t {
                need(ip, input.len())?;
                out.push(input[ip]);
                ip += 1;
            }
            goto_first_literal_run = true;
        }
    } else {
        t = 0;
    }

    'outer: loop {
        if !goto_match && !goto_copy_match && !goto_match_done {
            if !goto_first_literal_run {
                need(ip, input.len())?;
                t = input[ip] as usize;
                ip += 1;
                if t >= 16 {
                    goto_match = true;
                } else {
                    if t == 0 {
                        while ip < input.len() && input[ip] == 0 {
                            t += 255;
                            ip += 1;
                        }
                        need(ip, input.len())?;
                        t += 15 + input[ip] as usize;
                        ip += 1;
                    }
                    let count = t + 3;
                    for _ in 0..count {
                        need(ip, input.len())?;
                        out.push(input[ip]);
                        ip += 1;
                    }
                    goto_first_literal_run = true;
                }
            }

            if goto_first_literal_run {
                goto_first_literal_run = false;
                need(ip, input.len())?;
                t = input[ip] as usize;
                ip += 1;
                if t >= 16 {
                    goto_match = true;
                } else {
                    if out.len() < 0x0801 {
                        return Err(CwError::Internal("Invalid LZO1X back-reference".into()));
                    }
                    let back = 1 + 0x0800 + (t >> 2);
                    need(ip, input.len())?;
                    let back = back + ((input[ip] as usize) << 2);
                    ip += 1;
                    if back > out.len() {
                        return Err(CwError::Internal("LZO1X offset out of range".into()));
                    }
                    m_pos = out.len() - back;
                    for _ in 0..3 {
                        let b = out[m_pos];
                        out.push(b);
                        m_pos += 1;
                    }
                    goto_match_done = true;
                }
            }
        }

        // Inner match loop
        loop {
            if !goto_copy_match && !goto_match_done {
                if goto_match {
                    goto_match = false;
                }
                if t >= 64 {
                    let back = 1 + ((t >> 2) & 7);
                    need(ip, input.len())?;
                    let back = back + ((input[ip] as usize) << 3);
                    ip += 1;
                    t = (t >> 5) - 1;
                    if back > out.len() {
                        return Err(CwError::Internal("LZO1X match64 out of range".into()));
                    }
                    m_pos = out.len() - back;
                    goto_copy_match = true;
                } else if t >= 32 {
                    t &= 31;
                    if t == 0 {
                        while ip < input.len() && input[ip] == 0 {
                            t += 255;
                            ip += 1;
                        }
                        need(ip, input.len())?;
                        t += 31 + input[ip] as usize;
                        ip += 1;
                    }
                    need(ip + 1, input.len())?;
                    let v = input[ip] as usize | ((input[ip + 1] as usize) << 8);
                    let back = 1 + (v >> 2);
                    ip += 2;
                    if back > out.len() {
                        return Err(CwError::Internal("LZO1X match32 out of range".into()));
                    }
                    m_pos = out.len() - back;
                } else if t >= 16 {
                    let base = (t & 8) << 11;
                    t &= 7;
                    if t == 0 {
                        while ip < input.len() && input[ip] == 0 {
                            t += 255;
                            ip += 1;
                        }
                        need(ip, input.len())?;
                        t += 7 + input[ip] as usize;
                        ip += 1;
                    }
                    need(ip + 1, input.len())?;
                    let v = input[ip] as usize | ((input[ip + 1] as usize) << 8);
                    let offset = base + (v >> 2);
                    ip += 2;
                    if offset == 0 {
                        break 'outer; // EOF marker
                    }
                    let back = offset + 0x4000;
                    if back > out.len() {
                        return Err(CwError::Internal("LZO1X match16 out of range".into()));
                    }
                    m_pos = out.len() - back;
                } else {
                    let back = 1 + (t >> 2);
                    need(ip, input.len())?;
                    let back = back + ((input[ip] as usize) << 2);
                    ip += 1;
                    if back > out.len() {
                        return Err(CwError::Internal("LZO1X match_short out of range".into()));
                    }
                    m_pos = out.len() - back;
                    for _ in 0..2 {
                        let b = out[m_pos];
                        out.push(b);
                        m_pos += 1;
                    }
                    goto_match_done = true;
                }
            }

            if !goto_match_done {
                goto_copy_match = false;
                let count = t + 2;
                for _ in 0..count {
                    let b = out[m_pos];
                    out.push(b);
                    m_pos += 1;
                }
            }
            goto_match_done = false;

            if ip < 2 {
                return Err(CwError::Internal("Invalid LZO1X match_done".into()));
            }
            t = (input[ip - 2] & 3) as usize;
            if t == 0 {
                break;
            }
            for _ in 0..t {
                need(ip, input.len())?;
                out.push(input[ip]);
                ip += 1;
            }
            need(ip, input.len())?;
            t = input[ip] as usize;
            ip += 1;
            goto_match = true;
        }
    }

    Ok(out)
}

fn decompress_mdict_block(block: &[u8], expected_len: usize) -> CwResult<Vec<u8>> {
    if block.len() < 8 {
        return Err(CwError::Internal("MDict block shorter than 8 bytes".into()));
    }
    let comp_type = u32::from_be_bytes([block[0], block[1], block[2], block[3]]);
    let payload = &block[8..];
    match comp_type {
        0x0000_0000 => Ok(payload.to_vec()),
        0x0100_0000 => decompress_lzo1x(payload, expected_len),
        0x0200_0000 => {
            let mut dec = ZlibDecoder::new(payload);
            let mut out = Vec::with_capacity(expected_len.min(64 * 1024 * 1024));
            dec.read_to_end(&mut out)
                .map_err(|e| CwError::Internal(format!("MDict zlib decompress failed: {e}")))?;
            Ok(out)
        }
        other => Err(CwError::Internal(format!(
            "Unsupported MDict compression type 0x{other:08x}"
        ))),
    }
}

// =========================================================================
// MDict (.mdx) v1.2 / v2.0 Parser
// =========================================================================

fn read_u32_be(b: &[u8], pos: &mut usize) -> CwResult<u32> {
    if *pos + 4 > b.len() {
        return Err(CwError::Internal("Unexpected EOF reading u32".into()));
    }
    let v = u32::from_be_bytes([b[*pos], b[*pos + 1], b[*pos + 2], b[*pos + 3]]);
    *pos += 4;
    Ok(v)
}

fn read_u64_be(b: &[u8], pos: &mut usize) -> CwResult<u64> {
    if *pos + 8 > b.len() {
        return Err(CwError::Internal("Unexpected EOF reading u64".into()));
    }
    let v = u64::from_be_bytes([
        b[*pos], b[*pos + 1], b[*pos + 2], b[*pos + 3],
        b[*pos + 4], b[*pos + 5], b[*pos + 6], b[*pos + 7],
    ]);
    *pos += 8;
    Ok(v)
}

fn read_number(b: &[u8], pos: &mut usize, is_v2: bool) -> CwResult<u64> {
    if is_v2 {
        read_u64_be(b, pos)
    } else {
        Ok(read_u32_be(b, pos)? as u64)
    }
}

fn decode_utf16le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_string()
}

fn decode_cp1252_lossy(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let ch = match b {
            0x80 => '\u{20AC}',
            0x82 => '\u{201A}',
            0x83 => '\u{0192}',
            0x84 => '\u{201E}',
            0x85 => '\u{2026}',
            0x86 => '\u{2020}',
            0x87 => '\u{2021}',
            0x88 => '\u{02C6}',
            0x89 => '\u{2030}',
            0x8A => '\u{0160}',
            0x8B => '\u{2039}',
            0x8C => '\u{0152}',
            0x8E => '\u{017D}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201C}',
            0x94 => '\u{201D}',
            0x95 => '\u{2022}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            0x98 => '\u{02DC}',
            0x99 => '\u{2122}',
            0x9A => '\u{0161}',
            0x9B => '\u{203A}',
            0x9C => '\u{0153}',
            0x9E => '\u{017E}',
            0x9F => '\u{0178}',
            other => other as char,
        };
        out.push(ch);
    }
    out
}

fn decode_mdx_text(bytes: &[u8], is_utf16: bool) -> String {
    let trimmed = if is_utf16 {
        let mut end = bytes.len();
        while end >= 2 && bytes[end - 2] == 0 && bytes[end - 1] == 0 {
            end -= 2;
        }
        &bytes[..end]
    } else {
        let mut end = bytes.len();
        while end > 0 && bytes[end - 1] == 0 {
            end -= 1;
        }
        &bytes[..end]
    };
    if is_utf16 {
        decode_utf16le(trimmed)
    } else {
        decode_cp1252_lossy(trimmed)
    }
}

fn parse_xml_attr(xml: &str, name: &str) -> String {
    let pat = format!(r#"(?i)\b{}\s*=\s*"([^"]*)""#, regex::escape(name));
    Regex::new(&pat)
        .ok()
        .and_then(|re| re.captures(xml))
        .map(|c| c[1].trim().to_string())
        .unwrap_or_default()
}

pub fn parse_mdx_bytes<F>(bytes: &[u8], on_entry: &mut F) -> CwResult<ParsedDictInfo>
where
    F: FnMut(&str, &str),
{
    let mut pos = 0usize;
    let header_len = read_u32_be(bytes, &mut pos)? as usize;
    if pos + header_len + 4 > bytes.len() {
        return Err(CwError::Validation("Invalid MDX header length".into()));
    }
    let header_xml = decode_utf16le(&bytes[pos..pos + header_len]);
    pos += header_len + 4; // skip Adler32

    let title = {
        let t = parse_xml_attr(&header_xml, "Title");
        if t.is_empty() { "MDict Dictionary".into() } else { t }
    };
    let version_str = parse_xml_attr(&header_xml, "GeneratedByEngineVersion");
    let version: f64 = version_str.parse().unwrap_or(2.0);
    let is_v2 = version >= 2.0;

    let encoding_str = parse_xml_attr(&header_xml, "Encoding").to_ascii_uppercase();
    let is_utf16 = encoding_str.contains("UTF-16") || encoding_str.contains("UTF16");

    let encrypt: u32 = parse_xml_attr(&header_xml, "Encrypted").parse().unwrap_or(0);
    if (encrypt & 0x01) != 0 {
        return Err(CwError::Validation(
            "This MDX dictionary is DRM/key-encrypted and cannot be imported without a license key.".into(),
        ));
    }
    if (encrypt & 0x02) != 0 {
        return Err(CwError::Validation(
            "This MDX dictionary uses encrypted key-block headers (Encrypted=2), which is not supported yet.".into(),
        ));
    }

    // ---- Key section header ----
    let num_key_blocks = read_number(bytes, &mut pos, is_v2)? as usize;
    let _num_entries = read_number(bytes, &mut pos, is_v2)? as usize;
    let key_info_decomp_size = if is_v2 {
        read_u64_be(bytes, &mut pos)? as usize
    } else {
        0
    };
    let key_info_size = read_number(bytes, &mut pos, is_v2)? as usize;
    let key_blocks_size = read_number(bytes, &mut pos, is_v2)? as usize;
    if is_v2 {
        pos += 4; // Adler32 of key header
    }

    if pos + key_info_size > bytes.len() {
        return Err(CwError::Validation("Invalid MDX key block info size".into()));
    }
    let key_info_raw = &bytes[pos..pos + key_info_size];
    pos += key_info_size;

    let key_info = if is_v2 {
        decompress_mdict_block(key_info_raw, key_info_decomp_size)?
    } else {
        key_info_raw.to_vec()
    };

    // Parse (comp_size, decomp_size) for each key block
    let mut ki = 0usize;
    let mut key_block_sizes = Vec::with_capacity(num_key_blocks);
    let text_term = if is_v2 { 1 } else { 0 };
    let text_unit = if is_utf16 { 2 } else { 1 };
    for _ in 0..num_key_blocks {
        let _block_entries = read_number(&key_info, &mut ki, is_v2)?;
        let first_len = if is_v2 {
            if ki + 2 > key_info.len() { break; }
            let v = u16::from_be_bytes([key_info[ki], key_info[ki + 1]]) as usize;
            ki += 2;
            v
        } else {
            if ki + 1 > key_info.len() { break; }
            let v = key_info[ki] as usize;
            ki += 1;
            v
        };
        ki += (first_len + text_term) * text_unit;
        let last_len = if is_v2 {
            if ki + 2 > key_info.len() { break; }
            let v = u16::from_be_bytes([key_info[ki], key_info[ki + 1]]) as usize;
            ki += 2;
            v
        } else {
            if ki + 1 > key_info.len() { break; }
            let v = key_info[ki] as usize;
            ki += 1;
            v
        };
        ki += (last_len + text_term) * text_unit;
        let comp_sz = read_number(&key_info, &mut ki, is_v2)? as usize;
        let decomp_sz = read_number(&key_info, &mut ki, is_v2)? as usize;
        key_block_sizes.push((comp_sz, decomp_sz));
    }

    // ---- Key blocks -> (record_offset, headword) ----
    let key_blocks_end = pos + key_blocks_size;
    let mut keys: Vec<(u64, String)> = Vec::new();
    for (comp_sz, decomp_sz) in key_block_sizes {
        if pos + comp_sz > bytes.len() {
            break;
        }
        let decomp = decompress_mdict_block(&bytes[pos..pos + comp_sz], decomp_sz)?;
        pos += comp_sz;
        let mut kp = 0usize;
        while kp + (if is_v2 { 8 } else { 4 }) < decomp.len() {
            let key_id = read_number(&decomp, &mut kp, is_v2)?;
            let start = kp;
            if is_utf16 {
                while kp + 1 < decomp.len() && !(decomp[kp] == 0 && decomp[kp + 1] == 0) {
                    kp += 2;
                }
                let word = decode_mdx_text(&decomp[start..kp], true);
                kp = (kp + 2).min(decomp.len());
                keys.push((key_id, word));
            } else {
                while kp < decomp.len() && decomp[kp] != 0 {
                    kp += 1;
                }
                let word = decode_mdx_text(&decomp[start..kp], false);
                kp = (kp + 1).min(decomp.len());
                keys.push((key_id, word));
            }
        }
    }
    pos = key_blocks_end.min(bytes.len());

    // ---- Record section ----
    let num_rec_blocks = read_number(bytes, &mut pos, is_v2)? as usize;
    let _rec_entries = read_number(bytes, &mut pos, is_v2)? as usize;
    let _rec_info_size = read_number(bytes, &mut pos, is_v2)? as usize;
    let _rec_blocks_size = read_number(bytes, &mut pos, is_v2)? as usize;

    let mut rec_block_sizes = Vec::with_capacity(num_rec_blocks);
    for _ in 0..num_rec_blocks {
        let comp_sz = read_number(bytes, &mut pos, is_v2)? as usize;
        let decomp_sz = read_number(bytes, &mut pos, is_v2)? as usize;
        rec_block_sizes.push((comp_sz, decomp_sz));
    }

    keys.sort_by_key(|(off, _)| *off);
    let mut rec_data_pos = pos;
    let mut virtual_offset = 0u64;
    let mut key_idx = 0usize;
    let mut emitted = 0usize;

    for (comp_sz, decomp_sz) in rec_block_sizes {
        if rec_data_pos + comp_sz > bytes.len() {
            break;
        }
        let decomp = decompress_mdict_block(&bytes[rec_data_pos..rec_data_pos + comp_sz], decomp_sz)?;
        rec_data_pos += comp_sz;
        let block_end = virtual_offset + decomp.len() as u64;

        while key_idx < keys.len() && keys[key_idx].0 < block_end {
            let (rec_off, ref hw) = keys[key_idx];
            if rec_off < virtual_offset {
                key_idx += 1;
                continue;
            }
            let rel_start = (rec_off - virtual_offset) as usize;
            let rel_end = if key_idx + 1 < keys.len() && keys[key_idx + 1].0 < block_end {
                (keys[key_idx + 1].0 - virtual_offset) as usize
            } else {
                decomp.len()
            };
            if rel_start < rel_end && rel_end <= decomp.len() && !hw.trim().is_empty() {
                let raw_def = decode_mdx_text(&decomp[rel_start..rel_end], is_utf16);
                let clean = sanitize_dict_html(&raw_def);
                if !clean.is_empty() {
                    on_entry(hw.trim(), &clean);
                    emitted += 1;
                }
            }
            key_idx += 1;
        }
        virtual_offset = block_end;
    }

    Ok(ParsedDictInfo {
        title,
        format: "mdx".into(),
        entries: emitted,
    })
}

// =========================================================================
// Babylon (.bgl) Parser
// =========================================================================

pub fn parse_bgl_bytes<F>(bytes: &[u8], on_entry: &mut F) -> CwResult<ParsedDictInfo>
where
    F: FnMut(&str, &str),
{
    if bytes.len() < 6 {
        return Err(CwError::Validation("File too short to be a Babylon .bgl dictionary".into()));
    }
    let valid_magic = bytes[0] == 0x12 && bytes[1] == 0x34 && bytes[2] == 0x00 && (bytes[3] == 0x01 || bytes[3] == 0x02);
    if !valid_magic {
        return Err(CwError::Validation("Invalid Babylon .bgl magic header".into()));
    }
    let gzip_offset = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    if gzip_offset >= bytes.len() {
        return Err(CwError::Validation("Invalid Babylon .bgl gzip offset".into()));
    }

    let mut dec = GzDecoder::new(&bytes[gzip_offset..]);
    let mut raw = Vec::new();
    dec.read_to_end(&mut raw)
        .map_err(|e| CwError::Validation(format!("Failed decompressing .bgl gzip payload: {e}")))?;

    let mut pos = 0usize;
    let mut title = "Babylon Dictionary".to_string();
    let mut emitted = 0usize;

    while pos < raw.len() {
        let header = raw[pos];
        pos += 1;
        let b_type = header & 0x0F;
        let len_hint = (header >> 4) as usize;
        let b_len = if len_hint < 4 {
            let nbytes = len_hint + 1;
            if pos + nbytes > raw.len() {
                break;
            }
            let mut l = 0usize;
            for i in 0..nbytes {
                l = (l << 8) | (raw[pos + i] as usize);
            }
            pos += nbytes;
            l
        } else {
            len_hint - 4
        };
        if pos + b_len > raw.len() {
            break;
        }
        let block = &raw[pos..pos + b_len];
        pos += b_len;

        match b_type {
            // Metadata record
            3 if block.len() >= 2 => {
                let code = u16::from_be_bytes([block[0], block[1]]);
                if code == 1 && block.len() > 2 {
                    let t = decode_cp1252_lossy(&block[2..]).trim().to_string();
                    if !t.is_empty() {
                        title = t;
                    }
                }
            }
            // Dictionary entry record (type 1 = standard, type 10 = UTF-8)
            1 | 10 if block.len() >= 4 => {
                let mut bp = 0usize;
                let hw_len = block[bp] as usize;
                bp += 1;
                if bp + hw_len + 2 > block.len() {
                    continue;
                }
                let hw_bytes = &block[bp..bp + hw_len];
                bp += hw_len;
                let def_len = u16::from_be_bytes([block[bp], block[bp + 1]]) as usize;
                bp += 2;
                if bp + def_len > block.len() {
                    continue;
                }
                let def_bytes = &block[bp..bp + def_len];
                let hw = if b_type == 10 {
                    String::from_utf8_lossy(hw_bytes).trim().to_string()
                } else {
                    decode_cp1252_lossy(hw_bytes).trim().to_string()
                };
                let raw_def = if b_type == 10 {
                    String::from_utf8_lossy(def_bytes).to_string()
                } else {
                    decode_cp1252_lossy(def_bytes)
                };
                // Strip Babylon control bytes (<0x20 except \n/\r/\t)
                let cleaned_raw: String = raw_def
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n' || *c == '\r' || *c == '\t')
                    .collect();
                let clean = sanitize_dict_html(&cleaned_raw);
                if !hw.is_empty() && !clean.is_empty() {
                    on_entry(&hw, &clean);
                    emitted += 1;
                }
            }
            _ => {}
        }
    }

    Ok(ParsedDictInfo {
        title,
        format: "bgl".into(),
        entries: emitted,
    })
}

// =========================================================================
// Simple JSON Glossary Parser
// =========================================================================

pub fn parse_json_dict_bytes<F>(bytes: &[u8], on_entry: &mut F) -> CwResult<ParsedDictInfo>
where
    F: FnMut(&str, &str),
{
    let val: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| CwError::Validation(format!("Invalid JSON dictionary: {e}")))?;
    let mut emitted = 0usize;
    let mut title = "JSON Glossary".to_string();

    match val {
        serde_json::Value::Object(map) => {
            if let Some(t) = map.get("_title").and_then(|v| v.as_str()) {
                title = t.to_string();
            }
            if let Some(entries) = map.get("entries").and_then(|v| v.as_array()) {
                for el in entries {
                    if let (Some(w), Some(d)) = (
                        el.get("word").or_else(|| el.get("headword")).and_then(|v| v.as_str()),
                        el.get("definition").or_else(|| el.get("def")).and_then(|v| v.as_str()),
                    ) {
                        let clean = sanitize_dict_html(d);
                        if !w.trim().is_empty() && !clean.is_empty() {
                            on_entry(w.trim(), &clean);
                            emitted += 1;
                        }
                    }
                }
            } else {
                for (k, v) in map {
                    if k.starts_with('_') {
                        continue;
                    }
                    if let Some(d) = v.as_str() {
                        let clean = sanitize_dict_html(d);
                        if !k.trim().is_empty() && !clean.is_empty() {
                            on_entry(k.trim(), &clean);
                            emitted += 1;
                        }
                    }
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for el in arr {
                if let (Some(w), Some(d)) = (
                    el.get("word").or_else(|| el.get("headword")).and_then(|v| v.as_str()),
                    el.get("definition").or_else(|| el.get("def")).and_then(|v| v.as_str()),
                ) {
                    let clean = sanitize_dict_html(d);
                    if !w.trim().is_empty() && !clean.is_empty() {
                        on_entry(w.trim(), &clean);
                        emitted += 1;
                    }
                }
            }
        }
        _ => return Err(CwError::Validation("JSON dictionary must be an object or array".into())),
    }

    Ok(ParsedDictInfo {
        title,
        format: "json".into(),
        entries: emitted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::{GzEncoder, ZlibEncoder};
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn test_sanitize_dict_html() {
        let dirty = r#"<b>Hello</b> <script>alert(1)</script> <a href="javascript:evil()" onclick="x()">link</a>"#;
        let clean = sanitize_dict_html(dirty);
        assert!(clean.contains("<b>Hello</b>"));
        assert!(!clean.contains("<script"));
        assert!(!clean.contains("onclick"));
        assert!(!clean.contains("javascript:"));
    }

    #[test]
    fn test_parse_json_dict() {
        let sample = br#"{"_title":"Test Glossary","rust":"A systems programming language.","book":"A written work."}"#;
        let mut items = Vec::new();
        let info = parse_json_dict_bytes(sample, &mut |w, d| items.push((w.to_string(), d.to_string()))).unwrap();
        assert_eq!(info.title, "Test Glossary");
        assert_eq!(info.entries, 2);
        assert!(items.iter().any(|(w, _)| w == "rust"));
    }

    #[test]
    fn test_parse_bgl_roundtrip() {
        // Build minimal Babylon .bgl: metadata title + 1 UTF-8 entry
        let mut payload = Vec::new();
        // Type 3 metadata: code=1 ("Mini BGL")
        let meta = [0u8, 1u8].into_iter().chain(b"Mini BGL".iter().copied()).collect::<Vec<_>>();
        payload.push(((meta.len() + 4) as u8) << 4 | 3);
        payload.extend_from_slice(&meta);

        // Type 10 UTF-8 entry: headword "apple", def "<b>Fruit</b>"
        let hw = b"apple";
        let df = b"<b>Fruit</b>";
        let mut entry = Vec::new();
        entry.push(hw.len() as u8);
        entry.extend_from_slice(hw);
        entry.extend_from_slice(&(df.len() as u16).to_be_bytes());
        entry.extend_from_slice(df);
        payload.push(0x0A); // len_hint=0 => 1 length byte
        payload.push(entry.len() as u8);
        payload.extend_from_slice(&entry);

        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&payload).unwrap();
        let gz_bytes = gz.finish().unwrap();

        let mut bgl = vec![0x12, 0x34, 0x00, 0x01, 0x00, 0x06];
        bgl.extend_from_slice(&gz_bytes);

        let mut out = Vec::new();
        let info = parse_bgl_bytes(&bgl, &mut |w, d| out.push((w.to_string(), d.to_string()))).unwrap();
        assert_eq!(info.title, "Mini BGL");
        assert_eq!(info.entries, 1);
        assert_eq!(out[0], ("apple".to_string(), "<b>Fruit</b>".to_string()));
    }

    #[test]
    fn test_parse_mdx_v2_zlib_roundtrip() {
        let header_str = r#"<Dictionary Title="Mini MDX" Encoding="UTF-8" GeneratedByEngineVersion="2.0" Encrypted="0"/>"#;
        let header_u16: Vec<u8> = header_str.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut mdx = Vec::new();
        mdx.extend_from_slice(&(header_u16.len() as u32).to_be_bytes());
        mdx.extend_from_slice(&header_u16);
        mdx.extend_from_slice(&[0u8; 4]); // Adler32

        // Record block: "Definition of cat\0"
        let rec_plain = b"<b>Definition of cat</b>\0";
        let mut rec_z = ZlibEncoder::new(Vec::new(), Compression::default());
        rec_z.write_all(rec_plain).unwrap();
        let rec_comp = rec_z.finish().unwrap();
        let mut rec_block = vec![0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
        rec_block.extend_from_slice(&rec_comp);

        // Key block: offset=0, "cat\0"
        let mut key_plain = Vec::new();
        key_plain.extend_from_slice(&0u64.to_be_bytes());
        key_plain.extend_from_slice(b"cat\0");
        let mut key_z = ZlibEncoder::new(Vec::new(), Compression::default());
        key_z.write_all(&key_plain).unwrap();
        let key_comp = key_z.finish().unwrap();
        let mut key_block = vec![0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
        key_block.extend_from_slice(&key_comp);

        // Key block info (v2): 1 entry, first="cat\0", last="cat\0", comp_sz, decomp_sz
        let mut ki_plain = Vec::new();
        ki_plain.extend_from_slice(&1u64.to_be_bytes());
        ki_plain.extend_from_slice(&3u16.to_be_bytes());
        ki_plain.extend_from_slice(b"cat\0");
        ki_plain.extend_from_slice(&3u16.to_be_bytes());
        ki_plain.extend_from_slice(b"cat\0");
        ki_plain.extend_from_slice(&(key_block.len() as u64).to_be_bytes());
        ki_plain.extend_from_slice(&(key_plain.len() as u64).to_be_bytes());
        let mut ki_z = ZlibEncoder::new(Vec::new(), Compression::default());
        ki_z.write_all(&ki_plain).unwrap();
        let ki_comp = ki_z.finish().unwrap();
        let mut ki_block = vec![0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
        ki_block.extend_from_slice(&ki_comp);

        // Key header (v2)
        mdx.extend_from_slice(&1u64.to_be_bytes()); // num_key_blocks
        mdx.extend_from_slice(&1u64.to_be_bytes()); // num_entries
        mdx.extend_from_slice(&(ki_plain.len() as u64).to_be_bytes());
        mdx.extend_from_slice(&(ki_block.len() as u64).to_be_bytes());
        mdx.extend_from_slice(&(key_block.len() as u64).to_be_bytes());
        mdx.extend_from_slice(&[0u8; 4]); // Adler32
        mdx.extend_from_slice(&ki_block);
        mdx.extend_from_slice(&key_block);

        // Record header (v2)
        mdx.extend_from_slice(&1u64.to_be_bytes()); // num_rec_blocks
        mdx.extend_from_slice(&1u64.to_be_bytes()); // num_entries
        mdx.extend_from_slice(&16u64.to_be_bytes()); // rec_info_size
        mdx.extend_from_slice(&(rec_block.len() as u64).to_be_bytes());
        mdx.extend_from_slice(&(rec_block.len() as u64).to_be_bytes());
        mdx.extend_from_slice(&(rec_plain.len() as u64).to_be_bytes());
        mdx.extend_from_slice(&rec_block);

        let mut out = Vec::new();
        let info = parse_mdx_bytes(&mdx, &mut |w, d| out.push((w.to_string(), d.to_string()))).unwrap();
        assert_eq!(info.title, "Mini MDX");
        assert_eq!(info.entries, 1);
        assert_eq!(out[0], ("cat".to_string(), "<b>Definition of cat</b>".to_string()));
    }
}
