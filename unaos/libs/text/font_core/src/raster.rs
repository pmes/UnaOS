//! The scanline rasterizer: exact-area coverage accumulation with nonzero winding, 256 coverage levels,
//! subpixel origin offsets. Hinting happens before it: [`rasterize_glyph_hinted`] grid-fits the outline first.
//!
//! Method (the signed-area accumulation that FreeType's "smooth" rasterizer and font-rs both use): every
//! line segment, clipped to a pixel row and split at every pixel column it crosses, deposits into an
//! accumulation row its signed height `dy` (winding direction) split between the cell it passes through and
//! the next one, in proportion to the area of that cell lying to the RIGHT of the segment — which for a
//! straight piece inside one cell is exactly `dy * (1 - (mean x - cell left))`. A running sum along the row
//! then gives, per pixel, the exact signed area covered by the outline (the integral of the winding number
//! over the pixel); nonzero fill is `min(1, |area|)`. Quadratic and cubic segments are flattened to lines
//! adaptively (error below 1/32 px). Outline points are snapped to the 26.6 grid FreeType stores outlines on,
//! and coverage is quantized the way FreeType's gray rasterizer does (`min(255, floor(area * 256))`).
//!
//! [`RenderMode::Exact`] is the rasterizer above. [`RenderMode::SkiaAaa`] additionally snaps every edge
//! endpoint's y to the nearest 1/4 pixel before accumulation, which is what Skia's analytic AA scan converter
//! (`SkScan_AAAPath.cpp`, `snapY`) does and therefore what Chromium on Linux draws (the M2 oracle measured
//! it: Chromium's vertical edge coverage comes in exact quarters while horizontal coverage is continuous).

use crate::budget::{
    GlyphWork, Work, CANVAS, CANVAS_PER_PIXEL, CANVAS_PIXELS, COLUMN, EDGE, EMS_X, EMS_Y, GLYPH_EM2, GLYPH_MARGIN, OUTLINE, PER_SQUARE_PX, PIXELS, PIXEL, RASTER, RASTER_PER_PX, ROW,
};
use crate::fmath::{ceil, floor, round, sqrt};
use crate::path::OutlineSink;
use alloc::vec::Vec;

/// An 8-bit coverage bitmap of one glyph. `left`/`top` place its top-left pixel relative to the glyph
/// origin's integer pixel (y down: `top` is negative above the baseline).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlyphBitmap {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl GlyphBitmap {
    pub fn get(&self, x: u32, y: u32) -> u8 {
        if x >= self.width || y >= self.height {
            0
        } else {
            self.data[(y * self.width + x) as usize]
        }
    }
}

/// How coverage is computed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RenderMode {
    /// Exact signed area (the default).
    #[default]
    Exact,
    /// Exact area after snapping edge y to 1/4 px — Skia analytic-AA (Chromium) compatible.
    SkiaAaa,
}

/// Why there is no drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It is past its budget, or larger than a canvas may be: the same the next time.
    Over,
    /// The heap had no room for it. That says nothing of the font, and it can be asked for again.
    NoRoom,
}

/// Accumulation canvas.
pub struct Rasterizer {
    w: usize,
    h: usize,
    acc: Vec<f32>,
    cur: (f32, f32),
    start: (f32, f32),
    /// Set when points are snapped to 1/64 px like a FreeType outline (default true).
    pub snap_26_6: bool,
    pub mode: RenderMode,
    /// What the edges may still cost; one that is spent takes no more of them.
    work: Work,
}

const FLATTEN_TOL: f32 = 1.0 / 32.0;

impl Rasterizer {
    /// [`Rasterizer::with_budget`] for a caller that has none of its own, on a small one that follows the canvas asked for. One that
    /// cannot be had is blank, and stays so.
    pub fn new(w: usize, h: usize) -> Self {
        Self::with_budget(w, h, CANVAS + CANVAS_PER_PIXEL * (w as u64).saturating_mul(h as u64).min(CANVAS_PIXELS)).unwrap_or_else(|_| Self::on(0, 0, Vec::new(), 0))
    }

