//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's section of a torus and a cylinder that leans to its axis (SLANTED-ROUND, LEDGER SR1813): the
//! edge where a hole drilled at a slant crosses a rounded edge or runs into a pipe's bend. Square to the ring it is spoke.rs's, along it torcut.rs's.
//!
//! The cylinder has frame `f`, radius `r`, its axis along d = f.z; the torus frame `g`, ring radius M, tube radius m. One point per angle t about the
//! cylinder's axis:
//!
//!   P(t) = B(t) + s(t) d,   B(t) = f.o + r (f.x cos t + f.y sin t),
//!
//! s a root of the ring's quartic along that ruling. There is no formula for it that keeps its figures, and none is needed: geom_core's
//! `line_revolution` tells the roots apart, and Newton on the distance to the tube settles the one asked for, to rounding ([`Lean::place`]; one that
//! does not settle is no point at all). Its slopes are exact then, N the ring's outward normal at P and II the ring's own bending there:
//!
//!   s' = -N . B' / (N . d),   s'' = -(N . B'' + II(P', P')) / (N . d).
//!
//! WHICH ROOT. Along a ruling the places where it goes into the ring (N . d < 0) and comes out of it take turns, two of each at most. A curve is the
//! first or the last place in, or out. It is the same root all along while |N . d| keeps off nothing, which is [`SLOPE`] here.
//!
//! WHERE IT IS TAKEN. A hole wider than the rounding it crosses has rulings that miss the ring, so a curve is a stretch [lo, hi] of t that runs a little
//! past the ring's face at both ends, or the whole turn. [`sections`] shows, by halving the face's own box as bool/near.rs does, that no part of the
//! face within reach of the cylinder is grazed; finds the stretches from [`TURN`] rulings; and takes each only where s(t) is smooth enough for the
//! 16-point rule ([`Lean::pieces`]). A sliver of a section between two of those rulings would be missed, and the boolean, whose edges cross it, then does
//! not close and refuses: nothing is guessed.

use crate::Refusal;
use crate::curve::{Curve, Frame};
use crate::surface::Surface;
use crate::topo::{Face, UvBox};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, PI, TAU};
use geom_core::{Line, LineRevolution, Tol, Vec3, line_revolution};

/// The least |N . d|, the sine of the angle at which a ruling goes through the ring's face: under three degrees the edge is a graze, its place along the
/// ruling twenty times as uncertain as the ring itself.
pub const SLOPE: f64 = 0.05;

/// Rulings tried once round.
const TURN: usize = 720;

/// How far past the face a stretch runs at most, in rulings.
const PAST: f64 = 10.0;

/// The most pieces a curve is integrated in, and how much of it, as a part of the ring and the hole together, the last terms of a piece may hold: over
/// the least |N . d| there, by which a place along a ruling is less sure than the ring itself.
const MOST: usize = 64;
const LEFT_OUT: f64 = 1e-13;

/// A slanted cut that grazes the ring's face, or whose edge turns too sharply to be followed.
pub const GRAZES: &str = "a round hole or bar runs nearly along the rounded edge or the bend it crosses, within 3 degrees of it: give it a steeper slant, make it \
                          square, or keep it clear of the rounding";

/// The section (module doc).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lean {
    /// The cylinder: its axis is f.z and t is the angle about it from f.x.
    pub f: Frame,
    pub r: f64,
    /// The torus as [`Surface::Torus`] writes it.
    pub g: Frame,
    pub major: f64,
    pub minor: f64,
    /// Where the ruling goes into the ring, or comes out of it; the first such place along f.z, or the last.
    pub enters: bool,
    pub first: bool,
    /// The stretch of t, a whole turn where the curve is closed.
    pub lo: f64,
    pub hi: f64,
    /// The middle of what the curve covers about the ring and about its tube, from g.x and from the outer side.
    u0: f64,
    v0: f64,
    /// The least |N . d| met, and how much of the way to a touch a piece may take ([`Lean::pieces`]).
    least: f64,
    fine: f64,
    /// Whole turns added to v in a face's (u, v) ([`crate::section::Section::own`]); 0 in an edge.
    pub lift: f64,
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

/// A point of the ring: its outward normal, the way up its tube, the sine and cosine about the tube, and its distance from the ring's axis.
struct Spot {
    n: Vec3,
    up: Vec3,
    round: Vec3,
    cos: f64,
    rho: f64,
    gap: f64,
}

