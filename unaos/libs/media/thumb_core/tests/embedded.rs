// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-RAW-PREVIEW (LEDGER SR1610) and THUMB-EXIF-SMALL (SR1609): the pictures a camera writes inside its own files.
//! A RAW shows its preview from the preview's bytes, developed only when it has none that will do; a photo's embedded
//! picture answers at once when it covers the ask and has the photo's shape, upright, and is None for anything else.
//! Every file is written by the test: no real camera's file is in the tree (said in for-peter.md).

mod common;
#[path = "common/embed.rs"]
mod embed;
#[path = "../../pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use common::{Probe, TestHost};
use embed::{arw, exif};
use jpeg_synth::*;
use thumb_core::{Caps, Kind, ReadAt, Rgba, Thumb, Why, make, quick};

fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}
fn probe(b: Vec<u8>) -> Arc<Probe> {
    Probe::new(Arc::new(b), u64::MAX, flag())
}
fn shown(src: Arc<Probe>, caps: &Caps) -> Thumb {
    make(Kind::Picture, src, caps, &flag(), &mut TestHost::new())
}
fn pic(t: Thumb) -> Rgba {
    match t {
        Thumb::Still { pic, .. } => pic,
        o => panic!("{o:?}"),
    }
}
/// The small picture of a photo, alone.
fn alone(jpeg: Vec<u8>) -> Rgba {
    pic(shown(probe(jpeg), &Caps::HOST))
}
fn red(_: usize, x: usize, y: usize, _: usize, _: usize) -> u8 {
    // Component-blind: a picture unlike any grey ramp (Y, Cb and Cr alike).
    if (x / 40 + y / 40) % 2 == 0 { 60 } else { 200 }
}

// ---- RAW ----

#[test]
fn thumbraw_shows_its_preview_from_its_bytes_alone() {
    let j = write(&Spec::new(1616, 1080, S422, photo));
    let f = arw(3008, 2000, Some(&j));
    let (n, total) = (j.len() as u64, f.len() as u64);
    let src = probe(f);
    let t = pic(shown(src.clone(), &Caps::HOST));
    assert_eq!((t.w, t.h), (160, 106));
    assert_eq!(t, alone(j), "the preview's picture, as that JPEG alone shows");
    let read = src.bytes.load(Relaxed);
    println!("MEASURE RAW of {total} B: {read} B read (its head and a {n} B preview)");
    assert!(read <= Caps::HOST.head + n, "{read}");
}

#[test]
fn thumbraw_over_the_file_cap_still_shows_its_preview() {
    // An uncompressed RAW over every file cap: the caps bind what is read whole, never this road.
    let j = write(&Spec::new(1616, 1080, S420, photo));
    let f = arw(3008, 2000, Some(&j));
    let small = Caps { max_file: 1 << 20, jpeg_file: 4 << 20, ..Caps::HOST };
    assert!(f.len() as u64 > small.jpeg_file && f.len() as u64 > small.max_file);
    assert_eq!(pic(shown(probe(f), &small)), alone(j));
}

#[test]
fn thumbraw_is_developed_only_when_no_preview_will_do() {
    let (w, h) = (640, 480);
    let developed = pic(shown(probe(arw(w, h, None)), &Caps::HOST));
    assert_eq!((developed.w, developed.h), (160, 120));
    for (what, jpeg) in [
        ("broken", { let mut j = write(&Spec::new(640, 480, S420, red)); j.truncate(j.len() / 2); j }),
        ("not a JPEG", b"\xff\xd8\xff\xe0 nothing of the kind, and long enough to be one".to_vec()),
        ("smaller than the card asks", write(&Spec::new(100, 75, S420, red))),
        ("another shape (black bars)", write(&Spec::new(640, 360, S420, red))),
    ] {
        assert_eq!(pic(shown(probe(arw(w, h, Some(&jpeg))), &Caps::HOST)), developed, "{what}");
    }
    // Developing refused by its caps: the other-shaped preview is still the camera's picture, not nothing.
    let caps = Caps { max_pixels: 1000, ..Caps::HOST };
    let wide = write(&Spec::new(640, 360, S420, red));
    assert_eq!(pic(shown(probe(arw(w, h, Some(&wide))), &caps)), alone(wide));
    assert_eq!(shown(probe(arw(w, h, None)), &caps), Thumb::Nothing(Why::TooLarge));
}

