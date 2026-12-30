// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! KERNELFONT (rmbp-ledger B359): the desktop text ENGINE, written once for both rings.
//!
//! The kernel's `video::text` is a thin fulfiller over this module: it loads the faces off `/system/fonts/`,
//! holds an [`Engine`] behind its lock and hands it 0RGB surfaces. Everything that decides what a pixel
//! becomes lives here, `no_std`, so the host harness (`tests/kernelfont.rs`) measures the kernel's own paint
//! path against Chromium.
//!
//! * Faces by ROLE ([`Role`]): sans / serif / mono, each regular + bold, and script fallbacks (Noto Sans
//!   Arabic / Hebrew / Devanagari / Thai) tried per grapheme cluster after the primary, the way a browser
//!   falls back ([`crate::shape_fallback`]).
//! * Sizing from the CELL a caller lays out on ([`Engine::fit_size`]): the line box (ascender − descender)
//!   fills the cell height; a mono face's advance also fits the cell width, so a character grid holds.
//! * Glyphs at quarter-pixel x origins (Skia's horizontal-text choice), `RenderMode::SkiaAaa` coverage
//!   (Skia analytic-AA's quarter-row edge snap), then Skia's A8 pre-blend: contrast 0.2, gamma 1.2 — the
//!   FONTCORE oracle's fit of Chromium Linux ([`PREBLEND_DARK`]). Light ink on a dark ground takes the
//!   contrast term alone ([`PREBLEND_LIGHT`]). Hinting off.
//! * A glyph cache bounded in BYTES ([`Engine::new`]); a miss that would pass the bound flushes it, and
//!   every dropped entry is counted in [`Stats::evictions`]. A shaped-run cache (64 runs) so a strip
//!   painter calling once per scanline shapes a string once.
//! * The panel's pixel density from its EDID ([`edid_ppi`]) and the CSS-px → device-px rule ([`device_px`]).
//!
//! FONTSCRAFT (rmbp-ledger B640, R124, DESIGN-LANGUAGE §2.2) adds what the language's raster needs:
//! * Variable faces instanced per draw ([`Font::set_variation`]): `wght` from [`Style::weight`] (or
//!   [`Engine::bold_weight`], 600, when `bold` asks a variable slot for a weight it was not loaded at) and `opsz`
//!   set automatically to the size in pt ([`Engine::set_px_per_pt`]) unless [`Style::opsz`] names one (FVAR, SR150:
//!   [`Style::with_axes`] is the (wght, opsz) lever; its defaults are the render above).
//! * OpenType features on request ([`Style::features`]: `tnum`, `zero`, `ss01`, `ss02`, `cv01`, `cv05`, `cv08`,
//!   `case`), `kern`/`liga`/`calt` always on; tracking ([`Style::tracking`], em).
//! * Per-role cached ATLASES: the glyph cache is split by (role, bold, weight, size) — one atlas per type role at
//!   the panel's scale — under the one byte bound; an overflow drops whole atlases least-recently-used first, so
//!   drawing a 40-pt clock never flushes the 13-pt body.
//! * The fallback chain primary → the [`Role::Fallback`] and [`Role::Script`] faces in LOAD ORDER (GLYPHS, B676: the
//!   kernel loads Noto Sans, the Noto script faces, then DejaVu Sans — DESIGN-LANGUAGE §2.2's Inter → Noto Sans by
//!   script → DejaVu); [`Engine::resolve`] names the face (or `.notdef`) each glyph of a run resolved to.
//!
//! FONTS2 (rmbp-ledger B650) reads two more variation tables through [`crate::Font`]: `MVAR` (the line metrics,
//! x-height, cap height and underline of an instance; [`Engine::line_metrics`] takes the regular instance at the
//! size) and GSUB/GPOS FeatureVariations (a feature's lookups at the instance's coordinates, inside the shaping
//! plan). `tnum` for figures that change in place is the KERNEL seam's rule (`video/text.rs`), not the engine's.

use crate::bidi::Direction;
use crate::cache::{split_position, CacheKey, SUBPIXEL_STEPS};
use crate::fmath::{floor, round};
use crate::budget::{FrameBudget, Work, ITEM, LINE, LINE_PER_CHAR, LINE_PER_CHAR_PX, LOOK, OUTLINE, PER_SQUARE_PX};
use crate::raster::{glyph_steps, rasterize_glyph_hinted_on, rasterize_glyph_on, GlyphBitmap, Refused, RenderMode};
use crate::shape::ShapeOptions;
use crate::trust::{self, Answer, Clock, Trust};
use crate::Font;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::cell::RefCell;

/// What a face is FOR. The primary of a [`Style`] is the slot with its role (and weight); [`Role::Fallback`]
/// and [`Role::Script`] slots are tried after it, in load order (GLYPHS, B676: Noto Sans, the Noto script faces,
/// DejaVu Sans).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Sans,
    Serif,
    Mono,
    Script,
    /// FONTSCRAFT (B640): the general fallback faces, after the primary, in load order with the script faces —
    /// DESIGN-LANGUAGE §2.2's chain Inter → Noto Sans (script by script) → DejaVu Sans (→ the kernel's bitmap atlas).
    Fallback,
}

/// One loaded face.
pub struct Slot<'a> {
    pub name: &'static str,
    pub role: Role,
    pub bold: bool,
    pub font: Font<'a>,
}

/// FONTSCRAFT (B640): OpenType features a [`Style`] turns on (bits of [`Style::features`]); `kern`, `liga` and
/// `calt` are always on.
pub const FEAT_TNUM: u8 = 1;
pub const FEAT_ZERO: u8 = 2;
pub const FEAT_SS01: u8 = 4;
pub const FEAT_SS02: u8 = 8;
pub const FEAT_CV01: u8 = 16;
pub const FEAT_CV05: u8 = 32;
pub const FEAT_CV08: u8 = 64;
pub const FEAT_CASE: u8 = 128;

/// The OpenType tags of a [`Style::features`] mask.
pub fn feature_tags(bits: u8) -> Vec<crate::layout::Tag> {
    let all: [(u8, &[u8; 4]); 8] = [
        (FEAT_TNUM, b"tnum"),
        (FEAT_ZERO, b"zero"),
        (FEAT_SS01, b"ss01"),
        (FEAT_SS02, b"ss02"),
        (FEAT_CV01, b"cv01"),
        (FEAT_CV05, b"cv05"),
        (FEAT_CV08, b"cv08"),
        (FEAT_CASE, b"case"),
    ];
    all.iter().filter(|(b, _)| bits & b != 0).map(|(_, t)| **t).collect()
}

/// How a run is drawn: role, weight and size in device px; FONTSCRAFT adds an explicit `wght` (0 = by `bold`),
/// OpenType features ([`FEAT_TNUM`] …) and tracking (em fraction, + looser).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Style {
    pub role: Role,
    pub bold: bool,
    pub size: f32,
    /// `wght` for a variable face (100–900); 0 = the slot's own weight, or [`Engine::bold_weight`] when `bold`
    /// asks for a weight the slot does not have.
    pub weight: u16,
    pub features: u8,
    /// Letter spacing in em (DESIGN-LANGUAGE §2.2's tracking column: +0.5 % = 0.005).
    pub tracking: f32,
    /// FVAR (SR150): `opsz` for a variable face, in pt; 0 = automatic (`size / px_per_pt`, today's render).
    pub opsz: f32,
}

