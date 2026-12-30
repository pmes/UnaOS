// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-SCALE SR1469: THE PRECONDITIONER PROTOTYPE AND ITS MEASUREMENT. A test file, never a shipped path, `#[ignore]`d
//! (release only, minutes): `cargo test --release -p fea_core --test sr1469_precond -- --ignored --nocapture`.
//!
//! The system is today's, rebuilt from fea_core's public pieces: K from `assemble` (T10), the fixed face's DOFs held as
//! solve.rs holds them (row and column dropped, the diagonal the mean diagonal), and the right-hand side f = K_c u* where
//! u* is today's answer (`run_watched`, PCG + IC(0) on RCM). Today's own preconditioner on this K_c and f (geom_core's
//! `solve_pcg`) must give today's iteration count: that proves the system is the one today solves. Each candidate then
//! solves K_c x = f to today's tolerance; its x is compared with u* (energy f.x against f.u*, the largest displacement).
//!
//! Candidates, each from x0 = 0 with one PCG (the same stop as geom_core's: |r| <= tol |f|, then the true residual):
//! IC(0) on RCM (geom_core, today), IC(0) on the natural (mesher) order, IC(0) on RCM stored f32, IC(1) on RCM, and
//! smoothed aggregation (SA-AMG: rigid-body modes, damped-Jacobi prolongator smoothing, a V-cycle of symmetric
//! Gauss-Seidel, a dense Cholesky on the coarsest level). Every loop runs in index order: no hash map, no thread, no
//! dependency beyond the crate's own; the same input gives the same bits (checked: two SA runs, every bit of x).
//!
//! Env: SR_SHAPE (lug | bar | plate | bracket), SR_H (mesh sizes, comma separated), SR_ONLY (candidates, comma
//! separated: today, ic0rcm, ic0nat, ic0f32, ic1, sa), SR_Q (a hole's elements per quarter turn, default 8), SR_MESHONLY,
//! SR_THETA (SA strength, default 0.02), SR_DET (SA twice, its bits compared).
#[path = "../../../test_fetch.rs"]
mod test_fetch;

mod bench;
use bench::{T, circle, face_nodes, iso_fixture, lines, name_where};
use fea_core::{Load, Order, Precond, Road, Study, Support, VolMesh, assemble, constitutive, run_watched};
use geom_core::Vec3;
use geom_core::linalg::{Pcg, SymCsr, rcm, solve_pcg_watched};
use sketch_core::Profile;
use std::alloc::{GlobalAlloc, Layout, System};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
use volmesh_core::{Frame, MeshParams, SizeField, Sweep};

// ---- the counting allocator: the heap now and its peak ----
struct Count;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(n, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        NOW.fetch_sub(l.size(), Relaxed);
    }
}
#[global_allocator]
static A: Count = Count;

fn avail() -> usize {
    let s = std::fs::read_to_string("/proc/meminfo").unwrap();
    let kb: usize = s.lines().find(|l| l.starts_with("MemAvailable")).unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
    kb * 1024
}

const TOL: f64 = fea_core::PCG_REL_TOL;
/// A candidate's iteration cap (SR_MAXIT, default 20000): past it the row says "not converged".
fn max_it() -> usize {
    std::env::var("SR_MAXIT").map(|s| s.parse().unwrap()).unwrap_or(20_000)
}

// ---- the shapes ----
/// The hole's elements per quarter turn (SR_Q, default 8).
fn q() -> u32 {
    std::env::var("SR_Q").map(|s| s.parse().unwrap()).unwrap_or(8)
}

fn sweep_mesh(p: &Profile, length: f64, h: f64, q: Option<u32>) -> VolMesh {
    let sw = Sweep::Extrude { profile: p, frame: Frame::WORLD, dir: Vec3::Z, length };
    let f = SizeField { per_quarter_turn: q, faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
    volmesh_core::mesh_sweep_sized(&sw, &MeshParams { h, max_elements: 5_000_000 }, &f, T).expect("mesh").mesh
}

/// The shape's mesh at size h, and its study's support and load.
fn shape(name: &str, h: f64) -> (VolMesh, Box<dyn Fn(&VolMesh) -> (Support, Load)>) {
    match name {
        // The thick lug: 60 x 20 x 10, a hole r 5 at (10, 10), x = 60 fixed, 2000 N bearing toward -x.
        "lug" => {
            let p = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![circle(10.0, 10.0, 5.0, -2.0 * PI, 4)] };
            (sweep_mesh(&p, 10.0, h, Some(q())), Box::new(|m: &VolMesh| {
                (Support::Fixed { face: name_where(m, |x| x.x == 60.0) },
                 Load::Bearing { face: name_where(m, |x| ((x.x - 10.0).hypot(x.y - 10.0) - 5.0).abs() <= 1e-6), total: Vec3::new(-2000.0, 0.0, 0.0) })
            }))
        }
        // The round-hole bar: 100 x 20 x 10, a hole r 5 at (50, 10), x = 0 fixed, 2000 N along +x on x = 100.
        "bar" => {
            let p = Profile { outer: lines(&[(0.0, 0.0), (100.0, 0.0), (100.0, 20.0), (0.0, 20.0)]), holes: vec![circle(50.0, 10.0, 5.0, -2.0 * PI, 4)] };
            (sweep_mesh(&p, 10.0, h, Some(q())), Box::new(|m: &VolMesh| {
                (Support::Fixed { face: name_where(m, |x| x.x == 0.0) }, Load::Force { face: name_where(m, |x| x.x == 100.0), total: Vec3::new(2000.0, 0.0, 0.0) })
            }))
        }
        // The thin plate: 120 x 60 x 2 (thickness / span 1/60), x = 0 fixed, 50 N out of plane on x = 120 (bending).
        "plate" => {
            let p = Profile { outer: lines(&[(0.0, 0.0), (120.0, 0.0), (120.0, 60.0), (0.0, 60.0)]), holes: vec![] };
            (sweep_mesh(&p, 2.0, h, None), Box::new(|m: &VolMesh| {
                (Support::Fixed { face: name_where(m, |x| x.x == 0.0) }, Load::Force { face: name_where(m, |x| x.x == 120.0), total: Vec3::new(0.0, 0.0, -50.0) })
            }))
        }
        // The L-bracket: legs 60 long, 10 thick, 20 deep; the vertical leg's top (y = 60) fixed, 1000 N down on x = 60.
        "bracket" => {
            let p = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 10.0), (10.0, 10.0), (10.0, 60.0), (0.0, 60.0)]), holes: vec![] };
            (sweep_mesh(&p, 20.0, h, None), Box::new(|m: &VolMesh| {
                (Support::Fixed { face: name_where(m, |x| x.y == 60.0) }, Load::Force { face: name_where(m, |x| x.x == 60.0), total: Vec3::new(0.0, -1000.0, 0.0) })
            }))
        }
        _ => panic!("SR_SHAPE"),
    }
}