fn spot(g: &Frame, major: f64, minor: f64, p: Vec3) -> Spot {
    let (a, b, z) = g.local(p);
    let rho = libm::hypot(a, b);
    let e = (g.x * a + g.y * b) * (1.0 / rho);
    let c = rho - major;
    let q = libm::hypot(c, z);
    Spot { n: (e * c + g.z * z) * (1.0 / q), up: (g.z * c - e * z) * (1.0 / q), round: g.z.cross(e), cos: c / q, rho, gap: q - minor }
}

/// The two surfaces and which root.
#[derive(Clone, Copy)]
struct Of {
    f: Frame,
    r: f64,
    g: Frame,
    major: f64,
    minor: f64,
}

impl Of {
    fn base(&self, t: f64) -> Vec3 {
        self.f.o + (self.f.x * libm::cos(t) + self.f.y * libm::sin(t)) * self.r
    }

    /// The places the ruling at t goes in (or comes out), in order, each settled: s and N . d. A touch is neither.
    fn roots(&self, t: f64, enters: bool) -> Vec<(f64, f64)> {
        let b = self.base(t);
        let ring = Surface::Torus { f: self.g, major: self.major, minor: self.minor };
        let (Some(rev), Ok(l)) = (ring.revolution(), Line::new(b, self.f.z)) else { return Vec::new() };
        let LineRevolution::Hits(h) = line_revolution(&l, &rev, Tol::DEFAULT) else { return Vec::new() };
        h.into_iter()
            .filter(|h| !h.1)
            .filter_map(|(s, _)| self.settle(b, s))
            .filter(|x| (x.1 < 0.0) == enters)
            .collect()
    }

    /// Newton on the distance to the tube, from a root the quartic gave: at most six steps, `None` when it does not settle to rounding.
    fn settle(&self, b: Vec3, mut s: f64) -> Option<(f64, f64)> {
        let size = self.major + self.minor + self.r;
        for _ in 0..6 {
            let at = spot(&self.g, self.major, self.minor, b + self.f.z * s);
            let slope = at.n.dot(self.f.z);
            if libm::fabs(at.gap) <= 4e-16 * size {
                return Some((s, slope));
            }
            if libm::fabs(slope) < 1e-6 {
                return None;
            }
            s -= at.gap / slope;
        }
        let at = spot(&self.g, self.major, self.minor, b + self.f.z * s);
        (libm::fabs(at.gap) <= 4e-15 * size).then(|| (s, at.n.dot(self.f.z)))
    }

    /// How far t may go, at least, before the ruling whose root is `at` (s, N . d) only touches the tube: along it the distance to the tube is
    /// phi s + k s^2 / 2, k the ring's bend that way, so it touches phi^2 / 2k further out, and a turn of t moves it by r at most.
    fn clear(&self, t: f64, at: (f64, f64)) -> f64 {
        let x = spot(&self.g, self.major, self.minor, self.base(t) + self.f.z * at.0);
        let (a, w) = (self.f.z.dot(x.up), self.f.z.dot(x.round));
        let k = libm::fabs(a * a / self.minor + w * w * x.cos / x.rho);
        at.1 * at.1 / (2.0 * k * self.r).max(1e-300)
    }

    fn root(&self, t: f64, enters: bool, first: bool) -> Option<(f64, f64)> {
        let r = self.roots(t, enters);
        if first { r.first().copied() } else { r.last().copied() }
    }
}

impl Lean {
    fn of(&self) -> Of {
        Of { f: self.f, r: self.r, g: self.g, major: self.major, minor: self.minor }
    }

    pub fn closed(&self) -> bool {
        self.hi - self.lo >= TAU - 1e-12
    }

    /// The point, dP/dt and d2P/dt2 at t. Past the ends of the stretch there may be none: infinitely far away, which no test takes for a point.
    pub fn eval(&self, t: f64) -> (Vec3, Vec3, Vec3) {
        let of = self.of();
        let Some((s, slope)) = of.root(t, self.enters, self.first) else {
            let far = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            return (far, far, far);
        };
        let d = self.f.z;
        let p = of.base(t) + d * s;
        let at = spot(&self.g, self.major, self.minor, p);
        let out = self.f.x * libm::cos(t) + self.f.y * libm::sin(t);
        let (b1, b2) = ((self.f.y * libm::cos(t) - self.f.x * libm::sin(t)) * self.r, out * -self.r);
        let p1 = b1 - d * (at.n.dot(b1) / slope);
        let (a, w) = (p1.dot(at.up), p1.dot(at.round));
        let bends = a * a / self.minor + w * w * at.cos / at.rho;
        (p, p1, b2 - d * ((at.n.dot(b2) + bends) / slope))
    }

