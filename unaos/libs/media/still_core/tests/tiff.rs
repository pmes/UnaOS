// SPDX-License-Identifier: LGPL-3.0-or-later
//! STILL-TIFF (LEDGER SR1702): 29 small files, all of one 61 x 43 picture, written by ImageMagick (libtiff) and Pillow
//! (docs/dev/evidence/wave36-seat/aetherimg/make-tiff.sh). Each digest was taken when `against_another_reader` had held
//! the pixels to ImageMagick's own.
#![cfg(feature = "tiff")]

use still_core::{Error, tiff};

fn file(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/tiff/{name}.tif", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn digest(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Name and the digest of its pixels.
const FILES: &[(&str, u64)] = &[
    ("assoc", 0x243aff3692865d65),
    ("bit-group3", 0x7aa782cd76f4e7f0),
    ("bit-group4", 0x7aa782cd76f4e7f0),
    ("bit-packbits", 0x7aa782cd76f4e7f0),
    ("bit-raw", 0x7aa782cd76f4e7f0),
    ("bit-tiff_ccitt", 0x7aa782cd76f4e7f0),
    ("cmyk", 0xf73f33e898ba2fbe),
    ("g4", 0x6d8896b8cb7d2e7f),
    ("gray-jpeg", 0x9d1a0f6b6b8b79a7),
    ("gray-raw", 0xc6b2e7546929ed7c),
    ("gray-tiff_lzw", 0xc6b2e7546929ed7c),
    ("i16", 0x4d7391841ad704f8),
    ("j420", 0x516e1107fd5f6e6c),
    ("jtiled", 0xcdba8cadc2f8198e),
    ("la", 0xf3bc92bd13e3ba21),
    ("lsb", 0x3466f8c04c7fc9a9),
    ("miniswhite", 0x5cffdaeca0012b38),
    ("msb", 0xf73f33e898ba2fbe),
    ("orient", 0xf73f33e898ba2fbe),
    ("p16", 0xf73f33e898ba2fbe),
    ("pal", 0x3d086ebe95d02fe),
    ("planar", 0xf73f33e898ba2fbe),
    ("pred2", 0xf73f33e898ba2fbe),
    ("rgb-jpeg", 0x516e1107fd5f6e6c),
    ("rgb-packbits", 0xf73f33e898ba2fbe),
    ("rgba-tiff_adobe_deflate", 0x2b4c3e408afb8beb),
    ("rgba16", 0x2b4c3e408afb8beb),
    ("tiled", 0xf73f33e898ba2fbe),
];

#[test]
fn tiff_pictures() {
    for (name, want) in FILES {
        let b = file(name);
        assert!(tiff::is_tiff(&b), "{name}");
        let i = tiff::decode(&b, &still_core::Budget::for_host()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!((tiff::size(&b), (i.width, i.height), i.rgba.len()), (Ok((61, 43)), (61, 43), 61 * 43 * 4), "{name}");
        assert_eq!(i.orientation, if *name == "orient" { 6 } else { 1 }, "{name}");
        assert_eq!(digest(&i.rgba), *want, "{name}");
    }
}

#[test]
#[ignore = "TIFF_ORACLE: a folder with ImageMagick's RGBA of each file"]
fn against_another_reader() {
    let dir = std::env::var("TIFF_ORACLE").unwrap();
    let mut names: Vec<_> = std::fs::read_dir(format!("{}/tests/fixtures/tiff", env!("CARGO_MANIFEST_DIR"))).unwrap().map(|e| e.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned()).collect();
    names.sort();
    for name in names {
        let theirs = std::fs::read(format!("{dir}/{name}.rgba")).unwrap_or_default();
        match tiff::decode(&file(&name), &still_core::Budget::for_host()) {
            Ok(i) if i.rgba.len() == theirs.len() => {
                let d: Vec<u8> = i.rgba.chunks(4).zip(theirs.chunks(4)).flat_map(|(a, b)| if a[3] == 0 && b[3] == 0 { [0; 4] } else { [0, 1, 2, 3].map(|k| a[k].abs_diff(b[k])) }).collect();
                println!("TIFF {name} {:x} most {} mean {:.3}", digest(&i.rgba), d.iter().max().unwrap(), d.iter().map(|&v| v as f64).sum::<f64>() / d.len() as f64);
            }
            Ok(i) => println!("TIFF {name} {:x} {}x{}, theirs {} bytes", digest(&i.rgba), i.width, i.height, theirs.len()),
            Err(e) => println!("TIFF {name} refused {e}"),
        }
    }
}

/// A JPEG strip's R, G and B stay what they are, whether its parts are called `R`, `G`, `B` (libtiff now) or 1, 2, 3 (before).
#[test]
fn tiff_jpeg_of_rgb_by_any_name() {
    for name in ["rgb-jpeg", "jtiled"] {
        let (b, mut old) = (file(name), file(name));
        let mut n = 0;
        for i in 0..old.len() - 17 {
            // The frame's header names them three bytes apart, the scan's two.
            for (head, by) in [([0xFF, 0xC0], 3), ([0xFF, 0xDA], 2)] {
                let at = i + if by == 3 { 10 } else { 5 };
                if old[i..i + 2] == head && [old[at], old[at + by], old[at + 2 * by]] == *b"RGB" {
                    (0..3).for_each(|k| old[at + k * by] = k as u8 + 1);
                    n += 1;
                }
            }
        }
        assert!(n >= 2 && tiff::decode(&old, &still_core::Budget::for_host()).unwrap() == tiff::decode(&b, &still_core::Budget::for_host()).unwrap(), "{name}: {n}");
    }
}

#[test]
fn tiff_what_is_not_read_is_named() {
    assert_eq!(tiff::decode(&file("f32"), &still_core::Budget::for_host()), Err(Error::Unsupported("tiff sample format")));
    assert_eq!(tiff::decode(b"II\x2b\0\x08\0\0\0", &still_core::Budget::for_host()), Err(Error::UnknownFormat), "BigTIFF");
    // A camera's RAW has the same first bytes and is not taken for one.
    let raw = pixel_core::raw::raw_core::synth::arw(16, 16, &[500; 256], pixel_core::raw::raw_core::synth::Coding::Plain14);
    assert!(!tiff::is_tiff(&raw) && tiff::decode(&raw, &still_core::Budget::for_host()) == Err(Error::Unsupported("a camera's RAW")));
}

/// Its directory entry `tag`'s value set to `v`.
fn with(b: &[u8], tag: u16, v: u32) -> Vec<u8> {
    let mut b = b.to_vec();
    let at = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    let n = u16::from_le_bytes(b[at..at + 2].try_into().unwrap()) as usize;
    let e = (0..n).map(|i| at + 2 + i * 12).find(|&e| b[e..e + 2] == tag.to_le_bytes()).unwrap();
    b[e + 2..e + 4].copy_from_slice(&4u16.to_le_bytes());
    b[e + 4..e + 8].copy_from_slice(&1u32.to_le_bytes());
    b[e + 8..e + 12].copy_from_slice(&v.to_le_bytes());
    b
}

#[test]
fn tiff_every_lie_is_refused_before_memory_is_taken() {
    let (strip, tile) = (file("pred2"), file("tiled"));
    for (b, tag, v, want) in [
        (&strip, 256, 0, Error::Malformed("tiff size")),
        (&strip, 256, u32::MAX, Error::TooLarge),
        (&strip, 257, 60_000, Error::Truncated),
        (&strip, 256, 60_000, Error::Truncated),
        (&strip, 258, 7, Error::Unsupported("tiff sample format")),
        (&strip, 259, 9, Error::Unsupported("tiff compression")),
        (&strip, 262, 9, Error::Unsupported("tiff colour space")),
        (&strip, 273, u32::MAX, Error::Truncated),
        (&strip, 277, 9, Error::Malformed("tiff samples")),
        (&strip, 278, 1, Error::Truncated),
        (&strip, 279, u32::MAX, Error::Truncated),
        (&tile, 322, 0, Error::Malformed("tiff tile size")),
        (&tile, 322, 1, Error::Truncated),
        (&tile, 323, u32::MAX, Error::Malformed("tiff tile size")),
    ] {
        assert_eq!(tiff::decode(&with(b, tag, v), &still_core::Budget::for_host()).map(|i| i.width), Err(want), "{tag} {v}");
    }
    // Known from the directory alone, before a strip is looked at.
    assert_eq!(tiff::size(&with(&strip, 256, 60_000)), Err(Error::Truncated));
    // A directory past the end, one that names itself, and every file cut anywhere.
    let mut b = strip.clone();
    b[4..8].copy_from_slice(&[0xFF; 4]);
    assert_eq!(tiff::decode(&b, &still_core::Budget::for_host()), Err(Error::Truncated));
    for (name, _) in FILES {
        let b = file(name);
        for n in (0..b.len()).step_by(1 + b.len() / 60) {
            let _ = tiff::decode(&b[..n], &still_core::Budget::for_host());
        }
        let mut b = b;
        for i in (8..b.len()).step_by(1 + b.len() / 90) {
            let was = core::mem::replace(&mut b[i], 0xFF);
            let _ = tiff::decode(&b, &still_core::Budget::for_host());
            b[i] = was;
        }
    }
}
