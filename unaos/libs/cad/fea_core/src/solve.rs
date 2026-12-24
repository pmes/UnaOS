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
//! VUGFEASTREAM (LEDGER SR1342): Kc is written straight into its exactly sized CSR (a count pass, then a write pass of the
//! same per-node walk) and handed to `SymCsr::from_parts`, the same bits SR1333's triplet list gave; under
//! `Precond::Ic0` the same walk writes it in the reverse Cuthill-McKee order of K's pattern (K's pattern contains Kc's),
//! where IC(0) measured 4.0 to 4.5 times fewer iterations than block-Jacobi and 1.2 to 2.2 times less time on the four
//! benchmark systems (the arc's results.md). VUGFEASUPPORTS (LEDGER SR1349, FEA-RESULT-BYTES): the per-node blocks sit in one
//! exactly sized scratch, counted, and every stage's figure includes what the study holds beside it (`base`, `held_k`).
//!
//! The road is the study's: the envelope Cholesky after RCM (`EnvelopeFactor`), PCG with the study's preconditioner
//! (`solve_pcg`), or Auto: the envelope factor is attempted under what is left of the budget (geom_core refuses
//! `TooLarge` before its large allocation) and taken when the factor AND its solve's three vectors fit, else PCG. Every
//! stage's bytes are exact and checked before what they count is allocated. Whichever road ran, the TRUE relative
//! residual |K_ff u − f| / |f| is recomputed afterwards with `SymCsr::mul`, never taken from a recurrence.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use geom_core::Vec3;
use geom_core::linalg::sa::Sa;
use geom_core::linalg::{BLOCK, EnvelopeFactor, Pcg, Precond, Solution, SolveRefusal, SymCsr, floor_bound, norm_inf, rcm, rcm_bytes, solve_pcg_sa_watched, solve_pcg_watched};

use crate::FeaError;
use crate::assemble::{Mats, assemble_mats};
use crate::study::{Active, Progress, Road, Stage, Study};
use crate::support::Frames;

const W: usize = core::mem::size_of::<usize>();
const F: usize = core::mem::size_of::<f64>();

/// The most multiply-adds (geom_core `EnvelopePlan::flops`, Σ w_i² / 2 after RCM) for which `Road::Auto` takes the
/// envelope Cholesky; past it Auto takes PCG with the study's preconditioner (smoothed aggregation by default).
///
/// FEA-SCALE SR1470 (C6), RE-DERIVED against smoothed aggregation (tests/sr1470_crossover.rs, release, one core of the
/// seat; SR1470's evidence): THE COST MODEL. The envelope factor runs at about 1.8e9 multiply-adds a second, so its time
/// is flops / 1.8e9; PCG with smoothed aggregation takes 3.2e-5 to 4.2e-5 s per DOF (51-72 iterations, flat with size).
/// The envelope / SA wall-time ratio by factor cost:
///
/// | study | DOF | Σ w² / 2 | envelope | SA | ratio |
/// |---|---|---|---|---|---|
/// | the cantilever h 4 | 11,322 | 5.1e8 | 0.32 s | 0.37 s | 0.87 |
/// | the lug h 7 (4 per quarter turn) | 9,030 | 5.7e8 | 0.28 s | 0.26 s | 1.05 |
/// | the cantilever h 3.8 | 12,870 | 6.8e8 | 0.41 s | 0.42 s | 0.98 |
/// | the L-bracket h 5 | 12,420 | 6.9e8 | 0.39 s | 0.39 s | 1.01 |
/// | the cantilever h 3.7 | 13,338 | 7.1e8 | 0.42 s | 0.45 s | 0.94 |
/// | the cantilever h 3.5 | 14,337 | 7.6e8 | 0.48 s | 0.46 s | 1.05 |
/// | the cantilever h 3.1 | 21,105 | 1.8e9 | 1.02 s | 0.68 s | 1.51 |
/// | the lug h 4 | 17,451 | 2.6e9 | 1.26 s | 0.54 s | 2.34 |
///
/// From 5.7e8 to 7.6e8 the two roads are within 6 % of each other; ties go to the envelope (exact to rounding, no
/// stop), so the boundary sits at 7e8 (about 0.4 s); past 1e9 PCG wins by 1.5 to 2.3 times and the ratio grows. (SR1407's
/// 2e9 was derived against IC(0), 2 to 4 times slower than SA; under it the envelope then cost up to 1.5 times SA's
/// time. The progress words keep their own scale, `study::WORK_SECONDS`.)
pub const ENVELOPE_FLOPS: f64 = 7e8;

/// FEA-CONTACT (SR1634): [`ENVELOPE_FLOPS`] of ONE pass of a study with a contact. CHOSEN, not derived: about 6 s a pass, so
/// the most the direct road can lose stays small beside what it saves where the cells are stretched. MEASURED
/// (tests/contact.rs, release, one pass):
///
/// | study | DOF | multiply-adds | direct | smoothed aggregation |
/// |---|---|---|---|---|
/// | solid blocks | 13,182 | 2.3e9 | 1.6 s | 0.6 s |
/// | solid blocks | 41,154 | 3.5e10 | 20.8 s | 2.8 s |
/// | solid blocks | 146,334 | 6.9e11 | about 400 s (from its work, not run) | 14.5 s |
/// | Hertz, a flat stretched mesh | 34,821 | 2.5e9 | 2.7 s | 22 s |
pub const CONTACT_FLOPS: f64 = 1e10;

/// The most work `Road::Auto` gives the direct road on `s`.
fn most_flops(s: &Study) -> f64 {
    if s.contacts.is_some() { CONTACT_FLOPS } else { ENVELOPE_FLOPS }
}

/// FEAROUNDHOLE (LEDGER SR1407): the IC(0) diagonal shifts PCG tries in order after a breakdown (the diagonal scaled by
/// 1 + alpha; geom_core `solve_pcg_watched`). Measured: the SR1349 lug (swept, h 5) breaks down unshifted and holds at
/// 1e-3 (573 iterations, 0.59 s; block-Jacobi 2,006, 0.82 s); three round holes in the cantilever hold at 1e-1 (868
/// iterations, 32.5 s; block-Jacobi 59.8 s). A study whose factor holds unshifted is bit-identical to SR1342's.
pub const IC0_SHIFTS: [f64; 4] = [0.0, 1e-3, 1e-2, 1e-1];