    pub fn point(&self, t: f64) -> Vec3 {
        self.eval(t).0
    }

    /// The parameter of a point on (or near) the curve, in [lo, lo + 2 pi).
    pub fn param(&self, p: Vec3) -> f64 {
        let (x, y, _) = self.f.local(p);
        self.lo + wrap(libm::atan2(y, x) - self.lo)
    }

    /// THE parameter range of the arc from `p0` to `p1` along rising t, spelled as [`crate::CylCyl::range`] spells it.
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

    /// `t` at the turn the stretch has it, and no farther than its ends.
    fn within(&self, t: f64) -> f64 {
        if self.closed() {
            return t;
        }
        let (t, past) = (self.lo + wrap(t - self.lo), PI + (self.hi - self.lo) * 0.5);
        if t <= self.hi { t } else if t - self.lo > past { self.lo } else { self.hi }
    }

    /// The distance from a point to the curve near it: from the point's own angle, moved along the tangent until it settles.
    pub fn dist(&self, p: Vec3) -> f64 {
        let mut t = self.within(self.param(p));
        for _ in 0..4 {
            let (q, d, _) = self.eval(t);
            t = self.within(t + (p - q).dot(d) / d.dot(d));
        }
        self.point(t).dist(p)
    }

    /// The distance from a point to the arc [t0, t1].
    pub fn arc_dist(&self, t0: f64, t1: f64, p: Vec3) -> f64 {
        let t = t0 + wrap(self.param(p) - t0);
        let ends = self.point(t0).dist(p).min(self.point(t1).dist(p));
        if t <= t1 { self.dist(p).min(ends) } else { ends }
    }

    /// [ta, tb] (either order) in pieces a 16-point Gauss rule takes: each halved until it is no longer than `fine` times the way to the nearest place
    /// where the ruling only touches the tube (1.6, as [`crate::CylCyl::piece`] has it, or a part of that), by the least of its ends and middle ([`Of::clear`]). Few, though short beside such a
    /// place. [`Lean::build`] tries them on the whole stretch.
    pub fn pieces(&self, ta: f64, tb: f64) -> Vec<(f64, f64)> {
        let clear = |t: f64| self.of().root(self.within(t), self.enters, self.first).map_or(0.0, |x| self.of().clear(t, x));
        let mut out = Vec::new();
        let mut todo = alloc::vec![(ta, tb, clear(ta), clear(tb))];
        while let Some((a, b, ca, cb)) = todo.pop() {
            let (m, long) = ((a + b) * 0.5, libm::fabs(b - a));
            let cm = clear(m);
            if long <= FRAC_PI_4 + 1e-12 && long <= self.fine * ca.min(cb).min(cm) || long <= 1e-4 {
                out.push((a, b));
            } else {
                todo.push((m, b, cm, cb));
                todo.push((a, m, ca, cm));
            }
        }
        out
    }

    /// Places along [t0, t1], both ends and three in each piece.
    fn marks(&self, t0: f64, t1: f64) -> Vec<f64> {
        let mut out: Vec<f64> = self.pieces(t0, t1).into_iter().flat_map(|(a, b)| (0..4).map(move |i| a + (b - a) * i as f64 * 0.25)).collect();
        out.push(t1);
        out
    }

    /// A bound on |dP/dt|: across the ruling r, along it r / |N . d|, whose least was met on places a small part of a piece apart (a tenth allowed).
    pub fn speed(&self) -> f64 {
        libm::hypot(self.r, self.r / (0.9 * self.least))
    }

    /// The largest |d2P/dt2| on [t0, t1], sampled as [`crate::ConeCyl::bend`] samples it.
    pub fn bend(&self, t0: f64, t1: f64) -> f64 {
        self.marks(t0, t1).into_iter().map(|t| self.eval(t).2.mag()).fold(self.r, f64::max)
    }

