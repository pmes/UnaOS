//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's section of a cone and a cylinder walked round the CONE (HALF-ROUND-KEY, LEDGER SR1936): the seat of a
//! half-round key on a tapered shaft, where the disc cutter does not pass through the taper and conecyl.rs, which walks round the cylinder, has no curve.
//!
//! It is a [`ConeCyl`] with a stretch (`span`). One point per angle t about the cone's axis g.z, on the cone's own straight line there:
//!
//!   P(t) = g.o + (r0 + k h) w(t) + h g.z,   w(t) = g.x cos t + g.y sin t,
//!
//! h the height where that line meets the cylinder. Across the cylinder's axis, with c = g.o - f.o + r0 w and m = k w + g.z, each less its part along f.z:
//!
//!   A h^2 + 2 B h + C = 0,   A = |m|^2,   B = c . m,   C = |c|^2 - r^2,   D = B^2 - A C = r^2 |m|^2 - (c x m)^2,
//!
//! `far` the larger h. With k = 0 it is cylcyl.rs's formula. Exact, evaluated to rounding; A is a square and near 1 for a taper that is no needle.
//!
//! D is a wave of four turns in t. The curve is taken where D > 0, on one stretch between two of its zeros, where the two branches meet, and only to where the root is
//! [`AT_END`] of its largest, a chosen bound: [`faced`] offers it where one of the two faces ends before that, as cylcyl.rs's does. The integral's pieces keep every
//! zero of D, real or not, off the rule's ellipse by the wave's own Taylor bound ([`pieces`]). A stretch too short to be met by a
//! [`TURN`]th of a turn is known by the same ([`settled`]), and then nothing is offered.

use crate::conecyl::ConeCyl;
use crate::curve::{Curve, Frame};
use crate::surface::Surface;
use crate::topo::Face;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, TAU};
use geom_core::{Tol, Vec3};

/// The least root taken, as a part of the largest on the stretch: 0.045, what cylcyl.rs `AT_SIDE` comes to.
pub const AT_END: f64 = 0.045;

/// Angles tried once round for the stretches.
const TURN: usize = 720;

/// Everything at t, with its first and second derivative.
struct At {
    w: [Vec3; 3],
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    disc: f64,
}

fn at(s: &ConeCyl, t: f64) -> At {
    let z = s.f.z;
    let flat = |v: Vec3| v - z * v.dot(z);
    let (ct, st) = (libm::cos(t), libm::sin(t));
    let w = s.g.x * ct + s.g.y * st;
    let w1 = s.g.y * ct - s.g.x * st;
    let wf = [flat(w), flat(w1), flat(w) * -1.0];
    let c0 = flat(s.g.o - s.f.o) + wf[0] * s.r0;
    let m0 = wf[0] * s.k + flat(s.g.z);
    let c = [c0, wf[1] * s.r0, wf[2] * s.r0];
    let m = [m0, wf[1] * s.k, wf[2] * s.k];
    let prod = |p: &[Vec3; 3], q: &[Vec3; 3]| [p[0].dot(q[0]), p[1].dot(q[0]) + p[0].dot(q[1]), p[2].dot(q[0]) + 2.0 * p[1].dot(q[1]) + p[0].dot(q[2])];
    let cc = prod(&c, &c);
    let a = prod(&m, &m);
    let x = c0.cross(m0).dot(z);
    let am = libm::sqrt(a[0]);
    At { w: [w, w1, w * -1.0], a, b: prod(&c, &m), c: [cc[0] - s.r * s.r, cc[1], cc[2]], disc: (s.r * am - libm::fabs(x)) * (s.r * am + libm::fabs(x)) }
}

/// P, dP/dt and d2P/dt2 at t.
pub fn eval(s: &ConeCyl, t: f64) -> (Vec3, Vec3, Vec3) {
    let q = at(s, t);
    let root = libm::sqrt(q.disc.max(0.0));
    let sw = if s.far { root } else { -root };
    // The two roots' product is C / A: the one that would cancel is taken from the other.
    let h = if q.b[0] * sw <= 0.0 { (sw - q.b[0]) / q.a[0] } else { q.c[0] / (-q.b[0] - sw) };
    let h1 = -(q.a[1] * h * h + 2.0 * q.b[1] * h + q.c[1]) / (2.0 * sw);
    let h2 = -(q.a[2] * h * h + 4.0 * q.a[1] * h * h1 + 2.0 * q.a[0] * h1 * h1 + 2.0 * q.b[2] * h + 4.0 * q.b[1] * h1 + q.c[2]) / (2.0 * sw);
    let (rho, r1, r2) = (s.r0 + s.k * h, s.k * h1, s.k * h2);
    let z = s.g.z;
    (s.g.o + q.w[0] * rho + z * h, q.w[0] * r1 + q.w[1] * rho + z * h1, q.w[0] * r2 + q.w[1] * (2.0 * r1) + q.w[2] * rho + z * h2)
}

