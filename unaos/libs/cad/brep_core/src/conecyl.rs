//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's cone / cylinder section (CONE-CYL, LEDGER SR1665): the edge where a
//! countersink runs into another hole or a pocket's round corner, and the mouths of a round hole across a taper.
//!
//! The cylinder has frame `f` and radius `r`; the cone, as [`Surface::Cone`] writes it, frame `g` and radius r0 + k h at height h
//! along g.z. One point per angle t about the CYLINDER's axis, on its ruling there: with q = f.o + r e(t) - g.o, h = q . g.z,
//! c = f.z . g.z, p = f.z's part across g.z and R = r0 + k h, the point q + s f.z lies on the cone where
//!
//!   A s^2 + 2 B s + C = 0,   A = |p|^2 - k^2 c^2,   B = q . p - k c R,   C = |q|^2 - h^2 - R^2.
//!
//! It is exact, evaluated to rounding, as cylcyl.rs's (which is this with k = 0). Two shapes, by the sign of A:
//! - A < 0: the hole runs steeper than the cone's side (beside the cone's axis: a countersink and its neighbour). Each ruling meets the
//!   nappe where the radius is positive once: ONE closed curve. The other root is the far nappe's.
//! - A > 0: the hole runs across (a lanyard hole through a handle). While it passes whole inside the taper each ruling enters and
//!   leaves: two closed curves, `far` the larger s.
//!
//! The discriminant B^2 - A C vanishes only where a ruling runs through the cone's tip (or, across, where the hole breaks out through
//! the side). There the angle stops saying where on the curve a point is, so [`sections`] refuses it from [`MIN_OFF`] short of it.
//!
//! On the cylinder the curve is a graph v(u), once round. On the cone it runs back where a plane through the tip touches the cylinder
//! ([`On::turns`]); when the tip stands inside the cylinder it goes right round the axis instead.

use crate::Refusal;
use crate::conewalk;
use crate::curve::{Curve, Frame};
use crate::quad;
use crate::surface::{Surface, SurfaceKind};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, TAU};
use geom_core::{Tol, Vec3};

/// How near the singular placings (module doc) a section is taken, as a part of the cylinder's radius: the tip off its wall, the hole
/// inside the taper's side. Nearer, the curve turns too fast for its parameter: the quadrature's piece count grows as this falls (84
/// pieces a turn here for a thin wall, as cylcyl.rs `MIN_WALL_RATIO`), and a wall a thousandth of a hole thick is not a part.
pub const MIN_OFF: f64 = 1e-3;

/// The least |A| (module doc) taken: below it the hole slants along the cone's own side to a few millionths, and one of the two places
/// where each ruling meets the cone is thousands of parts away.
pub const MIN_SLANT: f64 = 1e-6;

/// A cone and a cylinder whose wall runs through the cone's tip.
pub const THROUGH_TIP: &str = "the wall of a round hole runs exactly through the point where a countersink's or a taper's sides would meet: \
                               the edge has a corner there; move or resize one of them by a thousandth of the hole's radius or more";

/// A round hole not wholly inside the taper it crosses.
pub const BREAKS_OUT: &str = "a round hole across a taper must pass wholly inside it: this one breaks out through the side or the point; \
                              make it narrower, or move it toward the axis; where the taper is a drill's point, drill that hole deeper, so that its full \
                              width is crossed, or drill along its line";

/// A round hole that slants along the taper's side.
pub const ALONG_SIDE: &str = "a round hole that slants exactly as a taper's own side never comes out through it: tilt the hole a little";

/// Two cones whose sections are no conic.
pub const TWO_SLOPES: &str = "two countersinks or tapers of different angles, or not side by side, cut into each other: that edge is not built; \
                              give both the same angle and direction, or keep them apart";

