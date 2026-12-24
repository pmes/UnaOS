// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A FOLDER AS A GRID OF PICTURES (BROWSER-GRID, LEDGER SR1831; Peter, R144: "images could show thumbnails"). CHARTER: Matrix —
//! shared-core. The second way [`Pane`] shows its rows: the same rows in the same order, so what a person selected, where
//! they were and the card go with them ([`Pane::switch`]). What is asked for and when is [`crate::browse`]'s.
//!
//! | what | shows |
//! |---|---|
//! | a picture, a document's first page | itself, centred in its place, never enlarged |
//! | a film | its poster on a plate, with a small film mark: a poster alone would pass for a photo |
//! | anything else, and a file that turns out to show no picture | its glyph ([`crate::browse::GLYPHS`]), large |
//!
//! **Nothing moves when a picture arrives.** A picture's place is a plain rectangle of the picture's own shape, there as soon
//! as its size is known ([`crate::card::Previews::size`]), and the picture takes that same rectangle; before that a small
//! glyph alone says what is coming. A film's place is its plate, whatever shape its poster has.
//!
//! **A long name** is cut in its middle, letters counted, so its end stays; the card has all of it.
//!
//! **A name never seen costs time to shape**, and a fling can show 150 of them at once: a face may say it has none left in this
//! frame ([`Text::ready`]). The first ones from the top are drawn, the others have their place and come with the next frames.

use alloc::string::String;
use alloc::vec::Vec;

use crate::browse::{GLYPH, GRID_PIC_H, GRID_PIC_W, Glyph, Mode, Pane, Shows, compose, content_h, glyph_ink, glyph_of, glyph_rgba, grid_name, grid_picture, item_rect, shows, visible};
use crate::card::{Preview, PreviewKind, Still};
use crate::face::{Text, fill, frame, rgba, tok};
use crate::treemap::Rect;
use crate::words;

/// The large glyph's side.
pub const LARGE: i32 = 48;

/// Where the last step between list and grid came from: gone back to exactly while nothing has moved since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Left {
    /// What was selected and what had the card then, and the scroll of the view stepped to.
    of: (Option<usize>, Option<usize>),
    here: i32,
    there: i32,
}

/// What a cell shows in its picture's place; every rectangle is in the view's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell<'a> {
    /// Its glyph, large.
    Glyph(Glyph, Rect),
    /// Its picture is coming: the place it will have where its size is known, and its glyph, small.
    Coming(Option<Rect>, Glyph),
    /// Its picture, and the place that was kept for it.
    Picture(&'a Still, Rect),
}

fn centred(at: Rect, w: i32, h: i32) -> Rect {
    Rect::new(at.x + (at.w - w) / 2, at.y + (at.h - h) / 2, w, h)
}

