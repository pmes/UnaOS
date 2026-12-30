// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): a picture the size of the screen is shown at its full size in the smallest room a desktop has,
//! and to the bit as every other caller decodes it; a file is read by ranges, whatever its size; an interlaced picture is
//! averaged; a job nobody wants stops.
#![allow(dead_code)]

#[path = "common/jpeg_synth.rs"]
mod jpeg_synth;
#[path = "sizes_kit/mod.rs"]
mod sizes_kit;
use jpeg_synth::{CMYK, GREY, S420, S422, S440, S444, Spec, photo, write};
use pixel_core::{Budget, Error, Heap, Limit, Reduced, Source, decode_reduced_from, decode_reduced_within, show_on};
use sizes_kit::{peak_of, within};
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const PI: Heap = Heap { free: || 48 << 20, keep: 16 << 20, cap: 16 << 20 };
const SCREEN: (u32, u32) = (1920, 1200);
const FIXED: usize = 24 << 10;

/// A file on a disk: read by ranges, and how much of it was.
struct File<'a>(&'a [u8], Cell<u64>);
impl Source for File<'_> {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        self.1.set(self.1.get() + out.len() as u64);
        (&self.0).read(at, out)
    }
}
fn from(b: &[u8], show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    decode_reduced_from(&File(b, Cell::new(0)), show, budget)
}

fn pixel(x: usize, y: usize, w: usize, h: usize) -> [u8; 4] {
    let c = |c| photo(c, x, y, w, h);
    [c(0), c(1), c(2), 255]
}
fn rgba(w: usize, h: usize) -> Vec<u8> {
    (0..w * h).flat_map(|i| pixel(i % w, i / w, w, h)).collect()
}
fn by_image(f: image::ImageFormat, w: usize, h: usize) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let i = image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w as u32, h as u32, rgba(w, h)).unwrap());
    if f == image::ImageFormat::Gif { i.to_rgb8().write_to(&mut out, f) } else { i.write_to(&mut out, f) }.unwrap();
    out.into_inner()
}

/// An interlaced PNG, 8 bits RGBA.
fn interlaced(w: usize, h: usize, px: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
    let mut raw = Vec::new();
    for (x0, y0, dx, dy) in [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)] {
        for y in (y0..h).step_by(dy) {
            if x0 < w {
                raw.push(0);
                (x0..w).step_by(dx).for_each(|x| raw.extend(px(x, y)));
            }
        }
    }
    let chunk = |k: &[u8; 4], d: &[u8]| {
        let body = [&k[..], d].concat();
        [&(d.len() as u32).to_be_bytes()[..], &body, &pixel_core::crc::crc32(&body).to_be_bytes()].concat()
    };
    let head = [&(w as u32).to_be_bytes()[..], &(h as u32).to_be_bytes(), &[8, 6, 0, 0, 1]].concat();
    let z = pixel_core::deflate::compress(&raw).unwrap();
    [[0x89, b'P', b'N', b'G', 13, 10, 26, 10].to_vec(), chunk(b"IHDR", &head), chunk(b"IDAT", &z), chunk(b"IEND", &[])].concat()
}

