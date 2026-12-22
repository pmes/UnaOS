// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! CHARTER: Kernel — wm (the words on the glass when the machine dies; no program is alive to own them)
//!
//! STOPSCREEN (LEDGER SR10306): the words on the glass when the machine dies. `fbcon::panic_screen` paints them on every
//! build; on x86 `wc`, `panicscreen` lays its own four lines out with [`block`].
//!
//! One block, left-aligned, centred on the panel: the headline one step larger, the sentences, then the detail in a
//! dimmer ink. One line is about 1/30 of the panel's height. Lines wrap at the margin, so nothing is cut.
//!
//! It may run on an emergency stack with any lock held by a dead task: no lock, no heap, no font cache. The panel comes
//! from atomics `fbcon::init` wrote, and every pixel is bounds-checked.
use super::font::{self, CELL_H, CELL_W};
use super::framebuffer::FrameBuffer;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use unaos_boot_info::{FrameBufferInfo, PixelFormat};

pub const HEAD: &str = "UnaOS stopped.";
/// The sentence for a stop that has no better one.
pub const ERROR: &str = "The kernel hit an error it cannot recover from.";
pub const RESTART: &str = "Turn the power off and on to start again.";

const BG: u32 = super::PANEL_BG;
/// The two inks. They stand here because the stop screen is the kernel's and names no palette; `video::theme` takes them from here.
pub const PANIC_INK: u32 = 0x00EC_ECEE;
pub const PANIC_INK_SMALL: u32 = 0x00A0_A0A6;
const INK: u32 = PANIC_INK;
const DIM: u32 = PANIC_INK_SMALL;

/// The console's panel: base, length, width, height, stride, bytes a pixel, format.
static PANEL: [AtomicUsize; 7] = [const { AtomicUsize::new(0) }; 7];
static UP: AtomicBool = AtomicBool::new(false);
/// The words are on the glass, whole.
static DONE: AtomicBool = AtomicBool::new(false);
static TRIES: AtomicUsize = AtomicUsize::new(0);

/// `fbcon::init`: the panel to paint on. The base goes first and last, so a reader sees no panel or a whole one.
pub fn publish(base: usize, len: usize, i: FrameBufferInfo) {
    let format = match i.pixel_format {
        PixelFormat::Rgb => 1,
        PixelFormat::Bgr => 2,
        PixelFormat::U8 => 3,
        _ => 0,
    };
    PANEL[0].store(0, SeqCst);
    for (at, v) in [len, i.width, i.height, i.stride, i.bytes_per_pixel, format].into_iter().enumerate() {
        PANEL[at + 1].store(v, SeqCst);
    }
    PANEL[0].store(base, SeqCst);
}

/// The published panel (`is_ready()` false before the first [`publish`]).
pub fn panel() -> FrameBuffer {
    let v = |at: usize| PANEL[at].load(SeqCst);
    let pixel_format = match v(6) {
        1 => PixelFormat::Rgb,
        2 => PixelFormat::Bgr,
        3 => PixelFormat::U8,
        _ => PixelFormat::Unknown,
    };
    let mut fb = FrameBuffer::new();
    fb.init(v(0), v(1), FrameBufferInfo { width: v(2), height: v(3), stride: v(4), bytes_per_pixel: v(5), pixel_format });
    fb
}

/// The stop screen holds the glass: the console paints nothing over it (`fbcon::gui_held`).
#[inline]
pub fn up() -> bool {
    UP.load(Relaxed)
}

/// One paragraph on the stack. What does not fit is dropped; a line break is a space, a non-ASCII character a dash.
struct Para {
    b: [u8; 192],
    n: usize,
}
impl Para {
    fn of(args: fmt::Arguments) -> Para {
        let mut p = Para { b: [0; 192], n: 0 };
        let _ = p.write_fmt(args);
        p
    }
    fn get(&self) -> &[u8] {
        &self.b[..self.n]
    }
}
impl Write for Para {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for ch in s.chars() {
            let Some(at) = self.b.get_mut(self.n) else { break };
            *at = match ch {
                ' '..='~' => ch as u8,
                '\0'..='\x1f' => b' ',
                _ => b'-',
            };
            self.n += 1;
        }
        Ok(())
    }
}

