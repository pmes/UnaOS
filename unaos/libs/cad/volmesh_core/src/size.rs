//! CHARTER: Vug (CODEX §2, 3D) — shared-core: volmesh_core's size field (VUGVOLGRADED, LEDGER SR1336).
//!
//! A [`crate::SizeField`] resolved on one profile and its replayed body: sources on profile segments, each with its
//! own size, and the far field h. The size at a sketch point is
//!
//!   h(x) = min(h_far, min over sources (h_s + (grade - 1) dist(x, segment_s)))
//!
//! with the distance to a line segment or an arc in closed form. h is (grade - 1)-Lipschitz, so two points one local
//! size apart differ in h by at most the ratio `grade` (the H-variation of Borouchaki, Hecht & Frey, "Mesh gradation
//! control", IJNME 43 (1998) 1143-1165; the same rule as Netgen's `grading` parameter, Schöberl, Comput. Visual. Sci.
//! 1 (1997) 41-52 — both recalled, not checked against the documents).
//!
//! Sources: with `per_quarter_turn: Some(n)` every arc of radius r gets h_s = r (pi / 2) / n; a `FaceSize` on a side
//! face gives that face's profile segment its size; one on a cap face (the caps ARE the profile triangulation) lowers
//! the far field.
//!
//! Boundary first: a segment is divided into N pieces at equal increments of the size-field length
//! I = integral of ds / h(s) (the edge length in a size field; George & Borouchaki, Delaunay Triangulation and
//! Meshing, Hermes 1998, recalled): a cumulative trapezoid on M samples, inverted linearly; arc nodes are `Seg::at`,
//! ON the curve. N = max(1, ceil(I (1 - COUNT_ROUNDING)), the 45 degree arc step, the curvature count).

use crate::profile::{Curve, Loops, Seg, contains, sampled};
use crate::sweep::Map;
use crate::{COUNT_ROUNDING, ESTIMATE_SLACK, MAX_ARC_STEP, Refusal, SizeField};
use alloc::vec;
use alloc::vec::Vec;
use brep_core::{Brep, Name, NameRefusal, RefKind, Role};
use core::f64::consts::{FRAC_PI_2, TAU};
use geom_core::{Tol, Vec2};

/// The fewest and most samples per segment of the boundary integral.
const MIN_SAMPLES: f64 = 16.0;
const MAX_SAMPLES: f64 = 1_048_576.0;
/// The estimate's grid: GRID x GRID cells over the profile's box.
const GRID: usize = 128;

/// A size field resolved on one profile.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Field {
    /// The far field (the caller's h, lowered by a cap face's size).
    pub h_far: f64,
    /// grade - 1.
    pub beta: f64,
    /// Each source segment and its own size, in profile order.
    pub src: Vec<(Seg, f64)>,
    /// The curvature rule's n.
    pub quarter: Option<u32>,
    /// The smallest size the field takes (min of h_far and every source's): its lower bound everywhere.
    pub min: f64,
}

/// The distance from `q` to a segment's curve (closed form).
pub(crate) fn dist(s: &Seg, q: Vec2) -> f64 {
    match s.curve {
        Curve::Line { from, to } => {
            let d = to - from;
            let t = ((q - from).dot(d) / d.mag_sq()).clamp(0.0, 1.0);
            (q - (from + d * t)).mag()
        }
        Curve::Arc { c, r, start, sweep } => {
            let v = q - c;
            let rho = v.mag();
            if libm::fabs(sweep) >= TAU {
                return libm::fabs(rho - r);
            }
            // The angle from the arc's start along its sweep, in [0, 2 pi).
            let mut d = (libm::atan2(v.y, v.x) - start) * sweep.signum();
            d -= TAU * libm::floor(d / TAU);
            if d <= libm::fabs(sweep) { libm::fabs(rho - r) } else { (q - s.start()).mag().min((q - s.end()).mag()) }
        }
    }
}

impl Field {
    /// The requested size at sketch point `q`.
    pub fn at(&self, q: Vec2) -> f64 {
        let mut h = self.h_far;
        for (s, hs) in &self.src {
            let v = hs + self.beta * dist(s, q);
            if v < h {
                h = v;
            }
        }
        h
    }

    /// The segment's curve length and its speed |dx/dt| (lines t in 0..1, arcs t the angle).
    fn length(s: &Seg) -> (f64, f64) {
        match s.curve {
            Curve::Line { from, to } => {
                let l = (to - from).mag();
                (l, l)
            }
            Curve::Arc { r, sweep, .. } => (r * libm::fabs(sweep), r),
        }
    }

    /// The cumulative size-field length of the segment at M + 1 equal parameter samples.
    fn cumulative(&self, s: &Seg) -> Vec<f64> {
        let (len, speed) = Self::length(s);
        let (t0, t1) = s.range();
        cumulative(len, speed, self.min, t0, t1, &|t| self.at(s.at(t)))
    }

    /// The piece count of a segment from its size-field length `i`.
    fn count(&self, s: &Seg, i: f64, tol: Tol) -> u64 {
        let arc = match s.curve {
            Curve::Arc { sweep, .. } => Some(libm::fabs(sweep)),
            Curve::Line { .. } => None,
        };
        count(i, arc, self.quarter, tol)
    }