impl Style {
    /// A style with no weight override, no extra features and no tracking (KERNELFONT's three fields).
    pub const fn new(role: Role, bold: bool, size: f32) -> Self {
        Style { role, bold, size, weight: 0, features: 0, tracking: 0.0, opsz: 0.0 }
    }
    /// FVAR (SR150): the variation lever — an optional `wght` (100–900) and an optional `opsz` (pt). `None` keeps the
    /// default each field already has (`wght` by `bold`, `opsz` from the size), so `with_axes(None, None)` draws
    /// exactly what [`Style::new`] draws.
    pub const fn with_axes(mut self, wght: Option<u16>, opsz: Option<f32>) -> Self {
        if let Some(w) = wght {
            self.weight = w;
        }
        if let Some(o) = opsz {
            self.opsz = o;
        }
        self
    }
    /// FVAR (SR150): an explicit `opsz` in pt (0 = from the size).
    pub const fn with_opsz(mut self, o: f32) -> Self {
        self.opsz = o;
        self
    }
    pub const fn with_weight(mut self, w: u16) -> Self {
        self.weight = w;
        self
    }
    pub const fn with_features(mut self, f: u8) -> Self {
        self.features = f;
        self
    }
    pub const fn with_tracking(mut self, t: f32) -> Self {
        self.tracking = t;
        self
    }
}

/// A shaped glyph in px, relative to the run's pen origin on the baseline (y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub face: u8,
    pub glyph: u16,
    pub x: f32,
    pub y: f32,
    pub adv: f32,
}

/// GLYPHS (B676): a glyph of a run as [`Engine::resolve`] resolved it — [`Placed`] plus the source cluster (byte
/// offset of the first character it stands for).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    pub face: u8,
    pub glyph: u16,
    pub cluster: usize,
    pub x: f32,
    pub y: f32,
    pub adv: f32,
}

struct Run {
    style: Style,
    /// [`Engine::bold_weight`] when it was shaped.
    bold_weight: u16,
    size_64: u32,
    text: Vec<u8>,
    glyphs: Vec<Placed>,
    width: f32,
    /// A strip painter's pass over this text: its baseline, the last row, and the steps left for glyphs the cache does not hold.
    pass: (i32, i32, u64),
    made: Vec<Made>,
    how: Answer,
}

/// What a face is asked outside of shaping: which question, slot, glyph, size, `wght`, `opsz`.
type Ask = (u8, u8, u16, u32, u16, u32);

/// What a face has had made for one line: bytes of bitmaps, those of them in boxes no real glyph has, steps.
#[derive(Clone, Copy)]
struct Made {
    face: u8,
    bytes: u64,
    vast: u64,
    steps: u64,
}

/// Counters the kernel's witness prints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub hits: u64,
    pub misses: u64,
    /// Cache entries dropped by flushes.
    pub evictions: u64,
    pub flushes: u64,
    /// Glyphs composited (each glyph of each drawn run once).
    pub glyphs_drawn: u64,
    pub runs_shaped: u64,
    pub cache_bytes: usize,
    pub cap_bytes: usize,
    /// FONTSCRAFT (B640): live per-role atlases (one per role, weight and size drawn).
    pub atlases: usize,
    /// FONTSIZE (SR10610): glyphs the heap had no room for, drawn as nothing and tried again when they are asked for again.
    pub no_room: u64,
}

/// Bookkeeping charged per cache entry on top of its coverage bytes (key, map node, bitmap header).
pub const ENTRY_OVERHEAD: usize = 64;
const RUN_CAP: usize = 64;
/// [`Engine::text_key`]: drawing the line went over, not shaping it.
const LINE_OVER: u64 = 5;
/// FONTSCRAFT (B640): the most per-role atlases kept at once (the §2.2 ramp has ten roles; a frame draws a few).
pub const ATLAS_MAX: usize = 12;

/// What one atlas holds: every glyph of one (role, bold, weight, size) — one type role at the panel's scale.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct AtlasKey {
    role: Role,
    bold: bool,
    weight: u16,
    size_64: u32,
    /// FVAR (SR150): an explicit `opsz` (64ths of a pt; 0 = from the size), so an override never shares an atlas.
    opsz_64: u32,
}

struct Atlas {
    key: AtlasKey,
    map: BTreeMap<CacheKey, Option<GlyphBitmap>>,
    bytes: usize,
    used: u64,
}

/// The engine: faces, the per-role atlases (one byte bound over all of them), the run cache, the counters.
pub struct Engine<'a> {
    slots: Vec<Slot<'a>>,
    /// One for each slot: what is remembered of a face that went over a budget (FONTSIZE, SR10610).
    trust: Vec<Trust>,
    /// One for each slot: it has a glyph for every printable ASCII character.
    latin: Vec<bool>,
    clock: Clock,
    frame: Option<FrameBudget>,
    /// What new work may cost outside of frames ([`Engine::set_allowance`]).
    standing: Option<FrameBudget>,
    /// The width of each text measured, by [`Engine::width_key`]: `fit` loops ask for every prefix of a text at every redraw.
    /// At most [`trust::KEPT`] (16,384, some 340 KiB of heap): then all go.
    widths: BTreeMap<u64, f32>,
    /// Advances and metrics, whoever asked for them: the console asks for one at every cell it draws.
    answers: RefCell<BTreeMap<Ask, [f32; 3]>>,
    /// Faces no longer trusted when the runs were shaped.
    left_out: usize,
    /// The line being drawn.
    made: Vec<Made>,
    atlases: Vec<Atlas>,
    tick: u64,
    runs: Vec<Run>,
    run_next: usize,
    pub mode: RenderMode,
    /// Glyph hinting (FONTHINT SR62). `None` (the KERNELFONT default) draws unhinted outlines; `Slight` is what a
    /// Linux desktop's fontconfig `hintslight` gives installed faces — the light auto-hinter on TrueType faces.
    pub hinting: crate::hint::Hinting,
    hinters: BTreeMap<u8, crate::hint::autofit::AutoHinter>,
    /// FONTSCRAFT (B640): device px per pt (the panel's UI scale); a variable face's `opsz` is the size in pt.
    px_per_pt: f32,
    /// FONTSCRAFT: the `wght` a `bold` style instances a variable face at when no bold slot is loaded — 600,
    /// DESIGN-LANGUAGE §2.2's "semibold, not bold, for emphasis below 20 pt".
    pub bold_weight: u16,
    pub stats: Stats,
}

const WGHT: [u8; 4] = *b"wght";
const OPSZ: [u8; 4] = *b"opsz";

impl<'a> Engine<'a> {
    /// An empty engine whose glyph cache holds at most `cap_bytes`.
    pub fn new(cap_bytes: usize) -> Self {
        Engine {
            slots: Vec::new(),
            trust: Vec::new(),
            latin: Vec::new(),
            clock: Clock::default(),
            frame: None,
            standing: None,
            widths: BTreeMap::new(),
            answers: RefCell::new(BTreeMap::new()),
            left_out: 0,
            made: Vec::new(),
            atlases: Vec::new(),
            tick: 0,
            runs: Vec::new(),
            run_next: 0,
            mode: RenderMode::SkiaAaa,
            hinting: crate::hint::Hinting::None,
            hinters: BTreeMap::new(),
            px_per_pt: 1.0,
            bold_weight: 600,
            stats: Stats { cap_bytes: cap_bytes.max(4096), ..Stats::default() },
        }
    }

