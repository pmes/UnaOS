// SPDX-License-Identifier: LGPL-3.0-or-later
//! JPEG-DCT-SCALE (SR1489): the reduced IDCTs against the full decode, inside the crate (the planes are private).
//! The contract, as measured: on blocks the full decode does not clip, every reduced IDCT is within 1 of the box
//! average of islow's samples, and the 1x1 IS the block's mean (rounded half up, as every IJG descale). Where the full
//! decode clips (islow clamps each sample before an average, a reduced IDCT clamps after it: hard edges, noise),
//! (a) each component's scaled plane is within 7 (4x4), 3 (2x2), 2 (1x1) of the box average of its own full plane over
//! the writer's adversarial set (a mod-256 gradient's 255-step edge, 1-pixel checkers, noise), and (b) the scaled RGBA
//! is within 13 per channel, mean under 1, of the reference made the scaled way (each component's full plane averaged
//! over the output pixel's box, then the one conversion); photo-like pictures are within 3. (c) Against the
//! fancy-upsampled full decode it is measured and reported (tests/jpeg_scaled.rs).
extern crate std;

use std::vec::Vec;
use std::{format, println};

use super::super::{Want, convert, idct_islow, parse, plane as full_plane};
use super::*;
use crate::source::Feed;

#[allow(dead_code, unused_imports)]
mod synth {
    extern crate std;
    use std::vec;
    use std::vec::Vec;
    include!("../../tests/common/jpeg_synth.rs");
}
use synth::*;

const LIMITS: ScaleLimitsAlias = ScaleLimitsAlias { max_coef_bytes: 1 << 30, max_out_pixels: 1 << 26 };
type ScaleLimitsAlias = super::super::ScaleLimits;

/// The generated set: every content at every sampling, baseline and progressive, odd sizes.
fn set() -> Vec<(std::string::String, Vec<u8>)> {
    let mut v = Vec::new();
    for (cn, content) in [("photo", photo as Content), ("gradient", gradient), ("checker", checker), ("noise", noise)] {
        for (sn, smp) in [("420", S420), ("422", S422), ("440", S440), ("444", S444), ("grey", GREY)] {
            for prog in [false, true] {
                let s = Spec { progressive: prog, ..Spec::new(203, 157, smp, content) };
                v.push((format!("{cn}-{sn}-{}", if prog { "prog" } else { "base" }), write(&s)));
            }
        }
    }
    v
}

/// The box average of `p` (row stride `stride`) over `[x0, x1) x [y0, y1)`, rounded.
fn avg(p: &[u8], stride: usize, x0: usize, x1: usize, y0: usize, y1: usize) -> i32 {
    let (mut a, mut n) = (0u32, 0u32);
    for y in y0..y1 {
        for x in x0..x1 {
            a += p[y * stride + x] as u32;
            n += 1;
        }
    }
    ((a + n / 2) / n.max(1)) as i32
}

