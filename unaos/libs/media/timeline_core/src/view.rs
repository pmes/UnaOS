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
    pub squeeze: u32, // STRIAZOOMFITTHREE (SR9040): ticks per `zoom` px, the editor state's (1: one tick per `zoom` px) (file tail)
    pub t0: i64,
    pub message_y: u32, // STRIAINFOREELSTRIP (SR747): the message row's top (0 with no row: [`Layout::with_message`])
    pub message_h: u32, // STRIAINFOREELSTRIP (SR747): the message row's height (0: no row)
    pub left: u32, // STRIATRACKSTHREE (SR9038): the header column's width (0: none; [`Layout::with_headers`])
    pub row0: usize, // STRIATRACKHEIGHTSCROLL (SR9356): the first track row the band shows (0: the top; [`Layout::with_row0`], file tail)
    pub row_h: u32, // STRIATRACKHEIGHT (SR9290): one track row's height (px): `ROW_H` from `Layout::of`, the face's ladder step through [`Layout::with_rows`] (file tail)
    pub through_marks: bool, // STRIATHROUGHMARK (SR9299): the through edits' marks painted ([`Layout::with_through_marks`]; false from [`Layout::of`])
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
        let zoom = st.zoom.max(1); let squeeze = st.squeeze.max(1); // STRIAZOOMFITTHREE (SR9040): the squeeze, ticks per `zoom` px (file tail)
        let per_page = (w as i64 * squeeze as i64 / zoom as i64).max(1); // STRIAZOOMFITTHREE (SR9040): the squeeze, ticks per `zoom` px (file tail)
        let t0 = st.playhead.max(0) / per_page * per_page;
        Layout { w, h, preview_h, ruler_y: preview_h, tracks_y: preview_h + RULER_H, rows, zoom, squeeze, t0, message_y: 0, message_h: 0, left: 0, row_h: ROW_H, through_marks: false, row0: 0 }
    }
    /// The x of tick `t`'s left edge.
    pub fn x_of(&self, t: i64) -> i64 {
        (self.left as i64 + (t - self.t0) * self.zoom as i64).div_euclid(self.squeeze.max(1) as i64) // STRIAZOOMFITTHREE (SR9040): the squeeze, ticks per `zoom` px (file tail)
    }
    /// The tick under x.
    pub fn tick_at(&self, x: f64) -> i64 {
        self.t0 + ((x - self.left as f64).max(0.0) as i64) * self.squeeze.max(1) as i64 / self.zoom as i64 // STRIAZOOMFITTHREE (SR9040): the squeeze, ticks per `zoom` px (file tail)
    }
    /// The y of track row `row`'s top.
    pub fn row_y(&self, row: usize) -> i64 {
        self.tracks_y as i64 + (row as i64 - self.row0 as i64) * self.row_h as i64 // STRIATRACKHEIGHTSCROLL (SR9356): rows above the first shown row sit above the band
    }
    /// The centre of tick `t` on track row `row` (what a click on that clip sends).
    pub fn point(&self, row: usize, t: i64) -> (f64, f64) {
        (self.x_of(t) as f64 + self.zoom as f64 / (2.0 * self.squeeze.max(1) as f64), self.row_y(row) as f64 + self.row_h as f64 / 2.0)
    }
    pub fn hit(&self, tl: &Timeline, x: f64, y: f64) -> Hit {
        if !self.on_canvas(x, y) || x < self.left as f64 { // STRIASCROLLFOLLOWHIT (SR9429): the one on-canvas test, shared with the transition and handle hits (file tail) (the header column's left guard kept)
            return Hit::None;
        }
        let t = self.tick_at(x);
        if y < self.tracks_y as f64 {
            return Hit::Ruler(t);
        }
        let row = self.row0 + ((y - self.tracks_y as f64) / self.row_h as f64) as usize; // STRIATRACKHEIGHTSCROLL (SR9356): the first shown row is under tracks_y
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
            let (r0, r1) = (self.row_y(row) as f64, (self.row_y(row) + self.row_h as i64) as f64);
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
        self.fill_rows(x0, x1, y0, y1, c); // STRIAPERFCANVASFILL (SR919): one row filled, then copied down (file tail)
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
    /// RESAMPLE-AREA (LEDGER SR1411): [`Canvas::blit_policy`] with an exact AREA average where the placed rect SHRINKS its
    /// source on both axes (yuv_core::scale's `box_rows`: no aliasing on a downscale); an upscale, a ratio of 1, a mixed
    /// stretch (one axis down, the other up) or anything `box_rows` refuses is `blit_policy` itself, byte for byte. The
    /// geometry is `fit.place` (the same rect as nearest); the box outside it is left as it was.
    pub fn blit_policy_area(&mut self, s: &Still, x0: u32, y0: u32, bw: u32, bh: u32, fit: crate::SizePolicy) {
        let (sw, sh) = (s.width as usize, s.height as usize);
        if sw == 0 || sh == 0 || bw == 0 || bh == 0 || s.rgba.len() < sw * sh * 4 {
            return;
        }
        let p = fit.place(sw, sh, bw as usize, bh as usize);
        let down = p.dst.w <= p.src.w && p.dst.h <= p.src.h && (p.dst.w, p.dst.h) != (p.src.w, p.src.h);
        if !down || !self.box_into(s, x0, y0, p) {
            self.blit_policy(s, x0, y0, bw, bh, fit);
        }
    }
    /// `s`'s `p.src` rect box-averaged into `p.dst` (offset `x0`, `y0`), clipped to the canvas; false (nothing written)
    /// when `box_rows` refuses.
    fn box_into(&mut self, s: &Still, x0: u32, y0: u32, p: crate::Place) -> bool {
        let (px, _) = s.rgba.as_chunks::<4>();
        let (dw, dh) = (p.dst.w, p.dst.h);
        let (mut h, mut acc, mut row) = (vec![0u32; (dw + 1) * 4], vec![0u64; 2 * dw * 4], vec![[0u8; 4]; dw]);
        let (cw, ch) = (self.w as usize, self.h as usize);
        let (ox, oy) = (x0 as usize + p.dst.x, y0 as usize + p.dst.y);
        let pen = Canvas { w: 0, h: 0, order: self.order, px: Vec::new() };
        let dst = &mut self.px;
        yuv_core::scale::box_rows(px, s.width as usize, p.src, dw, dh, &mut h, &mut acc, &mut row, |r, line| {
            let y = oy + r;
            if y >= ch {
                return;
            }
            for (c, &sample) in line.iter().enumerate() {
                let x = ox + c;
                if x >= cw {
                    break;
                }
                let di = (y * cw + x) * 4;
                dst[di..di + 4].copy_from_slice(&pen.put(sample));
            }
        })
    }
}

/// The label hook: one line of text at `x` / `baseline`, clipped to columns `clip` (the host's text_host shaper; a face
/// with no font passes none and the paint is the rects alone).
pub trait Text {
    fn text(&mut self, c: &mut Canvas, s: &str, x: f32, baseline: f32, clip: (i32, i32)); fn width(&self, _s: &str) -> Option<f32> { None } // STRIACLIPNAMESET (SR9251): the advance of `s` in px; none (the default): labels are not fitted (file tail)
}

/// Paint the editor on a `w` x `h` canvas in `order`. `labels` names the clips (and the seconds on the ruler); `preview`
/// is the frame at the playhead.
pub fn paint(st: &EditorState, w: u32, h: u32, order: Order, labels: Option<&mut dyn Text>, preview: Option<&Still>) -> Vec<u8> {
    paint_in(st, Layout::of(w, h, st), order, labels, preview, None)
}

/// [`paint`] in a given layout (a face's view, which a wheel zoom anchors at the pointer, or a Surface's role).
pub fn paint_in(st: &EditorState, l: Layout, order: Order, mut labels: Option<&mut dyn Text>, preview: Option<&Still>, peaks: Option<&dyn PeakSource>) -> Vec<u8> {
    let (w, h) = (l.w, l.h);
    let tl = &st.timeline;
    let mut c = Canvas::filled(w, h, order, BG); // STRIAPERFCANVASFILL (SR919): BG in one pass
    // The preview band.
    c.rect(0, 0, w as i64, l.preview_h as i64, FIELD);
    if let Some(s) = preview {
        c.blit_fit(s, 0, 0, w, l.preview_h);
    }
    // The ruler: a short mark per tick when they are 4 px apart, a long one per second.
    let fps = tl.fps().or(edl::ntsc_nominal(tl.tb)).unwrap_or(25).max(1) as i64; // STRIATCTHREE (SR9030): an NTSC base rules at its nominal (file tail)
    let (ry, ty) = (l.ruler_y as i64, l.tracks_y as i64); let mut tc = alloc::string::String::new(); // STRIAPERFTHREE (SR9037): one ruler timecode buffer (edl.rs tail)
    c.rect(0, ry, w as i64, ty, RULER);
    let t_end = if l.band_on(ry, ty) { l.tick_at(w as f64) + 1 } else { l.t0 - 1 }; // STRIAPERFCANVASFILL (SR919): an off-canvas ruler runs no tick
    let every = ruler_label_every(&l, tl, fps, t_end, labels.as_deref()); // STRIAZOOMFITRULERLABELS (SR9960): the squeezed label stride, measured once per paint (file tail)
    for t in l.ruler_ticks(t_end, fps) { // STRIAZOOMFITTHREE (SR9040): every tick, or whole seconds when squeezed (file tail)
        let x = l.x_of(t);
        if ruler_second(tl, t, fps) { // STRIATCTHREE (SR9030): a drop-frame base marks where the label's second changes (file tail)
            c.rect(x, ry + RULER_H as i64 / 2, x + 1, ty, TICK);
            if let Some(text) = labels.as_mut().filter(|_| ruler_labelled(&l, t, fps, every)) { // STRIAZOOMFITRULERLABELS (SR9960): squeezed, every k-th long mark on a stride the whole timecode fits (file tail)
                if let Some(s) = ruler_fit(&**text, ruler_tc(tl, t, fps), w as f32 - (x as f32 + 2.0)) { text.text(&mut c, &s, x as f32 + 2.0, ry as f32 + 9.0, (x as i32, w as i32)); } // STRIATCTHREE (SR9030): drop-frame labels on a drop-frame base (file tail); STRIARULERLABELFIT (SR9945): painted only when it fits whole before the canvas edge (file tail)
            }
        } else if l.zoom >= 4 {
            c.rect(x, ty - 3, x + 1, ty, TICK);
        }
    }
    paint_markers(&mut c, l, tl, &mut labels); // The tracks and their clips.
    let mut lb = alloc::string::String::new(); // STRIAPERFLABELSTRINGCLIP (SR9916): one clip label buffer (file tail)
    for (row, track) in tl.tracks.iter().enumerate().skip(l.row0) { // STRIATRACKHEIGHTSCROLL (SR9356): rows above the first shown row are not painted
        let y0 = l.row_y(row);
        let y1 = y0 + l.row_h as i64; if !l.band_on(y0, y1) { continue; } // STRIAPERFCANVASFILL (SR919): an off-canvas row paints and shapes nothing
        c.rect(0, y0, w as i64, y1, ROW[row % 2]);
        for clip in &track.clips {
            let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
            if x1 <= 0 || x0 >= w as i64 {
                continue;
            }
            c.rect(x0 + 1, y0 + 2, x1 - 1, y1 - 2, off_colour(opacity_colour(clip_colour(clip.src.0, track.kind), ROW[row % 2], clip.opacity_at(st.playhead)), ROW[row % 2], clip.off)); pan_tick(&mut c, track.kind, clip, x0, x1, y0); paint_crop_badge(&mut c, clip.crop, x0, x1, y0); paint_label(&mut c, clip, x0, x1, y0); // STRIAOPACITYKEYSFACE (SR9085): a keyed clip's shade is its curve at the playhead; STRIACLIPDISABLE (SR9199): an off clip's body dimmed (file tail); STRIACLIPLABEL (SR9203): a labelled body's stripe (file tail); STRIAPANFACE (SR897): the audio clip's pan tick, nothing at centre (file tail); STRIACROPFACE (SR900): a cropped clip's badge (file tail); SR9837: both calls restored, lost when the arcs were picked
            if let Some(p) = peaks.filter(|_| track.kind == Kind::Audio) { paint_peaks(&mut c, &l, (x0 + 1, y0 + 2, x1 - 1, y1 - 2), clip, tl.tb, p); } // STRIAWAVEFORM (SR827): the clip's peaks over its body (file tail)
            if let Some(p) = peaks.filter(|_| track.kind == Kind::Video) { paint_strip(&mut c, &l, (x0 + 1, y0 + 2, x1 - 1, y1 - 2), clip, p); } // STRIATHUMBNAILS (SR839): the clip's src_in frame at its body's left (file tail) // STRIAOPACITYFACE (SR898): the body at its opacity (file tail) pan_tick(&mut c, track.kind, clip, x0, x1, y0); // STRIAPANFACE (SR897): the audio clip's pan tick, nothing at centre (file tail) paint_crop_badge(&mut c, clip.crop, x0, x1, y0); // STRIACROPFACE (SR900): a cropped clip's badge (file tail); STRIATHUMBNAILS (SR839): the clip's src_in frame at its body's left; STRIATHUMBNAILSMORE (SR949): a wide body's filmstrip and tail (file tail)
            if let (Some((lx, by, lclip)), Some(text), Some(src)) = (l.label_baseline(tl, row, x0, x1, labels.as_mut().and_then(|t| t.width(LABEL_FIT_PROBE))), labels.as_mut(), tl.source(clip.src)) { // STRIATRACKHEIGHTFIT (SR9332): a label a widget rises into takes the columns it leaves; STRIATRACKHEIGHTMORE (SR9308): the label's place reads the row, dropped where a widget rises into it (file tail)
                let mut label = core::mem::take(&mut lb); // NLESIZEPOLICYUI (SR402): the reel's policy as a token; STRIACLIPNAME (SR9221): a named clip shows its name in place of the reel (timeline_core lib.rs tail); STRIAPERFLABELSTRINGCLIP (SR9916): the label written into the one buffer by `clip_label_in` (file tail)
                clip_label_in(&mut label, clip, src); // STRIAPERFLABELSTRINGCLIP (SR9916): the reel (or name) and a non-letterbox policy token (file tail)
                let shown = fit_name(&**text, clip.shown(&src.reel), leave_label(off_label(opacity_label(label, clip.opacity_at(st.playhead)), clip.off), clip.opacity_keys.leave_at(clip.key_tick(st.playhead))), (x1 - 1 - (x0 + 4)) as f32); text.text(&mut c, &shown, lx, by, lclip); // STRIAOPACITYEASEFACE (SR9212): a leave that is not linear under the playhead joins the label; STRIAOPACITYKEYSFACE (SR9085): a keyed clip's label reads its curve at the playhead; STRIAOPACITYMORE (SR958): the label names a non-opaque clip's percent (file tail); STRIACLIPOFFMORE (SR9219): an off clip's label says `off` (file tail); STRIACLIPNAMESET (SR9251): a named clip's label that does not fit ends in an ellipsis (file tail); STRIALABELELIDE (SR9271): every label fitted, tokens kept whole (file tail)
                lb = shown; // STRIAPERFLABELSTRINGCLIP (SR9916): the label's String back into the buffer (file tail)
            }
            paint_gain_fades(&mut c, &l, (x0 + 1, y0 + 2, x1 - 1, y1 - 2), clip); // STRIACLIPGAINFACE (SR838): the gain line and fade ramps over the body (file tail)
        }
    }
    paint_track_flags(&mut c, l, tl); paint_track_gains(&mut c, l, tl); paint_gain_env(&mut c, &l, st); // STRIAGAINENVELOPE (SR9047): the selected audio clip's gain envelope (file tail); STRIATRACKMUTESOLO (SR837): the inactive rows dimmed, the M / S badges (file tail); STRIATRACKGAINSTEP (SR901): the track gain readout badge (file tail)
    paint_through_marks(&mut c, l, tl); // STRIATHROUGHMARK (SR9299): each through edit's dashed tick when the layout asks (file tail); The selection (NLE2c: every clip of the set outlined), and the primary's two trim handles.
    for &(row, i) in st.set.iter().filter(|s| s.0 >= l.row0 && l.marks_on(s.0)) { // STRIATRACKHEIGHTSCROLL (SR9356): no frame for a row above the band; STRIAPERFROLECULLMARKS (SR9933): none for a row wholly off the canvas (file tail)
        if let Some(clip) = tl.tracks.get(row).and_then(|tr| tr.clips.get(i)) {
            c.frame(l.x_of(clip.at), l.row_y(row), l.x_of(clip.end()), l.row_y(row) + l.row_h as i64, SELECT); paint_opacity_keys(&mut c, l, clip, l.row_y(row), l.row_y(row) + l.row_h as i64); // STRIAOPACITYDRAGPT (SR9113): every selected keyed clip's curve (file tail)
        }
    }
    if let (Some((row, _)), Some(clip)) = (st.selection.filter(|s| s.0 >= l.row0 && l.marks_on(s.0)), st.selected()) { // STRIATRACKHEIGHTSCROLL (SR9356): no handles for a row above the band; STRIAPERFROLECULLMARKS (SR9933): none for a row wholly off the canvas (file tail)
        let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
        let (y0, y1) = (l.row_y(row), l.row_y(row) + l.row_h as i64);
        c.frame(x0, y0, x1, y1, SELECT);
        c.rect(x0, y0 + 2, x0 + HANDLE_W, y1 - 2, HANDLE);
        c.rect(x1 - HANDLE_W, y0 + 2, x1, y1 - 2, HANDLE); pan_curve(&mut c, &l, st, row, clip); paint_opacity_keys(&mut c, l, &clip, y0, y1); // STRIAPANAUTOWRITE (SR9084): the selected keyed audio clip's pan curve, nothing unkeyed (file tail); STRIAOPACITYKEYSFACE (SR9085): the primary's opacity curve and points (file tail)
    }
    paint_grade_badges(&mut c, l, st); paint_links(&mut c, l, st); paint_xkeys(&mut c, l, st); paint_transitions(&mut c, l, st); paint_audio_xfades(&mut c, l, st, &mut labels); paint_headers(&mut c, l, st, &mut labels); paint_reverse_badges(&mut c, l, st); paint_target(&mut c, l, st); paint_track_locks(&mut c, l, tl); // STRIAAUDIOCROSSFADE (SR860): the explicit audio crossfades' brackets (file tail) // STRIAGRADEFACE (SR899): a graded clip's badge, nothing at identity (file tail) // STRIALINKTRIM (SR910): the chain mark on linked clips (file tail); STRIATRACKSTHREE (SR9038): the header column, nothing while `left` is 0 (file tail); STRIAXFORMKEYSNAV (SR9069): a keyed clip's point marks (file tail); STRIAREVERSEEDIT (SR9094): a reversed body's badge, nothing when none is reversed (file tail); STRIATARGETPAINT (SR9197): the insert target row's left-edge bar, nothing with no target (file tail); STRIATRACKLOCK (SR9200): the padlock at each locked row's right edge (file tail)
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
        let y1 = self.row_y(row) + self.row_h as i64 - 2;
        (x0, y1 - TRANS_H, x1, y1)
    }
    /// The transition whose widget is under `(x, y)`: `(track, index)` (the last drawn wins).
    pub fn transition_at(&self, tl: &Timeline, x: f64, y: f64) -> Option<(usize, usize)> {
        let mut hit = None; if !self.on_canvas(x, y) { return hit; } // STRIASCROLLFOLLOWHIT (SR9429): no widget is hit off the canvas (file tail)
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
    for (row, tr) in st.timeline.tracks.iter().enumerate().take(l.rows).skip(l.row0).filter(|(row, _)| l.marks_on(*row)) { // STRIATRACKHEIGHTSCROLL (SR9356): no widget above the band; STRIAPERFROLECULLMARKS (SR9933): none for a row wholly off the canvas (file tail)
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
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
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
        let px = paint_in(st, l, Order::Rgba, Some(&mut rec as &mut dyn Text), None, None);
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
    Slide, XfadeIn, XfadeOut, // STRIAXFADETHREE (SR9023): the explicit audio crossfade bracket's left / right edge (file tail)
    Source, // STRIASOURCEDRAG (SR9081): a press on the loaded source's preview dropped on a track (`Drag::begin_source`, file tail)
    GainEnv, // STRIAGAINENVDRAG (SR9082): a point of the selected audio clip's gain envelope (Drag::begin_gain_env, file tail)
    Pan, PanPoint, // STRIAPANDRAGPT (SR9112): a pan point of the selected keyed AUDIO clip (`EditorState::move_pan_key`; `delta` is the source-tick change, the pan change is the pointer's y travel) (file tail); STRIAPANNEXT (SR994): the selected AUDIO clip's pan grip (`EditorState::set_selected_pan`; `delta` is the pan change in cq8, not ticks) (file tail)
    OpacityKey, // STRIAOPACITYDRAGPT (SR9113): a point (or the curve) of the selected video clip's opacity keys (Drag::begin_opacity_key, file tail)
    TrackGain, // STRIATRACKGAINDRAG (SR9987): a track's painted gain badge (`EditorState::set_track_gain_at`; `origin_tick` is the gain at the press and `delta` the gain change, both centi-dB, not ticks) (file tail)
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
    pub additive: bool, pub toggle: bool,
    /// NLE2c: the tick the delta snapped to (painted as the guide line).
    pub guide: Option<i64>, pub pct_guide: Option<(i64, i64, i64)>, // STRIAOPACITYDRAGFRESH (SR9160): the snapped percent's row and the clip body's x span (Drag::opacity_pct_guide, file tail)
    /// STRIARIPPLETRIM (SR850): a trim begun with shift on the primary's handle ripples (`EditorState::ripple_trim`).
    pub ripple: bool, pub ripple_all: bool, // STRIARIPPLETHREE (SR9034): a ripple begun with the face's ripple-all tool on runs on every track (`EditorState::ripple_trim_all`, file tail)
    pub roll: bool, // STRIAROLLMORE (SR954): the face's roll tool turned this trim into a roll of its handle's cut (`EditorState::roll_selected`; set by [`Drag::rolled`])
}

impl Drag {
    /// A press at `(x, y)` with no modifier ([`Drag::begin_with`]).
    pub fn begin(st: &mut EditorState, l: Layout, x: f64, y: f64) -> Option<Drag> {
        Drag::begin_with(st, l, x, y, false, false, false)
    }
    /// The drag a press at `(x, y)` would begin, `st` untouched (STRIABANDCURSORCOST SR9191: the pure half; the tail [`Drag::begin_with`] selects): on the primary's drawn trim handle (the rects [`paint`] draws) a trim; on a clip body a move
    /// (a clip of the set keeps the set and becomes its primary, `shift` adds the clip, else it alone is selected); on
    /// an empty track spot a marquee; on the ruler a scrub; anywhere else no drag. NLE3ESLIPDRAG (SR760): with `slip` the
    /// same hits begin a slide (the trim handle) or a slip (the clip body) instead. STRIARIPPLETRIM (SR850): with `shift` (and not `slip`) the trim handle begins a ripple trim (`ripple`).
    pub fn hit_with(st: &EditorState, l: Layout, x: f64, y: f64, shift: bool, nosnap: bool, slip: bool) -> Option<Drag> {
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
            additive: shift, toggle: false,
            guide: None, pct_guide: None, // STRIAOPACITYDRAGFRESH (SR9160): no percent guide (file tail)
            ripple: false, roll: false, ripple_all: false, // STRIAROLLMORE (SR954)
        };
        if let Some((t, i)) = pan_point_grip(st, &l, x, y, shift, slip) { return Some(mk(DragKind::PanPoint, t, i)); } if let (Some((track, idx)), Some(c), false) = (st.selection, st.selected(), shift && slip) { // STRIAPANDRAGPT (SR9112): a press on a pan point drags it, before the trim handles (file tail)
            let y0 = l.row_y(track) as f64;
            if y >= y0 && y < y0 + l.row_h as f64 && track >= l.row0 && l.on_canvas(x, y) { // STRIASCROLLFOLLOWHIT (SR9429): no handle off the canvas; STRIATRACKHEIGHTSCROLL (SR9356): a row above the band has no handle under the ruler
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
                    return Some(Drag { ripple: shift, ..mk(if slip { DragKind::Slide } else { kind }, track, idx) });
                }
            }
        }
        if let Some((t, i)) = pan_grip(st, &l, x, y, shift, slip) { return Some(mk(DragKind::Pan, t, i)); } match l.hit(&st.timeline, x, y) { // STRIAPANNEXT (SR994): the pan grip over the tick's strip (file tail)
            Hit::Clip(track, idx, _) => { let toggle = shift && st.set.contains(&(track, idx)); // STRIAMULTISELECTMORE (SR950): a shift-press on a member toggles it out if released still (file tail)
                Some(Drag { toggle, ..mk(if slip { DragKind::Slip } else { DragKind::Move }, track, idx) })
            }
            Hit::Track(track, _) => Some(mk(DragKind::Marquee, track, 0)),
            Hit::Ruler(_) => Some(mk(DragKind::Scrub, 0, 0)),
            Hit::None => None,
        }
    }
    /// The pointer is at `(x, y)`: the tick delta (snapped), and for a move of one clip the row under it when that
    /// track's kind matches.
    pub fn update(&mut self, st: &EditorState, x: f64, y: f64) {
        if self.kind == DragKind::TrackGain { return self.track_gain_update(x, y); } // STRIATRACKGAINDRAG (SR9987): the pointer's y travel is the gain (file tail)
        if self.kind == DragKind::PanPoint { return self.pan_point_update(st, x, y); } if self.kind == DragKind::Pan { return self.pan_update(st, x, y); } self.at = (x, y); // STRIAPANDRAGPT (SR9112): a point drag reads tick and pan (file tail); STRIAPANNEXT (SR994): a pan drag reads the pointer as pan (file tail)
        self.delta = self.layout.tick_at(x) - self.origin_tick;
        self.guide = None; if self.kind == DragKind::Source { return self.update_source(st, x, y); } // STRIASOURCEDRAG (SR9081): the drop tick and row (file tail)
        if self.snap {
            self.snap_delta(st, x); self.pct_guide = self.opacity_pct_guide(st); // STRIAOPACITYDRAGFRESH (SR9160): the opacity point's percent snap row (file tail)
        }
        if self.kind != DragKind::Move { // STRIAMULTISELECTMORE (SR950): a set follows the row too (`move_set_track`)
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
            DragKind::GainEnv => true, DragKind::PanPoint => self.delta != 0 || self.at.1 != self.origin.1, DragKind::OpacityKey => true, _ => self.delta != 0 || self.to_track != self.track, // STRIAGAINENVDRAG (SR9082): an envelope press always changes or is the same-envelope no-op (file tail); STRIAPANDRAGPT (SR9112): a point drag moved in tick or in pan; STRIAOPACITYDRAGPT (SR9113): a point press always moves it or is the same-keys no-op (file tail)
        }
    }
    /// THE commit of the gesture: one `trim`, `move_selected` / `move_set` or marquee selection (a scrub commits nothing).
    fn finish_unnamed(&self, st: &mut EditorState) -> Result<(), EditError> {
        match self.kind {
            DragKind::Marquee => {
                let (x0, y0, x1, y1) = (self.origin.0, self.origin.1, self.at.0, self.at.1);
                st.select_many(&self.layout.crossing(&st.timeline, x0, y0, x1, y1), self.additive);
                return Ok(());
            }
            DragKind::Scrub => return Ok(()), DragKind::TransitionIn | DragKind::TransitionOut => return self.finish_transition(st), DragKind::XfadeIn | DragKind::XfadeOut => return self.finish_xfade(st), DragKind::Source => return self.finish_source(st), DragKind::GainEnv => return self.finish_gain_env(st), DragKind::OpacityKey => return self.finish_opacity_key(st), // STRIASOURCEDRAG (SR9081): the drop is one place (file tail); STRIAGAINENVDRAG (SR9082): the envelope's ONE commit (file tail); STRIAOPACITYDRAGPT (SR9113): the opacity points' ONE commit (file tail)
            DragKind::TrackGain => return self.finish_track_gain(st), // STRIATRACKGAINDRAG (SR9987): the track gain's ONE commit, the selection untouched (file tail)
            _ => {}
        }
        if self.toggle { st.select_add(self.track, self.idx)?; } else if st.selection != Some((self.track, self.idx)) { // STRIAMULTISELECTNEXT (SR998): a shift-pressed member becomes primary only now, the set kept
            st.select(self.track, self.idx)?;
        }
        match self.kind {
            DragKind::TrimOut if self.roll => st.roll_selected(self.delta), // STRIAROLLMORE (SR954): the roll tool's drag is ONE roll of the cut at the clip's out edge
            DragKind::TrimIn | DragKind::TrimOut if self.ripple && self.ripple_all => st.ripple_trim_all(if self.kind == DragKind::TrimIn { Edge::In } else { Edge::Out }, self.delta), DragKind::TrimIn | DragKind::TrimOut if self.ripple => st.ripple_trim(if self.kind == DragKind::TrimIn { Edge::In } else { Edge::Out }, self.delta), // STRIARIPPLETHREE (SR9034): the ripple-all tool's drag is the one all-tracks op (file tail)
            DragKind::TrimIn => st.trim_by_ticks(Edge::In, self.delta), // STRIACLIPSPEEDMORE (SR951): the timeline delta through src_at (1x: the same source delta)
            DragKind::TrimOut => st.trim_by_ticks(Edge::Out, self.delta), // STRIACLIPSPEEDMORE (SR951): the timeline delta through src_at (1x: the same source delta)
            DragKind::Slip => st.slip_selected(self.delta),
            DragKind::Slide => st.slide_selected(self.delta), DragKind::Pan => self.finish_pan(st), DragKind::PanPoint => self.finish_pan_point(st), // STRIAPANDRAGPT (SR9112): the one point move (file tail); STRIAPANNEXT (SR994): the one pan road (file tail)
            DragKind::Move if st.set.len() > 1 => st.move_set_rows(self.track, self.to_track, self.delta), // STRIAMULTISELECTMORE (SR950); STRIAMOVETRACKSDRAG (SR9339): a set released N rows of its kind away steps N tracks, then the tick delta (editor.rs tail)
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
        s.zoom = st.zoom; s.squeeze = st.squeeze; if self.kind == DragKind::Source { s.source = st.source.clone(); } // STRIAZOOMFITTHREE (SR9040): the squeeze, ticks per `zoom` px (file tail); STRIASOURCEDRAG (SR9081): the drop's preview needs the loaded source (file tail)
        self.finish(&mut s).ok()?;
        Some(s)
    }
}

/// How near (px, at the current zoom) a moving edge must come to a clip edge or the playhead to snap to it.
pub const SNAP_PX: f64 = 6.0;
/// How far (px) the pointer must travel before a press on an empty track is a marquee rather than a click.
pub const MARQUEE_MIN: f64 = 3.0;

/// Where a moving edge may snap: every clip's `at` and `end` on any track except the `exclude`d clips', plus the
/// playhead when `playhead`; sorted, deduped; STRIASNAPDRAG (SR836): tick 0 and the set in / out marks; STRIASNAPMAGNETAUDIO (SR9989): the audio onsets of `st.magnets` except the `exclude`d clips'.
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
    v.extend(fixed_targets(&st.timeline)); // STRIASNAPDRAG (SR836): tick 0 and the set in / out marks (file tail)
    v.extend(magnet_targets(st, exclude)); // STRIASNAPMAGNETAUDIO (SR9989): the audio onsets a snapping press found (file tail)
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
    /// nearest (edge, target) pair within [`SNAP_PX`] sets `delta = target - edge` and the guide. A marquee never snaps. A move, trim, ripple, roll, slide, transition edge or crossfade edge still on its press tick never snaps (SR9962, SR9999, SR10001).
    fn snap_delta(&mut self, st: &EditorState, x: f64) {
        if matches!(self.kind, DragKind::TrimIn | DragKind::TrimOut | DragKind::Slide | DragKind::TransitionIn | DragKind::TransitionOut | DragKind::XfadeIn | DragKind::XfadeOut) && self.layout.tick_at(x) == self.origin_tick { return; } // STRIASTILLCLICKSNAPTRIM (SR9999): a trim / ripple / roll / slide press still on its tick is a click, never snapped into a trim (at the head: the ripple returns before the trim arm); STRIASTILLCLICKSNAPEDGE (SR10001): a transition / crossfade edge press too (the edge arms return after this line)
        let l = self.layout;
        let dx = x - self.origin.0;
        let one = [(self.track, self.idx)];
        let slide_ex: Vec<(usize, usize)>;
        let (edges, exclude, playhead): (Vec<i64>, &[(usize, usize)], bool) = match self.kind {
            DragKind::Marquee | DragKind::Slip | DragKind::Pan | DragKind::PanPoint => return, DragKind::OpacityKey => return self.snap_opacity_key(st, x), DragKind::GainEnv => return self.snap_gain_env(st, x), DragKind::TransitionIn | DragKind::TransitionOut => return self.snap_transition(st, x), DragKind::TrimIn | DragKind::TrimOut if self.ripple => return self.snap_ripple(st, x), DragKind::XfadeIn | DragKind::XfadeOut => return self.snap_xfade(st, x), // STRIARIPPLEMORE (SR953): a ripple snaps the edge that moves (file tail); STRIAGAINENVDEL (SR9110): an envelope point snaps to the playhead (file tail); STRIAPANDRAGPT (SR9112): pan and pan-point drags never snap (`update` returns before this; the match is exhaustive); STRIAOPACITYDRAGDEL (SR9138): an opacity point snaps to the playhead (file tail)
            DragKind::TrackGain => return, // STRIATRACKGAINDRAG (SR9987): a track gain drag never snaps (`update` returns before this; the match is exhaustive)
            DragKind::Scrub | DragKind::Source => { // STRIASOURCEDRAG (SR9081): the drop tick snaps as the scrub's pointer does
                if let Some(t) = snap_to(&l, &snap_targets(st, &[], false), x) {
                    self.delta = t - self.origin_tick;
                    self.guide = Some(t);
                }
                return;
            }
            DragKind::TrimIn | DragKind::TrimOut => {
                let Some(c) = st.timeline.tracks.get(self.track).and_then(|tr| tr.clips.get(self.idx)) else { return };
                { slide_ex = self.trim_exclude(); (vec![if self.kind == DragKind::TrimIn { c.at } else { c.end() }], &slide_ex, true) } // STRIAROLLMORE (SR954): a roll also excludes the butted next clip
            }
            DragKind::Move => {
                if self.layout.tick_at(x) == self.origin_tick { return; } // STRIASHIFTCLICKSNAPMOVE (SR9962): a press still on its tick is a click, never snapped into a move (only this snap is skipped; `update` still follows the row)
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
        let link_ex = link_exclude(st, self.kind, self.track, self.idx, exclude); let targets = snap_targets(st, &link_ex, playhead); // STRIALINKSLIDE (SR927): a trim or slide drag never snaps to its link mates' own edges (file tail)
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
    let mut c = Canvas { w: l.w, h: l.h, order, px }; paint_pct_guide(&mut c, d); // STRIAOPACITYDRAGFRESH (SR9160): the percent snap's horizontal guide (file tail)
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
        let before = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(at(&before, l.x_of(25), yi), ROW[0], "committed: nothing at tick 25");
        let shown = d.shown(&st).unwrap();
        let px = paint_drag(paint_in(&shown, l, Order::Rgba, None, None, None), l, Order::Rgba, Some(&d));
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
    /// A press at `(x, y)` on the edge zone of a transition's widget: the edge drag, `st` untouched (STRIABANDCURSORCOST SR9191: the pure half; the tail [`Drag::begin_transition_edge`] selects the transition); `None`
    /// anywhere else (the widget's middle stays the NLE3d click). The left zone wins where a narrow widget's zones overlap.
    pub fn hit_transition_edge(st: &EditorState, l: Layout, x: f64, y: f64, nosnap: bool) -> Option<Drag> {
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
            additive: false, toggle: false,
            guide: None, pct_guide: None, // STRIAOPACITYDRAGFRESH (SR9160): no percent guide (file tail)
            ripple: false, ripple_all: false, roll: false, // STRIAROLLMORE (SR954)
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
        let (a, b) = (paint_in(&st, l, Order::Rgba, None, None, None), paint_in(&st, m, Order::Rgba, None, None, None));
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

// ---- STRIAWAVEFORM (LEDGER SR827): an audio clip's peaks in its body (named tail block) ----
// An audio clip's body shows its waveform: a per-source PEAK TABLE ([`Peaks`], one u8 per bucket: max |sample| over the
// bucket, every channel folded by max) reduced by THE ONE [`peaks_of`], painted by THE ONE [`paint_peaks`] from
// [`paint_in`]'s clip-body arm through the optional [`PeakSource`] hook (the [`Text`] shape). The bars are the audible
// result: the clip gain through the hook's `gain_q16` (the mix's ONE curve, audio_core `ramp::gain_q16`, which this core
// does not link: the face answers it) and the fades through `schedule::env_q16` (the mix's envelope). No hook, no table or
// an empty table: the body exactly as before (every golden byte-identical). The table is the face's (the EDL carries no
// pixels); Stria's `nle::scan_peaks` builds it through the render's own audio decoder. Owed: NLE-WAVEFORM-STEREO,
// NLE-WAVEFORM-ZOOM-LOD, NLE-WAVEFORM-KERNEL, NLE-WAVEFORM-CACHE-FILE, NLE-WAVEFORM-ENV-SUBTICK, NLE-WAVEFORM-SCAN-THREAD.

/// The peak table's resolution: buckets per source second (a 10 ms bucket; an hour-long source is 360 000 bytes).
pub const PEAKS_PER_SEC: u32 = 100;
/// The waveform's ink: the audio clip's body colour lifted by this much per channel (saturating), the body under it.
pub const WAVE_LIFT: u8 = 0x30;

/// One source's peak table: `buckets[b]` is the max |sample| (0..=255 for 0.0..=1.0) over source time
/// `b / per_sec .. (b + 1) / per_sec` s.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Peaks {
    pub per_sec: u32,
    pub buckets: Vec<u8>, pub chans: Vec<Peaks>, pub lod: Vec<Vec<u8>>, // STRIAWAVEFORMSTEREO (SR9051): a stereo source's L / R tables (else empty) and the max pyramid `finish` builds (file tail)
}

/// The waveform hook: a source's peak table (none: the body stays flat) and the clip gain's Q16 factor by the mix's ONE
/// curve (audio_core `ramp::gain_q16`; the face that links it answers).
pub trait PeakSource {
    fn peaks(&self, src: crate::SourceId) -> Option<&Peaks>;
    fn gain_q16(&self, cdb: i32) -> i64;
    /// STRIATHUMBNAILS (SR839): the head still of `src` at source tick `src_tick` ([`head_still`]-sized; none: no head).
    fn thumb(&self, _src: crate::SourceId, _src_tick: i64) -> Option<&Still> { None }
    /// STRIAUNITEDK (SR10259): a number that changes whenever any table this source answers changes, or `None` (the
    /// default): no such number, so a press refills the onset magnets every time (`face::perform::magnets`).
    fn generation(&self) -> Option<u64> { None }
}

/// THE ONE reduction: `interleaved` (`channels` per frame at `rate` Hz) to `ceil(frames * per_sec / rate)` buckets, bucket
/// `b` the frames `floor(b * rate / per_sec) .. floor((b + 1) * rate / per_sec)` (so whole seconds fed one after another
/// give the same bytes as one call), its value `round(min(max |x|, 1) * 255)` over every channel (NaN ignored).
/// `rate` or `per_sec` 0: no buckets.
pub fn peaks_of(rate: u32, channels: u16, interleaved: &[f32], per_sec: u32) -> Peaks {
    let ch = channels.max(1) as usize;
    let frames = interleaved.len() / ch;
    if rate == 0 || per_sec == 0 {
        return Peaks { per_sec, buckets: Vec::new(), chans: Vec::new(), lod: Vec::new() };
    }
    let (r, p) = (rate as u64, per_sec as u64);
    let n = (frames as u64 * p).div_ceil(r) as usize;
    let mut buckets = Vec::with_capacity(n);
    for b in 0..n as u64 {
        let (f0, f1) = ((b * r / p) as usize, (((b + 1) * r / p) as usize).min(frames));
        let m = interleaved[f0 * ch..f1 * ch].iter().fold(0.0f32, |m, &x| {
            let a = if x < 0.0 { -x } else { x };
            if a > m { a } else { m }
        });
        buckets.push((m.min(1.0) * 255.0 + 0.5) as u8);
    }
    Peaks { per_sec, buckets, chans: sides_of(rate, channels, interleaved, per_sec), lod: Vec::new() } // STRIAWAVEFORMSTEREO (SR9051): each channel of a stereo source through this same reduction (file tail)
}

/// THE ONE waveform painter: inside `body` (`x0, y0, x1, y1`, the clip body rect [`paint_in`] filled) a vertical bar per
/// canvas column, centred on the body's midline: the max of the buckets the column covers ([`Layout::x_of`] inverted at
/// sub-tick precision, source tick = `src_in + (t - at)`, seconds through `tb`), x the clip gain (`src.gain_q16`) x the
/// fade envelope at the column's tick (`schedule::env_q16`, the mix's), half-height `round(v * (body_h / 2) / 255)`,
/// inked in the audio clip colour + [`WAVE_LIFT`]. No table for the clip's source (or an empty one): nothing painted.
pub fn paint_peaks(c: &mut Canvas, l: &Layout, body: (i64, i64, i64, i64), clip: &crate::Clip, tb: crate::Timebase, src: &dyn PeakSource) {
    let Some(p) = src.peaks(clip.src) else { return }; if p.chans.len() >= 2 { return paint_sides(c, l, body, clip, tb, src, p); } // STRIAWAVEFORMSTEREO (SR9051): a stereo table paints L over R, each in half the body (file tail); STRIAWAVEMULTI (SR9071): a lane per channel up to WAVE_LANES (file tail)
    if p.buckets.is_empty() || p.per_sec == 0 {
        return;
    }
    let (x0, y0, x1, y1) = body;
    let half = (y1 - y0) / 2;
    if half <= 0 {
        return;
    }
    let mid = y0 + half;
    let g = src.gain_q16(clip.gain_cdb);
    let base = clip_colour(clip.src.0, Kind::Audio);
    let ink = [base[0].saturating_add(WAVE_LIFT), base[1].saturating_add(WAVE_LIFT), base[2].saturating_add(WAVE_LIFT), 255];
    let z = l.zoom.max(1) as i64;
    let at_x = l.x_of(clip.at);
    let (k, d) = (tb.num as i128 * p.per_sec as i128, tb.den.max(1) as i128 * z as i128);
    let bucket = |dx: i64| ((clip.src_in as i128 * z as i128 + dx as i128) * k).div_euclid(d);
    let len = p.buckets.len() as i128;
    for x in x0.max(0)..x1.min(c.w as i64) {
        let dx = x - at_x;
        let b0 = bucket(dx);
        let b1 = bucket(dx + 1).max(b0 + 1);
        let (b0, b1) = (b0.clamp(0, len) as usize, b1.clamp(0, len) as usize);
        if b0 >= b1 {
            continue;
        }
        let peak = p.range_max(b0, b1) as i64; // STRIAWAVEFORMSTEREO (SR9051): the pyramid's O(log n) max, the same value as the linear one (file tail)
        let e = env_sub_q16(clip, dx.max(0), z) as i64; // STRIATHUMBNAILSTHREE (SR9044): the mix's envelope at the column, below a tick (file tail)
        let v = ((((peak * g) >> 16) * e) >> 16).clamp(0, 255);
        let hh = (v * half + 127) / 255;
        if hh > 0 {
            c.rect(x, mid - hh, x + 1, mid + hh, ink);
        }
    }
}

#[cfg(test)]
mod waveform_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};

    /// A test hook: one table for every source; the gain by ramp.rs's formula (`round(10^(cdb / 2000) * 65536)`).
    struct Fixed(Peaks);
    impl PeakSource for Fixed {
        fn peaks(&self, _src: SourceId) -> Option<&Peaks> {
            Some(&self.0)
        }
        fn gain_q16(&self, cdb: i32) -> i64 {
            if cdb == 0 { 65536 } else { libm::round(libm::pow(10.0, cdb as f64 / 2000.0) * 65536.0) as i64 }
        }
    }

    /// 25 fps, one track of `kind` holding `clip` (a 2-s source), the playhead at 0.
    fn one_clip(kind: Kind, clip: Clip) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = alloc::vec![clip];
        EditorState::new(tl)
    }

    fn px(buf: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    /// The clip body rect of row 0 (x clipped to the canvas, the playhead column 0 left out).
    fn body(l: &Layout) -> (i64, i64, i64, i64) {
        let y0 = l.row_y(0);
        (1, y0 + 2, l.w as i64, y0 + ROW_H as i64 - 2)
    }

    fn colours(buf: &[u8], l: &Layout) -> usize {
        let (x0, y0, x1, y1) = body(l);
        let mut seen: Vec<[u8; 4]> = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let c = px(buf, l.w, x, y);
                if !seen.contains(&c) {
                    seen.push(c);
                }
            }
        }
        seen.len()
    }

    /// The inked pixels of column `x` inside the body.
    fn bar(buf: &[u8], l: &Layout, x: i64) -> i64 {
        let (_, y0, _, y1) = body(l);
        let b = clip_colour(0, Kind::Audio);
        let ink = [b[0] + WAVE_LIFT, b[1] + WAVE_LIFT, b[2] + WAVE_LIFT, 255];
        let rows: Vec<i64> = (y0..y1).filter(|&y| px(buf, l.w, x, y) == ink).collect(); // SR9837 (b): the bar is its span, first..last ink row, so STRIACLIPGAINFACE's (SR838) gain line painted over the peaks costs no row (seat-l1-stria 952c10c8a's text)
        rows.first().zip(rows.last()).map_or(0, |(a, b)| b - a + 1)
    }

    #[test]
    fn peaks_of_sine_silence_click_stereo() {
        let sine: Vec<f32> = (0..48_000).map(|i| 0.5 * libm::sinf(2.0 * core::f32::consts::PI * 1000.0 * i as f32 / 48_000.0)).collect();
        let p = peaks_of(48_000, 1, &sine, PEAKS_PER_SEC);
        assert_eq!((p.per_sec, p.buckets.len()), (100, 100));
        assert!(p.buckets.iter().all(|&b| (127..=129).contains(&b)), "{:?}", p.buckets);
        let silence = alloc::vec![0.0f32; 48_000];
        assert_eq!(peaks_of(48_000, 1, &silence, PEAKS_PER_SEC).buckets, alloc::vec![0u8; 100]);
        let mut click = silence.clone();
        click[4810] = 1.0;
        let c = peaks_of(48_000, 1, &click, PEAKS_PER_SEC).buckets;
        assert_eq!(c[10], 255);
        assert_eq!(c.iter().filter(|&&b| b != 0).count(), 1, "one bucket holds the click");
        let stereo: Vec<f32> = (0..9_600).map(|i| if i % 2 == 0 { 0.25 } else { -0.75 }).collect();
        assert!(peaks_of(48_000, 2, &stereo, PEAKS_PER_SEC).buckets.iter().all(|&b| b == 191), "stereo folds by max");
        assert_eq!(peaks_of(48_000, 1, &silence[..4_801], PEAKS_PER_SEC).buckets.len(), 11);
        assert!(peaks_of(0, 1, &silence, PEAKS_PER_SEC).buckets.is_empty());
        // whole seconds one after another == one call (the scan's streaming)
        let two: Vec<f32> = sine.iter().chain(click.iter()).copied().collect();
        let mut fed = peaks_of(48_000, 1, &two[..48_000], PEAKS_PER_SEC).buckets;
        fed.extend(peaks_of(48_000, 1, &two[48_000..], PEAKS_PER_SEC).buckets);
        assert_eq!(fed, peaks_of(48_000, 1, &two, PEAKS_PER_SEC).buckets);
        let rate_441: Vec<f32> = (0..44_100 * 2).map(|i| (i % 7) as f32 / 7.0).collect();
        let mut fed = peaks_of(44_100, 1, &rate_441[..44_100], PEAKS_PER_SEC).buckets;
        fed.extend(peaks_of(44_100, 1, &rate_441[44_100..], PEAKS_PER_SEC).buckets);
        assert_eq!(fed, peaks_of(44_100, 1, &rate_441, PEAKS_PER_SEC).buckets);
    }

    #[test]
    fn waveform_body_not_flat_and_video_unchanged() {
        let ramp = Fixed(Peaks { per_sec: PEAKS_PER_SEC, buckets: (0..200u32).map(|i| (i * 37 % 256) as u8).collect(), chans: Vec::new(), lod: Vec::new() });
        let empty = Fixed(Peaks { per_sec: PEAKS_PER_SEC, buckets: Vec::new(), chans: Vec::new(), lod: Vec::new() });
        let st = one_clip(Kind::Audio, Clip::new(SourceId(0), 0, 50, 0));
        let l = Layout::of(320, 160, &st);
        let flat = paint_in(&st, l, Order::Rgba, None, None, None);
        let wave = paint_in(&st, l, Order::Rgba, None, None, Some(&ramp));
        let (cf, cw) = (colours(&flat, &l), colours(&wave, &l));
        assert_eq!(cf, 1, "no hook: one body colour");
        assert!(cw > 1, "the peaks paint over the body: {cw} colours");
        assert_eq!(paint_in(&st, l, Order::Rgba, None, None, Some(&empty)), flat, "an empty table paints the flat body");
        let v = one_clip(Kind::Video, Clip::new(SourceId(0), 0, 50, 0));
        assert_eq!(paint_in(&v, l, Order::Rgba, None, None, Some(&ramp)), paint_in(&v, l, Order::Rgba, None, None, None), "video bodies have no peaks");
        let bgra = paint_in(&st, l, Order::Bgra, None, None, Some(&ramp));
        assert!(wave.chunks(4).zip(bgra.chunks(4)).all(|(a, b)| a == [b[2], b[1], b[0], b[3]]), "the BGRA paint is the same picture");
        std::println!("striawaveform: golden fnv={:016x} body_colours flat={cf} wave={cw}", fnv1a(&wave));
        assert_eq!(alloc::format!("{:016x}", fnv1a(&wave)), GOLDEN_WAVE);
    }

    /// `waveform_body_not_flat_and_video_unchanged`'s hash, measured by the test's first run (FNV-1a 64 of the 320x160 RGBA
    /// paint of a 2-s audio clip under a ramp table).
    const GOLDEN_WAVE: &str = "923f68ef86d1a44d";

    #[test]
    fn waveform_gain_minus_6db_halves_the_bars() {
        let full = Fixed(Peaks { per_sec: PEAKS_PER_SEC, buckets: alloc::vec![255; 200], chans: Vec::new(), lod: Vec::new() });
        let at = |cdb: i32| {
            let st = one_clip(Kind::Audio, Clip::new(SourceId(0), 0, 50, 0).gained(cdb));
            let l = Layout::of(320, 160, &st);
            bar(&paint_in(&st, l, Order::Rgba, None, None, Some(&full)), &l, 160)
        };
        let (h0, h6, h12) = (at(0), at(-600), at(-1200));
        std::println!("striawaveform: bar_full={h0} bar_minus6db={h6} bar_minus12db={h12}");
        assert_eq!(h0, 36, "a full-scale bar fills the body");
        assert_eq!(h6, 18, "-6 dB halves");
        assert!((h12 - 9).abs() <= 1, "-12 dB quarters: {h12}");
    }

    #[test]
    fn waveform_fade_in_tapers() {
        let full = Fixed(Peaks { per_sec: PEAKS_PER_SEC, buckets: alloc::vec![255; 200], chans: Vec::new(), lod: Vec::new() });
        let st = one_clip(Kind::Audio, Clip::new(SourceId(0), 0, 50, 0).faded(25, 0));
        let l = Layout::of(320, 160, &st);
        let buf = paint_in(&st, l, Order::Rgba, None, None, Some(&full));
        let z = l.zoom as i64;
        let (q1, q3) = (bar(&buf, &l, l.x_of(12) + z / 2), bar(&buf, &l, l.x_of(37) + z / 2));
        std::println!("striawaveform: fade_in=25/50 bar25={q1} bar75={q3} first={}", bar(&buf, &l, 1));
        assert!(q1 < q3, "the fade tapers the first half: {q1} vs {q3}");
        assert_eq!(q3, 36);
        assert_eq!(bar(&buf, &l, 1), 0, "silent at the clip's first tick");
    }
}

// ---- STRIASNAPDRAG (LEDGER SR836): tick 0 and the in / out marks are snap targets (named tail block) ----
// NLE2c (SR217) snaps a moving edge to every other clip's edges and the playhead; NLE6FACEDRAG / NLE6DRAGSNAP (B975 / B977)
// moved that into this view so both faces share it. The ONE target list, [`snap_targets`], also takes the timeline's start
// and the export marks (`Timeline::marks`, NLE5DRANGESAVE SR723) when set, so every snapping drag (move, trims, slide,
// scrub, transition edges) on the host face and the kernel band gains them at once. Owed: NLE-SNAP-MARKERS (SR835's
// markers here once landed), NLE-SNAP-TOGGLE, NLE-SNAP-MAGNET-AUDIO (built by SR9989).

/// The targets every drag has whatever moves: tick 0 and each set in / out mark.
fn fixed_targets(tl: &Timeline) -> impl Iterator<Item = i64> {
    [Some(0), tl.marks.0, tl.marks.1].into_iter().flatten()
}

#[cfg(test)]
mod striasnapdrag_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// V: A 4..14 and A 30..40; A: A 16..24; no clip starts at 0. The marks as given.
    fn fixture(marks: (Option<i64>, Option<i64>)) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 4), Clip::new(a, 20, 30, 30)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 8, 16)];
        EditorState::new(tl.set_marks(marks).unwrap())
    }

    /// M3: the list carries every other clip edge once (the dragged clip's excluded), tick 0, each set mark and the
    /// playhead when asked; no marks adds only tick 0.
    #[test]
    fn striasnapdrag_targets_carry_zero_and_the_marks() {
        let mut st = fixture((Some(50), Some(70)));
        st.seek(20);
        assert_eq!(snap_targets(&st, &[(0, 0)], true), alloc::vec![0, 16, 20, 24, 30, 40, 50, 70]);
        let st = fixture((Some(50), None));
        assert_eq!(snap_targets(&st, &[(0, 0)], false), alloc::vec![0, 16, 24, 30, 40, 50]);
        let st = fixture((None, None));
        assert_eq!(snap_targets(&st, &[], false), alloc::vec![0, 4, 14, 16, 24, 30, 40]);
    }

    /// M3: a body drag of A 30..40 whose in edge lands 3 px short of the in mark at 50 (raw 19 ticks) snaps to it
    /// (delta 20, the guide at 50) and commits flush on the mark; with no mark, or begun with no-snap, the raw 19 stands.
    #[test]
    fn striasnapdrag_move_snaps_to_a_mark() {
        let st0 = fixture((Some(50), None));
        let l = Layout::of_role(Role::Tracks, 800, 96, &st0);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        let x = l.x_of(35) as f64 + 1.0;
        let to = x + 20.0 * z - 3.0;
        let mut st = st0.clone();
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.idx, d.origin_tick), (DragKind::Move, 1, 35));
        d.update(&st, to, y);
        assert_eq!(l.tick_at(to) - d.origin_tick, 19, "the raw delta");
        assert_eq!((d.delta, d.guide), (20, Some(50)));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline.tracks[0].clips[1].at, 50, "flush on the mark");
        let mut st = fixture((None, None));
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        d.update(&st, to, y);
        assert_eq!((d.delta, d.guide), (19, None), "no mark: nothing in reach");
        let mut st = st0.clone();
        let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
        d.update(&st, to, y);
        assert_eq!((d.delta, d.guide), (19, None), "no-snap");
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline.tracks[0].clips[1].at, 49);
    }

    /// M3: at zoom 1 (1 px a tick) a trim-in of the selected A 3..13 (source in 10) pressed at x 4 and dragged to x 2 puts
    /// its in edge 1 px from tick 0 (raw -2) and snaps there (delta -3, the guide at 0; the playhead sits at the timeline's end, 13 px off).
    #[test]
    fn striasnapdrag_trim_in_snaps_to_tick_zero() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 10, 20, 3)];
        let mut st = EditorState::new(tl);
        st.zoom = 1;
        st.seek(13);
        st.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 800, 96, &st);
        assert_eq!((l.zoom, l.t0), (1, 0));
        let y = l.row_y(0) as f64 + ROW_H as f64 / 2.0;
        let mut d = Drag::begin_with(&mut st, l, 4.0, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.origin_tick), (DragKind::TrimIn, 4));
        d.update(&st, 2.0, y);
        assert_eq!((d.delta, d.guide), (-3, Some(0)));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline.tracks[0].clips[0], Clip::new(a, 7, 20, 0));
    }

    /// M3: a ruler scrub pressed at tick 60 and moved 3 px short of the out mark at 70 (raw 69) snaps the playhead there.
    #[test]
    fn striasnapdrag_scrub_snaps_to_the_out_mark() {
        let mut st = fixture((Some(50), Some(70)));
        let l = Layout::of_role(Role::Tracks, 800, 96, &st);
        let y = l.ruler_y as f64 + 5.0;
        let mut d = Drag::begin_with(&mut st, l, l.x_of(60) as f64 + 1.0, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.origin_tick), (DragKind::Scrub, 60));
        let to = l.x_of(70) as f64 - 3.0;
        d.update(&st, to, y);
        assert_eq!(l.tick_at(to), 69, "the raw tick");
        assert_eq!((d.origin_tick + d.delta, d.guide), (70, Some(70)));
    }
}

// ---- STRIACLIPGAINFACE (LEDGER SR838): the gain line and the fade ramps on the clip body (named tail block) ----
// A clip that carries a gain or a fade shows it on its body: a 1-px gain line on a dB scale (0 dB at mid-height,
// `GAIN_MAX_CDB` at the top, `GAIN_MIN_CDB` pinned to the bottom, through the meters' ONE dB map [`db_frac`]) and, over
// the fade columns, a 1-px ramp at the mix's own envelope (`schedule::env_q16`). A unity clip with no fade paints
// nothing, so every golden and the kernel view pin are unchanged. Painted last in the body arm: over the peaks and the label.

/// STRIACLIPGAINFACE (SR838): the gain line's and the fade ramps' ink.
pub const GAIN_INK: [u8; 4] = [0xff, 0xf0, 0xa0, 255];

/// The ONE dB map (the meters' strip, lifted from stria `paint_meters`): `db` on a linear scale from `floor_db` (0) to
/// 0 dB (1), clamped.
pub fn db_frac(db: f64, floor_db: f64) -> f64 {
    ((db - floor_db) / -floor_db).clamp(0.0, 1.0)
}

/// The row of the gain line for `cdb` centi-dB in a body spanning rows `top..=bottom`: 0 dB at mid-height, the top at
/// `GAIN_MAX_CDB`, the bottom at `GAIN_MIN_CDB` (each half through [`db_frac`]).
pub fn gain_y(cdb: i32, top: i64, bottom: i64) -> i64 {
    let mid = (top + bottom) / 2;
    let db = cdb as f64 / 100.0;
    let (max_db, min_db) = (crate::GAIN_MAX_CDB as f64 / 100.0, crate::GAIN_MIN_CDB as f64 / 100.0);
    if cdb >= 0 {
        mid - (db_frac(db - max_db, -max_db) * (mid - top) as f64 + 0.5) as i64
    } else {
        bottom - (db_frac(db, min_db) * (bottom - mid) as f64 + 0.5) as i64
    }
}

/// THE gain / fade painter: inside `body` (`x0, y0, x1, y1`, the clip body rect [`paint_in`] filled) the gain line at
/// [`gain_y`] across the body, and over the columns whose tick lies in the fade-in or the fade-out a ramp at
/// `env_q16(clip, t)` (bottom = silence, top = full), each column joined to the last by a vertical run. Nothing for a
/// clip with no gain and no fade, or a body under 2 px.
pub fn paint_gain_fades(c: &mut Canvas, l: &Layout, body: (i64, i64, i64, i64), clip: &crate::Clip) {
    let (x0, y0, x1, y1) = body;
    if (clip.gain_cdb == 0 && clip.fade_in <= 0 && clip.fade_out <= 0) || x1 - x0 < 2 || y1 - y0 < 2 {
        return;
    }
    let (top, bottom) = (y0, y1 - 1);
    let gy = gain_y(clip.gain_cdb, top, bottom);
    c.rect(x0, gy, x1, gy + 1, GAIN_INK);
    let (xa, z) = (l.x_of(clip.at), l.zoom.max(1) as i64);
    let one = crate::schedule::ENV_ONE as i64;
    let mut prev: Option<i64> = None;
    for x in x0.max(0)..x1.min(c.w as i64) {
        let t = clip.at + (x - xa).max(0) / z;
        if !(t < clip.at + clip.fade_in || t >= clip.end() - clip.fade_out) {
            prev = None;
            continue;
        }
        let y = bottom - crate::schedule::env_q16(clip, t) as i64 * (bottom - top) / one;
        let (a, b) = match prev {
            Some(p) => (p.min(y), p.max(y)),
            None => (y, y),
        };
        c.rect(x, a, x + 1, b + 1, GAIN_INK);
        prev = Some(y);
    }
}

#[cfg(test)]
mod striaclipgainface_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// One audio track, `clip` on it, the tracks band of a 320x56 canvas (body rows 18..54: top 18, bottom 53, mid 35).
    fn one(clip: Clip) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![clip];
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// The rows of `GAIN_INK` in column `x`.
    fn ink_rows(px: &[u8], x: i64) -> Vec<i64> {
        (0..56i64).filter(|&y| px[((y * 320 + x) * 4) as usize..((y * 320 + x) * 4 + 4) as usize] == GAIN_INK).collect()
    }

    fn a(at: i64) -> Clip {
        Clip::new(crate::SourceId(0), 0, 20, at)
    }

    #[test]
    fn gain_y_and_db_frac_pins() {
        assert_eq!(db_frac(-30.0, -60.0), 0.5);
        assert_eq!(db_frac(-90.0, -60.0), 0.0);
        assert_eq!(db_frac(6.0, -60.0), 1.0);
        assert_eq!(gain_y(0, 18, 53), 35);
        assert_eq!(gain_y(2400, 18, 53), 18);
        assert_eq!(gain_y(-14_400, 18, 53), 53);
        assert_eq!(gain_y(1200, 18, 53), 26);
    }

    #[test]
    fn gain_line_mid_at_unity_higher_at_plus_12_and_none_on_a_plain_clip() {
        let (st, l) = one(a(0));
        let plain = paint_in(&st, l, Order::Rgba, None, None, None);
        let xm = l.x_of(10);
        assert!(ink_rows(&plain, xm).is_empty(), "a unity clip with no fade shows no line");
        let (st, l) = one(a(0).faded(2, 0));
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(ink_rows(&px, xm), alloc::vec![35], "0 dB at mid-height");
        let (st, l) = one(a(0).gained(1200));
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        let rows = ink_rows(&px, xm);
        assert_eq!(rows, alloc::vec![26]);
        assert!(rows[0] < 35, "+12 dB sits higher");
    }

    #[test]
    fn fade_in_of_half_the_clip_ramps_through_mid_at_a_quarter() {
        // +24 dB puts the gain line on the top row, so the ink near mid in the quarter column is the ramp.
        let (st, l) = one(a(0).gained(2400).faded(10, 0));
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        let (x0, x1) = (l.x_of(0), l.x_of(20));
        let q = x0 + (x1 - x0) / 4;
        let rows = ink_rows(&px, q);
        assert!(rows.iter().any(|&y| (y - 35).abs() <= 1), "{rows:?}");
        assert!(ink_rows(&px, x0 + 1).contains(&53), "the ramp starts at the bottom corner");
        assert_eq!(ink_rows(&px, l.x_of(15)), alloc::vec![18], "past the fade only the line");
    }
}

// ---- STRIATRACKMUTESOLO (LEDGER SR837): the mute / solo badges and the inactive rows' dimmed clips (named tail block) ----
// After the clip arm: every row from the first shown row (`row0`) NOT in `Timeline::active_tracks` (muted, or not soloed while another track is) has each
// clip body averaged half-way with its row colour in place (the canvas has no alpha: this is the half alpha, over whatever
// the clip arm painted), then each flagged row shows its badge at the left edge: an amber `M` box, a green `S` box beside
// it. No flag on any track: nothing is touched (every golden unchanged).

/// The mute badge's colour (amber).
pub const MUTE: [u8; 4] = [0xff, 0xb0, 0x20, 255];
/// The solo badge's colour (green).
pub const SOLO: [u8; 4] = [0x40, 0xd0, 0x60, 255];
/// A badge's side (px).
pub const BADGE: i64 = 11;
/// The badge letters, 7x7 (bit 6 the leftmost column): M, S.
const BADGE_GLYPHS: [[u8; 7]; 2] = [[0x41, 0x63, 0x55, 0x49, 0x41, 0x41, 0x41], [0x3e, 0x40, 0x40, 0x3e, 0x01, 0x01, 0x7e]];

fn paint_track_flags(c: &mut Canvas, l: Layout, tl: &Timeline) {
    if !tl.tracks.iter().any(|t| t.muted || t.solo) {
        return;
    }
    let live: Vec<usize> = tl.active_tracks().collect();
    for (row, tr) in tl.tracks.iter().enumerate().take(l.rows).skip(l.row0) { // STRIATRACKFLAGSROW0PAINT (SR10175): no badge or dim for a row above the band, as the painter's rows (file tail)
        let (y0, y1) = (l.row_y(row), l.row_y(row) + l.row_h as i64);
        if !live.contains(&row) {
            let bg = c.put(ROW[row % 2]);
            for clip in &tr.clips {
                dim(c, l.x_of(clip.at) + 1, y0 + 2, l.x_of(clip.end()) - 1, y1 - 2, bg);
            }
        }
        let mut x = 2;
        for (on, ink, g) in [(tr.muted, MUTE, 0), (tr.solo, SOLO, 1)] {
            if !on {
                continue;
            }
            c.rect(x, y0 + 2, x + BADGE, y0 + 2 + BADGE, ink);
            for (dy, bits) in BADGE_GLYPHS[g].iter().enumerate() {
                for dx in 0..7i64 {
                    if bits & (0x40 >> dx) != 0 {
                        let (px, py) = (x + 2 + dx, y0 + 4 + dy as i64);
                        c.rect(px, py, px + 1, py + 1, FIELD);
                    }
                }
            }
            x += BADGE + 2;
        }
    }
}

/// Average every pixel of `x0..x1` x `y0..y1` (clipped) half-way with `bg` (already in the canvas's byte order).
fn dim(c: &mut Canvas, x0: i64, y0: i64, x1: i64, y1: i64, bg: [u8; 4]) {
    let (x0, x1) = (x0.clamp(0, c.w as i64) as usize, x1.clamp(0, c.w as i64) as usize);
    let (y0, y1) = (y0.clamp(0, c.h as i64) as usize, y1.clamp(0, c.h as i64) as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * c.w as usize + x) * 4;
            for k in 0..3 {
                c.px[i + k] = ((c.px[i + k] as u16 + bg[k] as u16) / 2) as u8;
            }
        }
    }
}

#[cfg(test)]
mod striatrackmutesolo_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// Two audio tracks, the same reel's clip on each (twins), 320x120.
    fn twins() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for _ in 0..2 {
            let t = tl.add_track(Kind::Audio);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        EditorState::new(tl)
    }

    /// M3: A1 muted: its row carries amber badge pixels, A2's none; the muted clip's body colour differs from its unmuted
    /// twin's (and is the half-way blend); with both flags off the canvas is byte-equal to the unflagged paint.
    #[test]
    fn striatrackmutesolo_badge_and_dim_paint() {
        let st0 = twins();
        let l = Layout::of(320, 120, &st0);
        let px0 = paint_in(&st0, l, Order::Rgba, None, None, None);
        let mut st = st0.clone();
        st.timeline = st.timeline.set_track_flags(0, true, false).unwrap();
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        let at = |p: &[u8], x: i64, y: i64| -> [u8; 4] {
            let i = (y as usize * 320 + x as usize) * 4;
            [p[i], p[i + 1], p[i + 2], p[i + 3]]
        };
        let amber = |row: usize| (0..BADGE + 4).flat_map(|x| (0..ROW_H as i64).map(move |y| (x, y))).filter(|&(x, y)| at(&px, x, l.row_y(row) + y) == MUTE).count();
        assert!(amber(0) > 0, "the M badge on the muted row");
        assert_eq!(amber(1), 0, "no badge on the live row");
        let (x, y0, y1) = (100, l.row_y(0) + 20, l.row_y(1) + 20);
        let live = clip_colour(0, Kind::Audio);
        assert_eq!(at(&px, x, y1), live, "the unmuted twin");
        assert_ne!(at(&px, x, y0), live, "the muted body differs");
        let bg = ROW[0];
        assert_eq!(at(&px, x, y0), [((live[0] as u16 + bg[0] as u16) / 2) as u8, ((live[1] as u16 + bg[1] as u16) / 2) as u8, ((live[2] as u16 + bg[2] as u16) / 2) as u8, 255]);
        let mut solo = st0.clone();
        solo.timeline = solo.timeline.set_track_flags(1, false, true).unwrap();
        let ps = paint_in(&solo, l, Order::Rgba, None, None, None);
        assert_ne!(at(&ps, x, y0), live, "A1 not soloed while A2 is: dimmed");
        assert_eq!(at(&ps, x, y1), live, "the soloed row stays");
        let mut off = st.clone();
        off.timeline = off.timeline.set_track_flags(0, false, false).unwrap();
        assert_eq!(paint_in(&off, l, Order::Rgba, None, None, None), px0, "no flag: the unflagged paint, byte for byte");
    }
}

// ---- STRIATHUMBNAILS (LEDGER SR839): a video clip's head frame (named tail block) ----
// A video clip's body shows its HEAD: the frame at `src_in`, scaled to the body's height in the frame's own aspect
// ([`head_still`], [`SizePolicy::Fill`](crate::SizePolicy::Fill) through THE scaler `Canvas::blit_policy`), blitted at the
// body's left edge by [`paint_head`] from [`paint_in`]'s clip-body arm through SR827's optional [`PeakSource`] hook (its
// `thumb` method, default `None`). The box is `min(still width, body width)` wide, so a clip narrower than the still shows the
// still's centre columns and no pixel leaves the body; the colour bar continues to the right; the labels paint over it. A head
// whose body starts left of the canvas paints nothing. No hook or no still: the body exactly as before (every golden and the
// kernel view band byte-identical). The stills are the face's (Stria's `nle_face::Thumbs`, decoded through `preview`).
// Owed: NLE-THUMBNAILS-FILMSTRIP, NLE-THUMBNAILS-TAIL, NLE-THUMBNAILS-BACKGROUND, NLE-THUMBNAILS-KERNEL.

/// The head still's height: the clip body's ([`paint_in`] fills `y0 + 2 .. y1 - 2` of a [`ROW_H`] row).
pub const HEAD_H: u32 = ROW_H - 4;
/// The widest head still (a 32:9 frame at [`HEAD_H`]).
pub const HEAD_MAX_W: u32 = 128;

/// A `w` x `h` frame's head size: `(round(w * HEAD_H / h)` clamped to `1..=HEAD_MAX_W`, `HEAD_H)`; `None` for an empty frame.
pub fn head_size(w: u32, h: u32) -> Option<(u32, u32)> {
    if w == 0 || h == 0 {
        return None;
    }
    let tw = ((w as u64 * HEAD_H as u64 + h as u64 / 2) / h as u64).clamp(1, HEAD_MAX_W as u64) as u32;
    Some((tw, HEAD_H))
}

/// `full` scaled to its [`head_size`] by [`Canvas::blit_policy`] with `Fill` (the frame's own aspect, no bars); `None` for
/// an empty frame.
pub fn head_still(full: &Still) -> Option<Still> {
    let (tw, th) = head_size(full.width, full.height)?;
    let mut c = Canvas::new(tw, th, Order::Rgba);
    c.blit_policy(full, 0, 0, tw, th, crate::SizePolicy::Fill);
    Some(Still { width: tw, height: th, rgba: c.px })
}

/// THE ONE head painter: `src`'s still for `(clip.src, clip.src_in)` into `body` (`x0, y0, x1, y1`, the clip body rect
/// [`paint_in`] filled) at its left edge, `min(still width, body width)` x body height, by `Fill` (1:1 at full width, the
/// still's centre columns when narrower). No still, a body starting left of the canvas, or an empty body: nothing.
pub fn paint_head(c: &mut Canvas, body: (i64, i64, i64, i64), clip: &crate::Clip, src: &dyn PeakSource) {
    let Some(s) = src.thumb(clip.src, clip.src_in) else { return };
    let (x0, y0, x1, y1) = body;
    let bw = (s.width as i64).min(x1 - x0);
    let bh = y1 - y0;
    if x0 < 0 || y0 < 0 || bw <= 0 || bh <= 0 || x0 >= c.w as i64 {
        return;
    }
    c.blit_policy(s, x0 as u32, y0 as u32, bw as u32, bh as u32, crate::SizePolicy::Fill);
}

#[cfg(test)]
mod head_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};

    /// A test hook: one head still for every key, and optionally one peak table (the waveform's ramp).
    struct Hook(Option<Still>, Option<Peaks>);
    impl PeakSource for Hook {
        fn peaks(&self, _src: SourceId) -> Option<&Peaks> {
            self.1.as_ref()
        }
        fn gain_q16(&self, cdb: i32) -> i64 {
            if cdb == 0 { 65536 } else { libm::round(libm::pow(10.0, cdb as f64 / 2000.0) * 65536.0) as i64 }
        }
        fn thumb(&self, _src: SourceId, _src_tick: i64) -> Option<&Still> {
            self.0.as_ref()
        }
    }

    /// A 48 x 36 still whose every pixel is distinct from its neighbours and from the clip colours.
    fn pattern() -> Still {
        let (w, h) = (48u32, 36u32);
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(x * 5) as u8, (y * 7) as u8, 0x11, 255]);
            }
        }
        Still { width: w, height: h, rgba }
    }

    fn one_clip(kind: Kind, clip: Clip) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = alloc::vec![clip];
        EditorState::new(tl)
    }

    fn px(buf: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn head_size_and_still() {
        assert_eq!(head_size(64, 48), Some((48, 36)));
        assert_eq!(head_size(1920, 1080), Some((64, 36)));
        assert_eq!(head_size(0, 48), None);
        assert_eq!(head_size(64, 0), None);
        assert_eq!(head_size(10_000, 10), Some((HEAD_MAX_W, HEAD_H)));
        let s = head_still(&pattern()).expect("a head");
        assert_eq!((s.width, s.height, s.rgba.len()), (48, 36, 48 * 36 * 4));
        assert_eq!(s, pattern(), "a still already head-sized scales 1:1");
    }

    #[test]
    fn head_box_shows_the_still_and_the_bar_continues() {
        let still = pattern();
        let hook = Hook(Some(still.clone()), None);
        let st = one_clip(Kind::Video, Clip::new(SourceId(0), 0, 11, 2)); // STRIATHUMBNAILSMORE (SR949): an 86 px body (< 2 heads): head-only, the bar right of it
        let l = Layout::of(320, 160, &st);
        let buf = paint_in(&st, l, Order::Rgba, None, None, Some(&hook));
        let (bx, by) = (l.x_of(2) + 1, l.row_y(0) + 2);
        let mut matched = 0;
        for y in 0..36 {
            for x in 0..48 {
                let i = ((y * 48 + x) * 4) as usize;
                assert_eq!(px(&buf, l.w, bx + x, by + y), [still.rgba[i], still.rgba[i + 1], still.rgba[i + 2], still.rgba[i + 3]], "head pixel {x},{y}");
                matched += 1;
            }
        }
        let bar = clip_colour(0, Kind::Video);
        for y in by..by + 36 {
            assert_eq!(px(&buf, l.w, bx + 48, y), bar, "the colour bar continues right of the box");
        }
        let bgra = paint_in(&st, l, Order::Bgra, None, None, Some(&hook));
        assert!(buf.chunks(4).zip(bgra.chunks(4)).all(|(a, b)| a == [b[2], b[1], b[0], b[3]]), "the BGRA paint is the same picture");
        std::println!("striathumbnails: head box 48x36 matched={matched} fnv={:016x}", fnv1a(&buf));
    }

    #[test]
    fn head_none_and_audio_unchanged() {
        let st = one_clip(Kind::Video, Clip::new(SourceId(0), 0, 50, 0));
        let l = Layout::of(320, 160, &st);
        let none = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(paint_in(&st, l, Order::Rgba, None, None, Some(&Hook(None, None))), none, "no still: the body as before");
        // the audio body under a hook holding BOTH a still and SR827's ramp table is SR827's golden: no head on audio
        let ramp = Peaks { per_sec: PEAKS_PER_SEC, buckets: (0..200u32).map(|i| (i * 37 % 256) as u8).collect(), chans: Vec::new(), lod: Vec::new() };
        let a = one_clip(Kind::Audio, Clip::new(SourceId(0), 0, 50, 0));
        let la = Layout::of(320, 160, &a);
        let wave = paint_in(&a, la, Order::Rgba, None, None, Some(&Hook(Some(pattern()), Some(ramp))));
        assert_eq!(alloc::format!("{:016x}", fnv1a(&wave)), "923f68ef86d1a44d", "the audio body equals the STRIAWAVEFORM golden");
    }

    #[test]
    fn head_narrow_clip_stays_inside_its_body() {
        let hook = Hook(Some(pattern()), None);
        // a 3-tick clip at zoom 8: a 22 px body, narrower than the 48 px still
        let st = one_clip(Kind::Video, Clip::new(SourceId(0), 0, 3, 4));
        let l = Layout::of(320, 160, &st);
        let none = paint_in(&st, l, Order::Rgba, None, None, None);
        let buf = paint_in(&st, l, Order::Rgba, None, None, Some(&hook));
        let (x0, x1) = (l.x_of(4) + 1, l.x_of(7) - 1);
        let (y0, y1) = (l.row_y(0) + 2, l.row_y(0) + ROW_H as i64 - 2);
        let mut inside = 0;
        for y in 0..l.h as i64 {
            for x in 0..l.w as i64 {
                let (a, b) = (px(&buf, l.w, x, y), px(&none, l.w, x, y));
                if x >= x0 && x < x1 && y >= y0 && y < y1 {
                    inside += (a != b) as usize;
                } else {
                    assert_eq!(a, b, "a head pixel at {x},{y} outside the body");
                }
            }
        }
        assert_eq!(inside as i64, (x1 - x0) * (y1 - y0), "the whole narrow body is the head");
        // the body shows the still's centre columns (Fill's centred crop)
        let still = pattern();
        let c0 = ((48 - (x1 - x0)) / 2) as usize;
        let i = c0 * 4;
        assert_eq!(px(&buf, l.w, x0, y0), [still.rgba[i], still.rgba[i + 1], still.rgba[i + 2], still.rgba[i + 3]], "the centre crop");
        std::println!("striathumbnails: narrow body {}x{} px all head, none outside", x1 - x0, y1 - y0);
    }
}

// ---- STRIAMARKERS (LEDGER SR835): the named markers on the ruler (named tail block) ----
// Each marker in view paints from [`paint_in`]'s ruler arm: a down-pointing triangle at the ruler's top (rows `ruler_y ..
// ruler_y + MARKER_W + 1`, inside the ruler band) in the named [`MARKER`] colour, and its name through the [`Text`] hook
// (the labels' style and ink) beside it. Both faces paint it (the host face and the kernel Player's view band); a timeline
// with no marker paints byte-identical.

/// STRIAMARKERS (SR835): a marker's colour (the editor table's; NLE6VIEW-TOKENS owes palette_core).
pub const MARKER: [u8; 4] = [0xff, 0x9a, 0x30, 255];
/// STRIAMARKERS (SR835): the marker triangle's half width (px); it is `MARKER_W + 1` rows tall.
pub const MARKER_W: i64 = 4;

/// STRIAMARKERS (SR835): the markers over the ruler band of `l`.
fn paint_markers(c: &mut Canvas, l: Layout, tl: &Timeline, labels: &mut Option<&mut dyn Text>) {
    let (ry, w) = (l.ruler_y as i64, l.w as i64);
    for m in &tl.markers {
        let x = l.x_of(m.at); paint_marker_range(c, l, m, w); // STRIAMARKERJUMPKEYSNEXT (SR984): a range marker's bar, before the off-view skip (file tail)
        if x + MARKER_W < 0 || x - MARKER_W >= w {
            continue;
        }
        for k in 0..=MARKER_W {
            c.rect(x - (MARKER_W - k), ry + k, x + (MARKER_W - k) + 1, ry + k + 1, marker_rgba(m.colour)); // STRIAMARKERJUMPKEYSNEXT (SR984): the marker's colour (file tail)
        }
        if let Some(text) = labels.as_mut() {
            text.text(c, &m.name, (x + MARKER_W + 2) as f32, ry as f32 + 9.0, ((x + MARKER_W + 1) as i32, w as i32));
        }
    }
}

#[cfg(test)]
mod striamarkers_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// STRIAMARKERS M3: at 320x160 a marker at tick 5 changes pixels only inside the ruler band (`ruler_y..tracks_y`):
    /// none outside, some inside, the triangle's apex column at the ruler's top in MARKER.
    #[test]
    fn striamarkers_marker_paints_only_in_the_ruler() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(a, 0, 10, 10)];
        }
        let plain = EditorState::new(tl.clone());
        let marked = EditorState::new(tl.mark(5, "M1").unwrap());
        let (w, h) = (320u32, 160u32);
        let l = Layout::of(w, h, &marked);
        let (a, b) = (paint(&plain, w, h, Order::Rgba, None, None), paint(&marked, w, h, Order::Rgba, None, None));
        let (mut inside, mut outside) = (0usize, 0usize);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = (y * w as usize + x) * 4;
                if a[i..i + 4] != b[i..i + 4] {
                    if (l.ruler_y as usize..l.tracks_y as usize).contains(&y) { inside += 1 } else { outside += 1 }
                }
            }
        }
        assert_eq!(outside, 0, "a marker paints nothing outside the ruler");
        assert!(inside > 0, "the marker shows on the ruler");
        let (x, y) = (l.x_of(5) as usize, l.ruler_y as usize);
        assert_eq!(b[(y * w as usize + x) * 4..(y * w as usize + x) * 4 + 4], MARKER);
        assert_eq!(inside as i64, (0..=MARKER_W).map(|k| 2 * (MARKER_W - k) + 1).sum::<i64>(), "the triangle alone (labels off)");
    }
}

// ---- STRIARIPPLETRIM (LEDGER SR850): the ripple variant of the edge drag (named tail block) ----
// A press with shift (and not the slip modifier) on the primary's drawn trim handle begins the same TrimIn / TrimOut drag
// with `ripple` set; `Drag::finish` commits it as ONE `EditorState::ripple_trim` (the later clips of that track follow; one
// undo step) and `Drag::shown` previews it (finish on a scratch state). Snapping is the plain trim's (`snap_delta` unchanged).

#[cfg(test)]
mod ripple_drag_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// NLEFXA 0..10 at 0, 10..20 at 10, 20..30 at 20 (three butted clips), a 40-tick source, the view band `Role::Tracks`
    /// 320x56; clip `sel` selected.
    fn ripple_fixture(sel: usize) -> (Timeline, EditorState, Layout, f64, f64) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 20)];
        let mut st = EditorState::new(tl.clone());
        st.select(0, sel).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        (tl, st, l, z, y)
    }

    /// A twin editor's `rtrim` word on clip `sel` of `tl` (THE ripple op by its verb).
    fn rtrim_twin(tl: &Timeline, sel: usize, word: &str) -> (Result<(), EditError>, Timeline) {
        let mut twin = EditorState::new(tl.clone());
        twin.select(0, sel).unwrap();
        let r = twin.verb(word).unwrap();
        (r, twin.timeline)
    }

    /// STRIARIPPLETRIM (SR850) M3: shift on clip 0's out handle dragged -3 ticks is a ripple TrimOut: the preview
    /// (`Drag::shown`) equals the committed timeline, clip 0 ends at 7 and clips 1 and 2 each move -3 (to 7 and 17), the
    /// twin of `rtrim out -3`; ONE undo restores all three clips.
    #[test]
    fn shift_on_the_out_handle_ripples() {
        let (tl, mut st, l, z, y) = ripple_fixture(0);
        let x = l.x_of(10) as f64 - 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, true, false, false).unwrap();
        assert_eq!((d.kind, d.idx, d.ripple), (DragKind::TrimOut, 0, true));
        d.update(&st, x - 3.0 * z, y);
        assert_eq!((d.delta, d.guide), (-3, None));
        let want = tl.ripple_trim_out(0, 0, 7).unwrap();
        assert_eq!(d.shown(&st).map(|s| s.timeline), Some(want.clone()), "the preview is the ripple");
        assert_eq!(st.timeline, tl, "nothing committed before the release");
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, want);
        let ats: Vec<i64> = st.timeline.tracks[0].clips.iter().map(|c| c.at).collect();
        assert_eq!((st.timeline.tracks[0].clips[0].end(), ats), (7, alloc::vec![0, 7, 17]));
        assert_eq!(rtrim_twin(&tl, 0, "rtrim out -3"), (Ok(()), want));
        assert_eq!(st.undo_depth(), 1);
        assert!(st.undo());
        assert_eq!(st.timeline, tl, "one undo restores all three");
    }

    /// STRIARIPPLETRIM (SR850) M3: the same drag without shift is the plain TrimOut: clips 1 and 2 stay (a gap opens).
    #[test]
    fn plain_out_handle_leaves_the_gap() {
        let (tl, mut st, l, z, y) = ripple_fixture(0);
        let x = l.x_of(10) as f64 - 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.ripple), (DragKind::TrimOut, false));
        d.update(&st, x - 3.0 * z, y);
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, tl.trim_out(0, 0, 7).unwrap());
        let ats: Vec<i64> = st.timeline.tracks[0].clips.iter().map(|c| c.at).collect();
        assert_eq!(ats, alloc::vec![0, 10, 20], "the neighbours stay");
    }

    /// STRIARIPPLETRIM (SR850) M3: shift on clip 1's in handle dragged +3 ticks is a ripple TrimIn: clip 1 KEEPS its head
    /// (at 10) with its source in at 13, its out edge and clip 2 move -3 (clip 2 to 17), clip 0 is untouched; `rtrim in 3`.
    #[test]
    fn shift_on_the_in_handle_ripples_keeping_the_head() {
        let (tl, mut st, l, z, y) = ripple_fixture(1);
        let x = l.x_of(10) as f64 + 1.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, true, false, false).unwrap();
        assert_eq!((d.kind, d.idx, d.ripple), (DragKind::TrimIn, 1, true));
        d.update(&st, x + 3.0 * z, y);
        assert_eq!(d.delta, 3);
        let shown = d.shown(&st).map(|s| s.timeline);
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(shown, Some(st.timeline.clone()), "the preview equals the commit");
        let c = &st.timeline.tracks[0].clips;
        assert_eq!((c[0], c[1].at, c[1].src_in, c[1].end(), c[2].at), (tl.tracks[0].clips[0], 10, 13, 17, 17));
        assert_eq!(rtrim_twin(&tl, 1, "rtrim in 3"), (Ok(()), st.timeline.clone()));
        assert_eq!(st.undo_depth(), 1);
    }

    /// STRIARIPPLETRIM (SR850) M3: the moving edge snaps exactly as a plain trim's: the playhead at 6, the out edge dragged
    /// to 3 px right of `x_of(6)` snaps (delta -4, the guide at 6); with the no-snap modifier the raw delta (-3) stands.
    #[test]
    fn ripple_snaps_and_alt_unsnaps() {
        let (tl, mut st, l, _z, y) = ripple_fixture(0);
        st.seek(6);
        let x = l.x_of(10) as f64 - 2.0;
        let to = x - 29.0;
        let mut d = Drag::begin_with(&mut st.clone(), l, x, y, true, false, false).unwrap();
        d.update(&st, to, y);
        assert_eq!((d.ripple, d.delta, d.guide), (true, -4, Some(6)));
        let mut n = Drag::begin_with(&mut st.clone(), l, x, y, true, true, false).unwrap();
        n.update(&st, to, y);
        assert_eq!((n.ripple, n.snap, n.delta, n.guide), (true, false, -3, None));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, tl.ripple_trim_out(0, 0, 6).unwrap());
    }

    /// STRIARIPPLETRIM (SR850) M3: a ripple past the source's end (clip 2's out 30 dragged +11 on a 40-tick source) is
    /// refused by name (`OutOfSource`): no preview, and the timeline and undo depth do not move.
    #[test]
    fn ripple_past_the_source_is_refused() {
        let (tl, mut st, l, z, y) = ripple_fixture(2);
        let x = l.x_of(30) as f64 - 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, true, true, false).unwrap();
        d.update(&st, x + 11.0 * z, y);
        assert_eq!((d.kind, d.ripple, d.delta), (DragKind::TrimOut, true, 11));
        assert!(d.shown(&st).is_none(), "a refused ripple previews nothing");
        assert_eq!(d.finish(&mut st), Err(EditError::OutOfSource));
        assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    }

    /// STRIARIPPLETRIM (SR850) M3: a dissolve on the 0/1 cut: the ripple drag of clip 0's out by -3 does exactly what the
    /// `rtrim out -3` word does (the ripple op shifts the transition with the cut: it sits on the moved cut at 7).
    #[test]
    fn ripple_at_a_transitioned_cut_is_the_rtrim() {
        let (tl0, _, l, z, y) = ripple_fixture(0);
        let tl = tl0.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut st = EditorState::new(tl.clone());
        st.select(0, 0).unwrap();
        let x = l.x_of(10) as f64 - 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, true, true, false).unwrap();
        d.update(&st, x - 3.0 * z, y);
        assert_eq!(d.delta, -3);
        let r = d.finish(&mut st);
        let (tr, twin) = rtrim_twin(&tl, 0, "rtrim out -3");
        assert_eq!((r, &st.timeline), (tr, &twin), "the drag is the word");
        assert_eq!(r, Ok(()));
        assert_eq!(st.timeline.tracks[0].transitions.iter().map(|t| t.at).collect::<Vec<_>>(), alloc::vec![7], "on the moved cut");
    }

    /// STRIARIPPLETRIM (SR850) M3: shift with the slip modifier on the handle keeps today's meaning (the edge block is skipped:
    /// the body's slip, additive); never a ripple.
    #[test]
    fn shift_slip_on_the_handle_keeps_the_slip() {
        let (_tl, mut st, l, _z, y) = ripple_fixture(0);
        let x = l.x_of(10) as f64 - 2.0;
        let d = Drag::begin_with(&mut st, l, x, y, true, false, true).unwrap();
        assert_eq!((d.kind, d.ripple, d.additive), (DragKind::Slip, false, true));
    }
}

// ---- STRIAAUDIOCROSSFADE (LEDGER SR860): the explicit audio crossfade's bracket (named tail block) ----
// Every explicit audio crossfade (`Timeline::audio_xfades`, NLEXFADEPOWER's record) paints as a bracket in its audio row's
// foot band, on THE transition widget's geometry (`Layout::transition_rect`), with the two weights of THE curve
// (`schedule::xfade_weight`: rising and falling) plotted inside it, so equal-power and linear read apart. Only explicit
// records paint: a crossfade a video transition implies is already the video widget, and every existing golden holds no
// explicit record (byte-identical).

/// The brackets of every explicit audio crossfade on a visible row.
fn paint_audio_xfades(c: &mut Canvas, l: Layout, st: &EditorState, labels: &mut Option<&mut dyn Text>) { // STRIAXFADEMORE (SR980): and the painter's labels, for the curve's name
    use crate::schedule::{ENV_ONE, xfade_weight};
    for x in st.timeline.audio_xfades.iter().filter(|x| x.track < l.rows) {
        let (x0, y0, x1, y1) = l.xfade_rect(x); // STRIAXFADETHREE (SR9023): the bracket's one geometry, the hit's too (file tail)
        if x1 <= 0 || x0 >= l.w as i64 {
            continue;
        }
        c.rect(x0, y0, x1, y1, TRANS_FILL);
        c.frame(x0, y0, x1, y1, TRANS); paint_xfade_name(c, labels, x.curve, (x0, y0, x1)); // STRIAXFADEMORE (SR980): the bracket names its curve (file tail)
        let (span, h) = ((x1 - x0 - 2).max(1), y1 - y0 - 3);
        for px in x0 + 1..x1 - 1 {
            let p = ((px - x0 - 1) * ENV_ONE as i64 / span) as u32;
            for w in [xfade_weight(x.curve, p), xfade_weight(x.curve, ENV_ONE - p)] {
                let py = y1 - 2 - w as i64 * h / ENV_ONE as i64;
                c.rect(px, py, px + 1, py + 1, TRANS);
            }
        }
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

// ---- STRIAGRADEFACE (LEDGER SR899): a graded clip's badge on its body (named tail block) ----
// Every clip whose SR869 grade is not identity carries a small badge: three 2 x 6 px stripes (R, G, B) at the body's top
// right, inside the end trim handle. A clip too narrow for it, or off the canvas, shows none; an identity grade paints no
// pixel, so every golden is byte-identical. The kernel Player grades a graded timeline too (vplay.rs `edl_grade`, SR992).

/// The badge's three stripes, left to right.
pub const GRADE_BADGE: [[u8; 4]; 3] = [[0xff, 0x50, 0x50, 255], [0x50, 0xe0, 0x50, 255], [0x50, 0x90, 0xff, 255]];

/// The badge's left edge and top for a clip body `x0..x1` on row top `y0`; `None` when the body is too narrow.
fn grade_badge_at(x0: i64, x1: i64, y0: i64) -> Option<(i64, i64)> {
    let bx = x1 - 1 - HANDLE_W - 7;
    if bx < x0 + 1 + HANDLE_W {
        return None;
    }
    Some((bx, y0 + 3))
}

/// [`paint_in`]'s badges: one per non-identity-graded clip on the layout's rows.
fn paint_grade_badges(c: &mut Canvas, l: Layout, st: &EditorState) {
    for (row, tr) in st.timeline.tracks.iter().enumerate().take(l.rows) {
        for clip in tr.clips.iter().filter(|c| c.grade != crate::Grade::IDENTITY) {
            let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
            if x1 <= 0 || x0 >= l.w as i64 {
                continue;
            }
            let Some((bx, by)) = grade_badge_at(x0, x1, l.row_y(row)) else { continue };
            for (i, k) in GRADE_BADGE.iter().enumerate() {
                let x = bx + 2 * i as i64;
                c.rect(x, by, x + 2, by + 6, *k);
            }
        }
    }
}

#[cfg(test)]
mod striagradeface_tests {
    use super::*;
    use crate::{Clip, Grade, Kind, Timeline};

    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
        EditorState::new(tl)
    }

    /// The badge paints only on a graded clip: graded-then-cleared paints byte-identical to never graded; graded, the
    /// canvas differs ONLY inside the badge's 6 x 6 rect, and each stripe carries its colour.
    #[test]
    fn striagradeface_badge_only_when_graded() {
        let (w, h) = (320u32, 160u32);
        let st = state();
        let plain = paint(&st, w, h, Order::Rgba, None, None);
        let g = Grade { brightness: 50, ..Grade::IDENTITY };
        let graded = EditorState::new(st.timeline.set_grade(0, 1, g).unwrap());
        let cleared = EditorState::new(graded.timeline.set_grade(0, 1, Grade::IDENTITY).unwrap());
        assert_eq!(paint(&cleared, w, h, Order::Rgba, None, None), plain);
        let px = paint(&graded, w, h, Order::Rgba, None, None);
        let l = Layout::of(w, h, &graded);
        let clip = graded.timeline.tracks[0].clips[1];
        let (bx, by) = grade_badge_at(l.x_of(clip.at), l.x_of(clip.end()), l.row_y(0)).expect("room for the badge");
        let at = |x: i64, y: i64| (y as usize * w as usize + x as usize) * 4;
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let i = at(x, y);
                if (bx..bx + 6).contains(&x) && (by..by + 6).contains(&y) {
                    assert_eq!(&px[i..i + 4], &GRADE_BADGE[((x - bx) / 2) as usize][..], "({x},{y})");
                } else {
                    assert_eq!(&px[i..i + 4], &plain[i..i + 4], "({x},{y})");
                }
            }
        }
    }
}

// ---- STRIAPANFACE (LEDGER SR897): the pan tick on an audio clip's body (named tail block) ----
// A 2 px x 4 px mark in [`TICK`] at the body's top edge, at the clip's pan along the body between its trim handles (centre
// at the body's middle, hard left / right a handle's width inside the ends). Painted only on an audio track and only when
// `pan_cq8 != 0`, so a centred clip paints exactly as before (every golden unchanged). The kernel Player paints it through
// this same painter: it shows the document's pan, though the kernel plays pan centred (NLE-PAN-KERNEL).
fn pan_tick(c: &mut Canvas, kind: Kind, clip: &crate::Clip, x0: i64, x1: i64, y0: i64) {
    if !matches!(kind, Kind::Audio) || clip.pan_cq8 == 0 || clip.pan_keys.n > 0 { // STRIAPANAUTOWRITE (SR9084): a keyed clip's pan is its curve, not the static tick
        return;
    }
    let half = pan_half(x0, x1); // STRIAPANNEXT (SR994): the one tick geometry, shared with the pan grip (file tail)
    let xm = (x0 + x1) / 2 + half * (clip.pan_cq8 as i64).clamp(-127, 127) / 127;
    c.rect(xm - 1, y0 + 2, xm + 1, y0 + 6, TICK);
}

// ---- STRIACROPFACE (LEDGER SR900): the crop badge on a cropped clip's body (named tail block) ----
/// STRIACROPFACE (SR900): the crop badge's glyph colour.
pub const CROP_BADGE: [u8; 4] = [0xff, 0xa0, 0x20, 255];
/// The crop glyph, 7x7 (bit 6 the leftmost column): two interlocking corners.
const CROP_GLYPH: [u8; 7] = [0x20, 0x7c, 0x24, 0x24, 0x24, 0x3f, 0x04];

/// A clip body `x0..x1` on the row at `y0` carrying `crop`: a 9x9 [`FIELD`] box at the body's top right (`x1 - 11 ..
/// x1 - 2`, `y0 + 3 .. y0 + 12`) holding [`CROP_GLYPH`] in [`CROP_BADGE`]. No crop, or a body under 16 px: nothing painted
/// (every golden stays byte-identical).
fn paint_crop_badge(c: &mut Canvas, crop: crate::Crop, x0: i64, x1: i64, y0: i64) {
    if crop == crate::Crop::NONE || x1 - x0 < 16 {
        return;
    }
    let (bx, by) = (x1 - 11, y0 + 3);
    c.rect(bx, by, bx + 9, by + 9, FIELD);
    for (dy, bits) in CROP_GLYPH.iter().enumerate() {
        for dx in 0..7i64 {
            if bits & (0x40 >> dx) != 0 {
                let (px, py) = (bx + 1 + dx, by + 1 + dy as i64);
                c.rect(px, py, px + 1, py + 1, CROP_BADGE);
            }
        }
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
    bin_range_word(tl, i, None) // STRIABINTHREE (SR9025): the whole reel is the range word's default (file tail)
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

// ---- STRIATRACKGAINSTEP (LEDGER SR901): the track gain readout badge beside the M / S badges (named tail block) ----
// A track whose gain is not unity, from the first shown row (`row0`), shows it at its row's left edge in SR837's badge geometry: a blue box right of the
// M / S badges it carries, the gain as [`db_text`] (`-6.0`, `+2.5`) in 3x5 pixel glyphs (no text hook is guaranteed:
// the kernel and the headless faces pass none). Every track at 0 dB: nothing is touched (every golden unchanged).

/// The track gain badge's colour (blue).
pub const TGAIN: [u8; 4] = [0x50, 0x90, 0xff, 255];
/// The readout glyphs, 3x5 (bit 2 the leftmost column), in the order of [`TGAIN_CHARS`].
const TGAIN_GLYPHS: [[u8; 5]; 13] = [
    [7, 5, 5, 5, 7], [2, 6, 2, 2, 7], [7, 1, 7, 4, 7], [7, 1, 7, 1, 7], [5, 5, 7, 1, 1], [7, 4, 7, 1, 7], [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1], [7, 5, 7, 5, 7], [7, 5, 7, 1, 7], [0, 0, 7, 0, 0], [0, 2, 7, 2, 0], [0, 0, 0, 0, 2],
];
const TGAIN_CHARS: &[u8; 13] = b"0123456789-+.";

/// A gain in centi-dB as its number of dB to the tenth: `+3.0`, `-3.5`, `0.0` (the tenth rounded half up on the
/// magnitude). THE rule: the host face's `db_words` adds the unit to it.
pub fn db_text(cdb: i32) -> alloc::string::String {
    let tenths = (cdb.unsigned_abs() + 5) / 10;
    let sign = if tenths == 0 { "" } else if cdb > 0 { "+" } else { "-" };
    alloc::format!("{sign}{}.{}", tenths / 10, tenths % 10)
}

fn paint_track_gains(c: &mut Canvas, l: Layout, tl: &Timeline) {
    if tl.tracks.iter().all(|t| t.gain_cdb == 0) {
        return;
    }
    for (row, tr) in tl.tracks.iter().enumerate().take(l.rows).skip(l.row0) { // STRIATRACKGAINROW0PAINT (SR10176): no gain badge for a row above the band, as the painter's rows (file tail)
        if tr.gain_cdb == 0 {
            continue;
        }
        let y0 = l.row_y(row);
        let x = 2 + (BADGE + 2) * (tr.muted as i64 + tr.solo as i64);
        let text = db_text(tr.gain_cdb);
        c.rect(x, y0 + 2, x + 3 + 4 * text.len() as i64, y0 + 2 + BADGE, TGAIN);
        for (i, ch) in text.bytes().enumerate() {
            let Some(g) = TGAIN_CHARS.iter().position(|&k| k == ch) else { continue };
            for (dy, bits) in TGAIN_GLYPHS[g].iter().enumerate() {
                for dx in 0..3i64 {
                    if bits & (4 >> dx) != 0 {
                        let (px, py) = (x + 2 + 4 * i as i64 + dx, y0 + 5 + dy as i64);
                        c.rect(px, py, px + 1, py + 1, FIELD);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod striatrackgainstep_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// Two audio tracks, the same reel's clip on each, 320x120.
    fn twins() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for _ in 0..2 {
            let t = tl.add_track(Kind::Audio);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        EditorState::new(tl)
    }

    #[test]
    fn striatrackgainstep_db_text_pins() {
        assert_eq!(db_text(-600), "-6.0");
        assert_eq!(db_text(250), "+2.5");
        assert_eq!(db_text(-350), "-3.5");
        assert_eq!(db_text(4), "0.0");
        assert_eq!(db_text(-14_400), "-144.0");
    }

    /// M3: A2 at -6 dB carries blue badge pixels on its row only, starting at x 2; with A2 also muted the box starts right
    /// of the M badge; back at 0 dB the canvas is byte-equal to the unity paint.
    #[test]
    fn striatrackgainstep_badge_paint() {
        let st0 = twins();
        let l = Layout::of(320, 120, &st0);
        let px0 = paint_in(&st0, l, Order::Rgba, None, None, None);
        let mut st = st0.clone();
        st.timeline = st.timeline.set_track_gain(1, -600).unwrap();
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        let at = |p: &[u8], x: i64, y: i64| -> [u8; 4] {
            let i = (y as usize * 320 + x as usize) * 4;
            [p[i], p[i + 1], p[i + 2], p[i + 3]]
        };
        let blue = |p: &[u8], row: usize| (0..60i64).flat_map(|x| (0..ROW_H as i64).map(move |y| (x, y))).filter(|&(x, y)| at(p, x, l.row_y(row) + y) == TGAIN).count();
        assert!(blue(&px, 1) > 0, "the gain badge on A2");
        assert_eq!(blue(&px, 0), 0, "no badge on the unity row");
        assert_eq!(at(&px, 2, l.row_y(1) + 2), TGAIN, "the box at the left edge");
        let mut muted = st.clone();
        muted.timeline = muted.timeline.set_track_flags(1, true, false).unwrap();
        let pm = paint_in(&muted, l, Order::Rgba, None, None, None);
        assert_eq!(at(&pm, 2, l.row_y(1) + 2), MUTE, "the M badge first");
        assert_eq!(at(&pm, 2 + BADGE + 2, l.row_y(1) + 2), TGAIN, "the gain box right of it");
        let mut off = st.clone();
        off.timeline = off.timeline.set_track_gain(1, 0).unwrap();
        assert_eq!(paint_in(&off, l, Order::Rgba, None, None, None), px0, "0 dB: the unity paint, byte for byte");
    }
}

// ---- STRIALINKTRIM (LEDGER SR910): the chain mark on a linked clip's body (named tail block) ----
// Every clip with a nonzero `group` whose body is at least 16 px wide carries two overlapping 1 px rings (5x4 px each,
// 3 px apart) at its top-right, in [`LINK`]; an unlinked clip paints nothing here, so every golden is unchanged. The
// host face and the kernel view band both reach it through [`paint_in`].
/// The chain mark's colour.
pub const LINK: [u8; 4] = [0x9a, 0xe6, 0xff, 255];

/// The chain mark of every linked clip in view (see the block comment).
fn paint_links(c: &mut Canvas, l: Layout, st: &EditorState) {
    for (row, track) in st.timeline.tracks.iter().enumerate() {
        let y0 = l.row_y(row);
        for clip in track.clips.iter().filter(|k| k.group != 0) {
            let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
            if x1 - x0 < 16 || x1 <= 0 || x0 >= l.w as i64 {
                continue;
            }
            let (xa, ya) = (x1 - 12, y0 + 4);
            c.frame(xa, ya, xa + 5, ya + 4, LINK);
            c.frame(xa + 3, ya, xa + 8, ya + 4, LINK);
        }
    }
}

// ---- STRIAPERFCANVASFILL (LEDGER SR919): one-pass canvas fill and the off-canvas band cull (named tail block) ----
// NLE-PERF-CANVAS-FILL: `paint_in` starts its canvas from BG in one pass ([`Canvas::filled`]) instead of a zero fill then
// a BG rect, and [`Canvas::rect`] fills its first row then copies it down ([`Canvas::fill_rows`]): the same bytes for every
// input. NLE-PERF-ROLE-CULL: a ruler or a track row whose band is wholly off the canvas ([`Layout::band_on`] false) runs no
// tick and shapes no label (the split Preview Surface puts both a band below the canvas). Byte identity of the cull rests
// on the label glyphs' rise: no glyph rises more than 9 px (ruler, baseline `ry + 9`) or 15 px (rows, baseline `y0 + 15`)
// above its baseline (the host's 11 px sans; the kernel's 7x16 cell rises 9, vplay.rs `LABEL_RISE`), so a label of a band
// starting at or below `h` painted nothing before. The kernel's `[nle] view labels=` then counts only the labels on its
// band. no_std + alloc only.

impl Canvas {
    /// A `w` x `h` canvas in `order` every pixel of which is `c` (one pass: no zero fill first).
    pub fn filled(w: u32, h: u32, order: Order, c: [u8; 4]) -> Canvas {
        let pen = Canvas { w: 0, h: 0, order, px: Vec::new() };
        let p = pen.put(c);
        Canvas { w, h, order, px: p.repeat(w as usize * h as usize) }
    }

    /// Fill columns `x0..x1` of rows `y0..y1` (already clamped to the canvas) with the in-order pixel `c`: the first row's
    /// span by one pixel and doubling copies, then that span copied to each later row.
    fn fill_rows(&mut self, x0: usize, x1: usize, y0: usize, y1: usize, c: [u8; 4]) {
        let span = x1.saturating_sub(x0) * 4;
        if span == 0 || y0 >= y1 {
            return;
        }
        let stride = self.w as usize * 4;
        let first = y0 * stride + x0 * 4;
        self.px[first..first + 4].copy_from_slice(&c);
        let mut done = 4;
        while done < span {
            let n = done.min(span - done);
            self.px.copy_within(first..first + n, first + done);
            done += n;
        }
        for y in y0 + 1..y1 {
            self.px.copy_within(first..first + span, y * stride + x0 * 4);
        }
    }
}

impl Layout {
    /// Whether the band `y0..y1` reaches any row of the canvas.
    pub fn band_on(&self, y0: i64, y1: i64) -> bool {
        y1 > 0 && y0 < self.h as i64
    }
}

#[cfg(test)]
mod striaperfcanvasfill_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// The rect loop as it was before SR919: one 4-byte write per pixel.
    fn rect_per_pixel(c: &mut Canvas, x0: i64, y0: i64, x1: i64, y1: i64, col: [u8; 4]) {
        let (x0, x1) = (x0.clamp(0, c.w as i64) as usize, x1.clamp(0, c.w as i64) as usize);
        let (y0, y1) = (y0.clamp(0, c.h as i64) as usize, y1.clamp(0, c.h as i64) as usize);
        let col = c.put(col);
        for y in y0..y1 {
            let row = y * c.w as usize * 4;
            for x in x0..x1 {
                c.px[row + x * 4..row + x * 4 + 4].copy_from_slice(&col);
            }
        }
    }

    #[test]
    fn striaperfcanvasfill_rect_matches_the_per_pixel_loop() {
        let rects: [(i64, i64, i64, i64); 10] = [
            (3, 4, 20, 9),
            (-5, -7, 6, 5),
            (30, 18, 60, 40),
            (12, 10, 4, 15),
            (8, 12, 8, 20),
            (5, 5, 6, 6),
            (0, 0, 37, 23),
            (-100, 2, 100, 3),
            (36, 0, 37, 23),
            (10, 22, 30, 50),
        ];
        for order in [Order::Rgba, Order::Bgra] {
            let mut a = Canvas::new(37, 23, order);
            let mut b = Canvas::new(37, 23, order);
            for (i, &(x0, y0, x1, y1)) in rects.iter().enumerate() {
                let col = [i as u8 * 20, 255 - i as u8 * 7, i as u8 * 3 + 1, 200 + i as u8];
                a.rect(x0, y0, x1, y1, col);
                rect_per_pixel(&mut b, x0, y0, x1, y1, col);
                assert_eq!(a.px, b.px, "rect {i} {:?} in {order:?}", (x0, y0, x1, y1));
            }
            a.frame(2, 3, 30, 20, SELECT);
            rect_per_pixel(&mut b, 2, 3, 30, 4, SELECT);
            rect_per_pixel(&mut b, 2, 19, 30, 20, SELECT);
            rect_per_pixel(&mut b, 2, 3, 3, 20, SELECT);
            rect_per_pixel(&mut b, 29, 3, 30, 20, SELECT);
            assert_eq!(a.px, b.px, "frame in {order:?}");
        }
    }

    #[test]
    fn striaperfcanvasfill_filled_is_new_then_rect() {
        for order in [Order::Rgba, Order::Bgra] {
            for (w, h) in [(37u32, 23u32), (1, 1), (0, 5), (5, 0)] {
                let mut want = Canvas::new(w, h, order);
                want.rect(0, 0, w as i64, h as i64, BG);
                let got = Canvas::filled(w, h, order, BG);
                assert_eq!((got.w, got.h, got.order), (w, h, order));
                assert_eq!(got.px, want.px, "{w}x{h} {order:?}");
            }
        }
    }

    struct Rec(Vec<alloc::string::String>);

    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, _: f32, _: f32, _: (i32, i32)) {
            self.0.push(alloc::string::String::from(s));
        }
    }

    /// `tracks` video tracks, each one clip of source A (0..20) and one of B (20..40).
    fn state(tracks: usize) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        let b = tl.add_source("B", 100);
        for row in 0..tracks {
            tl.add_track(Kind::Video);
            tl.tracks[row].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 20, 40, 20)];
        }
        EditorState::new(tl)
    }

    fn labels(st: &EditorState, l: Layout) -> (Vec<alloc::string::String>, Vec<u8>) {
        let mut rec = Rec(Vec::new());
        let px = paint_in(st, l, Order::Rgba, Some(&mut rec as &mut dyn Text), None, None);
        (rec.0, px)
    }

    #[test]
    fn striaperfcanvasfill_preview_role_shapes_no_label() {
        let st = state(2);
        let (got, px) = labels(&st, Layout::of_role(Role::Preview, 320, 90, &st));
        assert!(got.is_empty(), "the Preview Surface's ruler and rows are below the canvas: {got:?}");
        assert_eq!(px.len(), 320 * 90 * 4);
        let (whole, _) = labels(&st, Layout::of_role(Role::Whole, 320, 200, &st));
        assert!(whole.iter().any(|s| s == "00:00:00:00"), "{whole:?}");
        assert_eq!(whole.iter().filter(|s| *s == "A" || *s == "B").count(), 4, "{whole:?}");
    }

    #[test]
    fn striaperfcanvasfill_short_tracks_canvas_is_the_tall_ones_top() {
        let st = state(3);
        let (short, sp) = labels(&st, Layout::of_role(Role::Tracks, 320, 56, &st));
        let (tall, tp) = labels(&st, Layout::of_role(Role::Tracks, 320, 200, &st));
        assert_eq!(sp[..], tp[..320 * 56 * 4], "the short canvas is the tall one's first 56 rows");
        assert_eq!(short.iter().filter(|s| *s == "A" || *s == "B").count(), 2, "row 0 only: {short:?}");
        assert_eq!(tall.iter().filter(|s| *s == "A" || *s == "B").count(), 6, "{tall:?}");
        let ruler = |v: &[alloc::string::String]| v.iter().filter(|s| s.contains(':')).count();
        assert_eq!(ruler(&short), ruler(&tall));
    }
}

// ---- STRIAUNDOHISTORYDRAG (LEDGER SR912): a drag's undo entry named by its kind (named tail block) ----
// `Drag::finish` was the one commit road outside any verb, so its undo entry read `(unnamed)` in the history line. The
// public [`Drag::finish`] arms its kind's word through SR876's `EditorState::arm_word` (the ONE name store; an outer
// armed word wins) around the unchanged body (`finish_unnamed`), and disarms after. A marquee or a scrub commits
// nothing and has no word. Both faces (the host face's release, the kernel Player's drag) call this one fn.

impl DragKind {
    /// The word a drag of this kind names its undo entry with; `None` for the kinds that commit nothing.
    pub fn word(self) -> Option<&'static str> {
        match self {
            DragKind::TrimIn => Some("drag trim in"),
            DragKind::TrimOut => Some("drag trim out"),
            DragKind::TransitionIn => Some("drag transition in"),
            DragKind::TransitionOut => Some("drag transition out"),
            DragKind::Move => Some("drag move"),
            DragKind::Slip => Some("drag slip"),
            DragKind::Slide => Some("drag slide"),
            DragKind::XfadeIn => Some("drag crossfade in"), DragKind::XfadeOut => Some("drag crossfade out"), DragKind::Source => Some("drag source"), DragKind::GainEnv => Some("drag gain point"), DragKind::Pan | DragKind::PanPoint => Some("drag pan"), DragKind::OpacityKey => Some("drag opacity point"), // fold: the kinds siblings added
            DragKind::TrackGain => Some("drag track gain"), // STRIATRACKGAINDRAG (SR9987)
            DragKind::Marquee | DragKind::Scrub => None,
        }
    }
}

impl Drag {
    /// THE commit of the gesture: one `trim`, `move_selected` / `move_set` or marquee selection (a scrub commits nothing),
    /// its undo entry named by the drag's kind ([`DragKind::word`]).
    pub fn finish(&self, st: &mut EditorState) -> Result<(), EditError> {
        let armed = (if self.kind == DragKind::GainEnv { self.word_in(st) } else { self.word_on(st) }).map_or(false, |w| st.arm_word(&w)); // STRIACLIPGAINDRAGWORD (SR9994): a gain line drag names its gain (file tail); STRIAUNDOHISTMOVETRACK (SR9943): a move onto another row names its row (file tail); fold3 round three: the two word fns meet here, one per drag kind; STRIAHISTORYNAMES (SR9106): the word is owned (its delta); STRIAHISTORYRIPPLE (SR9072): the one word fn of a drag (file tail)
        let r = self.finish_unnamed(st);
        st.disarm_word(armed);
        r
    }
}

// ---- STRIALINKSLIDE (LEDGER SR927): a linked trim or slide drag excludes its mates' own edges from the snap (named tail block) ----
// A trim or slide of a linked clip carries every mate (`Timeline::linked`), so the mates' edges move with the drag just as
// the primary's do: `snap_delta` excludes them as it excludes the primary (and, for a slide, each mate's butted
// neighbours, as the primary's are excluded); otherwise a small drag snaps back to its mate's still edge (delta 0). A
// move of a linked set already excludes the whole set; group 0 has no mates, so the exclusion is unchanged there.
/// `exclude` grown, for a trim or slide drag of clip `idx` of `track`, by that clip's other link mates (a slide: and each
/// mate's butted neighbours on its own track); `exclude` unchanged for every other drag and for group 0.
fn link_exclude(st: &EditorState, kind: DragKind, track: usize, idx: usize, exclude: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut v = exclude.to_vec();
    if !matches!(kind, DragKind::TrimIn | DragKind::TrimOut | DragKind::Slide) {
        return v;
    }
    let tl = &st.timeline;
    for (k, j) in tl.mates(track, idx) {
        if (k, j) == (track, idx) {
            continue;
        }
        v.push((k, j));
        let Some(tr) = tl.tracks.get(k) else { continue };
        let Some(&m) = tr.clips.get(j) else { continue };
        if kind != DragKind::Slide {
            continue;
        }
        if let Some(p) = j.checked_sub(1).filter(|&i| tr.clips.get(i).is_some_and(|p| p.end() == m.at)) {
            v.push((k, p));
        }
        if tr.clips.get(j + 1).is_some_and(|n| n.at == m.end()) {
            v.push((k, j + 1));
        }
    }
    v
}
// ---- STRIAPERFDRAGSHOWN (LEDGER SR936): the drag preview kept until the drag or the state it reads changes (named tail block) ----

/// STRIAPERFDRAGSHOWN (SR936): [`Drag::shown`] kept across paints. The key is the drag and the five fields of the state
/// `shown` reads (`timeline`, `selection`, `set`, `playhead`, `zoom` with `squeeze`, as [`EditorState::scale`]), and for a Source drag the loaded `source` too ([`shown_source`], STRIADRAGSHOWNSOURCE SR10027); while they are equal the kept preview is handed out
/// (a refcount bump), else `Drag::shown` replays ONCE and the result (a refusal's `None` too) is kept. `replays` counts
/// the replays (the tests' witness, not a wall time). STRIADRAGSHOWNSCRUB (SR9985): a scrub keys on whether it moved, not its step or the playhead ([`shown_key`]).
#[derive(Debug, Default)]
pub struct DragShown {
    key: Option<(Drag, Timeline, Option<(usize, usize)>, Vec<(usize, usize)>, i64, (u32, u32), Option<crate::editor::SourceMon>)>, // STRIADRAGSHOWNSQUEEZE (SR10011): the scale, zoom and squeeze (file tail); STRIADRAGSHOWNSOURCE (SR10027): a Source drag's loaded source (file tail)
    shown: Option<alloc::sync::Arc<EditorState>>,
    pub replays: u64,
}

impl DragShown {
    /// The preview of `d` over `st` (`None`: no drag, nothing moved, or the op refuses). No drag drops what was kept.
    pub fn get(&mut self, d: Option<&Drag>, st: &EditorState) -> Option<alloc::sync::Arc<EditorState>> {
        let Some(d) = d else {
            self.clear();
            return None;
        };
        if let Some((kd, tl, sel, set, ph, zoom, src)) = &self.key {
            if *kd == shown_key(d) && *sel == st.selection && (*ph == st.playhead || d.scrub_tick().is_some() || d.shown_playhead_free()) && *zoom == st.scale() && *set == st.set && *tl == st.timeline && *src == shown_source(d, st) { // STRIADRAGSHOWNSCRUB (SR9985): a scrub's step and playhead are not key fields (file tail); STRIADRAGSHOWNSQUEEZE (SR10011): a squeeze step at equal zoom misses (file tail); STRIADRAGSHOWNSOURCE (SR10027): a source change during a source drag misses (file tail)
                return self.kept(d, st); // STRIADRAGSHOWNSCRUB (SR9985): a scrub hit takes the playhead (file tail)
            }
        }
        self.replays += 1;
        self.shown = d.shown(st).map(alloc::sync::Arc::new);
        self.key = Some((shown_key(d), st.timeline.clone(), st.selection, st.set.clone(), st.playhead, st.scale(), shown_source(d, st))); // STRIADRAGSHOWNSCRUB (SR9985): the normalised drag (file tail); STRIADRAGSHOWNSQUEEZE (SR10011): the scale kept (file tail); STRIADRAGSHOWNSOURCE (SR10027): the source kept (file tail)
        self.shown.clone()
    }
    /// Forget the kept preview (the next [`DragShown::get`] replays); `replays` is kept.
    pub fn clear(&mut self) {
        self.key = None;
        self.shown = None;
    }
}

#[cfg(test)]
mod striaperfdragshown_tests {
    use super::*;
    use crate::Clip;

    /// NLEFXA 0..20 at 0 and NLEFXA 20..30 at 20 (butted), a 40-tick source, the view band `Role::Tracks` 320x56.
    fn fixture() -> (EditorState, Layout, f64, f64) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(a, 20, 30, 20)];
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        (st, l, z, y)
    }

    /// STRIAPERFDRAGSHOWN (SR936) M3: one replay per (drag, state) value; a moved pointer and a fresh drag after none each
    /// replay once; a moved playhead replays only for a drag whose preview reads it (SR10228: a source drop, not a move,
    /// whose kept preview takes the new playhead); the kept preview is `Drag::shown`'s.
    #[test]
    fn striaperfdragshown_get_replays_once_per_drag_value() {
        let (mut st, l, z, y) = fixture();
        let x = l.x_of(25) as f64 + z / 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
        assert_eq!(d.kind, DragKind::Move);
        d.update(&st, x + 3.0 * z, y);
        let mut c = DragShown::default();
        let want = d.shown(&st).expect("the move previews");
        for _ in 0..3 {
            assert_eq!(c.get(Some(&d), &st).as_deref(), Some(&want));
        }
        assert_eq!(c.replays, 1, "three paints, one replay");
        d.update(&st, x + 4.0 * z, y);
        assert_eq!(c.get(Some(&d), &st).as_deref(), d.shown(&st).as_ref());
        assert_eq!(c.replays, 2, "the pointer moved");
        st.playhead = 5;
        let got = c.get(Some(&d), &st).expect("previews");
        assert_eq!((&*got, c.replays), (&d.shown(&st).unwrap(), 2), "SR10228: a move reads no playhead: the seek hits and the kept preview takes the playhead");
        let src = Drag { kind: DragKind::Source, ..d };
        assert_eq!(c.get(Some(&src), &st).as_deref(), src.shown(&st).as_ref());
        assert_eq!(c.replays, 3, "another drag replays");
        st.playhead = 7;
        assert_eq!(c.get(Some(&src), &st).as_deref(), src.shown(&st).as_ref());
        assert_eq!(c.replays, 4, "SR10228: a source drop places at the playhead, so for it the playhead is a key field");
        assert!(c.get(None, &st).is_none());
        assert_eq!(c.replays, 4, "no drag, no replay");
        assert!(c.get(Some(&d), &st).is_some());
        assert_eq!(c.replays, 5, "a released drag left nothing kept");
    }

    /// STRIAPERFDRAGSHOWN (SR936) M3: a refused slip (the first clip's source window past 0) is kept as `None`.
    #[test]
    fn striaperfdragshown_refused_op_is_cached() {
        let (mut st, l, z, y) = fixture();
        let x = l.x_of(5) as f64 + z / 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, true, true).unwrap();
        assert_eq!(d.kind, DragKind::Slip);
        d.update(&st, x - 3.0 * z, y);
        assert_eq!(d.delta, -3);
        let mut c = DragShown::default();
        assert!(c.get(Some(&d), &st).is_none());
        assert!(c.get(Some(&d), &st).is_none());
        assert_eq!(c.replays, 1, "the refusal is kept");
    }
}

// ---- STRIABINSCROLL (LEDGER SR939): the bin's row offset — clamp, offset hit, offset paint (named tail block) ----
// The bin's reach: rows past the canvas are reached by a first-shown row `top` (the face's wheel moves it). ONE shared
// offset, [`bin_offset`], feeds both [`bin_hit_from`] and [`paint_bin_from`], and both call STRIAPROJECTBIN's unchanged
// [`bin_hit`] / [`paint_bin`] on a canvas `off` px taller (the paint crops those rows off). `top` is clamped to the list
// ([`bin_clamp`]), so the last row sits at the canvas's bottom at most; `top` 0 paints `paint_bin`'s exact bytes.

/// The largest first-shown row on a bin canvas `h` px tall: the sources past the rows that fit whole (at least one).
pub fn bin_top_max(tl: &Timeline, h: u32) -> usize {
    tl.sources.len().saturating_sub((h / BIN_ROW_H).max(1) as usize)
}

/// `top` clamped to `0..=bin_top_max(tl, h)`.
pub fn bin_clamp(tl: &Timeline, h: u32, top: usize) -> usize {
    top.min(bin_top_max(tl, h))
}

/// THE bin's row offset (px) for a first-shown row `top`: what the paint and the hit both shift by.
pub fn bin_offset(top: usize) -> i64 {
    bin_row_y(top)
}

/// [`bin_hit`] with the rows shifted up by `top` (clamped): the source row under canvas point `(x, y)`.
pub fn bin_hit_from(tl: &Timeline, w: u32, h: u32, top: usize, x: f64, y: f64) -> Option<usize> {
    bin_hit_from_in(tl, w, h, top, x, y, None, None) // SR9837: the default view (the stored order), no reel facts
}

/// SR9837 (BINVIEW-UNWIRED threaded): [`bin_hit_from`] through SR9214's bin view `bv` and SR9187's reel `facts`, as [`bin_hit`] takes them.
pub fn bin_hit_from_in(tl: &Timeline, w: u32, h: u32, top: usize, x: f64, y: f64, bv: Option<&BinView>, facts: Option<&dyn Fn(crate::SourceId) -> Option<alloc::string::String>>) -> Option<usize> {
    if y < 0.0 {
        return None;
    }
    let off = bin_offset(bin_clamp(tl, h, top));
    bin_hit(tl, w, h.saturating_add(off as u32), x, y + off as f64, bv, facts)
}

/// [`paint_bin`] with the rows shifted up by `top` (clamped): painted `off` px taller, the first `off` rows dropped.
pub fn paint_bin_from(tl: &Timeline, w: u32, h: u32, top: usize, order: Order, labels: Option<&mut dyn Text>) -> Vec<u8> {
    paint_bin_from_in(tl, w, h, top, order, labels, None, None) // SR9837: no reel facts, the default view (paint_bin's exact bytes)
}

/// SR9837 (BINVIEW-UNWIRED threaded): [`paint_bin_from`] with SR9187's reel `facts` and SR9214's bin view `bv`, as [`paint_bin`] takes them.
pub fn paint_bin_from_in(tl: &Timeline, w: u32, h: u32, top: usize, order: Order, labels: Option<&mut dyn Text>, facts: Option<&dyn Fn(crate::SourceId) -> Option<alloc::string::String>>, bv: Option<&BinView>) -> Vec<u8> {
    let off = bin_offset(bin_clamp(tl, h, top)) as u32;
    if off == 0 {
        return paint_bin(tl, w, h, order, labels, facts, bv);
    }
    let mut px = paint_bin(tl, w, h.saturating_add(off), order, labels, facts, bv);
    px.drain(..off as usize * w as usize * 4);
    px
}

#[cfg(test)]
mod striabinscroll_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// A (on V1), B, C, D (on no track) at 25 fps: four rows.
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 50);
        tl.add_source("C", 25);
        tl.add_source("D", 30);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl
    }

    #[test]
    fn striabinscroll_top_clamps_to_the_list() {
        let tl = tl();
        let h = 2 * BIN_ROW_H;
        assert_eq!(bin_top_max(&tl, h), 2);
        assert_eq!(bin_clamp(&tl, h, 1), 1);
        assert_eq!(bin_clamp(&tl, h, 9), 2, "the last row sits at the bottom at most");
        assert_eq!(bin_top_max(&tl, 4 * BIN_ROW_H), 0, "every row fits: no scroll");
        assert_eq!(bin_top_max(&tl, 5), 3, "a canvas under one row still shows one");
        assert_eq!(bin_top_max(&Timeline::new(25), h), 0);
        assert_eq!(bin_offset(2), 2 * BIN_ROW_H as i64);
    }

    #[test]
    fn striabinscroll_hit_shifts_by_the_offset() {
        let tl = tl();
        let (w, h) = (120u32, 2 * BIN_ROW_H);
        for top in 0..3 {
            for i in 0..2 {
                let (x, y) = bin_point(i);
                assert_eq!(bin_hit_from(&tl, w, h, top, x, y), Some(i + top));
            }
        }
        assert_eq!(bin_hit_from(&tl, w, h, 0, 5.0, 5.0), bin_hit(&tl, w, h, 5.0, 5.0, None, None), "top 0 is bin_hit");
        assert_eq!(bin_hit_from(&tl, w, h, 9, 5.0, 5.0), Some(2), "top clamped");
        assert_eq!(bin_hit_from(&tl, w, h, 1, 5.0, -1.0), None);
        assert_eq!(bin_hit_from(&tl, w, h, 1, 5.0, h as f64), None, "past the canvas");
        assert_eq!(bin_hit_from(&tl, w, h, 1, w as f64, 5.0), None);
    }

    #[test]
    fn striabinscroll_paint_crops_the_shifted_rows() {
        let tl = tl();
        let (w, h) = (120u32, 2 * BIN_ROW_H);
        assert_eq!(paint_bin_from(&tl, w, h, 0, Order::Rgba, None), paint_bin(&tl, w, h, Order::Rgba, None, None, None), "top 0: byte-identical");
        for top in 1..3 {
            let got = paint_bin_from(&tl, w, h, top, Order::Rgba, None);
            assert_eq!(got.len(), (w * h * 4) as usize);
            let tall = paint_bin(&tl, w, h + top as u32 * BIN_ROW_H, Order::Rgba, None, None, None);
            assert_eq!(got.as_slice(), &tall[top * BIN_ROW_H as usize * w as usize * 4..]);
        }
        assert_eq!(paint_bin_from(&tl, w, h, 9, Order::Bgra, None), paint_bin_from(&tl, w, h, 2, Order::Bgra, None));
    }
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
// ---- STRIATHUMBNAILSMORE (LEDGER SR949): a wide video clip's filmstrip and tail (named tail block) ----
// A video clip body at least two heads wide shows more than its head: [`head_tiles`] (THE tile rule, read by BOTH this
// painter and the face's fill, Stria's `Thumbs::fill_strip`) lays the head ([`head_tick`]: `src_in`, `src_out - 1` reversed) at the body's left, the TAIL
// (the frame its last tick shows: `src_out - 1` at or below 1x) right-aligned, and between them a FILMSTRIP: a still every head-width px, each the frame under the tile's
// left column (anchored to the clip, so a scroll keeps the keys; a zoom changes them). The gap left of the tail stays the
// colour bar. A narrower body is SR839's head exactly. [`paint_strip`] blits every tile through SR839's unchanged
// [`paint_head`] (Fill, the crop, the off-canvas refusal per tile) via the same `thumb(src, src_tick)` hook; a tile whose
// still is not decoded yet keeps the bar. No hook or no head still: nothing (every golden and the kernel band unchanged).
// NLE-THUMBNAILS-RATE BUILT by STRIATHUMBSRATE SR9952 (a middle tick is SR829's `src_at` of the tile's left tick, the
// one line in `head_tiles`), NLE-THUMBNAILS-STRIP-CACHE (more visible tiles than the face's THUMB_CACHE re-decode each paint).

/// THE tile rule: the stills `(x, w, src_tick)` of a video clip body `x0..x1` whose head still is `sw` px wide at `zoom` px
/// per tick. `sw <= 0` or an empty body: none. A body narrower than `2 * sw`: the head alone, `(x0, min(sw, bw), head_tick(clip))`.
/// Otherwise the head `(x0, sw, head_tick(clip))`, middles `(x0 + k * sw, sw, src_at(at + min(k * sw / zoom, len - 1)))` for k = 1.. while
/// the tile ends at or before the tail's left, and the tail `(x1 - sw, sw, src_at(at + len - 1))`.
pub fn head_tiles(x0: i64, x1: i64, sw: i64, zoom: u32, clip: &crate::Clip) -> Vec<(i64, i64, i64)> {
    let bw = x1 - x0;
    if sw <= 0 || bw <= 0 {
        return Vec::new();
    }
    if bw < 2 * sw {
        return vec![(x0, sw.min(bw), head_tick(clip))]; // STRIATHUMBSREVERSE (SR10154): the frame the clip's first tick shows (file tail)
    }
    let (z, last) = (zoom.max(1) as i64, (clip.len() - 1).max(0));
    let mut tiles = vec![(x0, sw, head_tick(clip))]; // STRIATHUMBSREVERSE (SR10154): the frame the clip's first tick shows (file tail)
    let mut k = 1i64;
    while x0 + (k + 1) * sw <= x1 - sw {
        tiles.push((x0 + k * sw, sw, clip.src_at(clip.at + (k * sw / z).min(last)))); // STRIATHUMBSRATE (SR9952): the source tick under the tile's left column at the clip's rate; STRIATHUMBSREVERSE (SR10154): in played order, the forward arm dropped (file tail)
        k += 1;
    }
    tiles.push((x1 - sw, sw, clip.src_at(clip.at + last))); // STRIATHUMBSRATETAIL (SR10084): the frame the clip's last tick shows; STRIATHUMBSREVERSE (SR10154): in played order, the forward arm dropped (file tail)
    tiles
}

/// The video body's stills: the head still's ([`head_tick`]'s) width sets the tiles ([`head_tiles`] at the layout's zoom), each tile blitted by
/// [`paint_head`] into its own `x..x + w` slice of `body` with the clip's `src_in` set to the tile's tick. No head still: nothing.
pub fn paint_strip(c: &mut Canvas, l: &Layout, body: (i64, i64, i64, i64), clip: &crate::Clip, src: &dyn PeakSource) {
    let Some(sw) = src.thumb(clip.src, head_tick(clip)).map(|s| s.width as i64) else { return }; // STRIATHUMBSREVERSE (SR10154): the head key (file tail)
    let (x0, y0, x1, y1) = body;
    for (x, w, tick) in head_tiles(x0, x1, sw, l.zoom, clip) {
        paint_head(c, (x, y0, x + w, y1), &crate::Clip { src_in: tick, ..*clip }, src);
    }
}

#[cfg(test)]
mod strip_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};
    use alloc::collections::BTreeMap;

    /// A test hook: one distinct still per source tick (none for a tick it does not hold).
    struct PerTick(BTreeMap<i64, Still>);
    impl PeakSource for PerTick {
        fn peaks(&self, _src: SourceId) -> Option<&Peaks> {
            None
        }
        fn gain_q16(&self, _cdb: i32) -> i64 {
            65536
        }
        fn thumb(&self, _src: SourceId, src_tick: i64) -> Option<&Still> {
            self.0.get(&src_tick)
        }
    }

    /// A 48 x 36 still marked by `tick` in its blue channel.
    fn marked(tick: i64) -> Still {
        let (w, h) = (48u32, 36u32);
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(x * 5) as u8, (y * 7) as u8, (0x40 + tick) as u8, 255]);
            }
        }
        Still { width: w, height: h, rgba }
    }

    fn one_clip(clip: Clip) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![clip];
        EditorState::new(tl)
    }

    fn px(buf: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    fn box_is(buf: &[u8], w: u32, bx: i64, by: i64, s: &Still) -> bool {
        (0..s.height as i64).all(|y| (0..s.width as i64).all(|x| {
            let i = ((y * s.width as i64 + x) * 4) as usize;
            px(buf, w, bx + x, by + y) == [s.rgba[i], s.rgba[i + 1], s.rgba[i + 2], s.rgba[i + 3]]
        }))
    }

    #[test]
    fn strip_tiles_narrow_one_head_and_filmstrip() {
        let c = Clip::new(SourceId(0), 5, 55, 0);
        assert_eq!(head_tiles(10, 30, 48, 8, &c), alloc::vec![(10, 20, 5)], "narrower than the head: the cropped head");
        assert_eq!(head_tiles(10, 100, 48, 8, &c), alloc::vec![(10, 48, 5)], "under two heads: the head alone");
        assert!(head_tiles(10, 100, 0, 8, &c).is_empty() && head_tiles(10, 10, 48, 8, &c).is_empty());
        let mut want = alloc::vec![(17, 48, 5)];
        for k in 1..=6 {
            want.push((17 + 48 * k, 48, 5 + 6 * k));
        }
        want.push((367, 48, 54));
        assert_eq!(head_tiles(17, 415, 48, 8, &c), want, "head, six middles every 48 px (6 ticks), the tail at src_out - 1");
        // a 3-tick clip at zoom 1 over 300 px: the middle ticks clamp to the clip's last frame
        let short = Clip::new(SourceId(0), 0, 3, 0);
        let t = head_tiles(0, 300, 48, 1, &short);
        assert_eq!(t.len(), 6);
        assert!(t[1..].iter().all(|e| e.2 == 2), "middles and tail clamp to src_out - 1");
    }

    #[test]
    fn strip_paints_head_middles_tail_inside_the_body() {
        let mut m = BTreeMap::new();
        for t in [0i64, 6, 12, 18, 24, 30, 36, 49] {
            m.insert(t, marked(t));
        }
        let hook = PerTick(m);
        // a 50-tick clip at tick 2, zoom 8, on a 480 px canvas: body 17..415
        let st = one_clip(Clip::new(SourceId(0), 0, 50, 2));
        let l = Layout::of(480, 160, &st);
        let none = paint_in(&st, l, Order::Rgba, None, None, None);
        let buf = paint_in(&st, l, Order::Rgba, None, None, Some(&hook));
        let (x0, x1) = (l.x_of(2) + 1, l.x_of(52) - 1);
        let (y0, y1) = (l.row_y(0) + 2, l.row_y(0) + ROW_H as i64 - 2);
        assert_eq!((x0, x1), (17, 415));
        assert!(box_is(&buf, l.w, x0, y0, &marked(0)), "the head is src_in's still");
        assert!(box_is(&buf, l.w, x0 + 48, y0, &marked(6)), "the first middle is the frame 6 ticks in");
        assert!(box_is(&buf, l.w, x0 + 6 * 48, y0, &marked(36)), "the sixth middle");
        assert!(box_is(&buf, l.w, x1 - 48, y0, &marked(49)), "the tail is src_out - 1");
        let bar = clip_colour(0, Kind::Video);
        for y in y0..y1 {
            assert_eq!(px(&buf, l.w, x1 - 49, y), bar, "the gap left of the tail is the colour bar");
        }
        for y in 0..l.h as i64 {
            for x in 0..l.w as i64 {
                if !(x >= x0 && x < x1 && y >= y0 && y < y1) {
                    assert_eq!(px(&buf, l.w, x, y), px(&none, l.w, x, y), "a strip pixel at {x},{y} outside the body");
                }
            }
        }
        std::println!("striathumbnailsmore: body {x0}..{x1} head + 6 middles + tail, fnv={:016x}", fnv1a(&buf));
    }

    #[test]
    fn strip_missing_tiles_keep_the_bar_and_no_head_paints_nothing() {
        let st = one_clip(Clip::new(SourceId(0), 0, 50, 2));
        let l = Layout::of(480, 160, &st);
        let none = paint_in(&st, l, Order::Rgba, None, None, None);
        let mut m = BTreeMap::new();
        m.insert(49i64, marked(49));
        assert_eq!(paint_in(&st, l, Order::Rgba, None, None, Some(&PerTick(m))), none, "no head still: nothing, the tail neither");
        let mut m = BTreeMap::new();
        m.insert(0i64, marked(0));
        let buf = paint_in(&st, l, Order::Rgba, None, None, Some(&PerTick(m)));
        let (x0, x1, y0) = (l.x_of(2) + 1, l.x_of(52) - 1, l.row_y(0) + 2);
        assert!(box_is(&buf, l.w, x0, y0, &marked(0)));
        let bar = clip_colour(0, Kind::Video);
        assert!((x0 + 48..x1).all(|x| px(&buf, l.w, x, y0 + 10) == bar), "undecoded middles and tail keep the bar");
    }
}
// ---- STRIAMULTISELECTMORE (LEDGER SR950): the set toggle at a still release, the set dragged to another row (named tail block) ----
// `Drag.toggle` is set by `begin_with` when a shift-press lands on a clip already in the set; the face's still release
// calls [`Drag::release_still`], which takes that clip out (`EditorState::select_remove`: view-only, no commit). A
// shift-drag that moves keeps moving the whole set. A set's Move drag follows the row under the pointer (a track of the
// pressed clip's kind) and commits through `EditorState::move_set_track` (ONE commit, refused whole).
impl Drag {
    /// The press came up where it went down: a shift-press on a set member takes it out of the set. `true` when the set
    /// changed.
    pub fn release_still(&self, st: &mut EditorState) -> bool {
        self.toggle && !self.moved() && st.select_remove(self.track, self.idx)
    }
}

#[cfg(test)]
mod striamultiselectmore_tests {
    use super::*;
    use crate::Clip;

    /// V1: A 0..10 at 0, B 0..10 at 10; A1: A 0..20 at 0; V2 (row 2) empty; the set both V1 clips, primary V1's B; the
    /// tracks band of a 320x136 canvas (three rows).
    fn state() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.select_add(0, 1).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 136, &st);
        (st, l)
    }

    #[test]
    fn striamultiselectmore_drag_set_to_another_row() {
        let (mut st, l) = state();
        let tl0 = st.timeline.clone();
        let (x, y) = l.point(0, 15);
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.toggle, st.set.len()), (DragKind::Move, false, 2), "a press on a member keeps the set");
        let (_, y1) = l.point(1, 15);
        d.update(&st, x + 40.0, y1);
        assert_eq!((d.delta, d.to_track), (5, 0), "an audio row is not a video set's row");
        let (_, y2) = l.point(2, 15);
        d.update(&st, x + 40.0, y2);
        assert_eq!((d.delta, d.to_track, d.guide), (5, 2, None));
        let want = tl0.move_many_track(&[(0, 0), (0, 1)], 2, 5).unwrap();
        assert_eq!(d.shown(&st).map(|s| s.timeline), Some(want.clone()), "the preview");
        assert_eq!(st.timeline, tl0, "the preview commits nothing");
        assert!(!d.release_still(&mut st));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!((&st.timeline, st.undo_depth()), (&want, 1));
        assert_eq!(st.set, alloc::vec![(2, 0), (2, 1)]);
    }

    #[test]
    fn striamultiselectmore_shift_still_press_on_member_toggles() {
        let (mut st, l) = state();
        let (x, y) = l.point(0, 5);
        let d = Drag::begin_with(&mut st, l, x, y, true, false, false).unwrap();
        assert_eq!((d.kind, d.toggle, d.additive), (DragKind::Move, true, true));
        assert!(d.release_still(&mut st));
        assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), alloc::vec![(0, 1)]));
        assert_eq!(st.undo_depth(), 0);
        let (mut st, l) = state();
        let mut d = Drag::begin_with(&mut st, l, x, y, true, false, false).unwrap();
        d.update(&st, x + 40.0, y);
        assert!(d.moved());
        assert!(!d.release_still(&mut st), "a shift-drag from a member moves the set, it does not toggle");
        assert_eq!(st.set, alloc::vec![(0, 0), (0, 1)]);
        let (mut st, l) = state();
        st.select(0, 1).unwrap();
        let d = Drag::begin_with(&mut st, l, x, y, true, false, false).unwrap();
        assert!(!d.toggle, "a shift-press on a non-member adds it");
        assert!(!d.release_still(&mut st));
        assert_eq!(st.set, alloc::vec![(0, 0), (0, 1)]);
    }
}
// ---- STRIAROLLMORE (LEDGER SR954): the roll tool's drag (named tail block) ----
// No modifier and no hit region is free on the selected clip's edge zone, so a roll drag is a FACE TOOL: the host face
// passes its tool flag to [`Drag::rolled`] right after `Drag::begin_with` (whose signature the kernel calls, unchanged).
// A trim-handle drag whose cut has a butted neighbour becomes a roll of that cut: the out handle rolls the cut at the
// clip's out edge, the in handle rolls the previous clip's out cut (the drag is re-aimed at that clip, and `finish`'s
// re-select selects it). `Drag::finish` commits it as ONE `EditorState::roll_selected` (SR851's op), `Drag::shown`
// previews it, and the snap excludes both clips of the cut. No butted neighbour, a ripple or a slide: unchanged.
impl Drag {
    /// The drag as the roll tool sees it (`on`: the tool is on); unchanged when off or when the handle has no butted
    /// neighbour.
    pub fn rolled(self, st: &EditorState, on: bool) -> Drag {
        if !on || self.ripple || !matches!(self.kind, DragKind::TrimIn | DragKind::TrimOut) {
            return self;
        }
        let Some(tr) = st.timeline.tracks.get(self.track) else { return self };
        let Some(&c) = tr.clips.get(self.idx) else { return self };
        if self.kind == DragKind::TrimOut {
            return match tr.clips.get(self.idx + 1) {
                Some(b) if b.at == c.end() => Drag { roll: true, ..self },
                _ => self,
            };
        }
        match self.idx.checked_sub(1).and_then(|i| tr.clips.get(i).map(|a| (i, *a))) {
            Some((i, a)) if a.end() == c.at => Drag { kind: DragKind::TrimOut, idx: i, roll: true, ..self },
            _ => self,
        }
    }
    /// The clips a trim's moving edge does not snap to: the trimmed clip, and for a roll the butted next clip too.
    fn trim_exclude(&self) -> Vec<(usize, usize)> {
        let mut v = vec![(self.track, self.idx)];
        if self.roll {
            v.push((self.track, self.idx + 1));
        }
        v
    }
}

#[cfg(test)]
mod striarollmore_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// NLEFXA 0..10 at 0, 10..20 at 10, 20..30 at 20 (three butted clips), a 40-tick source, the view band `Role::Tracks`
    /// 320x56; clip `sel` selected.
    fn roll_fixture(sel: usize) -> (Timeline, EditorState, Layout, f64, f64) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 20)];
        let mut st = EditorState::new(tl.clone());
        st.select(0, sel).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        (tl, st, l, z, y)
    }

    /// STRIAROLLMORE (SR954) M3: the tool on, clip 0's out handle dragged +3 ticks (no snap) is a roll: the preview equals
    /// the commit, which equals `Timeline::roll(0, 0, 3)`; ONE undo restores. The tool off, the same drag is the plain trim.
    #[test]
    fn roll_tool_on_the_out_handle_rolls_the_cut() {
        let (tl, mut st, l, z, y) = roll_fixture(0);
        let x = l.x_of(10) as f64 - 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap().rolled(&st, true);
        assert_eq!((d.kind, d.idx, d.roll), (DragKind::TrimOut, 0, true));
        d.update(&st, x + 3.0 * z, y);
        assert_eq!(d.delta, 3);
        let shown = d.shown(&st).unwrap().timeline;
        d.finish(&mut st).unwrap();
        assert_eq!(st.timeline, tl.roll(0, 0, 3).unwrap());
        assert_eq!(shown, st.timeline);
        assert_eq!(st.undo_depth(), 1);
        assert!(st.undo());
        assert_eq!(st.timeline, tl);
        let (_, mut st, ..) = roll_fixture(0);
        let d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap().rolled(&st, false);
        assert_eq!((d.kind, d.roll), (DragKind::TrimOut, false));
    }

    /// STRIAROLLMORE (SR954) M3: the tool on, clip 1's IN handle is the previous clip's out cut: the drag is re-aimed at
    /// clip 0 (TrimOut, roll) and its -2 commit is `Timeline::roll(0, 0, -2)` with clip 0 selected.
    #[test]
    fn roll_tool_on_the_in_handle_rolls_the_previous_cut() {
        let (tl, mut st, l, z, y) = roll_fixture(1);
        let x = l.x_of(10) as f64 + 1.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap().rolled(&st, true);
        assert_eq!((d.kind, d.idx, d.roll), (DragKind::TrimOut, 0, true));
        d.update(&st, x - 2.0 * z, y);
        d.finish(&mut st).unwrap();
        assert_eq!(st.timeline, tl.roll(0, 0, -2).unwrap());
        assert_eq!(st.selection, Some((0, 0)));
    }

    /// STRIAROLLMORE (SR954) M3: the tool leaves alone a handle with no butted neighbour (clip 0's in, clip 2's out), a
    /// ripple (shift) and a slide (the slip modifier).
    #[test]
    fn roll_tool_leaves_gaps_ripple_and_slide() {
        let (_, mut st, l, _, y) = roll_fixture(0);
        let d = Drag::begin_with(&mut st, l, l.x_of(0) as f64 + 1.0, y, false, true, false).unwrap().rolled(&st, true);
        assert_eq!((d.kind, d.idx, d.roll), (DragKind::TrimIn, 0, false));
        let d = Drag::begin_with(&mut st, l, l.x_of(10) as f64 - 2.0, y, true, true, false).unwrap().rolled(&st, true);
        assert_eq!((d.kind, d.ripple, d.roll), (DragKind::TrimOut, true, false));
        let d = Drag::begin_with(&mut st, l, l.x_of(10) as f64 - 2.0, y, false, true, true).unwrap().rolled(&st, true);
        assert_eq!((d.kind, d.roll), (DragKind::Slide, false));
        let (_, mut st, l, _, y) = roll_fixture(2);
        let d = Drag::begin_with(&mut st, l, l.x_of(30) as f64 - 2.0, y, false, true, false).unwrap().rolled(&st, true);
        assert_eq!((d.kind, d.idx, d.roll), (DragKind::TrimOut, 2, false));
    }

    /// STRIAROLLMORE (SR954) M3: a roll's moving cut does not snap to the butted next clip's head (it is the cut itself)
    /// and still snaps to the playhead: the playhead at 13, the pointer 26 px (3.25 ticks, unsnapped +4) past the cut at
    /// 10 puts the edge 2 px from the playhead, so the delta snaps to +3.
    #[test]
    fn roll_snap_skips_its_own_cut_and_takes_the_playhead() {
        let (_, mut st, _, _, _) = roll_fixture(0);
        st.playhead = 13;
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        let x = l.x_of(10) as f64 - 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap().rolled(&st, true);
        assert_eq!(d.trim_exclude(), alloc::vec![(0, 0), (0, 1)]);
        d.update(&st, x + 3.25 * z, y);
        assert_eq!((d.delta, d.guide), (3, Some(13)));
    }
}
// ---- STRIARIPPLEMORE (LEDGER SR953): a ripple drag snaps the edge that moves (named tail block) ----
// A ripple trim keeps the clip's start, so the edge that MOVES on the timeline is its out edge: by `+delta` for a ripple
// TrimOut and by `-delta` for a ripple TrimIn (the in point eats the clip from inside). `snap_ripple` snaps that edge
// (the pointer's edit point of a ripple trim-in does not move on the timeline, SR850 snapped it), and the later clips of
// the track ride along with the edit, so their old edges are no snap targets; the other tracks and the playhead are.
// This supersedes SR850's "snapping is the plain trim's"; a plain trim snaps as before.

impl Drag {
    /// STRIARIPPLEMORE: snap a ripple trim's moving edge (`c.end()`, moving `s * dx` with `s` = +1 out / -1 in); a hit
    /// on target `t` sets `delta = s * (t - end)` and the guide at `t`.
    fn snap_ripple(&mut self, st: &EditorState, x: f64) {
        let l = self.layout;
        let Some(tr) = st.timeline.tracks.get(self.track) else { return };
        let Some(&c) = tr.clips.get(self.idx) else { return };
        let s: i64 = if self.kind == DragKind::TrimIn { -1 } else { 1 };
        let e = c.end();
        let riders: Vec<(usize, usize)> =
            tr.clips.iter().enumerate().filter(|&(i, n)| i == self.idx || n.at >= e).map(|(i, _)| (self.track, i)).collect();
        let ex = l.x_of(e) as f64 + s as f64 * (x - self.origin.0);
        if let Some(t) = snap_to(&l, &snap_targets(st, &self.all_riders(st, riders, c), true), ex) { // STRIARIPPLETHREE (SR9034): every track's riders under the ripple-all tool (file tail)
            self.delta = s * (t - e);
            self.guide = Some(t);
        }
    }
}

#[cfg(test)]
mod ripple_more_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// A 40-tick source, V1 0..10 at 0, 10..20 at 10, 20..30 at 20 (butted), the view band `Role::Tracks` 320x56 (8 px
    /// per tick, t0 0); clip `sel` selected; the y of row 0's centre.
    fn fixture(sel: usize) -> (Timeline, EditorState, Layout, f64) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 20)];
        let mut st = EditorState::new(tl.clone());
        st.select(0, sel).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let y = l.row_y(0) as f64 + ROW_H as f64 / 2.0;
        (tl, st, l, y)
    }

    /// STRIARIPPLEMORE (SR953) M3: shift on clip 1's in handle (x 81, tick 10) dragged +29 px (raw +3): the moving edge is
    /// the OUT edge 20 going left to x 131, 3 px from the playhead at 16, so it snaps there: delta +4 (the in point to 14,
    /// the end to 16), the guide at 16; the release is `ripple_trim_in(0, 1, 14)`.
    #[test]
    fn ripple_in_snaps_the_out_edge() {
        let (tl, mut st, l, y) = fixture(1);
        st.seek(16);
        let mut d = Drag::begin_with(&mut st.clone(), l, 81.0, y, true, false, false).unwrap();
        assert_eq!((d.kind, d.ripple), (DragKind::TrimIn, true));
        d.update(&st, 110.0, y);
        assert_eq!((d.delta, d.guide), (4, Some(16)));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, tl.ripple_trim_in(0, 1, 14).unwrap());
        assert_eq!((st.timeline.tracks[0].clips[1].end(), st.timeline.tracks[0].clips[2].at), (16, 16));
    }

    /// STRIARIPPLEMORE (SR953) M3: clip 0's out handle (x 78, tick 9) dragged +75 px (raw +10): the plain trim snaps the
    /// edge at x 155 to clip 1's end 20 (the guide at 20); the ripple does not (clip 1 and 2 ride along: no stale target),
    /// so its delta is the raw +10 with no guide, and the release is `ripple_trim_out(0, 0, 20)`.
    #[test]
    fn ripple_out_ignores_the_riders_edges() {
        let (tl, mut st, l, y) = fixture(0);
        let mut p = Drag::begin_with(&mut st.clone(), l, 78.0, y, false, false, false).unwrap();
        p.update(&st, 153.0, y);
        assert_eq!((p.kind, p.ripple, p.delta, p.guide), (DragKind::TrimOut, false, 10, Some(20)));
        let mut d = Drag::begin_with(&mut st.clone(), l, 78.0, y, true, false, false).unwrap();
        d.update(&st, 153.0, y);
        assert_eq!((d.kind, d.ripple, d.delta, d.guide), (DragKind::TrimOut, true, 10, None));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, tl.ripple_trim_out(0, 0, 20).unwrap());
    }

    /// STRIARIPPLEMORE (SR953) M3: the no-snap modifier still unsnaps a ripple: the first test's drag reads the raw +3
    /// with no guide, and the release is `ripple_trim_in(0, 1, 13)`.
    #[test]
    fn ripple_in_alt_unsnaps() {
        let (tl, mut st, l, y) = fixture(1);
        st.seek(16);
        let mut d = Drag::begin_with(&mut st.clone(), l, 81.0, y, true, true, false).unwrap();
        d.update(&st, 110.0, y);
        assert_eq!((d.ripple, d.snap, d.delta, d.guide), (true, false, 3, None));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, tl.ripple_trim_in(0, 1, 13).unwrap());
    }
}
// ---- STRIAZOOMFITMORE (LEDGER SR965): the view anchor rule (named tail block) ----
// THE rule both faces apply to a stored view origin (the host face's `Face.view`, the kernel Player's `Edit.view`: a
// wheel zoom's or a fit's `(t0, the playhead it was anchored at)`): the layout keeps that `t0` while the playhead is where
// it was anchored or inside the anchored view, else [`Layout::of`]'s page holding the playhead. `None`: unchanged.
impl Layout {
    /// This layout with the view `view` anchored, by the rule above.
    pub fn anchor(mut self, view: Option<(i64, i64)>, playhead: i64) -> Layout {
        if let Some((t0, at)) = view {
            let per = self.page(); // STRIAZOOMFITTHREE (SR9040): the squeeze, ticks per `zoom` px (file tail)
            if playhead == at || (t0..t0 + per).contains(&playhead) {
                self.t0 = t0;
            }
        }
        self
    }
}
// ---- STRIACROPMORE (LEDGER SR960): the crop drag on the preview (named tail block) ----
// NLE-CROP-DRAG: a press in the preview band within [`CROP_GRAB`] px of an edge of the picture rect `q` (the still letterboxed
// into the band: `Canvas::blit_fit`'s ONE geometry, `SizePolicy::Letterbox.place`; a corner takes two sides) begins a
// [`CropDrag`] when the primary is a video clip at the playhead that the schedule shows (`schedule::top`). A crop side is
// 1/1000 of the output frame (stria's `cropped` crops the frame placed at the output size), so the pointer maps through `q`
// exactly: each dragged side moves by its delta in 1/1000 of `q` (l / t with +x / +y, r / b with -x / -y), clamped 0..=999.
// While live the face paints [`CropDrag::shown`] (the clip uncropped) and [`paint_crop_drag`] (the dragged rect in
// [`CROP_BADGE`]); the release commits ONCE through `EditorState::crop_set` (every selected video clip's dragged sides by the
// same delta: SR900's step words with a free count). The kernel Player never builds one; the kernel Player crops it (SR9010).

/// STRIACROPMORE (SR960): how near (px) a press must come to an edge of the preview picture to grab it.
pub const CROP_GRAB: f64 = 6.0;

/// STRIACROPMORE (SR960): one crop drag on the preview picture (begun by a press, updated by moves, committed ONCE).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropDrag {
    pub track: usize,
    pub idx: usize,
    /// The picture rect in the preview band at the press (canvas px).
    pub q: yuv_core::scale::Rect,
    /// The sides grabbed: 1 left, 2 top, 4 right, 8 bottom.
    pub sides: u8,
    /// The press and the pointer now (canvas px).
    pub origin: (f64, f64),
    pub at: (f64, f64),
    /// The primary's crop at the press.
    pub crop0: crate::Crop,
}

impl CropDrag {
    /// A press at `(x, y)` on layout `l` whose preview still is `sw x sh`: a crop drag when the press is in the preview band
    /// within [`CROP_GRAB`] of the picture's edge and the primary is the video clip shown at the playhead; else `None`.
    pub fn begin(st: &EditorState, l: Layout, sw: u32, sh: u32, x: f64, y: f64) -> Option<CropDrag> {
        let (track, idx) = st.selection?;
        let clip = st.selected()?;
        if sw == 0 || sh == 0 || l.w == 0 || l.preview_h == 0 || x < 0.0 || y < 0.0 || x >= l.w as f64 || y >= l.preview_h as f64 {
            return None;
        }
        if st.timeline.tracks.get(track)?.kind != Kind::Video || !clip.covers(st.playhead) {
            return None;
        }
        if crate::schedule::top(&st.timeline, Kind::Video, st.playhead) != Some((track, idx)) {
            return None;
        }
        let q = crate::SizePolicy::Letterbox.place(sw as usize, sh as usize, l.w as usize, l.preview_h as usize).dst;
        let (x0, y0, x1, y1) = (q.x as f64, q.y as f64, (q.x + q.w) as f64, (q.y + q.h) as f64);
        if x < x0 - CROP_GRAB || x >= x1 + CROP_GRAB || y < y0 - CROP_GRAB || y >= y1 + CROP_GRAB {
            return None;
        }
        let near = |p: f64, e: f64| (p - e).abs() < CROP_GRAB;
        let mut sides = near(x, x0) as u8 | (near(y, y0) as u8) << 1 | (near(x, x1) as u8) << 2 | (near(y, y1) as u8) << 3;
        if sides & 5 == 5 {
            sides &= if (x - x0).abs() <= (x1 - x).abs() { !4 } else { !1 };
        }
        if sides & 10 == 10 {
            sides &= if (y - y0).abs() <= (y1 - y).abs() { !8 } else { !2 };
        }
        let sides = if sides == 0 { crop_move_sides(x, y, q, clip.crop) } else { sides }; if sides == 0 { // STRIACROPTHREE (SR9032): a press inside a cropped rect moves it (file tail)
            return None;
        }
        Some(CropDrag { track, idx, q, sides, origin: (x, y), at: (x, y), crop0: clip.crop })
    }
    /// The pointer is at `(x, y)`.
    pub fn update(&mut self, x: f64, y: f64) {
        self.at = (x, y);
    }
    /// Each side's change since the press, 1/1000 of the picture: `[l, t, r, b]` (0 for a side not grabbed).
    pub fn deltas(&self) -> [i32; 4] {
        let (dx, dy) = (self.at.0 - self.origin.0, self.at.1 - self.origin.1);
        let fx = math_core::round(dx * 1000.0 / self.q.w.max(1) as f64) as i32;
        let fy = math_core::round(dy * 1000.0 / self.q.h.max(1) as f64) as i32;
        let (fx, fy) = self.move_clamp(fx, fy); let on = |b: u8| self.sides & b != 0; // STRIACROPTHREE (SR9032): a move keeps the rect's size (file tail)
        [if on(1) { fx } else { 0 }, if on(2) { fy } else { 0 }, if on(4) { -fx } else { 0 }, if on(8) { -fy } else { 0 }]
    }
    /// The drag would change a side.
    pub fn moved(&self) -> bool {
        self.deltas() != [0; 4]
    }
    /// `c` with the dragged sides moved by [`CropDrag::deltas`], each clamped to 0..=999.
    pub fn apply(&self, c: crate::Crop) -> crate::Crop {
        let d = self.deltas();
        let s = |v: u16, d: i32| (v as i32 + d).clamp(0, 999) as u16;
        crate::Crop { l: s(c.l, d[0]), t: s(c.t, d[1]), r: s(c.r, d[2]), b: s(c.b, d[3]) }
    }
    /// The primary's crop as the drag stands.
    pub fn crop(&self) -> crate::Crop {
        self.apply(self.crop0)
    }
    /// The dragged crop's rect over the picture `q`: `(x0, y0, x1, y1)` canvas px.
    pub fn rect(&self) -> (i64, i64, i64, i64) {
        let c = self.crop();
        let (qx, qy, qw, qh) = (self.q.x as i64, self.q.y as i64, self.q.w as i64, self.q.h as i64);
        (qx + qw * c.l as i64 / 1000, qy + qh * c.t as i64 / 1000, qx + qw - qw * c.r as i64 / 1000, qy + qh - qh * c.b as i64 / 1000)
    }
    /// THE commit of the gesture: ONE `EditorState::crop_set` (nothing when nothing moved); `NoClip` when the primary changed.
    pub fn finish(&self, st: &mut EditorState) -> Result<(), EditError> {
        if !self.moved() {
            return Ok(());
        }
        if st.selection != Some((self.track, self.idx)) {
            return Err(EditError::NoClip);
        }
        st.crop_set(|c| self.apply(c))
    }
    /// The state the face paints while the drag is live: a scratch state (no undo stacks) with the clip uncropped.
    pub fn shown(&self, st: &EditorState) -> Option<EditorState> {
        let mut s = EditorState::new(st.timeline.set_crop(self.track, self.idx, crate::Crop::NONE).ok()?);
        s.selection = st.selection;
        s.set = st.set.clone();
        s.playhead = st.playhead;
        s.zoom = st.zoom;
        Some(s)
    }
}

/// STRIACROPMORE (SR960): the live crop drag's rect as a 1 px [`CROP_BADGE`] outline over the painted canvas; `None` (or a
/// canvas of another size) comes back untouched.
pub fn paint_crop_drag(px: Vec<u8>, l: Layout, order: Order, drag: Option<&CropDrag>) -> Vec<u8> {
    let Some(d) = drag else { return px };
    if px.len() != l.w as usize * l.h as usize * 4 {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    let (x0, y0, x1, y1) = d.rect();
    c.frame(x0, y0, x1.max(x0 + 1), y1.max(y0 + 1), CROP_BADGE);
    c.px
}

#[cfg(test)]
mod striacropmore_tests {
    use super::*;
    use crate::{Clip, Crop, Timeline};

    /// V1: A 0..20 at 0; A1: A 0..20 at 0; V1's clip selected, playhead 5; the preview band 320 x 90 over a 160 x 90 still,
    /// so the picture `q` is 160 x 90 at (80, 0).
    fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.playhead = 5;
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        (st, l)
    }

    #[test]
    fn striacropmore_left_edge_drag_commits_once() {
        let (mut st, l) = fixture();
        let mut d = CropDrag::begin(&st, l, 160, 90, 80.0, 45.0).expect("the left edge");
        assert_eq!((d.q, d.sides), (yuv_core::scale::Rect { w: 160, h: 90, x: 80, y: 0 }, 1));
        d.update(96.0, 45.0);
        assert_eq!(d.crop(), Crop { l: 100, t: 0, r: 0, b: 0 });
        assert_eq!(d.rect(), (96, 0, 240, 90));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!((st.timeline.tracks[0].clips[0].crop, st.undo_depth()), (Crop { l: 100, t: 0, r: 0, b: 0 }, 1));
        assert!(st.undo());
        assert_eq!(st.timeline.tracks[0].clips[0].crop, Crop::NONE);
    }

    #[test]
    fn striacropmore_corner_right_bottom_and_clamp() {
        let (mut st, l) = fixture();
        let mut d = CropDrag::begin(&st, l, 160, 90, 238.0, 88.0).expect("the bottom-right corner");
        assert_eq!(d.sides, 4 | 8);
        d.update(222.0, 79.0);
        assert_eq!(d.crop(), Crop { l: 0, t: 0, r: 100, b: 100 });
        d.update(260.0, 100.0);
        assert_eq!(d.crop(), Crop::NONE, "clamped at 0");
        assert!(d.moved());
        assert_eq!((d.finish(&mut st), st.undo_depth()), (Ok(()), 0), "no change commits nothing");
    }

    #[test]
    fn striacropmore_begin_refusals() {
        let (mut st, l) = fixture();
        assert!(CropDrag::begin(&st, l, 160, 90, 160.0, 45.0).is_none(), "off the edges");
        assert!(CropDrag::begin(&st, l, 160, 90, 20.0, 45.0).is_none(), "outside the picture");
        assert!(CropDrag::begin(&st, l, 160, 90, 80.0, 95.0).is_none(), "below the band");
        st.playhead = 30;
        assert!(CropDrag::begin(&st, l, 160, 90, 80.0, 45.0).is_none(), "the clip not at the playhead");
        st.playhead = 5;
        st.select(1, 0).unwrap();
        assert!(CropDrag::begin(&st, l, 160, 90, 80.0, 45.0).is_none(), "an audio primary");
        st.select(0, 0).unwrap();
        let v2 = st.timeline.add_track(Kind::Video);
        st.timeline.tracks[v2].clips = alloc::vec![Clip::new(crate::SourceId(0), 0, 20, 0)];
        assert!(CropDrag::begin(&st, l, 160, 90, 80.0, 45.0).is_none(), "a higher video track is shown");
        st.deselect();
        assert!(CropDrag::begin(&st, l, 160, 90, 80.0, 45.0).is_none(), "no selection");
    }

    #[test]
    fn striacropmore_paint_none_untouched_and_the_frame_inset() {
        let (st, l) = fixture();
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(paint_crop_drag(px.clone(), l, Order::Rgba, None), px, "no drag: byte-identical");
        let mut d = CropDrag::begin(&st, l, 160, 90, 80.0, 45.0).unwrap();
        d.update(96.0, 45.0);
        let shown = d.shown(&st).unwrap();
        assert_eq!((shown.undo_depth(), shown.selection), (0, st.selection));
        let out = paint_crop_drag(px.clone(), l, Order::Rgba, Some(&d));
        let at = |x: usize, y: usize| out[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4].to_vec();
        assert_eq!(at(96, 45), CROP_BADGE.to_vec());
        assert_eq!(at(239, 45), CROP_BADGE.to_vec());
        assert_eq!(at(150, 0), CROP_BADGE.to_vec());
        assert_eq!(at(150, 45), px[(45 * 320 + 150) * 4..(45 * 320 + 150) * 4 + 4].to_vec(), "inside untouched");
    }
}
// ---- STRIABINMORE (LEDGER SR976): the bin's scroll thumb (named tail block) ----
// When the sources overflow the bin canvas, a [`TICK`] thumb [`BIN_THUMB_W`] px wide at the canvas's right edge shows the
// shown rows' share of the list and where they sit ([`bin_thumb`], `top` clamped by SR939's `bin_clamp`). Paint only: a
// click on its column is the row's click (NLE-BIN-SCROLLBAR-DRAG owed). Every row fitting paints `paint_bin_from`'s exact
// bytes, so the default bin (the face sizes it to every row) is unchanged.

/// The scroll thumb's width (px) at the bin canvas's right edge.
pub const BIN_THUMB_W: i64 = 4;
/// The thumb's least height (px), so a long list still shows one.
pub const BIN_THUMB_MIN: i64 = 6;

/// The thumb's `(y0, y1)` on a bin canvas `h` px tall with first-shown row `top`: `None` when every row fits.
pub fn bin_thumb(tl: &Timeline, h: u32, top: usize) -> Option<(i64, i64)> {
    if bin_top_max(tl, h) == 0 {
        return None;
    }
    let (n, h) = (tl.sources.len() as i64, h as i64);
    let shown = (h / BIN_ROW_H as i64).max(1);
    let top = bin_clamp(tl, h as u32, top) as i64;
    let y0 = h * top / n;
    let y1 = (h * (top + shown) / n).max(y0 + BIN_THUMB_MIN).min(h);
    Some((y0.min(h - BIN_THUMB_MIN).max(0), y1))
}

/// [`paint_bin_from`] with the scroll thumb painted over the right edge when the rows overflow.
pub fn paint_bin_thumb(tl: &Timeline, w: u32, h: u32, top: usize, order: Order, labels: Option<&mut dyn Text>) -> Vec<u8> {
    paint_bin_thumb_in(tl, w, h, top, order, labels, None, None) // SR9837: no reel facts, the default view
}

/// SR9837 (BINVIEW-UNWIRED threaded): [`paint_bin_thumb`] through [`paint_bin_from_in`]'s reel `facts` and bin view `bv`.
pub fn paint_bin_thumb_in(tl: &Timeline, w: u32, h: u32, top: usize, order: Order, labels: Option<&mut dyn Text>, facts: Option<&dyn Fn(crate::SourceId) -> Option<alloc::string::String>>, bv: Option<&BinView>) -> Vec<u8> {
    let px = paint_bin_from_in(tl, w, h, top, order, labels, facts, bv);
    let Some((y0, y1)) = bin_thumb(tl, h, top) else { return px };
    let mut c = Canvas { w, h, order, px };
    c.rect(w as i64 - BIN_THUMB_W, y0, w as i64, y1, TICK);
    c.px
}

#[cfg(test)]
mod striabinmore_tests {
    use super::*;
    use crate::Timeline;

    /// Four sources A..D at 25 fps, none on a track.
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        for r in ["A", "B", "C", "D"] {
            tl.add_source(r, 25);
        }
        tl
    }

    fn px(c: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [c[i], c[i + 1], c[i + 2], c[i + 3]]
    }

    #[test]
    fn striabinmore_thumb_geometry() {
        let tl = tl();
        let h = 2 * BIN_ROW_H;
        assert_eq!(bin_thumb(&tl, 4 * BIN_ROW_H, 0), None, "every row fits: no thumb");
        assert_eq!(bin_thumb(&Timeline::new(25), h, 0), None);
        assert_eq!(bin_thumb(&tl, h, 0), Some((0, 18)), "two of four rows: half the canvas, at the top");
        assert_eq!(bin_thumb(&tl, h, 2), Some((18, 36)), "the last rows: at the bottom");
        assert_eq!(bin_thumb(&tl, h, 9), bin_thumb(&tl, h, 2), "top clamped");
        let mut long = Timeline::new(25);
        for i in 0..100 {
            long.add_source(&alloc::format!("R{i}"), 25);
        }
        let (y0, y1) = bin_thumb(&long, h, 0).unwrap();
        assert_eq!((y0, y1), (0, BIN_THUMB_MIN), "a long list keeps the least thumb");
        let (y0, y1) = bin_thumb(&long, h, 99).unwrap();
        assert_eq!((y0, y1), (h as i64 - BIN_THUMB_MIN, h as i64), "the least thumb stays on the canvas");
    }

    #[test]
    fn striabinmore_thumb_paints_only_on_overflow() {
        let tl = tl();
        let w = 120u32;
        let fit = 4 * BIN_ROW_H;
        assert_eq!(paint_bin_thumb(&tl, w, fit, 0, Order::Rgba, None), paint_bin_from(&tl, w, fit, 0, Order::Rgba, None), "no overflow: byte-identical");
        let h = 2 * BIN_ROW_H;
        for top in 0..3 {
            let base = paint_bin_from(&tl, w, h, top, Order::Rgba, None);
            let got = paint_bin_thumb(&tl, w, h, top, Order::Rgba, None);
            assert_eq!(got.len(), base.len());
            let (y0, y1) = bin_thumb(&tl, h, top).unwrap();
            for y in 0..h as i64 {
                let on = y >= y0 && y < y1;
                assert_eq!(px(&got, w, w as i64 - 1, y), if on { TICK } else { px(&base, w, w as i64 - 1, y) }, "top {top} y {y}");
                assert_eq!(px(&got, w, w as i64 - BIN_THUMB_W - 1, y), px(&base, w, w as i64 - BIN_THUMB_W - 1, y), "left of the thumb unchanged");
            }
        }
    }
}
// ---- STRIAXFADEMORE (LEDGER SR980): the crossfade bracket names its curve (named tail block) ----
// SR925 owed NLE-XFADE-CURVE-PAINT: the bracket plots its curve but never names it. With labels on, each explicit audio
// crossfade's bracket (drawn by `paint_audio_xfades`, THE `transition_rect`) names its curve (`Curve::word`: `equal` /
// `linear`) through the painter's `Text` hook, just above the bracket and clipped to its width. Labels off, or no explicit
// record: nothing is drawn, so every labels-off golden and every record-free paint is byte-identical.

/// The curve's word over a bracket `x0..x1` whose top is `y0`; nothing without labels.
fn paint_xfade_name(c: &mut Canvas, labels: &mut Option<&mut dyn Text>, curve: crate::Curve, (x0, y0, x1): (i64, i64, i64)) {
    if let Some(text) = labels.as_mut() {
        text.text(c, curve.word(), x0 as f32 + 2.0, y0 as f32 - 1.0, (x0 as i32, x1 as i32));
    }
}

// ---- STRIAROLLNEXT (LEDGER SR999): the roll tool's cue on the cuts a press would roll (named tail block) ----
// SR954's roll tool had no cue on the band (NLE-ROLL-TOOL-PAINT). The cue asks the press road itself: for the primary's
// drawn in and out handles it runs `Drag::begin_with` (THE press classification) on a probe state holding the same
// Timeline and selection, then SR954's `Drag::rolled` (THE roll predicate), and keeps the cut of every drag that rolls.
// So the cue marks exactly the cuts a press would roll: no second hit test, no second butted-neighbour rule, no Drag
// literal. The host face paints it only while its tool is on and no drag is live; off, the canvas is returned untouched,
// so every golden is byte-identical. The kernel band has no tool and never calls it.

/// STRIAROLLNEXT (SR999): the roll tool's cue over a cut a press would roll.
pub const ROLL_CUE: [u8; 4] = [0x40, 0xff, 0x90, 255];

/// STRIAROLLNEXT (SR999): the cuts `(track, tick)` a press on the primary's in / out handle would roll with the roll tool
/// on (none without a selection or a butted neighbour).
pub fn roll_cuts(st: &EditorState, l: Layout) -> Vec<(usize, i64)> {
    let (Some((track, idx)), Some(c)) = (st.selection, st.selected()) else { return Vec::new() };
    let mut probe = EditorState::new(st.timeline.clone());
    if probe.select(track, idx).is_err() {
        return Vec::new();
    }
    let y = (l.row_y(track) + l.row_h as i64 / 2) as f64;
    let mut v: Vec<(usize, i64)> = Vec::new();
    for x in [l.x_of(c.at) as f64, (l.x_of(c.end()) - 1) as f64] {
        let d = Drag::begin_with(&mut probe, l, x, y, false, true, false).map(|d| d.rolled(&probe, true));
        if let Some(d) = d.filter(|d| d.roll) {
            if let Some(a) = probe.timeline.tracks.get(d.track).and_then(|tr| tr.clips.get(d.idx)) {
                if !v.contains(&(d.track, a.end())) {
                    v.push((d.track, a.end()));
                }
            }
        }
    }
    v
}

/// STRIAROLLNEXT (SR999): the roll cue over a painted canvas: with `on`, a 4 px [`ROLL_CUE`] column straddling each of
/// [`roll_cuts`]' cuts over its row (the two clip edges that move together); off, `px` untouched.
pub fn paint_roll_cue(px: Vec<u8>, l: Layout, order: Order, st: &EditorState, on: bool) -> Vec<u8> {
    if !on {
        return px;
    }
    let cuts = roll_cuts(st, l);
    if cuts.is_empty() {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    for (track, t) in cuts {
        let (x, y0) = (l.x_of(t), l.row_y(track));
        c.rect(x - 2, y0 + 2, x + 2, y0 + l.row_h as i64 - 2, ROLL_CUE);
    }
    c.px
}

#[cfg(test)]
mod striarollnext_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// NLEFXA 0..10 at 0, 10..20 at 10, 20..30 at 20 (three butted clips) and 32..36 at 32 (a gap before it), the view
    /// band `Role::Tracks` 320x56; clip `sel` selected.
    fn cue_fixture(sel: usize) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 20), Clip::new(a, 32, 36, 32)];
        let mut st = EditorState::new(tl);
        st.select(0, sel).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// STRIAROLLNEXT (SR999) M3: the first clip rolls only its out cut, the middle clip both cuts, the gapped last clip
    /// none; no selection, none.
    #[test]
    fn roll_cuts_are_the_cuts_a_press_rolls() {
        let (st, l) = cue_fixture(0);
        assert_eq!(roll_cuts(&st, l), alloc::vec![(0, 10)]);
        let (st, l) = cue_fixture(1);
        assert_eq!(roll_cuts(&st, l), alloc::vec![(0, 10), (0, 20)]);
        let (st, l) = cue_fixture(3);
        assert_eq!(roll_cuts(&st, l), Vec::<(usize, i64)>::new());
        let (mut st, l) = cue_fixture(0);
        st.selection = None;
        assert_eq!(roll_cuts(&st, l), Vec::<(usize, i64)>::new());
    }

    /// STRIAROLLNEXT (SR999) M3: off, the paint is `paint_in`'s byte for byte; on, ROLL_CUE straddles the cut at tick 10.
    #[test]
    fn roll_cue_paints_only_when_on() {
        let (st, l) = cue_fixture(0);
        let base = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(paint_roll_cue(base.clone(), l, Order::Rgba, &st, false), base);
        let px = paint_roll_cue(base.clone(), l, Order::Rgba, &st, true);
        let at = |x: i64, y: i64| px[((y * 320 + x) * 4) as usize..((y * 320 + x) * 4 + 4) as usize].to_vec();
        let (x, y) = (l.x_of(10), l.row_y(0) + ROW_H as i64 / 2);
        assert_eq!((at(x - 2, y), at(x + 1, y)), (ROLL_CUE.to_vec(), ROLL_CUE.to_vec()));
        assert_ne!(px, base);
    }

    /// STRIAROLLNEXT (SR999) M3: the probe leaves the caller's state alone (selection, set, undo depth).
    #[test]
    fn roll_cuts_leave_the_state_alone() {
        let (st, l) = cue_fixture(1);
        let before = (st.selection, st.set.clone(), st.undo_depth(), st.timeline.clone());
        let _ = roll_cuts(&st, l);
        assert_eq!((st.selection, st.set.clone(), st.undo_depth(), st.timeline.clone()), before);
    }
}

// ---- STRIAMULTISELECTNEXT (LEDGER SR998): a shift-press on a set member keeps the primary (named tail block) ----
// `begin_with` no longer makes a shift-pressed member primary at the press; `finish` does it (`select_add`, the set kept)
// when the drag commits, so a still release (`release_still`) takes the member out with the user's primary intact.
#[cfg(test)]
mod striamultiselectnext_tests {
    use super::*;
    use crate::Clip;

    /// V1: A 0..10 at 0, B 0..10 at 10, A 20..30 at 20; the set all three, primary the last.
    fn state() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 20, 30, 20)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.select_add(0, 1).unwrap();
        st.select_add(0, 2).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 136, &st);
        (st, l)
    }

    #[test]
    fn striamultiselectnext_toggle_keeps_the_primary() {
        let (mut st, l) = state();
        assert_eq!(st.selection, Some((0, 2)));
        let (x, y) = l.point(0, 15);
        let d = Drag::begin_with(&mut st, l, x, y, true, false, false).unwrap();
        assert!(d.toggle);
        assert_eq!((st.selection, st.set.len()), (Some((0, 2)), 3), "the press changes nothing");
        assert!(d.release_still(&mut st));
        assert_eq!((st.selection, st.set.clone()), (Some((0, 2)), alloc::vec![(0, 0), (0, 2)]), "the primary stays");
        assert_eq!(st.undo_depth(), 0);
        let (mut st, l) = state();
        let tl0 = st.timeline.clone();
        let mut d = Drag::begin_with(&mut st, l, x, y, true, true, false).unwrap();
        let (x2, _) = l.point(0, 20);
        d.update(&st, x2, y);
        assert_eq!((d.delta, d.to_track), (5, 0));
        assert!(!d.release_still(&mut st));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, tl0.move_many(&[(0, 0), (0, 1), (0, 2)], 5).unwrap(), "a shift-drag of a member moves the set");
        assert_eq!((st.selection, st.set.len(), st.undo_depth()), (Some((0, 1)), 3, 1), "the pressed clip is primary after");
    }
}
// ---- STRIAPANNEXT (LEDGER SR994): the pan drag on the pan tick's strip (named tail block) ----
// A press (no shift, no slip modifier) on the selected AUDIO clip's top [`PAN_GRIP_H`] px between its trim handles (the strip
// SR897's [`pan_tick`] paints in) begins a [`DragKind::Pan`]: the pointer's x travel from the press, over [`pan_half`] px per
// full swing (the tick's own geometry), steps the pan from the clip's pan at the press, clamped to -127..=127; the release
// commits ONCE through `EditorState::set_selected_pan` (one undo step; a set of more than one pans its audio clips, SR959).
// The kernel Player does not begin it (its sound road plays pan centred: NLE-PAN-DRAG-KERNEL).

/// STRIAPANNEXT (SR994): the pan grip's height (px) from the clip row's top.
pub const PAN_GRIP_H: i64 = 6;

/// STRIAPANNEXT (SR994): THE pan geometry: the tick's travel (px) from the body's middle to a hard side on a body `x0..x1`.
pub fn pan_half(x0: i64, x1: i64) -> i64 {
    ((x1 - x0) / 2 - HANDLE_W - 1).max(0)
}

/// STRIAPANNEXT (SR994): the selected clip under a press on its pan grip: no shift, no slip, an AUDIO track, y in the row's top
/// [`PAN_GRIP_H`] px, x strictly between the trim handles; `None` otherwise.
fn pan_grip(st: &EditorState, l: &Layout, x: f64, y: f64, shift: bool, slip: bool) -> Option<(usize, usize)> {
    if shift || slip {
        return None;
    }
    let (track, idx) = st.selection?;
    let c = st.selected()?;
    if !matches!(st.timeline.tracks.get(track)?.kind, Kind::Audio) {
        return None;
    }
    let y0 = l.row_y(track) as f64;
    let (x0, x1) = (l.x_of(c.at), l.x_of(c.end()));
    let hw = HANDLE_W as f64;
    (y >= y0 && y < y0 + PAN_GRIP_H as f64 && x >= x0 as f64 + hw && x < x1 as f64 - hw).then_some((track, idx))
}

impl Drag {
    /// STRIAPANNEXT (SR994): the grip's clip pan at the press and its swing (px; at least 1); `None` when the clip is gone.
    fn pan_origin(&self, st: &EditorState) -> Option<(i64, i64)> {
        let c = st.timeline.tracks.get(self.track)?.clips.get(self.idx)?;
        Some((c.pan_at(st.playhead) as i64, pan_half(self.layout.x_of(c.at), self.layout.x_of(c.end())).max(1))) // STRIAPANAUTOWRITE (SR9084): the pan shown at the playhead
    }
    /// STRIAPANNEXT (SR994): a pan drag's pointer: `delta` = the pan the x travel reaches (rounded, clamped) - the pan at the
    /// press; no snap, no guide, no track change.
    fn pan_update(&mut self, st: &EditorState, x: f64, y: f64) {
        self.at = (x, y);
        self.guide = None;
        let Some((p0, half)) = self.pan_origin(st) else { return };
        let v = (x - self.origin.0) * 127.0 / half as f64;
        let steps = if v >= 0.0 { (v + 0.5) as i64 } else { (v - 0.5) as i64 };
        self.delta = (p0 + steps).clamp(-127, 127) - p0;
    }
    /// STRIAPANNEXT (SR994): a pan drag's ONE commit: the pan at the press + `delta` through `EditorState::set_selected_pan`.
    fn finish_pan(&self, st: &mut EditorState) -> Result<(), EditError> {
        let (p0, _) = self.pan_origin(st).ok_or(EditError::NoClip)?;
        st.set_selected_pan((p0 + self.delta).clamp(-127, 127) as i8)
    }
}
// ---- STRIAMARKERJUMPKEYSNEXT (LEDGER SR984): a marker's colour and range bar on the ruler (named tail block) ----
// [`paint_markers`] paints each triangle in [`marker_rgba`] of the marker's colour (index 0 is SR835's [`MARKER`], so a
// default marker paints byte-identical) and, for a range marker (`len > 0`), a [`MARKER_BAR_H`]-row bar along the ruler's
// top from the marker's tick to its end, in the same colour, under the triangle; a point marker paints no bar. Both faces
// paint it through [`paint_in`].

/// STRIAMARKERJUMPKEYSNEXT (SR984): the marker colours' pixels, in `crate::MARKER_COLOURS` order ([0] == [`MARKER`]).
pub const MARKER_RGBA: [[u8; 4]; 8] = [
    MARKER,
    [0xe8, 0x3a, 0x3a, 255],
    [0xf2, 0xd4, 0x2c, 255],
    [0x4c, 0xc2, 0x5a, 255],
    [0x3c, 0xc8, 0xd8, 255],
    [0x46, 0x7c, 0xf0, 255],
    [0xa0, 0x5c, 0xe0, 255],
    [0xf0, 0x6c, 0xb8, 255],
];
/// STRIAMARKERJUMPKEYSNEXT (SR984): a range marker's bar height (px), from the ruler's top.
pub const MARKER_BAR_H: i64 = 2;

/// STRIAMARKERJUMPKEYSNEXT (SR984): the pixel of marker colour `c` (an index past the table paints [`MARKER`]).
pub fn marker_rgba(c: u8) -> [u8; 4] {
    MARKER_RGBA.get(usize::from(c)).copied().unwrap_or(MARKER)
}

/// STRIAMARKERJUMPKEYSNEXT (SR984): the bar of a range marker `m` over the ruler of `l` (canvas width `w`), clipped to
/// `0..w`; nothing for a point marker or a range narrower than a pixel.
fn paint_marker_range(c: &mut Canvas, l: Layout, m: &crate::Marker, w: i64) {
    if m.len <= 0 {
        return;
    }
    let (x0, x1) = (l.x_of(m.at).max(0), l.x_of(m.at + m.len).min(w));
    if x1 > x0 {
        let ry = l.ruler_y as i64;
        c.rect(x0, ry, x1, ry + MARKER_BAR_H, marker_rgba(m.colour));
    }
}

#[cfg(test)]
mod striamarkerjumpkeysnext_tests {
    use super::*;
    use crate::{Clip, Timeline};

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 30, 0)];
        tl.mark(5, "M1").unwrap()
    }

    /// STRIAMARKERJUMPKEYSNEXT M3: an orange point marker paints exactly as before (its colour is index 0); a red one
    /// paints its apex red; a range marker adds a bar only inside the ruler band, ending at the range's end.
    #[test]
    fn striamarkerjumpkeysnext_colour_and_range_paint() {
        assert_eq!((MARKER_RGBA[0], MARKER_RGBA.len()), (MARKER, crate::MARKER_COLOURS.len()));
        let (w, h) = (320u32, 160u32);
        let point = EditorState::new(tl());
        let l = Layout::of(w, h, &point);
        let px = |st: &EditorState| paint(st, w, h, Order::Rgba, None, None);
        let at = |x: i64, y: i64| ((y as usize) * w as usize + x as usize) * 4;
        let base = px(&point);
        let red = px(&EditorState::new(tl().colour_marker(5, 1).unwrap()));
        let (x, ry) = (l.x_of(5), l.ruler_y as i64);
        assert_eq!(red[at(x, ry)..at(x, ry) + 4], MARKER_RGBA[1]);
        let ranged = px(&EditorState::new(tl().range_marker(5, 15).unwrap()));
        let (mut inside, mut outside) = (0usize, 0usize);
        for y in 0..h as usize {
            for xx in 0..w as usize {
                let i = (y * w as usize + xx) * 4;
                if base[i..i + 4] != ranged[i..i + 4] {
                    if (l.ruler_y as usize..l.tracks_y as usize).contains(&y) { inside += 1 } else { outside += 1 }
                }
            }
        }
        assert_eq!(outside, 0, "a range paints nothing outside the ruler");
        assert!(inside > 0, "the bar shows");
        let x1 = l.x_of(20);
        assert_eq!(ranged[at(x1 - 1, ry)..at(x1 - 1, ry) + 4], MARKER, "the bar reaches the range's end");
        assert_eq!(ranged[at(x1, ry)..at(x1, ry) + 4], base[at(x1, ry)..at(x1, ry) + 4], "and stops there");
    }
}

// ---- STRIAKMULTISEL (LEDGER SR9020): the shift marquee the kernel Player now reaches (named tail block) ----
// The Player's press passes Shift into `Drag::begin_with` (vplay.rs `edit_press`), so a shift-press on an empty track
// spot is an ADDITIVE marquee (`finish` -> `EditorState::select_many(.., additive)`), the host face's rule.
#[cfg(test)]
mod striakmultisel_tests {
    use super::*;
    use crate::Clip;

    /// V1: A 0..10 at 0, B 0..10 at 10; A1: A 0..20 at 0; V2 (row 2) empty; the set both V1 clips, primary V1's B; the
    /// tracks band of a 320x136 canvas (three rows).
    fn state() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.select_add(0, 1).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 136, &st);
        (st, l)
    }

    #[test]
    fn striakmultisel_shift_marquee_adds_to_the_set() {
        let (mut st, l) = state();
        let (x, y) = l.point(2, 5);
        let (x1, y1) = l.point(1, 15);
        let mut d = Drag::begin_with(&mut st, l, x, y, true, false, false).unwrap();
        assert_eq!((d.kind, d.additive, d.toggle), (DragKind::Marquee, true, false));
        assert_eq!(st.set, alloc::vec![(0, 0), (0, 1)], "the press selects nothing");
        d.update(&st, x1, y1);
        assert!(d.moved());
        assert!(!d.release_still(&mut st), "a marquee never toggles");
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.set, alloc::vec![(0, 0), (0, 1), (1, 0)], "the audio clip joins the set");
        assert_eq!((st.selection, st.undo_depth()), (Some((0, 1)), 0), "the primary is kept; a selection commits nothing");
        let (mut st, l) = state();
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        assert!(!d.additive);
        d.update(&st, x1, y1);
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), alloc::vec![(1, 0)]), "a plain marquee replaces the set");
    }
}
// ---- STRIAKTC (LEDGER SR9018): the playhead readout text, lifted from nle_face (named tail block) ----
// SR872's `TcUnit` / `tc_text` and SR964's `tc_text_tb` moved byte for byte from `stria::nle_face` (which re-exports them), so
// the host face's message-row readout and the kernel Player's view band (vplay.rs `band_tc`) read ONE text: [`tc_readout`] is
// the face's rate rule (`Timeline::fps` else 25) over `tc_text_tb` (an NTSC base drop-frame through `edl::timecode_drop`).

/// STRIATIMECODEDISPLAY (SR872): the playhead readout's unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcUnit {
    Timecode,
    Frames,
    Seconds,
}

impl TcUnit {
    /// STRIAENTRYWORDS (SR9169): every unit, in the cycle's order (`tc_unit_of` reads it).
    pub const ALL: [TcUnit; 3] = [TcUnit::Timecode, TcUnit::Frames, TcUnit::Seconds];
    /// The unit's word (the witness's `"tc"` value).
    pub fn word(self) -> &'static str {
        match self {
            TcUnit::Timecode => "timecode",
            TcUnit::Frames => "frames",
            TcUnit::Seconds => "seconds",
        }
    }
}

/// STRIATIMECODEDISPLAY (SR872): tick `t` at `fps` in `unit`: `HH:MM:SS:FF` ([`edl::timecode`]), the tick count, or `S.CC s`
/// (integer hundredths); a negative tick reads as 0.
pub fn tc_text(t: i64, fps: u32, unit: TcUnit) -> alloc::string::String {
    let (t, fps) = (t.max(0), fps.max(1) as i64);
    match unit {
        TcUnit::Timecode => edl::timecode(t, fps as u32),
        TcUnit::Frames => alloc::format!("{}", t),
        TcUnit::Seconds => {
            let cs = t * 100 / fps;
            alloc::format!("{}.{:02} s", cs / 100, cs % 100)
        }
    }
}

/// STRIATCMORE (SR964): tick `t` in `unit` at the time base `tb`; `fps` is the rate for any base that is not NTSC.
pub fn tc_text_tb(t: i64, tb: crate::Timebase, fps: u32, unit: TcUnit) -> alloc::string::String {
    let k = tb.den / 1000;
    if tb.num != 1001 || tb.den % 1000 != 0 || k == 0 || k > u32::MAX as u64 {
        return tc_text(t, fps, unit);
    }
    let t = t.max(0);
    match unit {
        TcUnit::Timecode if k == 30 || k == 60 => edl::timecode_drop(t, k as u32),
        TcUnit::Timecode => edl::timecode(t, k as u32),
        TcUnit::Frames => alloc::format!("{}", t),
        TcUnit::Seconds => {
            let cs = (t as i128 * 1001 * 100 / tb.den as i128) as i64;
            alloc::format!("{}.{:02} s", cs / 100, cs % 100)
        }
    }
}

/// STRIAKTC (SR9018): THE playhead readout text both faces show: tick `t` of `tl` in `unit`, at `tl`'s rate
/// (`Timeline::fps` else 25; an NTSC base at its real rate).
pub fn tc_readout(tl: &Timeline, t: i64, unit: TcUnit) -> alloc::string::String {
    tc_text_tb(t, tl.tb, tl.fps().unwrap_or(25).max(1), unit)
}
// ---- STRIABINTHREE (LEDGER SR9025): the bin's row range and the thumb's inverse (named tail block) ----
// A drag along a bin row picks a source range: the row's strip ([`bin_strip`], right of the swatch, left of SR976's thumb
// column) maps x to the reel's ticks ([`bin_range`]), and the lay is the SAME word road, [`bin_range_word`] =
// `insert <reel> <in> <out>` (SR852), whose `None` range is the whole reel ([`bin_word`]). A press on SR976's thumb drags the
// first shown row through [`bin_thumb_top`], the inverse of [`bin_thumb`], clamped by SR939's `bin_clamp`. While a range
// drag shows, [`paint_bin_range`] paints a [`HANDLE`] bar under the row; with no drag nothing is painted.

/// The least drag (px) along a row that picks a range; a shorter one is the row's click (the whole reel).
pub const BIN_RANGE_MIN: i64 = 4;

/// The x span `(x0, x1)` of a bin row's range strip on a canvas `w` px wide: the label's x to the thumb column.
pub fn bin_strip(w: u32) -> (i64, i64) {
    (BIN_PAD * 2 + BIN_SWATCH, w as i64 - BIN_THUMB_W)
}

/// The source range `(in, out)` a drag from `x0` to `x1` along bin row `i` picks: each x clamped to [`bin_strip`] and
/// mapped to the reel's ticks (rounded), sorted; `None` off the rows, on a strip of no width, or for an empty range.
pub fn bin_range(tl: &Timeline, w: u32, i: usize, x0: f64, x1: f64) -> Option<(i64, i64)> {
    let dur = tl.sources.get(i)?.duration;
    let (lx, rx) = bin_strip(w);
    let sw = rx - lx;
    if sw <= 0 || dur <= 0 {
        return None;
    }
    let tick = |x: f64| (((x as i64).clamp(lx, rx) - lx) * dur * 2 + sw) / (2 * sw);
    let (a, b) = (tick(x0), tick(x1));
    let (a, b) = (a.min(b), a.max(b));
    (b > a).then_some((a, b))
}

/// The word laying bin row `i`'s range: `insert <reel> <in> <out>`, the whole reel (`0 <duration>`) for `None`.
pub fn bin_range_word(tl: &Timeline, i: usize, range: Option<(i64, i64)>) -> Option<alloc::string::String> {
    tl.sources.get(i).map(|s| {
        let (a, b) = range.unwrap_or((0, s.duration));
        alloc::format!("insert {} {} {}", s.reel, a, b)
    })
}

/// The first shown row whose thumb top sits nearest `y0` on a bin canvas `h` px tall (the inverse of [`bin_thumb`]'s
/// `h * top / n`), clamped by [`bin_clamp`].
pub fn bin_thumb_top(tl: &Timeline, h: u32, y0: f64) -> usize {
    let (n, hh) = (tl.sources.len() as i64, h as i64);
    if hh <= 0 {
        return 0;
    }
    let y = (y0 as i64).max(0);
    bin_clamp(tl, h, ((y * n * 2 + hh) / (2 * hh)) as usize)
}

/// `px` (a bin paint of `w` x `h` from first shown row `top`) with a 3 px [`HANDLE`] bar at the bottom of row `row`
/// between `x0` and `x1`, clamped to [`bin_strip`]: the range a drag picks.
pub fn paint_bin_range(tl: &Timeline, px: Vec<u8>, (w, h): (u32, u32), top: usize, order: Order, row: usize, (x0, x1): (i64, i64)) -> Vec<u8> {
    let (lx, rx) = bin_strip(w);
    let (a, b) = (x0.min(x1).clamp(lx, rx), x0.max(x1).clamp(lx, rx));
    let y1 = bin_row_y(row) - bin_offset(bin_clamp(tl, h, top)) + BIN_ROW_H as i64;
    let mut c = Canvas { w, h, order, px };
    c.rect(a, y1 - 3, b, y1, HANDLE);
    c.px
}

#[cfg(test)]
mod striabinthree_tests {
    use super::*;
    use crate::Timeline;

    /// Four sources A..D (48 ticks each) at 25 fps, none on a track.
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        for r in ["A", "B", "C", "D"] {
            tl.add_source(r, 48);
        }
        tl
    }

    fn px(c: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [c[i], c[i + 1], c[i + 2], c[i + 3]]
    }

    #[test]
    fn striabinthree_range_maps_the_strip_to_ticks() {
        let tl = tl();
        assert_eq!(bin_strip(120), (20, 116));
        assert_eq!(bin_range(&tl, 120, 1, 20.0, 68.0), Some((0, 24)));
        assert_eq!(bin_range(&tl, 120, 1, 116.0, 68.0), Some((24, 48)), "sorted");
        assert_eq!(bin_range(&tl, 120, 1, 0.0, 500.0), Some((0, 48)), "clamped to the strip");
        assert_eq!(bin_range(&tl, 120, 1, 22.0, 22.0), None, "empty");
        assert_eq!(bin_range(&tl, 120, 4, 20.0, 68.0), None, "off the rows");
        assert_eq!(bin_range(&tl, 24, 0, 20.0, 68.0), None, "a strip of no width");
        assert_eq!(bin_range_word(&tl, 1, Some((3, 9))).as_deref(), Some("insert B 3 9"));
        assert_eq!(bin_range_word(&tl, 1, None), bin_word(&tl, 1));
        assert_eq!(bin_word(&tl, 1).as_deref(), Some("insert B 0 48"));
        assert_eq!(bin_range_word(&tl, 4, None), None);
    }

    #[test]
    fn striabinthree_thumb_top_inverts_the_thumb() {
        let tl = tl();
        let h = 2 * BIN_ROW_H;
        for top in 0..3 {
            let (y0, _) = bin_thumb(&tl, h, top).unwrap();
            assert_eq!(bin_thumb_top(&tl, h, y0 as f64), top, "top {top}");
        }
        assert_eq!(bin_thumb_top(&tl, h, -5.0), 0);
        assert_eq!(bin_thumb_top(&tl, h, 500.0), 2, "clamped");
        assert_eq!(bin_thumb_top(&tl, 0, 9.0), 0);
    }

    #[test]
    fn striabinthree_range_bar_paints_only_its_band() {
        let tl = tl();
        let (w, h) = (120u32, 2 * BIN_ROW_H);
        let base = paint_bin_from(&tl, w, h, 1, Order::Rgba, None);
        let got = paint_bin_range(&tl, base.clone(), (w, h), 1, Order::Rgba, 2, (68, 30));
        let y1 = BIN_ROW_H as i64 * 2;
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let on = (30..68).contains(&x) && (y1 - 3..y1).contains(&y);
                assert_eq!(px(&got, w, x, y), if on { HANDLE } else { px(&base, w, x, y) }, "x {x} y {y}");
            }
        }
    }
}

// ---- STRIACROPTHREE (LEDGER SR9032): the crop drag moves the whole rect (named tail block) ----
// NLE-CROP-DRAG-MOVE: a press inside an already cropped clip's rect over the picture `q` (and away from `q`'s edges, which
// `CropDrag::begin` grabs first) begins a move: `sides` = 15, a value no edge or corner press yields (begin strips the
// opposite pairs). `deltas` then moves l / r by +fx / -fx and t / b by +fy / -fy, clamped by [`CropDrag::move_clamp`] so the
// rect keeps its size inside the frame; the release commits ONCE through `crop_set` as every crop drag does. An uncropped
// clip has nothing to move (its rect is the whole picture): no drag.

/// STRIACROPTHREE (SR9032): 15 (all four sides: a move) when `c` crops and `(x, y)` lies inside `c`'s rect over `q`
/// ([`CropDrag::rect`]'s math), else 0.
fn crop_move_sides(x: f64, y: f64, q: yuv_core::scale::Rect, c: crate::Crop) -> u8 {
    if c == crate::Crop::NONE {
        return 0;
    }
    let (qx, qy, qw, qh) = (q.x as i64, q.y as i64, q.w as i64, q.h as i64);
    let (x0, y0) = ((qx + qw * c.l as i64 / 1000) as f64, (qy + qh * c.t as i64 / 1000) as f64);
    let (x1, y1) = ((qx + qw - qw * c.r as i64 / 1000) as f64, (qy + qh - qh * c.b as i64 / 1000) as f64);
    if x >= x0 && x < x1 && y >= y0 && y < y1 { 15 } else { 0 }
}

impl CropDrag {
    /// STRIACROPTHREE (SR9032): a move's (`sides` 15) deltas clamped so the rect stays in the frame at its size: `fx` in
    /// `-crop0.l ..= crop0.r`, `fy` in `-crop0.t ..= crop0.b`; any other drag's deltas as they came.
    fn move_clamp(&self, fx: i32, fy: i32) -> (i32, i32) {
        if self.sides != 15 {
            return (fx, fy);
        }
        let c = self.crop0;
        (fx.clamp(-(c.l as i32), c.r as i32), fy.clamp(-(c.t as i32), c.b as i32))
    }
}

#[cfg(test)]
mod striacropthree_tests {
    use super::*;
    use crate::{Clip, Crop, Timeline};

    /// V1: A 0..20 at 0, cropped 100 on every side, selected, playhead 5; the preview band 320 x 90 over a 160 x 90 still:
    /// the picture `q` is 160 x 90 at (80, 0), the crop rect (96, 9)..(224, 81).
    fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tl = tl.set_crop(0, 0, Crop { l: 100, t: 100, r: 100, b: 100 }).unwrap();
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.playhead = 5;
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        (st, l)
    }

    #[test]
    fn striacropthree_move_whole_rect() {
        let (mut st, l) = fixture();
        let mut d = CropDrag::begin(&st, l, 160, 90, 160.0, 45.0).expect("inside the crop rect");
        assert_eq!(d.sides, 15);
        d.update(176.0, 45.0);
        assert_eq!(d.crop(), Crop { l: 200, t: 100, r: 0, b: 100 });
        d.update(200.0, 36.0);
        assert_eq!(d.crop(), Crop { l: 200, t: 0, r: 0, b: 200 }, "clamped: the rect keeps its size inside the frame");
        assert_eq!(d.rect(), (112, 0, 240, 72));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!((st.timeline.tracks[0].clips[0].crop, st.undo_depth()), (Crop { l: 200, t: 0, r: 0, b: 200 }, 1));
        assert!(st.undo());
        assert_eq!(st.timeline.tracks[0].clips[0].crop, Crop { l: 100, t: 100, r: 100, b: 100 });
    }

    #[test]
    fn striacropthree_move_refusals() {
        let (mut st, l) = fixture();
        assert!(CropDrag::begin(&st, l, 160, 90, 90.0, 45.0).is_none(), "inside the picture, outside the crop rect");
        assert_eq!(CropDrag::begin(&st, l, 160, 90, 80.0, 45.0).map(|d| d.sides), Some(1), "the edge still grabs one side");
        st.timeline = st.timeline.set_crop(0, 0, Crop::NONE).unwrap();
        assert!(CropDrag::begin(&st, l, 160, 90, 160.0, 45.0).is_none(), "an uncropped clip: nothing to move");
    }
}
// ---- STRIAXFADETHREE (LEDGER SR9023): the audio crossfade bracket's edge drag (named tail block) ----
// SR980 owed NLE-XFADE-WIDGET: the explicit audio crossfade's bracket (SR860's `paint_audio_xfades`) had its geometry inline
// in the painter, so nothing could hit it. `Layout::xfade_rect` is now THE bracket geometry (the painter's and the hit's,
// on THE transition widget's `transition_rect`), `Layout::xfade_at` the hit. A press within `HANDLE_W` of the drawn left /
// right edge begins `DragKind::XfadeIn` / `XfadeOut` (the incoming clip, whose head cut it sits on, selected), the sibling
// of NLETRANSITIONFACE's edge drag: the moving edge (`at` / `at + dur`) snaps through the same `snap_to` / `snap_targets`,
// and the release is ONE `EditorState::toggle_audio_xfade(Some(dur), Some(curve))` (the curve kept): the right edge gives
// `dur + delta`, the left `dur - delta` (the record stays anchored at the cut), at least 1; past the incoming clip or the
// outgoing's handle the model refuses (`Handle`) and nothing changes. The middle of the bracket stays a clip press. The
// kernel Player names the kinds (vplay.rs `drag_word`) but its press begins only `begin_with` (owed NLE-XFADE-WIDGET-KERNEL).

impl Layout {
    /// STRIAXFADETHREE (SR9023): THE bracket of an explicit audio crossfade, read by `paint_audio_xfades` and
    /// [`Layout::xfade_at`]: the transition widget's rect for a dissolve of the record's `dur` on its cut.
    pub fn xfade_rect(&self, x: &crate::AudioXfade) -> (i64, i64, i64, i64) {
        let bracket = Transition { at: x.at, kind: TransitionKind::Dissolve, dur: x.dur, from_black: false, to_black: false, ease: crate::Ease::Linear, want: None };
        self.transition_rect(x.track, &bracket)
    }
    /// STRIAXFADETHREE (SR9023): the explicit audio crossfade whose bracket is under `(x, y)`: its index in
    /// `Timeline::audio_xfades` (a visible row only; the last drawn wins).
    pub fn xfade_at(&self, tl: &Timeline, x: f64, y: f64) -> Option<usize> {
        let mut hit = None;
        for (i, xf) in tl.audio_xfades.iter().enumerate().filter(|(_, xf)| xf.track < self.rows) {
            let (x0, y0, x1, y1) = self.xfade_rect(xf);
            if x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64 {
                hit = Some(i);
            }
        }
        hit
    }
}

impl Drag {
    /// STRIAXFADETHREE (SR9023): a press at `(x, y)` on the edge zone of an explicit audio crossfade's bracket: the edge
    /// drag (the incoming clip selected; `idx` is that clip); `None` anywhere else (the middle stays a clip press). The left
    /// zone wins where a narrow bracket's zones overlap.
    pub fn begin_xfade_edge(st: &mut EditorState, l: Layout, x: f64, y: f64, nosnap: bool) -> Option<Drag> {
        let xf = *st.timeline.audio_xfades.get(l.xfade_at(&st.timeline, x, y)?)?;
        let (x0, _, x1, _) = l.xfade_rect(&xf);
        let hw = HANDLE_W as f64;
        let kind = if x < x0 as f64 + hw {
            DragKind::XfadeIn
        } else if x >= x1 as f64 - hw {
            DragKind::XfadeOut
        } else {
            return None;
        };
        let ci = st.timeline.tracks.get(xf.track)?.clips.iter().position(|c| c.at == xf.at)?;
        st.select(xf.track, ci).ok()?;
        Some(Drag {
            kind,
            track: xf.track,
            idx: ci,
            origin_tick: l.tick_at(x),
            layout: l,
            delta: 0,
            to_track: xf.track,
            origin: (x, y),
            at: (x, y),
            snap: !nosnap,
            additive: false,
            guide: None,
            ripple: false, ripple_all: false, roll: false, toggle: false, pct_guide: None, // fold: fields siblings added
        })
    }
    /// The record on the head cut of clip `(track, idx)`.
    fn xfade_of(&self, st: &EditorState) -> Option<crate::AudioXfade> {
        let at = st.timeline.tracks.get(self.track)?.clips.get(self.idx)?.at;
        st.timeline.audio_xfades.iter().find(|x| x.track == self.track && x.at == at).copied()
    }
    /// The edge drag's ONE commit: the incoming clip selected, then `toggle_audio_xfade` of the pointer's length, curve kept.
    fn finish_xfade(&self, st: &mut EditorState) -> Result<(), EditError> {
        let x = self.xfade_of(st).ok_or(EditError::Transition)?;
        st.select(self.track, self.idx)?;
        let dur = if self.kind == DragKind::XfadeIn { x.dur - self.delta } else { x.dur + self.delta };
        st.toggle_audio_xfade(Some(dur.max(1)), Some(x.curve))
    }
    /// Snap the moving edge (`at` for the left, `at + dur` for the right) to the nearest clip edge or the playhead within
    /// [`SNAP_PX`], as the transition edge snaps.
    fn snap_xfade(&mut self, st: &EditorState, x: f64) {
        let Some(xf) = self.xfade_of(st) else { return };
        let e = if self.kind == DragKind::XfadeIn { xf.at } else { xf.at + xf.dur };
        let ex = self.layout.x_of(e) as f64 + (x - self.origin.0);
        if let Some(t) = snap_to(&self.layout, &snap_targets(st, &[], true), ex) {
            self.delta = t - e;
            self.guide = Some(t);
        }
    }
}

// ---- STRIAKTHUMBS (LEDGER SR9019): the thumbnail want rule (named tail block) ----
// WHICH still a face decodes next for the stills [`paint_strip`] paints: lifted from Stria's `Thumbs::fill` / `fill_strip`
// so the host face and the kernel Player (vplay.rs `thumbs_wait`) read ONE rule. Pass 1, the HEADS: video rows on the
// canvas, a clip whose body left `x_of(at) + 1` lies in `0..w` and whose body is at least [`THUMB_MIN_W`] px wide, its
// `(src, head_tick)` not asked yet (SR10154: `src_out - 1` for a reversed clip). Pass 2, once every such head is asked, the STRIP: a body whose visible part is at least
// [`THUMB_MIN_W`] px; a body starting left of the canvas asks its head first (the head still's width sets the tiles); a
// head asked with no picture asks nothing more; then the [`head_tiles`] after the head whose left column is on the canvas,
// not asked yet. The face owns the cache, the decode and the budget; this fn only names the next key.

/// A clip body narrower than this (px) asks for no head (Stria's `nle_face::THUMB_MIN_W` is this).
pub const THUMB_MIN_W: i64 = 8;

/// THE want rule (the block's head): the next `(src, src_tick)` to decode for layout `l` of `tl`, or `None` when every
/// wanted still is asked. `have(src, tick)`: `None` not asked yet, `Some(None)` asked with no picture, `Some(Some(w))` a
/// still `w` px wide.
pub fn thumb_want(tl: &Timeline, l: &Layout, have: &dyn Fn(crate::SourceId, i64) -> Option<Option<i64>>) -> Option<(crate::SourceId, i64)> {
    let w = l.w as i64;
    let rows = move || {
        tl.tracks.iter().enumerate().filter(|(_, tr)| tr.kind == Kind::Video).filter(move |(row, _)| {
            let y = l.row_y(*row);
            y < l.h as i64 && y + l.row_h as i64 > 0
        })
    };
    for (_, tr) in rows() {
        for c in &tr.clips {
            let (x0, x1) = (l.x_of(c.at) + 1, l.x_of(c.end()) - 1);
            if x0 < 0 || x0 >= w || x1 - x0 < THUMB_MIN_W || have(c.src, head_tick(c)).is_some() { // STRIATHUMBSREVERSE (SR10154): the head key (file tail)
                continue;
            }
            return Some((c.src, head_tick(c))); // STRIATHUMBSREVERSE (SR10154) (file tail)
        }
    }
    for (_, tr) in rows() {
        for c in &tr.clips {
            let (x0, x1) = (l.x_of(c.at) + 1, l.x_of(c.end()) - 1);
            if x1 <= 0 || x0 >= w || x1.min(w) - x0.max(0) < THUMB_MIN_W {
                continue;
            }
            let sw = match have(c.src, head_tick(c)) { // STRIATHUMBSREVERSE (SR10154): the head key (file tail)
                None if x0 >= 0 => continue, // the head pass left it: no strip either
                None => return Some((c.src, head_tick(c))), // STRIATHUMBSREVERSE (SR10154) (file tail)
                Some(None) => continue,
                Some(Some(sw)) => sw,
            };
            for (x, _, tick) in head_tiles(x0, x1, sw, l.zoom, c).into_iter().skip(1) {
                if x < 0 || x >= w || have(c.src, tick).is_some() {
                    continue;
                }
                return Some((c.src, tick));
            }
        }
    }
    None
}

#[cfg(test)]
mod striakthumbs_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};
    use alloc::collections::BTreeMap;
    use core::cell::RefCell;

    /// Two sources 60 ticks long; track 0 audio, track 1 video holding `clips`.
    fn state(clips: Vec<Clip>) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 60);
        tl.add_source("B", 60);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(SourceId(0), 0, 50, 0)];
        tl.tracks[1].clips = clips;
        EditorState::new(tl)
    }

    /// Every key `thumb_want` names, in order, each answered by a `sw`-wide still (or no picture when `sw` is 0).
    fn drain(tl: &Timeline, l: &Layout, sw: i64) -> Vec<(SourceId, i64)> {
        let held: RefCell<BTreeMap<(SourceId, i64), Option<i64>>> = RefCell::new(BTreeMap::new());
        let mut order = Vec::new();
        while let Some(k) = { let h = held.borrow(); thumb_want(tl, l, &|s, t| h.get(&(s, t)).copied()) } {
            assert!(order.len() < 200, "the want rule must run dry");
            order.push(k);
            held.borrow_mut().insert(k, if sw > 0 { Some(sw) } else { None });
        }
        order
    }

    #[test]
    fn striakthumbs_want_heads_before_tiles() {
        // at zoom 8 on 480 px: A 0..50 at tick 0 (body 1..399), B 5..25 at tick 52 (body 417..575, its head on the canvas)
        let st = state(alloc::vec![Clip::new(SourceId(0), 0, 50, 0), Clip::new(SourceId(1), 5, 25, 52)]);
        let l = Layout::of(480, 200, &st);
        let order = drain(&st.timeline, &l, 48);
        assert_eq!(order[0], (SourceId(0), 0), "A's head first");
        assert_eq!(order[1], (SourceId(1), 5), "then B's head, before any tile");
        let (x0, x1) = (l.x_of(0) + 1, l.x_of(50) - 1);
        let tiles: Vec<(SourceId, i64)> = head_tiles(x0, x1, 48, l.zoom, &st.timeline.tracks[1].clips[0]).into_iter().skip(1).map(|t| (SourceId(0), t.2)).collect();
        assert_eq!(&order[2..2 + tiles.len()], &tiles[..], "then A's tiles in the tile rule's order");
        assert!(drain(&state(Vec::new()).timeline, &l, 48).is_empty(), "an audio row's clip asks nothing");
        std::println!("striakthumbs: {} keys, heads first", order.len());
    }

    #[test]
    fn striakthumbs_want_offcanvas_head_then_tiles() {
        let st = state(alloc::vec![Clip::new(SourceId(0), 0, 50, 0)]);
        let l = Layout { t0: 10, ..Layout::of(480, 200, &st) };
        let order = drain(&st.timeline, &l, 48);
        assert_eq!(order[0], (SourceId(0), 0), "a body starting left of the canvas asks its head first");
        let (x0, x1) = (l.x_of(0) + 1, l.x_of(50) - 1);
        assert!(x0 < 0);
        let want: Vec<(SourceId, i64)> = head_tiles(x0, x1, 48, l.zoom, &st.timeline.tracks[1].clips[0]).into_iter().skip(1).filter(|t| t.0 >= 0 && t.0 < l.w as i64).map(|t| (SourceId(0), t.2)).collect();
        assert_eq!(&order[1..], &want[..], "then only its on-canvas tiles");
    }

    #[test]
    fn striakthumbs_want_skips_narrow_and_nopicture() {
        // a 0-tick-wide body would be refused by Clip; a 1-tick clip at zoom 1 is a body under THUMB_MIN_W
        let mut st = state(alloc::vec![Clip::new(SourceId(0), 0, 1, 0)]);
        st.zoom = 1;
        let l = Layout::of(480, 200, &st);
        assert_eq!(thumb_want(&st.timeline, &l, &|_, _| None), None, "a narrow body asks nothing");
        let st = state(alloc::vec![Clip::new(SourceId(0), 0, 50, 0)]);
        let l = Layout::of(480, 200, &st);
        assert_eq!(drain(&st.timeline, &l, 0), alloc::vec![(SourceId(0), 0)], "a head with no picture: no tiles");
    }

    #[test]
    fn striakthumbs_want_none_when_all_held() {
        let st = state(alloc::vec![Clip::new(SourceId(0), 0, 50, 0), Clip::new(SourceId(1), 0, 10, 50)]);
        let l = Layout::of(480, 200, &st);
        assert_eq!(thumb_want(&st.timeline, &l, &|_, _| Some(Some(48))), None);
        assert_eq!(thumb_want(&st.timeline, &l, &|_, _| Some(None)), None);
    }
}

// ---- STRIARIPPLETHREE (LEDGER SR9034): the sync lock — a ripple drag across every track (named tail block) ----
// Every modifier on the selected clip's edge zone is taken (SR850), so the all-tracks ripple drag is a face TOOL (the roll
// tool's shape, SR954): with the tool on, the face maps the drag a press begins through `Drag::synced`, which marks a
// RIPPLE trim (Shift on the handle) `ripple_all`; `Drag::finish` commits it as SR953's ONE `EditorState::ripple_trim_all`
// (one undo step) and `Drag::shown` previews it. Every other drag is unchanged. Under the tool the other tracks' twins and
// later clips move with the edit too, so `all_riders` leaves them out of the snap targets as SR953 left out the primary
// track's. The kernel never sets the bool: byte-identical there.

impl Drag {
    /// STRIARIPPLETHREE: this drag under the face's ripple-all tool `on`: a ripple trim becomes all-tracks; anything else
    /// (a plain trim, a move, a slip, a slide, a roll) is returned unchanged.
    pub fn synced(self, on: bool) -> Drag {
        let trim = matches!(self.kind, DragKind::TrimIn | DragKind::TrimOut);
        Drag { ripple_all: on && self.ripple && trim, ..self }
    }
    /// STRIARIPPLETHREE: `snap_ripple`'s riders, plus, under `ripple_all`, every other track's twin of `c` (its exact span)
    /// and every clip at or past `c`'s end: all of them move with the edit, so none is a snap target.
    fn all_riders(&self, st: &EditorState, mut riders: Vec<(usize, usize)>, c: crate::Clip) -> Vec<(usize, usize)> {
        if !self.ripple_all {
            return riders;
        }
        let e = c.end();
        for (k, t) in st.timeline.tracks.iter().enumerate().filter(|&(k, _)| k != self.track) {
            riders.extend(t.clips.iter().enumerate().filter(|&(_, n)| n.at >= e || (n.at == c.at && n.end() == e)).map(|(i, _)| (k, i)));
        }
        riders
    }
}

#[cfg(test)]
mod striaripplethree_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// A 40-tick source; V1 0..10 at 0, 10..20 at 10; A1 the same two clips (V1's twins); the view band `Role::Tracks`
    /// 320x96 (8 px per tick, t0 0, row 0 at y 16, row 1 at y 56); V1's clip 0 selected; the y of row 0's centre.
    fn fixture() -> (Timeline, EditorState, Layout, f64) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
        tl.tracks[1].clips = tl.tracks[0].clips.clone();
        let mut st = EditorState::new(tl.clone());
        st.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 96, &st);
        let y = l.row_y(0) as f64 + ROW_H as f64 / 2.0;
        (tl, st, l, y)
    }

    /// STRIARIPPLETHREE (SR9034) M3: shift on V1 clip 0's out handle (x 78) under the tool, dragged -24 px (-3 ticks): the
    /// drag is a ripple_all TrimOut, its preview and its release are `ripple_all_out(0, 0, 7)` (A1's twin and both
    /// tracks' later clips follow), ONE undo step; untouched by the tool the same drag ripples V1 only.
    #[test]
    fn striaripplethree_synced_ripple_moves_every_track() {
        let (tl, mut st, l, y) = fixture();
        let mut d = Drag::begin_with(&mut st.clone(), l, 78.0, y, true, true, false).unwrap().synced(true);
        d.update(&st, 54.0, y);
        assert_eq!((d.kind, d.ripple, d.ripple_all, d.delta), (DragKind::TrimOut, true, true, -3));
        let want = tl.ripple_all_out(0, 0, 7).unwrap();
        assert_eq!(d.shown(&st).map(|s| s.timeline), Some(want.clone()));
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!((&st.timeline, st.undo_depth()), (&want, 1));
        assert_eq!(want.tracks[1].clips, alloc::vec![Clip::new(want.tracks[1].clips[0].src, 0, 7, 0), Clip::new(want.tracks[1].clips[0].src, 10, 20, 7)]);
        let (tl, mut st, l, y) = fixture();
        let mut d = Drag::begin_with(&mut st.clone(), l, 78.0, y, true, true, false).unwrap().synced(false);
        d.update(&st, 54.0, y);
        assert!(!d.ripple_all);
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, tl.ripple_trim_out(0, 0, 7).unwrap());
    }

    /// STRIARIPPLETHREE (SR9034) M3: the tool leaves every non-ripple drag alone: a plain trim (no shift) and a body move
    /// stay as begun (`synced(true)` changes nothing), and the plain trim's release is the plain `trim`.
    #[test]
    fn striaripplethree_synced_leaves_other_drags() {
        let (tl, mut st, l, y) = fixture();
        let d0 = Drag::begin_with(&mut st.clone(), l, 78.0, y, false, true, false).unwrap();
        assert_eq!(d0.synced(true), d0);
        let mut d = d0.synced(true);
        d.update(&st, 54.0, y);
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline.tracks[0].clips[1], tl.tracks[0].clips[1], "a plain trim moves no later clip");
        assert_eq!(st.timeline.tracks[1], tl.tracks[1]);
        let (_, mut st, l, y) = fixture();
        let m = Drag::begin_with(&mut st, l, 40.0, y, false, false, false).unwrap();
        assert_eq!(m.kind, DragKind::Move);
        assert_eq!(m.synced(true), m);
    }

    /// STRIARIPPLETHREE (SR9034) M3: under the tool the other track's riders are no snap targets: A1's twin and its later
    /// clip are excluded beside V1's own; off the tool A1's clips stay targets (SR953's riders, V1 only).
    #[test]
    fn striaripplethree_all_riders_cover_every_track() {
        let (_, st, l, y) = fixture();
        let d = Drag::begin_with(&mut st.clone(), l, 78.0, y, true, false, false).unwrap();
        let c = st.timeline.tracks[0].clips[0];
        let own = alloc::vec![(0, 0), (0, 1)];
        assert_eq!(d.all_riders(&st, own.clone(), c), own);
        assert_eq!(d.synced(true).all_riders(&st, own.clone(), c), alloc::vec![(0, 0), (0, 1), (1, 0), (1, 1)]);
    }
}
// ---- STRIATCTHREE (LEDGER SR9030): the ruler reads a drop-frame base (named tail block) ----
// `paint_in` rules a 30000/1001 or 60000/1001 timeline at its nominal: a long mark (and label) where the drop-frame label's
// whole second changes (`edl::drop_number`), so the marks sit on `;00` (or `;02` / `;04` past a minute) labels, the text
// through `edl::timecode_drop`. A `1/n` base takes today's expressions (`t % fps == 0`, `edl::timecode`): every golden holds.

/// STRIATCTHREE (SR9030): whether tick `t` takes the ruler's long mark (`fps` the rate `paint_in` rules at).
fn ruler_second(tl: &Timeline, t: i64, fps: i64) -> bool {
    match edl::ntsc_nominal(tl.tb).filter(|k| tl.fps().is_none() && (*k == 30 || *k == 60)) {
        Some(k) => t == 0 || edl::drop_number(t, k) / k as i64 != edl::drop_number(t - 1, k) / k as i64,
        None => t % fps == 0,
    }
}

/// STRIATCTHREE (SR9030): the ruler's label at tick `t`: drop-frame on a drop-frame base, else `edl::timecode`.
fn ruler_tc(tl: &Timeline, t: i64, fps: i64) -> alloc::string::String {
    match edl::ntsc_nominal(tl.tb).filter(|k| tl.fps().is_none() && (*k == 30 || *k == 60)) {
        Some(k) => edl::timecode_drop(t, k),
        None => edl::timecode(t, fps as u32),
    }
}

#[cfg(test)]
mod striatcthree_tests {
    use super::*;
    use crate::{Clip, Kind, Timebase};

    struct Rec(Vec<(alloc::string::String, f32)>);
    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, x: f32, _: f32, _: (i32, i32)) {
            self.0.push((alloc::string::String::from(s), x));
        }
    }

    /// STRIATCTHREE (SR9030) M3: a 30000/1001 timeline's ruler labels read drop-frame, and the long mark past the first minute
    /// is tick 1800 labelled `00:01:00;02` (no mark on the skipped `;00` / `;01`); the same ticks on 1/30 read non-drop.
    #[test]
    fn striatcthree_ruler_reads_drop_frame() {
        let mut tl = Timeline::new(30);
        let a = tl.add_source("A", 4000);
        let v = tl.add_track(Kind::Video);
        tl.tracks[v].clips.push(Clip::new(a, 0, 4000, 0));
        let mut st = EditorState::new(tl.clone());
        let mut l = Layout::of(640, 200, &st);
        l.zoom = 4;
        l.t0 = 1770;
        let labels = |st: &EditorState| {
            let mut r = Rec(Vec::new());
            paint_in(st, l, Order::Rgba, Some(&mut r as &mut dyn Text), None, None);
            r.0.into_iter().map(|x| x.0).filter(|s| s.len() == 11 && s.as_bytes()[2] == b':').collect::<Vec<_>>()
        };
        let ndf = labels(&st);
        assert!(ndf.contains(&alloc::string::String::from("00:01:00:00")), "{ndf:?}");
        st.timeline.tb = Timebase { num: 1001, den: 30000 };
        let df = labels(&st);
        assert_eq!(df.first().map(|s| s.as_str()), Some("00:00:59;00"), "{df:?}");
        assert!(df.contains(&alloc::string::String::from("00:01:00;02")), "{df:?}");
        assert!(df.iter().all(|s| s.as_bytes()[8] == b';'), "{df:?}");
        assert!(ruler_second(&st.timeline, 1800, 30) && !ruler_second(&st.timeline, 1799, 30) && !ruler_second(&st.timeline, 1801, 30));
        assert!(ruler_second(&st.timeline, 1770, 30), "00:00:59;00 is a whole second");
    }
}

// ---- STRIAZOOMFITTHREE (LEDGER SR9040): the squeezed Layout's page and ruler (named tail block) ----
// `Layout.squeeze` (the editor state's ticks per `zoom` px) is read by every geometry (`x_of`, `tick_at`, `point`, the page
// `Layout::of` and `anchor` hold); at squeeze 1 each expression equals the unsqueezed one, so every golden is unchanged.
// The ruler visits every tick at squeeze 1; squeezed, only the multiples of the smallest `fps * 2^k` ticks whose marks
// stand at least [`RULER_STEP_MIN`] px apart (never a loop over every tick of a long timeline at a far zoom).

/// The closest two squeezed ruler marks may stand (px).
pub const RULER_STEP_MIN: i64 = 8;

impl Layout {
    /// The ticks one window width shows (at least 1).
    pub fn page(&self) -> i64 {
        (self.w as i64 * self.squeeze.max(1) as i64 / self.zoom.max(1) as i64).max(1)
    }
    /// The ticks the ruler visits from `t0` through `t_end`: every one at squeeze 1, else whole seconds (`fps` ticks) in
    /// a power-of-two stride wide enough on screen.
    pub fn ruler_ticks(&self, t_end: i64, fps: i64) -> core::iter::StepBy<core::ops::RangeInclusive<i64>> {
        let sq = self.squeeze.max(1) as i64;
        if sq == 1 {
            return (self.t0..=t_end).step_by(1);
        }
        let s = self.ruler_stride(fps, RULER_STEP_MIN); // STRIAZOOMFITRULERLABELS (SR9960): the one power-of-two stride rule, moved to the file tail
        let start = -((-self.t0).div_euclid(s)) * s;
        (start..=t_end).step_by(s as usize)
    }
}
// ---- STRIATRACKSTHREE (LEDGER SR9038): the track header column (named tail block) ----
// NLE-TRACK-HEADER, opt-in: a face that asks for it ([`Layout::with_headers`]) gets a column [`HEADER_W`] px wide at the
// left of the ruler and the rows; `left` moves every clip's x right by that width through THE two maps (`x_of` /
// `tick_at`), so the ruler, clips, selection, transitions, drags, snap and the playhead all carry it. `hit` finds nothing
// in the column; [`Layout::header_at`] is the header press (a separate pure query: `Hit` keeps its arms). [`paint_headers`]
// names each row by its channel word (`Timeline::track_word`) through the Text hook. `left` is 0 by default (`Layout::of`),
// the kernel never sets it, and then nothing here paints: every golden is byte-identical.

/// The header column's width (px): room for `V9` / `A9` at the label size.
pub const HEADER_W: u32 = 32;

impl Layout {
    /// STRIATRACKSTHREE (SR9038): this layout with the header column when `on` and the canvas is wider than two columns:
    /// `left` = [`HEADER_W`] and the page holding the playhead re-cut for the narrower track area (`Layout::of`'s rule).
    /// Off, too narrow, or a column already cut: unchanged.
    pub fn with_headers(mut self, on: bool, st: &EditorState) -> Layout {
        if on && self.left == 0 && self.w > 2 * HEADER_W {
            self.left = HEADER_W;
            let per = ((self.w - self.left) / self.zoom.max(1)).max(1) as i64;
            self.t0 = st.playhead.max(0) / per * per;
        }
        self
    }
    /// STRIATRACKSTHREE (SR9038): the track row whose header is under `(x, y)`; `None` with no column or off the column.
    pub fn header_at(&self, x: f64, y: f64) -> Option<usize> {
        if self.left == 0 || x < 0.0 || x >= self.left as f64 || y < self.tracks_y as f64 || y >= self.h as f64 {
            return None;
        }
        let row = self.row0 + ((y - self.tracks_y as f64) / self.row_h as f64) as usize; // STRIATRACKORDERDRAG (SR9988): the first shown row, as `hit` reads it (a scrolled header click named the wrong track); STRIATRACKHEIGHTWHEEL (SR9920): the first shown row is under tracks_y, as in `hit` (file tail)
        (row < self.rows).then_some(row)
    }
}

/// STRIATRACKSTHREE (SR9038): the header column over whatever ran left of the page: the ruler's corner, one header per row
/// with a one-pixel edge, and the row's channel word, from the first shown row (`row0`). Nothing at all while `l.left` is 0.
fn paint_headers(c: &mut Canvas, l: Layout, st: &EditorState, labels: &mut Option<&mut dyn Text>) {
    if l.left == 0 {
        return;
    }
    let left = l.left as i64;
    c.rect(0, l.ruler_y as i64, left, l.tracks_y as i64, RULER);
    for row in (0..st.timeline.tracks.len().min(l.rows)).skip(l.row0) { // STRIATRACKHEADERROW0PAINT (SR10102): no header for a row above the band, as the painter's rows (file tail)
        let (y0, y1) = (l.row_y(row), l.row_y(row) + l.row_h as i64);
        c.rect(0, y0, left, y1, RULER);
        c.rect(left - 1, y0, left, y1, TICK);
        if let (Some(text), Some(word)) = (labels.as_mut(), st.timeline.track_word(row)) {
            text.text(c, &word, 4.0, y0 as f32 + 15.0, (0, (left - 1) as i32));
        }
    }
}

// ---- STRIATHUMBNAILSTHREE (LEDGER SR9044): the fade envelope below a tick (named tail block) ----
// [`paint_peaks`] sampled the fade envelope once per tick, so at zoom z > 1 px/tick a fade drew z-column stairs. The mix
// ramps each audio run LINEARLY from `env[0]` to `env[1]` per sample (Stria nle.rs `mix_into`), and runs split at the fade
// edges, which are whole ticks; `schedule::env_q16` is piecewise linear with integer breakpoints. So the envelope at
// `t + r / z` IS `env(t) + (env(t + 1) - env(t)) * r / z`: [`env_sub_q16`] is that, read through the mix's own `env_q16`.
// At one pixel per tick `r` is always 0: the bytes are the old ones.

/// STRIATHUMBNAILSTHREE (SR9044): clip `clip`'s fade envelope (Q16) at the column `dx` px right of its start at `z` px per
/// tick: `env_q16` at the tick under the column, linearly toward the next tick by the column's offset `dx % z` inside it.
fn env_sub_q16(clip: &crate::Clip, dx: i64, z: i64) -> u32 {
    let z = z.max(1);
    let (t, r) = (clip.at + dx.div_euclid(z), dx.rem_euclid(z));
    let e0 = crate::schedule::env_q16(clip, t) as i64;
    if r == 0 {
        return e0 as u32;
    }
    let e1 = crate::schedule::env_q16(clip, t + 1) as i64;
    (e0 + (e1 - e0) * r / z) as u32
}

#[cfg(test)]
mod striathumbnailsthree_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};

    /// A full-scale table and the unity gain (the gain curve is not under test here).
    struct Full(Peaks);
    impl PeakSource for Full {
        fn peaks(&self, _src: SourceId) -> Option<&Peaks> {
            Some(&self.0)
        }
        fn gain_q16(&self, _cdb: i32) -> i64 {
            65536
        }
    }

    #[test]
    fn striathumbnailsthree_env_sub_is_the_tick_at_zoom_one_and_lerps_between() {
        let c = Clip::new(SourceId(0), 0, 50, 10).faded(4, 4);
        for dx in 0..60 {
            assert_eq!(env_sub_q16(&c, dx, 1), crate::schedule::env_q16(&c, c.at + dx), "zoom 1 is the tick: dx {dx}");
            assert_eq!(env_sub_q16(&c, dx * 8, 8), crate::schedule::env_q16(&c, c.at + dx), "a tick's first column is the tick");
        }
        let (e1, e2) = (crate::schedule::env_q16(&c, 11) as i64, crate::schedule::env_q16(&c, 12) as i64);
        assert_eq!(env_sub_q16(&c, 8 + 4, 8) as i64, e1 + (e2 - e1) * 4 / 8, "half way inside tick 1");
        let rising: Vec<u32> = (0..32).map(|dx| env_sub_q16(&c, dx, 8)).collect();
        assert!(rising.windows(2).all(|w| w[0] < w[1]), "the fade-in rises every column: {rising:?}");
        let (fo0, fo1) = (env_sub_q16(&c, 46 * 8 + 3, 8), env_sub_q16(&c, 46 * 8 + 4, 8));
        assert!(fo1 < fo0, "the fade-out falls inside a tick: {fo0} {fo1}");
        std::println!("striathumbnailsthree: env tick1={e1} mid={} tick2={e2}", env_sub_q16(&c, 12, 8));
    }

    #[test]
    fn striathumbnailsthree_fade_in_rises_inside_a_tick() {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(SourceId(0), 0, 50, 0).faded(4, 0)];
        let mut st = EditorState::new(tl);
        st.zoom = 8;
        let l = Layout::of(400, 160, &st);
        let full = Full(Peaks { per_sec: PEAKS_PER_SEC, buckets: alloc::vec![255; 200], chans: Vec::new(), lod: Vec::new() });
        let buf = paint_in(&st, l, Order::Rgba, None, None, Some(&full));
        let b = clip_colour(0, Kind::Audio);
        let ink = [b[0] + WAVE_LIFT, b[1] + WAVE_LIFT, b[2] + WAVE_LIFT, 255];
        let (y0, y1) = (l.row_y(0) + 2, l.row_y(0) + ROW_H as i64 - 2);
        let bar = |x: i64| {
            (y0..y1)
                .filter(|&y| {
                    let i = (y as usize * l.w as usize + x as usize) * 4;
                    buf[i..i + 4] == ink
                })
                .count() as i64
        };
        let x = l.x_of(1);
        let bars: Vec<i64> = (x..x + 8).map(bar).collect();
        std::println!("striathumbnailsthree: fade_in=4 zoom=8 tick1 bars={bars:?}");
        assert!(bars.windows(2).all(|w| w[0] <= w[1]), "nondecreasing inside the tick: {bars:?}");
        assert!(bars[7] > bars[0], "the bar grows inside one tick: {bars:?}");
    }
}
// ---- STRIAXFORMTHREE (LEDGER SR9033): the placement drag on the preview (named tail block) ----
// NLE-XFORM-DRAG: a press in the preview band on the rect of a PLACED primary (`Clip::xform` not [`crate::Xform::NONE`]),
// the video clip at the playhead the schedule shows (`schedule::top`), begins an [`XformDrag`]: within [`XFORM_GRAB`] px of
// a corner of the rect it scales the rect with the opposite corner fixed, elsewhere inside it moves the rect. The picture
// rect `q` is the still letterboxed into the band (`SizePolicy::Letterbox.place`, the geometry SR960's crop drag reads),
// so a pointer delta maps to 1/1000 of the frame through `q`; every result passes SR975's ONE clamp
// ([`crate::Xform::clamped`]). While live the face paints [`XformDrag::shown`] (the clip at the dragged placement) and
// [`paint_xform_drag`] (the dragged rect in [`HANDLE`]); the release commits ONCE through `EditorState::set_xform`. A
// press on an unplaced clip, or outside the rect, is not this drag's (SR960's crop drag owns the picture's edges of an
// unplaced clip). The kernel Player never builds one (it refuses a placed timeline).

/// STRIAXFORMTHREE (SR9033): how near (px) a press must come to a corner of the placed rect to scale it.
pub const XFORM_GRAB: f64 = 6.0;

/// STRIAXFORMTHREE (SR9033): one placement drag on the preview picture (begun by a press, updated by moves, committed ONCE).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XformDrag {
    pub track: usize,
    pub idx: usize,
    /// The picture rect in the preview band at the press (canvas px).
    pub q: yuv_core::scale::Rect,
    /// The corner grabbed (bit 1 right, bit 2 bottom: 0 top-left, 1 top-right, 2 bottom-left, 3 bottom-right); `None` moves.
    pub corner: Option<u8>,
    /// The press and the pointer now (canvas px).
    pub origin: (f64, f64),
    pub at: (f64, f64),
    /// The primary's placement at the press.
    pub xf0: crate::Xform,
    pub nosnap: bool, // STRIAXFORMHANDLES (SR9068): the press's no-snap modifier (Alt), as the body press reads it (file tail)
}

impl XformDrag {
    /// A press at `(x, y)` on layout `l` whose preview still is `sw x sh`: a placement drag when the primary is a placed
    /// video clip shown at the playhead and the press is on its rect (a corner within [`XFORM_GRAB`]); else `None`.
    pub fn begin(st: &EditorState, l: Layout, sw: u32, sh: u32, x: f64, y: f64) -> Option<XformDrag> {
        let (track, idx) = st.selection?;
        let clip = st.selected()?;
        if sw == 0 || sh == 0 || l.w == 0 || l.preview_h == 0 || x < 0.0 || y < 0.0 || x >= l.w as f64 || y >= l.preview_h as f64 {
            return None;
        }
        if st.timeline.tracks.get(track)?.kind != Kind::Video || clip.xform == crate::Xform::NONE || !clip.covers(st.playhead) {
            return None;
        }
        if crate::schedule::top(&st.timeline, Kind::Video, st.playhead) != Some((track, idx)) {
            return None;
        }
        let q = crate::SizePolicy::Letterbox.place(sw as usize, sh as usize, l.w as usize, l.preview_h as usize).dst;
        let d = XformDrag { track, idx, q, corner: None, origin: (x, y), at: (x, y), xf0: clip.xform, nosnap: false };
        let (x0, y0, x1, y1) = d.rect();
        let (x0, y0, x1, y1) = (x0 as f64, y0 as f64, x1 as f64, y1 as f64);
        let mut corner = None;
        let mut best = f64::MAX;
        for (c, cx, cy) in [(0u8, x0, y0), (1, x1, y0), (2, x0, y1), (3, x1, y1)] {
            let (dx, dy) = ((x - cx).abs(), (y - cy).abs());
            if dx < XFORM_GRAB && dy < XFORM_GRAB && dx + dy < best {
                best = dx + dy;
                corner = Some(c);
            }
        }
        if corner.is_none() && (x < x0 || x >= x1 || y < y0 || y >= y1) {
            return None;
        }
        Some(XformDrag { corner, ..d })
    }
    /// The pointer is at `(x, y)`.
    pub fn update(&mut self, x: f64, y: f64) {
        self.at = (x, y);
    }
    /// The placement as the drag stands: the move, or the corner's scale with the opposite corner fixed, through the ONE
    /// clamp ([`crate::Xform::clamped`]).
    pub fn xform(&self) -> crate::Xform {
        let fx = ((self.at.0 - self.origin.0) * 1000.0 / self.q.w.max(1) as f64) as i32;
        let fy = ((self.at.1 - self.origin.1) * 1000.0 / self.q.h.max(1) as f64) as i32;
        let (s, x, y) = (self.xf0.s as i32, self.xf0.x as i32, self.xf0.y as i32);
        let Some(c) = self.corner else { return self.snapped(crate::Xform::clamped(s, x + fx, y + fy), fx, fy) }; // STRIAXFORMHANDLES (SR9068): the frame snap (file tail)
        let (right, bottom) = (c & 1 != 0, c & 2 != 0);
        let d = ((if right { fx } else { -fx }) + (if bottom { fy } else { -fy })) / 2;
        let (ax, ay) = (if right { x } else { x + s }, if bottom { y } else { y + s });
        let room = (if right { 1000 - ax } else { ax }).min(if bottom { 1000 - ay } else { ay }).max(1);
        let t = (s + d).clamp(1, room);
        self.snapped(crate::Xform::clamped(t, if right { ax } else { ax - t }, if bottom { ay } else { ay - t }), fx, fy) // STRIAXFORMHANDLES (SR9068): the frame snap (file tail)
    }
    /// The drag would change the placement.
    pub fn moved(&self) -> bool {
        self.xform() != self.xf0
    }
    /// The dragged placement's rect over the picture `q`: `(x0, y0, x1, y1)` canvas px.
    pub fn rect(&self) -> (i64, i64, i64, i64) {
        let xf = self.xform();
        let (qx, qy, qw, qh) = (self.q.x as i64, self.q.y as i64, self.q.w as i64, self.q.h as i64);
        let (x0, y0) = (qx + qw * xf.x as i64 / 1000, qy + qh * xf.y as i64 / 1000);
        (x0, y0, x0 + (qw * xf.s as i64 / 1000).max(1), y0 + (qh * xf.s as i64 / 1000).max(1))
    }
    /// THE commit of the gesture: ONE `EditorState::set_xform` (nothing when nothing moved); `NoClip` when the primary
    /// changed.
    pub fn finish(&self, st: &mut EditorState) -> Result<(), crate::EditError> {
        if !self.moved() {
            return Ok(());
        }
        if st.selection != Some((self.track, self.idx)) {
            return Err(crate::EditError::NoClip);
        }
        st.set_xform(self.xform())
    }
    /// The state the face paints while the drag is live: a scratch state (no undo stacks) with the clip at the dragged
    /// placement.
    pub fn shown(&self, st: &EditorState) -> Option<EditorState> {
        let mut s = EditorState::new(st.timeline.set_xform(self.track, self.idx, self.xform()).ok()?);
        s.selection = st.selection;
        s.set = st.set.clone();
        s.playhead = st.playhead;
        s.zoom = st.zoom;
        Some(s)
    }
}

/// STRIAXFORMTHREE (SR9033): the live placement drag's rect as a 1 px [`HANDLE`] outline over the painted canvas; `None` (or
/// a canvas of another size) comes back untouched.
pub fn paint_xform_drag(px: Vec<u8>, l: Layout, order: Order, drag: Option<&XformDrag>) -> Vec<u8> {
    let Some(d) = drag else { return px };
    if px.len() != l.w as usize * l.h as usize * 4 {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    let (x0, y0, x1, y1) = d.rect();
    paint_xform_guides(&mut c, d); c.frame(x0, y0, x1, y1, HANDLE); // STRIAXFORMHOVER (SR9107): the snapped frame lines under the outline (file tail)
    c.px
}

#[cfg(test)]
mod striaxformthree_tests {
    use super::*;
    use crate::{Clip, Timeline, Xform};

    /// V1: A 0..20 at 0, placed at [`Xform::PIP`]; A1: A 0..20 at 0; V1's clip selected, playhead 5; the preview band
    /// 320 x 90 over a 160 x 90 still, so the picture `q` is 160 x 90 at (80, 0) and the PIP rect is (196, 65)..(236, 87).
    fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tl = tl.set_xform(0, 0, Xform::PIP).unwrap();
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.playhead = 5;
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        (st, l)
    }

    /// Inside the rect moves it (16 px of a 160 px picture is 100 / 1000), stopped at the frame's edge; a corner scales it
    /// with the opposite corner fixed; the release is ONE undo step; an unplaced clip, a press off the rect, a clip not at
    /// the playhead begin nothing.
    #[test]
    fn striaxformthree_drag_moves_and_scales() {
        let (mut st, l) = fixture();
        let mut d = XformDrag::begin(&st, l, 160, 90, 216.0, 76.0).expect("inside the rect");
        assert_eq!(d.corner, None);
        assert_eq!(d.rect(), (196, 65, 236, 87));
        d.update(200.0, 76.0);
        assert_eq!(d.xform(), Xform { x: 625, y: 725, s: 250 });
        d.update(232.0, 76.0);
        assert_eq!(d.xform(), Xform { x: 750, y: 725, s: 250 }, "stopped at the right edge");
        d.update(200.0, 76.0);
        d.finish(&mut st).unwrap();
        assert_eq!(st.selected().map(|c| c.xform), Some(Xform { x: 625, y: 725, s: 250 }));
        assert_eq!(st.undo_depth(), 1);

        let (st, l) = fixture();
        let mut br = XformDrag::begin(&st, l, 160, 90, 235.0, 86.0).expect("the bottom-right corner");
        assert_eq!(br.corner, Some(3));
        br.update(219.0, 77.0);
        assert_eq!(br.xform(), Xform { x: 725, y: 725, s: 150 }, "the top-left kept");
        br.update(300.0, 200.0);
        assert_eq!(br.xform(), Xform { x: 725, y: 725, s: 275 }, "grown to the frame's edge");
        let mut tl = XformDrag::begin(&st, l, 160, 90, 197.0, 66.0).expect("the top-left corner");
        assert_eq!(tl.corner, Some(0));
        tl.update(181.0, 57.0);
        assert_eq!(tl.xform(), Xform { x: 625, y: 625, s: 350 }, "the bottom-right kept at 975");
        assert!(!XformDrag::begin(&st, l, 160, 90, 216.0, 76.0).unwrap().moved());

        assert!(XformDrag::begin(&st, l, 160, 90, 120.0, 30.0).is_none(), "off the rect");
        let mut off = st.clone();
        off.playhead = 30;
        assert!(XformDrag::begin(&off, l, 160, 90, 216.0, 76.0).is_none(), "the clip not at the playhead");
        let mut plain = st.clone();
        plain.timeline = plain.timeline.set_xform(0, 0, Xform::NONE).unwrap();
        assert!(XformDrag::begin(&plain, l, 160, 90, 160.0, 45.0).is_none(), "an unplaced clip");
    }

    /// No drag paints nothing (byte-identical); a live drag outlines the dragged rect in HANDLE and shows the clip there.
    #[test]
    fn striaxformthree_paint_none_is_identical() {
        let (st, l) = fixture();
        let px = alloc::vec![0u8; l.w as usize * l.h as usize * 4];
        assert_eq!(paint_xform_drag(px.clone(), l, Order::Rgba, None), px, "no drag: byte-identical");
        let mut d = XformDrag::begin(&st, l, 160, 90, 216.0, 76.0).unwrap();
        d.update(200.0, 76.0);
        let out = paint_xform_drag(px.clone(), l, Order::Rgba, Some(&d));
        let (x0, y0, _, _) = d.rect();
        let o = (y0 as usize * l.w as usize + x0 as usize) * 4;
        assert_eq!(&out[o..o + 4], &HANDLE);
        assert_eq!(d.shown(&st).and_then(|s| s.selected()).map(|c| c.xform), Some(Xform { x: 625, y: 725, s: 250 }));
    }
}

// ---- STRIAWAVEFORMSTEREO (LEDGER SR9051): a stereo clip's two envelopes and the peak pyramid (named tail block) ----
// STEREO: a 2-channel source's table keeps one MONO table per channel in `Peaks.chans` ([L, R], each built by THE ONE
// [`peaks_of`] over its de-interleaved channel; `buckets` stays the folded max), and [`paint_peaks`] hands such a table to
// [`paint_sides`], which calls THE SAME [`paint_peaks`] twice through the [`Side`] adapter: L in the body's upper half, R in
// its lower half (same ink, gain, fade envelope, column walk). Every other table has `chans` empty and paints as before.
// LOD: [`Peaks::finish`] (called once the table is whole: Stria's `nle::scan_peaks`) builds `Peaks.lod`, the max pyramid
// (`lod[k - 1][i]` = max of `buckets[i << k .. (i + 1) << k]`, up to one byte), and [`Peaks::range_max`] answers a column's
// bucket range in O(log n) through it: the SAME value as the linear max, so the bars are byte-identical at every zoom, and a
// squeezed zoom (many ticks per pixel) reads a bounded number of bytes per column. No pyramid (a literal, a bare
// `peaks_of`): the linear max. Owed: NLE-WAVEFORM-MULTICHANNEL (more than two channels stay folded).

/// STRIAWAVEFORMSTEREO (SR9051): the per-channel tables of a multi-channel `interleaved` (empty for mono), each through
/// THE ONE [`peaks_of`] (`channels` 1, so its own `chans` is empty). STRIAWAVEMULTI (SR9071): one lane per channel up to
/// [`WAVE_LANES_MAX`] (STRIAWAVEFORMLANEROOM SR9993); past the cap the LAST lane folds the remaining channels (per frame the sample of largest |x|, the
/// value `peaks_of`'s max |x| folds). Two channels: [L, R], as before.
fn sides_of(rate: u32, channels: u16, interleaved: &[f32], per_sec: u32) -> Vec<Peaks> {
    let ch = channels as usize;
    if ch < 2 {
        return Vec::new();
    }
    let lanes = ch.min(WAVE_LANES_MAX); // STRIAWAVEFORMLANEROOM (SR9993): up to ten lanes kept, the painter shows what the body has room for (file tail)
    let frames = interleaved.len() / ch;
    let mut cols: Vec<Vec<f32>> = (0..lanes).map(|_| Vec::with_capacity(frames)).collect();
    for f in interleaved.chunks_exact(ch) {
        for k in 0..lanes - 1 {
            cols[k].push(f[k]);
        }
        let mag = |x: f32| if x < 0.0 { -x } else { x };
        let rest = f[lanes - 1..].iter().copied().fold(0.0f32, |m, x| if mag(x) > mag(m) { x } else { m });
        cols[lanes - 1].push(rest);
    }
    cols.iter().map(|c| peaks_of(rate, 1, c, per_sec)).collect()
}

impl Peaks {
    /// STRIAWAVEFORMSTEREO (SR9051): `more` (the next stretch of the same source at the same `per_sec`) appended: the
    /// buckets, and each channel's table (taken whole on the first stretch). A pyramid built before is dropped (stale).
    pub fn append(&mut self, more: Peaks) {
        if self.buckets.is_empty() && self.chans.is_empty() {
            self.chans = more.chans;
        } else {
            for (a, b) in self.chans.iter_mut().zip(more.chans) {
                a.append(b);
            }
        }
        self.buckets.extend(more.buckets);
        self.lod.clear();
    }

    /// STRIAWAVEFORMSTEREO (SR9051): build the max pyramid of the whole table (and of each channel's): level `k` halves
    /// level `k - 1` by max (a ragged last pair keeps its one byte) until a level holds one byte.
    pub fn finish(&mut self) {
        let mut lod: Vec<Vec<u8>> = Vec::new();
        let mut len = self.buckets.len();
        while len > 1 {
            let up: Vec<u8> = lod.last().unwrap_or(&self.buckets).chunks(2).map(|c| c.iter().copied().max().unwrap_or(0)).collect();
            len = up.len();
            lod.push(up);
        }
        self.lod = lod;
        for c in &mut self.chans {
            c.finish();
        }
    }

    /// STRIAWAVEFORMSTEREO (SR9051): true when `lod` is the pyramid of `buckets` (each level half the one below, rounded
    /// up, down to one byte).
    fn lod_ok(&self) -> bool {
        let mut len = self.buckets.len();
        for t in &self.lod {
            if len <= 1 || t.len() != len.div_ceil(2) {
                return false;
            }
            len = t.len();
        }
        !self.lod.is_empty() && len == 1
    }

    /// STRIAWAVEFORMSTEREO (SR9051): the max of `buckets[b0..b1]` (0 when empty): through the pyramid in O(log n) when
    /// `finish` built it, else the linear max. Both give the same byte.
    pub fn range_max(&self, b0: usize, b1: usize) -> u8 {
        let b1 = b1.min(self.buckets.len());
        if b0 >= b1 {
            return 0;
        }
        if b1 - b0 <= 8 || !self.lod_ok() {
            return self.buckets[b0..b1].iter().copied().max().unwrap_or(0);
        }
        let (mut lo, mut hi, mut k, mut m) = (b0, b1, 0usize, 0u8);
        while lo < hi {
            let t: &[u8] = if k == 0 { &self.buckets } else { &self.lod[k - 1] };
            if lo & 1 == 1 {
                m = m.max(t[lo]);
                lo += 1;
            }
            if hi & 1 == 1 {
                hi -= 1;
                m = m.max(t[hi]);
            }
            lo >>= 1;
            hi >>= 1;
            k += 1;
        }
        m
    }
}

/// STRIAWAVEFORMSTEREO (SR9051): one channel's table presented as a [`PeakSource`] (the face's ONE gain curve kept).
struct Side<'a>(&'a dyn PeakSource, &'a Peaks);

impl PeakSource for Side<'_> {
    fn peaks(&self, _src: crate::SourceId) -> Option<&Peaks> {
        Some(self.1)
    }
    fn gain_q16(&self, cdb: i32) -> i64 {
        self.0.gain_q16(cdb)
    }
}

/// STRIAWAVEFORMSTEREO (SR9051): a stereo table's two envelopes: `body` split at `y0 + (y1 - y0) / 2`, L painted by THE
/// ONE [`paint_peaks`] in the upper half, R in the lower half. STRIAWAVEMULTI (SR9071): `n` lanes, lane `i` in
/// `y0 + h * i / n .. y0 + h * (i + 1) / n` (`h` the body height; `n` 2 is the split above, byte-identical). STRIAWAVEFORMLANEROOM (SR9993): `n` is [`lanes_shown`]; lanes past the room overlay the last strip (their max: the fold).
fn paint_sides(c: &mut Canvas, l: &Layout, body: (i64, i64, i64, i64), clip: &crate::Clip, tb: crate::Timebase, src: &dyn PeakSource, p: &Peaks) {
    let (x0, y0, x1, y1) = body;
    let (h, n) = (y1 - y0, lanes_shown(p.chans.len(), y1 - y0) as i64); // STRIAWAVEFORMLANEROOM (SR9993): as many lanes as the body has room for (file tail)
    for (i, lane) in p.chans.iter().enumerate() {
        let i = (i as i64).min(n - 1); // STRIAWAVEFORMLANEROOM (SR9993): a lane past the room paints in the last strip (file tail)
        paint_peaks(c, l, (x0, y0 + h * i / n, x1, y0 + h * (i + 1) / n), clip, tb, &Side(src, lane));
    }
}

#[cfg(test)]
mod striawaveformstereo_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};

    struct Fixed(Peaks);
    impl PeakSource for Fixed {
        fn peaks(&self, _src: SourceId) -> Option<&Peaks> {
            Some(&self.0)
        }
        fn gain_q16(&self, cdb: i32) -> i64 {
            if cdb == 0 { 65536 } else { libm::round(libm::pow(10.0, cdb as f64 / 2000.0) * 65536.0) as i64 }
        }
    }

    fn table(buckets: Vec<u8>) -> Peaks {
        Peaks { per_sec: PEAKS_PER_SEC, buckets, chans: Vec::new(), lod: Vec::new() }
    }

    fn stereo(lt: u8, rt: u8) -> Peaks {
        Peaks { chans: alloc::vec![table(alloc::vec![lt; 200]), table(alloc::vec![rt; 200])], ..table(alloc::vec![lt.max(rt); 200]) }
    }

    fn one_clip(clip: Clip) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![clip];
        EditorState::new(tl)
    }

    /// The inked pixels of column `x` in rows `ya..yb`.
    fn inked(buf: &[u8], l: &Layout, x: i64, ya: i64, yb: i64) -> i64 {
        let b = clip_colour(0, Kind::Audio);
        let ink = [b[0] + WAVE_LIFT, b[1] + WAVE_LIFT, b[2] + WAVE_LIFT, 255];
        (ya..yb)
            .filter(|&y| {
                let i = (y as usize * l.w as usize + x as usize) * 4;
                buf[i..i + 4] == ink
            })
            .count() as i64
    }

    #[test]
    fn striawaveformstereo_peaks_of_keeps_each_channel() {
        let lr: Vec<f32> = (0..9_600).map(|i| if i % 2 == 0 { 0.25 } else { -0.75 }).collect();
        let p = peaks_of(48_000, 2, &lr, PEAKS_PER_SEC);
        assert!(p.buckets.iter().all(|&b| b == 191), "the folded table unchanged");
        assert_eq!(p.chans.len(), 2);
        assert!(p.chans[0].buckets.iter().all(|&b| b == 64) && p.chans[1].buckets.iter().all(|&b| b == 191));
        assert_eq!((p.chans[0].buckets.len(), p.chans[1].buckets.len()), (p.buckets.len(), p.buckets.len()));
        assert!(p.chans.iter().all(|c| c.chans.is_empty()));
        let mono = alloc::vec![0.5f32; 4_800];
        assert!(peaks_of(48_000, 1, &mono, PEAKS_PER_SEC).chans.is_empty(), "mono: no channel tables");
        assert_eq!(peaks_of(48_000, 6, &mono, PEAKS_PER_SEC).chans.len(), 6, "STRIAWAVEMULTI (SR9071): six channels, six lanes");
        // two one-second stretches appended == one call
        let two: Vec<f32> = (0..2 * 2 * 48_000).map(|i| ((i * 7919) % 1000) as f32 / 1000.0 * if i % 2 == 0 { 1.0 } else { -0.5 }).collect();
        let mut fed = peaks_of(48_000, 2, &two[..2 * 48_000], PEAKS_PER_SEC);
        fed.append(peaks_of(48_000, 2, &two[2 * 48_000..], PEAKS_PER_SEC));
        assert_eq!(fed, peaks_of(48_000, 2, &two, PEAKS_PER_SEC));
        let mut mfed = table(Vec::new());
        mfed.append(peaks_of(48_000, 1, &mono, PEAKS_PER_SEC));
        assert_eq!(mfed, peaks_of(48_000, 1, &mono, PEAKS_PER_SEC), "a mono stretch appends its buckets only");
    }

    #[test]
    fn striawaveformstereo_two_half_height_envelopes() {
        let st = one_clip(Clip::new(SourceId(0), 0, 50, 0));
        let l = Layout::of(320, 160, &st);
        let y0 = l.row_y(0) + 2;
        let y1 = l.row_y(0) + ROW_H as i64 - 2;
        let ym = y0 + (y1 - y0) / 2;
        let paint = |p: Peaks| paint_in(&st, l, Order::Rgba, None, None, Some(&Fixed(p)));
        let lfull = paint(stereo(255, 0));
        let (up, down) = (inked(&lfull, &l, 160, y0, ym), inked(&lfull, &l, 160, ym, y1));
        std::println!("striawaveformstereo: L full / R silent upper={up} lower={down} body={}", y1 - y0);
        assert_eq!((up, down), ((y1 - y0) / 2, 0), "L fills the upper half, R silent");
        let rfull = paint(stereo(0, 255));
        assert_eq!((inked(&rfull, &l, 160, y0, ym), inked(&rfull, &l, 160, ym, y1)), (0, (y1 - y0) / 2), "R fills the lower half");
        let both = paint(stereo(255, 128)); // SR9837 round seven (d1): was stereo(255, 255), whose two full half-body lanes are byte-equal to the full folded bar; R at half scale keeps the folded table's max (255) and makes the two envelopes visible
        assert_ne!(both, paint(table(alloc::vec![255; 200])), "a stereo table paints two envelopes, not the folded bar");
        let ramp: Vec<u8> = (0..200u32).map(|i| (i * 37 % 256) as u8).collect();
        let mut fin = table(ramp.clone());
        fin.finish();
        assert_eq!(paint(fin), paint(table(ramp)), "the pyramid paints the same bytes as the linear max");
        let g = one_clip(Clip::new(SourceId(0), 0, 50, 0).gained(-600));
        let half = paint_in(&g, l, Order::Rgba, None, None, Some(&Fixed(stereo(255, 0))));
        let h6 = inked(&half, &l, 160, y0, ym);
        assert!((h6 - up / 2).abs() <= 1, "-6 dB halves each envelope: {h6} of {up}");
    }

    #[test]
    fn striawaveformstereo_lod_range_max_is_exact() {
        for n in [0usize, 1, 2, 3, 7, 8, 9, 17, 100, 1000, 1023, 1025] {
            let mut s = 12_345u32;
            let mut p = table(
                (0..n)
                    .map(|_| {
                        s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                        (s >> 16) as u8
                    })
                    .collect(),
            );
            p.finish();
            assert_eq!(p.lod.is_empty(), n <= 1);
            if n > 1 {
                assert_eq!(p.lod.last().map(|t| t.len()), Some(1));
                assert_eq!(p.lod.last().unwrap()[0], p.buckets.iter().copied().max().unwrap());
            }
            let step = (n / 37).max(1);
            for b0 in (0..=n).step_by(step) {
                for b1 in (b0..=n + 2).step_by(step) {
                    let lin = p.buckets[b0..b1.min(n)].iter().copied().max().unwrap_or(0);
                    assert_eq!(p.range_max(b0, b1), lin, "n={n} {b0}..{b1}");
                }
            }
        }
        let mut st = stereo(10, 200);
        st.finish();
        assert!(st.chans.iter().all(|c| c.lod.last().map(|t| t[0]) == c.buckets.iter().copied().max()), "each channel gets its pyramid");
        let mut stale = table(alloc::vec![1, 2, 3, 4]);
        stale.finish();
        stale.append(table(alloc::vec![9]));
        assert!(stale.lod.is_empty(), "append drops a pyramid built before");
        assert_eq!(stale.range_max(0, 5), 9);
    }
}
// ---- STRIAKSNAP (LEDGER SR9063): the press's snap rule, one fn both faces call (named tail block) ----
// STRIASNAPTOGGLE (SR892) gave the host face a snap default (`snap_off`, the `snap` word, `n`) and Alt / Option at the
// press inverts it for that drag; the rule was written twice in nle_face.rs and nowhere the kernel Player could reach.
// [`press_nosnap`] is that rule, once: the host's body press and transition-edge press and the Player's band press
// (vplay.rs `edit_press`, its own `snap_off` flipped by `n`, Option read from the kernel's modifier state) all call it.

/// The `nosnap` a press hands [`Drag::begin_with`] / [`Drag::begin_transition_edge`]: Alt / Option held inverts the face's
/// snap default (`snap_off`) for this press only.
pub fn press_nosnap(alt: bool, snap_off: bool) -> bool {
    alt != snap_off
}

#[cfg(test)]
mod striaksnap_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// M3: snap on by default, Alt turns it off; with the default off, Alt turns it back on.
    #[test]
    fn striaksnap_press_nosnap_is_alt_against_the_default() {
        assert!(!press_nosnap(false, false));
        assert!(press_nosnap(true, false));
        assert!(press_nosnap(false, true));
        assert!(!press_nosnap(true, true));
    }

    /// M3: V: A 4..14 and A 30..40, the in mark at 50. A body drag of A 30..40 landing 3 px short of the mark snaps
    /// (guide at 50) when pressed with Alt while the default is off, and moves raw without Alt.
    #[test]
    fn striaksnap_alt_with_default_off_snaps() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 4), Clip::new(a, 20, 30, 30)];
        let st0 = EditorState::new(tl.set_marks((Some(50), None)).unwrap());
        let l = Layout::of_role(Role::Tracks, 800, 96, &st0);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        let x = l.x_of(35) as f64 + 1.0;
        let to = x + 20.0 * z - 3.0;
        let mut st = st0.clone();
        let mut d = Drag::begin_with(&mut st, l, x, y, false, press_nosnap(true, true), false).unwrap();
        d.update(&st, to, y);
        assert_eq!((d.delta, d.guide), (20, Some(50)), "Alt with the default off snaps");
        let mut st = st0.clone();
        let mut d = Drag::begin_with(&mut st, l, x, y, false, press_nosnap(false, true), false).unwrap();
        d.update(&st, to, y);
        assert_eq!((d.delta, d.guide), (19, None), "the default off moves raw");
    }
}
// ---- STRIAKSCRUB (LEDGER SR9060): the scrub step's tick (named tail block) ----

impl Drag {
    /// STRIAKSCRUB (SR9060): THE tick a ruler scrub step shows (the pointer's tick: the press plus the snapped delta);
    /// `None` for any other drag. The host face's `hover` and the kernel Player's per-step seek both read it.
    pub fn scrub_tick(&self) -> Option<i64> {
        (self.kind == DragKind::Scrub).then(|| self.origin_tick + self.delta)
    }
}

#[cfg(test)]
mod kscrub_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// NLEFXA 0..20 at 0 and NLEFXA 20..30 at 20, the view band `Role::Tracks` 320x56 (the slip fixture's shape).
    fn kscrub_fixture() -> (EditorState, Layout, f64) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(a, 20, 30, 20)];
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l, l.zoom as f64)
    }

    /// STRIAKSCRUB M3: a ruler press (no snap) at tick 5 moved five ticks right is the scrub step at tick 10.
    #[test]
    fn striakscrub_scrub_tick_is_the_pointer() {
        let (mut st, l, z) = kscrub_fixture();
        let (x, y) = (l.x_of(5) as f64 + z / 2.0, l.ruler_y as f64 + RULER_H as f64 / 2.0);
        let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
        assert_eq!(d.kind, DragKind::Scrub);
        assert_eq!(d.scrub_tick(), Some(d.origin_tick));
        d.update(&st, x + 5.0 * z, y);
        assert_eq!(d.scrub_tick(), Some(d.origin_tick + 5));
        assert_eq!(d.origin_tick, 5);
    }

    /// STRIAKSCRUB M3: a press on a clip body (a Move) names no scrub tick.
    #[test]
    fn striakscrub_scrub_tick_none_off_ruler() {
        let (mut st, l, z) = kscrub_fixture();
        let (x, y) = (l.x_of(25) as f64 + z / 2.0, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        let d = Drag::begin_with(&mut st, l, x, y, false, false, false).unwrap();
        assert_eq!(d.kind, DragKind::Move);
        assert_eq!(d.scrub_tick(), None);
    }
}

// ---- STRIAGAINENVELOPE (LEDGER SR9047): the selected audio clip's gain envelope on its body (named tail block) ----
// The selected AUDIO clip with gain points shows them over its body: a 1-px polyline at [`gain_y`] of the heard clip gain
// (`gain_cdb + gain_env.at(source tick)`) across the body columns, each column joined to the last by a vertical run, and a
// 3x3 dot at each point whose source tick lies in `src_in..src_out`. Nothing for no selection, a video clip or an empty
// envelope, so every golden and the kernel view pin are unchanged.

/// STRIAGAINENVELOPE (SR9047): the envelope's ink.
pub const ENV_INK: [u8; 4] = [0xff, 0x90, 0x40, 255];

/// THE envelope painter (see the block comment); the body rect is [`paint_in`]'s for that clip.
pub fn paint_gain_env(c: &mut Canvas, l: &Layout, st: &EditorState) {
    let Some((row, _)) = st.selection else { return };
    let Some(clip) = st.selected() else { return };
    if clip.gain_env.is_empty() || st.timeline.tracks.get(row).is_none_or(|t| t.kind != Kind::Audio) {
        return;
    }
    let y0 = l.row_y(row);
    let (x0, y1, x1) = (l.x_of(clip.at) + 1, y0 + l.row_h as i64 - 2, l.x_of(clip.end()) - 1);
    let (top, bottom) = gain_env_rows(l, row); debug_assert_eq!(bottom, y1 - 1); // STRIAGAINENVDRAG (SR9082): the ONE body-row rule the hit shares (file tail)
    if x1 - x0 < 2 || bottom - top < 2 {
        return;
    }
    let (xa, z) = (l.x_of(clip.at), l.zoom.max(1) as i64);
    let y_at = |s: i64| gain_y(clip.gain_cdb.saturating_add(clip.gain_env.at(s)), top, bottom);
    let mut prev: Option<i64> = None;
    for x in x0.max(0)..x1.min(c.w as i64) {
        let t = clip.at + (x - xa).max(0) / z;
        let y = y_at(clip.key_tick(t)); // STRIAGAINENVRATE (SR10009): the source tick played (file tail)
        let (a, b) = match prev {
            Some(p) => (p.min(y), p.max(y)),
            None => (y, y),
        };
        c.rect(x, a, x + 1, b + 1, ENV_INK);
        prev = Some(y);
    }
    for &(s, _) in clip.gain_env.points().iter().filter(|p| clip.src_in <= p.0 && p.0 < clip.src_out) {
        let (x, y) = (l.x_of(clip.key_at(s)), y_at(s));
        c.rect((x - 1).max(x0), (y - 1).max(top), (x + 2).min(x1), (y + 2).min(bottom + 1), ENV_INK);
    }
}

#[cfg(test)]
mod striagainenvelope_tests {
    use super::*;
    use crate::{Clip, GainEnv};

    fn st(clip: Clip, select: bool) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![clip];
        let mut st = EditorState::new(tl);
        if select {
            st.select(0, 0).unwrap();
        }
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    fn has_ink(px: &[u8]) -> bool {
        px.chunks(4).any(|p| p == ENV_INK)
    }

    /// M3: an empty envelope, or an unselected clip, paints byte-identical to the plain clip; the selected clip with a
    /// ramp shows the ink, higher (smaller row) at the 0 dB end than at the -12 dB end, and a dot at each point.
    #[test]
    fn striagainenvelope_band() {
        let c = Clip::new(crate::SourceId(0), 0, 20, 0);
        let (s0, l) = st(c, true);
        let plain = paint_in(&s0, l, Order::Rgba, None, None, None);
        assert!(!has_ink(&plain));
        let e = GainEnv::EMPTY.with(4, -1200).unwrap().with(16, 0).unwrap();
        let (s1, l1) = st(Clip { gain_env: e, ..c }, false);
        let (s_plain, _) = st(c, false);
        assert_eq!(paint_in(&s1, l1, Order::Rgba, None, None, None), paint_in(&s_plain, l1, Order::Rgba, None, None, None), "unselected: nothing");
        let (s2, l2) = st(Clip { gain_env: e, ..c }, true);
        let px = paint_in(&s2, l2, Order::Rgba, None, None, None);
        assert!(has_ink(&px));
        let rows = |x: i64| (0..56i64).filter(|&y| px[((y * 320 + x) * 4) as usize..((y * 320 + x) * 4 + 4) as usize] == ENV_INK).collect::<Vec<i64>>();
        let (lo, hi) = (rows(l2.x_of(2)), rows(l2.x_of(18)));
        assert!(!lo.is_empty() && !hi.is_empty());
        assert!(hi[0] < lo[0], "0 dB sits higher than -12 dB: {hi:?} {lo:?}");
        assert!(rows(l2.x_of(4) - 1).len() >= 3, "the dot at source tick 4");
    }
}
// ---- STRIAKTITLE (LEDGER SR9009): the title card's rules, both faces' (named tail block) ----
/// STRIAKTITLE (LEDGER SR9009): a title card's frame size when nothing else sizes it (Stria's render and the kernel Player).
pub const TITLE_SIZE: (u32, u32) = (1280, 720);
/// STRIAKTITLE: the title ink (straight alpha) on its opaque black card.
pub const TITLE_INK: [u8; 4] = [255, 255, 255, 255];

/// STRIAKTITLE: the frame size a title asks for — `None` when no video step (its own source or a transition's outgoing)
/// is a title (`crate::Source::title`); else the first untitled source in `tl.sources` that `size` answers (its video
/// width x height, both nonzero), else [`TITLE_SIZE`]. Both faces call it only when no media step sized the frame.
pub fn title_size(tl: &Timeline, steps: &[crate::schedule::Step], size: impl Fn(crate::SourceId) -> Option<(u32, u32)>) -> Option<(u32, u32)> {
    let titled = |src: crate::SourceId| tl.source(src).is_some_and(|s| s.title.is_some());
    let has_title = steps.iter().filter(|s| s.kind == Kind::Video).flat_map(|s| [s.src, s.vmix.and_then(|m| m.src)]).flatten().any(titled);
    if !has_title {
        return None;
    }
    Some(tl.sources.iter().filter(|s| s.title.is_none()).find_map(|s| size(s.id)).unwrap_or(TITLE_SIZE))
}

/// STRIAKTITLE: where a title card's one line sits on a `w` x `h` card — `measure(px)` is the line's `(width, ascent,
/// descent)` drawn at `px`. The line is `h / 10` px (8 at least), shrunk once to 90% of the width when wider (1 px at
/// least), centred: returns `(px, x, baseline)`, `x` and `baseline` rounded.
pub fn title_fit(w: u32, h: u32, measure: &mut dyn FnMut(f32) -> (f32, f32, f32)) -> (f32, f32, f32) {
    title_fit_styled(w, h, 10, 0, measure) // STRIAKTITLESTYLE (LEDGER SR9100): the default style through the one styled fit (file tail)
}

#[cfg(test)]
mod striaktitle_tests {
    use super::*;
    use crate::{Clip, SourceId, Timeline};

    /// Every frame a key, no length known: the schedule's view of a fixed GOP-1 source.
    struct Idx;
    impl crate::SourceIndex for Idx {
        fn duration(&self, _: SourceId) -> Option<i64> {
            None
        }
        fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
            Some(t_ns)
        }
    }

    /// A video track of media `A` (ticks 0..10) then, when `title`, source `T1` titled (ticks 10..20).
    fn tl(title: bool) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_source("T1", 125);
        if title {
            tl.sources[1].title = Some(alloc::string::String::from("Hello"));
        }
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(t, 0, 10, 10)];
        tl
    }

    fn steps(tl: &Timeline) -> Vec<crate::schedule::Step> {
        crate::schedule::schedule(tl, 0..tl.end(), &Idx).unwrap()
    }

    #[test]
    fn striaktitle_title_size_none_without_title() {
        let t = tl(false);
        assert_eq!(title_size(&t, &steps(&t), |_| Some((640, 360))), None);
    }

    #[test]
    fn striaktitle_title_size_first_untitled_size() {
        let t = tl(true);
        let asked = core::cell::Cell::new(0u32);
        let got = title_size(&t, &steps(&t), |id| {
            asked.set(asked.get() + 1);
            assert_eq!(id, SourceId(0), "only an untitled source is asked");
            Some((640, 360))
        });
        assert_eq!(got, Some((640, 360)));
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn striaktitle_title_size_default_when_no_media() {
        let t = tl(true);
        assert_eq!(title_size(&t, &steps(&t), |_| None), Some(TITLE_SIZE));
    }

    /// A line 10 px wide per px of size, ascent 0.8 px and descent 0.2 px per px.
    #[test]
    fn striaktitle_title_fit_centres_and_shrinks_once() {
        let mut lin = |px: f32| (px * 10.0, px * 0.8, px * 0.2);
        // 1000 x 100: 10 px, 100 wide, fits; x = 450, baseline = (100 + 8 - 2) / 2 = 53.
        assert_eq!(title_fit(1000, 100, &mut lin), (10.0, 450.0, 53.0));
        // 100 x 100: 10 px is 100 wide > 90: shrunk once to 9 px (90 wide), x = 5, baseline = (100 + 7.2 - 1.8) / 2 = 53.
        assert_eq!(title_fit(100, 100, &mut lin), (9.0, 5.0, 53.0));
        // a 40 px tall card still asks 8 px (the floor); measured once when it fits.
        let mut n = 0;
        let (px, _, _) = title_fit(1000, 40, &mut |p| {
            n += 1;
            (p, 0.0, 0.0)
        });
        assert_eq!((px, n), (8.0, 1));
    }
}
// ---- STRIAKMETER (LEDGER SR9058): the one meter strip, its hold and clip latch, both faces (named tail block) ----
//
// Moved from Stria's nle_face.rs (NLE4C SR301, STRIAMETERSCLIPHOLD SR862, STRIAMETERCLIPVERB SR902, STRIAMETERSMORE
// SR962, STRIAMETERSNEXT SR996) and nle.rs (`MeterLevel`), so the host face and the kernel Player's band paint ONE strip
// by ONE layout and hold ONE peak rule. The readings are audio_core's `meter::Meter` on both faces (not linked here).

/// One meter's reading. `track` is the audio track's index in [`Timeline::tracks`], `None` the master.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterLevel {
    pub track: Option<usize>,
    pub peak_db: f64,
    pub rms_db: f64,
}

/// The meter strip's width (px), at the canvas's right edge.
pub const METER_W: u32 = 6;
/// The strip's bottom: readings at or below this are an empty bar (linear in dB up to 0 dBFS).
pub const METER_VIEW_DB: f64 = -60.0;
pub const METER_BG: [u8; 4] = [0x10, 0x10, 0x14, 255];
pub const METER_RMS: [u8; 4] = [0x40, 0xd0, 0x60, 255];
pub const METER_PEAK: [u8; 4] = [0xff, 0xe0, 0x40, 255];
/// How long the strip's peak line stands at the highest reading, in seconds of the face clock (`2 * fps` ticks).
pub const METER_HOLD_S: u32 = 2;
/// A reading at or above this latches the clip cap: between the 16-bit rail (32767 / 32768 = -0.000265 dBFS, what
/// `render` clamps a sum to) and the next code below it (32766 / 32768 = -0.00053 dBFS).
pub const METER_CLIP_DB: f64 = -0.0003;
pub const METER_CLIP: [u8; 4] = [0xff, 0x30, 0x30, 255];
/// The clip cap's height (px) at the top of a latched meter.
pub const METER_CLIP_H: i64 = 3;

/// The hold's length in face-clock ticks for a timeline at `fps` (25 when it has none): `METER_HOLD_S * fps`.
pub fn meter_hold_ticks(fps: Option<u32>) -> u32 {
    METER_HOLD_S * fps.unwrap_or(25).max(1)
}

/// The face's display rule over the meters' readings: a held peak per meter (`(key, held dBFS, ticks left)`, the key
/// `MeterLevel::track`) and the meters that reached the rail (latched until a click on that meter). One owner thread.
#[derive(Debug, Clone, Default)]
pub struct MeterHold {
    /// `(key, held dBFS, ticks left)`; pub so Stria's SR862 test still reads the ticks left after the move (write through
    /// [`MeterHold::step`] / [`MeterHold::clear`]).
    pub held: Vec<(Option<usize>, f64, u32)>,
    pub clipped: Vec<Option<usize>>,
}

impl MeterHold {
    /// One face-clock tick: every hold ages by one (dropped at 0); then, when `levels` are given (playing), a reading
    /// above its hold (or with none) holds for `ticks`, and a reading at [`METER_CLIP_DB`] latches its meter.
    pub fn step(&mut self, levels: Option<&[MeterLevel]>, ticks: u32) {
        self.held.retain_mut(|h| {
            h.2 = h.2.saturating_sub(1);
            h.2 > 0
        });
        for lv in levels.unwrap_or(&[]) {
            match self.held.iter_mut().find(|h| h.0 == lv.track) {
                Some(h) if lv.peak_db > h.1 => (h.1, h.2) = (lv.peak_db, ticks),
                Some(_) => {}
                None if ticks > 0 => self.held.push((lv.track, lv.peak_db, ticks)),
                None => {}
            }
            if lv.peak_db >= METER_CLIP_DB && !self.clipped.contains(&lv.track) {
                self.clipped.push(lv.track);
            }
        }
    }
    /// The readings as the strip shows them: each peak raised to its meter's standing hold (the identity with none).
    pub fn shown(&self, mut levels: Vec<MeterLevel>) -> Vec<MeterLevel> {
        for lv in &mut levels {
            if let Some(h) = self.held.iter().find(|h| h.0 == lv.track) {
                lv.peak_db = lv.peak_db.max(h.1);
            }
        }
        levels
    }
    /// What the strip paints: the readings through the hold while playing, nothing when stopped (never a frozen reading).
    pub fn strip(&self, playing: bool, levels: Vec<MeterLevel>) -> Vec<MeterLevel> {
        if playing { self.shown(levels) } else { Vec::new() }
    }
    /// A hold still stands (the face clock must keep counting).
    pub fn pending(&self) -> bool {
        !self.held.is_empty()
    }
    /// The latched meters, in latch order.
    pub fn clipped(&self) -> &[Option<usize>] {
        &self.clipped
    }
    /// Clear one meter's latch; false when it was not latched.
    pub fn unclip(&mut self, key: Option<usize>) -> bool {
        let n = self.clipped.len();
        self.clipped.retain(|k| *k != key);
        self.clipped.len() != n
    }
    /// Drop every peak hold and every clip latch (Stria's `meters-reset` word, SR902).
    pub fn clear(&mut self) {
        self.held.clear();
        self.clipped.clear();
    }
    /// The standing holds `(key, held dBFS)`, in hold order (the witness's `"held"`, SR962); empty with none.
    pub fn held(&self) -> Vec<(Option<usize>, f64)> {
        self.held.iter().map(|h| (h.0, h.1)).collect()
    }
}

/// The rect `(x0, y0, x1, y1)` of meter `key` on `l`, as [`paint_meters`] lays it out (a track's inside its row, the
/// master down the preview band); `None` where that meter has no bar (the master on a layout with no preview band).
pub fn meter_rect(l: Layout, key: Option<usize>) -> Option<(i64, i64, i64, i64)> {
    let (x1, x0) = (l.w as i64 - 1, l.w as i64 - 1 - METER_W as i64);
    let (y0, y1) = match key {
        Some(t) if t < l.rows && t >= l.row0 => (l.row_y(t) + 2, l.row_y(t) + l.row_h as i64 - 2), // STRIATRACKHEIGHTSCROLL (SR9356): no meter for a row above the band
        Some(_) => return None,
        None => (1, l.preview_h as i64 - 1),
    };
    (y1 - y0 >= 2).then_some((x0, y0, x1, y1))
}

/// The meter strip over a painted canvas: each audio track's bar inside its row, the master's down the preview band, at
/// x `w - METER_W - 1 .. w - 1`; the RMS filled from the bottom, the peak a 1 px line, both linear in dB over
/// [`METER_VIEW_DB`]..0. No levels paint nothing.
pub fn paint_meters(px: Vec<u8>, l: Layout, order: Order, levels: &[MeterLevel]) -> Vec<u8> {
    if levels.is_empty() {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    let (x1, x0) = (l.w as i64 - 1, l.w as i64 - 1 - METER_W as i64);
    let frac = |db: f64| ((db - METER_VIEW_DB) / -METER_VIEW_DB).clamp(0.0, 1.0);
    for lv in levels {
        let Some((_, y0, _, y1)) = meter_rect(l, lv.track) else { continue };
        let span = (y1 - y0) as f64;
        c.rect(x0, y0, x1, y1, METER_BG);
        let fill = math_core::round(frac(lv.rms_db) * span) as i64;
        c.rect(x0, y1 - fill, x1, y1, METER_RMS);
        let pk = math_core::round(frac(lv.peak_db) * span) as i64;
        if pk > 0 {
            let y = (y1 - pk).max(y0);
            c.rect(x0, y, x1, y + 1, METER_PEAK);
        }
    }
    c.px
}

/// The clip caps over a painted canvas: [`METER_CLIP`] across the top [`METER_CLIP_H`] px of each latched meter's rect,
/// playing or stopped. No latch paints nothing.
pub fn paint_meter_clips(px: Vec<u8>, l: Layout, order: Order, clipped: &[Option<usize>]) -> Vec<u8> {
    if clipped.is_empty() {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    for &key in clipped {
        if let Some((x0, y0, x1, y1)) = meter_rect(l, key) {
            c.rect(x0, y0, x1, (y0 + METER_CLIP_H).min(y1), METER_CLIP);
        }
    }
    c.px
}

#[cfg(test)]
mod striakmeter_tests {
    use super::*;
    use crate::{Clip, SourceId};

    /// Two tracks (video 0, audio 1), one clip each, 25 fps: the band's layout the kernel Player paints.
    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let v = tl.add_track(Kind::Video);
        let a = tl.add_track(Kind::Audio);
        tl.tracks[v].clips.push(Clip::new(SourceId(1), 0, 50, 0));
        tl.tracks[a].clips.push(Clip::new(SourceId(1), 0, 50, 0));
        EditorState::new(tl)
    }

    /// M3: on the Player's band (`Role::Tracks`: no preview band) each track has its bar inside its row and the master
    /// has none; a full reading fills the track's rect, no level paints nothing.
    #[test]
    fn striakmeter_tracks_band_has_track_bars_no_master() {
        let st = st();
        let l = Layout::of_role(Role::Tracks, 320, RULER_H + 2 * ROW_H, &st);
        assert_eq!(meter_rect(l, None), None, "no master bar without a preview band");
        let (x0, y0, x1, y1) = meter_rect(l, Some(1)).expect("track 1's bar");
        assert_eq!((x0, x1), (320 - 1 - METER_W as i64, 319));
        assert_eq!((y0, y1), (l.row_y(1) + 2, l.row_y(1) + ROW_H as i64 - 2));
        assert_eq!(meter_rect(l, Some(2)), None);
        let base = vec![0u8; 320 * l.h as usize * 4];
        assert_eq!(paint_meters(base.clone(), l, Order::Rgba, &[]), base);
        assert_eq!(paint_meter_clips(base.clone(), l, Order::Rgba, &[]), base);
        let full = [MeterLevel { track: Some(1), peak_db: 0.0, rms_db: 0.0 }, MeterLevel { track: None, peak_db: 0.0, rms_db: 0.0 }];
        let px = paint_meters(base.clone(), l, Order::Rgba, &full);
        let at = |x: i64, y: i64| px[((y as usize) * 320 + x as usize) * 4..((y as usize) * 320 + x as usize) * 4 + 4].to_vec();
        for y in y0..y1 {
            for x in x0..x1 {
                assert!(at(x, y) == METER_RMS.to_vec() || at(x, y) == METER_PEAK.to_vec(), "({x}, {y})");
            }
        }
        assert_eq!(at(x0, 0), vec![0u8; 4], "the master paints nothing on the band");
    }

    /// M3: the strip rule: nothing when stopped, the hold's raised peaks while playing, the identity with no hold.
    #[test]
    fn striakmeter_strip_rule() {
        let lv = |db: f64| MeterLevel { track: Some(1), peak_db: db, rms_db: -40.0 };
        let mut h = MeterHold::default();
        assert_eq!(h.strip(true, vec![lv(-20.0)]), vec![lv(-20.0)], "no hold: identity");
        assert!(h.strip(false, vec![lv(-20.0)]).is_empty(), "stopped: nothing");
        h.step(Some(&[lv(-6.0)]), 10);
        assert_eq!(h.strip(true, vec![lv(-20.0)])[0].peak_db, -6.0, "the held peak");
        assert!(h.pending());
        h.clear();
        assert!(!h.pending() && h.clipped().is_empty() && h.held().is_empty());
    }

    /// M3: the hold's length is `METER_HOLD_S` seconds of ticks, 25 fps with no rate, never zero.
    #[test]
    fn striakmeter_hold_ticks() {
        assert_eq!(meter_hold_ticks(Some(30)), METER_HOLD_S * 30);
        assert_eq!(meter_hold_ticks(None), METER_HOLD_S * 25);
        assert_eq!(meter_hold_ticks(Some(0)), METER_HOLD_S);
    }
}

// ---- STRIAKSTEREOWAVE (LEDGER SR9074): the finished table's held size (named tail block) ----
// A face that caps the memory its peak tables hold (the kernel Player's KPEAK_BYTES, SR9059) must count what a FINISHED
// table really keeps: the folded `buckets`, plus the L / R tables of a 2-channel source (SR9051 `sides_of`), each with the
// max pyramid [`Peaks::finish`] builds (ceil-halves down to one byte). [`peaks_bytes`] is that count from the bucket count
// and channel count alone, so the cap can refuse BEFORE the scan. Owed: NLE-WAVEFORM-KERNEL-STEREO (the Player's scan
// built by `append` + `finish` and its cap through this fn, applied when SR9059 folds onto SR9051).

/// STRIAKSTEREOWAVE (SR9074): the bytes a table of `buckets` buckets holds once [`Peaks::finish`] ran: (1 table for mono, or
/// 1 + min(channels, [`WAVE_LANES_MAX`]) for a multi-channel source, 3 for stereo) x (`buckets` + its pyramid's level lengths).
pub fn peaks_bytes(buckets: usize, channels: u16) -> usize {
    let (mut len, mut one) = (buckets, buckets);
    while len > 1 {
        len = len.div_ceil(2);
        one += len;
    }
    one * if channels >= 2 { 1 + (channels as usize).min(WAVE_LANES_MAX) } else { 1 } // STRIAREPAIRTIMELINE: the folded table plus one lane per channel up to WAVE_LANES_MAX, as `sides_of` keeps them (2 channels: 3, as before)
}

#[cfg(test)]
mod striakstereowave_tests {
    extern crate std;
    use super::*;

    /// The bytes a table really holds: buckets, every pyramid level, and each channel table's own.
    fn held(p: &Peaks) -> usize {
        p.buckets.len() + p.lod.iter().map(|t| t.len()).sum::<usize>() + p.chans.iter().map(held).sum::<usize>()
    }

    #[test]
    fn striakstereowave_peaks_bytes_matches_finish() {
        for ch in [1u16, 2, 6] {
            for n in [0usize, 1, 2, 3, 101, 1025] {
                let pcm = alloc::vec![0.5f32; n * 480 * ch as usize];
                let mut p = peaks_of(48_000, ch, &pcm, PEAKS_PER_SEC);
                assert_eq!(p.buckets.len(), n);
                p.finish();
                assert_eq!(held(&p), peaks_bytes(n, ch), "ch={ch} n={n}");
            }
        }
        assert_eq!(peaks_bytes(360_000, 2), 3 * peaks_bytes(360_000, 1), "stereo: three tables");
        assert!(peaks_bytes(360_000, 1) < 2 * 360_000 + 20, "a pyramid adds under the table's own size");
    }
}
// ---- STRIAXFORMKEYSNAV (LEDGER SR9069): a keyed clip's placement points marked on its body (named tail block) ----
// One 3 px x 7 px [`XKEY`] mark centred on each point a clip shows ([`crate::Clip::point_ticks`]), at the body's vertical
// middle, painted over the selection and under the transitions and the playhead. An unkeyed clip paints nothing here.

/// A placement point's mark.
pub const XKEY: [u8; 4] = [0xff, 0xff, 0xff, 255];

/// Every keyed clip's point marks (nothing when no clip has points).
fn paint_xkeys(c: &mut Canvas, l: Layout, st: &EditorState) {
    for (row, track) in st.timeline.tracks.iter().enumerate() {
        let ym = l.row_y(row) + l.row_h as i64 / 2;
        for clip in track.clips.iter().filter(|cl| !cl.xkeys.is_empty()) {
            for t in clip.point_ticks() {
                let x = l.x_of(t);
                c.rect(x - 1, ym - 3, x + 2, ym + 4, XKEY);
            }
        }
    }
}
// ---- STRIAKWAVEFORM (LEDGER SR9059): the peak want rule (named tail block) ----
// WHICH source's peak table a face scans next for the waveforms [`paint_peaks`] paints: lifted from Stria's
// `Face::wave_fill` so the host face and the kernel Player (vplay.rs `peaks_step`) read ONE rule. Every clip on an AUDIO
// track, tracks in order then clips in order, whose source is not held yet (held: scanned, queued or refused; the face
// owns the cache, the decode and the bound). Not the visible clips only: a table is per source, scanned once.

/// THE peak want rule (the block's head): the next source to scan for `tl`, or `None` when every audio clip's source is
/// held. `have(src)`: true once the face holds (or has asked for) that source's table.
pub fn peaks_want(tl: &Timeline, have: &dyn Fn(crate::SourceId) -> bool) -> Option<crate::SourceId> {
    tl.tracks.iter().filter(|tr| tr.kind == Kind::Audio).flat_map(|tr| tr.clips.iter()).map(|c| c.src).find(|s| !have(*s))
}

#[cfg(test)]
mod striakwaveform_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};
    use alloc::collections::BTreeSet;
    use core::cell::RefCell;

    /// Sources A..D; track 0 video (D), track 1 audio (B then A), track 2 audio (A then C).
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        for n in ["A", "B", "C", "D"] {
            tl.add_source(n, 60);
        }
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(SourceId(3), 0, 50, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(SourceId(1), 0, 20, 0), Clip::new(SourceId(0), 0, 20, 20)];
        tl.tracks[2].clips = alloc::vec![Clip::new(SourceId(0), 10, 30, 0), Clip::new(SourceId(2), 0, 20, 30)];
        tl
    }

    #[test]
    fn striakwaveform_peaks_want_order_audio_only() {
        let tl = tl();
        let held: RefCell<BTreeSet<SourceId>> = RefCell::new(BTreeSet::new());
        let mut order = Vec::new();
        while let Some(s) = { let h = held.borrow(); peaks_want(&tl, &|s| h.contains(&s)) } {
            assert!(order.len() < 10, "the want rule must run dry");
            order.push(s);
            held.borrow_mut().insert(s);
        }
        assert_eq!(order, alloc::vec![SourceId(1), SourceId(0), SourceId(2)], "audio tracks in order, clips in order, each source once; the video source never");
        std::println!("striakwaveform: want order {order:?}");
    }

    #[test]
    fn striakwaveform_peaks_want_skips_held_and_runs_dry() {
        let tl = tl();
        assert_eq!(peaks_want(&tl, &|s| s == SourceId(1)), Some(SourceId(0)));
        assert_eq!(peaks_want(&tl, &|s| s != SourceId(2)), Some(SourceId(2)));
        assert_eq!(peaks_want(&tl, &|_| true), None);
        assert_eq!(peaks_want(&Timeline::new(25), &|_| false), None, "no tracks: nothing wanted");
    }

    /// The kernel's scan step (vplay.rs `peaks_step`): a tenth of a second when the rate is a whole number of buckets, else a
    /// second; fed one after another, the table is the one call's.
    #[test]
    fn striakwaveform_peaks_of_bucket_aligned_steps() {
        for (rate, ch) in [(48_000u32, 2u16), (44_100, 1), (22_050, 1)] {
            let n = rate as usize * 2 + rate as usize / 3; // 2.33 s: a short last step
            let pcm: Vec<f32> = (0..n * ch as usize).map(|i| ((i * 7919 % 1000) as f32 / 1000.0) * if i % 3 == 0 { -1.0 } else { 1.0 }).collect();
            let step = (if rate % PEAKS_PER_SEC == 0 { rate / 10 } else { rate }) as usize * ch as usize;
            let mut fed = Vec::new();
            for chunk in pcm.chunks(step) {
                fed.extend(peaks_of(rate, ch, chunk, PEAKS_PER_SEC).buckets);
            }
            assert_eq!(fed, peaks_of(rate, ch, &pcm, PEAKS_PER_SEC).buckets, "rate {rate}");
        }
    }
}
// ---- STRIAHISTORYRIPPLE (LEDGER SR9072): the drag's one word fn (named tail block) ----
// [`Drag::finish`] arms the word [`Drag::word`] gives: the kind's word ([`DragKind::word`]), or what a trim drag's commit
// is when its state beyond the kind changes the op (a roll, a ripple, an all-tracks ripple: [`Drag::commit_word`]). This is
// the one place a drag's state beyond its kind names the entry (`drag roll +2`, `drag ripple out -3`, `drag ripple-all in +1`;
// NLE-UNDO-HISTORY-RIPPLE-DRAG BUILT by SR9954). A set's clip count is added by `EditorState::arm_word` (`counted_word`).

impl Drag {
    /// The word this drag names its undo entry with; `None` for the kinds that commit nothing (marquee, scrub).
    pub fn word(&self) -> Option<alloc::string::String> {
        self.commit_word().or(self.kind.word()).map(|w| alloc::format!("{w} {:+}", self.delta)) // STRIAUNDOHISTRIPPLEDRAG (SR9954): a roll / ripple / ripple-all trim names its commit (file tail); STRIAHISTORYNAMES (SR9106): the kind's word and the delta it commits (`drag slip -5`)
    }
}
// ---- STRIAXFORMHANDLES (LEDGER SR9068): corner handles on a placed clip and the frame snap (named tail block) ----
// NLE-XFORM-DRAG-HANDLES: [`XformDrag::rest`] is SR9033's own press rule (`XformDrag::begin`) pressed at the centre of the
// selected clip's placed rect, so the handles show exactly where a press would begin a placement drag (a placed, selected
// video clip shown at the playhead by `schedule::top`); [`paint_xform_handles`] paints four [`XFORM_HANDLE`] px squares
// in [`HANDLE`] on that rect's corners (inside [`XFORM_GRAB`], so a handle is where a corner press lands), and nothing
// without a drag or a rest rect. NLE-XFORM-DRAG-SNAP: both returns of [`XformDrag::xform`] pass [`XformDrag::snapped`]:
// within [`SNAP_PX`] (the timeline drag's tolerance, mapped to 1/1000 of the frame through `q`) a moved rect's left /
// centre / right (top / middle / bottom) line lands on the frame's 0 / 500 / 1000, a scaled rect's moving corner edge
// lands there with the opposite corner fixed; an axis snaps only when the pointer moved along it; `nosnap` (Alt at the
// press, [`XformDrag::begin_nosnap`]) turns it off; the result passes THE clamp ([`crate::Xform::clamped`]) again.

/// STRIAXFORMHANDLES (SR9068): the side (px) of a corner handle square on a placed clip's rect.
pub const XFORM_HANDLE: i64 = 5;

impl XformDrag {
    /// STRIAXFORMHANDLES (SR9068): [`XformDrag::begin`] with the press's no-snap modifier.
    pub fn begin_nosnap(st: &EditorState, l: Layout, sw: u32, sh: u32, x: f64, y: f64, nosnap: bool) -> Option<XformDrag> {
        XformDrag::begin(st, l, sw, sh, x, y).map(|d| XformDrag { nosnap, ..d })
    }
    /// STRIAXFORMHANDLES (SR9068): the selected clip's placed rect at rest, by the press rule itself: [`XformDrag::begin`]
    /// pressed at the rect's centre (`corner` None); `None` when no placed clip is selected at the playhead.
    pub fn rest(st: &EditorState, l: Layout, sw: u32, sh: u32) -> Option<XformDrag> {
        let clip = st.selected()?;
        let q = crate::SizePolicy::Letterbox.place(sw as usize, sh as usize, l.w as usize, l.preview_h as usize).dst;
        let probe = XformDrag { track: 0, idx: 0, q, corner: None, origin: (0.0, 0.0), at: (0.0, 0.0), xf0: clip.xform, nosnap: false };
        let (x0, y0, x1, y1) = probe.rect();
        let d = XformDrag::begin(st, l, sw, sh, (x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)?;
        Some(XformDrag { corner: None, ..d })
    }
    /// STRIAXFORMHANDLES (SR9068): `xf` (already clamped) snapped to the frame's edges / centre within [`SNAP_PX`], then
    /// THE clamp again; `fx` / `fy` the pointer's travel in 1/1000 of the frame (an axis it did not move along never snaps).
    fn snapped(&self, xf: crate::Xform, fx: i32, fy: i32) -> crate::Xform {
        if self.nosnap {
            return xf;
        }
        let tx = (SNAP_PX * 1000.0 / self.q.w.max(1) as f64) as i32;
        let ty = (SNAP_PX * 1000.0 / self.q.h.max(1) as f64) as i32;
        // The smallest `target - line` within `tol` over the lines and the frame's three lines.
        fn near(lines: &[i32], tol: i32) -> Option<i32> {
            let mut best: Option<i32> = None;
            for &v in lines {
                for t in [0, 500, 1000] {
                    let d = t - v;
                    if d.abs() <= tol && best.is_none_or(|b| d.abs() < b.abs()) {
                        best = Some(d);
                    }
                }
            }
            best
        }
        let (s, x, y) = (xf.s as i32, xf.x as i32, xf.y as i32);
        let Some(c) = self.corner else {
            let dx = if fx != 0 { near(&[x, x + s / 2, x + s], tx).unwrap_or(0) } else { 0 };
            let dy = if fy != 0 { near(&[y, y + s / 2, y + s], ty).unwrap_or(0) } else { 0 };
            return crate::Xform::clamped(s, x + dx, y + dy);
        };
        let (right, bottom) = (c & 1 != 0, c & 2 != 0);
        // The moving corner's edges; a delta toward the outside grows the side.
        let sx = if fx != 0 { near(&[if right { x + s } else { x }], tx).map(|d| if right { d } else { -d }) } else { None };
        let sy = if fy != 0 { near(&[if bottom { y + s } else { y }], ty).map(|d| if bottom { d } else { -d }) } else { None };
        let px = |ds: i32, side: usize| (ds.abs() as i64) * side as i64;
        let ds = match (sx, sy) {
            (Some(a), Some(b)) => if px(a, self.q.w) <= px(b, self.q.h) { a } else { b },
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => return xf,
        };
        let (ax, ay) = (if right { x } else { x + s }, if bottom { y } else { y + s });
        let room = (if right { 1000 - ax } else { ax }).min(if bottom { 1000 - ay } else { ay }).max(1);
        let t = (s + ds).clamp(1, room);
        crate::Xform::clamped(t, if right { ax } else { ax - t }, if bottom { ay } else { ay - t })
    }
}

/// STRIAXFORMHANDLES (SR9068): four [`XFORM_HANDLE`] px [`HANDLE`] squares centred on the corners of `d`'s rect (the rest
/// rect, or a live drag's dragged rect); `None` (or a canvas of another size) comes back untouched.
pub fn paint_xform_handles(px: Vec<u8>, l: Layout, order: Order, d: Option<&XformDrag>) -> Vec<u8> {
    let Some(d) = d else { return px };
    if px.len() != l.w as usize * l.h as usize * 4 {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    let (x0, y0, x1, y1) = d.rect();
    let h = XFORM_HANDLE / 2;
    for (cx, cy) in [(x0, y0), (x1 - 1, y0), (x0, y1 - 1), (x1 - 1, y1 - 1)] {
        let (a, b, e, f) = d.handle_rect(((cx != x0) as u8) | (((cy != y0) as u8) << 1)); c.rect(a, b, e, f, HANDLE); debug_assert_eq!((a, b), (cx - h, cy - h)); // STRIAXFORMHOVER (SR9107): ONE square formula, `XformDrag::handle_rect` (file tail)
    }
    c.px
}

#[cfg(test)]
mod striaxformhandles_tests {
    use super::*;
    use crate::{Clip, Timeline, Xform};

    /// SR9033's fixture: V1 A 0..20 at 0 placed at [`Xform::PIP`], A1 A 0..20; V1's clip selected, playhead 5; the band
    /// 320 x 90 over a 160 x 90 still: `q` 160 x 90 at (80, 0), the PIP rect (196, 65)..(236, 87); the snap tolerance is
    /// 37 (x) / 66 (y) thousandths.
    fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tl = tl.set_xform(0, 0, Xform::PIP).unwrap();
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.playhead = 5;
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        (st, l)
    }

    /// A move lands the rect's centre on the frame's centre and its bottom on the frame's edge (an axis only once the
    /// pointer moved along it); a corner lands its moving edge on the centre lines with the opposite corner fixed; Alt at
    /// the press snaps nothing.
    #[test]
    fn striaxformhandles_snap_move_and_corner() {
        let (st, l) = fixture();
        let mut d = XformDrag::begin(&st, l, 160, 90, 216.0, 76.0).unwrap();
        d.update(162.0, 76.0);
        assert_eq!(d.xform(), Xform { x: 375, y: 725, s: 250 }, "centre 513 -> 500; y kept (no vertical travel)");
        d.update(162.0, 77.0);
        assert_eq!(d.xform(), Xform { x: 375, y: 750, s: 250 }, "bottom 986 -> 1000");
        let mut tl = XformDrag::begin(&st, l, 160, 90, 197.0, 66.0).unwrap();
        assert_eq!(tl.corner, Some(0));
        tl.update(162.0, 46.0);
        assert_eq!(tl.xform(), Xform { x: 500, y: 500, s: 475 }, "505 -> 500, the bottom-right kept at 975");
        let mut free = XformDrag::begin_nosnap(&st, l, 160, 90, 216.0, 76.0, true).unwrap();
        free.update(162.0, 76.0);
        assert_eq!(free.xform(), Xform { x: 388, y: 725, s: 250 }, "Alt: no snap");
    }

    /// The rest rect is the press rule's (placed, selected, at the playhead); the handles paint its four corners and
    /// nothing else; no rest rect paints nothing.
    #[test]
    fn striaxformhandles_rest_and_handles_paint() {
        let (st, l) = fixture();
        let r = XformDrag::rest(&st, l, 160, 90).expect("a placed clip selected at the playhead");
        assert_eq!((r.rect(), r.corner, r.moved()), ((196, 65, 236, 87), None, false));
        let mut off = st.clone();
        off.playhead = 30;
        assert!(XformDrag::rest(&off, l, 160, 90).is_none(), "the clip not at the playhead");
        let mut none = st.clone();
        none.selection = None;
        assert!(XformDrag::rest(&none, l, 160, 90).is_none(), "nothing selected");
        let mut plain = st.clone();
        plain.timeline = plain.timeline.set_xform(0, 0, Xform::NONE).unwrap();
        assert!(XformDrag::rest(&plain, l, 160, 90).is_none(), "an unplaced clip");
        let px = alloc::vec![0u8; l.w as usize * l.h as usize * 4];
        assert_eq!(paint_xform_handles(px.clone(), l, Order::Rgba, None), px, "no rest rect: byte-identical");
        let out = paint_xform_handles(px.clone(), l, Order::Rgba, Some(&r));
        let at = |x: usize, y: usize| &out[(y * l.w as usize + x) * 4..(y * l.w as usize + x) * 4 + 4];
        for (x, y) in [(196, 65), (235, 65), (196, 86), (235, 86)] {
            assert_eq!(at(x, y), &HANDLE, "corner {x},{y}");
        }
        assert_eq!(at(216, 76), &[0u8; 4], "the rect's centre untouched");
    }
}

// ---- STRIAWAVEMULTI (LEDGER SR9071): a lane per channel up to WAVE_LANES (named tail block) ----
// A source of more than two channels keeps one table per channel in `Peaks.chans` (STRIAWAVEFORMSTEREO's [`sides_of`],
// generalised) up to [`WAVE_LANES`], the rest folded into the last lane; [`paint_sides`] paints lane `i` in the `i`-th
// strip of the body. The cap is the room: `ROW_H` 40 leaves a 36 px body, six lanes of 6 px (half-height 3 px), which is
// 5.1 exactly. NLE-WAVEFORM-LANE-ROOM BUILT by SR9993 (a taller row shows up to ten lanes; file tail).

/// STRIAWAVEMULTI (SR9071): the envelopes the default audio clip body shows (36 px body / 6 px per lane); a taller row shows more ([`lanes_shown`]).
pub const WAVE_LANES: usize = 6;

#[cfg(test)]
mod striawavemulti_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};

    struct Fixed(Peaks);
    impl PeakSource for Fixed {
        fn peaks(&self, _src: SourceId) -> Option<&Peaks> {
            Some(&self.0)
        }
        fn gain_q16(&self, _cdb: i32) -> i64 {
            65536
        }
    }

    fn table(buckets: Vec<u8>) -> Peaks {
        Peaks { per_sec: PEAKS_PER_SEC, buckets, chans: Vec::new(), lod: Vec::new() }
    }

    fn lanes(v: &[u8]) -> Peaks {
        Peaks { chans: v.iter().map(|&b| table(alloc::vec![b; 200])).collect(), ..table(alloc::vec![v.iter().copied().max().unwrap_or(0); 200]) }
    }

    fn one_clip(clip: Clip) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![clip];
        EditorState::new(tl)
    }

    /// The inked pixels of column `x` in rows `ya..yb` (STRIAWAVEFORMSTEREO's reading).
    fn inked(buf: &[u8], l: &Layout, x: i64, ya: i64, yb: i64) -> i64 {
        let b = clip_colour(0, Kind::Audio);
        let ink = [b[0] + WAVE_LIFT, b[1] + WAVE_LIFT, b[2] + WAVE_LIFT, 255];
        (ya..yb)
            .filter(|&y| {
                let i = (y as usize * l.w as usize + x as usize) * 4;
                buf[i..i + 4] == ink
            })
            .count() as i64
    }

    #[test]
    fn striawavemulti_six_lanes_and_fold() {
        let ch8: Vec<f32> = (0..4_800 * 8).map(|i| 0.1 * ((i % 8) + 1) as f32).collect();
        let p = peaks_of(48_000, 8, &ch8, PEAKS_PER_SEC);
        assert_eq!(p.chans.len(), 8, "eight channels keep eight lanes");
        let want = |v: f32| (v * 255.0 + 0.5) as u8;
        for k in 0..5 {
            assert!(p.chans[k].buckets.iter().all(|&b| b == want(0.1 * (k + 1) as f32)), "lane {k} is channel {k}");
        }
        assert!(p.chans[5].buckets.iter().all(|&b| b == want(0.1 * 6.0)), "lane 5 is channel 5 (no fold below ten)");
        assert!(p.chans[7].buckets.iter().all(|&b| b == want(0.1 * 8.0)), "lane 7 is channel 7");
        assert!(p.buckets.iter().all(|&b| b == want(0.1 * 8.0)), "the folded table unchanged");
        assert!(p.chans.iter().all(|c| c.chans.is_empty() && c.buckets.len() == p.buckets.len()));
        let neg: Vec<f32> = (0..4_800 * 8).map(|i| if i % 8 == 7 { -0.9 } else { 0.1 }).collect();
        assert!(peaks_of(48_000, 8, &neg, PEAKS_PER_SEC).chans[7].buckets.iter().all(|&b| b == want(0.9)), "a negative sample reads by |x|");
        let ch6: Vec<f32> = alloc::vec![0.5; 4_800 * 6];
        assert_eq!(peaks_of(48_000, 6, &ch6, PEAKS_PER_SEC).chans.len(), 6);
        let ch3: Vec<f32> = alloc::vec![0.5; 4_800 * 3];
        assert_eq!(peaks_of(48_000, 3, &ch3, PEAKS_PER_SEC).chans.len(), 3);
        std::println!("striawavemulti: 8 ch -> {} lanes, lane 5 = {}", p.chans.len(), p.chans[5].buckets[0]);
    }

    #[test]
    fn striawavemulti_lanes_paint_in_their_strips() {
        let st = one_clip(Clip::new(SourceId(0), 0, 50, 0));
        let l = Layout::of(320, 160, &st);
        let y0 = l.row_y(0) + 2;
        let y1 = l.row_y(0) + ROW_H as i64 - 2;
        let h = y1 - y0;
        let paint = |p: Peaks| paint_in(&st, l, Order::Rgba, None, None, Some(&Fixed(p)));
        let buf = paint(lanes(&[0, 0, 255, 0, 0, 0]));
        let (s0, s1) = (y0 + h * 2 / 6, y0 + h * 3 / 6);
        let inside = inked(&buf, &l, 160, s0, s1);
        assert!(inside > 0, "lane 2 inks its strip");
        assert_eq!(inked(&buf, &l, 160, y0, s0) + inked(&buf, &l, 160, s1, y1), 0, "nothing outside lane 2's strip");
        // a two-lane table paints as SR9051's split: L upper half, R lower half
        let ym = y0 + h / 2;
        let lr = paint(lanes(&[255, 0]));
        assert_eq!((inked(&lr, &l, 160, y0, ym), inked(&lr, &l, 160, ym, y1)), (h / 2, 0));
        assert_eq!(paint(lanes(&[0, 0, 0, 0, 0, 0])), paint_in(&st, l, Order::Rgba, None, None, None), "silent lanes: the flat body");
        std::println!("striawavemulti: lane 2 strip {s0}..{s1} inked={inside} body={h}");
    }
}

// ---- STRIASOURCEDRAG (LEDGER SR9081): a press on the loaded source's preview dropped on a track (named tail block) ----
// SR9045 owed NLE-SOURCE-DRAG. The gesture is THE drag model's: `Drag::begin_source` (a face calls it for a press on the
// preview while `EditorState::source` is loaded) begins `DragKind::Source` with no row; `update` reads the drop tick under
// the pointer (snapped to clip edges, as a scrub is) and the row under it when that track's kind is one the source lays on;
// `finish` is ONE `EditorState::drop_source` (SR976's placing road at the drop tick, one commit, one undo). Plain is
// Overwrite, Shift at the press (`additive`) is Insert. Released off the tracks, nothing is laid.

/// A Source drag's row while the pointer is over no track the source can be laid on.
pub const NO_ROW: usize = usize::MAX;

impl Drag {
    /// A press at `(x, y)` on the loaded source's preview: the source drag (`insert`: Shift, `nosnap`: Alt). `None` when no
    /// source is loaded.
    pub fn begin_source(st: &EditorState, l: Layout, x: f64, y: f64, insert: bool, nosnap: bool) -> Option<Drag> {
        st.source.as_ref()?;
        Some(Drag {
            kind: DragKind::Source,
            track: NO_ROW,
            idx: 0,
            origin_tick: l.tick_at(x),
            layout: l,
            delta: 0,
            to_track: NO_ROW,
            origin: (x, y),
            at: (x, y),
            snap: !nosnap,
            additive: insert,
            guide: None,
            ripple: false, ripple_all: false, roll: false, toggle: false, pct_guide: None, // fold: fields siblings added
        })
    }
    /// The rest of [`Drag::update`] for a source drag: the drop tick snapped, the row under the pointer when its kind is
    /// one of the loaded source's kinds, else [`NO_ROW`].
    fn update_source(&mut self, st: &EditorState, x: f64, y: f64) {
        if self.snap {
            self.snap_delta(st, x);
        }
        let ok = |r: usize| st.source.as_ref().is_some_and(|m| st.timeline.tracks.get(r).is_some_and(|t| m.kinds.contains(&t.kind)));
        self.to_track = match self.layout.hit(&st.timeline, x, y) {
            Hit::Clip(r, ..) | Hit::Track(r, _) if ok(r) => r,
            _ => NO_ROW,
        };
    }
    /// The drop: [`NO_ROW`] lays nothing; else the loaded source's marked range at the drop tick on that row
    /// (`EditorState::drop_source`, ONE commit), Overwrite, or Insert when begun with Shift.
    fn finish_source(&self, st: &mut EditorState) -> Result<(), EditError> {
        if st.source.is_none() {
            return Err(EditError::NoSource); // SR10224: the source was unloaded mid-drag (`update` then finds no row): the release says why nothing is laid, never a silent no-op
        }
        if self.to_track == NO_ROW {
            return Ok(());
        }
        let mode = if self.additive { crate::Mode::Insert } else { crate::Mode::Overwrite };
        st.drop_source(self.to_track, self.origin_tick + self.delta, mode)
    }
}

#[cfg(test)]
mod striasourcedrag_tests {
    use super::*;
    use crate::{Clip, Mode, SourceId, Timeline};

    /// A 0..20 at 0 on V1 and A1; B (50 ticks) on no track, loaded for video and audio, marked 1..3.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 40);
        tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]).unwrap();
        st.source.as_mut().unwrap().marks = (Some(1), Some(3));
        st
    }

    /// A press in the preview band dragged onto V1 at tick 15 overwrites B 1..3 there on V1 and A1 in one undo step; the
    /// drag's preview state shows the same timeline before the release.
    #[test]
    fn striasourcedrag_drop_lays_the_marked_range_at_the_drop_tick() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        let l = Layout::of_role(Role::Whole, 400, 200, &st);
        let mut d = Drag::begin_source(&st, l, 10.0, 5.0, false, true).unwrap();
        assert_eq!((d.kind, d.track, d.to_track), (DragKind::Source, NO_ROW, NO_ROW));
        let (x, y) = l.point(0, 15);
        d.update(&st, x, y);
        assert_eq!((d.to_track, d.origin_tick + d.delta), (0, 15));
        assert!(d.moved());
        let c = Clip::new(SourceId(1), 1, 3, 15);
        let want = tl0.place(0, c, Mode::Overwrite).unwrap().place(1, c, Mode::Overwrite).unwrap().link_laid(&[0, 1], c); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!(d.shown(&st).map(|s| s.timeline), Some(want.clone()), "the live preview");
        assert_eq!(st.timeline, tl0, "nothing committed while dragging");
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.timeline, want);
        assert_eq!((st.undo_depth(), st.playhead), (1, 17));
        assert!(st.undo());
        assert_eq!(st.timeline, tl0);
    }

    /// Shift is Insert; a release off the tracks lays nothing; nothing loaded begins no source drag.
    #[test]
    fn striasourcedrag_insert_off_tracks_and_unloaded() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        let l = Layout::of_role(Role::Whole, 400, 200, &st);
        let mut d = Drag::begin_source(&st, l, 10.0, 5.0, true, true).unwrap();
        d.update(&st, l.x_of(30) as f64 + 1.0, 5.0);
        assert_eq!(d.to_track, NO_ROW, "over the preview band");
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0));
        let (x, y) = l.point(1, 5);
        d.update(&st, x, y);
        assert_eq!(d.to_track, 1);
        assert_eq!(d.finish(&mut st), Ok(()));
        let c = Clip::new(SourceId(1), 1, 3, 5);
        assert_eq!(st.timeline, tl0.place(1, c, Mode::Insert).unwrap().place(0, c, Mode::Insert).unwrap().link_laid(&[0, 1], c)); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        st.source = None;
        assert!(Drag::begin_source(&st, l, 10.0, 5.0, false, false).is_none());
    }

    /// With snap on, the drop tick snaps to A's out edge (20) from two pixels short of it.
    #[test]
    fn striasourcedrag_drop_snaps_to_a_clip_edge() {
        let st = state();
        let l = Layout::of_role(Role::Whole, 400, 200, &st);
        let mut d = Drag::begin_source(&st, l, 10.0, 5.0, false, false).unwrap();
        let y = l.point(0, 0).1;
        d.update(&st, l.x_of(20) as f64 - 2.0, y);
        assert_eq!((d.origin_tick + d.delta, d.guide, d.to_track), (20, Some(20), 0));
    }
}

// ---- STRIAPANAUTOWRITE (LEDGER SR9084): the pan curve on the selected keyed audio clip (named tail block) ----
// On the SELECTED clip of an AUDIO track that carries pan points ([`crate::Clip::pan_keys`]): per canvas column strictly
// between the trim handles a 1 x 2 px mark in [`PAN_INK`] at the pan [`crate::Clip::pan_at`] reads at that column's tick (hard
// left up, centre the row's middle, hard right down, over `ROW_H / 2 - 6` px), and each point inside the clip a 5 px plus in
// the same ink. Nothing on an unkeyed clip, so every golden stays byte-identical. Its ink (green) and plus marks stay
// distinct from the gain envelope's orange square marks (siblings SR9047 / SR9082 share the body). The kernel Player paints
// it through this same painter (its sound road ramps the pan across each run: STRIAKPANPOINT SR9134).

/// STRIAPANAUTOWRITE (SR9084): the pan curve's ink.
pub const PAN_INK: [u8; 4] = [0x50, 0xe0, 0x90, 255];

/// STRIAPANAUTOWRITE (SR9084): the y of pan `p` on track row `row` (hard left at the top of the swing).
pub fn pan_curve_y(l: &Layout, row: usize, p: i8) -> i64 {
    let mid = l.row_y(row) + l.row_h as i64 / 2;
    mid + (p as i64).clamp(-127, 127) * (l.row_h as i64 / 2 - 6) / 127
}

/// STRIAPANAUTOWRITE (SR9084): the selected clip's pan curve and point marks (see the block comment).
fn pan_curve(c: &mut Canvas, l: &Layout, st: &EditorState, row: usize, clip: crate::Clip) {
    if clip.pan_keys.n == 0 || !st.timeline.tracks.get(row).is_some_and(|tr| matches!(tr.kind, Kind::Audio)) {
        return;
    }
    let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
    let (a, b) = ((x0 + HANDLE_W).max(0), (x1 - HANDLE_W).min(c.w as i64));
    for x in a..b {
        let y = pan_curve_y(l, row, clip.pan_at(l.tick_at(x as f64)));
        c.rect(x, y, x + 1, y + 2, PAN_INK);
    }
    for &(s, p) in clip.pan_keys.points() {
        let Some(t) = clip.shown_at(s) else { continue }; // STRIAPANRATEEDGE (SR10024): the one shown rule (lib.rs tail)
        if !clip.covers(t) {
            continue;
        }
        let (x, y) = (l.x_of(t), pan_curve_y(l, row, p));
        c.rect(x - 2, y, x + 3, y + 1, PAN_INK);
        c.rect(x, y - 2, x + 1, y + 3, PAN_INK);
    }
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
            c.rect(x - 1, y - 1, x + 2, y + 2, KEY_INK); paint_leave(c, x, y, clip.opacity_keys.leave_of(kt)); // STRIAOPACITYEASE (SR9192): a hold / eased point's shape (file tail)
        }
    }
}

// ---- STRIAOPACITYEASE (LEDGER SR9192): a hold or eased opacity point's shape (named tail block) ----
// On top of the 3 x 3 [`KEY_INK`] square of a point centred at `(x, y)`: a hold point (the value stays) widens it to a
// flat 7 x 3 bar; an eased point (in / out / inout) adds arms to a 5 x 5 plus. A linear point (the default) paints
// NOTHING more, so every golden stays byte-identical.

/// STRIAOPACITYEASE: the extra ink of a point at `(x, y)` that leaves by `leave` (`None`: hold).
fn paint_leave(c: &mut Canvas, x: i64, y: i64, leave: Option<crate::Ease>) {
    match leave {
        Some(crate::Ease::Linear) => {}
        None => c.rect(x - 3, y - 1, x + 4, y + 2, KEY_INK),
        Some(_) => {
            c.rect(x - 2, y, x + 3, y + 1, KEY_INK);
            c.rect(x, y - 2, x + 1, y + 3, KEY_INK);
        }
    }
}

// ---- STRIAGAINENVDRAG (LEDGER SR9082): drag a gain envelope point, a press on the line adds one (named tail block) ----
// A press (the host face's, no Shift / Ctrl / Cmd; begun BEFORE `begin_with`, the `begin_transition_edge` shape, so the
// kernel Player begins one too since STRIAKGAINENV (SR9111), both faces through `Drag::begin_grab`) on the SELECTED audio clip's painted envelope begins
// `DragKind::GainEnv`: on a point's dot (within [`ENV_GRAB`] px in x and y; the nearest in x) that point, elsewhere within
// [`ENV_GRAB`] px of the line (outside the two trim-handle zones) the line at the pressed source tick. The release is ONE
// `EditorState::set_selected_gain_env`: the point (or a new one) lands at the grabbed tick + the tick delta (never snapped),
// clamped into the clip's source window and strictly between its neighbours, at the grabbed tick's own offset while the
// pointer's y is unchanged, else at the dB under the moved row ([`gain_cdb_at`], [`gain_y`]'s inverse). So a click on the
// line adds a point at the line's own value (the sound unchanged) and a click on a point commits nothing.

/// STRIAGAINENVDRAG (SR9082): how near (px, in x and in y) a press must come to a point's dot or the line to grab it.
pub const ENV_GRAB: f64 = 3.0;

/// STRIAGAINENVDRAG (SR9082): the envelope's body rows `(top, bottom)` on track row `row` (the painter's and the hit's).
pub fn gain_env_rows(l: &Layout, row: usize) -> (i64, i64) {
    let y0 = l.row_y(row);
    (y0 + 2, y0 + l.row_h as i64 - 3)
}

/// STRIAGAINENVDRAG (SR9082): [`gain_y`]'s inverse: the centi-dB of row `y` (clamped into `top..=bottom`): above mid-height
/// linear up to `GAIN_MAX_CDB` at the top, below it linear down to `GAIN_MIN_CDB` at the bottom (truncating toward zero).
pub fn gain_cdb_at(y: i64, top: i64, bottom: i64) -> i32 {
    let mid = (top + bottom) / 2;
    let y = y.max(top).min(bottom);
    if y <= mid {
        if mid == top {
            return 0;
        }
        (crate::GAIN_MAX_CDB as i64 * (mid - y) / (mid - top)) as i32
    } else {
        (crate::GAIN_MIN_CDB as i64 * (y - mid) / (bottom - mid)) as i32
    }
}

/// STRIAGAINENVDRAG (SR9082): what a press at `(x, y)` grabs of `clip`'s envelope on row `row`: `(source tick, an existing
/// point)`; `None` for an empty envelope or a press off the dots and the line (or on the line inside a trim-handle zone).
pub fn env_grab(l: &Layout, row: usize, clip: &crate::Clip, x: f64, y: f64) -> Option<(i64, bool)> {
    if clip.gain_env.is_empty() {
        return None;
    }
    let (top, bottom) = gain_env_rows(l, row);
    let y_at = |s: i64| gain_y(clip.gain_cdb.saturating_add(clip.gain_env.at(s)), top, bottom) as f64;
    let mut best: Option<(f64, i64)> = None;
    for &(s, _) in clip.gain_env.points().iter().filter(|p| clip.src_in <= p.0 && p.0 < clip.src_out) {
        let dx = (l.x_of(clip.key_at(s)) as f64 - x).abs();
        if dx <= ENV_GRAB && (y_at(s) - y).abs() <= ENV_GRAB && best.is_none_or(|(bd, _)| dx < bd) {
            best = Some((dx, s));
        }
    }
    if let Some((_, s)) = best {
        return Some((s, true));
    }
    let (x0, x1, hw) = (l.x_of(clip.at) as f64, l.x_of(clip.end()) as f64, HANDLE_W as f64);
    if x < x0 + hw || x >= x1 - hw {
        return None;
    }
    let s = clip.key_tick(l.tick_at(x)); // STRIAGAINENVRATE (SR10009): the source tick played under the press (file tail)
    if (y_at(s) - y).abs() > ENV_GRAB {
        return None;
    }
    Some((s, clip.gain_env.points().iter().any(|p| p.0 == s)))
}

impl Drag {
    /// STRIAGAINENVDRAG (SR9082): a press on the selected audio clip's painted envelope: the envelope drag (no snap);
    /// `None` anywhere else, or when a pan point of the clip lies under the press (SR10035: `begin_with`'s `PanPoint`).
    pub fn begin_gain_env(st: &EditorState, l: Layout, x: f64, y: f64) -> Option<Drag> {
        let (row, idx) = st.selection?;
        let clip = st.selected()?;
        if st.timeline.tracks.get(row)?.kind != Kind::Audio {
            return None;
        }
        let y0 = l.row_y(row) as f64;
        if y < y0 || y >= y0 + l.row_h as f64 {
            return None;
        }
        env_grab(&l, row, &clip, x, y).map(|_| ()).or_else(|| gain_line_grab(&l, row, &clip, x, y))?; // STRIACLIPGAINDRAG (SR9982): an empty envelope's painted gain line (file tail)
        if pan_point_grip(st, &l, x, y, false, false).is_some() { return None; } // STRIAPANAUTOPTSHAREHOST (SR10035): a pan point under the press is begin_with's on both faces (file tail)
        Some(Drag {
            kind: DragKind::GainEnv,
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
            ripple: false, ripple_all: false, roll: false, toggle: false, pct_guide: None, // fold: fields siblings added
        })
    }
    /// STRIAGAINENVDRAG (SR9082): the envelope the release commits and where its point lands: `(envelope, source tick,
    /// offset)` (read before the commit; the face's note names the point).
    pub fn gain_env_landing(&self, st: &EditorState) -> Result<(crate::GainEnv, i64, i32), EditError> {
        let c = *st.timeline.tracks.get(self.track).and_then(|t| t.clips.get(self.idx)).ok_or(EditError::NoClip)?;
        let l = self.layout;
        let (s0, existing) = env_grab(&l, self.track, &c, self.origin.0, self.origin.1).ok_or(EditError::Gain)?;
        let cur = c.gain_env.at(s0);
        let dy = (self.at.1 - self.origin.1) as i64;
        let v = if dy == 0 {
            cur
        } else {
            let (top, bottom) = gain_env_rows(&l, self.track);
            let heard = gain_cdb_at(gain_y(c.gain_cdb.saturating_add(cur), top, bottom) + dy, top, bottom);
            heard.saturating_sub(c.gain_cdb).max(crate::GAIN_MIN_CDB).min(crate::GAIN_MAX_CDB)
        };
        let base = if existing { c.gain_env.without(s0)? } else { c.gain_env };
        let lo = base.points().iter().map(|p| p.0).filter(|&t| t < s0).max().map_or(c.src_in, |t| (t + 1).max(c.src_in));
        let hi = base.points().iter().map(|p| p.0).filter(|&t| t > s0).min().map_or(c.src_out - 1, |t| (t - 1).min(c.src_out - 1));
        let s1 = c.key_moved(s0, self.delta).max(lo).min(hi); // STRIAGAINENVRATE (SR10009): the timeline delta through the clip's clock; STRIARATELANDINGZEROGAIN (SR10048): no travel, no move (lib.rs tail)
        let v = if dy == 0 { v } else { self.snap_gain_db(&c, &base, s0, v) }; Ok((base.with(s1, v)?, s1, v)) // STRIAGAINENVDEL (SR9110): the dB snap (file tail)
    }
    /// STRIAGAINENVDRAG (SR9082): the envelope drag's ONE commit: the clip `(track, idx)` selected, then
    /// `set_selected_gain_env` of [`Drag::gain_env_landing`] (the same envelope commits nothing).
    fn finish_gain_env(&self, st: &mut EditorState) -> Result<(), EditError> {
        if st.selection != Some((self.track, self.idx)) {
            st.select(self.track, self.idx)?;
        }
        if let Some(v) = self.gain_line_landing(st) { return st.set_selected_gain(v?); } // STRIACLIPGAINDRAG (SR9982): a gain line drag is ONE set_selected_gain (file tail)
        let (env, _, _) = self.gain_env_landing(st)?;
        st.set_selected_gain_env(env)
    }
}

#[cfg(test)]
mod striagainenvdrag_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, GainEnv};

    /// One track of `kind`, `clip` on it (selected when `select`), the tracks band of a 320x56 canvas.
    fn st(kind: Kind, clip: Clip, select: bool) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = alloc::vec![clip];
        let mut st = EditorState::new(tl);
        if select {
            st.select(0, 0).unwrap();
        }
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// A 0..20 at 0 with points (4, -12 dB) and (16, 0 dB).
    fn ramp() -> Clip {
        let e = GainEnv::EMPTY.with(4, -1200).unwrap().with(16, 0).unwrap();
        Clip { gain_env: e, ..Clip::new(crate::SourceId(0), 0, 20, 0) }
    }

    /// The press point over source tick `s` of `clip`'s line (row 0).
    fn on_line(l: &Layout, clip: &Clip, s: i64) -> (f64, f64) {
        let (top, bottom) = gain_env_rows(l, 0);
        (l.x_of(clip.at + s - clip.src_in) as f64 + 0.5, gain_y(clip.gain_cdb + clip.gain_env.at(s), top, bottom) as f64 + 0.5)
    }

    /// M3: gain_cdb_at is gain_y's inverse on every body row; mid 0, top MAX, bottom MIN; the rows are the painter's.
    #[test]
    fn striagainenvdrag_y_round_trip() {
        for (top, bottom) in [(18i64, 53i64), (2, 37), (100, 135)] {
            for y in top..=bottom {
                assert_eq!(gain_y(gain_cdb_at(y, top, bottom), top, bottom), y, "row {y} of {top}..={bottom}");
            }
            assert_eq!(gain_cdb_at((top + bottom) / 2, top, bottom), 0);
            assert_eq!(gain_cdb_at(top - 5, top, bottom), crate::GAIN_MAX_CDB);
            assert_eq!(gain_cdb_at(bottom + 5, top, bottom), crate::GAIN_MIN_CDB);
        }
        let (_, l) = st(Kind::Audio, ramp(), true);
        assert_eq!(gain_env_rows(&l, 0), (18, 53));
    }

    /// M3: a point dragged +2 ticks and 4 px up lands at tick 6 at the row's dB, ONE undo step; dragged far right it stops
    /// one tick short of its neighbour; a click on the line adds a point at the line's value; a click on a point commits
    /// nothing; undo restores.
    #[test]
    fn striagainenvdrag_point_and_line() {
        let c = ramp();
        let (mut s, l) = st(Kind::Audio, c, true);
        let tl0 = s.timeline.clone();
        let z = l.zoom as f64;
        let (x, y) = on_line(&l, &c, 4);
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        assert_eq!((d.kind, d.track, d.idx, d.snap), (DragKind::GainEnv, 0, 0, false));
        d.update(&s, x + 2.0 * z, y - 4.0);
        assert_eq!(d.delta, 2);
        let (top, bottom) = gain_env_rows(&l, 0);
        let v = gain_cdb_at(gain_y(-1200, top, bottom) - 4, top, bottom);
        assert!(v > -1200);
        assert!(d.moved() && d.shown(&s).is_some(), "the preview");
        d.finish(&mut s).unwrap();
        assert_eq!((s.timeline.tracks[0].clips[0].gain_env.points(), s.undo_depth()), (&[(6, v), (16, 0)][..], 1));
        s.undo();
        assert_eq!(s.timeline, tl0);
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x + 12.0 * z, y);
        d.finish(&mut s).unwrap();
        assert_eq!(s.timeline.tracks[0].clips[0].gain_env.points(), &[(15, -1200), (16, 0)], "clamped short of the neighbour");
        s.undo();
        let (lx, ly) = on_line(&l, &c, 10);
        let mut d = Drag::begin_gain_env(&s, l, lx, ly).unwrap();
        d.update(&s, lx, ly);
        assert!(d.moved(), "an unmoved line press is still the add");
        d.finish(&mut s).unwrap();
        assert_eq!((s.timeline.tracks[0].clips[0].gain_env.points(), s.undo_depth()), (&[(4, -1200), (10, -600), (16, 0)][..], 1));
        s.undo();
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x, y);
        d.finish(&mut s).unwrap();
        assert_eq!((&s.timeline, s.undo_depth()), (&tl0, 0), "an unmoved point commits nothing");
        std::println!("striagainenvdrag: point (4, -1200) -> (6, {v}); clamp -> 15; line click at 10 -> -600");
    }

    /// M3: no envelope drag for an unselected clip, a video clip, an empty envelope, a press off the line, or the line
    /// inside a trim-handle zone; begin_with on the same off-line spot is still the Move.
    #[test]
    fn striagainenvdrag_no_grab() {
        let c = ramp();
        let (s, l) = st(Kind::Audio, c, false);
        let (x, y) = on_line(&l, &c, 10);
        assert!(Drag::begin_gain_env(&s, l, x, y).is_none(), "unselected");
        let (s, l) = st(Kind::Video, c, true);
        assert!(Drag::begin_gain_env(&s, l, x, y).is_none(), "video");
        let plain = Clip::new(crate::SourceId(0), 0, 20, 0);
        let (s, l) = st(Kind::Audio, plain, true);
        assert!(Drag::begin_gain_env(&s, l, x, l.row_y(0) as f64 + 20.0).is_none(), "empty envelope");
        let (mut s, l) = st(Kind::Audio, c, true);
        assert!(Drag::begin_gain_env(&s, l, x, y + 10.0).is_none(), "off the line");
        let (hx, hy) = on_line(&l, &c, 0);
        assert!(Drag::begin_gain_env(&s, l, hx, hy).is_none(), "the in handle's zone");
        assert_eq!(Drag::begin_with(&mut s, l, x, y + 10.0, false, false, false).map(|d| d.kind), Some(DragKind::Move));
    }
}

// ---- STRIAKTITLESTYLE (LEDGER SR9100): a title's style through the one fit, both faces' (named tail block) ----
// handlers.md §5 NLE5b NLE-TITLE-KERNEL-SIZE. A title's look is (size, alignment, ink): `size` the text height in percent
// of the frame height (10 = a tenth, the look before), `align` -1 left (5% in) / 0 centre / 1 right (5% in), `ink` RGB.
// `title_look` is THE one place a title's style is read (the default today: `Source` carries no style at this cut; at the
// fold with STRIAFREEZETHREE SR9029 its body reads `Source::title_style`), and `title_fit_styled` is THE one fit both faces
// place a line by (`title_fit` is its default-style call, byte-identical: size 10 is a factor of exactly 1.0).

/// STRIAKTITLESTYLE: the default title look, `(size, align, ink)`: a tenth of the frame height, centred, [`TITLE_INK`]'s RGB.
pub const TITLE_LOOK: (u8, i8, [u8; 3]) = (10, 0, [TITLE_INK[0], TITLE_INK[1], TITLE_INK[2]]);

/// STRIAKTITLESTYLE: title source `id`'s look `(size percent of the frame height, align -1 / 0 / 1, RGB ink)` — today
/// [`TITLE_LOOK`] for every id (no style on `Source` at this cut).
pub fn title_look(_tl: &Timeline, _id: crate::SourceId) -> (u8, i8, [u8; 3]) {
    TITLE_LOOK
}

/// STRIAKTITLESTYLE: where a title's one line sits on a `w` x `h` card at `size` (percent of `h`) and `align` (-1 left,
/// 0 centre, 1 right) — `measure(px)` is the line's `(width, ascent, descent)` at `px`. The line is `h / 10 * (size / 10)`
/// px (8 at least), shrunk once to 90% of the width when wider (1 px at least); `x` is `w * 0.05` (left), `(w - width) / 2`
/// (centre) or `w * 0.95 - width` (right); returns `(px, x, baseline)`, `x` and `baseline` rounded.
pub fn title_fit_styled(w: u32, h: u32, size: u8, align: i8, measure: &mut dyn FnMut(f32) -> (f32, f32, f32)) -> (f32, f32, f32) {
    let mut px = (h as f32 / 10.0 * (size as f32 / 10.0)).max(8.0);
    let mut m = measure(px);
    let room = w as f32 * 0.9;
    if m.0 > room {
        px = (px * room / m.0).max(1.0);
        m = measure(px);
    }
    let x = match align {
        a if a < 0 => w as f32 * 0.05,
        0 => (w as f32 - m.0) / 2.0,
        _ => w as f32 * 0.95 - m.0,
    };
    (px, math_core::roundf(x), math_core::roundf((h as f32 + m.1 - m.2) / 2.0))
}

#[cfg(test)]
mod striaktitlestyle_tests {
    use super::*;

    #[test]
    fn striaktitlestyle_title_look_default() {
        let mut tl = Timeline::new(25);
        let t = tl.add_source("T1", 125);
        tl.sources[0].title = Some(alloc::string::String::from("Hello"));
        assert_eq!(title_look(&tl, t), (10, 0, [255, 255, 255]));
        assert_eq!(title_look(&tl, crate::SourceId(9)), TITLE_LOOK, "an unknown id reads the default");
    }

    #[test]
    fn striaktitlestyle_fit_default_is_title_fit() {
        for (w, h) in [(1000, 100), (100, 100), (1280, 720), (1000, 40)] {
            let a = title_fit(w, h, &mut |px: f32| (px * 10.0, px * 0.8, px * 0.2));
            let b = title_fit_styled(w, h, 10, 0, &mut |px: f32| (px * 10.0, px * 0.8, px * 0.2));
            assert_eq!(a, b, "{w}x{h}");
        }
    }

    /// A line 10 px wide per px of size: 1000 x 100 at the default size is 10 px, 100 wide.
    #[test]
    fn striaktitlestyle_fit_aligns_left_right() {
        let mut lin = |px: f32| (px * 10.0, px * 0.8, px * 0.2);
        assert_eq!(title_fit_styled(1000, 100, 10, -1, &mut lin), (10.0, 50.0, 53.0), "left: 5% in");
        assert_eq!(title_fit_styled(1000, 100, 10, 0, &mut lin), (10.0, 450.0, 53.0), "centre");
        assert_eq!(title_fit_styled(1000, 100, 10, 1, &mut lin), (10.0, 850.0, 53.0), "right: 5% in, 950 - 100");
    }

    #[test]
    fn striaktitlestyle_fit_size_scales_px() {
        let mut lin = |px: f32| (px * 10.0, 0.0, 0.0);
        // 2000 x 200: size 20 asks 200 / 10 * 2 = 40 px (400 wide, fits); size 1 floors at 8 px.
        assert_eq!(title_fit_styled(2000, 200, 20, 0, &mut lin).0, 40.0);
        assert_eq!(title_fit_styled(2000, 200, 1, 0, &mut lin).0, 8.0);
        // size 50 on 1000 x 1000: 500 px is 5000 wide > 900: shrunk once to 90 px.
        assert_eq!(title_fit_styled(1000, 1000, 50, 0, &mut lin).0, 90.0);
    }
}

// ---- STRIAKSNAPSHOW (LEDGER SR9104): the snap-off badge on the ruler, one fn both faces call (named tail block) ----
// handlers.md §5 NLE5b's NLE-SNAP-TOGGLE-STATE / NLE-SNAP-BADGE-CLICK. The drag snap default is FACE state (the host's
// `Face::snap_off`, the Player's `Edit::snap_off`, each flipped by the word `snap` on `n`) that no painter saw. Both faces
// paint [`paint_snap_badge`] over `paint_drag`'s output: an 11 px box at the ruler's right end, FIELD framed in GUIDE (the
// snap guide's token) holding the guide's line struck through, ONLY while snap is off; on, it paints nothing, so every
// golden stays byte-identical. A press inside [`snap_badge_rect`] while the badge shows ([`snap_badge_hit`]) runs the
// face's `snap` instead of scrubbing, so the click turns snap back on.

/// STRIAKSNAPSHOW (SR9104): the badge's side (px).
pub const SNAP_BADGE: i64 = 11;
/// STRIAKSNAPSHOW (SR9104): the badge's 7x7 glyph (GLYPHS' bit order): the snap guide's vertical line struck by a diagonal.
const SNAP_OFF_GLYPH: [u8; 7] = [0x48, 0x28, 0x18, 0x08, 0x0c, 0x0a, 0x09];

/// STRIAKSNAPSHOW (SR9104): the badge's box `(x0, y0, x1, y1)`: [`SNAP_BADGE`] square, 2 px in from the ruler's right end and top.
pub fn snap_badge_rect(l: &Layout) -> (i64, i64, i64, i64) {
    let (x1, y0) = (l.w as i64 - 2, l.ruler_y as i64 + 2);
    (x1 - SNAP_BADGE, y0, x1, y0 + SNAP_BADGE)
}

/// STRIAKSNAPSHOW (SR9104): `(x, y)` is inside the badge's box on a layout that has a ruler on its canvas (the caller asks
/// only while the badge shows, i.e. snap is off).
pub fn snap_badge_hit(l: &Layout, x: f64, y: f64) -> bool {
    let (x0, y0, x1, y1) = snap_badge_rect(l);
    l.ruler_y < l.h && x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64
}

/// STRIAKSNAPSHOW (SR9104): the snap-off badge over a painted canvas; snap on (`!snap_off`) or no ruler on the canvas
/// (Role::Preview) paints nothing.
pub fn paint_snap_badge(px: Vec<u8>, l: Layout, order: Order, snap_off: bool) -> Vec<u8> {
    if !snap_off || l.ruler_y >= l.h {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    let (x0, y0, x1, y1) = snap_badge_rect(&l);
    c.rect(x0, y0, x1, y1, FIELD);
    c.frame(x0, y0, x1, y1, GUIDE);
    for (dy, bits) in SNAP_OFF_GLYPH.iter().enumerate() {
        for dx in 0..7i64 {
            if bits & (0x40 >> dx) != 0 {
                let (gx, gy) = (x0 + 2 + dx, y0 + 2 + dy as i64);
                c.rect(gx, gy, gx + 1, gy + 1, GUIDE);
            }
        }
    }
    c.px
}

#[cfg(test)]
mod striaksnapshow_tests {
    use super::*;
    use crate::{Clip, Timeline};

    fn fixture() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("BADGE", 100);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        EditorState::new(tl)
    }

    fn at(px: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    /// M3: snap on, the badge paints nothing (the Tracks role and the Whole layout): every golden stays.
    #[test]
    fn striaksnapshow_badge_paints_nothing_when_snap_is_on() {
        let st = fixture();
        for l in [Layout::of_role(Role::Tracks, 320, 56, &st), Layout::of(320, 160, &st)] {
            let px = paint_in(&st, l, Order::Rgba, None, None, None);
            assert_eq!(paint_snap_badge(px.clone(), l, Order::Rgba, false), px);
        }
    }

    /// M3: snap off, the badge paints its frame and glyph in GUIDE on FIELD inside its box and nothing outside it; Bgra
    /// swaps the token as `Canvas::put` does.
    #[test]
    fn striaksnapshow_badge_off_paints_inside_its_box() {
        let st = fixture();
        let l = Layout::of(320, 160, &st);
        let (x0, y0, x1, y1) = snap_badge_rect(&l);
        assert_eq!((x0, y0, x1, y1), (307, l.ruler_y as i64 + 2, 318, l.ruler_y as i64 + 13));
        let plain = paint_in(&st, l, Order::Rgba, None, None, None);
        let px = paint_snap_badge(plain.clone(), l, Order::Rgba, true);
        assert_eq!(at(&px, l.w, x0, y0), GUIDE, "the frame");
        assert_eq!(at(&px, l.w, x0 + 2, y0 + 2), GUIDE, "the glyph's diagonal head");
        assert_eq!(at(&px, l.w, x0 + 2 + 3, y0 + 2), GUIDE, "the glyph's guide line");
        assert_eq!(at(&px, l.w, x0 + 2 + 6, y0 + 2), FIELD, "inside, off the glyph");
        for y in 0..l.h as i64 {
            for x in 0..l.w as i64 {
                if !(x >= x0 && x < x1 && y >= y0 && y < y1) {
                    assert_eq!(at(&px, l.w, x, y), at(&plain, l.w, x, y), "outside the box at {x},{y}");
                }
            }
        }
        let bgra = paint_snap_badge(paint_in(&st, l, Order::Bgra, None, None, None), l, Order::Bgra, true);
        assert_eq!(at(&bgra, l.w, x0, y0), [GUIDE[2], GUIDE[1], GUIDE[0], GUIDE[3]]);
    }

    /// M3: a layout whose ruler is off its canvas (Role::Preview) paints no badge and hits none.
    #[test]
    fn striaksnapshow_badge_skips_a_layout_without_a_ruler() {
        let st = fixture();
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(paint_snap_badge(px.clone(), l, Order::Rgba, true), px);
        let (x0, y0, _, _) = snap_badge_rect(&l);
        assert!(!snap_badge_hit(&l, x0 as f64 + 1.0, y0 as f64 + 1.0));
    }

    /// M3: the hit is the box: its corners in, one px past its right / bottom edge out, the ruler's left out.
    #[test]
    fn striaksnapshow_badge_hit_is_its_box() {
        let st = fixture();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (x0, y0, x1, y1) = snap_badge_rect(&l);
        assert!(snap_badge_hit(&l, x0 as f64, y0 as f64));
        assert!(snap_badge_hit(&l, x1 as f64 - 0.5, y1 as f64 - 0.5));
        assert!(!snap_badge_hit(&l, x1 as f64, y0 as f64));
        assert!(!snap_badge_hit(&l, x0 as f64, y1 as f64));
        assert!(!snap_badge_hit(&l, 10.0, y0 as f64));
    }
}

// ---- STRIAKWAVEPARTIAL (LEDGER SR9102): the painted peak sources (named tail block) ----
// WHICH audio sources the painted layout shows: every clip on an AUDIO row that is on the canvas, whose body
// (`x_of(at) + 1 .. x_of(end) - 1`, [`paint_in`]'s body) overlaps `0..w` ([`thumb_want`]'s row and body test). The kernel
// Player (vplay.rs `peaks_step`) reads it twice: its want asks these sources first (then [`peaks_want`]'s full rule), and
// it stamps them as painted so a table past its byte cap is evicted least-recently-seen, never one on screen. A table
// still being scanned is a SHORT table: [`paint_peaks`] paints its scanned columns and leaves the rest of the body flat.

/// The sources of the audio clips layout `l` shows on the canvas (the block's head), rows in order then clips in order,
/// repeats kept.
pub fn peaks_seen<'a>(tl: &'a Timeline, l: &'a Layout) -> impl Iterator<Item = crate::SourceId> + 'a {
    let w = l.w as i64;
    tl.tracks
        .iter()
        .enumerate()
        .filter(move |(row, tr)| {
            let y = l.row_y(*row);
            tr.kind == Kind::Audio && y < l.h as i64 && y + l.row_h as i64 > 0
        })
        .flat_map(move |(_, tr)| {
            tr.clips
                .iter()
                .filter(move |c| {
                    let (x0, x1) = (l.x_of(c.at) + 1, l.x_of(c.end()) - 1);
                    x1 > 0 && x0 < w && x1 > x0
                })
                .map(|c| c.src)
        })
}

#[cfg(test)]
mod striakwavepartial_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};

    /// Sources A..D (A=0); track 0 video (D), track 1 audio (A on screen, B far off), track 2 audio (C then A on screen).
    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        for n in ["A", "B", "C", "D"] {
            tl.add_source(n, 100_000);
        }
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(SourceId(3), 0, 50, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(SourceId(0), 0, 20, 0), Clip::new(SourceId(1), 0, 20, 90_000)];
        tl.tracks[2].clips = alloc::vec![Clip::new(SourceId(2), 0, 20, 5), Clip::new(SourceId(0), 0, 20, 30)];
        EditorState::new(tl)
    }

    #[test]
    fn striakwavepartial_peaks_seen_audio_on_canvas_only() {
        let st = st();
        let l = Layout::of(480, 200, &st);
        let seen: Vec<SourceId> = peaks_seen(&st.timeline, &l).collect();
        assert_eq!(seen, alloc::vec![SourceId(0), SourceId(2), SourceId(0)], "audio rows, clips on the canvas, in order; the video row and the far clip never");
        let mut short = l;
        short.h = l.row_y(2) as u32;
        let seen: Vec<SourceId> = peaks_seen(&st.timeline, &short).collect();
        assert_eq!(seen, alloc::vec![SourceId(0)], "a row below the canvas shows nothing");
        std::println!("striakwavepartial: seen {seen:?}");
    }

    #[test]
    fn striakwavepartial_visible_first_then_the_full_rule() {
        let mut st = st();
        st.timeline.tracks[1].clips = alloc::vec![Clip::new(SourceId(1), 0, 20, 90_000)];
        st.timeline.tracks[2].clips = alloc::vec![Clip::new(SourceId(2), 0, 20, 5)];
        let l = Layout::of(480, 200, &st);
        let tl = &st.timeline;
        let want = |have: &dyn Fn(SourceId) -> bool| peaks_seen(tl, &l).find(|s| !have(*s)).or_else(|| peaks_want(tl, have));
        assert_eq!(peaks_want(tl, &|_| false), Some(SourceId(1)), "the full rule asks the earlier, off-canvas source");
        assert_eq!(want(&|_| false), Some(SourceId(2)), "the painted source first");
        assert_eq!(want(&|s| s == SourceId(2)), Some(SourceId(1)), "then the full rule");
        assert_eq!(want(&|_| true), None);
    }

    /// A hook holding one table for every source, unit gain.
    struct One(Peaks);
    impl PeakSource for One {
        fn peaks(&self, _src: SourceId) -> Option<&Peaks> {
            Some(&self.0)
        }
        fn gain_q16(&self, _cdb: i32) -> i64 {
            65536
        }
    }

    /// The first second of a 2-s table (a scan in progress) paints the full table's columns up to tick 25 (bucket 100) and
    /// the flat body from there on.
    #[test]
    fn striakwavepartial_short_table_paints_the_scanned_part() {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(SourceId(0), 0, 50, 0)];
        let st = EditorState::new(tl);
        let l = Layout::of(480, 160, &st);
        let buckets: Vec<u8> = (0..200u32).map(|i| (i * 37 % 256) as u8).collect();
        let full = paint_in(&st, l, Order::Rgba, None, None, Some(&One(Peaks { per_sec: PEAKS_PER_SEC, buckets: buckets.clone(), chans: Vec::new(), lod: Vec::new() })));
        let half = paint_in(&st, l, Order::Rgba, None, None, Some(&One(Peaks { per_sec: PEAKS_PER_SEC, buckets: buckets[..100].to_vec(), chans: Vec::new(), lod: Vec::new() })));
        let flat = paint_in(&st, l, Order::Rgba, None, None, None);
        let col = |buf: &[u8], x: i64| -> Vec<u8> { (0..l.h as usize).flat_map(|y| { let i = (y * l.w as usize + x as usize) * 4; buf[i..i + 4].to_vec() }).collect() };
        let edge = l.x_of(25);
        assert!(edge > 2 && edge < l.w as i64, "the scanned edge is on the canvas");
        for x in 1..l.w as i64 {
            if x + 1 <= edge {
                assert_eq!(col(&half, x), col(&full, x), "column {x}: scanned, painted as the full table");
            } else {
                assert_eq!(col(&half, x), col(&flat, x), "column {x}: not scanned yet, the flat body");
            }
        }
        assert_ne!(half, flat, "the scanned part paints");
        assert_ne!(half, full, "the unscanned part does not");
    }
}
// ---- STRIAKMETERRESET (LEDGER SR9101): a crossfade's two sources summed into one track reading (named tail block) ----
//
// The kernel Player plays a crossfade span's under layer on a SECOND mixer source (vplay.rs `snd`), written apart from the
// top's in chunks, so one side runs ahead of the other. [`MeterPair`] holds each side's gained frames until the other's
// arrive and returns their per-sample sum, so the track's ONE meter reads what the two sources play together (the host's
// `mix_run` taps sum the layers the same way). It sums only a pair of one format: an under at another rate or channel
// count is dropped (counted by [`MeterPair::skipped`]; owed NLE-METER-KERNEL-XFADE-RATE). With no span it passes the
// top's frames through unchanged.

/// The longest a side waits for the other, in seconds of its own frames; past it the excess goes to the meter alone.
pub const PAIR_MAX_S: u32 = 2;

/// One audio track's crossfade pairing (see the block head). One owner (the Player's sound task).
#[derive(Debug, Clone, Default)]
pub struct MeterPair {
    /// The span's under source (`None` while only the top has written into it) and whether the span is open.
    id: Option<u32>,
    open: bool,
    /// The span's format `(rate, ch)`: the first side's.
    fmt: Option<(u32, u8)>,
    top: Vec<f32>,
    under: Vec<f32>,
    /// The two sides' formats differ: the under's frames are dropped for the rest of the span.
    mismatch: bool,
    skipped: u64,
}

impl MeterPair {
    /// One side's gained frames `f` (`ch` interleaved at `rate`): the frames the track's meter takes now. `under`: the
    /// span's second source, mixer id `id` (a new id is a new span); else the top, `paired` while its span has an
    /// under source. The top unpaired closes the span (what it held first, then `f`).
    pub fn take(&mut self, under: bool, paired: bool, id: u32, rate: u32, ch: u8, f: Vec<f32>) -> Vec<f32> {
        let ch = ch.max(1);
        let mut out = Vec::new();
        if under {
            if self.id != Some(id) {
                if self.open && self.id.is_none() {
                    self.id = Some(id);
                } else {
                    out = self.close();
                    self.start(Some(id));
                }
            }
            if self.mismatch || self.fmt.is_some_and(|x| x != (rate, ch)) {
                self.mismatch = self.open;
                self.skipped += (f.len() / ch as usize) as u64;
                return out;
            }
            if !self.open {
                out.extend(f);
                return out;
            }
            self.fmt = Some((rate, ch));
            self.under.extend(f);
        } else {
            if !paired {
                if self.open {
                    out = self.close();
                }
                out.extend(f);
                return out;
            }
            if !self.open {
                self.start(None);
            }
            if self.mismatch {
                out.extend(f);
                return out;
            }
            if self.fmt.is_some_and(|x| x != (rate, ch)) {
                self.mismatch = true;
                let uch = self.fmt.map(|x| x.1.max(1) as usize).unwrap_or(1);
                self.skipped += (self.under.len() / uch) as u64;
                self.under.clear();
                out.append(&mut self.top);
                out.extend(f);
                return out;
            }
            self.fmt = Some((rate, ch));
            self.top.extend(f);
        }
        let n = self.top.len().min(self.under.len());
        out.extend(self.top.iter().zip(self.under.iter()).take(n).map(|(a, b)| a + b));
        self.top.drain(..n);
        self.under.drain(..n);
        let max = PAIR_MAX_S as usize * rate.max(1) as usize * ch as usize;
        for q in [&mut self.top, &mut self.under] {
            if q.len() > max {
                let excess = q.len() - max;
                out.extend(q.drain(..excess));
            }
        }
        out
    }

    /// The under frames dropped for a format unlike their top's.
    pub fn skipped(&self) -> u64 {
        self.skipped
    }

    fn start(&mut self, id: Option<u32>) {
        *self = MeterPair { id, open: true, skipped: self.skipped, ..MeterPair::default() };
    }

    /// The span closes: what either side still holds, alone (the under's later frames of this span pass alone).
    fn close(&mut self) -> Vec<f32> {
        self.open = false;
        let mut out = core::mem::take(&mut self.top);
        out.append(&mut self.under);
        out
    }
}

#[cfg(test)]
mod striakmeterreset_tests {
    use super::*;

    const R: u32 = 48_000;

    /// M3: with no span the top's frames pass through unchanged (a timeline without a crossfade meters as before).
    #[test]
    fn striakmeterreset_pair_passthrough_without_xfade() {
        let mut p = MeterPair::default();
        assert_eq!(p.take(false, false, 3, R, 2, vec![0.25, -0.5, 1.0, 0.0]), vec![0.25, -0.5, 1.0, 0.0]);
        assert_eq!(p.skipped(), 0);
    }

    /// M3: the under source writes first, the top catches up: each frame the two share is summed, in order.
    #[test]
    fn striakmeterreset_pair_sums_per_frame() {
        let mut p = MeterPair::default();
        assert!(p.take(true, false, 7, R, 1, vec![0.125, 0.25, 0.5]).is_empty());
        assert_eq!(p.take(false, true, 1, R, 1, vec![0.5, 0.5]), vec![0.625, 0.75]);
        assert_eq!(p.take(false, true, 1, R, 1, vec![0.25, 0.25]), vec![0.75]);
        assert_eq!(p.take(true, false, 7, R, 1, vec![0.5]), vec![0.75]);
    }

    /// M3: the top unpaired closes the span: what the under still held, then the top's frames; the under's later frames
    /// of the same span pass alone.
    #[test]
    fn striakmeterreset_pair_close_flushes_leftover() {
        let mut p = MeterPair::default();
        assert!(p.take(true, false, 9, R, 1, vec![0.25, 0.5]).is_empty());
        assert_eq!(p.take(false, true, 1, R, 1, vec![1.0]), vec![1.25]);
        assert_eq!(p.take(false, false, 1, R, 1, vec![0.125]), vec![0.5, 0.125]);
        assert_eq!(p.take(true, false, 9, R, 1, vec![0.25]), vec![0.25]);
        assert_eq!(p.take(false, false, 1, R, 1, vec![0.5]), vec![0.5]);
    }

    /// M3: an under source at another rate than its top is dropped and counted; the top meters alone.
    #[test]
    fn striakmeterreset_pair_mismatch_drops_under() {
        let mut p = MeterPair::default();
        assert!(p.take(true, false, 4, 44_100, 1, vec![0.25, 0.25, 0.25]).is_empty());
        assert_eq!(p.take(false, true, 1, R, 1, vec![0.5, 0.5]), vec![0.5, 0.5]);
        assert_eq!(p.skipped(), 3);
        assert!(p.take(true, false, 4, 44_100, 1, vec![0.25]).is_empty());
        assert_eq!(p.skipped(), 4);
        assert_eq!(p.take(false, true, 1, R, 1, vec![0.125]), vec![0.125]);
    }

    /// M3: a new under source is a new span: the old one's leftover goes alone, the new pair sums afresh.
    #[test]
    fn striakmeterreset_pair_new_id_new_span() {
        let mut p = MeterPair::default();
        assert!(p.take(true, false, 1, R, 1, vec![0.25]).is_empty());
        assert_eq!(p.take(false, false, 1, R, 1, vec![]), vec![0.25]);
        assert!(p.take(true, false, 2, R, 1, vec![0.5]).is_empty());
        assert_eq!(p.take(false, true, 1, R, 1, vec![1.0]), vec![1.5]);
    }

    /// M3: a side waiting past `PAIR_MAX_S` of its frames gives its oldest excess to the meter alone.
    #[test]
    fn striakmeterreset_pair_caps_queue() {
        let mut p = MeterPair::default();
        let out = p.take(false, true, 1, 2, 1, vec![0.125, 0.25, 0.5, 0.5, 0.5, 0.5]);
        assert_eq!(out, vec![0.125, 0.25], "PAIR_MAX_S x rate 2 x 1 ch = 4 held");
        assert_eq!(p.take(true, false, 5, 2, 1, vec![0.5]), vec![1.0]);
    }
}
// ---- STRIAXFORMHOVER (LEDGER SR9107): the hovered handle and the snap guides (named tail block) ----
// NLE-XFORM-HANDLES-HOVER: the hovered handle IS the corner SR9033's press rule would grab ([`XformDrag::hover`] is
// [`XformDrag::begin`] at the pointer, kept only with a corner); [`paint_xform_hover`] paints that corner's square
// ([`XformDrag::handle_rect`], the one square formula `paint_xform_handles` also reads) in [`SELECT`]; the face hands it
// the live corner drag's held corner too (NLE-XFORM-HOVER-DRAG). NLE-XFORM-DRAG-GUIDES: [`XformDrag::guides`] reads the
// snap off the drag's own results (`xform` against its no-snap twin, SR9068's `nosnap` road, no second search): an axis
// the snap changed shows the frame line (0 / 500 / 1000) the rect's line now sits on, drawn by `paint_xform_guides` as a
// 1 px line in the timeline guide's ink ([`GUIDE`]) across the picture `q`, under `paint_xform_drag`'s outline. No pointer
// on a handle and no snapped drag paint nothing: every golden is byte-identical. Owed: NLE-XFORM-HOVER-SPLIT,
// NLE-XFORM-HOVER-CURSOR, NLE-XFORM-GUIDES-ALIGNED.

impl XformDrag {
    /// STRIAXFORMHOVER (SR9107): the handle under the pointer `(x, y)`: the press rule ([`XformDrag::begin`]) there when it
    /// grabs a corner; `None` off every corner, or with no placed clip selected at the playhead.
    pub fn hover(st: &EditorState, l: Layout, sw: u32, sh: u32, x: f64, y: f64) -> Option<XformDrag> {
        XformDrag::begin(st, l, sw, sh, x, y).filter(|d| d.corner.is_some())
    }
    /// STRIAXFORMHOVER (SR9107): corner `c`'s [`XFORM_HANDLE`] px square on the rect (bit 1 right, bit 2 bottom), centred on
    /// the corner's pixel: `(x0, y0, x1, y1)` canvas px.
    pub fn handle_rect(&self, c: u8) -> (i64, i64, i64, i64) {
        let (x0, y0, x1, y1) = self.rect();
        let (cx, cy) = (if c & 1 != 0 { x1 - 1 } else { x0 }, if c & 2 != 0 { y1 - 1 } else { y0 });
        let h = XFORM_HANDLE / 2;
        (cx - h, cy - h, cx - h + XFORM_HANDLE, cy - h + XFORM_HANDLE)
    }
    /// STRIAXFORMHOVER (SR9107): the frame lines (1/1000: 0, 500 or 1000) the snapped rect sits on, `(vertical, horizontal)`:
    /// per axis the snap changed (the result against its no-snap twin), a move's left / centre / right (top / middle /
    /// bottom) line, a corner's moving edge; `(None, None)` under `nosnap` or with no line on one (STRIAXFORMALIGNED: [`XformDrag::frame_lines`]).
    pub fn guides(&self) -> (Option<i32>, Option<i32>) {
        if self.nosnap {
            return (None, None);
        }
        self.frame_lines(self.xform()) // STRIAXFORMALIGNED (SR9126): the one alignment test answers the snapped and the already-aligned rect (file tail)
    }
}

/// STRIAXFORMHOVER (SR9107): `d`'s snapped frame lines ([`XformDrag::guides`]) as 1 px [`GUIDE`] lines across the picture
/// `q` (the frame's 1000 on the last column / row inside it); nothing when the drag is not snapped.
fn paint_xform_guides(c: &mut Canvas, d: &XformDrag) {
    let (gx, gy) = d.guides();
    let (qx, qy, qw, qh) = (d.q.x as i64, d.q.y as i64, d.q.w as i64, d.q.h as i64);
    if let Some(v) = gx {
        let x = (qx + qw * v as i64 / 1000).min(qx + qw - 1);
        c.rect(x, qy, x + 1, qy + qh, GUIDE);
    }
    if let Some(v) = gy {
        let y = (qy + qh * v as i64 / 1000).min(qy + qh - 1);
        c.rect(qx, y, qx + qw, y + 1, GUIDE);
    }
}

/// STRIAXFORMHOVER (SR9107): the hovered (or held) corner's square of `d` ([`XformDrag::handle_rect`] of `d.corner`) in
/// [`SELECT`] over the painted handles; `None`, a drag with no corner, or a canvas of another size comes back untouched.
pub fn paint_xform_hover(px: Vec<u8>, l: Layout, order: Order, d: Option<&XformDrag>) -> Vec<u8> {
    let Some((d, k)) = d.and_then(|d| Some((d, d.corner?))) else { return px };
    if px.len() != l.w as usize * l.h as usize * 4 {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    let (x0, y0, x1, y1) = d.handle_rect(k);
    c.rect(x0, y0, x1, y1, SELECT);
    c.px
}

#[cfg(test)]
mod striaxformhover_tests {
    use super::*;
    use crate::{Clip, Timeline, Xform};

    /// SR9068's fixture: V1 A 0..20 placed at [`Xform::PIP`], A1 A 0..20; V1's clip selected, playhead 5; the band 320 x 90
    /// over a 160 x 90 still: `q` 160 x 90 at (80, 0), the PIP rect (196, 65)..(236, 87).
    fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tl = tl.set_xform(0, 0, Xform::PIP).unwrap();
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.playhead = 5;
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        (st, l)
    }

    /// A move snapped to the frame's centre draws the vertical guide at q's middle column; snapped at the bottom too, the
    /// horizontal guide on q's last row; a corner snapped on both edges names both lines; an unsnapped move, or Alt at the
    /// press, draws none.
    #[test]
    fn striaxformhover_guides_follow_the_snap() {
        let (st, l) = fixture();
        let px = alloc::vec![0u8; l.w as usize * l.h as usize * 4];
        let at = |out: &[u8], x: usize, y: usize| out[(y * l.w as usize + x) * 4..(y * l.w as usize + x) * 4 + 4].to_vec();
        let mut d = XformDrag::begin(&st, l, 160, 90, 216.0, 76.0).unwrap();
        d.update(200.0, 76.0);
        assert_eq!(d.guides(), (None, None), "x 625: not snapped");
        assert_eq!(at(&paint_xform_drag(px.clone(), l, Order::Rgba, Some(&d)), 160, 10), alloc::vec![0u8; 4]);
        d.update(162.0, 76.0);
        assert_eq!(d.guides(), (Some(500), None), "centre 513 -> 500; no vertical travel");
        let out = paint_xform_drag(px.clone(), l, Order::Rgba, Some(&d));
        assert_eq!(at(&out, 160, 10), GUIDE.to_vec(), "the centre line, q.x + 80");
        d.update(162.0, 77.0);
        assert_eq!(d.guides(), (Some(500), Some(1000)), "bottom 986 -> 1000");
        let out = paint_xform_drag(px.clone(), l, Order::Rgba, Some(&d));
        assert_eq!(at(&out, 100, 89), GUIDE.to_vec(), "the frame's bottom on q's last row");
        let mut tl = XformDrag::begin(&st, l, 160, 90, 197.0, 66.0).unwrap();
        tl.update(162.0, 46.0);
        assert_eq!(tl.guides(), (Some(500), Some(500)), "the top-left corner's edges land on the centre lines");
        let mut free = XformDrag::begin_nosnap(&st, l, 160, 90, 216.0, 76.0, true).unwrap();
        free.update(162.0, 76.0);
        assert_eq!(free.guides(), (None, None), "Alt: no snap, no guide");
        assert_eq!(at(&paint_xform_drag(px.clone(), l, Order::Rgba, Some(&free)), 160, 10), alloc::vec![0u8; 4]);
    }

    /// The hovered handle is the press rule's corner; its square paints in SELECT, the others untouched; off the corners,
    /// or `None`, nothing paints.
    #[test]
    fn striaxformhover_hover_paints_the_corner() {
        let (st, l) = fixture();
        let h = XformDrag::hover(&st, l, 160, 90, 197.0, 66.0).expect("on the top-left handle");
        assert_eq!((h.corner, h.handle_rect(0)), (Some(0), (194, 63, 199, 68)));
        assert!(XformDrag::hover(&st, l, 160, 90, 216.0, 76.0).is_none(), "the rect's body is no handle");
        assert!(XformDrag::hover(&st, l, 160, 90, 120.0, 30.0).is_none(), "off the rect");
        let px = alloc::vec![0u8; l.w as usize * l.h as usize * 4];
        assert_eq!(paint_xform_hover(px.clone(), l, Order::Rgba, None), px, "no hover: byte-identical");
        let body = XformDrag::begin(&st, l, 160, 90, 216.0, 76.0).unwrap();
        assert_eq!(paint_xform_hover(px.clone(), l, Order::Rgba, Some(&body)), px, "a move drag holds no corner");
        let out = paint_xform_hover(px.clone(), l, Order::Rgba, Some(&h));
        let at = |x: usize, y: usize| &out[(y * l.w as usize + x) * 4..(y * l.w as usize + x) * 4 + 4];
        assert_eq!(at(196, 65), &SELECT, "the hovered corner");
        assert_eq!(at(235, 65), &[0u8; 4], "another corner untouched");
    }
}
// ---- STRIAKGAINENV (LEDGER SR9111): the press's ordered begins before begin_with, both faces (named tail block) ----
// The host face tried three begins before `begin_with` and the kernel Player none, so the Player could not begin a transition
// edge or an envelope drag. [`Drag::begin_grab`] is THE ordered list both faces call before their (unchanged) `begin_with`:
// (0) a track's painted gain badge (STRIATRACKGAINDRAG SR9987, `Drag::begin_track_gain`), (1) a transition widget's edge ([`Drag::begin_transition_edge`], `nosnap`), (2) a press elsewhere on a widget selects that
// transition ([`Grab::Pick`], no drag), and a press off every widget clears the transition selection, (3) with no `shift` /
// `slip` and no pan point under the press (SR9973), the selected audio clip's envelope ([`Drag::begin_gain_env`]); `None`: the caller's `begin_with` decides. It calls
// the existing fns through its pure half [`Drag::hit_grab`] (SR10093, which the hover's `press_at` reads too) and copies none of their rules.

/// STRIAKGAINENV (SR9111): what a press took before `begin_with`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Grab {
    /// A transition edge drag or the selected audio clip's envelope drag.
    Drag(Drag),
    /// A transition widget's middle: that transition selected (`Err`: the selection's refusal); no drag.
    Pick(Result<(), EditError>),
}

impl Drag {
    /// STRIAKGAINENV (SR9111): the press's begins in the host's order, before `begin_with` (see the block comment); the
    /// arguments are `begin_with`'s.
    pub fn begin_grab(st: &mut EditorState, l: Layout, x: f64, y: f64, shift: bool, nosnap: bool, slip: bool) -> Option<Grab> {
        let hit = Drag::hit_grab(st, l, x, y, shift, nosnap, slip); // STRIAPANAUTOPTSHARECURSOR (SR10093): the list's pure half (file tail); the writes below
        if let Some(Ok(d)) = hit {
            if d.kind == DragKind::TrackGain {
                return Some(Grab::Drag(d));
            }
            if matches!(d.kind, DragKind::TransitionIn | DragKind::TransitionOut) {
                return Some(st.select_transition(d.track, d.idx).map_or_else(|e| Grab::Pick(Err(e)), |()| Grab::Drag(d)));
            }
        }
        if let Some(Err((t, i))) = hit {
            return Some(Grab::Pick(st.select_transition(t, i)));
        }
        st.transition = None;
        hit.and_then(Result::ok).map(Grab::Drag)
    }
}

#[cfg(test)]
mod striakgainenv_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, GainEnv, TransitionKind};

    /// One track of `kind` holding `clips` (the first selected when `select`), the tracks band of a 320x56 canvas.
    fn st(kind: Kind, clips: alloc::vec::Vec<Clip>, select: bool) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = clips;
        let mut st = EditorState::new(tl);
        if select {
            st.select(0, 0).unwrap();
        }
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// M3: on a dissolve's widget the left edge zone begins TransitionIn, its middle picks it (no drag), a press off every
    /// widget clears the transition selection and grabs nothing, so `begin_with` there is still the clip's Move.
    #[test]
    fn striakgainenv_transition_order() {
        let a = crate::SourceId(0);
        let (mut s, l) = st(Kind::Video, alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(a, 20, 40, 20)], false);
        s.timeline = s.timeline.add_transition(0, 20, TransitionKind::Dissolve, 10).unwrap();
        let tr = s.timeline.tracks[0].transitions[0];
        let (x0, y0, x1, _) = l.transition_rect(0, &tr);
        assert!(x1 - x0 > 2 * HANDLE_W, "the widget has a middle: {x0}..{x1}");
        let yw = y0 as f64 + 5.0;
        match Drag::begin_grab(&mut s, l, x0 as f64 + 0.5, yw, false, false, false) {
            Some(Grab::Drag(d)) => assert_eq!((d.kind, d.track, d.idx), (DragKind::TransitionIn, 0, 0)),
            g => panic!("the edge: {g:?}"),
        }
        s.transition = None;
        assert_eq!(Drag::begin_grab(&mut s, l, (x0 + x1) as f64 / 2.0, yw, false, false, false), Some(Grab::Pick(Ok(()))));
        assert_eq!(s.transition, Some((0, 0)), "the middle selects it");
        let (bx, by) = (l.x_of(5) as f64 + 0.5, l.row_y(0) as f64 + 5.0);
        assert_eq!(Drag::begin_grab(&mut s, l, bx, by, false, false, false), None);
        assert_eq!(s.transition, None, "a press off every widget clears it");
        assert_eq!(Drag::begin_with(&mut s, l, bx, by, false, false, false).map(|d| d.kind), Some(DragKind::Move));
        std::println!("striakgainenv: edge -> TransitionIn, middle -> Pick, elsewhere -> None (begin_with's Move)");
    }

    /// M3: a plain press on the selected audio clip's envelope line begins GainEnv through begin_grab; with Shift or the
    /// slip modifier it grabs nothing (begin_with decides).
    #[test]
    fn striakgainenv_envelope_order() {
        let e = GainEnv::EMPTY.with(4, -1200).unwrap().with(16, 0).unwrap();
        let c = Clip { gain_env: e, ..Clip::new(crate::SourceId(0), 0, 20, 0) };
        let (mut s, l) = st(Kind::Audio, alloc::vec![c], true);
        let (top, bottom) = gain_env_rows(&l, 0);
        let (x, y) = (l.x_of(10) as f64 + 0.5, gain_y(c.gain_cdb + c.gain_env.at(10), top, bottom) as f64 + 0.5);
        match Drag::begin_grab(&mut s, l, x, y, false, false, false) {
            Some(Grab::Drag(d)) => assert_eq!((d.kind, d.track, d.idx, d.snap), (DragKind::GainEnv, 0, 0, false)),
            g => panic!("the envelope: {g:?}"),
        }
        assert_eq!(Drag::begin_grab(&mut s, l, x, y, true, false, false), None, "Shift");
        assert_eq!(Drag::begin_grab(&mut s, l, x, y, false, false, true), None, "slip");
        assert_eq!(Drag::begin_grab(&mut s, l, x, y + 10.0, false, false, false), None, "off the line");
        std::println!("striakgainenv: plain -> GainEnv, Shift / slip / off the line -> None");
    }
}
// ---- STRIASOURCEGHOST (LEDGER SR9115): the source frame following a source drag (named tail block) ----
// SR9081 owed NLE-SOURCE-DRAG-GHOST. While a `DragKind::Source` drag's pointer is over the tracks, a THUMB_W x THUMB_H box
// above the pointer shows the loaded source's frame through the one blit road (`Canvas::rect`, `blit_fit`, `frame`, as
// the transition thumbnail does). The face passes the still its preview band rendered this paint (during a source drag
// that is the source's frame: `Drag::shown` carries the source). Any other state paints nothing. The drop tick's line is
// `paint_drag`'s guide (the Source arm of `snap_delta` sets it): nothing is added for it here.

/// The gap (px) between the ghost box's foot and the pointer.
pub const GHOST_GAP: i64 = 4;

/// The ghost box's top-left `(x0, y0)` ([`THUMB_W`] x [`THUMB_H`]): centred on the pointer's x, its foot [`GHOST_GAP`]
/// above the pointer, kept on the canvas.
pub fn ghost_box(l: &Layout, at: (f64, f64)) -> (i64, i64) {
    let x0 = (at.0 as i64 - THUMB_W / 2).min(l.w as i64 - THUMB_W).max(0);
    let y0 = (at.1 as i64 - GHOST_GAP - THUMB_H).min(l.h as i64 - THUMB_H).max(0);
    (x0, y0)
}

/// The source drag's ghost over the painted canvas: `px` untouched unless `drag` is a [`DragKind::Source`] drag whose
/// pointer is over the tracks (`ruler_y..h`); then the box at [`ghost_box`] filled [`FIELD`], `still` fitted inside it
/// (none, e.g. an audio-only source: the empty box) and outlined in [`GUIDE`].
pub fn paint_source_ghost(px: Vec<u8>, l: Layout, order: Order, drag: Option<&Drag>, still: Option<&Still>) -> Vec<u8> {
    let Some(d) = drag else { return px };
    if d.kind != DragKind::Source || d.at.1 < l.ruler_y as f64 || d.at.1 >= l.h as f64 {
        return px;
    }
    let (x0, y0) = ghost_box(&l, d.at);
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    c.rect(x0, y0, x0 + THUMB_W, y0 + THUMB_H, FIELD);
    if let Some(s) = still {
        c.blit_fit(s, x0 as u32 + 1, y0 as u32 + 1, THUMB_W as u32 - 2, THUMB_H as u32 - 2);
    }
    c.frame(x0, y0, x0 + THUMB_W, y0 + THUMB_H, GUIDE);
    c.px
}

#[cfg(test)]
mod striasourceghost_tests {
    use super::*;
    use crate::{Clip, SourceId, Timeline};

    /// A 0..20 at 0 on V1 and A1; B (50 ticks) loaded for video and audio.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 40);
        tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]).unwrap();
        st
    }

    /// A 4x4 still of one colour.
    fn still(c: [u8; 4]) -> Still {
        Still { width: 4, height: 4, rgba: c.repeat(16) }
    }

    fn at(px: &[u8], l: &Layout, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * l.w as usize + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    const RED: [u8; 4] = [0xff, 0, 0, 255];

    /// No drag, a scrub drag, and a source drag whose pointer is still over the preview band paint nothing.
    #[test]
    fn striasourceghost_paints_nothing_by_default() {
        let mut st = state();
        let l = Layout::of_role(Role::Whole, 400, 200, &st);
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        let s = still(RED);
        assert_eq!(paint_source_ghost(px.clone(), l, Order::Rgba, None, Some(&s)), px);
        let d = Drag::begin_source(&st, l, 10.0, 5.0, false, true).unwrap();
        assert!((d.at.1 as u32) < l.ruler_y);
        assert_eq!(paint_source_ghost(px.clone(), l, Order::Rgba, Some(&d), Some(&s)), px, "over the band");
        let (x, y) = l.point(0, 5);
        st.source = None;
        if let Some(mut d) = Drag::begin_with(&mut st, l, x, l.ruler_y as f64 + 1.0, false, false, false) {
            d.update(&st, x + 10.0, y);
            assert_ne!(d.kind, DragKind::Source);
            assert_eq!(paint_source_ghost(px.clone(), l, Order::Rgba, Some(&d), Some(&s)), px, "another kind");
        }
    }

    /// A source drag over V1: the box above the pointer, outlined in GUIDE, the still inside it.
    #[test]
    fn striasourceghost_paints_the_still_above_the_pointer() {
        let st = state();
        let l = Layout::of_role(Role::Whole, 400, 200, &st);
        let mut d = Drag::begin_source(&st, l, 10.0, 5.0, false, true).unwrap();
        let (x, y) = l.point(0, 15);
        d.update(&st, x, y);
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        let got = paint_source_ghost(px.clone(), l, Order::Rgba, Some(&d), Some(&still(RED)));
        let (x0, y0) = ghost_box(&l, (x, y));
        assert_eq!((x0, y0 + THUMB_H + GHOST_GAP), ((x as i64 - THUMB_W / 2).max(0), (y as i64).max(THUMB_H + GHOST_GAP)));
        assert_eq!(at(&got, &l, x0, y0), GUIDE);
        assert_eq!(at(&got, &l, x0 + THUMB_W - 1, y0 + THUMB_H - 1), GUIDE);
        assert_eq!(at(&got, &l, x0 + THUMB_W / 2, y0 + THUMB_H / 2), RED);
        assert_ne!(got, px);
    }

    /// The box stays on the canvas at the right and top edges.
    #[test]
    fn striasourceghost_box_clamps_onto_the_canvas() {
        let st = state();
        let l = Layout::of_role(Role::Whole, 400, 200, &st);
        assert_eq!(ghost_box(&l, (399.0, 2.0)), (400 - THUMB_W, 0));
        assert_eq!(ghost_box(&l, (0.0, 199.0)), (0, 199 - GHOST_GAP - THUMB_H));
    }

    /// No still (an audio-only source): the FIELD box and its GUIDE outline only.
    #[test]
    fn striasourceghost_no_still_is_the_empty_box() {
        let st = state();
        let l = Layout::of_role(Role::Whole, 400, 200, &st);
        let mut d = Drag::begin_source(&st, l, 10.0, 5.0, false, true).unwrap();
        let (x, y) = l.point(0, 15);
        d.update(&st, x, y);
        let got = paint_source_ghost(paint_in(&st, l, Order::Rgba, None, None, None), l, Order::Rgba, Some(&d), None);
        let (x0, y0) = ghost_box(&l, (x, y));
        assert_eq!(at(&got, &l, x0, y0), GUIDE);
        assert_eq!(at(&got, &l, x0 + THUMB_W / 2, y0 + THUMB_H / 2), FIELD);
    }
}
// ---- STRIAREVERSEEDIT (LEDGER SR9094): a reversed clip body carries a small badge in the band (named tail block) ----
// A "<<" (8x7, LABEL ink) at the body's BOTTOM-RIGHT corner, inside the out handle (HANDLE_W + 2 px in, 4 px up), so the
// label (baseline y0 + 15), the selection handles and the marks / curves siblings paint on the body stay clear. Painted
// after the transitions; a body narrower than the badge plus both handles gets none. No reversed clip: nothing painted, so
// every golden stays byte-identical. The kernel Player paints its band through THE `paint_in`, so it shows the same badge.

/// STRIAREVERSEEDIT: the badge's rows, bit 7 the leftmost pixel.
const REVERSE_BADGE: [u8; 7] = [0x11, 0x33, 0x77, 0xff, 0x77, 0x33, 0x11];

/// STRIAREVERSEEDIT: the badge box `(x0, y0, x1, y1)` of a clip body spanning `x0..x1` on a row starting at `y0`, or
/// `None` when the body is too narrow.
fn reverse_badge_box(x0: i64, x1: i64, y0: i64) -> Option<(i64, i64, i64, i64)> {
    if x1 - x0 < 8 + 2 * HANDLE_W + 6 {
        return None;
    }
    let (bx1, by1) = (x1 - 1 - HANDLE_W - 2, y0 + ROW_H as i64 - 4);
    Some((bx1 - 8, by1 - 7, bx1, by1))
}

/// STRIAREVERSEEDIT: paint the badge on every visible reversed clip body (none reversed: no pixel touched).
fn paint_reverse_badges(c: &mut Canvas, l: Layout, st: &EditorState) {
    for (row, tr) in st.timeline.tracks.iter().enumerate().take(l.rows) {
        for clip in tr.clips.iter().filter(|k| k.reverse) {
            let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
            if x1 <= 0 || x0 >= l.w as i64 {
                continue;
            }
            let Some((bx0, by0, _, _)) = reverse_badge_box(x0, x1, l.row_y(row)) else { continue };
            for (dy, bits) in REVERSE_BADGE.iter().enumerate() {
                for dx in 0..8i64 {
                    if bits & (0x80 >> dx) != 0 {
                        let (px, py) = (bx0 + dx, by0 + dy as i64);
                        c.rect(px, py, px + 1, py + 1, LABEL);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod striareverseedit_tests {
    use super::*;
    use crate::Clip;

    fn state(reverse: bool) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 10, 20, 0).reversed(reverse)];
        EditorState::new(tl)
    }

    #[test]
    fn striareverseedit_badge_only_on_a_reversed_body_inside_its_box() {
        let (w, h) = (320, 120);
        let fwd = paint(&state(false), w, h, Order::Rgba, None, None);
        assert_eq!(fwd, paint(&state(false), w, h, Order::Rgba, None, None));
        let st = state(true);
        let rev = paint(&st, w, h, Order::Rgba, None, None);
        let l = Layout::of(w, h, &st);
        let c = st.timeline.tracks[0].clips[0];
        let (bx0, by0, bx1, by1) = reverse_badge_box(l.x_of(c.at), l.x_of(c.end()), l.row_y(0)).unwrap();
        let mut changed = 0;
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let i = ((y * w as i64 + x) * 4) as usize;
                if fwd[i..i + 4] != rev[i..i + 4] {
                    assert!(bx0 <= x && x < bx1 && by0 <= y && y < by1, "pixel ({x}, {y}) outside the badge box");
                    assert_eq!(&rev[i..i + 4], &LABEL[..]);
                    changed += 1;
                }
            }
        }
        assert_eq!(changed, REVERSE_BADGE.iter().map(|b| b.count_ones()).sum::<u32>() as i32, "the whole badge, nothing else");
        assert_eq!(reverse_badge_box(0, 8, 0), None, "a narrow body gets none");
        extern crate std;
        std::println!("striareverseedit: badge box {:?}, {changed} px", (bx0, by0, bx1, by1));
    }
}
// ---- STRIAGAINENVDEL (LEDGER SR9110): delete a gain point by a Shift-click, snap a dragged one (named tail block) ----
// SR9082 owed NLE-GAIN-ENV-DRAG-DEL and NLE-GAIN-ENV-DRAG-SNAP. DELETE: a Shift press on the selected clip changes nothing
// today (`select_add` of a selected clip; the unmoved additive release returns), so a Shift-CLICK (an unmoved additive Move
// on the selected Audio clip, the set that one clip) whose press `env_grab`s an existing point is that point's removal
// ([`Drag::gain_env_removal`]); the host face commits it through `set_selected_gain_env` (ONE undo step). A Shift-DRAG still
// moves the set. SNAP (only when `snap`: the face sets it from the one press rule, Alt off; `begin_gain_env` keeps false):
// in ticks the grabbed point's timeline tick, moved by the pointer's dx, snaps to the playhead within [`SNAP_PX`] (the
// guide shows it); in dB, when the pointer's y moved, the landing offset snaps to 0 or to a neighbour's offset whose painted
// row lies within [`ENV_GRAB`] px of the moved row (nearest; a tie: 0, then the left, then the right neighbour).

impl Drag {
    /// STRIAGAINENVDEL (SR9110): the envelope drag's tick snap: the grabbed point to the playhead (see the block comment).
    fn snap_gain_env(&mut self, st: &EditorState, x: f64) {
        let l = self.layout;
        let Some(c) = st.timeline.tracks.get(self.track).and_then(|t| t.clips.get(self.idx)) else { return };
        let Some((s0, _)) = env_grab(&l, self.track, c, self.origin.0, self.origin.1) else { return };
        let e = c.key_at(s0); // STRIAGAINENVRATE (SR10009): the grabbed point's played tick (file tail)
        let ex = l.x_of(e) as f64 + (x - self.origin.0);
        if let Some(t) = snap_to(&l, &[st.playhead], ex) {
            self.delta = t - e;
            self.guide = Some(t);
        }
    }
    /// STRIAGAINENVDEL (SR9110): the envelope drag's dB snap of offset `v` for the point grabbed at source tick `s0`:
    /// 0 or a neighbour's offset in `base` (the envelope without the grabbed point) when its row is within [`ENV_GRAB`] px.
    fn snap_gain_db(&self, c: &crate::Clip, base: &crate::GainEnv, s0: i64, v: i32) -> i32 {
        if !self.snap {
            return v;
        }
        let (top, bottom) = gain_env_rows(&self.layout, self.track);
        let row = |o: i32| gain_y(c.gain_cdb.saturating_add(o), top, bottom);
        let y = row(v);
        let left = base.points().iter().filter(|p| p.0 < s0).max_by_key(|p| p.0).map(|p| p.1);
        let right = base.points().iter().filter(|p| p.0 > s0).min_by_key(|p| p.0).map(|p| p.1);
        let mut best: Option<(i64, i32)> = None;
        for o in [Some(0), left, right].into_iter().flatten() {
            let d = (row(o) - y).abs();
            if d as f64 <= ENV_GRAB && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, o));
            }
        }
        best.map_or(v, |(_, o)| o)
    }
    /// STRIAGAINENVDEL (SR9110): a Shift-click on a point of the selected Audio clip's envelope: `(the envelope without
    /// it, its source tick)`; `None` for any other gesture (moved, not additive, not a Move, another clip, a set of more
    /// than one, a video track, the line between points).
    pub fn gain_env_removal(&self, st: &EditorState) -> Option<(crate::GainEnv, i64)> {
        if self.kind != DragKind::Move || !self.additive || self.moved() || st.selection != Some((self.track, self.idx)) || st.set.len() != 1 {
            return None;
        }
        if st.timeline.tracks.get(self.track)?.kind != Kind::Audio {
            return None;
        }
        let c = st.selected()?;
        let (s, existing) = env_grab(&self.layout, self.track, &c, self.origin.0, self.origin.1)?;
        if !existing {
            return None;
        }
        Some((c.gain_env.without(s).ok()?, s))
    }
}

#[cfg(test)]
mod striagainenvdel_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, GainEnv};

    /// One track of `kind` holding A 0..20 at 0 with points (4, -96 dB) and (16, 0 dB), selected; the tracks band of a
    /// 320x56 canvas (8 px a tick, body rows 18..=53: -96 dB on row 47, 0 dB on row 35).
    fn st(kind: Kind) -> (EditorState, Layout, Clip) {
        let e = GainEnv::EMPTY.with(4, -9600).unwrap().with(16, 0).unwrap();
        let c = Clip { gain_env: e, ..Clip::new(crate::SourceId(0), 0, 20, 0) };
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = alloc::vec![c];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        (s, l, c)
    }

    /// The press point on source tick `s`'s dot (row 0).
    fn dot(l: &Layout, c: &Clip, s: i64) -> (f64, f64) {
        let (top, bottom) = gain_env_rows(l, 0);
        (l.x_of(c.at + s - c.src_in) as f64 + 0.5, gain_y(c.gain_cdb + c.gain_env.at(s), top, bottom) as f64 + 0.5)
    }

    /// M3: playhead 8; point 4 dragged to the pointer at x_of(7) + 3: snapped it lands at 8 with the guide at 8 (its edge
    /// 5.5 px from the playhead), unsnapped at 7.
    #[test]
    fn striagainenvdel_tick_snap() {
        let (mut s, l, c) = st(Kind::Audio);
        s.seek(8);
        let (x, y) = dot(&l, &c, 4);
        let px = l.x_of(7) as f64 + 3.0;
        for (snap, at, guide) in [(true, 8, Some(8)), (false, 7, None)] {
            let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
            d.snap = snap;
            d.update(&s, px, y);
            assert_eq!((d.delta, d.guide), (at - 4, guide), "snap {snap}");
            let mut s2 = s.clone();
            d.finish(&mut s2).unwrap();
            assert_eq!(s2.timeline.tracks[0].clips[0].gain_env.points(), &[(at, -9600), (16, 0)], "snap {snap}");
        }
    }

    /// M3: point 4 (row 47) moved up to row 37 snaps to 0 (row 35); unsnapped it is gain_cdb_at(37); point 16 (row 35)
    /// moved down to row 46 snaps to its left neighbour's -96 dB (row 47); a horizontal move (dy 0) keeps its offset.
    #[test]
    fn striagainenvdel_db_snap() {
        let (s, l, c) = st(Kind::Audio);
        let (top, bottom) = gain_env_rows(&l, 0);
        assert_eq!((gain_y(-9600, top, bottom), gain_y(0, top, bottom)), (47, 35));
        let land = |s0: i64, dx: f64, row: i64, snap: bool| {
            let (x, y) = dot(&l, &c, s0);
            let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
            d.snap = snap;
            d.update(&s, x + dx, row as f64 + 0.5);
            d.gain_env_landing(&s).unwrap()
        };
        assert_eq!(land(4, 0.0, 37, true).2, 0);
        assert_eq!(land(4, 0.0, 37, false).2, gain_cdb_at(37, top, bottom));
        assert_ne!(gain_cdb_at(37, top, bottom), 0);
        assert_eq!(land(16, 0.0, 46, true).2, -9600);
        assert_eq!(land(16, 0.0, 46, false).2, gain_cdb_at(46, top, bottom));
        let (_, s1, v) = land(4, 2.0 * l.zoom as f64, 47, true);
        assert_eq!((s1, v), (6, -9600), "dy 0: no dB snap");
        std::println!("striagainenvdel: row 37 -> 0, row 46 -> -9600, dy 0 keeps -9600");
    }

    /// M3: a Shift press on point 4's dot released unmoved is its removal; not on the line between points, not a plain
    /// press, not a moved one, not on a video track.
    #[test]
    fn striagainenvdel_removal() {
        let (mut s, l, c) = st(Kind::Audio);
        let (x, y) = dot(&l, &c, 4);
        let mut d = Drag::begin_with(&mut s, l, x, y, true, false, false).unwrap();
        d.update(&s, x, y);
        assert_eq!((d.kind, d.additive, d.moved()), (DragKind::Move, true, false));
        assert_eq!(d.gain_env_removal(&s), Some((GainEnv::EMPTY.with(16, 0).unwrap(), 4)));
        let mut m = d;
        m.update(&s, x + 2.0 * l.zoom as f64, y);
        assert_eq!(m.gain_env_removal(&s), None, "moved");
        let (top, bottom) = gain_env_rows(&l, 0);
        let (lx, ly) = (l.x_of(10) as f64 + 0.5, gain_y(c.gain_env.at(10), top, bottom) as f64 + 0.5);
        let mut d = Drag::begin_with(&mut s, l, lx, ly, true, false, false).unwrap();
        d.update(&s, lx, ly);
        assert_eq!(d.gain_env_removal(&s), None, "the line");
        let mut d = Drag::begin_with(&mut s, l, x, y, false, false, false).unwrap();
        d.update(&s, x, y);
        assert_eq!(d.gain_env_removal(&s), None, "no Shift");
        let (mut v, l, c) = st(Kind::Video);
        let (x, y) = dot(&l, &c, 4);
        let mut d = Drag::begin_with(&mut v, l, x, y, true, false, false).unwrap();
        d.update(&v, x, y);
        assert_eq!(d.gain_env_removal(&v), None, "video");
    }
}
// ---- STRIAPANDRAGPT (LEDGER SR9112): drag a pan point on the curve (named tail block) ----
// A press (no shift, no slip modifier) within [`PAN_PT_HIT`] px of a pan point's plus mark (SR9084's [`pan_curve`]: x at the
// point's tick, y at [`pan_curve_y`] of its pan) on the selected AUDIO clip that carries pan points begins a
// [`DragKind::PanPoint`]. The pointer's x travel on the frozen layout moves the point's SOURCE tick (clamped so it never
// crosses or lands on a neighbouring point and stays inside the clip's source window; no snap), its y travel moves the pan
// by the inverse of [`pan_curve_y`]'s swing (clamped to -127..=127). The release commits ONCE through
// `EditorState::move_pan_key` (one undo step). The point is found again from the press pixel on every call (no new
// [`Drag`] field). The kernel Player refuses the kind in `edit_press` (it plays pan centred: NLE-PAN-AUTO-KERNEL).

/// STRIAPANDRAGPT (SR9112): how near (px, in x and in y) a press must come to a pan point's plus mark to grab it: the envelope's one radius [`ENV_GRAB`] (SR9973).
pub const PAN_PT_HIT: i64 = ENV_GRAB as i64; // STRIAPANAUTOPTSHARE (SR9973): the envelope's one radius

/// STRIAPANDRAGPT (SR9112): the pan point `(source tick, pan)` of `clip` on track row `row` whose plus mark lies within
/// [`PAN_PT_HIT`] px of `(x, y)` (the nearest by the larger of the two distances; a tie: the earlier point); only points the
/// clip covers.
fn pan_point_near(l: &Layout, row: usize, clip: &crate::Clip, x: f64, y: f64) -> Option<(i64, i8)> {
    let mut best: Option<(f64, (i64, i8))> = None;
    for &(s, p) in clip.pan_keys.points() {
        let Some(t) = clip.shown_at(s) else { continue }; // STRIAPANRATEEDGE (SR10024): the one shown rule (lib.rs tail)
        if !clip.covers(t) {
            continue;
        }
        let d = (l.x_of(t) as f64 - x).abs().max((pan_curve_y(l, row, p) as f64 - y).abs());
        if d <= PAN_PT_HIT as f64 && best.is_none_or(|(b, _)| d < b) {
            best = Some((d, (s, p)));
        }
    }
    best.map(|(_, q)| q)
}

/// STRIAPANDRAGPT (SR9112): the selected clip under a press on one of its pan points: no shift, no slip, an AUDIO track, the
/// clip keyed, a point's mark within [`PAN_PT_HIT`] px; `None` otherwise.
fn pan_point_grip(st: &EditorState, l: &Layout, x: f64, y: f64, shift: bool, slip: bool) -> Option<(usize, usize)> {
    if shift || slip {
        return None;
    }
    let (track, idx) = st.selection?;
    let c = st.selected()?;
    if c.pan_keys.n == 0 || !matches!(st.timeline.tracks.get(track)?.kind, Kind::Audio) {
        return None;
    }
    pan_point_near(l, track, &c, x, y).map(|_| (track, idx))
}

impl Drag {
    /// STRIAPANDRAGPT (SR9112): the grabbed point's source tick `s0`, where the pointer puts it `s1` (clamped between its
    /// neighbours and inside the source window) and its new pan `p1`; `None` when the clip or the point is gone.
    fn pan_point_target(&self, st: &EditorState) -> Option<(i64, i64, i8)> {
        let c = *st.timeline.tracks.get(self.track)?.clips.get(self.idx)?;
        let (s0, p0) = pan_point_near(&self.layout, self.track, &c, self.origin.0, self.origin.1)?;
        let pts = c.pan_keys.points();
        let i = pts.iter().position(|q| q.0 == s0)?;
        let lo = i.checked_sub(1).map_or(c.src_in, |j| (pts[j].0 + 1).max(c.src_in));
        let hi = pts.get(i + 1).map_or(c.src_out - 1, |q| (q.0 - 1).min(c.src_out - 1));
        let s1 = c.key_moved(s0, self.layout.tick_at(self.at.0) - self.origin_tick).clamp(lo, hi.max(lo)); // STRIAPANRATE (SR10008): the timeline delta at the clip's rate; STRIARATELANDINGZERO (SR10037): no travel, no move (lib.rs tail)
        let v = (self.at.1 - self.origin.1) * 127.0 / (self.layout.row_h as i64 / 2 - 6) as f64;
        let steps = if v >= 0.0 { (v + 0.5) as i64 } else { (v - 0.5) as i64 };
        Some((s0, s1, (p0 as i64 + steps).clamp(-127, 127) as i8))
    }
    /// STRIAPANDRAGPT (SR9112): a point drag's pointer: `delta` = the point's source-tick change (clamped); no snap, no guide,
    /// no track change; the pan is read from `at` at the commit.
    fn pan_point_update(&mut self, st: &EditorState, x: f64, y: f64) {
        self.at = (x, y);
        self.guide = None;
        self.delta = self.pan_point_target(st).map_or(0, |(s0, s1, _)| s1 - s0);
    }
    /// STRIAPANDRAGPT (SR9112): a point drag's ONE commit through `EditorState::move_pan_key`.
    fn finish_pan_point(&self, st: &mut EditorState) -> Result<(), EditError> {
        let (s0, s1, p1) = self.pan_point_target(st).ok_or(EditError::PanKey)?;
        st.move_pan_key(s0, s1, p1)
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
    let (y0, y1) = (l.row_y(row), l.row_y(row) + l.row_h as i64);
    let mut best: Option<(f64, i64)> = None;
    for (kt, pct) in clip.opacity_keys.iter() {
        let t = clip.key_at(kt); // STRIAOPACITYRATEFOLD (SR9972): the tick that shows the point, where it paints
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
        if y < y0 || y >= y0 + l.row_h as f64 {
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
            guide: None, pct_guide: None, // STRIAOPACITYDRAGFRESH (SR9160): no percent guide (file tail)
            ripple: false, ripple_all: false, roll: false, toggle: false, // fold: fields siblings added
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
        let (y0, y1) = (l.row_y(self.track), l.row_y(self.track) + l.row_h as i64);
        let pct = if dy == 0 { cur } else { key_pct_at(key_y(y0, y1, cur) + dy, y0, y1) };
        let base = if existing { c.opacity_keys.without(s0).ok_or(EditError::OpacityKey)? } else { c.opacity_keys };
        let lo = base.iter().map(|p| p.0).filter(|&t| t < s0).max().map_or(c.src_in, |t| (t + 1).max(c.src_in));
        let hi = base.iter().map(|p| p.0).filter(|&t| t > s0).min().map_or(c.src_out - 1, |t| (t - 1).min(c.src_out - 1));
        let s1 = c.key_moved(s0, self.delta).max(lo).min(hi); // STRIAOPACITYRATEFOLD (SR9972): the drag moves the point on the timeline, at the clip's rate and direction; STRIARATELANDINGZERO (SR10037): no travel, no move (lib.rs tail)
        let pct = if dy == 0 { pct } else { self.snap_opacity_pct(y0, y1, &base, s0, pct) }; Ok((base.with(s1, pct).ok_or(EditError::OpacityKey)?, s1, pct)) // STRIAOPACITYDRAGDEL (SR9138): the percent snap (file tail)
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
        let px = paint_in(&s, l, Order::Rgba, None, None, None);
        assert_eq!(at(&px, l.x_of(4), key_y(y0, y1, 20)), KEY_INK, "the primary");
        assert_ne!(at(&px, bx, by), KEY_INK, "unselected: no curve");
        s.select_add(0, 1).unwrap();
        let px = paint_in(&s, l, Order::Rgba, None, None, None);
        assert_eq!(at(&px, bx, by), KEY_INK, "the second selected clip");
        assert_eq!(at(&px, l.x_of(4), key_y(y0, y1, 20)), KEY_INK, "the first still");
    }
}
// ---- STRIAXFORMALIGNED (LEDGER SR9126): the aligned guide and the split preview's hover (named tail block) ----
// NLE-XFORM-GUIDES-ALIGNED: the alignment test SR9107's `guides` held behind its delta gates (the no-snap twin compare) is
// ONE fn, [`XformDrag::frame_lines`]: per axis, a move's left / centre / right (top / middle / bottom) line, a corner's
// moving edge, when it sits on the frame's 0 / 500 / 1000. A snapped result sits on its line by construction, so the one
// fn answers both the snapped rect and a rect already on a line with no snap delta; `guides` keeps Alt's "no guide".

impl XformDrag {
    /// STRIAXFORMALIGNED (SR9126): the frame lines (1/1000: 0, 500 or 1000) placement `xf` sits on, `(vertical, horizontal)`:
    /// a move's left / centre / right (top / middle / bottom) line, a corner's moving edge; `None` on an axis with no line on one.
    pub fn frame_lines(&self, xf: crate::Xform) -> (Option<i32>, Option<i32>) {
        let on = |lines: &[i32]| lines.iter().copied().find(|v| [0, 500, 1000].contains(v));
        let (s, x, y) = (xf.s as i32, xf.x as i32, xf.y as i32);
        match self.corner {
            None => (on(&[x, x + s / 2, x + s]), on(&[y, y + s / 2, y + s])),
            Some(c) => (on(&[if c & 1 != 0 { x + s } else { x }]), on(&[if c & 2 != 0 { y + s } else { y }])),
        }
    }
}

#[cfg(test)]
mod striaxformaligned_tests {
    use super::*;
    use crate::{Clip, Timeline, Xform};

    /// SR9068's fixture with V1's clip placed at x 375 y 750 s 250 (centre on 500, bottom on 1000): the band 320 x 90 over a
    /// 160 x 90 still, `q` 160 x 90 at (80, 0), the rect (140, 67)..(180, 89).
    fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tl = tl.set_xform(0, 0, Xform { x: 375, y: 750, s: 250 }).unwrap();
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.playhead = 5;
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        (st, l)
    }

    /// A rect already on the frame's centre and bottom names both lines at the press (no snap delta) and paints the
    /// guides; moved 40 px right (x 625, no line within the snap) the bottom line still shows; Alt shows none.
    #[test]
    fn striaxformaligned_guide_without_snap_delta() {
        let (st, l) = fixture();
        let mut d = XformDrag::begin(&st, l, 160, 90, 160.0, 78.0).expect("inside the rect");
        assert_eq!(d.xform(), Xform { x: 375, y: 750, s: 250 });
        assert_eq!(d.guides(), (Some(500), Some(1000)), "aligned at the press");
        let px = alloc::vec![0u8; l.w as usize * l.h as usize * 4];
        let out = paint_xform_drag(px.clone(), l, Order::Rgba, Some(&d));
        let at = |out: &[u8], x: usize, y: usize| out[(y * l.w as usize + x) * 4..(y * l.w as usize + x) * 4 + 4].to_vec();
        assert_eq!(at(&out, 160, 10), GUIDE.to_vec(), "the centre line, q.x + 80");
        assert_eq!(at(&out, 100, 89), GUIDE.to_vec(), "the frame's bottom on q's last row");
        d.update(200.0, 78.0);
        assert_eq!(d.xform(), Xform { x: 625, y: 750, s: 250 });
        assert_eq!(d.guides(), (None, Some(1000)), "the bottom stays on its line with no vertical travel");
        let free = XformDrag::begin_nosnap(&st, l, 160, 90, 160.0, 78.0, true).unwrap();
        assert_eq!(free.guides(), (None, None), "Alt: no guide");
    }
}
// ---- STRIASTACKPAINT (LEDGER SR9119): a layer-number badge on each visible lower layer of the playhead's stack (named tail block) ----
// NLE-STACK-FACE-PAINT. When the playhead's video step shows more than two layers ([`crate::schedule::Step::layers`]),
// each clip under the winner that the step mixes carries a small box with its layer number (bottom = 1) on its body's
// top, beside the playhead. The clips are found by the schedule's own walk ([`crate::schedule::below`] from the winner's
// track, once per lower layer; a black bottom has no clip and no badge). [`paint_in`] cannot schedule (it holds no
// source index), so this is a post-pass shaped like [`paint_drag`]: the face schedules the one tick and passes the step;
// `None`, or a step of two layers or fewer, returns the bytes untouched, so every golden stays byte-identical.

/// STRIASTACKPAINT: the badge's fill and its digit's ink.
pub const STACK_BADGE: [u8; 4] = [0x30, 0xe0, 0x90, 255];
pub const BADGE_INK: [u8; 4] = [0x10, 0x10, 0x10, 255];
/// STRIASTACKPAINT: the badge box (px).
pub const BADGE_W: i64 = 7;
pub const BADGE_H: i64 = 9;
/// STRIASTACKPAINT: the digits 1..=4, 3x5 (bit 2 the leftmost column).
const DIGITS: [[u8; 5]; 4] = [[2, 6, 2, 2, 7], [7, 1, 7, 4, 7], [7, 1, 3, 1, 7], [5, 5, 7, 1, 1]];

/// STRIASTACKPAINT: `(row, clip index, layer)` for each visible LOWER layer of `s`, top down, the layer numbered from the
/// bottom (1) up (the winner is `s.layers()`); empty unless `s` is a video step of more than two layers.
pub fn stack_badges(tl: &Timeline, s: &crate::schedule::Step) -> Vec<(usize, usize, usize)> {
    let n = s.layers();
    let mut out = Vec::new();
    if s.kind != Kind::Video || n <= 2 {
        return out;
    }
    let mut at = s.track.and_then(|ti| crate::schedule::below(tl, ti, s.out_t));
    for layer in (1..n).rev() {
        let Some((row, ci)) = at else { break };
        out.push((row, ci, layer));
        at = crate::schedule::below(tl, row, s.out_t);
    }
    out
}

/// STRIASTACKPAINT: the badges of `step` over the painted canvas (see the block comment); `px` itself with no step or no badge.
pub fn paint_stack(px: Vec<u8>, l: Layout, order: Order, tl: &Timeline, step: Option<&crate::schedule::Step>) -> Vec<u8> {
    let Some(s) = step else { return px };
    let badges = stack_badges(tl, s);
    if badges.is_empty() {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    let ph = l.x_of(s.out_t);
    for (row, ci, layer) in badges {
        let Some(clip) = tl.tracks.get(row).and_then(|tr| tr.clips.get(ci)) else { continue };
        let (x0, x1) = (l.x_of(clip.at), l.x_of(clip.end()));
        let bx = if ph + 2 + BADGE_W <= x1 - 1 { ph + 2 } else { ph - 2 - BADGE_W };
        if bx < x0 + 1 {
            continue;
        }
        let by = l.row_y(row) + 3;
        c.rect(bx, by, bx + BADGE_W, by + BADGE_H, STACK_BADGE);
        let g = &DIGITS[layer.clamp(1, 4) - 1];
        for (dy, bits) in g.iter().enumerate() {
            for dx in 0..3i64 {
                if bits & (4u8 >> dx) != 0 {
                    let (x, y) = (bx + 2 + dx, by + 2 + dy as i64);
                    c.rect(x, y, x + 1, y + 1, BADGE_INK);
                }
            }
        }
    }
    c.px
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
// ---- STRIAOPACITYDRAGDEL (LEDGER SR9138): delete an opacity point by a Shift-click, snap a dragged one (named tail block) ----
// SR9113 owed NLE-OPACITY-KEYS-DRAG-DEL and NLE-OPACITY-KEYS-DRAG-SNAP. DELETE: the host face's opacity press refuses
// Shift, so a Shift press on the selected clip falls to `begin_with` (an additive Move; `select_add` of the selected clip
// changes nothing, the unmoved additive release returns): a Shift-CLICK (an unmoved additive Move on the selected Video
// clip, the set that one clip) whose press `key_grab`s an existing point is that point's removal
// ([`Drag::opacity_key_removal`]), committed by the face through `set_selected_opacity_keys` (ONE undo step). A Shift-DRAG
// still moves the set. SNAP (only when `snap`: the face sets it from the one press rule, Alt off; `begin_opacity_key` keeps
// false): in ticks the grabbed point's timeline tick, moved by the pointer's dx, snaps to the playhead within [`SNAP_PX`]
// through `snap_to` (the guide shows it); in percent, when the pointer's y moved, `opacity_key_landing` (the one landing
// rule) snaps the percent to 0, 100 or a neighbour's percent whose curve row lies within [`KEY_GRAB`] px of the moved row
// (nearest; a tie: 0, 100, the left, then the right neighbour).

impl Drag {
    /// STRIAOPACITYDRAGDEL (SR9138): the opacity point drag's tick snap: the grabbed point to the playhead.
    fn snap_opacity_key(&mut self, st: &EditorState, x: f64) {
        let l = self.layout;
        let Some(c) = st.timeline.tracks.get(self.track).and_then(|t| t.clips.get(self.idx)) else { return };
        let Some((s0, _)) = key_grab(&l, self.track, c, self.origin.0, self.origin.1) else { return };
        let e = c.key_at(s0); // STRIAOPACITYRATEFOLD (SR9972): the grabbed point's painted tick
        let ex = l.x_of(e) as f64 + (x - self.origin.0);
        if let Some(t) = snap_to(&l, &[st.playhead], ex) {
            self.delta = t - e;
            self.guide = Some(t);
        }
    }
    /// STRIAOPACITYDRAGDEL (SR9138): the percent snap of `pct` for the point grabbed at source tick `s0` on clip rows
    /// `y0..y1`: 0, 100 or a neighbour's percent in `base` (the points without the grabbed one) within [`KEY_GRAB`] px.
    fn snap_opacity_pct(&self, y0: i64, y1: i64, base: &crate::OpacityKeys, s0: i64, pct: u8) -> u8 {
        if !self.snap {
            return pct;
        }
        let y = key_y(y0, y1, pct);
        let left = base.iter().filter(|p| p.0 < s0).max_by_key(|p| p.0).map(|p| p.1);
        let right = base.iter().filter(|p| p.0 > s0).min_by_key(|p| p.0).map(|p| p.1);
        let mut best: Option<(i64, u8)> = None;
        for o in [Some(0), Some(crate::OPAQUE), left, right].into_iter().flatten() {
            let d = (key_y(y0, y1, o) - y).abs();
            if d as f64 <= KEY_GRAB && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, o));
            }
        }
        best.map_or(pct, |(_, o)| o)
    }
    /// STRIAOPACITYDRAGDEL (SR9138): a Shift-click on a point of the selected Video clip's opacity curve: `(the points
    /// without it, its source tick)`; `None` for any other gesture (moved, not additive, not a Move, another clip,
    /// an audio track, the curve between points). STRIAOPACITYDRAGFRESH (SR9160): the set may hold more clips.
    pub fn opacity_key_removal(&self, st: &EditorState) -> Option<(crate::OpacityKeys, i64)> {
        if self.kind != DragKind::Move || !self.additive || self.moved() || st.selection != Some((self.track, self.idx)) {
            return None;
        }
        if st.timeline.tracks.get(self.track)?.kind != Kind::Video {
            return None;
        }
        let c = st.selected()?;
        let (s, existing) = key_grab(&self.layout, self.track, &c, self.origin.0, self.origin.1)?;
        if !existing {
            return None;
        }
        Some((c.opacity_keys.without(s)?, s))
    }
}

#[cfg(test)]
mod striaopacitydragdel_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, OpacityKeys};

    /// One track of `kind` holding A 0..20 at 0 with points (4, 20 %) and (16, 80 %), selected; the tracks band of a
    /// 320x56 canvas (8 px a tick; row 0 is 16..56: 100 % on row 19, 80 % on 26, 20 % on 47, 0 % on 53).
    fn st(kind: Kind) -> (EditorState, Layout, Clip) {
        let k = OpacityKeys::NONE.with(4, 20).unwrap().with(16, 80).unwrap();
        let c = Clip::new(crate::SourceId(0), 0, 20, 0).with_opacity_keys(k);
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = alloc::vec![c];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        (s, l, c)
    }

    /// The press point over timeline tick `t` of the clip's curve (row 0).
    fn on_curve(l: &Layout, c: &Clip, t: i64) -> (f64, f64) {
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        (l.x_of(t) as f64 + 0.5, key_y(y0, y1, c.opacity_at(t)) as f64 + 0.5)
    }

    fn pts(s: &EditorState) -> alloc::vec::Vec<(i64, u8)> {
        s.timeline.tracks[0].clips[0].opacity_keys.iter().collect()
    }

    /// M3: playhead 8; point 4 dragged to the pointer at x_of(7) + 3: snapped it lands at 8 with the guide at 8 (its edge
    /// 5.5 px from the playhead), unsnapped at 7.
    #[test]
    fn striaopacitydragdel_tick_snap() {
        let (mut s, l, c) = st(Kind::Video);
        s.seek(8);
        let (x, y) = on_curve(&l, &c, 4);
        let px = l.x_of(7) as f64 + 3.0;
        for (snap, at, guide) in [(true, 8, Some(8)), (false, 7, None)] {
            let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
            assert!(!d.snap, "begin keeps snap off; the face sets it");
            d.snap = snap;
            d.update(&s, px, y);
            assert_eq!((d.delta, d.guide), (at - 4, guide), "snap {snap}");
            let mut s2 = s.clone();
            d.finish(&mut s2).unwrap();
            assert_eq!(pts(&s2), alloc::vec![(at, 20), (16, 80)], "snap {snap}");
        }
    }

    /// M3: point 4 (row 47) moved up to row 21 snaps to 100 (row 19), unsnapped 95; moved down to row 51 snaps to 0
    /// (row 53), unsnapped 6; point 16 (row 26) moved down to row 46 snaps to its left neighbour's 20 (row 47), unsnapped
    /// 21; a horizontal move (dy 0) keeps its percent.
    #[test]
    fn striaopacitydragdel_pct_snap() {
        let (s, l, c) = st(Kind::Video);
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        assert_eq!((key_y(y0, y1, 100), key_y(y0, y1, 80), key_y(y0, y1, 20), key_y(y0, y1, 0)), (19, 26, 47, 53));
        let land = |t: i64, dx: f64, row: i64, snap: bool| {
            let (x, y) = on_curve(&l, &c, t);
            let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
            d.snap = snap;
            d.update(&s, x + dx, row as f64 + 0.5);
            d.opacity_key_landing(&s).unwrap()
        };
        assert_eq!((land(4, 0.0, 21, true).2, land(4, 0.0, 21, false).2), (100, 95));
        assert_eq!((land(4, 0.0, 51, true).2, land(4, 0.0, 51, false).2), (0, 6));
        assert_eq!((land(16, 0.0, 46, true).2, land(16, 0.0, 46, false).2), (20, 21));
        let (_, s1, p) = land(4, 2.0 * l.zoom as f64, 47, true);
        assert_eq!((s1, p), (6, 20), "dy 0: no percent snap");
        std::println!("striaopacitydragdel: row 21 -> 100, row 51 -> 0, row 46 -> 20, dy 0 keeps 20");
    }

    /// M3: a Shift press on point 4 released unmoved is its removal; not when moved, not on the curve between points, not
    /// a plain press, not on an audio track.
    #[test]
    fn striaopacitydragdel_removal() {
        let (mut s, l, c) = st(Kind::Video);
        let (x, y) = on_curve(&l, &c, 4);
        let mut d = Drag::begin_with(&mut s, l, x, y, true, false, false).unwrap();
        d.update(&s, x, y);
        assert_eq!((d.kind, d.additive, d.moved()), (DragKind::Move, true, false));
        let (k, t) = d.opacity_key_removal(&s).unwrap();
        assert_eq!((k.iter().collect::<alloc::vec::Vec<_>>(), t), (alloc::vec![(16, 80)], 4));
        let mut m = d;
        m.update(&s, x + 2.0 * l.zoom as f64, y);
        assert!(m.opacity_key_removal(&s).is_none(), "moved");
        let (cx, cy) = on_curve(&l, &c, 10);
        let mut d = Drag::begin_with(&mut s, l, cx, cy, true, false, false).unwrap();
        d.update(&s, cx, cy);
        assert!(d.opacity_key_removal(&s).is_none(), "the curve between points");
        let mut d = Drag::begin_with(&mut s, l, x, y, false, false, false).unwrap();
        d.update(&s, x, y);
        assert!(d.opacity_key_removal(&s).is_none(), "no Shift");
        assert_eq!(pts(&s), alloc::vec![(4, 20), (16, 80)], "nothing committed");
        let (mut a, l, c) = st(Kind::Audio);
        let (x, y) = on_curve(&l, &c, 4);
        let mut d = Drag::begin_with(&mut a, l, x, y, true, false, false).unwrap();
        d.update(&a, x, y);
        assert!(d.opacity_key_removal(&a).is_none(), "audio");
    }
}
// ---- STRIAXFORMALIGNMORE (LEDGER SR9148): the placement drag's pointer cursor (named tail block) ----
// NLE-XFORM-HOVER-CURSOR: the cursor a placement drag (live, or the press rule's at the pointer: [`XformDrag::begin`]) asks
// for, as the css-ui-4 keyword bandy's `BrowserCursorChanged` carries (also the freedesktop / GTK cursor name): a corner
// scales along its diagonal (top-left / bottom-right `nwse-resize`, top-right / bottom-left `nesw-resize`), the body moves
// (`move`). The face reads it at the pointer it already keeps and fires it only on a change; nothing is painted.

impl XformDrag {
    /// STRIAXFORMALIGNMORE (SR9148): the pointer cursor keyword for this drag's grab: a corner's diagonal resize, else `move`.
    pub fn cursor(&self) -> &'static str {
        match self.corner {
            Some(0) | Some(3) => "nwse-resize",
            Some(_) => "nesw-resize",
            None => "move",
        }
    }
}

#[cfg(test)]
mod striaxformalignmore_tests {
    use super::*;
    use crate::{Clip, Timeline, Xform};

    /// SR9068's fixture: V1 A 0..20 placed at [`Xform::PIP`], A1 A 0..20; V1's clip selected, playhead 5; the band 320 x 90
    /// over a 160 x 90 still: `q` 160 x 90 at (80, 0), the PIP rect (196, 65)..(236, 87).
    fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tl = tl.set_xform(0, 0, Xform::PIP).unwrap();
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.playhead = 5;
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        (st, l)
    }

    /// The press rule at each corner of the placed rect names that corner's diagonal resize; inside the rect, `move`.
    #[test]
    fn striaxformalignmore_cursor_per_corner() {
        let (st, l) = fixture();
        let (x0, y0, x1, y1) = XformDrag::begin(&st, l, 160, 90, 216.0, 76.0).expect("inside the rect").rect();
        let (x0, y0, x1, y1) = (x0 as f64, y0 as f64, x1 as f64, y1 as f64);
        let at = |x: f64, y: f64| XformDrag::begin(&st, l, 160, 90, x, y).map(|d| (d.corner, d.cursor()));
        assert_eq!(at(x0, y0), Some((Some(0), "nwse-resize")), "top-left");
        assert_eq!(at(x1, y0), Some((Some(1), "nesw-resize")), "top-right");
        assert_eq!(at(x0, y1), Some((Some(2), "nesw-resize")), "bottom-left");
        assert_eq!(at(x1, y1), Some((Some(3), "nwse-resize")), "bottom-right");
        assert_eq!(at((x0 + x1) / 2.0, (y0 + y1) / 2.0), Some((None, "move")), "the body");
        assert_eq!(at(10.0, 10.0), None, "off the rect: no drag, the face's `default`");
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
        Some(alloc::format!("opacity key: {p} % at {}", fmt(c.key_at(s)))) // STRIAOPACITYRATEFOLD (SR9972): the landed point's painted tick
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
// ---- STRIAOPACITYDRAGFRESH (LEDGER SR9160): the percent snap's guide, a Shift-click on a point of an unselected clip (named tail block) ----
// SR9138 owed NLE-OPACITY-KEYS-SNAP-GUIDE-PCT and NLE-OPACITY-KEYS-DEL-FRESH. GUIDE: while an opacity point drag snaps
// (`snap`, the pointer's y moved), `update` stores in `Drag::pct_guide` the row of the percent `opacity_key_landing` (the one
// landing rule) lands on when that percent is 0, 100 or a neighbour's (a snap target), with the clip body's x span;
// `paint_drag` paints it as a one-pixel horizontal [`GUIDE`] line, and nothing when it is None (every other drag). FRESH: a
// Shift press on an unselected clip `select_add`s it (the primary, joining the set); `opacity_key_removal` no longer needs
// the set to hold one clip, so a Shift-click on a point of that clip removes it with another clip selected too (ONE commit;
// Shift stays additive: the set keeps the other clips).

impl Drag {
    /// STRIAOPACITYDRAGFRESH (SR9160): the snapped percent's `(row, x0, x1)` on the dragged clip's body; `None` unless an
    /// opacity point drag with `snap` whose pointer's y moved lands on 0, 100 or a neighbour's percent.
    fn opacity_pct_guide(&self, st: &EditorState) -> Option<(i64, i64, i64)> {
        if self.kind != DragKind::OpacityKey || !self.snap || (self.at.1 - self.origin.1) as i64 == 0 {
            return None;
        }
        let (keys, s1, p) = self.opacity_key_landing(st).ok()?;
        let c = st.timeline.tracks.get(self.track)?.clips.get(self.idx)?;
        let left = keys.iter().filter(|q| q.0 < s1).max_by_key(|q| q.0).map(|q| q.1);
        let right = keys.iter().filter(|q| q.0 > s1).min_by_key(|q| q.0).map(|q| q.1);
        if ![Some(0), Some(crate::OPAQUE), left, right].contains(&Some(p)) {
            return None;
        }
        let l = self.layout;
        let (y0, y1) = (l.row_y(self.track), l.row_y(self.track) + l.row_h as i64);
        Some((key_y(y0, y1, p), l.x_of(c.at) + 1, l.x_of(c.end()) - 1))
    }
}

/// STRIAOPACITYDRAGFRESH (SR9160): the percent snap's horizontal guide across the clip body; nothing when unset.
fn paint_pct_guide(c: &mut Canvas, d: &Drag) {
    if let Some((y, x0, x1)) = d.pct_guide {
        c.rect(x0, y, x1, y + 1, GUIDE);
    }
}

#[cfg(test)]
mod striaopacitydragfresh_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, OpacityKeys};

    /// One track of `kind` holding A 0..20 at 0 with points (4, 20 %) and (16, 80 %), plus B 30..40 (unkeyed) when `two`;
    /// A selected; the tracks band of a 320x56 canvas (8 px a tick; row 0 is 16..56: 100 % on row 19, 80 % on 26, 20 % on
    /// 47, 0 % on 53).
    fn st(kind: Kind, two: bool) -> (EditorState, Layout, Clip) {
        let k = OpacityKeys::NONE.with(4, 20).unwrap().with(16, 80).unwrap();
        let c = Clip::new(crate::SourceId(0), 0, 20, 0).with_opacity_keys(k);
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = alloc::vec![c];
        if two {
            tl.tracks[0].clips.push(Clip::new(crate::SourceId(0), 30, 40, 30));
        }
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        (s, l, c)
    }

    /// The press point over timeline tick `t` of the clip's curve (row 0).
    fn on_curve(l: &Layout, c: &Clip, t: i64) -> (f64, f64) {
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        (l.x_of(t) as f64 + 0.5, key_y(y0, y1, c.opacity_at(t)) as f64 + 0.5)
    }

    fn px_at(px: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = ((y * w as i64 + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    /// M3: point 4 moved to row 21 with snap lands 100 % and carries the guide (row 19, the body's x span), painted in
    /// GUIDE; snap off: no guide and paint_drag's bytes unchanged; dy 0: none; row 30 (68 %, 4 px off 80's row): none.
    #[test]
    fn striaopacitydragfresh_pct_guide() {
        let (s, l, c) = st(Kind::Video, false);
        let (x, y) = on_curve(&l, &c, 4);
        let drag = |snap: bool, dx: f64, row: f64| {
            let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
            d.snap = snap;
            d.update(&s, x + dx, row);
            d
        };
        let d = drag(true, 0.0, 21.5);
        assert_eq!(d.opacity_key_landing(&s).unwrap().2, 100);
        assert_eq!(d.pct_guide, Some((19, l.x_of(0) + 1, l.x_of(20) - 1)));
        let blank = alloc::vec![0u8; (l.w * l.h * 4) as usize];
        let px = paint_drag(blank.clone(), l, Order::Rgba, Some(&d));
        assert_eq!(px_at(&px, l.w, l.x_of(10), 19), GUIDE, "the percent guide");
        assert_eq!(px_at(&px, l.w, l.x_of(10), 20), [0, 0, 0, 0], "one pixel tall");
        let off = drag(false, 0.0, 21.5);
        assert_eq!(off.pct_guide, None, "snap off");
        assert_eq!(paint_drag(blank.clone(), l, Order::Rgba, Some(&off)), blank, "nothing painted");
        assert_eq!(drag(true, 2.0 * l.zoom as f64, y).pct_guide, None, "dy 0");
        let d = drag(true, 0.0, 30.5);
        assert_eq!((d.opacity_key_landing(&s).unwrap().2, d.pct_guide), (68, None), "off every target");
        std::println!("striaopacitydragfresh: row 21 -> 100 % guide on row 19; snap off / dy 0 / 68 % none");
    }

    /// M3: B selected, a Shift press on A's point 4 released unmoved is its removal (the set {A, B}, A the primary); with
    /// nothing selected too; on an audio track none.
    #[test]
    fn striaopacitydragfresh_removal_unselected() {
        let (mut s, l, c) = st(Kind::Video, true);
        let (x, y) = on_curve(&l, &c, 4);
        s.select(0, 1).unwrap();
        let mut d = Drag::begin_with(&mut s, l, x, y, true, false, false).unwrap();
        d.update(&s, x, y);
        assert_eq!((s.selection, s.set.clone()), (Some((0, 0)), alloc::vec![(0, 0), (0, 1)]));
        let (k, t) = d.opacity_key_removal(&s).unwrap();
        assert_eq!((k.iter().collect::<alloc::vec::Vec<_>>(), t), (alloc::vec![(16, 80)], 4));
        s.deselect();
        let mut d = Drag::begin_with(&mut s, l, x, y, true, false, false).unwrap();
        d.update(&s, x, y);
        assert!(d.opacity_key_removal(&s).is_some(), "nothing selected before");
        let (mut a, l, c) = st(Kind::Audio, true);
        let (x, y) = on_curve(&l, &c, 4);
        a.select(0, 1).unwrap();
        let mut d = Drag::begin_with(&mut a, l, x, y, true, false, false).unwrap();
        d.update(&a, x, y);
        assert!(d.opacity_key_removal(&a).is_none(), "audio");
    }
}

// ---- STRIAKDRAGNOTES (LEDGER SR9170): the finished drag's note, one dispatch over every kind (named tail block) ----
// Every finished band drag that commits says what it did, in ONE fn of the Drag and the pre-commit EditorState both faces
// call (the host's `release` sets it as the face note after an Ok finish; the kernel Player's `edit_drag_end` prints it as
// `[nle] note <line>`): [`Drag::finish_note`]. A trim / move / slip / slide reads `<word>: <from> -> <to>` in ticks of the
// dragged edge or clip start (a slip: the source in point) before and at the landing the drag's own `finish` commits
// (`delta` as the drag snapped it, never re-derived); an opacity point drag is SR9157's `opacity_key_note`; a drag that
// changes nothing, a transition edge (owed NLE-DRAG-NOTES-TRANSITION), a marquee and a scrub say nothing.
// [`DragKind::drag_word`] is the kind's word, lifted from the kernel Player's `drag_word`.

impl DragKind {
    /// STRIAKDRAGNOTES (SR9170): the kind's word (`trim-in`, `move`, ...): the drag notes' and the Player's `[nle] drag` word.
    pub fn drag_word(self) -> &'static str {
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
            DragKind::Pan => "pan", DragKind::XfadeIn => "xfade-in", DragKind::XfadeOut => "xfade-out", DragKind::Source => "source", DragKind::GainEnv => "gain-env", DragKind::PanPoint => "pan-point", // fold: the kinds siblings added (the Player's drag_word arms)
            DragKind::TrackGain => "track-gain", // STRIATRACKGAINDRAG (SR9987)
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
            DragKind::TrackGain => return self.track_gain_note(&st.timeline), // STRIATRACKGAINDRAG (SR9987): the track gain words' line (file tail)
            DragKind::TransitionIn | DragKind::TransitionOut => return self.transition_note(st, fmt), DragKind::Marquee | DragKind::Scrub => return None, // STRIADRAGNOTETC (SR9190): a transition edge says its length change (file tail)
            DragKind::XfadeIn | DragKind::XfadeOut | DragKind::Source | DragKind::GainEnv | DragKind::Pan => return None, DragKind::PanPoint => return self.pan_point_note(st, fmt), // fold: the kinds siblings added (their faces say their own notes); STRIAPANAUTOPTNOTE (SR9955): a pan point drag names the landed point (file tail)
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
        Some(alloc::format!("{}: {} -> {}", self.kind.drag_word(), fmt(from), fmt(from + self.delta)))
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
            assert_eq!(as_kind(k, 3).finish_note(&s, &note_ticks), None, "{}", k.drag_word());
        }
        let op = as_kind(DragKind::OpacityKey, 0);
        assert_eq!(op.finish_note(&s, &note_ticks), op.opacity_key_note(&s, &note_ticks));
        let sc = Drag::begin_with(&mut s, l, l.x_of(15) as f64 + 0.5, l.ruler_y as f64 + 1.0, false, false, false).unwrap();
        assert_eq!(sc.kind, DragKind::Scrub);
        assert_eq!(Drag { delta: 3, ..sc }.finish_note(&s, &note_ticks), None, "a scrub commits nothing");
        let words: Vec<&str> = [DragKind::TrimIn, DragKind::Move, DragKind::Slip, DragKind::OpacityKey].iter().map(|k| k.drag_word()).collect();
        assert_eq!(words, alloc::vec!["trim-in", "move", "slip", "opacity-key"]);
        let mut done = s.clone();
        as_kind(DragKind::Move, 3).finish(&mut done).unwrap();
        assert_eq!(done.timeline.tracks[0].clips[0].at, 13, "the note names the landing finish commits");
    }
}
// ---- STRIABANDCURSORS (LEDGER SR9167): the band press rule's cursor (named tail block) ----
// The cursor a press on the ruler / tracks band would grab: [`Drag::press_at`] runs the face's press order (a transition
// widget's edge zone, its middle a click, a gain badge and the envelope: [`Drag::begin_grab`]'s list through [`Drag::hit_grab`], SR10093; else [`Drag::hit_with`] with no modifier) on the real state through the pure halves (SR9191), because the press
// rule selects the clip under a body press; [`Drag::cursor`] names the grab as the css-ui-4 keyword bandy's
// `BrowserCursorChanged` carries. Owed: NLE-BAND-CURSOR-MODS (a hover has no modifier bits: no slip / slide shown before the
// press), NLE-BAND-CURSOR-ROLL BUILT by SR9980 (the roll tool's cursor, file tail); NLE-BAND-CURSOR-COST BUILT by SR9191 (no scratch clone per read).

impl Drag {
    /// STRIABANDCURSORS (SR9167): the drag a modifier-less press at `(x, y)` would begin, `st` untouched: the transition
    /// edge drag, `None` on a widget's middle (a click), a gain badge / the envelope ([`Drag::hit_grab`], SR10093), else [`Drag::hit_with`]; the pure halves read `st` (SR9191: no scratch clone)
    /// (one set of zones: the press fns' own).
    pub fn press_at(st: &EditorState, l: Layout, x: f64, y: f64) -> Option<Drag> {
        match Drag::hit_grab(st, l, x, y, false, false, false) { // STRIAPANAUTOPTSHARECURSOR (SR10093): begin_grab's one list (file tail)
            Some(hit) => hit.ok(),
            None => Drag::hit_with(st, l, x, y, false, false, false),
        }
    }
    /// STRIABANDCURSORS (SR9167): the pointer cursor keyword for this drag's grab.
    pub fn cursor(&self) -> &'static str {
        match self.kind {
            DragKind::TrimOut if self.roll => "col-resize", // STRIABANDCURSORROLL (SR9980): a roll drag names the cut (file tail)
            DragKind::TrimIn | DragKind::TrimOut | DragKind::TransitionIn | DragKind::TransitionOut | DragKind::Slide => "ew-resize",
            DragKind::Move => "grab",
            DragKind::Slip => "all-scroll",
            DragKind::Marquee => "crosshair",
            DragKind::Scrub => "col-resize",
            _ => "default", // fold: the kinds siblings added
        }
    }
}

#[cfg(test)]
mod striabandcursors_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// V1 A 0..10 at 0, A 10..20 at 10, a 4-tick dissolve on the cut at 10; A1 A 0..20; V1's first clip selected. The
    /// layout 320 x 160 at zoom 8: the ruler y 64..80, V1 y 80..120 (clips x 0..80, 80..160; the widget x 80..112,
    /// y 108..118), A1 y 120..160.
    pub(super) fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        let l = Layout::of(320, 160, &st);
        (st, l)
    }

    /// Each zone of the press rule names its grab's cursor, and asking selects nothing.
    #[test]
    fn striabandcursors_press_cursor_per_zone() {
        let (st, l) = fixture();
        let at = |x: f64, y: f64| Drag::press_at(&st, l, x, y).map(|d| (d.kind, d.cursor()));
        assert_eq!(at(1.0, 90.0), Some((DragKind::TrimIn, "ew-resize")), "the selected clip's in handle");
        assert_eq!(at(78.0, 90.0), Some((DragKind::TrimOut, "ew-resize")), "its out handle");
        assert_eq!(at(140.0, 90.0), Some((DragKind::Move, "grab")), "another clip's body");
        assert_eq!(st.selection, Some((0, 0)), "the hover selected nothing");
        assert_eq!(at(200.0, 90.0), Some((DragKind::Marquee, "crosshair")), "an empty track spot");
        assert_eq!(at(10.0, 70.0), Some((DragKind::Scrub, "col-resize")), "the ruler");
        assert_eq!(at(10.0, 10.0), None, "the preview band: no drag");
        assert_eq!(at(110.0, 113.0), Some((DragKind::TransitionOut, "ew-resize")), "the widget's right edge");
        assert_eq!(at(96.0, 113.0), None, "the widget's middle is a click");
        assert_eq!(st.transition, None, "the hover selected no transition");
        let mut s = EditorState::new(st.timeline.clone());
        s.select(0, 0).unwrap();
        assert_eq!(Drag::begin_with(&mut s, l, 1.0, 90.0, false, false, true).map(|d| d.cursor()), Some("ew-resize"), "a slide");
        assert_eq!(Drag::begin_with(&mut s, l, 140.0, 90.0, false, false, true).map(|d| d.cursor()), Some("all-scroll"), "a slip");
    }
}
// ---- STRIASEQSKIPFACE (LEDGER SR9178): a post-pass painter marking the ticks it is handed (named tail block) ----
// The host face computes the marked ticks (stria nle.rs `Sources::seq_hole_ticks`: a sequence clip's ticks whose own file is
// missing or skipped under hold) and paints them over `paint_in` with [`paint_tick_marks`], as it paints [`paint_drag`]. No
// marks: the buffer is returned untouched (every golden byte-identical). The kernel Player opens no sequence: no caller there.

/// STRIASEQSKIPFACE (LEDGER SR9178): a marked tick's bar colour.
pub const SEQ_HOLE: [u8; 4] = [0xff, 0x70, 0x20, 255];

/// STRIASEQSKIPFACE (LEDGER SR9178): each `(track row, tick)` of `marks` as a 4 px bar [`SEQ_HOLE`] at the foot of that row's
/// clip body, one tick wide (at least 1 px); a row past the layout's rows is skipped. Empty `marks`: `px` untouched.
pub fn paint_tick_marks(px: Vec<u8>, l: Layout, order: Order, marks: &[(usize, i64, TickMark)]) -> Vec<u8> { // STRIASEQHOLESALL (SR9194): each mark carries its kind (file tail)
    if marks.is_empty() {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px };
    let wide = (l.zoom as i64).max(1);
    for &(row, t, k) in marks { // STRIASEQHOLESALL (SR9194): the mark's kind (file tail)
        if row >= l.rows {
            continue;
        }
        let (x, y1) = (l.x_of(t), l.row_y(row) + l.row_h as i64 - 2);
        tick_mark_rects(&mut c, x, y1, wide, k); // STRIASEQHOLESALL (SR9194): the bar inked by kind, a forward cap over it (file tail)
    }
    c.px
}

#[cfg(test)]
mod tick_mark_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// STRIASEQSKIPFACE (SR9178) M3: no marks is the identity; one mark at (0, 3) paints SEQ_HOLE in tick 3's bar at the clip
    /// body's foot and changes no pixel outside it; a row past the layout is skipped.
    #[test]
    fn striaseqskipface_tick_marks_paint_only_the_bar() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let base = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(paint_tick_marks(base.clone(), l, Order::Rgba, &[]), base, "no marks: unchanged");
        assert_eq!(paint_tick_marks(base.clone(), l, Order::Rgba, &[(5, 3, TickMark::default())]), base, "a row past the layout: unchanged");
        let px = paint_tick_marks(base.clone(), l, Order::Rgba, &[(0, 3, TickMark::default())]);
        let (x0, x1) = (l.x_of(3), l.x_of(3) + (l.zoom as i64).max(1));
        let y1 = l.row_y(0) + ROW_H as i64 - 2;
        for y in 0..l.h as i64 {
            for x in 0..l.w as i64 {
                let i = (y as usize * l.w as usize + x as usize) * 4;
                let inside = x >= x0 && x < x1 && y >= y1 - 4 && y < y1;
                let want = if inside { SEQ_HOLE } else { [base[i], base[i + 1], base[i + 2], base[i + 3]] };
                assert_eq!([px[i], px[i + 1], px[i + 2], px[i + 3]], want, "({x}, {y})");
            }
        }
    }
}
// ---- STRIADRAGNOTETC (LEDGER SR9190): the transition edge drag's note and the note's tick formatter (named tail block) ----
// SR9170's `Drag::finish_note` said nothing for a transition edge drag (owed NLE-DRAG-NOTES-TRANSITION) and printed its ticks
// bare. It now takes ONE tick formatter (timeline_core holds no face state: the face passes the unit it shows; the kernel
// Player passes [`note_ticks`]; the host face its `tc` unit through [`tc_readout`], plain ticks off: SR9969), and a transition edge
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
        Some(alloc::format!("{}: {} -> {}", self.kind.drag_word(), fmt(x.dur), fmt(to))) // fold: SR9170's word is drag_word on the fold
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
            pct_guide: None, ripple: false, ripple_all: false, roll: false, toggle: false, // fold: fields siblings added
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
// ---- STRIABANDCURSORCOST (LEDGER SR9191): the press rule's pure half (named tail block) ----
// NLE-BAND-CURSOR-COST and NLE-BAND-CURSOR-TRANSITION-PICK: each press fn is split into its pure zone test
// ([`Drag::hit_with`], [`Drag::hit_transition_edge`], in place, reading `&EditorState`) and the begin of the old name here,
// which calls it and then makes the press's ONE write, the selection; so there is still one set of zones, [`Drag::press_at`]
// reads the real state with no timeline clone, and [`Drag::cursor_at`] names a transition widget's middle `pointer`.

impl Drag {
    /// A press at `(x, y)`: the drag [`Drag::hit_with`] names, and on a clip body (a move or a slip) the clip selected (a
    /// clip of the set keeps the set and becomes its primary, `shift` adds the clip, else it alone is selected).
    pub fn begin_with(st: &mut EditorState, l: Layout, x: f64, y: f64, shift: bool, nosnap: bool, slip: bool) -> Option<Drag> {
        let d = Drag::hit_with(st, l, x, y, shift, nosnap, slip)?;
        if matches!(d.kind, DragKind::Move | DragKind::Slip) {
            if d.toggle {} else if shift || st.set.contains(&(d.track, d.idx)) { // STRIAMULTISELECTMORE (SR950) / STRIAMULTISELECTNEXT (SR998): a member's shift-press toggles on release or keeps the primary until the drag commits (the write moved here, NOTES SR9191)
                st.select_add(d.track, d.idx).ok()?;
            } else {
                st.select(d.track, d.idx).ok()?;
            }
        }
        Some(d)
    }
    /// A press at `(x, y)` on the edge zone of a transition's widget: the edge drag [`Drag::hit_transition_edge`] names,
    /// the transition selected; `None` anywhere else (the widget's middle stays the NLE3d click).
    pub fn begin_transition_edge(st: &mut EditorState, l: Layout, x: f64, y: f64, nosnap: bool) -> Option<Drag> {
        let d = Drag::hit_transition_edge(st, l, x, y, nosnap)?;
        st.select_transition(d.track, d.idx).ok()?;
        Some(d)
    }
    /// The pointer cursor keyword at `(x, y)` on the band: the grab [`Drag::press_at`] names; `pointer` on a transition
    /// widget's middle (a press there picks the transition); else `default`.
    pub fn cursor_at(st: &EditorState, l: Layout, x: f64, y: f64) -> &'static str {
        match Drag::press_at(st, l, x, y) {
            Some(d) => d.cursor(),
            None if l.transition_at(&st.timeline, x, y).is_some() => "pointer",
            None => "default",
        }
    }
}

#[cfg(test)]
mod striabandcursorcost_tests {
    use super::*;
    use super::striabandcursors_tests::fixture;

    /// Over the ruler, both rows and the widget, the pure halves name exactly the drag the begins begin, and leave the
    /// state untouched; the begins still select.
    #[test]
    fn striabandcursorcost_hit_is_the_begin_without_the_select() {
        let (st, l) = fixture();
        let before = st.clone();
        let mut y = 60.0;
        while y < 160.0 {
            let mut x = 0.0;
            while x < 320.0 {
                for (shift, slip) in [(false, false), (true, false), (false, true), (true, true)] {
                    let mut s = st.clone();
                    assert_eq!(Drag::hit_with(&st, l, x, y, shift, false, slip), Drag::begin_with(&mut s, l, x, y, shift, false, slip), "({x}, {y}) shift {shift} slip {slip}");
                }
                let mut s = st.clone();
                assert_eq!(Drag::hit_transition_edge(&st, l, x, y, false), Drag::begin_transition_edge(&mut s, l, x, y, false), "edge ({x}, {y})");
                x += 3.0;
            }
            y += 3.0;
        }
        assert_eq!(st, before, "the pure halves touched nothing");
        let mut s = st.clone();
        assert_eq!(Drag::begin_with(&mut s, l, 140.0, 90.0, false, false, false).map(|d| d.kind), Some(DragKind::Move));
        assert_eq!(s.selection, Some((0, 1)), "a body press still selects its clip");
        let mut s = st.clone();
        assert_eq!(Drag::begin_transition_edge(&mut s, l, 110.0, 113.0, false).map(|d| d.kind), Some(DragKind::TransitionOut));
        assert_eq!(s.transition, Some((0, 0)), "an edge press still selects the transition");
    }

    /// The widget's middle answers `pointer`; the other zones keep their grab's keyword.
    #[test]
    fn striabandcursorcost_widget_middle_is_pointer() {
        let (st, l) = fixture();
        assert_eq!(Drag::cursor_at(&st, l, 96.0, 113.0), "pointer", "the widget's middle");
        assert_eq!(Drag::cursor_at(&st, l, 110.0, 113.0), "ew-resize", "its right edge");
        assert_eq!(Drag::cursor_at(&st, l, 140.0, 90.0), "grab", "a body");
        assert_eq!(Drag::cursor_at(&st, l, 10.0, 10.0), "default", "the preview band");
        assert_eq!(st.transition, None, "asking selected nothing");
    }
}
// ---- STRIATARGETPAINT (LEDGER SR9197): the insert target's mark on the band (named tail block) ----
// The insert words' target track (`EditorState.target`, SR985: set by `target` through `EditorState::verb`, stepped by
// both faces' `A`, SR9182) is marked by THE painter: a `TARGET_W` px bar in `TARGET` at the target row's left edge (this
// header cell's left edge inside the column when one shows, else the row's: both start at x 0). No target paints NOTHING. The
// kernel Player's band calls the same `paint_in` on the state its `A` steps, so the bar shows there with no vplay.rs
// edit. NLE-INSERT-TARGET-HEADER-CLICK BUILT by STRIATARGETHEADER SR9215 (file tail; it was owed: the header click `target <label>`; refused on
// this cut because a zone at x 0 would take the leftmost pixels from the clip starting there: the click and this mark
// move to the header column `paint_headers` of exec-rmbp-striatracksthree at the fold).

/// The target mark's ink.
pub const TARGET: [u8; 4] = [0x40, 0xd0, 0xff, 255];
/// The target mark's width (px), from the row's left edge.
pub const TARGET_W: i64 = 3;

/// The target row's bar; nothing when no target is set or the target is not a painted row (past the rows, or above the first shown row `row0`).
fn paint_target(c: &mut Canvas, l: Layout, st: &EditorState) {
    let Some(row) = st.target.filter(|&r| r >= l.row0 && r < l.rows && r < st.timeline.tracks.len()) else { return }; // STRIATRACKTARGETROW0PAINT (SR10155): no bar for a row above the band, the painter's own row guard (file tail)
    let y0 = l.row_y(row);
    c.rect(0, y0, TARGET_W, y0 + l.row_h as i64, TARGET);
}

#[cfg(test)]
mod striatargetpaint_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// V1 (NLEFXA 0..20 at 0), V2 (NLEFXA 20..30 at 4), A1 (NLEFXA 0..20 at 0), playhead 10 (the playhead line off x 0..3).
    fn striatargetpaint_state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 20, 30, 4)];
        tl.tracks[2].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.seek(10);
        st
    }

    fn px_at(px: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    /// Target off paints byte-identically to a state that never had one (`target` then `target off` included).
    #[test]
    fn striatargetpaint_off_paints_nothing() {
        let st = striatargetpaint_state();
        let l = Layout::of_role(Role::Tracks, 320, 136, &st);
        let base = paint_in(&st, l, Order::Rgba, None, None, None);
        let mut off = st.clone();
        assert_eq!(off.verb("target V2"), Some(Ok(())));
        assert_eq!(off.verb("target off"), Some(Ok(())));
        assert_eq!(off.target, None);
        assert_eq!(paint_in(&off, l, Order::Rgba, None, None, None), base, "no target: not one byte moves");
        assert_eq!(paint(&off, 320, 200, Order::Bgra, None, None), paint(&st, 320, 200, Order::Bgra, None, None));
    }

    /// Each target row paints the bar over x 0..TARGET_W of its whole row and nothing else: every other pixel is the
    /// no-target picture's.
    #[test]
    fn striatargetpaint_each_target_row_paints_the_bar() {
        let st = striatargetpaint_state();
        let l = Layout::of_role(Role::Tracks, 320, 136, &st);
        let base = paint_in(&st, l, Order::Rgba, None, None, None);
        for row in 0..3usize {
            let mut t = st.clone();
            t.set_target(Some(row)).unwrap();
            let px = paint_in(&t, l, Order::Rgba, None, None, None);
            let (y0, y1) = (l.row_y(row), l.row_y(row) + ROW_H as i64);
            for y in 0..l.h as i64 {
                for x in 0..l.w as i64 {
                    let want = if x < TARGET_W && y >= y0 && y < y1 { TARGET } else { px_at(&base, l.w, x, y) };
                    assert_eq!(px_at(&px, l.w, x, y), want, "row {row} at ({x}, {y})");
                }
            }
        }
    }

    /// The Player's sequence: its `A` is the bare `target` word on the same state, then its band paints through the same
    /// `paint_in` (`Role::Tracks`): the bar steps V1 -> V2 -> A1 -> gone.
    #[test]
    fn striatargetpaint_player_a_then_paint_shows_the_bar() {
        let mut st = striatargetpaint_state();
        let base = paint_in(&st, Layout::of_role(Role::Tracks, 320, 136, &st), Order::Rgba, None, None, None);
        for want in [Some(0usize), Some(1), Some(2), None] {
            assert_eq!(st.verb("target"), Some(Ok(())));
            assert_eq!(st.target, want);
            let l = Layout::of_role(Role::Tracks, 320, 136, &st);
            let px = paint_in(&st, l, Order::Rgba, None, None, None);
            match want {
                Some(row) => {
                    let mid = l.row_y(row) + ROW_H as i64 / 2;
                    assert_eq!(px_at(&px, l.w, 1, mid), TARGET, "the bar on row {row}");
                    for other in (0..3).filter(|&r| r != row) {
                        assert_ne!(px_at(&px, l.w, 1, l.row_y(other) + ROW_H as i64 / 2), TARGET, "no bar on row {other}");
                    }
                }
                None => assert_eq!(px, base, "stepped to off: the no-target picture"),
            }
        }
        assert_eq!(st.undo_depth(), 0, "the target is session state");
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
        bin_header_hint(c, w, bv, text, lx, &s); // STRIABINHEADERHINT (SR9947): the click's affordance, right-aligned (file tail)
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

// ---- STRIASEQHOLESALL (LEDGER SR9194): a marked tick's kind (named tail block) ----
// Each mark [`paint_tick_marks`] is handed carries its [`TickMark`]: the bar is [`SEQ_HOLE`] for a missing file, [`SEQ_SKIP`]
// for a file a hold skipped as unreadable; a tick the hold serves from a file ABOVE its number (a head hole) gets a 2 px
// [`SEQ_FORWARD`] cap over its bar. The default kind (missing, served from below) paints SR9178's bar alone. No marks: no paint.

/// STRIASEQHOLESALL (LEDGER SR9194): a marked tick's kind. Default: its own file is missing and the hold serves it from below.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TickMark {
    /// The tick's own file exists but a hold skipped it as unreadable.
    pub skipped: bool,
    /// The hold serves the tick from a file above its own number.
    pub forward: bool,
    /// STRIASEQHOLESUPFAIL (LEDGER SR9858): the hold finds no usable file in the whole reel for the tick (the render refuses it).
    pub unserved: bool,
}

/// STRIASEQHOLESALL (LEDGER SR9194): the bar colour of a tick whose own file was skipped as unreadable.
pub const SEQ_SKIP: [u8; 4] = [0xd0, 0x30, 0xd0, 255];
/// STRIASEQHOLESALL (LEDGER SR9194): the cap colour over the bar of a tick served from a file above its number.
pub const SEQ_FORWARD: [u8; 4] = [0x30, 0xc0, 0xff, 255];

/// STRIASEQHOLESALL: one mark's paint: the 4 px bar `y1-4..y1` inked by kind, and for a forward tick the 2 px cap `y1-6..y1-4`.
fn tick_mark_rects(c: &mut Canvas, x: i64, y1: i64, wide: i64, k: TickMark) {
    c.rect(x, y1 - 4, x + wide, y1, if k.skipped { SEQ_SKIP } else { SEQ_HOLE });
    if k.forward || k.unserved { // STRIASEQHOLESUPFAIL (SR9858): an unserved tick's cap too (file tail)
        c.rect(x, y1 - 6, x + wide, y1 - 4, if k.unserved { SEQ_UNSERVED } else { SEQ_FORWARD }); // STRIASEQHOLESUPFAIL (SR9858): the cap inked by kind (file tail)
    }
}

#[cfg(test)]
mod tick_kind_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// STRIASEQHOLESALL (SR9194) M3: a skipped mark paints SEQ_SKIP in the bar; a forward missing mark paints SEQ_HOLE in the
    /// bar and SEQ_FORWARD in the 2 px cap over it; no pixel outside changes; empty marks are the identity.
    #[test]
    fn striaseqholesall_tick_mark_inks() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let base = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(paint_tick_marks(base.clone(), l, Order::Rgba, &[]), base, "no marks: unchanged");
        let (x0, x1) = (l.x_of(3), l.x_of(3) + (l.zoom as i64).max(1));
        let y1 = l.row_y(0) + ROW_H as i64 - 2;
        let cases = [(TickMark { skipped: true, forward: false, unserved: false }, SEQ_SKIP, false), (TickMark { skipped: false, forward: true, unserved: false }, SEQ_HOLE, true)];
        for (k, bar, cap) in cases {
            let px = paint_tick_marks(base.clone(), l, Order::Rgba, &[(0, 3, k)]);
            for y in 0..l.h as i64 {
                for x in 0..l.w as i64 {
                    let i = (y as usize * l.w as usize + x as usize) * 4;
                    let col = x >= x0 && x < x1;
                    let want = if col && y >= y1 - 4 && y < y1 {
                        bar
                    } else if cap && col && y >= y1 - 6 && y < y1 - 4 {
                        SEQ_FORWARD
                    } else {
                        [base[i], base[i + 1], base[i + 2], base[i + 3]]
                    };
                    assert_eq!([px[i], px[i + 1], px[i + 2], px[i + 3]], want, "{k:?} ({x}, {y})");
                }
            }
        }
    }
}

// ---- STRIACLIPDISABLE (LEDGER SR9199): an off clip's body dimmed (named tail block) ----
// An off clip paints its body at [`OFF_SHADE`] percent over the row colour through SR898's `opacity_colour`; a clip that
// is on paints exactly as before, so every golden stays byte-identical. Both faces paint through `paint_in`.

/// STRIACLIPDISABLE: the shade (percent) an off clip's body keeps of its colour.
pub const OFF_SHADE: u8 = 35;

/// STRIACLIPDISABLE: `c` dimmed toward `row` when `off`; `c` itself otherwise.
pub fn off_colour(c: [u8; 4], row: [u8; 4], off: bool) -> [u8; 4] {
    if off { opacity_colour(c, row, OFF_SHADE) } else { c }
}
// ---- STRIATRACKLOCK (LEDGER SR9200): the padlock mark on a locked row (named tail block) ----
// Every locked row from the first shown row (`row0`) shows a small grey box at its RIGHT edge (the left edge is the mute / solo badges'; there is no header
// column) with a 7x7 padlock in FIELD. No track locked: nothing is touched (every golden unchanged).

/// The lock mark's colour (grey).
pub const LOCK: [u8; 4] = [0xb0, 0xb0, 0xb8, 255];
/// The lock mark's side (px).
pub const LOCK_BOX: i64 = 11;
/// The padlock, 7x7 (bit 6 the leftmost column): the shackle, then the body with its keyhole.
const LOCK_GLYPH: [u8; 7] = [0x1c, 0x22, 0x22, 0x7f, 0x77, 0x77, 0x7f];

fn paint_track_locks(c: &mut Canvas, l: Layout, tl: &Timeline) {
    if !tl.tracks.iter().any(|t| t.locked) {
        return;
    }
    let x = l.w as i64 - LOCK_BOX - 2;
    for (row, _) in tl.tracks.iter().enumerate().take(l.rows).skip(l.row0).filter(|(_, t)| t.locked) { // STRIATRACKLOCKROW0PAINT (SR10156): no padlock for a row above the band, as the painter's rows (file tail)
        let y = l.row_y(row) + 2;
        c.rect(x, y, x + LOCK_BOX, y + LOCK_BOX, LOCK);
        for (dy, bits) in LOCK_GLYPH.iter().enumerate() {
            for dx in 0..7i64 {
                if bits & (0x40 >> dx) != 0 {
                    let (px, py) = (x + 2 + dx, y + 2 + dy as i64);
                    c.rect(px, py, px + 1, py + 1, FIELD);
                }
            }
        }
    }
}

#[cfg(test)]
mod striatracklock_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// M3: A1 of two audio rows locked: LOCK pixels in its row's right-edge box only; unlocked, the paint is byte-equal
    /// to the plain paint.
    #[test]
    fn striatracklock_lock_mark_paint() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for _ in 0..2 {
            let t = tl.add_track(Kind::Audio);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        let st0 = EditorState::new(tl);
        let l = Layout::of(320, 120, &st0);
        let px0 = paint_in(&st0, l, Order::Rgba, None, None, None);
        let mut st = st0.clone();
        st.timeline = st.timeline.set_track_lock(0, true).unwrap();
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        let at = |p: &[u8], x: i64, y: i64| -> [u8; 4] {
            let i = (y as usize * 320 + x as usize) * 4;
            [p[i], p[i + 1], p[i + 2], p[i + 3]]
        };
        let grey = |row: usize| (320 - LOCK_BOX - 2..320).flat_map(|x| (0..ROW_H as i64).map(move |y| (x, y))).filter(|&(x, y)| at(&px, x, l.row_y(row) + y) == LOCK).count();
        assert!(grey(0) > 0, "the padlock on the locked row");
        assert_eq!(grey(1), 0, "none on the unlocked row");
        st.timeline = st.timeline.set_track_lock(0, false).unwrap();
        assert!(paint_in(&st, l, Order::Rgba, None, None, None) == px0, "unlocked: byte-equal");
    }
}
// ---- STRIACLIPLABEL (LEDGER SR9203): the label stripe on a labelled clip body (named tail block) ----
// A clip with a label paints a 3 px stripe of its colour along the top of its body (`y0 + 2 .. y0 + 5`, inside the
// body's 1 px side insets), over the body and under the reel text; an unlabelled clip paints NOTHING here, so every
// golden stays byte-identical. The pixels ARE SR984's `MARKER_RGBA` ([0] its `MARKER` orange), one table with the
// marker colours (NLE-CLIP-LABEL-PALETTE, SR9890). Both faces paint it through `paint_in`.

/// STRIACLIPLABEL: the label colours' pixels, in `crate::CLIP_LABELS` order (label n is `CLIP_LABEL_RGBA[n - 1]`), the [`MARKER_RGBA`] table.
pub const CLIP_LABEL_RGBA: [[u8; 4]; 8] = MARKER_RGBA;

/// STRIACLIPLABEL: the stripe's height (px) from the body's top.
pub const LABEL_STRIPE_H: i64 = 3;

/// STRIACLIPLABEL: `clip`'s label stripe on the body `x0..x1` of the row at `y0`; nothing for an unlabelled clip.
fn paint_label(c: &mut Canvas, clip: &crate::Clip, x0: i64, x1: i64, y0: i64) {
    let Some(&ink) = usize::from(clip.label).checked_sub(1).and_then(|i| CLIP_LABEL_RGBA.get(i)) else { return };
    c.rect(x0 + 1, y0 + 2, x1 - 1, y0 + 2 + LABEL_STRIPE_H, ink);
}
// ---- STRIAOPACITYEASEFACE (LEDGER SR9212): the clip label names a leave that is not linear (named tail block) ----
// After [`opacity_label`], a clip whose opacity segment under the playhead leaves hold / in / out / inout
// ([`crate::OpacityKeys::leave_at`]) is labelled `<label> <leave>` (`A 40% hold`); a linear one (every clip's default)
// keeps its label, so every labelled golden records the same strings. Both faces label through `paint_in`.

/// STRIAOPACITYEASEFACE: `label` with ` <leave>` appended when `leave` is not linear ([`crate::leave_name`]).
pub fn leave_label(label: alloc::string::String, leave: Option<crate::Ease>) -> alloc::string::String {
    if leave == Some(crate::Ease::Linear) {
        return label;
    }
    alloc::format!("{label} {}", crate::leave_name(leave))
}
// ---- STRIATARGETHEADER (LEDGER SR9215): the target mark inside the header column (named tail block) ----
// No new painter: `paint_target` (SR9197) runs AFTER `paint_headers` (SR9038) on `paint_in`'s one line, so with the column
// shown its `TARGET_W` bar is the target header's left edge (x 0..3, left of the channel word at x 4, inside `HEADER_W`);
// with no column (headers off, the kernel Player band: `of_role` never sets `left`) it stays the row's left edge.

#[cfg(test)]
mod striatargetheader_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// V1, V2, A1 with clips, playhead 10.
    fn striatargetheader_state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 20, 30, 4)];
        tl.tracks[2].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.seek(10);
        st
    }

    fn striatargetheader_px(px: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    /// With the column shown, each target row's header carries the bar over x 0..TARGET_W (inside the column, painted
    /// over its fill) and every other pixel is the no-target picture's; no target paints byte-identically.
    #[test]
    fn striatargetheader_mark_sits_in_the_header_column() {
        let st = striatargetheader_state();
        let l = Layout::of_role(Role::Tracks, 320, 136, &st).with_headers(true, &st);
        assert_eq!(l.left, HEADER_W);
        assert!(TARGET_W < l.left as i64, "the bar is inside the column");
        let base = paint_in(&st, l, Order::Rgba, None, None, None);
        let mut off = st.clone();
        assert_eq!(off.verb("target V2"), Some(Ok(())));
        assert_eq!(off.verb("target off"), Some(Ok(())));
        assert_eq!(paint_in(&off, l, Order::Rgba, None, None, None), base, "no target: not one byte moves");
        for row in 0..3usize {
            let mut t = st.clone();
            t.set_target(Some(row)).unwrap();
            let px = paint_in(&t, l, Order::Rgba, None, None, None);
            let (y0, y1) = (l.row_y(row), l.row_y(row) + ROW_H as i64);
            for y in 0..l.h as i64 {
                for x in 0..l.w as i64 {
                    let want = if x < TARGET_W && y >= y0 && y < y1 { TARGET } else { striatargetheader_px(&base, l.w, x, y) };
                    assert_eq!(striatargetheader_px(&px, l.w, x, y), want, "row {row} at ({x}, {y})");
                }
            }
            assert_eq!(striatargetheader_px(&px, l.w, TARGET_W, y0 + 1), RULER, "the header's fill right of the bar");
        }
    }

    /// The Player's layout (`of_role`, no column) keeps the bar at the row's left edge: the same painter on both faces.
    #[test]
    fn striatargetheader_no_column_keeps_the_row_bar() {
        let mut st = striatargetheader_state();
        assert_eq!(st.verb("target A1"), Some(Ok(())));
        let l = Layout::of_role(Role::Tracks, 320, 136, &st);
        assert_eq!(l.left, 0);
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(striatargetheader_px(&px, l.w, 1, l.row_y(2) + ROW_H as i64 / 2), TARGET);
    }
}
// ---- STRIACLIPOFFMORE (LEDGER SR9219): an off clip's label says off (named tail block) ----
// An off clip is labelled `<label> off` (after SR958's percent token); a clip that is on keeps its label, so every
// labelled golden records the same strings. Both faces label through `paint_in`'s `Text` hook.

/// STRIACLIPOFFMORE: `label` with ` off` appended when `off`; `label` itself otherwise.
pub fn off_label(label: alloc::string::String, off: bool) -> alloc::string::String {
    if off { alloc::format!("{label} off") } else { label }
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
// ---- STRIACLIPNAMESET (LEDGER SR9251): a named clip's label fitted to its body (named tail block) ----
// A named clip's label wider than its body ends in [`ELLIPSIS`] instead of being cut mid-glyph, measured through the
// hook's [`Text::width`]. An unnamed clip, and every hook that answers no width (the kernel's, the recorders), paints
// exactly as before (NLE-CLIP-LABEL-ELIDE, NLE-CLIP-NAME-ELIDE-KERNEL owed).

/// STRIACLIPNAMESET: the end of a label that does not fit.
pub const ELLIPSIS: char = '\u{2026}';

/// STRIACLIPNAMESET: `s` when `width(s)` is at most `w`, else its longest head (trailing space trimmed) that fits with
/// [`ELLIPSIS`] after it (the ellipsis alone when nothing does).
pub fn elide(s: &str, w: f32, width: impl Fn(&str) -> f32) -> alloc::string::String {
    if width(s) <= w {
        return alloc::string::String::from(s);
    }
    let mut head: Vec<char> = s.chars().collect();
    loop {
        let t = alloc::format!("{}{ELLIPSIS}", head.iter().collect::<alloc::string::String>().trim_end());
        if head.is_empty() || width(&t) <= w {
            return t;
        }
        head.pop();
    }
}

/// STRIACLIPNAMESET: the label `s` fitted to `w` px when the hook measures. STRIALABELELIDE (SR9271): every clip label,
/// named or not; `head` (the shown reel text) is a prefix of `s` and the space-free tokens after it (size policy,
/// percent) are kept whole, dropped last-first only when the elided head would keep no char before the ellipsis.
fn fit_name(t: &dyn Text, head: &str, s: alloc::string::String, w: f32) -> alloc::string::String {
    match t.width(&s) {
        Some(sw) if sw > w => {}
        _ => return s,
    }
    let tokens: Vec<&str> = s.get(head.len()..).unwrap_or("").split_whitespace().collect();
    for k in (1..=tokens.len()).rev() {
        let tail: alloc::string::String = tokens[..k].iter().map(|tok| alloc::format!(" {tok}")).collect();
        if let Some(h) = head_keeps(t, head, w - t.width(&tail).unwrap_or(0.0)) {
            return alloc::format!("{h}{tail}");
        }
    }
    elide(head, w, |x| t.width(x).unwrap_or(0.0))
}

// ---- STRIALABELELIDE (LEDGER SR9271): every clip label fitted, tokens kept whole (named tail block) ----
// [`fit_name`] keeps a label's tokens only while the reel text before them still shows at least one char; the kernel
// Player's hook answers the width too (vplay.rs `ViewLabels::width`), so both faces elide through this one road.

/// STRIALABELELIDE: `head` elided to `w` px when it keeps the whole head or at least one char before [`ELLIPSIS`].
fn head_keeps(t: &dyn Text, head: &str, w: f32) -> Option<alloc::string::String> {
    let h = elide(head, w, |x| t.width(x).unwrap_or(0.0));
    let kept = h.strip_suffix(ELLIPSIS).map_or(true, |b| !b.is_empty() || head.is_empty());
    (kept && t.width(&h).unwrap_or(0.0) <= w).then_some(h)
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
        assert_eq!(paint_in(&st, l, Order::Rgba, None, None, None), paint_in(&st, m, Order::Rgba, None, None, None));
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
// ---- STRIATHROUGHMARK (LEDGER SR9299): the through edit's mark on its cut (named tail block) ----
// With [`Layout::through_marks`] on, every cut where the parent's [`Timeline::through`] holds (what a bare `heal` would join)
// gets a 2 px wide dashed tick in [`HANDLE`] at the row's top: three 2 px dashes with 2 px gaps from `y0 + 2`, in the 2 px
// row-coloured column `x_of(cut) - 1 .. x_of(cut) + 1` the two clip bodies leave between them (touching neither). It is
// painted before the selection, so a selected clip's frame and handles stay on top. Off (the [`Layout::of`] default, the
// kernel Player's layout) it paints NOTHING, so every golden stays byte-identical. Owed: NLE-CLIP-THROUGH-MARK-KERNEL.

impl Layout {
    /// STRIATHROUGHMARK (SR9299): this layout with the through edits' marks painted when `on` (the face's `through-marks`
    /// word); nothing else moves, so hits are unchanged.
    pub fn with_through_marks(mut self, on: bool) -> Layout {
        self.through_marks = on;
        self
    }
}

/// STRIATHROUGHMARK (SR9299): the dashes' rows below the row's top: `(from, to)` offsets.
const THROUGH_DASHES: [(i64, i64); 3] = [(2, 4), (6, 8), (10, 12)];

/// STRIATHROUGHMARK (SR9299): the dashed tick on every through edit's cut; nothing when `l.through_marks` is off.
fn paint_through_marks(c: &mut Canvas, l: Layout, tl: &Timeline) {
    if !l.through_marks {
        return;
    }
    for (row, track) in tl.tracks.iter().enumerate() {
        let y0 = l.row_y(row);
        for (i, clip) in track.clips.iter().enumerate() {
            if !tl.through(row, i) {
                continue;
            }
            let x = l.x_of(clip.end());
            for (a, b) in THROUGH_DASHES {
                c.rect(x - 1, y0 + a, x + 1, y0 + b, HANDLE);
            }
        }
    }
}

#[cfg(test)]
mod striathroughmark_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// V1: one clip split at 20 (a through edit); A1: two sources butted at 20 (not one).
    fn cut_pair() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("THRA", 40);
        let b = tl.add_source("THRB", 40);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
        tl.split(0, 20).expect("split V1 at 20")
    }

    fn px(buf: &[u8], l: Layout, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * l.w as usize + x as usize) * 4;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    /// STRIATHROUGHMARK M3: off is today's paint byte for byte; on adds the three amber dashes on the V1 through edit only,
    /// and changes no pixel outside them; a healed timeline (no through edit) paints the same on and off.
    #[test]
    fn striathroughmark_paint_on_off() {
        let tl = cut_pair();
        assert!(tl.through(0, 0) && !tl.through(1, 0));
        let st = EditorState::new(tl.clone());
        let l = Layout::of(320, 160, &st);
        assert!(!l.through_marks);
        assert_eq!(l.with_through_marks(false), l);
        let off = paint_in(&st, l.with_through_marks(false), Order::Rgba, None, None, None);
        assert_eq!(off, paint_in(&st, l, Order::Rgba, None, None, None), "off: today's bytes");
        let on = paint_in(&st, l.with_through_marks(true), Order::Rgba, None, None, None);
        assert_ne!(on, off);
        let (x, y0, ya) = (l.x_of(20), l.row_y(0), l.row_y(1));
        assert_eq!(px(&on, l, x, y0 + 2), HANDLE);
        assert_eq!(px(&on, l, x - 1, y0 + 3), HANDLE);
        assert_eq!(px(&on, l, x, y0 + 4), ROW[0], "the gap between dashes");
        for y in ya..ya + ROW_H as i64 {
            for xx in [x - 1, x] {
                assert_ne!(px(&on, l, xx, y), HANDLE, "A1's cut joins two sources: no mark");
            }
        }
        let in_dash = |xx: i64, y: i64| (xx == x - 1 || xx == x) && THROUGH_DASHES.iter().any(|&(a, b)| y >= y0 + a && y < y0 + b);
        for y in 0..l.h as i64 {
            for xx in 0..l.w as i64 {
                if !in_dash(xx, y) {
                    assert_eq!(px(&on, l, xx, y), px(&off, l, xx, y), "({xx}, {y}) outside the dashes");
                }
            }
        }
        let healed = EditorState::new(tl.heal(0, 0).expect("heal V1"));
        let hl = Layout::of(320, 160, &healed);
        assert_eq!(paint_in(&healed, hl.with_through_marks(true), Order::Rgba, None, None, None), paint_in(&healed, hl, Order::Rgba, None, None, None));
        std::println!("striathroughmark: dashes at x {} rows {:?} on V1; A1 unmarked", x - 1, THROUGH_DASHES);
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
        if foot > self.row_y(row) + self.row_h as i64 - 2 {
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
        paint_in(st, l, Order::Rgba, Some(&mut rec), None, None);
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
        fn width(&self, s: &str) -> Option<f32> {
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
        paint_in(st, l, Order::Rgba, Some(&mut rec), None, None);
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
        }
        // Both A labels are painted; at 100 px a char V1's A (a 74 px run) is elided to the ellipsis by SR9271's
        // `fit_name`, V2's A (155 px) shows whole.
        assert_eq!(labels(&st, s, None).iter().filter(|(t, ..)| t == "A").count(), 2);
        let mut rec = Rec(Vec::new(), Some(100.0));
        paint_in(&st, s, Order::Rgba, Some(&mut rec), None, None);
        let v1a: Vec<_> = rec.0.iter().filter(|(_, _, _, clip)| *clip == (1, 79)).map(|(t, ..)| t.as_str()).collect();
        let ell = alloc::string::String::from(ELLIPSIS);
        assert_eq!(v1a, [ell.as_str()]);
        assert_eq!(rec.0.iter().filter(|(t, ..)| t == "A").count(), 1);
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
        let fit = ((self.h - self.tracks_y) / self.row_h.max(1)).max(1) as usize;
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
                assert_eq!(paint_in(&st, l.with_row0(9), Order::Rgba, None, None, None), paint_in(&st, l, Order::Rgba, None, None, None));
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
        let (a, b) = (paint_in(&st, l, Order::Rgba, None, None, None), paint_in(&st, s, Order::Rgba, None, None, None));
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
        let max = self.row0_max();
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

// ---- STRIASCROLLFOLLOWHIT (LEDGER SR9429): the one on-canvas hit test (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW-TRANSITION-HIT. `Layout::hit`'s first guard (a point off the canvas or above the ruler is
// nothing) is the visible test; it is ONE private fn read by the clip hit, `transition_at` and `Drag::begin_with`'s trim
// handle, so a widget or a handle on a row below the band is not hit by a pointer past the canvas, and a row the band shows
// in part is hit on its drawn part (as its clip is). With every row fitting no point a face sends is off it: identity.

impl Layout {
    /// STRIASCROLLFOLLOWHIT: `(x, y)` is on the canvas and not above the ruler (the clip hit's own guard).
    fn on_canvas(&self, x: f64, y: f64) -> bool {
        !(x < 0.0 || y < 0.0 || x >= self.w as f64 || y >= self.h as f64 || y < self.ruler_y as f64)
    }
}

#[cfg(test)]
mod striascrollfollowhit_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline, TransitionKind};

    /// Two video tracks, a 4-tick dissolve on row 1's cut at 10.
    fn two_tracks() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(crate::Kind::Video);
        tl.add_track(crate::Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
        let tl = tl.add_transition(1, 10, TransitionKind::Dissolve, 4).unwrap();
        EditorState::new(tl)
    }

    fn centre(l: &Layout, st: &EditorState, row: usize) -> (f64, f64) {
        let (x0, y0, x1, y1) = l.transition_rect(row, &st.timeline.tracks[row].transitions[0]);
        ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
    }

    /// Tracks 320x84 at 64 px shows one row: row 1's widget (past the canvas) is not hit; scrolled to row 1 it is.
    #[test]
    fn striascrollfollowhit_widget_past_band_is_refused() {
        let st = two_tracks();
        let l = Layout::of_role(Role::Tracks, 320, 84, &st).with_rows(Role::Tracks, 64);
        assert_eq!(l.row0_max(), 1);
        let (x, y) = centre(&l, &st, 1);
        assert!(y >= l.h as f64);
        assert_eq!(l.transition_at(&st.timeline, x, y), None);
        let s = l.with_row0(1);
        let (x, y) = centre(&s, &st, 1);
        assert_eq!(s.transition_at(&st.timeline, x, y), Some((1, 0)));
        std::println!("striascrollfollowhit: row 1's widget refused at row0 0, hit at row0 1");
    }

    /// Tracks 320x138 at 64 px: row 1 is shown in part and its widget (132..142) is hit on its drawn part only.
    #[test]
    fn striascrollfollowhit_drawn_part_is_hit() {
        let st = two_tracks();
        let l = Layout::of_role(Role::Tracks, 320, 138, &st).with_rows(Role::Tracks, 64);
        assert_eq!(l.row0_max(), 1);
        let (x0, y0, x1, y1) = l.transition_rect(1, &st.timeline.tracks[1].transitions[0]);
        assert_eq!((y0, y1), (132, 142));
        let x = (x0 + x1) as f64 / 2.0;
        assert_eq!(l.transition_at(&st.timeline, x, 135.0), Some((1, 0)));
        assert_eq!(l.transition_at(&st.timeline, x, 138.0), None);
        assert_eq!(l.hit(&st.timeline, x, 138.0), Hit::None);
    }

    /// With every row fitting the widget and the clips are hit as before.
    #[test]
    fn striascrollfollowhit_fitting_rows_identity() {
        let st = two_tracks();
        let l = Layout::of_role(Role::Tracks, 320, 160, &st);
        assert_eq!(l.row0_max(), 0);
        let (x, y) = centre(&l, &st, 1);
        assert_eq!(l.transition_at(&st.timeline, x, y), Some((1, 0)));
        let (px, py) = l.point(0, 4);
        assert_eq!(l.hit(&st.timeline, px, py), Hit::Clip(0, 0, 4));
    }

    /// A primary clip on row 1 below the band: a press at its trim handle past the canvas begins no trim (no drag at all).
    #[test]
    fn striascrollfollowhit_handle_past_band_is_refused() {
        let mut st = two_tracks();
        st.select(1, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 84, &st).with_rows(Role::Tracks, 64);
        let (x, y) = (l.x_of(0) as f64 + 1.0, l.row_y(1) as f64 + 10.0);
        assert!(y >= l.h as f64);
        assert!(Drag::begin(&mut st, l, x, y).is_none());
        let s = l.with_row0(1);
        let (x, y) = (s.x_of(0) as f64 + 1.0, s.row_y(1) as f64 + 10.0);
        assert_eq!(Drag::begin(&mut st, s, x, y).map(|d| d.kind), Some(DragKind::TrimIn));
    }
}
// ---- STRIASHIFTCLICKSNAPMOVE (LEDGER SR9962): a still press on a clip body is never snapped into a move (named tail block) ----
// At zoom 4 or below a clip edge one tick from a snap target (the playhead, another clip's edge, tick 0, a mark) lies
// within `SNAP_PX`, so `Drag::update` at the release point snapped a still press's delta off 0 and the click committed a
// move: a Shift-click never removed its point or toggled its set, a plain click moved the clip. `snap_delta`'s Move arm
// now skips the snap while the pointer is on its press tick (one line in place); the row follow in `update` is unchanged.

#[cfg(test)]
mod striashiftclicksnapmove_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, OpacityKeys, Timeline};

    /// V1: A 0..5 at 2 (2..7), B 0..10 at 11 (11..21); zoom 4 (4 px a tick); the tracks band of a 320x56 canvas.
    fn st(playhead: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 5, 2), Clip::new(a, 0, 10, 11)];
        let mut s = EditorState::new(tl);
        s.zoom = 4;
        s.seek(playhead);
        s
    }

    /// M3: a Shift press on B (A selected) released at the press point, B's in edge 4 px off the playhead at 12: delta 0,
    /// no guide, not moved, the set {A, B}; a plain press on A, its out edge 4 px off the playhead at 8: the same; a plain
    /// press on B dragged 4 px (raw 1 tick) with the playhead at 13 still snaps (delta 2, the guide at 13).
    #[test]
    fn striashiftclicksnapmove_still_press_keeps_delta_zero() {
        let mut s = st(12);
        s.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        assert_eq!((l.zoom, l.t0), (4, 0));
        let y = l.row_y(0) as f64 + ROW_H as f64 / 2.0;
        let xb = l.x_of(15) as f64 + 1.0;
        let mut d = Drag::begin_with(&mut s, l, xb, y, true, false, false).unwrap();
        assert_eq!((d.kind, d.track, d.idx, d.additive), (DragKind::Move, 0, 1, true));
        d.update(&s, xb, y);
        assert_eq!((d.delta, d.guide, d.moved()), (0, None, false), "Shift still press");
        assert_eq!(s.set, alloc::vec![(0, 0), (0, 1)]);
        let mut s = st(8);
        let xa = l.x_of(4) as f64 + 1.0;
        let mut d = Drag::begin_with(&mut s, l, xa, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.idx), (DragKind::Move, 0));
        d.update(&s, xa, y);
        assert_eq!((d.delta, d.guide, d.moved()), (0, None, false), "plain still press");
        let mut s = st(13);
        let mut d = Drag::begin_with(&mut s, l, xb, y, false, false, false).unwrap();
        d.update(&s, xb + 4.0, y);
        assert_eq!(l.tick_at(xb + 4.0) - d.origin_tick, 1, "the raw delta");
        assert_eq!((d.delta, d.guide), (2, Some(13)), "a crossed tick snaps");
        assert_eq!(d.finish(&mut s), Ok(()));
        assert_eq!(s.timeline.tracks[0].clips[1].at, 13);
        std::println!("striashiftclicksnapmove: still Shift / plain press delta 0; +1 tick snaps to the playhead 13");
    }

    /// M3: video A 0..20 at 2 keyed (4, 20 %) (16, 80 %), B 0..10 at 30 selected, zoom 4, playhead 23 (A's out edge 22 is
    /// 4 px off): a Shift press on A's point 4 (tick 6) released at the press point is not moved and is its removal.
    #[test]
    fn striashiftclicksnapmove_removal_at_zoom_four() {
        let k = OpacityKeys::NONE.with(4, 20).unwrap().with(16, 80).unwrap();
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 2).with_opacity_keys(k), Clip::new(a, 0, 10, 30)];
        let mut s = EditorState::new(tl);
        s.zoom = 4;
        s.seek(23);
        s.select(0, 1).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        let (x, y) = (l.x_of(6) as f64 + 0.5, key_y(y0, y1, 20) as f64 + 0.5);
        let mut d = Drag::begin_with(&mut s, l, x, y, true, false, false).unwrap();
        d.update(&s, x, y);
        assert_eq!((d.delta, d.moved()), (0, false));
        assert_eq!((s.selection, s.set.clone()), (Some((0, 0)), alloc::vec![(0, 0), (0, 1)]));
        let (keys, t) = d.opacity_key_removal(&s).unwrap();
        assert_eq!((keys.iter().collect::<alloc::vec::Vec<_>>(), t), (alloc::vec![(16, 80)], 4));
    }
}

// ---- STRIASTILLCLICKSNAPTRIM (LEDGER SR9999): a still press on the selected clip's trim handle is never snapped into a trim (named tail block) ----
// At zoom 4 or below a trimmed edge one tick from a snap target lies within `SNAP_PX`, so `Drag::update` at the release
// point snapped a still handle press's delta off 0 and the click committed a one-tick trim, ripple, roll or slide.
// `snap_delta` now returns at its head for those kinds while the pointer is on its press tick (one new line; at the head
// because the ripple returns before the trim arm). The parent's Move guard (SR9962) is the other line of the same rule.

#[cfg(test)]
mod striastillclicksnaptrim_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// V1: A 0..10 at 2 (2..12), B 0..10 at 13 (13..23); zoom 4 (4 px a tick); clip `sel` selected.
    fn st(sel: usize, playhead: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 2), Clip::new(a, 0, 10, 13)];
        let mut s = EditorState::new(tl);
        s.zoom = 4;
        s.seek(playhead);
        s.select(0, sel).unwrap();
        s
    }

    /// M3 (hand-worked numbers): each press is updated at its own point. A's out handle (playhead 23; B's in 13 is 4 px
    /// off A's out 12): delta 0, no guide, not moved; B's in handle (A's out 12 is 4 px off B's in 13): the same; Shift on
    /// A's out handle (a ripple; B rides, the playhead 13 is 4 px off): the same; Ctrl on A's out handle (a slide; B's in
    /// 13 is 4 px off A's out, tick 0 is 8 px off A's in): the same.
    #[test]
    fn striastillclicksnaptrim_still_handle_keeps_delta_zero() {
        let mut s = st(0, 23);
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        assert_eq!((l.zoom, l.t0), (4, 0));
        let y = l.row_y(0) as f64 + ROW_H as f64 / 2.0;
        let xo = l.x_of(12) as f64 - 1.0;
        let mut d = Drag::begin_with(&mut s, l, xo, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.idx, d.origin_tick), (DragKind::TrimOut, 0, 11));
        d.update(&s, xo, y);
        assert_eq!((d.delta, d.guide, d.moved()), (0, None, false), "still trim out");
        let mut s = st(1, 23);
        let xi = l.x_of(13) as f64 + 1.0;
        let mut d = Drag::begin_with(&mut s, l, xi, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.idx, d.origin_tick), (DragKind::TrimIn, 1, 13));
        d.update(&s, xi, y);
        assert_eq!((d.delta, d.guide, d.moved()), (0, None, false), "still trim in");
        let mut s = st(0, 13);
        let mut d = Drag::begin_with(&mut s, l, xo, y, true, false, false).unwrap();
        assert_eq!((d.kind, d.ripple), (DragKind::TrimOut, true));
        d.update(&s, xo, y);
        assert_eq!((d.ripple, d.delta, d.guide, d.moved()), (true, 0, None, false), "still ripple");
        let mut s = st(0, 23);
        let mut d = Drag::begin_with(&mut s, l, xo, y, false, false, true).unwrap();
        assert_eq!(d.kind, DragKind::Slide);
        d.update(&s, xo, y);
        assert_eq!((d.delta, d.guide, d.moved()), (0, None, false), "still slide");
        std::println!("striastillclicksnaptrim: still trim out / trim in / ripple / slide press delta 0 at zoom 4");
    }

    /// M3 (hand-worked numbers): A's out handle pressed at tick 11 and dragged 4 px (raw 1 tick) puts the edge on B's in
    /// 13: delta 1, the guide at 13; the commit ends A at 13.
    #[test]
    fn striastillclicksnaptrim_crossed_tick_still_snaps() {
        let mut s = st(0, 23);
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        let y = l.row_y(0) as f64 + ROW_H as f64 / 2.0;
        let xo = l.x_of(12) as f64 - 1.0;
        let mut d = Drag::begin_with(&mut s, l, xo, y, false, false, false).unwrap();
        d.update(&s, xo + 4.0, y);
        assert_eq!(l.tick_at(xo + 4.0) - d.origin_tick, 1, "the raw delta");
        assert_eq!((d.delta, d.guide), (1, Some(13)), "a crossed tick snaps");
        assert_eq!(d.finish(&mut s), Ok(()));
        assert_eq!(s.timeline.tracks[0].clips[0].end(), 13);
    }
}

// ---- STRIASTILLCLICKSNAPEDGE (LEDGER SR10001): a still press on a transition or crossfade edge is never snapped into a length change (named tail block) ----
// At zoom 4 or below a transition's or an audio crossfade's right edge (`at + dur`) one tick from a snap target lies within
// `SNAP_PX`, so `Drag::update` at the release point snapped a still edge press's delta off 0 (`snap_transition`,
// `snap_xfade`) and the click committed a one-tick length change. The parent's head line in `snap_delta` (SR9999) now
// takes the four edge kinds too: the one rule, one line (the edge arms return after it). The left edge sits on the cut's
// own clip edges and snapped at 0 already. An edge drag of less than one tick no longer snaps, at any zoom.

#[cfg(test)]
mod striastillclicksnapedge_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// V1 and A1: A 0..10 at 0, B 0..10 at 10 (source 50 ticks); a 4-tick dissolve on V1's cut 10 and a 4-tick
    /// equal-power crossfade on A1's cut 10 (both right edges at 14); zoom 4 (4 px a tick); the playhead at 15.
    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 10)];
        }
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let tl = tl.add_audio_xfade(1, 10, 4, crate::Curve::EqualPower).unwrap();
        let mut s = EditorState::new(tl);
        s.zoom = 4;
        s.seek(15);
        s
    }

    /// The layout and the press point on each right edge zone: x one px left of tick 14 (origin tick 13), y the middle
    /// of the dissolve's widget / the crossfade's bracket.
    fn press(s: &EditorState) -> (Layout, f64, f64, f64) {
        let l = Layout::of_role(Role::Tracks, 320, 120, s);
        assert_eq!((l.zoom, l.t0), (4, 0));
        assert!(l.rows >= 2, "both rows on the band: {}", l.rows);
        let (_, ty0, _, ty1) = l.transition_rect(0, &s.timeline.tracks[0].transitions[0]);
        let (_, xy0, _, xy1) = l.xfade_rect(&s.timeline.audio_xfades[0]);
        (l, l.x_of(14) as f64 - 1.0, (ty0 + ty1) as f64 / 2.0, (xy0 + xy1) as f64 / 2.0)
    }

    /// M3 (hand-worked numbers): each edge press is updated at its own point; the playhead 15 is 4 px off the right
    /// edge 14 (within `SNAP_PX`): delta 0, no guide, not moved, for the dissolve's right edge and the crossfade's.
    #[test]
    fn striastillclicksnapedge_still_edge_keeps_delta_zero() {
        let mut s = st();
        let (l, x, yt, yx) = press(&s);
        let mut d = Drag::begin_transition_edge(&mut s, l, x, yt, false).unwrap();
        assert_eq!((d.kind, d.origin_tick), (DragKind::TransitionOut, 13));
        d.update(&s, x, yt);
        assert_eq!((d.delta, d.guide, d.moved()), (0, None, false), "still transition edge");
        let mut s = st();
        let mut d = Drag::begin_xfade_edge(&mut s, l, x, yx, false).unwrap();
        assert_eq!((d.kind, d.origin_tick), (DragKind::XfadeOut, 13));
        d.update(&s, x, yx);
        assert_eq!((d.delta, d.guide, d.moved()), (0, None, false), "still crossfade edge");
        std::println!("striastillclicksnapedge: still transition / crossfade right edge press delta 0 at zoom 4");
    }

    /// M3 (hand-worked numbers): each right edge pressed at tick 13 and dragged 4 px (raw 1 tick) puts the edge on the
    /// playhead 15: delta 1, the guide at 15; the commit makes the dissolve 5 ticks / the crossfade 5 ticks.
    #[test]
    fn striastillclicksnapedge_crossed_tick_still_snaps() {
        let mut s = st();
        let (l, x, yt, yx) = press(&s);
        let mut d = Drag::begin_transition_edge(&mut s, l, x, yt, false).unwrap();
        d.update(&s, x + 4.0, yt);
        assert_eq!(l.tick_at(x + 4.0) - d.origin_tick, 1, "the raw delta");
        assert_eq!((d.delta, d.guide), (1, Some(15)), "a crossed tick snaps");
        assert_eq!(d.finish(&mut s), Ok(()));
        assert_eq!(s.timeline.tracks[0].transitions[0].dur, 5);
        let mut s = st();
        let mut d = Drag::begin_xfade_edge(&mut s, l, x, yx, false).unwrap();
        d.update(&s, x + 4.0, yx);
        assert_eq!((d.delta, d.guide), (1, Some(15)), "a crossed tick snaps");
        assert_eq!(d.finish(&mut s), Ok(()));
        assert_eq!(s.timeline.audio_xfades[0].dur, 5);
    }
}
// ---- STRIASNAPMAGNETAUDIO (LEDGER SR9989): audio transients as snap targets (named tail block) ----
// SR836 owed NLE-SNAP-MAGNET-AUDIO: a moving edge snapped to clip edges, the playhead, tick 0 and the marks, never to
// a sound. The onsets are read from SR827's peak tables (the face's, through [`PeakSource`]) by [`onsets`], mapped to
// timeline ticks through `Clip::src_at` (rate-aware) by [`magnets_of`], and kept on `EditorState.magnets` (session
// data: never in undo, never dirty) because [`Drag::update`] reads only the editor state and `Drag` is `Copy`. A
// snapping press fills the field, a no-snap press clears it (nle_face.rs `press`); [`snap_targets`] takes the onsets
// of every clip it does not exclude, so every snapping drag stops on them. Empty (the default, the kernel Player, any
// face with no table): the list is exactly as before. The three thresholds were chosen by the seat with no ruling and
// no run behind them. Owed: NLE-SNAP-MAGNET-KERNEL, NLE-SNAP-MAGNET-STEREO, NLE-SNAP-MAGNET-REVERSE, NLE-SNAP-MAGNET-MUTED.

/// An onset bucket is at least this loud (about -12 dBFS on the table's 0..=255 scale).
pub const MAGNET_FLOOR: u8 = 64;
/// An onset bucket rises at least this much over the bucket before it (0 before bucket 0).
pub const MAGNET_RISE: u8 = 48;
/// At most one onset per this many buckets (100 ms at [`PEAKS_PER_SEC`]).
pub const MAGNET_GAP: usize = 10;

/// The onset buckets of `p.buckets[b0..b1]`, ascending: bucket `b` is one when it is at least [`MAGNET_FLOOR`], rises
/// at least [`MAGNET_RISE`] over bucket `b - 1`, and lies [`MAGNET_GAP`] or more buckets after the last onset kept.
pub fn onsets(p: &Peaks, b0: usize, b1: usize) -> Vec<usize> {
    let mut v: Vec<usize> = Vec::new();
    for b in b0..b1.min(p.buckets.len()) {
        let (cur, prev) = (p.buckets[b], if b == 0 { 0 } else { p.buckets[b - 1] });
        if cur >= MAGNET_FLOOR && cur.saturating_sub(prev) >= MAGNET_RISE && v.last().is_none_or(|&l| b >= l + MAGNET_GAP) {
            v.push(b);
        }
    }
    v
}

/// Every audio onset on the timeline as `(track, clip index, timeline tick)`: each forward clip on an audio track whose
/// source has a table; tick `t` of the clip holds an onset when one lies in its bucket span
/// `[bucket(src_at(t)), bucket(src_at(t + 1)))` (SR827's map: `bucket(s) = s * tb.num * per_sec / tb.den`).
pub fn magnets_of(st: &EditorState, src: &dyn PeakSource) -> Vec<(usize, usize, i64)> {
    let tl = &st.timeline;
    let mut out = Vec::new();
    for (ti, tr) in tl.tracks.iter().enumerate() {
        if tr.kind != Kind::Audio {
            continue;
        }
        for (i, c) in tr.clips.iter().enumerate() {
            if c.reverse {
                continue;
            }
            let Some(p) = src.peaks(c.src) else { continue };
            if p.per_sec == 0 || p.buckets.is_empty() {
                continue;
            }
            let (k, d) = (tl.tb.num as i128 * p.per_sec as i128, tl.tb.den.max(1) as i128);
            let bucket = |s: i64| (s as i128 * k).div_euclid(d);
            let len = p.buckets.len() as i128;
            let (b0, b1) = (bucket(c.src_in).clamp(0, len) as usize, bucket(c.src_out).clamp(0, len) as usize);
            let on = onsets(p, b0, b1);
            let mut n = 0;
            for t in c.at..c.end() {
                let lo = bucket(c.src_at(t));
                let hi = bucket(c.src_at(t + 1)).max(lo + 1);
                while n < on.len() && (on[n] as i128) < lo {
                    n += 1;
                }
                if n < on.len() && (on[n] as i128) < hi {
                    out.push((ti, i, t));
                    n += 1;
                }
            }
        }
    }
    out
}

/// The onset ticks of `st.magnets` whose clip is not `exclude`d ([`snap_targets`]'s list).
fn magnet_targets<'a>(st: &'a EditorState, exclude: &'a [(usize, usize)]) -> impl Iterator<Item = i64> + 'a {
    st.magnets.iter().filter(move |&&(t, i, _)| !exclude.contains(&(t, i))).map(|&(_, _, k)| k)
}

#[cfg(test)]
mod striasnapmagnetaudio_tests {
    use super::*;
    use crate::{Clip, SourceId, Timeline};

    /// A test hook: one table for every source.
    struct Fixed(Peaks);
    impl PeakSource for Fixed {
        fn peaks(&self, _src: SourceId) -> Option<&Peaks> {
            Some(&self.0)
        }
        fn gain_q16(&self, _cdb: i32) -> i64 {
            65536
        }
    }

    fn table(buckets: Vec<u8>) -> Peaks {
        Peaks { per_sec: PEAKS_PER_SEC, buckets, chans: Vec::new(), lod: Vec::new() }
    }

    /// A 2-s table (200 buckets, 4 a tick at 25 fps), silent but for bursts at buckets 40 (source tick 10) and 120
    /// (source tick 30).
    fn two_hits() -> Peaks {
        let mut b = alloc::vec![0u8; 200];
        b[40..44].copy_from_slice(&[200, 180, 160, 140]);
        b[120..124].copy_from_slice(&[200, 180, 160, 140]);
        table(b)
    }

    /// 25 fps, one source of 50 ticks, the tracks of `kinds`, `clips[t]` on track t.
    fn st(kinds: &[Kind], clips: &[Vec<Clip>]) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        for (t, &k) in kinds.iter().enumerate() {
            tl.add_track(k);
            tl.tracks[t].clips = clips[t].clone();
        }
        EditorState::new(tl)
    }

    /// M3: one onset per rise over the floor; a rise under the floor is none; a burst inside the gap is one.
    #[test]
    fn striasnapmagnetaudio_onsets_rise_floor_and_gap() {
        assert_eq!(onsets(&table(alloc::vec![0, 0, 100, 100, 100, 0, 0]), 0, 7), alloc::vec![2]);
        assert!(onsets(&table(alloc::vec![0, 50, 50, 0]), 0, 4).is_empty(), "50 rises 50 but is under the floor");
        assert_eq!(onsets(&table(alloc::vec![0, 70, 140, 210]), 0, 4), alloc::vec![1], "the burst is one onset");
        let mut b = alloc::vec![0u8; 30];
        b[1] = 100;
        b[11] = 100;
        assert_eq!(onsets(&table(b.clone()), 0, 30), alloc::vec![1, 11], "a gap apart: two");
        assert_eq!(onsets(&table(b), 5, 30), alloc::vec![11], "the window clips the scan");
        assert_eq!(onsets(&table(alloc::vec![100]), 0, 1), alloc::vec![0], "bucket 0 rises from silence");
    }

    /// M3: a 1x clip of source 4..40 at 100 holds the onsets at 106 and 126; a 2x clip of 0..40 at 0 at 5 and 15; a
    /// video track and a reversed clip hold none; no table: none.
    #[test]
    fn striasnapmagnetaudio_magnets_map_through_src_at() {
        let a = SourceId(0);
        let hook = Fixed(two_hits());
        let s = st(&[Kind::Audio], &[alloc::vec![Clip::new(a, 4, 40, 100)]]);
        assert_eq!(magnets_of(&s, &hook), alloc::vec![(0, 0, 106), (0, 0, 126)]);
        let s = st(&[Kind::Audio], &[alloc::vec![Clip { rate_q16: 0x2_0000, ..Clip::new(a, 0, 40, 0) }]]);
        assert_eq!(magnets_of(&s, &hook), alloc::vec![(0, 0, 5), (0, 0, 15)]);
        let s = st(&[Kind::Video], &[alloc::vec![Clip::new(a, 4, 40, 100)]]);
        assert!(magnets_of(&s, &hook).is_empty());
        let s = st(&[Kind::Audio], &[alloc::vec![Clip { reverse: true, ..Clip::new(a, 4, 40, 100) }]]);
        assert!(magnets_of(&s, &hook).is_empty());
        let s = st(&[Kind::Audio], &[alloc::vec![Clip::new(a, 4, 40, 100)]]);
        assert!(magnets_of(&s, &Fixed(table(Vec::new()))).is_empty());
    }

    /// M3: V 0..10 dragged by its body so its in edge lands 3 px short of the audio onset at 36 (A: source 4..40 at
    /// 30, onsets 36 and 56) snaps to it (delta 36, the guide at 36); with no onsets the raw 35 stands. The onsets join
    /// the list, the excluded clip's own do not, and an empty field leaves the list as SR836 made it.
    #[test]
    fn striasnapmagnetaudio_move_snaps_to_an_onset_not_its_own() {
        let a = SourceId(0);
        let st0 = st(&[Kind::Video, Kind::Audio], &[alloc::vec![Clip::new(a, 0, 10, 0)], alloc::vec![Clip::new(a, 4, 40, 30)]]);
        assert_eq!(snap_targets(&st0, &[(0, 0)], true), alloc::vec![0, 30, 66], "no onsets: SR836's list");
        let mut st1 = st0.clone();
        st1.magnets = magnets_of(&st1, &Fixed(two_hits()));
        assert_eq!(st1.magnets, alloc::vec![(1, 0, 36), (1, 0, 56)]);
        assert_eq!(snap_targets(&st1, &[(0, 0)], true), alloc::vec![0, 30, 36, 56, 66]);
        assert_eq!(snap_targets(&st1, &[(1, 0)], false), alloc::vec![0, 10], "the dragged clip's own onsets are not targets");
        let l = Layout::of_role(Role::Tracks, 800, 96, &st0);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        let x = l.x_of(5) as f64 + 1.0;
        let to = x + 36.0 * z - 3.0;
        let mut s = st1.clone();
        let mut d = Drag::begin_with(&mut s, l, x, y, false, false, false).unwrap();
        assert_eq!((d.kind, d.track, d.idx, d.origin_tick), (DragKind::Move, 0, 0, 5));
        d.update(&s, to, y);
        assert_eq!(l.tick_at(to) - d.origin_tick, 35, "the raw delta");
        assert_eq!((d.delta, d.guide), (36, Some(36)));
        let mut s = st0.clone();
        let mut d = Drag::begin_with(&mut s, l, x, y, false, false, false).unwrap();
        d.update(&s, to, y);
        assert_eq!((d.delta, d.guide), (35, None), "no onsets: nothing in reach");
    }
}
// ---- STRIAGRADESLIDER (LEDGER SR9986): the armed grade slider drag (named tail block) ----
// NLE-GRADE-SLIDER: a host face that has armed its grade slider on one grade value (`ch`: 0 brightness, 1 contrast,
// 2 saturation) begins a [`GradeDrag`] on a press on the SELECTED VIDEO clip's body strictly between its trim handles.
// The pointer's x travel from the press, over SR994's [`pan_half`] px per full swing (1000 in 1/1000), steps that value
// from the clip's grade at the press, clamped to `crate::GRADE_MIN..=crate::GRADE_MAX` (a slider has no "past"; the
// step words refuse instead); the release commits ONCE through SR992's `EditorState::grade_step_to` (one clip: SR869's
// `set_grade`; a set of more than one: every video member moved by the primary's delta). It is a struct beside [`Drag`]
// (as SR9033's [`XformDrag`]), never a [`DragKind`]: a face that never arms it presses exactly as before. The kernel
// Player never builds one (it has no arming word).

/// STRIAGRADESLIDER (SR9986): one grade slider drag on the selected video clip's body (begun by a press, committed ONCE).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradeDrag {
    pub track: usize,
    pub idx: usize,
    /// The grade value the drag sets: 0 brightness, 1 contrast, 2 saturation.
    pub ch: u8,
    /// The press's x and the pointer's x now (surface pixels).
    pub origin_x: f64,
    pub at_x: f64,
    /// The full swing's travel (px; at least 1): [`pan_half`] of the body at the press.
    pub half: i64,
    /// The clip's grade at the press.
    pub g0: crate::Grade,
}

impl GradeDrag {
    /// A press at `(x, y)` on layout `l` with the slider armed on `ch`: a grade drag when the primary is a VIDEO clip, `y`
    /// is in its row and `x` strictly between its trim handles; else `None`.
    pub fn begin(st: &EditorState, l: Layout, x: f64, y: f64, ch: u8) -> Option<GradeDrag> {
        let (track, idx) = st.selection?;
        let c = st.selected()?;
        if ch > 2 || st.timeline.tracks.get(track)?.kind != Kind::Video {
            return None;
        }
        let y0 = l.row_y(track) as f64;
        let (x0, x1) = (l.x_of(c.at), l.x_of(c.end()));
        let hw = HANDLE_W as f64;
        if y < y0 || y >= y0 + l.row_h as f64 || x < x0 as f64 + hw || x >= x1 as f64 - hw {
            return None;
        }
        Some(GradeDrag { track, idx, ch, origin_x: x, at_x: x, half: pan_half(x0, x1).max(1), g0: c.grade })
    }
    /// The pointer moved to `x`.
    pub fn update(&mut self, x: f64) {
        self.at_x = x;
    }
    /// Whether the pointer's travel changed the value.
    pub fn moved(&self) -> bool {
        self.grade() != self.g0
    }
    /// The grade the pointer reaches: the press's grade with `ch` stepped by the travel (rounded, clamped).
    pub fn grade(&self) -> crate::Grade {
        let v = (self.at_x - self.origin_x) * 1000.0 / self.half as f64;
        let steps = if v >= 0.0 { (v + 0.5) as i64 } else { (v - 0.5) as i64 };
        let mut g = self.g0;
        let f = match self.ch {
            0 => &mut g.brightness,
            1 => &mut g.contrast,
            _ => &mut g.saturation,
        };
        *f = (*f as i64 + steps).clamp(crate::GRADE_MIN as i64, crate::GRADE_MAX as i64) as i16;
        g
    }
    /// The ONE commit: nothing when the value did not move; the selection moved away `EditError::NoClip`; else the reached
    /// grade through `EditorState::grade_step_to` (one undo step).
    pub fn finish(&self, st: &mut EditorState) -> Result<(), crate::EditError> {
        if !self.moved() {
            return Ok(());
        }
        if st.selection != Some((self.track, self.idx)) {
            return Err(crate::EditError::NoClip);
        }
        st.grade_step_to(self.grade())
    }
    /// The state the face paints while the drag is live: a scratch state (no undo stacks) with the clip at the reached
    /// grade (the primary only).
    pub fn shown(&self, st: &EditorState) -> Option<EditorState> {
        let mut s = EditorState::new(st.timeline.set_grade(self.track, self.idx, self.grade()).ok()?);
        s.selection = st.selection;
        s.set = st.set.clone();
        s.playhead = st.playhead;
        s.zoom = st.zoom;
        Some(s)
    }
}

#[cfg(test)]
mod striagradeslider_tests {
    use super::*;
    use crate::{Clip, Grade, Kind, Timeline};

    fn video_state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 200);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = vec![Clip::new(a, 0, 100, 0)];
        tl.tracks[1].clips = vec![Clip::new(a, 0, 100, 0)];
        EditorState::new(tl)
    }

    /// Armed on brightness: a press mid-body, a half-swing to the right reaches 500; the release is one undo step; a
    /// swing past the end clamps at 1000; the audio clip and the trim handle begin none.
    #[test]
    fn striagradeslider_drag_steps_and_clamps() {
        let mut st = video_state();
        st.select(0, 0).unwrap();
        let l = Layout::of(320, 160, &st);
        let (x0, x1) = (l.x_of(0), l.x_of(100));
        let (x, y) = (((x0 + x1) / 2) as f64, l.row_y(0) as f64 + 20.0);
        let mut d = GradeDrag::begin(&st, l, x, y, 0).expect("a body press begins the slider");
        let half = pan_half(x0, x1) as f64;
        d.update(x + half / 2.0);
        assert_eq!(d.grade(), Grade { brightness: 500, ..Grade::IDENTITY });
        d.update(x + half * 4.0);
        assert_eq!(d.grade().brightness, crate::GRADE_MAX, "clamped, not refused");
        d.update(x + half / 2.0);
        d.finish(&mut st).unwrap();
        assert_eq!((st.selected().unwrap().grade.brightness, st.undo_depth()), (500, 1));
        assert!(GradeDrag::begin(&st, l, x0 as f64 + 1.0, y, 0).is_none(), "the trim handle is not the slider's");
        st.select(1, 0).unwrap();
        assert!(GradeDrag::begin(&st, l, x, l.row_y(1) as f64 + 20.0, 0).is_none(), "no slider on an audio clip");
    }

    /// An unmoved release commits nothing; the live state shows the reached grade while the document keeps its own.
    #[test]
    fn striagradeslider_unmoved_commits_nothing_and_shown_is_scratch() {
        let mut st = video_state();
        st.select(0, 0).unwrap();
        let l = Layout::of(320, 160, &st);
        let (x, y) = (((l.x_of(0) + l.x_of(100)) / 2) as f64, l.row_y(0) as f64 + 20.0);
        let mut d = GradeDrag::begin(&st, l, x, y, 2).unwrap();
        d.finish(&mut st).unwrap();
        assert_eq!(st.undo_depth(), 0);
        d.update(x - 20.0);
        let s = d.shown(&st).unwrap();
        assert!(s.timeline.tracks[0].clips[0].grade.saturation < 0);
        assert_eq!(st.timeline.tracks[0].clips[0].grade, Grade::IDENTITY, "the document is untouched until the release");
    }
}
// ---- STRIADRAGSHOWNSCRUB (LEDGER SR9985): a scrub's preview kept across its steps (named tail block) ----
// A ruler scrub commits nothing (`finish_unnamed`: `DragKind::Scrub => return Ok(())`, no word armed), so its moved
// preview is the state itself: `Drag::shown`'s timeline / selection / set / zoom / squeeze copies, playhead copied
// exactly (no settle, no clamp). Each step moved the drag's delta / at / guide and the face's seek moved the playhead,
// so SR936's slot missed on every step and cloned the whole timeline. A scrub now keys on whether it moved only; a hit
// copies the playhead into the kept state. Every other drag keys and hits exactly as before.
// SR10228: except that a drag whose preview reads no playhead no longer keys it either (`Drag::shown_playhead_free`, below).

/// The drag as [`DragShown`] keys it: a scrub reduced to what its preview reads (whether it moved: [`Drag::moved`] is
/// kept by `delta` 1 or 0 with `to_track` at `track`); SR10228: a [`Drag::shown_playhead_free`] drag with its pointer and
/// snap guide normalised (its commit reads the delta and the row); every other drag unchanged.
fn shown_key(d: &Drag) -> Drag {
    if d.shown_playhead_free() {
        return Drag { at: d.origin, guide: None, ..*d }; // SR10228: these commits read the delta and the row, never the pointer itself or the snap guide (SR9282's `drag_key` rule)
    }
    if d.scrub_tick().is_none() {
        return *d;
    }
    Drag { delta: d.moved() as i64, to_track: d.track, at: d.origin, guide: None, ..*d }
}

impl DragShown {
    /// A key hit: the kept preview; a scrub's with `st`'s playhead copied in (what `Drag::shown` copies). The Arc is
    /// unique here when the one caller (the host face's `paint_role`, whose `shown` is a local dropped at the paint's
    /// end) holds none; otherwise `make_mut` clones it first.
    fn kept(&mut self, d: &Drag, st: &EditorState) -> Option<alloc::sync::Arc<EditorState>> {
        if d.scrub_tick().is_some() {
            if let Some(s) = self.shown.as_mut() {
                alloc::sync::Arc::make_mut(s).playhead = st.playhead;
            }
        }
        if d.shown_playhead_free() {
            if let Some(s) = self.shown.as_mut().filter(|s| s.playhead != st.playhead) {
                alloc::sync::Arc::make_mut(s).seek(st.playhead); // SR10228: what `Drag::shown` gives: the playhead copied, then the commit's settle seeks it
            }
        }
        self.shown.clone()
    }
}

// SR10228 (STRIADRAGSHOWNCOST SR9293 against STRIAPERFDRAGSHOWN SR936): the playhead is a key field only for a drag whose
// preview reads it, and for the same drags `shown_key` drops the pointer and the snap guide (a move that leaves the delta
// and the row is the same preview, as SR9293 asked). The commits of a move, trim (roll and ripple too), slip, slide, transition edge, crossfade edge and
// track gain drag read no playhead (each is an op on the timeline, the selection and the drag's own delta, then
// `commit` -> `settle`, which seeks the copied playhead into the new timeline), so a seek during such a drag hits the
// kept preview and `kept` seeks the playhead in, the same state `Drag::shown` would build. A source drop (`drop_source`
// places at the playhead), a pan drag (`set_selected_pan` writes a pan key at the playhead), the envelope, opacity and
// pan point drags and a marquee keep the playhead in the key and rebuild on a seek: the picture is never stale.
impl Drag {
    /// SR10228: true when this drag's preview does not depend on the playhead beyond the copy `kept` refreshes.
    pub fn shown_playhead_free(&self) -> bool {
        matches!(self.kind, DragKind::Move | DragKind::TrimIn | DragKind::TrimOut | DragKind::Slip | DragKind::Slide | DragKind::TransitionIn | DragKind::TransitionOut | DragKind::XfadeIn | DragKind::XfadeOut | DragKind::TrackGain)
    }
}

#[cfg(test)]
mod striadragshownscrub_tests {
    use super::*;
    use crate::Clip;

    /// NLEFXA 0..20 at 0 and NLEFXA 20..30 at 20 (butted), a 40-tick source, the view band `Role::Tracks` 320x56.
    fn fixture() -> (EditorState, Layout, f64) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(a, 20, 30, 20)];
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let z = l.zoom as f64;
        (st, l, z)
    }

    /// STRIADRAGSHOWNSCRUB (SR9985) M3: a scrub replays its preview once; at two later steps (the playhead seeked to
    /// each step's tick, as the face's `hover` does) the kept state equals a fresh `Drag::shown`, every field (the
    /// playhead included); a step back to the press (nothing moved) is `None` and the one further replay.
    #[test]
    fn striadragshownscrub_scrub_replays_once() {
        let (mut st, l, z) = fixture();
        let y = l.ruler_y as f64 + 1.0;
        let x = l.x_of(5) as f64 + z / 2.0;
        let mut d = Drag::begin(&mut st, l, x, y).expect("a ruler press scrubs");
        assert_eq!(d.kind, DragKind::Scrub);
        let mut c = DragShown::default();
        for (i, t) in [9i64, 13].into_iter().enumerate() {
            d.update(&st, l.x_of(t) as f64 + z / 2.0, y);
            assert!(d.moved(), "step {i} moved");
            st.seek(d.scrub_tick().expect("a scrub's tick"));
            let kept = c.get(Some(&d), &st).expect("a moved scrub previews");
            let fresh = d.shown(&st).expect("a moved scrub previews");
            assert_eq!(*kept, fresh, "step {i}: the kept state is a fresh shown, field by field");
            assert_eq!(kept.playhead, st.playhead, "step {i}: the playhead followed the step");
            assert_eq!(c.replays, 1, "step {i}: one replay per scrub");
        }
        d.update(&st, x, y);
        assert_eq!(d.delta, 0, "back at the press");
        assert!(c.get(Some(&d), &st).is_none(), "nothing moved: no preview");
        assert_eq!(c.replays, 2, "the moved state changed: one replay");
    }
}
// ---- STRIADRAGSHOWNSQUEEZE (LEDGER SR10011): a squeeze step at equal zoom replays the drag preview (named tail block) ----
// `Drag::shown` copies `squeeze` beside `zoom`, but SR936's slot keyed `zoom` alone: at ZOOM_MIN a `zoom-` step keeps the
// zoom and doubles the squeeze (editor.rs `squeeze_by`), so the slot hit and kept the old squeeze. The slot now keys
// [`EditorState::scale`] (zoom and squeeze, the pair the face and the kernel already compare). No new fn: the edits are in
// `DragShown::get` in place; this block holds the test.

#[cfg(test)]
mod striadragshownsqueeze_tests {
    use super::*;
    use crate::Clip;
    use crate::editor::ZOOM_MIN;

    /// STRIADRAGSHOWNSQUEEZE (SR10011) M3: at ZOOM_MIN (NLEFXA 0..200 at 0 and 200..300 at 200, a 400-tick source, the view
    /// band `Role::Tracks` 320x56) a moved Move drag replays once; a `zoom-` step keeps the zoom and doubles the squeeze,
    /// and the next `get` replays once more and hands out a fresh `Drag::shown` (the new squeeze in it); a further `get`
    /// is a hit. Written, not run.
    #[test]
    fn striadragshownsqueeze_squeeze_is_a_key_field() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 400);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 200, 0), Clip::new(a, 200, 300, 200)];
        let mut st = EditorState::new(tl);
        st.zoom = ZOOM_MIN;
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        let x = l.x_of(250) as f64 + z / 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
        assert_eq!(d.kind, DragKind::Move);
        d.update(&st, x + 3.0 * z, y);
        let mut c = DragShown::default();
        assert!(c.get(Some(&d), &st).is_some(), "the move previews");
        assert_eq!(c.replays, 1);
        st.zoom_by(-1);
        assert_eq!(st.scale(), (ZOOM_MIN, 2), "the zoom held, the squeeze doubled");
        let kept = c.get(Some(&d), &st).expect("the move previews");
        assert_eq!(c.replays, 2, "a squeeze step at equal zoom replays");
        assert_eq!(*kept, d.shown(&st).expect("the move previews"), "the kept state is a fresh shown");
        assert_eq!(kept.squeeze, 2, "the kept state carries the new squeeze");
        assert!(c.get(Some(&d), &st).is_some());
        assert_eq!(c.replays, 2, "an unchanged scale is a hit");
    }
}
// ---- STRIADRAGSHOWNSOURCE (LEDGER SR10027): a source change during a source drag replays the drag preview (named tail block) ----
// `Drag::shown` copies `st.source` for a Source drag, but the slot's key held no source: a key bound to `unload` (Alt+u),
// `source` (Alt+s) or `match` (Alt+f) reaches the face while a source drag is live (nle_face.rs `key`, no drag gate) and
// changes the loaded source with every other key field equal, so `DragShown::get` handed back a preview of a drop the release
// would not make. The key's seventh field is the loaded source as `shown` copies it ([`shown_source`]); a moved source
// playhead during a source drag replays once per step, since the whole `SourceMon` is keyed.

/// STRIADRAGSHOWNSOURCE (SR10027): the loaded source [`Drag::shown`] copies into its scratch state: `st.source` for a Source
/// drag, `None` for every other drag (whose preview does not read it). Read too by stria's `drag_key` (STRIADRAGPREVIEWSOURCE SR10038).
pub fn shown_source(d: &Drag, st: &EditorState) -> Option<crate::editor::SourceMon> {
    if d.kind != DragKind::Source {
        return None;
    }
    st.source.clone()
}

#[cfg(test)]
mod striadragshownsource_tests {
    use super::*;
    use crate::{Clip, Mode, SourceId};

    /// A 0..20 at 0 on V1 and A1; B (50 ticks) on no track, loaded for video and audio, marked 1..3 (striasourcedrag's).
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 40);
        tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]).unwrap();
        st.source.as_mut().unwrap().marks = (Some(1), Some(3));
        st
    }

    /// STRIADRAGSHOWNSOURCE (SR10027) M3: a source drag onto V1 at tick 15 replays once; loading A in place of B (the
    /// timeline equal) replays once more and hands out a fresh `Drag::shown` (A's whole 0..40 laid); a further `get` is a
    /// hit; `unload` replays a third time and the preview is `None`. Written, not run.
    #[test]
    fn striadragshownsource_unload_and_reload_replay() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        let l = Layout::of_role(Role::Whole, 400, 200, &st);
        let mut d = Drag::begin_source(&st, l, 10.0, 5.0, false, true).unwrap();
        let (x, y) = l.point(0, 15);
        d.update(&st, x, y);
        assert_eq!(d.kind, DragKind::Source);
        let mut c = DragShown::default();
        assert_eq!(c.get(Some(&d), &st).as_deref(), d.shown(&st).as_ref(), "B's drop previews");
        assert_eq!(c.replays, 1);
        assert_eq!(st.load_source(SourceId(0), &[Kind::Video, Kind::Audio]), Ok(()));
        assert_eq!(st.timeline, tl0, "a load leaves the timeline");
        let kept = c.get(Some(&d), &st).expect("A's drop previews");
        assert_eq!(c.replays, 2, "a source change during a source drag replays");
        assert_eq!(*kept, d.shown(&st).expect("A's drop previews"), "the kept state is a fresh shown");
        let a = Clip::new(SourceId(0), 0, 40, 15);
        assert_eq!(kept.timeline, tl0.place(0, a, Mode::Overwrite).unwrap().place(1, a, Mode::Overwrite).unwrap().link_laid(&[0, 1], a), "A's whole reel laid"); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert!(c.get(Some(&d), &st).is_some());
        assert_eq!(c.replays, 2, "an unchanged source is a hit");
        assert_eq!(st.verb("unload"), Some(Ok(())));
        assert!(c.get(Some(&d), &st).is_none(), "nothing loaded: no drop to preview");
        assert_eq!(c.replays, 3, "the unload replays");
    }

    /// A Move drag keys no source: loading one during it is a hit (no replay).
    #[test]
    fn striadragshownsource_other_drag_keys_no_source() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(a, 20, 30, 20)];
        let mut st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        let x = l.x_of(25) as f64 + z / 2.0;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
        assert_eq!(d.kind, DragKind::Move);
        d.update(&st, x + 3.0 * z, y);
        let mut c = DragShown::default();
        assert!(c.get(Some(&d), &st).is_some(), "the move previews");
        assert_eq!(st.load_source(a, &[Kind::Video]), Ok(()));
        assert!(c.get(Some(&d), &st).is_some());
        assert_eq!(c.replays, 1, "a Move drag's key holds no source");
    }
}
// ---- STRIACROPDRAGHANDLES (LEDGER SR9984): the crop handles under the pointer (named tail block) ----
// NLE-CROP-DRAG-HANDLES: before a press, the pointer standing where a press would begin a crop drag shows what that press
// would grab. The hover IS the press rule ([`CropDrag::hover`] is [`CropDrag::begin`] at the pointer: an edge, a corner, or
// a cropped rect's inside, SR9032's move); [`paint_crop_hover`] paints the clip's crop rect through [`paint_crop_drag`]'s
// one outline (at rest the deltas are 0, so `rect` is the clip's own crop over the picture `q`) and that grab's handle
// ([`CropDrag::handle_rect`], an [`XFORM_HANDLE`] px square) in [`SELECT`]. No hover paints nothing: every golden keeps
// its bytes. The kernel Player has no crop drag at all, so it shows no handles either.

impl CropDrag {
    /// STRIACROPDRAGHANDLES (SR9984): the crop drag a press at the pointer `(x, y)` would begin ([`CropDrag::begin`]), shown
    /// before the press; `None` where a press begins none.
    pub fn hover(st: &EditorState, l: Layout, sw: u32, sh: u32, x: f64, y: f64) -> Option<CropDrag> {
        CropDrag::begin(st, l, sw, sh, x, y)
    }
    /// STRIACROPDRAGHANDLES (SR9984): the grab's [`XFORM_HANDLE`] px square on [`CropDrag::rect`], centred on the grabbed
    /// edge's middle (left 1, top 2, right 4, bottom 8), a corner on its pixel, a move (15) on the rect's centre:
    /// `(x0, y0, x1, y1)` canvas px.
    pub fn handle_rect(&self) -> (i64, i64, i64, i64) {
        let (x0, y0, x1, y1) = self.rect();
        let on = |b: u8| self.sides & b != 0 && self.sides != 15;
        let cx = if on(1) { x0 } else if on(4) { x1 - 1 } else { (x0 + x1) / 2 };
        let cy = if on(2) { y0 } else if on(8) { y1 - 1 } else { (y0 + y1) / 2 };
        let h = XFORM_HANDLE / 2;
        (cx - h, cy - h, cx - h + XFORM_HANDLE, cy - h + XFORM_HANDLE)
    }
}

/// STRIACROPDRAGHANDLES (SR9984): the hovered crop grab `d`: the crop rect ([`paint_crop_drag`]'s outline) and its handle
/// square ([`CropDrag::handle_rect`]) in [`SELECT`]; `None` or a canvas of another size comes back untouched.
pub fn paint_crop_hover(px: Vec<u8>, l: Layout, order: Order, d: Option<&CropDrag>) -> Vec<u8> {
    let Some(d) = d else { return px };
    if px.len() != l.w as usize * l.h as usize * 4 {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order, px: paint_crop_drag(px, l, order, Some(d)) };
    let (x0, y0, x1, y1) = d.handle_rect();
    c.rect(x0, y0, x1, y1, SELECT);
    c.px
}

#[cfg(test)]
mod striacropdraghandles_tests {
    use super::*;
    use crate::{Clip, Crop, Timeline};

    /// SR960's fixture: V1 A 0..20 selected, playhead 5; the band 320 x 90 over a 160 x 90 still: `q` 160 x 90 at (80, 0).
    fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.playhead = 5;
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        (st, l)
    }

    fn at(px: &[u8], x: usize, y: usize) -> &[u8] {
        &px[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4]
    }

    #[test]
    fn striacropdraghandles_hover_is_the_press_rule() {
        let (st, l) = fixture();
        assert_eq!(CropDrag::hover(&st, l, 160, 90, 80.0, 45.0), CropDrag::begin(&st, l, 160, 90, 80.0, 45.0));
        assert_eq!(CropDrag::hover(&st, l, 160, 90, 80.0, 45.0).map(|d| (d.sides, d.handle_rect())), Some((1, (78, 43, 83, 48))));
        assert_eq!(CropDrag::hover(&st, l, 160, 90, 238.0, 88.0).map(|d| (d.sides, d.handle_rect())), Some((12, (237, 87, 242, 92))));
        assert!(CropDrag::hover(&st, l, 160, 90, 160.0, 45.0).is_none(), "the uncropped picture's middle grabs nothing");
    }

    #[test]
    fn striacropdraghandles_paint_none_untouched_and_the_handle() {
        let (st, l) = fixture();
        let px = alloc::vec![0u8; 320 * 90 * 4];
        assert_eq!(paint_crop_hover(px.clone(), l, Order::Rgba, None), px, "no hover: byte-identical");
        let d = CropDrag::hover(&st, l, 160, 90, 80.0, 45.0).unwrap();
        let out = paint_crop_hover(px.clone(), l, Order::Rgba, Some(&d));
        assert_eq!(at(&out, 80, 45), &SELECT, "the left edge's handle");
        assert_eq!(at(&out, 150, 0), &CROP_BADGE, "the crop rect's outline");
        assert_eq!(at(&out, 150, 45), &[0u8; 4], "inside untouched");
    }

    #[test]
    fn striacropdraghandles_cropped_inside_is_the_move_grip() {
        let (mut st, l) = fixture();
        st.timeline = st.timeline.set_crop(0, 0, Crop { l: 100, t: 100, r: 100, b: 100 }).unwrap();
        let d = CropDrag::hover(&st, l, 160, 90, 160.0, 45.0).expect("inside the crop rect: a move");
        assert_eq!((d.sides, d.rect(), d.handle_rect()), (15, (96, 9, 224, 81), (158, 43, 163, 48)));
        let out = paint_crop_hover(alloc::vec![0u8; 320 * 90 * 4], l, Order::Rgba, Some(&d));
        assert_eq!(at(&out, 160, 45), &SELECT, "the centre grip");
        assert_eq!(at(&out, 96, 20), &CROP_BADGE, "the cropped rect's left side");
    }
}
// ---- STRIACROPHOVERCURSOR (LEDGER SR9971): the crop grab's pointer cursor (named tail block) ----
// NLE-CROP-HOVER-CURSOR: the cursor a crop drag (live, or the press rule's at the pointer: [`CropDrag::begin`]) asks for, as
// the css-ui-4 keyword bandy's `BrowserCursorChanged` carries (the same shape as [`XformDrag::cursor`]): a left / right
// edge `ew-resize`, a top / bottom edge `ns-resize`, the top-left / bottom-right corner `nwse-resize`, the top-right /
// bottom-left corner `nesw-resize`, a cropped rect's inside (SR9032's move, sides 15) `move`.

impl CropDrag {
    /// STRIACROPHOVERCURSOR (SR9971): the pointer cursor keyword for this crop drag's grab.
    pub fn cursor(&self) -> &'static str {
        match self.sides {
            1 | 4 => "ew-resize",
            2 | 8 => "ns-resize",
            3 | 12 => "nwse-resize",
            6 | 9 => "nesw-resize",
            15 => "move",
            _ => "default",
        }
    }
}

#[cfg(test)]
mod striacrophovercursor_tests {
    use super::*;
    use crate::{Clip, Crop, Timeline};

    /// SR960's fixture: V1 A 0..20 selected, playhead 5; the band 320 x 90 over a 160 x 90 still: `q` 160 x 90 at (80, 0).
    fn fixture() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.playhead = 5;
        let l = Layout::of_role(Role::Preview, 320, 90, &st);
        (st, l)
    }

    #[test]
    fn striacrophovercursor_edges_and_corners() {
        let (st, l) = fixture();
        let at = |x: f64, y: f64| CropDrag::hover(&st, l, 160, 90, x, y).map(|d| (d.sides, d.cursor()));
        assert_eq!(at(80.0, 45.0), Some((1, "ew-resize")), "the left edge");
        assert_eq!(at(239.0, 45.0), Some((4, "ew-resize")), "the right edge");
        assert_eq!(at(160.0, 0.0), Some((2, "ns-resize")), "the top edge");
        assert_eq!(at(160.0, 89.0), Some((8, "ns-resize")), "the bottom edge");
        assert_eq!(at(80.0, 0.0), Some((3, "nwse-resize")), "the top-left corner");
        assert_eq!(at(238.0, 88.0), Some((12, "nwse-resize")), "the bottom-right corner");
        assert_eq!(at(239.0, 0.0), Some((6, "nesw-resize")), "the top-right corner");
        assert_eq!(at(80.0, 89.0), Some((9, "nesw-resize")), "the bottom-left corner");
        assert_eq!(at(160.0, 45.0), None, "the uncropped picture's middle grabs nothing");
    }

    #[test]
    fn striacrophovercursor_cropped_inside_moves() {
        let (mut st, l) = fixture();
        st.timeline = st.timeline.set_crop(0, 0, Crop { l: 100, t: 100, r: 100, b: 100 }).unwrap();
        let d = CropDrag::hover(&st, l, 160, 90, 160.0, 45.0).expect("inside the crop rect: a move");
        assert_eq!((d.sides, d.cursor()), (15, "move"));
    }
}
// ---- STRIABANDCURSORROLL (LEDGER SR9980): the roll tool's band cursor (named tail block) ----
// NLE-BAND-CURSOR-ROLL: the face's press hands the begun drag to [`Drag::rolled`] while its roll tool is on (SR954), so
// the hover runs the same rule: [`Drag::press_at`]'s drag through [`Drag::rolled`], named by [`Drag::cursor`] (a rolled
// trim `col-resize`, the keyword the ruler's scrub uses in another zone); no drag falls through to [`Drag::cursor_at`].

impl Drag {
    /// STRIABANDCURSORROLL (SR9980): the pointer cursor keyword at `(x, y)` with the roll tool `roll` on or off; `st`
    /// untouched. Off, it is [`Drag::cursor_at`].
    pub fn cursor_rolled_at(st: &EditorState, l: Layout, x: f64, y: f64, roll: bool) -> &'static str {
        match Drag::press_at(st, l, x, y) {
            Some(d) => d.rolled(st, roll).cursor(),
            None => Drag::cursor_at(st, l, x, y),
        }
    }
}

#[cfg(test)]
mod striabandcursorroll_tests {
    use super::*;
    use super::striabandcursors_tests::fixture;

    /// Tool off: every probed point reads as [`Drag::cursor_at`]. Tool on: a trim handle with a butted neighbour names a
    /// roll (`col-resize`), a handle with none stays `ew-resize`, every other zone is unchanged; the state is untouched.
    #[test]
    fn striabandcursorroll_rolled_handle_names_the_roll() {
        let (st, l) = fixture();
        let before = st.clone();
        for (x, y) in [(1.0, 90.0), (78.0, 90.0), (140.0, 90.0), (200.0, 90.0), (10.0, 70.0), (110.0, 113.0), (96.0, 113.0), (10.0, 10.0)] {
            assert_eq!(Drag::cursor_rolled_at(&st, l, x, y, false), Drag::cursor_at(&st, l, x, y), "tool off at ({x}, {y})");
        }
        let on = |s: &EditorState, x: f64, y: f64| Drag::cursor_rolled_at(s, l, x, y, true);
        assert_eq!(on(&st, 78.0, 90.0), "col-resize", "clip 0's out handle, clip 1 butted: a roll");
        assert_eq!(on(&st, 1.0, 90.0), "ew-resize", "clip 0's in handle, nothing before it: the plain trim");
        assert_eq!(on(&st, 140.0, 90.0), "grab", "another clip's body");
        assert_eq!(on(&st, 10.0, 70.0), "col-resize", "the ruler's scrub");
        assert_eq!(on(&st, 110.0, 113.0), "ew-resize", "a transition edge is never rolled");
        assert_eq!(on(&st, 96.0, 113.0), "pointer", "the widget's middle");
        assert_eq!(st, before, "the hover touched nothing");
        let mut s1 = EditorState::new(st.timeline.clone());
        s1.select(0, 1).unwrap();
        assert_eq!(on(&s1, 81.0, 90.0), "col-resize", "clip 1's in handle rolls the cut before it");
        assert_eq!(Drag::press_at(&s1, l, 81.0, 90.0).map(|d| d.rolled(&s1, true)).map(|d| (d.kind, d.idx, d.roll)), Some((DragKind::TrimOut, 0, true)));
    }
}
// ---- STRIAZOOMFITRULERLABELS (LEDGER SR9960): timecode labels on a squeezed ruler (named tail block) ----
// A squeezed ruler (a zoom-fit wider than the window) painted its marks and no timecode: [`paint_in`]'s label filter asked
// one second to span 60 px, and squeezed it nearly never does. [`ruler_label_every`] picks the label stride by THE ruler's
// one power-of-two rule ([`Layout::ruler_stride`], which [`Layout::ruler_ticks`] calls at [`RULER_STEP_MIN`]) at the
// label's floor: the widest timecode through the hook's `width` plus its x offset and [`RULER_LABEL_GAP`] (none answered:
// [`RULER_LABEL_PX`]), so every label stands whole on a long mark and none overlaps the next. Squeeze 1 keeps the old rule.

/// STRIAZOOMFITRULERLABELS: a squeezed label's floor (px) when the hook answers no width (the old 60 px a second).
pub const RULER_LABEL_PX: i64 = 60;
/// STRIAZOOMFITRULERLABELS: the room (px) kept between a squeezed label's end and the next label.
pub const RULER_LABEL_GAP: f32 = 4.0;

impl Layout {
    /// The smallest `fps * 2^k` ticks whose marks stand at least `px` px apart at this zoom and squeeze.
    pub fn ruler_stride(&self, fps: i64, px: i64) -> i64 {
        let sq = self.squeeze.max(1) as i64;
        let mut s = fps.max(1);
        while s * (self.zoom.max(1) as i64) < px * sq {
            s *= 2;
        }
        s
    }
}

/// STRIAZOOMFITRULERLABELS: the squeezed ruler's label stride (ticks), 0 at squeeze 1 (the old rule labels).
fn ruler_label_every(l: &Layout, tl: &Timeline, fps: i64, t_end: i64, t: Option<&dyn Text>) -> i64 {
    if l.squeeze.max(1) == 1 {
        return 0;
    }
    let widest = t.and_then(|t| [l.t0.max(0), t_end.max(0)].iter().filter_map(|&k| t.width(&ruler_tc(tl, k, fps))).reduce(f32::max));
    let px = widest.map_or(RULER_LABEL_PX, |sw| (sw + 2.0 + RULER_LABEL_GAP) as i64 + 1);
    l.ruler_stride(fps, px)
}

/// STRIAZOOMFITRULERLABELS: whether the long mark at tick `t` takes its timecode: at squeeze 1 a second of 60 px or more
/// (the old rule), squeezed a multiple of the label stride `every`.
fn ruler_labelled(l: &Layout, t: i64, fps: i64, every: i64) -> bool {
    if l.squeeze.max(1) == 1 {
        return l.zoom as i64 * fps >= 60 * l.squeeze.max(1) as i64;
    }
    every > 0 && t.rem_euclid(every) == 0
}

#[cfg(test)]
mod striazoomfitrulerlabels_tests {
    use super::*;

    /// Every ruler label `paint_in` draws; measures `.1` px a char when non-zero, else answers no width.
    struct Rec(Vec<alloc::string::String>, f32);
    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, _: f32, _: f32, _: (i32, i32)) {
            self.0.push(alloc::string::String::from(s));
        }
        fn width(&self, s: &str) -> Option<f32> {
            (self.1 > 0.0).then(|| self.1 * s.chars().count() as f32)
        }
    }

    /// The ruler labels on a `w` x 120 canvas (one video track, 25 fps) at `zoom` / `squeeze` from tick 0.
    fn ruler(w: u32, zoom: u32, squeeze: u32, per_char: f32) -> Vec<alloc::string::String> {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let st = EditorState::new(tl);
        let mut l = Layout::of(w, 120, &st);
        l.zoom = zoom;
        l.squeeze = squeeze;
        l.t0 = 0;
        let mut rec = Rec(Vec::new(), per_char);
        paint_in(&st, l, Order::Rgba, Some(&mut rec), None, None);
        rec.0.into_iter().filter(|s| s.contains(':')).collect()
    }

    /// Squeeze 4 at zoom 1 (6.25 px a second): no width answered, the 60 px floor gives a 400-tick stride (100 px):
    /// seven labels across 640 px, where the old 60 px a second rule painted none.
    #[test]
    fn striazoomfitrulerlabels_squeezed_no_width() {
        let got = ruler(640, 1, 4, 0.0);
        assert_eq!(got.len(), 7, "{got:?}");
        assert_eq!(got.first().map(|s| s.as_str()), Some("00:00:00:00"));
        assert_eq!(got.get(1).map(|s| s.as_str()), Some("00:00:16:00"));
        assert_eq!(got.last().map(|s| s.as_str()), Some("00:01:36:00"));
    }

    /// A 110 px timecode (10 px a char) needs 117 px: the stride doubles to 800 ticks (200 px), every label whole. The
    /// mark at x 600 (00:01:36:00) has 38 px before the canvas edge, so SR9945's whole-or-none rule paints no label there;
    /// on a 720 px canvas it fits and is painted.
    #[test]
    fn striazoomfitrulerlabels_squeezed_measured() {
        assert_eq!(ruler(640, 1, 4, 10.0), ["00:00:00:00", "00:00:32:00", "00:01:04:00"]);
        assert_eq!(ruler(720, 1, 4, 10.0), ["00:00:00:00", "00:00:32:00", "00:01:04:00", "00:01:36:00"]);
    }

    /// Squeeze 1 keeps the old rule: zoom 8 at 25 fps (200 px a second) labels every second.
    #[test]
    fn striazoomfitrulerlabels_unsqueezed_as_before() {
        assert_eq!(ruler(260, 8, 1, 0.0), ["00:00:00:00", "00:00:01:00"]);
    }

    /// `ruler_stride` at RULER_STEP_MIN is the doubling loop `ruler_ticks` held before the move, over a few zooms.
    #[test]
    fn striazoomfitrulerlabels_stride_as_before() {
        let st = EditorState::new(Timeline::new(25));
        for (zoom, squeeze, fps) in [(1u32, 2u32, 25i64), (1, 4, 25), (1, 64, 30), (2, 8, 24), (3, 16, 60), (1, 1024, 25)] {
            let mut l = Layout::of(640, 120, &st);
            l.zoom = zoom;
            l.squeeze = squeeze;
            let mut old = fps.max(1);
            while old * (zoom.max(1) as i64) < RULER_STEP_MIN * squeeze as i64 {
                old *= 2;
            }
            assert_eq!(l.ruler_stride(fps, RULER_STEP_MIN), old, "zoom {zoom} squeeze {squeeze} fps {fps}");
        }
    }
}

// ---- STRIAWAVEFORMLANEROOM (LEDGER SR9993): a taller row shows more lanes (named tail block) ----
// SR9071 owed NLE-WAVEFORM-LANE-ROOM: a seventh channel and on folded into the sixth lane whatever the row's height, while
// SR9290's ladder ([`ROW_LADDER`]) has a 64 px row (a 60 px body). [`sides_of`] now keeps up to [`WAVE_LANES_MAX`] lanes
// (the tallest ladder body at [`WAVE_LANE_PX`] per lane: 10; past ten the tenth folds the rest, the same fold), and
// [`paint_sides`] shows [`lanes_shown`] of them: never fewer than [`WAVE_LANES`] (the default 36 px and the small 20 px
// bodies paint as before), more as the body grows. A lane past the room paints in the last strip; [`paint_peaks`]'s column
// is one centred bar whose height rises with the bucket max, so the lanes overlaid there ink the bar of their max, which is
// what the folded lane painted (read from the painter: the default and small rows stay byte-identical). The kernel
// Player calls the same [`peaks_of`], so a source of more than six channels keeps up to ten lane tables there too and its
// 36 px band paints six. Owed: NLE-WAVEFORM-LANE-ROOM-MAX (an eleventh channel and on fold into the tenth lane),
// NLE-WAVEFORM-LANE-BYTES ([`peaks_bytes`] and the kernel's held size count no lane table past stereo).

/// STRIAWAVEFORMLANEROOM (SR9993): the least height one lane's envelope takes (px; half-height 3 px: a bar and a midline).
pub const WAVE_LANE_PX: i64 = 6;
/// STRIAWAVEFORMLANEROOM (SR9993): the most lanes [`sides_of`] keeps: the tallest [`ROW_LADDER`] body (row less 4 px) at
/// [`WAVE_LANE_PX`] per lane (64 px row: 60 / 6 = 10).
pub const WAVE_LANES_MAX: usize = ((ROW_LADDER[ROW_LADDER.len() - 1] as i64 - 4) / WAVE_LANE_PX) as usize;

/// STRIAWAVEFORMLANEROOM (SR9993): how many of `chans` lane tables a body `h` px tall shows: as many as fit at
/// [`WAVE_LANE_PX`], never fewer than [`WAVE_LANES`] (SR9071's picture on the default and small rows), never more than held.
pub fn lanes_shown(chans: usize, h: i64) -> usize {
    let room = (h.max(0) / WAVE_LANE_PX) as usize;
    chans.min(room.max(WAVE_LANES))
}

#[cfg(test)]
mod striawaveformlaneroom_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};

    struct Fixed(Peaks);
    impl PeakSource for Fixed {
        fn peaks(&self, _src: SourceId) -> Option<&Peaks> {
            Some(&self.0)
        }
        fn gain_q16(&self, _cdb: i32) -> i64 {
            65536
        }
    }

    fn table(buckets: Vec<u8>) -> Peaks {
        Peaks { per_sec: PEAKS_PER_SEC, buckets, chans: Vec::new(), lod: Vec::new() }
    }

    fn lanes(v: &[u8]) -> Peaks {
        Peaks { chans: v.iter().map(|&b| table(alloc::vec![b; 200])).collect(), ..table(alloc::vec![v.iter().copied().max().unwrap_or(0); 200]) }
    }

    fn one_clip(clip: Clip) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![clip];
        EditorState::new(tl)
    }

    /// The inked pixels of column `x` in rows `ya..yb` (STRIAWAVEFORMSTEREO's reading).
    fn inked(buf: &[u8], l: &Layout, x: i64, ya: i64, yb: i64) -> i64 {
        let b = clip_colour(0, Kind::Audio);
        let ink = [b[0] + WAVE_LIFT, b[1] + WAVE_LIFT, b[2] + WAVE_LIFT, 255];
        (ya..yb)
            .filter(|&y| {
                let i = (y as usize * l.w as usize + x as usize) * 4;
                buf[i..i + 4] == ink
            })
            .count() as i64
    }

    #[test]
    fn striawaveformlaneroom_tall_row_shows_every_lane() {
        let st = one_clip(Clip::new(SourceId(0), 0, 50, 0));
        let base = Layout::of(320, 240, &st);
        let tall = base.with_rows(Role::Whole, 64);
        let (y0, y1) = (tall.row_y(0) + 2, tall.row_y(0) + tall.row_h as i64 - 2);
        let h = y1 - y0;
        assert_eq!(h, 60, "the tall row's body");
        let eight = lanes(&[0, 0, 0, 0, 0, 0, 0, 255]);
        let buf = paint_in(&st, tall, Order::Rgba, None, None, Some(&Fixed(eight.clone())));
        let s7 = y0 + h * 7 / 8;
        let inside = inked(&buf, &tall, 160, s7, y1);
        assert!(inside > 0, "lane 7 inks its own strip on the tall row");
        assert_eq!(inked(&buf, &tall, 160, y0, s7), 0, "nothing above lane 7's strip");
        // the default row: lane 7 overlays the sixth strip, the picture of SR9071's folded lane 5
        let folded = lanes(&[0, 0, 0, 0, 0, 255]);
        let a = paint_in(&st, base, Order::Rgba, None, None, Some(&Fixed(eight)));
        let b = paint_in(&st, base, Order::Rgba, None, None, Some(&Fixed(folded)));
        assert_eq!(a, b, "default row: eight lanes paint as six with the rest folded into the sixth");
        std::println!("striawaveformlaneroom: tall body={h} lane 7 strip {s7}..{y1} inked={inside}");
    }

    #[test]
    fn striawaveformlaneroom_ten_lanes_and_room() {
        assert_eq!(WAVE_LANES_MAX, 10);
        let ch12: Vec<f32> = (0..4_800 * 12).map(|i| 0.05 * ((i % 12) + 1) as f32).collect();
        let p = peaks_of(48_000, 12, &ch12, PEAKS_PER_SEC);
        let want = |v: f32| (v * 255.0 + 0.5) as u8;
        assert_eq!(p.chans.len(), WAVE_LANES_MAX, "twelve channels keep ten lanes");
        assert!(p.chans[8].buckets.iter().all(|&b| b == want(0.05 * 9.0)), "lane 8 is channel 8");
        assert!(p.chans[9].buckets.iter().all(|&b| b == want(0.05 * 12.0)), "the tenth lane folds channels 9..12 by max |x|");
        let ch8: Vec<f32> = alloc::vec![0.5; 4_800 * 8];
        assert_eq!(peaks_of(48_000, 8, &ch8, PEAKS_PER_SEC).chans.len(), 8);
        assert_eq!(lanes_shown(8, 36), 6, "default body: six lanes");
        assert_eq!(lanes_shown(8, 20), 6, "small body: six lanes, as SR9071 paints");
        assert_eq!(lanes_shown(8, 60), 8, "tall body: every lane");
        assert_eq!(lanes_shown(10, 60), 10);
        assert_eq!(lanes_shown(2, 60), 2);
        assert_eq!(lanes_shown(1, 60), 1);
        std::println!("striawaveformlaneroom: 12 ch -> {} lanes, lane 9 = {}", p.chans.len(), p.chans[9].buckets[0]);
    }
}
// ---- STRIATRACKGAINDRAG (LEDGER SR9987): drag a track's gain badge (named tail block) ----
// NLE-TRACK-GAIN-DRAG (SR901's owed id). A press (no shift, no slip modifier) inside a track's painted gain badge (SR901's
// [`paint_track_gains`] box; [`track_gain_badge_rect`] is its rect by the painter's own expression) begins a
// [`DragKind::TrackGain`] from [`Drag::begin_grab`]'s first line, so both faces take it: the host through `Face::press_track_gain` (SR10043, first), the
// kernel Player through `edit_begin`. The pointer's y travel steps the gain by [`crate::editor::GAIN_STEP_CDB`] per
// [`TGAIN_DRAG_PX`] px (up is louder), from the track's gain at the press, clamped to the clip range; no snap, no guide. The
// release commits ONCE through `EditorState::set_track_gain_at` (one undo step, `drag track gain <+delta>`; the selection
// untouched; the same gain commits nothing). The note is the track gain words' line `track-gain: A1 -3.0 dB`
// ([`Drag::track_gain_note`]). For this kind `origin_tick` holds the gain at the press in centi-dB and `delta` the gain
// change, so the Player's `[nle] drag track-gain from= to=` line prints centi-dB, not ticks. A 0 dB track paints no badge,
// so it has nothing to grab (owed NLE-TRACK-GAIN-DRAG-ZERO). The painter is untouched.

/// STRIATRACKGAINDRAG (SR9987): pointer px per [`crate::editor::GAIN_STEP_CDB`] step of a track gain drag.
pub const TGAIN_DRAG_PX: f64 = 2.0;

/// STRIATRACKGAINDRAG (SR9987): track `row`'s gain badge `(x0, y0, x1, y1)` as [`paint_track_gains`] draws it; `None` at
/// 0 dB, for no such track, or a row past `l.rows` (a row above `l.row0` keeps its rect: the painter skips it and `begin_track_gain` searches from `row0`).
pub fn track_gain_badge_rect(l: &Layout, tl: &Timeline, row: usize) -> Option<(i64, i64, i64, i64)> {
    let tr = tl.tracks.get(row)?;
    if tr.gain_cdb == 0 || row >= l.rows {
        return None;
    }
    let y0 = l.row_y(row);
    let x = 2 + (BADGE + 2) * (tr.muted as i64 + tr.solo as i64);
    Some((x, y0 + 2, x + 3 + 4 * db_text(tr.gain_cdb).len() as i64, y0 + 2 + BADGE))
}

impl Drag {
    /// STRIATRACKGAINDRAG (SR9987): the track gain drag a press at `(x, y)` begins on a painted gain badge; `None` with
    /// `shift` or `slip`, off the canvas, or off every badge.
    pub fn begin_track_gain(st: &EditorState, l: Layout, x: f64, y: f64, shift: bool, slip: bool) -> Option<Drag> {
        if shift || slip || !l.on_canvas(x, y) {
            return None;
        }
        let tl = &st.timeline;
        let inside = |r: (i64, i64, i64, i64)| x >= r.0 as f64 && x < r.2 as f64 && y >= r.1 as f64 && y < r.3 as f64;
        let row = (l.row0..tl.tracks.len()).find(|&r| track_gain_badge_rect(&l, tl, r).is_some_and(inside))?;
        Some(Drag {
            kind: DragKind::TrackGain,
            track: row,
            idx: 0,
            // For a track gain drag `origin_tick` is the track's gain at the press, in centi-dB (not a tick).
            origin_tick: tl.tracks[row].gain_cdb as i64,
            layout: l,
            delta: 0,
            to_track: row,
            origin: (x, y),
            at: (x, y),
            snap: false,
            additive: false,
            toggle: false,
            guide: None,
            pct_guide: None,
            ripple: false,
            ripple_all: false,
            roll: false,
        })
    }
    /// STRIATRACKGAINDRAG (SR9987): the pointer at `(x, y)`: `delta` = the gain the y travel reaches (whole steps, rounded,
    /// clamped to the clip range) - the gain at the press.
    fn track_gain_update(&mut self, x: f64, y: f64) {
        self.at = (x, y);
        self.guide = None;
        let v = (self.origin.1 - y) / TGAIN_DRAG_PX;
        let steps = if v >= 0.0 { (v + 0.5) as i64 } else { (v - 0.5) as i64 };
        let g0 = self.origin_tick;
        let g = g0.saturating_add(steps.saturating_mul(crate::editor::GAIN_STEP_CDB as i64));
        self.delta = g.clamp(crate::GAIN_MIN_CDB as i64, crate::GAIN_MAX_CDB as i64) - g0;
    }
    /// STRIATRACKGAINDRAG (SR9987): the drag's ONE commit: the gain at the press + `delta` on its track.
    fn finish_track_gain(&self, st: &mut EditorState) -> Result<(), EditError> {
        st.set_track_gain_at(self.track, (self.origin_tick + self.delta) as i32)
    }
    /// STRIATRACKGAINDRAG (SR9987): `track-gain: <track> <dB> dB` of the gain the drag lands; `None` for another kind or a
    /// drag that has not moved.
    pub fn track_gain_note(&self, tl: &Timeline) -> Option<alloc::string::String> {
        if self.kind != DragKind::TrackGain || !self.moved() {
            return None;
        }
        Some(alloc::format!("track-gain: {} {} dB", tl.track_name(self.track)?, db_text((self.origin_tick + self.delta) as i32)))
    }
}

#[cfg(test)]
mod striatrackgaindrag_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// Two audio tracks, a clip on each, A2 at -6 dB; the whole 320x120 layout.
    fn st() -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for _ in 0..2 {
            let t = tl.add_track(Kind::Audio);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        let tl = tl.set_track_gain(1, -600).unwrap();
        let st = EditorState::new(tl);
        let l = Layout::of(320, 120, &st);
        (st, l)
    }

    /// M3: the rect is the painted box: its corners are TGAIN, the pixel past its right edge is not; none at 0 dB.
    #[test]
    fn striatrackgaindrag_rect_is_the_painted_badge() {
        let (st, l) = st();
        let (x0, y0, x1, y1) = track_gain_badge_rect(&l, &st.timeline, 1).unwrap();
        let px = paint_in(&st, l, Order::Rgba, None, None, None);
        let at = |x: i64, y: i64| -> [u8; 4] {
            let i = (y as usize * 320 + x as usize) * 4;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        assert_eq!((at(x0, y0), at(x1 - 1, y1 - 1)), (TGAIN, TGAIN));
        assert_ne!(at(x1, y0), TGAIN);
        assert_eq!(track_gain_badge_rect(&l, &st.timeline, 0), None, "0 dB: no badge");
    }

    /// M3: a press on A2's badge begins TrackGain holding -600; on the 0 dB row's same spot, or with shift, it does not.
    #[test]
    fn striatrackgaindrag_begin_on_badge_only() {
        let (mut st, l) = st();
        let (x, y) = (4.0, l.row_y(1) as f64 + 4.0);
        let Some(Grab::Drag(d)) = Drag::begin_grab(&mut st, l, x, y, false, false, false) else { panic!("no grab") };
        assert_eq!((d.kind, d.track, d.origin_tick, d.snap), (DragKind::TrackGain, 1, -600, false));
        let y0 = l.row_y(0) as f64 + 4.0;
        assert!(!matches!(Drag::begin_grab(&mut st, l, x, y0, false, false, false), Some(Grab::Drag(Drag { kind: DragKind::TrackGain, .. }))));
        assert!(!matches!(Drag::begin_grab(&mut st, l, x, y, true, false, false), Some(Grab::Drag(Drag { kind: DragKind::TrackGain, .. }))));
    }

    /// M3: 6 px up is +3 dB, 6 px down -3 dB, a long way up clamps at GAIN_MAX_CDB; the release is ONE commit, undo puts
    /// -6 dB back; the note and the words name it.
    #[test]
    fn striatrackgaindrag_update_finish_note() {
        let (mut st, l) = st();
        let (x, y) = (4.0, l.row_y(1) as f64 + 4.0);
        let Some(Grab::Drag(mut d)) = Drag::begin_grab(&mut st, l, x, y, false, false, false) else { panic!("no grab") };
        assert_eq!(d.track_gain_note(&st.timeline), None, "not moved");
        d.update(&st, x, y - 6.0);
        assert_eq!(d.delta, 300);
        d.update(&st, x, y + 6.0);
        assert_eq!(d.delta, -300);
        d.update(&st, x, y - 1.0e6);
        assert_eq!(d.delta, crate::GAIN_MAX_CDB as i64 + 600);
        d.update(&st, x, y - 6.0);
        assert_eq!(d.track_gain_note(&st.timeline).as_deref(), Some("track-gain: A2 -3.0 dB"));
        assert_eq!(d.finish_note(&st, &note_ticks).as_deref(), Some("track-gain: A2 -3.0 dB"));
        assert_eq!((d.kind.word(), d.kind.drag_word()), (Some("drag track gain"), "track-gain"));
        let sel = st.selection;
        d.finish(&mut st).unwrap();
        assert_eq!((st.timeline.tracks[1].gain_cdb, st.undo_depth(), st.selection), (-300, 1, sel));
        assert!(st.undo());
        assert_eq!(st.timeline.tracks[1].gain_cdb, -600);
    }
}
// ---- STRIACLIPGAINDRAG (LEDGER SR9982): drag the selected audio clip's gain line (named tail block) ----
// handlers.md §5 NLE5b NLE-CLIP-GAIN-DRAG (SR838's owed id). A selected AUDIO clip (any envelope: SR10002) whose gain line
// [`paint_gain_fades`] paints (a gain off unity or a fade: the painter's own condition) takes a press within [`ENV_GRAB`]
// px of that line's row (`gain_y` on SR9082's [`gain_env_rows`]), outside the two trim-handle zones: [`Drag::begin_gain_env`]
// (so [`Drag::begin_grab`], both faces) begins the existing `DragKind::GainEnv` on it, and [`Drag::finish_gain_env`] commits
// ONE `EditorState::set_selected_gain` of [`Drag::gain_line_landing`]: the dB under the moved row ([`gain_cdb_at`]),
// clamped to `GAIN_MIN_CDB..=GAIN_MAX_CDB`; no vertical travel commits nothing. The envelope is untouched. A unity clip
// with no fade paints no line and takes no press (owed NLE-CLIP-GAIN-DRAG-UNITY); a clip with an envelope keeps SR9082's
// rules where its own grab takes the press (NLE-CLIP-GAIN-DRAG-ENV BUILT by SR10002: elsewhere its flat line drags the gain). The undo entry reads `drag gain <dB> dB` (NLE-CLIP-GAIN-DRAG-WORD BUILT by SR9994: `Drag::word_in`).

/// STRIACLIPGAINDRAG (SR9982): a press at `(x, y)` on `clip`'s painted gain line on row `row` (see the block comment);
/// `None` for a press [`env_grab`] takes (SR10002), a clip whose line is not painted, a press in a trim-handle zone or off the line.
pub fn gain_line_grab(l: &Layout, row: usize, clip: &crate::Clip, x: f64, y: f64) -> Option<()> {
    if env_grab(l, row, clip, x, y).is_some() || (clip.gain_cdb == 0 && clip.fade_in <= 0 && clip.fade_out <= 0) { // STRIACLIPGAINDRAGENV (SR10002): an enveloped clip's flat line too, the envelope's own grab first (file tail)
        return None;
    }
    let (top, bottom) = gain_env_rows(l, row);
    if bottom - top < 1 {
        return None;
    }
    let (x0, x1, hw) = (l.x_of(clip.at) as f64, l.x_of(clip.end()) as f64, HANDLE_W as f64);
    if x < x0 + hw || x >= x1 - hw {
        return None;
    }
    ((gain_y(clip.gain_cdb, top, bottom) as f64 - y).abs() <= ENV_GRAB).then_some(())
}

impl Drag {
    /// STRIACLIPGAINDRAG (SR9982): the gain a gain line drag lands at (the clip's own gain while the pointer's y is
    /// unchanged); `None` when this `GainEnv` drag was not begun on the gain line (the envelope drag's road), `Err` when
    /// the clip at `(track, idx)` is gone.
    pub fn gain_line_landing(&self, st: &EditorState) -> Option<Result<i32, EditError>> {
        let Some(c) = st.timeline.tracks.get(self.track).and_then(|t| t.clips.get(self.idx)) else {
            return Some(Err(EditError::NoClip));
        };
        gain_line_grab(&self.layout, self.track, c, self.origin.0, self.origin.1)?;
        let dy = (self.at.1 - self.origin.1) as i64;
        if dy == 0 {
            return Some(Ok(c.gain_cdb));
        }
        let (top, bottom) = gain_env_rows(&self.layout, self.track);
        Some(Ok(gain_cdb_at(gain_y(c.gain_cdb, top, bottom) + dy, top, bottom).max(crate::GAIN_MIN_CDB).min(crate::GAIN_MAX_CDB)))
    }
}

#[cfg(test)]
mod striaclipgaindrag_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, GainEnv};

    /// One track of `kind`, `clip` on it (selected when `select`), the tracks band of a 320x56 canvas (rows 18..=53).
    fn st(kind: Kind, clip: Clip, select: bool) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = alloc::vec![clip];
        let mut st = EditorState::new(tl);
        if select {
            st.select(0, 0).unwrap();
        }
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// A 0..20 at 0 with gain `cdb`.
    fn gained(cdb: i32) -> Clip {
        Clip { gain_cdb: cdb, ..Clip::new(crate::SourceId(0), 0, 20, 0) }
    }

    /// The press point over tick `t` of `clip`'s flat gain line (row 0).
    fn on_gain_line(l: &Layout, clip: &Clip, t: i64) -> (f64, f64) {
        let (top, bottom) = gain_env_rows(l, 0);
        (l.x_of(t) as f64 + 0.5, gain_y(clip.gain_cdb, top, bottom) as f64 + 0.5)
    }

    /// M3: a press on a -6 dB clip's line begins GainEnv; a faded unity clip's line (mid-height) too; none 4 px off, on a
    /// unity clip with no fade, an unselected clip, a video clip, the in handle's zone, or where an envelope's curve takes the press.
    #[test]
    fn striaclipgaindrag_grab() {
        let c = gained(-600);
        let (s, l) = st(Kind::Audio, c, true);
        let (x, y) = on_gain_line(&l, &c, 10);
        let d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        assert_eq!((d.kind, d.track, d.idx, d.snap), (DragKind::GainEnv, 0, 0, false));
        assert!(Drag::begin_gain_env(&s, l, x, y + 4.0).is_none(), "off the line");
        let (hx, hy) = on_gain_line(&l, &c, 0);
        assert!(Drag::begin_gain_env(&s, l, hx, hy).is_none(), "the in handle's zone");
        let faded = Clip { fade_in: 5, ..gained(0) };
        let (s2, l2) = st(Kind::Audio, faded, true);
        let (fx, fy) = on_gain_line(&l2, &faded, 10);
        assert!(Drag::begin_gain_env(&s2, l2, fx, fy).is_some(), "a faded unity clip's line");
        let plain = gained(0);
        let (s3, l3) = st(Kind::Audio, plain, true);
        let (px, py) = on_gain_line(&l3, &plain, 10);
        assert!(Drag::begin_gain_env(&s3, l3, px, py).is_none(), "a unity clip with no fade paints no line");
        let (s4, l4) = st(Kind::Audio, c, false);
        assert!(Drag::begin_gain_env(&s4, l4, x, y).is_none(), "unselected");
        let (s5, l5) = st(Kind::Video, c, true);
        assert!(Drag::begin_gain_env(&s5, l5, x, y).is_none(), "video");
        let enveloped = Clip { gain_env: GainEnv::EMPTY.with(4, -1200).unwrap(), ..c };
        assert!(gain_line_grab(&l, 0, &enveloped, x, y).is_none(), "the envelope's curve 1 px off takes the press first (SR10002)");
        std::println!("striaclipgaindrag: -6 dB line and a faded unity line grab; off / unity / unselected / video / handle / envelope do not");
    }

    /// M3: dragged 5 px up the gain lands at the moved row's dB, ONE undo step, the envelope still empty, the preview showing
    /// it; no vertical travel commits nothing; dragged far up it clamps at GAIN_MAX_CDB.
    #[test]
    fn striaclipgaindrag_landing_one_undo() {
        let c = gained(-600);
        let (mut s, l) = st(Kind::Audio, c, true);
        let tl0 = s.timeline.clone();
        let (top, bottom) = gain_env_rows(&l, 0);
        let v = gain_cdb_at(gain_y(-600, top, bottom) - 5, top, bottom);
        assert_ne!(v, -600);
        let (x, y) = on_gain_line(&l, &c, 10);
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x, y - 5.0);
        assert_eq!(d.gain_line_landing(&s), Some(Ok(v)));
        assert!(d.moved() && d.shown(&s).is_some_and(|p| p.timeline.tracks[0].clips[0].gain_cdb == v), "the preview");
        d.finish(&mut s).unwrap();
        let got = s.timeline.tracks[0].clips[0];
        assert_eq!((got.gain_cdb, got.gain_env.is_empty(), s.undo_depth()), (v, true, 1));
        s.undo();
        assert_eq!(s.timeline, tl0);
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x + 2.0 * l.zoom as f64, y);
        d.finish(&mut s).unwrap();
        assert_eq!((&s.timeline, s.undo_depth()), (&tl0, 0), "no vertical travel commits nothing");
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x, -100.0);
        d.finish(&mut s).unwrap();
        assert_eq!((s.timeline.tracks[0].clips[0].gain_cdb, s.undo_depth()), (crate::GAIN_MAX_CDB, 1), "clamped at the top");
        std::println!("striaclipgaindrag: -600 up 5 px -> {v}, one undo; still -> nothing; far up -> {}", crate::GAIN_MAX_CDB);
    }

    /// M3: both faces' press order (`begin_grab`) takes the gain line as a GainEnv drag; with Shift it does not.
    #[test]
    fn striaclipgaindrag_begin_grab() {
        let c = gained(-600);
        let (mut s, l) = st(Kind::Audio, c, true);
        let (x, y) = on_gain_line(&l, &c, 10);
        assert!(matches!(Drag::begin_grab(&mut s, l, x, y, false, false, false), Some(Grab::Drag(d)) if d.kind == DragKind::GainEnv));
        assert!(Drag::begin_grab(&mut s, l, x, y, true, false, false).is_none(), "Shift: begin_with's");
        std::println!("striaclipgaindrag: begin_grab plain -> GainEnv, Shift -> None");
    }
}
// ---- STRIACLIPGAINDRAGWORD (LEDGER SR9994): a gain line drag's undo entry names its gain (named tail block) ----
// handlers.md §5 NLE5b NLE-CLIP-GAIN-DRAG-WORD (SR9982's owed id). [`Drag::word`] takes no state, so a gain line drag
// (SR9982's second case of `DragKind::GainEnv`) was named by its kind and tick delta: `drag gain point +0`. [`Drag::finish`]
// (both faces and the kernel Player) now arms [`Drag::word_in`]: for a gain line drag the gain it commits, read through
// SR9982's [`Drag::gain_line_landing`] on the pre-commit state and written by THE dB rule [`db_text`] with its unit
// (`drag gain -5.0 dB`, as the face's note `gain -5.0 dB`; at most 19 bytes, `drag gain -144.0 dB`, inside `WORD_MAX`);
// every other drag (an envelope point drag included) keeps [`Drag::word`]'s word. A click with no travel commits nothing,
// so no entry is named.

impl Drag {
    /// STRIACLIPGAINDRAGWORD (SR9994): the word [`Drag::finish`] names its undo entry with: `drag gain <dB> dB` for a gain
    /// line drag (the gain [`Drag::gain_line_landing`] lands at), else [`Drag::word`]'s.
    pub fn word_in(&self, st: &EditorState) -> Option<alloc::string::String> {
        if self.kind == DragKind::GainEnv {
            if let Some(Ok(v)) = self.gain_line_landing(st) {
                return Some(alloc::format!("drag gain {} dB", db_text(v)));
            }
        }
        self.word()
    }
}

#[cfg(test)]
mod striaclipgaindragword_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, GainEnv};

    /// One audio track with `clip` (0..20 at 0) selected, the tracks band of a 320x56 canvas.
    fn st(clip: Clip) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![clip];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// A -6 dB clip, its state, and a press point on its painted gain line over tick 10.
    fn minus6() -> (Clip, EditorState, Layout, f64, f64) {
        let c = Clip { gain_cdb: -600, ..Clip::new(crate::SourceId(0), 0, 20, 0) };
        let (s, l) = st(c);
        let (top, bottom) = gain_env_rows(&l, 0);
        let (x, y) = (l.x_of(10) as f64 + 0.5, gain_y(-600, top, bottom) as f64 + 0.5);
        (c, s, l, x, y)
    }

    /// M3: dragged 5 px up the gain line drag's word is `drag gain <landing> dB`; the same drag as a move keeps
    /// `Drag::word`'s; where the envelope's curve takes the press (not a gain line drag) it stays `drag gain point`.
    #[test]
    fn striaclipgaindragword_word() {
        let (c, s, l, x, y) = minus6();
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x, y - 5.0);
        let v = match d.gain_line_landing(&s) {
            Some(Ok(v)) => v,
            other => panic!("not a gain line drag: {other:?}"),
        };
        let w = alloc::format!("drag gain {} dB", db_text(v));
        assert_eq!(d.word_in(&s).as_deref(), Some(w.as_str()));
        let mv = Drag { kind: DragKind::Move, ..d };
        assert_eq!(mv.word_in(&s), mv.word(), "a move keeps Drag::word");
        let enveloped = Clip { gain_env: GainEnv::EMPTY.with(4, -1200).unwrap(), ..c };
        let (se, _) = st(enveloped);
        assert_eq!(d.word_in(&se), d.word(), "the envelope's grab (its curve 1 px off) keeps Drag::word (SR10002)");
        assert!(d.word_in(&se).is_some_and(|w| w.starts_with("drag gain point")));
        assert!(alloc::format!("drag gain {} dB", db_text(crate::GAIN_MIN_CDB)).len() <= crate::editor::WORD_MAX);
        std::println!("striaclipgaindragword: -6 dB up 5 px -> {w}; move / envelope keep Drag::word");
    }

    /// M3: the release names the ONE undo entry `drag gain <dB> dB`; a click with no travel names nothing.
    #[test]
    fn striaclipgaindragword_history() {
        let (_, mut s, l, x, y) = minus6();
        let d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.finish(&mut s).unwrap();
        assert_eq!((s.undo_depth(), s.history(1).len()), (0, 0), "a click names nothing");
        let mut d2 = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d2.update(&s, x, y - 5.0);
        let w = d2.word_in(&s).unwrap();
        d2.finish(&mut s).unwrap();
        assert_eq!(s.history(1), alloc::vec![(1, Some(w.as_str()))]);
        assert!(w.starts_with("drag gain ") && w.ends_with(" dB") && !w.contains("point"));
        std::println!("striaclipgaindragword: history -> {w}");
    }
}
// ---- STRIACLIPGAINDRAGENV (LEDGER SR10002): the flat gain line of an enveloped clip drags its gain (named tail block) ----
// handlers.md §5 NLE5b NLE-CLIP-GAIN-DRAG-ENV (SR9982's owed id). [`paint_gain_fades`] paints the flat line at the clip
// gain whatever the envelope, and SR9047 makes every envelope point an OFFSET of that gain (heard = `gain_cdb +
// gain_env.at(s)`). So SR9982's own drag reaches that line on an enveloped clip too: [`gain_line_grab`] now refuses only
// a press [`env_grab`] takes (the envelope's grab stays FIRST: where the curve lies within [`ENV_GRAB`] px of the flat
// line the press adds or moves a point, unchanged), and the release is SR9982's ONE `set_selected_gain` of
// [`Drag::gain_line_landing`], the points untouched, so the flat line and the whole curve move together. No new fn:
// [`Drag::begin_gain_env`], [`Drag::finish_gain_env`] and [`Drag::word_in`] take it as they are.

#[cfg(test)]
mod striaclipgaindragenv_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, GainEnv};

    /// One audio track with `clip` selected, the tracks band of a 320x56 canvas.
    fn st(clip: Clip) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![clip];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        (st, l)
    }

    /// A 0..20 at 0, gain `cdb`, envelope `env`.
    fn enveloped(cdb: i32, env: GainEnv) -> Clip {
        Clip { gain_cdb: cdb, gain_env: env, ..Clip::new(crate::SourceId(0), 0, 20, 0) }
    }

    /// The press point over tick `t` of `clip`'s FLAT gain line (row 0).
    fn on_flat_line(l: &Layout, clip: &Clip, t: i64) -> (f64, f64) {
        let (top, bottom) = gain_env_rows(l, 0);
        (l.x_of(t) as f64 + 0.5, gain_y(clip.gain_cdb, top, bottom) as f64 + 0.5)
    }

    /// M3: a -6 dB clip with points (4, +18 dB), (16, +12 dB): its curve lies far above the flat line, so a press on the
    /// flat line at tick 10 is SR9982's gain line drag; 5 px up it lands at the moved row's dB, ONE undo step named
    /// `drag gain <dB> dB`, the points byte-identical and the heard gain moving with it; undo restores.
    #[test]
    fn striaclipgaindragenv_flat_line_drags_gain() {
        let env = GainEnv::EMPTY.with(4, 1800).unwrap().with(16, 1200).unwrap();
        let c = enveloped(-600, env);
        let (mut s, l) = st(c);
        let tl0 = s.timeline.clone();
        let (top, bottom) = gain_env_rows(&l, 0);
        assert!((gain_y(-600 + env.at(10), top, bottom) - gain_y(-600, top, bottom)).abs() > ENV_GRAB as i64, "the curve is far");
        let (x, y) = on_flat_line(&l, &c, 10);
        assert!(env_grab(&l, 0, &c, x, y).is_none() && gain_line_grab(&l, 0, &c, x, y).is_some());
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        assert_eq!(d.kind, DragKind::GainEnv);
        d.update(&s, x, y - 5.0);
        let v = gain_cdb_at(gain_y(-600, top, bottom) - 5, top, bottom);
        assert_ne!(v, -600);
        assert_eq!(d.gain_line_landing(&s), Some(Ok(v)));
        let w = alloc::format!("drag gain {} dB", db_text(v));
        assert_eq!(d.word_in(&s).as_deref(), Some(w.as_str()));
        d.finish(&mut s).unwrap();
        let got = s.timeline.tracks[0].clips[0];
        assert_eq!((got.gain_cdb, got.gain_env, s.undo_depth()), (v, env, 1));
        assert_eq!((got.gain_cdb + got.gain_env.at(4), got.gain_cdb + got.gain_env.at(16)), (v + 1800, v + 1200), "the curve rides");
        assert_eq!(s.history(1), alloc::vec![(1, Some(w.as_str()))]);
        s.undo();
        assert_eq!(s.timeline, tl0);
        std::println!("striaclipgaindragenv: enveloped -6 dB flat line up 5 px -> {w}, points kept, one undo");
    }

    /// M3: the hand-worked example (-6 dB, points (4, -12 dB), (12, 0 dB)): in this 36-row body the curve at tick 10
    /// (heard -9 dB) sits on the flat line's row, so the envelope's grab is first: the drag adds a point and the gain
    /// stays -6 dB.
    #[test]
    fn striaclipgaindragenv_curve_grab_first() {
        let env = GainEnv::EMPTY.with(4, -1200).unwrap().with(12, 0).unwrap();
        let c = enveloped(-600, env);
        let (mut s, l) = st(c);
        let (top, bottom) = gain_env_rows(&l, 0);
        assert!((gain_y(-600 + env.at(10), top, bottom) - gain_y(-600, top, bottom)).abs() <= ENV_GRAB as i64, "the curve is near");
        let (x, y) = on_flat_line(&l, &c, 10);
        assert!(env_grab(&l, 0, &c, x, y).is_some() && gain_line_grab(&l, 0, &c, x, y).is_none());
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x, y - 5.0);
        assert_eq!(d.gain_line_landing(&s), None, "the envelope drag's road");
        d.finish(&mut s).unwrap();
        let got = s.timeline.tracks[0].clips[0];
        assert_eq!((got.gain_cdb, got.gain_env.points().len(), s.undo_depth()), (-600, 3, 1));
        std::println!("striaclipgaindragenv: curve on the flat line -> a point added, gain kept");
    }

    /// M3: the release's commit on the hand-worked example: `set_selected_gain(+3 dB)` keeps the points, so the heard
    /// gain is -9 dB at source tick 4 and +3 dB at 12 (was -18 and -6).
    #[test]
    fn striaclipgaindragenv_example_rides() {
        let env = GainEnv::EMPTY.with(4, -1200).unwrap().with(12, 0).unwrap();
        let (mut s, _) = st(enveloped(-600, env));
        let c = s.selected().unwrap();
        assert_eq!((c.gain_cdb + c.gain_env.at(4), c.gain_cdb + c.gain_env.at(12)), (-1800, -600));
        s.set_selected_gain(300).unwrap();
        let c = s.selected().unwrap();
        assert_eq!((c.gain_env, c.gain_cdb + c.gain_env.at(4), c.gain_cdb + c.gain_env.at(12)), (env, -900, 300));
        std::println!("striaclipgaindragenv: -6 -> +3 dB: heard -9.0 at 4, +3.0 at 12");
    }
}
// ---- STRIAOPACITYRATEFOLD (LEDGER SR9972): the opacity point drag on a rated clip (named tail block) ----
// The drag's four point ticks (`key_grab`, `opacity_key_landing`, `snap_opacity_key`, `opacity_key_note`) read
// `Clip::key_at` / `Clip::key_tick`, so a press on the painted square of a rated or reversed clip grabs it and a drag moves
// it on the timeline at the clip's rate and direction. At 1x forward every tick is the old one.

#[cfg(test)]
mod striaopacityratefold_tests {
    use super::*;
    use crate::{Clip, OpacityKeys};

    /// 2x A 0..20 at 0 (ticks 0..10) with points (4, 20 %) and (16, 80 %): the 20 % point paints at `key_at(4)` = 2, a press
    /// there grabs it (the 1x rule read tick 4 and found no point at source 2), and a drag of +1 tick lands on source
    /// `key_tick(3)` = 6, the note naming tick 3 (hand-worked; written, not run).
    #[test]
    fn striaopacityratefold_grab_and_drag_at_2x() {
        let k = OpacityKeys::NONE.with(4, 20).unwrap().with(16, 80).unwrap();
        let c = Clip::new(crate::SourceId(0), 0, 20, 0).with_opacity_keys(k).at_rate(0x2_0000);
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![c];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        assert_eq!((c.end(), c.key_at(4), c.key_at(16)), (10, 2, 8));
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        let (x, y) = (l.x_of(2) as f64 + 0.5, key_y(y0, y1, 20) as f64 + 0.5);
        assert_eq!(key_grab(&l, 0, &c, x, y), Some((4, true)), "the painted square grabs its point");
        let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
        d.update(&s, x + l.zoom as f64, y);
        assert_eq!(d.delta, 1);
        let (keys, s1, p) = d.opacity_key_landing(&s).unwrap();
        assert_eq!((s1, p), (6, 20), "one timeline tick at 2x is two source ticks");
        assert_eq!(keys.iter().collect::<alloc::vec::Vec<_>>(), alloc::vec![(6, 20), (16, 80)]);
        assert_eq!(d.opacity_key_note(&s, &note_ticks).as_deref(), Some(alloc::format!("opacity key: 20 % at {}", note_ticks(3)).as_str()));
        d.finish(&mut s).unwrap();
        assert_eq!(s.undo_depth(), 1, "ONE undo step");
    }
}
// ---- STRIARATELANDINGZERO (LEDGER SR10037): an opacity point pressed with no travel stays put (named tail block) ----
// `opacity_key_landing` reads `Clip::key_moved` (lib.rs tail): a press with no travel on a point on a source tick a fast
// clip skips lands on the point itself, so the release commits nothing, as the SR9113 block comment says.

#[cfg(test)]
mod striaratelandingzero_tests {
    use super::*;
    use crate::{Clip, OpacityKeys};

    /// 2x A 0..20 at 0 (ticks 0..10, tick t plays source 2t) with points (5, 20 %) and (16, 80 %): source 5 is skipped,
    /// painted at `key_at(5)` = 3, which plays 6. A press there with no travel lands on 5 (before: `key_tick(3)` = 6) and
    /// the release makes no undo step; a drag of +1 tick still lands on `key_tick(4)` = 8 (hand-worked; written, not run).
    #[test]
    fn striaratelandingzero_opacity_press_no_travel() {
        let k = OpacityKeys::NONE.with(5, 20).unwrap().with(16, 80).unwrap();
        let c = Clip::new(crate::SourceId(0), 0, 20, 0).with_opacity_keys(k).at_rate(0x2_0000);
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![c];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        assert_eq!((c.key_at(5), c.key_tick(3), c.key_moved(5, 0)), (3, 6, 5), "the skipped point and its old landing");
        let (y0, y1) = (l.row_y(0), l.row_y(0) + ROW_H as i64);
        let (x, y) = (l.x_of(3) as f64 + 0.5, key_y(y0, y1, 20) as f64 + 0.5);
        assert_eq!(key_grab(&l, 0, &c, x, y), Some((5, true)), "the painted square grabs its point");
        let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
        d.update(&s, x, y);
        assert_eq!(d.delta, 0);
        let (keys, s1, p) = d.opacity_key_landing(&s).unwrap();
        assert_eq!((s1, p), (5, 20), "no travel, no move");
        assert_eq!(keys.iter().collect::<alloc::vec::Vec<_>>(), alloc::vec![(5, 20), (16, 80)]);
        d.finish(&mut s).unwrap();
        assert_eq!(s.undo_depth(), 0, "the same points commit nothing");
        let mut d = Drag::begin_opacity_key(&s, l, x, y).unwrap();
        d.update(&s, x + l.zoom as f64, y);
        assert_eq!(d.delta, 1);
        assert_eq!(d.opacity_key_landing(&s).unwrap().1, 8, "+1 tick at 2x is unchanged: key_tick(4) = 8");
    }
}
// ---- STRIAGAINENVRATE (LEDGER SR10009): the envelope's paint, press, landing and snap through the clip's clock (named tail block) ----
// The envelope column reads `key_tick` of its tick, a dot paints and is grabbed at `key_at` of its source tick, a line
// press grabs `key_tick` of the pressed tick, the landing moves the point by the timeline delta through the pair
// (`key_tick(key_at(s0) + delta)`, the opacity point landing's shape, SR9972) and the snap aims from `key_at(s0)`. At 1x
// forward each is the old `at + (s - src_in)` shift, so every golden is the same.

#[cfg(test)]
mod striagainenvrate_tests {
    use super::*;
    use crate::{Clip, GainEnv};

    /// Hand-worked: the SR9082 shape (A 0..20 at 0, points (4, -12 dB) and (16, 0 dB)) at 2x: the point on source 4
    /// shows at tick 2; a press there grabs it, and a drag of +1 tick lands it on `key_tick(3)` = 6 at its own offset,
    /// ONE undo step (written, not run).
    #[test]
    fn striagainenvrate_drag_on_a_2x_clip() {
        let e = GainEnv::EMPTY.with(4, -1200).unwrap().with(16, 0).unwrap();
        let c = Clip { gain_env: e, ..Clip::new(crate::SourceId(0), 0, 20, 0) }.at_rate(0x2_0000);
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![c];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        assert_eq!((c.key_at(4), c.key_tick(2)), (2, 4));
        let (top, bottom) = gain_env_rows(&l, 0);
        let (x, y) = (l.x_of(c.key_at(4)) as f64 + 0.5, gain_y(c.gain_cdb + c.gain_env.at(4), top, bottom) as f64 + 0.5);
        assert_eq!(env_grab(&l, 0, &c, x, y), Some((4, true)), "the dot under its played tick");
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x + l.zoom as f64, y);
        assert_eq!(d.delta, 1);
        d.finish(&mut s).unwrap();
        assert_eq!((s.timeline.tracks[0].clips[0].gain_env.points(), s.undo_depth()), (&[(6, -1200), (16, 0)][..], 1));
    }
}
// ---- STRIARATELANDINGZEROGAIN (LEDGER SR10048): a gain point pressed with no travel stays put (named tail block) ----
// On this branch the gain envelope landing (`gain_env_landing`) is built on `Clip::key_moved` (SR10037's fn, copied into the
// lib.rs tail): a press, a vertical-only drag or a snap back onto its own tick keeps a skipped point's source tick.

#[cfg(test)]
mod striaratelandingzerogain_tests {
    use super::*;
    use crate::{Clip, GainEnv};

    /// One audio track holding `c`, selected, and the tracks band of a 320x56 canvas.
    fn st(c: Clip) -> (EditorState, Layout) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![c];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &s);
        (s, l)
    }

    /// 2x A 0..20 at 0 (tick t plays source 2t) with points (5, -12 dB) and (16, 0 dB): source 5 is skipped, its dot
    /// paints at `key_at(5)` = 3, which plays 6. A press there with no travel lands on 5 (before: `key_tick(3)` = 6) and
    /// the release makes no undo step; a drag of +1 tick still lands on `key_tick(4)` = 8 (hand-worked; written, not run).
    #[test]
    fn striaratelandingzerogain_press_no_travel() {
        let e = GainEnv::EMPTY.with(5, -1200).unwrap().with(16, 0).unwrap();
        let c = Clip { gain_env: e, ..Clip::new(crate::SourceId(0), 0, 20, 0) }.at_rate(0x2_0000);
        let (mut s, l) = st(c);
        assert_eq!((c.key_at(5), c.key_tick(3), c.key_moved(5, 0)), (3, 6, 5), "the skipped point and its old landing");
        let (top, bottom) = gain_env_rows(&l, 0);
        let (x, y) = (l.x_of(3) as f64 + 0.5, gain_y(c.gain_cdb + c.gain_env.at(5), top, bottom) as f64 + 0.5);
        assert_eq!(env_grab(&l, 0, &c, x, y), Some((5, true)), "the dot under its first played tick");
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x, y);
        assert_eq!(d.delta, 0);
        let (env, s1, v) = d.gain_env_landing(&s).unwrap();
        assert_eq!((s1, v), (5, -1200), "no travel, no move");
        assert_eq!(env.points(), &[(5, -1200), (16, 0)][..]);
        d.finish(&mut s).unwrap();
        assert_eq!(s.undo_depth(), 0, "the same envelope commits nothing");
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x + l.zoom as f64, y);
        assert_eq!(d.delta, 1);
        assert_eq!(d.gain_env_landing(&s).unwrap().1, 8, "+1 tick at 2x is unchanged: key_tick(4) = 8");
        d.finish(&mut s).unwrap();
        assert_eq!((s.timeline.tracks[0].clips[0].gain_env.points(), s.undo_depth()), (&[(8, -1200), (16, 0)][..], 1));
    }

    /// Reversed 2x A 0..20 at 0 (tick t plays source 19 - 2t) with points (4, 0 dB) and (14, -6 dB): source 14 is
    /// skipped, its dot paints at `key_at(14)` = 3, which plays 13. A press there with no travel lands on 14 (before: 13)
    /// and commits nothing (hand-worked; written, not run).
    #[test]
    fn striaratelandingzerogain_reversed_press_no_travel() {
        let e = GainEnv::EMPTY.with(4, 0).unwrap().with(14, -600).unwrap();
        let c = Clip { gain_env: e, ..Clip::new(crate::SourceId(0), 0, 20, 0) }.at_rate(0x2_0000).reversed(true);
        let (mut s, l) = st(c);
        assert_eq!((c.key_at(14), c.key_tick(3), c.key_moved(14, 0)), (3, 13, 14), "the skipped point and its old landing");
        let (top, bottom) = gain_env_rows(&l, 0);
        let (x, y) = (l.x_of(3) as f64 + 0.5, gain_y(c.gain_cdb + c.gain_env.at(14), top, bottom) as f64 + 0.5);
        assert_eq!(env_grab(&l, 0, &c, x, y), Some((14, true)));
        let mut d = Drag::begin_gain_env(&s, l, x, y).unwrap();
        d.update(&s, x, y);
        assert_eq!(d.delta, 0);
        assert_eq!(d.gain_env_landing(&s).unwrap().1, 14, "no travel, no move");
        d.finish(&mut s).unwrap();
        assert_eq!((s.timeline.tracks[0].clips[0].gain_env.points(), s.undo_depth()), (&[(4, 0), (14, -600)][..], 0));
    }
}

// ---- STRIASEQHOLESUPFAIL (LEDGER SR9858): a tick no file serves (named tail block) ----
// A marked tick whose hold finds no usable file anywhere in its reel (down and up) carries [`TickMark::unserved`]: its bar
// keeps its kind ([`SEQ_HOLE`] missing, [`SEQ_SKIP`] skipped) and the 2 px cap over it is [`SEQ_UNSERVED`] (forward and
// unserved never meet: an unserved tick is served by no file). Unserved false (every mark before this arc): no change.

/// STRIASEQHOLESUPFAIL (LEDGER SR9858): the cap colour over the bar of a tick no usable file serves (the render refuses it).
pub const SEQ_UNSERVED: [u8; 4] = [0xe0, 0x10, 0x10, 255];

#[cfg(test)]
mod tick_unserved_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// STRIASEQHOLESUPFAIL (SR9858) M3: an unserved missing mark paints SEQ_HOLE in the bar and SEQ_UNSERVED in the 2 px cap; an
    /// unserved skipped mark paints SEQ_SKIP in the bar and the same cap; no pixel outside changes.
    #[test]
    fn striaseqholesupfail_unserved_cap_inks() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let base = paint_in(&st, l, Order::Rgba, None, None, None);
        let (x0, x1) = (l.x_of(3), l.x_of(3) + (l.zoom as i64).max(1));
        let y1 = l.row_y(0) + ROW_H as i64 - 2;
        let cases = [(TickMark { skipped: false, forward: false, unserved: true }, SEQ_HOLE), (TickMark { skipped: true, forward: false, unserved: true }, SEQ_SKIP)];
        for (k, bar) in cases {
            let px = paint_tick_marks(base.clone(), l, Order::Rgba, &[(0, 3, k)]);
            for y in 0..l.h as i64 {
                for x in 0..l.w as i64 {
                    let i = (y as usize * l.w as usize + x as usize) * 4;
                    let col = x >= x0 && x < x1;
                    let want = if col && y >= y1 - 4 && y < y1 {
                        bar
                    } else if col && y >= y1 - 6 && y < y1 - 4 {
                        SEQ_UNSERVED
                    } else {
                        [base[i], base[i + 1], base[i + 2], base[i + 3]]
                    };
                    assert_eq!([px[i], px[i + 1], px[i + 2], px[i + 3]], want, "{k:?} ({x}, {y})");
                }
            }
        }
    }
}

// ---- STRIAPANAUTOPTNOTE (LEDGER SR9955): a pan point drag's note reads the landed point (named tail block) ----
// SR9112's point drag said no `finish_note`, and the host face then wrote SR9084's pan at the PLAYHEAD. The finished
// [`DragKind::PanPoint`] now names the point it lands, read BEFORE the commit from the same [`Drag::pan_point_target`]
// `finish_pan_point` commits: `pan: R 50 keys 2 at <tick>` (SR897's `pan_line` of the landed pan, the clip's point count,
// the landed point's timeline tick through the face's formatter). ` at` follows ` keys`, so the value between `pan: ` and
// ` keys` types back as SR9177's `pan_note` keeps it. No live line shows while a point is dragged (the host's
// `drag_note_text` has no point arm); the kernel Player refuses a point drag at the press (`edit_press`); the tick reads as
// plain ticks like every other finish note ([`note_ticks`] until the face's tc unit folds).

impl Drag {
    /// STRIAPANAUTOPTNOTE (SR9955): the note a pan point drag says after an Ok finish, read BEFORE the commit:
    /// `<pan_line> keys <n> at <timeline tick>` of the point it lands; `None` for any other drag or a lost point.
    pub fn pan_point_note(&self, st: &EditorState, fmt: &dyn Fn(i64) -> alloc::string::String) -> Option<alloc::string::String> {
        if self.kind != DragKind::PanPoint {
            return None;
        }
        let (_, s1, p1) = self.pan_point_target(st)?;
        let c = st.timeline.tracks.get(self.track)?.clips.get(self.idx)?;
        Some(alloc::format!("{} keys {} at {}", crate::editor::pan_line(p1), c.pan_keys.n, fmt(c.at + (s1 - c.src_in))))
    }
}

// ---- STRIATHUMBSRATE (LEDGER SR9952): filmstrip ticks through the clip's rate (named tail block) ----
// RULES. A filmstrip middle in [`head_tiles`] shows the source frame under the tile's left column at the clip's speed:
// `src_at(at + min(k * sw / zoom, len - 1))` (STRIACLIPSPEED SR829's map; `len` is already the rated length, so the tick is
// always below `src_out`). At 1x `src_at(at + d)` is `src_in + d`, so every 1x tile, golden and existing assert is unchanged.
// A reversed clip took the FORWARD arm here; since SR10154 its strip reads `src_at`'s reverse arm, in played order, its head
// [`head_tick`] (`src_out - 1`). The tail is SR10084's. `head_tiles` is read by `paint_strip` and
// `thumb_want`, so the painter, Stria's fill and the kernel Player's fill move together, with no edit outside this line.
// NLE-THUMBNAILS-REVERSE BUILT by SR10154 (a reversed strip in played order, the head key `head_tick`); NLE-THUMBNAILS-RATE-TAIL
// BUILT by SR10084 (the tail tile is `src_at` of the clip's last tick, not `src_out - 1`: 10 source ticks at 2x show 8, as
// the clip plays).

#[cfg(test)]
mod striathumbsrate_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};

    #[test]
    fn striathumbsrate_double_speed_strip_spans_the_whole_source() {
        let c = Clip::new(SourceId(0), 5, 55, 0).at_rate(0x2_0000);
        assert_eq!(c.len(), 25);
        assert_eq!(head_tiles(17, 215, 48, 8, &c), alloc::vec![(17, 48, 5), (65, 48, 17), (113, 48, 29), (167, 48, 53)], "middles every 6 ticks show source every 12, the tail the last played frame");
        let r = Clip { reverse: true, ..c };
        assert_eq!(head_tiles(17, 215, 48, 8, &r), alloc::vec![(17, 48, 54), (65, 48, 42), (113, 48, 30), (167, 48, 6)], "a reversed clip's strip in played order (SR10154)");
    }

    #[test]
    fn striathumbsrate_half_speed_strip_runs_at_half_rate() {
        let c = Clip::new(SourceId(0), 5, 55, 0).at_rate(0x8000);
        assert_eq!(c.len(), 100);
        let mut want = alloc::vec![(17, 48, 5)];
        for k in 1..=6 {
            want.push((17 + 48 * k, 48, 5 + 3 * k));
        }
        want.push((367, 48, 54));
        assert_eq!(head_tiles(17, 415, 48, 8, &c), want, "middles every 6 ticks show source every 3");
        // a hold (STRIAKFREEZE: one source tick over 50 timeline ticks): every tile shows the held frame
        let h = Clip::new(SourceId(0), 7, 8, 0).at_rate(crate::hold_rate(50));
        assert_eq!(h.len(), 50);
        assert!(head_tiles(1, 399, 48, 8, &h).iter().all(|t| t.2 == 7), "a hold's strip is its one frame");
    }

    #[test]
    fn striathumbsrate_one_x_unchanged_and_want_names_rated_keys() {
        let c = Clip::new(SourceId(0), 5, 55, 0);
        let tiles = head_tiles(17, 415, 48, 8, &c);
        for (k, t) in tiles.iter().enumerate().skip(1).take(tiles.len() - 2) {
            assert_eq!(t.2, c.src_in + (k as i64 * 48 / 8).min(c.len() - 1), "1x: the old middle rule");
        }
        let mut tl = Timeline::new(25);
        tl.add_source("A", 60);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(SourceId(0), 0, 50, 0).at_rate(0x2_0000)];
        let st = EditorState::new(tl);
        let l = Layout::of(480, 200, &st);
        assert_eq!(l.zoom, 8, "the default zoom this test's ticks are written for");
        let held = core::cell::RefCell::new(alloc::collections::BTreeMap::new());
        let mut order = Vec::new();
        while let Some(k) = { let h = held.borrow(); thumb_want(&st.timeline, &l, &|s, t| h.get(&(s, t)).copied()) } {
            assert!(order.len() < 50, "the want rule must run dry");
            order.push(k);
            held.borrow_mut().insert(k, Some(48i64));
        }
        assert_eq!(order, alloc::vec![(SourceId(0), 0), (SourceId(0), 12), (SourceId(0), 24), (SourceId(0), 48)], "the head, the rated middles, the tail the last played frame");
        std::println!("striathumbsrate: 2x keys {order:?}");
    }
}
// ---- STRIATRACKHEIGHTWHEEL (LEDGER SR9920): the header hit on a scrolled band names the track (named tail block) ----
// [`Layout::header_at`] counted rows from `tracks_y` without SR9356's first-row offset, so on a scrolled band a press on the
// first shown header named row 0 (the shown index), not the track painted there. It now adds `row0` back as `hit` does;
// at offset 0 (every face default, `Layout::of`, the kernel band) the number is the old one. The Stria face's wheel over the
// header column reads it as its place test (handlers/stria nle_face.rs `Face::rows_wheel`).

#[cfg(test)]
mod striatrackheightwheel_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    fn two_tracks() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(crate::Kind::Video);
        tl.add_track(crate::Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        EditorState::new(tl)
    }

    /// Tracks 320x56 at 64 px with the header column shows one row: at offset 0 the first shown header is track 0; at
    /// offset 1 the same pixel names track 1, the track `hit` finds right of the column.
    #[test]
    fn striatrackheightwheel_header_at_reads_row0() {
        let st = two_tracks();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st).with_headers(true, &st).with_rows(Role::Tracks, 64);
        assert_eq!((l.left, l.row0_max()), (HEADER_W, 1));
        let y = l.tracks_y as f64 + 2.0;
        assert_eq!(l.header_at(5.0, y), Some(0));
        let s = l.with_row0(1);
        assert_eq!(s.header_at(5.0, y), Some(1), "the first shown header is track 1");
        assert_eq!(s.hit(&st.timeline, s.x_of(4) as f64 + 0.5, y), Hit::Clip(1, 0, 4));
        assert_eq!(s.header_at(5.0, 4.0), None, "the ruler's corner is no header");
        std::println!("striatrackheightwheel: header_at at row0 1 -> {:?}", s.header_at(5.0, y));
    }
}
// ---- STRIABINHEADERHINT (LEDGER SR9947): the bin header names its click (named tail block) ----
// NLE-BIN-HEADER-HINT (SR9269's owed "the painted header names no click affordance"). [`bin_header_paint`] (SR9214), THE
// header painter, ends the shown header with a right-aligned [`bin_header_hint_text`]: `click: <next order>`, the order a
// click on the header (bare `bin-sort`, [`BinSort::next`] ascending) then shows. It paints only through a hook that
// answers [`Text::width`] for both texts and only when the hint clears the header by two pads; a hook with no width (the
// recorders) or a bin with no room paints exactly as before (a long filter leaves no room and the hint drops). No header
// (the default view, no free slot) paints nothing new. The kernel Player paints no bin.

/// STRIABINHEADERHINT: the hint's head; the next order's word follows it.
pub const BIN_HEADER_HINT: &str = "click: ";

/// STRIABINHEADERHINT: the hint under `bv`: [`BIN_HEADER_HINT`] and the order a header click (bare `bin-sort`) moves to.
pub fn bin_header_hint_text(bv: &BinView) -> alloc::string::String {
    alloc::format!("{}{}", BIN_HEADER_HINT, bv.sort.next().name())
}

/// STRIABINHEADERHINT: the hint right-aligned on the header's slot (baseline 13), when `text` measures both the shown
/// `header` (painted at `lx`) and the hint and the hint clears the header by `2 * BIN_PAD`; else nothing.
fn bin_header_hint(c: &mut Canvas, w: u32, bv: Option<&BinView>, text: &mut dyn Text, lx: i64, header: &str) {
    let Some(v) = bv else { return };
    let hint = bin_header_hint_text(v);
    let (Some(hw), Some(nw)) = (text.width(header), text.width(&hint)) else { return };
    let x = w as f32 - BIN_PAD as f32 - nw;
    if lx as f32 + hw + 2.0 * BIN_PAD as f32 > x {
        return;
    }
    text.text(c, &hint, x, 13.0, (x as i32, w as i32));
}

#[cfg(test)]
mod striabinheaderhint_tests {
    use super::*;
    use crate::{Clip, Timeline};

    /// Every label the painter draws with its x; measures `per` px a char (none at `None`).
    struct Rec(Vec<(alloc::string::String, f32)>, Option<f32>);

    impl Text for Rec {
        fn text(&mut self, _c: &mut Canvas, s: &str, x: f32, _baseline: f32, _clip: (i32, i32)) {
            self.0.push((alloc::string::String::from(s), x));
        }
        fn width(&self, s: &str) -> Option<f32> {
            self.1.map(|per| per * s.chars().count() as f32)
        }
    }

    /// Four sources, two on tracks, at 25 fps.
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let c = tl.add_source("C", 50);
        let a = tl.add_source("a", 10);
        tl.add_source("B", 30);
        tl.add_source("SHOT", 20);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(c, 0, 10, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl
    }

    fn view(sort: BinSort, filter: &str, desc: bool) -> BinView {
        BinView { sort, filter: alloc::string::String::from(filter), desc }
    }

    fn labels(w: u32, per: Option<f32>, bv: &BinView) -> Vec<(alloc::string::String, f32)> {
        let mut rec = Rec(Vec::new(), per);
        paint_bin(&tl(), w, 100, Order::Rgba, Some(&mut rec as &mut dyn Text), None, Some(bv));
        rec.0
    }

    #[test]
    fn striabinheaderhint_hint_names_the_next_order() {
        let got = labels(200, Some(6.0), &view(BinSort::Dur, "", false));
        assert_eq!(got[0].0, "sort: dur");
        assert_eq!(got[1], (alloc::string::String::from("click: kind"), 200.0 - BIN_PAD as f32 - 6.0 * 11.0));
        assert_eq!(got.len(), 6, "the header, its hint, four rows");
        assert_eq!(bin_header_hint_text(&view(BinSort::Doc, "", true)), "click: name");
        assert_eq!(bin_header_hint_text(&view(BinSort::Doc, "c", false)), "click: name");
        assert_eq!(bin_header_hint_text(&view(BinSort::Kind, "", false)), "click: doc");
    }

    #[test]
    fn striabinheaderhint_hint_is_what_the_click_does() {
        // A header click runs bare `bin-sort` (the face's `bin_header_click`): `sort.next()`, ascending.
        for s in [BinSort::Doc, BinSort::Name, BinSort::Dur, BinSort::Kind] {
            let before = view(s, "x", true);
            let hint = bin_header_hint_text(&before);
            let after = view(before.sort.next(), "x", false);
            assert_eq!(hint.strip_prefix(BIN_HEADER_HINT), Some(after.sort.name()), "the order the hint named is the order the click shows");
        }
    }

    #[test]
    fn striabinheaderhint_no_width_no_hint() {
        let got = labels(200, None, &view(BinSort::Dur, "", false));
        assert_eq!(got[0].0, "sort: dur");
        assert_eq!(got.len(), 5, "the header and four rows, as SR9240's");
        assert!(got.iter().all(|(s, _)| !s.starts_with(BIN_HEADER_HINT)));
    }

    #[test]
    fn striabinheaderhint_no_room_no_hint() {
        let got = labels(90, Some(6.0), &view(BinSort::Dur, "", false));
        assert_eq!(got[0].0, "sort: dur");
        assert_eq!(got.len(), 5, "no room: the header only, then the rows");
        let long = labels(200, Some(6.0), &view(BinSort::Dur, "a long filter text", false));
        assert!(long.iter().all(|(s, _)| !s.starts_with(BIN_HEADER_HINT)), "a long filter leaves no room");
    }

    #[test]
    fn striabinheaderhint_default_view_paints_nothing_new() {
        let mut plain = Rec(Vec::new(), Some(6.0));
        let want = paint_bin(&tl(), 200, 100, Order::Rgba, Some(&mut plain as &mut dyn Text), None, None);
        let mut rec = Rec(Vec::new(), Some(6.0));
        let got = paint_bin(&tl(), 200, 100, Order::Rgba, Some(&mut rec as &mut dyn Text), None, Some(&BinView::default()));
        assert_eq!(got, want);
        assert_eq!(rec.0, plain.0, "the same labels as no view");
    }
}
// ---- STRIAPERFLABELSTRINGCLIP (LEDGER SR9916): the clip label written into one buffer (named tail block) ----
// `paint_in` keeps ONE String for every clip label of a paint: [`clip_label_in`] writes the label's start into it, the
// by-value chain (`opacity_label`, `off_label`, `leave_label`, `fit_name`) runs unchanged and hands back the same String
// in the default case, and the painter puts that String back into the buffer after the `Text` hook. The hook receives the
// same strings as before, so every golden and the kernel band paint the same bytes (read, not run).

/// STRIAPERFLABELSTRINGCLIP: `out` cleared and set to `clip`'s label start: the shown reel (or the clip's name), with
/// ` <policy>` after it when `src`'s size policy is not [`crate::SizePolicy::Letterbox`].
pub fn clip_label_in<'a>(out: &'a mut alloc::string::String, clip: &crate::Clip, src: &crate::Source) -> &'a str {
    out.clear();
    out.push_str(clip.shown(&src.reel));
    if src.size_policy != crate::SizePolicy::Letterbox {
        out.push(' ');
        out.push_str(src.size_policy.name());
    }
    out.as_str()
}

#[cfg(test)]
mod striaperflabelstringclip_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, ClipName, SizePolicy, Timeline};

    /// Every string `paint_in` hands the hook; no width (labels are not fitted).
    struct Rec(Vec<alloc::string::String>);
    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, _: f32, _: f32, _: (i32, i32)) {
            self.0.push(alloc::string::String::from(s));
        }
    }

    /// V1: A[0,10)@0 letterbox, B[0,10)@10 fill, A[0,10)@20 at 40%, A[0,10)@30 off.
    fn striaperflabelstringclip_state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.sources[1].size_policy = SizePolicy::Fill;
        tl.add_track(Kind::Video);
        let mut faint = Clip::new(a, 0, 10, 20);
        faint.opacity = 40;
        let mut off = Clip::new(a, 0, 10, 30);
        off.off = true;
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10), faint, off];
        EditorState::new(tl)
    }

    /// The label start is the reel, the reel and a non-letterbox policy, or the clip's name; a dirty buffer is cleared.
    #[test]
    fn striaperflabelstringclip_label_text() {
        let st = striaperflabelstringclip_state();
        let tl = &st.timeline;
        let (a, b) = (&tl.sources[0], &tl.sources[1]);
        let mut out = alloc::string::String::from("stale text");
        assert_eq!(clip_label_in(&mut out, &tl.tracks[0].clips[0], a), "A");
        assert_eq!(out, "A");
        assert_eq!(clip_label_in(&mut out, &tl.tracks[0].clips[1], b), "B fill");
        let named = tl.tracks[0].clips[0].with_name(ClipName::new("N").unwrap());
        assert_eq!(clip_label_in(&mut out, &named, a), "N");
        assert_eq!(clip_label_in(&mut out, &named, b), "N fill");
    }

    /// A buffer with room keeps its allocation, and the default chain hands the same String back.
    #[test]
    fn striaperflabelstringclip_buffer_kept() {
        let st = striaperflabelstringclip_state();
        let tl = &st.timeline;
        let mut out = alloc::string::String::with_capacity(64);
        let p = out.as_ptr();
        clip_label_in(&mut out, &tl.tracks[0].clips[1], &tl.sources[1]);
        assert_eq!(out.as_ptr(), p);
        let back = leave_label(off_label(opacity_label(out, crate::OPAQUE), false), Some(crate::Ease::Linear));
        assert_eq!(back.as_ptr(), p);
        assert_eq!(back, "B fill");
    }

    /// The hook receives the strings the old chain gave, in clip order, and two paints give the same bytes.
    #[test]
    fn striaperflabelstringclip_paint_strings() {
        let st = striaperflabelstringclip_state();
        let l = Layout::of(640, 200, &st);
        let mut rec = Rec(Vec::new());
        let first = paint_in(&st, l, Order::Rgba, Some(&mut rec), None, None);
        let got: Vec<&str> = rec.0.iter().map(|s| s.as_str()).filter(|s| s.starts_with('A') || s.starts_with('B')).collect();
        assert_eq!(got, ["A", "B fill", "A 40%", "A off"]);
        let mut again = Rec(Vec::new());
        assert_eq!(paint_in(&st, l, Order::Rgba, Some(&mut again), None, None), first);
        assert_eq!(again.0, rec.0);
    }
}
// ---- STRIAPERFROLECULLMARKS (LEDGER SR9933): the off-canvas row's selection, handles and transitions cull (named tail block) ----
// NLE-PERF-ROLE-CULL-MARKS (owed by SR919): SR919's row loop skips the bodies and labels of a row wholly off the canvas
// (`Layout::band_on`); the set's frames, the primary's frame, handles, pan and opacity curves, and the transition widgets
// of such a row still ran rects that clamp to nothing. [`Layout::marks_on`] skips them through the same `band_on`, on the
// row's band widened by [`MARK_REACH`]. Byte identity by reading, not by a run: every rect these paints draw for a row
// lies within the reach of its band, so a skipped rect clamped to empty in `Canvas::rect` before. Rows never sit above
// the canvas (`row_y` >= `tracks_y` for row >= row0), so an off row is one below `h`. The kernel Player's band takes it
// through the shared `paint_in`. no_std + alloc only.

/// STRIAPERFROLECULLMARKS: the most a row's selection / handle / pan / opacity / transition ink reaches past its band
/// (px), traced by hand: frame and handles inside the row; the transition rect starts `row_h - 12` below the row top (11 px
/// above it at `row_h` 1); the pan curve and its crosses at most 8 px past either edge and the opacity marks 4 above / 5
/// below, both only when `row_h` < 12.
pub const MARK_REACH: i64 = 12;

impl Layout {
    /// STRIAPERFROLECULLMARKS: whether row `row`'s band widened by [`MARK_REACH`] reaches any row of the canvas.
    pub fn marks_on(&self, row: usize) -> bool {
        let y0 = self.row_y(row);
        self.band_on(y0 - MARK_REACH, y0 + self.row_h as i64 + MARK_REACH)
    }
}

#[cfg(test)]
mod striaperfrolecullmarks_tests {
    use super::*;
    use crate::{Clip, Timeline, TransitionKind};

    /// `tracks` video tracks, each A (0..20) and B (20..40) with a 4-tick dissolve on the cut at 20.
    fn state(tracks: usize) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        let b = tl.add_source("B", 100);
        for row in 0..tracks {
            tl.add_track(Kind::Video);
            tl.tracks[row].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 20, 40, 20)];
        }
        for row in 0..tracks {
            tl = tl.add_transition(row, 20, TransitionKind::Dissolve, 4).unwrap();
        }
        EditorState::new(tl)
    }

    fn paint(st: &EditorState, l: Layout) -> Vec<u8> {
        paint_in(st, l, Order::Rgba, None, None, None)
    }

    #[test]
    fn striaperfrolecullmarks_marks_on_is_the_band_with_its_reach() {
        let st = state(3);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        assert_eq!((0..3).map(|r| l.marks_on(r)).collect::<Vec<_>>(), alloc::vec![true, true, false], "row 1 reaches from 44, row 2 from 84");
        for r in 0..3 {
            let y0 = l.row_y(r);
            assert_eq!(l.marks_on(r), l.band_on(y0 - 12, y0 + l.row_h as i64 + 12), "row {r}");
        }
    }

    #[test]
    fn striaperfrolecullmarks_short_canvas_is_the_tall_ones_top() {
        let mut st = state(3);
        st.select_transition(2, 0).unwrap();
        st.select(1, 0).unwrap();
        st.select_add(2, 1).unwrap();
        let short = paint(&st, Layout::of_role(Role::Tracks, 320, 56, &st));
        let tall = paint(&st, Layout::of_role(Role::Tracks, 320, 200, &st));
        assert_eq!(short[..], tall[..320 * 56 * 4], "the short canvas is the tall one's first 56 rows");
    }

    #[test]
    fn striaperfrolecullmarks_thin_rows_keep_the_rising_widget() {
        let mut st = state(12);
        st.select(7, 1).unwrap();
        let short = Layout::of_role(Role::Tracks, 320, 40, &st).with_rows(Role::Tracks, 4);
        let tall = Layout::of_role(Role::Tracks, 320, 200, &st).with_rows(Role::Tracks, 4);
        assert_eq!(short.row_y(6), 40, "row 6 starts at the short canvas's foot");
        assert!(short.marks_on(6) && !short.marks_on(9), "row 6's widget rises to 32; row 9's starts at 44");
        assert_eq!(paint(&st, short)[..], paint(&st, tall)[..320 * 40 * 4], "the reach keeps row 6's rising widget painted");
    }
}
// ---- STRIARULERLABELFIT (LEDGER SR9945): a ruler timecode painted only when it fits whole before the canvas edge (named tail block) ----
// [`paint_in`]'s ruler measured each timecode by nothing: its clip rect cut a label near the canvas's right edge mid-glyph.
// A timecode cut short reads as another time, so the rule is whole or none: [`ruler_fit`] keeps the label when the hook
// answers no width (the recorders) or it fits the room from its x to the canvas edge, and drops it otherwise. The face's
// shaper and the kernel Player's `ViewLabels` both answer the width, so both rulers follow through this one painter.

/// STRIARULERLABELFIT: the ruler label `s` when the hook answers no width or `s` fits `room` px, else none (not painted).
fn ruler_fit(t: &dyn Text, s: alloc::string::String, room: f32) -> Option<alloc::string::String> {
    match t.width(&s) {
        Some(sw) if sw > room => None,
        _ => Some(s),
    }
}

#[cfg(test)]
mod striarulerlabelfit_tests {
    use super::*;

    /// Every ruler label `paint_in` draws; measures 7 px a char when `.1`, else answers no width.
    struct Rec(Vec<alloc::string::String>, bool);
    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, _: f32, _: f32, _: (i32, i32)) {
            self.0.push(alloc::string::String::from(s));
        }
        fn width(&self, s: &str) -> Option<f32> {
            self.1.then(|| 7.0 * s.chars().count() as f32)
        }
    }

    /// The ruler labels on a `w` x 120 canvas (one video track, 25 fps, zoom 8: a label at x 0 and x 200).
    fn ruler(w: u32, measures: bool) -> Vec<alloc::string::String> {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let st = EditorState::new(tl);
        let mut rec = Rec(Vec::new(), measures);
        paint_in(&st, Layout::of(w, 120, &st), Order::Rgba, Some(&mut rec), None, None);
        rec.0.into_iter().filter(|s| s.contains(':')).collect()
    }

    /// At 260 px the label at x 200 (58 px of room, 77 px wide) is not painted; the one at 0 is whole.
    #[test]
    fn striarulerlabelfit_edge_label_not_painted() {
        assert_eq!(ruler(260, true), ["00:00:00:00"]);
    }

    /// A hook that answers no width paints both labels as before.
    #[test]
    fn striarulerlabelfit_no_width_as_before() {
        assert_eq!(ruler(260, false), ["00:00:00:00", "00:00:01:00"]);
    }

    /// At 320 px (118 px of room at x 200) both labels fit whole.
    #[test]
    fn striarulerlabelfit_fits_whole() {
        assert_eq!(ruler(320, true), ["00:00:00:00", "00:00:01:00"]);
    }
}
// ---- STRIAUNDOHISTMOVETRACK (LEDGER SR9943): a move to another track names its row (named tail block) ----
// [`Drag::finish`] arms this word: SR9106's [`Drag::word`] (kept unchanged), and for a move drag released on another row
// ` to <row>` through editor.rs's ONE row rule `EditorState::rows_word` (`drag move +0 to V2`; a set landing on several
// tracks names no row). A set's clip count is still added by `counted_word` after it.
impl Drag {
    /// The word this drag names its undo entry with, the landing row of a move onto another track included.
    pub fn word_on(&self, st: &EditorState) -> Option<alloc::string::String> {
        let w = self.word()?;
        match st.rows_word(self.track, self.to_track) {
            Some(row) if self.kind == DragKind::Move => Some(alloc::format!("{w} to {row}")),
            _ => Some(w),
        }
    }
}
// ---- STRIAUNDOHISTRIPPLEDRAG (LEDGER SR9954): a roll / ripple / ripple-all trim drag names its undo entry (named tail block) ----
// [`Drag::word`] asks [`Drag::commit_word`] first: a trim drag whose state beyond its kind changes the op it commits names
// that op, in `Drag::finish_unnamed`'s own order: the roll tool's drag (`roll`, ONE `roll_selected`) `drag roll`, the
// ripple-all tool's ripple (`ripple && ripple_all`, ONE `ripple_trim_all`) `drag ripple-all in|out` (the `rtrim-all`
// verb's distinction), a Shift ripple (`ripple`, ONE `ripple_trim`) `drag ripple in|out`; every other drag falls back to
// the kind's word ([`DragKind::word`], unchanged). Before this a roll drag read `drag trim out <d>` and a ripple
// `drag trim in|out <d>`. `roll` and `ripple` are never both set (`Drag::rolled` leaves a ripple alone).
impl Drag {
    /// The word of the op a trim drag commits when its state beyond the kind changes it; `None` for every other drag.
    fn commit_word(&self) -> Option<&'static str> {
        let trim = matches!(self.kind, DragKind::TrimIn | DragKind::TrimOut);
        let inn = self.kind == DragKind::TrimIn;
        match self.kind {
            DragKind::TrimOut if self.roll => Some("drag roll"),
            _ if trim && self.ripple && self.ripple_all => Some(if inn { "drag ripple-all in" } else { "drag ripple-all out" }),
            _ if trim && self.ripple => Some(if inn { "drag ripple in" } else { "drag ripple out" }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod striaundohistrippledrag_tests {
    use super::*;
    use crate::editor::WORD_MAX;
    use crate::{Clip, Timeline};

    /// SR850's fixture shape: NLEFXA 0..10 at 0, 10..20 at 10, 20..30 at 20 (three butted clips) on a 40-tick source, the
    /// view band `Role::Tracks` 320x56; clip `sel` selected.
    fn fixture(sel: usize) -> (EditorState, Layout, f64, f64) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 20)];
        let mut st = EditorState::new(tl);
        st.select(0, sel).unwrap();
        let l = Layout::of_role(Role::Tracks, 320, 56, &st);
        let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
        (st, l, z, y)
    }

    /// The history word of drag `d` moved by `dx` px and released on `st`.
    fn released(mut st: EditorState, mut d: Drag, x: f64, y: f64, dx: f64) -> Option<alloc::string::String> {
        d.update(&st, x + dx, y);
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.undo_depth(), 1);
        st.history(1)[0].1.map(alloc::string::String::from)
    }

    /// In `finish_unnamed`'s order: the roll tool's drag on clip 0's out handle -3 reads `drag roll -3` (it read
    /// `drag trim out -3`); the ripple-all tool's Shift drag `drag ripple-all out -3`; a Shift drag on the out handle
    /// `drag ripple out -3`, on clip 1's in handle +3 `drag ripple in +3`; the plain drag keeps `drag trim out -3`.
    #[test]
    fn striaundohistrippledrag_trim_drags_name_their_commit() {
        let (mut st, l, z, y) = fixture(0);
        let x = l.x_of(10) as f64 - 2.0;
        let d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap().rolled(&st, true);
        assert_eq!((d.kind, d.roll, d.ripple), (DragKind::TrimOut, true, false));
        assert_eq!(released(st, d, x, y, -3.0 * z).as_deref(), Some("drag roll -3"));

        let (mut st, l, z, y) = fixture(0);
        let d = Drag::begin_with(&mut st, l, x, y, true, true, false).unwrap().synced(true);
        assert_eq!((d.kind, d.ripple, d.ripple_all), (DragKind::TrimOut, true, true));
        assert_eq!(released(st, d, x, y, -3.0 * z).as_deref(), Some("drag ripple-all out -3"));

        let (mut st, l, z, y) = fixture(0);
        let d = Drag::begin_with(&mut st, l, x, y, true, true, false).unwrap();
        assert_eq!((d.kind, d.ripple, d.ripple_all), (DragKind::TrimOut, true, false));
        assert_eq!(released(st, d, x, y, -3.0 * z).as_deref(), Some("drag ripple out -3"));

        let (mut st, l, z, y) = fixture(1);
        let xi = l.x_of(10) as f64 + 1.0;
        let d = Drag::begin_with(&mut st, l, xi, y, true, true, false).unwrap();
        assert_eq!((d.kind, d.idx, d.ripple), (DragKind::TrimIn, 1, true));
        assert_eq!(released(st, d, xi, y, 3.0 * z).as_deref(), Some("drag ripple in +3"));

        let (mut st, l, z, y) = fixture(0);
        let d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
        assert_eq!((d.kind, d.ripple, d.roll), (DragKind::TrimOut, false, false));
        assert_eq!(d.commit_word(), None);
        assert_eq!(released(st, d, x, y, -3.0 * z).as_deref(), Some("drag trim out -3"));
    }

    /// WORD_MAX pinned by the longest name: `drag ripple-all out -1000` (25 bytes) reads whole.
    #[test]
    fn striaundohistrippledrag_longest_name_fits() {
        let (mut st, l, _z, y) = fixture(0);
        let d = Drag::begin_with(&mut st, l, l.x_of(10) as f64 - 2.0, y, true, true, false).unwrap().synced(true);
        let w = Drag { delta: -1000, ..d }.word().unwrap();
        assert_eq!(w, "drag ripple-all out -1000");
        assert!(w.len() <= WORD_MAX, "{} > {WORD_MAX}", w.len());
    }
}
// ---- STRIATHUMBSRATETAIL (LEDGER SR10084): a rated clip's tail tile is the frame its last tick plays (named tail block) ----
// RULES. [`head_tiles`]'s tail is `src_at(at + len - 1)` on the forward arm, the frame the clip's last timeline tick shows,
// not `src_out - 1`. `len` is the rated (ceiling) length, so the tick is at most `src_out - 1`, and exactly that at or below
// 1x (every 1x, slowed and held tail is unchanged). Above 1x it can be lower: 10 source ticks at 2x play 0, 2, 4, 6, 8, so
// the tail shows 8 (it showed 9, a frame the clip never plays). A reversed clip kept SR9952's source order (forward arm);
// since SR10154 (NLE-THUMBNAILS-REVERSE BUILT) its tail is the frame its last tick plays on the reverse arm. `paint_strip` and `thumb_want` read the one rule, so the painter,
// Stria's fill and the kernel Player's fill ask and paint the same tail key.

#[cfg(test)]
mod striathumbsratetail_tests {
    use super::*;
    use crate::{Clip, SourceId};

    #[test]
    fn striathumbsratetail_double_speed_tail_is_the_last_played_frame() {
        let c = Clip::new(SourceId(0), 0, 10, 0).at_rate(0x2_0000);
        assert_eq!(c.len(), 5);
        assert_eq!(c.src_at(c.end() - 1), 8);
        assert_eq!(head_tiles(0, 10, 4, 2, &c), alloc::vec![(0, 4, 0), (6, 4, 8)], "the tail is source 8, the last frame played");
        let r = Clip { reverse: true, ..c };
        assert_eq!(head_tiles(0, 10, 4, 2, &r), alloc::vec![(0, 4, 9), (6, 4, 1)], "a reversed clip in played order (SR10154)");
    }

    #[test]
    fn striathumbsratetail_tail_reads_the_clip_last_tick_at_every_rate() {
        // hand-worked: len = ceil(10 / rate), tail = floor((len - 1) * rate)
        let cases: [(u32, i64); 6] = [(0x8000, 9), (0x1_0000, 9), (0x1_8000, 9), (0x2_0000, 8), (0x3_0000, 9), (0x4_0000, 8)];
        for (rate, tail) in cases {
            let c = Clip::new(SourceId(0), 0, 10, 0).at_rate(rate);
            let tiles = head_tiles(0, 10, 4, 2, &c);
            assert_eq!(tiles.last().map(|t| t.2), Some(tail), "rate {rate:#x}");
            assert_eq!(tail, c.src_at(c.end() - 1), "rate {rate:#x}: the frame the last tick plays");
        }
        let h = Clip::new(SourceId(0), 7, 8, 0).at_rate(crate::hold_rate(50));
        assert_eq!(head_tiles(0, 10, 4, 2, &h).last().map(|t| t.2), Some(7), "a hold's tail is its one frame");
    }
}
// ---- STRIAPANAUTOPTSHARECURSOR (LEDGER SR10093): begin_grab's list, pure, read by the hover (named tail block) ----
// NLE-PAN-AUTO-PTSHARE-CURSOR: [`Drag::press_at`] (so [`Drag::cursor_at`] and the host's band cursor) walked only the
// transition edge and the widget before `hit_with`, so over a track gain badge or the selected audio clip's envelope / gain
// line the hover named a move while the press grabbed TrackGain / GainEnv. [`Drag::hit_grab`] is [`Drag::begin_grab`]'s
// ordered list with `st` untouched (SR9191's split): `begin_grab` calls it and makes only the writes, `press_at` calls it.
// Those grabs show [`Drag::cursor`]'s existing `default` (owed NLE-PAN-AUTO-PTSHARE-CURSOR-WORD).

impl Drag {
    /// STRIAPANAUTOPTSHARECURSOR (SR10093): `begin_grab`'s ordered list, `st` untouched: `Ok` the drag it begins (a track
    /// gain badge, a transition edge, the selected audio clip's envelope / gain line), `Err((track, idx))` the transition
    /// widget a press picks, `None` for the caller's `hit_with`.
    pub fn hit_grab(st: &EditorState, l: Layout, x: f64, y: f64, shift: bool, nosnap: bool, slip: bool) -> Option<Result<Drag, (usize, usize)>> {
        if let Some(d) = Drag::begin_track_gain(st, l, x, y, shift, slip) {
            return Some(Ok(d));
        }
        if let Some(d) = Drag::hit_transition_edge(st, l, x, y, nosnap) {
            return Some(Ok(d));
        }
        if let Some(ti) = l.transition_at(&st.timeline, x, y) {
            return Some(Err(ti));
        }
        if shift || slip {
            return None;
        }
        Drag::begin_gain_env(st, l, x, y).map(Ok)
    }
}
// ---- STRIATRACKHEADERROW0PAINT (LEDGER SR10102): no header above the band (named tail block) ----
// NLE-TRACK-HEADER-ROW0-PAINT. `paint_headers` painted every row by `row_y`, so with the column on and the band scrolled
// (`row0` > 0) a hidden row's header edge (and, at the small ladder step, its word) clipped into the ruler's corner. Its
// loop now takes the painter's own row guard `.skip(l.row0)`; at row0 0 and with no column the bytes are the old ones.

#[cfg(test)]
mod striatrackheaderrow0paint_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// Tracks 320x56 at 64 px with the header column (left 32) scrolled to row0 1: ruler_y 0, tracks_y 16, hidden row 0 at
    /// y -48..16. Hand-worked: the corner x 0..32, y 0..16 is all RULER (the playhead is at x_of(0) = 32, ruler ticks at
    /// x >= 32, no target, no lock); row 1's header edge at (31, 20) is TICK; at row0 0, row 0's edge there is TICK too.
    /// On the base the hidden row's edge made (31, 0..16) TICK.
    #[test]
    fn striatrackheaderrow0paint_corner_is_plain_when_scrolled() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(crate::Kind::Video);
        tl.add_track(crate::Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st).with_headers(true, &st).with_rows(Role::Tracks, 64);
        assert_eq!((l.left, l.ruler_y, l.tracks_y, l.row0_max()), (HEADER_W, 0, RULER_H, 1));
        let s = l.with_row0(1);
        assert_eq!(s.row0, 1);
        let px = |p: &[u8], x: usize, y: usize| p[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4].to_vec();
        let put = |c: [u8; 4]| Canvas::new(1, 1, Order::Rgba).put(c).to_vec();
        let b = paint_in(&st, s, Order::Rgba, None, None, None);
        for y in 0..RULER_H as usize {
            for x in 0..HEADER_W as usize {
                assert_eq!(px(&b, x, y), put(RULER), "corner ({x}, {y}) at row0 1");
            }
        }
        assert_eq!(px(&b, 31, 20), put(TICK), "row 1's header edge");
        let a0 = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(px(&a0, 31, 5), put(RULER), "corner at row0 0");
        assert_eq!(px(&a0, 31, 20), put(TICK), "row 0's header edge");
        std::println!("striatrackheaderrow0paint: row0 1 -> the ruler corner stays plain");
    }
}

// ---- STRIATRACKDUPMETERS (LEDGER SR10121): the hold and the latches follow a track-list edit (named tail block) ----
// `MeterHold` keys its holds and latches by `MeterLevel::track` (a track index; `None` the master). After a track-list
// edit or its undo / redo the face hands the edit's SR955 `TrackMap` here (Stria's `Face::verb` tail), so a hold or a
// latch stays on its own track's row and a removed track's goes. Orders kept.
impl MeterHold {
    /// STRIATRACKDUPMETERS: every track key of `held` and `clipped` through `f` (`None`: that hold / latch goes); the
    /// master's (`None` key) kept.
    pub fn retrack(&mut self, f: impl Fn(usize) -> Option<usize>) {
        let key = |k: Option<usize>| match k {
            None => Some(None),
            Some(t) => f(t).map(Some),
        };
        self.held = core::mem::take(&mut self.held).into_iter().filter_map(|(k, db, n)| key(k).map(|k| (k, db, n))).collect();
        self.clipped = core::mem::take(&mut self.clipped).into_iter().filter_map(|k| key(k)).collect();
    }
}
// ---- STRIATHUMBSREVERSE (LEDGER SR10154): a reversed clip's filmstrip in played order (named tail block) ----
// RULES. NLE-THUMBNAILS-REVERSE: a reversed clip's strip showed source order (head `src_in`, the LAST frame it plays; tail
// `src_out - 1`, its FIRST). [`head_tiles`] now reads SR829's `src_at` on its own arm for the middles and the tail, and keys
// the head on [`head_tick`] (`src_at(at)`): head `src_out - 1`, middles descending, tail the frame its last tick plays
// (`src_in` at 1x). [`paint_strip`] keys the tile width and [`thumb_want`] asks the head on the same `head_tick`, so the
// painter, Stria's fill and the kernel Player's fill ask and paint one key. [`paint_head`] is unchanged: it blits the tick
// `paint_strip` hands it as `src_in`. A forward clip's `head_tick` is `src_in` and its arm the old one: every forward strip,
// golden and existing assert is unchanged.

/// THE head key: the source tick a video clip's first timeline tick shows, `src_at(at)`: `src_in` for every forward clip
/// (1x, rated, held), `src_out - 1` for a reversed one.
pub fn head_tick(clip: &crate::Clip) -> i64 {
    clip.src_at(clip.at)
}

#[cfg(test)]
mod striathumbsreverse_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, SourceId, Timeline};

    #[test]
    fn striathumbsreverse_head_tick_is_the_first_played_frame() {
        // hand-worked: forward src_at(at) = src_in; reversed src_out - 1 - 0
        let c = Clip::new(SourceId(0), 5, 55, 0);
        assert_eq!(head_tick(&c), 5);
        assert_eq!(head_tick(&c.reversed(true)), 54);
        assert_eq!(head_tick(&c.at_rate(0x2_0000).reversed(true)), 54);
        let h = Clip::new(SourceId(0), 7, 8, 0).at_rate(crate::hold_rate(50));
        assert_eq!(head_tick(&h), 7);
        assert_eq!(head_tick(&h.reversed(true)), 7);
    }

    #[test]
    fn striathumbsreverse_one_x_strip_in_played_order() {
        // hand-worked: 5..55 reversed at 1x, tick d shows 54 - d; middles every 6 ticks, tail d = 49 -> 5
        let c = Clip::new(SourceId(0), 5, 55, 0);
        let r = c.reversed(true);
        let mut want = alloc::vec![(17, 48, 54)];
        for k in 1..=6 {
            want.push((17 + 48 * k, 48, 54 - 6 * k));
        }
        want.push((367, 48, 5));
        assert_eq!(head_tiles(17, 415, 48, 8, &r), want, "head src_out - 1, middles descending, tail src_in");
        assert_eq!(head_tiles(10, 30, 48, 8, &r), alloc::vec![(10, 20, 54)], "a narrow reversed body: its first played frame");
        let mut fwd = alloc::vec![(17, 48, 5)];
        for k in 1..=6 {
            fwd.push((17 + 48 * k, 48, 5 + 6 * k));
        }
        fwd.push((367, 48, 54));
        assert_eq!(head_tiles(17, 415, 48, 8, &c), fwd, "the forward strip is unchanged");
    }

    #[test]
    fn striathumbsreverse_want_names_played_keys() {
        // the parent's 2x setup (forward keys 0, 12, 24, 48), reversed: hand-worked 49 - each
        let mut tl = Timeline::new(25);
        tl.add_source("A", 60);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(SourceId(0), 0, 50, 0).at_rate(0x2_0000).reversed(true)];
        let st = EditorState::new(tl);
        let l = Layout::of(480, 200, &st);
        assert_eq!(l.zoom, 8, "the default zoom this test's ticks are written for");
        let held = core::cell::RefCell::new(alloc::collections::BTreeMap::new());
        let mut order = Vec::new();
        while let Some(k) = { let h = held.borrow(); thumb_want(&st.timeline, &l, &|s, t| h.get(&(s, t)).copied()) } {
            assert!(order.len() < 50, "the want rule must run dry");
            order.push(k);
            held.borrow_mut().insert(k, Some(48i64));
        }
        assert_eq!(order, alloc::vec![(SourceId(0), 49), (SourceId(0), 37), (SourceId(0), 25), (SourceId(0), 1)], "the head src_out - 1, then the played middles and tail");
        std::println!("striathumbsreverse: 2x reversed keys {order:?}");
    }
}
// ---- STRIATRACKTARGETROW0PAINT (LEDGER SR10155): no target bar above the band (named tail block) ----
// NLE-TRACK-TARGET-ROW0-PAINT. `paint_target` painted the insert target row's bar by `row_y` with no row0 guard, so with the
// band scrolled (`row0` > 0) a hidden target row's bar clipped into the ruler (the corner, with the header column on). Its
// filter now takes the painter's own row guard `r >= l.row0`; at row0 0 the bytes are the old ones.

#[cfg(test)]
mod striatracktargetrow0paint_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// Tracks 320x56 at 64 px with the header column (left 32) scrolled to row0 1: ruler_y 0, tracks_y 16, hidden row 0 at
    /// y -48..16. Hand-worked: with target 0 the corner x 0..32, y 0..16 is all RULER and the paint equals the untargeted
    /// one; target 1's bar puts TARGET at (1, 20); at row0 0, target 0's bar is at (1, 20) and (1, 5) is RULER. On the base
    /// the hidden row's bar made x 0..3, y 0..16 TARGET (48 pixels).
    #[test]
    fn striatracktargetrow0paint_hidden_target_paints_no_bar() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(crate::Kind::Video);
        tl.add_track(crate::Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        let mut st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st).with_headers(true, &st).with_rows(Role::Tracks, 64);
        assert_eq!((l.left, l.ruler_y, l.tracks_y, l.row0_max()), (HEADER_W, 0, RULER_H, 1));
        let s = l.with_row0(1);
        assert_eq!(s.row0, 1);
        let px = |p: &[u8], x: usize, y: usize| p[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4].to_vec();
        let put = |c: [u8; 4]| Canvas::new(1, 1, Order::Rgba).put(c).to_vec();
        let plain = paint_in(&st, s, Order::Rgba, None, None, None);
        st.target = Some(0);
        let b = paint_in(&st, s, Order::Rgba, None, None, None);
        for y in 0..RULER_H as usize {
            for x in 0..HEADER_W as usize {
                assert_eq!(px(&b, x, y), put(RULER), "corner ({x}, {y}) at row0 1, target 0");
            }
        }
        assert_eq!(b, plain, "a hidden target paints nothing");
        st.target = Some(1);
        let b1 = paint_in(&st, s, Order::Rgba, None, None, None);
        assert_eq!(px(&b1, 1, 20), put(TARGET), "the shown target row's bar");
        st.target = Some(0);
        let a0 = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(px(&a0, 1, 20), put(TARGET), "row 0's bar at row0 0");
        assert_eq!(px(&a0, 1, 5), put(RULER), "the corner at row0 0");
        std::println!("striatracktargetrow0paint: row0 1, target 0 -> no bar in the ruler corner");
    }
}
// ---- STRIATRACKLOCKROW0PAINT (LEDGER SR10156): no padlock above the band (named tail block) ----
// NLE-TRACK-LOCK-ROW0-PAINT. `paint_track_locks` painted every locked row by `row_y`, so at the 24 px row with the band
// scrolled (`row0` > 0) a hidden locked row's padlock box clipped into the ruler's right end. Its loop now takes the
// painter's own row guard `.skip(l.row0)`; at row0 0 and with no locked track the bytes are the old ones.

#[cfg(test)]
mod striatracklockrow0paint_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// Tracks 320x56 at 24 px, three Video rows, rows 0 and 1 locked, scrolled to row0 1: ruler_y 0, tracks_y 16, hidden
    /// row 0 at y -8, lock x 307. Hand-worked: on the base row 0's box covered x 307..318, y 0..5 of the ruler (LOCK, with
    /// FIELD glyph pixels); now x 307..318, y 0..8 is all RULER (ticks at y >= 8, playhead at x 0, no labels, no markers).
    /// Row 1's box (307, 18) is LOCK, its shackle (311, 20) FIELD; at row0 0, (307, 18) is row 0's box and (307, 2) RULER.
    #[test]
    fn striatracklockrow0paint_ruler_is_plain_when_scrolled() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for _ in 0..3 {
            let t = tl.add_track(crate::Kind::Video);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        }
        let tl = tl.set_track_lock(0, true).unwrap().set_track_lock(1, true).unwrap();
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st).with_rows(Role::Tracks, 24);
        assert_eq!((l.ruler_y, l.tracks_y, l.row_h, l.row0_max()), (0, RULER_H, 24, 2));
        let s = l.with_row0(1);
        assert_eq!((s.row0, s.row_y(0), s.row_y(1)), (1, -8, 16));
        let px = |p: &[u8], x: usize, y: usize| p[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4].to_vec();
        let put = |c: [u8; 4]| Canvas::new(1, 1, Order::Rgba).put(c).to_vec();
        let b = paint_in(&st, s, Order::Rgba, None, None, None);
        for y in 0..8usize {
            for x in 307..318usize {
                assert_eq!(px(&b, x, y), put(RULER), "ruler ({x}, {y}) at row0 1");
            }
        }
        assert_eq!(px(&b, 307, 18), put(LOCK), "row 1's padlock box");
        assert_eq!(px(&b, 311, 20), put(FIELD), "row 1's shackle");
        let a0 = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(px(&a0, 307, 18), put(LOCK), "row 0's padlock box at row0 0");
        assert_eq!(px(&a0, 307, 2), put(RULER), "ruler at row0 0");
        std::println!("striatracklockrow0paint: row0 1 -> the ruler's right end stays plain");
    }
}
// ---- STRIATRACKFLAGSROW0PAINT (LEDGER SR10175): no mute / solo badge or dim above the band (named tail block) ----
// NLE-TRACK-FLAGS-ROW0-PAINT. `paint_track_flags` dimmed an inactive row's clip bodies and painted its M / S badges by
// `row_y` for every row, so with the band scrolled (`row0` > 0) a hidden row's dim reached the ruler at every row step and
// its badges at the 24 px step. Its loop now takes the painter's own row guard `.skip(l.row0)`; row0 0 paints the old bytes.

#[cfg(test)]
mod striatrackflagsrow0paint_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// Tracks 320x56 at 24 px, three Audio rows (clip 0..10, x 0..80), rows 0 and 1 muted, scrolled to row0 1: ruler_y 0,
    /// tracks_y 16, hidden row 0 at y -8. Hand-worked: on the base row 0's dim covered x 1..79, y 0..14 of the ruler
    /// ([28,28,30]) and its M box x 2..13, y 0..5; now x 1..80, y 0..8 is all RULER (second tick at x 0 from y 8, short
    /// ticks y >= 13, no labels, no markers, playhead x 0). Row 1's badge (2, 18) is MUTE and its body (40, 25) the half-way
    /// blend with ROW[1]; at row0 0, (2, 18) is row 0's badge and (2, 2) RULER. Written, not run.
    #[test]
    fn striatrackflagsrow0paint_ruler_is_plain_when_scrolled() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for _ in 0..3 {
            let t = tl.add_track(Kind::Audio);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        }
        let tl = tl.set_track_flags(0, true, false).unwrap().set_track_flags(1, true, false).unwrap();
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st).with_rows(Role::Tracks, 24);
        assert_eq!((l.ruler_y, l.tracks_y, l.row_h, l.row0_max()), (0, RULER_H, 24, 2));
        let s = l.with_row0(1);
        assert_eq!((s.row0, s.row_y(0), s.row_y(1)), (1, -8, 16));
        let px = |p: &[u8], x: usize, y: usize| p[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4].to_vec();
        let put = |c: [u8; 4]| Canvas::new(1, 1, Order::Rgba).put(c).to_vec();
        let b = paint_in(&st, s, Order::Rgba, None, None, None);
        for y in 0..8usize {
            for x in 1..80usize {
                assert_eq!(px(&b, x, y), put(RULER), "ruler ({x}, {y}) at row0 1");
            }
        }
        assert_eq!(px(&b, 2, 18), put(MUTE), "row 1's M badge");
        let (live, bg) = (clip_colour(0, Kind::Audio), ROW[1]);
        let half = [((live[0] as u16 + bg[0] as u16) / 2) as u8, ((live[1] as u16 + bg[1] as u16) / 2) as u8, ((live[2] as u16 + bg[2] as u16) / 2) as u8, 255];
        assert_eq!(px(&b, 40, 25), put(half), "row 1's dimmed body");
        let a0 = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(px(&a0, 2, 18), put(MUTE), "row 0's M badge at row0 0");
        assert_eq!(px(&a0, 2, 2), put(RULER), "ruler at row0 0");
        std::println!("striatrackflagsrow0paint: row0 1 -> the ruler keeps its plain grey over a hidden muted row");
    }
}
// ---- STRIATRACKGAINROW0PAINT (LEDGER SR10176): no gain badge above the band (named tail block) ----
// NLE-TRACK-GAIN-ROW0-PAINT. `paint_track_gains` painted every non-unity row by `row_y`, so at the 24 px row with the
// band scrolled (`row0` > 0) a hidden row's gain badge clipped into the ruler's left end, where `begin_track_gain` (which
// searches from `row0`) grabs nothing. Its loop now takes `.skip(l.row0)`; at row0 0 and all unity the bytes are the old ones.

#[cfg(test)]
mod striatrackgainrow0paint_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Timeline};

    /// Tracks 320x56 at 24 px, three Video rows, rows 0 and 1 at -6 dB, scrolled to row0 1: ruler_y 0, tracks_y 16, hidden
    /// row 0 at y -8, badge x 2..21 (`-6.0`). Hand-worked: on the base row 0's box covered x 2..21, y 0..5 of the ruler
    /// (TGAIN, with FIELD glyph pixels); now x 2..21, y 0..8 is all RULER (ticks at y >= 8, playhead at x 0, no labels).
    /// Row 1's box (2, 18) is TGAIN, its `-` stroke (4, 23) FIELD; at row0 0, (2, 18) is row 0's box and (2, 2) RULER.
    #[test]
    fn striatrackgainrow0paint_ruler_is_plain_when_scrolled() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for _ in 0..3 {
            let t = tl.add_track(crate::Kind::Video);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        }
        let tl = tl.set_track_gain(0, -600).unwrap().set_track_gain(1, -600).unwrap();
        let st = EditorState::new(tl);
        let l = Layout::of_role(Role::Tracks, 320, 56, &st).with_rows(Role::Tracks, 24);
        assert_eq!((l.ruler_y, l.tracks_y, l.row_h, l.row0_max()), (0, RULER_H, 24, 2));
        let s = l.with_row0(1);
        assert_eq!((s.row0, s.row_y(0), s.row_y(1)), (1, -8, 16));
        let px = |p: &[u8], x: usize, y: usize| p[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4].to_vec();
        let put = |c: [u8; 4]| Canvas::new(1, 1, Order::Rgba).put(c).to_vec();
        let b = paint_in(&st, s, Order::Rgba, None, None, None);
        for y in 0..8usize {
            for x in 2..21usize {
                assert_eq!(px(&b, x, y), put(RULER), "ruler ({x}, {y}) at row0 1");
            }
        }
        assert_eq!(px(&b, 2, 18), put(TGAIN), "row 1's gain badge box");
        assert_eq!(px(&b, 4, 23), put(FIELD), "row 1's minus stroke");
        let a0 = paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(px(&a0, 2, 18), put(TGAIN), "row 0's gain badge box at row0 0");
        assert_eq!(px(&a0, 2, 2), put(RULER), "ruler at row0 0");
        std::println!("striatrackgainrow0paint: row0 1 -> the ruler's left end stays plain");
    }
}

// ---- RESAMPLE-AREA (LEDGER SR1412-SR1413): the live rule and the preview's fit (named tail block) ----

/// RESAMPLE-AREA (LEDGER SR1412): the most source pixels a LIVE picture (a clock drives it: the renderer's live road, the
/// face's preview band) is fitted by area average; a larger source is fitted nearest (4K's area fit costs ~22 ms in release:
/// owed RESAMPLE-AREA-FAST), so a preview never stutters on the fit. Offline every downscale is area. A fixed rule, never a
/// timer: the same picture on the same road is the same bytes.
pub const AREA_LIVE_MAX_PIXELS: u64 = 1 << 22;

/// RESAMPLE-AREA (LEDGER SR1413): `s` at the size Letterbox places it in a `bw x bh` box, so the painter's `blit_fit` of it
/// is a 1:1 copy: area-averaged up to [`AREA_LIVE_MAX_PIXELS`] source pixels (the face's preview is live), nearest above;
/// `None` when nothing is sized or the placed rect is not smaller than `s` on both axes (a fitted still is never fitted
/// twice; an upscale paints as before).
pub fn fit_area(s: &Still, bw: u32, bh: u32) -> Option<Still> {
    let (sw, sh) = (s.width as usize, s.height as usize);
    if sw == 0 || sh == 0 || bw == 0 || bh == 0 || s.rgba.len() < sw * sh * 4 {
        return None;
    }
    let d = crate::SizePolicy::Letterbox.place(sw, sh, bw as usize, bh as usize).dst;
    if d.w > sw || d.h > sh || (d.w, d.h) == (sw, sh) {
        return None;
    }
    let (dw, dh) = (d.w as u32, d.h as u32);
    let mut c = Canvas::new(dw, dh, Order::Rgba);
    if s.width as u64 * s.height as u64 <= AREA_LIVE_MAX_PIXELS {
        c.blit_policy_area(s, 0, 0, dw, dh, crate::SizePolicy::Stretch);
    } else {
        c.blit_policy(s, 0, 0, dw, dh, crate::SizePolicy::Stretch);
    }
    Some(Still { width: dw, height: dh, rgba: c.px })
}

// ---- RESAMPLE-AREA (LEDGER SR1411): Canvas::blit_policy_area (named tail block) ----
#[cfg(test)]
mod resamplearea_tests {
    use super::*;
    use crate::SizePolicy;

    fn still(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Still {
        Still { width: w, height: h, rgba: (0..w * h).flat_map(|i| f(i % w, i / w)).collect() }
    }
    fn paint(s: &Still, bw: u32, bh: u32, fit: SizePolicy, area: bool) -> Vec<u8> {
        let mut c = Canvas::new(bw, bh, Order::Rgba);
        c.rect(0, 0, bw as i64, bh as i64, [1, 2, 3, 4]);
        if area { c.blit_policy_area(s, 0, 0, bw, bh, fit) } else { c.blit_policy(s, 0, 0, bw, bh, fit) }
        c.px
    }

    #[test]
    fn resamplearea_a_checker_shrinks_to_its_mid() {
        let s = still(8, 4, |x, y| if (x + y) % 2 == 0 { [10, 20, 30, 255] } else { [201, 100, 0, 255] });
        let a = paint(&s, 4, 2, SizePolicy::Stretch, true);
        assert!(a.chunks_exact(4).all(|p| p == [106, 60, 15, 255]), "(10 + 201) / 2 half up, per channel: {a:?}");
        let n = paint(&s, 4, 2, SizePolicy::Stretch, false);
        assert!(n.chunks_exact(4).all(|p| p == [10, 20, 30, 255] || p == [201, 100, 0, 255]), "nearest keeps one of the two (the go-red)");
    }

    #[test]
    fn resamplearea_anything_but_a_shrink_is_blit_policy() {
        let s = still(8, 2, |x, y| [x as u8 * 30, y as u8 * 90, 7, 255]);
        for (bw, bh, fit) in [(16, 4, SizePolicy::Stretch), (8, 2, SizePolicy::Stretch), (4, 4, SizePolicy::Stretch), (16, 16, SizePolicy::Letterbox), (3, 9, SizePolicy::Fill)] {
            assert_eq!(paint(&s, bw, bh, fit, true), paint(&s, bw, bh, fit, false), "{bw}x{bh} {fit:?}: an upscale, ratio 1 or a mixed stretch is nearest, byte for byte");
        }
        // a source past box_rows' 65536 a side: box_rows refuses, so nearest, byte for byte (nothing written by the area road)
        let wide = still(65_537, 1, |x, _| [(x % 256) as u8, 0, 0, 255]);
        assert_eq!(paint(&wide, 64, 1, SizePolicy::Stretch, true), paint(&wide, 64, 1, SizePolicy::Stretch, false));
    }

    #[test]
    fn resamplearea_letterbox_keeps_its_bars_and_its_constant() {
        // a constant 64 x 48 into 40 x 40: the placed rect (40 x 30 at y 5) is the colour exactly, the bars untouched
        let s = still(64, 48, |_, _| [37, 200, 91, 255]);
        let a = paint(&s, 40, 40, SizePolicy::Letterbox, true);
        for (i, p) in a.chunks_exact(4).enumerate() {
            let y = i / 40;
            assert_eq!(p, if (5..35).contains(&y) { [37, 200, 91, 255] } else { [1, 2, 3, 4] }, "row {y}");
        }
    }

    #[test]
    fn resamplearea_fit_area_paints_as_the_area_road() {
        // RESAMPLE-AREA (SR1413): a 64 x 48 split into the 40 x 40 band: the still at its placed 40 x 30, area; painted into
        // the band it is a 1:1 copy, equal to the area blit of the full still
        let s = still(64, 48, |x, _| if x < 31 { [10, 20, 30, 255] } else { [200, 100, 0, 255] });
        let f = fit_area(&s, 40, 40).expect("a shrink");
        assert_eq!((f.width, f.height), (40, 30));
        assert_eq!(paint(&f, 40, 40, SizePolicy::Letterbox, false), paint(&s, 40, 40, SizePolicy::Letterbox, true));
        assert_ne!(paint(&f, 40, 40, SizePolicy::Letterbox, false), paint(&s, 40, 40, SizePolicy::Letterbox, false), "not nearest's");
        assert!(fit_area(&f, 40, 40).is_none(), "never fitted twice");
        assert!(fit_area(&s, 128, 96).is_none(), "an upscale paints as before");
        // past the live bound: nearest to the placed size (2049 x 2048 into 4 x 4: Letterbox 4 x 3), its top-left pixel
        let big = still(2049, 2048, |x, _| if x == 0 { [9, 9, 9, 255] } else { [250, 250, 250, 255] });
        let n = fit_area(&big, 4, 4).expect("a shrink");
        assert_eq!(((n.width, n.height), &n.rgba[..4]), ((4, 3), &[9u8, 9, 9, 255][..]), "nearest above AREA_LIVE_MAX_PIXELS");
    }

    #[test]
    fn resamplearea_fill_averages_its_cropped_rect() {
        // Fill of 8 x 2 into 2 x 2 crops the middle 2 x 2... at 1:1 (not a shrink: nearest); into 1 x 1 it crops x 3..5
        // (2 x 2) and averages those four
        let s = still(8, 2, |x, y| [(x * 10 + y * 100) as u8, 0, 0, 255]);
        let a = paint(&s, 1, 1, SizePolicy::Fill, true);
        let p = SizePolicy::Fill.place(8, 2, 1, 1).src;
        let mut sum = 0u32;
        for y in p.y..p.y + p.h {
            for x in p.x..p.x + p.w {
                sum += x as u32 * 10 + y as u32 * 100;
            }
        }
        let n = (p.w * p.h) as u32;
        assert_eq!(a[0] as u32, (sum + n / 2) / n, "the crop rect's mean, half up ({p:?})");
    }
}
