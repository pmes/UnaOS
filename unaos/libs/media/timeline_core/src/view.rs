// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor's track view: ONE geometry and ONE painter both faces draw (NLE6KEYS, rmbp-ledger B961).
//!
//! CHARTER: Stria — shared-core. The non-linear editor's view (BP-handlers-14): the host face (`stria::nle_face`, which
//! re-exports this module's names) and the on-UnaOS face (the kernel Player's EDL mode, `video/vplay.rs`'s view band)
//! paint the SAME pixels from the SAME [`Layout`]. Moved byte for byte from `stria::nle_face` (NLE2 SR201, NLE2c SR217,
//! NLE3d SR302, NLE3cBLACK SR323, NLE2-SPLIT SR339); its goldens (`nle2_track_paint_golden`, `nle3d_widget_paint_golden`,
//! `nle3cblack_to_black_marker_golden`, …) are this painter's.
//!
//! * [`Layout`]: where everything is on a canvas (the preview band, the ruler, one row per track), read by [`paint_in`],
//!   [`Layout::hit`], [`Layout::crossing`] and the transition widget's [`Layout::transition_rect`]; [`Layout::of_role`]
//!   cuts it for a Surface showing only the preview or only the tracks.
//! * [`paint_in`]: RGBA (or BGRA, [`Order`]) bytes over a plain [`Canvas`]; the optional [`Text`] hook names the clips
//!   and the ruler's seconds (the host's text_host; the kernel's `video::text`, NLE6KEYSLABELS rmbp-ledger B968). No font,
//!   no I/O, no_std + alloc.
//! * The colours are the editor's own table (the host's, moved unchanged); NLE6VIEW-TOKENS (video.md §5) owes them as
//!   palette_core tokens.

use alloc::vec;
use alloc::vec::Vec;

use crate::editor::EditorState;
use crate::{Kind, Timeline, Transition, TransitionKind, WipeDir, edl};

// ---------------------------------------------------------------------------------------------------------------------
// THE ONE GEOMETRY
// ---------------------------------------------------------------------------------------------------------------------

/// The ruler band's height (px).
pub const RULER_H: u32 = 16;
/// One track row's height (px).
pub const ROW_H: u32 = 40;
/// The trim handle's width (px).
pub const HANDLE_W: i64 = 4;

/// Where everything is on a `w` x `h` canvas: the preview band `0..preview_h`, the ruler, then one row per track.
/// The track area shows ticks from `t0` (the page holding the playhead).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub w: u32,
    pub h: u32,
    pub preview_h: u32,
    pub ruler_y: u32,
    pub tracks_y: u32,
    pub rows: usize,
    pub zoom: u32,
    pub t0: i64,
    pub message_y: u32, // STRIAINFOREELSTRIP (SR747): the message row's top (0 with no row: [`Layout::with_message`])
    pub message_h: u32, // STRIAINFOREELSTRIP (SR747): the message row's height (0: no row)
    pub row0: usize, // STRIATRACKHEIGHTSCROLL (SR9356): the first track row the band shows (0: the top; [`Layout::with_row0`], file tail)
    pub row_h: u32, // STRIATRACKHEIGHT (SR9290): one track row's height (px): `ROW_H` from `Layout::of`, the face's ladder step through [`Layout::with_rows`] (file tail)
    pub row_hs: [u16; ROW_TABLE], // STRIATRACKHEIGHTPERTRACK (SR9614): per-row heights (px; 0: the row takes `row_h`), read only through [`Layout::track_height_of`]; the face's `track-height` word through [`Layout::with_track_heights`] (file tail)
}

/// What a point on the canvas is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Ruler(i64),
    /// `(track, clip index, tick)`.
    Clip(usize, usize, i64),
    /// An empty spot on a track: `(track, tick)`.
    Track(usize, i64),
    None,
}

impl Layout {
    pub fn of(w: u32, h: u32, st: &EditorState) -> Layout {
        let rows = st.timeline.tracks.len();
        let below = RULER_H + rows as u32 * ROW_H;
        let preview_h = h.saturating_sub(below);
        let zoom = st.zoom.max(1);
        let per_page = (w / zoom).max(1) as i64;
        let t0 = st.playhead.max(0) / per_page * per_page;
        Layout { w, h, preview_h, ruler_y: preview_h, tracks_y: preview_h + RULER_H, rows, zoom, t0, message_y: 0, message_h: 0, row_h: ROW_H, row0: 0, row_hs: [0; ROW_TABLE] } // STRIATRACKHEIGHTPERTRACK (SR9614): no row has its own height (file tail)
    }
    /// The x of tick `t`'s left edge.
    pub fn x_of(&self, t: i64) -> i64 {
        (t - self.t0) * self.zoom as i64
    }
    /// The tick under x.
    pub fn tick_at(&self, x: f64) -> i64 {
        self.t0 + (x.max(0.0) as i64) / self.zoom as i64
    }
    /// The y of track row `row`'s top.
    pub fn row_y(&self, row: usize) -> i64 {
        self.tracks_y as i64 + self.rows_span(self.row0, row) // STRIATRACKHEIGHTPERTRACK (SR9614): the heights of the rows between, through `track_height_of` (file tail); STRIATRACKHEIGHTSCROLL (SR9356): rows above the first shown row sit above the band
    }
    /// The centre of tick `t` on track row `row` (what a click on that clip sends).
    pub fn point(&self, row: usize, t: i64) -> (f64, f64) {
        (self.x_of(t) as f64 + self.zoom as f64 / 2.0, self.row_y(row) as f64 + self.track_height_of(row) as f64 / 2.0) // STRIATRACKHEIGHTPERTRACK (SR9614): the row's own height (file tail)
    }
    pub fn hit(&self, tl: &Timeline, x: f64, y: f64) -> Hit {
        if x < 0.0 || y < 0.0 || x >= self.w as f64 || y >= self.h as f64 || y < self.ruler_y as f64 {
            return Hit::None;
        }
        let t = self.tick_at(x);
        if y < self.tracks_y as f64 {
            return Hit::Ruler(t);
        }
        let row = self.row_under(y - self.tracks_y as f64); // STRIATRACKHEIGHTPERTRACK (SR9614): the inverse of `row_y` over the table (file tail); STRIATRACKHEIGHTSCROLL (SR9356): the first shown row is under tracks_y
        if row >= self.rows {
            return Hit::None;
        }
        match tl.clip_at(row, t) {
            Some(i) => Hit::Clip(row, i, t),
            None => Hit::Track(row, t),
        }
    }
    /// The clips whose drawn rect (`x_of(at)..x_of(end)` x its row) meets the rect with corners `(x0, y0)` and
    /// `(x1, y1)` (surface pixels, either order), sorted. (NLE2c SR217's marquee.)
    pub fn crossing(&self, tl: &Timeline, x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<(usize, usize)> {
        let (xa, xb) = (x0.min(x1), x0.max(x1));
        let (ya, yb) = (y0.min(y1), y0.max(y1));
        let mut out = Vec::new();
        for (row, tr) in tl.tracks.iter().enumerate().take(self.rows).skip(self.row0) { // STRIATRACKHEIGHTSCROLL (SR9356): no row above the band
            let (r0, r1) = (self.row_y(row) as f64, (self.row_y(row) + self.track_height_of(row) as i64) as f64); // STRIATRACKHEIGHTPERTRACK (SR9614): the row's own height (file tail)
            if yb < r0 || ya >= r1 {
                continue;
            }
            for (i, c) in tr.clips.iter().enumerate() {
                let (c0, c1) = (self.x_of(c.at) as f64, self.x_of(c.end()) as f64);
                if xb >= c0 && xa < c1 {
                    out.push((row, i));
                }
            }
        }
        out
    }
}

/// Which part of the editor a Surface shows (NLE2-SPLIT SR339).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// All three bands on one Surface (the one-Surface tree).
    Whole,
    /// The preview band only.
    Preview,
    /// The ruler and the tracks only.
    Tracks,
}

impl Layout {
    /// THE geometry for a Surface of `role`: [`Layout::of`] (zoom, page, rows: one computation), with only the band fields
    /// set for the role. `Preview` puts the ruler a band below the canvas (`ruler_y = h + RULER_H`: no tick or label reaches
    /// it, and [`Layout::hit`] finds nothing on it); `Tracks` has no preview band (the ruler at 0, the rows under it).
    pub fn of_role(role: Role, w: u32, h: u32, st: &EditorState) -> Layout {
        let mut l = Layout::of(w, h, st);
        match role {
            Role::Whole => {}
            Role::Preview => {
                l.preview_h = h;
                l.ruler_y = h + RULER_H;
                l.tracks_y = h + 2 * RULER_H;
            }
            Role::Tracks => {
                l.preview_h = 0;
                l.ruler_y = 0;
                l.tracks_y = RULER_H;
            }
        }
        l
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// THE ONE PAINTER
// ---------------------------------------------------------------------------------------------------------------------

/// A preview frame: `width * height * 4` RGBA bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Still {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The byte order a canvas is painted in (the host's surfaces read either; the kernel packs RGBA into 0RGB words).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Rgba,
    Bgra,
}

pub const BG: [u8; 4] = [0x1e, 0x1e, 0x24, 255];
pub const FIELD: [u8; 4] = [0x00, 0x00, 0x00, 255];
pub const RULER: [u8; 4] = [0x2a, 0x2a, 0x33, 255];
pub const TICK: [u8; 4] = [0x88, 0x88, 0x99, 255];
pub const ROW: [[u8; 4]; 2] = [[0x26, 0x26, 0x2e, 255], [0x2c, 0x2c, 0x35, 255]];
pub const SELECT: [u8; 4] = [0xff, 0xff, 0xff, 255];
pub const HANDLE: [u8; 4] = [0xff, 0xd0, 0x40, 255];
pub const PLAYHEAD: [u8; 4] = [0xff, 0x40, 0x40, 255];
/// The labels' ink (the host's text_host colour, moved unchanged; the kernel's `video::text` labels too: NLE6KEYSLABELS B968).
pub const LABEL: [u8; 4] = [0xff, 0xff, 0xff, 255];
pub const REEL: [[u8; 3]; 6] =
    [[0x4a, 0x7d, 0xc9], [0xc9, 0x7d, 0x4a], [0x5a, 0xa8, 0x6a], [0xa8, 0x5a, 0xa0], [0xb8, 0xa8, 0x4a], [0x4a, 0xa8, 0xa8]];

/// A clip's colour: its reel's, darker on an audio track.
pub fn clip_colour(src: u32, kind: Kind) -> [u8; 4] {
    let c = REEL[src as usize % REEL.len()];
    match kind {
        Kind::Video => [c[0], c[1], c[2], 255],
        Kind::Audio => [c[0] / 4 * 3, c[1] / 4 * 3, c[2] / 4 * 3, 255],
    }
}

/// A canvas in one byte order.
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub order: Order,
    pub px: Vec<u8>,
}

impl Canvas {
    pub fn new(w: u32, h: u32, order: Order) -> Canvas {
        Canvas { w, h, order, px: vec![0; w as usize * h as usize * 4] }
    }
    pub fn put(&self, c: [u8; 4]) -> [u8; 4] {
        match self.order {
            Order::Rgba => c,
            Order::Bgra => [c[2], c[1], c[0], c[3]],
        }
    }
    /// Fill `x0..x1` x `y0..y1`, clipped to the canvas.
    pub fn rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: [u8; 4]) {
        let (x0, x1) = (x0.clamp(0, self.w as i64) as usize, x1.clamp(0, self.w as i64) as usize);
        let (y0, y1) = (y0.clamp(0, self.h as i64) as usize, y1.clamp(0, self.h as i64) as usize);
        let c = self.put(c);
        for y in y0..y1 {
            let row = y * self.w as usize * 4;
            for x in x0..x1 {
                self.px[row + x * 4..row + x * 4 + 4].copy_from_slice(&c);
            }
        }
    }
    /// A 1 px outline of `x0..x1` x `y0..y1`.
    pub fn frame(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: [u8; 4]) {
        self.rect(x0, y0, x1, y0 + 1, c);
        self.rect(x0, y1 - 1, x1, y1, c);
        self.rect(x0, y0, x0 + 1, y1, c);
        self.rect(x1 - 1, y0, x1, y1, c);
    }
    /// `s` nearest-scaled to fit (aspect kept) and centred in `x0..x0+bw` x `y0..y0+bh`.
    /// VIEW-SCALE-ONE (NLESIZEPOLICY, LEDGER SR394): [`Canvas::blit_policy`]'s letterbox, yuv_core::scale's integer `fit`.
    pub fn blit_fit(&mut self, s: &Still, x0: u32, y0: u32, bw: u32, bh: u32) {
        self.blit_policy(s, x0, y0, bw, bh, crate::SizePolicy::Letterbox);
    }
    /// NLESIZEPOLICY (LEDGER SR394): `s` into the box `x0..x0+bw` x `y0..y0+bh` by `fit` ([`crate::SizePolicy::place`],
    /// the ONE geometry), sampled by yuv_core::scale's ONE `nearest_rows` (the frame as a mono picture of RGBA samples;
    /// output row `r` from source row `r * h / dh`, column `c` from `c * w / dw`, inside the placed source rect), each
    /// sample through [`Canvas::put`], clipped to the canvas. The box outside the placed rect is left as it was.
    pub fn blit_policy(&mut self, s: &Still, x0: u32, y0: u32, bw: u32, bh: u32, fit: crate::SizePolicy) {
        let (sw, sh) = (s.width as usize, s.height as usize);
        if sw == 0 || sh == 0 || bw == 0 || bh == 0 || s.rgba.len() < sw * sh * 4 {
            return;
        }
        let p = fit.place(sw, sh, bw as usize, bh as usize);
        let (px, _) = s.rgba.as_chunks::<4>();
        let pic = yuv_core::Picture { w: p.src.w, h: p.src.h, y: &px[p.src.y * sw + p.src.x..], u: &[], v: &[], y_stride: sw, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true };
        if !yuv_core::scale::fits(&pic) {
            return;
        }
        let (cw, ch) = (self.w as usize, self.h as usize);
        let (ox, oy) = (x0 as usize + p.dst.x, y0 as usize + p.dst.y);
        let mut ry = vec![[0u8; 4]; p.dst.w];
        let pen = Canvas { w: 0, h: 0, order: self.order, px: Vec::new() }; // `put`'s byte order, while the closure holds `px`
        let dst = &mut self.px;
        yuv_core::scale::nearest_rows(&pic, p.dst.w, p.dst.h, &mut ry, &mut [], &mut [], |r, row| {
            let y = oy + r;
            if y >= ch {
                return;
            }
            for (c, &sample) in row.y.iter().enumerate() {
                let x = ox + c;
                if x >= cw {
                    break;
                }
                let di = (y * cw + x) * 4;
                dst[di..di + 4].copy_from_slice(&pen.put(sample));
            }
        });
    }
}

