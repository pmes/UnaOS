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
    Bin, // STRIAPROJECTBIN (SR885): the source bin (`paint_bin` / `bin_hit`, its own row geometry: no band of the track view)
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
            Role::Bin => { l.preview_h = 0; l.ruler_y = h + RULER_H; l.tracks_y = h + 2 * RULER_H; } // STRIAPROJECTBIN (SR885): no band of the track view on a bin Surface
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
            c.rect(x0 + 1, y0 + 2, x1 - 1, y1 - 2, clip_colour(clip.src.0, track.kind));
            if let (Some(text), Some(src)) = (labels.as_mut(), tl.source(clip.src)) {
                let label = if src.size_policy == crate::SizePolicy::Letterbox { src.reel.clone() } else { alloc::format!("{} {}", src.reel, src.size_policy.name()) }; // NLESIZEPOLICYUI (SR402): the reel's policy as a token
                text.text(&mut c, &label, x0 as f32 + 4.0, y0 as f32 + 15.0, ((x0 + 1) as i32, (x1 - 1) as i32));
            }
        }
    }
    // The selection (NLE2c: every clip of the set outlined), and the primary's two trim handles.
    for &(row, i) in &st.set {
        if let Some(clip) = tl.tracks.get(row).and_then(|tr| tr.clips.get(i)) {
            c.frame(l.x_of(clip.at), l.row_y(row), l.x_of(clip.end()), l.row_y(row) + ROW_H as i64, SELECT);
        }
    }
    if let (Some((row, _)), Some(clip)) = (st.selection, st.selected()) {
        let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
        let (y0, y1) = (l.row_y(row), l.row_y(row) + ROW_H as i64);
        c.frame(x0, y0, x1, y1, SELECT);
        c.rect(x0, y0 + 2, x0 + HANDLE_W, y1 - 2, HANDLE);
        c.rect(x1 - HANDLE_W, y0 + 2, x1, y1 - 2, HANDLE);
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

// ---- STRIAPROJECTBIN (LEDGER SR885): the source bin — rows, geometry, paint, hit, the insert word (named tail block) ----
// The editor's source bin, painted by THIS painter so the kernel face can show it later (NLE-BIN-KERNEL owed): one row per
// `Timeline::sources` entry (reel, duration as `edl::timecode`, the kind read from the tracks its clips sit on), each row
// [`BIN_ROW_H`] px from the top of its own Surface ([`Role::Bin`]). A click is NOT an edit of its own: [`bin_word`] names
// SR852's `insert <reel> 0 <duration>`, which the face sends through its one verb road (`EditorState::verb` ->
// `insert_reel` -> `Timeline::place` -> the ONE `commit`). Rows past the canvas are not shown (NLE-BIN-SCROLL owed).

/// One bin row's height (px).
pub const BIN_ROW_H: u32 = 18;
/// The row's left pad and the reel swatch's width (px).
pub const BIN_PAD: i64 = 4;
pub const BIN_SWATCH: i64 = 12;

/// What a source feeds, read from the tracks its clips sit on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinKind {
    Video,
    Audio,
    /// On a video and an audio track.
    Both,
    /// On no track.
    Unused,
}

impl BinKind {
    /// The bin's word: `V`, `A`, `AV`, `-`.
    pub fn name(self) -> &'static str {
        match self {
            BinKind::Video => "V",
            BinKind::Audio => "A",
            BinKind::Both => "AV",
            BinKind::Unused => "-",
        }
    }
}

/// One bin row: a source of the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinRow {
    pub src: crate::SourceId,
    pub reel: alloc::string::String,
    pub duration: i64,
    pub kind: BinKind,
}

impl BinRow {
    /// The row's swatch: the reel's clip colour (darker for an audio-only source), [`TICK`] grey when unused.
    pub fn swatch(&self) -> [u8; 4] {
        match self.kind {
            BinKind::Video | BinKind::Both => clip_colour(self.src.0, Kind::Video),
            BinKind::Audio => clip_colour(self.src.0, Kind::Audio),
            BinKind::Unused => TICK,
        }
    }
}

/// THE bin's rows, in `Timeline::sources` order (read by [`paint_bin`], [`bin_hit`]'s index, the witness's JSON).
pub fn bin_rows(tl: &Timeline) -> Vec<BinRow> {
    tl.sources
        .iter()
        .map(|s| {
            let on = |k: Kind| tl.tracks.iter().any(|t| t.kind == k && t.clips.iter().any(|c| c.src == s.id));
            let kind = match (on(Kind::Video), on(Kind::Audio)) {
                (true, true) => BinKind::Both,
                (true, false) => BinKind::Video,
                (false, true) => BinKind::Audio,
                (false, false) => BinKind::Unused,
            };
            BinRow { src: s.id, reel: s.reel.clone(), duration: s.duration, kind }
        })
        .collect()
}

/// The y of bin row `i`'s top.
pub fn bin_row_y(i: usize) -> i64 {
    i as i64 * BIN_ROW_H as i64
}

