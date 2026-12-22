//! CHARTER: Vug (CODEX §2, 3D) — shared-core: a flat's section of a cone as a piece of the flat face's boundary (CUT-CONE, LEDGER
//! SR1627), the sibling of build.rs's `Oval2`.
//!
//! Multiplied by its weight D, conic.rs's point is affine in cos t and sin t. So in the flat q(t) = (n0 + n1 cos t + n2 sin t) /
//! (d0 + d1 cos t + d2 sin t): the unit circle's projective image, D > 0 on the branch. A straight line meets it where
//! A cos t + B sin t = C, and the angle of a point is read back through the inverse map: closed forms for every conic alike.

use crate::conic::{ConeFlat, gauss_pieces};
use crate::curve::Frame;
use crate::quad::nodes16;
use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};
use geom_core::{Tol, Vec2, Vec3};

/// The arc of t from `start` over the signed `sweep` (module doc).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Conic2 {
    pub n: [Vec2; 3],
    pub d: [f64; 3],
    pub start: f64,
    pub sweep: f64,
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

impl ConeFlat {
    /// The arc from `start` over `sweep` seen in the plane frame `fr` (this section's own flat, in any frame on it).
    pub(crate) fn seen(&self, fr: &Frame, start: f64, sweep: f64) -> Conic2 {
        let (d, h, v) = self.weighted();
        let axis = |a: Vec3| {
            let (o, x, y, z) = ((self.f.o - fr.o).dot(a), self.f.x.dot(a), self.f.y.dot(a), self.f.z.dot(a));
            [o * d[0] + z * v[0], o * d[1] + h * x + z * v[1], o * d[2] + h * y + z * v[2]]
        };
        let (x, y) = (axis(fr.x), axis(fr.y));
        Conic2 { n: [0, 1, 2].map(|i| Vec2::new(x[i], y[i])), d, start, sweep }
    }
}

