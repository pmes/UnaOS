//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's cylinder / cylinder section (CUT-CROSS, LEDGER SR1562): the
//! edge curve of a cross hole in a shaft and of a keyway's round end.
//!
//! The hole's cylinder has frame `f` and radius `r`, the shaft's axis is g.z through g.o and its radius `big`; the axes
//! may cross at any angle alpha > 0 and pass each other at a distance d. One point per angle t about the hole's axis:
//!
//!   P(t) = f.o + r e(t) + s(t) f.z,   s(t) = (-b(t) -+ sin(alpha) sqrt(R^2 - h(t)^2)) / sin^2(alpha),
//!
//! with n = unit(g.z x f.z), p = f.z's part across g.z, q(t) = f.o + r e(t) - g.o, h = q . n and b = q . p: the two roots of
//! |the part of P - g.o across g.z| = R. It is exact, evaluated to rounding; no fit and no marching. h runs over d -+ r, so
//! while r + |d| < R the root never vanishes and the two branches (`far` the larger s) are smooth closed curves. At
//! r + |d| = R they touch and t stops being a parameter: `surface::intersect` refuses from [`MIN_WALL_RATIO`] short of it.
//!
//! On the hole's cylinder the curve is a graph v(u), once round. On the shaft's it is a closed loop inside half a turn.
//! [`On`] reads it in either face's (u, v).

use crate::curve::Frame;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, PI, TAU};
use geom_core::{Tol, Vec3};

/// The least wall R - r - |d| between the hole and the shaft's side, as a part of R. Nearer than that the curve turns too
/// fast for its parameter: the quadrature's piece count ([`CylCyl::piece`]) grows as the wall's inverse square root (84
/// pieces a turn here), and a wall a thousandth of the radius thick is not a part.
pub const MIN_WALL_RATIO: f64 = 1e-3;

/// The refusal's sentence for a hole nearer the side than [`MIN_WALL_RATIO`].
pub const THIN_WALL: &str = "a cross hole that leaves a wall thinner than a thousandth of the shaft's radius: \
                             make it narrower or move it toward the axis";

/// One branch of the section of two cylinders whose axes are not parallel (module doc).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CylCyl {
    /// The smaller cylinder (the hole): its axis is f.z and t is the angle about it from f.x.
    pub f: Frame,
    pub r: f64,
    /// The larger cylinder (the shaft): only its axis (g.o, g.z) is read.
    pub g: Frame,
    pub big: f64,
    /// The larger root along f.z.
    pub far: bool,
}

/// What does not depend on t.
struct Fixed {
    p: Vec3,
    n: Vec3,
    sin: f64,
    w0: Vec3,
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

impl CylCyl {
    fn fixed(&self) -> Fixed {
        let c = self.g.z.cross(self.f.z);
        let sin = c.mag();
        Fixed { p: self.f.z - self.g.z * self.f.z.dot(self.g.z), n: c * (1.0 / sin), sin, w0: self.f.o - self.g.o }
    }

    /// The distance d between the axes, signed along n.
    pub fn offset(&self) -> f64 {
        let k = self.fixed();
        k.w0.dot(k.n)
    }

    /// P, dP/dt and d2P/dt2 at t.
    pub fn eval(&self, t: f64) -> (Vec3, Vec3, Vec3) {
        let k = self.fixed();
        let (c, s) = (libm::cos(t), libm::sin(t));
        let e = (self.f.x * c + self.f.y * s) * self.r;
        let e1 = (self.f.y * c - self.f.x * s) * self.r;
        let q = k.w0 + e;
        let (h, h1, h2) = (q.dot(k.n), e1.dot(k.n), -e.dot(k.n));
        let (b, b1, b2) = (q.dot(k.p), e1.dot(k.p), -e.dot(k.p));
        let w = libm::sqrt((self.big - h) * (self.big + h));
        let w1 = -h * h1 / w;
        let w2 = -(h1 * h1 + h * h2) / w - h * h * h1 * h1 / (w * w * w);
        let (sg, a) = (if self.far { k.sin } else { -k.sin }, k.sin * k.sin);
        let z = self.f.z;
        (
            self.f.o + e + z * ((sg * w - b) / a),
            e1 + z * ((sg * w1 - b1) / a),
            z * ((sg * w2 - b2) / a) - e,
        )
    }

