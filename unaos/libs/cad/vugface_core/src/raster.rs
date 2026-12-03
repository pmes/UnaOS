// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The software rasteriser (VUGFACE1, LEDGER SR470; moved into the face core by VUGFACECORE, SR1326): the honest first
//! face, measured — quartzite's gpu_view forwards no input to a vessel and euclase has no depth / lit-mesh pipeline yet (VUG-FACE-GPU owed). One pass over the model's
//! f32 buffers: back-face cull, edge-function fill with a perspective-correct 1/z buffer, flat shading (one
//! camera-relative key light, a hemisphere ambient, silhouette darkening), the picked triangle in the accent; then the
//! ground grid (10 mm lines, 1 mm sub-lines, footprint-weighted and faded with distance, depth-tested against the
//! model); then the axis triad. Every colour is palette_core's (the dark rows).

use crate::math::Vec3;
use crate::model::Model;
use alloc::vec::Vec;

/// The viewport background: `surface.content`, dark.
pub const BACKGROUND: u32 = palette_core::SURFACE_CONTENT.1;
/// The model's albedo: `text.secondary`, dark (a neutral light grey that reads on the background).
pub const ALBEDO: u32 = palette_core::TEXT_SECONDARY.1;
/// The picked triangle: the default accent (crispy).
pub const ACCENT: u32 = palette_core::ACCENTS[0];
/// Grid ink: `line.strong` for the 10 mm lines, `line.subtle` for the 1 mm sub-lines (dark rows).
pub const GRID_MAJOR: u32 = palette_core::LINE_STRONG.1;
pub const GRID_MINOR: u32 = palette_core::LINE_SUBTLE.1;
/// The triad: X clay, Y moss, Z crispy.
pub const AXIS: [u32; 3] = [palette_core::ACCENTS[4], palette_core::ACCENTS[2], palette_core::ACCENTS[0]];

pub const MAJOR_MM: f32 = 10.0;
pub const MINOR_MM: f32 = 1.0;

/// A rendered frame: straight RGBA (top row first) plus the 1/z buffer and the triangle id under each pixel.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// 1 / view depth of the nearest triangle (0 = empty).
    pub inv_z: Vec<f32>,
    /// The triangle drawn at each pixel (`u32::MAX` = none).
    pub id: Vec<u32>,
}

impl Frame {
    /// The RGBA of pixel (x, y).
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }
}

/// An opaque RGBA from a palette `0x00RRGGBB`.
pub fn rgba(c: u32) -> [u8; 4] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]
}

pub fn v3(p: &[f32], i: u32) -> Vec3 {
    let k = i as usize * 3;
    Vec3::new(p[k], p[k + 1], p[k + 2])
}

/// The triangle's corners, or `None` for an index out of range.
pub fn corners(model: &Model, tri: u32) -> Option<[Vec3; 3]> {
    let idx = model.indices();
    let p = model.positions();
    let k = tri as usize * 3;
    let t = idx.get(k..k + 3)?;
    if t.iter().any(|&i| (i as usize + 1) * 3 > p.len()) {
        return None;
    }
    Some([v3(p, t[0]), v3(p, t[1]), v3(p, t[2])])
}
/// One projected corner: surface x, y and 1 / view depth.
#[derive(Clone, Copy)]
pub struct Sv {
    pub x: f32,
    pub y: f32,
    pub iz: f32,
}
pub fn edge(a: Sv, b: Sv, x: f32, y: f32) -> f32 {
    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
}

pub fn raster_tri(fr: &mut Frame, v: [Sv; 3], col: [u8; 4], id: u32) {
    let [a, mut b, mut c] = v;
    let mut area = edge(a, b, c.x, c.y);
    if area < 0.0 {
        core::mem::swap(&mut b, &mut c);
        area = -area;
    }
    if area <= f32::EPSILON {
        return;
    }
    let (w, h) = (fr.width as i32, fr.height as i32);
    let x0 = (libm::floorf(a.x.min(b.x).min(c.x)) as i32).max(0);
    let x1 = (libm::ceilf(a.x.max(b.x).max(c.x)) as i32).min(w - 1);
    let y0 = (libm::floorf(a.y.min(b.y).min(c.y)) as i32).max(0);
    let y1 = (libm::ceilf(a.y.max(b.y).max(c.y)) as i32).min(h - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }
    let inv_area = 1.0 / area;
    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        let row = y as usize * fr.width as usize;
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let w0 = edge(b, c, px, py);
            let w1 = edge(c, a, px, py);
            let w2 = edge(a, b, px, py);
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let iz = (w0 * a.iz + w1 * b.iz + w2 * c.iz) * inv_area;
            let i = row + x as usize;
            if iz > fr.inv_z[i] {
                fr.inv_z[i] = iz;
                fr.id[i] = id;
                fr.rgba[i * 4..i * 4 + 4].copy_from_slice(&col);
            }
        }
    }
}