#[test]
fn jpegdctscale_reduced_idcts_on_random_blocks() {
    // Photo-like blocks (coefficients falling with frequency) through every IDCT: the reduced ones against the box
    // average of islow's 8x8 output, the 1x1 against the exact clamped mean.
    let mut s = 0x1234_5678u32;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        s
    };
    let q = [4u16; 64];
    let (mut m4, mut m2, mut m1, mut sum4, mut sum2, mut n) = (0i32, 0i32, 0i32, 0u64, 0u64, 0u64);
    for _ in 0..20_000 {
        let mut c = [0i16; 64];
        for i in 0..64 {
            let (r, col) = (i / 8, i % 8);
            let span = (120 / (1 + r + col)) as u32;
            c[i] = ((next() % (2 * span + 1)) as i32 - span as i32) as i16;
        }
        c[0] = ((next() % 200) as i32 - 100) as i16;
        let mut full = [0u8; 64];
        idct_islow(&c, &q, &mut full, 8);
        if full.iter().any(|&v| v == 0 || v == 255) {
            continue; // clipped: islow clamps each sample before the average, a reduced IDCT after it
        }
        let mut o4 = [0u8; 16];
        idct_4x4(&c, &q, &mut o4, 4);
        let mut o2 = [0u8; 4];
        idct_2x2(&c, &q, &mut o2, 2);
        let mut o1 = [0u8; 1];
        idct_1x1(&c, &q, &mut o1, 1);
        for y in 0..4 {
            for x in 0..4 {
                let d = (o4[y * 4 + x] as i32 - avg(&full, 8, 2 * x, 2 * x + 2, 2 * y, 2 * y + 2)).abs();
                m4 = m4.max(d);
                sum4 += d as u64;
            }
        }
        for y in 0..2 {
            for x in 0..2 {
                let d = (o2[y * 2 + x] as i32 - avg(&full, 8, 4 * x, 4 * x + 4, 4 * y, 4 * y + 4)).abs();
                m2 = m2.max(d);
                sum2 += d as u64;
            }
        }
        let exact = ((c[0] as f64 * q[0] as f64 / 8.0 + 0.5).floor() as i32 + 128).clamp(0, 255); // rounded half up, as every IJG descale
        assert_eq!(o1[0] as i32, exact, "the 1x1 is the block's mean");
        m1 = m1.max((o1[0] as i32 - avg(&full, 8, 0, 8, 0, 8)).abs());
        n += 1;
    }
    println!("MEASURE random blocks: 4x4 max {m4} mean {:.3}; 2x2 max {m2} mean {:.3}; 1x1 vs islow's box max {m1}", sum4 as f64 / (16 * n) as f64, sum2 as f64 / (4 * n) as f64);
    assert!(m4 <= 1 && m2 <= 1 && m1 <= 1, "unclipped blocks: 4x4 {m4} 2x2 {m2} 1x1 {m1}");
}

#[test]
fn jpegdctscale_contract_a_planes() {
    let host = crate::Budget::for_host();
    let mut worst = [0i32; 9];
    for (name, bytes) in set() {
        let full = parse(&mut Feed::new(&&bytes[..], &host).unwrap(), Want::Full, &host).unwrap();
        for s in [2u32, 4, 8] {
            let sc = parse(&mut Feed::new(&&bytes[..], &host).unwrap(), Want::Scaled { at_least: (1, 1), limits: LIMITS }, &host).map(|mut p| {
                // at_least (1, 1) always picks 1/8: re-parse at the scale this loop names.
                if s != 8 {
                    let w = full.frame.width as u32;
                    p = parse(&mut Feed::new(&&bytes[..], &host).unwrap(), Want::Scaled { at_least: (w.div_ceil(s), (full.frame.height as u32).div_ceil(s)), limits: LIMITS }, &host).unwrap();
                }
                p
            });
            let sc = sc.unwrap();
            assert_eq!(sc.frame.scale as u32, s, "{name}");
            for (ci, (cf, cs)) in full.frame.comps.iter().zip(&sc.frame.comps).enumerate() {
                let q = &full.qt[cf.tq];
                let fp = full_plane(cf, q, &host).unwrap();
                let sp = plane(cs, q, &host).unwrap();
                let (k, (kx, ky), fs, ss) = (cs.k, cs.kxy, cf.pbw * 8, cs.pbw * cs.kxy.0);
                let (rx, ry) = (8 / kx, 8 / ky);
                let mut mx = 0;
                for y in 0..cs.bh * ky {
                    for x in 0..cs.bw * kx {
                        let (x1, y1) = ((x * rx + rx).min(cf.cw), (y * ry + ry).min(cf.ch));
                        let d = (sp[y * ss + x] as i32 - avg(&fp, fs, x * rx, x1.max(x * rx + 1), y * ry, y1.max(y * ry + 1))).abs();
                        mx = std::cmp::max(mx, d);
                    }
                }
                let bound = match k { 4 => 7, 2 => 3, _ => 2 };
                assert!(mx <= bound, "{name} 1/{s} comp {ci} k {k}: plane max {mx} over {bound}");
                let slot = match k { 4 => 0, 2 => 1, 1 => 2, _ => 3 } + if ci == 0 { 0 } else { 4 };
                let _ = (kx, ky);
                if slot < 9 {
                    worst[slot] = worst[slot].max(mx);
                }
            }
        }
    }
    println!("MEASURE contract (a), worst plane difference: luma 4x4 {} 2x2 {} 1x1 {}; chroma 4x4 {} 2x2 {} 1x1 {}", worst[0], worst[1], worst[2], worst[4], worst[5], worst[6]);
}

