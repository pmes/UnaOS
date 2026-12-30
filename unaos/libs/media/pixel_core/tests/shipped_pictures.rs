// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): one digest a picture, over every picture git tracks and a set made here (each format and
//! layout the tree has no file of). `PIXELSIZE_DIGESTS=<file>` writes them, so two builds of the decoders can be compared
//! line by line (docs/dev/evidence/pixelsize/pictures-*.txt); without it the digests are compared with the kept file.
#![allow(dead_code)]

#[path = "common/jpeg_synth.rs"]
mod jpeg_synth;
use jpeg_synth::*;
use pixel_core::{Animation, Image, decode_within, decode_first_frame_within};
use std::fmt::Write as _;
use std::path::PathBuf;

fn fnv(h: u64, b: &[u8]) -> u64 {
    b.iter().fold(h, |h, &x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3))
}
const SEED: u64 = 0xcbf2_9ce4_8422_2325;

fn of(i: &Image) -> u64 {
    let mut h = fnv(SEED, &i.rgba);
    for f in i.frames.iter().flatten() {
        h = fnv(fnv(h, &f.delay_ms.to_le_bytes()), &f.rgba);
    }
    h = fnv(h, format!("{} {} {:?} {} {:?} {:?}", i.width, i.height, i.loop_count, i.orientation, i.icc, i.text).as_bytes());
    h
}

fn line(name: &str, b: &[u8]) -> String {
    let mut s = String::new();
    match decode_within(b, &pixel_core::Budget::for_host()) {
        Ok(i) => write!(s, "{}x{} frames={} {:016x}", i.width, i.height, i.frames.as_ref().map_or(1, |f| f.len()), of(&i)).unwrap(),
        Err(e) => write!(s, "refused {e}").unwrap(),
    }
    match decode_first_frame_within(b, &pixel_core::Budget::for_host()) {
        Ok(i) => write!(s, " first={:016x}", of(&i)).unwrap(),
        Err(e) => write!(s, " first=refused {e}").unwrap(),
    }
    match Animation::new_within(b, pixel_core::Budget::for_host()) {
        Ok(mut a) => {
            let mut h = SEED;
            while let Some(r) = a.next_frame() {
                match r {
                    Ok(f) => h = fnv(fnv(h, &f.delay_ms.to_le_bytes()), a.canvas()),
                    Err(_) => break,
                }
            }
            write!(s, " stream={h:016x}").unwrap()
        }
        Err(e) => write!(s, " stream=refused {e}").unwrap(),
    }
    format!("{name} {s}\n")
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], d: &[u8]) {
    let body = [&kind[..], d].concat();
    out.extend((d.len() as u32).to_be_bytes());
    out.extend(&body);
    out.extend(pixel_core::crc::crc32(&body).to_be_bytes());
}

