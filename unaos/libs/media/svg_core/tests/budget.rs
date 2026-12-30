// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10650-SR10654): what a picture uses is counted, and held to the kernel's room, x86_64's and aarch64's. The
//! memory is counted twice: by the crate, and by this binary's allocator, which the crate does not know of.

#[path = "hostile/fixtures.rs"]
mod fixtures;
mod hostile;
mod sizes_kit;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};
use svg_core::{Budget, DecodedImage, Meter, Options, Stop, Svg};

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

/// The most the kernel gives one picture: on aarch64, and on x86_64.
const SMALL: Budget = Budget::of_bytes(16 << 20, Budget::PICTURE_WORK);
const LARGE: Budget = Budget::of_bytes(128 << 20, Budget::PICTURE_WORK);

fn dec(b: &[u8]) -> Option<DecodedImage> {
    // As the kernel's hook: what does not fit whole comes at a part of its size.
    let i = pixel_core::decode_reduced_within(b, (u32::MAX, u32::MAX), &pixel_core::Budget::new(1 << 20, 8 << 20, svg_core::picture_work(b)?)).ok()?;
    Some(DecodedImage { width: i.width as usize, height: i.height as usize, rgba: i.rgba() })
}

/// What reading and drawing `b` used on ONE count, the file's own bytes on it, asserted against `budget`: the crate's
/// count and the allocator's.
fn held(name: &str, b: &[u8], budget: Budget, slack: usize) -> (Option<Stop>, Option<svg_core::Pixmap>) {
    let opts = Options { image_decoder: Some(dec), languages: vec!["en"], ..Options::default() };
    let m = Meter::new(budget);
    if !m.hold(b.len()) {
        return (m.stopped(), None);
    }
    let before = LIVE.get();
    PEAK.set(before);
    let pix = Svg::parse_with(b, &m).ok().and_then(|s| s.render_with(s.size().0, s.size().1, &opts, &m).ok());
    let peak = (PEAK.get() - before) as usize + b.len();
    let (work, mem, _) = m.used();
    assert!(work <= budget.work && mem <= budget.mem, "{name}: used {work} units, {mem} bytes");
    assert!(peak <= budget.mem + slack, "{name}: held {peak} bytes of the heap; counted {mem}, allowed {} and {slack}", budget.mem);
    (m.stopped(), pix)
}

#[test]
fn every_hostile_picture_stays_within_the_kernels_budget() {
    for (name, b) in hostile::cases() {
        // What small allocations and the lists of text take beside the count: over the kernel's 16 MiB it keeps as much free.
        let stop = [SMALL, LARGE].map(|m| held(name, &b, m, 4 << 20).0);
        eprintln!("{name}: {} bytes, refused {stop:?}", b.len());
    }
}

/// The fixtures are whole pictures: nothing in them is refused.
#[test]
fn every_fixture_is_drawn_whole() {
    for (name, body) in fixtures::FIXTURES {
        let (stop, pix) = held(name, &fixtures::picture(body), SMALL, 1 << 20);
        assert_eq!(stop, None, "{name}");
        // Text needs fonts, which no caller on the metal gives.
        assert!(*name == "text" || pix.unwrap().data.iter().any(|&v| v != 0), "{name} is blank");
    }
}

/// Past the budget the picture is what was drawn so far.
#[test]
fn what_was_drawn_stays() {
    let mut s = String::from("<rect width='20' height='150' fill='lime'/>");
    s += &"<rect x='50' width='150' height='150' fill='red'/>".repeat(4000);
    let (stop, pix) = held("what_was_drawn_stays", &fixtures::picture(&s), SMALL, 1 << 20);
    assert_eq!(stop, Some(Stop::Work));
    let pix = pix.unwrap();
    assert_eq!(pix.data[..4], [0, 255, 0, 255]);
    // A raster of an absurd size is refused by itself: what comes after it is drawn.
    let s = "<rect width='9' height='9' style='filter:url(#f)' transform='matrix(1 1 1 1.0000001 0 0)'/><filter id='f'><feOffset/></filter><rect width='200' height='150' fill='lime'/>";
    let (stop, pix) = held("absurd", &fixtures::picture(s), SMALL, 1 << 20);
    assert_eq!(stop, Some(Stop::Pixels));
    assert_eq!(pix.unwrap().data[..4], [0, 255, 0, 255]);
}

