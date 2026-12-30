// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10655-SR10661): what a document uses is counted, and held to `ROOM`, AETHER.ELF's. The memory
//! is counted twice: by the crate, and by this binary's allocator, which the crate does not know of.

mod common;
mod hostile;
#[path = "../../../media/svg_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;

use hostile::open::ROOM;
use pdf_core::font::{Fallback, GlyphSink};
use pdf_core::budget::{Limits, Meter};
use pdf_core::render::TextLog;
use pdf_core::{Budget, Document, Error, Object};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

/// The system allocator, counting what each thread holds.
struct Counted;

fn count(n: isize) {
    let _ = LIVE.try_with(|l| {
        l.set(l.get() + n);
        let _ = PEAK.try_with(|p| p.set(p.get().max(l.get())));
    });
}

unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count(l.size() as isize);
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        count(l.size() as isize);
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count(-(l.size() as isize));
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        // As a move: both live for a moment.
        count(n as isize);
        count(-(l.size() as isize));
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counted = Counted;

/// The most bytes the heap grew by in `f`.
fn peak<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.get();
    PEAK.set(before);
    let r = f();
    (r, (PEAK.get() - before) as usize)
}

/// Everything a program does with `b`, each call held to `budget` by the crate's count and by the allocator's. `most` bytes
/// are allowed a call beside the document's own.
fn held(name: &str, b: &[u8], budget: Budget, slack: usize) -> usize {
    let mut top = 0;
    let mut check = |d: &Document, what: &str, p: usize, allowed: usize| {
        let (work, mem, _) = d.used();
        assert!(work <= budget.read.work && mem <= budget.read.mem, "{name}: {what} used {work} units, {mem} bytes");
        assert!(p <= allowed + slack, "{name}: {what} held {p} bytes of the heap, allowed {allowed} and {slack}");
        top = top.max(p);
    };
    let (d, p) = peak(|| Document::parse_within(b, b"", &budget));
    assert!(p <= budget.read.mem + b.len() + slack, "{name}: the parse held {p} bytes of the heap");
    let Ok(d) = d else { return p };
    // A list handed out is as large as what was counted for it, at most.
    let (read, all) = (2 * budget.read.mem, budget.read.mem + budget.draw.mem);
    let (pages, p) = peak(|| d.pages());
    check(&d, "the list of pages", p, read);
    for page in pages.iter().flatten().take(2) {
        let (_, p) = peak(|| page.render(&d, 72.0, &mut GlyphSink::new(&d, Fallback::default())).map(|r| r.refused));
        check(&d, "the render", p, all);
        let (_, p) = peak(|| page.text(&d, &Fallback::default()));
        check(&d, "the text", p, all + budget.read.mem);
        let (_, p) = peak(|| page.annots(&d));
        check(&d, "the annotations", p, read);
    }
    let (_, p) = peak(|| d.outlines());
    check(&d, "the outline", p, read);
    let (_, p) = peak(|| d.form());
    check(&d, "the form", p, read);
    let (_, p) = peak(|| (d.info(), d.dest(b"a")));
    check(&d, "the names", p, read);
    let (sigs, p) = peak(|| d.signatures(b));
    check(&d, "the signatures", p, read);
    for s in sigs.iter().take(3) {
        let (_, p) = peak(|| s.verify(&d, b, None));
        check(&d, "a signature", p, read);
    }
    top
}

#[test]
fn every_hostile_document_stays_within_a_pages_budget() {
    // Those that only the work stops are stopped sooner here: `examples/pdfcost.rs` gives them all of it.
    let mut less = ROOM;
    (less.read.work, less.draw.work) = (ROOM.read.work / 8, ROOM.draw.work / 8);
    let heavy = hostile::heavy().into_iter().map(|c| (c, less));
    for ((name, b), budget) in hostile::cases().into_iter().map(|c| (c, ROOM)).chain(heavy) {
        let b = b();
        let t = Instant::now();
        let top = held(name, &b, budget, 1 << 20);
        eprintln!("{name}: {} bytes, {} KiB, {} ms", b.len(), top >> 10, t.elapsed().as_millis());
    }
}

