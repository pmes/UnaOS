// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620, SR10623): a good picture too large for its viewer's memory is shown smaller. Each format's small
//! picture is held against a mean taken here of the full one: equal for every lossless format, and for a JPEG (whose inverse
//! DCT makes the smaller picture, and whose colour is upsampled at the smaller size) within [`JPEG_MEAN`] on average and
//! [`JPEG_WORST`] at worst, of 255.
#![allow(dead_code)]

#[path = "common/jpeg_synth.rs"]
mod jpeg_synth;
#[path = "sizes_kit/mod.rs"]
mod sizes_kit;
use jpeg_synth::{GREY, S420, S444, Spec, gradient, photo, write};
use pixel_core::{Budget, Error, Heap, Image, Limit, decode_reduced_within, show_on, still_on};
use sizes_kit::{live, peak_of, within};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const JPEG_MEAN: f64 = 1.0;
const JPEG_WORST: u8 = 44;
const MIB: usize = 1 << 20;
const FIXED: usize = 24 << 10;

/// The two kernels' figures with all their heap free (`kernel/src/allocator.rs`).
const X86: Heap = Heap { free: || 256 * MIB, keep: 64 << 20, cap: 128 << 20 };
const PI: Heap = Heap { free: || 48 * MIB, keep: 16 << 20, cap: 16 << 20 };
/// The windows the pictures are shown in.
const SCREEN: (u32, u32) = (1920, 1200);

/// The mean of each `k x k`, weighted by alpha, of the whole ones (or of all there is of a side shorter than `k`).
fn mean(i: &Image, k: usize) -> Vec<u8> {
    if k == 1 {
        return i.rgba.clone();
    }
    let (w, h) = (i.width as usize, i.height as usize);
    let mut out = Vec::new();
    for oy in 0..(h / k).max(1) {
        for ox in 0..(w / k).max(1) {
            let (mut c, mut a, mut n) = ([0u64; 3], 0u64, 0u64);
            for y in oy * k..((oy + 1) * k).min(h) {
                for x in ox * k..((ox + 1) * k).min(w) {
                    let p = &i.rgba[(y * w + x) * 4..][..4];
                    (0..3).for_each(|j| c[j] += p[j] as u64 * p[3] as u64);
                    a += p[3] as u64;
                    n += 1;
                }
            }
            out.extend(c.map(|c| if a == 0 { 0 } else { ((2 * c + a) / (2 * a)) as u8 }));
            out.push(((2 * a + n) / (2 * n)) as u8);
        }
    }
    out
}

/// The mean and the worst difference.
fn apart(a: &[u8], b: &[u8]) -> (f64, u8) {
    assert_eq!(a.len(), b.len());
    let d = || a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
    (d().map(|d| d as f64).sum::<f64>() / a.len() as f64, d().max().unwrap())
}

fn image_of(f: image::ImageFormat, w: u32, h: u32) -> Vec<u8> {
    let px: Vec<u8> = (0..w * h).flat_map(|i| {
        let (x, y) = ((i % w) as usize, (i / w) as usize);
        let c = |c| photo(c, x, y, w as usize, h as usize);
        [c(0), c(1), c(2), if (x / 9 + y / 7) % 3 == 0 { (x * 5 + y) as u8 } else { 255 }]
    }).collect();
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, px).unwrap()).write_to(&mut out, f).unwrap();
    out.into_inner()
}

