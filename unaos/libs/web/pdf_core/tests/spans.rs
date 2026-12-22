// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-PDF-SPANS (LEDGER SR1683): a document read by its parts (`Document::parse_at`) is the document read whole, on every
//! shape of file; what it reads is counted; files that lie are refused or said to have strayed, never believed.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use common::{Body, PdfBuilder, incremental, replace_bytes, startxref_of};
use pdf_core::render::TextLog;
use pdf_core::{Document, Error, Page, Ref, Spans, XrefKind};

/// A file in memory, `pad` bytes into it at `at`, free rows of a table without end: a file of any size without its bytes.
/// Counts what is read.
#[derive(Clone)]
struct File {
    bytes: Arc<Vec<u8>>,
    at: u64,
    pad: u64,
    reads: Arc<AtomicU64>,
    read: Arc<AtomicU64>,
    biggest: Arc<AtomicU64>,
}
impl File {
    fn new(b: &[u8]) -> File {
        File { bytes: Arc::new(b.to_vec()), at: b.len() as u64, pad: 0, reads: Default::default(), read: Default::default(), biggest: Default::default() }
    }
    fn counts(&self) -> (u64, u64) {
        (self.reads.load(Relaxed), self.read.load(Relaxed))
    }
}
impl Spans for File {
    fn len(&self) -> u64 {
        self.bytes.len() as u64 + self.pad
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        assert!(at + out.len() as u64 <= self.len(), "never past the end");
        self.reads.fetch_add(1, Relaxed);
        self.read.fetch_add(out.len() as u64, Relaxed);
        self.biggest.fetch_max(out.len() as u64, Relaxed);
        for (i, o) in out.iter_mut().enumerate() {
            let p = at + i as u64;
            *o = if p < self.at { self.bytes[p as usize] } else if p < self.at + self.pad { b"0000000000 00000 f \n"[((p - self.at) % 20) as usize] } else { self.bytes[(p - self.pad) as usize] };
        }
        true
    }
}
const ROOM: u64 = 32 << 20;
fn at(f: &File) -> Result<Document, Error> {
    Document::parse_at(Box::new(f.clone()), 48 << 20, ROOM)
}

