//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's sections of a torus (CUT-TORUS, LEDGER SR1670 and SR1720): the edge a flat at
//! any slant, or a round cut parallel to the ring's axis, leaves on a rounded rim or a foot's round.
//!
//! The torus has frame `g`, ring radius M, tube radius m; at tube angle v a point stands rho = M + m cos v from the axis, m sin v along it.
//! Both cuts meet that circle where cos(u - u0) = G(v), and 1 - G and 1 + G, each times a positive weight, are products of FORMS
//! c + p cos v + q sin v:
//! - a flat n . P = d, h = |n across the axis|, nz = n along it, weight rho h:
//!   A = rho h - d + nz m sin v,   B = rho h + d - nz m sin v;
//! - a round cut of radius r, its axis a from the ring's, weight 2 a rho:
//!   A = (r + a - rho)(r - a + rho),   B = (rho + a - r)(rho + a + r).
//! With X^2 = A, Y^2 = B: u = u0 + 2 atan2(X, Y). So where the curve ends its run in v (a form's zero), where u turns back, where it meets
//! a line of constant u and where it stops being smooth are all closed forms, and the curve is exact, evaluated to rounding.
//!
//! THE PARAMETER. Where every form keeps its sign there are two curves right round the tube, one each side of u0, and t is v. Else the
//! curve runs in v between two zeros and back: v = (lo + hi) / 2 + (hi - lo) / 2 sin t. A form with zeros z1, z2 is
//! 2 D sin((v - z1) / 2) sin((z2 - v) / 2); the half-angle at an end is (hi - lo) / 2 sin^2 of a half-angle of t, so its square root is that
//! sine, SIGNED, times a smooth factor: the root changes sign where the curve turns back, and the curve is smooth through it.
//!
//! WHERE IT CROSSES ITSELF. A form whose two zeros meet from outside (a flat as far from the centre as the ring's inner side) makes the
//! curve a figure of eight: no parameter is smooth there. An arc that keeps clear of the place is as good as any other; a cut whose
//! faces hold the place is refused with the figures to stay under or over ([`TorusCut::crossings`]).
//!
//! A BALL (BALL-FACE-POLE, LEDGER SR1933) is a ring of no radius, M = 0: the same forms give its section by a round cut whose line is parallel to `g`'s axis and misses the
//! ball's middle, a scallop down the side of a knob. rho = m cos v is a distance on one half of the turn only, and
//! there alone are the forms all positive: they hold rho between the cut's nearer and farther side. [`TorusCut::surfaces`] says a ball there.
//!
//! A round cut square to the axis is spoke.rs's (SPOKE, LEDGER SR1755). One at a slant has four roots of a quartic at each angle and no such
//! form: refused, `surface::intersect`.

use crate::Refusal;
use crate::curve::{Curve, Frame};
use crate::surface::{Surface, SurfaceKind};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
use geom_core::{Line, LineRevolution, Tol, Vec2, Vec3, line_revolution};

/// How near its crossing place a self-crossing curve is taken, as a part of the tube's radius: in the cut's depth.
pub const PINCH: f64 = 1e-3;

/// BALL-FACE-POLE (LEDGER SR1933): what a round cut in a ball says whose edge crosses itself on it.
pub const WIDEST: &str = "a round cut down the side of a ball just reaches the ball's widest place there, where its edge crosses itself: make the cut narrower or wider, or \
                          move it in or out, by a thousandth of the ball's radius at least";

/// The other surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cutter {
    /// A plane: its frame, z the normal.
    Flat(Frame),
    /// A cylinder whose axis is parallel to the ring's: its frame and radius.
    Round(Frame, f64),
}

/// The section (module doc).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TorusCut {
    /// The torus as [`Surface::Torus`] writes it.
    pub g: Frame,
    pub major: f64,
    pub minor: f64,
    pub by: Cutter,
    /// The run in v (its whole turn for a curve that goes round the tube).
    pub lo: f64,
    pub hi: f64,
    /// Which side of u0 a curve round the tube runs, +1 or -1; 0 for one that turns back.
    pub side: i8,
    /// The curve run the other way (at -t): a reflected torus's v runs back.
    pub back: bool,
    /// Whole turns added to v in a face's (u, v) ([`crate::section::Section::own`]); 0 in an edge.
    pub lift: f64,
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}
/// `a` at the turn nearest `b`.
fn near(a: f64, b: f64) -> f64 {
    a + TAU * libm::round((b - a) / TAU)
}

/// c + p cos v + q sin v, with its zeros when it has any: it is positive on (z1, z2), D its swing.
#[derive(Clone, Copy, Debug)]
struct Form {
    c: f64,
    p: f64,
    q: f64,
    d: f64,
    zeros: Option<(f64, f64)>,
    /// Whether z1 is the run's low end, and z2 its high one.
    ends: (bool, bool),
}

impl Form {
    fn new(c: f64, p: f64, q: f64) -> Form {
        let d = libm::hypot(p, q);
        let zeros = if libm::fabs(c) < d {
            let (at, w) = (libm::atan2(q, p), libm::acos(-c / d));
            Some((at - w, at + w))
        } else {
            None
        };
        Form { c, p, q, d, zeros, ends: (false, false) }
    }
    fn at(&self, v: f64) -> f64 {
        self.c + self.p * libm::cos(v) + self.q * libm::sin(v)
    }
    fn slope(&self, v: f64) -> f64 {
        self.q * libm::cos(v) - self.p * libm::sin(v)
    }
}