/// An Adam7 PNG of `depth` bits, colour type `ct`, its samples a hash, each row under filter `y % 5`'s type byte.
fn adam7(w: usize, h: usize, ct: u8, depth: usize) -> Vec<u8> {
    let ch = [1, 0, 3, 1, 2, 0, 4][ct as usize];
    let mut raw = Vec::new();
    for (x0, y0, dx, dy) in [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)] {
        let pw = if w > x0 { (w - x0).div_ceil(dx) } else { 0 };
        for y in (y0..h).step_by(dy) {
            if pw == 0 {
                continue;
            }
            raw.push((y % 5) as u8);
            raw.extend((0..(pw * ch * depth).div_ceil(8)).map(|i| noise(0, i, y, 0, 0)));
        }
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    let ihdr = [&(w as u32).to_be_bytes()[..], &(h as u32).to_be_bytes(), &[depth as u8, ct, 0, 0, 1]].concat();
    chunk(&mut out, b"IHDR", &ihdr);
    if ct == 3 {
        chunk(&mut out, b"PLTE", &(0..3usize << depth).map(|i| noise(1, i, 0, 0, 0)).collect::<Vec<u8>>());
        chunk(&mut out, b"tRNS", &[0, 128, 255]);
    }
    let z = pixel_core::deflate::compress(&raw).unwrap();
    let (a, b) = z.split_at(z.len() / 3);
    chunk(&mut out, b"tEXt", b"Title\0a picture");
    chunk(&mut out, b"IDAT", a);
    chunk(&mut out, b"IDAT", b);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A GIF whose LZW stream is literals with a Clear every 100 (7-bit indices, 8-bit codes); interlaced or not, `n` frames
/// at `(i, i)` with disposal `i % 4`.
fn gif(w: usize, h: usize, interlaced: bool, n: usize) -> Vec<u8> {
    let mut out = [&b"GIF89a"[..], &(w as u16 + 8).to_le_bytes(), &(h as u16 + 8).to_le_bytes(), &[0xF6, 0, 0]].concat();
    out.extend((0..384usize).map(|i| noise(2, i, 1, 0, 0)));
    for f in 0..n {
        out.extend([0x21, 0xF9, 4, ((f % 4) << 2) as u8 | 1, 7, 0, 5, 0, 0x2C]);
        for v in [f, f, w, h] {
            out.extend((v as u16).to_le_bytes());
        }
        out.extend([(interlaced as u8) << 6, 7]);
        let mut codes = Vec::new();
        for i in 0..w * h {
            if i % 100 == 0 {
                codes.push(0x80);
            }
            codes.push(noise(f, i, 3, 0, 0) & 0x7F);
        }
        codes.push(0x81);
        for c in codes.chunks(255) {
            out.push(c.len() as u8);
            out.extend(c);
        }
        out.push(0);
    }
    out.push(0x3B);
    out
}

fn made() -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    for (ct, depth) in [(0, 1), (0, 2), (0, 4), (0, 8), (0, 16), (2, 8), (2, 16), (3, 1), (3, 4), (3, 8), (4, 8), (4, 16), (6, 8), (6, 16)] {
        for (w, h) in [(1, 1), (5, 3), (33, 21)] {
            v.push((format!("adam7-{ct}-{depth}-{w}x{h}"), adam7(w, h, ct, depth)));
        }
    }
    for h in [1usize, 2, 3, 4, 5, 7, 8, 9, 30] {
        v.push((format!("gif-interlaced-13x{h}"), gif(13, h, true, 5)));
        v.push((format!("gif-13x{h}"), gif(13, h, false, 5)));
    }
    for (tag, smp) in [("420", S420), ("422", S422), ("440", S440), ("444", S444), ("grey", GREY), ("cmyk", CMYK)] {
        for progressive in [false, true] {
            for restart in [0, 3] {
                for (w, h) in [(1, 1), (64, 48), (131, 77)] {
                    let s = Spec { progressive, restart, adobe: (tag == "cmyk").then_some(2), ..Spec::new(w, h, smp, photo) };
                    v.push((format!("jpeg-{tag}-p{}-r{restart}-{w}x{h}", progressive as u8), write(&s)));
                }
            }
        }
    }
    use image::{ColorType, DynamicImage, ImageFormat};
    for (w, h) in [(1u32, 1u32), (37, 19), (128, 65)] {
        let px: Vec<u8> = (0..w * h * 4).map(|i| if i % 4 == 3 { noise(3, i as usize, 0, 0, 0) } else { gradient(0, (i / 4) as usize, i as usize % 4, 999, 9) }).collect();
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, px).unwrap());
        for f in [ImageFormat::Bmp, ImageFormat::Qoi, ImageFormat::WebP, ImageFormat::Png, ImageFormat::Gif] {
            for c in [ColorType::Rgb8, ColorType::Rgba8] {
                let i = if c == ColorType::Rgb8 { DynamicImage::ImageRgb8(img.to_rgb8()) } else { img.clone() };
                let mut out = std::io::Cursor::new(Vec::new());
                if i.write_to(&mut out, f).is_ok() {
                    v.push((format!("image-{f:?}-{c:?}-{w}x{h}"), out.into_inner()));
                }
            }
        }
    }
    v
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..").canonicalize().unwrap()
}

#[test]
fn every_shipped_picture_decodes_to_the_same_bytes() {
    let git = std::process::Command::new("git").arg("-C").arg(root()).args(["ls-files", "-z"]).output();
    let Ok(git) = git.map_err(|e| eprintln!("NOT RUN pixel_core::every_shipped_picture_decodes_to_the_same_bytes: no git: {e}")) else { return };
    let mut names: Vec<String> = String::from_utf8_lossy(&git.stdout).split('\0').map(str::to_owned).collect();
    names.retain(|n| {
        let l = n.to_ascii_lowercase();
        [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".qoi"].iter().any(|e| l.ends_with(e)) || cfg!(feature = "svg") && l.ends_with(".svg")
    });
    names.sort();
    let mut all = String::new();
    for n in &names {
        all += &line(&n.replace(' ', "_"), &std::fs::read(root().join(n)).unwrap());
    }
    let shipped = names.len();
    let made = made();
    for (n, b) in &made {
        all += &line(&format!("made:{n}"), b);
    }
    assert!(shipped > 100 && made.len() > 100, "{shipped} shipped, {} made", made.len());
    if let Some(p) = std::env::var_os("PIXELSIZE_DIGESTS") {
        std::fs::write(p, &all).unwrap();
        return;
    }
    let kept = std::fs::read_to_string(root().join("docs/dev/evidence/pixelsize/pictures-before.txt")).unwrap();
    let kept: std::collections::BTreeMap<&str, &str> = kept.lines().filter_map(|l| l.split_once(' ')).collect();
    let (mut same, mut gone) = (0, kept.clone());
    for l in all.lines() {
        let (n, d) = l.split_once(' ').unwrap();
        if let Some(k) = kept.get(n) {
            assert_eq!(*k, d, "{n}");
            gone.remove(n);
            same += 1;
        }
    }
    println!("{same} pictures as before ({} new since)", all.lines().count() - same);
    // a picture that is not there any more was not compared; one taken out of the tree on purpose goes from the kept file too
    if !cfg!(feature = "svg") {
        gone.retain(|n, _| !n.to_ascii_lowercase().ends_with(".svg"));
    }
    assert!(gone.is_empty(), "{} kept pictures were not made or found: {:?}", gone.len(), gone.keys());
}
