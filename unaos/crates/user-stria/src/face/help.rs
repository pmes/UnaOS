// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): the keys help over the band, moved from the kernel's vplay.rs (STRIAHELPTHREE SR9043 `help_cols`,
// `help_over`). Its rows and its query are timeline_core's `HelpState` over `HelpTable::ring`.

use alloc::string::String;
use alloc::vec::Vec;
use timeline_core::face::{HelpState, HelpTable};
use timeline_core::view::{self, Canvas, Layout, Order, Text};

use super::band::{Labels, BASE};

/// The help's inset from the band's top and left (px; the host's).
const PAD: i64 = 4;
/// The gap between a row's keys and its verb, and between two columns (px; the host's).
const KEY_GAP: i64 = 12;
const COL_GAP: i64 = 16;
/// One help line (px).
const PITCH: i64 = 16;

/// The columns over the band `l`, starting `lead` px below its first line: `(the first line's top, lines a column, [(first
/// row, keys width, verb width)], rows left over)`; as many columns as the width holds, at least one.
fn cols(rows: &[(String, &'static str)], l: Layout, lead: i64, lab: &Labels) -> (i64, usize, Vec<(usize, i64, i64)>, bool) {
    let top = l.ruler_y as i64 + PAD + lead;
    let per = ((l.h as i64 - top).max(0) / PITCH) as usize;
    let mut out: Vec<(usize, i64, i64)> = Vec::new();
    if per == 0 {
        return (top, 0, out, false);
    }
    let wide = |s: &str| lab.width(s).unwrap_or(0.0) as i64 + 1;
    let (mut x, mut start) = (PAD, 0usize);
    while start < rows.len() {
        let chunk = &rows[start..(start + per).min(rows.len())];
        let kw = chunk.iter().map(|r| wide(&r.0)).max().unwrap_or(0);
        let pw = chunk.iter().map(|r| wide(r.1)).max().unwrap_or(0);
        if !out.is_empty() && x + kw + KEY_GAP + pw > l.w as i64 {
            break;
        }
        out.push((start, kw, pw));
        x += kw + KEY_GAP + pw + COL_GAP;
        start += per;
    }
    (top, per, out, start < rows.len())
}

/// The help over the band's painted canvas; untouched while hidden or with no line's room.
pub fn over(px: Vec<u8>, l: Layout, order: Order, table: &HelpTable, hs: &HelpState, lab: &mut Labels) -> Vec<u8> {
    if !hs.shown || l.ruler_y >= l.h {
        return px;
    }
    let rows = hs.rows(table);
    let query = hs.query_line();
    let (top, per, cols, cut) = cols(&rows, l, if query.is_some() { PITCH } else { 0 }, lab);
    if per == 0 {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    c.rect(0, l.ruler_y as i64, l.w as i64, l.h as i64, view::BG);
    if let Some(q) = query {
        lab.text(&mut c, &q, PAD as f32, (l.ruler_y as i64 + PAD) as f32 + BASE, (PAD as i32, l.w as i32));
    }
    let mut x = PAD;
    for (ci, &(first, kw, pw)) in cols.iter().enumerate() {
        let end = (first + per).min(rows.len());
        let clip = (x as i32, (x + kw + KEY_GAP + pw).min(l.w as i64) as i32);
        for (n, (keys, verb)) in rows[first..end].iter().enumerate() {
            let base = (top + n as i64 * PITCH) as f32 + BASE;
            if cut && ci + 1 == cols.len() && first + n + 1 == end {
                lab.text(&mut c, "...", x as f32, base, clip);
            } else {
                lab.text(&mut c, keys, x as f32, base, clip);
                lab.text(&mut c, verb, (x + kw + KEY_GAP) as f32, base, clip);
            }
        }
        x += kw + KEY_GAP + pw + COL_GAP;
    }
    c.px
}