/// A point inside bin row `i` (what a click on that row sends).
pub fn bin_point(i: usize) -> (f64, f64) {
    (BIN_PAD as f64 + 1.0, bin_row_y(i) as f64 + BIN_ROW_H as f64 / 2.0)
}

/// The source row under `(x, y)` on a `w` x `h` bin canvas: `Some(index into tl.sources)`, `None` off the canvas or
/// under the last row.
pub fn bin_hit(tl: &Timeline, w: u32, h: u32, x: f64, y: f64, bv: Option<&BinView>, facts: Option<&dyn Fn(crate::SourceId) -> Option<alloc::string::String>>) -> Option<usize> { // STRIABINSORT (SR9214): the slot read through THE shown order (file tail)
    if x < 0.0 || y < 0.0 || x >= w as f64 || y >= h as f64 {
        return None;
    }
    let i = (y / BIN_ROW_H as f64) as usize;
    bin_shown_at(tl, h, bv, facts, i) // STRIABINSORT (SR9214): slot -> the shown row's source index; `None, None` is the document order (file tail)
}

/// The word a click on bin row `i` sends: SR852's `insert <reel> 0 <duration>` (the reel's whole range at the playhead).
pub fn bin_word(tl: &Timeline, i: usize) -> Option<alloc::string::String> {
    tl.sources.get(i).map(|s| alloc::format!("insert {} 0 {}", s.reel, s.duration))
}

/// Paint the bin on a `w` x `h` canvas in `order`: [`BG`], one [`ROW`]-striped row per source with its swatch and, through
/// `labels`, `"<reel>  <HH:MM:SS:FF>  <kind>"`.
pub fn paint_bin(tl: &Timeline, w: u32, h: u32, order: Order, mut labels: Option<&mut dyn Text>, facts: Option<&dyn Fn(crate::SourceId) -> Option<alloc::string::String>>, bv: Option<&BinView>) -> Vec<u8> { // STRIASEQBIN (SR9187): `facts` a row's reel facts after its kind (file tail); STRIABINSORT (SR9214): `bv` the sort / filter (file tail)
    let mut c = Canvas::new(w, h, order);
    c.rect(0, 0, w as i64, h as i64, BG);
    let fps = tl.fps().unwrap_or(25).max(1);
    let lx = BIN_PAD * 2 + BIN_SWATCH; let shown = bin_shown(tl, bv, facts); let top = bin_top(bv, shown.len(), h); if top > 0 { bin_header_paint(&mut c, w, bv, labels.as_mut().map(|t| &mut **t as &mut dyn Text), lx); } // STRIABINSORT (SR9214): THE shown order; the header only on a free slot (file tail)
    for (i, (_, r)) in shown.iter().enumerate() { // STRIABINSORT (SR9214): the shown rows (file tail)
        let y0 = bin_row_y(i + top); // STRIABINSORT (SR9214): under the header when it shows (file tail)
        if y0 >= h as i64 {
            break;
        }
        let y1 = y0 + BIN_ROW_H as i64;
        c.rect(0, y0, w as i64, y1, ROW[i % 2]);
        c.rect(BIN_PAD, y0 + 3, BIN_PAD + BIN_SWATCH, y1 - 3, r.swatch());
        if let Some(text) = labels.as_mut() {
            let s = alloc::format!("{}  {}  {}{}", r.reel, edl::timecode(r.duration, fps), r.kind.name(), bin_facts_text(facts, r.src)); // STRIASEQBIN (SR9187): the reel facts, when the lookup has them (file tail)
            text.text(&mut c, &s, lx as f32, y0 as f32 + 13.0, (lx as i32, w as i32));
        }
    }
    c.px
}

#[cfg(test)]
mod striaprojectbin_tests {
    use super::*;
    use crate::{Clip, SourceId, Timeline};

