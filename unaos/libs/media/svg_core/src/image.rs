//! `data:` URLs (RFC 2397) for `<image>`: media type, `;base64` (RFC 4648 §4, whitespace ignored) or
//! percent-encoded payloads. External references are not fetched — an SVG used as an image has no network
//! or file access (the same rule browsers apply to SVG in `<img>`).

use crate::budget::Meter;
use alloc::vec::Vec;

fn base64_decode(s: impl Iterator<Item = u8>, out: &mut Vec<u8>) -> Option<()> {
    let mut acc = 0u32;
    let mut bits = 0;
    for c in s {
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
    Some(())
}

/// The bytes of `s`, `%XX` taken as one.
fn percent_decode(s: &str) -> impl Iterator<Item = u8> + '_ {
    let b = s.as_bytes();
    let mut i = 0;
    core::iter::from_fn(move || {
        let c = *b.get(i)?;
        if c == b'%' && i + 2 < b.len() {
            let h = |c: u8| (c as char).to_digit(16);
            if let (Some(a), Some(c)) = (h(b[i + 1]), h(b[i + 2])) {
                i += 3;
                return Some((a * 16 + c) as u8);
            }
        }
        i += 1;
        Some(c)
    })
}

/// `(it is SVG, bytes)` of a `data:` URL. The bytes are asked for on `m` and not held; `None` also where they do not fit.
pub fn parse_data_url(url: &str, m: &Meter) -> Option<(bool, Vec<u8>)> {
    let u = url.trim();
    let rest = u.strip_prefix("data:").or_else(|| u.get(..5).filter(|p| p.eq_ignore_ascii_case("data:")).map(|_| &u[5..]))?;
    let comma = rest.find(',')?;
    let meta = &rest[..comma];
    let payload = &rest[comma + 1..];
    let mime = meta.split(';').next().unwrap_or("").trim();
    let svg = mime.as_bytes().windows(3).any(|w| w.eq_ignore_ascii_case(b"svg"));
    // Neither form is longer than what it is written as.
    let b64 = meta.split(';').any(|p| p.trim().eq_ignore_ascii_case("base64"));
    let mut data = m.list(if b64 { payload.len() / 4 * 3 + 3 } else { payload.len() })?;
    if b64 {
        base64_decode(percent_decode(payload), &mut data)?;
    } else {
        data.extend(percent_decode(payload));
    }
    Some((svg, data))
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
        // The size is the header's, and that is the first chunk (a decoder may look further on for it).
        if b.get(12..16)? != b"IHDR" {
            return None;
        }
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
            12 => Some((le16(18)?, (le16(20)? as i16).unsigned_abs() as usize)),
            // The pixels are a JPEG or a PNG, whose own size is what is made.
            40.. if matches!(le32(30)?, 4 | 5) => b.get(le32(10)?..).filter(|d| !d.starts_with(b"BM")).and_then(raster_size),
            _ => Some(((le32(18)? as u32 as i32).unsigned_abs() as usize, (le32(22)? as u32 as i32).unsigned_abs() as usize)),
        };
    }
    if b.starts_with(b"RIFF") && b.get(8..12)? == b"WEBP" {
        let le24 = |i: usize| Some(le16(i)? | ((*b.get(i + 2)? as usize) << 16));
        // Every chunk that names a size, up to and with the picture's own: a canvas of one pixel may hold a larger one.
        let (mut i, mut most) = (12usize, (0, 0));
        loop {
            let kind = b.get(i..i.checked_add(4)?)?;
            let (w, h) = match kind {
                b"VP8X" => (le24(i + 12)? + 1, le24(i + 15)? + 1),
                b"VP8L" => le32(i + 9).map(|v| ((v & 0x3fff) + 1, ((v >> 14) & 0x3fff) + 1))?,
                b"VP8 " => (le16(i + 14)? & 0x3fff, le16(i + 16)? & 0x3fff),
                // The frames of an animation lie within its canvas.
                b"ANMF" => return Some(most),
                _ => (0, 0),
            };
            most = (most.0.max(w), most.1.max(h));
            if matches!(kind, b"VP8L" | b"VP8 ") {
                return Some(most);
            }
            let n = le32(i + 4)?;
            i = i.checked_add(8)?.checked_add(n)?.checked_add(n & 1)?;
        }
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
                0x01 | 0xD0..=0xD8 => {}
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
        let m = Meter::owned(crate::Budget::for_host());
        let b64 = |t: &str| {
            let mut v = Vec::new();
            base64_decode(t.bytes(), &mut v).map(|_| v)
        };
        assert_eq!(b64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(b64("aGVs\nbG8").unwrap(), b"hello");
        assert!(b64("a*").is_none());
        let (svg, d) = parse_data_url("data:image/png;base64,iVBORw==", &m).unwrap();
        assert!(!svg);
        assert_eq!(d, [0x89, b'P', b'N', b'G']);
        let (svg, d) = parse_data_url("DATA:image/SVG+xml;utf8,%3Csvg%3E", &m).unwrap();
        assert!(svg);
        assert_eq!(d, b"<svg>");
        assert!(parse_data_url("image.png", &m).is_none());
    }
}