/// The solved study before its results.
pub(crate) struct Solved {
    /// The displacements, node-major, global frame.
    pub u: Vec<f64>,
    /// The full stiffness.
    pub k: SymCsr,
    pub road: Road,
    /// The preconditioner PCG ran with (None on the envelope road).
    pub precond: Option<Precond>,
    /// FEA-SCALE SR1470 (C8): smoothed aggregation could not answer and IC(0) did.
    pub fell_back: bool,
    /// FEA-SCALE SR1470 (F1): geom_core `floor_bound` of this answer (|Kc|_inf, |x|_inf, |f|_inf): the largest residual
    /// component the arithmetic's floor allows.
    pub floor_abs: f64,
    /// The answer's normwise backward error |r|_inf / (|Kc|_inf |x|_inf + |f|_inf), from the TRUE residual.
    pub backward: f64,
    /// PCG stopped at the rounding floor (geom_core `Solution::floor`), not at `pcg_rel_tol`.
    pub stopped_at_floor: bool,
    /// The free DOF (the residual's rows).
    pub free: usize,
    pub iterations: usize,
    pub residual: f64,
    pub bytes: usize,
    /// The IC(0) shift used (0 when none).
    pub shift: f64,
    pub constrained: usize,
    pub elements: usize,
    /// Σ_i |(K_fc ū_c)_i| over the nodes (the free part, per node): the LIFTING forces the prescribed motion puts on
    /// the free system, which PCG's stop is relative to (zero when nothing is prescribed). The balance's scale.
    pub lift: f64,
    /// FEA-CONTACT (SR1634): what the contact faces carry (None: no contact).
    pub contact: Option<alloc::boxed::Box<crate::contact::Settled>>,
    /// CONTACT-PASS-COST (SR1635): the direct road's factor, for a contact's next passes (None: no contact, or another road).
    pub factor: Option<alloc::boxed::Box<Factored>>,
}

/// A factored Kc and the frames it is written in.
pub(crate) struct Factored {
    kc: SymCsr,
    fac: EnvelopeFactor,
    qs: Vec<Option<geom_core::Mat3>>,
    held: Vec<bool>,
    /// The multiply-adds the factor took.
    pub flops: f64,
}

impl Factored {
    pub fn profile(&self) -> usize {
        self.fac.profile()
    }
    pub fn bytes(&self) -> usize {
        SymCsr::csr_bytes(self.kc.n(), self.kc.nnz())
            .saturating_add(self.fac.bytes())
            .saturating_add(self.qs.capacity().saturating_mul(core::mem::size_of::<Option<geom_core::Mat3>>()))
            .saturating_add(self.held.capacity())
    }
    /// The displacement under the node forces `b` (both global), nothing moved where a support holds.
    pub fn solve(&self, b: &[f64]) -> Result<Vec<f64>, FeaError> {
        let get = |v: &[f64], i: usize| Vec3::new(v[3 * i], v[3 * i + 1], v[3 * i + 2]);
        let mut f = vec![0.0f64; b.len()];
        for (i, q) in self.qs.iter().enumerate() {
            let v = rot_t(q, get(b, i));
            for (c, x) in [v.x, v.y, v.z].into_iter().enumerate() {
                f[3 * i + c] = if self.held[3 * i + c] { 0.0 } else { x };
            }
        }
        let mut x = self.fac.solve(&self.kc, &f, usize::MAX)?.x;
        for (i, q) in self.qs.iter().enumerate() {
            if let Some(m) = q {
                let g = m.mul_vec3(get(&x, i));
                (x[3 * i], x[3 * i + 1], x[3 * i + 2]) = (g.x, g.y, g.z);
            }
        }
        Ok(x)
    }
}