/// The label hook: one line of text at `x` / `baseline`, clipped to columns `clip` (the host's text_host shaper; a face
/// with no font passes none and the paint is the rects alone).
pub trait Text {
    fn text(&mut self, c: &mut Canvas, s: &str, x: f32, baseline: f32, clip: (i32, i32));
    fn width(&mut self, _s: &str) -> Option<f32> { None } // STRIATRACKHEIGHTFIT (SR9332): the face's advance of `s`, none with no measure (file tail)
}

/// Paint the editor on a `w` x `h` canvas in `order`. `labels` names the clips (and the seconds on the ruler); `preview`
/// is the frame at the playhead.
pub fn paint(st: &EditorState, w: u32, h: u32, order: Order, labels: Option<&mut dyn Text>, preview: Option<&Still>) -> Vec<u8> {
    paint_in(st, Layout::of(w, h, st), order, labels, preview)
}

/// [`paint`] in a given layout (a face's view, which a wheel zoom anchors at the pointer, or a Surface's role).
pub fn paint_in(st: &EditorState, l: Layout, order: Order, mut labels: Option<&mut dyn Text>, preview: Option<&Still>) -> Vec<u8> {
    let (w, h) = (l.w, l.h);
    let tl = &st.timeline;
    let mut c = Canvas::new(w, h, order);
    c.rect(0, 0, w as i64, h as i64, BG);
    // The preview band.
    c.rect(0, 0, w as i64, l.preview_h as i64, FIELD);
    if let Some(s) = preview {
        c.blit_fit(s, 0, 0, w, l.preview_h);
    }
    // The ruler: a short mark per tick when they are 4 px apart, a long one per second.
    let fps = tl.fps().unwrap_or(25).max(1) as i64;
    let (ry, ty) = (l.ruler_y as i64, l.tracks_y as i64);
    c.rect(0, ry, w as i64, ty, RULER);
    let t_end = l.tick_at(w as f64) + 1;
    for t in l.t0..=t_end {
        let x = l.x_of(t);
        if t % fps == 0 {
            c.rect(x, ry + RULER_H as i64 / 2, x + 1, ty, TICK);
            if let Some(text) = labels.as_mut().filter(|_| l.zoom as i64 * fps >= 60) {
                text.text(&mut c, &edl::timecode(t, fps as u32), x as f32 + 2.0, ry as f32 + 9.0, (x as i32, w as i32));
            }
        } else if l.zoom >= 4 {
            c.rect(x, ty - 3, x + 1, ty, TICK);
        }
    }
    // The tracks and their clips.
    for (row, track) in tl.tracks.iter().enumerate().skip(l.row0) { // STRIATRACKHEIGHTSCROLL (SR9356): rows above the first shown row are not painted
        let y0 = l.row_y(row);
        let y1 = y0 + l.track_height_of(row) as i64; // STRIATRACKHEIGHTPERTRACK (SR9614): the row's own height (file tail)
        c.rect(0, y0, w as i64, y1, ROW[row % 2]);
        for clip in &track.clips {
            let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
            if x1 <= 0 || x0 >= w as i64 {
                continue;
            }
            c.rect(x0 + 1, y0 + 2, x1 - 1, y1 - 2, opacity_colour(clip_colour(clip.src.0, track.kind), ROW[row % 2], clip.opacity_at(st.playhead))); // STRIAOPACITYKEYSFACE (SR9085): a keyed clip's shade is its curve at the playhead; STRIAOPACITYFACE (SR898): the body at its opacity (file tail)
            if let (Some((lx, by, lclip)), Some(text), Some(src)) = (l.label_baseline(tl, row, x0, x1, labels.as_mut().and_then(|t| t.width(LABEL_FIT_PROBE))), labels.as_mut(), tl.source(clip.src)) { // STRIATRACKHEIGHTFIT (SR9332): a label a widget rises into takes the columns it leaves; STRIATRACKHEIGHTMORE (SR9308): the label's place reads the row, dropped where a widget rises into it (file tail)
                let label = if src.size_policy == crate::SizePolicy::Letterbox { src.reel.clone() } else { alloc::format!("{} {}", src.reel, src.size_policy.name()) }; // NLESIZEPOLICYUI (SR402): the reel's policy as a token
                text.text(&mut c, &opacity_label(label, clip.opacity_at(st.playhead)), lx, by, lclip); // STRIAOPACITYKEYSFACE (SR9085): a keyed clip's label reads its curve at the playhead; STRIAOPACITYMORE (SR958): the label names a non-opaque clip's percent (file tail)
            }
        }
    }
    // The selection (NLE2c: every clip of the set outlined), and the primary's two trim handles.
    for &(row, i) in st.set.iter().filter(|s| s.0 >= l.row0) { // STRIATRACKHEIGHTSCROLL (SR9356): no frame for a row above the band
        if let Some(clip) = tl.tracks.get(row).and_then(|tr| tr.clips.get(i)) {
            c.frame(l.x_of(clip.at), l.row_y(row), l.x_of(clip.end()), l.row_y(row) + l.track_height_of(row) as i64, SELECT); // STRIATRACKHEIGHTPERTRACK (SR9614): the row's own height (file tail)
        }
    }
    if let (Some((row, _)), Some(clip)) = (st.selection.filter(|s| s.0 >= l.row0), st.selected()) { // STRIATRACKHEIGHTSCROLL (SR9356): no handles for a row above the band
        let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
        let (y0, y1) = (l.row_y(row), l.row_y(row) + l.track_height_of(row) as i64); // STRIATRACKHEIGHTPERTRACK (SR9614): the row's own height (file tail)
        c.frame(x0, y0, x1, y1, SELECT);
        c.rect(x0, y0 + 2, x0 + HANDLE_W, y1 - 2, HANDLE);
        c.rect(x1 - HANDLE_W, y0 + 2, x1, y1 - 2, HANDLE); paint_opacity_keys(&mut c, l, &clip, y0, y1); // STRIAOPACITYKEYSFACE (SR9085): the primary's opacity curve and points (file tail)
    }
    paint_transitions(&mut c, l, st);
    // The playhead, through the ruler and the tracks.
    let px = l.x_of(st.playhead);
    c.rect(px, ry, px + 1, h as i64, PLAYHEAD);
    c.px
}

/// FNV-1a 64 of a buffer (the goldens' hash, tools/nle's, the kernel fixture's view pin).
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

// ---------------------------------------------------------------------------------------------------------------------
// THE TRANSITION WIDGET (NLE3d, LEDGER SR302)
// ---------------------------------------------------------------------------------------------------------------------

/// The widget's height (px): a band at the foot of the track row.
pub const TRANS_H: i64 = 10;
/// The narrowest widget (px), so a short transition at a low zoom stays clickable.
pub const TRANS_MIN_W: i64 = 8;
/// The selected transition's thumbnail box (px), above its row.
pub const THUMB_W: i64 = 48;
pub const THUMB_H: i64 = 36;
pub const TRANS: [u8; 4] = [0xe0, 0x90, 0xff, 255];
pub const TRANS_FILL: [u8; 4] = [0x50, 0x30, 0x70, 255];
/// The kind glyphs, 7x7 (bit 6 the leftmost column): D, W001, W002, W041, W101, W201.
const GLYPHS: [[u8; 7]; 6] = [
    [0x41, 0x22, 0x14, 0x08, 0x14, 0x22, 0x41],
    [0x70, 0x70, 0x70, 0x70, 0x70, 0x70, 0x70],
    [0x7f, 0x7f, 0x7f, 0x00, 0x00, 0x00, 0x00],
    [0x7f, 0x7e, 0x7c, 0x78, 0x70, 0x60, 0x40],
    [0x7f, 0x41, 0x5d, 0x55, 0x5d, 0x41, 0x7f],
    [0x1c, 0x2a, 0x49, 0x4f, 0x41, 0x22, 0x1c],
];

fn glyph(kind: TransitionKind) -> &'static [u8; 7] {
    &GLYPHS[match kind {
        TransitionKind::Dissolve => 0,
        TransitionKind::Wipe(WipeDir::LeftToRight | WipeDir::BarnDoorVertical) => 1,
        TransitionKind::Wipe(WipeDir::TopToBottom | WipeDir::BarnDoorHorizontal) => 2,
        TransitionKind::Wipe(WipeDir::Diagonal | WipeDir::DiagonalTopRight | WipeDir::BowTieVertical | WipeDir::BowTieHorizontal | WipeDir::BarnDoorDiagonalBottomLeft | WipeDir::BarnDoorDiagonalTopLeft | WipeDir::DoubleBarnDoor) => 3,
        TransitionKind::Wipe(WipeDir::Box | WipeDir::CornerTopLeft | WipeDir::CornerTopRight | WipeDir::CornerBottomRight | WipeDir::CornerBottomLeft | WipeDir::FourBoxCornersIn | WipeDir::EdgeBoxTop | WipeDir::EdgeBoxRight | WipeDir::EdgeBoxBottom | WipeDir::EdgeBoxLeft | WipeDir::Diamond | WipeDir::Circle) => 4,
        TransitionKind::Wipe(WipeDir::Clock | WipeDir::ClockThree | WipeDir::ClockSix | WipeDir::ClockNine | WipeDir::PinWheelTwoVertical | WipeDir::PinWheelTwoHorizontal | WipeDir::PinWheelFour | WipeDir::FanCenterTop | WipeDir::FanCenterRight | WipeDir::DoubleFanVertical | WipeDir::DoubleFanHorizontal) => 5,
    }]
}

impl Layout {
    /// THE widget geometry, read by [`paint_in`] and [`Layout::transition_at`]: a bracket spanning the transition's `dur`
    /// ticks from its cut (`x_of(at)..x_of(at + dur)`, at least [`TRANS_MIN_W`] wide) in the foot band of row `row`.
    pub fn transition_rect(&self, row: usize, x: &Transition) -> (i64, i64, i64, i64) {
        let x0 = self.x_of(x.at);
        let x1 = self.x_of(x.at + x.dur).max(x0 + TRANS_MIN_W);
        let y1 = self.row_y(row) + self.track_height_of(row) as i64 - 2; // STRIATRACKHEIGHTPERTRACK (SR9614): the row's own height (file tail)
        (x0, y1 - TRANS_H, x1, y1)
    }
    /// The transition whose widget is under `(x, y)`: `(track, index)` (the last drawn wins).
    pub fn transition_at(&self, tl: &Timeline, x: f64, y: f64) -> Option<(usize, usize)> {
        let mut hit = None;
        for (row, tr) in tl.tracks.iter().enumerate().take(self.rows).skip(self.row0) { // STRIATRACKHEIGHTSCROLL (SR9356): no row above the band
            for (i, t) in tr.transitions.iter().enumerate() {
                let (x0, y0, x1, y1) = self.transition_rect(row, t);
                if x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64 {
                    hit = Some((row, i));
                }
            }
        }
        hit
    }
    /// The thumbnail box `(x0, y0)` ([`THUMB_W`] x [`THUMB_H`]): above row `row`, at the widget's left, kept on the canvas.
    pub fn transition_thumb(&self, row: usize, x: &Transition) -> (i64, i64) {
        let x0 = self.x_of(x.at).min((self.w as i64 - THUMB_W).max(0)).max(0);
        (x0, (self.row_y(row) - THUMB_H).max(0))
    }
}

/// The tick a transition's preview shows: its midpoint, `at + dur / 2`.
pub fn transition_mid(x: &Transition) -> i64 {
    x.at + x.dur / 2
}

