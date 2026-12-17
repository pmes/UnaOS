// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-SCALE SR1470: SMOOTHED AGGREGATION, the multilevel preconditioner of the sparse symmetric road (Vanek, Mandel &
//! Brezina, "Algebraic multigrid by smoothed aggregation for second and fourth order elliptic problems", Computing 56,
//! 1996). SR1469 measured it on four shapes at 16k-500k DOF: 49-60 PCG iterations flat with size on solids (110-200 on a
//! thin plate) against IC(0)'s 250-993, 4.0-5.7 times faster at 300k-500k, the same answer to 1.5e-9.
//!
//! The hierarchy, one level at a time, from the caller's upper-triangle [`SymCsr`] and its near-null space (for
//! elasticity the six rigid-body modes per DOF row, zero on a held row):
//!
//! 1. STRENGTH on blocks (a node's 3 DOF on the finest level, an aggregate's coarse DOF below): block I and J are strongly
//!    connected when |A_IJ|_F >= theta sqrt(|A_II|_F |A_JJ|_F) ([`SA_THETA`]); a block with no free row is never.
//! 2. AGGREGATION in three phases, in block order: a root whose strong neighbourhood is all unaggregated takes it; a
//!    leftover joins the aggregate of its first phase-1 neighbour; the rest form aggregates with their unaggregated
//!    neighbours. A block with no strong neighbour stays out (its rows are the smoother's alone).
//! 3. The TENTATIVE prolongator: per aggregate, modified Gram-Schmidt (twice) on its free rows of the near-null space; a
//!    column whose norm falls under 1e-8 of the largest is dropped; R gives the coarse near-null space.
//! 4. SMOOTHING: P = (I - omega D^-1 A) P_tent, omega = 4 / (3 rho(D^-1 A)), rho from 30 power steps from a fixed vector
//!    (a 1.05 margin). P is stored with u32 columns and f32 values (its exactly symmetric use, P^T as the restriction,
//!    keeps the cycle symmetric; SR1470's measured cost of f32 here is in its evidence).
//! 5. GALERKIN: A_c = P^T A P, its pattern first at aggregate level (an aggregate pair (I, J) is coupled when a fine block
//!    touches I through P and J through A P), then filled by fine rows into exactly sized storage, the upper triangle.
//!
//! Down to [`SA_COARSE`] unknowns, the coarsest is factored dense (Cholesky). The CYCLE is a V(1,1): one forward
//! Gauss-Seidel sweep, the coarse correction, one backward sweep: a symmetric positive-definite preconditioner for PCG.
//!
//! NO FULL COPY of the caller's matrix: a row's lower half is read by a column-bucket walk of the upper rows (each row
//! keeps a cursor on its next column; buckets by that column), in row order. EVERY allocation is exactly sized and
//! counted against the caller's budget BEFORE it is made ([`SolveRefusal::TooLarge`]); `peak` is the most the setup held
//! at once and `bytes` what the hierarchy keeps. DETERMINISM: every loop runs in index order (no hash map, no address);
//! the same input gives the same bits.

use alloc::vec;
use alloc::vec::Vec;

use super::{SolveRefusal, SymCsr};

/// The strength threshold (SR1469's prototype, measured on the four shapes).
pub const SA_THETA: f64 = 0.02;
/// The coarsest level's most unknowns, factored dense (its m^2 values: 2.9 MB at 600).
pub const SA_COARSE: usize = 600;
/// The most levels below the finest.
pub const SA_LEVELS: usize = 12;
/// A level that keeps more than this fraction of its unknowns has stalled: the hierarchy refuses
/// [`SolveRefusal::Coarsening`] (the caller takes another preconditioner).
pub const SA_STALL: f64 = 0.85;

const NONE: u32 = u32::MAX;
const P2: u32 = 1 << 31;

/// The byte meter: what the setup holds now, the most it held, the caller's budget.
struct Meter {
    n: usize,
    live: usize,
    peak: usize,
    budget: usize,
}

impl Meter {
    fn take(&mut self, bytes: usize) -> Result<(), SolveRefusal> {
        let l = self.live.saturating_add(bytes);
        if l > self.budget {
            return Err(SolveRefusal::TooLarge { n: self.n, bytes: l, budget: self.budget });
        }
        self.live = l;
        self.peak = self.peak.max(l);
        Ok(())
    }
    fn give(&mut self, bytes: usize) {
        self.live -= bytes;
    }
    /// An exactly sized vector of `len` copies of `x`, its bytes taken first.
    fn vec<T: Clone>(&mut self, len: usize, x: T) -> Result<Vec<T>, SolveRefusal> {
        self.take(len.saturating_mul(core::mem::size_of::<T>()))?;
        Ok(vec![x; len])
    }
    /// An empty vector with room for exactly `cap`, its bytes taken first.
    fn room<T>(&mut self, cap: usize) -> Result<Vec<T>, SolveRefusal> {
        self.take(cap.saturating_mul(core::mem::size_of::<T>()))?;
        Ok(Vec::with_capacity(cap))
    }
    fn drop_vec<T>(&mut self, v: Vec<T>) {
        self.give(v.capacity() * core::mem::size_of::<T>());
    }
}