    /// A (on V1 and A1), B (V1 only), C (no track), D (A1 only) at 25 fps.
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_source("C", 25);
        let d = tl.add_source("D", 30);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(d, 0, 10, 10)];
        tl
    }

    fn px(c: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [c[i], c[i + 1], c[i + 2], c[i + 3]]
    }

    #[test]
    fn striaprojectbin_rows_kind_duration_and_word() {
        let tl = tl();
        let rows = bin_rows(&tl);
        let got: Vec<(&str, i64, &str)> = rows.iter().map(|r| (r.reel.as_str(), r.duration, r.kind.name())).collect();
        assert_eq!(got, alloc::vec![("A", 50, "AV"), ("B", 50, "V"), ("C", 25, "-"), ("D", 30, "A")]);
        assert_eq!(rows[3].src, SourceId(3));
        assert_eq!(edl::timecode(rows[0].duration, 25), "00:00:02:00");
        assert_eq!(bin_word(&tl, 1).as_deref(), Some("insert B 0 50"));
        assert_eq!(bin_word(&tl, 4), None);
        assert!(bin_rows(&Timeline::new(25)).is_empty());
    }

    #[test]
    fn striaprojectbin_hit_maps_rows_and_refuses_off_canvas() {
        let tl = tl();
        assert_eq!(bin_hit(&tl, 120, 100, 5.0, 0.0, None, None), Some(0));
        assert_eq!(bin_hit(&tl, 120, 100, 5.0, 18.0, None, None), Some(1));
        assert_eq!(bin_hit(&tl, 120, 100, 119.0, 71.9, None, None), Some(3));
        assert_eq!(bin_hit(&tl, 120, 100, 5.0, 72.0, None, None), None, "under the last row");
        assert_eq!(bin_hit(&tl, 120, 100, -1.0, 5.0, None, None), None);
        assert_eq!(bin_hit(&tl, 120, 100, 120.0, 5.0, None, None), None);
        assert_eq!(bin_hit(&tl, 120, 30, 5.0, 40.0, None, None), None, "past the canvas");
        for i in 0..4 {
            let (x, y) = bin_point(i);
            assert_eq!(bin_hit(&tl, 120, 100, x, y, None, None), Some(i));
        }
        let st = EditorState::new(tl.clone());
        let l = Layout::of_role(Role::Bin, 120, 100, &st);
        assert_eq!(l.preview_h, 0);
        assert_eq!(l.hit(&tl, 5.0, 20.0), Hit::None, "the track view finds nothing on a bin Surface");
    }

    #[test]
    fn striaprojectbin_paint_rows_and_swatches() {
        let tl = tl();
        let (w, h) = (120u32, 100u32);
        let c = paint_bin(&tl, w, h, Order::Rgba, None, None, None);
        assert_eq!(c.len(), (w * h * 4) as usize);
        let mid = |i: usize| bin_row_y(i) + BIN_ROW_H as i64 / 2;
        assert_eq!(px(&c, w, BIN_PAD + 1, mid(0)), clip_colour(0, Kind::Video));
        assert_eq!(px(&c, w, BIN_PAD + 1, mid(1)), clip_colour(1, Kind::Video));
        assert_eq!(px(&c, w, BIN_PAD + 1, mid(2)), TICK, "an unused source's swatch is grey");
        assert_eq!(px(&c, w, BIN_PAD + 1, mid(3)), clip_colour(3, Kind::Audio));
        assert_eq!(px(&c, w, 100, mid(0)), ROW[0]);
        assert_eq!(px(&c, w, 100, mid(1)), ROW[1]);
        assert_eq!(px(&c, w, 100, 90), BG, "under the rows");
        let b = paint_bin(&tl, w, h, Order::Bgra, None, None, None);
        let s = clip_colour(0, Kind::Video);
        assert_eq!(px(&b, w, BIN_PAD + 1, mid(0)), [s[2], s[1], s[0], s[3]]);
        let short = paint_bin(&tl, w, 20, Order::Rgba, None, None, None);
        assert_eq!(short.len(), (w * 20 * 4) as usize, "rows past the canvas are clipped");
    }
}

// ---- STRIASEQBIN (LEDGER SR9187): a bin row's reel facts through the painter's optional lookup (named tail block) ----
// The bin reads only the model, so what a face knows about a reel beyond `Timeline::sources` (an image sequence's range,
// size and rate; a document sequence that failed to open) reaches [`paint_bin`] through its `facts` lookup: the row's label
// gains `"  <facts>"`. `None`, or a lookup answering `None`, paints the same bytes as before.

/// The label tail for source `src`: `"  <facts>"` when the lookup names some, else empty.
pub fn bin_facts_text(facts: Option<&dyn Fn(crate::SourceId) -> Option<alloc::string::String>>, src: crate::SourceId) -> alloc::string::String {
    match facts.and_then(|f| f(src)) {
        Some(t) if !t.is_empty() => alloc::format!("  {t}"),
        _ => alloc::string::String::new(),
    }
}

#[cfg(test)]
mod striaseqbin_tests {
    use super::*;
    use crate::{Clip, SourceId, Timeline};

    /// Records every label the painter draws.
    struct Rec(Vec<alloc::string::String>);

    impl Text for Rec {
        fn text(&mut self, _c: &mut Canvas, s: &str, _x: f32, _baseline: f32, _clip: (i32, i32)) {
            self.0.push(alloc::string::String::from(s));
        }
    }

