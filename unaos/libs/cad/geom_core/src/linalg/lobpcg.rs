// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-KINDS SR1491: LOBPCG, the lowest eigenpairs of a symmetric pencil A x = λ B x (B positive definite on the
//! caller's subspace), the eigen road of natural frequencies and linear buckling (Knyazev, "Toward the optimal
//! preconditioned eigensolver: locally optimal block preconditioned conjugate gradient method", SIAM J. Sci. Comput. 23,
//! 2001), with the basis B-orthonormalised at every step (Hetmaniuk & Lehoucq, "Basis selection in LOBPCG", J. Comput.
//! Phys. 218, 2006).
//!
//! THE STEP. S = [X, W, P]: X the current block of `block` Ritz vectors, W = T(A x - λ B x) the preconditioned residuals
//! (the caller's T, e.g. one smoothed-aggregation V-cycle), P the previous step's direction. S is B-orthonormalised by
//! modified Gram-Schmidt run twice, a column whose B-norm falls under 1e-8 of its own before it dropped; the Rayleigh-Ritz
//! problem on the basis Q is then the STANDARD symmetric QᵀAQ y = θ y (geom_core `jacobi_sym`). FEA-KINDS MEASURE: the
//! textbook generalised Gram problem on [X, W, P] goes singular near convergence (the residual sat at 1 for 300 steps).
//!
//! THE IMAGES. Every column carries A v and B v. Gram-Schmidt updates them by linearity, EXCEPT a column that lost more
//! than half its B-norm (cancellation): its images are recomputed. FEA-KINDS MEASURE: images kept purely by linearity
//! gave spurious zero eigenvalues.
//!
//! THE STOP. The normwise backward error of each pair, η = ‖A x − θ B x‖∞ / ((‖A‖∞ + |θ| ‖B‖∞) ‖x‖∞), at most
//! `eta_tol` for every one of the `nev` lowest ([`LOBPCG_ETA`], 1e-12). It is scale-free: a relative residual
//! ‖r‖ / (‖A x‖ + θ ‖B x‖) floors at about ε λmax / λ1, which grows as a mesh is refined (measured: a 74k-DOF cantilever
//! sat at 3e-6 for 250 steps); η floors at about 1e-15 and the eigenvalues settle to ten digits at η 2e-11. At the stop the
//! images are recomputed from scratch and η taken again; that η is the one of record. THE FLOOR: a block whose worst η has
//! not halved in [`LOBPCG_STALL`] steps and is at most [`LOBPCG_FLOOR`] stops there and says so (`Eigen::floor`). A block
//! that reaches `max_iter` unsettled refuses `NotConverged` with its worst η: NO pair of an unsettled block is returned.
//!
//! THE START. The block's columns are splitmix64 draws from the fixed seed [`LOBPCG_SEED`] (uniform in [-0.5, 0.5), in
//! column then row order), passed through the caller's projection: the same bits on every run, on every machine.
//!
//! THE BYTES. One arena of 5 x `block` columns of 3 n values (X, W, P and the next X and P), the residual, and the dense
//! Gram work: [`lobpcg_bytes`], checked against the caller's budget before anything is allocated. DETERMINISM: every loop
//! runs in index order.

use alloc::vec;
use alloc::vec::Vec;

use super::{SolveRefusal, SplitMix64, jacobi_sym};

/// The start block's seed.
pub const LOBPCG_SEED: u64 = 0x5EED_1491;
/// The backward error every asked pair must reach.
pub const LOBPCG_ETA: f64 = 1e-12;
/// The most steps before an unsettled block refuses.
pub const LOBPCG_MAX_ITER: usize = 300;
/// A block whose worst η stalls at or under this has reached the rounding floor.
pub const LOBPCG_FLOOR: f64 = 1e-10;
/// The steps the worst η may go without halving before the block is judged stalled.
pub const LOBPCG_STALL: usize = 20;

const F: usize = core::mem::size_of::<f64>();

/// The pencil: the products y = A x and y = B x of order `n`, with ‖A‖∞ and ‖B‖∞ for the backward error.
pub struct Pencil<'a> {
    pub n: usize,
    pub a: &'a dyn Fn(&[f64], &mut [f64]),
    pub b: &'a dyn Fn(&[f64], &mut [f64]),
    pub a_inf: f64,
    pub b_inf: f64,
}