fn vbytes<T>(v: &Vec<T>) -> usize {
    v.capacity() * core::mem::size_of::<T>()
}

/// A prolongator: n_fine rows, u32 columns ascending, f32 values.
struct Prol {
    rs: Vec<usize>,
    col: Vec<u32>,
    val: Vec<f32>,
}

impl Prol {
    /// y (coarse) = P^T x, in fine row order.
    fn restrict(&self, x: &[f64], y: &mut [f64]) {
        y.iter_mut().for_each(|v| *v = 0.0);
        for (i, &xi) in x.iter().enumerate() {
            for p in self.rs[i]..self.rs[i + 1] {
                y[self.col[p] as usize] += self.val[p] as f64 * xi;
            }
        }
    }
    /// x (fine) += P y.
    fn prolong_add(&self, y: &[f64], x: &mut [f64]) {
        for (i, xi) in x.iter_mut().enumerate() {
            let mut s = 0.0;
            for p in self.rs[i]..self.rs[i + 1] {
                s += self.val[p] as f64 * y[self.col[p] as usize];
            }
            *xi += s;
        }
    }
}

/// One level's work vectors: t (the Gauss-Seidel accumulator) and r (the residual) at this level, b and x one level down.
struct Work {
    t: Vec<f64>,
    r: Vec<f64>,
    bc: Vec<f64>,
    xc: Vec<f64>,
}

/// The smoothed-aggregation hierarchy of one matrix: built by [`Sa::build_watched`], applied by PCG
/// ([`super::solve_pcg_sa_watched`]).
pub struct Sa {
    /// P_l for l = 0..L-1 (level l to l+1).
    ps: Vec<Prol>,
    /// A_l for l = 1..L-1 (the finest is the caller's; the coarsest is `dense`).
    aa: Vec<SymCsr>,
    /// The coarsest operator's Cholesky factor, m x m row-major lower.
    dense: Vec<f64>,
    m: usize,
    work: Vec<Work>,
    n0: usize,
    /// (unknowns, stored upper entries) per level, the finest first (the coarsest's dense).
    pub levels: Vec<(usize, usize)>,
    /// The bytes the hierarchy keeps (its vectors, the work vectors, this record's own lists).
    pub bytes: usize,
    /// The most bytes the setup held at once (the hierarchy included).
    pub peak: usize,
}

/// The finest level's blocks are the 3 DOF of a node; a coarse level's are its aggregates' DOF (block starts).
enum Blocks<'a> {
    Three,
    Var(&'a [usize], &'a [u32]),
}

impl Blocks<'_> {
    fn count(&self, n: usize) -> usize {
        match self {
            Blocks::Three => n / 3,
            Blocks::Var(s, _) => s.len() - 1,
        }
    }
    fn range(&self, b: usize) -> core::ops::Range<usize> {
        match self {
            Blocks::Three => 3 * b..3 * b + 3,
            Blocks::Var(s, _) => s[b]..s[b + 1],
        }
    }
    fn of(&self, r: usize) -> usize {
        match self {
            Blocks::Three => r / 3,
            Blocks::Var(_, of) => of[r] as usize,
        }
    }
}

/// THE LOWER-HALF WALK: rows of the upper triangle in order, each row's entries below the diagonal (from the rows above
/// it) handed out by a bucket per column. Bytes: n words of cursor, 2n u32 of list.
struct Walk {
    pos: Vec<usize>,
    next: Vec<u32>,
    head: Vec<u32>,
}

impl Walk {
    fn new(a: &SymCsr, m: &mut Meter) -> Result<Walk, SolveRefusal> {
        let n = a.n;
        let pos = m.vec(n, 0usize)?;
        let next = m.vec(n, NONE)?;
        let head = m.vec(n, NONE)?;
        let mut w = Walk { pos, next, head };
        for c in (0..n).rev() {
            let p = a.row_start[c] + 1;
            w.pos[c] = p;
            if p < a.row_start[c + 1] {
                let col = a.col[p];
                w.next[c] = w.head[col];
                w.head[col] = c as u32;
            }
        }
        Ok(w)
    }
    /// Row r's entries left of the diagonal: (column c < r, a_cr), each once, then the cursors move on.
    fn lower(&mut self, a: &SymCsr, r: usize, mut f: impl FnMut(usize, f64)) {
        let mut c = self.head[r];
        self.head[r] = NONE;
        while c != NONE {
            let cu = c as usize;
            let nx = self.next[cu];
            let p = self.pos[cu];
            f(cu, a.val[p]);
            self.pos[cu] = p + 1;
            if p + 1 < a.row_start[cu + 1] {
                let col = a.col[p + 1];
                self.next[cu] = self.head[col];
                self.head[col] = c;
            }
            c = nx;
        }
    }
    fn free(self, m: &mut Meter) {
        m.drop_vec(self.pos);
        m.drop_vec(self.next);
        m.drop_vec(self.head);
    }
}

/// What one level hands down: P, A_c, the coarse near-null space and the coarse block starts.
struct Down {
    p: Prol,
    ac: SymCsr,
    null: Vec<[f64; 6]>,
    starts: Vec<usize>,
}