/// The section (module doc).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConeCyl {
    /// The cylinder: its axis is f.z and t is the angle about it from f.x.
    pub f: Frame,
    pub r: f64,
    /// The cone, as [`Surface::Cone`] writes it.
    pub g: Frame,
    pub r0: f64,
    pub k: f64,
    /// The root of the larger s where the hole runs across (A > 0); where it runs steeper, always the one on the cone's own nappe
    /// (`far` then only says which root that is).
    pub far: bool,
    /// HALF-ROUND-KEY (LEDGER SR1936): walked round the cone instead, on this stretch of t, less than a turn: t is the angle about g.z from g.x and `far` the place
    /// higher up the cone (conewalk.rs). None: as above.
    pub span: Option<(f64, f64)>,
}

/// What does not depend on t.
struct Fixed {
    w0: Vec3,
    p: Vec3,
    c: f64,
    a: f64,
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

/// a cos t + b sin t + c.
#[derive(Clone, Copy)]
struct Wave(f64, f64, f64);

impl Wave {
    fn swing(&self) -> f64 {
        libm::hypot(self.0, self.1)
    }
    fn top(&self) -> f64 {
        self.swing() + libm::fabs(self.2)
    }
}

impl ConeCyl {
    fn fixed(&self) -> Fixed {
        let (z, n) = (self.f.z, self.g.z);
        let c = z.dot(n);
        let p = z - n * c;
        Fixed { w0: self.f.o - self.g.o, p, c, a: p.dot(p) - self.k * self.k * c * c }
    }

    /// q . v as a wave in t.
    fn along(&self, w0: Vec3, v: Vec3) -> Wave {
        Wave(self.r * self.f.x.dot(v), self.r * self.f.y.dot(v), w0.dot(v))
    }

    /// B as a wave.
    fn b_wave(&self, x: &Fixed) -> Wave {
        let (qp, h) = (self.along(x.w0, x.p), self.along(x.w0, self.g.z));
        let m = self.k * x.c;
        Wave(qp.0 - m * self.k * h.0, qp.1 - m * self.k * h.1, qp.2 - m * (self.r0 + self.k * h.2))
    }

    /// The point, dP/dt and d2P/dt2 at t.
    pub fn eval(&self, t: f64) -> (Vec3, Vec3, Vec3) {
        if self.span.is_some() {
            return conewalk::eval(self, t);
        }
        let x = self.fixed();
        let (ct, st) = (libm::cos(t), libm::sin(t));
        let e = (self.f.x * ct + self.f.y * st) * self.r;
        let e1 = (self.f.y * ct - self.f.x * st) * self.r;
        let (q, n, k) = (x.w0 + e, self.g.z, self.k);
        let (h, h1, h2) = (q.dot(n), e1.dot(n), -e.dot(n));
        let big = self.r0 + k * h;
        let m = k * x.c;
        let (b, b1, b2) = (q.dot(x.p) - m * big, e1.dot(x.p) - m * k * h1, -e.dot(x.p) - m * k * h2);
        let across = q - n * h;
        let c = across.dot(across) - big * big;
        let c1 = 2.0 * (q.dot(e1) - h * h1 - big * k * h1);
        let c2 = 2.0 * (e1.dot(e1) - q.dot(e) - h1 * h1 - h * h2 - k * k * h1 * h1 - big * k * h2);
        // Beside the axis (p = 0) the discriminant is k^2 |across|^2, read so: no difference of two large squares.
        let w = if x.p.mag() <= 1e-14 { libm::fabs(m) * across.mag() } else { libm::sqrt((b * b - x.a * c).max(0.0)) };
        let sw = if self.far { w } else { -w };
        // The two roots' product is C / A: the one that would cancel is taken from the other.
        let s = if b * sw <= 0.0 { (sw - b) / x.a } else { c / (-b - sw) };
        // A s + B = sw, differentiated twice.
        let s1 = -(2.0 * b1 * s + c1) / (2.0 * sw);
        let s2 = -(2.0 * x.a * s1 * s1 + 4.0 * b1 * s1 + 2.0 * b2 * s + c2) / (2.0 * sw);
        let z = self.f.z;
        (self.f.o + e + z * s, e1 + z * s1, z * s2 - e)
    }