/// Every transition's widget: the bracket (outlined white when selected), its kind glyph and, from black, a black
/// marker on its outgoing (left) edge; NLE3cBLACK: to black, one on its incoming (right) edge.
fn paint_transitions(c: &mut Canvas, l: Layout, st: &EditorState) {
    for (row, tr) in st.timeline.tracks.iter().enumerate().take(l.rows).skip(l.row0) { // STRIATRACKHEIGHTSCROLL (SR9356): no widget above the band
        for (i, x) in tr.transitions.iter().enumerate() {
            let (x0, y0, x1, y1) = l.transition_rect(row, x);
            if x1 <= 0 || x0 >= l.w as i64 {
                continue;
            }
            c.rect(x0, y0, x1, y1, TRANS_FILL);
            c.frame(x0, y0, x1, y1, if st.transition == Some((row, i)) { SELECT } else { TRANS });
            let gx = if x.from_black {
                c.rect(x0 + 1, y0 + 1, (x0 + 4).min(x1 - 1), y1 - 1, FIELD);
                x0 + 5
            } else {
                x0 + 2
            };
            if x.to_black { c.rect((x1 - 4).max(x0 + 1), y0 + 1, x1 - 1, y1 - 1, FIELD); } // NLE3cBLACK: the to-black marker
            for (dy, bits) in glyph(x.kind).iter().enumerate() {
                for dx in 0..7i64 {
                    if bits & (0x40 >> dx) != 0 && gx + dx < x1 - 1 {
                        let (px, py) = (gx + dx, y0 + 2 + dy as i64);
                        c.rect(px, py, px + 1, py + 1, TRANS);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// The kernel `tests nle` keys leg's timeline after its `s` / `]` / `u` (player.rs `nle_fx::keys_leg`): NLEFXA 0..20
    /// at 0 split at 8.
    fn keys_state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        EditorState::new(tl.split(0, 8).unwrap())
    }

    /// NLE6KEYS (rmbp-ledger B961) M3: the kernel fixture's pins, host-computed through the SAME `paint_in` and
    /// `edl::write` the kernel calls: the saved EDL's text, and the view band (Role::Tracks, 320x56, the right half
    /// selected, playhead 8). `KEY_VIEW_KAT` / `KEY_EDL` in player.rs `nle_fx` are these literals.
    #[test]
    fn kernel_keys_view_pin() {
        let mut st = keys_state();
        assert_eq!(
            edl::write(&st.timeline, "NLEKEY").unwrap(),
            "TITLE: NLEKEY\nFCM: NON-DROP FRAME\n* UNA FPS 25\n* UNA SOURCE NLEFXA 00:00:01:15\n\n001  NLEFXA   V     C        00:00:00:00 00:00:00:08 00:00:00:00 00:00:00:08\n002  NLEFXA   V     C        00:00:00:08 00:00:00:20 00:00:00:08 00:00:00:20\n"
        );
        st.select_at(0, 8).unwrap();
        st.seek(8);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        assert_eq!((l.ruler_y, l.tracks_y, l.t0), (0, RULER_H, 0));
        let px = paint_in(&st, l, Order::Rgba, None, None);
        let at = |x: usize, y: usize| &px[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4];
        assert_eq!(at(64, 30), PLAYHEAD, "the playhead at tick 8");
        assert_eq!(at(66, 30), HANDLE, "the right half's in handle");
        assert_eq!(at(10, 30), clip_colour(0, Kind::Video), "the left half");
        assert_eq!(fnv1a(&px), 0x53f5_5489_46f1_502f);
    }

    /// The label hook as a recorder: every `(text, x, baseline, clip)` call, in order (no pixels).
    struct Rec(Vec<(alloc::string::String, f32, f32, (i32, i32))>);

    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, x: f32, baseline: f32, clip: (i32, i32)) {
            self.0.push((alloc::string::String::from(s), x, baseline, clip));
        }
    }

    /// The kernel keys fixture's view band (Role::Tracks, 320x56, playhead 8, the right half selected) through a recorder.
    fn keys_labels(st: &EditorState) -> (Vec<(alloc::string::String, f32, f32, (i32, i32))>, u64) {
        let l = Layout::of_role(Role::Tracks, 320, 56, st);
        let mut rec = Rec(Vec::new());
        let px = paint_in(st, l, Order::Rgba, Some(&mut rec as &mut dyn Text), None);
        (rec.0, fnv1a(&px))
    }

    fn calls(v: &[(&str, f32, f32, (i32, i32))]) -> Vec<(alloc::string::String, f32, f32, (i32, i32))> {
        v.iter().map(|&(s, x, b, c)| (alloc::string::String::from(s), x, b, c)).collect()
    }

    /// NLE6KEYSLABELS (rmbp-ledger B968) M3: the label calls the kernel view band's `video::text` hook receives for the
    /// NLEKEY fixture — the ruler's timecode at each whole second (zoom 8 x 25 fps >= 60) and each clip's reel at its left
    /// edge, clipped to the clip — at the host's positions; the hook paints no rect, so the band's FNV is `KEY_VIEW_KAT`.
    #[test]
    fn kernel_keys_labels_pin() {
        let mut st = keys_state();
        st.select_at(0, 8).unwrap();
        st.seek(8);
        let (got, fnv) = keys_labels(&st);
        assert_eq!(
            got,
            calls(&[
                ("00:00:00:00", 2.0, 9.0, (0, 320)),
                ("00:00:01:00", 202.0, 9.0, (200, 320)),
                ("NLEFXA", 4.0, 31.0, (1, 63)),
                ("NLEFXA", 68.0, 31.0, (65, 159)),
            ])
        );
        assert_eq!(fnv, 0x53f5_5489_46f1_502f);
    }

    /// NLE6KEYSLABELS (rmbp-ledger B968) M3: the kernel's zoom keys (`+` / `=` -> `zoom+`, `-` -> `zoom-`, `0` -> `zoom0`)
    /// are `EditorState::verb`'s ONE zoom, and the view's `Layout` follows it: below 60 px per second the ruler names none.
    #[test]
    fn kernel_zoom_keys_pin() {
        let mut st = keys_state();
        st.select_at(0, 8).unwrap();
        st.seek(8);
        assert_eq!(st.verb("zoom+"), Some(Ok(())));
        assert_eq!(st.zoom, 16);
        assert_eq!(Layout::of_role(Role::Tracks, 320, 56, &st).zoom, 16);
        for _ in 0..3 {
            assert_eq!(st.verb("zoom-"), Some(Ok(())));
        }
        assert_eq!(st.zoom, 2);
        let (got, _) = keys_labels(&st);
        assert_eq!(got, calls(&[("NLEFXA", 4.0, 31.0, (1, 15)), ("NLEFXA", 20.0, 31.0, (17, 39))]));
        assert_eq!(st.verb("zoom0"), Some(Ok(())));
        assert_eq!(st.zoom, crate::editor::ZOOM_DEFAULT);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// NLE6FACEDRAG (rmbp-ledger B975): THE DRAG — one pointer gesture model for both faces
// ---------------------------------------------------------------------------------------------------------------------
// Moved unchanged from `stria::nle_face` (NLE2B LEDGER SR208, NLE2c SR217), as NLE6KEYS (B961) moved `Layout`: a press
// classified by the drawn trim handles (`HANDLE_W`) then `Layout::hit`, updated by moves (snapped within `SNAP_PX` unless
// the no-snap modifier), committed ONCE on release through `EditorState`'s ops (`trim`, `move_selected`, `move_set`,
// `select_many`). `stria::nle_face` re-exports every name here; the kernel Player's view band (vplay.rs `edit_press` /
// `edit_drag_move` / `edit_drag_end`) calls the same fns over the layout it painted.

use crate::EditError;
use crate::editor::Edge;

/// What a drag does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragKind {
    /// The selected clip's in handle (`EditorState::trim(Edge::In, ..)`).
    TrimIn,
    /// The selected clip's out handle (`EditorState::trim(Edge::Out, ..)`).
    TrimOut,
    /// NLETRANSITIONFACE (SR691): the selected transition's left (outgoing) edge (`EditorState::set_transition_dur`, `dur - delta`).
    TransitionIn,
    /// NLETRANSITIONFACE (SR691): the selected transition's right (incoming) edge (`EditorState::set_transition_dur`, `dur + delta`).
    TransitionOut,
    /// A clip body (`EditorState::move_selected`; NLE2c: `EditorState::move_set` for a set of more than one).
    Move,
    /// NLE2c: a rubber band from an empty track spot (`EditorState::select_many` of the clips it crosses).
    Marquee,
    /// NLE2c: a press on the ruler; the playhead follows the pointer (a seek, not an edit).
    Scrub,
    /// NLE3ESLIPDRAG (SR760): the slip modifier on a clip body (`EditorState::slip_selected`: the source window moves).
    Slip,
    /// NLE3ESLIPDRAG (SR760): the slip modifier on the selected clip's trim handle (`EditorState::slide_selected`).
    Slide,
}

/// One pointer drag: begun by a press, updated by moves, committed ONCE on release ([`Drag::finish`]). It reads the
/// layout frozen at the press, so the pixel -> tick mapping cannot shift under it, and it edits only through
/// [`EditorState`]'s public ops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    pub kind: DragKind,
    pub track: usize,
    pub idx: usize,
    /// The tick under the press.
    pub origin_tick: i64,
    pub layout: Layout,
    /// Ticks moved since the press (snapped when `snap`).
    pub delta: i64,
    /// Where a move lands (a track of the clip's kind).
    pub to_track: usize,
    /// NLE2c: the press and the pointer now (surface pixels).
    pub origin: (f64, f64),
    pub at: (f64, f64),
    /// NLE2c: snap the moving edge to clip edges / the playhead (off under the no-snap modifier).
    pub snap: bool,
    /// NLE2c: begun with shift (adds to the set instead of replacing it).
    pub additive: bool,
    /// NLE2c: the tick the delta snapped to (painted as the guide line).
    pub guide: Option<i64>,
}

impl Drag {
    /// A press at `(x, y)` with no modifier ([`Drag::begin_with`]).
    pub fn begin(st: &mut EditorState, l: Layout, x: f64, y: f64) -> Option<Drag> {
        Drag::begin_with(st, l, x, y, false, false, false)
    }
    /// A press at `(x, y)`: on the primary's drawn trim handle (the rects [`paint`] draws) a trim; on a clip body a move
    /// (a clip of the set keeps the set and becomes its primary, `shift` adds the clip, else it alone is selected); on
    /// an empty track spot a marquee; on the ruler a scrub; anywhere else no drag. NLE3ESLIPDRAG (SR760): with `slip` the
    /// same hits begin a slide (the trim handle) or a slip (the clip body) instead.
    pub fn begin_with(st: &mut EditorState, l: Layout, x: f64, y: f64, shift: bool, nosnap: bool, slip: bool) -> Option<Drag> {
        let origin_tick = l.tick_at(x);
        let mk = |kind, track, idx| Drag {
            kind,
            track,
            idx,
            origin_tick,
            layout: l,
            delta: 0,
            to_track: track,
            origin: (x, y),
            at: (x, y),
            snap: !nosnap,
            additive: shift,
            guide: None,
        };
        if let (Some((track, idx)), Some(c), false) = (st.selection, st.selected(), shift) {
            let y0 = l.row_y(track) as f64;
            if y >= y0 && y < y0 + l.track_height_of(track) as f64 && track >= l.row0 { // STRIATRACKHEIGHTPERTRACK (SR9614): the row's own height (file tail); STRIATRACKHEIGHTSCROLL (SR9356): a row above the band has no handle under the ruler
                let (x0, x1) = (l.x_of(c.at) as f64, l.x_of(c.end()) as f64);
                let hw = HANDLE_W as f64;
                let kind = if x >= x0 && x < x0 + hw {
                    Some(DragKind::TrimIn)
                } else if x >= x1 - hw && x < x1 {
                    Some(DragKind::TrimOut)
                } else {
                    None
                };
                if let Some(kind) = kind {
                    return Some(mk(if slip { DragKind::Slide } else { kind }, track, idx));
                }
            }
        }
        match l.hit(&st.timeline, x, y) {
            Hit::Clip(track, idx, _) => {
                if shift || st.set.contains(&(track, idx)) {
                    st.select_add(track, idx).ok()?;
                } else {
                    st.select(track, idx).ok()?;
                }
                Some(mk(if slip { DragKind::Slip } else { DragKind::Move }, track, idx))
            }
            Hit::Track(track, _) => Some(mk(DragKind::Marquee, track, 0)),
            Hit::Ruler(_) => Some(mk(DragKind::Scrub, 0, 0)),
            Hit::None => None,
        }
    }
    /// The pointer is at `(x, y)`: the tick delta (snapped), and for a move of one clip the row under it when that
    /// track's kind matches.
    pub fn update(&mut self, st: &EditorState, x: f64, y: f64) {
        self.at = (x, y);
        self.delta = self.layout.tick_at(x) - self.origin_tick;
        self.guide = None;
        if self.snap {
            self.snap_delta(st, x);
        }
        if self.kind != DragKind::Move || st.set.len() > 1 {
            return;
        }
        if let Hit::Clip(row, ..) | Hit::Track(row, _) = self.layout.hit(&st.timeline, x, y) {
            let from = st.timeline.tracks.get(self.track).map(|t| t.kind);
            if from.is_some() && from == st.timeline.tracks.get(row).map(|t| t.kind) {
                self.to_track = row;
            }
        }
    }
    /// The drag would change something.
    pub fn moved(&self) -> bool {
        match self.kind {
            DragKind::Marquee => {
                (self.at.0 - self.origin.0).abs() >= MARQUEE_MIN || (self.at.1 - self.origin.1).abs() >= MARQUEE_MIN
            }
            _ => self.delta != 0 || self.to_track != self.track,
        }
    }
    /// THE commit of the gesture: one `trim`, `move_selected` / `move_set` or marquee selection (a scrub commits nothing).
    pub fn finish(&self, st: &mut EditorState) -> Result<(), EditError> {
        match self.kind {
            DragKind::Marquee => {
                let (x0, y0, x1, y1) = (self.origin.0, self.origin.1, self.at.0, self.at.1);
                st.select_many(&self.layout.crossing(&st.timeline, x0, y0, x1, y1), self.additive);
                return Ok(());
            }
            DragKind::Scrub => return Ok(()), DragKind::TransitionIn | DragKind::TransitionOut => return self.finish_transition(st),
            _ => {}
        }
        if st.selection != Some((self.track, self.idx)) {
            st.select(self.track, self.idx)?;
        }
        match self.kind {
            DragKind::TrimIn => st.trim(Edge::In, self.delta),
            DragKind::TrimOut => st.trim(Edge::Out, self.delta),
            DragKind::Slip => st.slip_selected(self.delta),
            DragKind::Slide => st.slide_selected(self.delta),
            DragKind::Move if st.set.len() > 1 => st.move_set(self.delta),
            _ => {
                let at = st.selected().ok_or(EditError::NoClip)?.at;
                st.move_selected(self.to_track, at + self.delta)
            }
        }
    }
    /// The preview: [`Drag::finish`] on a scratch state (no undo stacks); `None` when nothing moved or the op refuses.
    pub fn shown(&self, st: &EditorState) -> Option<EditorState> {
        if !self.moved() {
            return None;
        }
        let mut s = EditorState::new(st.timeline.clone());
        s.selection = st.selection;
        s.set = st.set.clone();
        s.playhead = st.playhead;
        s.zoom = st.zoom;
        self.finish(&mut s).ok()?;
        Some(s)
    }
}

/// How near (px, at the current zoom) a moving edge must come to a clip edge or the playhead to snap to it.
pub const SNAP_PX: f64 = 6.0;
/// How far (px) the pointer must travel before a press on an empty track is a marquee rather than a click.
pub const MARQUEE_MIN: f64 = 3.0;

/// Where a moving edge may snap: every clip's `at` and `end` on any track except the `exclude`d clips', plus the
/// playhead when `playhead`; sorted, deduped.
pub fn snap_targets(st: &EditorState, exclude: &[(usize, usize)], playhead: bool) -> Vec<i64> {
    let mut v = Vec::new();
    for (t, tr) in st.timeline.tracks.iter().enumerate() {
        for (i, c) in tr.clips.iter().enumerate() {
            if !exclude.contains(&(t, i)) {
                v.push(c.at);
                v.push(c.end());
            }
        }
    }
    if playhead {
        v.push(st.playhead);
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// The target nearest pixel `x` whose `x_of` lies within [`SNAP_PX`] of it (a tie: the earlier tick); `None` when none
/// is in range.
pub fn snap_to(l: &Layout, targets: &[i64], x: f64) -> Option<i64> {
    let mut best: Option<(f64, i64)> = None;
    for &t in targets {
        let d = (l.x_of(t) as f64 - x).abs();
        if d <= SNAP_PX && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, t));
        }
    }
    best.map(|(_, t)| t)
}

impl Drag {
    /// Snap the delta: each moving edge sits at pixel `x_of(edge) + (x - origin.x)` (a scrub's is the pointer); the
    /// nearest (edge, target) pair within [`SNAP_PX`] sets `delta = target - edge` and the guide. A marquee never snaps.
    fn snap_delta(&mut self, st: &EditorState, x: f64) {
        let l = self.layout;
        let dx = x - self.origin.0;
        let one = [(self.track, self.idx)];
        let slide_ex: Vec<(usize, usize)>;
        let (edges, exclude, playhead): (Vec<i64>, &[(usize, usize)], bool) = match self.kind {
            DragKind::Marquee | DragKind::Slip => return, DragKind::TransitionIn | DragKind::TransitionOut => return self.snap_transition(st, x),
            DragKind::Scrub => {
                if let Some(t) = snap_to(&l, &snap_targets(st, &[], false), x) {
                    self.delta = t - self.origin_tick;
                    self.guide = Some(t);
                }
                return;
            }
            DragKind::TrimIn | DragKind::TrimOut => {
                let Some(c) = st.timeline.tracks.get(self.track).and_then(|tr| tr.clips.get(self.idx)) else { return };
                (vec![if self.kind == DragKind::TrimIn { c.at } else { c.end() }], &one, true)
            }
            DragKind::Move => {
                let set: &[(usize, usize)] = if st.set.len() > 1 { &st.set } else { &one };
                let edges = set
                    .iter()
                    .filter_map(|&(t, i)| st.timeline.tracks.get(t)?.clips.get(i))
                    .flat_map(|c| [c.at, c.end()])
                    .collect();
                (edges, set, true)
            }
            DragKind::Slide => {
                let Some(tr) = st.timeline.tracks.get(self.track) else { return };
                let Some(&c) = tr.clips.get(self.idx) else { return };
                let butted = |i: usize| tr.clips.get(i).is_some_and(|n| n.end() == c.at || n.at == c.end());
                slide_ex = [self.idx.checked_sub(1), Some(self.idx), Some(self.idx + 1)]
                    .into_iter()
                    .flatten()
                    .filter(|&i| i == self.idx || butted(i))
                    .map(|i| (self.track, i))
                    .collect();
                (alloc::vec![c.at, c.end()], &slide_ex, true)
            }
        };
        let targets = snap_targets(st, exclude, playhead);
        let mut best: Option<(f64, i64, i64)> = None;
        for &e in &edges {
            let ex = l.x_of(e) as f64 + dx;
            if let Some(t) = snap_to(&l, &targets, ex) {
                let d = (l.x_of(t) as f64 - ex).abs();
                if best.is_none_or(|(bd, _, _)| d < bd) {
                    best = Some((d, e, t));
                }
            }
        }
        if let Some((_, e, t)) = best {
            self.delta = t - e;
            self.guide = Some(t);
        }
    }
}

#[cfg(test)]
mod drag_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// NLE6FACEDRAG (rmbp-ledger B975) M3, NLE6DRAGSNAP (rmbp-ledger B977): the kernel fixture's drag leg (player.rs
    /// `nle_fx::drag_leg`) on the host: NLEFXA 0..20 at 0 and NLEFXA 20..30 at 30, the view band `Role::Tracks` 320x56,
    /// snap ON (the kernel's press). A press on the first clip's body at tick 5 dragged +3 ticks is `move_clip(0, 0, 0,
    /// 3)`; a press on its out handle (`x_of(end) - 2`) dragged -5 ticks is `trim_out(0, 0, 15)` (whole ticks at 8 px: no
    /// snap moves either); a body press at `x_of(5) + 1` dragged +94 px is a raw 11 ticks whose out edge lands 2 px short
    /// of the second clip's `at` 30 and snaps: `move_clip(0, 0, 0, 15)`; the saved text is `DRAG_EDL` in player.rs, this
    /// literal.
    #[test]
    fn kernel_drag_pin() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(a, 20, 30, 30)];
        let want_move = tl.move_clip(0, 0, 0, 3).unwrap();
        let want_trim = want_move.trim_out(0, 0, 15).unwrap();
        let want_snap = want_trim.move_clip(0, 0, 0, 15).unwrap();
        let mut st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        let x = l.x_of(5) as f64 + z / 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.origin_tick), (DragKind::Move, 5));
        d.update(&st, x + 3.0 * z, y);
        assert_eq!(d.guide, None);
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, want_move);
        let x = l.x_of(23) as f64 - 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.origin_tick), (DragKind::TrimOut, 22));
        d.update(&st, x - 5.0 * z, y);
        assert_eq!((d.origin_tick + d.delta, d.guide), (17, None));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, want_trim);
        let x = l.x_of(5) as f64 + 1.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.origin_tick), (DragKind::Move, 5));
        d.update(&st, x + 94.0, y);
        assert_eq!(l.tick_at(x + 94.0) - d.origin_tick, 11, "the raw delta");
        assert_eq!((d.delta, d.guide), (12, Some(30)), "snapped to the second clip's in edge");
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, want_snap);
        assert_eq!(st.undo_depth(), 3);
        assert_eq!(
            edl::write(&st.timeline, "NLEDRG").unwrap(),
            "TITLE: NLEDRG\nFCM: NON-DROP FRAME\n* UNA FPS 25\n* UNA SOURCE NLEFXA 00:00:01:15\n\n001  NLEFXA   V     C        00:00:00:00 00:00:00:15 00:00:00:15 00:00:01:05\n002  NLEFXA   V     C        00:00:00:20 00:00:01:05 00:00:01:05 00:00:01:15\n"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// NLE6DRAGSNAP (rmbp-ledger B977): THE DRAG'S PAINT — the snap guide and the marquee, one fn for both faces
// ---------------------------------------------------------------------------------------------------------------------
// Moved byte for byte from `stria::nle_face` (`paint_drag`, `GUIDE`, `MARQUEE`; NLE2c LEDGER SR217). The host face paints it
// over `paint_in` of the drag's preview state (`Drag::shown`); the kernel Player's view band (vplay.rs `view_band`) does
// the same, repainted on each drag motion (vplay.rs `band_repaint`).

/// The snap guide's colour (a vertical line from the ruler down at [`Drag::guide`]).
pub const GUIDE: [u8; 4] = [0x40, 0xd0, 0xff, 255];
/// The marquee's outline.
pub const MARQUEE: [u8; 4] = [0xa0, 0xa0, 0xff, 255];

/// The live drag over the painted canvas: the snap guide (a vertical line from the ruler down) and the marquee's rect.
pub fn paint_drag(px: Vec<u8>, l: Layout, order: Order, drag: Option<&Drag>) -> Vec<u8> {
    let Some(d) = drag else { return px };
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    if let Some(t) = d.guide {
        let x = l.x_of(t);
        c.rect(x, l.ruler_y as i64, x + 1, l.h as i64, GUIDE);
    }
    if d.kind == DragKind::Marquee && d.moved() {
        let (x0, x1) = (d.origin.0.min(d.at.0) as i64, d.origin.0.max(d.at.0) as i64 + 1);
        let (y0, y1) = (d.origin.1.min(d.at.1) as i64, d.origin.1.max(d.at.1) as i64 + 1);
        c.frame(x0, y0, x1, y1, MARQUEE);
    }
    c.px
}

#[cfg(test)]
mod snap_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// NLE6DRAGSNAP (rmbp-ledger B977) M3: the kernel band's paint of the fixture's snap drag (`drag_tests::kernel_drag_pin`'s
    /// third drag) — the guide in [`GUIDE`] down the band at `x_of(30)`, the preview (`Drag::shown`) painting the moved clip
    /// over 15..30 while the committed state still ends it at 18.
    #[test]
    fn kernel_drag_snap_paint_pin() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 15, 3), Clip::new(a, 20, 30, 30)];
        let mut st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let y = l.row_y(0) as f64 + ROW_H as f64 / 2.0;
        let x = l.x_of(5) as f64 + 1.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        d.update(&st, x + 94.0, y);
        assert_eq!(d.guide, Some(30));
        let at = |px: &[u8], x: i64, y: i64| {
            let i = (y as usize * l.w as usize + x as usize) * 4;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        let yi = y as i64;
        let before = paint_in(&st, l, Order::Rgba, None, None);
        assert_eq!(at(&before, l.x_of(25), yi), ROW[0], "committed: nothing at tick 25");
        let shown = d.shown(&st).unwrap();
        let px = paint_drag(paint_in(&shown, l, Order::Rgba, None, None), l, Order::Rgba, Some(&d));
        assert_eq!(at(&px, l.x_of(25), yi), clip_colour(a.0, Kind::Video), "the preview's moved clip");
        assert_eq!(at(&px, l.x_of(30), yi), GUIDE, "the guide line");
        assert_eq!(at(&px, l.x_of(30), l.ruler_y as i64), GUIDE, "the guide from the ruler down");
        assert_eq!(paint_drag(before.clone(), l, Order::Rgba, None), before, "no drag: unchanged");
    }
}

