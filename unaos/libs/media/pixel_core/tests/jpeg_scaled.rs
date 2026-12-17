// SPDX-License-Identifier: LGPL-3.0-or-later
//! JPEG-DCT-SCALE (LEDGER SR1489). FIRST, before any change to the decoder: the FULL decode pinned by digest over every
//! JPEG in the tree and a generated set (baseline and progressive; 4:2:0, 4:2:2, 4:4:0, 4:4:4, grey, Adobe CMYK and
//! YCCK; restart intervals; an EXIF orientation; odd, tiny and one-pixel sizes), so the scaled entry that follows can
//! be shown to leave the full decode's every byte as it was. The generated files are this test's own (common/
//! jpeg_synth.rs: no fetched files), checked against the `image` crate's decoder as a second opinion.

mod common;
#[path = "common/jpeg_synth.rs"]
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
        let img = pixel_core::decode(&bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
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
        let img = pixel_core::decode(&bytes).unwrap();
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
                let img = pixel_core::decode(&b).unwrap();
                std::hint::black_box(&img);
                s.elapsed()
            })
            .collect();
        t.sort();
        println!("TIME {} {} B: median {:?} (min {:?}, max {:?})", f.rsplit('/').next().unwrap(), b.len(), t[3], t[0], t[6]);
    }
}
