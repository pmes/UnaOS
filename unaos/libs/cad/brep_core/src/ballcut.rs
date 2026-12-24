//! CHARTER: Vug (CODEX §2, 3D) — shared-core: a circle on a ball that is neither about the ball face's own axis nor through its poles, read in
//! that face's (u, v) (CUT-BALL-FACE, LEDGER SR1930): the mouth of a neck or a cross hole through the middle of a ball, a flat milled on its side.
//!
//! The edge itself is a plain [`crate::Curve::Circle`]: every flat, every ball and every round about a line through the middle meets a ball in one.
//! Only the ball's own face needs more. In its frame the three coordinates of the circle's point are each a + b cos t + c sin t, so where u turns
//! back, where the circle has a given u and where v is least and greatest are roots of one such sum: closed forms, no march.
//!
//! NEAR A POLE u and v change fast. [`Small::pieces`] shortens with the distance from the axis, so the 16-point rule keeps its error, and no piece
//! turns half way round. A cut ball face keeps clear of both poles (trim.rs `ON_POLE`).

use crate::curve::Frame;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, PI, TAU};
use geom_core::Vec3;

/// The circle (its frame and radius) on a ball face whose frame has origin `o` (the ball's middle) and axis `z`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Small {
    pub f: Frame,
    pub r: f64,
    pub o: Vec3,
    pub z: Vec3,
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

/// The zeros of a + b cos t + c sin t.
fn zeros(a: f64, b: f64, c: f64) -> Vec<f64> {
    let d = libm::hypot(b, c);
    if !(libm::fabs(a) < d) {
        return Vec::new();
    }
    let (at, w) = (libm::atan2(c, b), libm::acos(-a / d));
    alloc::vec![at - w, at + w]
}

impl Small {
    pub fn point(&self, t: f64) -> Vec3 {
        self.f.o + (self.f.x * libm::cos(t) + self.f.y * libm::sin(t)) * self.r
    }
    /// The parameter of a point on (or near) the circle, in [0, 2 pi).
    pub fn param(&self, p: Vec3) -> f64 {
        let (x, y, _) = self.f.local(p);
        wrap(libm::atan2(y, x))
    }
    /// The distance from a point to the arc [t0, t1].
    pub fn arc_dist(&self, t0: f64, t1: f64, p: Vec3) -> f64 {
        let (x, y, z) = self.f.local(p);
        let t = t0 + wrap(libm::atan2(y, x) - t0);
        let ends = self.point(t0).dist(p).min(self.point(t1).dist(p));
        if t <= t1 { libm::hypot(libm::hypot(x, y) - self.r, z).min(ends) } else { ends }
    }
    /// [ta, tb] (either order) in pieces no longer than the axis `z` through `o` is far, an eighth of a turn at most (module doc).
    fn split(&self, o: Vec3, z: Vec3, ta: f64, tb: f64) -> Vec<(f64, f64)> {
        let off = |t: f64| (self.point(t) - o).cross(z).mag();
        let mut out = Vec::new();
        for (a, b) in crate::quad::pieces(ta, tb, FRAC_PI_4) {
            let mut todo = alloc::vec![(a, b)];
            while let Some((a, b)) = todo.pop() {
                let (m, w) = ((a + b) * 0.5, libm::fabs(b - a));
                // The whole piece lies at least off(m) - r w / 2 from the axis.
                if 1.5 * self.r * w > off(m) && w > 1e-9 {
                    todo.extend([(m, b), (a, m)]);
                } else {
                    out.push((a, b));
                }
            }
        }
        out
    }
    pub fn pieces(&self, ta: f64, tb: f64) -> Vec<(f64, f64)> {
        self.split(self.o, self.z, ta, tb)
    }
    /// The circle in the frame `fr` of a face it lies on: the ball's, or a round one's.
    pub fn on(&self, fr: &Frame) -> On {
        let way = |d: Vec3| [d.dot(fr.x), d.dot(fr.y), d.dot(fr.z)];
        On { c: *self, fr: *fr, k: [way(self.f.o - fr.o), way(self.f.x * self.r), way(self.f.y * self.r)] }
    }
}