/// One level of the hierarchy: `null(r, c)` the near-null space, `held(r)` a row with no unknown.
fn level(
    a: &SymCsr,
    blocks: &Blocks,
    null: &dyn Fn(usize, usize) -> f64,
    held: &dyn Fn(usize) -> bool,
    m: &mut Meter,
    watch: &mut dyn FnMut() -> bool,
) -> Result<Down, SolveRefusal> {
    let n = a.n;
    let nb = blocks.count(n);
    let stop = || SolveRefusal::Stopped { at: "sa" };
    let free = |b: usize| blocks.range(b).any(|r| !held(r));
    // 1. Block norms: the diagonal blocks', then the strong pairs (count, then fill).
    let mut dn = m.vec(nb, 0.0f64)?;
    for r in 0..n {
        let b = blocks.of(r);
        let s = a.row_start[r];
        for p in s..a.row_start[r + 1] {
            let c = a.col[p];
            if blocks.of(c) == b {
                let v = a.val[p];
                dn[b] += if p == s { v * v } else { 2.0 * v * v };
            }
        }
    }
    for v in dn.iter_mut() {
        *v = libm::sqrt(*v);
    }
    let mut acc = m.vec(nb, 0.0f64)?;
    let mut mark = m.vec(nb, NONE)?;
    let mut list: Vec<u32> = m.room(nb)?;
    let mut deg = m.vec(nb + 1, 0usize)?;
    let mut adj: Vec<u32> = Vec::new();
    for pass in 0..2 {
        if !watch() {
            return Err(stop());
        }
        let mut fill: Vec<usize> = Vec::new();
        if pass == 1 {
            fill = m.vec(nb, 0usize)?;
            fill.copy_from_slice(&deg[..nb]);
        }
        for i in 0..nb {
            list.clear();
            for r in blocks.range(i) {
                for p in a.row_start[r]..a.row_start[r + 1] {
                    let j = blocks.of(a.col[p]);
                    if j > i {
                        if mark[j] != i as u32 {
                            mark[j] = i as u32;
                            acc[j] = 0.0;
                            list.push(j as u32);
                        }
                        acc[j] += a.val[p] * a.val[p];
                    }
                }
            }
            if !free(i) {
                continue;
            }
            list.sort_unstable();
            for &j in &list {
                let j = j as usize;
                if free(j) && libm::sqrt(acc[j]) >= SA_THETA * libm::sqrt(dn[i] * dn[j]) {
                    if pass == 0 {
                        deg[i + 1] += 1;
                        deg[j + 1] += 1;
                    } else {
                        adj[fill[i]] = j as u32;
                        fill[i] += 1;
                        adj[fill[j]] = i as u32;
                        fill[j] += 1;
                    }
                }
            }
        }
        if pass == 0 {
            for i in 0..nb {
                deg[i + 1] += deg[i];
            }
            adj = m.vec(deg[nb], 0u32)?;
            mark.iter_mut().for_each(|v| *v = NONE);
        } else {
            m.drop_vec(fill);
        }
    }
    m.drop_vec(dn);
    m.drop_vec(acc);
    // 2. Aggregation (phase 2's joins carry P2, stripped after).
    let strong = |b: usize| &adj[deg[b]..deg[b + 1]];
    let mut agg = mark;
    agg.iter_mut().for_each(|v| *v = NONE);
    let mut nagg = 0u32;
    for b in 0..nb {
        let s = strong(b);
        if s.is_empty() || agg[b] != NONE || s.iter().any(|&j| agg[j as usize] != NONE) {
            continue;
        }
        agg[b] = nagg;
        for &j in s {
            agg[j as usize] = nagg;
        }
        nagg += 1;
    }
    for b in 0..nb {
        if agg[b] == NONE {
            if let Some(&j) = strong(b).iter().find(|&&j| agg[j as usize] != NONE && agg[j as usize] & P2 == 0) {
                agg[b] = agg[j as usize] | P2;
            }
        }
    }
    for b in 0..nb {
        if agg[b] == NONE && !strong(b).is_empty() {
            agg[b] = nagg;
            for &j in strong(b) {
                if agg[j as usize] == NONE {
                    agg[j as usize] = nagg;
                }
            }
            nagg += 1;
        }
    }
    for v in agg.iter_mut() {
        if *v != NONE {
            *v &= !P2;
        }
    }
    m.drop_vec(adj);
    m.drop_vec(deg);
    m.drop_vec(list);
    let na = nagg as usize;
    // Members of each aggregate, in block order (a counting sort).
    let mut ars = m.vec(na + 1, 0usize)?;
    for &g in agg.iter() {
        if g != NONE {
            ars[g as usize + 1] += 1;
        }
    }
    for g in 0..na {
        ars[g + 1] += ars[g];
    }
    let mut mem = m.vec(ars[na], 0u32)?;
    {
        let mut at = m.vec(na, 0usize)?;
        at.copy_from_slice(&ars[..na]);
        for (b, &g) in agg.iter().enumerate() {
            if g != NONE {
                mem[at[g as usize]] = b as u32;
                at[g as usize] += 1;
            }
        }
        m.drop_vec(at);
    }
    m.drop_vec(agg);
    // 3. Tentative prolongator: per aggregate, modified Gram-Schmidt (twice) on its free rows; k_a columns kept.
    let mut rowagg = m.vec(n, NONE)?;
    let mut rowloc = m.vec(n, 0u32)?;
    let mut most = 0usize;
    for g in 0..na {
        let mut k = 0usize;
        for &b in &mem[ars[g]..ars[g + 1]] {
            for r in blocks.range(b as usize) {
                if !held(r) {
                    rowagg[r] = g as u32;
                    rowloc[r] = k as u32;
                    k += 1;
                }
            }
        }
        most = most.max(k);
    }
    let mut scr = m.vec(6 * most, 0.0f64)?;
    let mut kept = m.vec(na, 0u8)?;
    // The free rows of aggregate g, in order (rowagg / rowloc fix them).
    let rows_of = |g: usize, out: &mut dyn FnMut(usize, usize)| {
        for &b in &mem[ars[g]..ars[g + 1]] {
            for r in blocks.range(b as usize) {
                if rowagg[r] == g as u32 {
                    out(rowloc[r] as usize, r);
                }
            }
        }
    };
    let mgs = |g: usize, scr: &mut [f64], len: usize| -> u8 {
        // scr column-major: column c at scr[c * len ..]; the kept columns are moved to the front.
        for c in 0..6 {
            rows_of(g, &mut |k, r| scr[c * len + k] = null(r, c));
        }
        let scale = (0..6).map(|c| libm::sqrt(scr[c * len..c * len + len].iter().map(|v| v * v).sum::<f64>())).fold(0.0, f64::max);
        let mut q = 0usize;
        for c in 0..6 {
            if q < c {
                for k in 0..len {
                    scr[q * len + k] = scr[c * len + k];
                }
            }
            for _ in 0..2 {
                for t in 0..q {
                    let d: f64 = (0..len).map(|k| scr[t * len + k] * scr[q * len + k]).sum();
                    for k in 0..len {
                        scr[q * len + k] -= d * scr[t * len + k];
                    }
                }
            }
            let nv = libm::sqrt((0..len).map(|k| scr[q * len + k] * scr[q * len + k]).sum::<f64>());
            if nv > 1e-8 * scale && q < len {
                for k in 0..len {
                    scr[q * len + k] /= nv;
                }
                q += 1;
            }
        }
        q as u8
    };
    let mut lens = m.vec(na, 0u32)?;
    for g in 0..na {
        let mut len = 0usize;
        rows_of(g, &mut |_, _| len += 1);
        lens[g] = len as u32;
        kept[g] = mgs(g, &mut scr, len);
    }
    // Coarse DOF starts, the dense Q offsets.
    let mut cst = m.vec(na + 1, 0usize)?;
    let mut qoff = m.vec(na + 1, 0usize)?;
    for g in 0..na {
        cst[g + 1] = cst[g] + kept[g] as usize;
        qoff[g + 1] = qoff[g] + lens[g] as usize * kept[g] as usize;
    }
    let nc = cst[na];
    let mut q = m.vec(qoff[na], 0.0f64)?;
    let mut cnull = m.vec(nc, [0.0f64; 6])?;
    for g in 0..na {
        let len = lens[g] as usize;
        let kg = mgs(g, &mut scr, len) as usize;
        let qg = &mut q[qoff[g]..qoff[g + 1]];
        for t in 0..kg {
            for k in 0..len {
                qg[k * kg + t] = scr[t * len + k];
            }
        }
        // R = Q^T B: the coarse near-null space.
        rows_of(g, &mut |k, r| {
            for t in 0..kg {
                for c in 0..6 {
                    cnull[cst[g] + t][c] += qg[k * kg + t] * null(r, c);
                }
            }
        });
    }
    m.drop_vec(scr);
    m.drop_vec(lens);
    if !watch() {
        return Err(stop());
    }
    // 4. omega from rho(D^-1 A): 30 power steps from a fixed vector.
    let omega = {
        let mut v = m.vec(n, 0.0f64)?;
        let mut w = m.vec(n, 0.0f64)?;
        for (i, x) in v.iter_mut().enumerate() {
            *x = 1.0 + (i % 7) as f64 / 7.0;
        }
        let mut rho = 0.0;
        for _ in 0..30 {
            a.mul(&v, &mut w)?;
            for (i, x) in w.iter_mut().enumerate() {
                *x /= a.val[a.row_start[i]];
            }
            let nw = libm::sqrt(w.iter().map(|x| x * x).sum::<f64>());
            let nv = libm::sqrt(v.iter().map(|x| x * x).sum::<f64>());
            rho = nw / nv;
            for (x, y) in v.iter_mut().zip(&w) {
                *x = y / nw;
            }
        }
        m.drop_vec(v);
        m.drop_vec(w);
        4.0 / (3.0 * rho * 1.05)
    };
    // 5. P = (I - omega D^-1 A) P_tent: pattern (count), then values, each a walk of the rows.
    let mut amark = m.vec(na, NONE)?;
    let mut alist: Vec<u32> = m.room(na)?;
    let mut prs = m.vec(n + 1, 0usize)?;
    {
        let mut wk = Walk::new(a, m)?;
        for r in 0..n {
            let mut cnt = 0usize;
            let mut see = |c: usize| {
                let g = rowagg[c];
                if g != NONE && amark[g as usize] != r as u32 {
                    amark[g as usize] = r as u32;
                    cnt += kept[g as usize] as usize;
                }
            };
            wk.lower(a, r, |c, _| see(c));
            for &c in &a.col[a.row_start[r]..a.row_start[r + 1]] {
                see(c);
            }
            prs[r + 1] = prs[r] + cnt;
        }
        wk.free(m);
    }
    if prs[n] > u32::MAX as usize {
        return Err(SolveRefusal::TooLarge { n, bytes: usize::MAX, budget: m.budget });
    }
    let mut pcol = m.vec(prs[n], 0u32)?;
    let mut pval = m.vec(prs[n], 0.0f32)?;
    {
        amark.iter_mut().for_each(|v| *v = NONE);
        let mut cacc = m.vec(nc, 0.0f64)?;
        let mut wk = Walk::new(a, m)?;
        for r in 0..n {
            if r % 4096 == 0 && !watch() {
                return Err(stop());
            }
            alist.clear();
            let add = |c: usize, v: f64, alist: &mut Vec<u32>, amark: &mut [u32], cacc: &mut [f64]| {
                let g = rowagg[c];
                if g == NONE {
                    return;
                }
                let gu = g as usize;
                let kg = kept[gu] as usize;
                if amark[gu] != r as u32 {
                    amark[gu] = r as u32;
                    alist.push(g);
                    cacc[cst[gu]..cst[gu] + kg].iter_mut().for_each(|x| *x = 0.0);
                }
                let qr = &q[qoff[gu] + rowloc[c] as usize * kg..qoff[gu] + rowloc[c] as usize * kg + kg];
                for t in 0..kg {
                    cacc[cst[gu] + t] += v * qr[t];
                }
            };
            wk.lower(a, r, |c, v| add(c, v, &mut alist, &mut amark, &mut cacc));
            let (s, e) = (a.row_start[r], a.row_start[r + 1]);
            for p in s..e {
                add(a.col[p], a.val[p], &mut alist, &mut amark, &mut cacc);
            }
            let scale = omega / a.val[s];
            alist.sort_unstable();
            let mut at = prs[r];
            let own = rowagg[r];
            for &g in alist.iter() {
                let gu = g as usize;
                let kg = kept[gu] as usize;
                for t in 0..kg {
                    let mut v = -scale * cacc[cst[gu] + t];
                    if g == own {
                        v += q[qoff[gu] + rowloc[r] as usize * kg + t];
                    }
                    pcol[at] = (cst[gu] + t) as u32;
                    pval[at] = v as f32;
                    at += 1;
                }
            }
        }
        wk.free(m);
        m.drop_vec(cacc);
    }
    m.drop_vec(q);
    m.drop_vec(qoff);
    m.drop_vec(rowloc);
    m.drop_vec(rowagg);
    m.drop_vec(mem);
    m.drop_vec(ars);
    let p = Prol { rs: prs, col: pcol, val: pval };
    // The coarse DOF's aggregate.
    let mut cagg = m.vec(nc, 0u32)?;
    for g in 0..na {
        for j in cst[g]..cst[g + 1] {
            cagg[j] = g as u32;
        }
    }
    // 6. Galerkin, its pattern at aggregate level. S(b): the aggregates P's rows of block b touch.
    let block_aggs = |b: usize, f: &mut dyn FnMut(u32)| {
        for r in blocks.range(b) {
            for k in p.rs[r]..p.rs[r + 1] {
                f(cagg[p.col[k] as usize]);
            }
        }
    };
    let mut srs = m.vec(nb + 1, 0usize)?;
    amark.iter_mut().for_each(|v| *v = NONE);
    for b in 0..nb {
        let mut cnt = 0;
        block_aggs(b, &mut |g| {
            if amark[g as usize] != b as u32 {
                amark[g as usize] = b as u32;
                cnt += 1;
            }
        });
        srs[b + 1] = srs[b] + cnt;
    }
    let mut sv = m.vec(srs[nb], 0u32)?;
    amark.iter_mut().for_each(|v| *v = NONE);
    for b in 0..nb {
        let mut at = srs[b];
        block_aggs(b, &mut |g| {
            if amark[g as usize] != b as u32 {
                amark[g as usize] = b as u32;
                sv[at] = g;
                at += 1;
            }
        });
        sv[srs[b]..srs[b + 1]].sort_unstable();
    }
    // S2(b): the aggregates A P's rows of block b touch: the union of S over the blocks its rows reach.
    let mut s2rs = m.vec(nb + 1, 0usize)?;
    let mut s2: Vec<u32> = Vec::new();
    for pass in 0..2 {
        amark.iter_mut().for_each(|v| *v = NONE);
        let mut wk = Walk::new(a, m)?;
        let mut cur = usize::MAX;
        let mut at = 0usize;
        let mut cnt = 0usize;
        for r in 0..n {
            let b = blocks.of(r);
            if b != cur {
                if pass == 0 && cur != usize::MAX {
                    s2rs[cur + 1] = cnt;
                }
                cur = b;
                cnt = 0;
                if pass == 1 {
                    at = s2rs[b];
                }
            }
            let mut see = |c: usize, cnt: &mut usize, at: &mut usize, s2: &mut Vec<u32>| {
                let bc = blocks.of(c);
                for &g in &sv[srs[bc]..srs[bc + 1]] {
                    if amark[g as usize] != b as u32 {
                        amark[g as usize] = b as u32;
                        if pass == 0 {
                            *cnt += 1;
                        } else {
                            s2[*at] = g;
                            *at += 1;
                        }
                    }
                }
            };
            wk.lower(a, r, |c, _| see(c, &mut cnt, &mut at, &mut s2));
            for &c in &a.col[a.row_start[r]..a.row_start[r + 1]] {
                see(c, &mut cnt, &mut at, &mut s2);
            }
        }
        if pass == 0 {
            if cur != usize::MAX {
                s2rs[cur + 1] = cnt;
            }
            for b in 0..nb {
                s2rs[b + 1] += s2rs[b];
            }
            wk.free(m);
            s2 = m.vec(s2rs[nb], 0u32)?;
        } else {
            wk.free(m);
            for b in 0..nb {
                s2[s2rs[b]..s2rs[b + 1]].sort_unstable();
            }
        }
    }
    // St(I): the blocks whose P rows touch aggregate I (S transposed).
    let mut strs = m.vec(na + 1, 0usize)?;
    for &g in sv.iter() {
        strs[g as usize + 1] += 1;
    }
    for g in 0..na {
        strs[g + 1] += strs[g];
    }
    let mut st = m.vec(strs[na], 0u32)?;
    {
        let mut at = m.vec(na, 0usize)?;
        at.copy_from_slice(&strs[..na]);
        for b in 0..nb {
            for &g in &sv[srs[b]..srs[b + 1]] {
                st[at[g as usize]] = b as u32;
                at[g as usize] += 1;
            }
        }
        m.drop_vec(at);
    }
    // Ag(I): the aggregates J >= I coupled to I (sorted; I itself first): count, then fill.
    let mut agrs = m.vec(na + 1, 0usize)?;
    let mut ag: Vec<u32> = Vec::new();
    for pass in 0..2 {
        amark.iter_mut().for_each(|v| *v = NONE);
        if pass == 1 {
            ag = m.vec(agrs[na], 0u32)?;
        }
        for i in 0..na {
            let mut cnt = 0usize;
            let base = agrs[i];
            for &b in &st[strs[i]..strs[i + 1]] {
                let b = b as usize;
                for &g in &s2[s2rs[b]..s2rs[b + 1]] {
                    if g as usize >= i && amark[g as usize] != i as u32 {
                        amark[g as usize] = i as u32;
                        if pass == 1 {
                            ag[base + cnt] = g;
                        }
                        cnt += 1;
                    }
                }
            }
            if pass == 0 {
                agrs[i + 1] = agrs[i] + cnt;
            } else {
                ag[agrs[i]..agrs[i + 1]].sort_unstable();
            }
        }
    }
    m.drop_vec(st);
    m.drop_vec(strs);
    m.drop_vec(s2);
    m.drop_vec(s2rs);
    m.drop_vec(sv);
    m.drop_vec(srs);
    // Per Ag entry, the coarse columns before it in a row of I (the diagonal block excluded: it leads, triangular).
    let mut agpre = m.vec(ag.len(), 0usize)?;
    for i in 0..na {
        let mut s = 0usize;
        for e in agrs[i]..agrs[i + 1] {
            let g = ag[e] as usize;
            if g == i {
                continue;
            }
            agpre[e] = s;
            s += kept[g] as usize;
        }
    }
    // A_c's point rows: row (aggregate I, local t): k_I - t on the diagonal block, then every J > I's k_J.
    let mut crs = m.vec(nc + 1, 0usize)?;
    for i in 0..na {
        let ki = kept[i] as usize;
        let rest: usize = ag[agrs[i]..agrs[i + 1]].iter().filter(|&&g| g as usize != i).map(|&g| kept[g as usize] as usize).sum();
        for t in 0..ki {
            let row = cst[i] + t;
            crs[row + 1] = crs[row] + (ki - t) + rest;
        }
    }
    let cnnz = crs[nc];
    let mut ccol = m.vec(cnnz, 0usize)?;
    let mut cval = m.vec(cnnz, 0.0f64)?;
    for i in 0..na {
        let ki = kept[i] as usize;
        for t in 0..ki {
            let row = cst[i] + t;
            let mut at = crs[row];
            for u in t..ki {
                ccol[at] = cst[i] + u;
                at += 1;
            }
            for &g in &ag[agrs[i]..agrs[i + 1]] {
                let g = g as usize;
                if g == i {
                    continue;
                }
                for u in 0..kept[g] as usize {
                    ccol[at] = cst[g] + u;
                    at += 1;
                }
            }
        }
    }
    // Numeric: per fine row r, A P's row into a coarse accumulator, then P[r]^T (A P)[r] into the upper rows.
    {
        amark.iter_mut().for_each(|v| *v = NONE);
        let mut cacc = m.vec(nc, 0.0f64)?;
        let mut wk = Walk::new(a, m)?;
        for r in 0..n {
            if r % 4096 == 0 && !watch() {
                return Err(stop());
            }
            alist.clear();
            let add = |c: usize, v: f64, alist: &mut Vec<u32>, amark: &mut [u32], cacc: &mut [f64]| {
                for k in p.rs[c]..p.rs[c + 1] {
                    let j = p.col[k] as usize;
                    let g = cagg[j];
                    let gu = g as usize;
                    if amark[gu] != r as u32 {
                        amark[gu] = r as u32;
                        alist.push(g);
                        cacc[cst[gu]..cst[gu + 1]].iter_mut().for_each(|x| *x = 0.0);
                    }
                    cacc[j] += v * p.val[k] as f64;
                }
            };
            wk.lower(a, r, |c, v| add(c, v, &mut alist, &mut amark, &mut cacc));
            for k in a.row_start[r]..a.row_start[r + 1] {
                add(a.col[k], a.val[k], &mut alist, &mut amark, &mut cacc);
            }
            alist.sort_unstable();
            for k in p.rs[r]..p.rs[r + 1] {
                let i = p.col[k] as usize;
                let pv = p.val[k] as f64;
                let gi = cagg[i] as usize;
                let t = i - cst[gi];
                let ki = kept[gi] as usize;
                let row0 = crs[i];
                let row_ag = &ag[agrs[gi]..agrs[gi + 1]];
                for &g in alist.iter() {
                    let g = g as usize;
                    if g < gi {
                        continue;
                    }
                    let kg = kept[g] as usize;
                    if g == gi {
                        for u in t..ki {
                            cval[row0 + (u - t)] += pv * cacc[cst[g] + u];
                        }
                    } else {
                        let e = agrs[gi] + row_ag.binary_search(&(g as u32)).expect("the aggregate pattern holds every coupling");
                        let b0 = row0 + (ki - t) + agpre[e];
                        for u in 0..kg {
                            cval[b0 + u] += pv * cacc[cst[g] + u];
                        }
                    }
                }
            }
        }
        wk.free(m);
        m.drop_vec(cacc);
    }
    m.drop_vec(agpre);
    m.drop_vec(ag);
    m.drop_vec(agrs);
    m.drop_vec(cagg);
    m.drop_vec(alist);
    m.drop_vec(amark);
    m.drop_vec(kept);
    let ac = SymCsr::from_parts(nc, crs, ccol, cval)?;
    Ok(Down { p, ac, null: cnull, starts: cst })
}

