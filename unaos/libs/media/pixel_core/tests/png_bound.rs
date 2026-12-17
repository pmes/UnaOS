// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-FIT (LEDGER SR1459, C5): `PngEncoder::encoded_bound` is an upper bound of what the encoder itself writes,
//! on adversarial pictures (every Sub-filtered byte a 9-bit literal with no repeat, pure noise) as well as easy ones.

use pixel_core::png::encode::{PngEncoder, PngError, encode_rgba};

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u8 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as u8
    }
}

/// Every Sub-filtered byte in 144..=255 (a 9-bit literal) and random, so LZ77 finds almost nothing: the worst case.
fn worst(w: u32, h: u32, seed: u64) -> Vec<u8> {
    let mut r = Lcg(seed);
    let mut v = vec![0u8; (w * h * 4) as usize];
    for y in 0..h as usize {
        let row = y * w as usize * 4;
        for i in 0..w as usize * 4 {
            let d = 144 + (r.next() % 112);
            let prev = if i >= 4 { v[row + i - 4] } else { 0 };
            v[row + i] = prev.wrapping_add(d);
        }
    }
    v
}

fn noise(w: u32, h: u32, seed: u64) -> Vec<u8> {
    let mut r = Lcg(seed);
    (0..w * h * 4).map(|_| r.next()).collect()
}

#[test]
fn striaexportfit_png_bound_holds_on_adversarial_pictures() {
    for (w, h) in [(1u32, 1u32), (2, 2), (63, 7), (64, 48), (320, 240), (513, 129), (1280, 72)] {
        let bound = PngEncoder::encoded_bound(w, h, 4).unwrap();
        for (name, px) in [("worst", worst(w, h, 7)), ("noise", noise(w, h, 9)), ("flat", vec![7u8; (w * h * 4) as usize])] {
            let n = encode_rgba(w, h, &px).unwrap().len() as u64;
            assert!(n <= bound, "{w}x{h} {name}: {n} written > bound {bound}");
            println!("png_bound {w}x{h} {name}: written {n}, bound {bound}, {:.4} of it", n as f64 / bound as f64);
        }
    }
    assert_eq!(PngEncoder::encoded_bound(0, 5, 4), None);
}

/// The RGB writer (`PngEncoder::new`, the kernel's screenshot road) streamed as the kernel streams it: push a row, drain
/// every ready piece.
fn encode_rgb(w: u32, h: u32, rgb: &[u8]) -> usize {
    let mut e = PngEncoder::new(w, h).unwrap();
    let (mut n, mut piece) = (0usize, Vec::new());
    for r in rgb.chunks_exact(w as usize * 3) {
        e.push_row(r).unwrap();
        while e.ready() && !e.finished() && e.next_piece(&mut piece) {
            n += piece.len();
        }
    }
    e.finish().unwrap();
    while e.next_piece(&mut piece) {
        n += piece.len();
    }
    n
}

/// An RGB picture whose every Sub-filtered byte is a random 9-bit literal (filter distance 3).
fn worst_rgb(w: u32, h: u32, seed: u64) -> Vec<u8> {
    let mut r = Lcg(seed);
    let mut v = vec![0u8; (w * h * 3) as usize];
    for y in 0..h as usize {
        let row = y * w as usize * 3;
        for i in 0..w as usize * 3 {
            let d = 144 + (r.next() % 112);
            let prev = if i >= 3 { v[row + i - 3] } else { 0 };
            v[row + i] = prev.wrapping_add(d);
        }
    }
    v
}

/// The figure `encoded_len` gave before SR1478: the old stored writer's size.
fn old_stored(w: u32, h: u32) -> usize {
    let raw = (w as usize * 3 + 1) * h as usize;
    raw + raw.div_ceil(65535) * 5 + 6 + 57
}

/// PNG-ENCODED-LEN-BOUND (SR1478): `encoded_len` is THE bound of the RGB writer (`encoded_bound` at bpp 3); the worst
/// picture streamed as the kernel streams it exceeds the OLD figure (the go-red) and never the new one.
#[test]
fn pngencodedlenbound_rgb_writer_never_exceeds_it() {
    for (w, h) in [(1u32, 1u32), (2, 2), (63, 7), (320, 240), (2880, 40)] {
        let len = PngEncoder::encoded_len(w, h).unwrap();
        assert_eq!(len as u64, PngEncoder::encoded_bound(w, h, 3).unwrap(), "{w}x{h}: one rule");
        let n = encode_rgb(w, h, &worst_rgb(w, h, 11));
        assert!(n <= len, "{w}x{h}: written {n} > encoded_len {len}");
        if w * h >= 64 {
            assert!(n > old_stored(w, h), "{w}x{h}: the worst picture {n} exceeds the old figure {} (why SR1478)", old_stored(w, h));
        }
        println!("pngencodedlenbound {w}x{h}: written {n}, old figure {}, encoded_len {len}", old_stored(w, h));
    }
    assert_eq!(PngEncoder::encoded_len(0, 9), None);
}

/// The encoder's TooLarge edge reads the same bound at its own bpp (RGB and RGBA): the tallest one-pixel-wide picture
/// whose zlib bound fits 0x7FFF_FFFF is taken, one row more is refused, and `encoded_len` agrees with the RGB writer.
#[test]
fn pngencodedlenbound_too_large_edge() {
    for bpp in [3u64, 4] {
        let zlib = |h: u64| (9 * (bpp + 1) * h + 10).div_ceil(8) + 6;
        let mut h = (0x7FFF_FFFFu64 * 8 / (9 * (bpp + 1))) as u32;
        while zlib(h as u64 + 1) <= 0x7FFF_FFFF {
            h += 1;
        }
        while zlib(h as u64) > 0x7FFF_FFFF {
            h -= 1;
        }
        let new = |h: u32| if bpp == 3 { PngEncoder::new(1, h).map(|_| ()) } else { PngEncoder::new_rgba(1, h).map(|_| ()) };
        assert!(new(h).is_ok(), "bpp {bpp}: 1x{h} is taken");
        assert!(matches!(new(h + 1), Err(PngError::TooLarge)), "bpp {bpp}: 1x{} is refused", h + 1);
        if bpp == 3 {
            assert!(PngEncoder::encoded_len(1, h).is_some() && PngEncoder::encoded_len(1, h + 1).is_none(), "encoded_len's edge is the RGB writer's");
        }
        println!("pngencodedlenbound edge bpp {bpp}: 1x{h} taken, 1x{} TooLarge", h + 1);
    }
}

/// The old stored size is not an upper bound of SHOTZIP's output: the worst picture exceeds it (why the new fn exists).
#[test]
fn striaexportfit_png_stored_size_is_not_a_bound() {
    let (w, h) = (320u32, 240u32);
    let n = encode_rgba(w, h, &worst(w, h, 7)).unwrap().len();
    let stored_rgba = ((w as usize * 4 + 1) * h as usize).div_ceil(65535) * 5 + (w as usize * 4 + 1) * h as usize + 6 + 57;
    assert!(n > stored_rgba, "the worst picture {n} exceeds the stored size {stored_rgba}");
}
