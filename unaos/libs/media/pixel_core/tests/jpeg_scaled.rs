// SPDX-License-Identifier: LGPL-3.0-or-later
//! JPEG-DCT-SCALE (LEDGER SR1489). FIRST, before any change to the decoder: the FULL decode pinned by digest over every
//! JPEG in the tree and a generated set (baseline and progressive; 4:2:0, 4:2:2, 4:4:0, 4:4:4, grey, Adobe CMYK and
//! YCCK; restart intervals; an EXIF orientation; odd, tiny and one-pixel sizes), so the scaled entry that follows can
//! be shown to leave the full decode's every byte as it was. The generated files are this test's own (common/
//! jpeg_synth.rs: no fetched files), checked against the `image` crate's decoder as a second opinion.

mod common;
#[path = "common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use jpeg_synth::*;

/// FNV-1a 64 over what the full decode reports: size, orientation, the RGBA, the ICC and text facts.
fn digest(img: &pixel_core::Image) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |b: &[u8]| {
        for &x in b {
            h ^= x as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    eat(&img.width.to_le_bytes());
    eat(&img.height.to_le_bytes());
    eat(&[img.orientation]);
    eat(&img.rgba);
    eat(&(img.icc.as_ref().map_or(0, |i| i.len()) as u64).to_le_bytes());
    eat(&(img.text.len() as u64).to_le_bytes());
    h
}

/// Every generated case, by name.
pub fn cases() -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    let mut add = |name: &str, s: Spec| v.push((name.to_string(), write(&s)));
    for (tag, smp) in [("420", S420), ("422", S422), ("440", S440), ("444", S444), ("grey", GREY)] {
        add(&format!("photo-{tag}-101x77"), Spec::new(101, 77, smp, photo));
        add(&format!("photo-{tag}-640x480"), Spec::new(640, 480, smp, photo));
        add(&format!("prog-{tag}-333x221"), Spec { progressive: true, ..Spec::new(333, 221, smp, photo) });
    }
    add("rst-420-250x190", Spec { restart: 3, ..Spec::new(250, 190, S420, photo) });
    add("rst-prog-420-250x190", Spec { restart: 2, progressive: true, ..Spec::new(250, 190, S420, photo) });
    add("cmyk-adobe0-120x90", Spec { adobe: Some(0), ..Spec::new(120, 90, CMYK, photo) });
    add("ycck-adobe2-120x90", Spec { adobe: Some(2), ..Spec::new(120, 90, CMYK, photo) });
    add("orient6-420-160x120", Spec { orientation: Some(6), ..Spec::new(160, 120, S420, photo) });
    add("checker-420-64x64", Spec::new(64, 64, S420, checker));
    add("checker-444-63x65", Spec::new(63, 65, S444, checker));
    add("noise-444-99x101", Spec::new(99, 101, S444, noise));
    add("gradient-420-1001x3", Spec::new(1001, 3, S420, gradient));
    add("gradient-422-3x1001", Spec::new(3, 1001, S422, gradient));
    add("one-pixel-420", Spec::new(1, 1, S420, photo));
    add("one-pixel-grey", Spec::new(1, 1, GREY, photo));
    add("8x8-420", Spec::new(8, 8, S420, photo));
    add("17x9-422", Spec::new(17, 9, S422, photo));
    add("dconly-420-2000x1500", Spec { dc_only: true, ..Spec::new(2000, 1500, S420, photo) });
    v
}

/// The JPEGs in the tree.
fn in_tree() -> Vec<(String, Vec<u8>)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    ["tools/eyes/suites/facet/fixtures/photo-o5.jpg", "tools/eyes/suites/facet/fixtures/photo-o6.jpg", "unaos/libs/media/raw_core/src/synth_preview.jpg", "libs/lux/tests/fixtures/tiny_red.jpg"]
        .iter()
        .map(|p| (p.to_string(), std::fs::read(root.join(p)).unwrap()))
        .collect()
}