    pub fn add_face(&mut self, name: &'static str, role: Role, bold: bool, font: Font<'a>) {
        if self.slots.len() < 255 {
            self.latin.push(has_latin(&font));
            self.slots.push(Slot { name, role, bold, font });
            self.trust.push(Trust::default());
            self.forget_runs();
        }
    }

    pub fn face_count(&self) -> usize {
        self.slots.len()
    }

    pub fn slots(&self) -> &[Slot<'a>] {
        &self.slots
    }

    /// The time, in ms from any start: the records of faces that went over a budget age by it ([`trust::FORGET_MS`]), and an engine's own
    /// allowance is filled by it. An engine that is never told counts the questions it is asked ([`trust::FORGET_ASKED`]).
    pub fn set_now(&mut self, ms: u64) {
        if self.clock.set(ms) {
            self.forgive();
        }
        if self.standing.as_ref().is_some_and(|s| s.refill(ms)) {
            self.drop_put_off();
        }
    }

    /// All new work outside of frames is paid from `budget` ([`FrameBudget::standing`]), which [`Engine::set_now`] fills again by the
    /// time that passed: for a caller that has no frames to begin and end. While it is empty, texts not in the cache are laid out
    /// unshaped and glyphs not in the cache are left blank. `None` for no bound over calls.
    pub fn set_allowance(&mut self, budget: Option<FrameBudget>) {
        self.standing = budget;
        self.drop_put_off();
    }

    /// Something was put off for want of allowance, and there is some again: draw anew. Said one time.
    pub fn owed(&self) -> bool {
        self.standing.as_ref().is_some_and(FrameBudget::owed)
    }

    /// What pays for new work now: the frame that was begun, else the engine's own allowance.
    fn purse(&self) -> Option<&FrameBudget> {
        self.frame.as_ref().or(self.standing.as_ref())
    }

    /// `text` was measured, or drawn, or one row of it: what the records age by when nobody tells the time. One character alone is a
    /// grid's cell: the kernel's shell in a window draws its lines so.
    fn asked(&mut self, text: &[u8]) {
        let one = text.len() <= 4 && core::str::from_utf8(text).map_or(text.len(), |s| s.chars().count()) <= 1;
        if if one { self.clock.cell() } else { self.clock.tick() } {
            self.forgive();
        }
    }

    /// Forgets the records that are old enough, and with them what was kept in place of what went over.
    fn forgive(&mut self) {
        let now = self.clock.now();
        for i in 0..self.trust.len() {
            if !self.trust[i].forgive(now) {
                continue;
            }
            self.forget_runs();
            self.answers.borrow_mut().retain(|k, _| k.1 != i as u8);
            for a in &mut self.atlases {
                let n = a.map.len();
                let mut freed = 0;
                a.map.retain(|k, b| {
                    let keep = k.font as u8 != i as u8;
                    freed += if keep { 0 } else { ENTRY_OVERHEAD + b.as_ref().map_or(0, |b| b.data.len()) };
                    keep
                });
                a.bytes -= freed;
                self.stats.cache_bytes -= freed;
                self.stats.evictions += (n - a.map.len()) as u64;
            }
        }
    }

    /// From here to [`Engine::end_frame`] all new work together may cost `frame`; without one there is no bound over calls. When it is
    /// spent, a text not in the cache is laid out unshaped and a glyph not in the cache is left blank, and neither is kept: the
    /// caller asks [`FrameBudget::again`] at the end, and lays out and draws anew.
    pub fn begin_frame(&mut self, frame: FrameBudget) {
        self.frame = Some(frame);
        self.drop_put_off();
    }

    pub fn end_frame(&mut self) -> Option<FrameBudget> {
        self.drop_put_off();
        self.frame.take()
    }

    fn drop_put_off(&mut self) {
        let n = self.runs.len();
        self.runs.retain(|r| r.how != Answer::PutOff);
        if self.runs.len() != n {
            self.run_next = self.runs.len();
        }
    }

    fn has_trusted_latin(&self, role: Role) -> bool {
        (0..self.slots.len()).any(|i| self.slots[i].role == role && !self.slots[i].bold && self.latin[i] && self.trusted(i))
    }

    /// Whether UI text can be drawn: a regular sans or fallback face that is trusted has every printable ASCII character. A script
    /// face alone draws Latin as boxes and does not count, nor does a mono face, which UI text never falls back to. When this is
    /// `false` a caller with a bitmap font does better to use that.
    pub fn can_draw_ui_text(&self) -> bool {
        self.has_trusted_latin(Role::Sans) || self.has_trusted_latin(Role::Fallback)
    }

    /// [`Engine::can_draw_ui_text`] for a character grid: a mono face is enough, and one that is out falls back to the others.
    pub fn can_draw_console_text(&self) -> bool {
        self.has_trusted_latin(Role::Mono) || self.can_draw_ui_text()
    }

    /// Whether slot `i` is asked: a face that went over its budgets [`trust::STRIKES`] times is not until its record ages out, and
    /// the next face of the chain serves in its place.
    pub fn trusted(&self, i: usize) -> bool {
        self.trust.get(i).is_some_and(Trust::trusted)
    }

    /// How often slot `i` went over a budget.
    pub fn strikes(&self, i: usize) -> usize {
        self.trust.get(i).map_or(0, Trust::strikes)
    }

    /// The steps slot `i` has been charged for: shaping, advances, glyphs. Pixels copied from the cache are not in it.
    #[doc(hidden)]
    pub fn steps(&self, i: usize) -> u64 {
        self.trust.get(i).map_or(0, |t| t.paid.get())
    }

    /// A regular face of `role` is loaded.
    pub fn has(&self, role: Role) -> bool {
        self.slots.iter().any(|s| s.role == role)
    }

    /// FONTSCRAFT (B640): the panel's device px per pt. A variable face with an `opsz` axis is drawn at
    /// `opsz = size_px / px_per_pt` (Inter: 14–32), the way Segoe UI Variable sets it by default. Changing it
    /// drops every atlas and run.
    pub fn set_px_per_pt(&mut self, k: f32) {
        let k = if k.is_finite() && k > 0.0 { k } else { 1.0 };
        if k != self.px_per_pt {
            self.px_per_pt = k;
            self.flush_all();
            self.forget_runs();
        }
    }

    pub fn px_per_pt(&self) -> f32 {
        self.px_per_pt
    }

    fn flush_all(&mut self) {
        for a in self.atlases.drain(..) {
            self.stats.evictions += a.map.len() as u64;
        }
        self.stats.flushes += 1;
        self.stats.cache_bytes = 0;
        self.stats.atlases = 0;
        self.answers.borrow_mut().clear();
    }

    fn primary(&self, role: Role, bold: bool) -> Option<usize> {
        let first = |ok: &dyn Fn(&Slot) -> bool| self.slots.iter().zip(&self.trust).position(|(s, t)| s.role == role && t.trusted() && ok(s));
        first(&|s| s.bold == bold).or_else(|| first(&|s| !s.bold)).or_else(|| first(&|_| true))
    }