    /// Every segment's piece count (nothing per piece allocated).
    pub fn counts(&self, loops: &Loops, tol: Tol) -> Vec<Vec<u64>> {
        loops
            .iter()
            .map(|l| {
                l.iter()
                    .map(|s| {
                        let c = self.cumulative(s);
                        self.count(s, c[c.len() - 1], tol)
                    })
                    .collect()
            })
            .collect()
    }

    /// Every segment's node parameters for `counts` pieces: equal increments of the size-field length.
    pub fn params(&self, loops: &Loops, counts: &[Vec<u64>]) -> Vec<Vec<Vec<f64>>> {
        loops
            .iter()
            .enumerate()
            .map(|(li, l)| {
                l.iter()
                    .enumerate()
                    .map(|(si, s)| {
                        let (t0, t1) = s.range();
                        invert(&self.cumulative(s), counts[li][si], t0, t1)
                    })
                    .collect()
            })
            .collect()
    }

    /// The a-priori triangle count, an upper estimate: ESTIMATE_SLACK x the sum over a GRID x GRID box grid of each
    /// cell touching the material (its centre or a corner inside) of its area / (sqrt(3) / 4 h_lo^2), h_lo the
    /// field's Lipschitz lower bound on the cell, plus the boundary pieces.
    pub fn triangles(&self, loops: &Loops, boundary: u64) -> u64 {
        let polys: Vec<Vec<Vec2>> = loops.iter().map(|l| sampled(l)).collect();
        let (mut lo, mut hi) = (polys[0][0], polys[0][0]);
        for p in polys.iter().flatten() {
            lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
        }
        let inside = |p: Vec2| contains(&polys[0], p) && !polys[1..].iter().any(|h| contains(h, p));
        let (dx, dy) = ((hi.x - lo.x) / GRID as f64, (hi.y - lo.y) / GRID as f64);
        let half = 0.5 * libm::sqrt(dx * dx + dy * dy);
        let tri = libm::sqrt(3.0) / 4.0;
        let mut sum = 0.0;
        for i in 0..GRID {
            for j in 0..GRID {
                let a = Vec2::new(lo.x + dx * i as f64, lo.y + dy * j as f64);
                let c = a + Vec2::new(0.5 * dx, 0.5 * dy);
                let touches = inside(c)
                    || [a, a + Vec2::new(dx, 0.0), a + Vec2::new(0.0, dy), a + Vec2::new(dx, dy)].iter().any(|&p| inside(p));
                if touches {
                    let hl = (self.at(c) - self.beta * half).max(self.min);
                    sum += dx * dy / (tri * hl * hl);
                }
            }
        }
        let est = libm::ceil(ESTIMATE_SLACK * sum) + boundary as f64;
        if !(est < 1.8e19) { u64::MAX } else { est as u64 }
    }
}

/// Resolve `field` on the validated profile `loops` of the sweep `map`, whose replayed body is `body`, at far field
/// `h`: the curvature sizes (`SizeBelowTol` at or below tol.lin), then each face size: `names[k]` is `field.faces[k]`'s
/// face on the replay, its durable word already resolved on the tag body (VUGSTUDYNAMES, SR1364, lib.rs
/// `replay_sizes`); `NoSuchFace` (the word as given) when that face is neither a side nor a cap.
pub(crate) fn resolve(loops: &Loops, map: &Map, body: &Brep, field: &SizeField, names: &[Name], h: f64, tol: Tol) -> Result<Field, Refusal> {
    let mut own: Vec<Vec<f64>> = loops.iter().map(|l| vec![f64::INFINITY; l.len()]).collect();
    if let Some(n) = field.per_quarter_turn {
        for (li, l) in loops.iter().enumerate() {
            for (si, s) in l.iter().enumerate() {
                if let Curve::Arc { r, .. } = s.curve {
                    let hs = r * FRAC_PI_2 / n as f64;
                    if !(hs > tol.lin) {
                        return Err(Refusal::SizeBelowTol { size: hs });
                    }
                    own[li][si] = own[li][si].min(hs);
                }
            }
        }
    }
    let mut h_far = h;
    for (f, name) in field.faces.iter().zip(names) {
        let none = Refusal::NoSuchFace { face: f.face.clone(), why: NameRefusal::NoSuch { kind: RefKind::Face } };
        let face = body.faces.iter().find(|x| x.name == *name).ok_or_else(|| none.clone())?;
        match face.name.role {
            Role::CapStart | Role::CapEnd => h_far = h_far.min(f.h),
            Role::Side => {
                let li = face.name.a as usize;
                let l = loops.get(li).ok_or_else(|| none.clone())?;
                let n = l.len() as u32;
                let j = face.name.b;
                if j >= n {
                    return Err(none);
                }
                let si = if map.reversed() { n - 1 - j } else { j } as usize;
                own[li][si] = own[li][si].min(f.h);
            }
            _ => return Err(none),
        }
    }
    let mut src = Vec::new();
    let mut min = h_far;
    for (li, l) in loops.iter().enumerate() {
        for (si, s) in l.iter().enumerate() {
            let hs = own[li][si];
            if hs.is_finite() {
                src.push((*s, hs));
                min = min.min(hs);
            }
        }
    }
    Ok(Field { h_far, beta: field.grade - 1.0, src, quarter: field.per_quarter_turn, min })
}