impl Pane {
    /// What the cell of row `i` shows, and where.
    pub fn cell(&self, i: usize) -> Cell<'_> {
        let (r, c, p) = (&self.rows()[i], self.row_rect(i), grid_picture());
        let place = Rect::new(c.x + p.x, c.y + p.y, p.w, p.h);
        let large = Cell::Glyph(glyph_of(&r.name, r.kind), centred(place, LARGE, LARGE));
        let Shows::Picture(kind, glyph) = shows(&r.name, r.kind) else { return large };
        let kept = match (kind, self.shapes[i]) {
            (PreviewKind::Film, _) => Some(place),
            (_, (0, 0)) => None,
            (_, (w, h)) => Some(centred(place, w as i32, h as i32)),
        };
        match self.pics.get(&r.path) {
            Some(Preview::Still { still, .. } | Preview::Stored(still)) if still.w <= GRID_PIC_W as u32 && still.h <= GRID_PIC_H as u32 => {
                Cell::Picture(still, kept.unwrap_or_else(|| centred(place, still.w as i32, still.h as i32)))
            }
            None | Some(Preview::Pending) => Cell::Coming(kept, glyph),
            _ => large,
        }
    }

    /// The first row that is whole in the view (else the first in it).
    pub(crate) fn first_whole(&self) -> Option<usize> {
        let mut seen = visible(self.mode, self.view, self.rows().len());
        let first = seen.clone().next();
        seen.find(|&i| self.whole(i)).or(first)
    }

    fn whole(&self, i: usize) -> bool {
        let r = self.row_rect(i);
        r.y >= 0 && r.y + r.h <= self.view.h
    }

    /// The scroll that shows row `i` at `y` of the view, whole where the view has the room, inside the content's two ends.
    pub(crate) fn scroll_for(&self, i: usize, y: i32) -> i32 {
        let r = item_rect(self.mode, self.view.w, i);
        let end = (content_h(self.mode, self.view.w, self.rows().len()) - self.view.h).max(0);
        (r.y - y.min(self.view.h - r.h).max(0)).clamp(0, end)
    }

    /// Show the same rows as `mode`. One thing keeps its height in the view: the card's, else the selected one if it is in
    /// view, else the first; stepped back with nothing moved since, the view is exactly as it was left. The card stays with
    /// its thing, and the answer it has, until the pointer moves.
    pub fn switch(&mut self, mode: Mode) {
        if mode == self.mode {
            return;
        }
        let selected = self.selected().filter(|i| visible(self.mode, self.view, self.rows().len()).contains(i));
        let kept = self.card.as_ref().map(|c| c.item).or(selected).or_else(|| self.first_whole());
        let (there, of) = (self.view.scroll, (self.selected(), self.card.as_ref().map(|c| c.item)));
        if let Some(item) = kept {
            let y = self.row_rect(item).y;
            self.mode = mode;
            self.view.scroll = match self.back {
                Some(b) if b.of == of && b.here == there => b.there,
                _ => self.scroll_for(item, y),
            };
            self.back = Some(Left { of, here: self.view.scroll, there });
        }
        self.mode = mode;
        self.pics.clear(); // made for places of another size; the service has them
        let c = self.card.take().map(|mut c| {
            let row = self.row_rect(c.item);
            c.moved(self.anchor(row, c.by_key), row, self.bounds);
            c
        });
        if c.is_none() {
            self.browse.lift();
        }
        self.card = c;
    }
}

/// The grid in the pane's view (`view.w x view.h` RGBA).
pub fn paint(p: &Pane, dark: bool, labels: Option<&mut dyn Text>) -> Vec<u8> {
    let (w, h) = (p.view().w.max(0), p.view().h.max(0));
    let mut px = alloc::vec![0u8; w as usize * h as usize * 4];
    paint_on(p, &mut px, h, 0, dark, labels);
    px
}

/// The same straight into a larger picture (`view.w x h` RGBA), its view beginning `down` rows from the top (NEW-WINDOW FRAMES, LEDGER
/// SR1859: a picture of its own, copied, is as much memory again to touch). A cell that begins above the view is drawn over the
/// rows above it too: the caller draws those afterwards.
pub(crate) fn paint_on(p: &Pane, px: &mut [u8], h: i32, down: i32, dark: bool, mut labels: Option<&mut dyn Text>) {
    use palette_core as c;
    let w = p.view().w.max(0);
    fill(px, w, h, Rect::new(0, down, w, p.view().h), tok(c::SURFACE_SIDEBAR, dark));
    let on = |r: Rect| Rect::new(r.x, r.y + down, r.w, r.h);
    let (ink, plate) = (glyph_ink(dark), tok(c::LINE_SUBTLE, dark));
    let mut large: Vec<(Glyph, Vec<u8>)> = Vec::new();
    for i in visible(Mode::Grid, p.view(), p.rows().len()) {
        let at = on(p.row_rect(i));
        let r = Rect::new(at.x + 2, at.y + 2, at.w - 4, at.h - 4);
        if p.is_chosen(i) {
            fill(px, w, h, r, tok(c::SURFACE_SUNKEN, dark));
            frame(px, w, h, r, 2, rgba(c::ACCENTS[0]));
        }
        if p.framed(i) {
            frame(px, w, h, r.inset(if p.is_chosen(i) { 3 } else { 0 }), 1, tok(c::TEXT_PRIMARY, dark));
        }
        let film = matches!(shows(&p.rows()[i].name, p.rows()[i].kind), Shows::Picture(PreviewKind::Film, _));
        match p.cell(i) {
            Cell::Glyph(g, r) => {
                let k = large.iter().position(|e| e.0 == g).unwrap_or_else(|| {
                    large.push((g, glyph_rgba(g, LARGE, ink)));
                    large.len() - 1
                });
                stamp(px, w, h, on(r), &large[k].1);
            }
            Cell::Coming(kept, g) => {
                if let Some(r) = kept {
                    fill(px, w, h, on(r), plate);
                }
                let q = grid_picture();
                stamp(px, w, h, centred(Rect::new(at.x + q.x, at.y + q.y, q.w, q.h), GLYPH, GLYPH), &glyph_rgba(g, GLYPH, ink));
            }
            Cell::Picture(s, r) => {
                let r = on(r);
                if film {
                    fill(px, w, h, r, plate);
                }
                compose(px, w, h, centred(r, s.w as i32, s.h as i32), &s.rgba);
                if film {
                    let m = Rect::new(r.x, r.y + r.h - GLYPH - 4, GLYPH + 4, GLYPH + 4);
                    fill(px, w, h, m, plate);
                    stamp(px, w, h, centred(m, GLYPH, GLYPH), &glyph_rgba(Glyph::Film, GLYPH, ink));
                }
            }
        }
        if let Some(t) = labels.as_deref_mut() && t.ready(&p.rows()[i].name) {
            let n = grid_name();
            let name = cut(&p.rows()[i].name, n.w, &mut |s| t.width(s).unwrap_or(s.chars().count() as i32 * words::CHAR_PX));
            let x = at.x + n.x;
            let wide = t.width(&name).unwrap_or(n.w).min(n.w);
            t.text(px, w as u32, h as u32, &name, x + (n.w - wide) / 2, at.y + n.y + 13, tok(c::TEXT_PRIMARY, dark), (x, (x + n.w).min(w)));
        }
    }
}

