//! Box decoration painting with rounded corners and border styles
//! (css-backgrounds-3 §4 border-style, §5 border-radius).
//!
//! KERNELRADIUSTWIN (LEDGER SR9679): lifted from handlers/aether/src/render/boxpaint.rs (which re-exports it) so
//! the host renderer and APPS/AETHER.ELF paint ONE shape, circular and elliptical (SR1195 / SR1200). no_std
//! spellings only: `fmath::sqrt` and `FloatExt` compute std's values, `rem_euclid` is std's definition.
//!
//! The box is a rounded rectangle (per-corner circular radii, reduced
//! proportionally when adjacent radii overflow a side, §5.5). Coverage is
//! the signed distance to that shape, so corners are anti-aliased. The
//! background fills the border box (`background-clip: border-box`); the
//! border is the outer shape minus the padding-edge shape, whose radii
//! are the outer radii less the adjoining border widths (§5.2). Each
//! border pixel belongs to the side whose width-normalised distance is
//! smallest (the corner joins split on the diagonal through the widths).
//! dashed: dashes of 2w with gaps of w; dotted: w-square dots every 2w;
//! double: two strokes of w/3 with a w/3 gap — Chromium's pattern sizes.

use crate::prelude::*;

/// One side: (width px, colour, style code 0 solid / 1 dashed / 2 dotted / 3 double, alpha 0..1). An alpha-0 side keeps
/// its geometry (it owns its diagonal half of each corner) and paints nothing (AETHERBOXPAINTSIDEALPHA, SR1151).
pub type Side = Option<(f32, (u8, u8, u8), u8, f32)>;

/// Signed distance from (px, py) to a rounded rect (negative inside).
pub fn sdf(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: [f32; 4]) -> f32 {
    let cx = (x0 + x1) / 2.0;
    let cy = (y0 + y1) / 2.0;
    let hw = (x1 - x0) / 2.0;
    let hh = (y1 - y0) / 2.0;
    // Corner radius for this quadrant: [tl, tr, br, bl].
    let rad = match (px >= cx, py >= cy) {
        (false, false) => r[0],
        (true, false) => r[1],
        (true, true) => r[2],
        (false, true) => r[3],
    }
    .min(hw.max(0.0))
    .min(hh.max(0.0));
    let qx = (px - cx).abs() - (hw - rad);
    let qy = (py - cy).abs() - (hh - rad);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    crate::fmath::sqrt(ox * ox + oy * oy) + qx.max(qy).min(0.0) - rad
}