/// A BMP of `bpp` 24, or 8 in runs of 4 (each row moved on by a delta that leaves three pixels undrawn).
fn bmp(w: usize, h: usize, rle: bool) -> Vec<u8> {
    let mut px = Vec::new();
    for y in 0..h {
        if rle {
            px.extend([0, 2, 3, 0]);
            (0..w.saturating_sub(3).div_ceil(4)).for_each(|x| px.extend([4, (x * 7 + y / 3) as u8]));
            px.extend([0, 0]);
        } else {
            (0..w).for_each(|x| px.extend(&pixel(x, y, w, h)[..3]));
            px.resize(px.len().next_multiple_of(4), 0);
        }
    }
    let (bpp, pal) = if rle { (8u16, 1024) } else { (24, 0) };
    let mut b = b"BM".to_vec();
    b.extend(((54 + pal + px.len()) as u32).to_le_bytes());
    b.extend([0; 4]);
    b.extend((54 + pal as u32).to_le_bytes());
    b.extend(40u32.to_le_bytes());
    b.extend((w as u32).to_le_bytes());
    b.extend((h as u32).to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(bpp.to_le_bytes());
    b.extend((rle as u32).to_le_bytes());
    b.extend((px.len() as u32).to_le_bytes());
    b.extend([0; 16]);
    (0..pal / 4).for_each(|i| b.extend([i as u8, 255 - i as u8, (i * 3) as u8, 0]));
    [b, px].concat()
}

/// P24: every kind of file of 1920 x 1200 but a lossy WebP (CODECSIZE-WEBP-BUDGET, QUEUE): 16,777,216 bytes of room, the file's
/// own among them where it is read whole.
#[test]
fn a_picture_the_size_of_the_screen_is_shown_whole() {
    use image::ImageFormat::*;
    let (w, h) = (1920, 1200);
    let jpeg = |s: &[(usize, usize)], progressive, refine| write(&Spec { progressive, refine, ..Spec::new(w, h, s, photo) });
    let made: [(&str, &dyn Fn() -> Vec<u8>); 12] = [
        ("jpeg 4:2:0", &|| jpeg(S420, false, false)),
        ("jpeg 4:4:4", &|| jpeg(S444, false, false)),
        ("jpeg progressive 4:2:0", &|| jpeg(S420, true, true)),
        ("jpeg progressive 4:4:4", &|| jpeg(S444, true, true)),
        ("jpeg progressive cmyk", &|| write(&Spec { progressive: true, refine: true, adobe: Some(2), ..Spec::new(w, h, CMYK, photo) })),
        ("png", &|| by_image(Png, w, h)),
        ("png interlaced", &|| interlaced(w, h, |x, y| pixel(x, y, w, h))),
        ("gif", &|| by_image(Gif, w, h)),
        ("bmp", &|| bmp(w, h, false)),
        ("bmp in runs", &|| bmp(w, h, true)),
        ("qoi", &|| by_image(Qoi, w, h)),
        ("webp lossless", &|| by_image(WebP, w, h)),
    ];
    const NAME: &str = "a_picture_the_size_of_the_screen_is_shown_whole";
    // One child a kind would make every file twelve times: they share one, and one ceiling.
    within(NAME, 500, 200, Vec::new, |_| {
        for (name, make) in made {
            let b = make();
            let budget = show_on(PI);
            let (r, held) = peak_of(|| from(&b, SCREEN, &budget));
            let r = r.unwrap_or_else(|e| panic!("{name} of {} bytes: {e}", b.len()));
            eprintln!("{name}: file {}, at 1/{}, held {held}, counted {}, work {}", b.len(), r.denom, budget.most_held(), budget.spent());
            assert_eq!((r.denom, r.width, r.height), (1, SCREEN.0, SCREEN.1), "{name}");
            // Not one of a file read whole: the streamed PNG of the viewer (facet.rs) holds two rows.
            assert!(held as u64 <= PI.share() + FIXED as u64, "{name}: {held} bytes held");
            let whole = pixel_core::decode_first_frame_within(&b, &Budget::for_host()).unwrap();
            assert!(r.rgba() == whole.rgba, "{name}: not the whole decode's pixels");
        }
    });
}

/// Every way a JPEG is read makes the same pixels at full size, whatever room chooses the way.
#[test]
fn a_jpeg_is_the_same_in_any_room() {
    for (name, s) in [("4:2:0", S420), ("4:2:2", S422), ("4:4:0", S440), ("4:4:4", S444), ("grey", GREY), ("cmyk", CMYK), ("3:2:1", &[(3, 2), (2, 1), (1, 1)][..]), ("grey 2x2", &[(2, 2)][..])] {
        for (w, h) in [(203, 149), (16, 16), (8, 131), (131, 7), (1, 1)] {
            for (progressive, refine, restart) in [(false, false, 0), (false, false, 5), (true, false, 0), (true, true, 0), (true, true, 7)] {
                let spec = Spec { progressive, refine, restart, quality: 95, adobe: (s.len() == 4).then_some(2), ..Spec::new(w, h, s, photo) };
                let b = write(&spec);
                let whole = pixel_core::decode_within(&b, &Budget::for_host()).unwrap();
                if refine {
                    let plain = pixel_core::decode_within(&write(&Spec { refine: false, ..spec }), &Budget::for_host()).unwrap();
                    assert!(plain.rgba == whole.rgba, "{name} {w}x{h}: the refinements are not the coefficients");
                }
                let mut ways = std::collections::BTreeSet::new();
                for room in (12..400u64).step_by(if (w, h) == (203, 149) { 3 } else { 17 }) {
                    let budget = Budget::of_bytes(room << 11);
                    let Ok(r) = from(&b, (w as u32, h as u32), &budget) else { continue };
                    ways.insert((r.denom, budget.spent()));
                    if r.denom == 1 {
                        assert!(r.rgba() == whole.rgba, "{name} {w}x{h} progressive {progressive} refined {refine} in {room} x 2 KiB");
                    }
                }
                assert!(ways.iter().any(|w| w.0 == 1), "{name} {w}x{h}");
                if progressive && (w, h) == (203, 149) {
                    // Whole, and in two to four parts.
                    assert!(ways.iter().filter(|w| w.0 == 1).count() > 2, "{name}: {ways:?}");
                }
            }
        }
    }
}

/// P25: every pixel of an interlaced picture is in the mean of one shown: hair lines on white that no early pass has.
#[test]
fn an_interlaced_picture_is_averaged() {
    let (w, h) = (331, 217);
    let line = |x: usize, y: usize| if x % 16 == 5 || y % 16 == 7 { [0u8, 0, 0, 255] } else { [255; 4] };
    let photo = |x: usize, y: usize| pixel(x, y, w, h);
    let clear = |x: usize, y: usize| [(x * 7) as u8, (y * 5) as u8, 90, (x * y) as u8];
    for (name, px, off) in [("lines", &line as &dyn Fn(usize, usize) -> [u8; 4], 0), ("photo", &photo, 0), ("clear", &clear, 3)] {
        let b = interlaced(w, h, px);
        for k in [1usize, 2, 3, 4, 7, 8, 11, 16, 24, 40, 217] {
            let show = (w.div_ceil(k) as u32, h.div_ceil(k) as u32);
            let r = decode_reduced_within(&b, show, &Budget::for_host()).unwrap();
            let k = r.denom as usize;
            let got = r.rgba();
            for (i, p) in got.chunks_exact(4).enumerate() {
                let (ox, oy) = (i % r.width as usize, i / r.width as usize);
                let (mut c, mut a, mut n) = ([0u64; 3], 0u64, 0u64);
                for y in oy * k..((oy + 1) * k).min(h) {
                    for x in ox * k..((ox + 1) * k).min(w) {
                        let q = px(x, y);
                        (0..3).for_each(|i| c[i] += q[i] as u64 * q[3] as u64);
                        a += q[3] as u64;
                        n += 1;
                    }
                }
                let want = if k == 1 { px(ox, oy) } else {
                    let m = c.map(|c| ((c + a / 2).checked_div(a).unwrap_or(0)) as u8);
                    [m[0], m[1], m[2], ((a + n / 2) / n) as u8]
                };
                // (Of an almost clear pixel the colour says little.)
                let near = p.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= off);
                assert!(near || want[3] < 64 && p[3].abs_diff(want[3]) <= 1, "{name} 1/{k} at {ox},{oy}: {p:?}, not {want:?}");
            }
        }
    }
}