    /// A (a movie reel on V1) and SHOT (a sequence reel on no track) at 25 fps.
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("SHOT", 7);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl
    }

    type Facts<'a> = &'a dyn Fn(SourceId) -> Option<alloc::string::String>;

    fn facts(id: SourceId) -> Option<alloc::string::String> {
        (id == SourceId(1)).then(|| alloc::string::String::from("seq 7..=9 4x4 @12"))
    }

    fn none(_: SourceId) -> Option<alloc::string::String> {
        None
    }

    fn empty(_: SourceId) -> Option<alloc::string::String> {
        Some(alloc::string::String::new())
    }

    #[test]
    fn striaseqbin_facts_ride_the_label() {
        let tl = tl();
        let mut rec = Rec(Vec::new());
        paint_bin(&tl, 200, 60, Order::Rgba, Some(&mut rec as &mut dyn Text), Some(&facts as Facts), None);
        assert_eq!(rec.0, alloc::vec![alloc::string::String::from("A  00:00:02:00  V"), alloc::string::String::from("SHOT  00:00:00:07  -  seq 7..=9 4x4 @12")]);
        let mut plain = Rec(Vec::new());
        paint_bin(&tl, 200, 60, Order::Rgba, Some(&mut plain as &mut dyn Text), None, None);
        assert_eq!(plain.0[1], "SHOT  00:00:00:07  -", "no lookup: the row as before");
        assert_eq!(bin_facts_text(Some(&empty as Facts), SourceId(0)), "", "an empty answer adds nothing");
    }

    #[test]
    fn striaseqbin_no_facts_same_bytes() {
        let tl = tl();
        let want = paint_bin(&tl, 200, 60, Order::Rgba, None, None, None);
        assert_eq!(paint_bin(&tl, 200, 60, Order::Rgba, None, Some(&none as Facts), None), want);
        assert_eq!(paint_bin(&tl, 200, 60, Order::Rgba, None, Some(&facts as Facts), None), want, "facts ride the labels only");
    }
}

// ---- STRIABINSORT (LEDGER SR9214): the bin's sort and filter, THE shown-row order (named tail block) ----
// The bin can be ordered and narrowed without touching the document: a face holds a [`BinView`] (the sort and the filter
// text) and every reader of the bin's rows reads [`bin_shown`]: [`paint_bin`] paints its rows, [`bin_hit`] maps a slot to
// the shown row's index into `Timeline::sources`, the witness lists them. The default view (document order, no filter) is
// exactly [`bin_rows`] in order, so every golden stays byte-identical. When the view is not the default its header names
// it on slot 0, but only when the shown rows leave a free slot on the canvas: a sort never hides a row.

/// The bin's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BinSort {
    /// `Timeline::sources` order (the default).
    #[default]
    Doc,
    /// By reel name (byte order).
    Name,
    /// By duration, shortest first.
    Dur,
    /// By kind: V, A, AV, then unused.
    Kind,
}

impl BinSort {
    /// The words, in the cycle's order.
    pub const NAMES: [&'static str; 4] = ["doc", "name", "dur", "kind"];
    /// The order a word names.
    pub fn named(w: &str) -> Option<BinSort> {
        match w {
            "doc" => Some(BinSort::Doc),
            "name" => Some(BinSort::Name),
            "dur" => Some(BinSort::Dur),
            "kind" => Some(BinSort::Kind),
            _ => None,
        }
    }
    /// The order's word.
    pub fn name(self) -> &'static str {
        match self {
            BinSort::Doc => "doc",
            BinSort::Name => "name",
            BinSort::Dur => "dur",
            BinSort::Kind => "kind",
        }
    }
    /// The next order in the cycle doc -> name -> dur -> kind -> doc.
    pub fn next(self) -> BinSort {
        match self {
            BinSort::Doc => BinSort::Name,
            BinSort::Name => BinSort::Dur,
            BinSort::Dur => BinSort::Kind,
            BinSort::Kind => BinSort::Doc,
        }
    }
}

/// A face's view of its bin: the order and the filter text (empty: every row). Not part of the document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BinView {
    pub sort: BinSort,
    pub filter: alloc::string::String, pub desc: bool, // STRIABINSORTMORE (SR9240): the direction, descending when set (file tail)
}

impl BinView {
    /// Document order, no filter.
    pub fn is_default(&self) -> bool {
        self.sort == BinSort::Doc && self.filter.is_empty() && !self.desc // STRIABINSORTMORE (SR9240): ascending too (file tail)
    }
    /// The header's text: `sort: <order>` and / or `filter: <text>` (the parts not default, two spaces apart); `None`
    /// for the default view.
    pub fn header(&self) -> Option<alloc::string::String> {
        let mut parts: Vec<alloc::string::String> = Vec::new();
        if self.sort != BinSort::Doc || self.desc { // STRIABINSORTMORE (SR9240): a reversed document order is named too (file tail)
            parts.push(alloc::format!("sort: {}{}", self.sort.name(), if self.desc { " desc" } else { "" })); // STRIABINSORTMORE (SR9240): the direction (file tail)
        }
        if !self.filter.is_empty() {
            parts.push(alloc::format!("filter: {}", self.filter));
        }
        (!parts.is_empty()).then(|| parts.join("  "))
    }
}

/// The sort rank of a kind: V, A, AV, unused.
fn bin_kind_rank(k: BinKind) -> u8 {
    match k {
        BinKind::Video => 0,
        BinKind::Audio => 1,
        BinKind::Both => 2,
        BinKind::Unused => 3,
    }
}

