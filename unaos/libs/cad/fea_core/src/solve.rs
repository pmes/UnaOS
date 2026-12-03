// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The constrained system and geom_core's two sparse roads.
//!
//! K is assembled once by [`crate::assemble`] (the FULL stiffness, kept for the reactions and the energy). The
//! constrained system Kc is built from K's rows: each 3x3 nodal block K_ij becomes Q_iᵀ K_ij Q_j where a node's frame Q
//! is not the global one (an oblique roller); a held local DOF has its row and column dropped and its diagonal set to
//! the mean diagonal of K. This is the Dirichlet elimination of fea_core's test helper (`tests/common` `solve_dirichlet`)
//! kept IN PLACE instead of renumbered, because geom_core's 3x3 block-Jacobi (`Precond::Jacobi3`) needs whole node-major
//! 3-DOF blocks; supports are homogeneous, so the held unknowns are exactly zero and the free block is exactly K_ff.
//!
//! The road is the study's: the envelope Cholesky after RCM (`EnvelopeFactor`), PCG with block-Jacobi (`solve_pcg`), or
//! Auto (the envelope when its bytes fit what is left of the budget — geom_core refuses `TooLarge` before allocating —
//! else PCG). Whichever road ran, the TRUE relative residual |K_ff u − f| / |f| is recomputed afterwards with
//! `SymCsr::mul`, never taken from a recurrence.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use geom_core::Vec3;
use geom_core::linalg::{EnvelopeFactor, Pcg, Precond, Solution, SolveRefusal, SymCsr, profile, rcm, solve_pcg};
use material_core::{Derived, Voigt6};

use crate::FeaError;
use crate::assemble::assemble;
use crate::study::{Active, Road, Study};
use crate::support::Frames;

const W: usize = core::mem::size_of::<usize>();
const F: usize = core::mem::size_of::<f64>();
const T: usize = core::mem::size_of::<(usize, usize, f64)>();

/// The solved study before its results.
pub(crate) struct Solved {
    /// The displacements, node-major, global frame.
    pub u: Vec<f64>,
    /// The full stiffness.
    pub k: SymCsr,
    pub road: Road,
    pub iterations: usize,
    pub residual: f64,
    pub bytes: usize,
    pub constrained: usize,
    pub elements: usize,
}

fn rot_t(q: &Option<geom_core::Mat3>, v: Vec3) -> Vec3 {
    match q {
        None => v,
        Some(m) => m.transpose().mul_vec3(v),
    }
}

/// Q_iᵀ B Q_j (B row-major 3x3).
fn transform(qi: &Option<geom_core::Mat3>, qj: &Option<geom_core::Mat3>, b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    if qi.is_none() && qj.is_none() {
        return *b;
    }
    let col = |m: &Option<geom_core::Mat3>, k: usize| -> [f64; 3] {
        match m {
            None => {
                let mut e = [0.0; 3];
                e[k] = 1.0;
                e
            }
            Some(m) => [m.cols[k].x, m.cols[k].y, m.cols[k].z],
        }
    };
    let mut out = [[0.0; 3]; 3];
    for a in 0..3 {
        let ca = col(qi, a);
        for bb in 0..3 {
            let cb = col(qj, bb);
            let mut s = 0.0;
            for r in 0..3 {
                for c in 0..3 {
                    s += ca[r] * b[r][c] * cb[c];
                }
            }
            out[a][bb] = s;
        }
    }
    out
}

/// THE ROAD CHOICE: the study's road, with Auto resolved by bytes: the envelope when the bytes it needs fit what is left
/// of the budget (`needed <= left`, the boundary included), else PCG; `needed = None` (its ordering alone did not fit)
/// is PCG. Pure, so both outcomes and the boundary are unit-tested (the branch is not reachable through a study at the
/// suite's sizes: the assembly's peak exceeds the envelope's there, measured in VUGFEASTATIC's results).
pub(crate) fn choose_road(road: Road, needed: Option<usize>, left: usize) -> Road {
    match road {
        Road::Auto => match needed {
            Some(b) if b <= left => Road::Envelope,
            _ => Road::Pcg,
        },
        r => r,
    }
}