/// Past the budget the page is what was drawn so far, and says so.
#[test]
fn what_was_drawn_stays() {
    let b = hostile::one("0 0 500 500", "", &format!("0 1 0 rg 0 0 20 500 re f 1 0 0 rg {}", "50 0 400 500 re f ".repeat(60_000)), vec![]);
    let d = Document::parse_within(&b, b"", &ROOM).unwrap();
    let r = d.pages().unwrap()[0].render(&d, 72.0, &mut TextLog::default()).unwrap();
    assert_eq!(r.refused, ["budget"]);
    assert_eq!(r.pixmap.data[..4], [0, 255, 0, 255]);
    assert_eq!(r.pixmap.data[100 * 4..100 * 4 + 4], [255, 0, 0, 255]);
    // The next page has the whole budget again.
    let b = hostile::one("0 0 500 500", "", "0 1 0 rg 0 0 20 500 re f", vec![]);
    let d = Document::parse_within(&b, b"", &ROOM).unwrap();
    for _ in 0..3 {
        let r = d.pages().unwrap()[0].render(&d, 72.0, &mut TextLog::default()).unwrap();
        assert!(r.refused.is_empty() && r.pixmap.data[..4] == [0, 255, 0, 255]);
    }
}

/// A clip that cannot be made hides what it was to clip: a page never shows more than the file asks.
#[test]
fn a_clip_there_is_no_room_for_hides() {
    let b = hostile::one("0 0 900 900", "", "q 0 0 9 9 re W n 0 0 900 900 re f Q 0 0 9 9 re f", vec![]);
    let mut small = ROOM;
    small.draw.mem = 900 * 900 * 4 + 200_000;
    let d = Document::parse_within(&b, b"", &small).unwrap();
    let r = d.pages().unwrap()[0].render(&d, 72.0, &mut TextLog::default()).unwrap();
    assert_eq!(r.refused, ["budget"]);
    let at = |x: usize, y: usize| r.pixmap.data[(y * 900 + x) * 4];
    assert_eq!((at(2, 897), at(400, 400)), (0, 255));
}

/// A canvas that does not fit is an error, as a parse without the work is.
#[test]
fn too_large_is_an_error() {
    let b = hostile::one("0 0 9000 9000", "", "", vec![]);
    let d = Document::parse_within(&b, b"", &ROOM).unwrap();
    assert!(matches!(d.pages().unwrap()[0].render(&d, 72.0, &mut TextLog::default()), Err(Error::TooLarge)));
    let mut none = ROOM;
    none.read.work = 1000;
    assert!(matches!(Document::parse_within(&b, b"", &none), Err(Error::TooLarge)));
    assert_eq!(*d.budget(), ROOM);
}