/// sin(d) / d and its derivative.
fn sinc(d: f64) -> (f64, f64) {
    if d < 1e-4 { (1.0 - d * d / 6.0, -d / 3.0) } else { (libm::sin(d) / d, (libm::cos(d) - libm::sin(d) / d) / d) }
}

/// What does not depend on t.
#[derive(Clone, Copy, Debug)]
struct Fixed {
    /// The unit directions at u0 and a quarter turn on.
    a: Vec3,
    b: Vec3,
    /// A's forms, then B's.
    fs: [Form; 4],
    na: usize,
    n: usize,
    /// (X^2 + Y^2) / rho.
    w: f64,
    /// The flat's h, nz, d; the round cut's axis distance, radius, 0.
    k: (f64, f64, f64),
}

/// One factor of X or Y and its derivative, multiplied in.
fn times(x: &mut (f64, f64), f: (f64, f64)) {
    *x = (x.0 * f.0, x.0 * f.1 + x.1 * f.0);
}

impl TorusCut {
    fn half(&self) -> f64 {
        (self.hi - self.lo) * 0.5
    }

    fn fixed(&self) -> Fixed {
        let (mj, mn, g) = (self.major, self.minor, &self.g);
        let dir = |x: f64, y: f64, l: f64| (g.x * (x / l) + g.y * (y / l), g.y * (x / l) - g.x * (y / l));
        let none = Form::new(1.0, 0.0, 0.0);
        let mut f = match self.by {
            Cutter::Flat(p) => {
                let (x, y, nz) = (p.z.dot(g.x), p.z.dot(g.y), p.z.dot(g.z));
                let (h, d) = (libm::hypot(x, y), p.z.dot(p.o - g.o));
                let (a, b) = dir(x, y, h);
                let fs = [Form::new(mj * h - d, mn * h, nz * mn), Form::new(mj * h + d, mn * h, -nz * mn), none, none];
                Fixed { a, b, fs, na: 1, n: 2, w: 2.0 * h, k: (h, nz, d) }
            }
            Cutter::Round(f, r) => {
                let (x, y, _) = g.local(f.o);
                let l = libm::hypot(x, y);
                let (a, b) = dir(x, y, l);
                let fs = [Form::new(r + l - mj, -mn, 0.0), Form::new(r - l + mj, mn, 0.0), Form::new(mj + l - r, mn, 0.0), Form::new(mj + l + r, mn, 0.0)];
                Fixed { a, b, fs, na: 2, n: 4, w: 4.0 * l, k: (l, r, 0.0) }
            }
        };
        if self.side == 0 {
            for f in &mut f.fs {
                if let Some((z1, z2)) = f.zeros {
                    f.ends = (libm::fabs(near(z1, self.lo) - self.lo) < 1e-9, libm::fabs(near(z2, self.hi) - self.hi) < 1e-9);
                }
            }
        }
        f
    }

    /// v at t and dv/dt.
    fn run(&self, t: f64) -> (f64, f64) {
        let (s, t) = if self.back { (-1.0, -t) } else { (1.0, t) };
        if self.side != 0 {
            return (t, s);
        }
        ((self.lo + self.hi) * 0.5 + self.half() * libm::sin(t), s * self.half() * libm::cos(t))
    }

    /// X, Y and their derivatives at t (module doc).
    fn roots(&self, k: &Fixed, t: f64) -> [(f64, f64); 2] {
        let (v, v1) = self.run(t);
        let (t, s) = if self.back { (-t, -1.0) } else { (t, 1.0) };
        let mut out = [(1.0, 0.0), (1.0, 0.0)];
        for (i, f) in k.fs[..k.n].iter().enumerate() {
            let x = &mut out[(i >= k.na) as usize];
            let Some((z1, z2)) = f.zeros else {
                let r = libm::sqrt(f.at(v).max(0.0));
                times(x, (r, if r > 0.0 { f.slope(v) * v1 / (2.0 * r) } else { 0.0 }));
                continue;
            };
            times(x, (libm::sqrt(2.0 * f.d), 0.0));
            for (end, y, gap, way) in [(f.ends.0, (t + FRAC_PI_2) * 0.5, wrap(v - z1), 1.0), (f.ends.1, (FRAC_PI_2 - t) * 0.5, wrap(z2 - v), -1.0)] {
                if end {
                    let (sy, cy, h) = (libm::sin(y), libm::cos(y), self.half());
                    let (c, c1) = sinc(h * sy * sy);
                    let q = libm::sqrt((h * c).max(0.0));
                    let q1 = if q > 1e-12 { h * c1 * h * sy * cy * way * s / (2.0 * q) } else { 0.0 };
                    times(x, (q * sy, q1 * sy + q * cy * 0.5 * way * s));
                } else {
                    let r = libm::sqrt(libm::sin(gap * 0.5).max(0.0));
                    times(x, (r, if r > 1e-12 { libm::cos(gap * 0.5) * way * v1 / (4.0 * r) } else { 0.0 }));
                }
            }
        }
        if self.side < 0 {
            out[0] = (-out[0].0, -out[0].1);
        }
        out
    }