/// The coverage of a line family of spacing `s` at coordinate `c` for a pixel footprint `fw` (world units).
pub fn line_cover(c: f32, s: f32, fw: f32) -> f32 {
    let q = c / s;
    let d = (q - libm::roundf(q)).abs() * s;
    (1.0 - d / (fw * 0.75).max(1e-6)).clamp(0.0, 1.0)
}

pub fn blend(px: &mut [u8], ink: [u8; 4], a: f32) {
    for k in 0..3 {
        px[k] = libm::roundf(px[k] as f32 + (ink[k] as f32 - px[k] as f32) * a) as u8;
    }
}

/// A 1-pixel line (DDA), clipped to the frame (public for the sketch overlay, VUGFACE2 SR485).
pub fn line(fr: &mut Frame, a: (f32, f32), b: (f32, f32), col: [u8; 4]) {
    let steps = libm::ceilf((b.0 - a.0).abs().max((b.1 - a.1).abs())).max(1.0) as i32;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let (x, y) = ((a.0 + (b.0 - a.0) * t) as i32, (a.1 + (b.1 - a.1) * t) as i32);
        if x >= 0 && y >= 0 && (x as u32) < fr.width && (y as u32) < fr.height {
            let i = (y as u32 * fr.width + x as u32) as usize * 4;
            fr.rgba[i..i + 4].copy_from_slice(&col);
        }
    }
}

// ---- VUGFACE2 (SR485): the sketch overlay's primitives: the profile tint and the glyph font ----

