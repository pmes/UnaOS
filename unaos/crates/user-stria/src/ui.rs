// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAMETAL (SR139): the window's primitives — a filled rect and the font8x8 grid (8 x 8 px glyphs, the SAME grid
// Aether's fallback draws with, user-aether txt.rs), clipped to the window. STRIACUT (SR10301): they draw straight into
// the window's surface (`main::Win::surf`: no back buffer, a 1080p film's room does not hold one), at the panel's scale.

/// The window's drawing surface: rows of `stride` pixels, `w x h` of them the window's, 0xFFRRGGBB. `s100` is the
/// panel's UI scale x 100: [`Surf::px`] turns a logical length into pixels.
pub struct Surf<'a> {
    pub px: &'a mut [u32],
    pub stride: usize,
    pub w: i32,
    pub h: i32,
    pub s100: i32,
}

/// The surface's alpha byte: opaque.
pub const OPAQUE: u32 = 0xFF00_0000;

impl Surf<'_> {
    /// `n` logical pixels on this panel.
    pub fn px(&self, n: i32) -> i32 {
        n * self.s100 / 100
    }
    /// The glyph grid's whole-number magnification.
    pub fn k(&self) -> i32 {
        (self.s100 / 100).max(1)
    }
}

/// Fill `[x, x + w) x [y, y + h)` with `c`, clipped.
pub fn fill(fb: &mut Surf, x: i32, y: i32, w: i32, h: i32, c: u32) {
    let (x0, y0) = (x.max(0), y.max(0));
    let (x1, y1) = ((x + w).min(fb.w), (y + h).min(fb.h));
    if x0 >= x1 {
        return;
    }
    for yy in y0..y1 {
        let row = yy as usize * fb.stride;
        fb.px[row + x0 as usize..row + x1 as usize].fill(OPAQUE | c);
    }
}

/// The width of `n` glyphs of [`text`] on `fb`.
pub fn text_w(fb: &Surf, n: usize) -> i32 {
    n as i32 * 8 * fb.k()
}

/// Draw `s` (ASCII; anything else is `?`) with its top-left at `(x, y)`; returns the pen's x after it.
pub fn text(fb: &mut Surf, x: i32, y: i32, s: &str, c: u32) -> i32 {
    let k = fb.k();
    let mut pen = x;
    for ch in s.chars() {
        let g = if (' '..='~').contains(&ch) { ch as usize } else { b'?' as usize };
        for (ry, row) in font8x8::legacy::BASIC_LEGACY[g].iter().enumerate() {
            for cx in 0..8 {
                if row & (1 << cx) != 0 {
                    fill(fb, pen + cx * k, y + ry as i32 * k, k, k, c);
                }
            }
        }
        pen += 8 * k;
    }
    pen
}

/// `s` cut to what fits `cols` glyphs (a leading `..` marks the cut; paths keep their tail).
pub fn fit(s: &str, cols: usize) -> alloc::string::String {
    let n = s.chars().count();
    if n <= cols || cols < 3 {
        return alloc::string::String::from(s);
    }
    let tail: alloc::string::String = s.chars().skip(n - (cols - 2)).collect();
    alloc::format!("..{}", tail)
}

/// `words` broken between words into lines of at most `cols` glyphs (a longer word is cut).
pub fn wrap(words: &str, cols: usize) -> alloc::vec::Vec<alloc::string::String> {
    let cols = cols.max(4);
    let mut lines = alloc::vec![alloc::string::String::new()];
    for w in words.split(' ') {
        let mut w: alloc::vec::Vec<char> = w.chars().collect();
        loop {
            let l = lines.last_mut().expect("never empty");
            let used = l.chars().count();
            let sep = (used > 0) as usize;
            if used + sep + w.len() <= cols {
                if sep == 1 {
                    l.push(' ');
                }
                l.extend(w.iter());
                break;
            }
            if used == 0 {
                l.extend(w.drain(..cols));
            }
            lines.push(alloc::string::String::new());
        }
    }
    lines
}

/// `m:ss` for `ms`.
pub fn clock_text(ms: u64) -> alloc::string::String {
    let s = ms / 1000;
    alloc::format!("{}:{:02}", s / 60, s % 60)
}