    /// A canvas for a caller's own polygons (a glyph has [`Rasterizer::for_glyph`]) that may cost `steps`: 200 an edge or a piece of a
    /// curve, 100 for each row and each column it passes. Refused past [`CANVAS_PIXELS`] or when the heap has no room. There is no
    /// canvas without a budget; when it is spent there is no drawing.
    pub fn with_budget(w: usize, h: usize, steps: u64) -> Result<Self, Refused> {
        (w as u64).checked_mul(h as u64).filter(|&a| a <= CANVAS_PIXELS).ok_or(Refused::Over)?;
        Self::over(w, h, steps)
    }

    /// The canvas of one glyph asked for at `size` px an em, its box from [`glyph_box`].
    pub fn for_glyph(w: usize, h: usize, size: f32) -> Result<Self, Refused> {
        Self::of_glyph(w, h, size, glyph_steps(size))
    }

    /// The canvas of one glyph on a budget of `steps`, its pixels paid for before they are asked of the heap.
    fn of_glyph(w: usize, h: usize, size: f32, steps: u64) -> Result<Self, Refused> {
        let most = (GLYPH_EM2 * size * size) as u64 + GLYPH_MARGIN;
        let pay = (w as u64).checked_mul(h as u64).filter(|&a| a <= PIXELS.min(most)).ok_or(Refused::Over)? * PIXEL;
        Self::over(w, h, steps.checked_sub(pay).ok_or(Refused::Over)?)
    }

    fn over(w: usize, h: usize, steps: u64) -> Result<Self, Refused> {
        Ok(Self::on(w, h, zeroed(w.checked_add(2).and_then(|w| w.checked_mul(h)).ok_or(Refused::Over)?)?, steps))
    }

    fn on(w: usize, h: usize, acc: Vec<f32>, steps: u64) -> Self {
        Rasterizer { w, h, acc, cur: (0.0, 0.0), start: (0.0, 0.0), snap_26_6: true, mode: RenderMode::Exact, work: Work::new(steps) }
    }

    /// The steps paid so far.
    pub fn steps(&self) -> u64 {
        self.work.count().0
    }

    pub fn width(&self) -> usize {
        self.w
    }
    pub fn height(&self) -> usize {
        self.h
    }

    fn snap(&self, x: f32, y: f32) -> (f32, f32) {
        if self.snap_26_6 { (round(x * 64.0) / 64.0, round(y * 64.0) / 64.0) } else { (x, y) }
    }

    /// Deposit one straight edge (pixel coordinates, y down).
    pub fn line(&mut self, p0: (f32, f32), p1: (f32, f32)) {
        // Paid wherever it lies: one that crosses no row was looked at all the same.
        if !self.work.take(EDGE) {
            return;
        }
        if !(p0.0.is_finite() && p0.1.is_finite() && p1.0.is_finite() && p1.1.is_finite()) {
            return;
        }
        let (p0, p1) = if self.mode == RenderMode::SkiaAaa {
            let q = |v: f32| round(v * 4.0) / 4.0;
            ((p0.0, q(p0.1)), (p1.0, q(p1.1)))
        } else {
            (p0, p1)
        };
        if p0.1 == p1.1 {
            return;
        }
        let (dir, a, b) = if p0.1 < p1.1 { (1.0f32, p0, p1) } else { (-1.0f32, p1, p0) };
        let hh = self.h as f32;
        let ya = a.1.max(0.0);
        let yb = b.1.min(hh);
        if ya >= yb {
            return;
        }
        let dxdy = (b.0 - a.0) / (b.1 - a.1);
        let wf = self.w as f32;
        // Its rows, and the columns of the canvas it crosses in them all: a straight edge passes each once.
        let at = |y: f32| (a.0 + (y - a.1) * dxdy).clamp(0.0, wf);
        let cross = (at(yb) - at(ya)).abs();
        if !self.work.take((2 + (yb - ya) as usize) * ROW + cross as usize * COLUMN) {
            return;
        }
        let mut y = ya;
        let mut row = floor(ya) as usize;
        while y < yb && row < self.h {
            let ynext = ((row + 1) as f32).min(yb);
            let dy = ynext - y;
            if dy > 0.0 {
                let x0 = a.0 + (y - a.1) * dxdy;
                let x1 = a.0 + (ynext - a.1) * dxdy;
                self.row_segment(row, x0.clamp(0.0, wf), x1.clamp(0.0, wf), dy * dir);
            }
            y = ynext;
            row += 1;
        }
    }

