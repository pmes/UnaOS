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
        Layout { w, h, preview_h, ruler_y: preview_h, tracks_y: preview_h + RULER_H, rows, zoom, t0, message_y: 0, message_h: 0 }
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
        self.tracks_y as i64 + row as i64 * ROW_H as i64
    }
    /// The centre of tick `t` on track row `row` (what a click on that clip sends).
    pub fn point(&self, row: usize, t: i64) -> (f64, f64) {
        (self.x_of(t) as f64 + self.zoom as f64 / 2.0, self.row_y(row) as f64 + ROW_H as f64 / 2.0)
    }
    pub fn hit(&self, tl: &Timeline, x: f64, y: f64) -> Hit {
        if x < 0.0 || y < 0.0 || x >= self.w as f64 || y >= self.h as f64 || y < self.ruler_y as f64 {
            return Hit::None;
        }
        let t = self.tick_at(x);
        if y < self.tracks_y as f64 {
            return Hit::Ruler(t);
        }
        let row = ((y - self.tracks_y as f64) / ROW_H as f64) as usize;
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
        for (row, tr) in tl.tracks.iter().enumerate().take(self.rows) {
            let (r0, r1) = (self.row_y(row) as f64, (self.row_y(row) + ROW_H as i64) as f64);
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
    for (row, track) in tl.tracks.iter().enumerate() {
        let y0 = l.row_y(row);
        let y1 = y0 + ROW_H as i64;
        c.rect(0, y0, w as i64, y1, ROW[row % 2]);
        for clip in &track.clips {
            let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
            if x1 <= 0 || x0 >= w as i64 {
                continue;
            }
            c.rect(x0 + 1, y0 + 2, x1 - 1, y1 - 2, opacity_colour(clip_colour(clip.src.0, track.kind), ROW[row % 2], clip.opacity_at(st.playhead))); // STRIAOPACITYKEYSFACE (SR9085): a keyed clip's shade is its curve at the playhead; STRIAOPACITYFACE (SR898): the body at its opacity (file tail)
            if let (Some(text), Some(src)) = (labels.as_mut(), tl.source(clip.src)) {
                let label = if src.size_policy == crate::SizePolicy::Letterbox { src.reel.clone() } else { alloc::format!("{} {}", src.reel, src.size_policy.name()) }; // NLESIZEPOLICYUI (SR402): the reel's policy as a token
                text.text(&mut c, &opacity_label(label, clip.opacity_at(st.playhead)), x0 as f32 + 4.0, y0 as f32 + 15.0, ((x0 + 1) as i32, (x1 - 1) as i32)); // STRIAOPACITYKEYSFACE (SR9085): a keyed clip's label reads its curve at the playhead; STRIAOPACITYMORE (SR958): the label names a non-opaque clip's percent (file tail)
            }
        }
    }
    // The selection (NLE2c: every clip of the set outlined), and the primary's two trim handles.
    for &(row, i) in &st.set {
        if let Some(clip) = tl.tracks.get(row).and_then(|tr| tr.clips.get(i)) {
            c.frame(l.x_of(clip.at), l.row_y(row), l.x_of(clip.end()), l.row_y(row) + ROW_H as i64, SELECT); paint_opacity_keys(&mut c, l, clip, l.row_y(row), l.row_y(row) + ROW_H as i64); // STRIAOPACITYDRAGPT (SR9113): every selected keyed clip's curve (file tail)
        }
    }
    if let (Some((row, _)), Some(clip)) = (st.selection, st.selected()) {
        let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
        let (y0, y1) = (l.row_y(row), l.row_y(row) + ROW_H as i64);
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
        let y1 = self.row_y(row) + ROW_H as i64 - 2;
        (x0, y1 - TRANS_H, x1, y1)
    }
    /// The transition whose widget is under `(x, y)`: `(track, index)` (the last drawn wins).
    pub fn transition_at(&self, tl: &Timeline, x: f64, y: f64) -> Option<(usize, usize)> {
        let mut hit = None;
        for (row, tr) in tl.tracks.iter().enumerate().take(self.rows) {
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
    for (row, tr) in st.timeline.tracks.iter().enumerate().take(l.rows) {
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
    OpacityKey, // STRIAOPACITYDRAGPT (SR9113): a point (or the curve) of the selected video clip's opacity keys (Drag::begin_opacity_key, file tail)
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
            if y >= y0 && y < y0 + ROW_H as f64 {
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
            DragKind::OpacityKey => true, _ => self.delta != 0 || self.to_track != self.track, // STRIAOPACITYDRAGPT (SR9113): a point press always moves it or is the same-keys no-op (file tail)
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
            DragKind::Scrub => return Ok(()), DragKind::TransitionIn | DragKind::TransitionOut => return self.finish_transition(st), DragKind::OpacityKey => return self.finish_opacity_key(st), // STRIAOPACITYDRAGPT (SR9113): the opacity points' ONE commit (file tail)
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
            DragKind::Marquee | DragKind::Slip | DragKind::OpacityKey => return, DragKind::TransitionIn | DragKind::TransitionOut => return self.snap_transition(st, x),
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
        let dur = self.transition_dur(&x); // STRIADRAGNOTETC (SR9190): the landing lifted into one fn the note reads too (file tail)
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
        let t = clip.at + (kt - clip.src_in);
        if clip.covers(t) {
            let (x, y) = (l.x_of(t), key_y(y0, y1, pct));
            c.rect(x - 1, y - 1, x + 2, y + 2, KEY_INK);
        }
    }
}

// ---- STRIAOPACITYDRAGPT (LEDGER SR9113): drag an opacity point, a press on the curve adds one (named tail block) ----
// A press (the host face's, no Shift / Ctrl / Cmd; begun BEFORE `begin_with`, the `begin_transition_edge` shape, so the
// kernel Player, which calls only `begin_with`, never begins one) on the SELECTED video clip's painted opacity curve
// (SR9085's `paint_opacity_keys`) begins `DragKind::OpacityKey`: within [`KEY_GRAB`] px (in x and in y) of a point's square
// that point (the nearest in x), elsewhere within [`KEY_GRAB`] px of the curve (outside the two trim-handle zones) the curve
// at the pressed source tick ([`key_grab`]). The release is ONE `EditorState::set_selected_opacity_keys`: the point (or a
// new one) lands at the grabbed source tick + the raw tick delta (never snapped), clamped into the clip's source window and
// strictly between its neighbours, at the grabbed percent while the pointer's y is unchanged, else at the percent of the
// moved row ([`key_pct_at`], `key_y`'s inverse). So a click on the curve adds a point at the curve's own value (the picture
// unchanged) and a click on a point commits nothing. The preview is `Drag::shown` (no new paint).

/// STRIAOPACITYDRAGPT (SR9113): how near (px, in x and in y) a press must come to a point or the curve to grab it.
pub const KEY_GRAB: f64 = 3.0;

/// STRIAOPACITYDRAGPT (SR9113): `key_y`'s inverse: the percent of row `y` on a clip row `y0..y1` (clamped to the curve's
/// rows; rounded up, so `key_y(y0, y1, key_pct_at(y, y0, y1)) == y` on every curve row).
pub fn key_pct_at(y: i64, y0: i64, y1: i64) -> u8 {
    let (b, span) = (y1 - 3, y1 - y0 - 6);
    if span <= 0 {
        return crate::OPAQUE;
    }
    let d = (b - y).max(0).min(span);
    ((crate::OPAQUE as i64 * d + span - 1) / span).min(crate::OPAQUE as i64) as u8
}

/// STRIAOPACITYDRAGPT (SR9113): what a press at `(x, y)` grabs of `clip`'s opacity curve on row `row`: `(source tick, an
/// existing point)`; `None` for an unkeyed clip or a press off the points and the curve (or on the curve inside a
/// trim-handle zone).
pub fn key_grab(l: &Layout, row: usize, clip: &crate::Clip, x: f64, y: f64) -> Option<(i64, bool)> {
    if clip.opacity_keys.is_empty() {
        return None;
    }
    let (y0, y1) = (l.row_y(row), l.row_y(row) + ROW_H as i64);
    let mut best: Option<(f64, i64)> = None;
    for (kt, pct) in clip.opacity_keys.iter() {
        let t = clip.at + (kt - clip.src_in);
        if !clip.covers(t) {
            continue;
        }
        let dx = (l.x_of(t) as f64 - x).abs();
        if dx <= KEY_GRAB && (key_y(y0, y1, pct) as f64 - y).abs() <= KEY_GRAB && best.is_none_or(|(bd, _)| dx < bd) {
            best = Some((dx, kt));
        }
    }
    if let Some((_, kt)) = best {
        return Some((kt, true));
    }
    let (x0, x1, hw) = (l.x_of(clip.at) as f64, l.x_of(clip.end()) as f64, HANDLE_W as f64);
    if x < x0 + hw || x >= x1 - hw {
        return None;
    }
    let t = l.tick_at(x);
    if (key_y(y0, y1, clip.opacity_at(t)) as f64 - y).abs() > KEY_GRAB {
        return None;
    }
    let s = clip.key_tick(t);
    Some((s, clip.opacity_keys.iter().any(|(k, _)| k == s)))
}

impl Drag {
    /// STRIAOPACITYDRAGPT (SR9113): a press on the selected video clip's painted opacity curve: the opacity point drag (no
    /// snap); `None` anywhere else (see the block comment).
    pub fn begin_opacity_key(st: &EditorState, l: Layout, x: f64, y: f64) -> Option<Drag> {
        let (row, idx) = st.selection?;
        let clip = st.selected()?;
        if st.timeline.tracks.get(row)?.kind != Kind::Video {
            return None;
        }
        let y0 = l.row_y(row) as f64;
        if y < y0 || y >= y0 + ROW_H as f64 {
            return None;
        }
        key_grab(&l, row, &clip, x, y)?;
        Some(Drag {
            kind: DragKind::OpacityKey,
            track: row,
            idx,
            origin_tick: l.tick_at(x),
            layout: l,
            delta: 0,
            to_track: row,
            origin: (x, y),
            at: (x, y),
            snap: false,
            additive: false,
            guide: None,
        })
    }
    /// STRIAOPACITYDRAGPT (SR9113): the points the release commits and where the point lands: `(points, source tick,
    /// percent)` (read before the commit; the face's note names the point).
    pub fn opacity_key_landing(&self, st: &EditorState) -> Result<(crate::OpacityKeys, i64, u8), EditError> {
        let c = *st.timeline.tracks.get(self.track).and_then(|t| t.clips.get(self.idx)).ok_or(EditError::NoClip)?;
        let l = self.layout;
        let (s0, existing) = key_grab(&l, self.track, &c, self.origin.0, self.origin.1).ok_or(EditError::OpacityKey)?;
        let cur = c.opacity_keys.at(s0).unwrap_or(c.opacity);
        let dy = (self.at.1 - self.origin.1) as i64;
        let (y0, y1) = (l.row_y(self.track), l.row_y(self.track) + ROW_H as i64);
        let pct = if dy == 0 { cur } else { key_pct_at(key_y(y0, y1, cur) + dy, y0, y1) };
        let base = if existing { c.opacity_keys.without(s0).ok_or(EditError::OpacityKey)? } else { c.opacity_keys };
        let lo = base.iter().map(|p| p.0).filter(|&t| t < s0).max().map_or(c.src_in, |t| (t + 1).max(c.src_in));
        let hi = base.iter().map(|p| p.0).filter(|&t| t > s0).min().map_or(c.src_out - 1, |t| (t - 1).min(c.src_out - 1));
        let s1 = (s0 + self.delta).max(lo).min(hi);
        Ok((base.with(s1, pct).ok_or(EditError::OpacityKey)?, s1, pct))
    }
    /// STRIAOPACITYDRAGPT (SR9113): the opacity point drag's ONE commit: the clip `(track, idx)` selected, then
    /// `set_selected_opacity_keys` of [`Drag::opacity_key_landing`] (the same points commit nothing).
    fn finish_opacity_key(&self, st: &mut EditorState) -> Result<(), EditError> {
        if st.selection != Some((self.track, self.idx)) {
            st.select(self.track, self.idx)?;
        }
        let (keys, _, _) = self.opacity_key_landing(st)?;
        st.set_selected_opacity_keys(keys)
    }
}

#[cfg(test)]
mod striaopacitydragpt_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, OpacityKeys};

    /// One track of `kind`, `clips` on it (the first selected when `select`), the tracks band of a 320x56 canvas.
    fn st(kind: Kind, clips: &[Clip], select: bool) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = clips.to_vec();
        let mut st = EditorState::new(tl);
        if select {
            st.select(0, 0).unwrap();
        }
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// A 0..20 at 0 with points (4, 20 %) and (16, 80 %).
    fn ramp() -> Clip {
        let k = OpacityKeys::NONE.with(4, 20).unwrap().with(16, 80).unwrap();
        Clip::new(crate::SourceId(0), 0, 20, 0).with_opacity_keys(k)
    }

    /// The press point over timeline tick `t` of `clip`'s curve (row 0).
    fn on_curve(l: &Layout, clip: &Clip, t: i64) -> (f64, f64) {
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        (l.x_of(t) as f64 + 0.5, key_y(y0, y1, clip.opacity_at(t)) as f64 + 0.5)
    }

    /// M3: key_pct_at is key_y's inverse on every curve row; the top row 100, the foot 0, clamped outside.
    #[test]
    fn striaopacitydragpt_y_round_trip() {
        for (y0, y1) in [(16i64, 56i64), (0, 40), (100, 140)] {
            for y in (y0 + 3)..=(y1 - 3) {
                assert_eq!(key_y(y0, y1, key_pct_at(y, y0, y1)), y, "row {y} of {y0}..{y1}");
            }
            assert_eq!((key_pct_at(y0 + 3, y0, y1), key_pct_at(y1 - 3, y0, y1)), (crate::OPAQUE, 0));
            assert_eq!((key_pct_at(y0 - 9, y0, y1), key_pct_at(y1 + 9, y0, y1)), (crate::OPAQUE, 0));
        }
    }

    /// M3: a point dragged +2 ticks and 4 px up lands at source tick 6 at the row's percent, ONE undo step; dragged far
    /// right it stops one tick short of its neighbour; a click on the curve adds a point at the curve's value; a click on
    /// a point commits nothing; a full clip refuses the add by name; undo restores.
    #[test]
    fn striaopacitydragpt_point_and_curve() {
        let c = ramp();
        let (mut s, l) = st(Kind::Video, &[c], true);
        let tl0 = s.timeline.clone();
        let z = l.zoom as f64;
        let (x, y) = on_curve(&l, &c, 4);
        let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
        assert_eq!((d.kind, d.track, d.idx, d.snap), (DragKind::OpacityKey, 0, 0, false));
        d.update(&s, x + 2.0 * z, y - 4.0);
        assert_eq!(d.delta, 2);
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        let p = key_pct_at(key_y(y0, y1, 20) - 4, y0, y1);
        assert_eq!(p, 30);
        assert!(d.moved() && d.shown(&s).is_some(), "the preview");
        d.finish(&mut s).unwrap();
        let pts = |s: &EditorState| s.timeline.tracks[0].clips[0].opacity_keys.iter().collect::<Vec<_>>();
        assert_eq!((pts(&s), s.undo_depth()), (alloc::vec![(6, 30), (16, 80)], 1));
        s.undo();
        assert_eq!(s.timeline, tl0);
        let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
        d.update(&s, x + 20.0 * z, y);
        d.finish(&mut s).unwrap();
        assert_eq!(pts(&s), alloc::vec![(15, 20), (16, 80)], "clamped short of the neighbour");
        s.undo();
        let (cx, cy) = on_curve(&l, &c, 10);
        let mut d = Drag::begin_opacity_key(&s, l, cx, cy).unwrap();
        d.update(&s, cx, cy);
        assert!(d.moved(), "an unmoved curve press is still the add");
        d.finish(&mut s).unwrap();
        assert_eq!((pts(&s), s.undo_depth()), (alloc::vec![(4, 20), (10, 50), (16, 80)], 1));
        s.undo();
        let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
        d.update(&s, x, y);
        d.finish(&mut s).unwrap();
        assert_eq!((&s.timeline, s.undo_depth()), (&tl0, 0), "an unmoved point commits nothing");
        let full = (0..8).fold(OpacityKeys::NONE, |k, i| k.with(i * 2, 50).unwrap());
        let f = Clip::new(crate::SourceId(0), 0, 20, 0).with_opacity_keys(full);
        let (mut s, l) = st(Kind::Video, &[f], true);
        let tl1 = s.timeline.clone();
        let (fx, fy) = on_curve(&l, &f, 17);
        let mut d = Drag::begin_opacity_key(&s, l, fx, fy).unwrap();
        d.update(&s, fx, fy);
        assert_eq!(d.finish(&mut s), Err(EditError::OpacityKey));
        assert_eq!((&s.timeline, s.undo_depth()), (&tl1, 0));
        std::println!("striaopacitydragpt: point (4, 20) -> (6, {p}); clamp -> 15; curve click at 10 -> 50; full -> refused");
    }

    /// M3: no opacity point drag for an unselected clip, an audio track, an unkeyed clip, a press off the curve, or the
    /// curve inside a trim-handle zone; begin_with on the same off-curve spot is still the Move.
    #[test]
    fn striaopacitydragpt_no_grab() {
        let c = ramp();
        let (s, l) = st(Kind::Video, &[c], false);
        let (x, y) = on_curve(&l, &c, 10);
        assert!(Drag::begin_opacity_key(&s, l, x, y).is_none(), "unselected");
        let (s, l) = st(Kind::Audio, &[c], true);
        assert!(Drag::begin_opacity_key(&s, l, x, y).is_none(), "audio");
        let plain = Clip::new(crate::SourceId(0), 0, 20, 0);
        let (s, l) = st(Kind::Video, &[plain], true);
        assert!(Drag::begin_opacity_key(&s, l, x, y).is_none(), "unkeyed");
        let (mut s, l) = st(Kind::Video, &[c], true);
        assert!(Drag::begin_opacity_key(&s, l, x, y + 10.0).is_none(), "off the curve");
        let (_, hy) = on_curve(&l, &c, 19);
        assert!(Drag::begin_opacity_key(&s, l, l.x_of(20) as f64 - 2.0, hy).is_none(), "the out handle's zone");
        assert_eq!(Drag::begin_with(&mut s, l, x, y + 10.0, false, false, false).map(|d| d.kind), Some(DragKind::Move));
    }

    /// M3 (NLE-OPACITY-KEYS-SET): every selected keyed clip paints its points in `KEY_INK`, not the primary alone.
    #[test]
    fn striaopacitydragpt_set_paints_every_keyed_clip() {
        let a = ramp();
        let k = OpacityKeys::NONE.with(2, 50).unwrap();
        let b = Clip::new(crate::SourceId(0), 0, 10, 24).with_opacity_keys(k);
        let (mut s, l) = st(Kind::Video, &[a, b], true);
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        let at = |px: &[u8], x: i64, y: i64| {
            let i = ((y * l.w as i64 + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        let (bx, by) = (l.x_of(26), key_y(y0, y1, 50));
        let px = paint_in(&s, l, Order::Rgba, None, None);
        assert_eq!(at(&px, l.x_of(4), key_y(y0, y1, 20)), KEY_INK, "the primary");
        assert_ne!(at(&px, bx, by), KEY_INK, "unselected: no curve");
        s.select_add(0, 1).unwrap();
        let px = paint_in(&s, l, Order::Rgba, None, None);
        assert_eq!(at(&px, bx, by), KEY_INK, "the second selected clip");
        assert_eq!(at(&px, l.x_of(4), key_y(y0, y1, 20)), KEY_INK, "the first still");
    }
}

// ---- STRIAKOPACITYDRAG (LEDGER SR9139): the kernel Player's press order for the opacity point drag (named tail block) ----
// The kernel Player's `edit_press` (vplay.rs `edit_begin_opacity`) tries [`Drag::begin_opacity_key`] before `begin_with`
// with no modifiers, and its release is the generic `Drag::finish` and the EDL save; this module exercises that order here,
// where the host tests run (the kernel crate has none).

#[cfg(test)]
mod striakopacitydrag_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, OpacityKeys};

    /// One video track holding `c` (selected when `select`), the tracks band of a 320x56 canvas.
    fn st(c: Clip, select: bool) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![c];
        let mut st = EditorState::new(tl);
        if select {
            st.select(0, 0).unwrap();
        }
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// The Player's press (vplay.rs `edit_begin_opacity`): the opacity point first, else `begin_with`, no modifiers.
    fn player(s: &mut EditorState, l: Layout, x: f64, y: f64) -> Option<Drag> {
        Drag::begin_opacity_key(s, l, x, y).or_else(|| Drag::begin_with(s, l, x, y, false, false, false))
    }

    /// The press point over timeline tick `t` of `c`'s curve (row 0).
    fn on_curve(l: &Layout, c: &Clip, t: i64) -> (f64, f64) {
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        (l.x_of(t) as f64 + 0.5, key_y(y0, y1, c.opacity_at(t)) as f64 + 0.5)
    }

    /// M3: on the selected keyed clip's curve `begin_with` alone begins a move while the Player's order begins the opacity
    /// point drag; the point dragged +2 ticks and 4 px up commits through the generic release (ONE undo step) and the EDL
    /// save keeps it; with nothing selected the same press falls to `begin_with` (the clip selected, a move).
    #[test]
    fn striakopacitydrag_player_press() {
        let k = OpacityKeys::NONE.with(4, 20).unwrap().with(16, 80).unwrap();
        let c = Clip::new(crate::SourceId(0), 0, 20, 0).with_opacity_keys(k);
        let (mut s, l) = st(c, true);
        let (cx, cy) = on_curve(&l, &c, 10);
        let mut alone = s.clone();
        assert_eq!(Drag::begin_with(&mut alone, l, cx, cy, false, false, false).map(|d| d.kind), Some(DragKind::Move));
        assert_eq!(player(&mut s, l, cx, cy).map(|d| d.kind), Some(DragKind::OpacityKey));
        let z = l.zoom as f64;
        let (x, y) = on_curve(&l, &c, 4);
        let mut d = player(&mut s, l, x, y).unwrap();
        assert_eq!((d.kind, d.track, d.idx), (DragKind::OpacityKey, 0, 0));
        d.update(&s, x + 2.0 * z, y - 4.0);
        assert!(d.moved());
        let before = s.timeline.clone();
        d.finish(&mut s).unwrap();
        assert!(s.timeline != before);
        assert_eq!(s.undo_depth(), 1);
        let pts = |tl: &Timeline| tl.tracks[0].clips[0].opacity_keys.iter().collect::<Vec<_>>();
        assert_eq!(pts(&s.timeline), alloc::vec![(6, 30), (16, 80)]);
        let text = edl::write(&s.timeline, "NLEKEY").unwrap();
        let back = edl::parse(&text, 25).unwrap();
        assert_eq!(pts(&back), pts(&s.timeline), "the save keeps the moved point");
        let (mut u, l2) = st(c, false);
        let d = player(&mut u, l2, cx, cy).unwrap();
        assert_eq!((d.kind, u.selection), (DragKind::Move, Some((0, 0))));
    }
}

// ---- STRIAKOPACITYNOTE (LEDGER SR9157): the finished opacity point drag's note, one fn both faces call (named tail block) ----
// The host face wrote `opacity key: <pct> % at <tick>` after an opacity point drag's commit from the landing read before it
// and the selected clip read after it; the commit (`finish_opacity_key`) changes only the clip's opacity keys, so the clip at
// `(track, idx)` read BEFORE the commit has the same `at` / `src_in`. [`Drag::opacity_key_note`] is that note as ONE fn of
// the Drag and the pre-commit EditorState: the host's `release` and the kernel Player's `edit_drag_end` (`[nle] note`) call it.

impl Drag {
    /// STRIAKOPACITYNOTE (SR9157): the note an opacity point drag says after an Ok finish, read BEFORE the commit:
    /// `opacity key: <pct> % at <timeline tick>` of the point it lands; `None` for any other drag or a refused landing.
    pub fn opacity_key_note(&self, st: &EditorState, fmt: &dyn Fn(i64) -> alloc::string::String) -> Option<alloc::string::String> { // STRIADRAGNOTETC (SR9190): the tick through the face's formatter (file tail)
        if self.kind != DragKind::OpacityKey {
            return None;
        }
        let (_, s, p) = self.opacity_key_landing(st).ok()?;
        let c = st.timeline.tracks.get(self.track)?.clips.get(self.idx)?;
        Some(alloc::format!("opacity key: {p} % at {}", fmt(c.at + (s - c.src_in))))
    }
}

#[cfg(test)]
mod striakopacitynote_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, OpacityKeys};

    /// One video track holding `c` (selected), the tracks band of a 320x56 canvas.
    fn st(c: Clip) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![c];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// The press point over timeline tick `t` of `c`'s curve (row 0).
    fn on_curve(l: &Layout, c: &Clip, t: i64) -> (f64, f64) {
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        (l.x_of(t) as f64 + 0.5, key_y(y0, y1, c.opacity_at(t)) as f64 + 0.5)
    }

    /// M3: the note read before the commit names the landed point (percent, timeline tick); a click on a point names the
    /// point itself; a clip later on the timeline shifts the tick; a move drag says nothing.
    #[test]
    fn striakopacitynote_note() {
        let k = OpacityKeys::NONE.with(4, 20).unwrap().with(16, 80).unwrap();
        let c = Clip::new(crate::SourceId(0), 0, 20, 0).with_opacity_keys(k);
        let (mut s, l) = st(c);
        let z = l.zoom as f64;
        let (x, y) = on_curve(&l, &c, 4);
        let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
        assert_eq!(d.opacity_key_note(&s, &note_ticks).as_deref(), Some("opacity key: 20 % at 4"), "a click on a point");
        d.update(&s, x + 2.0 * z, y - 4.0);
        let note = d.opacity_key_note(&s, &note_ticks);
        assert_eq!(note.as_deref(), Some("opacity key: 30 % at 6"));
        d.finish(&mut s).unwrap();
        assert_eq!(s.timeline.tracks[0].clips[0].opacity_keys.iter().collect::<Vec<_>>(), alloc::vec![(6, 30), (16, 80)]);
        let c10 = Clip::new(crate::SourceId(0), 0, 20, 10).with_opacity_keys(k);
        let (s10, l10) = st(c10);
        let (x, y) = on_curve(&l10, &c10, 14);
        let d = Drag::begin_opacity_key(&s10, l10, x, y).unwrap();
        assert_eq!(d.opacity_key_note(&s10, &note_ticks).as_deref(), Some("opacity key: 20 % at 14"), "the clip's timeline place");
        let (mut m, lm) = st(c);
        let (bx, by) = on_curve(&lm, &c, 10);
        let mv = Drag::begin_with(&mut m, lm, bx, by - 6.0, false, false, false).unwrap();
        assert_ne!(mv.kind, DragKind::OpacityKey);
        assert_eq!(mv.opacity_key_note(&m, &note_ticks), None);
    }
}

// ---- STRIAKDRAGNOTES (LEDGER SR9170): the finished drag's note, one dispatch over every kind (named tail block) ----
// Every finished band drag that commits says what it did, in ONE fn of the Drag and the pre-commit EditorState both faces
// call (the host's `release` sets it as the face note after an Ok finish; the kernel Player's `edit_drag_end` prints it as
// `[nle] note <line>`): [`Drag::finish_note`]. A trim / move / slip / slide reads `<word>: <from> -> <to>` in ticks of the
// dragged edge or clip start (a slip: the source in point) before and at the landing the drag's own `finish` commits
// (`delta` as the drag snapped it, never re-derived); an opacity point drag is SR9157's `opacity_key_note`; a drag that
// changes nothing, a transition edge (owed NLE-DRAG-NOTES-TRANSITION), a marquee and a scrub say nothing.
// [`DragKind::word`] is the kind's word, lifted from the kernel Player's `drag_word`.

impl DragKind {
    /// STRIAKDRAGNOTES (SR9170): the kind's word (`trim-in`, `move`, ...): the drag notes' and the Player's `[nle] drag` word.
    pub fn word(self) -> &'static str {
        match self {
            DragKind::TrimIn => "trim-in",
            DragKind::TrimOut => "trim-out",
            DragKind::TransitionIn => "transition-in",
            DragKind::TransitionOut => "transition-out",
            DragKind::Move => "move",
            DragKind::Marquee => "marquee",
            DragKind::Scrub => "scrub",
            DragKind::Slip => "slip",
            DragKind::Slide => "slide",
            DragKind::OpacityKey => "opacity-key",
        }
    }
}

