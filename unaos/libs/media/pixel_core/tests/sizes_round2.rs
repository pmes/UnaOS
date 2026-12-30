// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620, SR10623, SR10624): what the first review left: the pictures already open, a profile, a picture
//! inside an SVG, a frame's time, a kernel task's stack.

#[path = "sizes_kit/mod.rs"]
mod sizes_kit;
use pixel_core::{Animation, Budget, Error, Heap, Limit, cost, decode_first_frame_within, decode_within, play_on, still_on};
use sizes_kit::{peak_of, within};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const MIB: usize = 1 << 20;
const FIXED: usize = 24 << 10;

/// The kernel's figures (`kernel/src/allocator.rs`), over what `free` answers.
fn heap(free: fn() -> usize) -> Heap {
    let (keep, cap) = if cfg!(target_arch = "aarch64") { (16, 16) } else { (64, 128) };
    Heap { free, keep: keep << 20, cap: cap << 20 }
}
fn play(b: Vec<u8>, free: fn() -> usize) -> Result<Animation<Vec<u8>>, Error> {
    Animation::new_stepped(b, play_on(heap(free)), cost::STEP_WORK)
}

fn chunk(kind: &[u8; 4], d: &[u8]) -> Vec<u8> {
    let body = [&kind[..], d].concat();
    [&(d.len() as u32).to_be_bytes()[..], &body, &pixel_core::crc::crc32(&body).to_be_bytes()].concat()
}
/// A PNG of zeros, `n` whole frames of it at 20 ms when more than one.
fn png(side: u32, n: u32) -> Vec<u8> {
    let z = pixel_core::deflate::compress(&vec![0; (side * (side * 4 + 1)) as usize]).unwrap();
    let mut b = [&[0x89, b'P', b'N', b'G', 13, 10, 26, 10][..], &chunk(b"IHDR", &[&side.to_be_bytes()[..], &side.to_be_bytes(), &[8, 6, 0, 0, 0]].concat())].concat();
    let fctl = |seq: u32| chunk(b"fcTL", &[&seq.to_be_bytes()[..], &side.to_be_bytes(), &side.to_be_bytes(), &[0; 8], &[0, 2, 0, 100, 0, 0]].concat());
    if n > 1 {
        b.extend(chunk(b"acTL", &[n.to_be_bytes(), [0; 4]].concat()));
        b.extend(fctl(0));
    }
    b.extend(chunk(b"IDAT", &z));
    for i in 1..n {
        b.extend(fctl(i * 2 - 1));
        b.extend(chunk(b"fdAT", &[&(i * 2).to_be_bytes()[..], &z].concat()));
    }
    [b, chunk(b"IEND", &[])].concat()
}
fn gif(side: u16) -> Vec<u8> {
    let head = [&b"GIF89a"[..], &side.to_le_bytes(), &side.to_le_bytes(), &[0x80, 0, 0], &[0, 0, 0, 255, 255, 255]].concat();
    [head, [0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0].repeat(2), vec![0x3B]].concat()
}

/// P2: the largest GIF the budget takes is opened, then the largest it takes beside that one, then a third. What a kernel
/// keeps for everything else (64 MiB of 256, 16 of 48) is still free after each.
#[test]
fn pictures_opened_in_turn_leave_the_kernel_its_room() {
    let (all, keep) = if cfg!(target_arch = "aarch64") { (48 * MIB, 16 * MIB) } else { (256 * MIB, 64 * MIB) };
    within("pictures_opened_in_turn_leave_the_kernel_its_room", 60, 512, Vec::new, |_| {
        let mut open = Vec::new();
        let ((), held) = peak_of(|| {
            for _ in 0..3 {
                FREE.store(all - open.iter().map(|a: &Animation<Vec<u8>>| a.canvas().len()).sum::<usize>(), Relaxed);
                open.extend((64..=8192).rev().step_by(64).find_map(|side| Animation::new_within(gif(side), still_on(heap(|| FREE.load(Relaxed)))).ok()));
            }
        });
        assert!(!open.is_empty());
        assert!(held + keep <= all, "{} MiB held of {}", held / MIB, all / MIB);
    });
}

static FREE: AtomicUsize = AtomicUsize::new(0);

/// P4: a pixel with a profile of eight megabytes, under a budget of one.
#[test]
fn a_webp_profile_is_counted() {
    let make = || {
        let c = |k: &[u8; 4], d: &[u8]| [&k[..], &(d.len() as u32).to_le_bytes(), d, &[0][..d.len() % 2]].concat();
        // VP8L, 1 x 1: five codes of one symbol each.
        let body = [c(b"VP8X", &[0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0]), c(b"ICCP", &vec![7; 8 * MIB]), c(b"VP8L", &[0x2F, 0, 0, 0, 0, 0xE8, 0xE8, 0xE8, 0xE8, 0x0F, 0, 0, 0, 0])].concat();
        [&b"RIFF"[..], &(body.len() as u32 + 4).to_le_bytes(), b"WEBP", &body].concat()
    };
    within("a_webp_profile_is_counted", 60, 64, make, |b| {
        let small = Budget::of_bytes(MIB as u64);
        let (r, held) = peak_of(|| decode_first_frame_within(b, &small).map(|i| i.width));
        assert!(held <= MIB + FIXED, "{held} bytes held");
        assert_eq!(r, Err(Error::OverBudget(Limit::Bytes)));
    });
}

