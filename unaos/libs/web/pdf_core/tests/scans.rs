// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10658): good pictures larger than AETHER.ELF's room. A scan is shown from fewer samples, never left out:
//! the page drawn in that room is compared with the scan's own mean over each pixel of the page.

mod common;
#[path = "hostile/open.rs"]
mod open;
#[allow(dead_code)]
#[path = "../../../media/pixel_core/tests/common/jpeg_synth.rs"]
mod jpeg_synth;

use common::PdfBuilder;
use common::fax::ccitt_encode;
use common::mq::MqEnc;
use open::ROOM;
use pdf_core::render::{Rendered, TextLog};
use pdf_core::{Budget, Document};

/// A picture as rows of samples, `n` a pixel.
struct Scan {
    w: usize,
    h: usize,
    n: usize,
    rows: Vec<Vec<u8>>,
}

/// A page of A4 at `dpi`: lines of words of strokes a third of a millimetre wide, a grey photograph, a frame, some dust.
fn a4(dpi: usize, n: usize) -> Scan {
    let (w, h) = (dpi * 8268 / 1000, dpi * 11693 / 1000);
    let at = |x: usize, y: usize| {
        // Hundredths of an inch.
        let (a, b) = (x * 100 / dpi, y * 100 / dpi);
        let text = (100..700).contains(&a) && (100..700).contains(&b);
        let ink = text && b % 18 < 11 && (a * 7 + b / 18 * 13) % 61 > 11 && (a % 9 < 2 || b % 18 < 2 || b % 18 > 8);
        let frame = (60..66).contains(&a) || (1100..1106).contains(&b);
        let photo = (100..700).contains(&a) && (750..1050).contains(&b);
        let dust = (x * 31 + y * 17) % 9973 == 0;
        if photo { (30 + (a - 100) / 3) as u8 } else if ink || frame || dust { 0 } else { 255 }
    };
    let rows = (0..h)
        .map(|y| {
            (0..w)
                .flat_map(|x| {
                    let v = at(x, y);
                    // One bit: a photograph in dots.
                    let v = if n == 0 { if (v as usize) > (x * 5 + y * 3) % 16 * 16 { 255 } else { 0 } } else { v };
                    let c = [v, v.saturating_sub((x * 60 / w) as u8), v / 4 * 3 + 60];
                    (0..n.max(1)).map(move |i| c[i])
                })
                .collect()
        })
        .collect();
    Scan { w, h, n: n.max(1), rows }
}