/// A [`Small`] read in the (u, v) of a face: coordinate i is k[0][i] + k[1][i] cos t + k[2][i] sin t.
#[derive(Clone, Copy, Debug)]
pub struct On {
    c: Small,
    fr: Frame,
    k: [[f64; 3]; 3],
}

impl On {
    fn at(&self, t: f64) -> [f64; 3] {
        let (c, s) = (libm::cos(t), libm::sin(t));
        [0, 1, 2].map(|i| self.k[0][i] + self.k[1][i] * c + self.k[2][i] * s)
    }
    /// The u gained from `ta` to `t`, in steps too short to hide half a turn.
    pub fn du(&self, ta: f64, t: f64) -> f64 {
        let mut u = 0.0;
        let mut a = self.at(ta);
        for (_, b) in self.c.split(self.fr.o, self.fr.z, ta, t) {
            let b = self.at(b);
            u += libm::atan2(a[0] * b[1] - a[1] * b[0], a[0] * b[0] + a[1] * b[1]);
            a = b;
        }
        u
    }
    /// The latitude about the frame's origin.
    pub fn v(&self, t: f64) -> f64 {
        let p = self.at(t);
        libm::atan2(p[2], libm::hypot(p[0], p[1]))
    }
    /// du/dt and dv/dt.
    pub fn speed(&self, t: f64) -> (f64, f64) {
        let (c, s) = (libm::cos(t), libm::sin(t));
        let p = self.at(t);
        let d = [0, 1, 2].map(|i| self.k[2][i] * c - self.k[1][i] * s);
        let l2 = p[0] * p[0] + p[1] * p[1];
        ((p[0] * d[1] - p[1] * d[0]) / l2, d[2] / libm::sqrt(l2))
    }
    /// The parameters where u turns back: x y' - y x' is again such a sum.
    pub fn turns(&self) -> Vec<f64> {
        let [a, b, c] = self.k;
        zeros(b[0] * c[1] - b[1] * c[0], a[0] * c[1] - a[1] * c[0], a[1] * b[0] - a[0] * b[1])
    }
    /// Every crossing (t, v) of the arc between `ta` and `tb` (either order) with the line of absolute angle `u`.
    pub fn cross_u(&self, ta: f64, tb: f64, u: f64) -> Vec<(f64, f64)> {
        let (lo, hi) = (ta.min(tb), ta.max(tb));
        let (cu, su) = (libm::cos(u), libm::sin(u));
        let side = |p: &[f64; 3]| p[1] * cu - p[0] * su;
        zeros(side(&self.k[0]), side(&self.k[1]), side(&self.k[2]))
            .into_iter()
            .map(|t| lo + wrap(t - lo))
            .filter(|&t| t < hi)
            .filter(|&t| {
                let p = self.at(t);
                p[0] * cu + p[1] * su > 0.0
            })
            .map(|t| (t, self.v(t)))
            .collect()
    }
    /// The outward direction about the axis at t.
    pub fn out(&self, t: f64) -> Vec3 {
        let p = self.at(t);
        (self.fr.x * p[0] + self.fr.y * p[1]) * (1.0 / libm::hypot(p[0], p[1]))
    }
    /// The least and greatest v on [t0, t1]: its ends, and the circle's lowest and highest places when they lie between.
    pub fn v_range(&self, t0: f64, t1: f64) -> (f64, f64) {
        let top = libm::atan2(self.k[2][2], self.k[1][2]);
        let ts = [top, top + PI].into_iter().map(|t| t0 + wrap(t - t0)).filter(|t| *t < t1);
        ts.chain([t0, t1]).map(|t| self.v(t)).fold((f64::INFINITY, f64::NEG_INFINITY), |m, v| (m.0.min(v), m.1.max(v)))
    }
}
