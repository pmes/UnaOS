//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's flat / cone section (CUT-CONE, LEDGER SR1627): the edge a flat cuts
//! across a cone (a bolt head's crown, a keyway through a chamfered bore, a countersink over a plate's edge).
//!
//! The cone has frame `f` and radius r0 + k v at height v along f.z; the flat has frame `p`. With n the flat's normal, d its
//! distance from f.o along n, and t the angle about f.z from f.x, there is one point per angle:
//!
//!   g(t) = n.x cos t + n.y sin t,   D(t) = n.z + k g(t),   v(t) = (d - r0 g(t)) / D(t),   P(t) = f.o + (r0 + k v) e(t) + v f.z,
//!
//! and the radius r0 + k v is H / D with H = r0 n.z + k d (zero only for a flat through the tip, whose section is two rulings).
//! It is exact, evaluated to rounding, for every conic alike: an ellipse where |n.z| > |k| m (m = n's part across the axis: D
//! keeps its sign all the way round), a parabola where they are equal (D touches zero at one angle), else one branch of a
//! hyperbola (D has H's sign on an arc; the rest of the turn is the other nappe). So the three run into one another with no
//! change of formula. A flat square to the axis is a circle and stays `Curve::Circle`.
//!
//! On the cone it is a graph over the angle, as the ellipse of a sloped flat is on a cylinder (section.rs): k = 0 is that curve.

use crate::curve::Frame;
use crate::surface::Surface;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, PI, TAU};
use geom_core::{Tol, Vec3};

/// The largest rate, in radii per radian, at which the radius may change along a section used as an edge: past it the flat
/// all but holds two rulings, along which the angle stands still, so the angle no longer says where on the edge a point is (measured:
/// tests/cone_cut.rs, sr1627.md).
pub const MAX_STEEP: f64 = 1e4;

/// The refusal's sentence for a flat nearer the tip than [`MAX_STEEP`] allows.
pub const NEAR_TIP: &str = "a flat cut that passes almost through the tip of a cone, but not through it: move it onto the tip, \
                            or a ten-thousandth of the cone's radius away from it";

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

/// [ta, tb] (either order) in pieces a 16-point Gauss rule takes when the integrand is rational in cos t and sin t over powers of
/// D = a + b cos(t - at). Its nearest singular points are D's zeros: the domain's ends on a hyperbola, off the real line opposite
/// `at` on an ellipse. A piece at most 1.2 times its distance from them, and an eighth of a turn, keeps the rule's ellipse clear of
/// them (measured: tests/cone_cut.rs, 1e-15 with the flat 0.001 of the radius from the axis).
pub(crate) fn gauss_pieces(a: f64, b: f64, at: f64, ta: f64, tb: f64) -> Vec<(f64, f64)> {
    // D = 0 at `at` +- (w + i h).
    let q = -a / b;
    let (w, h) = if q <= -1.0 { (PI, libm::acosh(-q)) } else { (libm::acos(q.min(1.0)), 0.0) };
    let gap = |x: f64, y: f64| {
        let (m, half) = ((x + y) * 0.5, libm::fabs(y - x) * 0.5);
        let off = |z: f64| (libm::fabs(libm::remainder(m - z, TAU)) - half).max(0.0);
        libm::hypot(off(at + w).min(off(at - w)), h)
    };
    let mut out = Vec::new();
    let mut todo = alloc::vec![(ta, tb)];
    while let Some((x, y)) = todo.pop() {
        let len = libm::fabs(y - x);
        // The second bound ends the halving at a zero itself, which no edge reaches.
        if len > FRAC_PI_4 || (len > 1.2 * gap(x, y) && len > 1e-12) {
            let m = (x + y) * 0.5;
            todo.push((m, y));
            todo.push((x, m));
        } else {
            out.push((x, y));
        }
    }
    out
}

/// The section of a flat and a cone on the nappe where the radius is positive (module doc).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConeFlat {
    /// The cone, as [`Surface::Cone`] writes it: t is the angle about f.z from f.x.
    pub f: Frame,
    pub r0: f64,
    pub k: f64,
    /// The flat, as [`Surface::Plane`] writes it.
    pub p: Frame,
}

