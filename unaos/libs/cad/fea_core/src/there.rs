// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: THE PRESSURE AT A PLACE (FEA-PRESSURE-THERE, LEDGER SR1908).
//!
//! A contact knows of each corner the force F_i = ∫ p φ_i over its hat, exactly. Force over area is the MEAN of what presses round the corner,
//! and at a rim that lies inward of it: where the pressure falls to nought at the rim the mean there does not, and the highest reads low.
//! MEASURED, a ring tipped until its rim lifts: said shut to 1.05 to 1.12 of the couple that lifts it, its highest pressure 2 to 4.5 % low.
//!
//! * WORKED BACK: the pressure that is straight across each triangle and gives these very forces, Σ_j (∫ φ_i φ_j) p_j = F_i over the pressed
//!   corners, φ the hats the forces are read by ([`super::Pair::reads`]). Exact for any pressure that is straight across the face.
//! * AN OPEN CORNER has nought. One that supports hold on both sides has no force to read: its neighbours take their own pressure for its.
//! * SOLVED by conjugate gradients from the means, each row scaled by its diagonal: 9 products or so a triangle a round, some tens of rounds
//!   whatever the size of the face (the matrix is as well behaved on a fine mesh as on a coarse one). STOPPED at [`NEAR`] of the forces; not
//!   there in [`MOST_ROUNDS`], no corner has a pressure of its own and the means stand, which the answer says.
//! * WHERE THE PRESSURE JUMPS from one place to the next this swings past it, over on one side and under on the other, as a straight line
//!   must. So a rim is said to LIFT only where the plane through the means round it falls under nought there as well ([`LIFTS`]).
//! * WHERE FACES MEET AT AN EDGE that one corner stands for, its force is of both and says nothing of either: the means stand there too.
//!
//! Nothing here is read by a force, a state, a friction limit or a temperature.

use super::*;
use crate::quad::TRI6;
use crate::shape::face_shape;

/// How near the forces the pressures' own must come, of the largest.
const NEAR: f64 = 1e-12;
const MOST_ROUNDS: usize = 400;
/// How far under nought, of the average pressure, a place has begun to lift.
pub const LIFTS: f64 = 0.005;

/// What is known of a contact's pressures at its places.
#[derive(Debug, Default)]
pub(super) struct Places {
    /// By corner pair.
    pub at: BTreeMap<usize, f64>,
    /// The place furthest under nought, and its pressure, where every corner is pressed.
    pub lifting: Option<(Vec3, f64)>,
}

