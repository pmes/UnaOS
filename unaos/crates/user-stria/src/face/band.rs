// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): the tracks under the picture, moved from the kernel's vplay.rs (`view_band`, `ViewLabels`, `band_tc`,
// `view_stack`, `band_note_paint`, `entry_over`, `band_meters`, `cell_label`). Every painter is timeline_core's; the order
// they run in is the kernel's. The canvas is made in the surface's own byte order and copied in, each pixel `k` times each
// way on a scaled panel. The labels are DejaVu Sans at the host face's 11 px (the kernel had a fixed cell).

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use timeline_core::face::{entry_hint, stack_note, NoVocab};
use timeline_core::schedule::{video_step, AnyFrame};
use timeline_core::view::{self, Canvas, Layout, Order, PeakSource, Text};

use super::{Edit, Face};
use crate::edl::source::Titles;
use crate::{Line, Win};

/// The labels' size (px), the host face's.
const LABEL_PX: f32 = 11.0;
/// A line of the ruler's row sits this far under its top.
pub const BASE: f32 = 12.0;

/// timeline_core's label hook over the program's glyphs.
pub struct Labels<'a>(pub RefCell<&'a mut Titles>);

impl Text for Labels<'_> {
    fn width(&self, s: &str) -> Option<f32> {
        Some(self.0.borrow_mut().width(s, LABEL_PX))
    }
    fn text(&mut self, c: &mut Canvas, s: &str, x: f32, baseline: f32, clip: (i32, i32)) {
        let (w, h) = (c.w as i32, c.h as i32);
        let (lo, hi) = (clip.0.max(0), clip.1.min(w));
        if lo >= hi {
            return;
        }
        let l = view::LABEL;
        let ink = c.put(l);
        let px = &mut c.px;
        self.0.get_mut().ink(s, LABEL_PX, x, baseline, (l[0] as u32) << 16 | (l[1] as u32) << 8 | l[2] as u32, &mut |gx, gy, a| {
            if gx < lo || gx >= hi || gy < 0 || gy >= h {
                return;
            }
            let i = ((gy * w + gx) * 4) as usize;
            let Some(p) = px.get_mut(i..i + 3) else { return };
            for (p, ink) in p.iter_mut().zip(ink) {
                *p = ((*p as u32 * (255 - a as u32) + ink as u32 * a as u32 + 127) / 255) as u8;
            }
        });
    }
}

impl Edit {
    /// The band, painted at the playhead and its rows composited.
    pub fn paint(&mut self, win: &mut Win) {
        if self.f.w == 0 || self.f.h == 0 || win.band == 0 {
            return;
        }
        let l = self.layout();
        let Edit { p, f } = self;
        p.reels.titles();
        let Some(titles) = p.reels.titles.as_mut() else { return };
        let mut lab = Labels(RefCell::new(titles));
        let shown = f.st.drag.as_ref().and_then(|d| d.shown(&p.st));
        let st = shown.as_ref().unwrap_or(&p.st);
        let o = Order::Bgra;
        let px = view::paint_in(st, l, o, Some(&mut lab as &mut dyn Text), None, Some(&f.scan as &dyn PeakSource));
        let step = video_step(&st.timeline, st.playhead, &AnyFrame);
        let layers = step.as_ref().map_or(0, |s| s.layers()) as u32;
        if f.stack != layers {
            f.stack = layers;
            Line::new(b":: STRIA: face stack at=").dec(st.playhead).put(b" layers=").dec(layers as i64).put(b" ::").wire();
        }
        let px = view::paint_stack(px, l, o, &st.timeline, step.as_ref());
        let px = timecode(px, l, st, f, &mut lab);
        let px = view::paint_drag(px, l, o, f.st.drag.as_ref());
        let px = view::paint_snap_badge(px, l, o, f.st.snap_off);
        let px = row(px, l, f, &p.st.timeline, stack_note(st.playhead, || Ok(step)), &mut lab);
        let px = match p.meters.as_ref() {
            Some(m) => view::paint_meter_clips(view::paint_meters(px, l, o, &m.hold.strip(p.playing, m.levels())), l, o, m.hold.clipped()),
            None => px,
        };
        let px = super::help::over(px, l, o, &f.table, &f.help, &mut lab);
        // into the window
        let (y0, w, k) = (win.pic_h(), f.w as usize, f.k);
        let fb = win.surf();
        let across = fb.w as usize;
        for (r, line) in px.chunks_exact(w * 4).enumerate() {
            let at = (y0 + r * k) * fb.stride;
            let Some(dst) = fb.px.get_mut(at..at + across) else { break };
            for (x, d) in dst.iter_mut().enumerate() {
                let c = &line[(x / k).min(w - 1) * 4..][..4];
                *d = crate::ui::OPAQUE | u32::from_le_bytes([c[0], c[1], c[2], 0]);
            }
            for n in 1..k {
                fb.px.copy_within(at..at + across, at + n * fb.stride);
            }
        }
        win.present_rows(y0, y0 + win.band);
    }
}

/// The playhead's time at the ruler's right end.
fn timecode(px: Vec<u8>, l: Layout, st: &timeline_core::editor::EditorState, f: &Face, lab: &mut Labels) -> Vec<u8> {
    let s = view::tc_readout(&st.timeline, st.playhead, f.st.tc.unwrap_or(view::TcUnit::Timecode));
    let tw = lab.width(&s).unwrap_or(0.0) as i64;
    if (l.w as i64) < tw + 8 {
        return px;
    }
    let x0 = l.w as i64 - tw - 8;
    let mut c = Canvas { w: l.w, h: l.h, order: Order::Bgra, px };
    c.rect(x0, l.ruler_y as i64, l.w as i64, l.tracks_y as i64, view::RULER);
    lab.text(&mut c, &s, (x0 + 4) as f32, l.ruler_y as f32 + BASE, (x0 as i32, l.w as i32));
    c.px
}

/// The ruler's row as a message row, in the host's order: the open entry line and its hint (from the left, over all of it), a
/// live drag's line, a refusal, a note, the stack (each at the right, over the time).
fn row(px: Vec<u8>, l: Layout, f: &Face, tl: &timeline_core::Timeline, stack: Option<String>, lab: &mut Labels) -> Vec<u8> {
    let ry = l.ruler_y as i64;
    let mut c = Canvas { w: l.w, h: l.h, order: Order::Bgra, px };
    if let Some(line) = f.entry.line() {
        let t = match entry_hint(&f.entry, &NoVocab, tl) {
            Some(h) => alloc::format!("{}   {}", line, h),
            None => line,
        };
        c.rect(0, ry, l.w as i64, ry + view::RULER_H as i64, view::RULER);
        lab.text(&mut c, &t, 4.0, ry as f32 + BASE, (4, l.w as i32));
        return c.px;
    }
    let Some(line) = f.live.clone().or_else(|| f.notes.error.clone()).or_else(|| f.notes.note.clone()).or(stack).filter(|s| !s.is_empty()) else { return c.px };
    let tw = lab.width(&line).unwrap_or(0.0) as i64;
    let x = (l.w as i64 - tw - 4).max(0);
    c.rect(x - 4, ry, l.w as i64, ry + view::RULER_H as i64, view::RULER);
    lab.text(&mut c, &line, x as f32, ry as f32 + BASE, (x as i32, l.w as i32));
    c.px
}