/// The interlaced road of a program that reads the file itself, 6,000 x 4,500 at 1/4, in the smallest room.
#[test]
fn a_large_interlaced_png_needs_no_grid() {
    let (w, h) = (6000usize, 4500usize);
    let px = |x: usize, y: usize| [(x / 25) as u8, (y / 20) as u8, if x % 8 == 3 { 0 } else { 200 }, 255];
    within("a_large_interlaced_png_needs_no_grid", 300, 300, || interlaced(w, h, px), |b| {
        let budget = show_on(PI);
        let (r, held) = peak_of(|| decode_reduced_within(b, SCREEN, &budget));
        let r = r.unwrap();
        eprintln!("at 1/{}: held {held}, work {}", r.denom, budget.spent());
        assert_eq!((r.denom, r.width), (4, 1500));
        assert!(held as u64 <= PI.share() + FIXED as u64, "{held}");
        // One column in eight is dark in blue: every second pixel shown has a quarter less of it.
        assert_eq!((r.px[0] & 0xFF, r.px[1] & 0xFF), (150, 200));
    });
}

/// P28: a file of 40 MB and more is read a window at a time.
#[test]
fn a_file_of_forty_megabytes_is_read_by_ranges() {
    within("a_file_of_forty_megabytes_is_read_by_ranges", 300, 64, || bmp(5000, 2800, false), |b| {
        assert!(b.len() > 40 << 20, "{}", b.len());
        let budget = show_on(PI);
        let (r, held) = peak_of(|| from(b, SCREEN, &budget));
        let r = r.unwrap();
        assert_eq!((r.denom, r.full), (3, (5000, 2800)));
        assert!(held <= 16 << 20, "{held}");
    });
}