/// Three pages of 40 x 40 pt drawn by a shared form, an image and vectors; the inheritable parts on the tree; `big` bytes in
/// each page's own stream.
fn pages(big: usize) -> PdfBuilder {
    let mut b = PdfBuilder::new(1);
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>").obj(2, "<< /Type /Pages /Kids [3 0 R 7 0 R 9 0 R] /Count 3 /MediaBox [0 0 40 40] /Resources 11 0 R >>");
    for (i, n) in [3u32, 7, 9].into_iter().enumerate() {
        b.obj(n, &format!("<< /Type /Page /Parent 2 0 R /Rotate {} /Contents {} 0 R >>", i * 90, n + 1));
        let mut c = format!("0.{i} 0 1 rg {i} 0 20 20 re f q 20 0 0 20 5 5 cm /I Do Q /F Do\n").into_bytes();
        c.extend(b"% padding 0123456789 abcdefghijk\n".iter().cycle().take(big));
        b.stream(n + 1, "", &c);
    }
    let grey: Vec<u8> = (0..64).map(|i| i * 4).collect();
    b.obj(11, "<< /XObject << /I 5 0 R /F 6 0 R >> >>");
    b.stream(5, "/Type /XObject /Subtype /Image /Width 8 /Height 8 /ColorSpace /DeviceGray /BitsPerComponent 8", &grey);
    b.stream(6, "/Type /XObject /Subtype /Form /BBox [0 0 40 40]", b"0 1 0 rg 30 30 9 9 re f");
    b
}
/// A linearised file's layout (Annex F): the first page's objects and their cross-reference at the front, whose trailer leads
/// by /Prev to the rest's at the end; `startxref` names the front one.
fn linearised(b: &PdfBuilder) -> Vec<u8> {
    let first = [1u32, 2, 3, 4, 5, 6, 11];
    let body = |n: u32| match &b.objs[&n] {
        Body::Plain(t) => [format!("{n} 0 obj\n").as_bytes(), t, b"\nendobj\n"].concat(),
        Body::Stream(d, s) => [format!("{n} 0 obj\n<< {} /Length {} >>\nstream\n", String::from_utf8_lossy(d), s.len()).as_bytes(), s, b"\nendstream\nendobj\n"].concat(),
    };
    let head = b"%PDF-1.4\n12 0 obj\n<< /Linearized 1 >>\nendobj\n".to_vec();
    let row = |n: u32, o: usize| format!("{n} 1\n{o:010} 00000 n \n");
    let size = first.len() * row(1, 0).len() + 1; // numbers of two digits have one more
    let trailer = |prev: usize| format!("trailer\n<< /Size 13 /Root 1 0 R /Prev {prev:010} >>\nstartxref\n0\n%%EOF\n");
    let mut p = head.len() + 5 + size + trailer(0).len();
    let (mut rows, mut objs) = (String::new(), Vec::new());
    for n in first {
        rows += &row(n, p);
        let o = body(n);
        p += o.len();
        objs.extend(o);
    }
    let mut rest = Vec::new();
    let mut rows2 = String::from("0 1\n0000000000 65535 f \n");
    for &n in b.objs.keys().filter(|n| !first.contains(n)) {
        rows2 += &row(n, p + rest.len());
        rest.extend(body(n));
    }
    let main = p + rest.len();
    assert_eq!(rows.len(), size);
    let mut f = [&head[..], b"xref\n", rows.as_bytes(), trailer(main).as_bytes(), &objs, &rest, b"xref\n", rows2.as_bytes()].concat();
    f.extend(format!("trailer\n<< /Size 13 >>\nstartxref\n{}\n%%EOF\n", head.len()).as_bytes());
    f
}
fn drawn(d: &Document, p: &Page) -> Vec<u8> {
    let r = p.render(d, 72.0, &mut TextLog::default()).unwrap();
    assert!(r.refused.is_empty());
    r.pixmap.data
}
/// Read by its parts it is the file read whole: every page, every object, the trailer, the pixels.
fn same(name: &str, f: &[u8]) -> (u64, u64) {
    let hand = Document::parse(f).unwrap();
    let file = File::new(f);
    let d = at(&file).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let first = d.first_page(1 << 20).unwrap();
    assert_eq!(first, hand.first_page(1 << 20).unwrap(), "{name}");
    assert_eq!(drawn(&d, &first), drawn(&hand, &first), "{name}: page one's pixels");
    let c = file.counts();
    assert_eq!((d.version(), d.xref_kind(), d.trailer(), d.object_count()), (hand.version(), hand.xref_kind(), hand.trailer(), hand.object_count()), "{name}");
    assert_eq!(d.pages().unwrap(), hand.pages().unwrap(), "{name}");
    for num in 0..hand.object_count() as u32 + 3 {
        assert_eq!(d.resolve(Ref { num, generation: 0 }), hand.resolve(Ref { num, generation: 0 }), "{name}: object {num}");
    }
    assert!(!d.strayed() && !hand.strayed(), "{name}");
    println!("PDFSPANS {name}: {} B, page one read {} B in {} reads", f.len(), c.1, c.0);
    c
}

#[test]
fn pdfspans_every_shape_is_the_file_read_whole() {
    // Small (all of it in the end read first) and with streams past it.
    for big in [0, 90_000] {
        let b = pages(big);
        let plain = b.classic();
        let update = incremental(&plain, &[(6, Body::Stream(b"/Type /XObject /Subtype /Form /BBox [0 0 40 40]".to_vec(), b"1 0 0 rg 30 30 9 9 re f".to_vec()))], 1, 12);
        let twice = incremental(&update, &[(11, Body::Plain(b"<< /XObject << /I 5 0 R /F 6 0 R >> /Font << >> >>".to_vec()))], 1, 12);
        for (name, f, kind) in [
            ("a classic table", plain.clone(), XrefKind::Table),
            ("a cross-reference stream, its objects in an object stream", b.compressed(), XrefKind::Stream),
            ("a hybrid", b.hybrid(), XrefKind::Table),
            ("an update", update, XrefKind::Table),
            ("two updates", twice, XrefKind::Table),
            ("linearised", linearised(&b), XrefKind::Table),
            ("a table that is its own /Prev", replace_bytes(&plain, b"trailer\n<<", format!("trailer\n<< /Prev {}", startxref_of(&plain)).as_bytes()), XrefKind::Table),
        ] {
            assert_eq!(Document::parse(&f).unwrap().xref_kind(), kind, "{name}");
            let (_, read) = same(name, &f);
            if big > 0 {
                assert!(read < f.len() as u64 * 85 / 100, "{name}: {read} of {}", f.len());
            }
        }
    }
    // An indirect /Length, its object after the stream.
    let mut b = pages(0);
    let Body::Stream(_, data) = b.objs[&4].clone() else { panic!() };
    let whole = [b"<< /Length 12 0 R >>\nstream\n", &data[..], b"\nendstream"].concat();
    b.objs.insert(4, Body::Plain(whole));
    b.obj(12, &data.len().to_string());
    same("a length by reference", &b.classic());
}