    pub fn point(&self, t: f64) -> Vec3 {
        self.eval(t).0
    }

    /// The parameter of a point on (or near) the curve, in [0, 2 pi).
    pub fn param(&self, p: Vec3) -> f64 {
        let (x, y, _) = self.f.local(p);
        wrap(libm::atan2(y, x))
    }

    /// SLANTED-MOUTH-RIM (LEDGER SR1727): whether a point of the shaft's wall that lies on the hole is this branch's and not the other's: P - g.o
    /// across g.z is q + s p, and its part along p is -+ sin(alpha) sqrt(R^2 - h^2).
    pub fn mine(&self, p: Vec3) -> bool {
        ((p - self.g.o).dot(self.fixed().p) > 0.0) == self.far
    }

    /// THE parameter range of the arc from `p0` to `p1` along rising t (the whole curve when `closed`): t0 in (-pi, pi], t1
    /// the next turn of p1's angle past it. One spelling, so an edge a boolean makes and the same edge read back from a
    /// file carry the same bits.
    pub fn range(&self, p0: Vec3, p1: Vec3, closed: bool, tol: Tol) -> (f64, f64) {
        let ang = |p: Vec3| {
            let (x, y, _) = self.f.local(p);
            libm::atan2(y, x)
        };
        let t0 = ang(p0);
        if closed {
            return (t0, t0 + TAU);
        }
        let mut t1 = ang(p1);
        while t1 <= t0 + tol.ang {
            t1 += TAU;
        }
        (t0, t1)
    }

    /// The distance from a point to the curve near it: from P at the point's own angle, moved twice along the tangent.
    pub fn dist(&self, p: Vec3) -> f64 {
        let mut t = self.param(p);
        for _ in 0..2 {
            let (q, d, _) = self.eval(t);
            t += (p - q).dot(d) / d.dot(d);
        }
        self.point(t).dist(p)
    }

    /// The distance from a point to the arc [t0, t1].
    pub fn arc_dist(&self, t0: f64, t1: f64, p: Vec3) -> f64 {
        let t = t0 + wrap(self.param(p) - t0);
        let ends = self.point(t0).dist(p).min(self.point(t1).dist(p));
        if t <= t1 { self.dist(p).min(ends) } else { ends }
    }

    /// The longest piece of t a 16-point Gauss rule takes: the integrands' nearest singular point is where the root
    /// vanishes, at the complex t with |h| = R, acosh((R - |d|) / r) off the real line. 1.6 times that keeps the rule's
    /// ellipse at rho 2.85, 2.85^-32 = 3e-15 (measured: tests/cross.rs).
    pub fn piece(&self) -> f64 {
        FRAC_PI_4.min(1.6 * libm::acosh(((self.big - libm::fabs(self.offset())) / self.r).max(1.0)))
    }

    /// A bound on |dP/dt| (closed form: |b'| <= r sin, |h'| <= r, |h| <= r + |d|).
    pub fn speed(&self) -> f64 {
        let k = self.fixed();
        let h = self.r + libm::fabs(k.w0.dot(k.n));
        let s1 = self.r * (1.0 + h / libm::sqrt((self.big - h) * (self.big + h))) / k.sin;
        libm::hypot(self.r, s1)
    }

    /// The largest |d2P/dt2|, sampled a quarter of [`CylCyl::piece`] apart: a chord over dt leaves the curve by at most
    /// this times dt^2 / 8, as a circle's radius does.
    pub fn bend(&self) -> f64 {
        let n = libm::ceil(TAU / self.piece() * 4.0) as usize;
        (0..n).map(|i| self.eval(TAU * i as f64 / n as f64).2.mag()).fold(self.r, f64::max)
    }

    /// The curve in a face of one of its two cylinders, `fr` that face's own frame (which may run the other way).
    pub fn on(&self, fr: &Frame) -> On {
        let small = libm::fabs(fr.z.dot(self.f.z)) > libm::fabs(fr.z.dot(self.g.z));
        On { c: *self, fr: *fr, small, sigma: if fr.z.dot(self.f.z) > 0.0 { 1.0 } else { -1.0 } }
    }
}

/// A [`CylCyl`] read in the (u, v) of a face on one of its cylinders.
#[derive(Clone, Copy, Debug)]
pub struct On {
    c: CylCyl,
    fr: Frame,
    small: bool,
    sigma: f64,
}

impl On {
    /// The u gained from `ta` to `t`. On the shaft the whole curve lies inside half a turn, so the angle between the two
    /// directions is the answer; on the hole u is t itself.
    pub fn du(&self, ta: f64, t: f64) -> f64 {
        if self.small {
            return self.sigma * (t - ta);
        }
        let (x0, y0, _) = self.fr.local(self.c.point(ta));
        let (x1, y1, _) = self.fr.local(self.c.point(t));
        libm::atan2(x0 * y1 - y0 * x1, x0 * x1 + y0 * y1)
    }