/// VUGVOLGENERAL (SR1341): THE boundary rule's three steps, shared by a profile segment (`Field`) and a brep edge
/// (general.rs): the cumulative size-field length I(t) = integral of speed / h at M + 1 equal parameter samples (a
/// trapezoid, M = 8 ceil(len / min) clamped to [MIN_SAMPLES, MAX_SAMPLES]), `h(t)` the size at parameter t.
pub(crate) fn cumulative(len: f64, speed: f64, min: f64, t0: f64, t1: f64, h: &dyn Fn(f64) -> f64) -> Vec<f64> {
    let m = (8.0 * libm::ceil(len / min)).clamp(MIN_SAMPLES, MAX_SAMPLES) as usize;
    let dt = libm::fabs(t1 - t0) / m as f64;
    let mut c = Vec::with_capacity(m + 1);
    c.push(0.0);
    let mut prev = speed / h(t0);
    for j in 1..=m {
        let f = speed / h(t0 + (t1 - t0) * (j as f64) / (m as f64));
        let last = c[j - 1];
        c.push(last + 0.5 * (prev + f) * dt);
        prev = f;
    }
    c
}

/// The piece count from the size-field length `i`: ceil(i (1 - COUNT_ROUNDING)), at least 1; an arc of angle `arc`
/// also at least its 45 degree step count and, with the curvature rule's n, ceil(arc / (pi / 2) x n).
pub(crate) fn count(i: f64, arc: Option<f64>, quarter: Option<u32>, tol: Tol) -> u64 {
    let mut n = libm::ceil(i * (1.0 - COUNT_ROUNDING)).max(1.0);
    if let Some(phi) = arc {
        n = n.max(libm::ceil((phi - tol.ang) / MAX_ARC_STEP));
        if let Some(q) = quarter {
            n = n.max(libm::ceil(phi / FRAC_PI_2 * q as f64));
        }
    }
    if n >= 1.8e19 { u64::MAX } else { n as u64 }
}

/// The n + 1 node parameters at equal increments of the cumulative length `c` (sampled at equal steps of [t0, t1]),
/// inverted linearly; the ends exactly t0 and t1.
pub(crate) fn invert(c: &[f64], n: u64, t0: f64, t1: f64) -> Vec<f64> {
    let m = c.len() - 1;
    let total = c[m];
    let at = |j: usize| t0 + (t1 - t0) * (j as f64) / (m as f64);
    let mut ts = Vec::new();
    ts.push(t0);
    let mut j = 1;
    for i in 1..n {
        let target = total * (i as f64) / (n as f64);
        while j < m && c[j] < target {
            j += 1;
        }
        let (ca, cb) = (c[j - 1], c[j]);
        let w = if cb > ca { ((target - ca) / (cb - ca)).clamp(0.0, 1.0) } else { 0.0 };
        ts.push(at(j - 1) + (at(j) - at(j - 1)) * w);
    }
    ts.push(t1);
    ts
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::profile::Seg;
    use sketch_core::EntityId;

    fn line(l: f64) -> Seg {
        Seg { curve: Curve::Line { from: Vec2::new(0.0, 0.0), to: Vec2::new(l, 0.0) }, src: EntityId(0), loop_: 0, index: 0, warp: None }
    }

    /// COUNT_ROUNDING (R2): a segment whose size-field length is N to rounding gets N pieces, not N + 1. The line of
    /// length 10 under a constant field h = 10 / N, for N = 1 .. 64 and three lengths (10, 7.3, 0.9): the trapezoid
    /// of a constant integrand is N up to rounding, and the count must be N every time; the largest |I - N| / N seen
    /// is printed (the margin COUNT_ROUNDING covers).
    #[test]
    fn an_integral_equal_to_n_to_rounding_gives_n_pieces() {
        let mut worst: f64 = 0.0;
        let mut above = 0;
        for len in [10.0, 7.3, 0.9] {
            for n in 1..=64u64 {
                let h = len / n as f64;
                let f = Field { h_far: h, beta: 0.3, src: Vec::new(), quarter: None, min: h };
                let s = line(len);
                let c = f.cumulative(&s);
                let i = c[c.len() - 1];
                worst = worst.max(libm::fabs(i - n as f64) / n as f64);
                if i > n as f64 {
                    above += 1;
                }
                assert_eq!(f.count(&s, i, Tol::DEFAULT), n, "length {len}, N {n}: I = {i:e}");
            }
        }
        std::println!("largest |I - N| / N = {worst:e}; {above} of 192 integrals land above N (one piece more without the guard)");
        assert!(above > 0, "the guard is exercised");
        assert!(worst < COUNT_ROUNDING);
    }
}