    /// The fallback stack for a style: its primary, then (for serif/mono) the sans face of the same weight, then
    /// the [`Role::Fallback`] faces of that weight (a variable fallback serves both weights) and every script face,
    /// in LOAD ORDER (GLYPHS, B676): the loader's table is the chain, so the kernel's Noto Sans → Noto script faces →
    /// DejaVu Sans holds and a script a Noto face covers never resolves to DejaVu first (DESIGN-LANGUAGE §2.2).
    fn stack(&self, role: Role, bold: bool) -> Vec<usize> {
        let mut v = Vec::new();
        if let Some(p) = self.primary(role, bold) {
            v.push(p);
        }
        if role != Role::Sans {
            if let Some(p) = self.primary(Role::Sans, bold) {
                if !v.contains(&p) {
                    v.push(p);
                }
            }
        }
        for (i, s) in self.slots.iter().enumerate().filter(|&(i, _)| self.trusted(i)) {
            let fallback = s.role == Role::Fallback && (s.bold == bold || (!s.bold && s.font.has_axis(WGHT)));
            if (fallback || s.role == Role::Script) && !v.contains(&i) {
                v.push(i);
            }
        }
        v
    }

    /// GLYPHS (B676): the names of the faces `style` falls back through, in the order a cluster tries them — what
    /// a witness prints as the resolved chain (the kernel appends its bitmap atlas, `font8x8`, as the terminal).
    pub fn chain_names(&self, style: &Style) -> Vec<&'static str> {
        self.stack(style.role, style.bold).into_iter().map(|i| self.slots[i].name).collect()
    }

    /// The `wght` slot `face` is instanced at for `style` (0 = the face as loaded).
    fn weight_for(&self, face: usize, style: &Style) -> u16 {
        let Some(s) = self.slots.get(face) else { return 0 };
        if !s.font.has_axis(WGHT) {
            return 0;
        }
        if style.weight != 0 {
            style.weight
        } else if style.bold && !s.bold {
            self.bold_weight
        } else {
            0
        }
    }

    /// Slot `face` instanced for `style`: `wght` per [`Engine::weight_for`], `opsz` = [`Style::opsz`] when set (FVAR,
    /// SR150), else the size in pt.
    fn instance(&self, face: usize, style: &Style) -> Font<'a> {
        let s = &self.slots[face];
        let mut f = s.font;
        let w = self.weight_for(face, style);
        if w != 0 {
            f.set_variation(WGHT, w as f32);
        }
        if f.has_axis(OPSZ) {
            f.set_variation(OPSZ, if style.opsz > 0.0 { style.opsz } else { style.size / self.px_per_pt });
        }
        f
    }

    /// The instance a role's primary face draws `style` with — what a witness names (`wght`, `opsz`).
    pub fn primary_instance(&self, style: &Style) -> Option<Font<'a>> {
        Some(self.instance(self.primary(style.role, style.bold)?, style))
    }

    /// The name of the primary face of `role`/`bold` (the slot's wire name).
    pub fn primary_name(&self, role: Role, bold: bool) -> Option<&'static str> {
        Some(self.slots[self.primary(role, bold)?].name)
    }

    /// (ascent, descent, line height) in px at `size` for the primary regular face of `role` — browser line
    /// metrics ([`Font::line_metrics`]); descent is positive below the baseline. FONTS2 (B650): read from the
    /// REGULAR instance at that size (`opsz` from the size, `wght` as loaded), so `MVAR` follows the optical size
    /// while a bold or heavier run never makes its line a different height.
    pub fn line_metrics(&self, role: Role, size: f32) -> Option<(f32, f32, f32)> {
        self.style_metrics(&Style::new(role, false, size))
    }

    /// [`Engine::line_metrics`] of the face and instance `style` draws with.
    pub fn style_metrics(&self, style: &Style) -> Option<(f32, f32, f32)> {
        let (p, size) = (self.primary(style.role, style.bold)?, style.size);
        let [a, d, g] = self.answer(1, p, 0, Some(style), false, ITEM, &metrics);
        let s = size / self.slots[p].font.units_per_em.max(1) as f32;
        Some((a * s, -d * s, (a - d + g) * s))
    }

    /// The largest size (quarter-px steps) whose line box (ascender − descender) fits `cell_h`; with `cell_w`,
    /// the face's advance of `'0'` must also fit it (the grid of a character-cell surface).
    pub fn fit_size(&self, role: Role, cell_w: Option<f32>, cell_h: f32) -> Option<f32> {
        let p = self.primary(role, false)?;
        let f = &self.slots[p].font;
        let upem = f.units_per_em.max(1) as f32;
        let [a, d, _] = self.answer(1, p, 0, None, false, ITEM, &metrics);
        let em_h = (a - d) / upem;
        if em_h <= 0.0 {
            return None;
        }
        let mut size = cell_h / em_h;
        if let Some(w) = cell_w {
            let adv = self.advance_of(p, f.glyph_index('0'), None, false) / upem;
            if adv > 0.0 {
                size = size.min(w / adv);
            }
        }
        Some(floor(size * 4.0) / 4.0)
    }

    /// [`Engine::fit_size`] for a PROPORTIONAL face laid on a grid that was built for a mono cell: also caps
    /// the size so the mean advance of `a`..=`z` (of the `bold` face when loaded) fits `cell_w`, so a caller
    /// whose budgets are `len * cell_w` keeps holding on average.
    pub fn fit_size_mean(&self, role: Role, bold: bool, cell_w: f32, cell_h: f32) -> Option<f32> {
        let size = self.fit_size(role, None, cell_h)?;
        let p = self.primary(role, bold)?;
        let upem = self.slots[p].font.units_per_em.max(1) as f32;
        let letters = |f: &Font, work: &Work| [('a'..='z').map(|c| f.advance_in(f.glyph_index(c), work) as u32).sum::<u32>() as f32, 0.0, 0.0];
        let sum = self.answer(2, p, 0, Some(&Style::new(role, bold, size)), false, 4 * ITEM, &letters)[0];
        let mean = sum / 26.0 / upem;
        if mean <= 0.0 {
            return Some(size);
        }
        Some(floor(size.min(cell_w / mean) * 4.0) / 4.0)
    }

    /// The baseline's row inside a `cell_h` cell, the line box centred in it.
    pub fn baseline_in_cell(&self, role: Role, size: f32, cell_h: f32) -> f32 {
        match self.line_metrics(role, size) {
            Some((a, d, _)) => round((cell_h - (a + d)) / 2.0 + a),
            None => round(cell_h * 0.8),
        }
    }

    /// The baseline inside a line box of `line_h` px (DESIGN-LANGUAGE §2.2's line heights): the face's ascent plus
    /// half the leading, the CSS rule.
    pub fn baseline_in_line(&self, role: Role, size: f32, line_h: f32) -> f32 {
        match self.line_metrics(role, size) {
            Some((a, d, _)) => round((line_h - (a + d)) / 2.0 + a),
            None => round(line_h * 0.8),
        }
    }

    /// Shape `text` in `style` (bidi, script runs, per-cluster fallback, variable instances, features, tracking),
    /// cached. `None` when no face of the role (or sans) is loaded.
    fn shape_run(&mut self, text: &[u8], style: Style) -> Option<usize> {
        self.asked(text);
        let size_64 = floor(style.size * 64.0 + 0.5) as u32;
        let left_out = self.trust.iter().filter(|t| !t.trusted()).count();
        if left_out != self.left_out {
            self.left_out = left_out;
            self.forget_runs();
        }
        if let Some(i) = self.runs.iter().position(|r| {
            r.size_64 == size_64
                && r.style.role == style.role
                && r.style.bold == style.bold
                && r.style.weight == style.weight
                && r.style.features == style.features
                && r.style.tracking == style.tracking
                && r.style.opsz == style.opsz
                && r.bold_weight == self.bold_weight
                && r.text == text
                && (r.how != Answer::PutOff || self.purse().is_some_and(|f| !f.left()))
        }) {
            return Some(i);
        }
        let (resolved, pen, how) = self.shape_glyphs(text, style, size_64)?;
        let glyphs = resolved.into_iter().map(|r| Placed { face: r.face, glyph: r.glyph, x: r.x, y: r.y, adv: r.adv }).collect();
        self.stats.runs_shaped += 1;
        let run = Run { style, bold_weight: self.bold_weight, size_64, text: text.to_vec(), glyphs, width: pen, pass: (0, i32::MAX, 0), made: Vec::new(), how };
        let i = if self.runs.len() < RUN_CAP {
            self.runs.push(run);
            self.runs.len() - 1
        } else {
            let i = self.run_next % RUN_CAP;
            self.runs[i] = run;
            i
        };
        self.run_next = (i + 1) % RUN_CAP;
        Some(i)
    }

    fn forget_runs(&mut self) {
        self.runs.clear();
        self.run_next = 0;
        self.widths.clear();
    }

    /// What `get` says of slot `face` as `style` instances it (`None`: as it was loaded), for at most `budget`; kept, so it is read
    /// from the font one time while the answers last. What goes over is a strike, and answered from the font's stored values, as is
    /// what is asked of a face that is not trusted, or when the frame is spent; in the middle of a text (`begun`) it pays and is not asked.
    #[allow(clippy::too_many_arguments)]
    fn answer(&self, kind: u8, face: usize, glyph: u16, style: Option<&Style>, begun: bool, budget: u64, get: &dyn Fn(&Font, &Work) -> [f32; 3]) -> [f32; 3] {
        let (font, t) = (&self.slots[face].font, &self.trust[face]);
        let stored = || get(font, &Work::new(0));
        let ask = match style {
            Some(s) if font.has_axis(WGHT) || font.has_axis(OPSZ) => (kind, face as u8, glyph, s.size.to_bits(), self.weight_for(face, s), s.opsz.to_bits()),
            _ if font.is_instanced() => (kind, face as u8, glyph, 0, 0, 0),
            _ => return stored(),
        };
        if let Some(&a) = self.answers.borrow().get(&ask) {
            return a;
        }
        // Not by size: what goes over at one goes over at all.
        let name = trust::key(&[1, kind as u64, glyph as u64], b"");
        if !t.trusted() || t.knows(name) || !begun && self.purse().is_some_and(|f| !f.open()) {
            return stored();
        }
        let work = Work::new(budget);
        let a = match style {
            Some(s) => get(&self.instance(face, s), &work),
            None => get(font, &work),
        };
        let a = if t.charge(name, &work, self.clock.now()) { stored() } else { a };
        self.pay_frame(work.count().0);
        let mut kept = self.answers.borrow_mut();
        if kept.len() >= trust::KEPT {
            kept.clear();
        }
        kept.insert(ask, a);
        a
    }

    fn pay_frame(&self, steps: u64) {
        if let Some(f) = self.purse() {
            f.pay(steps);
        }
    }

    /// In font units.
    fn advance_of(&self, face: usize, glyph: u16, style: Option<&Style>, begun: bool) -> f32 {
        self.answer(0, face, glyph, style, begun, ITEM, &|f, w| [f.advance_in(glyph, w) as f32, 0.0, 0.0])[0]
    }

    /// The name a face's record has a text by: `what` went over, its shaping or the drawing of its line.
    fn text_key(what: u64, text: &[u8], style: &Style) -> u64 {
        trust::key(&[what, style.size.to_bits() as u64, style.opsz.to_bits() as u64, style.weight as u64 | (style.features as u64) << 16 | (style.bold as u64) << 24], text)
    }

    /// The name of a text in a style, all of it.
    fn width_key(&self, text: &[u8], style: &Style) -> u64 {
        trust::key(&[Self::text_key(7, text, style), style.role as u64, style.tracking.to_bits() as u64, self.bold_weight as u64], b"")
    }

    /// The one shaping path (bidi, script runs, per-cluster fallback over [`Engine::stack`], variable instances,
    /// features, tracking): the glyphs in visual order with the source cluster each came from, and the pen advance.
    /// `None` when no trusted face of the role (or sans) is loaded. [`Engine::shape_run`] caches it; [`Engine::resolve`]
    /// hands it out with the clusters (GLYPHS, B676).
    fn shape_glyphs(&self, text: &[u8], style: Style, size_64: u32) -> Option<(Vec<Resolved>, f32, Answer)> {
        let mut stack = self.stack(style.role, style.bold);
        let line = Self::text_key(LINE_OVER, text, &style);
        if stack.iter().any(|&i| !self.trust[i].knows(line)) {
            stack.retain(|&i| !self.trust[i].knows(line));
        }
        if stack.is_empty() {
            return None;
        }
        let s = match core::str::from_utf8(text) {
            Ok(s) => alloc::borrow::Cow::Borrowed(s),
            Err(_) => alloc::borrow::Cow::Owned(text.iter().map(|&b| if b < 0x80 { b as char } else { '?' }).collect()),
        };
        let size = size_64 as f32 / 64.0;
        let qs = Style { size, ..style };
        let inst: Vec<Font<'a>> = stack.iter().map(|&i| self.instance(i, &qs)).collect();
        let fonts: Vec<&Font> = inst.iter().collect();
        let trust: Vec<&Trust> = stack.iter().map(|&i| &self.trust[i]).collect();
        let extra = feature_tags(style.features);
        let track = style.tracking * size;
        let mut pen = 0f32;
        let mut glyphs = Vec::new();
        let name = Self::text_key(2, text, &style);
        let advance = |k: usize, g: u16| self.advance_of(stack[k], g, Some(&qs), true) as u16;
        let (shaped, how) = trust::shape(&fonts, &trust, name, self.clock.now(), self.purse(), &s, &ShapeOptions::default(), Direction::Auto, &extra, &|_, _| true, &advance);
        for (fi, g) in shaped {
            let f = fonts[fi];
            let sc = size / f.units_per_em.max(1) as f32;
            let mut adv = g.x_advance as f32 * sc;
            if track != 0.0 && g.x_advance != 0 {
                adv += track;
            }
            glyphs.push(Resolved { face: stack[fi] as u8, glyph: g.glyph, cluster: g.cluster, x: pen + g.x_offset as f32 * sc, y: -(g.y_offset as f32) * sc, adv });
            pen += adv;
        }
        Some((glyphs, pen, how))
    }

    /// GLYPHS (B676): `text` in `style` resolved glyph by glyph through the fallback chain — the slot each glyph
    /// came from, its glyph id (0 = `.notdef`: no face in the chain covers that cluster), its source cluster (byte
    /// offset) and its pen position, in VISUAL order (an RTL run's clusters descend as `x` grows). The same shaping
    /// path the draw calls take, uncached. Empty when no face can draw it.
    pub fn resolve(&self, text: &[u8], style: Style) -> Vec<Resolved> {
        let size_64 = floor(style.size * 64.0 + 0.5) as u32;
        self.shape_glyphs(text, style, size_64).map_or_else(Vec::new, |r| r.0)
    }

    /// Advance width of `text` in px (unhinted, fractional). 0 when no face can draw it.
    pub fn measure(&mut self, text: &[u8], style: Style) -> f32 {
        let name = self.width_key(text, &style);
        if let Some(&w) = self.widths.get(&name) {
            self.asked(text);
            // The records may have been forgotten just now, and the widths with them.
            if self.widths.contains_key(&name) && self.left_out == self.trust.iter().filter(|t| !t.trusted()).count() {
                return w;
            }
        }
        let Some(i) = self.shape_run(text, style) else { return 0.0 };
        let (w, how) = (self.runs[i].width, self.runs[i].how);
        if how != Answer::PutOff {
            if self.widths.len() >= trust::KEPT {
                self.widths.clear();
            }
            self.widths.insert(name, w);
        }
        w
    }

    /// The shaped glyphs of `text` (px, visual order), for callers that place them themselves.
    pub fn placed(&mut self, text: &[u8], style: Style) -> Vec<Placed> {
        match self.shape_run(text, style) {
            Some(i) => self.runs[i].glyphs.clone(),
            None => Vec::new(),
        }
    }

    /// The atlas index for `style` (created, or the least recently used one recycled, on a miss).
    fn atlas_for(&mut self, style: &Style) -> usize {
        let opsz_64 = if style.opsz > 0.0 { floor(style.opsz * 64.0 + 0.5) as u32 } else { 0 };
        let key = AtlasKey { role: style.role, bold: style.bold, weight: style.weight, size_64: floor(style.size * 64.0 + 0.5) as u32, opsz_64 };
        self.tick += 1;
        if let Some(i) = self.atlases.iter().position(|a| a.key == key) {
            self.atlases[i].used = self.tick;
            return i;
        }
        let fresh = Atlas { key, map: BTreeMap::new(), bytes: 0, used: self.tick };
        if self.atlases.len() < ATLAS_MAX {
            self.atlases.push(fresh);
            self.stats.atlases = self.atlases.len();
            return self.atlases.len() - 1;
        }
        let lru = (0..self.atlases.len()).min_by_key(|&i| self.atlases[i].used).unwrap_or(0);
        let old = core::mem::replace(&mut self.atlases[lru], fresh);
        self.stats.evictions += old.map.len() as u64;
        self.stats.flushes += 1;
        self.stats.cache_bytes -= old.bytes;
        lru
    }

    /// Make room for `cost` bytes for atlas `keep`: whole atlases go least-recently-used first, `keep` last.
    fn make_room(&mut self, keep: usize, cost: usize) {
        while self.stats.cache_bytes + cost > self.stats.cap_bytes {
            let victim = (0..self.atlases.len())
                .filter(|&i| i != keep && !self.atlases[i].map.is_empty())
                .min_by_key(|&i| self.atlases[i].used)
                .or_else(|| (!self.atlases[keep].map.is_empty()).then_some(keep));
            let Some(v) = victim else { break };
            let a = &mut self.atlases[v];
            self.stats.evictions += a.map.len() as u64;
            self.stats.flushes += 1;
            self.stats.cache_bytes -= a.bytes;
            a.map.clear();
            a.bytes = 0;
        }
    }

    /// What drawing `chars` characters at `size` px may cost: a font may make many glyphs of one character, each past the cache.
    pub(crate) fn line_work(size: f32, chars: usize) -> Work {
        let px = floor(size.clamp(0.0, 4096.0)) as u64;
        Work::new(LINE * glyph_steps(size) + (LINE_PER_CHAR + (LINE_PER_CHAR_PX + PER_SQUARE_PX * px) * px) * chars as u64)
    }

    /// The coverage bitmap of one glyph of slot `face` in `style`, through atlas `ai` (byte-bounded overall); a new one is paid
    /// from `line`, and none is made, or remembered as missing, when that is spent. One that went over its budget before is the missing
    /// glyph without a look at the font, and a face that is not trusted has none.
    fn glyph(&mut self, ai: usize, face: u8, glyph: u16, style: &Style, sub_x: u8, line: &Work) -> Option<&GlyphBitmap> {
        if !self.trusted(face as usize) {
            return None;
        }
        let w = self.weight_for(face as usize, style);
        let key = CacheKey {
            font: face as u32 | (w as u32) << 8,
            glyph,
            size_64: floor(style.size * 64.0 + 0.5) as u32,
            sub_x: sub_x % SUBPIXEL_STEPS as u8,
            sub_y: 0,
            hinting: self.hinting,
        };
        if self.atlases[ai].map.contains_key(&key) {
            self.stats.hits += 1;
        } else {
            self.stats.misses += 1;
            let name = [3, glyph as u64, key.size_64 as u64, w as u64 | (style.opsz.to_bits() as u64) << 16];
            let over = trust::key(&name, b"");
            if self.trust[face as usize].knows(over) {
                return if glyph == 0 { None } else { self.glyph(ai, face, 0, style, sub_x, line) };
            }
            if line.spent() || self.purse().is_some_and(|f| !f.open()) {
                return None;
            }
            let step = 1.0 / SUBPIXEL_STEPS as f32;
            let (size_q, sx) = (key.size_64 as f32 / 64.0, key.sub_x as f32 * step);
            let font = self.instance(face as usize, &Style { size: size_q, ..*style });
            let d = match self.hinting {
                crate::hint::Hinting::None => rasterize_glyph_on(&font, glyph, size_q, sx, 0.0, self.mode),
                h => {
                    let hinter = self.hinters.entry(face).or_insert_with(|| crate::hint::autofit::AutoHinter::new(&font));
                    rasterize_glyph_hinted_on(&font, hinter, glyph, size_q, sx, 0.0, self.mode, h)
                }
            };
            line.take(d.steps as usize);
            self.pay_frame(d.steps);
            if d.refused == Some(Refused::NoRoom) {
                self.trust[face as usize].pay(d.steps);
                self.stats.no_room += 1;
                return None;
            }
            let bm = d.bitmap;
            let cost = ENTRY_OVERHEAD + bm.as_ref().map_or(0, |b| b.data.len());
            let vast = (cost - ENTRY_OVERHEAD) as f32 > trust::VAST_EM2 * size_q * size_q + trust::VAST_MARGIN;
            let (t, had, now) = (&self.trust[face as usize], OUTLINE + glyph_steps(size_q), self.clock.now());
            t.pay(d.steps);
            if d.refused.is_some() {
                t.strike(over, now);
            } else if vast || trust::dear(d.steps, had) {
                t.made(trust::key(&name, &[key.sub_x]), d.steps, had, now);
            }
            let at = self.made.iter().position(|m| m.face == face).unwrap_or(self.made.len());
            if at == self.made.len() {
                self.made.push(Made { face, bytes: 0, vast: 0, steps: 0 });
            }
            let m = &mut self.made[at];
            m.bytes += cost as u64;
            m.vast += if vast { cost as u64 } else { 0 };
            m.steps += d.steps;
            self.make_room(ai, cost);
            self.stats.cache_bytes += cost;
            let a = &mut self.atlases[ai];
            a.bytes += cost;
            a.map.insert(key, bm);
        }
        self.atlases[ai].map.get(&key).and_then(|b| b.as_ref())
    }

    /// The face to blame when the line drawn so far, `pen` px long, is past what a line may be: its budget is spent, or a face's own
    /// bitmaps for it overflow the cache, so that every redraw would make them again, and are far more than the line's area or in boxes
    /// no real glyph has.
    fn blame(&self, pen: f32, size: f32, line: &Work) -> Option<u8> {
        if self.made.is_empty() {
            return None;
        }
        if line.spent() {
            return self.made.iter().max_by_key(|m| m.steps).map(|m| m.face);
        }
        let (cap, area) = (self.stats.cap_bytes as u64, (8.0 * pen.max(size) * size) as u64);
        // One large ligature in a title is not enough: eight of the smallest vast boxes are.
        let vast = cap.max((8.0 * trust::VAST_EM2 * size * size) as u64);
        self.made.iter().find(|m| m.vast > vast || m.bytes > cap && m.bytes > area).map(|m| m.face)
    }

    /// Composite `text` with its pen origin at (`x`, `baseline`) px: `put(px, py, coverage)` for every
    /// covered pixel, coverage already through the pre-blend for `ink`. With `max_x`, the run ENDS at the
    /// first glyph whose advance would pass it (all-or-nothing, the kernel's clip rule). With `row`, only
    /// that pixel row is visited (a strip painter's scanline). Returns the pen advance drawn, in px.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_with(
        &mut self,
        text: &[u8],
        style: Style,
        x: f32,
        baseline: f32,
        max_x: Option<f32>,
        row: Option<i32>,
        ink: u32,
        put: &mut dyn FnMut(i32, i32, u8),
    ) -> f32 {
        let Some(ri) = self.shape_run(text, style) else { return 0.0 };
        let lut = if luma(ink) < 128 { &PREBLEND_DARK } else { &PREBLEND_LIGHT };
        let glyphs = core::mem::take(&mut self.runs[ri].glyphs);
        let ai = self.atlas_for(&style);
        let iy = round(baseline) as i32;
        // A strip painter comes once for every row: its rows share one budget, or a line whose glyphs do not stay in the cache would
        // be made anew for each. A row above the last begins the next pass.
        self.made.clear();
        let (barred, none) = (Self::text_key(LINE_OVER, text, &style), Work::new(0));
        let whole = Self::line_work(style.size, core::str::from_utf8(text).map_or(text.len(), |t| t.chars().count()));
        let line = match (row, self.runs[ri].pass) {
            (Some(r), (at, last, left)) if at == iy && r >= last => {
                self.made = core::mem::take(&mut self.runs[ri].made);
                Work::new(left)
            }
            _ => whole.clone(),
        };
        // Pixels copied are paid from an account of their own: they say nothing of the font.
        let copies = whole;
        let (mut pen, mut out) = (0f32, None);
        for p in &glyphs {
            if let Some(m) = max_x {
                if x + pen + p.adv > m + 0.01 {
                    break;
                }
            }
            let (ix, sx) = split_position(x + p.x);
            let gy = iy.saturating_add(round(p.y) as i32);
            if row.map_or(true, |r| r == iy) {
                self.stats.glyphs_drawn += 1;
            }
            // A face this line went over with before, and that nothing stands in for, gives what the cache has.
            let from = if self.trust[p.face as usize].knows(barred) { &none } else { &line };
            let bm = if out == Some(p.face) { None } else { self.glyph(ai, p.face, p.glyph, &style, sx, from) };
            if let Some(bm) = bm {
                let (w, h) = (bm.width as i32, bm.height as i32);
                let (mut r0, mut r1) = match row {
                    Some(r) => {
                        let rr = r.saturating_sub(gy.saturating_add(bm.top));
                        if rr < 0 || rr >= h {
                            (0, 0)
                        } else {
                            (rr, rr + 1)
                        }
                    }
                    None => (0, h),
                };
                if !copies.take_each((r1 - r0) as usize * w as usize, LOOK) {
                    (r0, r1) = (0, 0);
                }
                for ry in r0..r1 {
                    let base = (ry * w) as usize;
                    for cx in 0..w {
                        let a = lut[bm.data[base + cx as usize] as usize];
                        if a != 0 {
                            put(ix.saturating_add(bm.left).saturating_add(cx), gy.saturating_add(bm.top).saturating_add(ry), a);
                        }
                    }
                }
            }
            pen += p.adv;
            if let (None, Some(f)) = (out, self.blame(pen, style.size, &line)) {
                self.trust[f as usize].strike(barred, self.clock.now());
                out = Some(f);
            }
        }
        if out.is_some() {
            // Shaped again without that face the next time.
            self.forget_runs();
            return pen;
        }
        self.runs[ri].glyphs = glyphs;
        if let Some(r) = row {
            self.runs[ri].pass = (iy, r, line.left());
            self.runs[ri].made = core::mem::take(&mut self.made);
        }
        pen
    }

    /// One character without shaping (a character-grid cell: the console). The glyph comes from the first
    /// face of the style's stack whose cmap has it (the primary's .notdef when none does); its pen origin is
    /// (`x`, `baseline`). Pixels go to `put` like [`Engine::draw_with`]. Returns the advance in px.
    pub fn draw_char_with(&mut self, c: char, style: Style, x: f32, baseline: f32, ink: u32, put: &mut dyn FnMut(i32, i32, u8)) -> f32 {
        self.asked(b" ");
        let stack = self.stack(style.role, style.bold);
        let Some(&first) = stack.first() else { return 0.0 };
        let (face, gid) = stack
            .iter()
            .find_map(|&i| {
                let g = self.slots[i].font.glyph_index(c);
                (g != 0).then_some((i, g))
            })
            .unwrap_or((first, 0));
        let adv = self.advance_of(face, gid, Some(&style), false) * style.size / self.slots[face].font.units_per_em.max(1) as f32;
        self.made.clear();
        let lut = if luma(ink) < 128 { &PREBLEND_DARK } else { &PREBLEND_LIGHT };
        let (ix, sx) = split_position(x);
        let iy = round(baseline) as i32;
        self.stats.glyphs_drawn += 1;
        let ai = self.atlas_for(&style);
        // A cell has no room for a box no real glyph has, and copying its pixels for each of a screen's cells would take longer than
        // making it: left blank.
        let most = trust::VAST_EM2 * style.size * style.size + trust::VAST_MARGIN;
        if let Some(bm) = self.glyph(ai, face as u8, gid, &style, sx, &Self::line_work(style.size, 1)).filter(|b| b.data.len() as f32 <= most) {
            let w = bm.width as i32;
            for ry in 0..bm.height as i32 {
                for cx in 0..w {
                    let a = lut[bm.data[(ry * w + cx) as usize] as usize];
                    if a != 0 {
                        put(ix.saturating_add(bm.left).saturating_add(cx), iy.saturating_add(bm.top).saturating_add(ry), a);
                    }
                }
            }
        }
        adv
    }

    /// [`Engine::draw_with`] into a 0RGB surface of `stride` pixels, clipped to `clip_w` x `clip_h` (glyphs
    /// end at `clip_w`, all-or-nothing; rows outside `clip_h` are not written). Blends over what is there.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_0rgb(
        &mut self,
        px: &mut [u32],
        stride: usize,
        clip_w: usize,
        clip_h: usize,
        x: f32,
        baseline: f32,
        text: &[u8],
        style: Style,
        ink: u32,
    ) -> f32 {
        let (cw, chh) = (clip_w as i32, clip_h as i32);
        self.draw_with(text, style, x, baseline, Some(clip_w as f32), None, ink, &mut |gx, gy, a| {
            if gx >= 0 && gy >= 0 && gx < cw && gy < chh {
                let i = gy as usize * stride + gx as usize;
                if i < px.len() {
                    px[i] = blend(px[i], ink, a);
                }
            }
        })
    }
}