    /// The angle from u0 at t, without a jump over any turn, and its derivative.
    fn theta(&self, k: &Fixed, t: f64) -> (f64, f64) {
        let [x, y] = self.roots(k, t);
        let (lo, hi) = (|r: core::ops::Range<usize>| k.fs[r].iter().any(|f| f.ends.0), |r: core::ops::Range<usize>| k.fs[r].iter().any(|f| f.ends.1));
        let s = if self.back { -t } else { t };
        let base = match (lo(0..k.na), hi(0..k.na)) {
            (true, false) if self.side == 0 => Some((s + FRAC_PI_2) * 0.5),
            (false, true) => Some((FRAC_PI_2 - s) * 0.5),
            _ => None,
        };
        let half = match base {
            Some(b) => {
                let (sb, cb) = (libm::sin(b), libm::cos(b));
                b + libm::atan2(x.0 * cb - y.0 * sb, x.0 * sb + y.0 * cb)
            }
            // Y may change sign and X not (both ends opposite u0), or the other way.
            None if hi(k.na..k.n) => FRAC_PI_2 - libm::atan2(y.0, x.0),
            None => libm::atan2(x.0, y.0),
        };
        (2.0 * half, 2.0 * (x.1 * y.0 - x.0 * y.1) / (x.0 * x.0 + y.0 * y.0))
    }

    fn place(&self, k: &Fixed, v: f64, c: f64, s: f64) -> Vec3 {
        self.g.o + (k.a * c + k.b * s) * (self.major + self.minor * libm::cos(v)) + self.g.z * (self.minor * libm::sin(v))
    }

    /// The point and dP/dt at t.
    fn eval_at(&self, k: &Fixed, t: f64) -> (Vec3, Vec3) {
        let (v, v1) = self.run(t);
        let [x, y] = self.roots(k, t);
        let w = x.0 * x.0 + y.0 * y.0;
        // cos and sin of twice the half-angle: no trigonometry of u at all.
        let (c, s) = ((y.0 * y.0 - x.0 * x.0) / w, 2.0 * x.0 * y.0 / w);
        let th = 2.0 * (x.1 * y.0 - x.0 * y.1) / w;
        let (cv, sv) = (libm::cos(v), libm::sin(v));
        let e = k.a * c + k.b * s;
        let d = (k.b * c - k.a * s) * ((self.major + self.minor * cv) * th) + (self.g.z * cv - e * sv) * (self.minor * v1);
        (self.place(k, v, c, s), d)
    }

    pub fn eval(&self, t: f64) -> (Vec3, Vec3) {
        self.eval_at(&self.fixed(), t)
    }

    pub fn point(&self, t: f64) -> Vec3 {
        self.eval(t).0
    }

    /// The parameter near which the curve stands at tube angle v on the side `s` of its turn.
    fn at_v(&self, v: f64, other: bool) -> f64 {
        let t = if self.side != 0 {
            v
        } else {
            let mid = (self.lo + self.hi) * 0.5;
            let a = libm::asin(((near(v, mid) - mid) / self.half()).clamp(-1.0, 1.0));
            if other { PI - a } else { a }
        };
        if self.back { -t } else { t }
    }

    fn param_at(&self, k: &Fixed, p: Vec3) -> f64 {
        let v = Surface::Torus { f: self.g, major: self.major, minor: self.minor }.uv_raw(p).1;
        let settle = |mut t: f64| {
            for _ in 0..4 {
                let (q, d) = self.eval_at(k, t);
                let l = d.dot(d);
                if l > 0.0 {
                    t += (p - q).dot(d) / l;
                }
            }
            (self.eval_at(k, t).0.dist(p), t)
        };
        let one = settle(self.at_v(v, false));
        wrap(if self.side != 0 {
            one.1
        } else {
            let two = settle(self.at_v(v, true));
            if two.0 < one.0 { two.1 } else { one.1 }
        })
    }

    /// The parameter of a point on (or near) the curve, in [0, 2 pi).
    pub fn param(&self, p: Vec3) -> f64 {
        self.param_at(&self.fixed(), p)
    }