// ---- the upper-triangle CSR every candidate reads (geom_core's SymCsr layout: the diagonal first, columns sorted) ----
trait Upper {
    fn n(&self) -> usize;
    fn row(&self, i: usize) -> (&[usize], &[f64]);
}
impl Upper for SymCsr {
    fn n(&self) -> usize {
        SymCsr::n(self)
    }
    fn row(&self, i: usize) -> (&[usize], &[f64]) {
        SymCsr::row(self, i)
    }
}
#[derive(Clone)]
struct Up {
    n: usize,
    rs: Vec<usize>,
    col: Vec<usize>,
    val: Vec<f64>,
}
impl Upper for Up {
    fn n(&self) -> usize {
        self.n
    }
    fn row(&self, i: usize) -> (&[usize], &[f64]) {
        (&self.col[self.rs[i]..self.rs[i + 1]], &self.val[self.rs[i]..self.rs[i + 1]])
    }
}
impl Up {
    fn bytes(&self) -> usize {
        (self.rs.len() + self.col.len()) * 8 + self.val.len() * 8
    }
}

/// y = A x from the upper triangle, in row order.
fn mul(a: &dyn Upper, x: &[f64], y: &mut [f64]) {
    y.iter_mut().for_each(|v| *v = 0.0);
    for i in 0..a.n() {
        let (c, v) = a.row(i);
        let mut s = 0.0;
        for (&j, &w) in c.iter().zip(v) {
            if j == i {
                s += w * x[i];
            } else {
                s += w * x[j];
                y[j] += w * x[i];
            }
        }
        y[i] += s;
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

// ---- the system today solves, rebuilt ----
struct Sys {
    k: SymCsr,
    f: Vec<f64>,
    ustar: Vec<f64>,
    xyz: Vec<Vec3>,
    held: Vec<bool>,
}

fn system(m: &VolMesh, fixed: &fea_core::Ref, ustar: Vec<f64>) -> Sys {
    let mat = iso_fixture();
    let d = constitutive(&mat, None).unwrap();
    let mut cells = Vec::with_capacity(m.tets.len() * 10);
    for t in &m.tets {
        cells.extend(t[..10].iter().map(|&n| n as usize));
    }
    let asm = assemble(Order::T10, &m.nodes, &cells, &d, T, usize::MAX).unwrap();
    drop(cells);
    let k = asm.k;
    let n = k.n();
    let mut held = vec![false; n];
    for i in face_nodes(m, fixed, Order::T10) {
        for c in 0..3 {
            held[3 * i + c] = true;
        }
    }
    let mut diag = 0.0;
    for r in 0..n {
        diag += k.row(r).1[0];
    }
    let dmean = diag / n as f64;
    let mut rs = vec![0usize; n + 1];
    let (mut col, mut val) = (Vec::with_capacity(k.nnz()), Vec::with_capacity(k.nnz()));
    for r in 0..n {
        let (c, v) = k.row(r);
        if held[r] {
            col.push(r);
            val.push(dmean);
        } else {
            for (&j, &w) in c.iter().zip(v) {
                if !held[j] {
                    col.push(j);
                    val.push(w);
                }
            }
        }
        rs[r + 1] = col.len();
    }
    drop(k);
    let kc = SymCsr::from_parts(n, rs, col, val).unwrap();
    let mut f = vec![0.0; n];
    mul(&kc, &ustar, &mut f);
    Sys { k: kc, f, ustar, xyz: m.nodes.clone(), held }
}

// ---- the preconditioners ----
trait Pre {
    fn apply(&mut self, r: &[f64], z: &mut [f64]);
    fn bytes(&self) -> usize;
}

/// An incomplete Cholesky factor U (A ~ U^T U) on an upper pattern (its own order `perm`: new -> old), values f64 or f32.
struct Ic<V> {
    u: Up,
    v: Vec<V>,
    perm: Option<Vec<usize>>,
    t: Vec<f64>,
    shift: f64,
}

trait Val: Copy {
    fn of(x: f64) -> Self;
    fn f(self) -> f64;
}
impl Val for f64 {
    fn of(x: f64) -> Self {
        x
    }
    fn f(self) -> f64 {
        self
    }
}
impl Val for f32 {
    fn of(x: f64) -> Self {
        x as f32
    }
    fn f(self) -> f64 {
        self as f64
    }
}

/// The numeric factor on `pattern` (which holds A's upper entries and any fill), geom_core's right-looking loop and its
/// shift schedule (IC0_SHIFTS).
fn ic_numeric(a: &Up, pattern: Up) -> (Up, f64) {
    let n = pattern.n;
    let mut base = vec![0.0f64; pattern.col.len()];
    for i in 0..n {
        let (ac, av) = a.row(i);
        let (pc, _) = pattern.row(i);
        let s = pattern.rs[i];
        for (&j, &w) in ac.iter().zip(av) {
            let off = pc.binary_search(&j).unwrap();
            base[s + off] = w;
        }
    }
    'shift: for &alpha in &fea_core::IC0_SHIFTS {
        let mut u = base.clone();
        if alpha != 0.0 {
            for k in 0..n {
                u[pattern.rs[k]] *= 1.0 + alpha;
            }
        }
        for k in 0..n {
            let (dk, ek) = (pattern.rs[k], pattern.rs[k + 1]);
            let d = u[dk];
            if !(d > 0.0) || !d.is_finite() {
                continue 'shift;
            }
            let s = d.sqrt();
            u[dk] = s;
            for q in dk + 1..ek {
                u[q] /= s;
            }
            for q in dk + 1..ek {
                let (j, ukj) = (pattern.col[q], u[q]);
                let rj = pattern.rs[j];
                let row_j = &pattern.col[rj..pattern.rs[j + 1]];
                for q2 in q..ek {
                    let l = pattern.col[q2];
                    if let Ok(off) = row_j.binary_search(&l) {
                        u[rj + off] -= ukj * u[q2];
                    }
                }
            }
        }
        let mut p = pattern;
        p.val = u;
        return (p, alpha);
    }
    panic!("IC breakdown at every shift");
}

/// The IC(1) pattern: A's upper entries (level 0) and every entry one elimination makes from two level-0 entries.
fn ic1_pattern(a: &Up) -> Up {
    let n = a.n;
    let mut rows: Vec<Vec<(usize, u8)>> = (0..n).map(|i| a.row(i).0.iter().map(|&c| (c, 0u8)).collect()).collect();
    for k in 0..n {
        let rk: Vec<(usize, u8)> = rows[k].clone();
        for q in 1..rk.len() {
            let (j, lj) = rk[q];
            for &(l, ll) in &rk[q..] {
                let lev = lj.saturating_add(ll).saturating_add(1);
                if lev > 1 {
                    continue;
                }
                let r = &mut rows[j];
                match r.binary_search_by(|e| e.0.cmp(&l)) {
                    Ok(p) => r[p].1 = r[p].1.min(lev),
                    Err(p) => r.insert(p, (l, lev)),
                }
            }
        }
    }
    let mut rs = vec![0usize; n + 1];
    let mut col = vec![];
    for (i, r) in rows.iter().enumerate() {
        col.extend(r.iter().map(|e| e.0));
        rs[i + 1] = col.len();
    }
    let nnz = col.len();
    Up { n, rs, col, val: vec![0.0; nnz] }
}

impl<V: Val> Ic<V> {
    fn new(a: &Up, pattern: Up, perm: Option<Vec<usize>>) -> Self {
        let (u, shift) = ic_numeric(a, pattern);
        let v: Vec<V> = u.val.iter().map(|&x| V::of(x)).collect();
        let u = Up { n: u.n, rs: u.rs, col: u.col, val: vec![] };
        let n = u.n;
        Ic { u, v, perm, t: vec![0.0; n], shift }
    }
}
impl<V: Val> Pre for Ic<V> {
    fn apply(&mut self, r: &[f64], z: &mut [f64]) {
        let n = self.u.n;
        let t = &mut self.t;
        match &self.perm {
            Some(p) => (0..n).for_each(|i| t[i] = r[p[i]]),
            None => t.copy_from_slice(r),
        }
        let (rs, col, v) = (&self.u.rs, &self.u.col, &self.v);
        for i in 0..n {
            let d = rs[i];
            t[i] /= v[d].f();
            let ti = t[i];
            for q in d + 1..rs[i + 1] {
                t[col[q]] -= v[q].f() * ti;
            }
        }
        for i in (0..n).rev() {
            let d = rs[i];
            let mut s = t[i];
            for q in d + 1..rs[i + 1] {
                s -= v[q].f() * t[col[q]];
            }
            t[i] = s / v[d].f();
        }
        match &self.perm {
            Some(p) => (0..n).for_each(|i| z[p[i]] = t[i]),
            None => z.copy_from_slice(t),
        }
    }
    fn bytes(&self) -> usize {
        self.u.bytes() + self.v.len() * std::mem::size_of::<V>() + self.t.len() * 8 + self.perm.as_ref().map_or(0, |p| p.len() * 8)
    }
}

/// K_c as an `Up` in the order `perm` (new -> old), or its own order.
fn permuted(k: &SymCsr, perm: Option<&[usize]>) -> Up {
    let n = k.n();
    let mut inv = vec![0usize; n];
    match perm {
        Some(p) => p.iter().enumerate().for_each(|(new, &old)| inv[old] = new),
        None => (0..n).for_each(|i| inv[i] = i),
    }
    let mut rs = vec![0usize; n + 1];
    for i in 0..n {
        for &j in k.row(i).0 {
            rs[inv[i].min(inv[j]) + 1] += 1;
        }
    }
    for i in 0..n {
        rs[i + 1] += rs[i];
    }
    let mut next = rs[..n].to_vec();
    let mut col = vec![0usize; rs[n]];
    let mut val = vec![0.0f64; rs[n]];
    for i in 0..n {
        let (c, v) = k.row(i);
        for (&j, &w) in c.iter().zip(v) {
            let (a, b) = (inv[i].min(inv[j]), inv[i].max(inv[j]));
            col[next[a]] = b;
            val[next[a]] = w;
            next[a] += 1;
        }
    }
    drop(next);
    let mut pair: Vec<(usize, f64)> = vec![];
    for r in 0..n {
        let (s, e) = (rs[r], rs[r + 1]);
        pair.clear();
        pair.extend((s..e).map(|q| (col[q], val[q])));
        pair.sort_by_key(|p| p.0);
        for (q, &(c, v)) in (s..e).zip(&pair) {
            col[q] = c;
            val[q] = v;
        }
    }
    Up { n, rs, col, val }
}

// ---- smoothed aggregation ----
/// A general CSR (both triangles or a rectangle), columns sorted.
struct Csr {
    rows: usize,
    cols: usize,
    rs: Vec<usize>,
    col: Vec<usize>,
    val: Vec<f64>,
}
impl Csr {
    fn bytes(&self) -> usize {
        (self.rs.len() + self.col.len() + self.val.len()) * 8
    }
    fn full_of(a: &dyn Upper) -> Csr {
        let n = a.n();
        let mut cnt = vec![0usize; n + 1];
        for i in 0..n {
            for &j in a.row(i).0 {
                cnt[i + 1] += 1;
                if j != i {
                    cnt[j + 1] += 1;
                }
            }
        }
        for i in 0..n {
            cnt[i + 1] += cnt[i];
        }
        let mut next = cnt[..n].to_vec();
        let mut col = vec![0usize; cnt[n]];
        let mut val = vec![0.0; cnt[n]];
        // Row i: first the column entries (j < i, from rows j < i in order), then row i's own (j >= i): sorted.
        for i in 0..n {
            let (c, v) = a.row(i);
            for (&j, &w) in c.iter().zip(v) {
                col[next[i]] = j;
                val[next[i]] = w;
                next[i] += 1;
                if j != i {
                    col[next[j]] = i;
                    val[next[j]] = w;
                    next[j] += 1;
                }
            }
        }
        // Each row is filled out of column order: sort it.
        for i in 0..n {
            let (s, e) = (cnt[i], cnt[i + 1]);
            let mut idx: Vec<usize> = (s..e).collect();
            idx.sort_by_key(|&q| col[q]);
            let cs: Vec<usize> = idx.iter().map(|&q| col[q]).collect();
            let vs: Vec<f64> = idx.iter().map(|&q| val[q]).collect();
            col[s..e].copy_from_slice(&cs);
            val[s..e].copy_from_slice(&vs);
        }
        Csr { rows: n, cols: n, rs: cnt, col, val }
    }
    /// self * b (rows x b.cols), a dense accumulator with a marker list, columns sorted.
    fn times(&self, b: &Csr) -> Csr {
        let mut acc = vec![0.0f64; b.cols];
        let mut mark = vec![usize::MAX; b.cols];
        let mut list = vec![];
        let mut rs = vec![0usize; self.rows + 1];
        let (mut col, mut val) = (vec![], vec![]);
        for i in 0..self.rows {
            list.clear();
            for q in self.rs[i]..self.rs[i + 1] {
                let (k, w) = (self.col[q], self.val[q]);
                for q2 in b.rs[k]..b.rs[k + 1] {
                    let j = b.col[q2];
                    if mark[j] != i {
                        mark[j] = i;
                        acc[j] = 0.0;
                        list.push(j);
                    }
                    acc[j] += w * b.val[q2];
                }
            }
            list.sort_unstable();
            for &j in &list {
                col.push(j);
                val.push(acc[j]);
            }
            rs[i + 1] = col.len();
        }
        Csr { rows: self.rows, cols: b.cols, rs, col, val }
    }
    fn transpose(&self) -> Csr {
        let mut cnt = vec![0usize; self.cols + 1];
        for &j in &self.col {
            cnt[j + 1] += 1;
        }
        for j in 0..self.cols {
            cnt[j + 1] += cnt[j];
        }
        let mut next = cnt[..self.cols].to_vec();
        let mut col = vec![0usize; self.col.len()];
        let mut val = vec![0.0; self.col.len()];
        for i in 0..self.rows {
            for q in self.rs[i]..self.rs[i + 1] {
                let j = self.col[q];
                col[next[j]] = i;
                val[next[j]] = self.val[q];
                next[j] += 1;
            }
        }
        Csr { rows: self.cols, cols: self.rows, rs: cnt, col, val }
    }
}

struct Level {
    a: Up,
    p: Csr,
}

struct Sa<'a> {
    a0: &'a SymCsr,
    p0: Csr,
    levels: Vec<Level>,
    coarse: Vec<f64>,
    m: usize,
    work: Vec<(Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>)>,
    pub sizes: Vec<(usize, usize)>,
    pub complexity: f64,
}