    /// One row-clipped piece from x0 to x1 (already clamped to [0, w]) with signed height `d`.
    /// Splits at pixel columns. Rows are `w + 2` cells wide so the deposit right of column w-1 stays in-row.
    fn row_segment(&mut self, row: usize, cx0: f32, cx1: f32, d: f32) {
        let base = row * (self.w + 2);
        let (lo, hi) = if cx0 <= cx1 { (cx0, cx1) } else { (cx1, cx0) };
        let i0 = floor(lo) as usize;
        let i1 = floor(hi) as usize;
        if i0 == i1 || hi == floor(hi) && i1 == i0 + 1 {
            // Within a single cell (an x exactly on the right border still belongs to cell i0).
            let i = i0;
            let mx = 0.5 * (lo + hi) - i as f32;
            self.add(base, i, d * (1.0 - mx));
            self.add(base, i + 1, d * mx);
            return;
        }
        // Split the piece at each column boundary; height shares are proportional to x-extent.
        let span = hi - lo;
        let mut x = lo;
        let mut i = i0;
        while x < hi {
            let xn = ((i + 1) as f32).min(hi);
            let part = d * (xn - x) / span;
            let mx = 0.5 * (x + xn) - i as f32;
            self.add(base, i, part * (1.0 - mx));
            self.add(base, i + 1, part * mx);
            x = xn;
            i += 1;
        }
    }

    #[inline]
    fn add(&mut self, base: usize, i: usize, v: f32) {
        if let Some(c) = self.acc.get_mut(base + i) {
            *c += v;
        }
    }

    /// A curve that lies above the canvas, below it or right of it leaves no mark on it.
    fn off(&self, p: &[(f32, f32)]) -> bool {
        p.iter().all(|p| p.1 < -1.0) || p.iter().all(|p| p.1 > self.h as f32 + 1.0) || p.iter().all(|p| p.0 > self.w as f32)
    }

    fn quad(&mut self, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32)) {
        if !self.work.take(EDGE) || self.off(&[p0, p1, p2]) {
            return;
        }
        let ddx = p0.0 - 2.0 * p1.0 + p2.0;
        let ddy = p0.1 - 2.0 * p1.1 + p2.1;
        let dev = sqrt(ddx * ddx + ddy * ddy) * 0.25;
        let n = (ceil(sqrt(dev / FLATTEN_TOL)) as usize).clamp(1, 256);
        let mut prev = p0;
        for k in 1..=n {
            if self.work.spent() {
                return;
            }
            let t = k as f32 / n as f32;
            let mt = 1.0 - t;
            let p = (
                mt * mt * p0.0 + 2.0 * mt * t * p1.0 + t * t * p2.0,
                mt * mt * p0.1 + 2.0 * mt * t * p1.1 + t * t * p2.1,
            );
            self.line(prev, p);
            prev = p;
        }
    }

    fn cubic(&mut self, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)) {
        if !self.work.take(EDGE) || self.off(&[p0, p1, p2, p3]) {
            return;
        }
        let d1 = ((p0.0 - 2.0 * p1.0 + p2.0), (p0.1 - 2.0 * p1.1 + p2.1));
        let d2 = ((p1.0 - 2.0 * p2.0 + p3.0), (p1.1 - 2.0 * p2.1 + p3.1));
        let m = (d1.0 * d1.0 + d1.1 * d1.1).max(d2.0 * d2.0 + d2.1 * d2.1);
        let dev = sqrt(m) * 0.75;
        let n = (ceil(sqrt(dev / FLATTEN_TOL)) as usize).clamp(1, 256);
        let mut prev = p0;
        for k in 1..=n {
            if self.work.spent() {
                return;
            }
            let t = k as f32 / n as f32;
            let mt = 1.0 - t;
            let a = mt * mt * mt;
            let b = 3.0 * mt * mt * t;
            let c = 3.0 * mt * t * t;
            let dd = t * t * t;
            let p = (
                a * p0.0 + b * p1.0 + c * p2.0 + dd * p3.0,
                a * p0.1 + b * p1.1 + c * p2.1 + dd * p3.1,
            );
            self.line(prev, p);
            prev = p;
        }
    }

    /// The signed area covered in each pixel (the running sum of the accumulation row, before the nonzero
    /// rule): its total is the outline's exact signed area in px², whatever the contours' overlap. Empty when the edges passed
    /// the canvas's budget (what is there is not the drawing) or the heap has no room.
    pub fn signed_area(&self) -> Vec<f32> {
        if self.work.spent() {
            return Vec::new();
        }
        let Ok(mut out) = zeroed(self.w * self.h) else { return Vec::new() };
        for y in 0..self.h {
            let mut s = 0.0f32;
            for x in 0..self.w {
                s += self.acc[y * (self.w + 2) + x];
                out[y * self.w + x] = s;
            }
        }
        out
    }

    /// Resolve the accumulation into coverage bytes (nonzero rule).
    pub fn finish(&self) -> Result<Vec<u8>, Refused> {
        if self.work.spent() {
            return Err(Refused::Over);
        }
        let mut out = zeroed(self.w * self.h)?;
        for (row, acc) in out.chunks_exact_mut(self.w.max(1)).zip(self.acc.chunks_exact(self.w + 2)) {
            let (mut s, mut v) = (0.0f32, 0u8);
            for (o, &a) in row.iter_mut().zip(acc) {
                // No edge in this cell (0.0 or -0.0): the sum stands, and no float is touched.
                if a.to_bits() << 1 != 0 {
                    s += a;
                    v = ((s.abs() * 256.0) as i32).clamp(0, 255) as u8;
                }
                *o = v;
            }
        }
        Ok(out)
    }
}