/// The settled lowest pairs: `values` ascending, `vectors` B-orthonormal (pair j at `vectors[j * n..(j + 1) * n]`),
/// `eta` each pair's backward error from fresh products, the steps taken, whether the block stopped at the floor, and
/// the bytes the solve held at most ([`lobpcg_bytes`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Eigen {
    pub values: Vec<f64>,
    pub vectors: Vec<f64>,
    pub eta: Vec<f64>,
    pub iterations: usize,
    pub floor: bool,
    pub bytes: usize,
}

/// The most bytes [`lobpcg_watched`] holds for order `n`, `nev` pairs and `block` columns: the arena (15 block n values),
/// the residual (n), the returned pairs (nev (n + 2)), and the small work ([`lobpcg_dense_bytes`]: the Gram matrix and
/// `jacobi_sym`'s copies, at most 5 k² + 2 k values for k = 3 block, the slot lists 2 k and the block's values and
/// errors 2 block). The counted heap is at most this and at least it less the small work (tests/lobpcg.rs).
pub fn lobpcg_bytes(n: usize, nev: usize, block: usize) -> usize {
    let big = block
        .saturating_mul(15)
        .saturating_mul(n)
        .saturating_add(n)
        .saturating_add(nev.saturating_mul(n.saturating_add(2)));
    big.saturating_mul(F).saturating_add(lobpcg_dense_bytes(block))
}

/// The small work of [`lobpcg_bytes`]: the stated bound between it and the counted heap.
pub fn lobpcg_dense_bytes(block: usize) -> usize {
    let k = block.saturating_mul(3);
    k.saturating_mul(k)
        .saturating_mul(5)
        .saturating_add(k.saturating_mul(4))
        .saturating_add(block.saturating_mul(2))
        .saturating_mul(F)
}

fn dot(x: &[f64], y: &[f64]) -> f64 {
    let mut s = 0.0;
    for i in 0..x.len() {
        s += x[i] * y[i];
    }
    s
}

fn inf(x: &[f64]) -> f64 {
    let mut m = 0.0f64;
    for v in x {
        m = m.max(libm::fabs(*v));
    }
    m
}

/// The arena: slot s holds v, A v, B v, each n long.
struct Arena {
    n: usize,
    d: Vec<f64>,
}

impl Arena {
    fn v(&self, s: usize) -> &[f64] {
        &self.d[3 * self.n * s..3 * self.n * s + self.n]
    }
    fn av(&self, s: usize) -> &[f64] {
        &self.d[3 * self.n * s + self.n..3 * self.n * s + 2 * self.n]
    }
    fn bv(&self, s: usize) -> &[f64] {
        &self.d[3 * self.n * s + 2 * self.n..3 * self.n * (s + 1)]
    }
    fn slot_mut(&mut self, s: usize) -> &mut [f64] {
        &mut self.d[3 * self.n * s..3 * self.n * (s + 1)]
    }
    /// Recompute slot s's images from its v.
    fn fresh(&mut self, s: usize, p: &Pencil) {
        let n = self.n;
        let slot = self.slot_mut(s);
        let (v, rest) = slot.split_at_mut(n);
        let (av, bv) = rest.split_at_mut(n);
        (p.a)(v, av);
        (p.b)(v, bv);
    }
    /// slot t -= h slot s (all three parts); s != t.
    fn sub(&mut self, t: usize, h: f64, s: usize) {
        let w = 3 * self.n;
        let (lo, hi) = if s < t { (s, t) } else { (t, s) };
        let (a, b) = self.d.split_at_mut(w * hi);
        let (src, dst) = if s < t { (&a[w * lo..w * (lo + 1)], &mut b[..w]) } else { (&b[..w] as &[f64], &mut a[w * lo..w * (lo + 1)]) };
        for i in 0..w {
            dst[i] -= h * src[i];
        }
    }
    /// slot t += c slot s (all three parts); s != t.
    fn add(&mut self, t: usize, c: f64, s: usize) {
        self.sub(t, -c, s);
    }
    fn scale(&mut self, s: usize, c: f64) {
        for x in self.slot_mut(s) {
            *x *= c;
        }
    }
    fn zero(&mut self, s: usize) {
        for x in self.slot_mut(s) {
            *x = 0.0;
        }
    }
    fn copy(&mut self, from: usize, to: usize) {
        let w = 3 * self.n;
        self.d.copy_within(w * from..w * (from + 1), w * to);
    }
}