    /// The cylinder and the torus.
    pub fn surfaces(&self) -> [Surface; 2] {
        [Surface::Cylinder { f: self.f, r: self.r }, Surface::Torus { f: self.g, major: self.major, minor: self.minor }]
    }

    /// The same points run the other way: the cylinder in the frame turned over, so what went in comes out and the first is the last.
    pub fn turned(&self) -> Lean {
        let f = Frame { o: self.f.o, x: self.f.x, y: -self.f.y, z: -self.f.z };
        Lean { f, enters: !self.enters, first: !self.first, lo: -self.hi, hi: -self.lo, ..*self }
    }

    pub(crate) fn lifted(&self, by: f64) -> Lean {
        Lean { lift: self.lift + by, ..*self }
    }

    /// The curve with both its surfaces moved by a rigid motion.
    pub fn moved(&self, f: Frame, g: Frame) -> Lean {
        Lean { f, g, ..*self }
    }

    /// And reflected, both frames' z run back (motion.rs `flip_z`): the same angles, the rulings and the tube run the other way.
    pub fn reflected(&self, f: Frame, g: Frame) -> Lean {
        Lean { f, g, enters: !self.enters, first: !self.first, v0: -self.v0, ..*self }
    }

    /// The curve in a face of one of its two surfaces, `fr` that face's own frame (which may run the other way). Told apart by the axis each has: the
    /// two may lean by any angle, so the nearer way is the face's.
    pub fn on(&self, fr: &Frame) -> On {
        let off = |z: Vec3| fr.z.cross(z).mag();
        let small = off(self.f.z) < off(self.g.z);
        let along = if small { self.f.z } else { self.g.z };
        On { c: *self, fr: *fr, small, sigma: if fr.z.dot(along) > 0.0 { 1.0 } else { -1.0 } }
    }

    /// The angle about the ring and about its tube at p, each at the turn nearest the curve's own middle.
    fn angles(&self, p: Vec3) -> (f64, f64) {
        let (a, b, z) = self.g.local(p);
        let near = |x: f64, m: f64| m + libm::remainder(x - m, TAU);
        (near(libm::atan2(b, a), self.u0), near(libm::atan2(z, libm::hypot(a, b) - self.major), self.v0))
    }

    /// Each piece at the zeros of a Chebyshev polynomial, the places put in `all`: the last of its series says how much of the curve the rule leaves
    /// out. A jump from one root to another leaves a series that falls off as 1 / k. False where some is left out; `None` where the ruling grazes the ring,
    /// or has no such place.
    fn tried(&mut self, pieces: &[(f64, f64)], all: &mut Vec<Vec3>) -> Option<bool> {
        const N: usize = 17;
        let of = self.of();
        let size = of.major + of.minor + of.r;
        all.clear();
        for &(a, b) in pieces {
            let (mut s, mut flat) = ([0.0; N], 1.0f64);
            for (j, x) in s.iter_mut().enumerate() {
                let t = a + (b - a) * 0.5 * (1.0 - libm::cos(PI * (j as f64 + 0.5) / N as f64));
                let (at, slope) = of.root(t, self.enters, self.first)?;
                if libm::fabs(slope) < SLOPE {
                    return None;
                }
                flat = flat.min(libm::fabs(slope));
                self.least = self.least.min(flat);
                *x = at;
                all.push(of.base(t) + of.f.z * at);
            }
            for k in N - 3..N {
                let w: f64 = (0..N).map(|j| s[j] * libm::cos(PI * k as f64 * (j as f64 + 0.5) / N as f64)).sum::<f64>() * 2.0 / N as f64;
                if libm::fabs(w) > LEFT_OUT * size / flat {
                    return Some(false);
                }
            }
        }
        Some(true)
    }