// ---- NLETRANSITIONFACE (LEDGER SR691): the transition widget's edge drag (named tail block) ----
// NLE3d (SR302) owed dragging a transition's edges. The gesture is THE drag model's (both faces call it): a press within
// `HANDLE_W` of the DRAWN left / right edge of `Layout::transition_rect` begins `TransitionIn` / `TransitionOut` (the
// transition selected); `update` snaps the moving edge (`at` / `at + dur`) through the same `snap_to` / `snap_targets` the
// trims use; `finish` commits ONE `EditorState::set_transition_dur`. CMX pins `at` to the cut, so the right edge gives
// `dur + delta` and the left `dur - delta` (dragging it left lengthens the transition, re-anchored at the cut), at least 1.

impl Drag {
    /// A press at `(x, y)` on the edge zone of a transition's widget: the edge drag (the transition selected); `None`
    /// anywhere else (the widget's middle stays the NLE3d click). The left zone wins where a narrow widget's zones overlap.
    pub fn begin_transition_edge(st: &mut EditorState, l: Layout, x: f64, y: f64, nosnap: bool) -> Option<Drag> {
        let (row, i) = l.transition_at(&st.timeline, x, y)?;
        let tr = *st.timeline.tracks.get(row)?.transitions.get(i)?;
        let (x0, _, x1, _) = l.transition_rect(row, &tr);
        let hw = HANDLE_W as f64;
        let kind = if x < x0 as f64 + hw {
            DragKind::TransitionIn
        } else if x >= x1 as f64 - hw {
            DragKind::TransitionOut
        } else {
            return None;
        };
        st.select_transition(row, i).ok()?;
        Some(Drag {
            kind,
            track: row,
            idx: i,
            origin_tick: l.tick_at(x),
            layout: l,
            delta: 0,
            to_track: row,
            origin: (x, y),
            at: (x, y),
            snap: !nosnap,
            additive: false,
            guide: None,
        })
    }
    /// The edge drag's ONE commit: the transition `(track, idx)` selected, then `set_transition_dur` of the pointer's length.
    fn finish_transition(&self, st: &mut EditorState) -> Result<(), EditError> {
        let x = st.timeline.tracks.get(self.track).and_then(|t| t.transitions.get(self.idx)).copied().ok_or(EditError::Transition)?;
        st.select_transition(self.track, self.idx)?;
        let dur = if self.kind == DragKind::TransitionIn { x.dur - self.delta } else { x.dur + self.delta };
        st.set_transition_dur(dur.max(1))
    }
    /// Snap the moving edge (`at` for the left, `at + dur` for the right) to the nearest clip edge or the playhead within
    /// [`SNAP_PX`], as a trim snaps its edge.
    fn snap_transition(&mut self, st: &EditorState, x: f64) {
        let Some(tr) = st.timeline.tracks.get(self.track).and_then(|t| t.transitions.get(self.idx)) else { return };
        let e = if self.kind == DragKind::TransitionIn { tr.at } else { tr.at + tr.dur };
        let ex = self.layout.x_of(e) as f64 + (x - self.origin.0);
        if let Some(t) = snap_to(&self.layout, &snap_targets(st, &[], true), ex) {
            self.delta = t - e;
            self.guide = Some(t);
        }
    }
}