/// D and its derivatives to the fourth, a trigonometric polynomial of four turns read off nine samples: its terms' sizes, 0 to 4 turns, and the terms.
fn wave(s: &ConeCyl) -> [(f64, f64); 5] {
    let d: Vec<f64> = (0..9).map(|i| at(s, TAU * i as f64 / 9.0).disc).collect();
    let mut out = [(0.0, 0.0); 5];
    for (n, x) in out.iter_mut().enumerate() {
        let e = if n == 0 { 1.0 / 9.0 } else { 2.0 / 9.0 };
        for (i, v) in d.iter().enumerate() {
            let a = TAU * (n * i % 9) as f64 / 9.0;
            x.0 += e * v * libm::cos(a);
            x.1 += e * v * libm::sin(a);
        }
    }
    out
}

/// [ta, tb] (either order) in pieces a 16-point Gauss rule takes: no zero of D within 1.6 half-lengths of a piece's middle, real or not, which keeps the rule's
/// ellipse at 2.85 as [`crate::CylCyl::piece`] does. D moves there by at most the sum of |D's j-th term's slope| y^j / j!, and beyond the sixth by its terms' sizes.
pub fn pieces(s: &ConeCyl, ta: f64, tb: f64) -> Vec<(f64, f64)> {
    let k = wave(s);
    let clear = |m: f64, h: f64| {
        let y = 1.6 * h;
        let (mut sum, mut f) = (0.0, 1.0);
        for j in 1..=6 {
            f *= y / j as f64;
            // The j-th derivative at m.
            let d: f64 = (1..5).map(|n| {
                let (c, s) = (libm::cos(n as f64 * m), libm::sin(n as f64 * m));
                let (a, b) = k[n];
                libm::pow(n as f64, j as f64) * match j % 4 { 1 => b * c - a * s, 2 => -a * c - b * s, 3 => a * s - b * c, _ => a * c + b * s }
            }).sum();
            sum += libm::fabs(d) * f;
        }
        // What is left of the series, by exp.
        let tail: f64 = (1..5).map(|n| {
            let x = n as f64 * y;
            libm::hypot(k[n].0, k[n].1) * libm::pow(x, 7.0) / 5040.0 * libm::exp(x)
        }).sum();
        sum + tail < at(s, m).disc
    };
    let mut todo = alloc::vec![(ta, tb, 0)];
    let mut out = Vec::new();
    while let Some((x, y, n)) = todo.pop() {
        let (m, h) = ((x + y) * 0.5, libm::fabs(y - x) * 0.5);
        if n < 40 && (h > FRAC_PI_4 * 0.5 || !clear(m, h)) {
            todo.extend([(m, y, n + 1), (x, m, n + 1)]);
        } else {
            out.push((x, y));
        }
    }
    out
}

/// The parameter of a point on (or near) the curve: its angle about the cone, on the stretch's own turn and no farther than its ends.
pub fn param(s: &ConeCyl, (lo, hi): (f64, f64), p: Vec3) -> f64 {
    let (x, y, _) = s.g.local(p);
    let m = (lo + hi) * 0.5;
    (m + libm::remainder(libm::atan2(y, x) - m, TAU)).clamp(lo, hi)
}

/// A bound on |dP/dt| over [t0, t1], sampled so finely that half as much again covers what lies between: the curve's own pieces, eight in each.
pub fn speed(s: &ConeCyl, t0: f64, t1: f64) -> f64 {
    let (lo, hi) = s.span.unwrap_or((t0, t1));
    let (a, b) = (t0.max(lo), t1.min(hi));
    pieces(s, a, b).into_iter().flat_map(|(x, y)| (0..=8).map(move |i| x + (y - x) * i as f64 / 8.0)).map(|t| eval(s, t).1.mag()).fold(0.0, f64::max) * 1.5
}