impl Scan {
    /// 1 bit a pixel, black 0.
    fn bits(&self) -> Vec<u8> {
        self.rows.iter().flat_map(|r| r.chunks(8).map(|c| c.iter().enumerate().fold(0, |v, (i, &p)| v | (p >> 7) << (7 - i)))).collect()
    }
    fn black(&self) -> Vec<Vec<bool>> {
        self.rows.iter().map(|r| r.iter().map(|&p| p == 0).collect()).collect()
    }
    /// A generic region of template 0 (T.88 6.2), or by MMR, in a page of its own.
    fn jbig2(&self, mmr: bool) -> Vec<u8> {
        let be = |v: &[usize]| v.iter().flat_map(|&v| (v as u32).to_be_bytes()).collect::<Vec<u8>>();
        let seg = |num: u8, ty: u8, d: &[u8]| [&[0, 0, 0, num, ty, 0, 1][..], &be(&[d.len()]), d].concat();
        let mut region = be(&[self.w, self.h, 0, 0]);
        if mmr {
            region.extend([0, 1]);
            region.extend(ccitt_encode(&self.black(), -1, false, false, true));
        } else {
            region.extend([0, 0, 3, -1i8 as u8, -3i8 as u8, -1i8 as u8, 2, -2i8 as u8, -2i8 as u8, -2i8 as u8]);
            let (mut enc, mut cx) = (MqEnc::new(), vec![0u8; 1 << 16]);
            let none = vec![0u8; self.w + 8];
            let pad = |r: &Vec<u8>| [&[0; 4][..], &r.iter().map(|&p| (p == 0) as u8).collect::<Vec<_>>(), &[0; 4]].concat();
            let (mut two, mut one) = (none.clone(), none);
            for r in &self.rows {
                let row = pad(r);
                let (mut a, mut b, mut c) = (0usize, 0usize, 0usize);
                for x in 0..self.w {
                    // x-4..x-1 of this row, x-3..x+3 of the last, x-2..x+2 of the one before it.
                    if x == 0 {
                        b = (0..3).fold(0, |v, i| v << 1 | one[4 + i] as usize);
                        c = (0..2).fold(0, |v, i| v << 1 | two[4 + i] as usize);
                    }
                    b = (b << 1 | one[x + 7] as usize) & 127;
                    c = (c << 1 | two[x + 6] as usize) & 31;
                    // The four free pixels stand at bits 4, 10, 11 and 15.
                    let cx_ = a | (b & 1) << 4 | (b >> 1 & 31) << 5 | (b >> 6) << 10 | (c & 1) << 11 | (c >> 1 & 7) << 12 | (c >> 4) << 15;
                    enc.encode(&mut cx[cx_], row[x + 4]);
                    a = (a << 1 | row[x + 4] as usize) & 15;
                }
                (two, one) = (one, row);
            }
            region.extend(enc.flush());
        }
        [seg(0, 48, &[&be(&[self.w, self.h, 0, 0])[..], &[0, 0, 0]].concat()), seg(1, 38, &region), seg(2, 49, &[])].concat()
    }
    fn flat(&self) -> Vec<u8> {
        self.rows.concat()
    }
    /// PNG's Up filter before each row, and /DecodeParms for it.
    fn up(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (y, r) in self.rows.iter().enumerate() {
            out.push(2);
            out.extend(r.iter().enumerate().map(|(i, &v)| v.wrapping_sub(if y > 0 { self.rows[y - 1][i] } else { 0 })));
        }
        out
    }
    fn mean(&self, x: std::ops::Range<f64>, y: std::ops::Range<f64>, c: usize) -> f64 {
        let part = |r: &std::ops::Range<f64>, i: usize| (r.end.min(i as f64 + 1.0) - r.start.max(i as f64)).max(0.0);
        let (mut sum, mut area) = (0.0, 0.0);
        for j in y.start as usize..(y.end.ceil() as usize).min(self.h) {
            let py = part(&y, j);
            for i in x.start as usize..(x.end.ceil() as usize).min(self.w) {
                let p = part(&x, i) * py;
                sum += p * self.rows[j][i * self.n + c % self.n] as f64;
                area += p;
            }
        }
        sum / area
    }
}

fn zip(b: &[u8]) -> Vec<u8> {
    pixel_core::deflate::compress(b).unwrap()
}

fn page(s: &Scan, dict: &str, data: &[u8], w: f64, h: f64) -> Vec<u8> {
    let mut b = PdfBuilder::new(1);
    b.obj(1, "<</Type/Catalog/Pages 2 0 R>>")
        .obj(2, &format!("<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 {w} {h}]>>"))
        .obj(3, "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</a 5 0 R>>>>>>")
        .stream(4, "", format!("{w} 0 0 {h} 0 0 cm /a Do").as_bytes())
        .stream(5, &format!("/Subtype/Image/Width {}/Height {}{dict}", s.w, s.h), data);
    b.classic()
}

fn draw(b: &[u8], budget: &Budget, dpi: f64) -> Rendered {
    let d = Document::parse(b, budget).unwrap();
    let p = d.page(0).unwrap();
    p.render(&d, dpi, &mut TextLog::default()).unwrap()
}