// ---- STRIAINFOREELSTRIP (LEDGER SR747): the editor's message row — a band of its own between the preview and the ruler (named tail block) ----
// `Layout::of` has no labels input (the labels are the painter's `Text` hook and the face's), so the row is a builder the face
// calls once on the layout it paints: [`Layout::with_message`] takes [`MESSAGE_H`] px from the foot of the preview band. The ruler,
// the tracks and every hit stay where they were (a click on the row is `Hit::None`, as anything above `ruler_y`); `paint_in`'s
// BG fill already paints the row, so the painter is unchanged. Owed: NLE6-MESSAGE-KERNEL (the kernel Player paints Role::Tracks),
// STRIA-INFO-REEL-STRIP-CLICK (a click on the row shows the full summary when clipped).

/// STRIAINFOREELSTRIP (SR747): the message row's height (px); a preview band shorter than this gets no row.
pub const MESSAGE_H: u32 = 14;

impl Layout {
    /// STRIAINFOREELSTRIP (SR747): this layout with the message row when `on` and the preview band holds it: the band shrinks by
    /// [`MESSAGE_H`] and the row is `message_y..message_y + message_h` under it. Off, a band under [`MESSAGE_H`] (Role::Tracks has
    /// none) or a row already cut: unchanged.
    pub fn with_message(mut self, on: bool) -> Layout {
        if on && self.message_h == 0 && self.preview_h >= MESSAGE_H {
            self.preview_h -= MESSAGE_H;
            self.message_y = self.preview_h;
            self.message_h = MESSAGE_H;
        }
        self
    }
}

#[cfg(test)]
mod message_row_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    fn two_tracks() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("ROWA", 40);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        EditorState::new(tl)
    }

    /// STRIAINFOREELSTRIP (SR747) M3: the row comes out of the preview band only (ruler, tracks, page unchanged); off, on the
    /// tracks role and on a band under MESSAGE_H the layout is today's, field for field; Preview's row is at its foot; idempotent.
    #[test]
    fn message_row_is_taken_from_the_preview_band() {
        let st = two_tracks();
        let l = Layout::of(320, 160, &st);
        assert_eq!((l.preview_h, l.ruler_y, l.tracks_y, l.message_y, l.message_h), (64, 64, 80, 0, 0));
        let m = l.with_message(true);
        assert_eq!((m.preview_h, m.message_y, m.message_h), (50, 50, MESSAGE_H));
        assert_eq!((m.w, m.h, m.ruler_y, m.tracks_y, m.rows, m.zoom, m.t0), (l.w, l.h, l.ruler_y, l.tracks_y, l.rows, l.zoom, l.t0));
        assert_eq!(m.with_message(true), m, "idempotent");
        assert_eq!(l.with_message(false), l, "labels off: today's layout");
        let t = Layout::of_role(Role::Tracks, 320, 96, &st);
        assert_eq!(t.with_message(true), t, "the tracks role has no preview band");
        assert_eq!((t.preview_h, t.ruler_y, t.tracks_y, t.message_y, t.message_h), (0, 0, RULER_H, 0, 0));
        let small = Layout::of(320, 100, &st);
        assert_eq!(small.with_message(true), small, "a band under MESSAGE_H");
        let p = Layout::of_role(Role::Preview, 320, 90, &st).with_message(true);
        assert_eq!((p.preview_h, p.message_y, p.message_h, p.ruler_y), (76, 76, MESSAGE_H, 90 + RULER_H));
        std::println!("striainforeelstrip: layout whole+labels preview_h={} message={}+{} ruler_y={}", m.preview_h, m.message_y, m.message_h, m.ruler_y);
    }

    /// STRIAINFOREELSTRIP (SR747) M3: a click on the row is nothing; the painted row is the view's BG, the preview above it FIELD,
    /// and everything from the ruler down is byte-identical to the row-less paint.
    #[test]
    fn message_row_paints_bg_and_hits_nothing() {
        let st = two_tracks();
        let l = Layout::of(320, 160, &st);
        let m = l.with_message(true);
        assert_eq!(m.hit(&st.timeline, 10.0, 55.0), Hit::None);
        assert_eq!(m.hit(&st.timeline, 10.0, 70.0), l.hit(&st.timeline, 10.0, 70.0));
        assert_eq!(m.hit(&st.timeline, 10.0, 100.0), l.hit(&st.timeline, 10.0, 100.0));
        let (a, b) = (paint_in(&st, l, Order::Rgba, None, None), paint_in(&st, m, Order::Rgba, None, None));
        let at = |px: &[u8], x: usize, y: usize| [px[(y * 320 + x) * 4], px[(y * 320 + x) * 4 + 1], px[(y * 320 + x) * 4 + 2], px[(y * 320 + x) * 4 + 3]];
        assert_eq!(at(&b, 10, 49), FIELD);
        assert_eq!(at(&b, 10, 50), BG);
        assert_eq!(at(&b, 300, 63), BG);
        assert_eq!(at(&a, 10, 50), FIELD, "row-less: the preview reaches the ruler");
        let r = m.ruler_y as usize * 320 * 4;
        assert_eq!(&a[r..], &b[r..], "the ruler and the tracks are unchanged");
        assert_eq!(&a[..m.message_y as usize * 320 * 4], &b[..m.message_y as usize * 320 * 4]);
    }
}

// ---- NLE3ESLIPDRAG (LEDGER SR760): the slip modifier turns the body hit into a slip, the trim-handle hit into a slide (named tail block) ----

#[cfg(test)]
mod slipdrag_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// NLEFXA 0..20 at 0 and NLEFXA 20..30 at 20 (butted), a 40-tick source, the view band `Role::Tracks` 320x56.
    fn slipdrag_fixture() -> (Timeline, EditorState, Layout, f64, f64) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(a, 20, 30, 20)];
        let st = EditorState::new(tl.clone());
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        (tl, st, l, z, y)
    }

    /// NLE3ESLIPDRAG (SR760) M3: a slip press on the second clip's body dragged +3 ticks is `Timeline::slip(0, 1, 3)`, the
    /// twin of the editor's `slip 3` word (one commit); a slip never snaps (no guide); the preview (`Drag::shown`) is the
    /// slipped timeline while the committed one is unchanged. The same press without the modifier is the Move it was.
    #[test]
    fn slip_press_on_the_body_is_the_slip_word() {
        let (tl, mut st, l, z, y) = slipdrag_fixture();
        let x = l.x_of(25) as f64 + z / 2.0;
        let mut plain = st.clone();
        assert_eq!(Drag::begin_with(&mut plain, l, x, y, false, false, false).map(|d| d.kind), Some(DragKind::Move));
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, true).unwrap();
        assert_eq!((d.kind, d.track, d.idx, d.origin_tick), (DragKind::Slip, 0, 1, 25));
        d.update(&st, x + 3.0 * z, y);
        assert_eq!((d.delta, d.guide), (3, None));
        let want = tl.slip(0, 1, 3).unwrap();
        assert_eq!(d.shown(&st).map(|s| s.timeline), Some(want.clone()), "the preview slips");
        assert_eq!(st.timeline, tl, "nothing committed before the release");
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, want);
        let mut twin = EditorState::new(tl.clone());
        twin.select(0, 1).unwrap();
        assert_eq!(twin.verb("slip 3"), Some(Ok(())));
        assert_eq!(st.timeline, twin.timeline);
        assert_eq!(st.undo_depth(), 1);
    }

    /// NLE3ESLIPDRAG (SR760) M3: with the second clip selected, a slip press on its in handle dragged -5 ticks is
    /// `Timeline::slide(0, 1, -5)` (the butted first clip's out edge follows), the twin of `slide -5`; snapping is on and
    /// finds no target (the clip and its butted neighbour are excluded). Without the modifier the same press is TrimIn.
    #[test]
    fn slip_press_on_the_handle_is_the_slide_word() {
        let (tl, mut st, l, z, y) = slipdrag_fixture();
        st.select(0, 1).unwrap();
        let x = l.x_of(20) as f64 + 1.0;
        let mut plain = st.clone();
        assert_eq!(Drag::begin_with(&mut plain, l, x, y, false, false, false).map(|d| d.kind), Some(DragKind::TrimIn));
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, true).unwrap();
        assert_eq!((d.kind, d.idx, d.origin_tick, d.snap), (DragKind::Slide, 1, 20, true));
        d.update(&st, x - 5.0 * z, y);
        assert_eq!((d.delta, d.guide), (-5, None));
        assert_eq!(d.finish(&mut st), Ok(()));
        let want = tl.slide(0, 1, -5).unwrap();
        assert_eq!(st.timeline, want);
        assert_eq!(st.timeline.tracks[0].clips[0].end(), 15, "the neighbour follows");
        let mut twin = EditorState::new(tl.clone());
        twin.select(0, 1).unwrap();
        assert_eq!(twin.verb("slide -5"), Some(Ok(())));
        assert_eq!(st.timeline, twin.timeline);
    }

    /// NLE3ESLIPDRAG (SR760) M3: a slip past the source's end is refused by name (`OutOfSource`) and changes nothing; the
    /// preview of a refused slip is None (the committed state shows).
    #[test]
    fn slip_drag_past_the_source_is_refused() {
        let (tl, mut st, l, z, y) = slipdrag_fixture();
        let x = l.x_of(25) as f64 + z / 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, true, true).unwrap();
        d.update(&st, x + 11.0 * z, y);
        assert_eq!(d.delta, 11);
        assert!(d.shown(&st).is_none());
        assert_eq!(d.finish(&mut st), Err(EditError::OutOfSource));
        assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    }
}

// ---- STRIAOPACITYFACE (LEDGER SR898): the clip body painted at its opacity (named tail block) ----
// A clip below [`crate::OPAQUE`] paints its body blended from the row colour toward its reel colour by its percent (0 % is
// the row itself); an opaque clip paints its reel colour unchanged, so every golden stays byte-identical. Both faces (the
// host's `nle_face` and the kernel Player's view band) paint through `paint_in`, so both show it.

/// STRIAOPACITYFACE: `c` over `row` at `pct` percent; `c` itself at [`crate::OPAQUE`] or above.
pub fn opacity_colour(c: [u8; 4], row: [u8; 4], pct: u8) -> [u8; 4] {
    if pct >= crate::OPAQUE {
        return c;
    }
    let mix = |a: u8, b: u8| -> u8 { (b as i32 + ((a as i32 - b as i32) * pct as i32 * 2 + crate::OPAQUE as i32).div_euclid(2 * crate::OPAQUE as i32)) as u8 };
    [mix(c[0], row[0]), mix(c[1], row[1]), mix(c[2], row[2]), 255]
}

// ---- STRIAOPACITYMORE (LEDGER SR958): the clip label names its opacity (named tail block) ----
// A clip below [`crate::OPAQUE`] is labelled `<label> <pct>%`; an opaque clip's label is unchanged, so every labelled
// golden (all opaque) records the same strings. Both faces label through `paint_in`'s `Text` hook.