    pub fn point(&self, t: f64) -> Vec3 {
        self.eval(t).0
    }

    /// The parameter of a point on (or near) the curve, in [0, 2 pi).
    pub fn param(&self, p: Vec3) -> f64 {
        if let Some(w) = self.span {
            return conewalk::param(self, w, p);
        }
        let (x, y, _) = self.f.local(p);
        wrap(libm::atan2(y, x))
    }

    /// THE parameter range of the arc from `p0` to `p1` along rising t, spelled as [`crate::CylCyl::range`] spells it.
    pub fn range(&self, p0: Vec3, p1: Vec3, closed: bool, tol: Tol) -> (f64, f64) {
        if self.span.is_some() {
            return (self.param(p0), self.param(p1));
        }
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

    /// The distance from a point to the curve near it: from the point's own angle, moved along the tangent until it settles.
    pub fn dist(&self, p: Vec3) -> f64 {
        let mut t = self.param(p);
        for _ in 0..4 {
            let (q, d, _) = self.eval(t);
            t += (p - q).dot(d) / d.dot(d);
            if let Some((lo, hi)) = self.span {
                t = t.clamp(lo, hi);
            }
        }
        self.point(t).dist(p)
    }

    /// The distance from a point to the arc [t0, t1].
    pub fn arc_dist(&self, t0: f64, t1: f64, p: Vec3) -> f64 {
        let t = t0 + wrap(self.param(p) - t0);
        let ends = self.point(t0).dist(p).min(self.point(t1).dist(p));
        if t <= t1 { self.dist(p).min(ends) } else { ends }
    }

    /// The discriminant as d0 + d1 . (cos t, sin t) + d2 . (cos 2t, sin 2t).
    fn disc(&self) -> [f64; 5] {
        let x = self.fixed();
        let n = self.g.z;
        let (b, h) = (self.b_wave(&x), self.along(x.w0, n));
        let big = Wave(self.k * h.0, self.k * h.1, self.r0 + self.k * h.2);
        // |q|^2 = |w0|^2 + r^2 + 2 r e . w0.
        let q2 = Wave(2.0 * self.r * self.f.x.dot(x.w0), 2.0 * self.r * self.f.y.dot(x.w0), x.w0.dot(x.w0) + self.r * self.r);
        let sq = |w: Wave| [(w.0 * w.0 + w.1 * w.1) * 0.5 + w.2 * w.2, 2.0 * w.0 * w.2, 2.0 * w.1 * w.2, (w.0 * w.0 - w.1 * w.1) * 0.5, w.0 * w.1];
        let (bb, hh, rr) = (sq(b), sq(h), sq(big));
        let mut d = [0.0; 5];
        for i in 0..5 {
            let q = [q2.2, q2.0, q2.1, 0.0, 0.0][i];
            d[i] = bb[i] - x.a * (q - hh[i] - rr[i]);
        }
        d
    }

    /// How far off the real line the discriminant's nearest complex zero lies, the curve's nearest singular point: with z = e^{it} it is a
    /// quartic in z whose zeros come in pairs z, 1 / conj z, found together (Durand-Kerner) and read as |ln |z||.
    fn depth(&self) -> f64 {
        let d = self.disc();
        let size = d.iter().fold(0.0f64, |m, x| m.max(libm::fabs(*x)));
        type C = (f64, f64);
        let mul = |a: C, b: C| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
        let div = |a: C, b: C| {
            let m = b.0 * b.0 + b.1 * b.1;
            ((a.0 * b.0 + a.1 * b.1) / m, (a.1 * b.0 - a.0 * b.1) / m)
        };
        let (a2, a1): (C, C) = ((d[3] * 0.5, -d[4] * 0.5), (d[1] * 0.5, -d[2] * 0.5));
        let conj = |a: C| (a.0, -a.1);
        // Coefficients from the constant up; the ends dropped where the second harmonic is nothing (beside the axis).
        let full = [conj(a2), conj(a1), (d[0], 0.0), a1, a2];
        let poly: &[C] = if libm::hypot(a2.0, a2.1) > 1e-14 * size { &full } else { &full[1..4] };
        let n = poly.len() - 1;
        let lead = poly[n];
        if libm::hypot(lead.0, lead.1) <= 1e-14 * size {
            return f64::INFINITY; // a constant: no zero at all
        }
        let mut z: Vec<C> = (0..n).map(|i| (libm::cos(0.4 + TAU * i as f64 / n as f64) * 0.9, libm::sin(0.4 + TAU * i as f64 / n as f64) * 0.9)).collect();
        for _ in 0..200 {
            let mut moved = 0.0f64;
            for i in 0..n {
                let mut v = lead;
                for c in poly[..n].iter().rev() {
                    let m = mul(v, z[i]);
                    v = (m.0 + c.0, m.1 + c.1);
                }
                let mut w = lead;
                for j in 0..n {
                    if j != i {
                        w = mul(w, (z[i].0 - z[j].0, z[i].1 - z[j].1));
                    }
                }
                let s = div(v, w);
                if s.0.is_finite() && s.1.is_finite() {
                    z[i] = (z[i].0 - s.0, z[i].1 - s.1);
                    moved = moved.max(libm::hypot(s.0, s.1));
                }
            }
            if moved < 1e-13 {
                break;
            }
        }
        z.iter().map(|z| libm::fabs(libm::log(libm::hypot(z.0, z.1)))).fold(f64::INFINITY, f64::min)
    }

    /// The longest piece of t a 16-point Gauss rule takes: 1.6 times [`ConeCyl::depth`], as [`crate::CylCyl::piece`].
    pub fn piece(&self) -> f64 {
        FRAC_PI_4.min(1.6 * self.depth())
    }

    /// [ta, tb] (either order) in pieces a 16-point Gauss rule takes.
    pub fn pieces(&self, ta: f64, tb: f64) -> Vec<(f64, f64)> {
        if self.span.is_some() { conewalk::pieces(self, ta, tb) } else { quad::pieces(ta, tb, self.piece()).collect() }
    }

    /// Places to look for an extreme between: four in each piece.
    fn places(&self, t0: f64, t1: f64) -> Vec<f64> {
        if self.span.is_some() {
            return self.pieces(t0, t1).into_iter().flat_map(|(x, y)| (0..4).map(move |i| x + (y - x) * i as f64 / 4.0)).chain([t1]).collect();
        }
        let n = libm::ceil((t1 - t0) / self.piece() * 4.0).max(1.0) as usize;
        (0..=n).map(|i| t0 + (t1 - t0) * i as f64 / n as f64).collect()
    }

    /// [`ConeCyl::speed`], over [t0, t1] alone where the curve is no whole turn.
    pub fn speed_on(&self, t0: f64, t1: f64) -> f64 {
        if self.span.is_some() { conewalk::speed(self, t0, t1) } else { self.speed() }
    }

    /// The least of the discriminant, bounded below: sampled ever finer until its slope's bound cannot hide half the least sample.
    fn least(&self) -> f64 {
        let d = self.disc();
        let slope = libm::hypot(d[1], d[2]) + 2.0 * libm::hypot(d[3], d[4]);
        let at = |t: f64| d[0] + d[1] * libm::cos(t) + d[2] * libm::sin(t) + d[3] * libm::cos(2.0 * t) + d[4] * libm::sin(2.0 * t);
        let mut n = 64;
        loop {
            let low = (0..n).map(|i| at(TAU * i as f64 / n as f64)).fold(f64::INFINITY, f64::min);
            let slack = slope * TAU * 0.5 / n as f64;
            if slack <= low * 0.5 || n >= 1 << 16 {
                return (low - slack).max(0.0);
            }
            n *= 4;
        }
    }

    /// A bound on |dP/dt|, for the whole curve: |s| at most (|B| + root) / |A|, |s'| = |2 B' s + C'| / (2 root).
    pub fn speed(&self) -> f64 {
        let x = self.fixed();
        let (b, h) = (self.b_wave(&x), self.along(x.w0, self.g.z));
        let d = self.disc();
        let root = libm::sqrt(d.iter().map(|v| libm::fabs(*v)).sum::<f64>());
        let s = (b.top() + root) / libm::fabs(x.a);
        let big = libm::fabs(self.r0) + libm::fabs(self.k) * h.top();
        // |C'| = 2 |q . e' - h h' - R k h'|.
        let c1 = 2.0 * (self.r * x.w0.mag() + (h.top() + big * libm::fabs(self.k)) * h.swing());
        libm::hypot(self.r, (2.0 * b.swing() * s + c1) / (2.0 * libm::sqrt(self.least())))
    }

    /// The largest |d2P/dt2| on [t0, t1], sampled a quarter of [`ConeCyl::piece`] apart: a chord over dt leaves the curve by at most this
    /// times dt^2 / 8, as a circle's radius does.
    pub fn bend(&self, t0: f64, t1: f64) -> f64 {
        if self.span.is_some() {
            return self.places(t0, t1).into_iter().map(|t| self.eval(t).2.mag()).fold(self.r, f64::max);
        }
        let n = libm::ceil(libm::fabs(t1 - t0) / self.piece() * 4.0).max(1.0) as usize;
        (0..=n).map(|i| self.eval(t0 + (t1 - t0) * i as f64 / n as f64).2.mag()).fold(self.r, f64::max)
    }

    /// The cylinder and the cone.
    pub fn surfaces(&self) -> [Surface; 2] {
        [Surface::Cylinder { f: self.f, r: self.r }, Surface::Cone { f: self.g, r0: self.r0, k: self.k }]
    }

    /// The same points run the other way: the cylinder in the frame turned over, where the larger root is the smaller.
    pub fn turned(&self) -> ConeCyl {
        if let Some((lo, hi)) = self.span {
            return ConeCyl { g: Frame { o: self.g.o, x: self.g.x, y: -self.g.y, z: -self.g.z }, k: -self.k, far: !self.far, span: Some((-hi, -lo)), ..*self };
        }
        ConeCyl { f: Frame { o: self.f.o, x: self.f.x, y: -self.f.y, z: -self.f.z }, far: !self.far, ..*self }
    }

    /// The curve in a face of one of its two surfaces, `fr` that face's own frame (which may run the other way): the cylinder's when its
    /// axis lies nearer that frame's than the cone's does.
    pub fn on(&self, fr: &Frame) -> On {
        let off = |g: &Frame| {
            let d = fr.o - g.o;
            fr.z.cross(g.z).mag() + (d - g.z * d.dot(g.z)).mag() / self.r
        };
        // HALF-ROUND-KEY (SR1936): walked round the cone, t is the angle about the cone.
        let about = if self.span.is_some() { self.g.z } else { self.f.z };
        On { c: *self, fr: *fr, small: off(&self.f) < off(&self.g), sigma: if fr.z.dot(about) > 0.0 { 1.0 } else { -1.0 } }
    }
}

/// The sections of a cylinder and a cone whose axes are not one (module doc), or the sentence.
pub fn sections(f: &Frame, r: f64, g: &Frame, r0: f64, k: f64, tol: Tol) -> Result<Vec<Curve>, Refusal> {
    let mut c = ConeCyl { f: *f, r, g: *g, r0, k, far: true, span: None };
    let x = c.fixed();
    let tip = g.o - g.z * (r0 / k);
    let (a, b, _) = f.local(tip);
    if libm::fabs(libm::hypot(a, b) - r) <= (MIN_OFF * r).max(tol.lin) {
        return Err(Refusal::Unsupported(THROUGH_TIP));
    }
    if libm::fabs(x.a) < MIN_SLANT {
        return Err(Refusal::Unsupported(ALONG_SIDE));
    }
    let wrap_up = |c: ConeCyl| Curve::ConeCyl(Box::new(c));
    if x.a < 0.0 {
        // One root a ruling on each nappe: the one here is the same all the way round, since none runs through the tip.
        let here = |c: &ConeCyl| r0 + k * g.local(c.point(0.0)).2 > 0.0;
        if !here(&c) {
            c.far = false;
        }
        return if here(&c) { Ok(alloc::vec![wrap_up(c)]) } else { Err(Refusal::NotClosedForm { a: SurfaceKind::Cylinder, b: SurfaceKind::Cone }) };
    }
    // Across: on each ruling the point nearest the axis stands |q . n| from it, n square to both, where the cone's radius is
    // R - k c (q . p) / |p|^2. Both are waves in t, so the least of their difference is closed.
    let sin2 = x.p.dot(x.p);
    let n = g.z.cross(x.p) * (1.0 / libm::sqrt(sin2));
    let (qn, qp, h) = (c.along(x.w0, n), c.along(x.w0, x.p), c.along(x.w0, g.z));
    let m = k * x.c / sin2;
    let big = Wave(k * h.0 - m * qp.0, k * h.1 - m * qp.1, r0 + k * h.2 - m * qp.2);
    let wall = [1.0, -1.0].iter().map(|s| big.2 + s * qn.2 - libm::hypot(big.0 + s * qn.0, big.1 + s * qn.1)).fold(f64::INFINITY, f64::min);
    if wall <= (MIN_OFF * big.2).max(tol.lin) {
        return Err(Refusal::Unsupported(BREAKS_OUT));
    }
    Ok([false, true].iter().map(|&far| wrap_up(ConeCyl { far, ..c })).collect())
}

/// A [`ConeCyl`] read in the (u, v) of a face on its cylinder or its cone.
#[derive(Clone, Copy, Debug)]
pub struct On {
    c: ConeCyl,
    fr: Frame,
    small: bool,
    sigma: f64,
}

impl On {
    /// Whether u is t itself, up to a sign and a start: on the round the curve is walked about.
    fn own(&self) -> bool {
        self.small != self.c.span.is_some()
    }