    /// The curve on the stretch [lo, hi], or `None` where it is not smooth, not one root all along, or goes round the ring or its tube (module doc).
    fn build(of: Of, enters: bool, first: bool, lo: f64, hi: f64) -> Option<Lean> {
        let mut c = Lean { f: of.f, r: of.r, g: of.g, major: of.major, minor: of.minor, enters, first, lo, hi, u0: 0.0, v0: 0.0, least: 1.0, fine: 1.6, lift: 0.0 };
        let mut all: Vec<Vec3> = Vec::new();
        loop {
            let pieces = c.pieces(lo, hi);
            if pieces.len() > MOST {
                return None;
            }
            if c.tried(&pieces, &mut all)? {
                break;
            }
            c.fine *= 0.5;
        }
        // What it covers about the ring and its tube, followed from place to place.
        let ang = |p: &Vec3| {
            let (a, b, z) = of.g.local(*p);
            [libm::atan2(b, a), libm::atan2(z, libm::hypot(a, b) - of.major)]
        };
        let start = ang(all.first()?);
        let (mut at, mut lows, mut highs) = (start, start, start);
        for p in all.iter().skip(1).chain(if c.closed() { all.first() } else { None }) {
            let x = ang(p);
            for i in 0..2 {
                at[i] += libm::remainder(x[i] - at[i], TAU);
                (lows[i], highs[i]) = (lows[i].min(at[i]), highs[i].max(at[i]));
            }
        }
        let whole = (0..2).any(|i| highs[i] - lows[i] > TAU - 0.2 || c.closed() && libm::fabs(at[i] - start[i]) > 1.0);
        (c.u0, c.v0) = ((lows[0] + highs[0]) * 0.5, (lows[1] + highs[1]) * 0.5);
        (!whole).then_some(c)
    }

    /// The curve through places on both surfaces, in order along it, as a file gives them (step_core): its root read off the first, its stretch off all.
    pub fn through(cyl: &Surface, ring: &Surface, pts: &[Vec3]) -> Option<Lean> {
        let of = of(cyl, ring)?;
        let ang = |p: Vec3| {
            let (x, y, _) = of.f.local(p);
            libm::atan2(y, x)
        };
        let first = *pts.first()?;
        let (t0, enters) = (ang(first), spot(&of.g, of.major, of.minor, first).n.dot(of.f.z) < 0.0);
        let s0 = (first - of.f.o).dot(of.f.z);
        let (mut at, mut lo, mut hi) = (t0, t0, t0);
        for p in &pts[1..] {
            at += libm::remainder(ang(*p) - at, TAU);
            (lo, hi) = (lo.min(at), hi.max(at));
        }
        let near = |way: bool| of.root(t0, enters, way).map_or(f64::INFINITY, |r| libm::fabs(r.0 - s0));
        for way in if near(true) <= near(false) { [true, false] } else { [false, true] } {
            let on = |c: &Lean| pts.iter().map(|p| c.dist(*p)).fold(0.0, f64::max) <= 1e-3;
            if let Some(c) = Lean::build(of, enters, way, 0.0, TAU).filter(|c| on(c)) {
                return Some(c);
            }
            for k in (0..8).rev() {
                let e = 1e-4 * k as f64;
                if let Some(c) = Lean::build(of, enters, way, lo - e, (hi + e).min(lo - e + TAU)).filter(|c| on(c)) {
                    return Some(c);
                }
            }
        }
        None
    }
}

fn of(a: &Surface, b: &Surface) -> Option<Of> {
    match (a, b) {
        (Surface::Cylinder { f, r }, Surface::Torus { f: g, major, minor }) | (Surface::Torus { f: g, major, minor }, Surface::Cylinder { f, r }) => Some(Of { f: *f, r: *r, g: *g, major: *major, minor: *minor }),
        _ => None,
    }
}

/// Whether two surfaces are a torus and a cylinder that leans to its axis: neither along it nor square to it.
pub fn leans(a: &Surface, b: &Surface, tol: Tol) -> bool {
    of(a, b).is_some_and(|x| libm::fabs(x.f.z.dot(x.g.z)) > tol.ang && x.f.z.cross(x.g.z).mag() > tol.ang)
}

/// The angle `a` at a turn that puts it in [lo, hi] give or take `e`.
fn inside(a: f64, lo: f64, hi: f64, e: f64) -> bool {
    lo - e + wrap(a - (lo - e)) <= hi + e
}