/// THE bin's shown rows: [`bin_rows`] with each row's index into `Timeline::sources`, kept when the view's filter is empty
/// or the reel or the row's `facts` contains it (ASCII case-insensitive), then stably sorted by the view's order (ties
/// keep document order). `None` or the default view: every row in document order.
pub fn bin_shown(tl: &Timeline, bv: Option<&BinView>, facts: Option<&dyn Fn(crate::SourceId) -> Option<alloc::string::String>>) -> Vec<(usize, BinRow)> {
    let mut rows: Vec<(usize, BinRow)> = bin_rows(tl).into_iter().enumerate().collect();
    let Some(v) = bv else { return rows };
    let (field, needle) = bin_filter_field(v.filter.as_str()); // STRIABINSORTMORE (SR9240): a `reel:` / `kind:` field prefix (file tail)
    if !needle.is_empty() {
        let has = |s: &str| s.to_ascii_lowercase().contains(needle.as_str());
        rows.retain(|(_, r)| field.keeps(r, &has, facts)); // STRIABINSORTMORE (SR9240): the field's rows; no prefix is the reel or its facts (file tail)
    }
    match v.sort {
        BinSort::Doc => if v.desc { rows.reverse() }, // STRIABINSORTMORE (SR9240): the reversed document order (file tail)
        BinSort::Name => rows.sort_by(|a, b| bin_dir(v, a.1.reel.cmp(&b.1.reel))), // STRIABINSORTMORE (SR9240): stable both ways (file tail)
        BinSort::Dur => rows.sort_by(|a, b| bin_dir(v, a.1.duration.cmp(&b.1.duration))), // STRIABINSORTMORE (SR9240): stable both ways (file tail)
        BinSort::Kind => rows.sort_by(|a, b| bin_dir(v, bin_kind_rank(a.1.kind).cmp(&bin_kind_rank(b.1.kind)))), // STRIABINSORTMORE (SR9240): stable both ways (file tail)
    }
    rows
}

/// The slots the header takes on an `h` px bin showing `shown` rows: 1 when the view is not the default AND a free slot
/// is left under the rows, else 0 (a sort never hides a row).
pub fn bin_top(bv: Option<&BinView>, shown: usize, h: u32) -> usize {
    usize::from(bv.is_some_and(|v| !v.is_default()) && shown < (h / BIN_ROW_H) as usize)
}

/// Slot `i` of an `h` px bin under the view: the shown row's index into `Timeline::sources`; `None` on the header's slot
/// and under the last shown row.
pub fn bin_shown_at(tl: &Timeline, h: u32, bv: Option<&BinView>, facts: Option<&dyn Fn(crate::SourceId) -> Option<alloc::string::String>>, i: usize) -> Option<usize> {
    let shown = bin_shown(tl, bv, facts);
    let top = bin_top(bv, shown.len(), h);
    i.checked_sub(top).and_then(|k| shown.get(k)).map(|r| r.0)
}

/// The header label on slot 0 (through `labels`; nothing without labels or for the default view).
pub fn bin_header_paint(c: &mut Canvas, w: u32, bv: Option<&BinView>, labels: Option<&mut dyn Text>, lx: i64) {
    if let (Some(text), Some(s)) = (labels, bv.and_then(BinView::header)) {
        text.text(c, &s, lx as f32, 13.0, (lx as i32, w as i32));
    }
}

#[cfg(test)]
mod striabinsort_tests {
    use super::*;
    use crate::{Clip, SourceId, Timeline};

    /// Records every label the painter draws.
    struct Rec(Vec<alloc::string::String>);

    impl Text for Rec {
        fn text(&mut self, _c: &mut Canvas, s: &str, _x: f32, _baseline: f32, _clip: (i32, i32)) {
            self.0.push(alloc::string::String::from(s));
        }
    }

    /// C (50, on V1), a (10, on A1), B (30, on no track), SHOT (20, on V1) at 25 fps.
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let c = tl.add_source("C", 50);
        let a = tl.add_source("a", 10);
        tl.add_source("B", 30);
        let s = tl.add_source("SHOT", 20);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(c, 0, 10, 0), Clip::new(s, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl
    }

    type Facts<'a> = &'a dyn Fn(SourceId) -> Option<alloc::string::String>;

    fn facts(id: SourceId) -> Option<alloc::string::String> {
        (id == SourceId(2)).then(|| alloc::string::String::from("seq 1..=30 4x4 @25"))
    }

    fn view(sort: BinSort, filter: &str) -> BinView {
        BinView { sort, filter: alloc::string::String::from(filter), desc: false } // STRIABINSORTMORE (SR9240): ascending (file tail)
    }

    fn reels(rows: &[(usize, BinRow)]) -> Vec<&str> {
        rows.iter().map(|r| r.1.reel.as_str()).collect()
    }

    #[test]
    fn striabinsort_default_is_document_order() {
        let tl = tl();
        let doc: Vec<(usize, BinRow)> = bin_rows(&tl).into_iter().enumerate().collect();
        assert_eq!(bin_shown(&tl, None, None), doc);
        assert_eq!(bin_shown(&tl, Some(&BinView::default()), Some(&facts as Facts)), doc);
        assert!(BinView::default().is_default());
        assert_eq!(BinView::default().header(), None);
        assert_eq!(bin_top(Some(&BinView::default()), 0, 200), 0);
    }

