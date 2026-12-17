// SPDX-License-Identifier: LGPL-3.0-or-later
//! JPEG-DCT-SCALE (LEDGER SR1490): thumb_core's JPEG road. A JPEG is decoded at 1/2, 1/4 or 1/8 (pixel_core
//! `decode_scaled`, the smallest still covering the box), so a photo far over the pixel cap gets its picture; its
//! caps are its own (the file, the coefficients, the scaled output). The card's picture keeps its character (C5:
//! within a measured bound of what the full road made), its orientation is handled exactly as the full road's (C3),
//! and a progressive file over the coefficient cap is words only (C6). JPEGs are written by the test (no fetched
//! files).

mod common;
#[path = "../../pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::TestHost;
use jpeg_synth::*;
use thumb_core::{Caps, Kind, ReadAt, Rgba, Thumb, Why, make, scale};

fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

fn thumb(bytes: Vec<u8>, caps: &Caps) -> Thumb {
    let src: Arc<dyn ReadAt> = Arc::new(bytes);
    make(Kind::Picture, src, caps, &flag(), &mut TestHost::new())
}

/// The road before SR1490: the full decode, then the same box scale.
fn full_road(bytes: &[u8], caps: &Caps) -> Thumb {
    match pixel_core::decode_first_frame(bytes) {
        Ok(img) if (img.width as u64) * (img.height as u64) <= caps.max_pixels => match scale::into_box(img.width, img.height, &img.rgba, caps.box_w, caps.box_h) {
            Some(pic) => Thumb::Still { pic, length_ns: None },
            None => Thumb::Nothing(Why::Unreadable),
        },
        Ok(_) | Err(pixel_core::Error::TooLarge) => Thumb::Nothing(Why::TooLarge),
        Err(_) => Thumb::Nothing(Why::Unreadable),
    }
}

fn pic(t: &Thumb) -> &Rgba {
    match t {
        Thumb::Still { pic, .. } => pic,
        o => panic!("{o:?}"),
    }
}

#[test]
fn amberthumbs_jpeg_100_megapixels_gets_a_picture() {
    let bytes = write(&Spec { dc_only: true, ..Spec::new(12000, 8334, S420, gradient) });
    let t = thumb(bytes.clone(), &Caps::HOST);
    let p = pic(&t);
    assert_eq!((p.w, p.h), (160, 111));
    // Before SR1490 it had none: the full road refuses it by the pixel cap.
    assert_eq!(full_road(&bytes, &Caps::HOST), Thumb::Nothing(Why::TooLarge));
}

#[test]
fn amberthumbs_jpeg_progressive_over_the_coefficient_cap_is_words() {
    // A progressive file keeps every coefficient (2 bytes a sample); a baseline one of the same size keeps one a block.
    let (w, h) = (1600, 1200);
    let caps = Caps { coef_bytes: (w * h) as u64, ..Caps::HOST };
    let prog = write(&Spec { progressive: true, ..Spec::new(w, h, S444, gradient) });
    assert_eq!(thumb(prog, &caps), Thumb::Nothing(Why::TooLarge));
    let base = write(&Spec::new(w, h, S444, gradient));
    assert!(matches!(thumb(base, &caps), Thumb::Still { .. }));
}

#[test]
fn amberthumbs_jpeg_orientation_as_the_full_road() {
    // C3: every EXIF orientation: the fast road's picture has the full road's layout (today neither road turns the
    // picture: both report the orientation, the card shows the stored layout; THUMB-ORIENTATION, owed).
    for o in 1..=8u8 {
        let bytes = write(&Spec { orientation: Some(o), ..Spec::new(1600, 1067, S420, photo) });
        assert_eq!(pixel_core::decode(&bytes).unwrap().orientation, o);
        let a = thumb(bytes.clone(), &Caps::HOST);
        let b = full_road(&bytes, &Caps::HOST);
        let (pa, pb) = (pic(&a), pic(&b));
        assert_eq!((pa.w, pa.h), (pb.w, pb.h), "orientation {o}");
        assert_eq!((pa.w, pa.h), (160, 106), "orientation {o}: the stored layout");
        // The same picture, not a turned one: the left-top and right-bottom corners agree within the C5 bound.
        let corner = |p: &Rgba, x: u32, y: u32| p.rgba[((y * p.w + x) * 4) as usize] as i32;
        for (x, y) in [(2, 2), (pa.w - 3, pa.h - 3)] {
            assert!((corner(pa, x, y) - corner(pb, x, y)).abs() <= 24, "orientation {o} at ({x}, {y})");
        }
    }
}

/// C5 as measured at SR1490 (content-sampling, max, mean): the 160-box picture after against before, per channel. The
/// means are the character (about 1; a 1-pixel chroma checker at 4:2:0 is 19, where the full road's fancy chroma
/// filter smears it); the maxima are hard edges (a 1/8 picture's block grid moves an edge by part of a pixel).
const C5: &[(&str, i32, f64)] = &[
    ("photo-420", 97, 1.090),
    ("photo-422", 99, 1.108),
    ("photo-440", 91, 1.061),
    ("photo-444", 94, 1.066),
    ("photo-grey", 37, 0.882),
    ("gradient-420", 164, 1.689),
    ("gradient-422", 165, 1.723),
    ("gradient-440", 163, 1.870),
    ("gradient-444", 169, 1.653),
    ("gradient-grey", 182, 1.432),
    ("checker-420", 58, 19.248),
    ("checker-422", 102, 1.235),
    ("checker-440", 100, 1.103),
    ("checker-444", 79, 0.753),
    ("checker-grey", 68, 0.076),
];

#[test]
fn amberthumbs_jpeg_card_picture_keeps_its_character() {
    // C5: the final 160-box picture, fast road against the full road, per channel: measured and pinned.
    let record = std::env::var_os("C5_RECORD").is_some();
    for (cn, content) in [("photo", photo as Content), ("gradient", gradient), ("checker", checker)] {
        for (sn, smp) in [("420", S420), ("422", S422), ("440", S440), ("444", S444), ("grey", GREY)] {
            let bytes = write(&Spec::new(1601, 1201, smp, content));
            let a = thumb(bytes.clone(), &Caps::HOST);
            let b = full_road(&bytes, &Caps::HOST);
            let (pa, pb) = (pic(&a), pic(&b));
            assert_eq!((pa.w, pa.h), (pb.w, pb.h));
            let (mut mx, mut sum) = (0i32, 0u64);
            for (x, y) in pa.rgba.iter().zip(&pb.rgba) {
                let d = (*x as i32 - *y as i32).abs();
                mx = mx.max(d);
                sum += d as u64;
            }
            let mean = sum as f64 / pa.rgba.len() as f64;
            let key = format!("{cn}-{sn}");
            if record {
                println!("    (\"{key}\", {mx}, {:.3}),", mean + 0.0005);
                continue;
            }
            println!("MEASURE C5 {key}: max {mx} mean {mean:.3}");
            let pin = C5.iter().find(|p| p.0 == key).unwrap_or_else(|| panic!("{key} not pinned"));
            assert!(mx <= pin.1 && mean <= pin.2, "{key}: max {mx} mean {mean:.3} past ({} / {})", pin.1, pin.2);
        }
    }
}