/// The sections of a ring's face and a leaning cylinder's (module doc), or [`GRAZES`].
pub fn sections(a: &Face, b: &Face, tol: Tol) -> Result<Vec<Curve>, Refusal> {
    let lost = Refusal::Unsupported("trimmed curved face");
    let (ring, round) = if matches!(a.surface, Surface::Torus { .. }) { (a, b) } else { (b, a) };
    let (Some(of), Some(uv), Some(wall)) = (of(&a.surface, &b.surface), ring.uv, round.uv) else { return Err(lost) };
    let signs = signs(&of, &ring.surface, &uv, &wall, tol)?;
    let step = TAU / TURN as f64;
    let mut out = Vec::new();
    for enters in [true, false] {
        if !signs[usize::from(!enters)] {
            continue;
        }
        // The place the ruling at t has on both faces, at the end asked for; and whether it is the other end's too.
        let held = |t: f64, first: bool| -> Option<bool> {
            let roots = of.roots(t, enters);
            let s = if first { roots.first() } else { roots.last() }?.0;
            let (u, v) = ring.surface.uv_raw(of.base(t) + of.f.z * s);
            let on = inside(u, uv.u0, uv.u1, 1e-9) && inside(v, uv.v0, uv.v1, 1e-9) && s >= wall.v0 - tol.lin && s <= wall.v1 + tol.lin;
            on.then_some(roots.len() == 1)
        };
        let mut done = alloc::vec![false; TURN];
        for first in [true, false] {
            // Not those taken already as the first, where it is the last as well.
            let seen: Vec<bool> = (0..TURN).map(|i| held(i as f64 * step, first).is_some_and(|both| first || !(both && done[i]))).collect();
            if first {
                done.clone_from(&seen);
            }
            let Some(gap) = (0..TURN).find(|&i| !seen[i]) else {
                out.push(Lean::build(of, enters, first, 0.0, TAU).ok_or(Refusal::Unsupported(GRAZES))?);
                continue;
            };
            let mut runs: Vec<(f64, f64)> = Vec::new();
            let mut k = 1;
            while k < TURN {
                let from = k;
                while seen[(gap + k) % TURN] {
                    k += 1;
                }
                if k > from {
                    runs.push(((gap + from) as f64 * step, (gap + k - 1) as f64 * step));
                }
                k += 1;
            }
            // Each run on to where the curve leaves the face, by halving, and past it a part of the way to where the ruling would only touch the tube; not
            // half way to the next run.
            let past = |t: f64, way: f64| -> Option<f64> {
                let (mut a, mut b) = (t, t + step * way);
                for _ in 0..50 {
                    let m = (a + b) * 0.5;
                    if held(m, first).is_some() { a = m } else { b = m }
                }
                let at = of.root(a, enters, first)?;
                Some(a + way * (of.clear(a, at) * 0.25).min(step * PAST))
            };
            for (i, &(lo, hi)) in runs.iter().enumerate() {
                let n = runs.len();
                let (back, on) = (if i == 0 { runs[n - 1].1 - TAU } else { runs[i - 1].1 }, if i + 1 == n { runs[0].0 + TAU } else { runs[i + 1].0 });
                let (Some(a), Some(b)) = (past(lo, -1.0), past(hi, 1.0)) else { return Err(Refusal::Unsupported(GRAZES)) };
                out.push(Lean::build(of, enters, first, a.max((lo + back) * 0.5), b.min((hi + on) * 0.5)).ok_or(Refusal::Unsupported(GRAZES))?);
            }
        }
    }
    Ok(out.into_iter().map(|c| Curve::Lean(Box::new(c))).collect())
}

/// Which ways rulings go through the part of the ring's face within reach of the cylinder's: in, out; or [`GRAZES`]. The face's box halved until each
/// piece keeps off the cylinder (it moves by at most its reach), or is small against the hole and the tube and its normal, which turns by at most the
/// piece's own angles, keeps N . d past [`SLOPE`] to one side.
fn signs(of: &Of, ring: &Surface, uv: &UvBox, wall: &UvBox, tol: Tol) -> Result<[bool; 2], Refusal> {
    let small = of.r.min(of.minor) / 16.0;
    let mut out = [false; 2];
    let mut todo = alloc::vec![*uv];
    let mut left = 1usize << 18;
    while let Some(c) = todo.pop() {
        left -= 1;
        if left == 0 {
            return Err(Refusal::Unsupported(GRAZES));
        }
        let (hu, hv) = ((c.u1 - c.u0) * 0.5, (c.v1 - c.v0) * 0.5);
        let (um, vm) = ((c.u0 + c.u1) * 0.5, (c.v0 + c.v1) * 0.5);
        let reach = hv * of.minor + hu * (of.major + of.minor);
        let p = ring.point(um, vm);
        let (x, y, s) = of.f.local(p);
        if libm::fabs(libm::hypot(x, y) - of.r) > reach + tol.lin || s < wall.v0 - reach - tol.lin || s > wall.v1 + reach + tol.lin {
            continue;
        }
        let (slope, turn) = (spot(&of.g, of.major, of.minor, p).n.dot(of.f.z), hu + hv);
        if reach <= small {
            if libm::fabs(slope) - turn >= SLOPE {
                out[usize::from(slope > 0.0)] = true;
                continue;
            }
            // Flat, but perhaps clear of the cylinder: halved until it is, or is as good as on it.
            if reach <= small / 4096.0 {
                return Err(Refusal::Unsupported(GRAZES));
            }
        }
        if hu * (of.major + of.minor) > hv * of.minor {
            todo.extend([UvBox { u1: um, ..c }, UvBox { u0: um, ..c }]);
        } else {
            todo.extend([UvBox { v1: vm, ..c }, UvBox { v0: vm, ..c }]);
        }
    }
    Ok(out)
}

