// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PDFRANGES (LEDGER SR10656): a document read from its file by ranges, in AETHER.ELF's room. What is held does not grow with
//! the file, what is read of it is what a page needs, a file that lies is read a bounded number of times, and what is drawn is
//! what a document held whole draws.

mod common;
#[path = "common/counted.rs"]
mod counted;
mod hostile;
#[allow(dead_code)]
#[path = "../../../media/pixel_core/tests/common/jpeg_synth.rs"]
mod jpeg_synth;

use counted::peak;
use hostile::Contents;
use hostile::open::ROOM;
use jpeg_synth::{GREY, S420, Spec, noise, photo, write};
use pdf_core::crypt::Cipher;
use pdf_core::font::{Fallback, GlyphSink};
use pdf_core::render::{Rendered, TextLog};
use pdf_core::source::Source;
use pdf_core::{Budget, Document, Error};
use std::cell::Cell;
use std::rc::Rc;

/// A file on a disk: its bytes are given in pieces only, and counted.
struct Disk<F: Fn(u64, &mut [u8]) -> bool> {
    len: u64,
    read: Rc<Cell<u64>>,
    at: F,
}

impl<F: Fn(u64, &mut [u8]) -> bool> Source for Disk<F> {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, at: u64, out: &mut [u8]) -> bool {
        assert!(at + out.len() as u64 <= self.len && out.len() <= 32 << 10, "{} bytes at {at}", out.len());
        self.read.set(self.read.get() + out.len() as u64);
        (self.at)(at, out)
    }
}

fn disk(b: Vec<u8>) -> Box<dyn Source> {
    Box::new(Disk { len: b.len() as u64, read: Rc::default(), at: move |at, out: &mut [u8]| {
        out.copy_from_slice(&b[at as usize..][..out.len()]);
        true
    } })
}

fn draw(d: &Document, i: usize, dpi: f64) -> Rendered {
    d.page(i).unwrap().render(d, dpi, &mut TextLog::default()).unwrap()
}

/// Pieces of a file, each at its place, blanks between them.
#[derive(Default)]
struct Pieces(Vec<(u64, Rc<Vec<u8>>)>);

impl Pieces {
    fn put(&mut self, at: u64, b: impl Into<Rc<Vec<u8>>>) -> u64 {
        let b = b.into();
        let end = at + b.len() as u64;
        assert!(self.0.last().is_none_or(|(a, b)| a + b.len() as u64 <= at));
        self.0.push((at, b));
        end
    }
    fn open(self, len: u64) -> (Box<dyn Source>, Rc<Cell<u64>>) {
        let read = Rc::new(Cell::new(0));
        let at = move |at: u64, out: &mut [u8]| {
            out.fill(b' ');
            let mut i = self.0.partition_point(|(a, b)| a + b.len() as u64 <= at);
            while let Some((a, b)) = self.0.get(i).filter(|(a, _)| *a < at + out.len() as u64) {
                let (from, to) = (at.max(*a), (at + out.len() as u64).min(a + b.len() as u64));
                out[(from - at) as usize..(to - at) as usize].copy_from_slice(&b[(from - a) as usize..(to - a) as usize]);
                i += 1;
            }
            true
        };
        (Box::new(Disk { len, read: read.clone(), at }), read)
    }
}

/// Objects at `offs`, 1 the first, and the end of the file.
fn table(offs: &[u64], xref: u64, more: &str) -> Vec<u8> {
    let rows: String = offs.iter().map(|o| format!("{o:010} 00000 n \n")).collect();
    let n = offs.len() + 1;
    format!("xref\n0 {n}\n0000000000 65535 f \n{rows}trailer\n<</Size {n}/Root 1 0 R{more}>>\nstartxref\n{xref}\n%%EOF\n").into_bytes()
}

const MIB: usize = 1 << 20;