impl Drag {
    /// STRIAKDRAGNOTES (SR9170): the note a drag says after an Ok [`Drag::finish`], read BEFORE the commit from the clip at
    /// `(track, idx)`: `<word>: <from> -> <to>` for a trim (the dragged edge), a move / slide (the clip start) or a slip (the
    /// source in point); the opacity point drag's own note; `None` when the drag changes nothing, and for a transition edge,
    /// a marquee or a scrub.
    pub fn finish_note(&self, st: &EditorState, fmt: &dyn Fn(i64) -> alloc::string::String) -> Option<alloc::string::String> { // STRIADRAGNOTETC (SR9190): every tick through the face's formatter (file tail)
        let from = match self.kind {
            DragKind::OpacityKey => return self.opacity_key_note(st, fmt),
            DragKind::TransitionIn | DragKind::TransitionOut => return self.transition_note(st, fmt), DragKind::Marquee | DragKind::Scrub => return None, // STRIADRAGNOTETC (SR9190): a transition edge says its length change (file tail)
            DragKind::TrimIn | DragKind::TrimOut | DragKind::Move | DragKind::Slip | DragKind::Slide => {
                if !self.moved() {
                    return None;
                }
                let c = st.timeline.tracks.get(self.track)?.clips.get(self.idx)?;
                match self.kind {
                    DragKind::TrimOut => c.end(),
                    DragKind::Slip => c.src_in,
                    _ => c.at,
                }
            }
        };
        Some(alloc::format!("{}: {} -> {}", self.kind.word(), fmt(from), fmt(from + self.delta)))
    }
}

