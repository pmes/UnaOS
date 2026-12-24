// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: the dense kernels the CAD cores share — the symmetric Jacobi eigen, the Cholesky solve and splitmix64
//! (VUG-GEOM-LINALG, LEDGER SR520); sketch_core, photo_core and scan_core carry no private copy.
//!
//! * [`jacobi_sym`]: cyclic Jacobi rotations (Numerical Recipes §11.1) on a small symmetric matrix (n <= 9 is the use:
//!   scan_core's 3 x 3 covariances, photo_core's 9 x 9 DLT AᵀA), the eigenpairs sorted ascending by value.
//! * [`cholesky_solve`]: `a x = b` for symmetric positive-definite `a` (sketch_core's damped normal equations, scan_core
//!   pose.rs's 6x6 ICP step, graph.rs's dense pose graph and separator system).
//! * [`cholesky_profile`] + [`cholesky_substitute`]: the same Cholesky over an envelope (row `i`'s first structurally
//!   non-zero column), scan_core graph.rs's submap interiors (VUGGEOMLINALGSCAN, LEDGER SR540: VUGSCANSUBMAP SR522's
//!   `factor` / `substitute` moved here). The dense solve IS the all-zero profile: one loop, the same flops in the
//!   same order.
//! * [`SplitMix64`]: Steele, Lea & Flood's splitmix64 (OOPSLA 2014; Vigna's splitmix64.c), the deterministic sampler and
//!   noise source; each caller owns its seed, so a measurement is bit-reproducible.
//!
//! The sparse symmetric roads (VUGLINALGSPARSE, LEDGER SR1324; the solver fea_core's studies run on):
//!
//! * [`SymCsr`]: the upper triangle (diagonal always stored, first in its row) in compressed sparse rows, assembled
//!   from triplets by two stable counting sorts with duplicates summed in input order ([`SymCsr::from_triplets`]), or
//!   from full symmetric triplets with the symmetry checked by name ([`SymCsr::from_full_triplets`]); `mul` is y = A x.
//! * [`rcm`]: reverse Cuthill-McKee (George & Liu 1981, §4.3) from a George-Liu pseudo-peripheral node; [`profile`] the
//!   envelope size it shrinks.
//! * [`EnvelopeFactor`]: the envelope Cholesky after RCM on the SAME `factor_by` / `substitute_by` pair as
//!   [`cholesky_profile`], over packed envelope storage; a non-positive pivot refuses by its original row.
//! * [`solve_pcg`]: preconditioned conjugate gradient (Saad 2003, Alg. 9.1) with 3x3 block-Jacobi or IC(0), stopping on
//!   the caller's relative residual and returning the TRUE residual it reached.
//! * Every allocating road takes a byte budget and refuses [`SolveRefusal::TooLarge`] before the allocation that would
//!   pass it; every unsupported input is a named [`SolveRefusal`], never a panic and never a partial answer.
//! * FEAROUNDHOLE (LEDGER SR1407): [`EnvelopeFactor::plan`] states what the envelope factor will cost BEFORE its values
//!   are allocated (the RCM order, the envelope, the multiply-adds Σ w_i² / 2 with w_i = i − first_i, the bytes), so a
//!   caller can choose a road by cost, not only by bytes; [`EnvelopeFactor::factor_watched`] and [`solve_pcg_watched`]
//!   call the caller's `watch` (the fraction done so far, never decreasing) at every 64th column of the factor and every
//!   PCG iteration, and stop with [`SolveRefusal::Stopped`] when it answers false, holding nothing afterwards (every
//!   buffer is a local, dropped on return). [`solve_pcg_watched`] takes the IC(0) diagonal-shift schedule explicitly
//!   (`shifts`, tried in order on a breakdown, Manteuffel's shifted incomplete factorization, Math. Comp. 34 (1980)
//!   473-497, recalled) and reports the shift it used in [`Solution::shift`]; [`solve_pcg`] is the schedule `[0]`, so it
//!   still refuses `IcBreakdown` and never shifts. The un-watched fns are the watched ones with a watch that always
//!   continues: the same bits.
//!
//! Slice-shaped, row-major, pure; never panics on a short slice (a named empty or `false` answer). Mat3 / Mat4 stay the
//! fixed-size types.

use alloc::vec::Vec;