/// Five hundred A4 scans in 300 MB, read as from a disk: page 1, 250 and 500 are shown, each itself, and the most that is ever
/// held is the same as for a file of one such page.
#[test]
fn a_file_of_300_megabytes_is_shown() {
    let (w, h) = (1654, 2339);
    let jpeg = Rc::new(write(&Spec { quality: 85, ..Spec::new(w, h, S420, photo) }));
    let n = 500u64;
    let each = (300 * MIB as u64 / n + 1).max(jpeg.len() as u64 + 2048);
    let mut p = Pieces::default();
    let mut offs = vec![0u64; 2 + n as usize / 50 + 3 * n as usize];
    let mut at = p.put(0, b"%PDF-1.7\n".to_vec());
    let mut add = |p: &mut Pieces, num: usize, at: u64, body: &[u8]| {
        offs[num - 1] = at;
        p.put(at, [format!("{num} 0 obj\n").as_bytes(), body].concat())
    };
    at = add(&mut p, 1, at, b"<</Type/Catalog/Pages 2 0 R>>\nendobj\n");
    let kids = |r: std::ops::Range<u64>, by: u64, from: u64| r.map(|i| format!("{} 0 R ", from + by * i)).collect::<String>();
    at = add(&mut p, 2, at, format!("<</Type/Pages/Count {n}/MediaBox[0 0 595 842]/Kids[{}]>>\nendobj\n", kids(0..n / 50, 1, 3)).as_bytes());
    let first = 3 + n / 50;
    for i in 0..n / 50 {
        at = add(&mut p, 3 + i as usize, at, format!("<</Type/Pages/Parent 2 0 R/Count 50/Kids[{}]>>\nendobj\n", kids(i * 50..i * 50 + 50, 3, first)).as_bytes());
    }
    for i in 0..n {
        let (num, mut at) = ((first + 3 * i) as usize, 65_536 + i * each);
        at = add(&mut p, num, at, format!("<</Type/Page/Parent {} 0 R/Contents {} 0 R/Resources<</XObject<</a {} 0 R>>>>>>\nendobj\n", 3 + i / 50, num + 1, num + 2).as_bytes());
        // The scan, and a square that says which page it is.
        let c = format!("q 595 0 0 842 0 0 cm /a Do Q {} g 20 20 50 50 re f", i as f64 / n as f64);
        at = add(&mut p, num + 1, at, format!("<</Length {}>>stream\n{c}\nendstream\nendobj\n", c.len()).as_bytes());
        at = add(&mut p, num + 2, at, format!("<</Subtype/Image/Width {w}/Height {h}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length {}>>stream\n", jpeg.len()).as_bytes());
        at = p.put(at, jpeg.clone());
        p.put(at, b"\nendstream\nendobj\n".to_vec());
    }
    let xref = 65_536 + n * each;
    let len = p.put(xref, table(&offs, xref, ""));
    let (src, read) = p.open(len);
    assert!(len >= 300 * MIB as u64, "{len}");

    let (d, held) = peak(|| Document::parse_source(src, b"", &ROOM).unwrap());
    let (count, more) = peak(|| d.page_count().unwrap());
    let opened = read.get();
    eprintln!("{len} bytes, a scan of {}: opened with {held} bytes held and {more} more, {opened} read", jpeg.len());
    assert_eq!((count, d.pages_lost()), (n as usize, Ok(0)));
    let mut most = held + more;
    for i in [0, 249, 499] {
        read.set(0);
        let (r, p) = peak(|| draw(&d, i, 96.0));
        assert!(r.refused.is_empty(), "page {}: {:?}", i + 1, r.refused);
        let px = |x: usize, y: usize| r.pixmap.data[(y * r.pixmap.w + x) * 4];
        let mark = (i as f64 / n as f64 * 255.0).round() as u8;
        assert!(px(60, r.pixmap.h - 60).abs_diff(mark) <= 1, "page {}: {} for {mark}", i + 1, px(60, r.pixmap.h - 60));
        let spread = r.pixmap.data.chunks(4).map(|p| p[1]);
        assert!(spread.clone().max().unwrap() - spread.min().unwrap() > 100, "page {} has no scan on it", i + 1);
        eprintln!("page {}: {p} bytes held, {} read", i + 1, read.get());
        assert!(read.get() <= jpeg.len() as u64 + 400 * 1024, "page {}: {} read", i + 1, read.get());
        most = most.max(held + more + p);
    }
    eprintln!("300 MB PDF: {most} bytes held at most");
    assert!(most <= 20 * MIB, "{most} bytes held");
}