impl Conic2 {
    fn weight(&self, t: f64) -> f64 {
        self.d[0] + self.d[1] * libm::cos(t) + self.d[2] * libm::sin(t)
    }
    pub(crate) fn at(&self, t: f64) -> Vec2 {
        (self.n[0] + self.n[1] * libm::cos(t) + self.n[2] * libm::sin(t)) * (1.0 / self.weight(t))
    }
    fn rate(&self, t: f64) -> Vec2 {
        let (c, s) = (libm::cos(t), libm::sin(t));
        ((self.n[2] * c - self.n[1] * s) - self.at(t) * (self.d[2] * c - self.d[1] * s)) * (1.0 / self.weight(t))
    }
    /// The way of travel at t (not unit).
    pub(crate) fn way(&self, t: f64) -> Vec2 {
        self.rate(t) * self.sweep.signum()
    }
    /// The angle of t along the arc from its start, in its sweep sense, in [0, 2 pi).
    fn rel(&self, t: f64) -> f64 {
        if self.sweep >= 0.0 { wrap(t - self.start) } else { wrap(self.start - t) }
    }
    /// The parameter whose point lies on the ray of the map through `q`; `None` where the branch has no such angle.
    fn angle(&self, q: Vec2) -> Option<f64> {
        // With n_i moved to q as origin, find (c, s) with c m1 + s m2 = -m0.
        let m = [0, 1, 2].map(|i| self.n[i] - q * self.d[i]);
        let (w, c, s) = (m[1].cross(m[2]), m[2].cross(m[0]), m[0].cross(m[1]));
        // (w, c, s) solves w m0 + c m1 + s m2 = 0; on the curve c / w and s / w are the cosine and the sine.
        let k = if w < 0.0 { -1.0 } else { 1.0 };
        let t = libm::atan2(s * k, c * k);
        if w != 0.0 && self.weight(t) > 0.0 { Some(t) } else { None }
    }
    /// The distance to the arc: its ends, and its nearest point from the point's own angle, moved along the tangent until it settles.
    pub(crate) fn dist(&self, q: Vec2) -> f64 {
        let ends = (q - self.at(self.start)).mag().min((q - self.at(self.start + self.sweep)).mag());
        let Some(mut t) = self.angle(q) else { return ends };
        for _ in 0..8 {
            if !(self.weight(t) > 0.0) {
                return ends;
            }
            let d = self.rate(t);
            let step = (q - self.at(t)).dot(d) / d.dot(d);
            if !step.is_finite() {
                return ends;
            }
            t += step;
        }
        if self.weight(t) > 0.0 && self.rel(t) <= libm::fabs(self.sweep) { ends.min((q - self.at(t)).mag()) } else { ends }
    }
    /// A length to order pieces by: eight chords.
    pub(crate) fn len(&self) -> f64 {
        let p = |i: usize| self.at(self.start + self.sweep * i as f64 / 8.0);
        (0..8).map(|i| (p(i + 1) - p(i)).mag()).sum()
    }
    /// The arc's share of a loop's signed area: the chord's, and the region between them by quadrature.
    pub(crate) fn area_term(&self) -> f64 {
        let (p, q) = (self.at(self.start), self.at(self.start + self.sweep));
        let at = libm::atan2(self.d[2], self.d[1]);
        let mut a = p.cross(q) * 0.5;
        for (t0, t1) in gauss_pieces(self.d[0], libm::hypot(self.d[1], self.d[2]), at, self.start, self.start + self.sweep) {
            for (t, w) in nodes16(t0, t1) {
                a += (self.at(t) - p).cross(self.rate(t)) * w * 0.5;
            }
        }
        a
    }
    /// The image under q -> ((q - o).ex, (q - o).ey).
    pub(crate) fn mapped(&self, o: Vec2, ex: Vec2, ey: Vec2) -> Conic2 {
        let v = |a: Vec2| Vec2::new(a.dot(ex), a.dot(ey));
        Conic2 { n: [0, 1, 2].map(|i| v(self.n[i] - o * self.d[i])), ..*self }
    }
    /// classify.rs `ray_hits` for this piece: the hits of q + s d (d unit) pushed; false when the ray is ambiguous here (within Tol
    /// of an end, touching the arc, or starting on it).
    pub(crate) fn ray(&self, q: Vec2, d: Vec2, tol: Tol, out: &mut Vec<f64>) -> bool {
        let up = Vec2::new(-d.y, d.x);
        let m = [0, 1, 2].map(|i| (self.n[i] - q * self.d[i]).dot(up));
        let (c, len, at) = (-m[0], libm::hypot(m[1], m[2]), libm::atan2(m[2], m[1]));
        let ends = [self.at(self.start), self.at(self.start + self.sweep)];
        // The hit at t: how far along the ray, whether on the arc, whether at an end.
        let hit = |t: f64| -> Option<(f64, bool, bool)> {
            if !(self.weight(t) > 0.0) {
                return None;
            }
            let p = self.at(t);
            let end = ends.iter().any(|e| (p - *e).mag() <= tol.lin);
            Some(((p - q).dot(d), self.rel(t) <= libm::fabs(self.sweep), end)).filter(|h| h.0.is_finite())
        };
        let tip = if c >= 0.0 { at } else { at + PI };
        if let Some((s, on, end)) = hit(tip) {
            if libm::fabs((self.at(tip) - q).dot(up)) <= tol.lin {
                return !(s > -tol.lin && (on || end));
            }
        }
        if libm::fabs(c) >= len {
            return true;
        }
        let u = libm::acos(c / len);
        let mut clean = true;
        for (s, on, end) in [at - u, at + u].into_iter().filter_map(hit) {
            if s <= -tol.lin {
                continue;
            }
            if s <= tol.lin {
                clean &= !(on || end);
                continue;
            }
            clean &= !end;
            if on {
                out.push(s);
            }
        }
        clean
    }
}
