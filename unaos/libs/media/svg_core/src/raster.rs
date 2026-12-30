//! The canvas: premultiplied RGBA8 pixmaps, coverage masks, and path filling.
//!
//! Filling goes through **font_core's exact-area scanline rasterizer** (`font_core::raster::Rasterizer`, the
//! same accumulation FONTCORE draws glyphs with — one rasterizer, two users): each flattened edge deposits its
//! signed area into an accumulation row; the running sum is the exact integral of the winding number over each
//! pixel. Nonzero coverage is `min(1, |a|)`; even-odd folds it, `a mod 2` reflected about 1 — the rule
//! FreeType's gray rasterizer uses. Curves are flattened here in device space to 1/20 px.

use crate::budget::{Meter, cost, zeroed};
use crate::fmath::{ceil, floor};
use crate::geom::Path;
use crate::paint::Shader;
use alloc::vec;
use alloc::vec::Vec;
use font_core::raster::Rasterizer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

/// Premultiplied RGBA, 8 bits per channel, row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct Pixmap {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

/// A coverage region: `w × h` bytes placed at (`x`, `y`) on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Coverage {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

/// A full-canvas alpha mask (clip paths, masks).
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

pub const FLATTEN_TOL: f64 = 0.05;

#[inline]
pub fn div255(v: u32) -> u32 {
    // Exact round(v / 255) for v ≤ 255*255.
    let t = v + 128;
    (t + (t >> 8)) >> 8
}

impl Pixmap {
    pub fn new(w: usize, h: usize) -> Pixmap {
        Pixmap { w, h, data: vec![0; w * h * 4] }
    }

    /// DOCSIZE (SR10650): [`Pixmap::new`] for a size the file decides: `None` when it does not fit the heap.
    pub fn try_new(w: usize, h: usize) -> Option<Pixmap> {
        Some(Pixmap { w, h, data: zeroed(w.checked_mul(h)?.checked_mul(4)?)? })
    }

    pub fn try_clone(&self) -> Option<Pixmap> {
        let mut data = Vec::new();
        data.try_reserve_exact(self.data.len()).ok()?;
        data.extend_from_slice(&self.data);
        Some(Pixmap { w: self.w, h: self.h, data })
    }

    /// Source-over a premultiplied float colour (each 0..=1) scaled by `k` (0..=1) onto pixel (x, y).
    #[inline]
    pub fn blend(&mut self, x: usize, y: usize, c: [f32; 4], k: f32) {
        let i = (y * self.w + x) * 4;
        let sa = c[3] * k;
        if sa <= 0.0 {
            return;
        }
        let inv = 1.0 - sa;
        let d = &mut self.data[i..i + 4];
        for ch in 0..4 {
            let v = c[ch] * k * 255.0 + d[ch] as f32 * inv;
            d[ch] = (v + 0.5).clamp(0.0, 255.0) as u8;
        }
    }