#[cfg(test)]
mod striakdragnotes_tests {
    extern crate std;
    use super::*;
    use crate::Clip;

    /// M3: on one video track holding src [5,15)@10 (selected), a body press is a move; the same drag as each kind with its
    /// delta names the edge / start / source in point before and at the landing; no delta says nothing; a scrub, a marquee
    /// and a transition edge say nothing; an opacity drag is `opacity_key_note`; the words are the Player's.
    #[test]
    fn striakdragnotes_finish_note() {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(crate::SourceId(0), 5, 15, 10)];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        let l = Layout::of(320, 160, &s);
        let mv = Drag::begin_with(&mut s, l, l.x_of(15) as f64 + 0.5, l.row_y(0) as f64 + ROW_H as f64 / 2.0, false, false, false).unwrap();
        assert_eq!((mv.kind, mv.track, mv.idx), (DragKind::Move, 0, 0));
        assert_eq!(mv.finish_note(&s, &note_ticks), None, "no delta: nothing changes");
        let as_kind = |kind, delta| Drag { kind, delta, ..mv };
        assert_eq!(as_kind(DragKind::Move, 3).finish_note(&s, &note_ticks).as_deref(), Some("move: 10 -> 13"));
        assert_eq!(as_kind(DragKind::TrimIn, 3).finish_note(&s, &note_ticks).as_deref(), Some("trim-in: 10 -> 13"));
        assert_eq!(as_kind(DragKind::TrimOut, -2).finish_note(&s, &note_ticks).as_deref(), Some("trim-out: 20 -> 18"));
        assert_eq!(as_kind(DragKind::Slip, 2).finish_note(&s, &note_ticks).as_deref(), Some("slip: 5 -> 7"));
        assert_eq!(as_kind(DragKind::Slide, -4).finish_note(&s, &note_ticks).as_deref(), Some("slide: 10 -> 6"));
        for k in [DragKind::TransitionIn, DragKind::TransitionOut, DragKind::Marquee, DragKind::Scrub] {
            assert_eq!(as_kind(k, 3).finish_note(&s, &note_ticks), None, "{}", k.word());
        }
        let op = as_kind(DragKind::OpacityKey, 0);
        assert_eq!(op.finish_note(&s, &note_ticks), op.opacity_key_note(&s, &note_ticks));
        let sc = Drag::begin_with(&mut s, l, l.x_of(15) as f64 + 0.5, l.ruler_y as f64 + 1.0, false, false, false).unwrap();
        assert_eq!(sc.kind, DragKind::Scrub);
        assert_eq!(Drag { delta: 3, ..sc }.finish_note(&s, &note_ticks), None, "a scrub commits nothing");
        let words: Vec<&str> = [DragKind::TrimIn, DragKind::Move, DragKind::Slip, DragKind::OpacityKey].iter().map(|k| k.word()).collect();
        assert_eq!(words, alloc::vec!["trim-in", "move", "slip", "opacity-key"]);
        let mut done = s.clone();
        as_kind(DragKind::Move, 3).finish(&mut done).unwrap();
        assert_eq!(done.timeline.tracks[0].clips[0].at, 13, "the note names the landing finish commits");
    }
}