/// The bytes a [`SymCsr`] holds.
fn csr_bytes(a: &SymCsr) -> usize {
    vbytes(&a.row_start) + vbytes(&a.col) + vbytes(&a.val)
}

impl Sa {
    /// The hierarchy of `a` (node-major, 3 DOF a node) with near-null space `null(row, column)` (six columns) and the
    /// held rows `held` (row and column dropped by the caller, its diagonal alone), within `budget` bytes. Refuses
    /// `TooLarge` before an allocation that would pass the budget, `Coarsening` when a level stalls above
    /// [`SA_COARSE`], `NotPositiveDefinite` when the coarsest factor breaks down, `Stopped { "sa" }` when `watch` says.
    pub fn build_watched(
        a: &SymCsr,
        null: &dyn Fn(usize, usize) -> f64,
        held: &[bool],
        budget: usize,
        watch: &mut dyn FnMut() -> bool,
    ) -> Result<Sa, SolveRefusal> {
        let n0 = a.n;
        if n0 % 3 != 0 {
            return Err(SolveRefusal::BlockSize { n: n0 });
        }
        if held.len() != n0 {
            return Err(SolveRefusal::Dimension { what: "held", expected: n0, got: held.len() });
        }
        let mut m = Meter { n: n0, live: 0, peak: 0, budget };
        let mut ps: Vec<Prol> = m.room(SA_LEVELS)?;
        let mut aa: Vec<SymCsr> = m.room(SA_LEVELS)?;
        let mut levels: Vec<(usize, usize)> = m.room(SA_LEVELS + 2)?;
        levels.push((n0, a.nnz()));
        let first = level(a, &Blocks::Three, null, &|r| held[r], &mut m, watch)?;
        let mut cur_n = n0;
        let mut down = first;
        loop {
            let nc = down.ac.n;
            levels.push((nc, down.ac.nnz()));
            ps.push(down.p);
            if nc as f64 > SA_STALL * cur_n as f64 && nc > SA_COARSE {
                return Err(SolveRefusal::Coarsening { level: ps.len(), n: nc });
            }
            if nc <= SA_COARSE || ps.len() >= SA_LEVELS {
                if nc > SA_COARSE {
                    return Err(SolveRefusal::Coarsening { level: ps.len(), n: nc });
                }
                // The coarsest: dense Cholesky, then the sparse copy goes.
                let ac = down.ac;
                let mut d = m.vec(nc * nc, 0.0f64)?;
                for i in 0..nc {
                    let (c, v) = ac.row(i);
                    for (&j, &w) in c.iter().zip(v) {
                        d[i * nc + j] = w;
                        d[j * nc + i] = w;
                    }
                }
                m.give(csr_bytes(&ac));
                drop(ac);
                m.drop_vec(down.null);
                m.drop_vec(down.starts);
                for k in 0..nc {
                    let mut s = d[k * nc + k];
                    for p in 0..k {
                        s -= d[k * nc + p] * d[k * nc + p];
                    }
                    if !(s > 0.0) || !s.is_finite() {
                        return Err(SolveRefusal::NotPositiveDefinite { pivot: k, value: s });
                    }
                    let s = libm::sqrt(s);
                    d[k * nc + k] = s;
                    for i in k + 1..nc {
                        let mut t = d[i * nc + k];
                        for p in 0..k {
                            t -= d[i * nc + p] * d[k * nc + p];
                        }
                        d[i * nc + k] = t / s;
                    }
                }
                // Work vectors: per level l < L, t and r at n_l and b, x at n_{l+1}.
                let mut sizes: Vec<usize> = m.room(SA_LEVELS + 1)?;
                sizes.push(n0);
                for x in &aa {
                    sizes.push(x.n);
                }
                sizes.push(nc);
                let mut work: Vec<Work> = m.room(sizes.len() - 1)?;
                for l in 0..sizes.len() - 1 {
                    let t = m.vec(sizes[l], 0.0f64)?;
                    let r = m.vec(sizes[l], 0.0f64)?;
                    let bc = m.vec(sizes[l + 1], 0.0f64)?;
                    let xc = m.vec(sizes[l + 1], 0.0f64)?;
                    work.push(Work { t, r, bc, xc });
                }
                m.drop_vec(sizes);
                let bytes = m.live;
                return Ok(Sa { ps, aa, dense: d, m: nc, work, n0, levels, bytes, peak: m.peak });
            }
            cur_n = nc;
            let starts = down.starts;
            let null = down.null;
            let ac = down.ac;
            let mut of = m.vec(nc, 0u32)?;
            for b in 0..starts.len() - 1 {
                for r in starts[b]..starts[b + 1] {
                    of[r] = b as u32;
                }
            }
            let next = level(&ac, &Blocks::Var(&starts, &of), &|r, c| null[r][c], &|_| false, &mut m, watch)?;
            m.drop_vec(of);
            m.drop_vec(starts);
            m.drop_vec(null);
            aa.push(ac);
            down = next;
        }
    }