impl Factored {
    /// [`Factored::solve`] of several right sides, [`BLOCK`] at a time.
    pub fn solve_all(&self, list: &[Vec<f64>]) -> Result<Vec<Vec<f64>>, FeaError> {
        let get = |v: &[f64], i: usize| Vec3::new(v[3 * i], v[3 * i + 1], v[3 * i + 2]);
        let mut out = Vec::with_capacity(list.len());
        for some in list.chunks(BLOCK) {
            let mut b = vec![[0.0f64; BLOCK]; self.held.len()];
            for (c, v) in some.iter().enumerate() {
                for (i, q) in self.qs.iter().enumerate() {
                    let x = rot_t(q, get(v, i));
                    for (k, x) in [x.x, x.y, x.z].into_iter().enumerate() {
                        b[3 * i + k][c] = if self.held[3 * i + k] { 0.0 } else { x };
                    }
                }
            }
            self.fac.solve_block(&mut b)?;
            for c in 0..some.len() {
                let mut x: Vec<f64> = b.iter().map(|r| r[c]).collect();
                for (i, q) in self.qs.iter().enumerate() {
                    if let Some(m) = q {
                        let g = m.mul_vec3(get(&x, i));
                        (x[3 * i], x[3 * i + 1], x[3 * i + 2]) = (g.x, g.y, g.z);
                    }
                }
                out.push(x);
            }
        }
        Ok(out)
    }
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

/// The most 3x3 blocks one node's rows of K hold (K stores the upper triangle: node i's row 3i holds its diagonal block
/// and one whole block per neighbour j > i, so its length over 3; at least one): the size of `walk`'s scratch.
fn most_blocks(k: &SymCsr) -> usize {
    (0..k.n() / 3).map(|i| (k.row(3 * i).0.len() / 3).max(1)).max().unwrap_or(1)
}

/// The bytes of `walk`'s scratch for `blocks` blocks.
fn walk_bytes(blocks: usize) -> usize {
    blocks.saturating_mul(core::mem::size_of::<(usize, [[f64; 3]; 3])>())
}

/// The entries of Kc in SR1333's order: node by node, K's 3x3 blocks (j ascending; the diagonal block mirrored from its
/// upper half) transformed by the node frames, held rows and columns dropped, a held diagonal `dmean`. Each emitted
/// (row, column, value) has column >= row, and node i's rows receive their columns ascending, the diagonal first.
/// FEA-RESULT-BYTES (VUGFEASUPPORTS): the node's blocks sit in ONE scratch of `blocks` entries (`most_blocks`, counted by
/// the caller) kept sorted by j: row 3i lists every j of the node in ascending order and rows 3i + 1, 3i + 2 a subset, so
/// the blocks, their values and the order they are emitted in are SR1342's BTreeMap's, bit for bit.
/// FEA-KINDS-PROFILE (SR1501): `scalar` names a node-scalar matrix (fea_core::kinds `scalar_on`: the mass, Kg), whose
/// entries are only those with column ≡ row (mod 3); a block between two unrotated nodes then emits only those, its
/// other six being zeros the matrix never held (a product skips an exact-zero term bit for bit: the terms skipped are
/// 0 · x, and a sum that starts at +0 is never -0). A block with a rotated node emits all nine, as K's always do.
fn walk(k: &SymCsr, qs: &[Option<geom_core::Mat3>], held: &[bool], dmean: f64, scalar: bool, blocks_cap: usize, emit: &mut impl FnMut(usize, usize, f64)) {
    let mut blocks: Vec<(usize, [[f64; 3]; 3])> = Vec::with_capacity(blocks_cap);
    for i in 0..qs.len() {
        blocks.clear();
        for ar in 0..3 {
            let (cols, vals) = k.row(3 * i + ar);
            for (&c, &v) in cols.iter().zip(vals) {
                let j = c / 3;
                let at = match blocks.binary_search_by_key(&j, |b| b.0) {
                    Ok(p) => p,
                    Err(p) => {
                        blocks.insert(p, (j, [[0.0; 3]; 3]));
                        p
                    }
                };
                blocks[at].1[ar][c % 3] = v;
            }
        }
        if let Ok(p) = blocks.binary_search_by_key(&i, |b| b.0) {
            let b = &mut blocks[p].1;
            for ar in 0..3 {
                for bc in 0..ar {
                    b[ar][bc] = b[bc][ar];
                }
            }
        }
        for (j, b) in blocks.iter() {
            let (j, b) = (*j, b);
            let tb = transform(&qs[i], &qs[j], b);
            let diagonal_only = scalar && qs[i].is_none() && qs[j].is_none();
            for ar in 0..3 {
                let r = 3 * i + ar;
                for bc in 0..3 {
                    let c = 3 * j + bc;
                    if c < r || held[r] || held[c] || (diagonal_only && ar != bc) {
                        continue;
                    }
                    emit(r, c, tb[ar][bc]);
                }
            }
        }
        for ar in 0..3 {
            if held[3 * i + ar] {
                emit(3 * i + ar, 3 * i + ar, dmean);
            }
        }
    }
}

/// Kc built in place, exactly sized: the walk counts each row, then writes each value into its slot (a diagonal as
/// `0.0 + v`, an off-diagonal as `v`: what SR1333's `from_triplets` stored). With `inv` (`inv[old] = new`) the entry
/// (r, c) is stored at (min, max) of (inv[r], inv[c]) and each row's pairs are sorted by column through one scratch of
/// the longest row. `base` is what the caller already holds; every allocation here is checked against `budget` first.
/// Returns Kc and this stage's peak (base included); a stage past `budget` refuses `too_large` with its figure.
/// `scalar`: `k` is node-scalar (`walk`'s rule, SR1501); false for K.
#[allow(clippy::too_many_arguments)]
pub(crate) fn constrained(
    k: &SymCsr,
    qs: &[Option<geom_core::Mat3>],
    held: &[bool],
    dmean: f64,
    scalar: bool,
    inv: Option<&[usize]>,
    base: usize,
    budget: usize,
    too_large: &dyn Fn(usize) -> FeaError,
) -> Result<(SymCsr, usize), FeaError> {
    let n = k.n();
    let at = |r: usize, c: usize| -> (usize, usize) {
        match inv {
            None => (r, c),
            Some(p) => {
                let (a, b) = (p[r], p[c]);
                if a <= b { (a, b) } else { (b, a) }
            }
        }
    };
    let blocks = most_blocks(k);
    let starts = base.saturating_add(n.saturating_add(1).saturating_mul(W)).saturating_add(n.saturating_mul(W)).saturating_add(walk_bytes(blocks));
    if starts > budget {
        return Err(too_large(starts));
    }
    let mut row_start = vec![0usize; n + 1];
    walk(k, qs, held, dmean, scalar, blocks, &mut |r, c, _| row_start[at(r, c).0 + 1] += 1);
    let longest = row_start[1..].iter().copied().max().unwrap_or(0);
    for r in 0..n {
        row_start[r + 1] += row_start[r];
    }
    let nnz = row_start[n];
    let scratch = if inv.is_some() { longest.saturating_mul(W + F) } else { 0 };
    let peak = starts.saturating_add(nnz.saturating_mul(W + F)).saturating_add(scratch);
    if peak > budget {
        return Err(too_large(peak));
    }
    let mut next = vec![0usize; n];
    next.copy_from_slice(&row_start[..n]);
    let mut col = vec![0usize; nnz];
    let mut val = vec![0.0f64; nnz];
    walk(k, qs, held, dmean, scalar, blocks, &mut |r, c, v| {
        let (pr, pc) = at(r, c);
        let q = next[pr];
        col[q] = pc;
        val[q] = if pr == pc { 0.0 + v } else { v };
        next[pr] += 1;
    });
    drop(next);
    if inv.is_some() {
        let mut row: Vec<(usize, f64)> = Vec::with_capacity(longest);
        for r in 0..n {
            let (s, e) = (row_start[r], row_start[r + 1]);
            row.clear();
            row.extend(col[s..e].iter().copied().zip(val[s..e].iter().copied()));
            row.sort_unstable_by_key(|x| x.0);
            for (q, &(c, v)) in row.iter().enumerate() {
                col[s + q] = c;
                val[s + q] = v;
            }
        }
    }
    // The walk's own form (columns >= row, each row's columns distinct, its diagonal present) makes these parts valid;
    // `from_parts` checks it again, and a refusal there would be a defect of this fn, passed through by its name.
    Ok((SymCsr::from_parts(n, row_start, col, val)?, peak))
}

/// THE ROAD CHOICE: the study's road, with Auto resolved by bytes AND cost: the envelope when the bytes it needs fit
/// what is left of the budget (`needed <= left`, the boundary included) and its factor's predicted multiply-adds are at
/// most [`ENVELOPE_FLOPS`] (the boundary included; FEAROUNDHOLE SR1407: until then Auto looked at bytes alone and took a
/// 22-minute factor for one round hole), else PCG; `needed = None` (its plan alone did not fit) is PCG. Pure, so every
/// outcome and both boundaries are unit-tested; tests/auto_road.rs and tests/road_cost.rs reach them through studies.
pub(crate) fn choose_road(road: Road, needed: Option<usize>, left: usize, flops: f64, most: f64) -> Road {
    match road {
        Road::Auto => match needed {
            Some(b) if b <= left && flops <= most => Road::Envelope,
            _ => Road::Pcg,
        },
        r => r,
    }
}

/// `base` (FEA-RESULT-BYTES, VUGFEASUPPORTS): what the study already holds when the solve starts (the active view, the
/// frames, the load vector: `crate::study::run`). Every stage's figure below is base + what the stage adds, checked
/// against the budget before what it counts is allocated; `held_k` is base + the frames' Q list, the held flags, the
/// right-hand side and the prescribed values (when any) + K.
pub(crate) fn solve(
    s: &Study,
    a: &Active,
    fr: &Frames,
    d: &Mats,
    f: &[f64],
    base: usize,
    watch: &mut dyn FnMut(Progress) -> bool,
) -> Result<Solved, FeaError> {
    let (k, peak) = assembled(s, a, d, base, watch)?;
    match s.contacts {
        // FEA-CONTACT (SR1634): the passes, each one solve of [`on_k`].
        Some(c) => crate::contact::settle(s, a, fr, c, k, f, base, peak, watch),
        None => on_k(s, a, fr, k, f, base, peak, &BTreeMap::new(), watch),
    }
}

/// [`solve`]'s assembly: the full stiffness, and the figure so far.
pub(crate) fn assembled(s: &Study, a: &Active, d: &Mats, base: usize, watch: &mut dyn FnMut(Progress) -> bool) -> Result<(SymCsr, usize), FeaError> {
    let elements = a.elements();
    let n = a.dofs();
    let too_large = |bytes: usize| FeaError::TooLarge { elements, dofs: n, bytes, budget: s.budget };
    let mut asm_watch = |x: f64| watch(Progress { stage: Stage::Assembling, fraction: Some(x), work: None });
    let asm = assemble_mats(a.order, a.nodes, &a.cells, d, s.tol, s.budget.saturating_sub(base), &mut asm_watch).map_err(|e| match e {
        FeaError::Solve(SolveRefusal::TooLarge { bytes, .. }) => too_large(base.saturating_add(bytes)),
        e => e,
    })?;
    let peak = base.saturating_add(asm.bytes);
    Ok((asm.k, peak))
}

/// [`solve`] past the assembly, on the stiffness `k` (its own, or a contact's Tᵀ K T, whose `empty` directions at some nodes
/// carry a diagonal alone and no rigid motion); `peak` the figure so far.
#[allow(clippy::too_many_arguments)]
pub(crate) fn on_k(
    s: &Study,
    a: &Active,
    fr: &Frames,
    k: SymCsr,
    f: &[f64],
    base: usize,
    peak: usize,
    empty: &BTreeMap<usize, [[f64; 3]; 3]>,
    watch: &mut dyn FnMut(Progress) -> bool,
) -> Result<Solved, FeaError> {
    let elements = a.elements();
    let n = a.dofs();
    let too_large = |bytes: usize| FeaError::TooLarge { elements, dofs: n, bytes, budget: s.budget };
    let mut peak = peak;
    let nodes = a.nodes.len();
    let moving = fr.moved.is_some();
    let side = nodes
        .saturating_mul(core::mem::size_of::<Option<geom_core::Mat3>>())
        .saturating_add(n)
        .saturating_add(n.saturating_mul(F))
        .saturating_add(if moving { n.saturating_mul(F) } else { 0 });
    let held_k = base.saturating_add(side).saturating_add(SymCsr::csr_bytes(n, k.nnz()));
    if held_k > s.budget {
        return Err(too_large(held_k));
    }
    peak = peak.max(held_k);
    let qs: Vec<Option<geom_core::Mat3>> = fr.nodes.iter().map(|nf| nf.rotation()).collect();
    // held[3 i + local]: held in the node's own frame (rotated: the first n locals; global: the held axes).
    let mut held = vec![false; n];
    let mut constrained_dofs = 0;
    for (i, nf) in fr.nodes.iter().enumerate() {
        for c in 0..3 {
            let h = if qs[i].is_some() { c < nf.n } else { nf.holds_axis(c) };
            held[3 * i + c] = h;
            constrained_dofs += h as usize;
        }
    }
    let mut diag = 0.0;
    for r in 0..n {
        diag += k.row(r).1[0];
    }
    let dmean = diag / n as f64;
    let mut fp = vec![0.0f64; n];
    for i in 0..nodes {
        let v = rot_t(&qs[i], Vec3::new(f[3 * i], f[3 * i + 1], f[3 * i + 2]));
        for (c, x) in [v.x, v.y, v.z].into_iter().enumerate() {
            fp[3 * i + c] = if held[3 * i + c] { 0.0 } else { x };
        }
    }
    // PRESCRIBED DISPLACEMENT (FEA-PRESCRIBED, VUGFEASUPPORTS): the SAME elimination, non-homogeneous by its right-hand
    // side alone. Split the local DOF into free (f) and held (c) with the held values ū_c (the node frames' prescribed
    // values). The full system K u = f + r (r the reactions, zero on the free rows) restricted to the free rows reads
    // K_ff u_f = f_f − K_fc ū_c. With ū the prescribed field in the GLOBAL frame (Σ w_k d_k per node, zero on free
    // nodes) and y = K ū, the local y_i = Q_iᵀ y_i is (Qᵀ K Q ū_local)_i, and because ū_local is zero on every free local
    // DOF its free rows are exactly K_fc ū_c: so fp_f −= Q_iᵀ y_i. A held row of Kc carries only the diagonal dmean (its
    // row and column were dropped by `walk`), so it is decoupled: its right-hand side stays ZERO, as for a homogeneous
    // study (a dmean · ū_c there would inflate the norm PCG stops against and loosen the free rows, measured: an
    // Unbalanced 1.4e-7 on the guided cantilever), the true residual below is the free system's, and only then are the
    // held unknowns SET to ū_c, exactly. No penalty: a penalty would spread K's diagonal by many orders and cost both
    // roads their accuracy. A homogeneous study runs none of this.
    let mut lift = 0.0f64;
    let pres: Option<Vec<f64>> = match &fr.moved {
        None => None,
        Some(_) => {
            let lifting = held_k.saturating_add(n.saturating_mul(2 * F));
            if lifting > s.budget {
                return Err(too_large(lifting));
            }
            peak = peak.max(lifting);
            let mut ug = vec![0.0f64; n];
            for i in 0..nodes {
                let g = fr.moved_at(i);
                ug[3 * i] = g.x;
                ug[3 * i + 1] = g.y;
                ug[3 * i + 2] = g.z;
            }
            let mut y = vec![0.0f64; n];
            k.mul(&ug, &mut y)?;
            let mut pl = vec![0.0f64; n];
            for i in 0..nodes {
                let ul = rot_t(&qs[i], Vec3::new(ug[3 * i], ug[3 * i + 1], ug[3 * i + 2]));
                let yl = rot_t(&qs[i], Vec3::new(y[3 * i], y[3 * i + 1], y[3 * i + 2]));
                let mut free2 = 0.0;
                for (c, yc) in [yl.x, yl.y, yl.z].into_iter().enumerate() {
                    if !held[3 * i + c] {
                        free2 += yc * yc;
                    }
                }
                lift += libm::sqrt(free2);
                for (c, (uc, yc)) in [(ul.x, yl.x), (ul.y, yl.y), (ul.z, yl.z)].into_iter().enumerate() {
                    let r = 3 * i + c;
                    if held[r] {
                        pl[r] = uc;
                    } else {
                        fp[r] -= yc;
                    }
                }
            }
            Some(pl)
        }
    };
    let solve_vectors = n.saturating_mul(3).saturating_mul(F);
    // The natural-order Kc: the envelope's, block-Jacobi's, and Auto's to try the envelope factor on.
    let natural = s.road != Road::Pcg || s.precond != Precond::Ic0;
    let mut road = s.road;
    let mut nat: Option<(SymCsr, EnvelopeFactor)> = None;
    let mut flops_nat = 0.0f64;
    let mut kc_nat: Option<SymCsr> = None;
    // FEA-SCALE SR1470 (C5): Auto's cost decision is made FIRST on K's own envelope plan, with K alone held (the
    // IC(0) road's own ordering stage, K + its RCM workspace): a study whose K plan is past ENVELOPE_FLOPS takes PCG
    // without Kc ever sitting beside an ordering workspace (that stage, K + Kc + Kc's ordering, measured 15 % above
    // IC(0)'s peak on the lug at 55k-295k DOF). K's pattern holds Kc's, so its plan is the larger; a study whose K plan
    // is within the boundary is decided on Kc's own plan, as before (the same bits).
    if s.road == Road::Auto {
        let rem = s.budget.saturating_sub(held_k);
        let k_flops = match EnvelopeFactor::plan(&k, rem) {
            Ok(plan) => {
                peak = peak.max(held_k.saturating_add(plan.plan_bytes));
                plan.flops
            }
            Err(SolveRefusal::TooLarge { .. }) => {
                let ordering = rcm_bytes(&k);
                if ordering <= rem {
                    peak = peak.max(held_k.saturating_add(ordering));
                }
                f64::INFINITY
            }
            Err(e) => return Err(FeaError::Solve(e)),
        };
        if k_flops > most_flops(s) {
            road = Road::Pcg;
        }
    }
    let natural = natural && !(road == Road::Pcg && s.precond == Precond::Ic0);
    if natural {
        let (kc, stage) = constrained(&k, &qs, &held, dmean, false, None, held_k, s.budget, &too_large)?;
        peak = peak.max(stage);
        let held_now = held_k.saturating_add(SymCsr::csr_bytes(n, kc.nnz()));
        let rem = s.budget.saturating_sub(held_now);
        if road == Road::Auto {
            // THE BOUNDARY (VUGFEASTREAM): the envelope is taken when its factor AND the solve's three n-vectors fit
            // what is left; SR1333's count omitted the vectors, so a budget inside them chose the envelope and then
            // refused TooLarge instead of taking PCG.
            // The attempt's own allocation counts in the peak whether or not it is used: the PLAN's (FEAROUNDHOLE SR1407:
            // the order and envelope, before any factor value), then the factor's bytes when it is taken, or, when the
            // plan refused past its ordering stage, that stage (geom_core checks the ordering first, then the index).
            let plan = match EnvelopeFactor::plan(&kc, rem) {
                Ok(plan) => {
                    peak = peak.max(held_now.saturating_add(plan.plan_bytes));
                    Some(plan)
                }
                Err(SolveRefusal::TooLarge { .. }) => {
                    // geom_core's own stages (EnvelopeFactor::factor): the ordering, then perm + inverse + first +
                    // start (4n + 1 words), each allocated only when it fit `rem`, then the refused packed values.
                    let ordering = rcm_bytes(&kc);
                    let index = n.saturating_mul(4).saturating_add(1).saturating_mul(W);
                    let mut tried = 0;
                    if ordering <= rem {
                        tried = ordering;
                        if index <= rem {
                            tried = tried.max(index);
                        }
                    }
                    peak = peak.max(held_now.saturating_add(tried));
                    None
                }
                Err(e) => return Err(FeaError::Solve(e)),
            };
            let needed = plan.as_ref().map(|x| x.bytes.saturating_add(solve_vectors));
            let flops = plan.as_ref().map_or(f64::INFINITY, |x| x.flops);
            road = choose_road(Road::Auto, needed, rem, flops, most_flops(s));
            if let (Road::Envelope, Some(plan)) = (road, plan) {
                flops_nat = plan.flops;
                let fac = factor_watched(&kc, plan, rem, watch)?;
                peak = peak.max(held_now.saturating_add(fac.bytes()));
                nat = Some((kc, fac));
            } else {
                kc_nat = Some(kc);
            }
        } else {
            kc_nat = Some(kc);
        }
    }
    let mut precond = if road == Road::Pcg { Some(s.precond) } else { None };
    let mut fell_back = false;
    let (mut factor, mut work): (Option<EnvelopeFactor>, f64) = (None, flops_nat);
    // (the system solved, its right-hand side, the answer in node-major global DOF order, the road's peak)
    let (kc, rhs, mut sol, perm, stage) = match (road, precond) {
        (Road::Pcg, Some(Precond::Sa)) => {
            let kc = kc_nat.take().ok_or(FeaError::Solve(SolveRefusal::Parameter { name: "road" }))?;
            let held_now = held_k.saturating_add(SymCsr::csr_bytes(n, kc.nnz()));
            match sa_road(s, &kc, &fp, a.nodes, &qs, &held, empty, held_now, watch, &too_large) {
                Ok((sol, setup, stage)) => {
                    peak = peak.max(setup);
                    (kc, fp, sol, None, stage)
                }
                // C8: smoothed aggregation that cannot answer is no refused study: IC(0) on RCM answers, and says so.
                Err(None) => {
                    drop(kc);
                    fell_back = true;
                    precond = Some(Precond::Ic0);
                    let (kc, rhs, sol, perm, stage, pk) = ic0_road(s, &k, &qs, &held, dmean, held_k, &fp, n, watch, &too_large)?;
                    peak = peak.max(pk);
                    (kc, rhs, sol, Some(perm), stage)
                }
                Err(Some(e)) => return Err(e),
            }
        }
        (Road::Pcg, Some(Precond::Ic0)) => {
            drop(kc_nat.take());
            let (kc, rhs, sol, perm, stage, pk) = ic0_road(s, &k, &qs, &held, dmean, held_k, &fp, n, watch, &too_large)?;
            peak = peak.max(pk);
            (kc, rhs, sol, Some(perm), stage)
        }
        _ => {
            let (kc, fac) = match nat.take() {
                Some((kc, fac)) => (kc, Some(fac)),
                None => (kc_nat.take().ok_or(FeaError::Solve(SolveRefusal::Parameter { name: "road" }))?, None),
            };
            let held_now = held_k.saturating_add(SymCsr::csr_bytes(n, kc.nnz()));
            let rem = s.budget.saturating_sub(held_now);
            let mut run = || -> Result<(Solution, usize), FeaError> {
                if road == Road::Pcg {
                    let p = Pcg { precond: Precond::Jacobi3, rel_tol: s.pcg_rel_tol, max_iter: s.pcg_max_iter };
                    let mut it_watch = |x: f64| watch(Progress { stage: Stage::Iterating, fraction: Some(x), work: None });
                    let sol = solve_pcg_watched(&kc, &fp, &p, &[0.0], rem, &mut it_watch).map_err(|e| match e {
                        SolveRefusal::Stopped { .. } => FeaError::Stopped { stage: Stage::Iterating },
                        e => FeaError::Solve(e),
                    })?;
                    let b = sol.bytes;
                    return Ok((sol, b));
                }
                let fac = match fac {
                    Some(f) => f,
                    None => {
                        let plan = EnvelopeFactor::plan(&kc, rem)?;
                        work = plan.flops;
                        factor_watched(&kc, plan, rem, watch)?
                    }
                };
                // A refusal of the solve's vectors names the whole stage, the factor it sits beside included.
                let sol = fac.solve(&kc, &fp, rem.saturating_sub(fac.bytes())).map_err(|e| match e {
                    SolveRefusal::TooLarge { n, bytes, budget } => {
                        SolveRefusal::TooLarge { n, bytes: fac.bytes().saturating_add(bytes), budget }
                    }
                    e => e,
                })?;
                let b = fac.bytes().saturating_add(sol.bytes);
                factor = s.contacts.map(|_| fac);
                Ok((sol, b))
            };
            let (sol, road_bytes) = run().map_err(|e| match e {
                FeaError::Solve(SolveRefusal::TooLarge { bytes, .. }) => too_large(held_now.saturating_add(bytes)),
                e => e,
            })?;
            let stage = held_now.saturating_add(road_bytes);
            (kc, fp, sol, None, stage)
        }
    };
    peak = peak.max(stage);
    // After the road (FEA-RESULT-BYTES): K, Kc, the right-hand side (its IC(0) copy and the ordering too) and the answer
    // are held while the residual vector, the renumbered answer and u are made: counted by that bound.
    let post = held_k
        .saturating_add(SymCsr::csr_bytes(n, kc.nnz()))
        .saturating_add(if perm.is_some() { n.saturating_mul(W + F) } else { 0 })
        .saturating_add(n.saturating_mul(4 * F));
    if post > s.budget {
        return Err(too_large(post));
    }
    peak = peak.max(post);
    // The TRUE relative residual of the free block, on whichever road ran (a renumbering keeps the 2-norm).
    let mut y = vec![0.0f64; n];
    kc.mul(&sol.x, &mut y)?;
    let rr: f64 = rhs.iter().zip(&y).map(|(b, ax)| (b - ax) * (b - ax)).sum();
    let bb: f64 = rhs.iter().map(|b| b * b).sum();
    let residual = if bb > 0.0 { libm::sqrt(rr / bb) } else { libm::sqrt(rr) };
    // FEA-SCALE SR1470 (ruling (a), F1): the same answer's normwise backward error and the rounding floor's residual
    // bound (geom_core `floor_bound`, the ONE function PCG's floor stop and the balance check use), from the TRUE
    // residual; y is reused for |Kc|_inf's row sums (no allocation).
    let r_inf = rhs.iter().zip(&y).fold(0.0f64, |m, (b, ax)| m.max(libm::fabs(b - ax)));
    let k_inf = norm_inf(&kc, &mut y);
    let x_inf = sol.x.iter().fold(0.0f64, |m, v| m.max(libm::fabs(*v)));
    let b_inf = rhs.iter().fold(0.0f64, |m, v| m.max(libm::fabs(*v)));
    let floor_abs = floor_bound(k_inf, x_inf, b_inf);
    let backward = if k_inf * x_inf + b_inf > 0.0 { r_inf / (k_inf * x_inf + b_inf) } else { 0.0 };
    let stopped_at_floor = sol.floor.is_some();
    if let Some(pl) = &pres {
        for j in 0..n {
            let old = perm.as_ref().map_or(j, |p| p[j]);
            if held[old] {
                sol.x[j] = pl[old];
            }
        }
    }
    let x: Vec<f64> = match &perm {
        None => sol.x,
        Some(perm) => {
            let mut x = vec![0.0f64; n];
            for (new, &old) in perm.iter().enumerate() {
                x[old] = sol.x[new];
            }
            x
        }
    };
    let mut u = vec![0.0f64; n];
    for i in 0..nodes {
        let v = Vec3::new(x[3 * i], x[3 * i + 1], x[3 * i + 2]);
        let g = match &qs[i] {
            None => v,
            Some(m) => m.mul_vec3(v),
        };
        u[3 * i] = g.x;
        u[3 * i + 1] = g.y;
        u[3 * i + 2] = g.z;
    }
    Ok(Solved { u, k, road, precond, fell_back, floor_abs, backward, stopped_at_floor, free: n - constrained_dofs, iterations: sol.iterations, residual, bytes: peak, shift: sol.shift, constrained: constrained_dofs, elements, lift, contact: None, factor: factor.map(|fac| alloc::boxed::Box::new(Factored { kc, fac, qs, held, flops: work })) })
}

/// The IC(0) road (VUGFEASTREAM): K's reverse Cuthill-McKee order, Kc written in it, PCG with IC(0) and the shift
/// schedule. (Kc, its right-hand side, the answer, the order, the iterating stage's figure, the road's peak.)
#[allow(clippy::too_many_arguments)]
fn ic0_road(
    s: &Study,
    k: &SymCsr,
    qs: &[Option<geom_core::Mat3>],
    held: &[bool],
    dmean: f64,
    held_k: usize,
    fp: &[f64],
    n: usize,
    watch: &mut dyn FnMut(Progress) -> bool,
    too_large: &dyn Fn(usize) -> FeaError,
) -> Result<(SymCsr, Vec<f64>, Solution, Vec<usize>, usize, usize), FeaError> {
    // The RCM order of K's pattern, its bytes from geom_core's own count.
    let rstage = held_k.saturating_add(rcm_bytes(k));
    if rstage > s.budget {
        return Err(too_large(rstage));
    }
    let mut peak = rstage;
    let perm = rcm(k, usize::MAX)?;
    let pw = n.saturating_mul(W);
    let base = held_k.saturating_add(pw).saturating_add(pw);
    let mut inv = vec![0usize; n];
    for (new, &old) in perm.iter().enumerate() {
        inv[old] = new;
    }
    let (kc, stage) = constrained(k, qs, held, dmean, false, Some(&inv), base, s.budget, too_large)?;
    drop(inv);
    peak = peak.max(stage);
    // FEA-RESULT-BYTES: the permuted right-hand side is held beside the solve (SR1342's figure left it out).
    let held_now = held_k.saturating_add(pw).saturating_add(SymCsr::csr_bytes(n, kc.nnz())).saturating_add(n.saturating_mul(F));
    if held_now > s.budget {
        return Err(too_large(held_now));
    }
    let rhs: Vec<f64> = perm.iter().map(|&old| fp[old]).collect();
    let p = Pcg { precond: Precond::Ic0, rel_tol: s.pcg_rel_tol, max_iter: s.pcg_max_iter };
    let mut it_watch = |x: f64| watch(Progress { stage: Stage::Iterating, fraction: Some(x), work: None });
    let sol = solve_pcg_watched(&kc, &rhs, &p, &IC0_SHIFTS, s.budget.saturating_sub(held_now), &mut it_watch).map_err(|e| match e {
        SolveRefusal::TooLarge { bytes, .. } => too_large(held_now.saturating_add(bytes)),
        SolveRefusal::Stopped { .. } => FeaError::Stopped { stage: Stage::Iterating },
        e => FeaError::Solve(e),
    })?;
    let stage = held_now.saturating_add(sol.bytes);
    Ok((kc, rhs, sol, perm, stage, peak))
}

/// FEA-SCALE SR1470: THE SMOOTHED-AGGREGATION ROAD (geom_core `linalg::sa`) on the natural-order Kc. The near-null
/// space is the six rigid-body modes about the active nodes' centroid, each node's in its own frame (Q_i^T), zero on a
/// held row; nothing is allocated for it. Stages, each checked before what it counts: Kc held + the hierarchy's setup
/// peak, then + the hierarchy kept + PCG's five vectors. Ok((answer, setup figure, iterating figure)); Err(None) when
/// the hierarchy or its PCG cannot answer (a stalled coarsening, a coarsest breakdown, no convergence within
/// `Study::sa_max_iter`, an indefinite direction): the caller falls back to IC(0); Err(Some) a refusal (too large, stopped).
#[allow(clippy::too_many_arguments)]
fn sa_road(
    s: &Study,
    kc: &SymCsr,
    fp: &[f64],
    nodes: &[Vec3],
    qs: &[Option<geom_core::Mat3>],
    held: &[bool],
    empty: &BTreeMap<usize, [[f64; 3]; 3]>,
    held_now: usize,
    watch: &mut dyn FnMut(Progress) -> bool,
    too_large: &dyn Fn(usize) -> FeaError,
) -> Result<(Solution, usize, usize), Option<FeaError>> {
    if held_now > s.budget {
        return Err(Some(too_large(held_now)));
    }
    let nn = kc.n() / 3;
    let mut c = Vec3::ZERO;
    for p in &nodes[..nn] {
        c += *p;
    }
    let c = c * (1.0 / nn.max(1) as f64);
    let null = |r: usize, col: usize| -> f64 {
        if held[r] {
            return 0.0;
        }
        let i = r / 3;
        let p = nodes[i] - c;
        let g = match col {
            0 => Vec3::new(1.0, 0.0, 0.0),
            1 => Vec3::new(0.0, 1.0, 0.0),
            2 => Vec3::new(0.0, 0.0, 1.0),
            3 => Vec3::new(0.0, -p.z, p.y),
            4 => Vec3::new(p.z, 0.0, -p.x),
            _ => Vec3::new(-p.y, p.x, 0.0),
        };
        let g = match empty.get(&i) {
            None => g,
            Some(q) => g - Vec3::new(q[0][0] * g.x + q[0][1] * g.y + q[0][2] * g.z, q[1][0] * g.x + q[1][1] * g.y + q[1][2] * g.z, q[2][0] * g.x + q[2][1] * g.y + q[2][2] * g.z),
        };
        let l = rot_t(&qs[i], g);
        [l.x, l.y, l.z][r % 3]
    };
    let rem = s.budget - held_now;
    let mut setup_watch = || watch(Progress { stage: Stage::Iterating, fraction: Some(0.0), work: None });
    let mut sa = match Sa::build_watched(kc, &null, held, rem, &mut setup_watch) {
        Ok(sa) => sa,
        Err(SolveRefusal::TooLarge { bytes, .. }) => return Err(Some(too_large(held_now.saturating_add(bytes)))),
        Err(SolveRefusal::Stopped { .. }) => return Err(Some(FeaError::Stopped { stage: Stage::Iterating })),
        Err(_) => return Err(None),
    };
    let setup = held_now.saturating_add(sa.peak);
    let kept = held_now.saturating_add(sa.bytes);
    let mut it_watch = |x: f64| watch(Progress { stage: Stage::Iterating, fraction: Some(x), work: None });
    match solve_pcg_sa_watched(kc, fp, &mut sa, s.pcg_rel_tol, s.sa_max_iter, s.budget.saturating_sub(kept), &mut it_watch) {
        Ok(sol) => {
            let stage = kept.saturating_add(sol.bytes);
            Ok((sol, setup, stage))
        }
        Err(SolveRefusal::TooLarge { bytes, .. }) => Err(Some(too_large(kept.saturating_add(bytes)))),
        Err(SolveRefusal::Stopped { .. }) => Err(Some(FeaError::Stopped { stage: Stage::Iterating })),
        Err(_) => Err(None),
    }
}

/// FEAROUNDHOLE (LEDGER SR1407): the envelope factor from its plan, its predicted work stated to the caller BEFORE the
/// factor starts (`Progress::work`), then the fraction every 64th column; a stop is `FeaError::Stopped { Factoring }`.
fn factor_watched(kc: &SymCsr, plan: geom_core::linalg::EnvelopePlan, rem: usize, watch: &mut dyn FnMut(Progress) -> bool) -> Result<EnvelopeFactor, FeaError> {
    let work = Some(plan.flops);
    if !watch(Progress { stage: Stage::Factoring, fraction: Some(0.0), work }) {
        return Err(FeaError::Stopped { stage: Stage::Factoring });
    }
    let mut w = |x: f64| watch(Progress { stage: Stage::Factoring, fraction: Some(x), work });
    EnvelopeFactor::factor_watched(kc, plan, rem, &mut w).map_err(|e| match e {
        SolveRefusal::Stopped { .. } => FeaError::Stopped { stage: Stage::Factoring },
        e => FeaError::Solve(e),
    })
}

#[cfg(test)]
mod tests {
    use super::choose_road;
    use crate::study::Road;

