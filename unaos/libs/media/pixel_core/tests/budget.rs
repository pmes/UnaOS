// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): the budget a caller passes is what a decode holds. First by whole pictures, at the budget and
//! one byte or pixel under it; then by a fixed-seed mutation of every format's small files, each decode held to its budget by
//! the allocator (at one moment, and in all), and to an answer.
#![allow(dead_code)]

#[path = "common/jpeg_synth.rs"]
mod jpeg_synth;
#[path = "sizes_kit/mod.rs"]
mod sizes_kit;
use jpeg_synth::*;
use pixel_core::{Animation, Budget, Error, Heap, Limit, decode_first_frame_within, decode_within, still_on};
use sizes_kit::{peak_of, taken_by, within};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// Code tables of the fixed Huffman codes, a list's few entries: what comes on top of a budget.
const FIXED: usize = 24 << 10;

fn of_bytes(n: u64) -> Budget {
    Budget::new(1 << 27, n, 1 << 36)
}

fn image_of(f: image::ImageFormat, w: u32, h: u32) -> Vec<u8> {
    let px: Vec<u8> = (0..w * h * 4).map(|i| if i % 4 == 3 { 255 - (i % 7) as u8 } else { gradient(0, (i / 4 % w) as usize, (i / 4 / w) as usize, w as usize, h as usize) }).collect();
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, px).unwrap()).write_to(&mut out, f).unwrap();
    out.into_inner()
}

/// The least bytes that decodes `b`, by halving, with what the decode then held.
fn least(b: &[u8]) -> (u64, usize) {
    let (mut lo, mut hi) = (0u64, 1u64 << 30);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        match decode_within(b, &of_bytes(mid)) {
            Ok(_) => hi = mid,
            Err(Error::OverBudget(Limit::Bytes)) => lo = mid,
            Err(e) => panic!("{e}"),
        }
    }
    let (r, peak) = peak_of(|| decode_within(b, &of_bytes(hi)));
    r.unwrap();
    (hi, peak)
}

/// For a megapixel of each format: the least budget is at least what was held, and not twice it (a budget that asked for much
/// more than it used would refuse pictures the heap can bear).
#[test]
fn what_is_held_is_what_was_counted() {
    within("what_is_held_is_what_was_counted", 120, 600, Vec::new, |_| {
        use image::ImageFormat::*;
        let spec = |s: &[(usize, usize)], p| write(&Spec { progressive: p, dc_only: true, ..Spec::new(1000, 1000, s, gradient) });
        let files = [
            ("png", image_of(Png, 1000, 1000)),
            ("gif", image_of(Gif, 500, 500)),
            ("bmp", image_of(Bmp, 1000, 1000)),
            ("qoi", image_of(Qoi, 1000, 1000)),
            ("webp", image_of(WebP, 1000, 1000)),
            ("jpeg 4:2:0", spec(S420, false)),
            ("jpeg 4:4:4 progressive", spec(S444, true)),
            ("jpeg grey", spec(GREY, false)),
        ];
        for (name, b) in files {
            let (budget, held) = least(&b);
            eprintln!("{name}: file {} budget {budget} held {held}", b.len());
            assert!(held <= budget as usize + FIXED, "{name}: held {held} over {budget}");
            assert!(budget as usize <= held * 2, "{name}: {budget} asked for {held}");
        }
    });
}

#[test]
fn the_pixels_are_the_frames_too() {
    let gif = include_bytes!("fixtures/facetanim/ANIM3.GIF");
    let i = decode_within(gif, &Budget::for_host()).unwrap();
    let n = i.frames.as_ref().unwrap().len() as u64;
    let one = i.width as u64 * i.height as u64;
    assert!(n > 1);
    for b in [&gif[..], include_bytes!("fixtures/facetanim/ANIM3.PNG"), include_bytes!("fixtures/facetanim/ANIM3.WEBP")] {
        let at = Budget::of_output;
        assert!(decode_within(b, &at(n * one)).is_ok());
        assert_eq!(decode_within(b, &at(n * one - 1)).unwrap_err(), Error::OverBudget(Limit::Pixels));
        assert!(decode_first_frame_within(b, &at(one)).is_ok(), "one frame made, one counted");
        assert_eq!(decode_first_frame_within(b, &at(one - 1)).unwrap_err(), Error::OverBudget(Limit::Pixels));
    }
}