/// Tint the region the closed `rings` bound (even-odd over all of them, so a hole stays clear): `col` blended at
/// `alpha` into every pixel whose centre is inside, clipped to the frame.
pub fn tint(fr: &mut Frame, rings: &[Vec<(f32, f32)>], col: [u8; 4], alpha: f32) {
    let (w, h) = (fr.width as i32, fr.height as i32);
    let mut ys = rings.iter().flatten().map(|p| p.1);
    let Some(first) = ys.next() else { return };
    let (lo, hi) = ys.fold((first, first), |(a, b), y| (a.min(y), b.max(y)));
    if !(lo.is_finite() && hi.is_finite()) {
        return;
    }
    let y0 = (libm::floorf(lo) as i32).max(0);
    let y1 = (libm::ceilf(hi) as i32).min(h - 1);
    let mut xs: Vec<f32> = Vec::new();
    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        xs.clear();
        for r in rings {
            let n = r.len();
            for i in 0..n {
                let (a, b) = (r[i], r[(i + 1) % n]);
                if (a.1 <= py) != (b.1 <= py) {
                    xs.push(a.0 + (py - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
        for pair in xs.chunks(2) {
            if pair.len() < 2 {
                break;
            }
            let xa = (libm::ceilf(pair[0] - 0.5) as i32).max(0);
            let xb = (libm::floorf(pair[1] - 0.5) as i32).min(w - 1);
            for x in xa..=xb {
                let i = (y * w + x) as usize * 4;
                blend(&mut fr.rgba[i..i + 4], col, alpha);
            }
        }
    }
}

/// A 3x5 bitmap per character (bit 4 the left column): digits, the constraint marks and the dof label's letters.
const FONT: &[(char, [u8; 5])] = &[
    ('0', [7, 5, 5, 5, 7]),
    ('1', [2, 6, 2, 2, 7]),
    ('2', [7, 1, 7, 4, 7]),
    ('3', [7, 1, 7, 1, 7]),
    ('4', [5, 5, 7, 1, 1]),
    ('5', [7, 4, 7, 1, 7]),
    ('6', [7, 4, 7, 5, 7]),
    ('7', [7, 1, 1, 1, 1]),
    ('8', [7, 5, 7, 5, 7]),
    ('9', [7, 5, 7, 1, 7]),
    ('H', [5, 5, 7, 5, 5]),
    ('V', [5, 5, 5, 5, 2]),
    ('=', [0, 7, 0, 7, 0]),
    ('⟂', [2, 2, 2, 2, 7]),
    ('T', [7, 2, 2, 2, 2]),
    ('M', [5, 7, 7, 5, 5]),
    ('o', [0, 2, 5, 2, 0]),
    ('d', [1, 1, 7, 5, 7]),
    ('f', [3, 2, 7, 2, 2]),
    ('!', [2, 2, 2, 0, 2]),
    // VUGFACEDIMENSION (SR494): a dimension's value (the point, the sign, the degree, R / D) and the refusal words.
    ('.', [0, 0, 0, 0, 2]),
    ('-', [0, 0, 7, 0, 0]),
    ('°', [2, 5, 2, 0, 0]),
    ('A', [2, 5, 7, 5, 5]),
    ('C', [7, 4, 4, 4, 7]),
    ('D', [6, 5, 5, 5, 6]),
    ('E', [7, 4, 6, 4, 7]),
    ('F', [7, 4, 6, 4, 4]),
    ('G', [7, 4, 5, 5, 7]),
    ('I', [7, 2, 2, 2, 7]),
    ('L', [4, 4, 4, 4, 7]),
    ('N', [6, 5, 5, 5, 5]),
    ('O', [2, 5, 5, 5, 2]),
    ('R', [6, 5, 6, 5, 5]),
    ('U', [5, 5, 5, 5, 7]),
    // VUGFACEPHOTO (SR506): the rest of the capitals and the statement / refusal punctuation (a proposal's text and
    // a refusal's name are drawn upper-cased).
    // VUGFACETREE (SR513): the tree panel's statements are drawn upper-cased — the rest of the capitals and the
    // statement punctuation (VUGFACEPHOTO adds the same sixteen B..',' with the same bitmaps: the fold keeps ONE copy)
    // and the list brackets, the edit's mark and the plus (this arc's).
    ('B', [6, 5, 6, 5, 6]),
    ('J', [1, 1, 1, 5, 7]),
    ('K', [5, 5, 6, 5, 5]),
    ('P', [6, 5, 6, 4, 4]),
    ('Q', [2, 5, 5, 6, 3]),
    ('S', [3, 4, 2, 1, 6]),
    ('W', [5, 5, 7, 7, 5]),
    ('X', [5, 5, 2, 5, 5]),
    ('Y', [5, 5, 2, 2, 2]),
    ('Z', [7, 1, 2, 4, 7]),
    (':', [0, 2, 0, 2, 0]),
    ('_', [0, 0, 0, 0, 7]),
    ('/', [1, 1, 2, 4, 4]),
    ('(', [1, 2, 2, 2, 1]),
    (')', [4, 2, 2, 2, 4]),
    (',', [0, 0, 0, 2, 4]),
    ('[', [3, 2, 2, 2, 3]),
    (']', [6, 2, 2, 2, 6]),
    ('>', [4, 2, 1, 2, 4]),
    ('+', [0, 2, 7, 2, 0]),
    ('?', [6, 1, 2, 0, 2]), // VUGFACEHELPOVERLAY (SR650): the help's own key
];

/// One character of the bitmap font at (x, y) (its top-left), each bit a 2x2 block; an unknown character (and the
/// space) draws nothing. Returns the advance (8 px).
pub fn glyph(fr: &mut Frame, ch: char, x: f32, y: f32, col: [u8; 4]) -> f32 {
    if let Some((_, rows)) = FONT.iter().find(|(c, _)| *c == ch) {
        let (x0, y0) = (libm::roundf(x) as i32, libm::roundf(y) as i32);
        for (r, bits) in rows.iter().enumerate() {
            for c in 0..3 {
                if bits & (4 >> c) == 0 {
                    continue;
                }
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (px, py) = (x0 + c * 2 + dx, y0 + r as i32 * 2 + dy);
                    if px >= 0 && py >= 0 && (px as u32) < fr.width && (py as u32) < fr.height {
                        let i = (py as u32 * fr.width + px as u32) as usize * 4;
                        fr.rgba[i..i + 4].copy_from_slice(&col);
                    }
                }
            }
        }
    }
    8.0
}

/// A string of the bitmap font from (x, y).
pub fn text(fr: &mut Frame, s: &str, x: f32, y: f32, col: [u8; 4]) {
    let mut at = x;
    for ch in s.chars() {
        at += glyph(fr, ch, at, y, col);
    }
}