/// What does not depend on t, D taken positive: v = (d - r0 g) s / D, the radius H / D, D = a + b cos(t - at).
struct Fixed {
    nx: f64,
    ny: f64,
    d: f64,
    s: f64,
    h: f64,
    a: f64,
    b: f64,
    at: f64,
}

impl ConeFlat {
    fn fixed(&self) -> Fixed {
        let n = self.p.z;
        let (nx, ny, nz) = (n.dot(self.f.x), n.dot(self.f.y), n.dot(self.f.z));
        let d = (self.p.o - self.f.o).dot(n);
        let h = self.r0 * nz + self.k * d;
        let s = if h < 0.0 { -1.0 } else { 1.0 };
        Fixed { nx, ny, d, s, h: h * s, a: nz * s, b: libm::fabs(self.k) * libm::hypot(nx, ny), at: libm::atan2(ny * self.k * s, nx * self.k * s) }
    }

    /// Half the arc of t the curve lives on, about `at`: PI and `true` for an ellipse (the whole turn), `None` where the flat meets
    /// only the other nappe.
    fn half(k: &Fixed) -> Option<(f64, bool)> {
        const NEAR: f64 = 1e-12;
        if k.a > k.b * (1.0 + NEAR) {
            Some((PI, true))
        } else if !(k.h > 0.0) || k.a <= -k.b * (1.0 - NEAR) {
            None
        } else {
            Some((libm::acos((-k.a / k.b).clamp(-1.0, 1.0)), false))
        }
    }

    /// Whether the flat meets this nappe at all.
    pub fn exists(&self) -> bool {
        Self::half(&self.fixed()).is_some()
    }

    /// Whether the curve closes on itself (an ellipse).
    pub fn closed(&self) -> bool {
        matches!(Self::half(&self.fixed()), Some((_, true)))
    }

    /// The arc of t the curve lives on: (0, 2 pi) for an ellipse, else between its two directions to infinity.
    pub fn domain(&self) -> (f64, f64) {
        let k = self.fixed();
        match Self::half(&k) {
            Some((w, false)) => (k.at - w, k.at + w),
            _ => (0.0, TAU),
        }
    }

    /// The arc of t on which the curve is within `r` of the axis (a finite arc of a parabola or hyperbola); `None` when it never is.
    /// The radius is H / (a + b cos(t - at)), least at `at` and rising to either side.
    pub fn within(&self, r: f64) -> Option<(f64, f64)> {
        let k = self.fixed();
        let (w, closed) = Self::half(&k)?;
        let c = (k.h / r - k.a) / k.b;
        if c >= 1.0 {
            return None;
        }
        if c <= -1.0 {
            return Some(if closed { (0.0, TAU) } else { (k.at - w, k.at + w) });
        }
        let u = libm::acos(c);
        Some((k.at - u, k.at + u))
    }

    /// The largest |d radius / dt| / radius where the radius is `r` (module const [`MAX_STEEP`]): b sin / D.
    pub fn steep(&self, r: f64) -> f64 {
        let k = self.fixed();
        k.b * r / k.h
    }

    /// The least radius of the curve.
    pub fn nearest(&self) -> f64 {
        let k = self.fixed();
        k.h / (k.a + k.b)
    }

    /// The plane's and the cone's surfaces.
    pub fn surfaces(&self) -> [Surface; 2] {
        [Surface::Plane { f: self.p }, Surface::Cone { f: self.f, r0: self.r0, k: self.k }]
    }

    /// The same points run the other way: the cone in the frame turned over (u -> -u, v -> -v, the slope negated).
    pub fn turned(&self) -> ConeFlat {
        ConeFlat { f: Frame { o: self.f.o, x: self.f.x, y: -self.f.y, z: -self.f.z }, k: -self.k, ..*self }
    }