impl Contacts {
    /// The pressures at contact `ci`'s places in the settled answer; None: the means are all that is known.
    pub(super) fn there(&self, ci: usize, z: &Settled, a: &Active) -> Option<Places> {
        let tris: Vec<&Tri> = self.tris.iter().filter(|t| self.pairs[t.at[0]].contact == ci).collect();
        let edge = |t: &&Tri| (0..3).any(|k| self.pairs[t.at[k]].edge.is_some() || self.pairs[t.at[k]].n.dot(t.normal[k]) < 0.5);
        if tris.is_empty() || tris.iter().any(edge) {
            return None;
        }
        // The unknowns: the pressed corners whose force is read.
        let known: Vec<usize> = (0..self.pairs.len()).filter(|&i| self.pairs[i].contact == ci && self.moves(i) && z.closed[i]).collect();
        let n = known.len();
        let row = |i: usize| known.binary_search(&i).ok();
        let force: Vec<f64> = known.iter().map(|&i| z.force[i]).collect();
        let big = force.iter().map(|f| libm::fabs(*f)).fold(0.0, f64::max);
        if !(big > 0.0) {
            return None;
        }
        // Each triangle's own ∫ φ_i φ_j, over the corners its nodes read, and each hat's own area and middle.
        let mut blocks: Vec<(Vec<usize>, Vec<f64>)> = Vec::with_capacity(tris.len());
        let mut diagonal = vec![0.0f64; n];
        let mut hats = vec![(0.0f64, Vec3::ZERO); n];
        for t in &tris {
            let x = t.at.map(|i| a.nodes[self.pairs[i].a]);
            let mut who: Vec<usize> = t.at[..3].to_vec();
            let reads: Vec<Vec<(usize, f64)>> = t.at[3..].iter().map(|&m| self.pairs[m].reads().collect()).collect();
            for (e, _) in reads.iter().flatten() {
                if !who.contains(e) {
                    who.push(*e);
                }
            }
            let w = who.len();
            let mut m = vec![0.0f64; w * w];
            for (q, weight) in TRI6.points {
                let (shape, by) = face_shape(true, [q[1], q[2]]);
                let sum = |s: [f64; 6]| (0..6).fold(Vec3::ZERO, |v, k| v + x[k] * s[k]);
                let da = sum(by.map(|d| d[0])).cross(sum(by.map(|d| d[1]))).mag() * 0.5 * weight;
                let mut phi = vec![0.0f64; w];
                (0..3).for_each(|k| phi[k] += shape[k]);
                for (k, r) in reads.iter().enumerate() {
                    for (e, share) in r {
                        phi[who.iter().position(|x| x == e).unwrap_or(0)] += shape[3 + k] * share;
                    }
                }
                for i in 0..w {
                    if let Some(r) = row(who[i]) {
                        hats[r].0 += phi[i] * da;
                        hats[r].1 = hats[r].1 + sum(shape) * (phi[i] * da);
                    }
                    for j in 0..w {
                        m[i * w + j] += phi[i] * phi[j] * da;
                    }
                }
            }
            // A corner supports hold on both sides presses as its neighbours do.
            for i in 0..w {
                for j in 0..w {
                    if j != i && !self.moves(who[j]) {
                        m[i * w + i] += m[i * w + j];
                        m[i * w + j] = 0.0;
                        m[j * w + i] = 0.0;
                    }
                }
            }
            for i in 0..w {
                if let Some(r) = row(who[i]) {
                    diagonal[r] += m[i * w + i];
                }
            }
            blocks.push((who, m));
        }
        let times = |p: &[f64]| -> Vec<f64> {
            let mut y = vec![0.0f64; n];
            for (who, m) in &blocks {
                let of: Vec<Option<usize>> = who.iter().map(|&i| row(i)).collect();
                for (i, r) in of.iter().enumerate().filter_map(|(i, r)| Some((i, (*r)?))) {
                    y[r] += of.iter().enumerate().filter_map(|(j, c)| Some(m[i * who.len() + j] * p[(*c)?])).sum::<f64>();
                }
            }
            y
        };
        let mean: Vec<f64> = known.iter().zip(&hats).map(|(&i, h)| if self.pairs[i].thin[0] || h.0 <= 0.0 { 0.0 } else { z.force[i] / h.0 }).collect();
        let mut p = mean.clone();
        let mut left: Vec<f64> = force.iter().zip(times(&p)).map(|(f, y)| f - y).collect();
        let mut way: Vec<f64> = left.iter().zip(&diagonal).map(|(r, d)| r / d).collect();
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        let mut size = dot(&left, &way);
        let off = |left: &[f64]| left.iter().map(|x| libm::fabs(*x)).fold(0.0, f64::max);
        let mut rounds = 0;
        while !(off(&left) <= NEAR * big) {
            let y = times(&way);
            let by = size / dot(&way, &y);
            if rounds == MOST_ROUNDS || !by.is_finite() {
                return None;
            }
            p.iter_mut().zip(&way).for_each(|(p, w)| *p += by * w);
            left.iter_mut().zip(&y).for_each(|(l, y)| *l -= by * y);
            let next: Vec<f64> = left.iter().zip(&diagonal).map(|(r, d)| r / d).collect();
            let now = dot(&left, &next);
            way.iter_mut().zip(&next).for_each(|(w, x)| *w = x + now / size * *w);
            size = now;
            rounds += 1;
        }
        let mut out = Places { at: known.iter().copied().zip(p.iter().copied()).collect(), lifting: None };
        let shut = (0..self.pairs.len()).all(|i| self.pairs[i].contact != ci || !self.moves(i) || z.closed[i]);
        if shut {
            let average = dot(&mean, &hats.iter().map(|h| h.0).collect::<Vec<_>>()) / hats.iter().map(|h| h.0).sum::<f64>();
            let under = -LIFTS * average;
            for r in (0..n).filter(|&r| p[r] < under && !self.pairs[known[r]].thin[0]) {
                // The means round it, each at its hat's middle.
                let mut round: Vec<usize> = blocks.iter().filter(|b| b.0.contains(&known[r])).flat_map(|b| b.0.iter().filter_map(|&i| row(i))).collect();
                round.sort_unstable();
                round.dedup();
                let pair = &self.pairs[known[r]];
                let here = a.nodes[pair.a];
                let means: Vec<(Vec3, f64, f64)> = round.iter().filter(|&&i| hats[i].0 > 0.0 && !self.pairs[known[i]].thin[0]).map(|&i| (hats[i].1 * (1.0 / hats[i].0) - here, mean[i], hats[i].0)).collect();
                let there = plane(&means, pair.n).unwrap_or(p[r]);
                if there < under && out.lifting.is_none_or(|x| p[r] < x.1) {
                    out.lifting = Some((here, p[r]));
                }
            }
        }
        Some(out)
    }
}

/// The plane through `means` (where, how much, its weight) by least squares, at their origin; `n` the face's normal there. None: they lie on a line.
fn plane(means: &[(Vec3, f64, f64)], n: Vec3) -> Option<f64> {
    let u = if libm::fabs(n.x) < 0.5 { Vec3::X } else { Vec3::Y };
    let u = u - n * u.dot(n);
    let (u, v) = (u, n.cross(u));
    let size = means.iter().map(|m| m.0.mag()).fold(0.0, f64::max);
    let mut m = [[0.0f64; 3]; 3];
    let mut r = [0.0f64; 3];
    for (x, p, w) in means {
        let row = [1.0, x.dot(u) / size, x.dot(v) / size];
        for i in 0..3 {
            r[i] += w * row[i] * p;
            (0..3).for_each(|j| m[i][j] += w * row[i] * row[j]);
        }
    }
    let det = |m: &M3| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let whole = det(&m);
    if !(whole > 1e-6 * m[0][0] * m[0][0] * m[0][0]) {
        return None;
    }
    let mut c = m;
    (0..3).for_each(|i| c[i][0] = r[i]);
    Some(det(&c) / whole)
}