/// The page `s` fills, drawn at `dpi` in AETHER.ELF's room, is the scan's own mean: over all its pixels to `most` of 255, and
/// over each 8 x 8 of them (where a pixel's place counts for less) to 40.
fn like(name: &str, s: &Scan, b: &[u8], dpi: f64, most: f64) {
    like_in(&ROOM, name, s, b, dpi, most);
}

fn like_in(room: &Budget, name: &str, s: &Scan, b: &[u8], dpi: f64, most: f64) {
    let r = draw(b, room, dpi);
    assert!(r.refused.is_empty(), "{name}: {:?}", r.refused);
    let (w, h) = (r.pixmap.w, r.pixmap.h);
    let (sx, sy) = (s.w as f64 / w as f64, s.h as f64 / h as f64);
    let (mut sum, mut worst, mut dark) = (0.0, 0f64, 0);
    for by in (0..h - 8).step_by(8) {
        for bx in (0..w - 8).step_by(8) {
            let mut block = [0.0; 3];
            for (x, y) in (0..64).map(|i| (bx + i % 8, by + i / 8)) {
                let px = &r.pixmap.data[(y * w + x) * 4..][..3];
                dark += (px[0] < 128) as usize;
                for c in 0..3 {
                    let want = s.mean(x as f64 * sx..(x + 1) as f64 * sx, y as f64 * sy..(y + 1) as f64 * sy, c);
                    sum += (px[c] as f64 - want).abs();
                    block[c] += px[c] as f64 - want;
                }
            }
            worst = block.iter().fold(worst, |m, d| m.max(d.abs() / 64.0));
        }
    }
    let mean = sum / (w / 8 * 8 * (h / 8) * 8 * 3) as f64;
    eprintln!("{name}: {} bytes, {}x{} shown {w}x{h}, off by {mean:.1} a pixel, {worst:.1} the worst 8 x 8, {dark} dark", b.len(), s.w, s.h);
    assert!(mean <= most && worst <= 40.0 && dark > w * h / 50, "{name}: off by {mean} a pixel, {worst} the worst 8 x 8, {dark} dark");
}

const GREY1: &str = "/ColorSpace/DeviceGray/BitsPerComponent 1";

fn scanned(dpi: usize) {
    let s = a4(dpi, 0);
    let at = |dict: &str, data: &[u8]| page(&s, dict, data, 595.0, 842.0);
    let fax = |k: i64| at(&format!("{GREY1}/Filter/CCITTFaxDecode/DecodeParms<</K {k}/Columns {}>>", s.w), &ccitt_encode(&s.black(), k, false, false, true));
    for (name, b) in [
        ("G4 fax", fax(-1)),
        ("G3 fax", fax(0)),
        ("JBIG2", at(&format!("{GREY1}/Filter/JBIG2Decode"), &s.jbig2(false))),
        ("JBIG2 by MMR", at(&format!("{GREY1}/Filter/JBIG2Decode"), &s.jbig2(true))),
        ("Flate, 1 bit", at(&format!("{GREY1}/Filter/FlateDecode"), &zip(&s.bits()))),
    ] {
        like(&format!("{name}, {dpi} dpi"), &s, &b, 96.0, 14.0);
    }
    let s = a4(dpi, 1);
    let up = format!("/ColorSpace/DeviceGray/BitsPerComponent 8/Filter/FlateDecode/DecodeParms<</Predictor 12/Columns {}>>", s.w);
    like(&format!("Flate, grey, {dpi} dpi"), &s, &page(&s, &up, &zip(&s.up()), 595.0, 842.0), 96.0, 14.0);
}

#[test]
fn a_scan_of_200_dpi_is_shown() {
    scanned(200);
}

#[test]
fn a_scan_of_300_dpi_is_shown() {
    scanned(300);
}

#[test]
fn a_scan_of_600_dpi_is_shown() {
    scanned(600);
}