    /// P, dP/dt and d2P/dt2 at t.
    pub fn eval(&self, t: f64) -> (Vec3, Vec3, Vec3) {
        let k = self.fixed();
        let (c, s) = (libm::cos(t), libm::sin(t));
        let (g, g1) = (k.nx * c + k.ny * s, k.ny * c - k.nx * s);
        let q = k.a + k.s * self.k * g;
        let v = k.s * (k.d - self.r0 * g) / q;
        let r = self.r0 + self.k * v;
        let v1 = -g1 * k.s * k.h / (q * q);
        let v2 = k.s * k.h * (g / (q * q)) + 2.0 * self.k * g1 * g1 * k.h / (q * q * q);
        let (e, e1) = (self.f.x * c + self.f.y * s, self.f.y * c - self.f.x * s);
        let z = self.f.z;
        (
            self.f.o + e * r + z * v,
            e * (self.k * v1) + e1 * r + z * v1,
            e * (self.k * v2 - r) + e1 * (2.0 * self.k * v1) + z * v2,
        )
    }

    pub fn point(&self, t: f64) -> Vec3 {
        self.eval(t).0
    }

    pub fn tangent(&self, t: f64) -> Vec3 {
        self.eval(t).1
    }

    fn angle(&self, p: Vec3) -> f64 {
        let (x, y, _) = self.f.local(p);
        libm::atan2(y, x)
    }

    /// The parameter of a point on (or near) the curve: in [0, 2 pi) on an ellipse, else in the turn that begins with the domain.
    pub fn param(&self, p: Vec3) -> f64 {
        let lo = self.domain().0;
        lo + wrap(self.angle(p) - lo)
    }

    /// THE parameter range of the arc from `p0` to `p1` along rising t, spelled as [`crate::CylCyl::range`] spells it.
    pub fn range(&self, p0: Vec3, p1: Vec3, closed: bool, tol: Tol) -> (f64, f64) {
        let t0 = self.angle(p0);
        if closed {
            return (t0, t0 + TAU);
        }
        let mut t1 = self.angle(p1);
        while t1 <= t0 + tol.ang {
            t1 += TAU;
        }
        (t0, t1)
    }

    /// The distance from a point to the curve near it: from the point's own angle, moved along the tangent until it settles.
    /// Infinite where that angle has no point of the curve (the far nappe's part of the turn).
    pub fn dist(&self, p: Vec3) -> f64 {
        let (lo, hi) = self.domain();
        let closed = self.closed();
        let mut t = self.param(p);
        let mut off = f64::INFINITY;
        for _ in 0..8 {
            if !closed && !(t > lo && t < hi) {
                return f64::INFINITY;
            }
            let (q, d, _) = self.eval(t);
            off = q.dist(p);
            let step = (p - q).dot(d) / d.dot(d);
            if !off.is_finite() || !step.is_finite() {
                return f64::INFINITY;
            }
            if libm::fabs(step) <= 1e-15 {
                break;
            }
            t += step;
        }
        off
    }

    /// The distance from a point to the arc [t0, t1].
    pub fn arc_dist(&self, t0: f64, t1: f64, p: Vec3) -> f64 {
        let t = t0 + wrap(self.angle(p) - t0);
        let ends = self.point(t0).dist(p).min(self.point(t1).dist(p));
        if t <= t1 { self.dist(p).min(ends) } else { ends }
    }

    /// [ta, tb] (either order) in pieces a 16-point Gauss rule takes ([`gauss_pieces`]).
    pub(crate) fn pieces(&self, ta: f64, tb: f64) -> Vec<(f64, f64)> {
        let k = self.fixed();
        gauss_pieces(k.a, k.b, k.at, ta, tb)
    }

    /// The weight D as (const, cos, sin), H, and D times the height the same way: what conic2.rs projects.
    pub(crate) fn weighted(&self) -> ([f64; 3], f64, [f64; 3]) {
        let k = self.fixed();
        ([k.a, k.s * self.k * k.nx, k.s * self.k * k.ny], k.h, [k.s * k.d, -k.s * self.r0 * k.nx, -k.s * self.r0 * k.ny])
    }

    /// The least of D on [t0, t1]: at an end, or opposite `at`.
    fn least(k: &Fixed, t0: f64, t1: f64) -> f64 {
        let d = |t: f64| k.a + k.b * libm::cos(t - k.at);
        let far = t0 + wrap(k.at + PI - t0);
        let ends = d(t0).min(d(t1));
        if far < t1 { ends.min(k.a - k.b) } else { ends }
    }