/// `fbcon::panic_screen`: the headline, `what` happened, how to restart, and `detail` for whoever repairs it (may be
/// empty). The first stop keeps the glass; a second one paints only if the first died before its words were up. The words
/// go up before the detail is formatted, which can fail in its turn.
pub fn stop(what: fmt::Arguments, detail: fmt::Arguments) {
    UP.store(true, SeqCst);
    if DONE.load(SeqCst) || TRIES.fetch_add(1, SeqCst) >= 2 {
        return;
    }
    let fb = panel();
    let what = Para::of(what);
    let words = [HEAD.as_bytes(), what.get(), RESTART.as_bytes()];
    block(&fb, &words, 3, None);
    DONE.store(true, SeqCst);
    let detail = Para::of(detail);
    if detail.n > 0 {
        block(&fb, &[words[0], words[1], words[2], detail.get()], 3, None);
    }
}

/// `s` in lines of at most `cols` characters, broken at spaces where there is one.
fn wrap(mut s: &[u8], cols: usize, mut line: impl FnMut(&[u8])) {
    let cols = cols.max(1);
    while !s.is_empty() {
        let mut n = s.len().min(cols);
        if n < s.len() && s[n] != b' ' {
            n = s[..n].iter().rposition(|&b| b == b' ').filter(|&p| p > 0).unwrap_or(n);
        }
        line(&s[..n]);
        s = &s[n..];
        while let [b' ', rest @ ..] = s {
            s = rest;
        }
    }
}

/// Walk the block at scale `k`: `each(paragraph, y from the block's top, scale, line)`. Returns its `(width, height)`.
fn layout(words: &[&[u8]], dim_from: usize, k: usize, room: usize, mut each: impl FnMut(usize, usize, usize, &[u8])) -> (usize, usize) {
    let pitch = CELL_H * k * 5 / 4;
    let (mut w, mut y) = (0, 0);
    for (i, s) in words.iter().enumerate() {
        let (k, step) = if i == 0 { (k + 1, CELL_H * (k + 1)) } else { (k, pitch) };
        if i == 1 || i == dim_from {
            y += pitch / 2;
        }
        wrap(s, room / (CELL_W * k), |l| {
            each(i, y, k, l);
            w = w.max(l.len() * CELL_W * k);
            y += step;
        });
    }
    (w, y)
}

/// Paint `words` (the first is the headline; from `dim_from` on in the dimmer ink) on a cleared panel. `only`: repaint
/// that paragraph in place and touch nothing else.
pub fn block(fb: &FrameBuffer, words: &[&[u8]], dim_from: usize, only: Option<usize>) {
    if !fb.is_ready() {
        return;
    }
    let (pw, ph) = (fb.width(), fb.height());
    // The line height nearest 1/30 of the panel's; smaller if the block would not fit between the margins.
    let mut k = ((ph + 15 * CELL_H) / (30 * CELL_H)).max(1);
    let (room, w, h) = loop {
        let margin = 2 * CELL_H * k;
        let room = pw.saturating_sub(2 * margin);
        let (w, h) = layout(words, dim_from, k, room, |_, _, _, _| {});
        if k == 1 || (w <= room && h + 2 * margin <= ph) {
            break (room, w, h);
        }
        k -= 1;
    };
    let (x, top) = (pw.saturating_sub(w) / 2, ph.saturating_sub(h) / 2);
    if only.is_none() {
        fb.fill_screen(BG);
    }
    layout(words, dim_from, k, room, |i, y, k, l| {
        if only.is_some_and(|o| o != i) {
            return;
        }
        if only.is_some() {
            fb.fill_rect(x, top + y, w, CELL_H * k, BG);
        }
        line(fb, l, x, top + y, k, if i >= dim_from { DIM } else { INK }, i == 0);
        if only.is_some() {
            fb.flush_rect(x, top + y, w, CELL_H * k);
        }
    });
    if only.is_none() {
        fb.flush_all();
    }
}

fn line(fb: &FrameBuffer, s: &[u8], x: usize, y: usize, k: usize, ink: u32, bold: bool) {
    for (i, &ch) in s.iter().enumerate() {
        for (ry, row) in font::glyph(ch, bold, font::Face::Body).iter().enumerate() {
            for (rx, &a) in row.iter().enumerate().filter(|(_, a)| **a != 0) {
                fb.fill_rect(x + (i * CELL_W + rx) * k, y + ry * k, k, k, font::blend(BG, ink, a));
            }
        }
    }
}