#[test]
fn jpegdctscale_contract_b_rgba() {
    let host = crate::Budget::for_host();
    for (name, bytes) in set() {
        let full = parse(&mut Feed::new(&&bytes[..], &host).unwrap(), Want::Full, &host).unwrap();
        let f = &full.frame;
        let fps: Vec<Vec<u8>> = f.comps.iter().map(|c| full_plane(c, &full.qt[c.tq], &host).unwrap()).collect();
        let (mut mx, mut sum, mut n) = (0i32, 0u64, 0u64);
        for s in [2usize, 4, 8] {
            let at = ((f.width.div_ceil(s)) as u32, (f.height.div_ceil(s)) as u32);
            let got = super::super::decode_scaled(&bytes, at, LIMITS).unwrap();
            assert_eq!(got.denom as usize, s);
            let (w, h) = (f.width.div_ceil(s), f.height.div_ceil(s));
            // The reference: each component's full plane averaged over the samples the output pixel's box covers.
            let planes: Vec<Vec<u8>> = f
                .comps
                .iter()
                .zip(&fps)
                .map(|(c, p)| {
                    let stride = c.pbw * 8;
                    let mut o = Vec::with_capacity(w * h);
                    for y in 0..h {
                        let y0 = (y * s * c.v / f.vmax).min(c.ch - 1);
                        let y1 = ((y + 1) * s * c.v).div_ceil(f.vmax).clamp(y0 + 1, c.ch);
                        for x in 0..w {
                            let x0 = (x * s * c.h / f.hmax).min(c.cw - 1);
                            let x1 = ((x + 1) * s * c.h).div_ceil(f.hmax).clamp(x0 + 1, c.cw);
                            o.push(avg(p, stride, x0, x1, y0, y1) as u8);
                        }
                    }
                    o
                })
                .collect();
            let reference = convert(f, &planes, w, h, full.adobe, full.jfif).unwrap();
            for (a, b) in got.image.rgba.iter().zip(&reference.rgba) {
                let d = (*a as i32 - *b as i32).abs();
                mx = mx.max(d);
                sum += d as u64;
                n += 1;
            }
        }
        let mean = sum as f64 / n as f64;
        println!("MEASURE contract (b) {name}: max {mx} mean {mean:.3}");
        assert!(mx <= 13 && mean < 1.0, "{name}: RGBA max {mx} mean {mean:.3}");
    }
}

#[test]
fn jpegdctscale_compact_store_is_the_full_store() {
    let host = crate::Budget::for_host();
    for (name, bytes) in set().into_iter().filter(|n| n.0.ends_with("base")) {
        let full = parse(&mut Feed::new(&&bytes[..], &host).unwrap(), Want::Full, &host).unwrap();
        for at in [(1u32, 1u32), (60, 40), (110, 80)] {
            let sc = parse(&mut Feed::new(&&bytes[..], &host).unwrap(), Want::Scaled { at_least: at, limits: LIMITS }, &host).unwrap();
            for (cf, cs) in full.frame.comps.iter().zip(&sc.frame.comps) {
                if cs.keep.is_empty() {
                    assert_eq!(cf.coefs, cs.coefs, "{name}");
                    continue;
                }
                let per = cs.keep.len();
                for b in 0..cf.pbw * cf.pbh {
                    for (j, &k) in cs.keep.iter().enumerate() {
                        assert_eq!(cs.coefs[b * per + j], cf.coefs[b * 64 + k as usize], "{name} block {b} index {k}");
                    }
                }
            }
        }
    }
}

#[test]
fn jpegdctscale_progressive_is_baseline_scaled() {
    for content in [photo as Content, checker, noise] {
        for smp in [S420, S422, S444, GREY] {
            let base = write(&Spec::new(203, 157, smp, content));
            let prog = write(&Spec { progressive: true, ..Spec::new(203, 157, smp, content) });
            for at in [(1u32, 1u32), (60, 40), (110, 80)] {
                let a = super::super::decode_scaled(&base, at, LIMITS).unwrap();
                let b = super::super::decode_scaled(&prog, at, LIMITS).unwrap();
                assert_eq!(a, b, "the same coefficients give the same picture at {at:?}");
            }
        }
    }
}