/// One picture of nearly 7 MB, as a camera makes them: it is on the page. (It was more than one object could be, and the page
/// was white.)
#[test]
fn a_large_jpeg_is_shown() {
    large_jpeg(4000, 3000, 96, 5 * MIB..8 * MIB, "a_large_jpeg_is_shown", false);
}

/// One of 15 MB and more, longer than all there is to draw with: it is read by ranges, out of its cipher too.
#[test]
fn a_jpeg_longer_than_the_room_is_shown() {
    large_jpeg(6000, 4500, 98, 15 * MIB..30 * MIB, "a_jpeg_longer_than_the_room_is_shown", false);
    large_jpeg(6000, 4500, 98, 15 * MIB..30 * MIB, "a_jpeg_longer_than_the_room_is_shown (encrypted)", true);
}

fn large_jpeg(w: usize, h: usize, quality: u8, size: std::ops::Range<usize>, name: &str, sealed: bool) {
    let mix = |c: usize, x: usize, y: usize, w: usize, h: usize| (photo(c, x, y, w, h) as usize * 7 / 8 + noise(c, x, y, w, h) as usize / 8) as u8;
    let jpeg = write(&Spec { quality: quality.into(), ..Spec::new(w, h, GREY, mix) });
    eprintln!("a JPEG of {} bytes", jpeg.len());
    assert!(size.contains(&jpeg.len()), "{}", jpeg.len());
    let mut b = common::PdfBuilder::new(1);
    b.obj(1, "<</Type/Catalog/Pages 2 0 R>>").obj(2, "<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 600 450]>>");
    b.obj(3, "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</a 5 0 R>>>>>>").stream(4, "", b"600 0 0 450 0 0 cm /a Do");
    b.stream(5, &format!("/Subtype/Image/Width {w}/Height {h}/ColorSpace/DeviceGray/BitsPerComponent 8/Filter/DCTDecode"), &jpeg);
    let mut b = b.classic();
    if sealed {
        b = Document::parse(&b, &Budget::for_host()).unwrap().save_encrypted(b"", b"owner", -4, Cipher::Aes256, &[7; 32]);
    }
    let d = Document::parse_source(disk(b), b"", &ROOM).unwrap();
    let (r, held) = peak(|| draw(&d, 0, 96.0));
    assert!(held <= ROOM.read.mem + ROOM.draw.mem, "{held}");
    if cfg!(not(feature = "joined-pixelsize")) {
        // pixel_core here keeps the samples of the whole picture.
        assert!(r.refused.contains(&"image too large"), "{:?}", r.refused);
        assert!((100..160).contains(&r.pixmap.data[0]), "a grey box, not a white page");
        let not = format!("NOT RUN pdf_core::{name}: it is a named grey box until the JPEG reader of exec-pixelsize is here\n");
        let _ = std::io::Write::write_all(&mut std::io::stdout(), not.as_bytes());
        return;
    }
    assert!(r.refused.is_empty(), "{:?}", r.refused);
    let px: Vec<u8> = r.pixmap.data.chunks(4).map(|p| p[0]).collect();
    assert!(px.iter().max().unwrap() - px.iter().min().unwrap() > 100);
}

/// A picture that is there and cannot be read out of the file is a grey box with a name; a file that cannot be read says so.
#[test]
fn what_is_not_read_is_said() {
    let good = common::everything().classic();
    let len = good.len() as u64;
    let none = Disk { len, read: Rc::default(), at: |_, _: &mut [u8]| false };
    assert_eq!(Document::parse_source(Box::new(none), b"", &ROOM).err(), Some(Error::Read));

    let mut b = common::PdfBuilder::new(1);
    b.obj(1, "<</Type/Catalog/Pages 2 0 R>>").obj(2, "<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 40 40]>>");
    b.obj(3, "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</a 5 0 R>>>>>>").stream(4, "", b"40 0 0 40 0 0 cm /a Do");
    b.obj(5, &format!("<</Subtype/Image/Junk[{}]>>", "[] ".repeat(2_000_000)));
    for d in [Document::parse(&b.classic(), &ROOM), Document::parse_source(disk(b.classic()), b"", &ROOM)] {
        let r = draw(&d.unwrap(), 0, 72.0);
        assert!(r.refused.contains(&"object not read"), "{:?}", r.refused);
        assert!((100..160).contains(&r.pixmap.data[(20 * 40 + 20) * 4]));
    }
}