    fn xy(&self, t: f64) -> (f64, f64) {
        let (x, y, _) = self.fr.local(self.c.point(t));
        (x, y)
    }

    /// The u gained from `ta` to `t`: on the cylinder t itself; on the cone the angle between the two directions, taken in steps no
    /// longer than half a turn could hide.
    pub fn du(&self, ta: f64, t: f64) -> f64 {
        if self.own() {
            return self.sigma * (t - ta);
        }
        let mut u = 0.0;
        let mut a = self.xy(ta);
        for (_, b) in self.c.pieces(ta, t) {
            let b = self.xy(b);
            u += libm::atan2(a.0 * b.1 - a.1 * b.0, a.0 * b.0 + a.1 * b.1);
            a = b;
        }
        u
    }

    pub fn v(&self, t: f64) -> f64 {
        self.fr.local(self.c.point(t)).2
    }

    /// du/dt and dv/dt.
    pub fn speed(&self, t: f64) -> (f64, f64) {
        let (p, d, _) = self.c.eval(t);
        let (x, y, _) = self.fr.local(p);
        let (dx, dy) = (d.dot(self.fr.x), d.dot(self.fr.y));
        (if self.own() { self.sigma } else { (x * dy - y * dx) / (x * x + y * y) }, d.dot(self.fr.z))
    }