/// Forward Gauss-Seidel from the upper triangle (the lower part through the accumulator t: newest values).
fn gs_forward(a: &dyn Upper, b: &[f64], x: &mut [f64], t: &mut [f64]) {
    let n = a.n();
    t.iter_mut().for_each(|v| *v = 0.0);
    for i in 0..n {
        let (c, v) = a.row(i);
        let mut s = b[i] - t[i];
        for q in 1..c.len() {
            s -= v[q] * x[c[q]];
        }
        x[i] = s / v[0];
        let xi = x[i];
        for q in 1..c.len() {
            t[c[q]] += v[q] * xi;
        }
    }
}

/// Backward Gauss-Seidel: the lower part (older values) precomputed into t, the upper part read with the newest.
fn gs_backward(a: &dyn Upper, b: &[f64], x: &mut [f64], t: &mut [f64]) {
    let n = a.n();
    t.iter_mut().for_each(|v| *v = 0.0);
    for i in 0..n {
        let (c, v) = a.row(i);
        let xi = x[i];
        for q in 1..c.len() {
            t[c[q]] += v[q] * xi;
        }
    }
    for i in (0..n).rev() {
        let (c, v) = a.row(i);
        let mut s = b[i] - t[i];
        for q in 1..c.len() {
            s -= v[q] * x[c[q]];
        }
        x[i] = s / v[0];
    }
}