    #[test]
    fn striabinsort_sort_orders_stably() {
        let tl = tl();
        let by = |s: BinSort| reels(&bin_shown(&tl, Some(&view(s, "")), None)).join(" ");
        assert_eq!(by(BinSort::Doc), "C a B SHOT");
        assert_eq!(by(BinSort::Name), "B C SHOT a", "byte order: capitals first");
        assert_eq!(by(BinSort::Dur), "a SHOT B C");
        assert_eq!(by(BinSort::Kind), "C SHOT a B", "V (C, SHOT in document order), A, unused");
        assert_eq!(BinSort::NAMES.map(|w| BinSort::named(w).unwrap().name()), BinSort::NAMES);
        assert_eq!(BinSort::Kind.next(), BinSort::Doc);
        assert_eq!(BinSort::named("size"), None);
    }

    #[test]
    fn striabinsort_filter_reel_or_facts() {
        let tl = tl();
        assert_eq!(reels(&bin_shown(&tl, Some(&view(BinSort::Doc, "sh")), None)), alloc::vec!["SHOT"], "case-insensitive reel");
        assert_eq!(reels(&bin_shown(&tl, Some(&view(BinSort::Doc, "SEQ")), Some(&facts as Facts))), alloc::vec!["B"], "the facts");
        assert!(bin_shown(&tl, Some(&view(BinSort::Doc, "SEQ")), None).is_empty(), "no lookup: reels only");
        let both = bin_shown(&tl, Some(&view(BinSort::Dur, "c")), None);
        assert_eq!(reels(&both), alloc::vec!["C"]);
        assert_eq!(both[0].0, 0, "the row keeps its source index");
        assert_eq!(view(BinSort::Dur, "c").header().as_deref(), Some("sort: dur  filter: c"));
        assert_eq!(view(BinSort::Doc, "c").header().as_deref(), Some("filter: c"));
    }

    #[test]
    fn striabinsort_hit_maps_shown_row_to_source() {
        let tl = tl();
        let dur = view(BinSort::Dur, "");
        // 4 rows on a 72 px (4-slot) canvas: no free slot, no header; slot 0 is `a` (source 1).
        assert_eq!(bin_top(Some(&dur), 4, 72), 0);
        assert_eq!(bin_hit(&tl, 120, 72, 5.0, 1.0, Some(&dur), None), Some(1));
        assert_eq!(bin_hit(&tl, 120, 72, 5.0, 55.0, Some(&dur), None), Some(0), "C is last by duration");
        // A 100 px canvas has a free slot: the header takes slot 0, rows follow.
        assert_eq!(bin_top(Some(&dur), 4, 100), 1);
        assert_eq!(bin_hit(&tl, 120, 100, 5.0, 1.0, Some(&dur), None), None, "the header slot");
        assert_eq!(bin_hit(&tl, 120, 100, 5.0, 19.0, Some(&dur), None), Some(1));
        let f = view(BinSort::Doc, "sh");
        assert_eq!(bin_hit(&tl, 120, 100, 5.0, 19.0, Some(&f), None), Some(3), "the one shown row is SHOT");
        assert_eq!(bin_hit(&tl, 120, 100, 5.0, 37.0, Some(&f), None), None, "under the shown rows");
        for i in 0..4 {
            let (x, y) = bin_point(i);
            assert_eq!(bin_hit(&tl, 120, 100, x, y, Some(&BinView::default()), None), Some(i), "the default view is the document order");
        }
    }

    #[test]
    fn striabinsort_paint_default_same_bytes_header_when_set() {
        let tl = tl();
        let want = paint_bin(&tl, 200, 100, Order::Rgba, None, None, None);
        assert_eq!(paint_bin(&tl, 200, 100, Order::Rgba, None, None, Some(&BinView::default())), want);
        let mut rec = Rec(Vec::new());
        paint_bin(&tl, 200, 100, Order::Rgba, Some(&mut rec as &mut dyn Text), None, Some(&view(BinSort::Dur, "")));
        assert_eq!(rec.0[0], "sort: dur", "a free slot: the header names the view");
        assert_eq!(rec.0[1], "a  00:00:00:10  A");
        assert_eq!(rec.0.len(), 5);
        let mut full = Rec(Vec::new());
        paint_bin(&tl, 200, 72, Order::Rgba, Some(&mut full as &mut dyn Text), None, Some(&view(BinSort::Dur, "")));
        assert_eq!(full.0.len(), 4, "every slot needed: no header, no row hidden");
        assert_eq!(full.0[3], "C  00:00:02:00  V");
        assert_ne!(paint_bin(&tl, 200, 100, Order::Rgba, None, None, Some(&view(BinSort::Dur, ""))), want, "the rows move");
    }
}

// ---- STRIABINSORTMORE (LEDGER SR9240): the bin's direction, field filter and header click (named tail block) ----
// SR9214's one shown order gains a direction ([`BinView::desc`]: every order's comparator reversed through [`bin_dir`], the
// sort still stable so ties keep document order; `doc` desc is the reversed document order), the order word takes `desc`
// and a repeat of the current order toggles it ([`BinView::sort_word`]; `doc` never toggles: it is the reset word), the
// filter text may name ONE field (`reel:<text>`, `kind:<text>`; bare text keeps the reel-or-facts meaning), and a click
// on the header's own slot ([`bin_header_hit`]; the header only takes a FREE slot) cycles the order on the face.