#[test]
fn every_format_shows_the_mean_of_what_it_decodes() {
    use image::ImageFormat::*;
    let (w, h) = (331, 217);
    let jpeg = |s: &[(usize, usize)], p, r| write(&Spec { progressive: p, restart: r, quality: 92, ..Spec::new(w as usize, h as usize, s, photo) });
    let of = |f| image_of(f, w, h);
    let files = [
        ("png", of(Png)), ("gif", of(Gif)), ("bmp", of(Bmp)), ("qoi", of(Qoi)), ("webp", of(WebP)),
        ("jpeg", jpeg(S420, false, 0)), ("jpeg 4:4:4", jpeg(S444, false, 7)), ("jpeg grey", jpeg(GREY, false, 0)), ("jpeg progressive", jpeg(S420, true, 0)),
    ];
    for (name, b) in &files {
        let full = pixel_core::decode_first_frame_within(b, &Budget::for_host()).unwrap();
        for k in [1u32, 2, 3, 4, 5, 6, 7, 8, 11, 16, 24, 40, 217, 331] {
            let show = (w.div_ceil(k), h.div_ceil(k));
            let r = decode_reduced_within(b, show, &Budget::for_host()).unwrap();
            let k = r.denom as usize;
            assert_eq!((r.full, r.width.max(1) <= show.0, r.height <= show.1), ((w, h), true, true), "{name} 1/{k}");
            let (m, worst) = apart(&r.rgba(), &mean(&full, k));
            if name.starts_with("jpeg") && k > 1 {
                assert!(m <= JPEG_MEAN && worst <= JPEG_WORST, "{name} 1/{k}: {m:.2} on average, {worst} at worst");
            } else {
                assert_eq!(worst, 0, "{name} 1/{k}: {m:.2} on average");
            }
        }
    }
}

/// What `heap` shows of `b` on `show`, its picture against `full`'s mean; the file, the scale, the bytes held.
fn shows(b: &[u8], full: &Image, heap: Heap, at_most: u32) {
    let budget = still_on(heap);
    let (r, held) = peak_of(|| decode_reduced_within(b, SCREEN, &budget));
    let r = r.unwrap();
    eprintln!("{}x{} at 1/{} ({}x{}): held {held}, counted {}, work {}", r.full.0, r.full.1, r.denom, r.width, r.height, budget.most_held(), budget.spent());
    assert!(held as u64 <= heap.share() + FIXED as u64, "{held} bytes held");
    assert!(r.denom <= at_most, "1/{}", r.denom);
    let (m, worst) = apart(&r.rgba(), &mean(full, r.denom as usize));
    assert!(m <= JPEG_MEAN && worst <= JPEG_WORST, "{m:.2} on average, {worst} at worst");
}

/// A phone's photo, 24 megapixels: at 1/4 on a 1920 x 1200 screen, on both kernels.
#[test]
fn a_photo_of_24_megapixels_is_shown_on_both_kernels() {
    let make = || write(&Spec::new(6000, 4000, S420, photo));
    within("a_photo_of_24_megapixels_is_shown_on_both_kernels", 300, 700, make, |b| {
        assert_eq!(pixel_core::decode_within(b, &still_on(PI)).unwrap_err(), Error::OverBudget(Limit::Pixels), "whole");
        let full = pixel_core::decode_within(b, &pixel_core::Budget::for_host()).unwrap();
        shows(b, &full, X86, 4);
        shows(b, &full, PI, 4);
    });
}

/// The same, progressive, as a camera's tools write it: its coefficients are 72 MB, held on the x86 kernel; on the other the
/// four lowest of each block, and a bit for each of the rest.
#[test]
fn a_progressive_photo_of_24_megapixels_is_shown_on_both_kernels() {
    let make = || write(&Spec { progressive: true, refine: true, ..Spec::new(6000, 4000, S420, photo) });
    within("a_progressive_photo_of_24_megapixels_is_shown_on_both_kernels", 300, 700, make, |b| {
        let full = pixel_core::decode_within(b, &pixel_core::Budget::for_host()).unwrap();
        shows(b, &full, X86, 4);
        shows(b, &full, PI, 4);
    });
}

const W: usize = 12_000;
const H: usize = 9_000;
fn across(x: usize, c: usize) -> u8 {
    (x * (c + 1) * 7 / 600 % 128) as u8
}
fn down(y: usize, c: usize) -> u8 {
    [y / 90, 100 - y / 90, (y / 45).min(100)][c] as u8
}