fn metrics(f: &Font, work: &Work) -> [f32; 3] {
    let (a, d, g) = f.line_metrics_in(work);
    [a as f32, d as f32, g as f32]
}

fn has_latin(f: &Font) -> bool {
    ('!'..='~').all(|c| f.glyph_index(c) != 0)
}

/// Mix `ink` over `bg` (0x00RRGGBB) at coverage `a`; 0 and 255 are bit-exact (the kernel's `font::blend`).
#[inline]
pub fn blend(bg: u32, ink: u32, a: u8) -> u32 {
    match a {
        0 => bg,
        255 => ink,
        _ => {
            let a = a as i32;
            let ch = |shift: u32| -> u32 {
                let b = ((bg >> shift) & 0xFF) as i32;
                let i = ((ink >> shift) & 0xFF) as i32;
                (b + ((i - b) * a + 127) / 255) as u32
            };
            (ch(16) << 16) | (ch(8) << 8) | ch(0)
        }
    }
}

/// Rec. 601 luma of a 0RGB colour, 0..=255.
#[inline]
pub fn luma(c: u32) -> u32 {
    (((c >> 16) & 0xFF) * 299 + ((c >> 8) & 0xFF) * 587 + (c & 0xFF) * 114) / 1000
}

/// The panel's density from an EDID base block: (horizontal active pixels, image width in mm, ppi). The
/// first detailed timing descriptor (byte 54) gives both in its own units; a descriptor without a size
/// falls back to the base block's centimetre field (byte 21). `None` when neither is present.
pub fn edid_ppi(edid: &[u8]) -> Option<(u32, u32, u32)> {
    if edid.len() < 128 {
        return None;
    }
    let d = &edid[54..72];
    if d[0] == 0 && d[1] == 0 {
        return None; // not a timing descriptor
    }
    let hactive = d[2] as u32 | ((d[4] as u32 >> 4) << 8);
    let mut mm = d[12] as u32 | ((d[14] as u32 >> 4) << 8);
    if mm == 0 {
        mm = edid[21] as u32 * 10;
    }
    if hactive == 0 || mm == 0 {
        return None;
    }
    Some((hactive, mm, (hactive * 254 + mm * 5) / (mm * 10)))
}