/// A disk that goes away, or one bad place on it, after the document was opened: a page whose words cannot be read is an error, a
/// picture that cannot is a named box, and both are there again when the disk is.
#[test]
fn a_disk_that_fails_later_is_said() {
    let mut b = common::PdfBuilder::new(1);
    b.obj(1, "<</Type/Catalog/Pages 2 0 R>>").obj(2, "<</Type/Pages/Kids[3 0 R 6 0 R]/Count 2/MediaBox[0 0 40 40]>>");
    b.obj(3, "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</a 5 0 R>>>>>>").stream(4, "", b"40 0 0 40 0 0 cm /a Do");
    b.stream(5, "/Subtype/Image/Width 8/Height 8/ColorSpace/DeviceGray/BitsPerComponent 8", &[0; 64]);
    b.obj(6, &format!("<</Type/Page/Parent 2 0 R/Contents 7 0 R/Junk({})>>", "j".repeat(MIB)));
    b.stream(7, "", &[b"0 g 0 0 40 40 re f".to_vec(), vec![b' '; MIB]].concat());
    let b = b.classic();
    let find = |w: &[u8]| b.windows(w.len()).position(|x| x == w).unwrap() as u64;
    let words = find(b"7 0 obj");
    // The bytes that cannot be read.
    let bad = Rc::new(std::cell::RefCell::new(0..0));
    let (len, no) = (b.len() as u64, bad.clone());
    let src = Disk { len, read: Rc::default(), at: move |at, out: &mut [u8]| {
        out.copy_from_slice(&b[at as usize..][..out.len()]);
        let no = no.borrow();
        no.end <= at || no.start >= at + out.len() as u64
    } };
    let d = Document::parse_source(Box::new(src), b"", &ROOM).unwrap();
    assert_eq!(d.pages_lost(), Ok(0));
    let drawn = |i: usize| d.page(i).and_then(|p| p.render(&d, 72.0, &mut TextLog::default())).map(|r| (r.pixmap.data[(20 * 40 + 20) * 4], r.refused));
    *bad.borrow_mut() = 0..len;
    assert_eq!(drawn(1), Err(Error::Read), "the stick is gone");
    *bad.borrow_mut() = words + MIB as u64 / 2..words + MIB as u64 / 2 + 1;
    assert_eq!(drawn(1), Err(Error::Read), "one place in the words");
    *bad.borrow_mut() = 0..0;
    assert_eq!(drawn(1), Ok((0, vec![])), "it is there again");
    assert_eq!(drawn(0), Ok((0, vec![])));
}

/// One bad read while the pages are listed is not kept: the page that was lost by it is there when it is asked for again, and the
/// others were there all along.
#[test]
fn a_page_lost_to_one_bad_read_comes_back() {
    let mut b = common::PdfBuilder::new(1);
    let kids: String = (0..300).map(|i| format!("{} 0 R ", 10 + i)).collect();
    b.obj(1, "<</Type/Catalog/Pages 2 0 R>>").obj(2, &format!("<</Type/Pages/Kids[{kids}]/Count 300/MediaBox[0 0 40 40]>>")).stream(3, "", b"0 g 0 0 40 40 re f");
    for i in 0..300 {
        // Each in blocks of its own.
        b.obj(10 + i, &format!("<</Type/Page/Parent 2 0 R/Contents 3 0 R/Junk({})>>", "j".repeat(20_000)));
    }
    let b = b.classic();
    let from = b.windows(9).position(|x| x == b"\n160 0 ob").unwrap() as u64;
    let bad = Rc::new(Cell::new(true));
    let (no, read) = (bad.clone(), Rc::new(Cell::new(0)));
    let src = Disk { len: b.len() as u64, read: read.clone(), at: move |at, out: &mut [u8]| {
        out.copy_from_slice(&b[at as usize..][..out.len()]);
        !no.get() || at + out.len() as u64 <= from || at > from + 9
    } };
    let d = Document::parse_source(Box::new(src), b"", &ROOM).unwrap();
    // It, and the three before it: an object is read with what is after it.
    assert_eq!((d.page_count(), d.pages_lost()), (Ok(300), Ok(4)));
    let drawn = |i: usize| d.page(i).and_then(|p| p.render(&d, 72.0, &mut TextLog::default())).map(|r| r.pixmap.data[(20 * 40 + 20) * 4]);
    let held = d.page(0).map(|_| ()).and(d.page_count());
    assert_eq!((drawn(150), drawn(146), held), (Err(Error::Read), Ok(0), Ok(300)));
    read.set(0);
    assert_eq!(drawn(7), Ok(0));
    assert!(read.get() < MIB as u64 / 2, "the list is read again for a page that is not lost: {}", read.get());
    bad.set(false);
    for _ in 0..50 {
        assert_eq!((drawn(150), d.pages_lost()), (Ok(0), Ok(0)));
    }
}

