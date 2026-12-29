//! `data:` URLs (RFC 2397) for `<image>`: media type, `;base64` (RFC 4648 §4, whitespace ignored) or
//! percent-encoded payloads. External references are not fetched — an SVG used as an image has no network
//! or file access (the same rule browsers apply to SVG in `<img>`).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = |c: u8| (c as char).to_digit(16);
            if let (Some(a), Some(c)) = (h(b[i + 1]), h(b[i + 2])) {
                out.push((a * 16 + c) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// `(media type, bytes)` of a `data:` URL.
pub fn parse_data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let u = url.trim();
    let rest = u.strip_prefix("data:").or_else(|| u.get(..5).filter(|p| p.eq_ignore_ascii_case("data:")).map(|_| &u[5..]))?;
    let comma = rest.find(',')?;
    let meta = &rest[..comma];
    let payload = &rest[comma + 1..];
    let mut parts = meta.split(';');
    let mime = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let b64 = meta.split(';').any(|p| p.trim().eq_ignore_ascii_case("base64"));
    let data = if b64 { base64_decode(&String::from_utf8(percent_decode(payload)).ok()?)? } else { percent_decode(payload) };
    Some((if mime.is_empty() { "text/plain".to_string() } else { mime }, data))
}

/// The size a raster file names in its header, for the formats an SVG `<image>` may hold (PNG, JPEG, GIF, BMP, QOI,
/// WebP), so that it is weighed before it is decoded. `None`: not one of those, or cut short; such bytes are not handed
/// to the decoder (SR10652: markup under `data:image/png` was a whole new picture, with a budget of its own).
pub fn raster_size(b: &[u8]) -> Option<(usize, usize)> {
    let be16 = |i: usize| Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]) as usize);
    let le16 = |i: usize| Some(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?]) as usize);
    let be32 = |i: usize| Some((be16(i)? << 16) | be16(i + 2)?);
    let le32 = |i: usize| Some((le16(i + 2)? << 16) | le16(i)?);
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((be32(16)?, be32(20)?));
    }
    if b.starts_with(b"GIF8") {
        return Some((le16(6)?, le16(8)?));
    }
    if b.starts_with(b"qoif") {
        return Some((be32(4)?, be32(8)?));
    }
    if b.starts_with(b"BM") {
        return match le32(14)? {
            12 => Some((le16(18)?, le16(20)?)),
            _ => Some(((le32(18)? as u32 as i32).unsigned_abs() as usize, (le32(22)? as u32 as i32).unsigned_abs() as usize)),
        };
    }
    if b.starts_with(b"RIFF") && b.get(8..12)? == b"WEBP" {
        let le24 = |i: usize| Some(le16(i)? | ((*b.get(i + 2)? as usize) << 16));
        return match b.get(12..16)? {
            b"VP8X" => Some((le24(24)? + 1, le24(27)? + 1)),
            b"VP8L" => le32(21).map(|v| ((v & 0x3fff) + 1, ((v >> 14) & 0x3fff) + 1)),
            _ => Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
        };
    }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        let mut i = 2;
        loop {
            while *b.get(i)? != 0xFF {
                i += 1;
            }
            while *b.get(i)? == 0xFF {
                i += 1;
            }
            let k = b[i];
            i += 1;
            match k {
                0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return Some((be16(i + 5)?, be16(i + 3)?)),
                0x00 | 0x01 | 0xD0..=0xD8 => {}
                0xD9 | 0xDA => return None,
                _ => i += be16(i)?.max(2),
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_urls() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("aGVs\nbG8").unwrap(), b"hello");
        let (m, d) = parse_data_url("data:image/png;base64,iVBORw==").unwrap();
        assert_eq!(m, "image/png");
        assert_eq!(d, [0x89, b'P', b'N', b'G']);
        let (m, d) = parse_data_url("data:image/svg+xml;utf8,%3Csvg%3E").unwrap();
        assert_eq!(m, "image/svg+xml");
        assert_eq!(d, b"<svg>");
        assert!(parse_data_url("image.png").is_none());
    }
}