/// 12,000 x 9,000, RGB of 16 bits, 648 MB of samples: the first row stored, each later one its difference from the row above,
/// six bytes and matches of them, in DEFLATE's fixed codes.
fn png_of_108_megapixels() -> Vec<u8> {
    let (mut z, mut acc, mut n) = (vec![0x78u8, 0x01], 0u64, 0u32);
    let mut bits = |z: &mut Vec<u8>, v: u32, len: u32| {
        acc |= (v as u64) << n;
        n += len;
        while n >= 8 {
            z.push(acc as u8);
            acc >>= 8;
            n -= 8;
        }
    };
    let (mut a, mut s) = (1u64, 0u64);
    let mut adler = |row: &[u8]| {
        for c in row.chunks(4096) {
            for &b in c {
                a += b as u64;
                s += a;
            }
            (a, s) = (a % 65521, s % 65521);
        }
        (s << 16 | a) as u32
    };
    let literal = |b: u8| if b < 144 { ((0x30 + b as u32).reverse_bits() >> 24, 8) } else { ((0x190 + (b as u32 - 144)).reverse_bits() >> 23, 9) };
    bits(&mut z, 0b011, 3); // the last block, fixed codes
    let mut row = vec![0u8; 1 + W * 6];
    for x in 0..W {
        (0..3).for_each(|c| row[1 + x * 6 + c * 2..][..2].fill(across(x, c) + down(0, c)));
    }
    for &b in &row {
        let (v, l) = literal(b);
        bits(&mut z, v, l);
    }
    let mut sum = adler(&row);
    for y in 1..H {
        row[0] = 2;
        let d: Vec<u8> = (0..6).map(|i| down(y, i / 2).wrapping_sub(down(y - 1, i / 2))).collect();
        row[1..].chunks_exact_mut(6).for_each(|p| p.copy_from_slice(&d));
        for &b in &row[..7] {
            let (v, l) = literal(b);
            bits(&mut z, v, l);
        }
        // 71,994 bytes more: 279 matches of 258 and four of 3, six back (distance code 4, one extra bit: 5 or 6).
        for (len, times) in [(258, 279), (3, 4)] {
            for _ in 0..times {
                if len == 258 { bits(&mut z, 0xC5u32.reverse_bits() >> 24, 8) } else { bits(&mut z, 1u32.reverse_bits() >> 25, 7) }
                bits(&mut z, 4u32.reverse_bits() >> 27, 5);
                bits(&mut z, 1, 1);
            }
        }
        sum = adler(&row);
    }
    bits(&mut z, 0, 7);
    bits(&mut z, 0, 7);
    z.extend(sum.to_be_bytes());
    let chunk = |kind: &[u8; 4], d: &[u8]| {
        let body = [&kind[..], d].concat();
        [&(d.len() as u32).to_be_bytes()[..], &body, &pixel_core::crc::crc32(&body).to_be_bytes()].concat()
    };
    let head = [&(W as u32).to_be_bytes()[..], &(H as u32).to_be_bytes(), &[16, 2, 0, 0, 0]].concat();
    [[0x89, b'P', b'N', b'G', 13, 10, 26, 10].to_vec(), chunk(b"IHDR", &head), chunk(b"IDAT", &z), chunk(b"IEND", &[])].concat()
}

/// It is over every decoder's own ceiling for a picture held whole, and is shown at 1/8 on 16 MiB.
#[test]
fn a_png_of_108_megapixels_is_shown_on_both_kernels() {
    within("a_png_of_108_megapixels_is_shown_on_both_kernels", 600, 300, png_of_108_megapixels, |b| {
        assert_eq!(pixel_core::decode_within(b, &pixel_core::Budget::for_host()).unwrap_err(), Error::TooLarge, "whole");
        for heap in [X86, PI] {
            let budget = show_on(heap);
            let (r, held) = peak_of(|| decode_reduced_within(b, SCREEN, &budget));
            let r = r.unwrap();
            eprintln!("file {} at 1/{}: held {held}, counted {}, work {}", b.len(), r.denom, budget.most_held(), budget.spent());
            assert_eq!((r.denom, r.width, r.height), (8, 1500, 1125));
            assert!(held as u64 <= heap.share() + FIXED as u64, "{held} bytes held");
            for (i, p) in r.rgba().chunks_exact(4).enumerate() {
                let (x, y) = (i % 1500 * 8, i / 1500 * 8);
                let at = |c| {
                    let s: u32 = (0..8).map(|j| across(x + j, c) as u32 + down(y + j, c) as u32).sum::<u32>() * 8;
                    ((s + 32) / 64) as u8
                };
                assert_eq!(p, [at(0), at(1), at(2), 255], "{x},{y}");
            }
        }
    });
}