#[test]
fn a_colour_scan_and_a_screenshot_are_shown() {
    let rgb = "/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/FlateDecode";
    for dpi in [200, 300] {
        let s = a4(dpi, 3);
        like(&format!("Flate, RGB, {dpi} dpi"), &s, &page(&s, rgb, &zip(&s.flat()), 595.0, 842.0), 96.0, 14.0);
    }
    let mut s = a4(233, 3);
    (s.w, s.h) = (1920, 1080);
    s.rows.truncate(1080);
    s.rows.iter_mut().for_each(|r| r.truncate(1920 * 3));
    for (w, h) in [(960.0, 540.0), (480.0, 270.0), (1200.0, 675.0)] {
        like(&format!("a screenshot on {w} points"), &s, &page(&s, rgb, &zip(&s.flat()), w, h), 96.0, 14.0);
    }
    // One for one on 1920 x 1080: that canvas is 8.3 MB of the 10.5 there are to draw with in AETHER.ELF's room, and painting a
    // picture that covers it takes 2.1 more. There it is not drawn, and named (QUEUE PDFWIDECANVAS; the program's window is 288
    // pixels wide at most). It is judged in a document's largest room.
    let b = page(&s, rgb, &zip(&s.flat()), 1440.0, 810.0);
    assert_eq!(draw(&b, &ROOM, 96.0).refused, ["budget"]);
    like_in(&Budget::of_room(32 << 20, 8 << 20, 128 << 10), "a screenshot on 1440 points", &s, &b, 96.0, 14.0);
}

/// What cannot be decoded is a grey box and is named: nothing is left out without a mark.
#[test]
fn a_picture_that_cannot_be_drawn_is_a_box() {
    let s = Scan { w: 40, h: 40, n: 1, rows: vec![] };
    let grey = "/ColorSpace/DeviceGray/BitsPerComponent 8";
    for (dict, data, why) in [
        (format!("{grey}/Filter/FlateDecode"), &b"\x07\xFFnot zlib"[..], "image data"),
        (format!("{grey}/Filter/DCTDecode"), b"\xFF\xD8 not a jpeg", "DCTDecode"),
        (format!("{grey}/Filter/JPXDecode"), b"not a codestream", "JPXDecode"),
        ("/ColorSpace/DeviceGray/BitsPerComponent 9".into(), b"abc", "image bits per component"),
        ("/BitsPerComponent 8".into(), b"abc", "image colour space"),
        (format!("{grey}/Filter/Unknown"), b"abc", ""),
    ] {
        let r = draw(&page(&s, &dict, data, 40.0, 40.0), &ROOM, 72.0);
        assert_eq!(r.refused.len(), 1, "{dict}: {:?}", r.refused);
        assert!(why.is_empty() || r.refused == [why], "{dict}: {:?}", r.refused);
        let px = &r.pixmap.data[(20 * 40 + 20) * 4..][..3];
        assert!(px[0] < 250 && px[0] == px[1] && px[1] == px[2], "{dict}: {px:?}");
    }
    // One the work ends in the middle of: not the part that came, but the box.
    let s = a4(300, 3);
    let b = page(&s, "/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/FlateDecode", &zip(&s.flat()), 595.0, 842.0);
    let mut less = ROOM;
    (less.draw.work, less.pictures) = (150_000_000, 0);
    let r = draw(&b, &less, 96.0);
    assert_eq!(r.refused, ["image too large"]);
    for y in [10, 500, 1100] {
        let px = &r.pixmap.data[(y * r.pixmap.w + 400) * 4..][..3];
        assert!(px[0] < 250 && px == &r.pixmap.data[..3], "row {y}: {px:?}");
    }
}