// ---- STRIADRAGNOTETC (LEDGER SR9190): the transition edge drag's note and the note's tick formatter (named tail block) ----
// SR9170's `Drag::finish_note` said nothing for a transition edge drag (owed NLE-DRAG-NOTES-TRANSITION) and printed its ticks
// bare. It now takes ONE tick formatter (timeline_core holds no face state: the face passes the unit it shows; the kernel
// Player, and the host face until the `tc` unit of SR872 / SR908 / SR9018 folds, pass [`note_ticks`]), and a transition edge
// says `transition-in|out: <len> -> <len>` read before the commit. The landed length is ONE fn, [`Drag::transition_dur`],
// that `finish_transition` commits and the note names.

/// STRIADRAGNOTETC (SR9190): plain ticks, the drag note's formatter where no face time unit is set.
pub fn note_ticks(t: i64) -> alloc::string::String {
    alloc::format!("{t}")
}

impl Drag {
    /// STRIADRAGNOTETC (SR9190): the length a transition edge drag lands: the left edge `dur - delta`, the right `dur + delta`,
    /// at least 1 (what `finish_transition` hands `set_transition_dur`).
    fn transition_dur(&self, x: &Transition) -> i64 {
        (if self.kind == DragKind::TransitionIn { x.dur - self.delta } else { x.dur + self.delta }).max(1)
    }
    /// STRIADRAGNOTETC (SR9190): the transition `(track, idx)`'s note, read BEFORE the commit: `<word>: <len> -> <len>`;
    /// `None` when the length does not change or there is no such transition.
    fn transition_note(&self, st: &EditorState, fmt: &dyn Fn(i64) -> alloc::string::String) -> Option<alloc::string::String> {
        let x = st.timeline.tracks.get(self.track)?.transitions.get(self.idx)?;
        let to = self.transition_dur(x);
        if to == x.dur {
            return None;
        }
        Some(alloc::format!("{}: {} -> {}", self.kind.word(), fmt(x.dur), fmt(to)))
    }
}