#[test]
fn thumbraw_preview_stands_upright() {
    // The preview's own EXIF orientation (its JPEG names one).
    let j = write(&Spec { orientation: Some(6), ..Spec::new(1616, 1080, S420, photo) });
    let t = pic(shown(probe(arw(3008, 2000, Some(&j))), &Caps::HOST));
    assert_eq!((t.w, t.h), (80, 120));
    assert_eq!(t, alone(j));
    // The TIFF's, when the preview names none (IFD0's tag 274, its value patched in place).
    let j = write(&Spec::new(1616, 1080, S420, photo));
    let mut f = arw(3008, 2000, Some(&j));
    let e = (10..200).step_by(12).find(|&e| f[e..e + 2] == [0x12, 0x01]).expect("IFD0's orientation");
    f[e + 8] = 8;
    let (t, up) = (pic(shown(probe(f), &Caps::HOST)), alone(j));
    assert_eq!((t.w, t.h), (80, 120));
    // The fit differs by the turn; the corner says which way it stands.
    let corner = |r: &Rgba, x: u32, y: u32| { let o = ((y * r.w + x) * 4) as usize; [r.rgba[o] as i32, r.rgba[o + 1] as i32, r.rgba[o + 2] as i32] };
    let (a, b) = (corner(&t, 1, t.h - 2), corner(&up, 1, 1));
    assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 30), "orientation 8: the stored top left stands bottom left: {a:?} {b:?}");
}

/// STILL-TIFF (SR1702): a scan has no camera's preview; it is read whole, within the caps any picture has.
#[test]
fn thumbtiff_a_plain_one_is_its_picture() {
    let of = |n: &str| std::fs::read(format!("{}/../still_core/tests/fixtures/tiff/{n}.tif", env!("CARGO_MANIFEST_DIR"))).unwrap();
    for name in ["bit-group4", "cmyk", "tiled", "orient", "rgba16"] {
        let b = of(name);
        let src = probe(b.clone());
        let p = pic(shown(src.clone(), &Caps::HOST));
        let i = still_core::tiff::decode(&b, &still_core::tiff::desktop_room()).unwrap();
        let (w, h, px) = pixel_core::orient_rgba(i.width, i.height, &i.rgba, i.orientation);
        assert_eq!((p.w, p.h), (w, h), "{name}: smaller than the box, at its own size");
        assert!(p.rgba == px, "{name}");
        assert_eq!(src.bytes.load(Relaxed), b.len() as u64, "{name}: read once");
    }
    // Over a cap, of a kind not read, cut short: no picture, and no more read than the file.
    for (caps, why) in [(Caps { max_file: 1000, jpeg_file: 1000, ..Caps::HOST }, Why::TooLarge), (Caps { max_pixels: 1000, ..Caps::HOST }, Why::TooLarge)] {
        assert_eq!(shown(probe(of("tiled")), &caps), Thumb::Nothing(why));
    }
    assert_eq!(shown(probe(of("f32")), &Caps::HOST), Thumb::Nothing(Why::Unreadable));
    let b = of("tiled");
    assert_eq!(shown(probe(b[..b.len() / 2].to_vec()), &Caps::HOST), Thumb::Nothing(Why::Unreadable));
}

// ---- a photo's own small picture ----

fn first(b: Vec<u8>, at_least: (u32, u32)) -> Option<Rgba> {
    quick(Kind::Picture, probe(b), &Caps::HOST, at_least, &flag()).map(pic)
}

#[test]
fn thumbexif_a_covering_one_is_shown_at_once() {
    let small = write(&Spec::new(160, 120, S420, red));
    let f = exif(&write(&Spec::new(1600, 1200, S420, photo)), 1, Some(&small));
    let src = probe(f.clone());
    let t = quick(Kind::Picture, src.clone(), &Caps::HOST, (160, 120), &flag()).expect("shown at once");
    assert!(matches!(t, Thumb::Still { of: Some((1600, 1200)), length_ns: None, .. }), "it says the photo's size, not its own");
    let p = pic(t);
    assert_eq!(p, alone(small), "the embedded picture, not the photo's");
    assert!(src.bytes.load(Relaxed) <= 68 << 10, "{}", src.bytes.load(Relaxed));
    // The real road does not look at it.
    assert_ne!(pic(shown(probe(f), &Caps::HOST)), p);
}