/// The UI size in CSS px when no preference is set.
pub const DEFAULT_CSS_PX: i64 = 13;

/// CSS px → device px at `ppi` (96 = 1:1; 0 = unknown, taken as 96).
pub fn device_px(css_px: f32, ppi: u32) -> f32 {
    let ppi = if ppi == 0 { 96 } else { ppi };
    css_px * ppi as f32 / 96.0
}

/// Skia's A8 mask pre-blend for dark ink, `1 − (1 − (a + 0.2·a(1−a)))^(1/1.2)` — Chromium Linux's
/// SK_GAMMA_CONTRAST 0.2 / SK_GAMMA_EXPONENT 1.2, the fit FONTCORE's oracle landed on exactly.
pub static PREBLEND_DARK: [u8; 256] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
    16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31,
    32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 44, 45, 46,
    47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62,
    63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 77,
    78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93,
    94, 95, 96, 97, 98, 99, 100, 101, 101, 102, 103, 104, 105, 106, 107, 108,
    109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 122, 123,
    124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139,
    140, 141, 142, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154,
    155, 156, 157, 158, 159, 160, 161, 162, 162, 163, 164, 165, 166, 167, 168, 169,
    170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185,
    186, 187, 188, 189, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200,
    201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216,
    218, 219, 220, 221, 222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 233, 234,
    235, 236, 237, 238, 239, 241, 242, 243, 244, 246, 247, 248, 250, 251, 253, 255,
];
/// Light ink on a dark ground: the contrast term alone, `a + 0.2·a(1−a)` (gamma 1).
pub static PREBLEND_LIGHT: [u8; 256] = [
    0, 1, 2, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15, 17, 18,
    19, 20, 21, 23, 24, 25, 26, 27, 28, 30, 31, 32, 33, 34, 35, 36,
    38, 39, 40, 41, 42, 43, 44, 46, 47, 48, 49, 50, 51, 52, 54, 55,
    56, 57, 58, 59, 60, 61, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72,
    74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 85, 86, 87, 88, 89, 90,
    91, 92, 93, 94, 95, 96, 97, 98, 100, 101, 102, 103, 104, 105, 106, 107,
    108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 123, 124,
    125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140,
    141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156,
    157, 158, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171,
    172, 173, 174, 175, 176, 177, 178, 179, 179, 180, 181, 182, 183, 184, 185, 186,
    187, 188, 189, 190, 191, 192, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201,
    201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 210, 211, 212, 213, 214, 215,
    216, 217, 217, 218, 219, 220, 221, 222, 223, 223, 224, 225, 226, 227, 228, 229,
    229, 230, 231, 232, 233, 234, 235, 235, 236, 237, 238, 239, 240, 240, 241, 242,
    243, 244, 244, 245, 246, 247, 248, 249, 249, 250, 251, 252, 253, 253, 254, 255,
];

impl<'a> Engine<'a> {
    /// GLYPHSCHAINORDER (rmbp-ledger B1027; BP-video-19): [`Engine::add_face`] at slot `at` (clamped to the end), so a face
    /// read late joins the fallback chain at its loader-table position instead of the tail. The glyph atlases, the hinters
    /// and the run cache key on the SLOT INDEX, so an insert that shifts slots drops them all (counted as a flush).
    pub fn insert_face(&mut self, at: usize, name: &'static str, role: Role, bold: bool, font: Font<'a>) {
        if self.slots.len() >= 255 {
            return;
        }
        let at = at.min(self.slots.len());
        let shifted = at < self.slots.len();
        self.latin.insert(at, has_latin(&font));
        self.slots.insert(at, Slot { name, role, bold, font });
        self.trust.insert(at, Trust::default());
        if shifted {
            self.flush_all();
            self.hinters.clear();
        }
        self.forget_runs();
    }
}