    pub fn v(&self, t: f64) -> f64 {
        self.fr.local(self.c.point(t)).2
    }

    /// du/dt and dv/dt.
    pub fn speed(&self, t: f64) -> (f64, f64) {
        let (p, d, _) = self.c.eval(t);
        let (x, y, _) = self.fr.local(p);
        let (dx, dy) = (d.dot(self.fr.x), d.dot(self.fr.y));
        (if self.small { self.sigma } else { (x * dy - y * dx) / (x * x + y * y) }, d.dot(self.fr.z))
    }

    /// The parameters (any turn) where the curve has the absolute angle `u` in the face's frame.
    fn at_u(&self, u: f64) -> Vec<f64> {
        let w = self.fr.x * libm::cos(u) + self.fr.y * libm::sin(u);
        if self.small {
            return alloc::vec![self.c.param(self.fr.o + w * self.c.r)];
        }
        // On the shaft: the direction w has h = R w . n, on the branch's side of the plane through the axis.
        let k = self.c.fixed();
        if (w.dot(k.p) > 0.0) != self.c.far {
            return Vec::new();
        }
        let x = (self.c.big * w.dot(k.n) - k.w0.dot(k.n)) / self.c.r;
        if libm::fabs(x) >= 1.0 {
            return Vec::new();
        }
        let (tn, a) = (libm::atan2(self.c.f.y.dot(k.n), self.c.f.x.dot(k.n)), libm::acos(x));
        alloc::vec![tn + a, tn - a]
    }

    /// The parameters where u turns back (none on the hole).
    pub fn turns(&self) -> Vec<f64> {
        if self.small {
            return Vec::new();
        }
        let k = self.c.fixed();
        let tn = libm::atan2(self.c.f.y.dot(k.n), self.c.f.x.dot(k.n));
        alloc::vec![tn, tn + PI]
    }

    /// Every crossing (t, v) of the arc between `ta` and `tb` (either order) with the line of absolute angle `u`.
    pub fn cross_u(&self, ta: f64, tb: f64, u: f64) -> Vec<(f64, f64)> {
        let (lo, hi) = (ta.min(tb), ta.max(tb));
        self.at_u(u).into_iter().map(|t| lo + wrap(t - lo)).filter(|&t| t < hi).map(|t| (t, self.v(t))).collect()
    }

    /// The outward direction of the face's cylinder at t (its own point's, so no turn of u enters).
    pub fn out(&self, t: f64) -> Vec3 {
        let (x, y, _) = self.fr.local(self.c.point(t));
        (self.fr.x * x + self.fr.y * y) * (1.0 / libm::hypot(x, y))
    }

    /// The least and greatest v on [t0, t1]: the ends and each interior extreme, bracketed by samples a quarter of
    /// [`CylCyl::piece`] apart and halved to rounding on dv/dt.
    pub fn v_range(&self, t0: f64, t1: f64) -> (f64, f64) {
        let n = libm::ceil((t1 - t0) / self.c.piece() * 4.0).max(1.0) as usize;
        let at = |i: usize| t0 + (t1 - t0) * i as f64 / n as f64;
        let mut out = (self.v(t0).min(self.v(t1)), self.v(t0).max(self.v(t1)));
        for i in 0..n {
            let (mut a, mut b) = (at(i), at(i + 1));
            let sa = self.speed(a).1 > 0.0;
            if sa == (self.speed(b).1 > 0.0) {
                continue;
            }
            for _ in 0..60 {
                let m = (a + b) * 0.5;
                if (self.speed(m).1 > 0.0) == sa { a = m } else { b = m }
            }
            let v = self.v(a);
            out = (out.0.min(v), out.1.max(v));
        }
        out
    }
}