/// A document of any number of pages opens, each read when it is asked for; what there is no room for keeps its place.
#[test]
fn a_book_is_all_there_or_says_so() {
    let book = |n: usize| {
        let mut b = common::PdfBuilder::new(1);
        b.obj(1, "<</Type/Catalog/Pages 2 0 R>>");
        b.obj(2, &format!("<</Type/Pages/Count {n}/MediaBox[0 0 9 9]/Kids[{}]>>", (0..n.div_ceil(100)).map(|i| format!("{} 0 R ", 10 + i)).collect::<String>()));
        for i in 0..n.div_ceil(100) {
            let kids: String = (i * 100..n.min(i * 100 + 100)).map(|p| format!("{} 0 R ", 2000 + p)).collect();
            b.obj(10 + i as u32, &format!("<</Type/Pages/Rotate {}/Kids[{kids}]>>", i % 2 * 90));
        }
        for p in 0..n {
            b.obj(2000 + p as u32, &format!("<</Type/Page/MediaBox[0 0 {} 9]/Contents 5 0 R/Resources<</Font<</f 6 0 R/g 7 0 R/h 8 0 R>>/XObject<</a 9 0 R>>/ProcSet[/PDF/Text/ImageB]>>>>", 10 + p % 500));
        }
        b
    };
    for n in [1, 1250, 3000, 20_000] {
        for b in [book(n).classic(), book(n).compressed()] {
            let (d, p) = peak(|| Document::parse(&b, &ROOM).unwrap());
            let (sizes, q) = peak(|| d.page_sizes().unwrap_or_else(|e| panic!("{n}: {e:?} {:?}", d.used())));
            assert_eq!((d.page_count(), sizes.len()), (Ok(n), n));
            assert!(p + q <= ROOM.read.mem + 2 * b.len() + (1 << 20), "{n} pages: {p} and {q} bytes");
            let (held, q) = peak(|| {
                for i in [0, n / 2, n - 1, n / 3].into_iter().chain((0..n).step_by(97)) {
                    let wide = (10 + i % 500) as f32;
                    let page = d.page(i).unwrap();
                    assert_eq!((page.obj.unwrap().num as usize, page.crop_box[2] as f32), (2000 + i, wide));
                    assert_eq!(sizes[i], if i / 100 % 2 == 1 { (9.0, wide) } else { (wide, 9.0) });
                }
                d.used().1
            });
            assert!(held <= ROOM.read.mem && q <= ROOM.read.mem + (1 << 20), "{n} pages: {held} counted, {q} held");
            assert!(d.page(n).is_err());
            eprintln!("{n} pages: {} bytes, {} KiB to open, {} KiB to read some", b.len(), p >> 10, q >> 10);
        }
    }
    // With less room or work: every page keeps its place, and is right or says that it cannot be read.
    let b = book(20_000).classic();
    let mut some = 0;
    for (mem, work) in [(4 << 20, ROOM.read.work), (3 << 20, ROOM.read.work), (ROOM.read.mem, 60_000_000), (ROOM.read.mem, 40_000_000)] {
        let mut less = ROOM;
        (less.read.mem, less.read.work) = (mem, work);
        let d = Document::parse(&b, &less).unwrap_or_else(|e| panic!("{mem} {work}: {e:?}"));
        assert_eq!((d.page_count(), d.pages().map(|p| p.len())), (Ok(20_000), Err(Error::TooLarge)), "{mem} {work}");
        let lost = d.pages_lost().unwrap();
        let mut read = 0;
        for i in (0..20_000).step_by(97) {
            match d.page(i) {
                Ok(p) => {
                    assert_eq!(p.obj.unwrap().num as usize, 2000 + i);
                    read += 1;
                }
                Err(e) => assert_eq!(e, Error::TooLarge),
            }
        }
        eprintln!("{mem} bytes, {work} units: {lost} of 20000 lost, {read} of 207 read");
        assert!(lost > 0 && lost < 20_000 && read > 0);
        some += 1;
    }
    assert_eq!(some, 4);
}

/// What is damaged or too large costs its own page, not the document.
#[test]
fn one_bad_page_is_one_page() {
    let mut b = common::PdfBuilder::new(1);
    b.obj(1, "<</Type/Catalog/Pages 2 0 R>>");
    b.obj(2, "<</Type/Pages/Count 7/MediaBox[0 0 9 9]/Kids[3 0 R 4 0 R 5 0 R 6 0 R 7 0 R]>>");
    b.obj(3, "<</Type/Page/Rotate 90>>");
    b.obj(4, "<</Type/Page/Oops )");
    // A node inside itself, and one whose list is not there.
    b.obj(5, "<</Type/Pages/Count 1/Kids[8 0 R 5 0 R]>>").obj(8, "<</Type/Page/Rotate 180>>");
    b.obj(6, &format!("<</Type/Page/Junk[{}]>>", "[] ".repeat(200_000)));
    b.obj(7, "<</Type/Page/Rotate 270>>");
    let d = Document::parse(&b.classic(), &ROOM).unwrap();
    let turns: Vec<_> = (0..d.page_count().unwrap()).map(|i| d.page(i).map(|p| p.rotate).ok()).collect();
    assert_eq!(turns, [Some(90), None, Some(180), None, Some(270), None, None], "{:?}", d.pages_lost());
    assert_eq!((d.pages_lost(), d.page_sizes().unwrap().len()), (Ok(4), 7));
}

/// More objects than there is room to know of: the pages that are known are shown, the others say so.
#[test]
fn a_table_past_the_room_is_not_the_end() {
    let mut b = common::PdfBuilder::new(1);
    b.obj(1, "<</Type/Catalog/Pages 2 0 R>>");
    b.obj(2, "<</Type/Pages/Count 2/Kids[3 0 R 60000 0 R]>>").obj(3, "<</Type/Page/Rotate 90>>").obj(60_000, "<</Type/Page/Rotate 180>>");
    for i in 4..60_000 {
        b.obj(i, "0");
    }
    let mut less = ROOM;
    less.read.mem = 2 << 20;
    for (name, file) in [("table", b.classic()), ("stream", b.compressed()), ("broken", [&b.classic()[..], b"startxref 7"].concat())] {
        if name == "stream" {
            // Everything is in object streams, and their own numbers are the ones left out.
            assert_eq!(Document::parse(&file, &less).err(), Some(Error::TooLarge));
            continue;
        }
        let d = Document::parse(&file, &less).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!((d.page_count(), d.page(0).map(|p| p.rotate), d.page(1).map(|p| p.rotate)), (Ok(2), Ok(90), Err(Error::TooLarge)), "{name}");
        let d = Document::parse(&file, &ROOM).unwrap();
        assert_eq!((d.page(1).map(|p| p.rotate), d.pages_lost()), (Ok(180), Ok(0)), "{name}");
    }
}