/// The same for a picture alone: a grey box, and a name.
#[test]
fn a_picture_the_disk_does_not_give_is_a_named_box() {
    let mut b = common::PdfBuilder::new(1);
    b.obj(1, "<</Type/Catalog/Pages 2 0 R>>").obj(2, "<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 40 40]>>");
    b.obj(3, "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</a 5 0 R>>>>>>").stream(4, "", b"40 0 0 40 0 0 cm /a Do");
    b.stream(5, "/Subtype/Image/Width 1024/Height 1024/ColorSpace/DeviceGray/BitsPerComponent 8", &vec![0; MIB]);
    let b = b.classic();
    let from = b.windows(7).position(|x| x == b"5 0 obj").unwrap() as u64 + MIB as u64 / 2;
    let src = Disk { len: b.len() as u64, read: Rc::default(), at: move |at, out: &mut [u8]| {
        out.copy_from_slice(&b[at as usize..][..out.len()]);
        at + out.len() as u64 <= from || at > from + 9
    } };
    let d = Document::parse_source(Box::new(src), b"", &ROOM).unwrap();
    let r = draw(&d, 0, 72.0);
    assert!(r.refused.contains(&"file not read"), "{:?}", r.refused);
    assert!((100..160).contains(&r.pixmap.data[(20 * 40 + 20) * 4]));
}

/// 100 MB of which the end did not come, from a writer that puts each length after its stream: the pages that are there are
/// shown; without its catalog it is damaged, never too large.
#[test]
fn a_large_file_that_was_cut_off_is_damaged() {
    let file = |catalog: bool, size: u64| {
        let mut p = Pieces::default();
        // A page in each 1.1 MB, and ten that did not come.
        let n = size * 9 / (10 * MIB as u64);
        let mut at = p.put(0, b"%PDF-1.7\n".to_vec());
        if catalog {
            let kids: String = (0..n + 10).map(|i| format!("{} 0 R ", 10 + 3 * i)).collect();
            at = p.put(at, format!("1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n2 0 obj\n<</Type/Pages/Count {}/MediaBox[0 0 40 40]/Kids[{kids}]>>\nendobj\n", n + 10).into_bytes());
        }
        for i in 0..n {
            let num = 10 + 3 * i;
            at = p.put(at, format!("{num} 0 obj\n<</Type/Page/Parent 2 0 R/Contents {} 0 R>>\nendobj\n{} 0 obj\n<</Length {} 0 R>>stream\n0 g 0 0 40 40 re f", num + 1, num + 1, num + 2).into_bytes());
            let end = (i + 1) * size / n;
            // The last one is cut off in its stream.
            if i + 1 < n {
                at = p.put(end, format!("\nendstream\nendobj\n{} 0 obj\n{}\nendobj\n", num + 2, 18 + end - at).into_bytes());
            }
        }
        p.open(size)
    };
    let (src, read) = file(true, 100 * MIB as u64);
    let (d, held) = peak(|| Document::parse_source(src, b"", &ROOM).unwrap());
    eprintln!("cut off at 100 MB: {} read, {held} held, damaged: {}", read.get(), d.damaged());
    assert!(held <= ROOM.read.mem + 2 * MIB, "{held}");
    assert_eq!((d.page_count(), d.pages_lost()), (Ok(100), Ok(10)));
    for i in [0, 40, 88] {
        assert_eq!(draw(&d, i, 72.0).pixmap.data[(20 * 40 + 20) * 4], 0, "page {i}");
    }
    // Longer than the pass: what was come to is shown, and the rest is not called too large.
    let (src, read) = file(true, 400 * MIB as u64);
    let d = Document::parse_source(src, b"", &ROOM).unwrap();
    eprintln!("cut off at 400 MB: {} read", read.get());
    assert!(d.damaged());
    assert_eq!(draw(&d, 0, 72.0).pixmap.data[(20 * 40 + 20) * 4], 0);
    for size in [100, 400] {
        assert_eq!(Document::parse_source(file(false, size * MIB as u64).0, b"", &ROOM).err(), Some(Error::Missing), "{size} MB");
    }
}