/// `o` in the view's direction: reversed when descending.
pub fn bin_dir(v: &BinView, o: core::cmp::Ordering) -> core::cmp::Ordering {
    if v.desc { o.reverse() } else { o }
}

impl BinView {
    /// The order word's rest (`<order> [desc]`, split on spaces or `:`) under this view: `Some((order, desc))`. Without
    /// `desc`, the current order repeated (not `doc`) toggles the direction; any other order, or `doc`, is ascending.
    /// `None` for an unknown order, a second word other than `desc`, or a third word.
    pub fn sort_word(&self, rest: &str) -> Option<(BinSort, bool)> {
        let mut w = rest.split(|c: char| c == ' ' || c == ':').filter(|s| !s.is_empty());
        let s = BinSort::named(w.next()?)?;
        let desc = match w.next() {
            None => s != BinSort::Doc && s == self.sort && !self.desc,
            Some("desc") => true,
            Some(_) => return None,
        };
        if w.next().is_some() {
            return None;
        }
        Some((s, desc))
    }
}

/// The field a bin filter text names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinField {
    /// No prefix: the reel or its facts (SR9214's meaning).
    Any,
    /// `reel:`: the reel name only.
    Reel,
    /// `kind:`: the kind's name (V / A / AV / -), so `kind:v` is every row with video and `kind:a` every row with audio.
    Kind,
}

impl BinField {
    /// Whether row `r` is kept, `has` the needle's case-insensitive substring test.
    pub fn keeps(self, r: &BinRow, has: &dyn Fn(&str) -> bool, facts: Option<&dyn Fn(crate::SourceId) -> Option<alloc::string::String>>) -> bool {
        match self {
            BinField::Any => has(r.reel.as_str()) || facts.and_then(|f| f(r.src)).is_some_and(|t| has(t.as_str())),
            BinField::Reel => has(r.reel.as_str()),
            BinField::Kind => has(r.kind.name()),
        }
    }
}

/// A filter text's field and its lowercased needle: a `reel:` / `kind:` prefix (ASCII case-insensitive) names the field
/// and the rest, trimmed, is the needle; any other text is [`BinField::Any`] with the whole text.
pub fn bin_filter_field(f: &str) -> (BinField, alloc::string::String) {
    let low = f.to_ascii_lowercase();
    for (p, field) in [("reel:", BinField::Reel), ("kind:", BinField::Kind)] {
        if let Some(n) = low.strip_prefix(p) {
            return (field, alloc::string::String::from(n.trim()));
        }
    }
    (BinField::Any, low)
}

/// Whether `(x, y)` on a `w` x `h` bin is the header's slot: the header shows (`top` > 0, [`bin_top`]) and the point is on
/// the canvas inside slot 0.
pub fn bin_header_hit(w: u32, h: u32, x: f64, y: f64, top: usize) -> bool {
    top > 0 && x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64 && y < BIN_ROW_H as f64
}

#[cfg(test)]
mod striabinsortmore_tests {
    use super::*;
    use crate::{Clip, SourceId, Timeline};

    /// Records every label the painter draws.
    struct Rec(Vec<alloc::string::String>);

    impl Text for Rec {
        fn text(&mut self, _c: &mut Canvas, s: &str, _x: f32, _baseline: f32, _clip: (i32, i32)) {
            self.0.push(alloc::string::String::from(s));
        }
    }

    /// C (50, on V1), a (10, on A1), B (30, on no track), SHOT (20, on V1) at 25 fps.
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let c = tl.add_source("C", 50);
        let a = tl.add_source("a", 10);
        tl.add_source("B", 30);
        let s = tl.add_source("SHOT", 20);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(c, 0, 10, 0), Clip::new(s, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl
    }

    type Facts<'a> = &'a dyn Fn(SourceId) -> Option<alloc::string::String>;

    fn facts(id: SourceId) -> Option<alloc::string::String> {
        (id == SourceId(2)).then(|| alloc::string::String::from("seq 1..=30 4x4 @25"))
    }

    fn view(sort: BinSort, filter: &str, desc: bool) -> BinView {
        BinView { sort, filter: alloc::string::String::from(filter), desc }
    }