/// STRIAOPACITYMORE: `label` with ` <pct>%` appended below [`crate::OPAQUE`]; `label` itself at or above it.
pub fn opacity_label(label: alloc::string::String, pct: u8) -> alloc::string::String {
    if pct >= crate::OPAQUE {
        return label;
    }
    alloc::format!("{label} {pct}%")
}

// ---- STRIAOPACITYKEYSFACE (LEDGER SR9085): the selected clip's opacity curve and points (named tail block) ----
// On the PRIMARY selected clip with opacity points, one [`KEY_INK`] pixel per column between the trim handles at the
// height of [`crate::Clip::opacity_at`] there (100 % near the body's top, 0 % near its foot), and a 3 x 3 px [`KEY_INK`]
// square on each point the clip shows. An unkeyed clip paints NOTHING here, so every golden stays byte-identical. Amber
// squares on the curve, distinct from the placement points' white 3 x 7 px marks (SR9069 `XKEY`). Both faces paint it
// through `paint_in`.

/// STRIAOPACITYKEYSFACE: the opacity curve and points' ink (amber).
pub const KEY_INK: [u8; 4] = [0xff, 0xc8, 0x40, 255];

/// STRIAOPACITYKEYSFACE: the y of opacity `pct` on a clip row `y0..y1` (100 % at `y0 + 3`, 0 % at `y1 - 3`).
fn key_y(y0: i64, y1: i64, pct: u8) -> i64 {
    (y1 - 3) - (y1 - y0 - 6) * pct.min(crate::OPAQUE) as i64 / crate::OPAQUE as i64
}

/// STRIAOPACITYKEYSFACE: `clip`'s opacity curve and its points on row `y0..y1`; nothing when it has no points.
fn paint_opacity_keys(c: &mut Canvas, l: Layout, clip: &crate::Clip, y0: i64, y1: i64) {
    if clip.opacity_keys.is_empty() {
        return;
    }
    let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
    for x in (x0 + HANDLE_W).max(0)..(x1 - HANDLE_W).min(l.w as i64) {
        let y = key_y(y0, y1, clip.opacity_at(l.tick_at(x as f64)));
        c.rect(x, y, x + 1, y + 1, KEY_INK);
    }
    for (kt, pct) in clip.opacity_keys.iter() {
        let t = clip.key_at(kt); // STRIAOPACITYRATE (SR9175): the first tick that shows the point
        if clip.covers(t) {
            let (x, y) = (l.x_of(t), key_y(y0, y1, pct));
            c.rect(x - 1, y - 1, x + 2, y + 2, KEY_INK);
        }
    }
}

// ---- STRIATRACKHEIGHT (LEDGER SR9290): the face's row height ladder (named tail block) ----
// The row height is a [`Layout`] VALUE (`row_h`): `Layout::of` sets `ROW_H`, and every reader (`row_y`, `point`, `hit`,
// `crossing`, `transition_rect`, `begin_with`, the painter's row / selection / handles, the face's meters) takes it from the
// layout, so a click, a drag (its frozen layout) and the paint read the same height. The face keeps a step on this ladder
// (its view words `rows-` / `rows+` / `rows0`: no undo step, not the document) and applies it in its one geometry fn through
// [`Layout::with_rows`]; at `ROW_H` the layout is unchanged, so every golden stays byte-identical. The kernel Player's band
// keeps `Layout::of` (ROW_H). After the fold every `ROW_H` reader outside `Layout::of`, tests and the kernel reads `row_h`.

/// STRIATRACKHEIGHT: the row heights a face can show (px): small, default ([`ROW_H`]), large.
pub const ROW_LADDER: [u32; 3] = [24, ROW_H, 64];
/// STRIATRACKHEIGHT: the default step of [`ROW_LADDER`] (`ROW_H`).
pub const ROW_DEFAULT: usize = 1;

/// STRIATRACKHEIGHT: the ladder step after `word` from step `i`: `rows-` one down, `rows+` one up (clamped at the ends),
/// `rows0` the default; `None` for any other word.
pub fn row_step(i: usize, word: &str) -> Option<usize> {
    let top = ROW_LADDER.len() - 1;
    match word {
        "rows-" => Some(i.min(top).saturating_sub(1)),
        "rows+" => Some((i + 1).min(top)),
        "rows0" => Some(ROW_DEFAULT),
        _ => None,
    }
}

impl Layout {
    /// STRIATRACKHEIGHT: this layout with rows `row_h` px tall (at least 1). `Role::Whole` re-cuts its band with
    /// [`Layout::of`]'s own formula (the preview takes what the ruler and the rows leave); the `Tracks` and `Preview` bands
    /// do not depend on the rows. At the layout's own height it is unchanged.
    pub fn with_rows(mut self, role: Role, row_h: u32) -> Layout {
        let row_h = row_h.max(1);
        if row_h == self.row_h {
            return self;
        }
        self.row_h = row_h;
        if role == Role::Whole {
            let below = RULER_H + self.rows as u32 * row_h;
            self.preview_h = self.h.saturating_sub(below);
            self.ruler_y = self.preview_h;
            self.tracks_y = self.preview_h + RULER_H;
        }
        self
    }
}

#[cfg(test)]
mod striatrackheight_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    fn two_tracks() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("ROWS", 40);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        EditorState::new(tl)
    }

    /// At `ROW_H` `with_rows` is the identity for every role, and the paint is byte-identical.
    #[test]
    fn striatrackheight_default_is_identity() {
        let st = two_tracks();
        for (role, h) in [(Role::Whole, 160), (Role::Tracks, 96), (Role::Preview, 90)] {
            let l = Layout::of_role(role, 320, h, &st);
            assert_eq!(l.row_h, ROW_H);
            assert_eq!(l.with_rows(role, ROW_LADDER[ROW_DEFAULT]), l, "{role:?}");
        }
        let l = Layout::of(320, 160, &st);
        let m = l.with_rows(Role::Whole, ROW_H);
        assert_eq!(paint_in(&st, l, Order::Rgba, None, None), paint_in(&st, m, Order::Rgba, None, None));
        std::println!("striatrackheight: default row_h={} identity on all roles", ROW_H);
    }

    /// At 64 px the band, `row_y`, `point` / `hit` and the trim handle's hit all read the layout's height; the ladder clamps.
    #[test]
    fn striatrackheight_hit_reads_the_layout() {
        let mut st = two_tracks();
        let l = Layout::of(320, 160, &st);
        let t = l.with_rows(Role::Whole, 64);
        assert_eq!((t.row_h, t.preview_h, t.ruler_y, t.tracks_y), (64, 16, 16, 32));
        assert_eq!(l.preview_h - t.preview_h, 2 * (64 - ROW_H));
        assert_eq!(t.row_y(1), t.tracks_y as i64 + 64);
        let (x, y) = t.point(1, 5);
        assert_eq!(t.hit(&st.timeline, x, y), Hit::Clip(1, 0, 5));
        assert_eq!(t.hit(&st.timeline, x, t.row_y(1) as f64 + 60.0), Hit::Clip(1, 0, 5), "the tall row's foot is still row 1");
        let s = Layout::of_role(Role::Tracks, 320, 96, &st).with_rows(Role::Tracks, 24);
        assert_eq!((s.preview_h, s.ruler_y, s.tracks_y, s.row_h), (0, 0, RULER_H, 24));
        assert_eq!(s.hit(&st.timeline, x, RULER_H as f64 + 30.0), Hit::Clip(1, 0, 5), "24 px rows: y 30 under the ruler is row 1");
        st.select(0, 0).unwrap();
        let d = Drag::begin_with(&mut st, t, 1.0, t.row_y(0) as f64 + 60.0, false, false, false).expect("a drag");
        assert_eq!((d.kind, d.layout.row_h), (DragKind::TrimIn, 64));
        assert_eq!((row_step(0, "rows-"), row_step(0, "rows+"), row_step(2, "rows+"), row_step(2, "rows0"), row_step(1, "zoom+")), (Some(0), Some(1), Some(2), Some(ROW_DEFAULT), None));
        std::println!("striatrackheight: rows 64 -> preview_h={} tracks_y={} row_y(1)={}", t.preview_h, t.tracks_y, t.row_y(1));
    }
}

// ---- STRIATRACKHEIGHTMORE (LEDGER SR9308): the clip label's place reads the row (named tail block) ----
// The clip label's baseline was the one TOP-anchored fixed offset inside a row (`y0 + 15`); the body, the trim handles, the
// opacity curve and the face's meters inset from both edges, and the transition widget sits at the row's foot through
// [`Layout::transition_rect`]. On a short row (SR9290's 24 px step) the widget rises into the label, so the label's place is
// one fn of the layout: today's baseline, or NOTHING on a clip whose columns a widget of its row meets where the widget's top
// is above the label's foot. At 40 and 64 px the widget never reaches the foot, so every clip keeps `row_y + 15` and every
// golden is byte-identical; the kernel band (`Layout::of`, ROW_H) is unchanged.

/// STRIATRACKHEIGHTMORE: the clip label's baseline below the row's top (px; today's number).
pub const LABEL_BASELINE: i64 = 15;
/// STRIATRACKHEIGHTMORE: the label's room below its baseline (px): the face's 11 px sans descent and one px.
pub const LABEL_DESCENT: i64 = 4;

impl Layout {
    /// STRIATRACKHEIGHTMORE: the place of the label of a clip at columns `x0..x1` on row `row`, `(x, baseline, clip
    /// columns)`: `(x0 + 4, row_y + LABEL_BASELINE, (x0 + 1, x1 - 1))`, or `None` when the row's body cannot hold it.
    /// STRIATRACKHEIGHTFIT (SR9332): where transition widgets of the row ([`Layout::transition_rect`]) meet the label's
    /// columns with their top above the label's foot, the label takes the widest column run they leave (`free_run`) when
    /// it holds `fit` (the face's width of [`LABEL_FIT_PROBE`]) past the 3 px inset; `None` with no room or no measure.
    pub fn label_baseline(&self, tl: &Timeline, row: usize, x0: i64, x1: i64, fit: Option<f32>) -> Option<(f32, f32, (i32, i32))> {
        let b = self.row_y(row) + LABEL_BASELINE;
        let foot = b + LABEL_DESCENT;
        if foot > self.row_y(row) + self.track_height_of(row) as i64 - 2 { // STRIATRACKHEIGHTPERTRACK (SR9614): the row's own height (file tail)
            return None;
        }
        let (lo, hi) = (x0 + 1, x1 - 1);
        let mut blocks: Vec<(i64, i64)> = Vec::new();
        if let Some(tr) = tl.tracks.get(row).filter(|_| row < self.rows) {
            for t in &tr.transitions {
                let (wx0, wy0, wx1, _) = self.transition_rect(row, t);
                if wy0 < foot && wx0 < hi && wx1 > lo {
                    blocks.push((wx0, wx1));
                }
            }
        }
        if blocks.is_empty() {
            return Some((x0 as f32 + 4.0, b as f32, (lo as i32, hi as i32)));
        }
        let (rlo, rhi) = free_run(lo, hi, &mut blocks);
        let fit = fit?;
        if ((rhi - rlo - 3) as f32) < fit {
            return None;
        }
        Some(((rlo + 3) as f32, b as f32, (rlo as i32, rhi as i32)))
    }
}

#[cfg(test)]
mod striatrackheightmore_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// Every clip label call `paint_in` makes: `(text, baseline)`.
    struct Rec(Vec<(alloc::string::String, f32)>);
    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, _: f32, baseline: f32, _: (i32, i32)) {
            self.0.push((alloc::string::String::from(s), baseline));
        }
    }

    /// V1 A[13,23)@0 -> B[0,10)@10 with a dissolve of 4 on the cut at 10; V2 A[0,20)@0, no transition.
    fn fixture() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        EditorState::new(tl)
    }

    fn labels(st: &EditorState, l: Layout) -> Vec<(alloc::string::String, f32)> {
        let mut rec = Rec(Vec::new());
        paint_in(st, l, Order::Rgba, Some(&mut rec), None);
        rec.0.into_iter().filter(|(s, _)| s == "A" || s == "B").collect()
    }

    /// At the default row and at 64 px every clip's label sits at `row_y + 15`; the label calls at `Layout::of` and at
    /// `with_rows(Whole, ROW_H)` are the same.
    #[test]
    fn striatrackheightmore_default_label_unchanged() {
        let st = fixture();
        let l = Layout::of(320, 160, &st);
        for m in [l, l.with_rows(Role::Whole, 64)] {
            for (row, tr) in st.timeline.tracks.iter().enumerate() {
                for c in &tr.clips {
                    let want = (m.row_y(row) + LABEL_BASELINE) as f32;
                    assert_eq!(m.label_baseline(&st.timeline, row, m.x_of(c.at), m.x_of(c.end()), None), Some((m.x_of(c.at) as f32 + 4.0, want, ((m.x_of(c.at) + 1) as i32, (m.x_of(c.end()) - 1) as i32))), "row {row} at {} row_h {}", c.at, m.row_h);
                }
            }
        }
        let got = labels(&st, l);
        assert_eq!(got.len(), 3);
        assert_eq!(got, labels(&st, l.with_rows(Role::Whole, ROW_H)));
        std::println!("striatrackheightmore: default labels {got:?}");
    }

    /// At 24 px the widget (row_y + 12 .. + 22) rises into B's label, so B has none; A beside it and V2's A keep theirs.
    #[test]
    fn striatrackheightmore_small_rows_drop_the_label_under_the_widget() {
        let st = fixture();
        let s = Layout::of_role(Role::Tracks, 320, 96, &st).with_rows(Role::Tracks, 24);
        let v1 = &st.timeline.tracks[0].clips;
        let (a, b) = (&v1[0], &v1[1]);
        assert_eq!(s.label_baseline(&st.timeline, 0, s.x_of(b.at), s.x_of(b.end()), None), None, "B lies under the widget");
        assert_eq!(s.label_baseline(&st.timeline, 0, s.x_of(a.at), s.x_of(a.end()), None).map(|p| p.1), Some((s.row_y(0) + LABEL_BASELINE) as f32));
        let c = &st.timeline.tracks[1].clips[0];
        assert_eq!(s.label_baseline(&st.timeline, 1, s.x_of(c.at), s.x_of(c.end()), None).map(|p| p.1), Some((s.row_y(1) + LABEL_BASELINE) as f32));
        let got = labels(&st, s);
        assert_eq!(got.iter().filter(|(t, _)| t == "B").count(), 0, "no label call for B");
        assert_eq!(got.iter().filter(|(t, _)| t == "A").count(), 2);
        std::println!("striatrackheightmore: 24 px labels {got:?}");
    }
}