    #[test]
    fn auto_takes_the_envelope_when_it_fits_and_pcg_when_it_does_not() {
        assert_eq!(choose_road(Road::Auto, Some(100), 101, 0.0, super::ENVELOPE_FLOPS), Road::Envelope);
        assert_eq!(choose_road(Road::Auto, Some(100), 100, 0.0, super::ENVELOPE_FLOPS), Road::Envelope, "the boundary fits");
        assert_eq!(choose_road(Road::Auto, Some(101), 100, 0.0, super::ENVELOPE_FLOPS), Road::Pcg);
        assert_eq!(choose_road(Road::Auto, None, usize::MAX, 0.0, super::ENVELOPE_FLOPS), Road::Pcg, "an ordering that did not fit");
        assert_eq!(choose_road(Road::Envelope, Some(usize::MAX), 0, f64::INFINITY, super::ENVELOPE_FLOPS), Road::Envelope, "an explicit road is kept");
        assert_eq!(choose_road(Road::Pcg, Some(0), usize::MAX, 0.0, super::ENVELOPE_FLOPS), Road::Pcg);
        // FEAROUNDHOLE (SR1407): the cost boundary, inclusive, bytes fitting.
        let at = super::ENVELOPE_FLOPS;
        assert_eq!(choose_road(Road::Auto, Some(1), 1, at, super::ENVELOPE_FLOPS), Road::Envelope, "the cost boundary admits the envelope");
        assert_eq!(choose_road(Road::Auto, Some(1), 1, f64::from_bits(at.to_bits() + 1), super::ENVELOPE_FLOPS), Road::Pcg, "one ulp past it is PCG");
        // FEA-CONTACT (SR1634): a contact's own boundary, inclusive, and the bytes still first.
        let most = super::CONTACT_FLOPS;
        assert_eq!(choose_road(Road::Auto, Some(1), 1, most, most), Road::Envelope);
        assert_eq!(choose_road(Road::Auto, Some(1), 1, f64::from_bits(most.to_bits() + 1), most), Road::Pcg, "past a contact's work");
        assert_eq!(choose_road(Road::Auto, Some(2), 1, 0.0, most), Road::Pcg, "past the bytes");
    }
}