#[test]
fn a_heap_bears_what_its_budget_says() {
    let of = |free: fn() -> usize, keep: u64, cap: u64| Heap { free, keep: keep << 20, cap: cap << 20 }.share() >> 20;
    let x86: [fn() -> usize; 6] = [|| 256 << 20, || 200 << 20, || 128 << 20, || 100 << 20, || 64 << 20, || 10 << 20];
    assert_eq!(x86.map(|f| of(f, 64, 128)), [128, 100, 64, 36, 1, 1]);
    let arm: [fn() -> usize; 4] = [|| 48 << 20, || 32 << 20, || 24 << 20, || 16 << 20];
    assert_eq!(arm.map(|f| of(f, 16, 16)), [16, 16, 8, 1]);
    let b = still_on(Heap { free: || 256 << 20, keep: 64 << 20, cap: 128 << 20 });
    assert_eq!((b.room(), b.left(), b.held(), b.spent()), (128 << 20, pixel_core::cost::STILL_WORK, 0, 0));
}

/// The type itself: each limit is met at its own number and says which it was; nothing is counted that was refused; what is
/// given back is free again; a step is held to its own work and to the job's.
#[test]
fn a_budget_counts() {
    let b = Budget::new(10, 100, 1000);
    assert_eq!((b.makes(10), b.makes(11)), (Ok(()), Err(pixel_core::Over(Limit::Pixels))));
    let v = b.zeroed(60).unwrap();
    assert_eq!((b.held(), b.room()), (60, 40));
    assert_eq!(b.filled(11, 0u32).err(), Some(pixel_core::Over(Limit::Bytes)));
    let mut w: Vec<u16> = Vec::new();
    for i in 0..8 {
        b.push(&mut w, i).unwrap();
    }
    assert_eq!((b.held(), b.most_held()), (60 + 2 * w.capacity() as u64, 60 + 8 + 16));
    assert!(b.append(&mut w, &[0; 20]).is_err());
    assert_eq!(w.len(), 8);
    b.free(v);
    b.free(w);
    assert_eq!(b.held(), 0);
    let no = Err(pixel_core::Over(Limit::Work));
    assert_eq!((b.spend(999), b.go_on(), b.spend(2), b.spend(1), b.go_on()), (Ok(()), Ok(()), no, no, no), "refused once, refused until the next lap");
    b.lap(b.left());
    assert_eq!((b.go_on(), b.spend(1), b.spent(), b.left()), (Ok(()), Ok(()), 1000, 0));
    let b = Budget::of_work(1000);
    b.lap(600);
    assert!(b.spend(600).is_ok() && b.spend(1).is_err());
    b.lap(600);
    assert_eq!((b.left(), b.spend(400), b.spend(1).is_err()), (400, Ok(()), true));
    b.restart();
    assert_eq!((b.spent(), b.left()), (0, 1000));
    assert_eq!((Budget::of_bytes(5).room(), Budget::of_work(7).left(), Budget::of_output(3).makes(4).is_err()), (5, 7, true));
    assert_eq!(Budget::of_bytes(u64::MAX).empty::<u64>(usize::MAX).err().map(|o| o.0), Some(Limit::Memory));
}

// ---- the mutations ----

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}

fn mutate(r: &mut Rng, b: &[u8]) -> Vec<u8> {
    let mut o = b.to_vec();
    for _ in 0..1 + r.below(4) {
        let n = o.len();
        if n < 8 {
            break;
        }
        // Half the hits are in the head, where the sizes are.
        let at = if r.below(2) == 0 { r.below(n.min(80)) } else { r.below(n) };
        match r.below(8) {
            0 => o[at] ^= 1 << r.below(8),
            1 => o[at] = r.below(256) as u8,
            2 => o[at] = [0, 1, 0x7F, 0x80, 0xFF][r.below(5)],
            3 => {
                let v = [0u32, 1, 0xFFFF, 0x10000, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF, 0x4000][r.below(8)];
                let w = [2, 4][r.below(2)];
                let v = if r.below(2) == 0 { v.to_le_bytes() } else { v.to_be_bytes() };
                for k in 0..w.min(n - at) {
                    o[at + k] = v[k];
                }
            }
            4 => o.truncate(at),
            5 => {
                let end = (at + r.below(40)).min(n);
                o.drain(at..end);
            }
            _ => {
                let end = (at + r.below(200)).min(n);
                let piece = o[at..end].repeat(1 + r.below(12));
                o.splice(at..at, piece);
            }
        }
    }
    o
}

/// Every PNG chunk's CRC made right again, so a mutation is read and not turned away at the door.
fn mend(o: &mut [u8]) {
    let mut p = 8;
    while p + 12 <= o.len() {
        let n = u32::from_be_bytes([o[p], o[p + 1], o[p + 2], o[p + 3]]) as usize;
        if n > o.len() - p - 12 {
            break;
        }
        let c = pixel_core::crc::crc32(&o[p + 4..p + 8 + n]);
        o[p + 8 + n..p + 12 + n].copy_from_slice(&c.to_be_bytes());
        p += 12 + n;
    }
}