// ---- STRIATRACKHEIGHTFIT (LEDGER SR9332): a dropped label takes the columns the widget leaves (named tail block) ----
// SR9308 dropped the label of a clip a transition widget rises into on a short row. The painter elides nothing and the core
// measures no text: the one width measure is the face's (stria's `TextStyle::width`, behind the label hook's defaulted
// [`Text::width`]). [`Layout::label_baseline`] now places such a label in the widest column run the widgets leave inside its
// clip when that run holds three characters ([`LABEL_FIT_PROBE`]) at the face's measure; with no measure (the kernel's
// `ViewLabels`, the recorders) or no room the drop stays. With no widget in the way the place is today's, so at 40 and 64 px
// every golden is byte-identical.

/// STRIATRACKHEIGHTFIT: the three characters a free column run must hold for a label to move into it.
pub const LABEL_FIT_PROBE: &str = "000";

/// STRIATRACKHEIGHTFIT: the widest run of `lo..hi` the intervals `blocks` (`[b0, b1)`) leave free, the leftmost on a tie
/// (`(lo, lo)` when none is free).
fn free_run(lo: i64, hi: i64, blocks: &mut [(i64, i64)]) -> (i64, i64) {
    blocks.sort_unstable();
    let (mut best, mut at) = ((lo, lo), lo);
    for &(b0, b1) in blocks.iter() {
        let end = b0.min(hi);
        if end - at > best.1 - best.0 {
            best = (at, end);
        }
        at = at.max(b1);
    }
    if hi - at > best.1 - best.0 {
        best = (at, hi);
    }
    best
}

#[cfg(test)]
mod striatrackheightfit_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// Every clip label call `paint_in` makes, `(text, x, baseline, clip)`; measures `per` px a char (none at `None`).
    struct Rec(Vec<(alloc::string::String, f32, f32, (i32, i32))>, Option<f32>);
    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, x: f32, baseline: f32, clip: (i32, i32)) {
            self.0.push((alloc::string::String::from(s), x, baseline, clip));
        }
        fn width(&mut self, s: &str) -> Option<f32> {
            self.1.map(|per| per * s.chars().count() as f32)
        }
    }

    /// V1 A[13,23)@0 -> B[0,10)@10 with a dissolve of 4 on the cut at 10; V2 A[0,20)@0, no transition.
    fn fixture() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        EditorState::new(tl)
    }

    fn labels(st: &EditorState, l: Layout, per: Option<f32>) -> Vec<(alloc::string::String, f32, f32, (i32, i32))> {
        let mut rec = Rec(Vec::new(), per);
        paint_in(st, l, Order::Rgba, Some(&mut rec), None);
        rec.0.into_iter().filter(|(s, ..)| s == "A" || s == "B").collect()
    }

    /// At 40 and 64 px a measuring face and a face with no measure make the same label calls, each at today's place.
    #[test]
    fn striatrackheightfit_default_place_unchanged() {
        let st = fixture();
        let l = Layout::of(320, 160, &st);
        for m in [l, l.with_rows(Role::Whole, 64)] {
            for (row, tr) in st.timeline.tracks.iter().enumerate() {
                for c in &tr.clips {
                    let (x0, x1) = (m.x_of(c.at), m.x_of(c.end()));
                    let want = Some((x0 as f32 + 4.0, (m.row_y(row) + LABEL_BASELINE) as f32, ((x0 + 1) as i32, (x1 - 1) as i32)));
                    assert_eq!(m.label_baseline(&st.timeline, row, x0, x1, Some(18.0)), want, "row {row} at {} row_h {}", c.at, m.row_h);
                    assert_eq!(m.label_baseline(&st.timeline, row, x0, x1, None), want);
                }
            }
            let got = labels(&st, m, Some(6.0));
            assert_eq!(got.len(), 3);
            assert_eq!(got, labels(&st, m, None));
        }
    }

    /// At 24 px, zoom 8, the widget spans x 80..112 over B (x 80..160): B's label moves to x 115, clip (112, 159), at
    /// today's baseline; A beside it and V2's A keep today's place.
    #[test]
    fn striatrackheightfit_label_moves_right_of_widget() {
        let st = fixture();
        let s = Layout::of_role(Role::Tracks, 320, 96, &st).with_rows(Role::Tracks, 24);
        let (wx0, _, wx1, _) = s.transition_rect(0, &st.timeline.tracks[0].transitions[0]);
        assert_eq!((wx0, wx1), (80, 112));
        let v1 = &st.timeline.tracks[0].clips;
        let (a, b) = (&v1[0], &v1[1]);
        let by = (s.row_y(0) + LABEL_BASELINE) as f32;
        assert_eq!(s.label_baseline(&st.timeline, 0, s.x_of(b.at), s.x_of(b.end()), Some(18.0)), Some((115.0, by, (112, 159))));
        assert_eq!(s.label_baseline(&st.timeline, 0, s.x_of(a.at), s.x_of(a.end()), Some(18.0)), Some((4.0, by, (1, 79))));
        let got = labels(&st, s, Some(6.0));
        let bs: Vec<_> = got.iter().filter(|(t, ..)| t == "B").collect();
        assert_eq!(bs.len(), 1, "one label call for B");
        assert_eq!((bs[0].1, bs[0].2, bs[0].3), (115.0, by, (112, 159)));
        assert_eq!(got.iter().filter(|(t, ..)| t == "A").count(), 2);
        std::println!("striatrackheightfit: 24 px labels {got:?}");
    }

    /// With no measure (the kernel's hook) or a run too narrow for three characters, B keeps SR9308's drop.
    #[test]
    fn striatrackheightfit_no_measure_or_no_room_drops() {
        let st = fixture();
        let s = Layout::of_role(Role::Tracks, 320, 96, &st).with_rows(Role::Tracks, 24);
        let b = &st.timeline.tracks[0].clips[1];
        assert_eq!(s.label_baseline(&st.timeline, 0, s.x_of(b.at), s.x_of(b.end()), None), None);
        assert_eq!(s.label_baseline(&st.timeline, 0, s.x_of(b.at), s.x_of(b.end()), Some(300.0)), None);
        for per in [None, Some(100.0)] {
            let got = labels(&st, s, per);
            assert_eq!(got.iter().filter(|(t, ..)| t == "B").count(), 0, "no label call for B at {per:?}");
            assert_eq!(got.iter().filter(|(t, ..)| t == "A").count(), 2);
        }
        assert_eq!(free_run(0, 10, &mut [(2, 4), (6, 8)]), (0, 2));
        assert_eq!(free_run(0, 10, &mut [(0, 10)]), (0, 0));
    }
}

// ---- STRIATRACKHEIGHTSCROLL (LEDGER SR9356): the tracks band's first shown row (named tail block) ----
// When the rows at the chosen height (SR9290's ladder) no longer fit the band, the clipped rows had no way into view. The
// layout carries ONE first-row offset (`Layout.row0`): `row_y` subtracts it and `hit` adds it back, so the painter, the hit
// test, the drag (its frozen layout) and the face's meters read the same fn; rows above it are skipped by one-line guards
// (the painter's rows, frames and handles, `crossing`, `transition_at`, `paint_transitions`, the handle press). The face
// steps it with its view words `rows-up` / `rows-down` ([`row0_step`], refused by name at either end) and applies it in its
// one geometry fn through [`Layout::with_row0`]. `Layout::of` sets 0 and the kernel band never calls `with_row0`, so at the
// default every number is today's and every golden stays byte-identical.

impl Layout {
    /// STRIATRACKHEIGHTSCROLL: the largest first row: the rows past those that fit wholly in the track area (at least one
    /// shown); 0 when the band has no track area (`Role::Preview`) or every row fits.
    pub fn row0_max(&self) -> usize {
        if self.tracks_y >= self.h {
            return 0;
        }
        let fit = self.rows_fit_end(); // STRIATRACKHEIGHTPERTRACK (SR9614): the rows wholly fitting counted from the last, through `track_height_of` (file tail)
        self.rows.saturating_sub(fit)
    }
    /// STRIATRACKHEIGHTSCROLL: this layout showing row `row0` first, clamped to [`Layout::row0_max`] (unchanged at 0).
    pub fn with_row0(mut self, row0: usize) -> Layout {
        self.row0 = row0.min(self.row0_max());
        self
    }
}

/// STRIATRACKHEIGHTSCROLL: the first row after `word` on layout `l`: `rows-up` one up, `rows-down` one down, refused by
/// name at either end; `None` for any other word.
pub fn row0_step(l: &Layout, word: &str) -> Option<Result<usize, &'static str>> {
    match word {
        "rows-up" => Some(if l.row0 == 0 { Err("the first track row is at the top") } else { Ok(l.row0 - 1) }),
        "rows-down" => Some(if l.row0 >= l.row0_max() { Err("the last track row is in view") } else { Ok(l.row0 + 1) }),
        _ => None,
    }
}

#[cfg(test)]
mod striatrackheightscroll_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    fn two_tracks() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(crate::Kind::Video);
        tl.add_track(crate::Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 2)];
        EditorState::new(tl)
    }

    /// With the rows fitting, `with_row0` is the identity at 0 and clamps any request to 0; the paint is byte-identical.
    #[test]
    fn striatrackheightscroll_default_is_identity() {
        let st = two_tracks();
        for (role, h) in [(Role::Whole, 160), (Role::Tracks, 160), (Role::Preview, 90)] {
            for row_h in [ROW_H, 64] {
                let l = Layout::of_role(role, 320, h, &st).with_rows(role, row_h);
                assert_eq!(l.row0, 0);
                assert_eq!(l.row0_max(), 0, "{role:?} at {row_h}");
                assert_eq!(l.with_row0(0), l);
                assert_eq!(l.with_row0(9), l, "clamped");
                assert_eq!(paint_in(&st, l.with_row0(9), Order::Rgba, None, None), paint_in(&st, l, Order::Rgba, None, None));
            }
        }
        std::println!("striatrackheightscroll: fitting rows keep row0 0 on every role");
    }

    /// Tracks 320x56 at 64 px shows one row: the second is reached at offset 1 through `row_y` / `hit`, the ruler is
    /// untouched, the first row is not painted over it, and row 1's clip paints in the band.
    #[test]
    fn striatrackheightscroll_offset_moves_hit_and_paint() {
        let st = two_tracks();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st).with_rows(Role::Tracks, 64);
        assert_eq!(l.row0_max(), 1);
        let s = l.with_row0(1);
        assert_eq!((s.row0, s.row_y(1)), (1, RULER_H as i64));
        let (x, y) = s.point(1, 4);
        assert_eq!(s.hit(&st.timeline, x, y), Hit::Clip(1, 0, 4));
        assert_eq!(s.hit(&st.timeline, x, 4.0), Hit::Ruler(4));
        assert_eq!(s.crossing(&st.timeline, 0.0, 0.0, 320.0, 15.0), alloc::vec![]);
        let (a, b) = (paint_in(&st, l, Order::Rgba, None, None), paint_in(&st, s, Order::Rgba, None, None));
        let ruler = 320 * 4 * RULER_H as usize;
        assert_eq!(&a[..ruler], &b[..ruler], "the ruler is unchanged");
        let at = |px: &[u8], x: usize, y: usize| px[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4].to_vec();
        let (cx, cy) = (s.x_of(4) as usize, (s.row_y(1) + 20) as usize);
        assert_eq!(at(&b, cx, cy), Canvas::new(1, 1, Order::Rgba).put(opacity_colour(clip_colour(0, crate::Kind::Video), ROW[1], 100)).to_vec());
        assert_eq!(l.with_row0(5), s, "clamped to row0_max");
        std::println!("striatrackheightscroll: row0 1 -> row_y(1) = {}", s.row_y(1));
    }

    /// The step words move one row and refuse by name at either end; other words are not theirs.
    #[test]
    fn striatrackheightscroll_step_refuses_at_both_ends() {
        let st = two_tracks();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st).with_rows(Role::Tracks, 64);
        assert_eq!(row0_step(&l, "rows-up"), Some(Err("the first track row is at the top")));
        assert_eq!(row0_step(&l, "rows-down"), Some(Ok(1)));
        let s = l.with_row0(1);
        assert_eq!(row0_step(&s, "rows-down"), Some(Err("the last track row is in view")));
        assert_eq!(row0_step(&s, "rows-up"), Some(Ok(0)));
        assert_eq!(row0_step(&s, "rows+"), None);
    }
}

