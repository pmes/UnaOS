// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-DC-ONLY (LEDGER SR1646): `decode_draft`, the thumbnail's own decode. It is `decode_scaled` byte for byte wherever it
//! leaves nothing out; where it does, the size and the facts are `decode_scaled`'s and the picture is near. The
//! many-code step both use is held by `jpegdctscale_*` and `jpegsame_*` (every picture and refusal as before it). JPEGs
//! are written here.

#[path = "common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use jpeg_synth::*;
use pixel_core::Error;
use pixel_core::jpeg::{ScaleLimits, decode_draft, decode_scaled};

const LIMITS: ScaleLimits = ScaleLimits { max_coef_bytes: 96 << 20, max_out_pixels: 1 << 22 };
const BOX: (u32, u32) = (40, 30);

fn both(s: &Spec, at_least: (u32, u32)) -> (Vec<u8>, Vec<u8>) {
    let j = write(s);
    let (a, b) = (decode_scaled(&j, at_least, LIMITS).unwrap(), decode_draft(&j, at_least, LIMITS).unwrap());
    assert_eq!((a.denom, a.image.width, a.image.height, a.image.orientation), (b.denom, b.image.width, b.image.height, b.image.orientation));
    (a.image.rgba, b.image.rgba)
}

/// Nothing is left out of a baseline file whose colour the box needs at 1/8, of any file made at 1/4 or 1/2, or of one
/// decoded whole.
#[test]
fn thumbdconly_same_bytes_where_nothing_is_left_out() {
    for (content, restart) in [(photo as Content, 0), (noise, 7)] {
        for (sampling, w, h, at) in [(S444, 330, 250, BOX), (GREY, 331, 249, BOX), (S420, 400, 300, BOX), (S420, 330, 250, (60, 45)), (S422, 330, 250, (100, 75)), (S420, 64, 48, BOX)] {
            for progressive in [false, true] {
                if progressive && (sampling == S444 || sampling == GREY) {
                    continue; // the next test's
                }
                let s = Spec { progressive, restart, orientation: Some(6), ..Spec::new(w, h, sampling, content) };
                let (a, b) = both(&s, at);
                assert!(a == b, "{sampling:?} {w}x{h} for {at:?}, progressive {progressive}");
            }
        }
    }
}

/// A progressive file that needs no AC keeps one number a block: the same picture but for its cut last row and column,
/// within a limit the exact road is refused at; cut short, it is refused as the exact road refuses it.
#[test]
fn thumbdconly_progressive_steps_over_its_ac_scans() {
    for sampling in [S444, GREY] {
        let (w, h) = (643, 485);
        for content in [photo as Content, noise] {
            let (a, b) = both(&Spec { progressive: true, ..Spec::new(w, h, sampling, content) }, BOX);
            let row = w.div_ceil(8) * 4;
            for y in 0..h / 8 {
                assert!(a[y * row..(y + 1) * row - 4] == b[y * row..(y + 1) * row - 4], "row {y}");
            }
        }
    }
    let j = write(&Spec { progressive: true, ..Spec::new(640, 480, S420, photo) });
    let small = ScaleLimits { max_coef_bytes: 20_000, ..LIMITS };
    assert_eq!(decode_scaled(&j, BOX, small).err(), Some(Error::TooLarge));
    assert!(decode_draft(&j, BOX, small).is_ok(), "7,200 blocks, 2 bytes each");
    for n in [j.len() * 3 / 5, j.len() * 4 / 5, j.len() - 40] {
        assert_eq!((decode_scaled(&j[..n], BOX, LIMITS).err(), decode_draft(&j[..n], BOX, LIMITS).err()), (Some(Error::Truncated), Some(Error::Truncated)), "cut at {n}");
    }
}

/// Where the colour is made at 1/16: the picture is within a stated distance, its light much nearer (the luminance plane is
/// the same; what moves is a saturated colour clamped into RGB).
#[test]
fn thumbdconly_colour_at_a_sixteenth() {
    let luma = |p: &[u8]| (299 * p[0] as i32 + 587 * p[1] as i32 + 114 * p[2] as i32) / 1000;
    for (progressive, sampling) in [(false, S420), (true, S420), (false, S422), (false, S440)] {
        let (a, b) = both(&Spec { progressive, ..Spec::new(1280, 960, sampling, photo) }, BOX);
        assert!(a != b, "{sampling:?}: something was left out");
        let light = a.chunks(4).zip(b.chunks(4)).map(|(p, q)| (luma(p) - luma(q)).abs()).max().unwrap();
        let sum: u64 = a.iter().zip(&b).map(|(p, q)| (p.abs_diff(*q) as u64).pow(2)).sum();
        let db = 10.0 * (65025.0 * a.len() as f64 / sum as f64).log10();
        println!("MEASURE draft {sampling:?} progressive {progressive}: at 1/8 {db:.1} dB, light moves {light} at most");
        assert!(db > 36.0 && light <= 10, "{db:.1} dB, light {light}");
    }
}