/// The bytes `EnvelopeFactor::factor` allocates for its factor stage on `kc` (the permutation, its inverse, the envelope
/// starts and firsts, and the packed values, as geom_core counts them), from geom_core's own `rcm` and `profile`;
/// `None` when the ordering itself does not fit `left`.
fn envelope_bytes(kc: &SymCsr, left: usize) -> Option<usize> {
    let n = kc.n();
    let perm = rcm(kc, left).ok()?;
    let p = profile(kc, Some(&perm), left).ok()?;
    let index = n.saturating_mul(3).saturating_add(n + 1).saturating_mul(W);
    Some(index.saturating_add(p.saturating_add(n).saturating_mul(F)))
}

pub(crate) fn solve(s: &Study, a: &Active, fr: &Frames, d: &Derived<Voigt6>, f: &[f64]) -> Result<Solved, FeaError> {
    let elements = a.elements();
    let n = a.dofs();
    let too_large = |bytes: usize| FeaError::TooLarge { elements, dofs: n, bytes, budget: s.budget };
    let asm = assemble(a.order, a.nodes, &a.cells, d, s.tol, s.budget).map_err(|e| match e {
        FeaError::Solve(SolveRefusal::TooLarge { bytes, .. }) => too_large(bytes),
        e => e,
    })?;
    let k = asm.k;
    let held_k = k.nnz().saturating_mul(W + F).saturating_add((n + 1).saturating_mul(W));
    let count = k.nnz().saturating_add(n);
    let kc_bytes = count.saturating_mul(T).saturating_add(SymCsr::assembly_bytes(n, count));
    if held_k.saturating_add(kc_bytes) > s.budget {
        return Err(too_large(held_k.saturating_add(kc_bytes)));
    }
    let nodes = a.nodes.len();
    let qs: Vec<Option<geom_core::Mat3>> = fr.nodes.iter().map(|nf| nf.rotation()).collect();
    // held[3 i + local]: held in the node's own frame (rotated: the first n locals; global: the held axes).
    let mut held = vec![false; n];
    let mut constrained = 0;
    for (i, nf) in fr.nodes.iter().enumerate() {
        for c in 0..3 {
            let h = if qs[i].is_some() { c < nf.n } else { nf.holds_axis(c) };
            held[3 * i + c] = h;
            constrained += h as usize;
        }
    }
    let mut diag = 0.0;
    for r in 0..n {
        diag += k.row(r).1[0];
    }
    let dmean = diag / n as f64;
    let mut t: Vec<(usize, usize, f64)> = Vec::with_capacity(count);
    for i in 0..nodes {
        let mut blocks: BTreeMap<usize, [[f64; 3]; 3]> = BTreeMap::new();
        for ar in 0..3 {
            let (cols, vals) = k.row(3 * i + ar);
            for (&c, &v) in cols.iter().zip(vals) {
                blocks.entry(c / 3).or_insert([[0.0; 3]; 3])[ar][c % 3] = v;
            }
        }
        if let Some(b) = blocks.get_mut(&i) {
            for ar in 0..3 {
                for bc in 0..ar {
                    b[ar][bc] = b[bc][ar];
                }
            }
        }
        for (&j, b) in &blocks {
            let tb = transform(&qs[i], &qs[j], b);
            for ar in 0..3 {
                let r = 3 * i + ar;
                for bc in 0..3 {
                    let c = 3 * j + bc;
                    if c < r || held[r] || held[c] {
                        continue;
                    }
                    t.push((r, c, tb[ar][bc]));
                }
            }
        }
        for ar in 0..3 {
            if held[3 * i + ar] {
                t.push((3 * i + ar, 3 * i + ar, dmean));
            }
        }
    }
    let kc = SymCsr::from_triplets(n, &t, usize::MAX)?;
    drop(t);
    let mut fp = vec![0.0f64; n];
    for i in 0..nodes {
        let v = rot_t(&qs[i], Vec3::new(f[3 * i], f[3 * i + 1], f[3 * i + 2]));
        for (c, x) in [v.x, v.y, v.z].into_iter().enumerate() {
            fp[3 * i + c] = if held[3 * i + c] { 0.0 } else { x };
        }
    }
    let held_now = held_k.saturating_add(kc.nnz().saturating_mul(W + F)).saturating_add((n + 1).saturating_mul(W));
    let rem = s.budget.saturating_sub(held_now);
    let envelope = || -> Result<(Solution, usize), SolveRefusal> {
        let fac = EnvelopeFactor::factor(&kc, rem)?;
        let sol = fac.solve(&kc, &fp, rem.saturating_sub(fac.bytes()))?;
        let b = fac.bytes().saturating_add(sol.bytes);
        Ok((sol, b))
    };
    let pcg = || -> Result<(Solution, usize), SolveRefusal> {
        let p = Pcg { precond: Precond::Jacobi3, rel_tol: s.pcg_rel_tol, max_iter: s.pcg_max_iter };
        let sol = solve_pcg(&kc, &fp, &p, rem)?;
        let b = sol.bytes;
        Ok((sol, b))
    };
    let road = choose_road(s.road, if s.road == Road::Auto { envelope_bytes(&kc, rem) } else { None }, rem);
    let attempt = match road {
        Road::Pcg => pcg().map(|x| (x, Road::Pcg)),
        _ => envelope().map(|x| (x, Road::Envelope)),
    };
    let ((sol, road_bytes), road) = attempt.map_err(|e| match e {
        SolveRefusal::TooLarge { bytes, .. } => too_large(held_now.saturating_add(bytes)),
        e => FeaError::Solve(e),
    })?;
    // The TRUE relative residual of the free block, on whichever road ran.
    let mut y = vec![0.0f64; n];
    kc.mul(&sol.x, &mut y)?;
    let rr: f64 = fp.iter().zip(&y).map(|(b, ax)| (b - ax) * (b - ax)).sum();
    let bb: f64 = fp.iter().map(|b| b * b).sum();
    let residual = if bb > 0.0 { libm::sqrt(rr / bb) } else { libm::sqrt(rr) };
    let mut u = vec![0.0f64; n];
    for i in 0..nodes {
        let v = Vec3::new(sol.x[3 * i], sol.x[3 * i + 1], sol.x[3 * i + 2]);
        let g = match &qs[i] {
            None => v,
            Some(m) => m.mul_vec3(v),
        };
        u[3 * i] = g.x;
        u[3 * i + 1] = g.y;
        u[3 * i + 2] = g.z;
    }
    let bytes = asm.bytes.max(held_k.saturating_add(kc_bytes)).max(held_now.saturating_add(road_bytes));
    Ok(Solved { u, k, road, iterations: sol.iterations, residual, bytes, constrained, elements })
}

#[cfg(test)]
mod tests {
    use super::choose_road;
    use crate::study::Road;

    #[test]
    fn auto_takes_the_envelope_when_it_fits_and_pcg_when_it_does_not() {
        assert_eq!(choose_road(Road::Auto, Some(100), 101), Road::Envelope);
        assert_eq!(choose_road(Road::Auto, Some(100), 100), Road::Envelope, "the boundary fits");
        assert_eq!(choose_road(Road::Auto, Some(101), 100), Road::Pcg);
        assert_eq!(choose_road(Road::Auto, None, usize::MAX), Road::Pcg, "an ordering that did not fit");
        assert_eq!(choose_road(Road::Envelope, Some(usize::MAX), 0), Road::Envelope, "an explicit road is kept");
        assert_eq!(choose_road(Road::Pcg, Some(0), usize::MAX), Road::Pcg);
    }
}