    /// THE parameter range of the arc from `p0` to `p1` along rising t, spelled as [`crate::CylCyl::range`] spells it.
    pub fn range(&self, p0: Vec3, p1: Vec3, closed: bool, tol: Tol) -> (f64, f64) {
        let k = self.fixed();
        let ang = |p: Vec3| {
            let t = self.param_at(&k, p);
            if t > PI { t - TAU } else { t }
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

    /// The distance from a point to the curve near it.
    pub fn dist(&self, p: Vec3) -> f64 {
        let k = self.fixed();
        self.eval_at(&k, self.param_at(&k, p)).0.dist(p)
    }

    /// The distance from a point to the arc [t0, t1].
    pub fn arc_dist(&self, t0: f64, t1: f64, p: Vec3) -> f64 {
        let k = self.fixed();
        let at = |t: f64| self.eval_at(&k, t).0.dist(p);
        let t = t0 + wrap(self.param_at(&k, p) - t0);
        let ends = at(t0).min(at(t1));
        if t <= t1 { at(t).min(ends) } else { ends }
    }

    /// The places, as complex t, where the curve is not smooth (module doc): a form's zero that is no end of the run, or an end's a turn
    /// on; the ring's own axis.
    fn rough(&self, k: &Fixed) -> Vec<(f64, f64)> {
        let mut vs: Vec<(f64, f64, bool)> = Vec::new();
        for f in &k.fs[..k.n] {
            match f.zeros {
                Some((z1, z2)) => vs.extend([(z1, 0.0, f.ends.0), (z2, 0.0, f.ends.1)]),
                None if f.d > 0.0 => {
                    let at = libm::atan2(f.q, f.p) + if f.c > 0.0 { PI } else { 0.0 };
                    vs.push((at, libm::acosh((libm::fabs(f.c) / f.d).max(1.0)), false));
                }
                None => {}
            }
        }
        let x = self.major / self.minor;
        if x >= 1.0 { vs.push((PI, libm::acosh(x), false)) } else { vs.extend([(libm::acos(-x), 0.0, false), (-libm::acos(-x), 0.0, false)]) }
        let sign = if self.back { -1.0 } else { 1.0 };
        if self.side != 0 {
            return vs.into_iter().map(|(a, b, _)| (sign * a, b)).collect();
        }
        let (mid, h) = ((self.lo + self.hi) * 0.5, self.half());
        let mut out = Vec::new();
        for (a, b, end) in vs {
            let a = near(a, mid);
            for turn in [-TAU, 0.0, TAU] {
                let (x, y) = ((a + turn - mid) / h, b / h);
                if end && libm::fabs(libm::fabs(x) - 1.0) < 1e-8 {
                    continue; // the run's own end: smooth there
                }
                // sin t = x + i y.
                let ch = ((libm::hypot(x + 1.0, y) + libm::hypot(x - 1.0, y)) * 0.5).max(1.0);
                let re = libm::asin((x / ch).clamp(-1.0, 1.0));
                out.extend([(sign * re, libm::acosh(ch)), (sign * (PI - re), libm::acosh(ch))]);
            }
        }
        out
    }

    /// How far the arc [t0, t1] stays from every such place.
    fn clear(rough: &[(f64, f64)], t0: f64, t1: f64) -> f64 {
        let (mid, half) = ((t0 + t1) * 0.5, libm::fabs(t1 - t0) * 0.5);
        rough.iter().map(|r| libm::hypot((libm::fabs(near(r.0, mid) - mid) - half).max(0.0), r.1)).fold(f64::INFINITY, f64::min)
    }

    /// [ta, tb] (either order) in pieces a 16-point Gauss rule takes: 1.6 times as long as the nearest rough place is far, as
    /// [`crate::CylCyl::piece`], an eighth of a turn at most.
    pub fn pieces(&self, ta: f64, tb: f64) -> Vec<(f64, f64)> {
        let rough = self.rough(&self.fixed());
        let mut out = Vec::new();
        for (a, b) in crate::quad::pieces(ta, tb, FRAC_PI_4) {
            let mut todo = alloc::vec![(a, b)];
            while let Some((a, b)) = todo.pop() {
                let w = libm::fabs(b - a);
                if w > 1.6 * TorusCut::clear(&rough, a, b) && w > 1e-3 {
                    let m = (a + b) * 0.5;
                    todo.extend([(m, b), (a, m)]);
                } else {
                    out.push((a, b));
                }
            }
        }
        out
    }

    /// WHERE IT CROSSES ITSELF, or comes within [`PINCH`] of it (module doc): the parameters, each with its refusal, whose figures are the
    /// distance of the flat from the ring's centre, or of the round cut's nearer or farther side from its axis.
    pub fn crossings(&self) -> Vec<(f64, Refusal)> {
        let k = self.fixed();
        let (mj, mn, slack) = (self.major, self.minor, self.minor * PINCH);
        let mut out = Vec::new();
        for (i, f) in k.fs[..k.n].iter().enumerate() {
            let gap = libm::fabs(f.c) - f.d;
            // Positive all round but for the place: the other kind is a cut that only grazes the ring.
            if f.c <= 0.0 || libm::fabs(gap) > slack * (1.0 - 1e-6) {
                continue;
            }
            let at = libm::atan2(f.q, f.p) + PI;
            // BALL-FACE-POLE (SR1933): on a ball only where the cut's far side just reaches its widest place; the others lie on the half with no curve.
            if mj == 0.0 {
                if i == 0 {
                    out.extend([(self.at_v(at, false), Refusal::Unsupported(WIDEST)), (self.at_v(at, true), Refusal::Unsupported(WIDEST))]);
                }
                continue;
            }
            let d = match self.by {
                Cutter::Flat(_) => mj * k.k.0 - mn,
                Cutter::Round(..) if i == 0 => mj + mn,
                Cutter::Round(..) => mj - mn,
            };
            let said = Refusal::CrossesItself { under: (d - slack).max(0.0), over: d + slack };
            out.extend([(self.at_v(at, false), said.clone()), (self.at_v(at, true), said)]);
        }
        out
    }

    /// A bound on |dP/dt| over [t0, t1], infinite where the arc runs through a rough place: v moves at most half the run a unit of t, each
    /// factor of X and Y and its slope are bounded on the stretch of v that leaves, and u' = 2 (X' Y - X Y') / (X^2 + Y^2).
    pub fn speed(&self, t0: f64, t1: f64) -> f64 {
        let k = self.fixed();
        let h = if self.side == 0 { self.half() } else { 1.0 };
        let (v, dv) = (self.run((t0 + t1) * 0.5).0, h * libm::fabs(t1 - t0) * 0.5);
        let least = |x: f64| libm::sin((x - dv).clamp(0.0, TAU) * 0.5).min(libm::sin((x + dv).clamp(0.0, TAU) * 0.5)).max(0.0);
        let mut top = [(1.0, 0.0), (1.0, 0.0)];
        for (i, f) in k.fs[..k.n].iter().enumerate() {
            let x = &mut top[(i >= k.na) as usize];
            let Some((z1, z2)) = f.zeros else {
                let low = f.at(v) - f.d * dv;
                times(x, (libm::sqrt(f.c + f.d), if low > 0.0 { f.d * h / (2.0 * libm::sqrt(low)) } else { f64::INFINITY }));
                continue;
            };
            times(x, (libm::sqrt(2.0 * f.d), 0.0));
            for (end, gap) in [(f.ends.0, wrap(v - z1)), (f.ends.1, wrap(z2 - v))] {
                if end {
                    // sqrt(h sinc) falls as its argument, half the gap, grows; |sinc'| < 0.44.
                    let q = libm::sqrt(h * sinc(((gap + dv) * 0.5).min(PI)).0.max(0.0));
                    times(x, (libm::sqrt(h), 0.5 * libm::sqrt(h) + if q > 0.0 { 0.11 * h * h / q } else { f64::INFINITY }));
                } else {
                    let s = libm::sqrt(least(gap));
                    times(x, (1.0, if s > 0.0 { h / (4.0 * s) } else { f64::INFINITY }));
                }
            }
        }
        let far = near(PI, v);
        let rho = self.major + self.minor * if libm::fabs(far - v) <= dv { -1.0 } else { libm::cos(v - dv).min(libm::cos(v + dv)) };
        if !(rho > 0.0) {
            return f64::INFINITY;
        }
        let turn = 2.0 * (top[0].1 * top[1].0 + top[0].0 * top[1].1) / (k.w * rho);
        let s = libm::hypot(self.minor * h, (self.major + self.minor) * turn);
        if s.is_nan() { f64::INFINITY } else { s }
    }

    /// The largest |d2P/dt2| on [t0, t1], read off dP/dt at the ends of ever so short steps, sampled as [`crate::ConeCyl::bend`] samples.
    pub fn bend(&self, t0: f64, t1: f64) -> f64 {
        const D: f64 = 1e-4;
        let k = self.fixed();
        let at = |t: f64| ((self.eval_at(&k, t + D).1 - self.eval_at(&k, t - D).1) * (0.5 / D)).mag();
        let mut top = self.minor;
        for (a, b) in self.pieces(t0, t1) {
            top = (0..=8).map(|i| at(a + (b - a) * i as f64 / 8.0)).fold(top, f64::max);
        }
        top
    }

    /// The torus and the other surface.
    pub fn surfaces(&self) -> [Surface; 2] {
        let ring = if self.major == 0.0 { Surface::Sphere { f: self.g, r: self.minor } } else { Surface::Torus { f: self.g, major: self.major, minor: self.minor } };
        [ring, match self.by {
            Cutter::Flat(f) => Surface::Plane { f },
            Cutter::Round(f, r) => Surface::Cylinder { f, r },
        }]
    }

    /// The same points run the other way.
    pub fn turned(&self) -> TorusCut {
        TorusCut { back: !self.back, ..*self }
    }

    /// The curve in a face of one of its two surfaces, `fr` that face's own frame: the ring's when its axis lies nearer that frame's.
    pub fn on(&self, fr: &Frame) -> On {
        let off = |g: &Frame| {
            let d = fr.o - g.o;
            (d - g.z * d.dot(g.z)).mag()
        };
        let ring = match self.by {
            Cutter::Flat(_) => true,
            Cutter::Round(f, _) => off(&self.g) < off(&f),
        };
        On { c: *self, k: self.fixed(), fr: *fr, ring, sigma: if fr.z.dot(self.g.z) > 0.0 { 1.0 } else { -1.0 } }
    }
}

/// The sections of a torus and a flat, or a round cut parallel to its axis (module doc). The caller has taken out the flat square to the
/// axis and the cylinder about it.
pub fn sections(g: &Frame, major: f64, minor: f64, by: Cutter, tol: Tol) -> Result<Vec<Curve>, Refusal> {
    let c = TorusCut { g: *g, major, minor, by, lo: -PI, hi: PI, side: 1, back: false, lift: 0.0 };
    if let Cutter::Flat(p) = by {
        // A flat that holds the axis meets the ring in its own two meridian circles.
        let d = p.z.dot(p.o - g.o);
        if libm::fabs(p.z.dot(g.z)) <= tol.ang && libm::fabs(d) <= tol.lin {
            let t = Frame::new(g.o, p.z, g.z)?;
            return Ok([1.0, -1.0].iter().map(|s| Curve::Circle { f: Frame { o: g.o + t.y * (major * s), x: t.y * *s, y: t.x, z: (t.y * *s).cross(t.x) }, r: minor }).collect());
        }
    }
    let k = c.fixed();
    let fs = &k.fs[..k.n];
    if fs.iter().any(|f| f.zeros.is_none() && f.c < 0.0) {
        return Ok(Vec::new());
    }
    let all = |v: f64| fs.iter().all(|f| f.at(v) > 0.0);
    let mut zs: Vec<f64> = fs.iter().filter_map(|f| f.zeros).flat_map(|z| [wrap(z.0), wrap(z.1)]).collect();
    zs.sort_by(f64::total_cmp);
    let up = |c: TorusCut| Curve::Torus(Box::new(c));
    if zs.is_empty() {
        return Ok(alloc::vec![up(c), up(TorusCut { side: -1, ..c })]);
    }
    let mut out = Vec::new();
    for (i, &a) in zs.iter().enumerate() {
        let b = if i + 1 < zs.len() { zs[i + 1] } else { zs[0] + TAU };
        if !(b > a) || !all((a + b) * 0.5) {
            continue;
        }
        // A cut no deeper than Tol.lin only touches the ring.
        let h = (b - a) * 0.5;
        if minor * h * h * 0.5 <= tol.lin {
            let kind = if let Cutter::Flat(_) = by { SurfaceKind::Plane } else { SurfaceKind::Cylinder };
            return Err(Refusal::Undecided { a: kind, b: if major == 0.0 { SurfaceKind::Sphere } else { SurfaceKind::Torus }, why: geom_core::Undecided::Tangent });
        }
        let turn = TAU * libm::round((a + b) * 0.5 / TAU);
        out.push(up(TorusCut { lo: a - turn, hi: b - turn, side: 0, ..c }));
    }
    Ok(out)
}

/// A [`TorusCut`] read in the (u, v) of a face on its ring or on its cylinder.
#[derive(Clone, Copy, Debug)]
pub struct On {
    c: TorusCut,
    k: Fixed,
    fr: Frame,
    ring: bool,
    sigma: f64,
}

impl On {
    fn xy(&self, t: f64) -> (f64, f64) {
        let (x, y, _) = self.fr.local(self.c.eval_at(&self.k, t).0);
        (x, y)
    }

    /// The u gained from `ta` to `t`: on the cylinder the angle between the two directions, in steps too short to hide half a turn.
    pub fn du(&self, ta: f64, t: f64) -> f64 {
        if self.ring {
            return self.sigma * (self.c.theta(&self.k, t).0 - self.c.theta(&self.k, ta).0);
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
        if self.ring { self.sigma * self.c.run(t).0 + self.c.lift } else { self.fr.local(self.c.eval_at(&self.k, t).0).2 }
    }

    /// du/dt and dv/dt.
    pub fn speed(&self, t: f64) -> (f64, f64) {
        if self.ring {
            return (self.sigma * self.c.theta(&self.k, t).1, self.sigma * self.c.run(t).1);
        }
        let (p, d) = self.c.eval_at(&self.k, t);
        let (x, y, _) = self.fr.local(p);
        let (dx, dy) = (d.dot(self.fr.x), d.dot(self.fr.y));
        ((x * dy - y * dx) / (x * x + y * y), d.dot(self.fr.z))
    }

    /// The tube angles v at which a form is zero.
    fn zeros(f: Form) -> Vec<f64> {
        f.zeros.map_or(Vec::new(), |z| alloc::vec![z.0, z.1])
    }

    /// The parameters (any turn) where the curve has the absolute angle `u` in the face's frame.
    fn at_u(&self, u: f64) -> Vec<f64> {
        let w = self.fr.x * libm::cos(u) + self.fr.y * libm::sin(u);
        let (c, k) = (&self.c, &self.k);
        let (mj, mn) = (c.major, c.minor);
        // Every (v, cos, sin) the ring has over that angle.
        let mut hits: Vec<(f64, f64, f64)> = Vec::new();
        let at_rho = |rho: f64, cs: f64, sn: f64, hits: &mut Vec<(f64, f64, f64)>| {
            if rho > 0.0 {
                hits.extend(On::zeros(Form::new(mj - rho, mn, 0.0)).into_iter().map(|v| (v, cs, sn)));
            }
        };
        match c.by {
            _ if self.ring => {
                let (cs, sn) = (w.dot(k.a), w.dot(k.b));
                match c.by {
                    Cutter::Flat(_) => {
                        let (h, nz, d) = k.k;
                        hits.extend(On::zeros(Form::new(mj * h * cs - d, mn * h * cs, nz * mn)).into_iter().map(|v| (v, cs, sn)));
                    }
                    Cutter::Round(..) => {
                        let (l, r, _) = k.k;
                        let q = r * r - l * l * sn * sn;
                        if q > 0.0 {
                            [1.0, -1.0].iter().for_each(|s| at_rho(l * cs + s * libm::sqrt(q), cs, sn, &mut hits));
                        }
                    }
                }
            }
            Cutter::Flat(_) => {}
            Cutter::Round(_, r) => {
                let (x, y) = (k.k.0 + r * w.dot(k.a), r * w.dot(k.b));
                let rho = libm::hypot(x, y);
                at_rho(rho, x / rho, y / rho, &mut hits);
            }
        }
        let mut out = Vec::new();
        for (v, cs, sn) in hits {
            if mj + mn * libm::cos(v) <= 0.0 {
                continue;
            }
            let p = c.place(k, v, cs, sn);
            let t = c.param_at(k, p);
            if c.eval_at(k, t).0.dist(p) <= 1e-9 * (mj + mn) {
                out.push(t);
            }
        }
        out
    }

    /// Every crossing (t, v) of the arc between `ta` and `tb` (either order) with the line of absolute angle `u`.
    pub fn cross_u(&self, ta: f64, tb: f64, u: f64) -> Vec<(f64, f64)> {
        let (lo, hi) = (ta.min(tb), ta.max(tb));
        self.at_u(u).into_iter().map(|t| lo + wrap(t - lo)).filter(|&t| t < hi).map(|t| (t, self.v(t))).collect()
    }

    /// The parameters where the curve stands at each of the tube angles.
    fn stands(&self, vs: &[f64]) -> Vec<f64> {
        let c = &self.c;
        let mut out = Vec::new();
        for &v in vs {
            if c.side != 0 {
                out.push(c.at_v(v, false));
            } else if libm::fabs(near(v, (c.lo + c.hi) * 0.5) - (c.lo + c.hi) * 0.5) < c.half() {
                out.extend([c.at_v(v, false), c.at_v(v, true)]);
            }
        }
        out
    }

    /// The parameters where u turns back: on the ring where G has an extreme, on the cylinder where the ring's own radius does.
    pub fn turns(&self) -> Vec<f64> {
        let (mj, mn) = (self.c.major, self.c.minor);
        let mut vs: Vec<f64> = Vec::new();
        match self.c.by {
            Cutter::Flat(_) => {
                let (_, nz, d) = self.k.k;
                vs = On::zeros(Form::new(-nz * mn, -nz * mj, d));
            }
            Cutter::Round(..) => {
                vs.extend([0.0, PI]);
                let (l, r, _) = self.k.k;
                if self.ring && l > r {
                    vs.extend(On::zeros(Form::new(mj - libm::sqrt((l - r) * (l + r)), mn, 0.0)));
                }
            }
        }
        self.stands(&vs)
    }

    /// The outward direction of the face's surface about its axis at t.
    pub fn out(&self, t: f64) -> Vec3 {
        let (x, y) = self.xy(t);
        (self.fr.x * x + self.fr.y * y) * (1.0 / libm::hypot(x, y))
    }

    /// The least and greatest v on [t0, t1]: the ends, the run's own two ends, and on the cylinder the tube's top and bottom.
    pub fn v_range(&self, t0: f64, t1: f64) -> (f64, f64) {
        let mut ts = if self.c.side == 0 { alloc::vec![FRAC_PI_2, -FRAC_PI_2] } else { Vec::new() };
        if !self.ring {
            ts.extend(self.stands(&[FRAC_PI_2, -FRAC_PI_2]));
        }
        let ts = ts.into_iter().map(|t| t0 + wrap(t - t0)).filter(|t| *t < t1);
        ts.chain([t0, t1]).map(|t| self.v(t)).fold((f64::INFINITY, f64::NEG_INFINITY), |m, v| (m.0.min(v), m.1.max(v)))
    }
}

/// An arc of a flat's section, from `start` over `sweep`, seen in a frame `f` of that flat: a planar face's boundary (build.rs `Seg2`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seen {
    pub c: TorusCut,
    pub f: Frame,
    pub start: f64,
    pub sweep: f64,
}

impl Seen {
    fn flat(&self, d: Vec3) -> Vec2 {
        Vec2::new(d.dot(self.f.x), d.dot(self.f.y))
    }
    fn up(&self, q: Vec2) -> Vec3 {
        self.f.o + self.f.x * q.x + self.f.y * q.y
    }
    pub fn at(&self, t: f64) -> Vec2 {
        self.flat(self.c.point(t) - self.f.o)
    }
    /// RIM-OPENED (LEDGER SR1752): the signed bend at the start, left positive. A flat's section of a surface bends by the surface's own bend
    /// along it over the sine between the two (Meusnier); the torus's is 1 / m about the tube and cos v / rho about the axis. None
    /// where the flat touches the torus.
    pub(crate) fn bend(&self) -> Option<f64> {
        let (p, d) = self.c.eval(self.start);
        let way = (d * self.sweep.signum()).normalize().ok()?;
        let g = &self.c.g;
        let (x, y, z) = g.local(p);
        let rho = libm::hypot(x, y);
        let (cv, sv) = ((rho - self.c.major) / self.c.minor, z / self.c.minor);
        let (out, about) = ((g.x * x + g.y * y) * (1.0 / rho), (g.y * x - g.x * y) * (1.0 / rho));
        let normal = out * cv + g.z * sv;
        let (a, b) = (way.dot(about), way.dot(g.z * cv - out * sv));
        let across = self.f.z.cross(way).dot(normal);
        (libm::fabs(across) > 1e-6).then(|| -(a * a * cv / rho + b * b / self.c.minor) / across)
    }
    /// The way it runs at t.
    pub fn way(&self, t: f64) -> Vec2 {
        self.flat(self.c.eval(t).1) * self.sweep.signum()
    }
    fn range(&self) -> (f64, f64) {
        (self.start.min(self.start + self.sweep), self.start.max(self.start + self.sweep))
    }
    pub fn dist(&self, q: Vec2) -> f64 {
        let (t0, t1) = self.range();
        self.c.arc_dist(t0, t1, self.up(q))
    }
    /// About its length: sixteen chords.
    pub fn len(&self) -> f64 {
        let at = |i: i32| self.c.point(self.start + self.sweep * i as f64 / 16.0);
        (0..16).map(|i| at(i).dist(at(i + 1))).sum()
    }
    /// Its share of a loop's signed area: half of the integral of q x dq.
    pub fn area_term(&self) -> f64 {
        let k = self.c.fixed();
        let mut a = 0.0;
        for (t0, t1) in self.c.pieces(self.start, self.start + self.sweep) {
            for (t, w) in crate::quad::nodes16(t0, t1) {
                let (p, d) = self.c.eval_at(&k, t);
                a += w * 0.5 * self.flat(p - self.f.o).cross(self.flat(d));
            }
        }
        a
    }
    /// As `Seg2::mapped`.
    pub fn mapped(&self, o: Vec2, ex: Vec2, ey: Vec2) -> Seen {
        let v = |e: Vec2| self.f.x * e.x + self.f.y * e.y;
        Seen { f: Frame { o: self.up(o), x: v(ex), y: v(ey), z: v(ex).cross(v(ey)) }, ..*self }
    }
    /// classify.rs `ray_hits` for this arc: where the ray meets the torus (geom_core's `line_revolution`), the ones that lie on the arc.
    pub fn ray(&self, q: Vec2, d: Vec2, tol: Tol, out: &mut Vec<f64>) -> bool {
        let ring = self.c.surfaces()[0];
        let (o, w) = (self.up(q), self.f.x * d.x + self.f.y * d.y);
        let (Ok(l), Some(rev)) = (Line::new(o, w), ring.revolution()) else { return false };
        let LineRevolution::Hits(hits) = line_revolution(&l, &rev, tol) else { return false };
        let (t0, t1) = self.range();
        let (a, b) = (self.c.point(t0), self.c.point(t1));
        let mut clean = true;
        for (s, touch) in hits {
            if s <= -tol.lin {
                continue;
            }
            let p = o + l.dir * s;
            let end = p.dist(a) <= tol.lin || p.dist(b) <= tol.lin;
            let on = end || self.c.arc_dist(t0, t1, p) <= tol.lin;
            if s <= tol.lin || touch {
                clean &= !on;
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

/// How the section `c` meets the surface `s`, through the curves `c`'s own flat or cylinder and `s` have (lines and circles) against the
/// ring: the parameters, each `true` where they only touch; `None` where those curves have no closed form against it; `Some(None)` where
/// `c` lies on `s`.
pub(crate) fn meets(c: &TorusCut, s: &Surface, tol: Tol) -> Result<Option<Option<Vec<(f64, bool)>>>, Refusal> {
    use crate::surface::{Intersection, intersect};
    if (0..9).all(|i| s.distance(c.point(TAU * i as f64 / 9.0)) <= tol.lin) {
        return Ok(Some(None));
    }
    let [ring, by] = c.surfaces();
    let cs = match (s, intersect(&by, s, tol)) {
        (Surface::Plane { .. } | Surface::Cylinder { .. }, Ok(Intersection::Curves(cs))) => cs,
        (Surface::Plane { .. } | Surface::Cylinder { .. }, Ok(Intersection::Empty)) => Vec::new(),
        _ => return Ok(None),
    };
    let k = c.fixed();
    let mut out = Vec::new();
    for m in cs {
        let Some(hits) = pierces(&m, &ring, tol)? else { return Ok(None) };
        for (t, touch) in hits.into_iter().flatten() {
            let p = m.point(t);
            let at = c.param_at(&k, p);
            if c.eval_at(&k, at).0.dist(p) <= tol.lin {
                out.push((at, touch));
            }
        }
    }
    Ok(Some(Some(out)))
}

/// How a line or a circle meets a torus, answered as [`meets`]: a line by geom_core's `line_revolution`; a circle square to the axis meets
/// the two circles the ring has at its height; any other circle lies on it or is not answered.
pub(crate) fn pierces(c: &Curve, s: &Surface, tol: Tol) -> Result<Option<Option<Vec<(f64, bool)>>>, Refusal> {
    if let Surface::Sphere { .. } = s {
        return crate::boolean::on_ball(c, s, tol);
    }
    let Surface::Torus { f, major, minor } = *s else { return Ok(None) };
    match c {
        Curve::Line { o, dir } => {
            let rev = s.revolution().ok_or(Refusal::BadRef { what: "a torus with no ring" })?;
            let LineRevolution::Hits(h) = line_revolution(&Line::new(*o, *dir)?, &rev, tol) else { return Ok(None) };
            // A ring narrower than its tube: geom_core's also has its inside, which no face has.
            Ok(Some(Some(h.into_iter().filter(|h| s.distance(*o + *dir * h.0) <= tol.lin).collect())))
        }
        Curve::Circle { f: cf, r } => {
            if (0..9).all(|i| s.distance(c.point(TAU * i as f64 / 9.0)) <= tol.lin) {
                return Ok(Some(None));
            }
            if cf.z.cross(f.z).mag() > tol.ang {
                return Ok(None);
            }
            let z = f.local(cf.o).2;
            let (cx, cy, _) = cf.local(f.o + f.z * z);
            let mut out = Vec::new();
            if libm::fabs(z) < minor + tol.lin {
                let h = libm::sqrt(((minor - z) * (minor + z)).max(0.0));
                // Within Tol of the tube's top the two are one, and the circle runs along it.
                let flat = minor - libm::fabs(z) <= tol.lin;
                for rho in [major + h, major - h] {
                    if rho <= tol.lin {
                        continue;
                    }
                    use geom_core::{Circle2, CircleCircle, circle_circle2};
                    let own = Circle2::new(Vec2::new(0.0, 0.0), *r)?;
                    let ang = |q: Vec2| libm::atan2(q.y, q.x);
                    match circle_circle2(&own, &Circle2::new(Vec2::new(cx, cy), rho)?, tol) {
                        CircleCircle::Two(p, q) => out.extend([(ang(p), flat), (ang(q), flat)]),
                        CircleCircle::Tangent(p) => out.push((ang(p), true)),
                        _ => {}
                    }
                }
            }
            Ok(Some(Some(out)))
        }
        _ => Ok(None),
    }
}
