// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! PICTURES IN THE MAP (AMBERTHUMBS, LEDGER SR1484; Peter, R144: "images could show thumbnails"). CHARTER: Matrix —
//! shared-core. Which treemap cells show a picture of their file, where in the cell it goes, and asking the face's
//! [`Previews`] for them: the face's worker makes the pictures (`thumb_core`), this core never reads a file.
//!
//! **The rule.** Only a picture's or a film's cell (usage_core's `kind_of`, type_core's one table), only a cell on
//! screen at least [`CELL_MIN_W`] x [`CELL_MIN_H`] px, at most [`CELL_ASKS`] of them, the ones nearest the pointer
//! first: a picture is made for what a person can see, never for the walked tree. **The map stays readable** (C7): the
//! cell keeps its top [`BAND`] px for its label on its category's colour (the colour key reads from the band and from
//! the [`INSET`] px margin around the picture, both the category's colour), the picture is centred in the rest and
//! never enlarged, and the selection's and the pointer's frames are drawn after it, inside that margin, never under it.

use alloc::string::String;
use alloc::vec::Vec;

use crate::card::{Ask, MAX_BYTES, MAX_LINES, Preview, PreviewKind, Previews, kind_of};
use crate::face::{Face, Target};
use crate::model::NodeKind;
use crate::treemap::Rect;

/// The smallest cell that shows a picture.
pub const CELL_MIN_W: i32 = 96;
pub const CELL_MIN_H: i32 = 72;
/// The label's band at the cell's top.
pub const BAND: i32 = 16;
/// The margin around the picture (the selection's 2 px frame and its 1 px line fit in it).
pub const INSET: i32 = 3;
/// The most cells asked for at once.
pub const CELL_ASKS: usize = 24;

/// Where a cell `r` shows its picture, if it is large enough to show one.
pub fn picture_area(r: Rect) -> Option<Rect> {
    (r.w >= CELL_MIN_W && r.h >= CELL_MIN_H).then(|| Rect::new(r.x + INSET, r.y + BAND, r.w - 2 * INSET, r.h - BAND - INSET))
}

/// A cell a picture is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellAsk {
    pub path: String,
    pub kind: PreviewKind,
    /// The cell's picture area (the ask's size).
    pub area: Rect,
}

impl Face {
    /// The cells on screen that show a picture, nearest the pointer first, at most [`CELL_ASKS`].
    pub fn cell_asks(&self) -> Vec<CellAsk> {
        let (px, py) = self.pointer();
        let mut v: Vec<(i64, CellAsk)> = self
            .cells()
            .iter()
            .filter_map(|c| {
                let i = match c.item.target {
                    Target::Node(i) | Target::Own(i) => i,
                    _ => return None,
                };
                let n = &self.usage.nodes[i];
                if n.kind != NodeKind::File {
                    return None;
                }
                let kind = kind_of(&n.name).filter(|k| matches!(k, PreviewKind::Picture | PreviewKind::Film))?;
                let area = picture_area(c.cell.rect)?;
                let (cx, cy) = c.cell.rect.centre();
                let d = (cx - px) as i64 * (cx - px) as i64 + (cy - py) as i64 * (cy - py) as i64;
                Some((d, CellAsk { path: n.path.clone(), kind, area }))
            })
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.path.cmp(&b.1.path)));
        v.into_iter().map(|e| e.1).take(CELL_ASKS).collect()
    }

    /// The picture answered for `path`'s cell at its current area, if one came.
    pub fn cell_picture(&self, path: &str) -> Option<&crate::card::Still> {
        match self.pics.get(path) {
            Some((_, Some(Preview::Still { still, .. }))) => Some(still),
            _ => None,
        }
    }

    /// Ask for the cells' pictures (the card's are asked first, by `poll`). Only what is on screen is kept: a cell gone
    /// from the view drops its picture; a cell whose area changed is asked again. True when a picture arrived.
    pub(crate) fn poll_cells(&mut self, previews: &mut dyn Previews) -> bool {
        let asks = self.cell_asks();
        self.pics.retain(|p, (a, _)| asks.iter().any(|k| k.path == *p && k.area == *a));
        let mut changed = false;
        for k in asks {
            let ask = Ask { path: k.path.clone(), kind: k.kind, max_w: k.area.w as u32, max_h: k.area.h as u32, max_bytes: MAX_BYTES, max_lines: MAX_LINES };
            let had = self.pics.get(&k.path).and_then(|p| p.1.as_ref()).filter(|a| **a != Preview::Pending);
            if had.is_some() && !previews.more(&ask) {
                continue;
            }
            // Asked again after a first picture (SR1609): the cell changes when another one comes, and keeps what it
            // shows while nothing does.
            let a = crate::card::accept(&ask, previews.preview(&ask));
            if a == Preview::Pending && had.is_some() || had == Some(&a) {
                continue;
            }
            changed |= a != Preview::Pending;
            self.pics.insert(k.path, (k.area, Some(a)));
        }
        changed
    }
}

/// Draw each cell's picture, centred in its area, 1:1 (it was asked at the area's size: never enlarged).
pub(crate) fn paint_pictures(f: &Face, px: &mut [u8], w: i32, h: i32) {
    for c in f.cells() {
        let Some(area) = picture_area(c.cell.rect) else { continue };
        let path = match c.item.target {
            Target::Node(i) | Target::Own(i) => &f.usage.nodes[i].path,
            _ => continue,
        };
        let Some(s) = f.cell_picture(path) else { continue };
        let (sw, sh) = (s.w as i32, s.h as i32);
        if sw > area.w || sh > area.h {
            continue;
        }
        let (ox, oy) = (area.x + (area.w - sw) / 2, area.y + (area.h - sh) / 2);
        for yy in 0..sh {
            for xx in 0..sw {
                let (qx, qy) = (ox + xx, oy + yy);
                if qx < 0 || qy < 0 || qx >= w || qy >= h {
                    continue;
                }
                let si = ((yy * sw + xx) * 4) as usize;
                let o = ((qy * w + qx) * 4) as usize;
                px[o..o + 3].copy_from_slice(&s.rgba[si..si + 3]);
                px[o + 3] = 255;
            }
        }
    }
}