    /// z = M^-1 r: one V(1,1) cycle on the finest matrix `a` (the one the hierarchy was built from).
    pub fn apply(&mut self, a: &SymCsr, r: &[f64], z: &mut [f64]) {
        debug_assert_eq!(a.n, self.n0);
        self.cycle(0, a, r, z);
    }

    fn cycle(&mut self, l: usize, a: &SymCsr, b: &[f64], x: &mut [f64]) {
        let mut w = core::mem::replace(&mut self.work[l], Work { t: Vec::new(), r: Vec::new(), bc: Vec::new(), xc: Vec::new() });
        x.iter_mut().for_each(|v| *v = 0.0);
        gs_forward(a, b, x, &mut w.t);
        let _ = a.mul(x, &mut w.r);
        for (ri, bi) in w.r.iter_mut().zip(b) {
            *ri = bi - *ri;
        }
        self.ps[l].restrict(&w.r, &mut w.bc);
        if l + 1 == self.ps.len() {
            let (m, d) = (self.m, &self.dense);
            let y = &mut w.xc;
            y.copy_from_slice(&w.bc);
            for i in 0..m {
                let mut s = y[i];
                for p in 0..i {
                    s -= d[i * m + p] * y[p];
                }
                y[i] = s / d[i * m + i];
            }
            for i in (0..m).rev() {
                let mut s = y[i];
                for p in i + 1..m {
                    s -= d[p * m + i] * y[p];
                }
                y[i] = s / d[i * m + i];
            }
        } else {
            let ac = core::mem::replace(&mut self.aa[l], SymCsr { n: 0, row_start: Vec::new(), col: Vec::new(), val: Vec::new() });
            self.cycle(l + 1, &ac, &w.bc, &mut w.xc);
            self.aa[l] = ac;
        }
        self.ps[l].prolong_add(&w.xc, x);
        gs_backward(a, b, x, &mut w.t);
        self.work[l] = w;
    }
}