/// What this road does not take is an error, never a guess: the whole-file road does.
#[test]
fn pdfspans_what_falls_to_the_whole_file() {
    let good = pages(0).classic();
    let cut = good.windows(9).rposition(|w| w == b"startxref").unwrap();
    let shifted = [&good[..15], b"% junk inserted by a broken tool\n", &good[15..]].concat();
    for (name, f) in [("no startxref", good[..cut].to_vec()), ("a startxref past the end", [&good[..cut], b"startxref\n999999999\n%%EOF\n"].concat()), ("offsets all wrong", shifted)] {
        assert!(at(&File::new(&f)).is_err(), "{name}");
        assert_eq!(Document::parse(&f).unwrap().xref_kind(), XrefKind::Rebuilt, "{name}");
    }
    assert!(at(&File::new(b"")).is_err());
    assert!(at(&File::new(b"not a pdf at all")).is_err());
}

#[test]
fn pdfspans_a_large_file_costs_its_first_page() {
    // 200 MB between the first page's objects and the rest: only offsets past them move, and the table says so.
    let b = pages(200_000);
    let f = b.classic();
    let split = f.windows(8).position(|w| w == b"\n7 0 obj").unwrap() + 1;
    let pad = 200_000_000u64;
    let old = startxref_of(&f);
    let mut g = f[..old].to_vec();
    for line in String::from_utf8_lossy(&f[old..]).split_inclusive('\n') {
        match line.split(' ').next().and_then(|o| o.parse::<u64>().ok()).filter(|&o| line.ends_with("n \n") && o >= split as u64) {
            Some(o) => g.extend(format!("{:010} 00000 n \n", o + pad).as_bytes()),
            None if line.trim() == old.to_string() => g.extend(format!("{}\n", old as u64 + pad).as_bytes()),
            None => g.extend(line.as_bytes()),
        }
    }
    let file = File { at: split as u64, pad, ..File::new(&g) };
    let d = at(&file).unwrap();
    let page = d.first_page(1 << 20).unwrap();
    let hand = Document::parse(&f).unwrap();
    assert_eq!(drawn(&d, &page), drawn(&hand, &hand.first_page(1 << 20).unwrap()));
    assert!(!d.strayed());
    let (reads, read) = file.counts();
    println!("PDFSPANS a file of {} B: page one read {read} B in {reads} reads", file.len());
    assert!(read < 400_000 && reads < 12, "{read} in {reads}");
}

