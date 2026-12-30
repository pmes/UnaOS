//! Accents in the light auto-hinter (FreeType 2.15.0 `afadjust.c`, `afgsub.c` and the "vertical separation" part of
//! `aflatin.c`): at small sizes an accent snapped to the grid on its own closes up with the letter under it, and a tilde flattens
//! to a bar. The [`ACCENTS`] table says for a character which of its contours are accents;
//!
//! - [`accent_map`] carries that from characters to glyphs, through the cmap and the script's single and alternate substitutions;
//! - before the edges are found a tilde is stretched to stay legible and put on the grid ([`Hints::tildes`]);
//! - an accent that touches its letter is kept from the letter's blue zones ([`Hints::ignore_blues`]);
//! - after the points are placed, an accent nearer than a pixel to the rest is pushed away ([`Hints::separate`]).
//!
//! What FreeType writes twice, for the top and for the bottom, is written once here on y times `s`: 1 for the top, -1 for
//! the bottom.

use super::super::autofit_tables::{ACCENTS, SCRIPTS, STYLES};
use super::*;

// AF_ADJUST_* and AF_IGNORE_*. The bottom's flag is the top's, one bit higher.
const UP: u16 = 0x01;
const UP2: u16 = 0x04;
const TILDE: u16 = 0x10;
const TILDE2: u16 = 0x40;
const IGNORE_CAPITAL: u16 = 0x100;
const IGNORE_SMALL: u16 = 0x400;
const NO_HEIGHT_CHECK: u16 = 0x1000;

/// The flags of one end of the glyph, as the top's.
fn at_end(flags: u16, s: i64) -> u16 {
    if s > 0 { flags } else { flags >> 1 }
}

/// `af_reverse_character_map_new`: (glyph, flags), by glyph, for every glyph that an accented character is drawn with or that the
/// first script tag's single and alternate substitutions make of such a glyph. A glyph keeps what it had first.
pub(super) fn accent_map(font: &Font, style: usize, work: &Work) -> Vec<(u16, u16)> {
    let mut map = alloc::collections::BTreeMap::new();
    for &(c, flags) in ACCENTS {
        let g = char::from_u32(c as u32).map_or(0, |c| font.glyph_index(c));
        if g != 0 {
            map.insert(g, flags);
        }
    }
    let tag = SCRIPTS[STYLES[style].script].ot_tags.first().and_then(|t| <[u8; 4]>::try_from(t.as_bytes()).ok());
    if let (Some(gsub), false) = (font.gsub, map.is_empty()) {
        let t = &gsub.0;
        let lookups = t.collect_lookups_in(&[tag.unwrap_or(*b"DFLT")], None, work);
        let mut subst = crate::hint::coverage::substitutes_in(t, &lookups, work);
        let order = crate::hint::coverage::hash_order(&subst, work);
        subst.sort_by_key(|e| e.0);
        let of = |g: u16| {
            let a = subst.partition_point(|e| e.0 < g);
            subst[a..].iter().take_while(move |e| e.0 == g).map(|e| e.1)
        };
        // From every glyph that had flags or got them on the way, down each chain of substitutions.
        for from in order {
            let Some(&flags) = map.get(&from) else { continue };
            let mut stack: Vec<u16> = of(from).collect();
            stack.reverse();
            while let Some(g) = stack.pop() {
                if !work.take(1) {
                    break;
                }
                if let alloc::collections::btree_map::Entry::Vacant(e) = map.entry(g) {
                    e.insert(flags);
                    let at = stack.len();
                    stack.extend(of(g));
                    stack[at..].reverse();
                }
            }
        }
    }
    map.into_iter().filter(|e| e.1 != 0).collect()
}

/// A contour of one or two points, which has no height: above and below nothing.
const FLAT: (i64, i64) = (i64::MAX, i64::MIN);

