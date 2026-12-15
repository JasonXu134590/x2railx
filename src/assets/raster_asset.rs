// SPDX-License-Identifier: GPL-3.0-only
//! Minimal PNG/JPEG base64 data-URI normalizer & dimension reader for x2railx.

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0u8;
    for byte in input.bytes() {
        if byte == b'=' {
            break;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | val as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut pos = 2;
    while pos + 4 <= bytes.len() {
        if bytes[pos] != 0xff {
            return None;
        }
        while pos < bytes.len() && bytes[pos] == 0xff {
            pos += 1;
        }
        let marker = *bytes.get(pos)?;
        pos += 1;
        if marker == 0xd9 || marker == 0xda {
            break;
        }
        if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        let seg_len = u16::from_be_bytes([*bytes.get(pos)?, *bytes.get(pos + 1)?]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return None;
        }
        if matches!(
            marker,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
        ) && seg_len >= 7
        {
            let h = u16::from_be_bytes([bytes[pos + 3], bytes[pos + 4]]) as u32;
            let w = u16::from_be_bytes([bytes[pos + 5], bytes[pos + 6]]) as u32;
            return Some((w, h));
        }
        pos += seg_len;
    }
    None
}

/// Validate a base64 PNG/JPEG data URI and normalize its MIME prefix to match magic bytes.
pub fn normalize(uri: &str) -> Option<(String, (u32, u32))> {
    let (header, body) = uri.split_once(',')?;
    if !header.starts_with("data:") || !header.ends_with(";base64") || body.len() > 64 * 1024 * 1024
    {
        return None;
    }
    let raw = decode_base64(body)?;
    let (mime, dims) = if raw.starts_with(b"\x89PNG\r\n\x1a\n") && raw.len() >= 24 {
        let w = u32::from_be_bytes(raw[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(raw[20..24].try_into().ok()?);
        ("image/png", (w, h))
    } else if raw.starts_with(&[0xff, 0xd8]) {
        ("image/jpeg", jpeg_dimensions(&raw)?)
    } else {
        return None;
    };
    if dims.0 == 0 || dims.1 == 0 || (dims.0 as u64) * (dims.1 as u64) > 100_000_000 {
        return None;
    }
    let compact: String = body.bytes().filter(|b| !b.is_ascii_whitespace()).map(char::from).collect();
    Some((format!("data:{mime};base64,{compact}"), dims))
}