/// A plain TIFF: `deep` bits, its colours and alpha as `spp` says, strips of `per` rows, the directory after them.
fn tiff(w: usize, h: usize, big: bool, deep: u32, spp: u32, per: usize) -> Vec<u8> {
    let n = |v: u32, l: usize| if big { v.to_be_bytes()[4 - l..].to_vec() } else { v.to_le_bytes()[..l].to_vec() };
    let mut b = [if big { b"MM" } else { b"II" }.to_vec(), n(42, 2), vec![0; 4]].concat();
    let mut strips = Vec::new();
    for y in 0..h {
        if y % per == 0 {
            strips.push(b.len() as u32);
        }
        for x in 0..w {
            let p = pixel(x, y, w, h);
            for i in 0..spp as usize {
                b.extend(n(p[if spp < 3 && i == 1 { 3 } else { i }] as u32 * if deep == 16 { 257 } else { 1 }, deep as usize / 8));
            }
        }
    }
    b.resize(b.len().next_multiple_of(2), 0);
    let list = |b: &mut Vec<u8>, v: &[u32], l: usize| {
        let at = b.len() as u32;
        v.iter().for_each(|&v| b.extend(n(v, l)));
        if v.len() * l <= 4 {
            let mut e = b.split_off(at as usize);
            e.resize(4, 0);
            e
        } else {
            n(at, 4)
        }
    };
    let bits = list(&mut b, &vec![deep; spp as usize], 2);
    let places = list(&mut b, &strips, 4);
    let short = |v: u32| [n(v, 2), vec![0; 2]].concat();
    let mut tags = vec![(256u32, 4u32, 1u32, n(w as u32, 4)), (257, 4, 1, n(h as u32, 4)), (258, 3, spp, bits), (259, 3, 1, short(1)), (262, 3, 1, short(if spp < 3 { 1 } else { 2 })), (273, 4, strips.len() as u32, places), (277, 3, 1, short(spp)), (278, 4, 1, n(per as u32, 4))];
    if spp % 2 == 0 {
        tags.push((338, 3, 1, short(2)));
    }
    let dir = b.len() as u32;
    b[4..8].copy_from_slice(&n(dir, 4));
    b.extend(n(tags.len() as u32, 2));
    tags.into_iter().for_each(|(t, f, c, v)| b.extend([n(t, 2), n(f, 2), n(c, 4), v].concat()));
    b.extend([0; 4]);
    b
}
#[test]
fn a_plain_tiff_is_read_by_ranges() {
    for (big, deep, spp, per) in [(false, 8, 3, 7), (true, 16, 3, 7), (false, 16, 4, 90), (true, 8, 4, 1), (false, 8, 1, 90), (true, 16, 2, 13)] {
        let b = tiff(120, 90, big, deep, spp, per);
        let r = from(&b, (120, 90), &Budget::for_host()).unwrap();
        for (i, p) in r.rgba().chunks_exact(4).enumerate() {
            let q = pixel(i % 120, i / 120, 120, 90);
            assert_eq!(p, if spp < 3 { [q[0], q[0], q[0], 255] } else { q }, "{big} {deep} {spp} {per} at {i}");
        }
        assert_eq!(decode_reduced_within(&b, (120, 90), &Budget::for_host()), Ok(r));
        for cut in 6..b.len().min(400) { // (the last four bytes name a second directory, two before them fill a short tag up)
            assert!(from(&b[..b.len() - 1 - cut], (120, 90), &Budget::for_host()).is_err(), "cut {cut}");
        }
    }
    within("a_plain_tiff_is_read_by_ranges", 300, 64, || tiff(5000, 2800, false, 8, 3, 1), |b| {
        assert!(b.len() > 40 << 20, "{}", b.len());
        let budget = show_on(PI);
        let (r, held) = peak_of(|| from(b, SCREEN, &budget));
        let r = r.unwrap();
        assert_eq!((r.denom, r.full), (3, (5000, 2800)));
        assert!(held <= 16 << 20, "{held}");
    });
}
#[test]
fn a_large_jpeg_is_read_by_ranges() {
    let make = || {
        // What a camera puts before the picture, and more of it: previews and notes in APP7 segments.
        let b = write(&Spec::new(2000, 1500, S420, photo));
        let note = [&[0xFF, 0xE7, 0xFF, 0xFF][..], &[0x5A; 65533]].concat();
        [&b[..2], &note.repeat(660), &b[2..]].concat()
    };
    within("a_large_jpeg_is_read_by_ranges", 300, 64, make, |b| {
        assert!(b.len() > 40 << 20, "{}", b.len());
        let budget = show_on(PI);
        let (r, held) = peak_of(|| from(b, SCREEN, &budget));
        let r = r.unwrap();
        eprintln!("file {}: at 1/{}, held {held}, work {}", b.len(), r.denom, budget.spent());
        assert_eq!((r.denom, r.full), (2, (2000, 1500)));
        assert!(held <= 16 << 20, "{held}");
    });
}