/// Eigen-decomposition of the symmetric n x n `a` (row-major; read, not changed) by cyclic Jacobi rotations: the
/// eigenvalues ascending and the eigenvectors as the COLUMNS of the returned row-major n x n matrix (column j belongs
/// to value j). The order is a stable sort on strict `<`, so column 0 is the first strict minimum of the unsorted
/// diagonal. At most 100 sweeps; a sweep starts only while the off-diagonal mass exceeds `norm · ε²`. A slice shorter
/// than `n · n` yields two empty vectors.
pub fn jacobi_sym(a: &[f64], n: usize) -> (Vec<f64>, Vec<f64>) {
    if a.len() < n * n {
        return (Vec::new(), Vec::new());
    }
    let mut a: Vec<f64> = a[..n * n].to_vec();
    let mut v: Vec<f64> = (0..n * n).map(|k| if k / n == k % n { 1.0 } else { 0.0 }).collect();
    for _ in 0..100 {
        let mut off = 0.0;
        let mut norm = 0.0;
        for p in 0..n {
            for q in 0..n {
                let x = a[p * n + q];
                norm += x * x;
                if p < q {
                    off += x * x;
                }
            }
        }
        if !(off > norm * (f64::EPSILON * f64::EPSILON)) {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let apq = a[p * n + q];
                if apq == 0.0 {
                    continue;
                }
                let theta = (a[q * n + q] - a[p * n + p]) / (2.0 * apq);
                let t = if theta >= 0.0 {
                    1.0 / (theta + libm::sqrt(theta * theta + 1.0))
                } else {
                    -1.0 / (-theta + libm::sqrt(theta * theta + 1.0))
                };
                let c = 1.0 / libm::sqrt(t * t + 1.0);
                let s = t * c;
                for k in 0..n {
                    let akp = a[k * n + p];
                    let akq = a[k * n + q];
                    a[k * n + p] = c * akp - s * akq;
                    a[k * n + q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let apk = a[p * n + k];
                    let aqk = a[q * n + k];
                    a[p * n + k] = c * apk - s * aqk;
                    a[q * n + k] = s * apk + c * aqk;
                }
                for k in 0..n {
                    let vkp = v[k * n + p];
                    let vkq = v[k * n + q];
                    v[k * n + p] = c * vkp - s * vkq;
                    v[k * n + q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let vals: Vec<f64> = (0..n).map(|i| a[i * n + i]).collect();
    // Stable insertion sort of the column order on strict `<` (an element moves left only past a strictly larger one).
    let mut order: Vec<usize> = (0..n).collect();
    for i in 1..n {
        let mut j = i;
        while j > 0 && vals[order[j]] < vals[order[j - 1]] {
            order.swap(j, j - 1);
            j -= 1;
        }
    }
    let sorted: Vec<f64> = order.iter().map(|&k| vals[k]).collect();
    let mut vecs = Vec::with_capacity(n * n);
    for r in 0..n {
        for &k in &order {
            vecs.push(v[r * n + k]);
        }
    }
    (sorted, vecs)
}

/// Solve `a x = b` for symmetric positive-definite `a` (m x m, row-major, its lower triangle read and overwritten by its
/// Cholesky factor); `b` becomes `x`. False when a pivot is not positive (the caller raises its damping) or a slice is
/// shorter than `m · m` / `m`. The all-zero profile of [`cholesky_profile`] + [`cholesky_substitute`] (SR540).
pub fn cholesky_solve(a: &mut [f64], m: usize, b: &mut [f64]) -> bool {
    if a.len() < m * m || b.len() < m {
        return false;
    }
    let at = |i: usize, k: usize| i * m + k;
    if factor_by(a, m, |_| 0, at).is_err() {
        return false;
    }
    substitute_by(a, m, |_| 0, at, b);
    true
}

/// The Cholesky factor `L` of the symmetric positive-definite `a` (m x m, row-major, lower triangle read) in place,
/// over the envelope `first[row]` (the row's first structurally non-zero column, `first[i] <= i`; `L` keeps the
/// envelope, so nothing left of it is read or written). False on a pivot that is not positive or a slice shorter
/// than `m · m` / `m`. VUGGEOMLINALGSCAN (SR540): VUGSCANSUBMAP's (SR522) `factor`, moved from scan_core graph.rs.
pub fn cholesky_profile(a: &mut [f64], m: usize, first: &[usize]) -> bool {
    if a.len() < m * m || first.len() < m {
        return false;
    }
    factor_by(a, m, |i| first[i], |i, k| i * m + k).is_ok()
}

/// `b` <- `(L·Lᵀ)⁻¹ b` for [`cholesky_profile`]'s `L` over the same envelope (row-form substitutions). False (and `b`
/// untouched) when a slice is shorter than `m · m` / `m`. VUGGEOMLINALGSCAN (SR540): SR522's `substitute`, moved.
pub fn cholesky_substitute(a: &[f64], m: usize, first: &[usize], b: &mut [f64]) -> bool {
    if a.len() < m * m || first.len() < m || b.len() < m {
        return false;
    }
    substitute_by(a, m, |i| first[i], |i, k| i * m + k, b);
    true
}

/// The one Cholesky loop (SR522's `factor`, the profile read through `first`): the dense call passes `|_| 0`, which
/// skips nothing and starts every sum at column 0 (SR520's dense loop, flop for flop). `at(i, k)` is the slice position
/// of entry (i, k): `i * m + k` for the dense row-major callers, `start[i] + k - first[i]` for the packed envelope of
/// [`EnvelopeFactor`] (VUGLINALGSPARSE SR1324; an index function changes no arithmetic, tests/dense_bits.rs pins the
/// bits). `Err((j, d))` names the first pivot `j` whose value `d` is not positive and finite.
fn factor_by(
    a: &mut [f64],
    m: usize,
    first: impl Fn(usize) -> usize,
    at: impl Fn(usize, usize) -> usize,
) -> Result<(), (usize, f64)> {
    match factor_watched_by(a, m, first, at, &mut |_| true) {
        Ok(()) => Ok(()),
        Err(Factored::Pivot(j, d)) => Err((j, d)),
        // A watch that always continues never stops.
        Err(Factored::Stopped) => Ok(()),
    }
}

/// Why [`factor_watched_by`] did not finish.
enum Factored {
    Pivot(usize, f64),
    Stopped,
}

/// FEAROUNDHOLE (SR1407): `factor_by`'s loop with `watch(j)` asked before every 64th column `j` (false stops it). The
/// arithmetic is `factor_by`'s, flop for flop: the check reads no value.
fn factor_watched_by(
    a: &mut [f64],
    m: usize,
    first: impl Fn(usize) -> usize,
    at: impl Fn(usize, usize) -> usize,
    watch: &mut dyn FnMut(usize) -> bool,
) -> Result<(), Factored> {
    let reach = reach(m, &first);
    for j in 0..m {
        if j % 64 == 0 && !watch(j) {
            return Err(Factored::Stopped);
        }
        let mut d = a[at(j, j)];
        for k in first(j)..j {
            d -= a[at(j, k)] * a[at(j, k)];
        }
        if !(d > 0.0) || !d.is_finite() {
            return Err(Factored::Pivot(j, d));
        }
        let l = libm::sqrt(d);
        a[at(j, j)] = l;
        for i in j + 1..m.min(j + reach + 1) {
            if first(i) > j {
                continue;
            }
            let mut s = a[at(i, j)];
            for k in first(i).max(first(j))..j {
                s -= a[at(i, k)] * a[at(j, k)];
            }
            a[at(i, j)] = s / l;
        }
    }
    Ok(())
}

/// LINALG-REACH (LEDGER SR1660): the widest row left of its diagonal: no row past column `j` plus this holds column `j`, so the loops
/// that look for the rows holding a column stop there. They skipped those rows one by one before: the same arithmetic, bit for bit.
fn reach(m: usize, first: &impl Fn(usize) -> usize) -> usize {
    (0..m).map(|i| i - first(i)).max().unwrap_or(0)
}

/// The two triangular solves over `factor_by`'s `L` (SR522's `substitute`, the profile read through `first`, the
/// storage through `at`).
fn substitute_by(a: &[f64], m: usize, first: impl Fn(usize) -> usize, at: impl Fn(usize, usize) -> usize, b: &mut [f64]) {
    let reach = reach(m, &first);
    for i in 0..m {
        let mut s = b[i];
        for k in first(i)..i {
            s -= a[at(i, k)] * b[k];
        }
        b[i] = s / a[at(i, i)];
    }
    for i in (0..m).rev() {
        let mut s = b[i];
        for k in i + 1..m.min(i + reach + 1) {
            if first(k) <= i {
                s -= a[at(k, i)] * b[k];
            }
        }
        b[i] = s / a[at(i, i)];
    }
}

/// splitmix64 (Steele, Lea & Flood 2014): the deterministic sampler and noise source of the CAD cores.
#[derive(Clone, Debug)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> SplitMix64 {
        SplitMix64(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1) (the top 53 bits).
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// `next_u64() % n`; 0 without drawing when `n == 0`.
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        (self.next_u64() % n as u64) as usize
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The sparse symmetric roads (VUGLINALGSPARSE, LEDGER SR1324).
// ---------------------------------------------------------------------------------------------------------------------

mod block;
pub mod lobpcg;
pub mod sa;
pub use block::BLOCK;

/// Bytes of one index word and one value word: the budget arithmetic counts exactly what the roads allocate.
const W: usize = core::mem::size_of::<usize>();
const F: usize = core::mem::size_of::<f64>();

/// A named refusal of the sparse roads. Nothing here is a wrong number or a partial answer.
#[derive(Clone, Debug, PartialEq)]
pub enum SolveRefusal {
    /// A Cholesky pivot (the envelope road's, or a 3x3 diagonal block's under block-Jacobi) was not positive and finite.
    /// `pivot` is the ORIGINAL row index, `value` the pivot before its square root. A diagonal block of a symmetric
    /// positive-definite matrix is positive definite, so the name is true for both.
    NotPositiveDefinite { pivot: usize, value: f64 },
    /// Conjugate gradient met a search direction with pᵀAp <= 0 (or NaN): the matrix is not positive definite.
    Indefinite { iteration: usize, curvature: f64 },
    /// IC(0) met a non-positive pivot. This does NOT prove the matrix indefinite (zero fill can break down on an SPD
    /// matrix); the caller may take block-Jacobi, or pass a shift schedule to [`solve_pcg_watched`] (the last shift's
    /// breakdown is what this names). No shift is ever applied silently.
    IcBreakdown { pivot: usize, value: f64 },
    /// FEAROUNDHOLE (SR1407): the caller's watch answered false; `at` is "factor" (the envelope factor), "ic0" (the
    /// incomplete factor) or "iterate" (PCG). Nothing is returned and nothing is held.
    Stopped { at: &'static str },
    /// PCG reached `max_iter`; `residual` is the TRUE relative residual ‖b − A x‖₂ / ‖b‖₂ at the last iterate.
    NotConverged { iterations: usize, residual: f64 },
    /// The road would allocate `bytes` (for an `n`-row matrix), past the caller's `budget`; checked before allocating.
    TooLarge { n: usize, bytes: usize, budget: usize },
    /// Triplet `entry` names a row or column >= `n`.
    OutOfRange { entry: usize, row: usize, col: usize, n: usize },
    /// Triplet `entry` lies below the diagonal: [`SymCsr::from_triplets`] takes the UPPER triangle, so a full-matrix
    /// caller never doubles an off-diagonal silently ([`SymCsr::from_full_triplets`] takes both halves).
    Lower { entry: usize, row: usize, col: usize },
    /// A non-finite value: `what` is "triplet" or "rhs", `index` the entry.
    NonFinite { what: &'static str, index: usize },
    /// A length that does not match: `what` is "rhs", "x", "y", "perm" or "matrix" (the order of the matrix handed to
    /// [`EnvelopeFactor::solve`] differs from the one it factored).
    Dimension { what: &'static str, expected: usize, got: usize },
    /// `perm[position] = value` is out of range or repeats an earlier value: not a permutation.
    NotPermutation { position: usize, value: usize },
    /// 3x3 block-Jacobi on a matrix whose order is not a multiple of 3.
    BlockSize { n: usize },
    /// The full-triplet pair (row, col) / (col, row) differ past the caller's relative tolerance.
    Asymmetric { row: usize, col: usize, upper: f64, lower: f64 },
    /// A parameter out of its domain: `name` is "rel_tol".
    Parameter { name: &'static str },
    /// [`SymCsr::from_parts`] was handed a malformed upper-triangle CSR: `why` is "row starts" (`row_start[0]` not 0, a
    /// decreasing start, or `row_start[n]` not the column count), "diagonal not first" (an empty row, or a row whose first
    /// column is not its own index) or "columns not ascending" (a repeated or unsorted column); `row` is the row,
    /// `entry` the offending position in `col` (for "row starts", the start value read).
    Pattern { row: usize, entry: usize, why: &'static str },
    /// FEA-SCALE SR1470: smoothed aggregation could not coarsen: level `level` kept `n` unknowns, past both
    /// [`sa::SA_STALL`] of the level above and [`sa::SA_COARSE`] (the caller takes another preconditioner).
    Coarsening { level: usize, n: usize },
}

/// `sum(count · size)` saturating, so an absurd size refuses as TooLarge instead of wrapping.
fn bytes_of(parts: &[(usize, usize)]) -> usize {
    parts.iter().fold(0usize, |acc, &(count, size)| acc.saturating_add(count.saturating_mul(size)))
}

fn within(n: usize, bytes: usize, budget: usize) -> Result<(), SolveRefusal> {
    if bytes > budget { Err(SolveRefusal::TooLarge { n, bytes, budget }) } else { Ok(()) }
}

/// A symmetric matrix as its upper triangle in compressed sparse rows: row `i` holds columns `>= i` ascending, the
/// diagonal always first (an absent diagonal is stored as an explicit 0.0, so it refuses as a zero pivot, never as an
/// index error). The fields are private: every index the roads read was validated at assembly.
#[derive(Clone, Debug, PartialEq)]
pub struct SymCsr {
    n: usize,
    row_start: Vec<usize>,
    col: Vec<usize>,
    val: Vec<f64>,
}

impl SymCsr {
    /// The bytes [`SymCsr::from_triplets`] may allocate for `t` triplets of an order-`n` matrix (an upper bound: the
    /// two sort buffers, the count array, the row starts and at most t + n stored entries).
    pub fn assembly_bytes(n: usize, t: usize) -> usize {
        bytes_of(&[(t, W), (t, W), (n.saturating_add(1), W), (n.saturating_add(1), W), (t.saturating_add(n), W + F)])
    }

    /// Assemble from `(row, col, value)` triplets of the UPPER triangle (`row <= col`); duplicates are summed in input
    /// order, so the bits are a function of the input sequence alone. Every triplet is validated first (OutOfRange,
    /// Lower, NonFinite by entry), then [`SymCsr::assembly_bytes`] is checked against `budget` before any allocation.
    /// The order is two stable counting sorts (by column, then by row): O(t + n), no comparison sort, no hash.
    pub fn from_triplets(n: usize, t: &[(usize, usize, f64)], budget: usize) -> Result<SymCsr, SolveRefusal> {
        for (e, &(r, c, v)) in t.iter().enumerate() {
            if r >= n || c >= n {
                return Err(SolveRefusal::OutOfRange { entry: e, row: r, col: c, n });
            }
            if r > c {
                return Err(SolveRefusal::Lower { entry: e, row: r, col: c });
            }
            if !v.is_finite() {
                return Err(SolveRefusal::NonFinite { what: "triplet", index: e });
            }
        }
        within(n, SymCsr::assembly_bytes(n, t.len()), budget)?;
        let mut cnt = alloc::vec![0usize; n + 1];
        for &(_, c, _) in t {
            cnt[c + 1] += 1;
        }
        for i in 0..n {
            cnt[i + 1] += cnt[i];
        }
        let mut byc = alloc::vec![0usize; t.len()];
        for (e, &(_, c, _)) in t.iter().enumerate() {
            byc[cnt[c]] = e;
            cnt[c] += 1;
        }
        cnt.iter_mut().for_each(|x| *x = 0);
        for &(r, _, _) in t {
            cnt[r + 1] += 1;
        }
        for i in 0..n {
            cnt[i + 1] += cnt[i];
        }
        let mut ord = alloc::vec![0usize; t.len()];
        for &e in &byc {
            let r = t[e].0;
            ord[cnt[r]] = e;
            cnt[r] += 1;
        }
        drop(byc);
        drop(cnt);
        // Count the distinct columns per row (plus the diagonal when absent).
        let mut row_start = alloc::vec![0usize; n + 1];
        let mut k = 0;
        for r in 0..n {
            let mut count = 1; // the diagonal slot
            let mut last = r;
            while k < ord.len() && t[ord[k]].0 == r {
                let c = t[ord[k]].1;
                if c != last {
                    count += 1;
                    last = c;
                }
                k += 1;
            }
            row_start[r + 1] = row_start[r] + count;
        }
        let nnz = row_start[n];
        let mut col = alloc::vec![0usize; nnz];
        let mut val = alloc::vec![0.0f64; nnz];
        let mut k = 0;
        for r in 0..n {
            let mut q = row_start[r];
            col[q] = r;
            let mut last = r;
            while k < ord.len() && t[ord[k]].0 == r {
                let (_, c, v) = t[ord[k]];
                if c == last {
                    val[q] += v;
                } else {
                    q += 1;
                    col[q] = c;
                    val[q] = v;
                    last = c;
                }
                k += 1;
            }
        }
        Ok(SymCsr { n, row_start, col, val })
    }

    /// Assemble from FULL symmetric triplets (both triangles, e.g. whole element matrices): the upper half is kept;
    /// each pair (i, j) / (j, i) with i < j, each summed over its duplicates, must agree to
    /// `|u − l| <= rel_tol · max(|u|, |l|)` or the call refuses [`SolveRefusal::Asymmetric`] by its row and column (an
    /// entry present on one side only is compared with 0). Validation as [`SymCsr::from_triplets`] by the ORIGINAL entry
    /// index; bytes: the two split triplet lists plus both assemblies, checked before allocating.
    pub fn from_full_triplets(
        n: usize,
        t: &[(usize, usize, f64)],
        rel_tol: f64,
        budget: usize,
    ) -> Result<SymCsr, SolveRefusal> {
        if !(rel_tol >= 0.0) || !rel_tol.is_finite() {
            return Err(SolveRefusal::Parameter { name: "rel_tol" });
        }
        for (e, &(r, c, v)) in t.iter().enumerate() {
            if r >= n || c >= n {
                return Err(SolveRefusal::OutOfRange { entry: e, row: r, col: c, n });
            }
            if !v.is_finite() {
                return Err(SolveRefusal::NonFinite { what: "triplet", index: e });
            }
        }
        let tl = t.iter().filter(|&&(r, c, _)| r > c).count();
        let tu = t.len() - tl;
        let tsize = core::mem::size_of::<(usize, usize, f64)>();
        let bytes = bytes_of(&[(t.len(), tsize)])
            .saturating_add(SymCsr::assembly_bytes(n, tu))
            .saturating_add(SymCsr::assembly_bytes(n, tl));
        within(n, bytes, budget)?;
        let mut up = Vec::with_capacity(tu);
        let mut lo = Vec::with_capacity(tl);
        for &(r, c, v) in t {
            if r > c { lo.push((c, r, v)) } else { up.push((r, c, v)) }
        }
        let u = SymCsr::from_triplets(n, &up, usize::MAX)?;
        drop(up);
        let l = SymCsr::from_triplets(n, &lo, usize::MAX)?;
        drop(lo);
        for r in 0..n {
            // Merge the strictly-upper columns of both rows (the diagonal slot is first in each and skipped).
            let (uc, uv) = u.row(r);
            let (lc, lv) = l.row(r);
            let (mut p, mut q) = (1, 1);
            while p < uc.len() || q < lc.len() {
                let cu = if p < uc.len() { uc[p] } else { usize::MAX };
                let cl = if q < lc.len() { lc[q] } else { usize::MAX };
                let (c, a, b) = if cu == cl {
                    p += 1;
                    q += 1;
                    (cu, uv[p - 1], lv[q - 1])
                } else if cu < cl {
                    p += 1;
                    (cu, uv[p - 1], 0.0)
                } else {
                    q += 1;
                    (cl, 0.0, lv[q - 1])
                };
                if !(libm::fabs(a - b) <= rel_tol * libm::fmax(libm::fabs(a), libm::fabs(b))) {
                    return Err(SolveRefusal::Asymmetric { row: r, col: c, upper: a, lower: b });
                }
            }
        }
        Ok(u)
    }

    /// The bytes a [`SymCsr`] of order `n` with `nnz` stored entries holds: the row starts plus one column index and one
    /// value per entry, saturating (VUGFEASTREAM, LEDGER SR1342). A caller building the parts for
    /// [`SymCsr::from_parts`] checks this against its budget BEFORE it allocates them.
    pub fn csr_bytes(n: usize, nnz: usize) -> usize {
        bytes_of(&[(n.saturating_add(1), W), (nnz, W + F)])
    }

    /// Take an upper-triangle CSR the caller built itself (VUGFEASTREAM, LEDGER SR1342): `row_start` (n + 1 starts), `col`
    /// and `val` (one per stored entry), in exactly the form [`SymCsr::from_triplets`] produces — each row holds columns
    /// `>= row` strictly ascending, its diagonal first and always present. The Vecs are MOVED in, nothing is allocated, so
    /// there is no budget here: the caller must have checked [`SymCsr::csr_bytes`] (and its own temporaries) against its
    /// budget before allocating them. One O(nnz) pass validates, each a named refusal: `Dimension` ("row_start", "val"),
    /// `Pattern` ("row starts", "diagonal not first", "columns not ascending"), `OutOfRange`, `Lower`, `NonFinite`
    /// ("value"), by row and entry.
    pub fn from_parts(n: usize, row_start: Vec<usize>, col: Vec<usize>, val: Vec<f64>) -> Result<SymCsr, SolveRefusal> {
        if row_start.len() != n.saturating_add(1) {
            return Err(SolveRefusal::Dimension { what: "row_start", expected: n.saturating_add(1), got: row_start.len() });
        }
        if val.len() != col.len() {
            return Err(SolveRefusal::Dimension { what: "val", expected: col.len(), got: val.len() });
        }
        if row_start[0] != 0 {
            return Err(SolveRefusal::Pattern { row: 0, entry: row_start[0], why: "row starts" });
        }
        for r in 0..n {
            if row_start[r + 1] < row_start[r] {
                return Err(SolveRefusal::Pattern { row: r, entry: row_start[r + 1], why: "row starts" });
            }
        }
        if row_start[n] != col.len() {
            return Err(SolveRefusal::Pattern { row: n, entry: row_start[n], why: "row starts" });
        }
        for r in 0..n {
            let (s, e) = (row_start[r], row_start[r + 1]);
            if s == e {
                return Err(SolveRefusal::Pattern { row: r, entry: s, why: "diagonal not first" });
            }
            for p in s..e {
                let c = col[p];
                if c >= n {
                    return Err(SolveRefusal::OutOfRange { entry: p, row: r, col: c, n });
                }
                if c < r {
                    return Err(SolveRefusal::Lower { entry: p, row: r, col: c });
                }
                if p == s && c != r {
                    return Err(SolveRefusal::Pattern { row: r, entry: p, why: "diagonal not first" });
                }
                if p > s && c <= col[p - 1] {
                    return Err(SolveRefusal::Pattern { row: r, entry: p, why: "columns not ascending" });
                }
                if !val[p].is_finite() {
                    return Err(SolveRefusal::NonFinite { what: "value", index: p });
                }
            }
        }
        Ok(SymCsr { n, row_start, col, val })
    }

    /// The order n.
    pub fn n(&self) -> usize {
        self.n
    }

    /// Stored entries of the upper triangle, diagonal included.
    pub fn nnz(&self) -> usize {
        self.col.len()
    }

    /// Row `i`'s stored columns (ascending, the diagonal first) and values; empty slices when `i >= n`.
    pub fn row(&self, i: usize) -> (&[usize], &[f64]) {
        if i >= self.n {
            return (&[], &[]);
        }
        let (s, e) = (self.row_start[i], self.row_start[i + 1]);
        (&self.col[s..e], &self.val[s..e])
    }

    /// `y = A x` with both triangles read from the upper storage, in row order (deterministic); no allocation.
    pub fn mul(&self, x: &[f64], y: &mut [f64]) -> Result<(), SolveRefusal> {
        if x.len() != self.n {
            return Err(SolveRefusal::Dimension { what: "x", expected: self.n, got: x.len() });
        }
        if y.len() != self.n {
            return Err(SolveRefusal::Dimension { what: "y", expected: self.n, got: y.len() });
        }
        y.iter_mut().for_each(|v| *v = 0.0);
        for r in 0..self.n {
            for p in self.row_start[r]..self.row_start[r + 1] {
                let (c, v) = (self.col[p], self.val[p]);
                y[r] += v * x[c];
                if c != r {
                    y[c] += v * x[r];
                }
            }
        }
        Ok(())
    }

    /// The envelope's `first[new]` under the numbering `new = map(old)` (`first[i] <= i`).
    fn envelope_first(&self, map: impl Fn(usize) -> usize, first: &mut [usize]) {
        for (i, f) in first.iter_mut().enumerate() {
            *f = i;
        }
        for r in 0..self.n {
            for p in self.row_start[r]..self.row_start[r + 1] {
                let (a, b) = (map(r), map(self.col[p]));
                let (hi, lo) = if a > b { (a, b) } else { (b, a) };
                if lo < first[hi] {
                    first[hi] = lo;
                }
            }
        }
    }
}

/// The bytes [`rcm`] allocates: the adjacency (both directions), the BFS queue, the visit stamps and the permutation.
/// Public (VUGFEASTREAM, LEDGER SR1342) so a caller counting its own peak reads this arithmetic instead of copying it.
pub fn rcm_bytes(a: &SymCsr) -> usize {
    let n = a.n;
    let off = a.nnz() - n;
    bytes_of(&[(n.saturating_add(1), W), (off.saturating_mul(2), W), (n.saturating_mul(3), W)])
}

/// Reverse Cuthill-McKee: `perm[new] = old`. George & Liu, "Computer Solution of Large Sparse Positive Definite
/// Systems" (1981), §4.3 (RCM) and §4.3.2 (the George-Liu pseudo-peripheral node finder). Components are taken in
/// order of their lowest unnumbered index; each starts at the pseudo-peripheral node found from that index (the
/// minimum-degree node of the last BFS level, ties to the lower index, repeated while the eccentricity grows); each
/// node's unnumbered neighbours are numbered by (degree, index) ascending; the whole order is reversed. Deterministic:
/// every choice has a total key. The bytes are checked against `budget` before allocating.
pub fn rcm(a: &SymCsr, budget: usize) -> Result<Vec<usize>, SolveRefusal> {
    let n = a.n;
    within(n, rcm_bytes(a), budget)?;
    let mut adj_start = alloc::vec![0usize; n + 1];
    for r in 0..n {
        for &c in &a.col[a.row_start[r] + 1..a.row_start[r + 1]] {
            adj_start[r + 1] += 1;
            adj_start[c + 1] += 1;
        }
    }
    for i in 0..n {
        adj_start[i + 1] += adj_start[i];
    }
    let mut queue = alloc::vec![0usize; n];
    let mut adj = alloc::vec![0usize; adj_start[n]];
    queue.copy_from_slice(&adj_start[..n]); // the fill cursor, before the queue's own use
    for r in 0..n {
        for &c in &a.col[a.row_start[r] + 1..a.row_start[r + 1]] {
            adj[queue[r]] = c;
            queue[r] += 1;
            adj[queue[c]] = r;
            queue[c] += 1;
        }
    }
    let deg = |v: usize| adj_start[v + 1] - adj_start[v];
    const NUMBERED: usize = usize::MAX;
    let mut stamp = alloc::vec![0usize; n];
    let mut id = 0usize;
    let mut perm = alloc::vec![0usize; n];
    // BFS level structure from `s` over unnumbered nodes: (height, last level's range in `queue`).
    let levels = |s: usize, stamp: &mut [usize], queue: &mut [usize], id: usize| -> (usize, usize, usize) {
        queue[0] = s;
        stamp[s] = id;
        let (mut ls, mut tail, mut height) = (0usize, 1usize, 0usize);
        loop {
            let end = tail;
            for qi in ls..end {
                let v = queue[qi];
                for &w in &adj[adj_start[v]..adj_start[v + 1]] {
                    if stamp[w] != id && stamp[w] != NUMBERED {
                        stamp[w] = id;
                        queue[tail] = w;
                        tail += 1;
                    }
                }
            }
            if tail == end {
                return (height, ls, end);
            }
            ls = end;
            height += 1;
        }
    };
    let mut pos = 0usize;
    let mut next = 0usize;
    while pos < n {
        while stamp[next] == NUMBERED {
            next += 1;
        }
        // George-Liu: from the lowest unnumbered index, move to a min-degree node of the last level while it deepens.
        let mut root = next;
        id += 1;
        let (mut h, mut ls, mut le) = levels(root, &mut stamp, &mut queue, id);
        loop {
            let mut x = queue[ls];
            for &v in &queue[ls + 1..le] {
                if (deg(v), v) < (deg(x), x) {
                    x = v;
                }
            }
            id += 1;
            let (h2, ls2, le2) = levels(x, &mut stamp, &mut queue, id);
            if h2 > h {
                root = x;
                h = h2;
                ls = ls2;
                le = le2;
            } else {
                break;
            }
        }
        // Cuthill-McKee from `root`.
        perm[pos] = root;
        stamp[root] = NUMBERED;
        let (mut head, mut tail) = (pos, pos + 1);
        while head < tail {
            let v = perm[head];
            head += 1;
            let run = tail;
            for &w in &adj[adj_start[v]..adj_start[v + 1]] {
                if stamp[w] != NUMBERED {
                    stamp[w] = NUMBERED;
                    perm[tail] = w;
                    tail += 1;
                }
            }
            for i in run + 1..tail {
                let mut j = i;
                while j > run && (deg(perm[j]), perm[j]) < (deg(perm[j - 1]), perm[j - 1]) {
                    perm.swap(j, j - 1);
                    j -= 1;
                }
            }
        }
        pos = tail;
    }
    perm.reverse();
    Ok(perm)
}

/// Validate `perm` (`perm[new] = old`) and fill `inv[old] = new`.
fn invert(perm: &[usize], inv: &mut [usize]) -> Result<(), SolveRefusal> {
    let n = inv.len();
    if perm.len() != n {
        return Err(SolveRefusal::Dimension { what: "perm", expected: n, got: perm.len() });
    }
    inv.iter_mut().for_each(|v| *v = usize::MAX);
    for (new, &old) in perm.iter().enumerate() {
        if old >= n || inv[old] != usize::MAX {
            return Err(SolveRefusal::NotPermutation { position: new, value: old });
        }
        inv[old] = new;
    }
    Ok(())
}

/// The envelope size Σ_i (i − f_i), f_i the first structurally non-zero column of row i of the lower triangle, in the
/// natural order (`perm = None`) or under `perm[new] = old` (George & Liu 1981, §4.1, |Env(A)|). Bytes: `first` and,
/// with a perm, its inverse, checked against `budget` first.
pub fn profile(a: &SymCsr, perm: Option<&[usize]>, budget: usize) -> Result<usize, SolveRefusal> {
    let n = a.n;
    within(n, bytes_of(&[(n, W), (if perm.is_some() { n } else { 0 }, W)]), budget)?;
    let mut first = alloc::vec![0usize; n];
    match perm {
        None => a.envelope_first(|i| i, &mut first),
        Some(p) => {
            let mut inv = alloc::vec![0usize; n];
            invert(p, &mut inv)?;
            a.envelope_first(|i| inv[i], &mut first);
        }
    }
    Ok(first.iter().enumerate().map(|(i, &f)| i - f).sum())
}

/// The answer of a sparse solve: `x`, the iterations taken (0 for the envelope road), the TRUE relative residual
/// ‖b − A x‖₂ / ‖b‖₂ it reached (the absolute ‖A x‖₂ when b = 0, which is 0 for x = 0), and the bytes the call
/// allowed itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    pub x: Vec<f64>,
    pub iterations: usize,
    pub residual: f64,
    pub bytes: usize,
    /// FEAROUNDHOLE (SR1407): the IC(0) diagonal shift alpha the preconditioner was factored with (the diagonal scaled by
    /// 1 + alpha); 0 on every other road and whenever the unshifted factor held.
    pub shift: f64,
    /// FEA-SCALE SR1470 (ruling (a), F1): Some(the normwise backward error |r|_inf / (|A|_inf |x|_inf + |b|_inf)) when
    /// the stop was AT THE ROUNDING FLOOR: the true residual missed `rel_tol` but met [`floor_bound`]; None when it met
    /// `rel_tol` (every solve that did before is the same bits) and on the direct road.
    pub floor: Option<f64>,
}

/// FEA-SCALE SR1470 (ruling (a), F1): the multiple of the f64 unit roundoff (eps = 2.22e-16) a normwise backward error
/// may reach and still be the arithmetic's own floor.
///
/// DERIVATION, measured (fea_core, release; SR1470's evidence). The floor-bound fixture is the 120 x 60 x 2 bending
/// plate (x = 0 fixed, 50 N down on x = 120), whose true relative residual stalls between 1e-8 and 3e-8 on every road:
///
/// | the plate | road | true residual reached | backward error | / eps |
/// |---|---|---|---|---|
/// | h 6, 15,894 DOF | PCG + smoothed aggregation (542 iterations) | 2.32e-8 | 2.73e-16 | 1.23 |
/// | h 6 | envelope (direct) | 4.36e-8 | 6.79e-16 | 3.06 |
/// | h 3.2, 53,154 DOF | PCG + smoothed aggregation (273 iterations) | 1.58e-8 | 2.24e-16 | 1.01 |
/// | h 3.2 | envelope (direct) | 5.77e-8 | 1.30e-15 | 5.87 |
/// | h 2.4, 95,760 DOF | PCG + smoothed aggregation (205 iterations) | 1.42e-8 | 1.20e-16 | 0.54 |
///
/// The largest is 5.87 eps; 10 is the smallest round figure admitting every one, with 1.70 times headroom over it. The
/// bound is loose where |A| |x| dwarfs |b| (this plate: a relative residual of about 2.5e-7 is already inside it), so it
/// is consulted only after a STALL ([`STALL`]) and only after the true residual missed the caller's stop.
pub const FLOOR_K: f64 = 10.0;

/// FEA-SCALE SR1470 (F4): a restart whose true residual is above this fraction of the previous restart's has stalled
/// (restarting has stopped helping); only then is the floor tested. Half: a converging restart cycle gains far more (the
/// bracket's re-solve 2.8e-10 -> 8.7e-11, block-Jacobi's cantilever 1.18e-9 -> under 1e-9), a stalled one nothing (the
/// plate's true residual repeats at 4e-8).
pub const STALL: f64 = 0.5;

/// THE ROUNDING FLOOR, computed (never a second fixed tolerance): the largest residual component, `|b - A x|_inf`, an
/// answer may carry and be as good as f64 makes it: `FLOOR_K` eps (|A|_inf |x|_inf + |b|_inf), the normwise backward
/// error bound (Higham, "Accuracy and Stability of Numerical Algorithms", 2nd ed. 2002, §7.1, Rigal-Gaches). PCG
/// accepts an answer by it only when the true residual missed the caller's stop; fea_core's balance check sums it over
/// the free rows (the same function, one place).
pub fn floor_bound(a_inf: f64, x_inf: f64, b_inf: f64) -> f64 {
    FLOOR_K * f64::EPSILON * (a_inf * x_inf + b_inf)
}

/// |A|_inf of the symmetric matrix stored as its upper triangle: the largest row sum of |a_ij| over both triangles,
/// summed in row order with `tmp` (n values) as the row-sum workspace; no allocation.
pub fn norm_inf(a: &SymCsr, tmp: &mut [f64]) -> f64 {
    tmp.iter_mut().for_each(|v| *v = 0.0);
    for r in 0..a.n {
        for p in a.row_start[r]..a.row_start[r + 1] {
            let (c, v) = (a.col[p], libm::fabs(a.val[p]));
            tmp[r] += v;
            if c != r {
                tmp[c] += v;
            }
        }
    }
    tmp.iter().fold(0.0f64, |m, &v| m.max(v))
}

fn inf(v: &[f64]) -> f64 {
    v.iter().fold(0.0f64, |m, &x| m.max(libm::fabs(x)))
}

/// The floor test on the TRUE residual `r` (b - A x, recomputed from A, x, b by the caller): Some(backward error) when
/// `|r|_inf <= floor_bound`; `a_inf` is computed once (into `tmp`) and kept.
fn at_floor(a: &SymCsr, x: &[f64], b: &[f64], r: &[f64], a_inf: &mut Option<f64>, tmp: &mut [f64]) -> Option<f64> {
    let ai = *a_inf.get_or_insert_with(|| norm_inf(a, tmp));
    let (xi, bi, ri) = (inf(x), inf(b), inf(r));
    if ri <= floor_bound(ai, xi, bi) { Some(ri / (ai * xi + bi)) } else { None }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).fold(0.0, |s, (x, y)| s + x * y)
}

/// ‖b − A x‖₂ / ‖b‖₂ with `tmp` as the A x workspace (the absolute norm when ‖b‖₂ = 0).
fn true_residual(a: &SymCsr, x: &[f64], b: &[f64], tmp: &mut [f64]) -> f64 {
    let _ = a.mul(x, tmp);
    let r: f64 = b.iter().zip(tmp.iter()).fold(0.0, |s, (bi, ai)| s + (bi - ai) * (bi - ai));
    let nb = libm::sqrt(dot(b, b));
    if nb > 0.0 { libm::sqrt(r) / nb } else { libm::sqrt(r) }
}

fn check_rhs(n: usize, b: &[f64]) -> Result<(), SolveRefusal> {
    if b.len() != n {
        return Err(SolveRefusal::Dimension { what: "rhs", expected: n, got: b.len() });
    }
    match b.iter().position(|v| !v.is_finite()) {
        Some(i) => Err(SolveRefusal::NonFinite { what: "rhs", index: i }),
        None => Ok(()),
    }
}

/// FEAROUNDHOLE (SR1407): [`EnvelopeFactor::plan`]'s answer: the order and envelope the factor will use, and its cost.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvelopePlan {
    n: usize,
    perm: Vec<usize>,
    first: Vec<usize>,
    /// The envelope size Σ (i − first[i]) after RCM.
    pub profile: usize,
    /// The factor's multiply-adds Σ w_i² / 2 (w_i = i − first_i), the cost a road is chosen by.
    pub flops: f64,
    /// The peak bytes [`EnvelopeFactor::factor_watched`] will allow itself (its RCM stage or its factor stage).
    pub bytes: usize,
    /// The peak bytes the plan itself allowed (the RCM stage or perm + inverse + first).
    pub plan_bytes: usize,
}

/// The envelope (profile) Cholesky of a [`SymCsr`] after [`rcm`]: the factor `L` in PACKED envelope storage (row `i`
/// holds columns `first[i] ..= i`), factored and applied by the same `factor_by` / `substitute_by` pair as
/// [`cholesky_profile`] through the accessor `start[i] + k − first[i]`. Exact to rounding and deterministic.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvelopeFactor {
    n: usize,
    perm: Vec<usize>,
    first: Vec<usize>,
    start: Vec<usize>,
    l: Vec<f64>,
    profile: usize,
    bytes: usize,
}

impl EnvelopePlan {
    /// FEA-CHECK-CAP (SR1519): the widest row of the envelope, max (i − first[i]): the row length a Cholesky's backward
    /// error grows with (Higham 2002, Thm 10.5), never wider than sqrt(2 flops).
    pub fn widest(&self) -> usize {
        self.first.iter().enumerate().map(|(i, &f)| i - f).max().unwrap_or(0)
    }
}

impl EnvelopeFactor {
    /// Order by [`rcm`] (its bytes checked first), compute the envelope, check perm + inv + first + start + the packed
    /// values against `budget` BEFORE the values are allocated, scatter, factor. A pivot that is not positive and
    /// finite refuses [`SolveRefusal::NotPositiveDefinite`] naming its ORIGINAL row.
    pub fn factor(a: &SymCsr, budget: usize) -> Result<EnvelopeFactor, SolveRefusal> {
        let plan = Self::plan(a, budget)?;
        Self::factor_watched(a, plan, budget, &mut |_| true)
    }

    /// FEAROUNDHOLE (SR1407): what [`EnvelopeFactor::factor`] will cost, BEFORE its values are allocated: the RCM order
    /// (its bytes checked first), the envelope `first`, the profile, the multiply-adds Σ w_i² / 2 (w_i = i − first_i:
    /// row i's dot products, the factor's leading term) and the peak bytes the factor would allow itself. Bytes: the
    /// ordering stage, then perm + inverse + first (the inverse dropped on return), each checked against `budget`.
    pub fn plan(a: &SymCsr, budget: usize) -> Result<EnvelopePlan, SolveRefusal> {
        let n = a.n;
        let s1 = rcm_bytes(a);
        let perm = rcm(a, budget)?;
        let index = bytes_of(&[(n, W), (n, W), (n, W), (n.saturating_add(1), W)]);
        within(n, index, budget)?;
        let mut inv = alloc::vec![0usize; n];
        invert(&perm, &mut inv)?;
        let mut first = alloc::vec![0usize; n];
        a.envelope_first(|i| inv[i], &mut first);
        let (mut profile, mut w2) = (0usize, 0u128);
        for (i, &f) in first.iter().enumerate() {
            let w = i - f;
            profile += w;
            w2 += (w as u128) * (w as u128);
        }
        let packed = n.saturating_add(profile);
        let s2 = index.saturating_add(bytes_of(&[(packed, F)]));
        Ok(EnvelopePlan { n, perm, first, profile, flops: w2 as f64 / 2.0, bytes: s1.max(s2), plan_bytes: s1.max(index) })
    }

    /// FEAROUNDHOLE (SR1407): [`EnvelopeFactor::factor`] from its [`EnvelopePlan`] (made for `a`), with `watch(fraction)`
    /// asked before every 64th column, the fraction the multiply-adds of the rows done over the plan's (never
    /// decreasing); false stops it: [`SolveRefusal::Stopped`] `"factor"`, the packed values dropped.
    pub fn factor_watched(a: &SymCsr, plan: EnvelopePlan, budget: usize, watch: &mut dyn FnMut(f64) -> bool) -> Result<EnvelopeFactor, SolveRefusal> {
        let n = a.n;
        if plan.n != n {
            return Err(SolveRefusal::Dimension { what: "matrix", expected: plan.n, got: n });
        }
        let s1 = rcm_bytes(a);
        let EnvelopePlan { perm, first, .. } = plan;
        let index = bytes_of(&[(n, W), (n, W), (n, W), (n.saturating_add(1), W)]);
        within(n, index, budget)?;
        let mut inv = alloc::vec![0usize; n];
        invert(&perm, &mut inv)?;
        let mut start = alloc::vec![0usize; n + 1];
        for i in 0..n {
            start[i + 1] = start[i] + (i - first[i] + 1);
        }
        let packed = start[n];
        let s2 = index.saturating_add(bytes_of(&[(packed, F)]));
        within(n, s2, budget)?;
        let mut l = alloc::vec![0.0f64; packed];
        for r in 0..n {
            for p in a.row_start[r]..a.row_start[r + 1] {
                let (x, y) = (inv[r], inv[a.col[p]]);
                let (hi, lo) = if x > y { (x, y) } else { (y, x) };
                l[start[hi] + lo - first[hi]] = a.val[p];
            }
        }
        drop(inv);
        let total = plan.flops.max(1.0);
        let (mut done, mut row) = (0.0f64, 0usize);
        let mut tick = |j: usize| -> bool {
            while row < j {
                let w = (row - first[row]) as f64;
                done += w * w / 2.0;
                row += 1;
            }
            watch((done / total).min(1.0))
        };
        match factor_watched_by(&mut l, n, |i| first[i], |i, k| start[i] + k - first[i], &mut tick) {
            Ok(()) => {}
            Err(Factored::Pivot(j, d)) => return Err(SolveRefusal::NotPositiveDefinite { pivot: perm[j], value: d }),
            Err(Factored::Stopped) => return Err(SolveRefusal::Stopped { at: "factor" }),
        }
        let _ = watch(1.0);
        Ok(EnvelopeFactor { n, perm, first, start, l, profile: packed - n, bytes: s1.max(s2) })
    }

    /// The envelope size Σ (i − first[i]) after RCM.
    pub fn profile(&self) -> usize {
        self.profile
    }

    /// The peak bytes [`EnvelopeFactor::factor`] allowed itself (the larger of the RCM stage and the factor stage).
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Solve `A x = b` on the factor, then measure the TRUE relative residual against `a` (the matrix it factored).
    /// Bytes: the permuted right-hand side, `x` and the residual workspace (3n values), checked first.
    pub fn solve(&self, a: &SymCsr, b: &[f64], budget: usize) -> Result<Solution, SolveRefusal> {
        let n = self.n;
        if a.n != n {
            return Err(SolveRefusal::Dimension { what: "matrix", expected: n, got: a.n });
        }
        check_rhs(n, b)?;
        let bytes = bytes_of(&[(n.saturating_mul(3), F)]);
        within(n, bytes, budget)?;
        let mut y: Vec<f64> = alloc::vec![0.0; n];
        for i in 0..n {
            y[i] = b[self.perm[i]];
        }
        let (first, start) = (&self.first, &self.start);
        substitute_by(&self.l, n, |i| first[i], |i, k| start[i] + k - first[i], &mut y);
        let mut x = alloc::vec![0.0f64; n];
        for i in 0..n {
            x[self.perm[i]] = y[i];
        }
        let residual = true_residual(a, &x, b, &mut y);
        Ok(Solution { x, iterations: 0, residual, bytes, shift: 0.0, floor: None })
    }
}

/// The PCG preconditioner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precond {
    /// 3x3 block-Jacobi: each diagonal 3x3 block factored by the shared Cholesky loop (3 DOF per node, node-major).
    Jacobi3,
    /// The zero-fill incomplete Cholesky IC(0) on the stored upper pattern (Saad 2003, §10.3.2).
    Ic0,
    /// FEA-SCALE SR1470: smoothed aggregation ([`sa::Sa`]): built by the caller with its near-null space and solved by
    /// [`solve_pcg_sa_watched`]; [`solve_pcg_watched`] refuses it (`Parameter { "precond" }`), having no near-null space.
    Sa,
}

/// PCG's parameters: the preconditioner, the stop (the TRUE relative residual ‖b − A x‖₂ / ‖b‖₂ <= `rel_tol`, a
/// dimensionless caller value, finite and > 0) and the iteration cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pcg {
    pub precond: Precond,
    pub rel_tol: f64,
    pub max_iter: usize,
}

enum Pre {
    Blocks(Vec<f64>),
    Ic(Vec<f64>),
}

impl Pre {
    fn apply(&self, a: &SymCsr, r: &[f64], z: &mut [f64]) {
        z.copy_from_slice(r);
        match self {
            Pre::Blocks(blk) => {
                for (b, zb) in z.chunks_mut(3).enumerate() {
                    substitute_by(&blk[9 * b..9 * b + 9], 3, |_| 0, |i, k| i * 3 + k, zb);
                }
            }
            Pre::Ic(u) => {
                // Uᵀ y = r, then U z = y, on the CSR rows of U (the diagonal first in each).
                for i in 0..a.n {
                    let d = a.row_start[i];
                    z[i] /= u[d];
                    let zi = z[i];
                    for p in d + 1..a.row_start[i + 1] {
                        z[a.col[p]] -= u[p] * zi;
                    }
                }
                for i in (0..a.n).rev() {
                    let d = a.row_start[i];
                    let mut s = z[i];
                    for p in d + 1..a.row_start[i + 1] {
                        s -= u[p] * z[a.col[p]];
                    }
                    z[i] = s / u[d];
                }
            }
        }
    }
}

/// Preconditioned conjugate gradient (Saad, "Iterative Methods for Sparse Linear Systems" 2nd ed. 2003, Alg. 9.1)
/// from x0 = 0. When the recursive residual meets `rel_tol` the TRUE residual is recomputed: if it holds, the solve
/// returns it; otherwise the recurrences restart from the true residual (no drift past the stop). At `max_iter` it
/// refuses [`SolveRefusal::NotConverged`] with the true residual, never a partial field. Bytes: five n-vectors plus the
/// preconditioner (3n values for Jacobi3, nnz for IC(0)), checked against `budget` before allocating. Every dot product
/// sums in index order: the same input gives the same bits.
pub fn solve_pcg(a: &SymCsr, b: &[f64], p: &Pcg, budget: usize) -> Result<Solution, SolveRefusal> {
    solve_pcg_watched(a, b, p, &[0.0], budget, &mut |_| true)
}

/// FEAROUNDHOLE (SR1407): [`solve_pcg`] with IC(0)'s diagonal-shift schedule and a watch. Under `Precond::Ic0` the
/// incomplete factor is tried with the diagonal scaled by 1 + alpha for each alpha of `shifts` in order (an empty list
/// is `[0]`), the first that does not break down is used and reported in [`Solution::shift`]; the last breakdown is
/// `IcBreakdown`. The retry reuses the factor's one buffer (the same bytes). `watch(fraction)` is asked every 1,024
/// rows of the incomplete factor (fraction 0) and before every iteration, the fraction ln(1 / r) / ln(1 / rel_tol) of
/// the recursive relative residual r, clamped to [0, 1] and never decreasing; false stops it ([`SolveRefusal::Stopped`]).
pub fn solve_pcg_watched(
    a: &SymCsr,
    b: &[f64],
    p: &Pcg,
    shifts: &[f64],
    budget: usize,
    watch: &mut dyn FnMut(f64) -> bool,
) -> Result<Solution, SolveRefusal> {
    let n = a.n;
    check_rhs(n, b)?;
    if !(p.rel_tol > 0.0) || !p.rel_tol.is_finite() {
        return Err(SolveRefusal::Parameter { name: "rel_tol" });
    }
    if p.precond == Precond::Jacobi3 && n % 3 != 0 {
        return Err(SolveRefusal::BlockSize { n });
    }
    let pre_words = match p.precond {
        Precond::Jacobi3 => n.saturating_mul(3),
        Precond::Ic0 => a.nnz(),
        Precond::Sa => return Err(SolveRefusal::Parameter { name: "precond" }),
    };
    let bytes = bytes_of(&[(n.saturating_mul(5), F), (pre_words, F)]);
    within(n, bytes, budget)?;
    let (pre, shift) = match p.precond {
        Precond::Jacobi3 => {
            let mut blk = alloc::vec![0.0f64; 3 * n];
            for bk in 0..n / 3 {
                let base = 3 * bk;
                for r in base..base + 3 {
                    for q in a.row_start[r]..a.row_start[r + 1] {
                        let c = a.col[q];
                        if c < base + 3 {
                            let (i, k) = (r - base, c - base);
                            blk[9 * bk + i * 3 + k] = a.val[q];
                            blk[9 * bk + k * 3 + i] = a.val[q];
                        }
                    }
                }
                factor_by(&mut blk[9 * bk..9 * bk + 9], 3, |_| 0, |i, k| i * 3 + k)
                    .map_err(|(j, d)| SolveRefusal::NotPositiveDefinite { pivot: base + j, value: d })?;
            }
            (Pre::Blocks(blk), 0.0)
        }
        Precond::Ic0 => {
            let schedule: &[f64] = if shifts.is_empty() { &[0.0] } else { shifts };
            let mut u = a.val.clone();
            let mut used = None;
            let mut last = SolveRefusal::IcBreakdown { pivot: 0, value: 0.0 };
            'shift: for &alpha in schedule {
                u.copy_from_slice(&a.val);
                if alpha != 0.0 {
                    for k in 0..n {
                        u[a.row_start[k]] *= 1.0 + alpha;
                    }
                }
            for k in 0..n {
                if k % 1024 == 0 && !watch(0.0) {
                    return Err(SolveRefusal::Stopped { at: "ic0" });
                }
                let (dk, ek) = (a.row_start[k], a.row_start[k + 1]);
                let d = u[dk];
                if !(d > 0.0) || !d.is_finite() {
                    last = SolveRefusal::IcBreakdown { pivot: k, value: d };
                    continue 'shift;
                }
                let s = libm::sqrt(d);
                u[dk] = s;
                for q in dk + 1..ek {
                    u[q] /= s;
                }
                for q in dk + 1..ek {
                    let (j, ukj) = (a.col[q], u[q]);
                    let row_j = &a.col[a.row_start[j]..a.row_start[j + 1]];
                    for q2 in q..ek {
                        let (l, ukl) = (a.col[q2], u[q2]);
                        if let Ok(off) = row_j.binary_search(&l) {
                            u[a.row_start[j] + off] -= ukj * ukl;
                        }
                    }
                }
            }
                used = Some(alpha);
                break;
            }
            match used {
                Some(alpha) => (Pre::Ic(u), alpha),
                None => return Err(last),
            }
        }
        Precond::Sa => return Err(SolveRefusal::Parameter { name: "precond" }),
    };
    let mut apply = |r: &[f64], z: &mut [f64]| pre.apply(a, r, z);
    pcg_loop(a, b, p.rel_tol, p.max_iter, bytes, shift, &mut apply, watch)
}

/// THE PCG LOOP (Saad 2003, Alg. 9.1) every preconditioner shares (FEA-SCALE SR1470 moved it out of [`solve_pcg_watched`]
/// unchanged: the same operations in the same order, so a road's bits are SR1324's): from x0 = 0, `apply(r, z)` the
/// preconditioner, the stop on the TRUE relative residual, a restart from it when the recurrence drifted.
#[allow(clippy::too_many_arguments)]
fn pcg_loop(
    a: &SymCsr,
    b: &[f64],
    rel_tol: f64,
    max_iter: usize,
    bytes: usize,
    shift: f64,
    apply: &mut dyn FnMut(&[f64], &mut [f64]),
    watch: &mut dyn FnMut(f64) -> bool,
) -> Result<Solution, SolveRefusal> {
    let n = a.n;
    let mut x = alloc::vec![0.0f64; n];
    let mut r = b.to_vec();
    let mut z = alloc::vec![0.0f64; n];
    let mut d = alloc::vec![0.0f64; n];
    let mut q = alloc::vec![0.0f64; n];
    let bnorm = libm::sqrt(dot(b, b));
    if bnorm == 0.0 {
        return Ok(Solution { x, iterations: 0, residual: 0.0, bytes, shift, floor: None });
    }
    let goal = libm::log(1.0 / rel_tol).max(f64::MIN_POSITIVE);
    let mut reached = 0.0f64;
    apply(&r, &mut z);
    d.copy_from_slice(&z);
    let mut rz = dot(&r, &z);
    let mut it = 0usize;
    let mut a_inf: Option<f64> = None;
    // F4, STAGNATION IS NOT CONVERGENCE, and the floor is never a shortcut: the floor test runs only once restarting has
    // stopped helping, a restart's true residual no lower than half the previous restart's (`STALL`). A solve still
    // converging restarts exactly as before (the same bits); only a true stall is judged against the floor.
    let mut last_true: Option<f64> = None;
    loop {
        if it >= max_iter {
            // F4: at the cap the answer is accepted only after a stall, at the rounding floor (the TRUE residual); a stall
            // above it, or a solve still converging, is NotConverged.
            let _ = a.mul(&x, &mut q);
            for i in 0..n {
                z[i] = b[i] - q[i];
            }
            let residual = libm::sqrt(dot(&z, &z)) / bnorm;
            if last_true.is_some_and(|prev| residual > STALL * prev) {
                if let Some(eta) = at_floor(a, &x, b, &z, &mut a_inf, &mut q) {
                    return Ok(Solution { x, iterations: it, residual, bytes, shift, floor: Some(eta) });
                }
            }
            return Err(SolveRefusal::NotConverged { iterations: it, residual });
        }
        let rel = libm::sqrt(dot(&r, &r)) / bnorm;
        if rel > 0.0 {
            reached = reached.max((libm::log(1.0 / rel) / goal).clamp(0.0, 1.0));
        }
        if !watch(reached) {
            return Err(SolveRefusal::Stopped { at: "iterate" });
        }
        let _ = a.mul(&d, &mut q);
        let dq = dot(&d, &q);
        if !(dq > 0.0) {
            return Err(SolveRefusal::Indefinite { iteration: it, curvature: dq });
        }
        let alpha = rz / dq;
        for i in 0..n {
            x[i] += alpha * d[i];
            r[i] -= alpha * q[i];
        }
        it += 1;
        if libm::sqrt(dot(&r, &r)) <= rel_tol * bnorm {
            let _ = a.mul(&x, &mut q);
            for i in 0..n {
                r[i] = b[i] - q[i];
            }
            let residual = libm::sqrt(dot(&r, &r)) / bnorm;
            if residual <= rel_tol {
                let _ = watch(1.0);
                return Ok(Solution { x, iterations: it, residual, bytes, shift, floor: None });
            }
            // FEA-SCALE SR1470 (F1): the stop missed. After a stall (this restart no better than half the last), at the
            // rounding floor (the TRUE residual r, just recomputed) the answer is accepted and says so; otherwise the
            // recurrences restart, as before.
            if last_true.is_some_and(|prev| residual > STALL * prev) {
                if let Some(eta) = at_floor(a, &x, b, &r, &mut a_inf, &mut q) {
                    let _ = watch(1.0);
                    return Ok(Solution { x, iterations: it, residual, bytes, shift, floor: Some(eta) });
                }
            }
            last_true = Some(residual);
            apply(&r, &mut z);
            d.copy_from_slice(&z);
            rz = dot(&r, &z);
            continue;
        }
        apply(&r, &mut z);
        let rz_new = dot(&r, &z);
        let beta = rz_new / rz;
        rz = rz_new;
        for i in 0..n {
            d[i] = z[i] + beta * d[i];
        }
    }
}

/// FEA-SCALE SR1470: PCG with the smoothed-aggregation hierarchy `sa` built from `a` (the same loop and stop as
/// [`solve_pcg_watched`]). Bytes: the five n-vectors, checked against `budget` before allocating (the hierarchy is the
/// caller's, counted by [`sa::Sa::bytes`]); `Solution::bytes` is those vectors.
pub fn solve_pcg_sa_watched(
    a: &SymCsr,
    b: &[f64],
    sa: &mut sa::Sa,
    rel_tol: f64,
    max_iter: usize,
    budget: usize,
    watch: &mut dyn FnMut(f64) -> bool,
) -> Result<Solution, SolveRefusal> {
    let n = a.n;
    check_rhs(n, b)?;
    if !(rel_tol > 0.0) || !rel_tol.is_finite() {
        return Err(SolveRefusal::Parameter { name: "rel_tol" });
    }
    let bytes = bytes_of(&[(n.saturating_mul(5), F)]);
    within(n, bytes, budget)?;
    let mut apply = |r: &[f64], z: &mut [f64]| sa.apply(a, r, z);
    pcg_loop(a, b, rel_tol, max_iter, bytes, 0.0, &mut apply, watch)
}

#[cfg(test)]
mod floor_tests {
    use super::*;

    /// FEA-SCALE SR1470 (F4): the floor decision on one system: an answer off by 1e-6 is far above the floor (its
    /// backward error many orders past FLOOR_K eps) and is not accepted; the solved answer's is at it. Go-red: FLOOR_K
    /// made 1e15 accepts the answer off by 1e-6.
    #[test]
    fn the_floor_admits_only_the_arithmetic_floor() {
        let n = 60;
        let mut t = Vec::new();
        for i in 0..n {
            t.push((i, i, 4.0));
            if i + 1 < n {
                t.push((i, i + 1, -1.0));
            }
        }
        let a = SymCsr::from_triplets(n, &t, usize::MAX).unwrap();
        let b: Vec<f64> = (0..n).map(|i| 1.0 + (i % 5) as f64).collect();
        let s = solve_pcg(&a, &b, &Pcg { precond: Precond::Ic0, rel_tol: 1e-14, max_iter: 200 }, usize::MAX).unwrap();
        let (mut tmp, mut r) = (alloc::vec![0.0; n], alloc::vec![0.0; n]);
        let mut a_inf = None;
        let res = |x: &[f64], r: &mut [f64], tmp: &mut [f64]| {
            let _ = a.mul(x, tmp);
            for i in 0..n {
                r[i] = b[i] - tmp[i];
            }
        };
        res(&s.x, &mut r, &mut tmp);
        assert!(at_floor(&a, &s.x, &b, &r, &mut a_inf, &mut tmp).is_some(), "the solved answer is at the floor");
        let off: Vec<f64> = s.x.iter().map(|v| v * (1.0 + 1e-6)).collect();
        res(&off, &mut r, &mut tmp);
        assert_eq!(at_floor(&a, &off, &b, &r, &mut a_inf, &mut tmp), None, "an answer off by 1e-6 is not the floor");
    }
}

#[cfg(test)]
mod reach_tests {
    use super::*;

    /// SR1324's loops as they stood before SR1660: every later row looked at for each column.
    fn factor_all(a: &mut [f64], m: usize, first: &[usize], at: &dyn Fn(usize, usize) -> usize) {
        for j in 0..m {
            let mut d = a[at(j, j)];
            for k in first[j]..j {
                d -= a[at(j, k)] * a[at(j, k)];
            }
            assert!(d > 0.0);
            let l = libm::sqrt(d);
            a[at(j, j)] = l;
            for i in j + 1..m {
                if first[i] > j {
                    continue;
                }
                let mut s = a[at(i, j)];
                for k in first[i].max(first[j])..j {
                    s -= a[at(i, k)] * a[at(j, k)];
                }
                a[at(i, j)] = s / l;
            }
        }
    }

    fn substitute_all(a: &[f64], m: usize, first: &[usize], at: &dyn Fn(usize, usize) -> usize, b: &mut [f64]) {
        for i in 0..m {
            let mut s = b[i];
            for k in first[i]..i {
                s -= a[at(i, k)] * b[k];
            }
            b[i] = s / a[at(i, i)];
        }
        for i in (0..m).rev() {
            let mut s = b[i];
            for k in i + 1..m {
                if first[k] <= i {
                    s -= a[at(k, i)] * b[k];
                }
            }
            b[i] = s / a[at(i, i)];
        }
    }

    /// LINALG-REACH (SR1660): the bounded loops give the old ones' bits, on packed envelopes of any widths. In the first the widest
    /// row is the 21st of 60, the last a narrow one: a reach read off the last row, or one short, loses the entry at its far end.
    #[test]
    fn a_bounded_scan_gives_the_old_loops_bits() {
        let mut g = SplitMix64::new(1660);
        for case in 0..60 {
            let m = if case == 0 { 60 } else { 1 + g.below(80) };
            let first: Vec<usize> = (0..m)
                .map(|i| match case {
                    0 if i == 20 => 0,
                    0 => i.saturating_sub(3),
                    _ => i - g.below(i.min(1 + case) + 1),
                })
                .collect();
            let mut start = alloc::vec![0usize; m + 1];
            for i in 0..m {
                start[i + 1] = start[i] + i - first[i] + 1;
            }
            let at = |i: usize, k: usize| start[i] + k - first[i];
            // Diagonally dominant, so positive definite.
            let mut a: Vec<f64> = (0..start[m]).map(|_| g.next_f64() - 0.5).collect();
            for i in 0..m {
                a[at(i, i)] = 2.0 * m as f64;
            }
            let b: Vec<f64> = (0..m).map(|_| g.next_f64() - 0.5).collect();
            if case == 0 {
                assert!((0..m).all(|i| i == 20 || i - first[i] <= 3), "the widest row is not the last");
            }
            let (mut old, mut new) = (a.clone(), a);
            factor_all(&mut old, m, &first, &at);
            factor_by(&mut new, m, |i| first[i], at).unwrap();
            let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<u64>>();
            assert_eq!(bits(&old), bits(&new), "case {case}: the factor");
            let (mut x, mut y) = (b.clone(), b);
            substitute_all(&old, m, &first, &at, &mut x);
            substitute_by(&new, m, |i| first[i], at, &mut y);
            assert_eq!(bits(&x), bits(&y), "case {case}: the solve");
        }
    }
}