/// The full decode's digests, recorded at 7fa9d676a BEFORE the parse split (JPEG_PIN_RECORD=1 prints them).
const PINNED: &[(&str, u64)] = &[
    ("photo-420-101x77", 0x8bc7d3cef467a91f),
    ("photo-420-640x480", 0xa23c32a607ad21e7),
    ("prog-420-333x221", 0x7f844aa8aecb707c),
    ("photo-422-101x77", 0x1aea5c220ea54108),
    ("photo-422-640x480", 0x8c981ea68a91f38d),
    ("prog-422-333x221", 0xe96720d443a6330c),
    ("photo-440-101x77", 0x73280bff20a75fe1),
    ("photo-440-640x480", 0x290f297579b176b8),
    ("prog-440-333x221", 0xff9a39662a050650),
    ("photo-444-101x77", 0x56d67deedcec4a93),
    ("photo-444-640x480", 0x20a26730d94a0163),
    ("prog-444-333x221", 0xec16fdbd2a3e2fac),
    ("photo-grey-101x77", 0x1d5c05a868753755),
    ("photo-grey-640x480", 0xc7215b5a97e651f3),
    ("prog-grey-333x221", 0x4a848a32edec81e3),
    ("rst-420-250x190", 0x2f92ea2ca6f23920),
    ("rst-prog-420-250x190", 0x2f92ea2ca6f23920),
    ("cmyk-adobe0-120x90", 0x75ec70477b7294fb),
    ("ycck-adobe2-120x90", 0x1ee62deddd06baed),
    ("orient6-420-160x120", 0xc420c109247c968f),
    ("checker-420-64x64", 0xe3fdb5920fd7318c),
    ("checker-444-63x65", 0x3780c721feae5d24),
    ("noise-444-99x101", 0x4e4ad4658f3b38c7),
    ("gradient-420-1001x3", 0xd7b952737a3f3a45),
    ("gradient-422-3x1001", 0x4fa3b84c41b9c55b),
    ("one-pixel-420", 0xaddd24082b75952d),
    ("one-pixel-grey", 0x3b46fd4d52b96d14),
    ("8x8-420", 0x02ff2a3380895715),
    ("17x9-422", 0x8721a27fd7418806),
    ("dconly-420-2000x1500", 0x199db6b9a5605caf),
    ("tools/eyes/suites/facet/fixtures/photo-o5.jpg", 0x6df9966ea11de3d5),
    ("tools/eyes/suites/facet/fixtures/photo-o6.jpg", 0xf412b8c1d6fcb768),
    ("unaos/libs/media/raw_core/src/synth_preview.jpg", 0x209ffd8fbca5500c),
    ("libs/lux/tests/fixtures/tiny_red.jpg", 0x209ffd8fbca5500c),
];