/// An [`OutlineSink`] that maps font units into a rasterizer: px = ox + x*scale, py = oy - y*scale.
pub struct Scaled<'r> {
    pub r: &'r mut Rasterizer,
    pub scale: f32,
    pub ox: f32,
    pub oy: f32,
}

impl Scaled<'_> {
    fn map(&self, x: f32, y: f32) -> (f32, f32) {
        self.r.snap(self.ox + x * self.scale, self.oy - y * self.scale)
    }
}

impl OutlineSink for Scaled<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        self.r.cur = p;
        self.r.start = p;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        let c = self.r.cur;
        self.r.line(c, p);
        self.r.cur = p;
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p1 = self.map(x1, y1);
        let p = self.map(x, y);
        let c = self.r.cur;
        self.r.quad(c, p1, p);
        self.r.cur = p;
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p1 = self.map(x1, y1);
        let p2 = self.map(x2, y2);
        let p = self.map(x, y);
        let c = self.r.cur;
        self.r.cubic(c, p1, p2, p);
        self.r.cur = p;
    }
    fn close(&mut self) {
        let (c, s) = (self.r.cur, self.r.start);
        if c != s {
            self.r.line(c, s);
        }
        self.r.cur = s;
    }
}

/// Rasterize glyph `gid` of `font` at `size` pixels per em, with the origin at subpixel offset
/// (`sub_x`, `sub_y`) in [0,1) px (y down). `None` when the glyph has no outline (e.g. space).
pub fn rasterize_glyph(font: &crate::Font, gid: u16, size: f32, sub_x: f32, sub_y: f32) -> Option<GlyphBitmap> {
    rasterize_glyph_mode(font, gid, size, sub_x, sub_y, RenderMode::Exact)
}

/// [`rasterize_glyph`] with an explicit [`RenderMode`].
pub fn rasterize_glyph_mode(
    font: &crate::Font,
    gid: u16,
    size: f32,
    sub_x: f32,
    sub_y: f32,
    mode: RenderMode,
) -> Option<GlyphBitmap> {
    if size.is_nan() || size <= 0.0 || size > 4096.0 {
        return None;
    }
    rasterize_glyph_on(font, gid, size, sub_x, sub_y, mode).bitmap
}

/// The steps one glyph asked for at `size` px an em may be drawn in.
pub(crate) fn glyph_steps(size: f32) -> u64 {
    let px = ceil(size.clamp(0.0, 4096.0)) as u64;
    RASTER + (RASTER_PER_PX + PER_SQUARE_PX * px) * px
}

/// A glyph drawn: its bitmap, the steps it took, and why it is not what was asked for, if it is not.
pub(crate) struct Drawn {
    pub bitmap: Option<GlyphBitmap>,
    pub steps: u64,
    pub refused: Option<Refused>,
}