/// One aggregation level: (P, coarse near-null space, coarse block starts).
fn sa_level(full: &Csr, blocks: &[usize], bnull: &[[f64; 6]], held: &[bool], theta: f64) -> (Csr, Vec<[f64; 6]>, Vec<usize>) {
    let n = full.rows;
    let nb = blocks.len() - 1;
    let mut blk = vec![0usize; n];
    for b in 0..nb {
        for r in blocks[b]..blocks[b + 1] {
            blk[r] = b;
        }
    }
    // Block norms (Frobenius) of every block pair, in block-row order; the diagonal's.
    let mut acc = vec![0.0f64; nb];
    let mut mark = vec![usize::MAX; nb];
    let mut list = vec![];
    let mut nbr_rs = vec![0usize; nb + 1];
    let mut nbr: Vec<(usize, f64)> = vec![];
    let mut dnorm = vec![0.0f64; nb];
    for b in 0..nb {
        list.clear();
        for r in blocks[b]..blocks[b + 1] {
            for q in full.rs[r]..full.rs[r + 1] {
                let j = blk[full.col[q]];
                if mark[j] != b {
                    mark[j] = b;
                    acc[j] = 0.0;
                    list.push(j);
                }
                acc[j] += full.val[q] * full.val[q];
            }
        }
        list.sort_unstable();
        for &j in &list {
            if j == b {
                dnorm[b] = acc[j].sqrt();
            } else {
                nbr.push((j, acc[j].sqrt()));
            }
        }
        nbr_rs[b + 1] = nbr.len();
    }
    let free = |b: usize| (blocks[b]..blocks[b + 1]).any(|r| !held[r]);
    let strong: Vec<Vec<usize>> = (0..nb)
        .map(|b| {
            if !free(b) {
                return vec![];
            }
            nbr[nbr_rs[b]..nbr_rs[b + 1]].iter().filter(|(j, w)| free(*j) && *w >= theta * (dnorm[b] * dnorm[*j]).sqrt()).map(|(j, _)| *j).collect()
        })
        .collect();
    drop(nbr);
    // Aggregation (Vanek, Mandel, Brezina 1996): phase 1 roots whose strong neighbourhood is free, phase 2 joins the
    // first phase-1 neighbour's aggregate, phase 3 the rest with their unaggregated neighbours. In block order.
    const NONE: usize = usize::MAX;
    let mut agg = vec![NONE; nb];
    let mut nagg = 0;
    for b in 0..nb {
        if strong[b].is_empty() || agg[b] != NONE || strong[b].iter().any(|&j| agg[j] != NONE) {
            continue;
        }
        agg[b] = nagg;
        for &j in &strong[b] {
            agg[j] = nagg;
        }
        nagg += 1;
    }
    let phase1 = agg.clone();
    for b in 0..nb {
        if agg[b] == NONE && !strong[b].is_empty() {
            if let Some(&j) = strong[b].iter().find(|&&j| phase1[j] != NONE) {
                agg[b] = phase1[j];
            }
        }
    }
    for b in 0..nb {
        if agg[b] == NONE && !strong[b].is_empty() {
            agg[b] = nagg;
            for &j in &strong[b] {
                if agg[j] == NONE {
                    agg[j] = nagg;
                }
            }
            nagg += 1;
        }
    }
    // Members of each aggregate, in block order.
    let mut members: Vec<Vec<usize>> = vec![vec![]; nagg];
    for b in 0..nb {
        if agg[b] != NONE {
            members[agg[b]].push(b);
        }
    }
    // Tentative prolongator: per aggregate, modified Gram-Schmidt on its rows of the near-null space.
    let mut ptrip: Vec<(usize, usize, f64)> = vec![];
    let mut cblocks = vec![0usize];
    let mut cnull: Vec<[f64; 6]> = vec![];
    for mem in &members {
        let rows: Vec<usize> = mem.iter().flat_map(|&b| blocks[b]..blocks[b + 1]).filter(|&r| !held[r]).collect();
        let m = rows.len();
        let mut q: Vec<Vec<f64>> = vec![];
        let scale = (0..6).map(|c| rows.iter().map(|&r| bnull[r][c] * bnull[r][c]).sum::<f64>().sqrt()).fold(0.0, f64::max);
        for c in 0..6 {
            let mut v: Vec<f64> = rows.iter().map(|&r| bnull[r][c]).collect();
            for _pass in 0..2 {
                for qk in &q {
                    let d = dot(qk, &v);
                    v.iter_mut().zip(qk).for_each(|(x, y)| *x -= d * y);
                }
            }
            let nv = dot(&v, &v).sqrt();
            if nv > 1e-8 * scale && q.len() < m {
                v.iter_mut().for_each(|x| *x /= nv);
                q.push(v);
            }
        }
        let c0 = *cblocks.last().unwrap();
        for (t, qt) in q.iter().enumerate() {
            for (k, &r) in rows.iter().enumerate() {
                ptrip.push((r, c0 + t, qt[k]));
            }
            let mut rrow = [0.0f64; 6];
            for c in 0..6 {
                rrow[c] = rows.iter().enumerate().map(|(k, &r)| qt[k] * bnull[r][c]).sum();
            }
            cnull.push(rrow);
        }
        cblocks.push(c0 + q.len());
    }
    let nc = *cblocks.last().unwrap();
    ptrip.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    let mut rs = vec![0usize; n + 1];
    let (mut col, mut val) = (vec![], vec![]);
    for &(r, c, v) in &ptrip {
        col.push(c);
        val.push(v);
        rs[r + 1] += 1;
    }
    for i in 0..n {
        rs[i + 1] += rs[i];
    }
    drop(ptrip);
    let pt = Csr { rows: n, cols: nc, rs, col, val };
    // rho(D^-1 A): 30 power steps from a fixed vector.
    let dinv: Vec<f64> = (0..n)
        .map(|i| {
            let q = (full.rs[i]..full.rs[i + 1]).find(|&q| full.col[q] == i).unwrap();
            1.0 / full.val[q]
        })
        .collect();
    let mut v: Vec<f64> = (0..n).map(|i| 1.0 + (i % 7) as f64 / 7.0).collect();
    let mut w = vec![0.0; n];
    let mut rho = 0.0;
    for _ in 0..30 {
        for i in 0..n {
            let mut s = 0.0;
            for q in full.rs[i]..full.rs[i + 1] {
                s += full.val[q] * v[full.col[q]];
            }
            w[i] = dinv[i] * s;
        }
        let nw = dot(&w, &w).sqrt();
        rho = nw / dot(&v, &v).sqrt();
        v.iter_mut().zip(&w).for_each(|(a, b)| *a = b / nw);
    }
    let omega = 4.0 / (3.0 * rho * 1.05);
    // P = Pt - omega D^-1 A Pt.
    let ap = full.times(&pt);
    let mut rs = vec![0usize; n + 1];
    let (mut col, mut val) = (vec![], vec![]);
    for i in 0..n {
        let (mut a, ea) = (pt.rs[i], pt.rs[i + 1]);
        let (mut b, eb) = (ap.rs[i], ap.rs[i + 1]);
        while a < ea || b < eb {
            let ca = if a < ea { pt.col[a] } else { usize::MAX };
            let cb = if b < eb { ap.col[b] } else { usize::MAX };
            if ca < cb {
                col.push(ca);
                val.push(pt.val[a]);
                a += 1;
            } else if cb < ca {
                col.push(cb);
                val.push(-omega * dinv[i] * ap.val[b]);
                b += 1;
            } else {
                col.push(ca);
                val.push(pt.val[a] - omega * dinv[i] * ap.val[b]);
                a += 1;
                b += 1;
            }
        }
        rs[i + 1] = col.len();
    }
    (Csr { rows: n, cols: nc, rs, col, val }, cnull, cblocks)
}