/// How the section `c` meets the surface `s`, answered as `torcut::meets`: it lies on it, or it is not known.
pub(crate) fn lies_on(c: &Lean, s: &Surface, tol: Tol) -> bool {
    (0..9).all(|i| s.distance(c.point(c.lo + (c.hi - c.lo) * (i as f64 + 0.5) / 9.0)) <= tol.lin)
}

/// A [`Lean`] read in the (u, v) of a face on its cylinder or its torus.
#[derive(Clone, Copy, Debug)]
pub struct On {
    c: Lean,
    fr: Frame,
    small: bool,
    sigma: f64,
}

impl On {
    /// The u gained from `ta` to `t`.
    pub fn du(&self, ta: f64, t: f64) -> f64 {
        self.sigma * if self.small { t - ta } else { self.c.angles(self.c.point(t)).0 - self.c.angles(self.c.point(ta)).0 }
    }

    pub fn v(&self, t: f64) -> f64 {
        let p = self.c.point(t);
        if self.small { self.fr.local(p).2 } else { self.sigma * self.c.angles(p).1 + self.c.lift }
    }

    /// du/dt and dv/dt.
    pub fn speed(&self, t: f64) -> (f64, f64) {
        let (p, d, _) = self.c.eval(t);
        if self.small {
            return (self.sigma, d.dot(self.fr.z));
        }
        let at = spot(&self.c.g, self.c.major, self.c.minor, p);
        (self.sigma * d.dot(at.round) / at.rho, self.sigma * d.dot(at.up) / self.c.minor)
    }

    /// Where `f` changes sign on [a, b], halved to rounding.
    fn halve(mut a: f64, mut b: f64, f: impl Fn(f64) -> f64) -> f64 {
        let up = f(a) > 0.0;
        for _ in 0..60 {
            let m = (a + b) * 0.5;
            if (f(m) > 0.0) == up { a = m } else { b = m }
        }
        (a + b) * 0.5
    }

    /// The parameters where u turns back: none on the cylinder; on the ring where its slope changes sign, looked for a quarter of a piece apart.
    pub fn turns(&self) -> Vec<f64> {
        if self.small {
            return Vec::new();
        }
        let (lo, hi) = (self.c.lo, self.c.hi);
        let marks = self.c.marks(lo, hi);
        let n = marks.len() - 1;
        let at = |i: usize| marks[i];
        let slope = |t: f64| self.speed(t).0;
        // Once round, the last place is the first to the bit: a turning that stands there is counted once.
        let up: Vec<bool> = (0..=n).map(|i| slope(at(if self.c.closed() { i % n } else { i })) > 0.0).collect();
        (0..n).filter(|&i| up[i] != up[i + 1]).map(|i| On::halve(at(i), at(i + 1), slope)).collect()
    }

    /// The parameters where the curve has the absolute angle `u` in the face's frame: on the ring one on each stretch between its turnings that reaches it.
    fn at_u(&self, u: f64) -> Vec<f64> {
        let w = self.fr.x * libm::cos(u) + self.fr.y * libm::sin(u);
        let c = &self.c;
        if self.small {
            return alloc::vec![c.param(self.fr.o + w * c.r)];
        }
        let want = c.u0 + libm::remainder(libm::atan2(w.dot(c.g.y), w.dot(c.g.x)) - c.u0, TAU);
        let mut ends = self.turns();
        if c.closed() {
            let Some(&t) = ends.first() else { return Vec::new() };
            ends.push(t + TAU);
        } else {
            ends.insert(0, c.lo);
            ends.push(c.hi);
        }
        let off = |t: f64| c.angles(c.point(t)).0 - want;
        ends.windows(2).filter(|w| (off(w[0]) > 0.0) != (off(w[1]) > 0.0)).map(|w| On::halve(w[0], w[1], off)).collect()
    }

