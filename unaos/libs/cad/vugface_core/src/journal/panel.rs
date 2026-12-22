// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The feature tree: THE panel painter, THE field painter and the field's caret (VUGFACE-FILE-CAP SR1513: moved whole from journal.rs).

use super::*;

// ---- VUGFACEGDTREPORTOPEN (LEDGER SR581): THE panel painter and THE field painter ----
// The tree panel's paint was held inside [`overlay`]; [`paint_panel`] is it, handed rows: the journal paints its
// statements through it with its own style, deviation.rs `line_overlay` paints an opened `.vugreport` (the sheet).
// [`field_line_at`] is the Save As field's paint, handed a label and a caret: the face's `:` command line paints through it too.

/// The rows that fit in the panel on a frame `height` tall, above its two foot rows (the fix and the note).
pub fn panel_fit(height: u32) -> usize {
    libm::floorf((height as f32 - 2.0 * ROW_PX) / ROW_PX).max(1.0) as usize
}

/// The characters a panel row holds on a frame `width` wide.
pub fn panel_cols(width: u32) -> usize {
    libm::floorf((width as f32 - panel_x0(width) - 8.0) / 8.0).max(1.0) as usize
}

/// THE panel painter: the right quarter's backdrop and its rule at [`panel_x0`], then `rows[first..]` one per
/// [`ROW_PX`] from the top, as many as [`panel_fit`] holds, each through `style(i, row)` -> (text, colour, banded: the
/// cursor's tint behind it), clipped to [`panel_cols`].
pub fn paint_panel(fr: &mut Raster, rows: &[String], first: usize, style: &dyn Fn(usize, &str) -> (String, [u8; 4], bool)) {
    paint_panel_at(fr, panel_x0(fr.width), rows, first, style)
}

/// [`paint_panel`] from `x0` to the frame's right edge (the key help's, SR1659).
pub fn paint_panel_at(fr: &mut Raster, x0: f32, rows: &[String], first: usize, style: &dyn Fn(usize, &str) -> (String, [u8; 4], bool)) {
    let (w, h) = (fr.width as f32, fr.height as f32);
    raster::tint(fr, &[vec![(x0, 0.0), (w, 0.0), (w, h), (x0, h)]], rgba(raster::BACKGROUND), 0.9);
    raster::line(fr, (x0, 0.0), (x0, h), rgba(INK));
    let cols = libm::floorf((w - x0 - 8.0) / 8.0).max(1.0) as usize;
    for (k, i) in (first..rows.len().min(first + panel_fit(fr.height))).enumerate() {
        let y = 4.0 + k as f32 * ROW_PX;
        let (text, col, band) = style(i, &rows[i]);
        if band {
            raster::tint(fr, &[vec![(x0, y - 2.0), (w, y - 2.0), (w, y + ROW_PX - 2.0), (x0, y + ROW_PX - 2.0)]], rgba(ACTIVE), 0.25);
        }
        raster::text(fr, &text.chars().take(cols).collect::<String>(), x0 + 4.0, y, col);
    }
}

// ---- VUGFACECOMMANDCARET (LEDGER SR587): the field's caret ----

/// THE field painter (VUGFACESAVEASCARET SR593: `field_line`, its caret-at-the-end caller, retired with its last caller):
/// `<LABEL> <TEXT>` bottom left, one row above the corner line (one more while the panel's note row is shown),
/// upper-cased (the font's case), clipped to the frame's width, in the active colour, with the caret at char `caret` of
/// `text`: the field's `_` at the caret's column — on the text row at the end, one font row lower under the caret's char
/// mid-text (the font's `_` shares the letters' bottom row). The column counts the upper-cased text before the caret; a
/// column past the clip paints no caret.
pub fn field_line_at(fr: &mut Raster, label: &str, text: &str, caret: usize, panel: bool) {
    let (w, h) = (fr.width as f32, fr.height as f32);
    let cols = libm::floorf((w - 12.0) / 8.0).max(1.0) as usize;
    let line: String = format!("{label} {}", text.to_uppercase()).chars().take(cols).collect();
    let y = h - 2.0 * ROW_PX - if panel { ROW_PX } else { 0.0 };
    raster::text(fr, &line, 6.0, y, rgba(ACTIVE));
    let n = text.chars().count();
    let before: String = text.chars().take(caret.min(n)).collect();
    let col = label.chars().count() + 1 + before.to_uppercase().chars().count();
    if col < cols {
        let dy = if caret < n { 2.0 } else { 0.0 };
        raster::text(fr, "_", 6.0 + 8.0 * col as f32, y + dy, rgba(ACTIVE));
    }
}