/// Files of 300 MB that lie about what is where: each is refused or shown after a bounded number of bytes. One whose
/// tables can be used is opened by what one call may read, 250 million units at 4 a byte: 64 MiB. One without is read through for
/// its objects, once, and that has a thousand million units of its own. No byte of it is cheaper than one looked at for the
/// `endstream` that a stream does not have: read (4) and searched for one word (3), 32 KiB at a time with 20,000 for the way there.
#[test]
fn a_file_that_lies_is_read_a_bounded_number_of_times() {
    let len = 300 * MIB as u64;
    let end = len - 4 * MIB as u64;
    let head = |p: &mut Pieces| {
        p.put(0, b"%PDF-1.7\n1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n2 0 obj\n<</Type/Pages/Count 1/Kids[3 0 R]>>\nendobj\n3 0 obj\n<</Type/Page/MediaBox[0 0 9 9]/Contents 4 0 R>>\nendobj\n".to_vec());
        [9, 52, 104].map(|o: u64| o)
    };
    let last = |p: &mut Pieces, b: &[u8], from: u64| {
        // The table where it says, `startxref` in the last bytes.
        p.put(from, b.to_vec());
        p.put(len - 40, format!("\nstartxref\n{from}\n%%EOF\n").into_bytes());
    };
    let short = |b: Vec<u8>| b[..b.windows(9).position(|w| w == b"startxref").unwrap()].to_vec();
    let mut all: Vec<(&str, Pieces)> = Vec::new();

    let mut p = Pieces::default();
    let offs = head(&mut p);
    last(&mut p, &short(table(&offs, end, &format!("/Prev {end}/XRefStm {end}"))), end);
    all.push(("a table that is its own /Prev", p));

    let mut p = Pieces::default();
    let offs = head(&mut p);
    let other = end - 4096;
    p.put(other, short(table(&offs, other, &format!("/Prev {end}"))));
    last(&mut p, &short(table(&offs, end, &format!("/Prev {other}"))), end);
    all.push(("two tables, each before the other", p));

    let mut p = Pieces::default();
    head(&mut p);
    let step = 4096u64;
    for i in 0..20_000u64 {
        let prev = MIB as u64 + (i + 19_999) % 20_000 * step;
        p.put(MIB as u64 + i * step, format!("xref\n0 1\n0000000000 65535 f \ntrailer\n<</Root 1 0 R/Prev {prev}>>\n").into_bytes());
    }
    let from = MIB as u64 + 19_999 * step;
    p.put(len - 40, format!("\nstartxref\n{from}\n%%EOF\n").into_bytes());
    all.push(("20,000 tables, one after the other", p));

    let mut p = Pieces::default();
    head(&mut p);
    last(&mut p, &short(table(&[len + 9, len * 2, 9_999_999_999], end, "")), end);
    all.push(("objects past the end", p));

    let mut p = Pieces::default();
    let offs = head(&mut p);
    let s = MIB as u64;
    p.put(s, b"4 0 obj\n<</Length 9999999999>>stream\n0 0 9 9 re f".to_vec());
    last(&mut p, &short(table(&[offs[0], offs[1], offs[2], s], end, "")), end);
    all.push(("a stream without an end", p));

    let mut p = Pieces::default();
    head(&mut p);
    let mut at = MIB as u64;
    for i in 0..40_000u64 {
        // Each says it goes on to the end of the file, and the next begins inside it.
        at = p.put(at, format!("{} 0 obj\n<</Length {}>>stream\n(", 10 + i, len - at - 100).into_bytes());
    }
    all.push(("no table, and streams inside streams", p));

    let mut p = Pieces::default();
    head(&mut p);
    p.put(MIB as u64, b"9 0 obj\n[".to_vec());
    p.put(MIB as u64 + 9, vec![b'['; 60]);
    all.push(("no table, an array that does not end", p));

    for (through, (name, p)) in [false, false, true, true, false, true, true].into_iter().zip(all) {
        let (src, read) = p.open(len);
        let (r, held) = peak(|| Document::parse_source(src, b"", &ROOM));
        let opened = read.replace(0);
        eprintln!("{name}: {opened} bytes read, {held} held, {:?}", r.as_ref().err());
        let most = if through { 1_250_000_000 * (32 << 10) / (20_000 + 7 * (32 << 10)) } else { 64 * MIB as u64 };
        assert!(opened <= most, "{name}: {opened} read");
        assert!(held <= ROOM.read.mem + 2 * MIB, "{name}: {held} held");
        if let Ok(d) = r {
            let (_, held) = peak(|| d.page(0).and_then(|p| p.render(&d, 72.0, &mut TextLog::default())).map(|r| r.refused));
            eprintln!("    its page: {} bytes read, {held} held", read.get());
            assert!(read.get() <= 128 * MIB as u64, "{name}: {} read", read.get());
            assert!(held <= ROOM.read.mem + ROOM.draw.mem + 2 * MIB, "{name}: {held} held");
        }
    }
}