/// A4 at 600 dpi in colour, 104 MB of samples and in four inks 139: all of it is there, from fewer samples.
#[test]
fn a_colour_scan_of_600_dpi_is_shown_whole() {
    let s = a4(600, 3);
    let rgb = "/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/FlateDecode";
    for (name, dict, data) in [
        ("Flate, RGB, 600 dpi", rgb.to_string(), zip(&s.flat())),
        ("Flate, RGB, Up, 600 dpi", format!("{rgb}/DecodeParms<</Predictor 12/Colors 3/Columns {}>>", s.w), zip(&s.up())),
    ] {
        let b = page(&s, &dict, &data, 595.0, 842.0);
        let t = std::time::Instant::now();
        draw(&b, &ROOM, 96.0);
        eprintln!("{name}: drawn in {} ms", t.elapsed().as_millis());
        like(name, &s, &b, 96.0, 14.0);
    }
    // Four inks, each its own: only that the picture is whole, the same on its last rows as a small one of the same colours.
    let ink = |w: usize, h: usize| (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 200 / w) as u8, (y * 200 / h) as u8, 40, 10])).collect::<Vec<u8>>();
    let drawn = |w: usize, h: usize| {
        let mut up = Vec::new();
        for (y, r) in ink(w, h).chunks(4 * w).enumerate() {
            up.push(2);
            up.extend(r.iter().enumerate().map(|(i, &v)| v.wrapping_sub(if y > 0 { ((if i % 4 == 1 { (y - 1) * 200 / h } else { v as usize }) & 255) as u8 } else { 0 })));
        }
        let s = Scan { w, h, n: 4, rows: vec![] };
        let b = page(&s, &format!("/ColorSpace/DeviceCMYK/BitsPerComponent 8/Filter/FlateDecode/DecodeParms<</Predictor 12/Colors 4/Columns {w}>>"), &zip(&up), 595.0, 842.0);
        let t = std::time::Instant::now();
        let r = draw(&b, &ROOM, 96.0);
        eprintln!("{w}x{h} in four inks: {} ms", t.elapsed().as_millis());
        assert!(r.refused.is_empty(), "{:?}", r.refused);
        r.pixmap
    };
    let (large, small) = (drawn(4960, 7015), drawn(794, 1123));
    let off = large.data.iter().zip(&small.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!((large.w, large.h) == (small.w, small.h) && off <= 6, "off by {off}");
}

/// A progressive JPEG of 12 megapixels, as cameras and the web make them, is shown smaller. Needs the reader of exec-pixelsize
/// (QUEUE row PDFJPEGWORK): judged as soon as that is in the tree.
#[test]
fn a_progressive_jpeg_of_12_megapixels_is_shown() {
    if cfg!(not(feature = "joined-pixelsize")) {
        // Not `println!`, which the test harness keeps to itself when nothing fails.
        let _ = std::io::Write::write_all(&mut std::io::stdout(), concat!("NOT RUN pdf_core::a_progressive_jpeg_of_12_megapixels_is_shown: pixel_core reads a JPEG at a reduced scale only on exec-pixelsize", "\n").as_bytes());
        return;
    }
    use jpeg_synth::{S420, Spec, photo, write};
    let (w, h) = (4000, 3000);
    let at = |progressive| {
        let s = Scan { w, h, n: 3, rows: vec![] };
        let jpeg = write(&Spec { progressive, ..Spec::new(w, h, S420, photo) });
        let r = draw(&page(&s, "/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode", &jpeg, 600.0, 450.0), &ROOM, 96.0);
        assert!(r.refused.is_empty(), "progressive {progressive}: {:?}", r.refused);
        r.pixmap
    };
    // The same picture in one scan, which is read a row of blocks at a time, is what it is held to.
    let (one, many) = (at(false), at(true));
    let off = one.data.iter().zip(&many.data).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f64 / one.data.len() as f64;
    let spread = many.data.chunks(4).map(|p| p[1]).max().unwrap() - many.data.chunks(4).map(|p| p[1]).min().unwrap();
    eprintln!("progressive, 12 Mpx: off by {off:.2} a sample");
    assert!(off <= 6.0 && spread > 100, "off by {off}, spread {spread}");
}