/// [`rasterize_glyph_mode`] with its account. A glyph the font has but whose outline is malformed or past its budget is drawn as
/// the missing glyph (SR2068), on a quarter of the budget.
pub(crate) fn rasterize_glyph_on(font: &crate::Font, gid: u16, size: f32, sub_x: f32, sub_y: f32, mode: RenderMode) -> Drawn {
    let steps = glyph_steps(size);
    // `Err(None)`: malformed.
    let draw = |gid: u16, steps: u64, points: u64| -> (Result<Option<GlyphBitmap>, Option<Refused>>, u64) {
        let work = GlyphWork { steps: Work::new(points), ..GlyphWork::new() };
        let path = font.glyph_path_in(gid, &work);
        let read = work.steps.count().0;
        match path {
            None => (Err((work.steps.spent() || work.components.spent()).then_some(Refused::Over)), read),
            Some(p) if p.is_empty() => (Ok(None), read),
            Some(p) => {
                let (b, drawn) = rasterize_path(&p, size / font.units_per_em as f32, size, sub_x, sub_y, mode, steps);
                (b.map_err(Some), read + drawn)
            }
        }
    };
    let (b, spent) = draw(gid, steps, OUTLINE);
    match b {
        Ok(bitmap) => Drawn { bitmap, steps: spent, refused: None },
        Err(why) if gid != 0 && gid < font.num_glyphs && why != Some(Refused::NoRoom) => {
            let (b, more) = draw(0, steps / 4, OUTLINE / 4);
            Drawn { bitmap: b.ok().flatten(), steps: spent + more, refused: why }
        }
        Err(why) => Drawn { bitmap: None, steps: spent, refused: why },
    }
}

/// Where `path`, at `scale` px a unit and asked for at `size` px an em, is drawn: (left, top, width, height) of its control box
/// (control points bound the curve) with 1 px for snapping, no further than [`EMS_X`] and [`EMS_Y`] ems from its origin. The font
/// says where the points are; the size asked for says how many pixels that is worth. `None` when nothing of it is there.
pub fn glyph_box(path: &crate::Path, scale: f32, size: f32, sub_x: f32, sub_y: f32) -> Option<(i32, i32, usize, usize)> {
    let (ex, ey) = (ceil(EMS_X * size) as i64 + 2, ceil(EMS_Y * size) as i64 + 2);
    let x0 = (floor(sub_x + path.x_min * scale) as i64).saturating_sub(1).max(-ex);
    let x1 = (ceil(sub_x + path.x_max * scale) as i64).saturating_add(1).min(ex);
    let y0 = (floor(sub_y - path.y_max * scale) as i64).saturating_sub(1).max(-ey);
    let y1 = (ceil(sub_y - path.y_min * scale) as i64).saturating_add(1).min(ey);
    (x0 < x1 && y0 < y1).then(|| (x0 as i32, y0 as i32, (x1 - x0) as usize, (y1 - y0) as usize))
}

/// A path at `scale` px a unit, and the steps it took: `Ok(None)` when none of it is in its box or the
/// box is past [`PIXELS`].
fn rasterize_path(path: &crate::Path, scale: f32, size: f32, sub_x: f32, sub_y: f32, mode: RenderMode, steps: u64) -> (Result<Option<GlyphBitmap>, Refused>, u64) {
    let Some((left, top, w, h)) = glyph_box(path, scale, size, sub_x, sub_y) else { return (Ok(None), 0) };
    if w as u64 * h as u64 > PIXELS {
        return (Ok(None), 0);
    }
    let mut r = match Rasterizer::of_glyph(w, h, size, steps) {
        Ok(r) => r,
        Err(why) => return (Err(why), 0),
    };
    r.mode = mode;
    path.replay(&mut Scaled { r: &mut r, scale, ox: sub_x - left as f32, oy: sub_y - top as f32 });
    let b = r.finish().map(|data| trim(GlyphBitmap { left, top, width: w as u32, height: h as u32, data }));
    (b.map(Some), steps - r.work.left())
}

/// Rasterize a path given in PIXELS (y up, origin at the pen position) — e.g. a hinted outline from
/// [`crate::hint::Outline::to_path_26_6`], asked for at `size` px an em — with the origin at subpixel offset (`sub_x`, `sub_y`).
pub fn rasterize_path_px(path: &crate::Path, size: f32, sub_x: f32, sub_y: f32, mode: RenderMode) -> Option<GlyphBitmap> {
    if path.is_empty() || size.is_nan() {
        return None;
    }
    rasterize_path(path, 1.0, size, sub_x, sub_y, mode, glyph_steps(size)).0.ok().flatten()
}