/// The coarse operator P^T A P, kept as its upper triangle (exactly symmetric).
fn galerkin(full: &Csr, p: &Csr) -> Up {
    let ap = full.times(p);
    let pt = p.transpose();
    let c = pt.times(&ap);
    let n = c.rows;
    let mut rs = vec![0usize; n + 1];
    let (mut col, mut val) = (vec![], vec![]);
    for i in 0..n {
        for q in c.rs[i]..c.rs[i + 1] {
            if c.col[q] >= i {
                col.push(c.col[q]);
                val.push(c.val[q]);
            }
        }
        rs[i + 1] = col.len();
    }
    Up { n, rs, col, val }
}

impl<'a> Sa<'a> {
    fn new(sys: &'a Sys, theta: f64, coarse_max: usize) -> Sa<'a> {
        let n = sys.k.n();
        let nn = n / 3;
        let c = sys.xyz.iter().take(nn).fold(Vec3::new(0.0, 0.0, 0.0), |a, &p| a + p) * (1.0 / nn as f64);
        // Rigid-body modes: three translations and three rotations about the centroid; held DOFs zero.
        let mut bnull = vec![[0.0f64; 6]; n];
        for i in 0..nn {
            let p = sys.xyz[i] - c;
            let rows = [[1.0, 0.0, 0.0, 0.0, p.z, -p.y], [0.0, 1.0, 0.0, -p.z, 0.0, p.x], [0.0, 0.0, 1.0, p.y, -p.x, 0.0]];
            for d in 0..3 {
                if !sys.held[3 * i + d] {
                    bnull[3 * i + d] = rows[d];
                }
            }
        }
        let blocks: Vec<usize> = (0..=nn).map(|b| 3 * b).collect();
        let full0 = Csr::full_of(&sys.k);
        let (p0, mut bn, mut bl) = sa_level(&full0, &blocks, &bnull, &sys.held, theta);
        drop(bnull);
        let mut a = galerkin(&full0, &p0);
        drop(full0);
        let mut sizes = vec![(n, sys.k.nnz()), (a.n, a.col.len())];
        let mut levels = vec![];
        while a.n > coarse_max && levels.len() < 12 {
            let full = Csr::full_of(&a);
            let held = vec![false; a.n];
            let (p, bn2, bl2) = sa_level(&full, &bl, &bn, &held, theta);
            if p.cols as f64 > 0.85 * a.n as f64 {
                break;
            }
            let ac = galerkin(&full, &p);
            drop(full);
            sizes.push((ac.n, ac.col.len()));
            levels.push(Level { a, p });
            a = ac;
            bn = bn2;
            bl = bl2;
        }
        // The coarsest: dense Cholesky (a stalled coarsening would make it huge: refused).
        let m = a.n;
        assert!(m <= 6000, "coarsening stalled at {m}");
        let mut d = vec![0.0f64; m * m];
        for i in 0..m {
            let (cc, vv) = a.row(i);
            for (&j, &w) in cc.iter().zip(vv) {
                d[i * m + j] = w;
                d[j * m + i] = w;
            }
        }
        for k in 0..m {
            let mut s = d[k * m + k];
            for p in 0..k {
                s -= d[k * m + p] * d[k * m + p];
            }
            assert!(s > 0.0, "coarse Cholesky pivot {k}: {s}");
            let s = s.sqrt();
            d[k * m + k] = s;
            for i in k + 1..m {
                let mut t = d[i * m + k];
                for p in 0..k {
                    t -= d[i * m + p] * d[k * m + p];
                }
                d[i * m + k] = t / s;
            }
        }
        let total_nnz: usize = sizes.iter().map(|s| s.1).sum();
        let complexity = total_nnz as f64 / sizes[0].1 as f64;
        let mut all_n = vec![n];
        all_n.extend(levels.iter().map(|l| l.a.n));
        let work = all_n.iter().map(|&k| (vec![0.0; k], vec![0.0; k], vec![0.0; k], vec![0.0; k])).collect();
        // The coarsest's own Up is not needed past the factor.
        drop(a);
        Sa { a0: &sys.k, p0, levels, coarse: d, m, work, sizes, complexity }
    }

    fn level_a(&self, l: usize) -> &dyn Upper {
        if l == 0 { self.a0 } else { &self.levels[l - 1].a }
    }
    fn level_p(&self, l: usize) -> &Csr {
        if l == 0 { &self.p0 } else { &self.levels[l - 1].p }
    }

    fn vcycle(&mut self, l: usize, b: &[f64], x: &mut [f64]) {
        let nl = self.levels.len() + 1;
        if l == nl {
            // b is on the coarsest: dense solve.
            let m = self.m;
            let d = &self.coarse;
            x[..m].copy_from_slice(&b[..m]);
            for i in 0..m {
                let mut s = x[i];
                for p in 0..i {
                    s -= d[i * m + p] * x[p];
                }
                x[i] = s / d[i * m + i];
            }
            for i in (0..m).rev() {
                let mut s = x[i];
                for p in i + 1..m {
                    s -= d[p * m + i] * x[p];
                }
                x[i] = s / d[i * m + i];
            }
            return;
        }
        let (mut t, mut r, _, _) = std::mem::take(&mut self.work[l]);
        x.iter_mut().for_each(|v| *v = 0.0);
        gs_forward(self.level_a(l), b, x, &mut t);
        mul(self.level_a(l), x, &mut r);
        r.iter_mut().zip(b).for_each(|(ri, bi)| *ri = bi - *ri);
        let p = self.level_p(l);
        let nc = p.cols;
        let mut bc = vec![0.0; nc];
        for i in 0..p.rows {
            for q in p.rs[i]..p.rs[i + 1] {
                bc[p.col[q]] += p.val[q] * r[i];
            }
        }
        let mut xc = vec![0.0; nc];
        self.vcycle(l + 1, &bc, &mut xc);
        let p = self.level_p(l);
        for i in 0..p.rows {
            let mut s = 0.0;
            for q in p.rs[i]..p.rs[i + 1] {
                s += p.val[q] * xc[p.col[q]];
            }
            x[i] += s;
        }
        gs_backward(self.level_a(l), b, x, &mut t);
        self.work[l] = (t, r, vec![], vec![]);
    }
}
impl Pre for Sa<'_> {
    fn apply(&mut self, r: &[f64], z: &mut [f64]) {
        self.vcycle(0, r, z);
    }
    fn bytes(&self) -> usize {
        self.p0.bytes() + self.levels.iter().map(|l| l.a.bytes() + l.p.bytes()).sum::<usize>() + self.coarse.len() * 8
    }
}