/// Whether D keeps one sign between every two neighbours of the [`TURN`] tries that show one, by the most its bend can be: else a sliver of a section, or a gap in one,
/// stands between two tries and nothing is offered.
fn settled(s: &ConeCyl) -> bool {
    let k = wave(s);
    let bend: f64 = (1..5).map(|n| (n * n) as f64 * libm::hypot(k[n].0, k[n].1)).sum();
    let d = |t: f64| at(s, t).disc;
    (0..TURN).all(|i| {
        let mut todo = alloc::vec![(TAU * i as f64 / TURN as f64, TAU * (i + 1) as f64 / TURN as f64, 0)];
        let on = d(todo[0].0) > 0.0;
        if on != (d(todo[0].1) > 0.0) {
            return true; // an end, which `stretches` finds
        }
        while let Some((a, b, n)) = todo.pop() {
            let m = (a + b) * 0.5;
            let (x, y, z) = (d(a), d(b), d(m));
            if (z > 0.0) != on || n > 30 {
                return false;
            }
            // Between two places D leaves the line that joins them by at most bend (b - a)^2 / 8.
            if libm::fabs(x).min(libm::fabs(y)) > bend * (b - a) * (b - a) / 8.0 {
                continue;
            }
            todo.extend([(a, m, n + 1), (m, b, n + 1)]);
        }
        true
    })
}

/// The stretches where D > 0, each as its two ends.
fn stretches(s: &ConeCyl) -> Vec<(f64, f64)> {
    let d = |t: f64| at(s, t).disc;
    let t = |i: usize| TAU * i as f64 / TURN as f64;
    let up: Vec<bool> = (0..TURN).map(|i| d(t(i)) > 0.0).collect();
    let edge = |i: usize| {
        let (mut a, mut b, on) = (t(i), t(i + 1), up[i]);
        for _ in 0..60 {
            let m = (a + b) * 0.5;
            if (d(m) > 0.0) == on { a = m } else { b = m }
        }
        (a + b) * 0.5
    };
    let mut out = Vec::new();
    for i in 0..TURN {
        if !up[i] && up[(i + 1) % TURN] {
            let end = (i + 1..i + 1 + TURN).find(|&j| up[j % TURN] && !up[(j + 1) % TURN]);
            if let Some(j) = end {
                let b = edge(j % TURN) + if j >= TURN { TAU } else { 0.0 };
                out.push((edge(i), b));
            }
        }
    }
    out
}

/// The curves of a cone and a cylinder walked round the cone: each stretch's lower branch, with the stretch's true ends.
fn walks(f: &Frame, r: f64, g: &Frame, r0: f64, k: f64) -> Vec<(ConeCyl, (f64, f64))> {
    let c = ConeCyl { f: *f, r, g: *g, r0, k, far: false, span: Some((0.0, TAU)) };
    let mut out = Vec::new();
    if !settled(&c) {
        return out;
    }
    for (lo, hi) in stretches(&c) {
        let n = 64;
        let top = (1..n).map(|i| at(&c, lo + (hi - lo) * i as f64 / n as f64).disc).fold(0.0, f64::max);
        // A cut no deeper than the tolerance, that root squared over twice the cylinder's radius, only touches: nothing is offered.
        if top <= 2.0 * r * Tol::DEFAULT.lin {
            return Vec::new();
        }
        let least = top * AT_END * AT_END;
        // From each end to where the root is large enough.
        let cut = |end: f64, way: f64| {
            let (mut a, mut b) = (0.0, (hi - lo) * 0.25);
            while at(&c, end + way * b).disc < least && b < (hi - lo) * 0.49 {
                b += (hi - lo) * 0.03;
            }
            for _ in 0..60 {
                let m = (a + b) * 0.5;
                if at(&c, end + way * m).disc < least { a = m } else { b = m }
            }
            end + way * b
        };
        let turn = TAU * libm::ceil((lo - core::f64::consts::PI) / TAU);
        let (a, b) = (cut(lo, 1.0), cut(hi, -1.0));
        if b > a {
            out.push((ConeCyl { span: Some((a - turn, b - turn)), ..c }, (lo - turn, hi - turn)));
        }
    }
    out
}