/// [`rasterize_glyph_mode`] with a [`Hinting`](crate::hint::Hinting) mode. `Slight` hints TrueType outlines with
/// the light auto-hinter (`hinter` is the face's [`AutoHinter`](crate::hint::autofit::AutoHinter)); other outline
/// formats, and `None`, rasterize unhinted.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_glyph_hinted(
    font: &crate::Font,
    hinter: &mut crate::hint::autofit::AutoHinter,
    gid: u16,
    size: f32,
    sub_x: f32,
    sub_y: f32,
    mode: RenderMode,
    hinting: crate::hint::Hinting,
) -> Option<GlyphBitmap> {
    // FONTSCRAFT (B640): the auto-hinter reads the stored (default-master) points; an instanced variable face draws
    // its varied outline unhinted (DESIGN-LANGUAGE §2.2: no hinting at scale >= 2) rather than the wrong master.
    if size.is_nan() || size <= 0.0 || size > 4096.0 {
        return None;
    }
    rasterize_glyph_hinted_on(font, hinter, gid, size, sub_x, sub_y, mode, hinting).bitmap
}

/// [`rasterize_glyph_hinted`] with its account, the hinter's own work not in it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn rasterize_glyph_hinted_on(font: &crate::Font, hinter: &mut crate::hint::autofit::AutoHinter, gid: u16, size: f32, sub_x: f32, sub_y: f32, mode: RenderMode, hinting: crate::hint::Hinting) -> Drawn {
    let hinted = if hinting == crate::hint::Hinting::None || !hinter.hintable || font.is_instanced() { None } else { hinter.hint(font, gid, size) };
    let Some(path) = hinted.map(|o| o.to_path_26_6()) else { return rasterize_glyph_on(font, gid, size, sub_x, sub_y, mode) };
    if path.is_empty() {
        return Drawn { bitmap: None, steps: 0, refused: None };
    }
    let (b, steps) = rasterize_path(&path, 1.0, size, sub_x, sub_y, mode, glyph_steps(size));
    Drawn { refused: b.as_ref().err().copied(), bitmap: b.ok().flatten(), steps }
}

/// `n` zeroes, if the heap has room for them.
fn zeroed<T: Copy + Default>(n: usize) -> Result<Vec<T>, Refused> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Refused::NoRoom)?;
    v.resize(n, T::default());
    Ok(v)
}