    /// A bound on |dP/dt| over [t0, t1]: the radius H / D round the axis, and |v'| = |g'| H / D^2 along a ruling.
    pub fn speed(&self, t0: f64, t1: f64) -> f64 {
        let k = self.fixed();
        let q = Self::least(&k, t0, t1);
        if !(q > 0.0) {
            return f64::INFINITY;
        }
        libm::hypot(k.h / q, libm::hypot(k.nx, k.ny) * k.h / (q * q) * libm::sqrt(1.0 + self.k * self.k))
    }

    /// The largest |d2P/dt2| on [t0, t1], sampled ends and `at`'s opposite included (it is greatest where D is least): a chord over
    /// dt leaves the curve by at most this times dt^2 / 8, as a circle's radius does.
    pub fn bend(&self, t0: f64, t1: f64) -> f64 {
        let k = self.fixed();
        let far = t0 + wrap(k.at + PI - t0);
        let mut m = if far < t1 { self.eval(far).2.mag() } else { 0.0 };
        for i in 0..=32 {
            m = m.max(self.eval(t0 + (t1 - t0) * i as f64 / 32.0).2.mag());
        }
        m
    }

    /// [t0, t1] cut where a chord of the mesh may stand: each piece at most `step` and within `sag` of the curve (halved, so a long
    /// straight stretch takes few and the bend at its root many).
    pub(crate) fn chords(&self, t0: f64, t1: f64, step: f64, sag: f64) -> Vec<f64> {
        let mut out = alloc::vec![t0];
        let mut todo = alloc::vec![(t0, t1, 0)];
        while let Some((a, b, n)) = todo.pop() {
            let far = libm::fabs(b - a) > step || self.bend(a, b) * (b - a) * (b - a) > 8.0 * sag;
            if far && n < 24 {
                let m = (a + b) * 0.5;
                todo.push((m, b, n + 1));
                todo.push((a, m, n + 1));
            } else {
                out.push(b);
            }
        }
        out
    }

    /// Where the curve meets another flat: each parameter in the domain, with `true` when it only touches. The flat is one equation
    /// A cos t + B sin t = C once both sides are multiplied by D.
    pub fn meets(&self, q: &Frame, tol: Tol) -> Option<Vec<(f64, bool)>> {
        let k = self.fixed();
        let (mx, my, mz) = (q.z.dot(self.f.x), q.z.dot(self.f.y), q.z.dot(self.f.z));
        let e = (q.o - self.f.o).dot(q.z);
        if q.z.cross(self.p.z).mag() <= tol.ang {
            return if libm::fabs((q.o - self.p.o).dot(q.z)) <= tol.lin { None } else { Some(Vec::new()) };
        }
        // H (mx c + my s) + s0 (d - r0 g) mz = e (a + s0 k g), g = nx c + ny s.
        let w = k.s * (self.r0 * mz + e * self.k);
        let (a, b, c) = (k.h * mx - w * k.nx, k.h * my - w * k.ny, e * k.a - k.s * k.d * mz);
        let m = libm::hypot(a, b);
        let at = libm::atan2(b, a);
        let (lo, hi) = self.domain();
        let closed = self.closed();
        let inside = |t: f64| -> Option<f64> {
            let t = lo + wrap(t - lo);
            if closed || t < hi { Some(t) } else { None }
        };
        let off = |t: f64| libm::fabs((self.point(t) - q.o).dot(q.z));
        // The angle at which the left side is nearest the right: a touch when the curve is within Tol of the flat there.
        let tip = if c >= 0.0 { at } else { at + PI };
        if let Some(t) = inside(tip).filter(|&t| off(t) <= tol.lin) {
            return Some(alloc::vec![(t, true)]);
        }
        if libm::fabs(c) >= m {
            return Some(Vec::new());
        }
        let u = libm::acos(c / m);
        Some([at - u, at + u].into_iter().filter_map(|t| inside(t)).map(|t| (t, false)).collect())
    }

    /// The parameters of the curve's least and greatest heights (where they lie on it): g' = 0.
    pub fn tips(&self) -> [f64; 2] {
        let k = self.fixed();
        [k.at, k.at + PI]
    }
}
