// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THUMB-PDF (LEDGER SR1642): PDFs through the ONE thumbnail service: the first page with this machine's own faces, the
//! deadline on a page that never ends, and three scans at once within the one memory budget. Written here.

#[path = "../../../unaos/libs/web/pdf_core/tests/common/mod.rs"]
#[allow(dead_code)]
mod pdfkit;
#[path = "../../../unaos/libs/media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::path::Path;
use std::time::{Duration, Instant};

use matrix::thumbs::{Config, Thumbs};
use pdfkit::PdfBuilder;
use usage_core::card::{Ask, Preview, PreviewKind, Previews, kind_of};

const LONG: Duration = Duration::from_secs(120);

fn ask(path: &str) -> Ask {
    Ask { path: path.into(), kind: kind_of(path).unwrap(), max_w: 160, max_h: 120, max_bytes: 2048, max_lines: 6 }
}
/// Ask for all of them until none is Pending, each round a frame pass.
fn answers(t: &mut Thumbs, asks: &[Ask]) -> Vec<Preview> {
    let start = Instant::now();
    loop {
        t.pass();
        let p: Vec<Preview> = asks.iter().map(|a| t.preview(a)).collect();
        if p.iter().all(|p| *p != Preview::Pending) || start.elapsed() > LONG {
            return p;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn pdf(at: &Path, media: &str, content: &[u8], image: Option<(&str, &[u8])>) {
    let mut b = PdfBuilder::new(1);
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>").obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    b.obj(3, &format!("<< /Type /Page /Parent 2 0 R /MediaBox [{media}] /Resources << /Font << /F1 5 0 R >> /XObject << /I 6 0 R >> >> /Contents 4 0 R >>"));
    b.stream(4, "", content).obj(5, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    if let Some((d, bytes)) = image {
        b.stream(6, d, bytes);
    }
    std::fs::write(at, b.classic()).unwrap();
}

#[test]
fn thumbpdf_host_first_page() {
    let t = tempfile::tempdir().unwrap();
    pdf(&t.path().join("letter.pdf"), "0 0 612 792", b"BT /F1 40 Tf 60 400 Td (A letter, with its fonts left out) Tj ET", None);
    let mut th = Thumbs::new(t.path().to_path_buf(), Config::default());
    let a = ask("/letter.pdf");
    assert_eq!(a.kind, PreviewKind::Page);
    match &answers(&mut th, &[a])[0] {
        Preview::Still { still, length_ns: None } => {
            assert_eq!((still.w, still.h), (93, 120));
            assert!(still.rgba.chunks(4).any(|p| p[0] < 160), "a line of large letters is on it");
        }
        // A machine with no fonts at all: the icon, never a blank sheet.
        p => assert!(*p == Preview::None && text_host_has_no_sans(), "{p:?}"),
    }
}
fn text_host_has_no_sans() -> bool {
    thumb_core::Host::faces(&mut matrix::thumbs::HostDecoders).sans.is_none()
}

/// 300,000 operators read nothing; the deadline still ends them, and the answer is kept.
#[test]
fn thumbpdf_host_deadline_reaches_a_page_that_only_draws() {
    let t = tempfile::tempdir().unwrap();
    pdf(&t.path().join("map.pdf"), "0 0 612 792", &b"0 0 612 792 re f ".repeat(200_000), None);
    let deadline = Duration::from_millis(300);
    let mut th = Thumbs::new(t.path().to_path_buf(), Config { deadline, ..Config::default() });
    let start = Instant::now();
    assert_eq!(answers(&mut th, &[ask("/map.pdf")]), [Preview::None]);
    let st = th.stats();
    assert_eq!((st.runs, st.timed_out), (1, 1), "after {:?}", start.elapsed());
    assert_eq!(answers(&mut th, &[Ask { max_w: 80, ..ask("/map.pdf") }]), [Preview::None]);
    assert_eq!(th.stats().runs, 1, "it would cost as much again");
}

/// Three scans wanted at once: all three are shown, and together they never pass the budget of one maker.
#[test]
fn thumbpdf_host_scans_within_the_one_budget() {
    let t = tempfile::tempdir().unwrap();
    let (w, h) = (2016usize, 1512usize);
    let jpeg = jpeg_synth::write(&jpeg_synth::Spec { dc_only: true, progressive: true, ..jpeg_synth::Spec::new(w, h, jpeg_synth::S420, jpeg_synth::gradient) });
    let dict = format!("/Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode");
    let asks: Vec<Ask> = (0..3).map(|i| format!("/scan{i}.pdf")).map(|p| {
        pdf(&t.path().join(&p[1..]), "0 0 792 594", b"q 792 0 0 594 0 0 cm /I Do Q", Some((&dict, &jpeg)));
        ask(&p)
    }).collect();
    let mut th = Thumbs::new(t.path().to_path_buf(), Config { workers: 3, hold_bytes: 150 << 20, deadline: LONG, ..Config::default() });
    assert!(answers(&mut th, &asks).iter().all(|p| matches!(p, Preview::Still { still, .. } if (still.w, still.h) == (160, 120))));
    let (most, may) = th.service().held();
    assert!(most > 64 << 20 && most <= may, "{most} of {may}");
}

/// THUMB-HOST-CODECS (LEDGER SR1643): the films Matrix by itself had no decoder for, and showed as words: AV1 (WPT's) and
/// HEVC (one hand-assembled 64 x 48 picture, gneiss_pal's own fixture, put in an MP4 here).
#[test]
fn thumbhostcodecs_posters_for_av1_and_hevc() {
    use gneiss_pal::dsp::demux::{Timebase, build, heif};
    let t = tempfile::tempdir().unwrap();
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../unaos/libs/media/demux_core/tests/data/wpt/av1.mp4"), t.path().join("av1.mp4")).unwrap();
    let still = gneiss_pal::dsp::image::heic_kat::pcm_heic();
    let h = heif::parse_heif(&still).unwrap();
    let item = h.item(h.primary).unwrap();
    let (w, ht) = item.ispe.unwrap();
    let tb = Timebase { num: 1, den: 1000 };
    let spec = build::coded_video_spec(1, *b"hvc1", Some(*b"hvcC"), item.hvcc.clone().unwrap(), w as u16, ht as u16, tb);
    let film = build::mp4(&[build::coded_video_track(spec, tb, [(true, h.data(&still, item).unwrap(), 0, 0)])], &Default::default());
    std::fs::write(t.path().join("hevc.mp4"), film).unwrap();
    let mut th = Thumbs::new(t.path().to_path_buf(), Config { deadline: LONG, ..Config::default() });
    let p = answers(&mut th, &[ask("/av1.mp4"), ask("/hevc.mp4")]);
    assert!(matches!(&p[0], Preview::Still { still, length_ns: Some(_) } if still.w == 160 || still.h == 120), "AV1: {:?}", p[0]);
    let want = gneiss_pal::dsp::image::decode_heif(&still).unwrap();
    match &p[1] {
        Preview::Still { still, .. } => {
            assert_eq!((still.w, still.h), (want.width, want.height));
            let off = still.rgba.iter().zip(&want.rgba).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(off <= 24, "the picture itself: {off}");
        }
        p => panic!("HEVC: {p:?}"),
    }
}

/// THUMB-HEIC (LEDGER SR1680): a phone's photo through the service: the small picture stored in it, said to be that, and
/// a photo without one made from its tiles; neither had a kind before.
#[test]
fn thumbheic_host_shows_a_phones_photo() {
    use gneiss_pal::dsp::demux::heif::build;
    use gneiss_pal::dsp::image::heic_kat::tile;
    let t = tempfile::tempdir().unwrap();
    let mut items = vec![build::ItemSpec { kind: *b"grid", data: build::grid_data(4, 4, 250, 190), props: vec![build::ispe(250, 190), build::irot(3)], dimg: (2..18).collect(), construction: 1 }];
    items.extend((0..16).map(|i| tile(i % 2 == 0, vec![])));
    std::fs::write(t.path().join("plain.heic"), build::still(1, &items)).unwrap();
    items.push(tile(true, vec![]));
    std::fs::write(t.path().join("small.HEIC"), build::still_with_small(1, &items, &[(18, 1)])).unwrap();
    let caps = thumb_core::Caps { box_w: 64, box_h: 48, ..thumb_core::Caps::HOST };
    let mut th = Thumbs::new(t.path().to_path_buf(), Config { caps, deadline: LONG, ..Config::default() });
    let p = answers(&mut th, &[ask("/plain.heic"), ask("/small.HEIC")]);
    assert!(matches!(&p[0], Preview::Still { still, length_ns: None } if (still.w, still.h) == (36, 48)), "{:?}", p[0]);
    assert!(matches!(&p[1], Preview::Stored(still) if (still.w, still.h) == (36, 48)), "{:?}", p[1]);
    assert!(!th.more(&ask("/small.HEIC")), "it is the final one");
    // From the cache as it was made.
    let small = Ask { max_w: 30, ..ask("/small.HEIC") };
    assert!(matches!(&answers(&mut th, &[small])[0], Preview::Stored(still) if still.w == 30));
    assert_eq!(th.stats().runs, 2);
}
