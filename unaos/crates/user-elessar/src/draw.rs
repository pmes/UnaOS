// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// Shapes on a straight-alpha surface. Every shape is one distance function: how far a pixel's centre is from the edge, in
// device px, negative inside. The edge pixel's coverage is what of it is inside, so every curve is smooth.

use font_core::fmath::sqrt;

pub struct Surf<'a> {
    pub px: &'a mut [u32],
    pub w: usize,
    /// Device px per logical px.
    pub k: f32,
}

/// A rect in logical px.
#[derive(Clone, Copy)]
pub struct R(pub f32, pub f32, pub f32, pub f32);

pub const fn argb(rgb: u32, a: u32) -> u32 {
    rgb & 0xFF_FFFF | a << 24
}

/// Straight-alpha `s` at coverage `c` (0..=255) over straight-alpha `d`.
#[inline]
pub fn over(s: u32, c: u32, d: u32) -> u32 {
    let a = (s >> 24) * c / 255;
    match (a, d >> 24) {
        (0, _) => d,
        (255, _) => s | 0xFF << 24,
        (_, da) => {
            let under = da * (255 - a) / 255;
            let oa = a + under;
            let ch = |k: u32| ((s >> k & 0xFF) * a + (d >> k & 0xFF) * under + oa / 2) / oa << k;
            ch(16) | ch(8) | ch(0) | oa << 24
        }
    }
}

/// A rounded rect's distance function (device px).
fn rrect(r: R, rad: f32, k: f32) -> impl Fn(f32, f32) -> f32 {
    let (hw, hh) = (r.2 * k / 2.0, r.3 * k / 2.0);
    let (cx, cy, rad) = (r.0 * k + hw, r.1 * k + hh, (rad * k).min(hw).min(hh));
    move |x, y| {
        let (qx, qy) = ((x - cx).abs() - hw + rad, (y - cy).abs() - hh + rad);
        if qx > 0.0 && qy > 0.0 { sqrt(qx * qx + qy * qy) - rad } else { qx.max(qy) - rad }
    }
}

impl Surf<'_> {
    /// Ink where `cov(distance)` says, over the box `r` grown by `grow` logical px.
    fn put(&mut self, r: R, grow: f32, ink: u32, dist: impl Fn(f32, f32) -> f32, cov: impl Fn(f32) -> f32) {
        let k = self.k;
        let h = self.px.len() / self.w.max(1);
        let lo = |v: f32| ((v - grow) * k - 1.0).max(0.0) as usize;
        let hi = |v: f32, m: usize| (((v + grow) * k + 2.0).max(0.0) as usize).min(m);
        for y in lo(r.1)..hi(r.1 + r.3, h) {
            for x in lo(r.0)..hi(r.0 + r.2, self.w) {
                let c = (cov(dist(x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                if c != 0 {
                    let d = &mut self.px[y * self.w + x];
                    *d = over(ink, c, *d);
                }
            }
        }
    }

    pub fn fill(&mut self, r: R, rad: f32, ink: u32) {
        self.put(r, 0.0, ink, rrect(r, rad, self.k), |d| 0.5 - d);
    }

    /// A line one device pixel wide just inside the edge.
    pub fn edge(&mut self, r: R, rad: f32, ink: u32) {
        self.put(r, 0.0, ink, rrect(r, rad, self.k), |d| (0.5 - d).min(d + 1.5));
    }

    /// A soft shadow: `ink`'s alpha is its deepest; it fades over `blur` logical px each side of the edge.
    pub fn shadow(&mut self, r: R, rad: f32, blur: f32, ink: u32) {
        let b = blur * self.k;
        self.put(r, blur, ink, rrect(r, rad, self.k), |d| {
            let t = ((d + b) / (2.0 * b)).clamp(0.0, 1.0);
            1.0 - t * t * (3.0 - 2.0 * t)
        });
    }

    /// A round-ended stroke from `a` to `b`, `wide` logical px.
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), wide: f32, ink: u32) {
        let k = self.k;
        let (ax, ay, vx, vy) = (a.0 * k, a.1 * k, (b.0 - a.0) * k, (b.1 - a.1) * k);
        let l2 = (vx * vx + vy * vy).max(0.001);
        let r = R(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
        let hw = wide * k / 2.0;
        self.put(r, wide, ink, |x, y| {
            let t = (((x - ax) * vx + (y - ay) * vy) / l2).clamp(0.0, 1.0);
            let (dx, dy) = (x - ax - t * vx, y - ay - t * vy);
            sqrt(dx * dx + dy * dy) - hw
        }, |d| 0.5 - d);
    }

    /// Any shape: `f` is its distance function in LOGICAL px.
    pub fn shape(&mut self, r: R, ink: u32, f: impl Fn(f32, f32) -> f32) {
        let k = self.k;
        self.put(r, 0.0, ink, |x, y| f(x / k, y / k) * k, |d| 0.5 - d);
    }

    /// An image of `n` x `n` device px at logical `(x, y)`.
    pub fn image(&mut self, x: f32, y: f32, n: usize, img: &[u32]) {
        let (x0, y0) = ((x * self.k) as usize, (y * self.k) as usize);
        for (j, row) in img.chunks_exact(n.max(1)).enumerate() {
            for (i, &p) in row.iter().enumerate() {
                if x0 + i < self.w {
                    if let Some(d) = self.px.get_mut((y0 + j) * self.w + x0 + i) {
                        *d = over(p, 255, *d);
                    }
                }
            }
        }
    }
}