// ---- STRIATRACKSCROLLFOLLOW (LEDGER SR9382): the first row that shows a given row (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW. The face brings a moved primary selection's row into view: [`Layout::row0_showing`] is the
// nearest first row (to this layout's) that shows `row` wholly, clamped by the parent's `row0_max`. The number of wholly
// shown rows is read off `row0_max` (the one fit formula); with the rows fitting it returns `row0` (0): the identity.

impl Layout {
    /// STRIATRACKSCROLLFOLLOW: the first row nearest to `self.row0` that shows `row` wholly (`row0` when it is shown or every
    /// row fits), clamped to [`Layout::row0_max`].
    pub fn row0_showing(&self, row: usize) -> usize {
        let max = self.row0_max(); if let Some(r) = self.row0_showing_per_track(row, max) { return r; } // STRIATRACKHEIGHTPERTRACK (SR9614): mixed row heights walk the table (file tail)
        if max == 0 {
            return self.row0;
        }
        let fit = self.rows - max;
        let r = if row < self.row0 {
            row
        } else if row >= self.row0 + fit {
            row + 1 - fit
        } else {
            self.row0
        };
        r.min(max)
    }
}

#[cfg(test)]
mod striatrackscrollfollow_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    fn two_tracks() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(crate::Kind::Video);
        tl.add_track(crate::Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 2)];
        EditorState::new(tl)
    }

    /// With every row fitting, the first row that shows any row is 0 on every role.
    #[test]
    fn striatrackscrollfollow_fitting_rows_keep_zero() {
        let st = two_tracks();
        for (role, h) in [(Role::Whole, 160), (Role::Tracks, 160), (Role::Preview, 90)] {
            for row_h in [ROW_H, 64] {
                let l = Layout::of_role(role, 320, h, &st).with_rows(role, row_h);
                for row in 0..4 {
                    assert_eq!(l.row0_showing(row), 0, "{role:?} at {row_h}, row {row}");
                }
            }
        }
    }

    /// Tracks 320x56 at 64 px shows one row: the first row follows the asked row both ways, a shown row keeps it, and a
    /// row past the last clamps to `row0_max`.
    #[test]
    fn striatrackscrollfollow_offset_follows_row() {
        let st = two_tracks();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st).with_rows(Role::Tracks, 64);
        assert_eq!(l.row0_max(), 1);
        assert_eq!(l.row0_showing(0), 0);
        assert_eq!(l.row0_showing(1), 1);
        let s = l.with_row0(1);
        assert_eq!(s.row0_showing(0), 0);
        assert_eq!(s.row0_showing(1), 1);
        assert_eq!(s.row0_showing(9), 1, "clamped");
        std::println!("striatrackscrollfollow: one row shown -> row0_showing(1) = {}", l.row0_showing(1));
    }
}

// ---- STRIATRACKHEIGHTPERTRACK (LEDGER SR9614): one track's own row height (named tail block) ----
// NLE-TRACK-HEIGHT-PER-TRACK. The layout carries a fixed per-row table (`Layout.row_hs`, a copied value like the rest of
// the layout, so a drag's frozen layout reads it too): 0 means the row takes the layout's `row_h` (the face's ladder), any
// other number is that row's own height. ONE fn reads it, [`Layout::track_height_of`]; `row_y` sums it ([`Layout::rows_span`]),
// `hit` inverts it ([`Layout::row_under`]), and the painter's rows / frames / handles, `crossing`, `point`, `transition_rect`,
// the handle press, `label_baseline`, `row0_max` ([`Layout::rows_fit_end`]), `row0_showing` and the face's meters and shown
// rows ([`Layout::rows_shown`]) read it. With the table empty every helper takes today's formula, so every number, layout
// and golden is unchanged; `Layout::of` sets it empty and the kernel band never fills it.

/// STRIATRACKHEIGHTPERTRACK: the rows a layout can give their own height: the EDL's channel cap (V1..V9 and A1..A9).
pub const ROW_TABLE: usize = 18;

impl Layout {
    /// STRIATRACKHEIGHTPERTRACK: THE height of track row `row` (px): its own from the table, else the layout's `row_h`.
    pub fn track_height_of(&self, row: usize) -> u32 {
        match self.row_hs.get(row) {
            Some(&h) if h != 0 => h as u32,
            _ => self.row_h,
        }
    }
    /// STRIATRACKHEIGHTPERTRACK: whether any row has its own height.
    fn per_track(&self) -> bool {
        self.row_hs.iter().any(|&h| h != 0)
    }
    /// STRIATRACKHEIGHTPERTRACK: the heights of rows `a..b` summed (px), negative when `b < a` (the rows `b..a`).
    pub fn rows_span(&self, a: usize, b: usize) -> i64 {
        if !self.per_track() {
            return (b as i64 - a as i64) * self.row_h as i64;
        }
        if b >= a {
            (a..b).map(|r| self.track_height_of(r) as i64).sum()
        } else {
            -(b..a).map(|r| self.track_height_of(r) as i64).sum::<i64>()
        }
    }
    /// STRIATRACKHEIGHTPERTRACK: the row `dy` px below the band's top (the first shown row's top): the inverse of `row_y`;
    /// `rows` (or more) past the last row.
    pub fn row_under(&self, dy: f64) -> usize {
        if !self.per_track() {
            return self.row0 + (dy / self.row_h as f64) as usize;
        }
        let (mut r, mut acc) = (self.row0, 0.0);
        while r < self.rows {
            let h = self.track_height_of(r) as f64;
            if dy < acc + h {
                return r;
            }
            acc += h;
            r += 1;
        }
        r
    }
    /// STRIATRACKHEIGHTPERTRACK: the rows wholly fitting the track area counted from the last row (at least 1). The caller
    /// has a track area (`tracks_y < h`).
    pub fn rows_fit_end(&self) -> usize {
        let avail = self.h.saturating_sub(self.tracks_y);
        if !self.per_track() {
            return (avail / self.row_h.max(1)).max(1) as usize;
        }
        let (mut n, mut acc) = (0usize, 0u32);
        for r in (0..self.rows).rev() {
            acc += self.track_height_of(r);
            if acc > avail {
                break;
            }
            n += 1;
        }
        n.max(1)
    }
    /// STRIATRACKHEIGHTPERTRACK: the rows wholly shown from the first shown row (at least 1 when a row is there).
    pub fn rows_shown(&self) -> usize {
        if !self.per_track() || self.tracks_y >= self.h {
            return self.rows - self.row0_max().min(self.rows);
        }
        let avail = self.h - self.tracks_y;
        let (mut n, mut acc) = (0usize, 0u32);
        for r in self.row0..self.rows {
            acc += self.track_height_of(r);
            if acc > avail {
                break;
            }
            n += 1;
        }
        n.max(1).min(self.rows.saturating_sub(self.row0))
    }
    /// STRIATRACKHEIGHTPERTRACK: `row0_showing` over mixed heights (the nearest first row to `row0` that shows `row`
    /// wholly, or `row` itself when it alone is taller than the area), clamped to `max`; `None` with the table empty.
    pub fn row0_showing_per_track(&self, row: usize, max: usize) -> Option<usize> {
        if !self.per_track() {
            return None;
        }
        if max == 0 {
            return Some(self.row0);
        }
        if row < self.row0 {
            return Some(row.min(max));
        }
        let avail = self.h.saturating_sub(self.tracks_y) as i64;
        let r = (self.row0..=row).find(|&r0| self.rows_span(r0, row + 1) <= avail).unwrap_or(row);
        Some(r.min(max))
    }
    /// STRIATRACKHEIGHTPERTRACK: this layout with rows `(row, px)` at their own heights (a row past [`ROW_TABLE`] is
    /// skipped; px 0 leaves the row at `row_h`). `Role::Whole` re-cuts its band with [`Layout::of`]'s formula over the summed
    /// heights; an empty list is the identity.
    pub fn with_track_heights(mut self, role: Role, hs: &[(usize, u32)]) -> Layout {
        if hs.is_empty() {
            return self;
        }
        for &(r, h) in hs {
            if let Some(slot) = self.row_hs.get_mut(r) {
                *slot = h.min(u16::MAX as u32) as u16;
            }
        }
        if role == Role::Whole {
            let below = RULER_H as i64 + self.rows_span(0, self.rows);
            self.preview_h = self.h.saturating_sub(below.max(0) as u32);
            self.ruler_y = self.preview_h;
            self.tracks_y = self.preview_h + RULER_H;
        }
        self
    }
}

#[cfg(test)]
mod striatrackheightpertrack_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    fn two_tracks() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(crate::Kind::Video);
        tl.add_track(crate::Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 2)];
        EditorState::new(tl)
    }

    /// With no row of its own height every layout, every reader and the paint are today's on every role.
    #[test]
    fn striatrackheightpertrack_empty_table_identity() {
        let st = two_tracks();
        for role in [Role::Whole, Role::Tracks, Role::Preview] {
            let l = Layout::of_role(role, 320, 160, &st);
            assert_eq!(l.row_hs, [0; ROW_TABLE]);
            assert_eq!(l.with_track_heights(role, &[]), l, "{role:?}");
            assert_eq!(l.with_track_heights(role, &[(0, 0)]), l, "{role:?} px 0");
            for row in 0..2 {
                assert_eq!(l.track_height_of(row), ROW_H);
                assert_eq!(l.row_y(row), l.tracks_y as i64 + row as i64 * ROW_H as i64);
            }
            assert_eq!(paint_in(&st, l.with_track_heights(role, &[(1, 0)]), Order::Rgba, None, None), paint_in(&st, l, Order::Rgba, None, None));
        }
        std::println!("striatrackheightpertrack: empty table identity on every role");
    }

    /// V1 at 64 px on the tracks band: row 1 starts 64 px down, the hit test, the click point, the marquee and the widget
    /// read the same rows; the unset row keeps the ladder's height.
    #[test]
    fn striatrackheightpertrack_readers_agree() {
        let st = two_tracks();
        let l = Layout::of_role(Role::Tracks, 320, 160, &st).with_track_heights(Role::Tracks, &[(0, 64)]);
        assert_eq!((l.track_height_of(0), l.track_height_of(1)), (64, ROW_H));
        assert_eq!((l.row_y(0), l.row_y(1)), (RULER_H as i64, RULER_H as i64 + 64));
        let y1 = RULER_H as f64 + 64.0;
        assert_eq!(l.hit(&st.timeline, l.point(0, 1).0, y1 - 1.0), Hit::Clip(0, 0, 1));
        assert_eq!(l.hit(&st.timeline, l.point(1, 3).0, y1), Hit::Clip(1, 0, 3));
        assert_eq!(l.point(1, 3).1, y1 + ROW_H as f64 / 2.0);
        assert_eq!(l.crossing(&st.timeline, 0.0, y1 - 10.0, 320.0, y1 - 5.0), alloc::vec![(0, 0)]);
        let x = Transition { at: 2, kind: TransitionKind::Dissolve, dur: 2, from_black: false, to_black: false, ease: crate::Ease::Linear, want: None };
        assert_eq!(l.transition_rect(1, &x).3, RULER_H as i64 + 64 + ROW_H as i64 - 2);
        std::println!("striatrackheightpertrack: V1 at 64 -> row 1 at {}", l.row_y(1));
    }

    /// The whole band gives the taller row its room from the preview; a short area scrolls by the mixed heights.
    #[test]
    fn striatrackheightpertrack_whole_and_scroll() {
        let st = two_tracks();
        let w = Layout::of_role(Role::Whole, 320, 160, &st).with_track_heights(Role::Whole, &[(0, 64)]);
        assert_eq!((w.preview_h, w.ruler_y, w.tracks_y), (40, 40, 56));
        let t = Layout::of_role(Role::Tracks, 320, 96, &st);
        assert_eq!((t.row0_max(), t.rows_shown()), (0, 2), "both 40 px rows fit 80 px");
        let m = t.with_track_heights(Role::Tracks, &[(0, 64)]);
        assert_eq!((m.rows_fit_end(), m.row0_max(), m.rows_shown()), (1, 1, 1));
        assert_eq!((m.row0_showing(0), m.row0_showing(1)), (0, 1));
        let s = m.with_row0(1);
        assert_eq!((s.row_y(1), s.row_y(0)), (RULER_H as i64, RULER_H as i64 - 64));
        assert_eq!(s.hit(&st.timeline, s.point(1, 3).0, RULER_H as f64 + 1.0), Hit::Clip(1, 0, 3));
        std::println!("striatrackheightpertrack: whole preview_h {} and scroll row0_max {}", w.preview_h, m.row0_max());
    }
}