    /// The parameters (any turn) where the curve has the absolute angle `u` in the face's frame. On the cone: where its ruling there,
    /// from the tip, meets the cylinder, at the root this curve is.
    fn at_u(&self, u: f64) -> Vec<f64> {
        let w = self.fr.x * libm::cos(u) + self.fr.y * libm::sin(u);
        let c = &self.c;
        if let Some((lo, hi)) = c.span {
            return self.at_u_on(u, lo, hi);
        }
        if self.small {
            return alloc::vec![c.param(self.fr.o + w * c.r)];
        }
        let tip = c.g.o - c.g.z * (c.r0 / c.k);
        // The ruling's way, a unit of radius a step: radius rho at tip + rho (w + z / k).
        let d = w + c.g.z * (1.0 / c.k);
        let (ax, ay, _) = c.f.local(tip);
        let (dx, dy) = (d.dot(c.f.x), d.dot(c.f.y));
        let (a, b, e) = (dx * dx + dy * dy, ax * dx + ay * dy, ax * ax + ay * ay - c.r * c.r);
        let q = b * b - a * e;
        if !(q > 0.0) || a == 0.0 {
            return Vec::new();
        }
        let root = libm::sqrt(q);
        let near = if b > 0.0 { -b - root } else { -b + root };
        let other = ConeCyl { far: !c.far, ..*c };
        [near / a, e / near]
            .into_iter()
            .filter(|&rho| rho > 0.0)
            .filter_map(|rho| {
                let p = tip + d * rho;
                let t = c.param(p);
                (c.point(t).dist(p) <= other.point(t).dist(p)).then_some(t)
            })
            .collect()
    }