/// Pages drawn in one go cost what their one sum says, not a page's budget each.
#[test]
fn many_pages_share_one_sum() {
    let kids: String = (0..36).map(|i| format!("{} 0 R ", 100 + i)).collect();
    let mut o = vec![
        (1, b"<</Type/Catalog/Pages 2 0 R>>".to_vec()),
        (2, format!("<</Type/Pages/MediaBox[0 0 999 1]/Kids[{kids}]>>").into_bytes()),
        (3, hostile::stream("", "0 0 999 1 re f ".repeat(60_000).as_bytes())),
    ];
    o.extend((0..36).map(|i| (100 + i, b"<</Type/Page/Contents 3 0 R>>".to_vec())));
    let d = Document::parse(&hostile::pdf(&o), &ROOM).unwrap();
    let one = ROOM.page_work();
    let sum = Meter::owned(Limits { work: one, ..ROOM.draw });
    let (mut spent, mut whole) = (0, 0);
    for i in 0..36 {
        let before = sum.left();
        match d.page(i).unwrap().render_on(&d, 72.0, &mut TextLog::default(), &sum) {
            Ok(r) if r.refused.is_empty() => whole += 1,
            Ok(r) => assert_eq!(r.refused, ["budget"]),
            Err(e) => assert_eq!(e, Error::TooLarge),
        }
        spent += before - sum.left();
    }
    eprintln!("36 pages: {spent} units of {one}, {whole} whole");
    assert!(spent <= one && (1..36).contains(&whole));
}

/// A list of pages without room for every page's content reads it when it is asked for.
#[test]
fn contents_come_later_when_they_do_not_fit() {
    let (_, make) = hostile::cases().into_iter().find(|c| c.0 == "pages_that_share_their_contents").unwrap();
    let mut b = ROOM;
    b.read.mem = 40 << 20;
    let d = Document::parse_within(&make(), b"", &b).unwrap();
    let pages = d.pages().unwrap();
    assert_eq!(pages.len(), 3001);
    assert_eq!((pages[0].contents.len(), d.contents_of(&pages[0]).len()), (4 << 20, 4 << 20));
    assert_eq!((pages[3000].contents.len(), d.contents_of(&pages[3000]).len()), (0, 4 << 20));
}

/// Reading and drawing fit 200 KiB of stack, of the 256 AETHER.ELF has (1 MiB with SR10595); unoptimised frames are given twelve times that,
/// the scale svg_core's meter uses. An overflow kills the process, so it is a child's.
#[test]
fn part_of_a_ring_3_stack_is_enough() {
    let scale = if cfg!(debug_assertions) { 12 } else { 1 };
    sizes_kit::within("part_of_a_ring_3_stack_is_enough", 300, 0, Vec::new, |_| {
        for (name, b) in hostile::cases() {
            eprintln!("{name}");
            let b = b();
            std::thread::Builder::new().stack_size(scale * (200 << 10)).spawn(move || hostile::exercise(&b)).unwrap().join().unwrap();
        }
    });
}

/// The documents the mutations start from: this crate's own, one for each reader and renderer.
fn seeds() -> Vec<Vec<u8>> {
    let small = |n: &str| hostile::cases().into_iter().chain(hostile::heavy()).find(|c| c.0 == n).unwrap().1();
    let mut v: Vec<Vec<u8>> = [
        "groups_of_groups", "soft_masks_of_soft_masks", "type_3_glyphs_of_glyphs", "functions_of_functions", "a_jpx_of_tiny_tiles", "a_jbig2_region_of_every_size", "a_fax_of_endless_rows",
        "a_value_that_holds_itself", "a_shift_past_all_bits", "widths_past_the_last_cid", "a_difference_past_all_codes",
    ]
    .iter()
    .map(|n| small(n))
    .collect();
    let b = common::everything();
    v.push(b.classic());
    v.push(b.compressed());
    v.push(b.hybrid());
    v
}

