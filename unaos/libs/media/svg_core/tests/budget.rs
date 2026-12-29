// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10650-SR10654): what a picture uses is counted, and held to `Budget::PICTURE`, the kernel's. The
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

fn dec(b: &[u8]) -> Option<DecodedImage> {
    let i = pixel_core::decode_first_frame(b).ok()?;
    Some(DecodedImage { width: i.width as usize, height: i.height as usize, rgba: i.rgba })
}

/// What the two halves of drawing `b` used, asserted against `budget`: the crate's count and the allocator's.
fn held(name: &str, b: &[u8], budget: Budget, slack: usize) -> (Option<Stop>, Option<svg_core::Pixmap>) {
    let opts = Options { image_decoder: Some(dec), languages: vec!["en"], ..Options::default() };
    let peak = |f: &mut dyn FnMut()| {
        let before = LIVE.get();
        PEAK.set(before);
        f();
        (PEAK.get() - before) as usize
    };
    let check = |what: &str, m: &Meter, peak: usize| {
        let (work, mem, _) = m.used();
        assert!(work <= budget.work && mem <= budget.mem, "{name}: {what} used {work} units, {mem} bytes");
        assert!(peak <= budget.mem + slack, "{name}: {what} held {peak} bytes of the heap; counted {mem}, allowed {} and {slack}", budget.mem);
    };
    let m = Meter::new(budget);
    let mut svg = None;
    let p = peak(&mut || svg = Svg::parse_with(b, &m).ok());
    check("the parse", &m, p);
    let Some(svg) = svg else { return (m.stopped(), None) };
    let (w, h) = svg.size();
    let m = Meter::new(budget);
    let mut pix = None;
    let p = peak(&mut || pix = svg.render_with(w, h, &opts, &m).ok());
    check("the render", &m, p);
    (m.stopped(), pix)
}

#[test]
fn every_hostile_picture_stays_within_the_kernels_budget() {
    for (name, b) in hostile::cases() {
        let (stop, _) = held(name, &b, Budget::PICTURE, 4 << 20);
        eprintln!("{name}: {} bytes, refused {stop:?}", b.len());
    }
}

/// The fixtures are whole pictures: nothing in them is refused.
#[test]
fn every_fixture_is_drawn_whole() {
    for (name, body) in fixtures::FIXTURES {
        let (stop, pix) = held(name, &fixtures::picture(body), Budget::PICTURE, 1 << 20);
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
    let (stop, pix) = held("what_was_drawn_stays", &fixtures::picture(&s), Budget::PICTURE, 1 << 20);
    assert_eq!(stop, Some(Stop::Work));
    let pix = pix.unwrap();
    assert_eq!(pix.data[..4], [0, 255, 0, 255]);
    // A raster of an absurd size is refused by itself: what comes after it is drawn.
    let s = "<rect width='9' height='9' style='filter:url(#f)' transform='matrix(1 1 1 1.0000001 0 0)'/><filter id='f'><feOffset/></filter><rect width='200' height='150' fill='lime'/>";
    let (stop, pix) = held("absurd", &fixtures::picture(s), Budget::PICTURE, 1 << 20);
    assert_eq!(stop, Some(Stop::Memory));
    assert_eq!(pix.unwrap().data[..4], [0, 255, 0, 255]);
}

/// A region larger than the memory left is made in bands of rows, and is the same picture.
#[test]
fn bands_are_the_same_picture() {
    let b = fixtures::picture(fixtures::FIXTURES[1].1);
    let s = Svg::parse(&b).unwrap();
    let whole = s.render(800, 600, &Options::default()).unwrap();
    let m = Meter::new(Budget { mem: 800 * 600 * 5 + 1_200_000, ..Budget::PICTURE });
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
                let Ok(s) = Svg::parse_within(&b, &Budget::PICTURE) else { return };
                let _ = s.render_within(s.size().0, s.size().1, &Options::default(), &Budget::PICTURE);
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
    let budget = Budget { work: 6_000_000, mem: 12 << 20, ..Budget::PICTURE };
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