    /// HALF-ROUND-KEY (SR1936): the same on a stretch: t from u where u is t; else between two turns u runs one way, over less than half a turn, and is halved to.
    fn at_u_on(&self, u: f64, lo: f64, hi: f64) -> Vec<f64> {
        let w = self.fr.x * libm::cos(u) + self.fr.y * libm::sin(u);
        if self.own() {
            let m = (lo + hi) * 0.5;
            let t = m + libm::remainder(libm::atan2(w.dot(self.c.g.y), w.dot(self.c.g.x)) - m, TAU);
            return if t >= lo && t <= hi { alloc::vec![t] } else { Vec::new() };
        }
        let mut at = alloc::vec![lo];
        at.extend(self.turns());
        at.push(hi);
        let off = |t: f64| {
            let (x, y) = self.xy(t);
            libm::remainder(libm::atan2(y, x) - u, TAU)
        };
        at.windows(2).filter_map(|w| {
            let (mut a, mut b) = (w[0], w[1]);
            let (x, y) = (off(a), off(b));
            if (x > 0.0) == (y > 0.0) || libm::fabs(x - y) > core::f64::consts::PI {
                return None;
            }
            for _ in 0..60 {
                let m = (a + b) * 0.5;
                if (off(m) > 0.0) == (x > 0.0) { a = m } else { b = m }
            }
            Some((a + b) * 0.5)
        }).collect()
    }