/// The heap is asked, and not the figure alone: what others take from it meanwhile is not this picture's to have.
#[test]
fn a_heap_others_use_is_asked_again() {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static FREE: AtomicUsize = AtomicUsize::new(256 << 20);
    let budget = Budget::of_live(|| FREE.load(Relaxed));
    assert_eq!(budget.mem, if cfg!(target_arch = "aarch64") { 16 << 20 } else { 128 << 20 });
    let b = fixtures::picture(fixtures::FIXTURES[0].1);
    let s = Svg::parse_within(&b, &budget).unwrap();
    assert!(s.render_within(200, 150, &Options::default(), &budget).is_ok());
    let keep = budget.live.unwrap().keep;
    FREE.store(keep + 100_000, Relaxed);
    let m = Meter::new(budget);
    assert!(s.render_with(200, 150, &Options::default(), &m).is_err() && m.stopped() == Some(Stop::Memory));
    // Half of what is free, and never into what is kept.
    assert_eq!(Budget::of_heap(keep).mem, 0);
    assert_eq!(Budget::of_heap(keep + 5).mem, 5);
}

/// A region larger than the memory left is made in bands of rows, and is the same picture.
#[test]
fn bands_are_the_same_picture() {
    let b = fixtures::picture(fixtures::FIXTURES[1].1);
    let s = Svg::parse(&b).unwrap();
    let whole = s.render_within(800, 600, &Options::default(), &Budget::for_host()).unwrap();
    let m = Meter::new(Budget { mem: 800 * 600 * 5 + 1_200_000, ..SMALL });
    let banded = s.render_with(800, 600, &Options::default(), &m).unwrap();
    assert_eq!(m.stopped(), None);
    let far = whole.data.iter().zip(&banded.data).filter(|(a, b)| a.abs_diff(**b) > 1).count();
    assert_eq!(far, 0, "bytes further apart than rounding");
}

/// Reading and drawing fit 48 KiB of stack, of the 64 a kernel thread has; unoptimised frames are given twelve times that,
/// the scale the crate itself uses. An overflow kills the process, so it is a child's.
#[test]
fn a_kernel_threads_stack_is_enough() {
    let scale = if cfg!(debug_assertions) { 12 } else { 1 };
    sizes_kit::within("a_kernel_threads_stack_is_enough", 240, 0, Vec::new, |_| {
        let mut all = hostile::cases();
        all.extend(fixtures::FIXTURES.iter().map(|(n, b)| (*n, fixtures::picture(b))));
        for (name, b) in all {
            eprintln!("{name}");
            let draw = move || {
                // The decoder's own stack is not this crate's.
                let Ok(s) = Svg::parse_within(&b, &LARGE) else { return };
                let _ = s.render_within(s.size().0, s.size().1, &Options::default(), &LARGE);
            };
            std::thread::Builder::new().stack_size(scale * (48 << 10)).spawn(draw).unwrap().join().unwrap();
        }
    });
}

/// Fixed seed, fixtures only: bytes changed, cut, doubled, and numbers and names swapped between the pictures.
#[test]
fn mutated_pictures_stay_within_the_budget() {
    let mut x = 0x5EED_0106_5000_0001u64;
    let mut rnd = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 20) as usize % n.max(1)
    };
    let words: &[&str] = &[
        "9e30", "-1e-30", "0", "1e308", "-9e9", "NaN", "4294967296", "%", "url(#g)", "url(#m)", "url(#f)", "#s", "data:image/svg+xml,", "<use href='#g'/>", "<g opacity='.5'>", "</g>", ")(", "\u{e9}", "&#", "'", "/>",
    ];
    let budget = Budget { work: 6_000_000, mem: 12 << 20, ..SMALL };
    let t = Instant::now();
    let mut n = 0;
    while n < 6000 && t.elapsed() < Duration::from_secs(60) {
        let mut b = fixtures::picture(fixtures::FIXTURES[rnd(fixtures::FIXTURES.len())].1);
        for _ in 0..1 + rnd(6) {
            let at = rnd(b.len());
            match rnd(6) {
                0 => b[at] = rnd(256) as u8,
                1 => b[at] = b"0123456789.-eE%#() '\"<>"[rnd(23)],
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
        }
        let name = format!("mutation {n}: {}", String::from_utf8_lossy(&b));
        held(&name, &b, budget, 2 << 20);
        n += 1;
    }
    eprintln!("{n} mutated pictures in {} ms", t.elapsed().as_millis());
    assert!(n >= 500, "NOT RUN svg_core::mutated_pictures_stay_within_the_budget: {n} pictures in the time given");
}

