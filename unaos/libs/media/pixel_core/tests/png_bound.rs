// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-FIT (LEDGER SR1459, C5): `PngEncoder::encoded_bound` is an upper bound of what the encoder itself writes,
//! on adversarial pictures (every Sub-filtered byte a 9-bit literal with no repeat, pure noise) as well as easy ones.

use pixel_core::png::encode::{PngEncoder, encode_rgba};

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

/// The old stored size is not an upper bound of SHOTZIP's output: the worst picture exceeds it (why the new fn exists).
#[test]
fn striaexportfit_png_stored_size_is_not_a_bound() {
    let (w, h) = (320u32, 240u32);
    let n = encode_rgba(w, h, &worst(w, h, 7)).unwrap().len();
    let stored_rgba = ((w as usize * 4 + 1) * h as usize).div_ceil(65535) * 5 + (w as usize * 4 + 1) * h as usize + 6 + 57;
    assert!(n > stored_rgba, "the worst picture {n} exceeds the stored size {stored_rgba}");
}