pub fn coverage(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

/// Resolves percentage radii (negative fractions) against the box and
/// scales all radii down when adjacent ones overflow a side (§5.5).
pub fn used_radii(r: [f32; 4], w: f32, h: f32) -> [f32; 4] {
    let mut r = r.map(|v| if v < 0.0 { -v * w.min(h) } else { v });
    let mut f = 1.0f32;
    for (a, b, len) in [(r[0], r[1], w), (r[1], r[2], h), (r[2], r[3], w), (r[3], r[0], h)] {
        if a + b > len && a + b > 0.0 {
            f = f.min(len / (a + b));
        }
    }
    if f < 1.0 {
        for v in r.iter_mut() {
            *v *= f;
        }
    }
    r
}

/// True when this side's style paints the pixel at `along` (distance along
/// the side from its start corner) and `across` (distance into the border
/// from the outer edge). `len` is the side's outer length: dashes and dots
/// are spread so the side starts AND ends on a mark (the corners join
/// solid), the gap stretched to fit — Chromium's distribution.
pub fn style_on(style: u8, w: f32, along: f32, across: f32, len: f32) -> bool {
    let fit = |mark: f32, gap: f32| -> bool {
        let n = ((len + gap) / (mark + gap)).round().max(1.0);
        let period = (len + gap) / n;
        rem_euclid(along, period) < period - gap
    };
    match style {
        1 => fit(2.0 * w, w),
        2 => {
            // Blink's dotted side, measured on EYES (14-boxes, 3px): the corner
            // squares are solid and each extends one pixel into the side; the
            // side between them runs gap, dot, gap, dot... (each w), a dot that
            // would not fit before the far corner is dropped (its room joins
            // the last gap).
            let a = along.floor();
            if a < w + 1.0 || a >= len - w - 1.0 {
                return true;
            }
            let k = a - (w + 1.0);
            let kk = rem_euclid(k, 2.0 * w);
            kk >= w && (k - (kk - w)) + w <= len - 2.0 * w - 2.0
        }
        3 => {
            let t = (w / 3.0).max(1.0);
            across < t || across >= w - t
        }
        _ => true,
    }
}

/// Paints background and border of one box. Coordinates are screen floats
/// (the box may extend off-screen). `blend(x, y, colour, alpha)` writes a
/// pixel; it applies the damage and clip tests.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
    radii: impl Into<Radii>,
    sides: [Side; 4],
    background: Option<(u8, u8, u8)>,
    screen_w: u32,
    screen_h: u32,
    blend: &mut dyn FnMut(u32, u32, (u8, u8, u8), f32),
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let (x1, y1) = (x0 + w, y0 + h);
    let Radii(r, rv) = used_radii_xy(radii.into(), w, h);
    let bw = |i: usize| sides[i].map(|s| s.0).unwrap_or(0.0);
    let (bt, br, bb, bl) = (bw(0), bw(1), bw(2), bw(3));
    let (ix0, iy0, ix1, iy1) = (x0 + bl, y0 + bt, x1 - br, y1 - bb);
    let ir = [
        (r[0] - bl.max(bt)).max(0.0),
        (r[1] - br.max(bt)).max(0.0),
        (r[2] - br.max(bb)).max(0.0),
        (r[3] - bl.max(bb)).max(0.0),
    ];
    let has_inner = ix1 > ix0 && iy1 > iy0; let (ir, irv) = inner_xy(r, rv, ir, [bt, br, bb, bl]);
    let sx0 = x0.floor().max(0.0) as u32;
    let sy0 = y0.floor().max(0.0) as u32;
    let sx1 = (x1.ceil().max(0.0) as u32).min(screen_w);
    let sy1 = (y1.ceil().max(0.0) as u32).min(screen_h);
    for py in sy0..sy1 {
        for px in sx0..sx1 {
            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
            let outer = coverage(sdf_xy(fx, fy, x0, y0, x1, y1, r, rv));
            if outer <= 0.0 {
                continue;
            }
            let inner = if has_inner { coverage(sdf_xy(fx, fy, ix0, iy0, ix1, iy1, ir, irv)) } else { 0.0 };
            if let Some(bg) = background {
                blend(px, py, bg, outer);
            }
            let ring = (outer - inner).max(0.0);
            if ring <= 0.0 {
                continue;
            }
            // Which side owns this pixel: smallest width-normalised distance.
            let d = [(fy - y0, bt), (x1 - fx, br), (y1 - fy, bb), (fx - x0, bl)];
            let mut best = None;
            let mut best_v = f32::MAX;
            for (i, &(dist, bw)) in d.iter().enumerate() {
                if bw <= 0.0 {
                    continue;
                }
                let v = dist / bw;
                if v < best_v {
                    best_v = v;
                    best = Some(i);
                }
            }
            let Some(i) = best else { continue };
            let Some((sw, color, style, sa)) = sides[i] else { continue };
            let (along, across, len) = match i {
                0 => (px as f32 - x0, fy - y0, w),
                1 => (py as f32 - y0, x1 - fx, h),
                2 => (px as f32 - x0, y1 - fy, w),
                _ => (py as f32 - y0, fx - x0, h),
            };
            if sa > 0.0 && style_on(style, sw.max(1.0), along, across, len) {
                blend(px, py, color, ring * sa);
            }
        }
    }
}

// ---- AETHERBORDERRADIUSELLIPTICALPAINT (LEDGER SR1195): elliptical corners ----
/// A box's corner radii [tl, tr, br, bl]: horizontal, and the vertical ones when any corner is elliptical or a percentage
/// (css-backgrounds-3 §5.1). `None` is the circular px road, painted exactly as before.
#[derive(Clone, Copy)]
pub struct Radii(pub [f32; 4], pub Option<[f32; 4]>);