/// The same pages, words and lists from a file read by ranges as from one held whole, encrypted ones too.
#[test]
fn a_document_read_by_ranges_is_the_same_document() {
    let e = common::everything();
    let mut docs: Vec<(String, Vec<u8>)> = [("table", e.classic()), ("stream", e.compressed()), ("both", e.hybrid())].map(|(n, b)| (n.into(), b)).into();
    let host = Budget::for_host();
    let whole = Document::parse(&docs[0].1, &host).unwrap();
    for (n, c) in [("aes256", Cipher::Aes256), ("aes128", Cipher::Aes128), ("rc4", Cipher::Rc4_128)] {
        docs.push((n.into(), whole.save_encrypted(b"", b"owner", -4, c, &[7; 32])));
    }
    // Found again without its table.
    let b = &docs[0].1;
    docs.push(("no table".into(), b[..b.windows(4).rposition(|w| w == b"xref").unwrap() - 5].to_vec()));
    if let Ok(b) = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../crates/user-aether/doc/fixture.pdf")) {
        docs.push(("fixture".into(), b));
    }
    for (name, make) in hostile::heavy() {
        let Some(draws) = hostile::draws(name) else { continue };
        let s = [format!("<</Length {}>>stream\n", draws.len()).as_bytes(), draws, b"\nendstream "].concat();
        docs.push((name.into(), make().replace_contents(&s)));
    }
    // PDF_SEEDS=<folder>: any documents, for a run by hand.
    for f in std::env::var("PDF_SEEDS").ok().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        docs.push((f.file_name().to_string_lossy().into_owned(), std::fs::read(f.path()).unwrap()));
    }
    let mut pages = 0;
    for (name, b) in docs {
        let (a, c) = match (Document::parse(&b, &host), Document::parse_source(disk(b), b"", &host)) {
            (Ok(a), Ok(c)) => (a, c),
            (a, c) => {
                assert_eq!(a.err(), c.err(), "{name}");
                continue;
            }
        };
        assert_eq!((a.xref_kind(), a.info(), a.outlines(), a.encryption()), (c.xref_kind(), c.info(), c.outlines(), c.encryption()), "{name}");
        assert_eq!(a.page_count(), c.page_count(), "{name}");
        for i in 0..a.page_count().unwrap_or(0).min(20) {
            let of = |d: &Document| {
                let p = d.page(i)?;
                let r = p.render(d, 72.0, &mut GlyphSink::new(d, Fallback::default()))?;
                Ok::<_, Error>((r.pixmap.data.to_vec(), r.refused, p.text(d, &Fallback::default()).len(), p.annots(d).len()))
            };
            let (x, y) = (of(&a), of(&c));
            assert!(x == y, "{name}, page {i}: {:?} and {:?}", x.map(|x| x.1), y.map(|y| y.1));
            pages += 1;
        }
    }
    eprintln!("{pages} pages the same");
    assert!(pages > 20);
}