/// Offsets and lengths that lie: refused, or said to have strayed; nothing read past what is allowed, no room taken for a
/// length nobody has.
#[test]
fn pdfspans_lies() {
    let b = pages(90_000);
    let f = b.classic();
    let whole = Document::parse(&f).unwrap();
    // A length of 2^63 - 1, of 2^63 and past the end: the stream still ends where it does, as the whole-file road finds.
    for len in ["9223372036854775807", "9223372036854775808", "99999999", "-1", "7"] {
        let mut b2 = pages(90_000);
        for n in [4u32, 8, 10] {
            let Body::Stream(_, s) = b2.objs[&n].clone() else { panic!() };
            b2.objs.insert(n, Body::Plain([format!("<< /Length {len} >>\nstream\n").as_bytes(), &s, b"\nendstream"].concat()));
        }
        let g = b2.classic();
        let file = File::new(&g);
        let d = at(&file).unwrap();
        assert_eq!(d.first_page(1 << 20).unwrap().contents, whole.first_page(1 << 20).unwrap().contents, "/Length {len}");
        assert!(!d.strayed() && file.biggest.load(Relaxed) <= g.len() as u64, "/Length {len}");
    }
    // An offset inside the page's content: its object would be cut there; read on to its stated length it is whole.
    let inside = f.windows(8).position(|w| w == b"\n4 0 obj").unwrap() + 5_000;
    let offset_of = |n: u32| format!("{:010} 00000 n \n", f.windows(9).position(|w| w == format!("\n{n} 0 obj\n").as_bytes()).unwrap() + 1);
    let lie = |n: u32, to: usize| { let from = offset_of(n); replace_bytes(&f, from.as_bytes(), format!("{to:010} 00000 n \n").as_bytes()) };
    let g = lie(8, inside);
    let d = at(&File::new(&g)).unwrap();
    assert_eq!(d.first_page(1 << 20).unwrap(), whole.first_page(1 << 20).unwrap());
    assert!(!d.strayed());
    // The same inside a dictionary, which states no length: strayed, not believed.
    let dict = f.windows(9).position(|w| w == b"/MediaBox").unwrap();
    let d = at(&File::new(&lie(8, dict))).unwrap();
    let _ = d.first_page(1 << 20);
    assert!(d.strayed());
    // Past the end, and at the end.
    for to in [f.len(), 9_999_999_999] {
        let g = lie(4, to);
        let d = at(&File::new(&g)).unwrap();
        assert_eq!(d.first_page(1 << 20), Document::parse(&g).unwrap().first_page(1 << 20), "content at {to}");
    }
    // A /Prev loop of two sections.
    let up = incremental(&f, &[(12, Body::Plain(b"null".to_vec()))], 1, 13);
    let one = startxref_of(&f);
    let two = startxref_of(&up);
    let old = b"trailer\n<< /Size 12 /Root 1 0 R >>";
    let g = replace_bytes(&up, old, format!("{:<w$}>>", format!("trailer\n<< /Prev {two}"), w = old.len() - 2).as_bytes());
    assert!(two > one && g != up && g.len() == up.len());
    let d = Document::parse(&g).unwrap();
    assert_eq!(d.xref_kind(), XrefKind::Table);
    assert_eq!(at(&File::new(&g)).map(|x| x.pages().unwrap()), Ok(d.pages().unwrap()));
    // Less may be read than the page needs.
    let tight = Document::parse_at(Box::new(File::new(&f)), 48 << 20, 100_000).unwrap();
    let _ = tight.first_page(1 << 20);
    assert!(tight.strayed());
    assert!(matches!(Document::parse_at(Box::new(File::new(&f)), 48 << 20, 1_000), Err(Error::TooLarge)));
}

/// A section longer than its first window: read on, by as much again as its end needs, and no further than its cap.
#[test]
fn pdfspans_a_section_past_its_window() {
    let mut b = pages(0);
    for n in 13..12_000u32 {
        b.obj(n, "7");
    }
    for (name, f) in [("a long table", b.classic()), ("a long stream", b.compressed())] {
        assert!(f.len() - startxref_of(&f) > 64 << 10, "{name}");
        same(name, &f);
    }
    // The window ends inside the trailer, whose dictionary cut short still reads as one: with more file behind it, read on.
    let mut b = pages(0);
    for n in 13..3_270u32 {
        b.obj(n, "7");
    }
    b.trailer_extra = format!("/Note ({}) /Last 5", "n".repeat(600));
    let base = b.classic();
    let from = startxref_of(&base);
    let trailer = from + base[from..].windows(7).position(|w| w == b"trailer").unwrap();
    assert!((trailer..trailer + 600).contains(&(from + (64 << 10))));
    same("a trailer across the window's end", &incremental(&base, &[(9_000, Body::Stream(Vec::new(), vec![b' '; 100_000]))], 1, 9_001));
    // A table without an end inside a file of 300 MB: no more than the cap is read of it.
    let mut g = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\nxref\n0 4000000\n".to_vec();
    let open = g.len() as u64;
    g.extend(b"startxref\n45\n%%EOF\n");
    let start = g.windows(5).position(|w| w == b"xref\n").unwrap();
    let g = replace_bytes(&g, b"startxref\n45", format!("startxref\n{start}").as_bytes());
    let file = File { at: open, pad: 300_000_000, ..File::new(&g) };
    assert!(Document::parse_at(Box::new(file.clone()), 48 << 20, 1 << 30).is_err());
    assert!(file.counts().1 <= (16 << 20) + (64 << 10), "{:?}", file.counts());
}