impl From<[f32; 4]> for Radii {
    fn from(r: [f32; 4]) -> Self {
        Radii(r, None)
    }
}

impl From<([f32; 4], Option<[f32; 4]>)> for Radii {
    fn from((r, v): ([f32; 4], Option<[f32; 4]>)) -> Self {
        Radii(r, v)
    }
}

/// `used_radii` per axis: a horizontal % is of the width, a vertical % of the height, and the §5.5 factor
/// f = min(Li / Si) over the four sides scales both arrays. Without vertical radii it is `used_radii` itself.
pub fn used_radii_xy(r: Radii, w: f32, h: f32) -> Radii {
    let Radii(r, Some(v)) = r else { return Radii(used_radii(r.0, w, h), None) };
    let x = r.map(|a| if a < 0.0 { -a * w } else { a });
    let y = v.map(|a| if a < 0.0 { -a * h } else { a });
    let f = [(x[0] + x[1], w), (y[1] + y[2], h), (x[2] + x[3], w), (y[3] + y[0], h)]
        .iter()
        .fold(1.0f32, |f, &(s, l)| if s > l && s > 0.0 { f.min(l / s) } else { f });
    if f < 1.0 { Radii(x.map(|a| a * f), Some(y.map(|a| a * f))) } else { Radii(x, Some(y)) }
}

/// The padding-edge radii (§5.2): circular boxes keep `paint`'s `ir`; elliptical ones shrink each axis by its own
/// adjoining border width ([top, right, bottom, left]).
pub fn inner_xy(r: [f32; 4], rv: Option<[f32; 4]>, ir: [f32; 4], b: [f32; 4]) -> ([f32; 4], Option<[f32; 4]>) {
    let Some(v) = rv else { return (ir, None) };
    let (bt, br, bb, bl) = (b[0], b[1], b[2], b[3]);
    let x = [r[0] - bl, r[1] - br, r[2] - br, r[3] - bl].map(|a| a.max(0.0));
    let y = [v[0] - bt, v[1] - bt, v[2] - bb, v[3] - bb].map(|a| a.max(0.0));
    (x, Some(y))
}

/// `sdf` with elliptical corners: a circular quadrant (no vertical radii, or rx == ry) is `sdf` itself; an elliptical
/// one takes the first-order ellipse distance (g - 1) * g / |grad g|, g = |(qx / rx, qy / ry)|, inside its corner box
/// (exact on the curve, so the anti-aliased band matches the circle's) and the rectangle's distance elsewhere.
#[allow(clippy::too_many_arguments)]
pub fn sdf_xy(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: [f32; 4], rv: Option<[f32; 4]>) -> f32 {
    let Some(v) = rv else { return sdf(px, py, x0, y0, x1, y1, r) };
    let (cx, cy, hw, hh) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0);
    let q = match (px >= cx, py >= cy) {
        (false, false) => 0,
        (true, false) => 1,
        (true, true) => 2,
        (false, true) => 3,
    };
    if r[q] == v[q] {
        return sdf(px, py, x0, y0, x1, y1, r);
    }
    let (dx, dy) = ((px - cx).abs(), (py - cy).abs());
    let rect = (dx - hw).max(dy - hh);
    let (rx, ry) = (r[q].min(hw.max(0.0)), v[q].min(hh.max(0.0)));
    let (qx, qy) = (dx - (hw - rx), dy - (hh - ry));
    if rx <= 0.0 || ry <= 0.0 || qx <= 0.0 || qy <= 0.0 {
        return rect;
    }
    let (u, w) = (qx / rx, qy / ry);
    let g = crate::fmath::sqrt(u * u + w * w);
    let grad = crate::fmath::sqrt((u / rx) * (u / rx) + (w / ry) * (w / ry));
    (g - 1.0) * g / grad
}

/// std's `f32::rem_euclid`, written as std writes it.
#[inline]
fn rem_euclid(a: f32, b: f32) -> f32 {
    let r = a % b;
    if r < 0.0 { r + b.abs() } else { r }
}