/// PCG from x0 = 0 (geom_core's stop: |r| <= tol |b|, the true residual then checked, a restart if it fails).
fn pcg(a: &SymCsr, b: &[f64], pre: &mut dyn Pre) -> (Vec<f64>, usize, f64) {
    let n = a.n();
    let mut x = vec![0.0; n];
    let mut r = b.to_vec();
    let mut z = vec![0.0; n];
    let mut d = vec![0.0; n];
    let mut q = vec![0.0; n];
    let bn = dot(b, b).sqrt();
    pre.apply(&r, &mut z);
    d.copy_from_slice(&z);
    let mut rz = dot(&r, &z);
    let mut it = 0;
    loop {
        if it >= max_it() {
            mul(a, &x, &mut q);
            let tr: f64 = b.iter().zip(&q).map(|(bi, qi)| (bi - qi) * (bi - qi)).sum::<f64>().sqrt();
            println!("NOTCONV the next row stopped at the cap, {it} iterations, true residual {:.2e} (goal {TOL:.0e})", tr / bn);
            return (x, it, -(tr / bn));
        }
        mul(a, &d, &mut q);
        let alpha = rz / dot(&d, &q);
        x.iter_mut().zip(&d).for_each(|(xi, di)| *xi += alpha * di);
        r.iter_mut().zip(&q).for_each(|(ri, qi)| *ri -= alpha * qi);
        it += 1;
        if dot(&r, &r).sqrt() <= TOL * bn {
            mul(a, &x, &mut q);
            let tr: Vec<f64> = b.iter().zip(&q).map(|(bi, qi)| bi - qi).collect();
            let rn = dot(&tr, &tr).sqrt();
            if rn <= TOL * bn {
                return (x, it, rn / bn);
            }
            r.copy_from_slice(&tr);
            pre.apply(&r, &mut z);
            d.copy_from_slice(&z);
            rz = dot(&r, &z);
            continue;
        }
        pre.apply(&r, &mut z);
        let rz2 = dot(&r, &z);
        let beta = rz2 / rz;
        rz = rz2;
        d.iter_mut().zip(&z).for_each(|(di, zi)| *di = zi + beta * *di);
    }
}

fn bits(x: &[f64]) -> u64 {
    x.iter().fold(0xcbf29ce484222325u64, |h, v| (h ^ v.to_bits()).wrapping_mul(0x100000001b3))
}

/// One row of the table: the candidate's figures against u*.
fn report(shape: &str, dof: usize, name: &str, setup: f64, iter_s: f64, it: usize, extra_peak: usize, sys_bytes: usize, x: &[f64], sys: &Sys, note: &str) {
    let fu = dot(&sys.f, &sys.ustar);
    let fx = dot(&sys.f, x);
    let umax = |v: &[f64]| v.chunks(3).map(|c| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()).fold(0.0, f64::max);
    let dmax = x.iter().zip(&sys.ustar).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    println!(
        "ROW | {shape} | {dof} | {name} | {it} | {setup:.2} | {:.2} | {iter_s:.2} | {:.1} | {:.0} | {:.0} | {:.1e} | {:.1e} | {:.1e} | {note}",
        if it > 0 { 1000.0 * iter_s / it as f64 } else { 0.0 },
        setup + iter_s,
        extra_peak as f64 / 1e6,
        (sys_bytes + extra_peak) as f64 / 1e6,
        ((fx - fu) / fu).abs(),
        (umax(x) - umax(&sys.ustar)).abs() / umax(&sys.ustar),
        dmax / umax(&sys.ustar),
    );
}