impl Hints {
    fn contour(&self, c: usize) -> impl Iterator<Item = usize> + '_ {
        let first = self.contours[c];
        core::iter::successors(Some(first), move |&p| Some(self.points[p].next).filter(|&n| n != first))
    }

    fn no_height(&self, c: usize) -> bool {
        let first = self.contours[c];
        self.points[self.points[first].next].next == first
    }

    /// `af_compute_vertical_extrema`.
    fn extrema(&mut self) {
        self.extent = (0..self.contours.len())
            .map(|c| {
                if self.no_height(c) {
                    return FLAT;
                }
                self.contour(c).fold(FLAT, |(lo, hi), p| (lo.min(self.points[p].y), hi.max(self.points[p].y)))
            })
            .collect();
    }

    /// The contour's extent on y times `s`.
    fn reach(&self, c: usize, s: i64) -> (i64, i64) {
        match self.extent[c] {
            (lo, hi) if s < 0 && lo <= hi => (-hi, -lo),
            e => e,
        }
    }

    /// `af_find_highest_contour`, `af_find_lowest_contour`: of two that reach as far, the one less tall.
    fn outermost(&self, s: i64) -> usize {
        let mut best = (0, FLAT);
        for c in 0..self.contours.len() {
            let (lo, hi) = self.reach(c, s);
            if hi > best.1 .1 || hi == best.1 .1 && lo > best.1 .0 {
                best = (c, (lo, hi));
            }
        }
        best.0
    }

    /// `af_find_second_highest_contour`, `af_find_second_lowest_contour`: the next one that begins nearer the letter.
    fn second(&self, s: i64) -> usize {
        if self.contours.len() < 3 {
            return 0;
        }
        let outer = self.outermost(s);
        let edge = self.reach(outer, s).0;
        let mut best = (0, i64::MIN);
        for c in (0..self.contours.len()).filter(|&c| c != outer) {
            let (lo, hi) = self.reach(c, s);
            if hi > best.1 && lo < edge {
                best = (c, hi);
            }
        }
        best.0
    }

    fn shift(&mut self, c: usize, by: i64) {
        let first = self.contours[c];
        let mut p = first;
        loop {
            self.points[p].y += by;
            p = self.points[p].next;
            if p == first {
                break;
            }
        }
    }

    /// `af_move_contours_up`, `af_move_contours_down`: every contour beyond `limit`, outwards by `by`.
    fn shift_beyond(&mut self, limit: i64, by: i64, s: i64) {
        for c in 0..self.contours.len() {
            let (lo, hi) = self.reach(c, s);
            if lo < hi && lo > limit {
                self.shift(c, s * by);
            }
        }
    }

    /// Stretch a tilde until its waves are a pixel deep and put it on the grid: `af_latin_stretch_top_tilde` with
    /// `af_latin_align_top_tilde`, and the two for the bottom. How far its outer edge moved outwards.
    fn tilde(&mut self, c: usize, s: i64) -> i64 {
        let (lo, hi) = self.reach(c, s);
        let first = self.contours[c];
        let mut grown = 0;
        if lo != hi {
            let height = hi.wrapping_sub(lo);
            // The wave that is not the outermost: the round extremum nearest to the outline's own.
            let mut depth: Option<i64> = None;
            let pts = &self.points;
            let control = |p: usize| pts[p].flags & FLAG_CONTROL != 0;
            for p in self.contour(c) {
                let (mut a, mut b) = (pts[p].prev, pts[p].next);
                let y = s * pts[p].y;
                if control(p) || pts[a].y != pts[p].y || pts[b].y != pts[p].y || y == lo || y == hi || !control(a) || !control(b) {
                    continue;
                }
                while control(a) {
                    a = pts[a].prev;
                }
                while control(b) {
                    b = pts[b].next;
                }
                let (a, b) = (s * pts[a].y, s * pts[b].y);
                let d = if a > y && b > y {
                    y - lo
                } else if a < y && b < y {
                    hi - y
                } else {
                    continue;
                };
                if d >= height / 8 {
                    depth = Some(depth.map_or(d, |m| m.min(d)));
                }
            }
            // Neither it nor what is beyond it is hinted any more.
            let limit = self.extent[c].0;
            for k in 0..self.contours.len() {
                let (a, b) = self.extent[k];
                // (the bottom is held against the contour's minimum too, as FreeType does)
                if a < b && if s > 0 { a >= limit } else { b <= limit } {
                    let first = self.contours[k];
                    let mut p = first;
                    loop {
                        let q = &mut self.points[p];
                        q.flags |= if q.flags & FLAG_CONTROL == 0 { FLAG_IGNORE | FLAG_TOUCH_Y } else { FLAG_IGNORE };
                        p = q.next;
                        if p == first {
                            break;
                        }
                    }
                }
            }
            let target = depth.unwrap_or(0) + 64;
            if height > 0 && height < target {
                let mut p = first;
                loop {
                    let q = &mut self.points[p];
                    q.y = s * ((s * q.y - lo) * target / height + lo);
                    p = q.next;
                    if p == first {
                        break;
                    }
                }
                grown = target - height;
            }
        }
        let (lo, hi) = self.contour(c).fold(FLAT, |(lo, hi), p| {
            let y = s * self.points[p].y;
            (lo.min(y), hi.max(y))
        });
        let mut by = s * (pix_round(s * lo) - s * lo);
        if hi - lo < 64 * 3 {
            by += (pix_round(hi - lo) - (hi - lo)) / 2;
        }
        self.shift(c, s * by);
        grown + by
    }

    /// The tildes of the glyph, the inner ones first (`af_latin_hints_apply`, before the segments).
    pub(super) fn tildes(&mut self, flags: u16) {
        if flags & (TILDE | TILDE2) * 3 == 0 {
            return;
        }
        self.extrema();
        for s in [1, -1] {
            if at_end(flags, s) & TILDE2 != 0 {
                let c = self.second(s);
                let by = self.tilde(c, s);
                self.shift_beyond(self.reach(c, s).0, by, s);
            }
        }
        for s in [1, -1] {
            if at_end(flags, s) & TILDE != 0 {
                self.tilde(self.outermost(s), s);
            }
        }
    }

    /// Edges beyond the letter's own height by a seventh of it and a quarter pixel are no blue edges (`af_latin_ignore_top`,
    /// `af_latin_ignore_bottom`). Gives the height an accent may have, for [`Hints::separate`].
    pub(super) fn ignore_blues(&mut self, flags: u16, m: &LatinMetrics) -> i64 {
        if flags == 0 {
            return 0;
        }
        let v = &m.axis[VERT];
        let zone = |f: u32| v.blues.iter().find(|b| b.flags & (f | BLUE_ACTIVE) == f | BLUE_ACTIVE).map(|b| b.shoot.cur);
        let capital = zone(BLUE_TOP).zip(zone(BLUE_BOTTOM));
        let small = zone(BLUE_ADJUSTMENT).zip(zone(BLUE_BOTTOM_SMALL));
        for (blues, ignore) in [(capital, IGNORE_CAPITAL), (small, IGNORE_SMALL)] {
            let Some((top, bottom)) = blues else { continue };
            let more = (top - bottom) / 7 + 16;
            for e in self.axis[VERT].edges.iter_mut() {
                if flags & ignore != 0 && e.pos > top + more || flags & ignore << 1 != 0 && e.pos < bottom - more {
                    e.flags |= EDGE_NO_BLUE;
                }
            }
        }
        match (small, capital) {
            _ if flags & NO_HEIGHT_CHECK != 0 => 0,
            (Some((top, bottom)), _) => 2 * (top - bottom) / 3,
            (_, Some((top, bottom))) => (top - bottom) / 2,
            _ => mul_fix(m.upem * 4 / 10, v.scale),
        }
    }

    /// `af_check_contour_horizontal_overlap`: the contour stands over or under the rest, not beside it.
    fn overlaps(&self, c: usize) -> bool {
        let (mut own, mut rest) = (FLAT, FLAT);
        for k in (0..self.contours.len()).filter(|&k| !self.no_height(k)) {
            let to = if k == c { &mut own } else { &mut rest };
            for p in self.contour(k) {
                *to = (to.0.min(self.points[p].x), to.1.max(self.points[p].x));
            }
        }
        rest.0 <= own.1 && own.1 <= rest.1 || rest.0 <= own.0 && own.0 <= rest.1 || own.1 >= rest.1 && own.0 <= rest.0
    }

    /// `af_glyph_hints_apply_vertical_separation_adjustments`: an accent less than a pixel from the rest is moved to a pixel.
    pub(super) fn separate(&mut self, flags: u16, limit: i64) {
        let n = self.contours.len();
        let wants = |s: i64| {
            let f = at_end(flags, s);
            f & UP != 0 && n >= 2 || f & UP2 != 0 && n >= 3
        };
        if !wants(1) && !wants(-1) {
            return;
        }
        self.extrema();
        for s in [1, -1] {
            if !wants(s) {
                continue;
            }
            let f = at_end(flags, s);
            let two = f & UP2 != 0;
            let c = if two { self.second(s) } else { self.outermost(s) };
            if !self.overlaps(c) {
                return;
            }
            let (lo, hi) = self.reach(c, s);
            let height = hi.wrapping_sub(lo);
            if height > limit {
                return;
            }
            let near = (0..n)
                .filter(|&k| k != c)
                .map(|k| self.reach(k, s))
                .filter(|r| r.0 < lo)
                .map(|r| lo.wrapping_sub(r.1))
                .fold(64, i64::min);
            let by = 64i64.wrapping_sub(near);
            // A tilde that this would put on the grid is centred again.
            let mut centre = 0;
            if f & (TILDE | TILDE2) != 0 {
                let t = if f & UP != 0 || f & TILDE2 != 0 { c } else { self.outermost(s) };
                let (a, b) = self.reach(t, s);
                let tall = b.wrapping_sub(a);
                let at = lo.wrapping_add(by).wrapping_add(if two && f & TILDE != 0 { height } else { 0 });
                if at % 64 == 0 && tall < 3 * 64 {
                    centre = (pix_round(tall) - tall) / 2;
                }
            }
            let own = f & UP != 0 && f & TILDE != 0 || two && f & TILDE2 != 0;
            let all = if own { by.wrapping_add(centre) } else { by };
            if all != 0 && all >= -2 && (all <= 66 || by <= 66) {
                let from = lo - height / 8;
                self.shift_beyond(from, by, s);
                if two && f & TILDE != 0 {
                    self.shift_beyond(from + height, centre, s);
                }
            }
        }
    }
}