#[cfg(test)]
mod striadragnotetc_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, OpacityKeys};

    /// M3: A[0,10)@0 and B[0,10)@10 on V1 with a 4-tick dissolve on the cut at 10: an edge drag of each side names the length
    /// before and at the landing `finish` commits; a landing on the same length says nothing; a trim and an opacity point read
    /// their ticks through the formatter (timecode here), plain under `note_ticks`.
    #[test]
    fn striadragnotetc_transition_and_unit_notes() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 20, 30, 10)];
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut s = EditorState::new(tl);
        s.select_transition(0, 0).unwrap();
        let l = Layout::of(320, 160, &s);
        let base = Drag {
            kind: DragKind::TransitionOut,
            track: 0,
            idx: 0,
            origin_tick: 14,
            layout: l,
            delta: 0,
            to_track: 0,
            origin: (0.0, 0.0),
            at: (0.0, 0.0),
            snap: false,
            additive: false,
            guide: None,
        };
        let tr = |kind, delta| Drag { kind, delta, ..base };
        assert_eq!(tr(DragKind::TransitionOut, 3).finish_note(&s, &note_ticks).as_deref(), Some("transition-out: 4 -> 7"));
        assert_eq!(tr(DragKind::TransitionIn, 3).finish_note(&s, &note_ticks).as_deref(), Some("transition-in: 4 -> 1"));
        assert_eq!(tr(DragKind::TransitionIn, -2).finish_note(&s, &note_ticks).as_deref(), Some("transition-in: 4 -> 6"));
        assert_eq!(tr(DragKind::TransitionOut, 0).finish_note(&s, &note_ticks), None, "the same length says nothing");
        let tc = |t: i64| edl::timecode(t, 25);
        assert_eq!(tr(DragKind::TransitionOut, 3).finish_note(&s, &tc).as_deref(), Some("transition-out: 00:00:00:04 -> 00:00:00:07"));
        let mut done = s.clone();
        tr(DragKind::TransitionOut, 3).finish(&mut done).unwrap();
        assert_eq!(done.timeline.tracks[0].transitions[0].dur, 7, "the note names the length finish commits");
        let mut one = s.clone();
        tr(DragKind::TransitionIn, 3).finish(&mut one).unwrap();
        assert_eq!(one.timeline.tracks[0].transitions[0].dur, 1);
        let mut t = Timeline::new(25);
        let b = t.add_source("B", 50);
        t.add_track(Kind::Video);
        t.tracks[0].clips = alloc::vec![Clip::new(b, 5, 15, 10)];
        let mut m = EditorState::new(t);
        m.select(0, 0).unwrap();
        let trim = Drag { kind: DragKind::TrimOut, delta: -2, ..base };
        assert_eq!(trim.finish_note(&m, &tc).as_deref(), Some("trim-out: 00:00:00:20 -> 00:00:00:18"));
        assert_eq!(trim.finish_note(&m, &note_ticks).as_deref(), Some("trim-out: 20 -> 18"));
        let k = OpacityKeys::NONE.with(4, 20).unwrap().with(16, 80).unwrap();
        let c = Clip::new(b, 0, 20, 0).with_opacity_keys(k);
        let mut ot = Timeline::new(25);
        ot.add_source("A", 50);
        ot.add_track(Kind::Video);
        ot.tracks[0].clips = alloc::vec![c];
        let mut os = EditorState::new(ot);
        os.select(0, 0).unwrap();
        let ol = Layout::of_role(Role::Tracks, 320, 56, &os);
        let (y0, y1) = (ol.row_y(0), ol.row_y(0) + ROW_H as i64);
        let (x, y) = (ol.x_of(4) as f64 + 0.5, key_y(y0, y1, c.opacity_at(4)) as f64 + 0.5);
        let d = Drag::begin_opacity_key(&os, ol, x, y).unwrap();
        assert_eq!(d.finish_note(&os, &tc).as_deref(), Some("opacity key: 20 % at 00:00:00:04"));
        assert_eq!(d.finish_note(&os, &note_ticks).as_deref(), Some("opacity key: 20 % at 4"));
        std::println!("striadragnotetc: transition-out: 4 -> 7; trim-out under timecode 00:00:00:20 -> 00:00:00:18");
    }
}