/// `name` in at most `max` pixels as `measure` has them: whole, or with as few letters as need be gone from its middle.
pub fn cut(name: &str, max: i32, measure: &mut dyn FnMut(&str) -> i32) -> String {
    let wide = measure(name);
    if wide <= max {
        return String::from(name);
    }
    // No name has more letters in `max` pixels than one of the narrowest kind. Each try is a string to shape, so the first is
    // near the answer by the name's own width, and the next ones step away from it by 1, 2, 4 letters until it is passed.
    let n = name.chars().count();
    let (mut lo, mut hi) = (1, n.min(max.max(1) as usize));
    let mut step = 1;
    let mut at = (n as i64 * max.max(0) as i64 / wide.max(1) as i64) as usize;
    while lo < hi {
        at = at.clamp(lo + 1, hi);
        if measure(&words::shorten_middle(name, at)) <= max { lo = at } else { hi = at - 1 }
        // Between two tries that disagree, the middle; else a step on.
        at = match (lo > 1, hi < n.min(max.max(1) as usize)) {
            (true, true) => (lo + hi).div_ceil(2),
            (true, false) => lo + step,
            _ => (hi + 1).saturating_sub(step),
        };
        step *= 2;
    }
    words::shorten_middle(name, lo)
}

/// A mask's inked pixels at `r`, what is under its clear ones left.
fn stamp(px: &mut [u8], w: i32, h: i32, r: Rect, mask: &[u8]) {
    for (k, q) in mask.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (r.x + k as i32 % r.w, r.y + k as i32 / r.w);
        if q[3] != 0 && x >= 0 && y >= 0 && x < w && y < h {
            px[((y * w + x) * 4) as usize..][..4].copy_from_slice(q);
        }
    }
}

/// The mark that goes to the other way of showing the folder, in `r`: four squares for the grid, lines for the list.
pub fn paint_mark(px: &mut [u8], w: i32, h: i32, r: Rect, mode: Mode, dark: bool) {
    let (m, ink) = (centred(r, 14, 12), glyph_ink(dark));
    let bars: &[(i32, i32, i32, i32)] = match mode {
        Mode::List => &[(0, 0, 6, 5), (8, 0, 6, 5), (0, 7, 6, 5), (8, 7, 6, 5)],
        Mode::Grid => &[(0, 0, 14, 2), (0, 5, 14, 2), (0, 10, 14, 2)],
    };
    for &(x, y, bw, bh) in bars {
        fill(px, w, h, Rect::new(m.x + x, m.y + y, bw, bh), ink);
    }
}