/// Fixed seed, own documents only: bytes changed, cut, doubled, and numbers, names and references swapped. By hand, a longer
/// run from more seeds: PDF_SEEDS names a folder, PDF_SECONDS a time.
#[test]
fn mutated_documents_stay_within_the_budget() {
    let mut x = 0x5EED_0106_5500_0001u64;
    let mut rnd = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 20) as usize % n.max(1)
    };
    let words: &[&str] = &[
        "0", "-1", "65536", "4294967295", "4294967296", "9223372036854775807", "-9223372036854775808", "1e9", "99999999999999999999.9", "-.0000001", "/", "<<", ">>", "[", "]", "(", ")", "R", " 0 R ", "3 0 R", "6 0 R", "null",
        "/FlateDecode", "/LZWDecode", "/ASCII85Decode", "/CCITTFaxDecode", "/JPXDecode", "/DCTDecode", "/JBIG2Decode", "/Type3", "/Type0", "/CIDFontType2", "endobj", "endstream", "stream\n", "obj", "q ", "Q ", "Do ", "trailer", "xref", "/DeviceN", "/Lab",
    ];
    let mut budget = ROOM;
    (budget.read.work, budget.draw.work) = (8_000_000, 8_000_000);
    (budget.read.mem, budget.draw.mem, budget.stream) = (3 << 20, 3 << 20, 1 << 20);
    let mut seeds = seeds();
    let more = std::env::var("PDF_SEEDS").ok().and_then(|p| std::fs::read_dir(p).ok());
    let mut more: Vec<_> = more.into_iter().flatten().map(|e| e.unwrap().path()).collect();
    more.sort();
    seeds.extend(more.iter().map(|p| std::fs::read(p).unwrap()).filter(|b| !b.is_empty()));
    let secs: Option<u64> = std::env::var("PDF_SECONDS").ok().and_then(|s| s.parse().ok());
    let (most, secs) = (if secs.is_some() { usize::MAX } else { 6000 }, secs.unwrap_or(60));
    let t = Instant::now();
    let (mut n, mut drawn) = (0, 0);
    while n < most && t.elapsed() < Duration::from_secs(secs) {
        let mut b = seeds[rnd(seeds.len())].clone();
        for _ in 0..1 + rnd(5) {
            let at = rnd(b.len());
            match rnd(6) {
                0 => b[at] = rnd(256) as u8,
                1 => b[at] = b"0123456789.-/<>[]() \nR"[rnd(22)],
                2 => drop(b.drain(at..(at + rnd(20)).min(b.len()))),
                3 => {
                    let part = b[at..(at + rnd(300)).min(b.len())].to_vec();
                    let to = rnd(b.len());
                    b.splice(to..to, part.iter().copied().cycle().take(part.len() * (1 + rnd(9))));
                }
                4 => {
                    // A number becomes another word.
                    if let Some(s) = b[at..].iter().position(u8::is_ascii_digit).map(|p| p + at) {
                        let e = b[s..].iter().position(|c| !c.is_ascii_digit()).map_or(b.len(), |p| p + s);
                        b.splice(s..e, words[rnd(words.len())].bytes());
                    }
                }
                _ => drop(b.splice(at..at, words[rnd(words.len())].bytes())),
            }
            if b.is_empty() {
                b.push(b' ');
            }
        }
        let name = format!("mutation {n}: {}", String::from_utf8_lossy(&b));
        held(&name, &b, budget, 1 << 20);
        drawn += Document::parse_within(&b, b"", &budget).is_ok_and(|d| d.pages().is_ok_and(|p| !p.is_empty())) as usize;
        if let Ok(d) = Document::parse_within(&b, b"", &budget) {
            assert!(d.save().len() < 40 * b.len() + 200_000, "{name}: saved");
            let _ = d.resolve(pdf_core::Ref { num: rnd(20) as u32, generation: 0 }) == Ok(Object::Null);
        }
        n += 1;
    }
    eprintln!("{n} mutated documents, {drawn} with a page, in {} ms", t.elapsed().as_millis());
    assert!(n >= 500, "NOT RUN pdf_core::mutated_documents_stay_within_the_budget: {n} documents in the time given");
}