/// The largest picture there is, on one point of the page: its sums do not run over.
#[test]
fn a_picture_shrunk_to_a_point() {
    let s = Scan { w: 1 << 14, h: 1 << 14, n: 1, rows: vec![] };
    for (dict, byte) in [("/ImageMask true", 0), ("/ImageMask true/Decode[1 0]", 255), ("/ColorSpace/DeviceGray/BitsPerComponent 1", 0)] {
        let b = page(&s, &format!("{dict}/Filter/FlateDecode"), &zip(&vec![byte; 1 << 25]), 1.0, 1.0);
        for budget in [ROOM, Budget::for_host()] {
            let r = draw(&b, &budget, 72.0);
            assert_eq!((r.refused, &r.pixmap.data[..]), (vec![], &[0, 0, 0, 255][..]), "{dict}");
        }
    }
}

/// A picture whose data ends early is shown as far as it came, the rest grey, and named: it is not taken for the whole.
#[test]
fn a_picture_cut_short_is_named() {
    let s = a4(100, 1);
    let one = a4(100, 0);
    let cut = |v: Vec<u8>| v[..v.len() / 2].to_vec();
    let fax = |end| ccitt_encode(&one.black(), -1, false, false, end);
    let k = format!("{GREY1}/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns {}>>", one.w);
    let grey = "/ColorSpace/DeviceGray/BitsPerComponent 8";
    let drawn = |s: &Scan, dict: &str, data: &[u8]| {
        let r = draw(&page(s, dict, data, 595.0, 842.0), &ROOM, 72.0);
        let last = r.pixmap.data[r.pixmap.data.len() - 4 * 300];
        (r.refused, last)
    };
    for (name, s, dict, whole) in [
        ("raw", &s, grey.to_string(), s.flat()),
        ("flate", &s, format!("{grey}/Filter/FlateDecode"), zip(&s.flat())),
        ("fax", &one, k.clone(), fax(true)),
    ] {
        assert_eq!(drawn(s, &dict, &whole).0, Vec::<&str>::new(), "{name}, whole");
        let (refused, last) = drawn(s, &dict, &cut(whole));
        assert_eq!(refused, ["picture incomplete"], "{name}");
        assert!((120..=136).contains(&last), "{name}: {last} in the last row");
    }
    // A fax that ends with its own mark has white rows after it: that is how it is written, and nothing is missing.
    let mut few = a4(100, 0);
    few.rows.truncate(300);
    let short = ccitt_encode(&few.black(), -1, false, false, true);
    assert_eq!(drawn(&one, &k, &short), (vec![], 255));
    // A wrong code in the middle.
    let mut bad = fax(true);
    let mid = bad.len() / 2;
    bad[mid..mid + 40].fill(0);
    assert_eq!(drawn(&one, &k, &bad).0, ["picture incomplete"]);
}

/// A mask that is not applied is named: what it was to hide is seen.
#[test]
fn a_mask_that_is_ignored_is_named() {
    let s = a4(20, 1);
    let grey = "/ColorSpace/DeviceGray/BitsPerComponent 8";
    for (mask, named) in [("", false), ("/Mask[0 9]", true), ("/Mask 4 0 R", true), ("/SMask 5 0 R/Mask[0 9]", false), ("/SMask 6 0 R", true)] {
        let mut b = PdfBuilder::new(1);
        b.obj(1, "<</Type/Catalog/Pages 2 0 R>>").obj(2, "<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 40 40]>>");
        b.obj(3, "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</a 7 0 R>>>>>>").stream(4, "", b"40 0 0 40 0 0 cm /a Do");
        b.stream(5, &format!("/Subtype/Image/Width {}/Height {}{grey}", s.w, s.h), &s.flat());
        b.stream(6, "/Subtype/Image/Width 0/Height 9", b"");
        b.stream(7, &format!("/Subtype/Image/Width {}/Height {}{grey}{mask}", s.w, s.h), &s.flat());
        let r = draw(&b.classic(), &ROOM, 72.0);
        assert_eq!(r.refused, if named { vec!["picture mask"] } else { vec![] }, "{mask}");
    }
}