#[test]
fn thumbexif_stands_upright_as_the_photo_does() {
    let small = write(&Spec::new(160, 120, S420, photo));
    let photo = write(&Spec::new(1600, 1200, S420, photo));
    for o in 1..=8u8 {
        let f = exif(&photo, o, Some(&small));
        let (q, real) = (first(f.clone(), (96, 72)).unwrap(), pic(shown(probe(f.clone()), &Caps::HOST)));
        assert_eq!((q.w, q.h), (real.w, real.h), "orientation {o}");
        // CARD-SIZE-QUICK (SR1825): the size said with it is the one the real picture says.
        let of = |t: Thumb| if let Thumb::Still { of, .. } = t { of } else { panic!("{t:?}") };
        let says = of(quick(Kind::Picture, probe(f.clone()), &Caps::HOST, (96, 72), &flag()).unwrap());
        assert_eq!((says, says), (of(shown(probe(f), &Caps::HOST)), Some(if o > 4 { (1200, 1600) } else { (1600, 1200) })), "orientation {o}");
        let mean = q.rgba.iter().zip(&real.rgba).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f64 / q.rgba.len() as f64;
        println!("MEASURE embedded against real, orientation {o}: {}x{} mean difference {mean:.2}", q.w, q.h);
        assert!(mean < 12.0, "orientation {o}: the same scene the same way up: {mean}");
    }
}

/// `jpeg` with `icc` in `n` segments straight after its SOI.
fn tagged(jpeg: &[u8], icc: &[u8], n: usize) -> Vec<u8> {
    let mut out = jpeg[..2].to_vec();
    for (k, part) in icc.chunks(icc.len().div_ceil(n)).enumerate() {
        out.extend([0xFF, 0xE2]);
        out.extend((part.len() as u16 + 16).to_be_bytes());
        out.extend(b"ICC_PROFILE\0");
        out.extend([k as u8 + 1, n as u8]);
        out.extend(part);
    }
    out.extend(&jpeg[2..]);
    out
}

/// THUMB-EXIF-COLOUR (LEDGER SR1788): the first quick picture is in the photo's colours, as the real one is.
#[test]
fn thumbexifcolour_the_quick_picture_is_converted() {
    let (wide, srgb) = (icc_core::kat::adobe_rgb_v2(), icc_core::kat::srgb_v2());
    // Coloured: a grey is the same grey in any profile.
    let small = write(&Spec::new(160, 120, S420, |c, x, _, _, _| [150, 100, 100 + (x / 2) as u8][c]));
    let photo = write(&Spec::new(1600, 1200, S420, photo));
    let plain = first(exif(&photo, 6, Some(&small)), (90, 120)).unwrap();
    let mut want = plain.clone();
    icc_core::apply_icc_to_srgb(&wide, &mut want.rgba).unwrap();
    assert_ne!(want, plain, "the control: the profile moves these colours");
    let q = |photo: &[u8], small: &[u8]| first(exif(photo, 6, Some(small)), (90, 120)).unwrap();
    for n in [1, 3] {
        assert!(q(&tagged(&photo, &wide, n), &small) == want, "in {n} segments");
    }
    assert!(q(&tagged(&photo, &srgb, 1), &tagged(&small, &wide, 1)) == want, "its own profile goes before the photo's");
    for icc in [srgb.clone(), b"not a profile".to_vec()] {
        assert!(q(&tagged(&photo, &icc, 1), &small) == plain);
    }
}

#[test]
fn thumbexif_anything_else_is_none() {
    let photo = write(&Spec::new(1600, 1200, S420, photo));
    let small = write(&Spec::new(160, 120, S420, red));
    assert!(first(exif(&photo, 1, Some(&small)), (96, 72)).is_some(), "the control");
    let mut broken = small.clone();
    broken.truncate(small.len() / 3);
    let wide = write(&Spec::new(160, 90, S420, red));
    for (what, f, box_) in [
        ("no EXIF at all", photo.clone(), (96, 72)),
        ("EXIF without one", exif(&photo, 6, None), (96, 72)),
        ("too small for the ask", exif(&photo, 1, Some(&small)), (320, 240)),
        ("broken", exif(&photo, 1, Some(&broken)), (96, 72)),
        ("not a JPEG", exif(&photo, 1, Some(b"nothing here")), (96, 72)),
        ("another shape", exif(&photo, 1, Some(&wide)), (96, 72)),
        ("its block cut short", exif(&photo, 1, Some(&small))[..400].to_vec(), (96, 72)),
        ("not a photo", common::png(64, 48), (24, 18)),
    ] {
        assert_eq!(first(f, box_), None, "{what}");
    }
    // A portrait photo needs the small one to cover it as it stands: 120 x 160 shown covers 90 x 120.
    assert!(first(exif(&photo, 6, Some(&small)), (160, 120)).is_some());
    // The other kinds have none.
    assert_eq!(quick(Kind::Film, probe(photo.clone()), &Caps::HOST, (24, 18), &flag()), None);
    // A lying length or place never reads outside the block, whatever its bytes say.
    let f = exif(&photo, 1, Some(&small));
    let mut s = 7u64;
    for _ in 0..600 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let mut m = f[..f.len().min(9000)].to_vec();
        m[2 + (s >> 9) as usize % 90] = s as u8;
        let _ = first(m, (96, 72));
    }
}