#[test]
fn jpegdctscale_full_decode_pinned_before_any_change() {
    let record = std::env::var_os("JPEG_PIN_RECORD").is_some();
    let mut n = 0;
    for (name, bytes) in cases().into_iter().chain(in_tree()) {
        let img = pixel_core::decode_within(&bytes, &pixel_core::Budget::for_host()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let d = digest(&img);
        if record {
            println!("    (\"{name}\", 0x{d:016x}),");
            continue;
        }
        let want = PINNED.iter().find(|p| p.0 == name).unwrap_or_else(|| panic!("{name} not pinned")).1;
        assert_eq!(d, want, "{name}: the full decode moved");
        n += 1;
    }
    if !record {
        assert_eq!(n, PINNED.len());
    }
}

#[test]
fn jpegdctscale_the_writer_is_a_real_jpeg() {
    // A second opinion (the image crate's decoder: a different IDCT and upsampler): the bar is PSNR.
    for (name, bytes) in cases() {
        if name.starts_with("cmyk") || name.starts_with("ycck") {
            continue; // CMYK conventions differ between decoders (no ICC either side).
        }
        let img = pixel_core::decode_within(&bytes, &pixel_core::Budget::for_host()).unwrap();
        let Some((w, h, want)) = common::reference(&bytes) else { panic!("{name}: the image crate refused it") };
        assert_eq!((img.width, img.height), (w, h), "{name}");
        let p = common::psnr_rgb(&img.rgba, &want);
        assert!(p >= 30.0, "{name}: PSNR {p:.2} dB vs the image crate");
    }
}

/// C1: the full decode's TIME on files the bench names (JPEG_TIME_FILES, colon-separated): the median of 7.
#[test]
#[ignore]
fn jpegdctscale_full_decode_time() {
    let files = std::env::var("JPEG_TIME_FILES").unwrap();
    for f in files.split(':') {
        let b = std::fs::read(f).unwrap();
        let mut t: Vec<std::time::Duration> = (0..7)
            .map(|_| {
                let s = std::time::Instant::now();
                let img = pixel_core::decode_within(&b, &pixel_core::Budget::for_host()).unwrap();
                std::hint::black_box(&img);
                s.elapsed()
            })
            .collect();
        t.sort();
        println!("TIME {} {} B: median {:?} (min {:?}, max {:?})", f.rsplit('/').next().unwrap(), b.len(), t[3], t[0], t[6]);
        let mut t: Vec<std::time::Duration> = (0..7)
            .map(|_| {
                let s = std::time::Instant::now();
                let img = pixel_core::jpeg::decode_scaled(&b, (160, 106), pixel_core::jpeg::ScaleLimits { max_coef_bytes: 1 << 32, max_out_pixels: 1 << 26 }).unwrap();
                std::hint::black_box(&img);
                s.elapsed()
            })
            .collect();
        t.sort();
        println!("SCALED-TIME {} at least 160x106: median {:?} (min {:?}, max {:?})", f.rsplit('/').next().unwrap(), t[3], t[0], t[6]);
    }
}

// ---- the scaled entry (JPEG-DCT-SCALE SR1489, 2 of 2) ----

use pixel_core::jpeg::{ScaleLimits, decode_scaled, scale_for};

const ROOMY: ScaleLimits = ScaleLimits { max_coef_bytes: 1 << 34, max_out_pixels: 1 << 26 };

/// The box average of the full decode's RGBA over the output pixel's box (real pixels only), rounded.
fn box_of(full: &pixel_core::Image, s: usize) -> Vec<u8> {
    let (w, h) = (full.width as usize, full.height as usize);
    let (ow, oh) = (w.div_ceil(s), h.div_ceil(s));
    let mut o = vec![0u8; ow * oh * 4];
    for y in 0..oh {
        for x in 0..ow {
            let mut a = [0u32; 4];
            let mut n = 0;
            for yy in y * s..((y + 1) * s).min(h) {
                for xx in x * s..((x + 1) * s).min(w) {
                    for c in 0..4 {
                        a[c] += full.rgba[(yy * w + xx) * 4 + c] as u32;
                    }
                    n += 1;
                }
            }
            for c in 0..4 {
                o[(y * ow + x) * 4 + c] = ((a[c] + n / 2) / n) as u8;
            }
        }
    }
    o
}

#[test]
fn jpegdctscale_scale_choice_never_less_than_asked() {
    // C4, closed form over a grid: the result covers `at_least` in both axes, or is 1/1; and it is the LARGEST such.
    let sizes: Vec<u32> = (1..=40).chain([63, 64, 65, 127, 128, 129, 203, 1001, 4000, 6000, 65535]).collect();
    for &w in &sizes {
        for &h in &sizes {
            for at in [(0, 0), (1, 1), (w, h), (w / 2, h / 2), (w / 3 + 1, h / 5 + 1), (160, 120), (17, 9), (9, 17), (w + 1, 1)] {
                let s = scale_for(w, h, at);
                assert!([1, 2, 4, 8].contains(&s));
                let covers = |s: u32| w.div_ceil(s) >= at.0 && h.div_ceil(s) >= at.1;
                assert!(s == 1 || covers(s), "{w}x{h} at {at:?}: 1/{s} does not cover");
                if s < 8 {
                    assert!(!covers(s * 2), "{w}x{h} at {at:?}: 1/{} would cover too", s * 2);
                }
            }
        }
    }
}

#[test]
fn jpegdctscale_sizes_and_cropped_edges() {
    // The output is ceil(w/s) x ceil(h/s); the last partial block's pixels are the box average of the full decode's
    // real pixels exactly (grey: no conversion between them), at every scale and odd size.
    for (w, h) in [(1usize, 1usize), (7, 3), (9, 17), (17, 9), (101, 77), (203, 157), (64, 64), (65, 63)] {
        for content in [photo as Content, checker, gradient, noise] {
            let bytes = write(&Spec::new(w, h, GREY, content));
            let full = pixel_core::decode_within(&bytes, &pixel_core::Budget::for_host()).unwrap();
            for s in [2usize, 4, 8] {
                let at = (w.div_ceil(s) as u32, h.div_ceil(s) as u32);
                let got = decode_scaled(&bytes, at, ROOMY).unwrap();
                let s = got.denom as usize;
                assert_eq!(s as u32, scale_for(w as u32, h as u32, at), "{w}x{h}");
                let (ow, oh) = (w.div_ceil(s), h.div_ceil(s));
                assert_eq!((got.image.width as usize, got.image.height as usize), (ow, oh), "{w}x{h} 1/{s}");
                let want = box_of(&full, s);
                let px = |b: &[u8], x: usize, y: usize| b[(y * ow + x) * 4];
                // The edge blocks: the last block column and row of the plane.
                let (ex, ey) = (w % 8 != 0, h % 8 != 0);
                for y in 0..oh {
                    for x in 0..ow {
                        let in_last_col = ex && x * s >= (w / 8) * 8;
                        let in_last_row = ey && y * s >= (h / 8) * 8;
                        if in_last_col || in_last_row {
                            assert_eq!(px(&got.image.rgba, x, y), px(&want, x, y), "{w}x{h} 1/{s} edge pixel ({x}, {y})");
                        }
                    }
                }
            }
        }
    }
}

/// `bytes` with an APP2 ICC profile and a COM `key NUL value` inserted after SOI.
fn with_meta(bytes: &[u8]) -> Vec<u8> {
    let mut o = bytes[..2].to_vec();
    let mut icc = b"ICC_PROFILE\0\x01\x01".to_vec();
    icc.extend_from_slice(&[7u8; 132]);
    o.extend_from_slice(&[0xFF, 0xE2]);
    o.extend_from_slice(&((icc.len() + 2) as u16).to_be_bytes());
    o.extend_from_slice(&icc);
    let com = b"Title\0A walk by the sea";
    o.extend_from_slice(&[0xFF, 0xFE]);
    o.extend_from_slice(&((com.len() + 2) as u16).to_be_bytes());
    o.extend_from_slice(com);
    o.extend_from_slice(&bytes[2..]);
    o
}

#[test]
fn jpegdctscale_carries_the_same_facts() {
    // C3: the same orientation (every EXIF value), ICC and text as the full decode.
    for o in 1..=8u8 {
        for smp in [S420, S444] {
            let bytes = with_meta(&write(&Spec { orientation: Some(o), ..Spec::new(160, 120, smp, photo) }));
            let full = pixel_core::decode_within(&bytes, &pixel_core::Budget::for_host()).unwrap();
            let sc = decode_scaled(&bytes, (20, 15), ROOMY).unwrap();
            assert_eq!(sc.denom, 8);
            assert_eq!(full.orientation, o);
            assert_eq!((sc.image.orientation, &sc.image.icc, &sc.image.text), (full.orientation, &full.icc, &full.text), "orientation {o}");
            assert!(full.icc.is_some() && !full.text.is_empty());
        }
    }
    for (name, bytes) in in_tree() {
        let full = pixel_core::decode_within(&bytes, &pixel_core::Budget::for_host()).unwrap();
        let sc = decode_scaled(&bytes, (1, 1), ROOMY).unwrap();
        assert_eq!((sc.image.orientation, &sc.image.icc, &sc.image.text), (full.orientation, &full.icc, &full.text), "{name}");
    }
}

#[test]
fn jpegdctscale_at_one_is_the_full_decode() {
    for (name, bytes) in cases().into_iter().chain(in_tree()) {
        let full = pixel_core::decode_within(&bytes, &pixel_core::Budget::for_host()).unwrap();
        let at = (full.width, full.height);
        if scale_for(full.width, full.height, at) != 1 {
            continue; // a picture of under 8 pixels a side is covered by 1/8 already
        }
        let sc = decode_scaled(&bytes, at, ROOMY).unwrap();
        assert_eq!(sc.denom, 1, "{name}");
        assert_eq!(sc.image, full, "{name}: 1/1 is the full decode, byte for byte");
    }
}

#[test]
fn jpegdctscale_hostile_same_refusals() {
    // The scaled entry runs the SAME parse: every truncation, every corrupted field and every flipped byte gets the
    // same answer from both entries (an error by the same name, or both a picture).
    let good = write(&Spec::new(203, 157, S420, photo));
    let prog = write(&Spec { progressive: true, ..Spec::new(203, 157, S420, photo) });
    let same = |b: &[u8], what: &str| {
        let full = pixel_core::decode_jpeg_within(b, &pixel_core::Budget::for_host()).map(|_| ());
        let sc = decode_scaled(b, (25, 19), ROOMY).map(|_| ());
        assert_eq!(full, sc, "{what}");
    };
    for src in [&good, &prog] {
        for n in (0..src.len()).step_by(37) {
            same(&src[..n], &format!("truncated at {n}"));
        }
        let mut s = 0x2545_f491u32;
        for _ in 0..300 {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            let mut b = src.clone();
            let at = 2 + (s as usize % (b.len() - 2));
            b[at] ^= (s >> 24) as u8 | 1;
            same(&b, &format!("byte {at} flipped"));
        }
    }
    let at_marker = |m: u8| good.windows(2).position(|w| w == [0xFF, m]).unwrap();
    let sof = at_marker(0xC0);
    let dqt = at_marker(0xDB);
    let dht = at_marker(0xC4);
    let mut cases: Vec<(&str, Vec<u8>)> = Vec::new();
    let mut b = good.clone();
    b[sof + 4] = 12;
    cases.push(("12-bit", b));
    for (name, m) in [("lossless", 0xC3u8), ("arithmetic", 0xC9), ("hierarchical", 0xC5)] {
        let mut b = good.clone();
        b[sof + 1] = m;
        cases.push((name, b));
    }
    let mut b = good.clone();
    b[dqt + 4] = 0x05;
    cases.push(("DQT id", b));
    let mut b = good.clone();
    b[dht + 4] = 0x25;
    cases.push(("DHT class", b));
    let mut b = good.clone();
    b[sof + 5] = 0;
    b[sof + 6] = 0;
    cases.push(("zero height", b));
    let mut b = good.clone();
    b[sof + 5..sof + 9].copy_from_slice(&[0xEA, 0x60, 0xEA, 0x60]);
    cases.push(("60000 x 60000 lie", b));
    for (name, b) in &cases {
        let full = pixel_core::decode_jpeg_within(b, &pixel_core::Budget::for_host()).map(|_| ());
        let sc = decode_scaled(b, (1, 1), ScaleLimits { max_coef_bytes: 96 << 20, max_out_pixels: 1 << 25 }).map(|_| ());
        assert!(full.is_err() && sc.is_err(), "{name}: {full:?} / {sc:?}");
        if *name != "60000 x 60000 lie" {
            assert_eq!(full, sc, "{name}");
        } else {
            assert_eq!(sc, Err(pixel_core::Error::TooLarge), "the lie is refused by the scaled caps before allocating");
        }
    }
}

#[test]
fn jpegdctscale_limits_refuse_before_allocating() {
    let b = write(&Spec { progressive: true, ..Spec::new(640, 480, S444, photo) });
    // Progressive keeps every coefficient: 640 x 480 x 3 x 2 bytes.
    let need = 640u64 * 480 * 3 * 2;
    assert_eq!(decode_scaled(&b, (1, 1), ScaleLimits { max_coef_bytes: need - 1, max_out_pixels: 1 << 25 }).map(|_| ()), Err(pixel_core::Error::TooLarge));
    assert!(decode_scaled(&b, (1, 1), ScaleLimits { max_coef_bytes: need, max_out_pixels: 1 << 25 }).is_ok());
    // A baseline file at 1/8 keeps one coefficient a block, and its edge blocks whole.
    let b = write(&Spec::new(640, 480, S444, photo));
    let small = (640 * 480 / 64) as u64 * 3 * 2;
    let r = decode_scaled(&b, (1, 1), ScaleLimits { max_coef_bytes: small + 4096, max_out_pixels: 1 << 25 }).map(|s| s.denom);
    assert_eq!(r, Ok(8), "{small}");
    // The output cap.
    assert_eq!(decode_scaled(&b, (1, 1), ScaleLimits { max_coef_bytes: 1 << 30, max_out_pixels: 80 * 60 - 1 }).map(|_| ()), Err(pixel_core::Error::TooLarge));
}

/// (c) as measured at SR1489 (name, scale, max, mean): pinned not worse.
const FANCY: &[(&str, usize, i32, f64)] = &[
    ("photo-420", 2, 28, 0.470),
    ("photo-420", 4, 13, 0.501),
    ("photo-420", 8, 7, 0.460),
    ("gradient-420", 2, 131, 0.908),
    ("gradient-420", 4, 67, 0.972),
    ("gradient-420", 8, 83, 1.720),
    ("checker-420", 2, 46, 19.148),
    ("checker-420", 4, 43, 19.087),
    ("checker-420", 8, 43, 19.193),
    ("noise-420", 2, 146, 25.419),
    ("noise-420", 4, 95, 11.554),
    ("noise-420", 8, 50, 4.862),
    ("photo-422", 2, 18, 0.433),
    ("photo-422", 4, 9, 0.456),
    ("photo-422", 8, 5, 0.460),
    ("gradient-422", 2, 71, 0.807),
    ("gradient-422", 4, 76, 1.041),
    ("gradient-422", 8, 82, 1.785),
    ("checker-422", 2, 46, 0.969),
    ("checker-422", 4, 44, 0.967),
    ("checker-422", 8, 18, 1.098),
    ("noise-422", 2, 112, 16.095),
    ("noise-422", 4, 72, 7.920),
    ("noise-422", 8, 43, 3.770),
    ("photo-444", 2, 18, 0.337),
    ("photo-444", 4, 9, 0.312),
    ("photo-444", 8, 5, 0.371),
    ("gradient-444", 2, 92, 0.605),
    ("gradient-444", 4, 98, 0.969),
    ("gradient-444", 8, 100, 1.843),
    ("checker-444", 2, 9, 0.963),
    ("checker-444", 4, 36, 0.643),
    ("checker-444", 8, 9, 0.982),
    ("noise-444", 2, 112, 10.496),
    ("noise-444", 4, 79, 6.338),
    ("noise-444", 8, 31, 3.235),
    ("photo-grey", 2, 1, 0.106),
    ("photo-grey", 4, 1, 0.043),
    ("photo-grey", 8, 1, 0.033),
    ("gradient-grey", 2, 5, 0.137),
    ("gradient-grey", 4, 2, 0.056),
    ("gradient-grey", 8, 1, 0.013),
    ("checker-grey", 2, 1, 0.177),
    ("checker-grey", 4, 0, 0.000),
    ("checker-grey", 8, 0, 0.000),
    ("noise-grey", 2, 5, 0.146),
    ("noise-grey", 4, 1, 0.079),
    ("noise-grey", 8, 1, 0.058),
];

#[test]
fn jpegdctscale_against_the_fancy_full_decode_reported() {
    // (c): against the box average of the FULL decode's RGBA (fancy chroma upsampling, then conversion), measured and
    // pinned as not worse than measured (a colour edge is where they part: the fancy filter mixes neighbours across
    // the box, and averaging clamped RGB is not converting averaged YCbCr).
    let mut lines = Vec::new();
    for (name, smp) in [("420", S420), ("422", S422), ("444", S444), ("grey", GREY)] {
        for (cn, content) in [("photo", photo as Content), ("gradient", gradient), ("checker", checker), ("noise", noise)] {
            let bytes = write(&Spec::new(203, 157, smp, content));
            let full = pixel_core::decode_within(&bytes, &pixel_core::Budget::for_host()).unwrap();
            for s in [2usize, 4, 8] {
                let got = decode_scaled(&bytes, ((203usize.div_ceil(s)) as u32, (157usize.div_ceil(s)) as u32), ROOMY).unwrap();
                let want = box_of(&full, s);
                let (mut mx, mut sum) = (0i32, 0u64);
                for (a, b) in got.image.rgba.iter().zip(&want) {
                    let d = (*a as i32 - *b as i32).abs();
                    mx = mx.max(d);
                    sum += d as u64;
                }
                let mean = sum as f64 / want.len() as f64;
                lines.push(format!("{cn}-{name} 1/{s}: max {mx} mean {mean:.3}"));
                let key = format!("{cn}-{name}");
                let pin = FANCY.iter().find(|p| p.0 == key && p.1 == s).unwrap_or_else(|| panic!("{key} 1/{s} not pinned"));
                assert!(mx <= pin.2 && mean <= pin.3 + 0.001, "{key} 1/{s}: max {mx} mean {mean:.3} worse than measured ({} / {})", pin.2, pin.3);
            }
        }
    }
    for l in &lines {
        println!("MEASURE (c) {l}");
    }
}