/// Both branches on every stretch: what the reader of a file tries its own points against.
pub fn sided(f: &Frame, r: f64, g: &Frame, r0: f64, k: f64) -> Vec<ConeCyl> {
    walks(f, r, g, r0, k).into_iter().flat_map(|(c, _)| [c, ConeCyl { far: true, ..c }]).collect()
}

/// The same for a cylinder's face and a cone's, where one of them ends before the places a stretch leaves out ([`crate::cylcyl::faced`]). Else by how much the
/// cylinder's face would have to end sooner; `None` where no figure helps.
pub fn faced(a: &Face, b: &Face, tol: Tol) -> Result<Vec<Curve>, Option<f64>> {
    let (cyl, cone) = if let Surface::Cylinder { .. } = a.surface { (a, b) } else { (b, a) };
    let (Surface::Cylinder { f, r }, Surface::Cone { f: g, r0, k }) = (cyl.surface, cone.surface) else { return Err(None) };
    let (Some(uc), Some(uk)) = (cyl.uv, cone.uv) else { return Err(None) };
    let mut out = Vec::new();
    let all = walks(&f, r, &g, r0, k);
    let mut by = 0.0f64;
    for (c, ends) in &all {
        let Some((lo, hi)) = c.span else { continue };
        for (t, s) in [(lo, ends.0), (hi, ends.1)] {
            let p = [eval(c, t).0, eval(&ConeCyl { far: true, ..*c }, t).0];
            let high = p.map(|p| (p - g.o).dot(g.z));
            let (h0, h1) = (high[0].min(high[1]) - tol.lin, high[0].max(high[1]) + tol.lin);
            // The patch of the cone left out: its four corners along the cylinder's line.
            let on = |t: f64, h: f64| g.o + (g.x * libm::cos(t) + g.y * libm::sin(t)) * (r0 + k * h) + g.z * h;
            let along = [(t, high[0]), (t, high[1]), (s, high[0]), (s, high[1])].map(|(t, h)| (on(t, h) - f.o).dot(f.z));
            let wide = along.into_iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, x| (m.0.min(x), m.1.max(x)));
            let wide = (wide.0 - tol.lin, wide.1 + tol.lin);
            // The other nappe, where the cone's radius would be less than nothing, has no face.
            let aside = {
                let mid = (uk.u0 + uk.u1) * 0.5;
                let far = |x: f64| libm::fabs(libm::remainder(x - mid, TAU));
                far(t).min(far(s)) > (uk.u1 - uk.u0) * 0.5 + libm::fabs(t - s) + tol.ang
            };
            if aside || h1 < uk.v0 || h0 > uk.v1 || wide.1 < uc.v0 || wide.0 > uc.v1 {
                continue;
            }
            by = by.max((uc.v1 - wide.0).min(wide.1 - uc.v0));
        }
        out.extend([Curve::ConeCyl(Box::new(*c)), Curve::ConeCyl(Box::new(ConeCyl { far: true, ..*c }))]);
    }
    if by == 0.0 && !out.is_empty() {
        return Ok(out);
    }
    // A face that runs past the cone on both sides is a hole right across it.
    let wide = libm::fabs(r0 + k * uk.v0).max(libm::fabs(r0 + k * uk.v1));
    let at = (g.o + g.z * ((uk.v0 + uk.v1) * 0.5) - f.o).dot(f.z);
    Err((by > 0.0 && (uc.v0 > at - wide - tol.lin || uc.v1 < at + wide + tol.lin)).then_some(by))
}

/// Where du/dt vanishes on the cylinder's side, by the sign of its speed between eighths of the curve's own pieces.
pub fn turns(on: &crate::conecyl::On, c: &ConeCyl) -> Vec<f64> {
    let Some((lo, hi)) = c.span else { return Vec::new() };
    let ts: Vec<f64> = pieces(c, lo, hi).into_iter().flat_map(|(x, y)| (0..8).map(move |i| x + (y - x) * i as f64 / 8.0)).chain([hi]).collect();
    let up = |t: f64| on.speed(t).0 > 0.0;
    ts.windows(2).filter(|w| up(w[0]) != up(w[1])).map(|w| {
        let (mut a, mut b, s) = (w[0], w[1], up(w[0]));
        for _ in 0..60 {
            let m = (a + b) * 0.5;
            if up(m) == s { a = m } else { b = m }
        }
        (a + b) * 0.5
    }).collect()
}