/// GLYPHSTEPS: a good shape of very many edges is drawn, whoever counts them. (font_core's rasterizer, once it has a budget of
/// its own, gives one up at some 150,000 when it is not told what we have.)
#[test]
fn a_shape_of_200_000_edges_is_drawn() {
    // A comb of strokes one after the other over the whole canvas, each a closed box.
    let mut d = String::new();
    for i in 0..50_000 {
        d += &format!("M{} {}h2v1h-2z", i % 100 * 2, i / 100 % 150);
    }
    let (stop, pix) = held("200,000 edges", &fixtures::picture(&format!("<path d='{d}' fill='red'/>")), LARGE, 1 << 20);
    assert_eq!(stop, None);
    let pix = pix.unwrap();
    assert_eq!(pix.data[(75 * pix.w + 100) * 4..][..4], [255, 0, 0, 255]);
    // One the work ends in is not there, and that is said.
    let mut less = LARGE;
    less.work /= 100;
    assert_eq!(held("less work", &fixtures::picture(&format!("<path d='{d}' fill='red'/>")), less, 1 << 20).0, Some(Stop::Work));
}

/// A picture inside a drawing that is too large for the room, or damaged, is a grey box in its place; the drawing is all there.
#[test]
fn a_picture_inside_is_never_nothing() {
    let b64 = hostile::b64;
    let png = |w: u32, h: u32| -> Vec<u8> {
        let chunk = |kind: &[u8], d: &[u8]| {
            let body = [kind, d].concat();
            let crc = !body.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ b as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }));
            [&(d.len() as u32).to_be_bytes()[..], &body, &crc.to_be_bytes()].concat()
        };
        let row = [&[0][..], &[200, 0, 0].repeat(w as usize)].concat();
        let head = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
        [&b"\x89PNG\r\n\x1a\n"[..], &chunk(b"IHDR", &head), &chunk(b"IDAT", &pixel_core::deflate::compress(&row.repeat(h as usize)).unwrap()), &chunk(b"IEND", b"")].concat()
    };
    let mut bad = png(40, 30);
    bad.truncate(60);
    for (name, b, grey) in [("whole", png(40, 30), false), ("too large", png(4000, 3000), false), ("damaged", bad, true)] {
        let url = b64(&b);
        for s in [
            format!("<image x='50' y='50' width='40' height='30' href='data:image/png;base64,{url}'/>"),
            format!("<filter id='f' x='0' y='0' width='1' height='1'><feImage x='50' y='50' width='40' height='30' href='data:image/png;base64,{url}'/></filter><rect width='200' height='150' filter='url(#f)'/>"),
        ] {
            let (stop, pix) = held(name, &fixtures::picture(&(s + "<rect width='20' height='20' fill='lime'/>")), Budget { work: 1 << 33, ..SMALL }, 4 << 20);
            let pix = pix.unwrap();
            let at = |x: usize, y: usize| pix.data[(y * pix.w + x) * 4];
            assert_eq!(stop, None, "{name}");
            assert_eq!(pix.data[..4], [0, 255, 0, 255], "{name}");
            assert!(at(70, 65).abs_diff(if grey { 128 } else { 200 }) <= 1, "{name}: {}", at(70, 65));
        }
    }
}