/// A picture that cannot be shown even at its smallest is refused, and so is a broken one; neither takes more than it was given.
#[test]
fn what_cannot_be_shown_is_refused() {
    within("what_cannot_be_shown_is_refused", 120, 64, || write(&Spec { progressive: true, ..Spec::new(2000, 1500, S420, gradient) }), |b| {
        let small = Budget::of_bytes(64 << 10);
        let (r, held) = peak_of(|| decode_reduced_within(b, SCREEN, &small).map(|r| r.denom));
        assert_eq!(r, Err(Error::OverBudget(Limit::Bytes)));
        assert!(held <= (64 << 10) + FIXED, "{held}");
        let work = Budget::of_work(1 << 20);
        assert_eq!(decode_reduced_within(b, SCREEN, &work).map(|r| r.denom), Err(Error::OverBudget(Limit::Work)));
        assert!(work.spent() <= 1 << 20);
        assert!(decode_reduced_within(&b[..100], SCREEN, &Budget::for_host()).is_err());
    });
}

/// A lossy WebP of `w x h`: its coded bytes are `code`'s (the boolean decoder reads any), with a raw alpha plane under
/// `filter` when there is one.
fn lossy_webp(w: u32, h: u32, code: impl Fn(usize) -> u8, filter: Option<u8>) -> Vec<u8> {
    let blocks = (w.div_ceil(16) * h.div_ceil(16)) as usize;
    let (first, rest) = if blocks < 1000 { (blocks * 100, blocks * 900) } else { (1000 + blocks, 3 * blocks) };
    let mut vp8 = ((first as u32) << 5 | 1 << 4).to_le_bytes()[..3].to_vec();
    vp8.extend([0x9D, 0x01, 0x2A]);
    vp8.extend((w as u16).to_le_bytes());
    vp8.extend((h as u16).to_le_bytes());
    vp8.extend((0..first + rest).map(code));
    let chunk = |k: &[u8; 4], d: &[u8]| [&k[..], &(d.len() as u32).to_le_bytes(), d, &[0][..d.len() % 2]].concat();
    let mut body = b"WEBP".to_vec();
    if let Some(f) = filter {
        body.extend(chunk(b"VP8X", &[&[0x10, 0, 0, 0][..], &(w - 1).to_le_bytes()[..3], &(h - 1).to_le_bytes()[..3]].concat()));
        body.extend(chunk(b"ALPH", &[vec![f << 2], (0..w * h).map(|i| (i * i / 7 % 5 + (i % 97 / 90)) as u8).collect()].concat()));
    }
    body.extend(chunk(b"VP8 ", &vp8));
    chunk(b"RIFF", &body)
}