/// CARD-SIZE (LEDGER SR1785): the size a thumbnail says is the whole picture's, as it is shown.
#[test]
fn cardsize_the_shown_size_of_what_it_was_made_from() {
    let of = |b: Vec<u8>| match shown(probe(b), &Caps::HOST) {
        Thumb::Still { of, .. } => of,
        o => panic!("{o:?}"),
    };
    let j = write(&Spec::new(400, 300, S420, photo));
    for o in 1..=8u8 {
        let want = if o < 5 { (400, 300) } else { (300, 400) };
        assert_eq!(of(exif(&j, o, None)), Some(want), "orientation {o}");
    }
    assert_eq!(of(common::png(64, 48)), Some((64, 48)), "smaller than the box");
    // A RAW is the sensor's size, not its preview's, turned as it is shown.
    let j = |o| write(&Spec { orientation: Some(o), ..Spec::new(1616, 1080, S420, photo) });
    assert_eq!((of(arw(3008, 2000, Some(&j(1)))), of(arw(3008, 2000, Some(&j(6))))), (Some((3008, 2000)), Some((2000, 3008))));
}

/// THUMB-GLANCE (LEDGER SR1831): the size a head says is the one the picture made from the file has, whatever turns it, with a
/// small picture inside or without, from the head alone.
#[test]
fn thumbglance_says_the_size_before_there_is_a_picture() {
    let real = write(&Spec::new(1600, 1200, S420, photo));
    let small = write(&Spec::new(160, 120, S420, photo));
    let mut files = vec![("a photo", real.clone()), ("a PNG", common::png(700, 300)), ("a RAW", arw(3008, 2000, Some(&write(&Spec::new(1616, 1080, S420, photo)))))];
    for o in 1..=8u8 {
        files.push(("turned, nothing inside", exif(&real, o, None)));
        files.push(("turned, with a small one", exif(&real, o, Some(&small))));
    }
    files.push(("a TIFF on its side", std::fs::read(format!("{}/../still_core/tests/fixtures/tiff/orient.tif", env!("CARGO_MANIFEST_DIR"))).unwrap()));
    for (what, f) in files {
        let src = probe(f.clone());
        let g = thumb_core::glance(Kind::Picture, src.clone(), &Caps::HOST, (96, 72), &flag());
        assert!(src.bytes.load(Relaxed) <= 68 << 10, "{what}: {}", src.bytes.load(Relaxed));
        assert_eq!(g.first, quick(Kind::Picture, probe(f.clone()), &Caps::HOST, (96, 72), &flag()), "{what}: the same first picture");
        let Thumb::Still { pic, of, .. } = shown(probe(f), &Caps::HOST) else { panic!("{what}") };
        assert_eq!((g.size, g.size.is_some()), (of, true), "{what}");
        let (w, h) = g.size.unwrap();
        assert_eq!(thumb_core::scale::fitted(w, h, 160, 120), (pic.w, pic.h), "{what}: and the place it takes");
    }
    // What says no size: a film, a text, a photo cut short in its head.
    let none = thumb_core::Glance::default();
    assert_eq!(thumb_core::glance(Kind::Film, probe(real.clone()), &Caps::HOST, (96, 72), &flag()), none);
    for f in [b"Thursday\n".to_vec(), real[..100].to_vec(), Vec::new()] {
        assert_eq!(thumb_core::glance(Kind::Picture, probe(f), &Caps::HOST, (96, 72), &flag()), none);
    }
}