    /// Every crossing (t, v) of the arc between `ta` and `tb` (either order) with the line of absolute angle `u`.
    pub fn cross_u(&self, ta: f64, tb: f64, u: f64) -> Vec<(f64, f64)> {
        let (lo, hi) = (ta.min(tb), ta.max(tb));
        self.at_u(u).into_iter().map(|t| lo + wrap(t - lo)).filter(|&t| t < hi).map(|t| (t, self.v(t))).collect()
    }

    /// The outward direction of the face's surface about its axis at t.
    pub fn out(&self, t: f64) -> Vec3 {
        let (x, y, _) = self.fr.local(self.c.point(t));
        (self.fr.x * x + self.fr.y * y) * (1.0 / libm::hypot(x, y))
    }

    /// The least and greatest v on [t0, t1], as [`crate::cylcyl::On::v_range`].
    pub fn v_range(&self, t0: f64, t1: f64) -> (f64, f64) {
        let marks = self.c.marks(t0, t1);
        let n = marks.len() - 1;
        let at = |i: usize| marks[i];
        let slope = |t: f64| self.speed(t).1;
        let mut out = (self.v(t0).min(self.v(t1)), self.v(t0).max(self.v(t1)));
        for i in (0..n).filter(|&i| (slope(at(i)) > 0.0) != (slope(at(i + 1)) > 0.0)) {
            let v = self.v(On::halve(at(i), at(i + 1), slope));
            out = (out.0.min(v), out.1.max(v));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cylinder nearly along a ring, some of whose rulings pass over the near side of the tube and go in at the far one: "the first place in" jumps there
    /// from one side of the ring to the other. A piece across the jump is told from a smooth one; so is one with no jump taken whole.
    #[test]
    fn a_jump_from_root_to_root_is_seen() {
        let a = 0.17f64;
        let d = Vec3::new(-libm::cos(a), 0.0, -libm::sin(a));
        let f = Frame::new(Vec3::new(12.0, 0.0, 3.2) - d * 20.0, d, Vec3::Y).unwrap();
        let of = Of { f, r: 1.5, g: Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), major: 9.0, minor: 3.0 };
        let at = |t: f64| of.root(t, true, true).map(|x| x.0);
        let step = 1e-4;
        let jump = (0..62_000).map(|i| i as f64 * step).find(|&t| matches!((at(t), at(t + step)), (Some(x), Some(y)) if libm::fabs(x - y) > 3.0)).expect("it jumps");
        let mut c = Lean { f, r: of.r, g: of.g, major: 9.0, minor: 3.0, enters: true, first: true, lo: 0.0, hi: TAU, u0: 0.0, v0: 0.0, least: 1.0, fine: 1.6, lift: 0.0 };
        let mut all = Vec::new();
        for (back, on) in [(0.20, 0.17), (0.31, 0.05)] {
            assert_eq!(c.tried(&[(jump - back, jump + on)], &mut all), Some(false), "{back} before it and {on} after");
        }
        assert_eq!(c.tried(&[(jump - 0.03, jump + 0.02)], &mut all), None, "close about it a place already grazes");
        assert_eq!(c.tried(&[(jump + 0.6, jump + 0.9)], &mut all), Some(true), "beside it");
        // A ruling that passes over the whole ring has no place, wherever Newton starts: none is given, not the last one tried.
        let over = Vec3::new(0.0, 0.0, 5.0);
        let flat = Of { f: Frame::new(over, Vec3::X, Vec3::Y).unwrap(), ..of };
        for s in [-14.0, -11.0, -7.0, 0.3, 8.0, 9.5, 13.0] {
            assert_eq!(flat.settle(over, s), None, "from {s}");
        }
        assert!(Lean::build(of, true, true, 0.0, TAU).is_none() && Lean::build(of, true, true, jump - 0.2, jump + 0.2).is_none());
    }
}
