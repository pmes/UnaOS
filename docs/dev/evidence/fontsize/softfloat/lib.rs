// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): font_core as the x86_64 kernel builds it (`x86_64-unaos.json`: no SSE, software float), behind
//! integer-only calls `main.c` times. No float crosses the border, so the two float ABIs never meet.
#![no_std]
extern crate alloc;
use core::alloc::{GlobalAlloc, Layout};
use font_core::ui::{Engine, Role, Style};
use font_core::{Font, RenderMode, ShapeOptions};

extern "C" {
    fn aligned_alloc(a: usize, n: usize) -> *mut u8;
    fn free(p: *mut u8);
    fn abort() -> !;
}
struct Libc;
unsafe impl GlobalAlloc for Libc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let a = l.align().max(16);
        aligned_alloc(a, l.size().next_multiple_of(a))
    }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        free(p)
    }
}
#[global_allocator]
static A: Libc = Libc;
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { abort() }
}

fn bytes<'a>(p: *const u8, n: usize) -> &'a [u8] {
    unsafe { core::slice::from_raw_parts(p, n) }
}
/// `wght` 0 is the default instance.
fn face<'a>(p: *const u8, n: usize, wght: u32) -> Font<'a> {
    let f = Font::parse(bytes(p, n)).ok().unwrap();
    if wght == 0 { f } else { f.with_variations(&[(*b"wght", wght as f32)]) }
}
/// Opens the face and asks what the kernel asks of one it has just read.
#[no_mangle]
pub extern "C" fn fs_open(p: *const u8, n: usize) -> usize {
    let Ok(f) = Font::parse(bytes(p, n)) else { return 0 };
    let mut e = Engine::new(1 << 20);
    e.add_face("f", Role::Sans, false, f);
    let _ = (e.fit_size(Role::Sans, Some(20.0), 40.0), e.fit_size_mean(Role::Sans, true, 20.0, 40.0), e.line_metrics(Role::Sans, 26.0));
    1
}
#[no_mangle]
pub extern "C" fn fs_glyphs(p: *const u8, n: usize) -> usize {
    face(p, n, 0).num_glyphs as usize
}
/// One glyph at `px`: its bitmap's bytes.
#[no_mangle]
pub extern "C" fn fs_glyph(p: *const u8, n: usize, wght: u32, gid: u32, px: u32) -> usize {
    font_core::raster::rasterize_glyph_mode(&face(p, n, wght), gid as u16, px as f32, 0.25, 0.0, RenderMode::SkiaAaa).map_or(0, |b| b.data.len())
}
/// One line shaped: its glyphs.
#[no_mangle]
pub extern "C" fn fs_shape(p: *const u8, n: usize, wght: u32, t: *const u8, tn: usize) -> usize {
    font_core::shape(&face(p, n, wght), core::str::from_utf8(bytes(t, tn)).unwrap(), &ShapeOptions::default()).len()
}
/// One line shaped and drawn by the desktop's engine, nothing cached; drawn `times` over.
#[no_mangle]
pub extern "C" fn fs_draw(p: *const u8, n: usize, t: *const u8, tn: usize, px: u32, times: usize) -> usize {
    let mut e = Engine::new(2 << 20);
    e.add_face("f", Role::Sans, false, face(p, n, 0));
    let mut dots = 0usize;
    for _ in 0..times {
        e.draw_with(bytes(t, tn), Style::new(Role::Sans, false, px as f32), 0.0, 40.0, None, None, 0, &mut |_, _, a| dots += a as usize);
    }
    dots
}
/// The same line as a strip painter draws it: once for each of `px` + 10 rows, the baseline at row `px`.
#[no_mangle]
pub extern "C" fn fs_rows(p: *const u8, n: usize, t: *const u8, tn: usize, px: u32) -> usize {
    let mut e = Engine::new(2 << 20);
    e.add_face("f", Role::Sans, false, face(p, n, 0));
    let mut dots = 0usize;
    for r in 0..px as i32 + 10 {
        e.draw_with(bytes(t, tn), Style::new(Role::Sans, false, px as f32), 0.0, px as f32, None, Some(r), 0, &mut |_, _, a| dots += a as usize);
    }
    dots
}
/// A console of `cells` cells of 7 px drawn cell by cell in bold, `times` over: every printable ASCII character in turn.
#[no_mangle]
pub extern "C" fn fs_console(p: *const u8, n: usize, cells: usize, times: usize) -> usize {
    let mut e = Engine::new(2 << 20);
    e.add_face("f", Role::Mono, false, face(p, n, 0));
    let mut dots = 0usize;
    for k in (0..times).flat_map(|_| 0..cells) {
        e.draw_char_with(char::from(33 + (k % 94) as u8), Style::new(Role::Mono, true, 14.0), (k % 270) as f32 * 7.0, 14.0, 0, &mut |_, _, a| dots += a as usize);
    }
    dots
}