const RUNS: usize = 1500;

fn fuzz(test: &'static str, seeds: impl FnOnce() -> Vec<Vec<u8>>) {
    within(test, 60, 64, Vec::new, |_| {
        let (seeds, mut r) = (seeds(), Rng(0x9E37_79B9_7F4A_7C15));
        // Small enough that a mutated size meets it, large enough for every seed.
        const BYTES: u64 = 6 << 20;
        let budget = || Budget::new(1 << 20, BYTES, 1 << 28);
        for (i, s) in seeds.iter().enumerate() {
            assert!(decode_within(s, &budget()).is_ok(), "seed {i}: {:?}", decode_within(s, &budget()).err());
        }
        let (mut read, mut most) = (0, 0);
        for i in 0..RUNS {
            let mut b = mutate(&mut r, &seeds[i % seeds.len()]);
            if b.starts_with(&[0x89, b'P']) {
                mend(&mut b);
            }
            let job = budget();
            let (ok, peak) = peak_of(|| decode_within(&b, &job).is_ok());
            most = most.max(job.spent());
            let (_, all) = taken_by(|| decode_within(&b, &budget()).is_ok());
            let (_, stream) = peak_of(|| {
                if let Ok(mut a) = Animation::new_within(&b[..], budget()) {
                    while a.next_frame().is_some_and(|f| f.is_ok()) {}
                }
            });
            read += ok as usize;
            let peak = peak.max(stream);
            if peak > BYTES as usize + FIXED || all > 64 << 20 {
                panic!("file {i}: held {peak}, took {all}: {:02x?}", &b[..b.len().min(400)]);
            }
        }
        eprintln!("{RUNS} files, {read} read, the most work {most}");
        assert!(read > 0 && read < RUNS);
    });
}

#[test]
fn mutated_png() {
    fuzz("mutated_png", || vec![include_bytes!("fixtures/facetanim/ANIM3.PNG").to_vec(), image_of(image::ImageFormat::Png, 40, 30)]);
}
#[test]
fn mutated_gif() {
    fuzz("mutated_gif", || vec![include_bytes!("fixtures/facetanim/ANIM3.GIF").to_vec(), image_of(image::ImageFormat::Gif, 40, 30)]);
}
#[test]
fn mutated_webp() {
    fuzz("mutated_webp", || vec![include_bytes!("fixtures/facetanim/ANIM3.WEBP").to_vec(), include_bytes!("fixtures/webp/pal8v5-ll.webp").to_vec(), image_of(image::ImageFormat::WebP, 40, 30)]);
}
/// A lossy WebP with an ALPH chunk, both written here: a VP8 key frame whose coded bytes are all `fill` (the boolean decoder
/// reads any), 40 x 30, and raw alpha.
fn lossy(fill: u8) -> Vec<u8> {
    let chunk = |k: &[u8; 4], d: &[u8]| [&k[..], &(d.len() as u32).to_le_bytes(), d, &[0][..d.len() % 2]].concat();
    let first = 400u32;
    let tag = (first << 5 | 1 << 4).to_le_bytes();
    let vp8 = [&tag[..3], &[0x9D, 1, 0x2A, 40, 0, 30, 0], &vec![fill; 900]].concat();
    let body = [chunk(b"VP8X", &[0x10, 0, 0, 0, 39, 0, 0, 29, 0, 0]), chunk(b"ALPH", &[vec![0], vec![200; 1200]].concat()), chunk(b"VP8 ", &vp8)].concat();
    [&b"RIFF"[..], &(body.len() as u32 + 4).to_le_bytes(), b"WEBP", &body].concat()
}
#[test]
fn mutated_lossy_webp() {
    fuzz("mutated_lossy_webp", || {
        let v: Vec<_> = (0..=255).map(lossy).filter(|b| decode_within(b, &Budget::for_host()).is_ok()).step_by(9).collect();
        assert!(v.len() > 3, "{} fills read", v.len());
        v
    });
}
#[test]
fn mutated_bmp_and_qoi() {
    fuzz("mutated_bmp_and_qoi", || vec![image_of(image::ImageFormat::Bmp, 40, 30), image_of(image::ImageFormat::Qoi, 40, 30)]);
}
#[test]
fn mutated_jpeg() {
    fuzz("mutated_jpeg", || {
        let mut v = Vec::new();
        for (s, adobe) in [(S420, None), (S422, None), (S440, None), (S444, Some(0)), (GREY, None), (CMYK, Some(2))] {
            for (progressive, restart) in [(false, 0), (true, 0), (false, 2), (true, 2)] {
                v.push(write(&Spec { progressive, restart, adobe, orientation: Some(6), ..Spec::new(41, 29, s, photo) }));
            }
        }
        v
    });
}