    fn reels(tl: &Timeline, v: &BinView, f: Option<Facts>) -> alloc::string::String {
        bin_shown(tl, Some(v), f).iter().map(|r| r.1.reel.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn striabinsortmore_desc_reverses_stably() {
        let tl = tl();
        assert_eq!(reels(&tl, &view(BinSort::Doc, "", true), None), "SHOT B a C");
        assert_eq!(reels(&tl, &view(BinSort::Name, "", true), None), "a SHOT C B");
        assert_eq!(reels(&tl, &view(BinSort::Dur, "", true), None), "C B SHOT a");
        assert_eq!(reels(&tl, &view(BinSort::Kind, "", true), None), "B a C SHOT", "unused, A, then V with C, SHOT in document order");
        assert_eq!(reels(&tl, &view(BinSort::Dur, "", false), None), "a SHOT B C", "ascending is SR9214's order");
        let rows = bin_shown(&tl, Some(&view(BinSort::Dur, "", true)), None);
        assert_eq!(rows[0].0, 0, "the row keeps its source index");
    }

    #[test]
    fn striabinsortmore_sort_word_repeat_toggles() {
        let d = BinView::default();
        assert_eq!(d.sort_word("dur"), Some((BinSort::Dur, false)));
        let dur = view(BinSort::Dur, "", false);
        assert_eq!(dur.sort_word("dur"), Some((BinSort::Dur, true)), "a repeat reverses");
        assert_eq!(view(BinSort::Dur, "", true).sort_word("dur"), Some((BinSort::Dur, false)), "and back");
        assert_eq!(dur.sort_word("name"), Some((BinSort::Name, false)));
        assert_eq!(d.sort_word("dur desc"), Some((BinSort::Dur, true)));
        assert_eq!(d.sort_word("dur:desc"), Some((BinSort::Dur, true)), "the witness's token joins with ':'");
        assert_eq!(d.sort_word("doc"), Some((BinSort::Doc, false)), "doc never toggles");
        assert_eq!(view(BinSort::Doc, "", true).sort_word("doc"), Some((BinSort::Doc, false)), "doc resets");
        assert_eq!(d.sort_word("doc desc"), Some((BinSort::Doc, true)));
        assert_eq!(d.sort_word("dur up"), None);
        assert_eq!(d.sort_word("dur desc x"), None);
        assert_eq!(d.sort_word("size"), None);
    }

    #[test]
    fn striabinsortmore_field_filter_reel_kind() {
        let tl = tl();
        let f = Some(&facts as Facts);
        assert_eq!(reels(&tl, &view(BinSort::Doc, "reel:sh", false), f), "SHOT");
        assert_eq!(reels(&tl, &view(BinSort::Doc, "REEL:a", false), f), "a");
        assert_eq!(reels(&tl, &view(BinSort::Doc, "reel:seq", false), f), "", "reel: reads no facts");
        assert_eq!(reels(&tl, &view(BinSort::Doc, "seq", false), f), "B", "bare text keeps the reel or its facts");
        assert_eq!(reels(&tl, &view(BinSort::Doc, "kind:v", false), f), "C SHOT");
        assert_eq!(reels(&tl, &view(BinSort::Doc, "kind:a", false), f), "a");
        assert_eq!(reels(&tl, &view(BinSort::Doc, "kind:-", false), f), "B");
        assert_eq!(reels(&tl, &view(BinSort::Doc, "kind:av", false), f), "");
        assert_eq!(reels(&tl, &view(BinSort::Doc, "reel:", false), f), "C a B SHOT", "an empty needle keeps every row");
        assert_eq!(bin_filter_field("Kind: V "), (BinField::Kind, alloc::string::String::from("v")));
        assert_eq!(bin_filter_field("Shot"), (BinField::Any, alloc::string::String::from("shot")));
    }

    #[test]
    fn striabinsortmore_header_names_direction_and_field() {
        assert_eq!(view(BinSort::Name, "reel:b", true).header().as_deref(), Some("sort: name desc  filter: reel:b"));
        assert_eq!(view(BinSort::Doc, "", true).header().as_deref(), Some("sort: doc desc"));
        assert!(!view(BinSort::Doc, "", true).is_default());
        assert_eq!(view(BinSort::Dur, "", false).header().as_deref(), Some("sort: dur"));
        assert!(view(BinSort::Doc, "", false).is_default());
    }

    #[test]
    fn striabinsortmore_header_hit_only_on_its_slot() {
        assert!(bin_header_hit(120, 100, 5.0, 1.0, 1));
        assert!(!bin_header_hit(120, 100, 5.0, 1.0, 0), "no header shown");
        assert!(!bin_header_hit(120, 100, 5.0, BIN_ROW_H as f64 + 1.0, 1), "slot 1 is a row");
        assert!(!bin_header_hit(120, 100, -1.0, 1.0, 1));
        assert!(!bin_header_hit(120, 100, 120.0, 1.0, 1));
    }

    #[test]
    fn striabinsortmore_paint_default_unchanged() {
        let tl = tl();
        let want = paint_bin(&tl, 200, 100, Order::Rgba, None, None, None);
        assert_eq!(paint_bin(&tl, 200, 100, Order::Rgba, None, None, Some(&view(BinSort::Doc, "", false))), want);
        let mut rec = Rec(Vec::new());
        paint_bin(&tl, 200, 100, Order::Rgba, Some(&mut rec as &mut dyn Text), None, Some(&view(BinSort::Dur, "", true)));
        assert_eq!(rec.0[0], "sort: dur desc", "a free slot: the header names the direction");
        assert_eq!(rec.0[1], "C  00:00:02:00  V");
        assert_eq!(rec.0.len(), 5);
    }
}