/// P5: an SVG of a dot's size with a PNG of 16 MiB in it, under a budget of four.
#[test]
#[cfg(feature = "svg")]
fn a_picture_in_an_svg_is_held_to_its_callers_budget() {
    let make = || {
        const D: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let p = png(2048, 1);
        let b64: String = p.chunks(3).flat_map(|c| {
            let v = (0..3).fold(0u32, |v, i| v << 8 | *c.get(i).unwrap_or(&0) as u32);
            (0..4).map(move |i| if i > c.len() { '=' } else { D[(v >> (18 - 6 * i) & 63) as usize] as char })
        }).collect();
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'><image width='16' height='16' href='data:image/png;base64,{b64}'/></svg>").into_bytes()
    };
    within("a_picture_in_an_svg_is_held_to_its_callers_budget", 60, 64, make, |b| {
        let small = Budget::of_bytes(4 * MIB as u64);
        let (r, held) = peak_of(|| decode_within(b, &small).map(|i| i.width));
        assert_eq!(r, Ok(16), "the picture in it is left out, not the whole");
        assert!(held <= 4 * MIB + FIXED, "{held} bytes held");
        assert_eq!(decode_within(b, &Budget::for_host()).unwrap().rgba.len(), 1024);
    });
}

/// P6: 16 megapixels fifty times a second is refused as an animation, and still shown as a picture; a screen's worth plays.
#[test]
fn an_animation_that_would_take_the_desktop_is_refused() {
    let play = |b| play(b, || 256 * MIB).map(|a| a.frame_count());
    assert_eq!(play(png(4000, 3)), Err(Error::OverBudget(Limit::Pixels)));
    assert_eq!(decode_first_frame_within(&png(2000, 3), &still_on(heap(|| 256 * MIB))).unwrap().width, 2000);
    assert_eq!(play(png(1400, 3)), Ok(3));
}

/// P9: another program takes from the heap while a picture is decoded: the heap is asked again, and what it keeps is kept.
#[test]
#[cfg(not(target_arch = "aarch64"))]
fn a_heap_that_shrinks_meanwhile_is_asked_again() {
    // Every answer is 10 MiB less than the one before.
    static FREE: AtomicUsize = AtomicUsize::new(0);
    let free = || FREE.fetch_sub(10 * MIB, Relaxed);
    let b = png(2000, 1);
    FREE.store(200 * MIB, Relaxed);
    assert_eq!(decode_first_frame_within(&b, &still_on(heap(free))).unwrap().width, 2000);
    FREE.store(88 * MIB, Relaxed); // 24 promised, 78 free when the canvas is taken
    assert_eq!(decode_first_frame_within(&b, &still_on(heap(free))).map(|i| i.width), Err(Error::OutOfMemory));
}

/// P8: every format on a kernel task's 64 KiB of stack (an unoptimised build's frames are several times the kernel's).
#[test]
fn every_format_decodes_on_a_kernel_stack() {
    let kib = if cfg!(debug_assertions) { 256 } else { 64 };
    let f = |p: &str| std::fs::read(format!("{}/tests/fixtures/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let files = [f("facetanim/ANIM3.PNG"), f("facetanim/ANIM3.GIF"), f("facetanim/ANIM3.WEBP"), f("webp/pal8v5-ll.webp"), jpeg()];
    std::thread::Builder::new().stack_size(kib << 10).spawn(move || files.iter().for_each(|b| drop(decode_within(b, &still_on(heap(|| 256 * MIB))).unwrap()))).unwrap().join().unwrap();
}
fn jpeg() -> Vec<u8> {
    raw_preview().to_vec()
}
fn raw_preview() -> &'static [u8] {
    pixel_core::raw::raw_core::synth::PREVIEW_JPEG
}

// ---- the callers this crate cannot run: the order their source has ----

fn after<'a>(src: &'a str, from: &str) -> &'a str {
    &src[src.find(from).unwrap_or_else(|| panic!("no {from:?}"))..]
}
fn source(p: &str) -> String {
    std::fs::read_to_string(format!("{}/../../../crates/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// P2: the kernel's viewer gives the old picture back before the new animation is opened, and before a still is decoded.
#[test]
fn the_viewer_closes_before_it_decodes() {
    let s = source("kernel/src/video/facet.rs");
    let open = after(&s, "fn open_inner(");
    let at = |k: &str| open.find(k).unwrap_or_else(|| panic!("no {k:?}"));
    let closed = at("    close();");
    assert!(closed < at("anim::probe(") && closed < at("budget(unwanted)"), "the old picture is still held while the new one is read");
}

/// P3: AETHER.ELF's old page gives its pictures back before the new page's are decoded.
#[test]
fn a_new_page_drops_the_old_pages_pictures_first() {
    let s = source("user-aether/src/main.rs");
    let f = after(&s, "fn image_inputs(");
    let at = |k: &str| f.find(k).unwrap_or(usize::MAX);
    assert!(at("set_images(") < at("decode_first_frame_within("), "the first set_images follows the decodes");
}