/// Made lossy WebPs: whole they are the bytes e72211508 decoded (the figures), and small the mean of the whole.
#[test]
fn a_lossy_webp_is_what_it_was_and_shows_its_mean() {
    let made = |seed: usize| move |i: usize| if i < 12 { 0 } else { (jpeg_synth::hash(i, seed, 3) >> 24) as u8 & 0x3F };
    let want: [u64; 6] = [0x45295217c661fdf1, 0xa1143e8bb978ac22, 0x2f8691fc949ffa1c, 0x10596d07478509c7, 0x9c5d31b1f38da754, 0x3bb2d7a39dba2d40];
    let mut got = [0u64; 6];
    for (i, g) in got.iter_mut().enumerate() {
        let b = lossy_webp(151 - i as u32, 97 + i as u32 * 3, made(i), (i > 1).then(|| i as u8 - 2));
        let full = pixel_core::decode_within(&b, &pixel_core::Budget::for_host()).unwrap();
        *g = full.rgba.iter().fold(0xcbf2_9ce4_8422_2325u64, |a, &x| (a ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
        for k in [2u32, 3, 5, 8, 33] {
            let r = decode_reduced_within(&b, (full.width.div_ceil(k), full.height.div_ceil(k)), &Budget::for_host()).unwrap();
            assert_eq!(apart(&r.rgba(), &mean(&full, r.denom as usize)).1, 0, "{i} 1/{k}");
        }
    }
    assert_eq!(got, want, "{got:#x?}");
}

/// C1: a good photo's size as a lossy WebP. It is shown where its planes fit, and is refused, never a stopped machine, where
/// they do not: vp8_core is given what the job has left (CODECSIZE-WEBP-BUDGET), and holds one frame of a still.
#[test]
fn a_large_lossy_webp_is_shown_or_refused() {
    within("a_large_lossy_webp_is_shown_or_refused", 120, 128, || lossy_webp(4000, 3000, |_| 0, None), |b| {
        let show = |heap| peak_of(|| decode_reduced_within(b, SCREEN, &show_on(heap)).map(|r| (r.denom, r.full)));
        let (r, held) = show(X86);
        assert_eq!(r, Ok((3, (4000, 3000))));
        assert!(held <= 128 * MIB, "{held}");
        let (r, held) = show(PI);
        assert_eq!(r, Err(Error::OverBudget(Limit::Bytes)));
        assert!(held <= FIXED, "{held}");
        let small = lossy_webp(1400, 1000, |_| 0, None);
        assert_eq!(decode_reduced_within(&small, SCREEN, &show_on(PI)).map(|r| r.denom), Ok(1));
        for (w, h) in [(3000, 2000), (3400, 2500)] {
            let b = lossy_webp(w, h, |_| 0, None);
            let (r, held) = peak_of(|| decode_reduced_within(&b, SCREEN, &show_on(PI)).map(|r| (r.denom, r.full)));
            assert!(matches!(r, Ok((_, full)) if full == (w, h)) && held <= 16 * MIB, "{w}x{h}: {r:?} {held}");
        }
    });
}

/// R2 of the review of 5ee63d501: a heap with 34 MiB free, of which 16 stay free, bears 12 MiB of planes and the small picture. It is
/// asked for the planes while they are made, and not for as many bytes again when they are there.
#[test]
fn planes_that_are_made_are_not_asked_for_twice() {
    static BEFORE: AtomicUsize = AtomicUsize::new(0);
    within("planes_that_are_made_are_not_asked_for_twice", 120, 128, || lossy_webp(3400, 2500, |_| 0, None), |b| {
        BEFORE.store(live(), Relaxed);
        let heap = Heap { free: || (34 * MIB).saturating_sub(live().saturating_sub(BEFORE.load(Relaxed))), keep: 16 << 20, cap: 16 << 20 };
        let r = decode_reduced_within(b, SCREEN, &show_on(heap)).map(|r| r.full);
        assert_eq!(r, Ok((3400, 2500)));
        // and a heap that cannot bear them is still asked
        let heap = Heap { free: || (27 * MIB).saturating_sub(live().saturating_sub(BEFORE.load(Relaxed))), ..heap };
        assert!(decode_reduced_within(b, SCREEN, &show_on(heap)).is_err());
    });
}

/// R13 of the review of fc202fdde: the same of a drawing. Its 12 MB are there when it is drawn, and are not asked for again.
#[cfg(feature = "svg")]
#[test]
fn a_drawing_that_is_made_is_not_asked_for_twice() {
    static BEFORE: AtomicUsize = AtomicUsize::new(0);
    let svg = || b"<svg xmlns='http://www.w3.org/2000/svg' width='2000' height='1500'><rect width='900' height='900' fill='red'/></svg>".to_vec();
    within("a_drawing_that_is_made_is_not_asked_for_twice", 120, 128, svg, |b| {
        BEFORE.store(live(), Relaxed);
        let heap = Heap { free: || (34 * MIB).saturating_sub(live().saturating_sub(BEFORE.load(Relaxed))), keep: 16 << 20, cap: 16 << 20 };
        let r = pixel_core::decode_first_frame_within(b, &still_on(heap)).map(|i| (i.width, i.height));
        assert_eq!(r, Ok((2000, 1500)));
        // and a heap that cannot bear it is still asked
        let heap = Heap { free: || (26 * MIB).saturating_sub(live().saturating_sub(BEFORE.load(Relaxed))), ..heap };
        assert!(pixel_core::decode_first_frame_within(b, &still_on(heap)).is_err());
    });
}