/// Forward Gauss-Seidel from the upper triangle: the lower part through the accumulator t (the newest values).
fn gs_forward(a: &SymCsr, b: &[f64], x: &mut [f64], t: &mut [f64]) {
    t.iter_mut().for_each(|v| *v = 0.0);
    for i in 0..a.n {
        let (s, e) = (a.row_start[i], a.row_start[i + 1]);
        let mut acc = b[i] - t[i];
        for p in s + 1..e {
            acc -= a.val[p] * x[a.col[p]];
        }
        let xi = acc / a.val[s];
        x[i] = xi;
        for p in s + 1..e {
            t[a.col[p]] += a.val[p] * xi;
        }
    }
}

/// Backward Gauss-Seidel: the lower part (the values before the sweep) first into t, the upper part the newest.
fn gs_backward(a: &SymCsr, b: &[f64], x: &mut [f64], t: &mut [f64]) {
    t.iter_mut().for_each(|v| *v = 0.0);
    for i in 0..a.n {
        let (s, e) = (a.row_start[i], a.row_start[i + 1]);
        let xi = x[i];
        for p in s + 1..e {
            t[a.col[p]] += a.val[p] * xi;
        }
    }
    for i in (0..a.n).rev() {
        let (s, e) = (a.row_start[i], a.row_start[i + 1]);
        let mut acc = b[i] - t[i];
        for p in s + 1..e {
            acc -= a.val[p] * x[a.col[p]];
        }
        x[i] = acc / a.val[s];
    }
}