/// B-orthonormalise the slots `cols` in order (MGS twice; images by linearity unless the column lost over half its
/// B-norm, then recomputed); returns the kept slots and how many of them came from the first `first` of `cols`.
fn b_orth(ar: &mut Arena, p: &Pencil, cols: &[usize], first: usize) -> (Vec<usize>, usize) {
    let mut q: Vec<usize> = Vec::with_capacity(cols.len());
    let mut qx = 0;
    for (j, &c) in cols.iter().enumerate() {
        let n0 = libm::sqrt(dot(ar.v(c), ar.bv(c)).max(0.0));
        if !(n0 > 0.0) {
            continue;
        }
        for _pass in 0..2 {
            for &qi in &q {
                let h = dot(ar.v(c), ar.bv(qi));
                ar.sub(c, h, qi);
            }
        }
        let mut nn = libm::sqrt(dot(ar.v(c), ar.bv(c)).max(0.0));
        if nn > 1e-8 * n0 && nn < 0.5 * n0 {
            ar.fresh(c, p);
            nn = libm::sqrt(dot(ar.v(c), ar.bv(c)).max(0.0));
        }
        if nn > 1e-8 * n0 {
            ar.scale(c, 1.0 / nn);
            q.push(c);
            if j < first {
                qx += 1;
            }
        }
    }
    (q, qx)
}