#[test]
#[ignore]
fn sr1469_precond() {
    // A measuring tool, not a check: without what it reads it says so and stops, so that a run of every ignored test shows true reds only.
    if let Some(v) = ["SR_SHAPE", "SR_H"].into_iter().find(|v| std::env::var(v).is_err()) {
        test_fetch::skipped(&format!("sr1469_precond: nothing measured, {v} is not set"));
        return;
    }
    let name = std::env::var("SR_SHAPE").unwrap();
    let hs: Vec<f64> = std::env::var("SR_H").unwrap().split(',').map(|s| s.parse().unwrap()).collect();
    let only: Vec<String> = std::env::var("SR_ONLY").unwrap_or("today,ic0rcm,ic0nat,ic0f32,ic1,sa".into()).split(',').map(String::from).collect();
    let theta: f64 = std::env::var("SR_THETA").map(|s| s.parse().unwrap()).unwrap_or(0.02);
    let has = |c: &str| only.iter().any(|o| o == c);
    let mat = iso_fixture();
    for h in hs {
        let base = NOW.load(Relaxed);
        PEAK.store(base, Relaxed);
        let (m, sl) = shape(&name, h);
        let dof = 3 * m.nodes.len();
        println!("MESH {name} h {h}: {} tets, DOF {dof}, mesh peak {:.0} MB", m.tets.len(), (PEAK.load(Relaxed) - base) as f64 / 1e6);
        if std::env::var("SR_MESHONLY").is_ok() {
            continue;
        }
        let (sup, load) = sl(&m);
        let fixed = match &sup {
            Support::Fixed { face } => face.clone(),
            _ => unreachable!(),
        };
        // SR1470: THE PRODUCT-PATH TABLE (SR_PRODUCT): the path before SR1470 (PCG + IC(0) on RCM, forced) unless
        // SR_SKIPTODAY, then the product as it ships (Study::new's defaults: Auto, smoothed aggregation, the floor-aware
        // stop), each timed with its counted peak heap; the product's energy and peak against the old path's.
        if std::env::var("SR_PRODUCT").is_ok() {
            let mk = || {
                let mut s = Study::new(&m, &mat, T);
                s.supports = vec![sup.clone()];
                s.loads = vec![load.clone()];
                s.budget = avail() / 2;
                s
            };
            let go = |s: &Study| {
                let h0 = NOW.load(Relaxed);
                PEAK.store(h0, Relaxed);
                let t = Instant::now();
                let r = run_watched(s, &mut |_| true);
                (r, t.elapsed().as_secs_f64(), PEAK.load(Relaxed) - h0)
            };
            let old = if std::env::var("SR_SKIPTODAY").is_ok() {
                None
            } else {
                let mut s = mk();
                s.road = Road::Pcg;
                s.precond = Precond::Ic0;
                let (r, secs, heap) = go(&s);
                match &r {
                    Ok(r) => println!("PRODUCT | {name} | {dof} | before (PCG + IC(0)) | {} | {secs:.2} | {:.0} | {:.0} | {:.6} | {:.3} | - | - |", r.cost.iterations, r.cost.bytes as f64 / 1e6, heap as f64 / 1e6, r.energy, r.worst.von_mises),
                    Err(e) => println!("PRODUCT | {name} | {dof} | before (PCG + IC(0)) | refused {e:?} | {secs:.2} | | {:.0} | | | | |", heap as f64 / 1e6),
                }
                r.ok()
            };
            let (r, secs, heap) = go(&mk());
            match r {
                Ok(r) => {
                    let (de, dp) = match &old {
                        Some(o) => (format!("{:.1e}", ((r.energy - o.energy) / o.energy).abs()), format!("{:.1e}", ((r.worst.von_mises - o.worst.von_mises) / o.worst.von_mises).abs())),
                        None => ("-".into(), "-".into()),
                    };
                    println!(
                        "PRODUCT | {name} | {dof} | after: {}{}{} | {} | {secs:.2} | {:.0} | {:.0} | {:.6} | {:.3} | {de} | {dp} |",
                        r.cost.road_words(),
                        if r.cost.fell_back { " (fell back)" } else { "" },
                        r.cost.floor_sentence().map_or(String::new(), |l| format!("; {l}")),
                        r.cost.iterations,
                        r.cost.bytes as f64 / 1e6,
                        heap as f64 / 1e6,
                        r.energy,
                        r.worst.von_mises
                    );
                    assert_eq!(r.cost.bytes, heap, "C5: Cost.bytes is the counted peak");
                }
                Err(e) => println!("PRODUCT | {name} | {dof} | after | refused {e:?} | {secs:.2} | | {:.0} | | | | |", heap as f64 / 1e6),
            }
            continue;
        }
        // TODAY: the study as the product runs it (PCG + IC(0) on RCM), timed and its peak heap; None when it refuses on
        // both roads (or SR_SKIPTODAY): then u* is a manufactured cantilever bending field (below).
        let today = |m: &VolMesh, sup: Support, load: Load| -> Option<Vec<f64>> {
            let mut s = Study::new(m, &mat, T);
            s.supports = vec![sup];
            s.loads = vec![load];
            s.budget = avail() / 2;
            s.road = Road::Pcg;
            s.precond = Precond::Ic0;
            let held0 = NOW.load(Relaxed);
            PEAK.store(held0, Relaxed);
            let t0 = Instant::now();
            let mut first_iter = None;
            let r = run_watched(&s, &mut |p| {
                if p.stage == fea_core::Stage::Iterating && first_iter.is_none() {
                    first_iter = Some(t0.elapsed().as_secs_f64());
                }
                true
            })
            ;
            // Today's PCG refused (a thin plate's bending: NotConverged): u* from today's direct road where it fits.
            let r = match r {
                Ok(r) => r,
                Err(e) => {
                    println!("TODAY {name} DOF {dof}: PCG + IC(0) REFUSED after {:.2} s: {e:?}", t0.elapsed().as_secs_f64());
                    s.road = Road::Envelope;
                    let t1 = Instant::now();
                    match run_watched(&s, &mut |_| true) {
                        Ok(r) => {
                            println!("TODAY {name} DOF {dof}: the envelope (direct) road {:.2} s, Cost.bytes {:.0} MB, peak vM {:.2} MPa, energy {:.6} (u* from it)", t1.elapsed().as_secs_f64(), r.cost.bytes as f64 / 1e6, r.worst.von_mises, r.energy);
                            r
                        }
                        Err(e) => {
                            println!("TODAY {name} DOF {dof}: the envelope road refused too: {e:?}");
                            return None;
                        }
                    }
                }
            };
            let today_total = t0.elapsed().as_secs_f64();
            let today_peak = PEAK.load(Relaxed) - held0;
            println!(
                "TODAY {name} DOF {dof}: {today_total:.2} s (iterating from {:.2} s), iterations {}, shift {}, Cost.bytes {:.0} MB, counted peak {:.0} MB, peak vM {:.2} MPa, energy {:.6}",
                first_iter.unwrap_or(0.0),
                r.cost.iterations,
                r.cost.shift,
                r.cost.bytes as f64 / 1e6,
                today_peak as f64 / 1e6,
                r.worst.von_mises,
                r.energy
            );
            let ustar: Vec<f64> = r.displacement.iter().flat_map(|v| [v.x, v.y, v.z]).collect();
            drop(r);
            drop(s);
            Some(ustar)
        };
        let ustar = match if std::env::var("SR_SKIPTODAY").is_ok() { None } else { today(&m, sup, load) } {
            Some(u) => u,
            None => {
                // u_z = c x^2 (3L - x), u_x = -(z - t/2) c (6 L x - 3 x^2): zero with zero slope at x = 0 (the fixed face).
                let (l, t, c) = (120.0, 2.0, 1e-7);
                println!("MANUFACTURED {name} DOF {dof}: u* = cantilever bending (c {c:e}); f = K_c u*");
                m.nodes.iter().flat_map(|p| [-(p.z - t / 2.0) * c * (6.0 * l * p.x - 3.0 * p.x * p.x), 0.0, c * p.x * p.x * (3.0 * l - p.x)]).collect()
            }
        };
        let sys = system(&m, &fixed, ustar);
        drop(m);
        let n = sys.k.n();
        let sys_bytes = SymCsr::csr_bytes(n, sys.k.nnz()) + 3 * n * 8;
        let start = |label: &str| {
            let h0 = NOW.load(Relaxed);
            PEAK.store(h0, Relaxed);
            let _ = label;
            (h0, Instant::now())
        };
        // TODAY'S PRECONDITIONER ON THE REBUILT SYSTEM (geom_core): its iterations must be today's.
        if has("today") || has("ic0rcm") {
            let (h0, t) = start("ic0rcm");
            let perm = rcm(&sys.k, usize::MAX).unwrap();
            let pu = permuted(&sys.k, Some(&perm));
            let kp = SymCsr::from_parts(n, pu.rs, pu.col, pu.val).unwrap();
            let rhs: Vec<f64> = perm.iter().map(|&o| sys.f[o]).collect();
            let setup = t.elapsed().as_secs_f64();
            let t2 = Instant::now();
            let p = Pcg { precond: Precond::Ic0, rel_tol: TOL, max_iter: max_it() };
            let sol = match solve_pcg_watched(&kp, &rhs, &p, &fea_core::IC0_SHIFTS, usize::MAX, &mut |_| true) {
                Ok(s) => s,
                Err(e) => {
                    println!("ROW | {name} | {dof} | IC(0) RCM f64 (geom_core, today) | NOT CONVERGED | {:.2} | | {:.2} | | | | | | | {e:?}", setup, t2.elapsed().as_secs_f64());
                    geom_core::linalg::Solution { x: vec![], iterations: 0, residual: 0.0, bytes: 0, shift: 0.0, floor: None }
                }
            };
            let it_s = t2.elapsed().as_secs_f64();
            if !sol.x.is_empty() {
            let mut x = vec![0.0; n];
            perm.iter().enumerate().for_each(|(new, &old)| x[old] = sol.x[new]);
            let extra = PEAK.load(Relaxed) - h0;
            report(&name, dof, "IC(0) RCM f64 (geom_core, today)", setup, it_s, sol.iterations, extra, sys_bytes, &x, &sys, &format!("shift {}", sol.shift));
            }
        }
        let ic = |label: &str, perm: Option<Vec<usize>>, level1: bool, f32v: bool| {
            let (h0, t) = start(label);
            let a = permuted(&sys.k, perm.as_deref());
            let pat = if level1 { ic1_pattern(&a) } else { a.clone() };
            let fill = pat.col.len() as f64 / a.col.len() as f64;
            let (x, it, it_s, shift, setup, resident) = if f32v {
                let mut pre: Ic<f32> = Ic::new(&a, pat, perm);
                drop(a);
                let setup = t.elapsed().as_secs_f64();
                let t2 = Instant::now();
                let (x, it, _) = pcg(&sys.k, &sys.f, &mut pre);
                (x, it, t2.elapsed().as_secs_f64(), pre.shift, setup, pre.bytes())
            } else {
                let mut pre: Ic<f64> = Ic::new(&a, pat, perm);
                drop(a);
                let setup = t.elapsed().as_secs_f64();
                let t2 = Instant::now();
                let (x, it, _) = pcg(&sys.k, &sys.f, &mut pre);
                (x, it, t2.elapsed().as_secs_f64(), pre.shift, setup, pre.bytes())
            };
            let extra = PEAK.load(Relaxed) - h0;
            report(&name, dof, label, setup, it_s, it, extra, sys_bytes, &x, &sys, &format!("shift {shift}, factor nnz / A nnz {fill:.2}, factor held {:.0} MB (pattern copied, values {})", resident as f64 / 1e6, if f32v { "f32" } else { "f64" }));
        };
        if has("ic0nat") {
            ic("IC(0) natural f64", None, false, false);
        }
        if has("ic0rcmown") {
            ic("IC(0) RCM f64 (own, check)", Some(rcm(&sys.k, usize::MAX).unwrap()), false, false);
        }
        if has("ic0f32") {
            ic("IC(0) RCM f32", Some(rcm(&sys.k, usize::MAX).unwrap()), false, true);
        }
        if has("ic1") {
            ic("IC(1) RCM f64", Some(rcm(&sys.k, usize::MAX).unwrap()), true, false);
        }
        if has("ic1nat") {
            ic("IC(1) natural f64", None, true, false);
        }
        if has("sacore") {
            // SR1470: the product's hierarchy (geom_core linalg::sa), its own byte figures against the counted heap.
            let (h0, t) = start("sacore");
            let nn = sys.k.n() / 3;
            let c = sys.xyz.iter().take(nn).fold(Vec3::new(0.0, 0.0, 0.0), |a, &p| a + p) * (1.0 / nn as f64);
            let null = |r: usize, col: usize| -> f64 {
                if sys.held[r] {
                    return 0.0;
                }
                let p = sys.xyz[r / 3] - c;
                let rows = [[1.0, 0.0, 0.0, 0.0, p.z, -p.y], [0.0, 1.0, 0.0, -p.z, 0.0, p.x], [0.0, 0.0, 1.0, p.y, -p.x, 0.0]];
                rows[r % 3][col]
            };
            let mut sa = geom_core::linalg::sa::Sa::build_watched(&sys.k, &null, &sys.held, usize::MAX, &mut || true).unwrap();
            let setup = t.elapsed().as_secs_f64();
            let setup_heap = PEAK.load(Relaxed) - h0;
            let t2 = Instant::now();
            let sol = geom_core::linalg::solve_pcg_sa_watched(&sys.k, &sys.f, &mut sa, TOL, max_it(), usize::MAX, &mut |_| true).unwrap();
            let it_s = t2.elapsed().as_secs_f64();
            let extra = PEAK.load(Relaxed) - h0;
            report(&name, dof, "SA core (geom_core)", setup, it_s, sol.iterations, extra, sys_bytes, &sol.x, &sys, &format!("setup peak {} B (heap {} B), kept {} B, levels {:?}", sa.peak, setup_heap, sa.bytes, sa.levels));
        }
        if has("sa") {
            let runs = if std::env::var("SR_DET").is_ok() { 2 } else { 1 };
            let mut seen = vec![];
            for _ in 0..runs {
                let (h0, t) = start("sa");
                let mut pre = Sa::new(&sys, theta, 1500);
                let setup = t.elapsed().as_secs_f64();
                let t2 = Instant::now();
                let (x, it, _) = pcg(&sys.k, &sys.f, &mut pre);
                let it_s = t2.elapsed().as_secs_f64();
                let extra = PEAK.load(Relaxed) - h0;
                let lv: Vec<String> = pre.sizes.iter().map(|(n, z)| format!("{n}/{z}")).collect();
                report(&name, dof, "SA-AMG (V(1,1) sym GS)", setup, it_s, it, extra, sys_bytes, &x, &sys, &format!("theta {theta}, levels n/nnz {}, operator complexity {:.2}, hierarchy {:.0} MB", lv.join(" "), pre.complexity, pre.bytes() as f64 / 1e6));
                seen.push(bits(&x));
            }
            if seen.len() == 2 {
                println!("DET {name} DOF {dof}: SA x bits {:016x} {:016x} -> {}", seen[0], seen[1], if seen[0] == seen[1] { "SAME" } else { "DIFFERENT" });
            }
        }
    }
}