/// P26: a job nobody wants any more ends soon, whatever the format, and is not begun again smaller.
#[test]
fn a_job_nobody_wants_stops() {
    static ASKED: AtomicU32 = AtomicU32::new(0);
    use image::ImageFormat::*;
    let (w, h) = (1200, 900);
    let jpeg = |p| write(&Spec { progressive: p, refine: p, ..Spec::new(w, h, S420, photo) });
    for (name, b) in [("jpeg", jpeg(false)), ("jpeg progressive", jpeg(true)), ("png", by_image(Png, w, h)), ("interlaced", interlaced(w, h, |x, y| pixel(x, y, w, h))), ("gif", by_image(Gif, w, h)), ("bmp", bmp(w, h, false)), ("qoi", by_image(Qoi, w, h)), ("webp", by_image(WebP, w, h))] {
        let run = |stop: fn() -> bool| {
            ASKED.store(0, Relaxed);
            let budget = Budget::for_host().with_stop(stop);
            let r = from(&b, (w as u32, h as u32), &budget).map(|r| r.denom);
            (r, budget.spent(), ASKED.load(Relaxed))
        };
        let (r, all, asked) = run(|| {
            ASKED.fetch_add(1, Relaxed);
            false
        });
        assert_eq!(r, Ok(1), "{name}");
        assert!(asked >= 5, "{name}: asked {asked} times in {all}");
        let (r, some, asked) = run(|| ASKED.fetch_add(1, Relaxed) >= 2);
        assert_eq!((r, asked), (Err(Error::OverBudget(Limit::Stopped)), 3), "{name}: {some} of {all}");
    }
}