    /// Composite `src` onto `self` (source-over), each source pixel scaled by `opacity` and by `mask` if given.
    pub fn draw_pixmap(&mut self, src: &Pixmap, opacity: f32, mask: Option<&Mask>) {
        let op = (opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        for p in 0..self.w * self.h {
            let i = p * 4;
            let mut k = op;
            if let Some(m) = mask {
                k = div255(k * m.data[p] as u32);
            }
            if k == 0 {
                continue;
            }
            let s = &src.data[i..i + 4];
            if s[3] == 0 {
                continue;
            }
            let sa = div255(s[3] as u32 * k);
            let inv = 255 - sa;
            let d = &mut self.data[i..i + 4];
            for ch in 0..4 {
                let sv = div255(s[ch] as u32 * k);
                d[ch] = (sv + div255(d[ch] as u32 * inv)).min(255) as u8;
            }
        }
    }

    /// [`Pixmap::draw_pixmap`] through a mask that is `cov` and nothing else: only its rectangle is walked.
    pub fn draw_through(&mut self, src: &Pixmap, cov: &Coverage) {
        for yy in 0..cov.h {
            for xx in 0..cov.w {
                let k = div255(255 * cov.data[yy * cov.w + xx] as u32);
                let i = ((cov.y + yy) * self.w + cov.x + xx) * 4;
                let s = &src.data[i..i + 4];
                if k == 0 || s[3] == 0 {
                    continue;
                }
                let inv = 255 - div255(s[3] as u32 * k);
                let d = &mut self.data[i..i + 4];
                for ch in 0..4 {
                    d[ch] = (div255(s[ch] as u32 * k) + div255(d[ch] as u32 * inv)).min(255) as u8;
                }
            }
        }
    }

    /// Multiply every pixel by a mask (in place).
    pub fn apply_mask(&mut self, m: &Mask) {
        for p in 0..self.w * self.h {
            let k = m.data[p] as u32;
            if k == 255 {
                continue;
            }
            let d = &mut self.data[p * 4..p * 4 + 4];
            for ch in d.iter_mut() {
                *ch = div255(*ch as u32 * k) as u8;
            }
        }
    }

    /// Straight (non-premultiplied) RGBA bytes.
    pub fn to_straight(&self) -> Vec<u8> {
        self.clone().into_straight()
    }

    /// [`Pixmap::to_straight`] in place: the canvas is not held twice.
    pub fn into_straight(self) -> Vec<u8> {
        let mut out = self.data;
        for px in out.chunks_exact_mut(4) {
            let a = px[3] as u32;
            if a == 0 {
                px[0] = 0;
                px[1] = 0;
                px[2] = 0;
            } else if a < 255 {
                for ch in 0..3 {
                    px[ch] = ((px[ch] as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        out
    }
}

impl Mask {
    pub fn new(w: usize, h: usize, fill: u8) -> Mask {
        Mask { w, h, data: vec![fill; w * h] }
    }
    pub fn try_new(w: usize, h: usize, fill: u8) -> Option<Mask> {
        let mut data = zeroed(w.checked_mul(h)?)?;
        if fill != 0 {
            data.fill(fill);
        }
        Some(Mask { w, h, data })
    }
    pub fn multiply(&mut self, o: &Mask) {
        for (a, b) in self.data.iter_mut().zip(o.data.iter()) {
            *a = div255(*a as u32 * *b as u32) as u8;
        }
    }
    /// Union a coverage region in: a = a + c − a·c.
    pub fn union_coverage(&mut self, c: &Coverage) {
        for yy in 0..c.h {
            for xx in 0..c.w {
                let v = c.data[yy * c.w + xx] as u32;
                if v == 0 {
                    continue;
                }
                let i = (c.y + yy) * self.w + c.x + xx;
                let a = self.data[i] as u32;
                self.data[i] = (a + v - div255(a * v)).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
pub fn fill_coverage(path: &Path, rule: FillRule, w: usize, h: usize, aa: bool) -> Option<Coverage> {
    fill_coverage_in(path, rule, w, h, aa, &Meter::owned(crate::Budget::for_host()))
}

/// Rasterize a device-space path to coverage, clipped to the `w × h` canvas. `None` if nothing is covered, and when the
/// budget runs out.
pub fn fill_coverage_in(path: &Path, rule: FillRule, w: usize, h: usize, aa: bool, m: &Meter) -> Option<Coverage> {
    fill_polys_in(&path.flatten_in(FLATTEN_TOL, m)?, rule, w, h, aa, false, m)
}

#[cfg(test)]
pub fn fill_polys(polys: &[(Vec<(f64, f64)>, bool)], rule: FillRule, w: usize, h: usize, aa: bool) -> Option<Coverage> {
    fill_polys_in(polys, rule, w, h, aa, false, &Meter::owned(crate::Budget::for_host()))
}

/// Polygons to coverage. `skia_aaa`: font_core's Skia-analytic-AA mode (edge y snapped to quarter pixels), which is how
/// Chromium rasterizes glyph masks.
///
/// Within a budget. An edge costs the rows and columns of the region it crosses, so a zigzag of a few
/// letters a stroke is paid for before it is walked; a region that cannot be paid for whole is not drawn at all (half the
/// edges of an outline cover the wrong pixels).
pub fn fill_polys_in(polys: &[(Vec<(f64, f64)>, bool)], rule: FillRule, w: usize, h: usize, aa: bool, skia_aaa: bool, m: &Meter) -> Option<Coverage> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut points = 0usize;
    for (pts, _) in polys {
        points += pts.len();
        for p in pts {
            if !(p.0.is_finite() && p.1.is_finite()) {
                return None;
            }
            x0 = x0.min(p.0);
            y0 = y0.min(p.1);
            x1 = x1.max(p.0);
            y1 = y1.max(p.1);
        }
    }
    if x0 > x1 || !m.spend_n(points, 2) {
        return None;
    }
    // Left of the canvas still matters for winding (edges clamp onto column 0), so x starts at 0 at least.
    let bx0 = floor(x0).max(0.0) as i64;
    let by0 = floor(y0).max(0.0) as i64;
    let bx1 = (ceil(x1) as i64).saturating_add(1).min(w as i64);
    let by1 = (ceil(y1) as i64).saturating_add(1).min(h as i64);
    if bx1 <= bx0 || by1 <= by0 || bx0 >= w as i64 || by0 >= h as i64 {
        return None;
    }
    let (cw, ch) = ((bx1 - bx0) as usize, (by1 - by0) as usize);
    let area_px = cw.checked_mul(ch)?;
    if !m.spend_n(area_px, cost::COVER) {
        return None;
    }
    // The outline lives beside the coverage made of it.
    let own = polys.iter().map(|p| 32 + p.0.capacity().saturating_mul(16)).sum::<usize>().saturating_add(area_px);
    if !m.room(own) {
        return None;
    }
    let mut data = m.got(zeroed(area_px))?;
    // font_core's rasterizer takes two buffers of f32, one of them two columns wider, and takes them infallibly, so the
    // heap is asked first. Where the whole region does not fit, it is made in bands of rows.
    let line = (cw + 2).checked_mul(8)?;
    // A band is no more than font_core's rasterizer takes, 2^26 pixels (exec-fontsize, SR10610).
    let fits = (m.spare().saturating_sub(own) / line).min(ch).min((1 << 26) / cw);
    if fits == 0 || fits.saturating_mul(16) < ch {
        m.room(usize::MAX);
        return None;
    }
    m.room(own + fits * line);
    m.got(Vec::<u8>::new().try_reserve_exact(fits * line).ok())?;
    let mut any = false;
    let mut row = 0;
    while row < ch {
        let bh = fits.min(ch - row);
        let mut r = canvas_for(cw, bh, m)?;
        r.snap_26_6 = false;
        if skia_aaa {
            r.mode = font_core::RenderMode::SkiaAaa;
        }
        let (ox, oy) = (bx0 as f64, (by0 + row as i64) as f64);
        let (fw, fh) = (cw as f64, bh as f64);
        for (pts, _) in polys {
            if pts.len() < 2 {
                continue;
            }
            for k in 0..pts.len() {
                let a = pts[k];
                let b = pts[(k + 1) % pts.len()];
                let rows = (a.1.max(b.1) - oy).clamp(0.0, fh) - (a.1.min(b.1) - oy).clamp(0.0, fh);
                let mut c = cost::EDGE;
                if rows > 0.0 {
                    let cols = (a.0.max(b.0) - ox).clamp(0.0, fw) - (a.0.min(b.0) - ox).clamp(0.0, fw);
                    c += (rows as u64 + 1) * cost::EDGE_ROW + cols as u64 * cost::EDGE_COL;
                }
                if !m.spend(c) {
                    return None;
                }
                r.line(((a.0 - ox) as f32, (a.1 - oy) as f32), ((b.0 - ox) as f32, (b.1 - oy) as f32));
            }
        }
        let area = r.signed_area();
        // A rasterizer whose own budget ran out has nothing to give: said, not taken for an empty shape.
        if area.len() < cw * bh {
            m.note(crate::budget::Stop::Work);
            return None;
        }
        for (d, &a) in data[row * cw..(row + bh) * cw].iter_mut().zip(area.iter()) {
            let mut v = a.abs();
            if rule == FillRule::EvenOdd {
                v %= 2.0;
                if v > 1.0 {
                    v = 2.0 - v;
                }
            } else if v > 1.0 {
                v = 1.0;
            }
            let b = if aa { (v * 255.0 + 0.5) as u8 } else if v >= 0.5 { 255 } else { 0 };
            if b != 0 {
                any = true;
            }
            *d = b;
        }
        row += bh;
    }
    if !any {
        return None;
    }
    Some(Coverage { x: bx0 as usize, y: by0 as usize, w: cw, h: ch, data })
}

/// GLYPHSTEPS: a rasterizer that counts for itself is always told what `m` has left, never left to its small default. Its unit is
/// a twenty-fourth of ours at most, and a pixel of its canvas costs it a few.
fn canvas_for(w: usize, h: usize, m: &Meter) -> Option<Rasterizer> {
    let steps = m.left().saturating_mul(24).saturating_add((w as u64).saturating_mul(h as u64).saturating_mul(24));
    let r = Rasterizer::with_budget(w, h, steps).ok();
    if r.is_none() {
        m.note(crate::budget::Stop::Memory);
    }
    r
}

/// For a font_core whose rasterizer counts nothing. The day it has a `with_budget` of its own (exec-fontsize) that one is the
/// one called above, and this trait can go.
#[allow(dead_code)]
trait Counted: Sized {
    fn with_budget(w: usize, h: usize, steps: u64) -> Result<Self, ()>;
}

impl Counted for Rasterizer {
    fn with_budget(w: usize, h: usize, _: u64) -> Result<Self, ()> {
        Ok(Rasterizer::new(w, h))
    }
}

/// [`paint_coverage`] within a budget: row by row, so what was paid for is painted.
pub fn paint_coverage_in(canvas: &mut Pixmap, cov: &Coverage, sh: &Shader, opacity: f32, m: &Meter) {
    let each = match sh {
        Shader::Solid(_) => cost::SOLID,
        Shader::Linear { .. } | Shader::Radial { .. } => cost::GRADIENT,
        Shader::Image { .. } => cost::IMAGE,
    };
    // Rows enough to pay for at once: a budget that runs out inside a run paints up to there.
    let run = (4096 / cov.w.max(1)).max(1);
    let mut y = 0;
    while y < cov.h {
        let n = run.min(cov.h - y);
        if !m.spend_n(n * cov.w, each) {
            return;
        }
        paint_rows(canvas, cov, sh, opacity, y, y + n);
        y += n;
    }
}

/// Fill a coverage region with a shader: source-over each covered pixel, scaled by its coverage and `opacity`. One paint
/// loop, two users (svg_core's `Renderer::paint_coverage` delegates here; pdf_core's renderer calls it, PDF2 SR313).
pub fn paint_coverage(canvas: &mut Pixmap, cov: &Coverage, sh: &Shader, opacity: f32) {
    paint_rows(canvas, cov, sh, opacity, 0, cov.h)
}

fn paint_rows(canvas: &mut Pixmap, cov: &Coverage, sh: &Shader, opacity: f32, y0: usize, y1: usize) {
    if opacity <= 0.0 {
        return;
    }
    if let Shader::Solid(c) = sh {
        for yy in y0..y1 {
            for xx in 0..cov.w {
                let v = cov.data[yy * cov.w + xx];
                if v != 0 {
                    canvas.blend(cov.x + xx, cov.y + yy, *c, v as f32 / 255.0 * opacity);
                }
            }
        }
        return;
    }
    for yy in y0..y1 {
        for xx in 0..cov.w {
            let v = cov.data[yy * cov.w + xx];
            if v != 0 {
                let (px, py) = (cov.x + xx, cov.y + yy);
                let c = sh.at(px as f64 + 0.5, py as f64 + 0.5);
                canvas.blend(px, py, c, v as f32 / 255.0 * opacity);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64, cw: bool) -> Path {
        let mut p = Path::new();
        p.move_to(x, y);
        if cw {
            p.line_to(x + w, y);
            p.line_to(x + w, y + h);
            p.line_to(x, y + h);
        } else {
            p.line_to(x, y + h);
            p.line_to(x + w, y + h);
            p.line_to(x + w, y);
        }
        p.close();
        p
    }

    #[test]
    fn rules_and_clipping() {
        let mut p = rect(-5.0, 0.0, 8.0, 2.0, true);
        p.extend(&rect(1.0, 0.0, 1.0, 2.0, true));
        let nz = fill_coverage(&p, FillRule::NonZero, 4, 2, true).unwrap();
        assert_eq!((nz.x, nz.w), (0, 4));
        assert_eq!(&nz.data[0..4], &[255, 255, 255, 0]);
        let eo = fill_coverage(&p, FillRule::EvenOdd, 4, 2, true).unwrap();
        assert_eq!(&eo.data[0..4], &[255, 0, 255, 0]);
        // Half-pixel edge → 128.
        let h = fill_coverage(&rect(0.5, 0.0, 1.0, 1.0, false), FillRule::NonZero, 3, 1, true).unwrap();
        assert_eq!(h.data, vec![128, 128, 0]);
        assert!(fill_coverage(&rect(10.0, 10.0, 1.0, 1.0, true), FillRule::NonZero, 4, 4, true).is_none());
    }

    #[test]
    fn blending() {
        let mut pm = Pixmap::new(1, 1);
        pm.blend(0, 0, [0.5, 0.0, 0.0, 0.5], 1.0);
        assert_eq!(pm.data, vec![128, 0, 0, 128]);
        pm.blend(0, 0, [0.0, 0.0, 1.0, 1.0], 0.5);
        assert_eq!(pm.data, vec![64, 0, 128, 192]);
        assert_eq!(pm.to_straight(), vec![85, 0, 170, 192]);
        assert_eq!(div255(255 * 255), 255);
        assert_eq!(div255(128 * 255), 128);
    }
}