/// The `nev` lowest pairs of the pencil by LOBPCG with `block` >= `nev` columns, `t` the preconditioner (z = T r),
/// `proj` the caller's projection onto its subspace (held rows zeroed, free motions removed), applied to the start block
/// and to every preconditioned residual. `watch(step, worst η)` is asked before every step: false stops,
/// `SolveRefusal::Stopped { at: "eigen" }`, nothing held. Refusals: `Parameter { "nev" }` (nev 0 or past `block`),
/// `Parameter { "block" }` (block past n), `TooLarge` ([`lobpcg_bytes`] past `budget`), `Dimension { "modes" }` (the
/// caller's subspace holds fewer than `nev` independent vectors), `NotConverged { iterations, residual: worst η }`.
#[allow(clippy::too_many_arguments)]
pub fn lobpcg_watched(
    p: &Pencil,
    t: &mut dyn FnMut(&[f64], &mut [f64]),
    proj: &dyn Fn(&mut [f64]),
    nev: usize,
    block: usize,
    eta_tol: f64,
    max_iter: usize,
    budget: usize,
    watch: &mut dyn FnMut(usize, f64) -> bool,
) -> Result<Eigen, SolveRefusal> {
    let n = p.n;
    if nev == 0 || nev > block {
        return Err(SolveRefusal::Parameter { name: "nev" });
    }
    if block > n {
        return Err(SolveRefusal::Parameter { name: "block" });
    }
    if !(eta_tol > 0.0) {
        return Err(SolveRefusal::Parameter { name: "eta_tol" });
    }
    let bytes = lobpcg_bytes(n, nev, block);
    if bytes > budget {
        return Err(SolveRefusal::TooLarge { n, bytes, budget });
    }
    let m = block;
    let (sx, sw, sp, snx, snp) = (0, m, 2 * m, 3 * m, 4 * m);
    let mut ar = Arena { n, d: vec![0.0; 15 * m * n] };
    let mut r = vec![0.0f64; n];
    let mut rng = SplitMix64::new(LOBPCG_SEED);
    for j in 0..m {
        let s = ar.slot_mut(sx + j);
        for i in 0..n {
            s[i] = rng.next_f64() - 0.5;
        }
        proj(&mut s[..n]);
        ar.fresh(sx + j, p);
    }
    let mut nx = m;
    let mut np = 0;
    let mut vals = vec![0.0f64; m];
    let mut eta = vec![1.0f64; m];
    let mut worst = f64::INFINITY;
    let mut best = f64::INFINITY;
    let mut since = 0usize;
    let mut refreshed = 0usize;
    let mut it = 0usize;
    let eta_of = |ar: &Arena, s: usize, lam: f64, r: &mut [f64]| -> f64 {
        let (av, bv) = (ar.av(s), ar.bv(s));
        for i in 0..n {
            r[i] = av[i] - lam * bv[i];
        }
        let den = (p.a_inf + libm::fabs(lam) * p.b_inf) * inf(ar.v(s));
        if den > 0.0 { inf(r) / den } else { f64::INFINITY }
    };
    let floor = loop {
        if !watch(it, worst) {
            return Err(SolveRefusal::Stopped { at: "eigen" });
        }
        let mut cols: Vec<usize> = (0..nx).map(|j| sx + j).collect();
        if it > 0 {
            for j in 0..nx {
                let (av, bv) = (ar.av(sx + j), ar.bv(sx + j));
                for i in 0..n {
                    r[i] = av[i] - vals[j] * bv[i];
                }
                let s = ar.slot_mut(sw + j);
                t(&r, &mut s[..n]);
                proj(&mut s[..n]);
                ar.fresh(sw + j, p);
                cols.push(sw + j);
            }
            cols.extend((0..np).map(|j| sp + j));
        }
        let (q, qx) = b_orth(&mut ar, p, &cols, nx);
        let k = q.len();
        if k < nev {
            return Err(SolveRefusal::Dimension { what: "modes", expected: nev, got: k });
        }
        let mut ga = vec![0.0f64; k * k];
        for i in 0..k {
            for j in i..k {
                let v = 0.5 * (dot(ar.v(q[i]), ar.av(q[j])) + dot(ar.v(q[j]), ar.av(q[i])));
                ga[i * k + j] = v;
                ga[j * k + i] = v;
            }
        }
        let (lv, vecs) = jacobi_sym(&ga, k);
        drop(ga);
        let take = m.min(k);
        for c in 0..take {
            ar.zero(snx + c);
            ar.zero(snp + c);
            for (j, &qj) in q.iter().enumerate() {
                let coef = vecs[j * k + c];
                ar.add(snx + c, coef, qj);
                if j >= qx {
                    ar.add(snp + c, coef, qj);
                }
            }
        }
        for c in 0..take {
            ar.copy(snx + c, sx + c);
            ar.copy(snp + c, sp + c);
            vals[c] = lv[c];
        }
        nx = take;
        np = if it > 0 { take } else { 0 };
        it += 1;
        worst = 0.0;
        for j in 0..nev {
            eta[j] = eta_of(&ar, sx + j, vals[j], &mut r);
            worst = worst.max(eta[j]);
        }
        if worst <= 0.5 * best {
            best = worst;
            since = 0;
        } else {
            since += 1;
        }
        let stalled = since >= LOBPCG_STALL && worst <= LOBPCG_FLOOR;
        if worst <= eta_tol || stalled {
            // The η of record, from fresh products.
            let mut fresh_worst = 0.0f64;
            for j in 0..nev {
                ar.copy(sx + j, snx + j);
                ar.fresh(snx + j, p);
                eta[j] = eta_of(&ar, snx + j, vals[j], &mut r);
                fresh_worst = fresh_worst.max(eta[j]);
            }
            let tol = if stalled { LOBPCG_FLOOR } else { eta_tol };
            if fresh_worst <= 10.0 * tol {
                break stalled && fresh_worst > eta_tol;
            }
            // The kept images drifted: recompute every column's, and go on.
            refreshed += 1;
            for j in 0..nx {
                ar.fresh(sx + j, p);
            }
            for j in 0..np {
                ar.fresh(sp + j, p);
            }
            best = f64::INFINITY;
            since = 0;
            if refreshed > 3 {
                return Err(SolveRefusal::NotConverged { iterations: it, residual: fresh_worst });
            }
        }
        if it >= max_iter {
            return Err(SolveRefusal::NotConverged { iterations: it, residual: worst });
        }
    };
    let mut vectors = Vec::with_capacity(nev * n);
    for j in 0..nev {
        vectors.extend_from_slice(ar.v(sx + j));
    }
    drop(ar);
    Ok(Eigen { values: vals[..nev].to_vec(), vectors, eta: eta[..nev].to_vec(), iterations: it, floor, bytes })
}
