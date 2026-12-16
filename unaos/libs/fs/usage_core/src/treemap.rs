// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE PICTURE'S GEOMETRY. CHARTER: Amber Bytes — shared-core (R139); the view is Matrix's (R140).
//!
//! A squarified treemap (Bruls, Huizing & van Wijk, "Squarified Treemaps", 2000 — RECALLED from memory, no network
//! at authoring): items in descending order are added to the current row while the row's worst aspect ratio does
//! not get worse; a row is laid along the shorter side of the space left.
//!
//! **Exact integer tiling.** The row decisions are made in floating point; the PIXELS are not. A row's thickness is
//! `round(row_weight x extent_left / weight_left)` (integers, u128), the last row takes what is left, and inside a
//! row each cell edge is `round(prefix_weight x side / row_weight)`. Adjacent cells therefore share their edges: the
//! cells are pairwise disjoint and their areas sum to the rectangle exactly. A cell's area differs from its exact
//! share by its edges' rounding only (asserted in the tests: at most `w + h + 1` px). The aspect ratios squarified
//! reaches are an empirical property of the algorithm, not a bound it proves: the tests measure and pin them.
//! **Stability.** The same weights give the same rectangles (no hidden state). Nothing stronger is claimed here;
//! the tests measure how far a 1 % change moves the other cells.

use alloc::vec::Vec;

/// An integer rectangle (pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn area(&self) -> i64 {
        (self.w.max(0) as i64) * (self.h.max(0) as i64)
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    /// The rectangle shrunk by `d` on every side (never negative).
    pub fn inset(&self, d: i32) -> Rect {
        Rect { x: self.x + d, y: self.y + d, w: (self.w - 2 * d).max(0), h: (self.h - 2 * d).max(0) }
    }
    pub fn centre(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
    /// Longer side over shorter side (1.0 for a square; infinity for an empty side).
    pub fn aspect(&self) -> f64 {
        let (a, b) = (self.w.max(0) as f64, self.h.max(0) as f64);
        if a == 0.0 || b == 0.0 {
            return f64::INFINITY;
        }
        if a > b { a / b } else { b / a }
    }
}

/// How the hidden parts (kept versions, the Trash, snapshots, the file system's own share, held back, free) show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// Versions inside their file's cell; the Trash where it lives; the volume's own parts as cells of the volume.
    Inline,
    /// Every hidden part as its own cell of the volume.
    Separate,
    /// Only the files.
    Off,
}

/// One laid-out cell: `key` is the caller's item index, `depth` its nesting level (0 = the view's own level).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub rect: Rect,
    pub key: usize,
    pub depth: u8,
}

fn round_div(a: u128, b: u128, c: u128) -> u128 {
    if c == 0 {
        return 0;
    }
    (2 * a * b + c) / (2 * c)
}

/// The worst aspect ratio of a row of areas `sum` with extremes `max` / `min` laid along a side of length `side`.
fn worst(sum: f64, max: f64, min: f64, side: f64) -> f64 {
    if sum <= 0.0 || min <= 0.0 || side <= 0.0 {
        return f64::INFINITY;
    }
    let s2 = sum * sum;
    let w2 = side * side;
    let a = w2 * max / s2;
    let b = s2 / (w2 * min);
    if a > b { a } else { b }
}

/// Lay `weights` out in `r`; the result is in the INPUT order. Zero weights get an empty rectangle at `r`'s corner.
pub fn squarify(weights: &[u64], r: Rect) -> Vec<Rect> {
    let n = weights.len();
    let mut out = alloc::vec![Rect::new(r.x, r.y, 0, 0); n];
    let mut order: Vec<usize> = (0..n).filter(|&i| weights[i] > 0).collect();
    order.sort_by(|&a, &b| weights[b].cmp(&weights[a]).then(a.cmp(&b)));
    let mut left: u128 = order.iter().map(|&i| weights[i] as u128).sum();
    if left == 0 || r.w <= 0 || r.h <= 0 {
        return out;
    }
    let mut rem = r;
    let mut i = 0usize;
    while i < order.len() {
        let wide = rem.w >= rem.h;
        let side = if wide { rem.h } else { rem.w } as f64;
        let scale = (rem.w as f64) * (rem.h as f64) / (left as f64);
        let a0 = weights[order[i]] as f64 * scale;
        let (mut sum, mut max, mut min) = (a0, a0, a0);
        let mut j = i + 1;
        while j < order.len() {
            let a = weights[order[j]] as f64 * scale;
            let (s2, mx2, mn2) = (sum + a, if a > max { a } else { max }, if a < min { a } else { min });
            if worst(s2, mx2, mn2, side) <= worst(sum, max, min, side) {
                sum = s2;
                max = mx2;
                min = mn2;
                j += 1;
            } else {
                break;
            }
        }
        let row: u128 = order[i..j].iter().map(|&k| weights[k] as u128).sum();
        let long = if wide { rem.w } else { rem.h } as u128;
        let t = if j == order.len() { long } else { round_div(row, long, left).min(long) } as i32;
        let short = if wide { rem.h } else { rem.w } as u128;
        let mut cum: u128 = 0;
        let mut prev: i32 = 0;
        for (k, &idx) in order[i..j].iter().enumerate() {
            cum += weights[idx] as u128;
            let edge = if i + k + 1 == j { short as i32 } else { round_div(cum, short, row) as i32 };
            out[idx] = if wide {
                Rect::new(rem.x, rem.y + prev, t, edge - prev)
            } else {
                Rect::new(rem.x + prev, rem.y, edge - prev, t)
            };
            prev = edge;
        }
        if wide {
            rem.x += t;
            rem.w -= t;
        } else {
            rem.y += t;
            rem.h -= t;
        }
        left -= row;
        i = j;
    }
    out
}

/// Split `weights` into the ones that get a cell in a `area`-pixel rectangle and the ones too small for a
/// `min_px` x `min_px` cell: `(kept indices, smaller weight, smaller count)`. The smaller items keep their exact
/// total: the caller lays it out as one "Smaller items" cell.
pub fn merge_small(weights: &[u64], area: i64, min_px: i32) -> (Vec<usize>, u64, u64) {
    let total: u128 = weights.iter().map(|&w| w as u128).sum();
    let floor = (min_px.max(0) as u128) * (min_px.max(0) as u128);
    let mut kept = Vec::new();
    let (mut sw, mut sc) = (0u64, 0u64);
    for (i, &w) in weights.iter().enumerate() {
        if w == 0 {
            continue;
        }
        if total == 0 || (w as u128) * (area.max(0) as u128) < floor * total {
            sw += w;
            sc += 1;
        } else {
            kept.push(i);
        }
    }
    // One small item alone is not merged into a cell of its own name.
    if sc == 1 {
        if let Some(i) = weights.iter().enumerate().position(|(i, &w)| w > 0 && !kept.contains(&i)) {
            kept.push(i);
            kept.sort();
            return (kept, 0, 0);
        }
    }
    (kept, sw, sc)
}

/// The deepest cell containing `(x, y)` (cells are listed parents before children).
pub fn hit(cells: &[Cell], x: i32, y: i32) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, c) in cells.iter().enumerate() {
        if c.rect.contains(x, y) && best.is_none_or(|b| c.depth >= cells[b].depth) {
            best = Some(i);
        }
    }
    best
}