/// Drop all-zero border rows/columns.
fn trim(b: GlyphBitmap) -> GlyphBitmap {
    let (w, h) = (b.width as usize, b.height as usize);
    let row_empty = |y: usize| b.data[y * w..(y + 1) * w].iter().all(|&v| v == 0);
    let col_empty = |x: usize| (0..h).all(|y| b.data[y * w + x] == 0);
    let mut t = 0;
    while t < h && row_empty(t) {
        t += 1;
    }
    if t == h {
        return GlyphBitmap { left: b.left, top: b.top, width: 0, height: 0, data: Vec::new() };
    }
    let mut bt = h;
    while bt > t && row_empty(bt - 1) {
        bt -= 1;
    }
    let mut l = 0;
    while l < w && col_empty(l) {
        l += 1;
    }
    let mut r = w;
    while r > l && col_empty(r - 1) {
        r -= 1;
    }
    let (nw, nh) = (r - l, bt - t);
    let mut data = Vec::new();
    if data.try_reserve_exact(nw * nh).is_err() {
        return b;
    }
    for y in t..bt {
        data.extend_from_slice(&b.data[y * w + l..y * w + r]);
    }
    GlyphBitmap { left: b.left + l as i32, top: b.top + t as i32, width: nw as u32, height: nh as u32, data }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn fill(r: &mut Rasterizer, pts: &[(f32, f32)]) {
        for i in 0..pts.len() {
            r.line(pts[i], pts[(i + 1) % pts.len()]);
        }
    }

    #[test]
    fn unit_square_is_full() {
        let mut r = Rasterizer::new(4, 4);
        fill(&mut r, &[(1.0, 1.0), (3.0, 1.0), (3.0, 3.0), (1.0, 3.0)]);
        let c = r.finish().unwrap();
        assert_eq!(&c[4..8], &[0, 255, 255, 0]);
        assert_eq!(&c[8..12], &[0, 255, 255, 0]);
        assert_eq!(&c[0..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn half_pixel_square_is_half() {
        // A square from x=0.5..1.5 covers half of pixels 0 and 1.
        let mut r = Rasterizer::new(3, 1);
        fill(&mut r, &[(0.5, 0.0), (1.5, 0.0), (1.5, 1.0), (0.5, 1.0)]);
        let c = r.finish().unwrap();
        assert_eq!(c, vec![128, 128, 0]);
    }

    #[test]
    fn diagonal_triangle_exact_area() {
        // Right triangle covering exactly half of a 1x1 pixel: area 0.5 → 128.
        let mut r = Rasterizer::new(2, 1);
        fill(&mut r, &[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
        let c = r.finish().unwrap();
        assert_eq!(c, vec![128, 0]);
        // A triangle spanning 4 px wide, 1 px tall: areas 1/8, 3/8, 5/8, 7/8 of each pixel.
        let mut r = Rasterizer::new(4, 1);
        fill(&mut r, &[(0.0, 0.0), (4.0, 1.0), (0.0, 1.0)]);
        let c = r.finish().unwrap();
        assert_eq!(c, vec![224, 160, 96, 32]);
    }

    #[test]
    fn winding_nonzero_overlap_saturates_and_opposite_cancels() {
        // Two same-direction overlapping squares → coverage stays 255 (nonzero), never wraps.
        let mut r = Rasterizer::new(3, 1);
        let sq = [(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (0.0, 1.0)];
        fill(&mut r, &sq);
        fill(&mut r, &[(1.0, 0.0), (3.0, 0.0), (3.0, 1.0), (1.0, 1.0)]);
        assert_eq!(r.finish().unwrap(), vec![255, 255, 255]);
        // A counter-wound inner square punches a hole.
        let mut r = Rasterizer::new(3, 1);
        fill(&mut r, &[(0.0, 0.0), (3.0, 0.0), (3.0, 1.0), (0.0, 1.0)]);
        fill(&mut r, &[(1.0, 0.0), (1.0, 1.0), (2.0, 1.0), (2.0, 0.0)]);
        assert_eq!(r.finish().unwrap(), vec![255, 0, 255]);
    }

    #[test]
    fn skia_mode_snaps_edges_to_quarter_rows() {
        // A bar from y=0.3 to 1.3: exact gives 0.7/0.3; Skia-AAA snaps to 0.25..1.25 → 0.75/0.25.
        let pts = [(0.0, 0.3), (1.0, 0.3), (1.0, 1.3), (0.0, 1.3)];
        let mut r = Rasterizer::new(1, 2);
        fill(&mut r, &pts);
        assert_eq!(r.finish().unwrap(), vec![179, 76]);
        let mut r = Rasterizer::new(1, 2);
        r.mode = RenderMode::SkiaAaa;
        fill(&mut r, &pts);
        assert_eq!(r.finish().unwrap(), vec![192, 64]);
    }

    #[test]
    fn circle_area_matches_pi_r2() {
        // A flattened circle of radius 10 px: total coverage ≈ π r² within 0.2 %.
        let mut r = Rasterizer::new(24, 24);
        r.snap_26_6 = false;
        let n = 720;
        let pts: Vec<(f32, f32)> = (0..n)
            .map(|k| {
                let a = k as f64 * core::f64::consts::TAU / n as f64;
                ((12.0 + 10.0 * libm_cos(a)) as f32, (12.0 + 10.0 * libm_sin(a)) as f32)
            })
            .collect();
        fill(&mut r, &pts);
        let sum: f64 = r.finish().unwrap().iter().map(|&v| v as f64 / 255.0).sum();
        let want = core::f64::consts::PI * 100.0;
        assert!((sum - want).abs() / want < 0.004, "{sum} vs {want}");
    }

    // Tiny Taylor-series trig so the test needs no std.
    fn libm_sin(x: f64) -> f64 {
        let mut x = x % core::f64::consts::TAU;
        if x > core::f64::consts::PI {
            x -= core::f64::consts::TAU;
        }
        let mut term = x;
        let mut s = x;
        for k in 1..20 {
            term *= -x * x / ((2 * k) as f64 * (2 * k + 1) as f64);
            s += term;
        }
        s
    }
    fn libm_cos(x: f64) -> f64 {
        libm_sin(x + core::f64::consts::FRAC_PI_2)
    }
}