    /// The parameters where u turns back (none on the cylinder): a plane through the tip along the cylinder's axis touches it there.
    pub fn turns(&self) -> Vec<f64> {
        if self.own() {
            return Vec::new();
        }
        if self.c.span.is_some() {
            return conewalk::turns(self, &self.c);
        }
        let (x, y, _) = self.c.f.local(self.c.g.o - self.c.g.z * (self.c.r0 / self.c.k));
        let d = libm::hypot(x, y);
        if d <= self.c.r {
            return Vec::new();
        }
        let (at, w) = (libm::atan2(y, x), libm::acos(self.c.r / d));
        alloc::vec![at + w, at - w]
    }

    /// Every crossing (t, v) of the arc between `ta` and `tb` (either order) with the line of absolute angle `u`.
    pub fn cross_u(&self, ta: f64, tb: f64, u: f64) -> Vec<(f64, f64)> {
        let (lo, hi) = (ta.min(tb), ta.max(tb));
        self.at_u(u).into_iter().map(|t| lo + wrap(t - lo)).filter(|&t| t < hi).map(|t| (t, self.v(t))).collect()
    }

    /// The outward direction of the face's surface about its axis at t.
    pub fn out(&self, t: f64) -> Vec3 {
        let (x, y) = self.xy(t);
        (self.fr.x * x + self.fr.y * y) * (1.0 / libm::hypot(x, y))
    }

    /// The least and greatest v on [t0, t1], as [`crate::cylcyl::On::v_range`].
    pub fn v_range(&self, t0: f64, t1: f64) -> (f64, f64) {
        let ts = self.c.places(t0, t1);
        let (n, at) = (ts.len() - 1, |i: usize| ts[i]);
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
