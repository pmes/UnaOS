// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-KINDS (SR1491-SR1495) DESIGN MEASURE: natural frequencies and linear buckling, PROTOTYPED IN A TEST FILE ONLY
//! (never a shipped path; `#[ignore]`, release): `cargo test --release -p fea_core --test sr1491_kinds -- --ignored
//! --nocapture` with KINDS_CASE = beams | freefree | plate | columns | cost (KINDS_H, KINDS_COST_H).
//!
//! What it builds beside fea_core's own K (`assemble`, T10): the CONSISTENT T10 mass (rho int N_a N_b dV, TET11, exact
//! for straight T10), the GEOMETRIC STIFFNESS of a static stress field (int grad N_a . sigma grad N_b dV, TET5, exact),
//! the held sets (each case's own: clamped, simply supported, pinned), and two eigensolvers:
//! * LOBPCG (Knyazev 2001) for the lowest modes of K x = w^2 M x, preconditioned by geom_core's smoothed aggregation
//!   (one V-cycle on K, or on K + sigma M when the part is free), with the held rows projected out and, for a free part,
//!   the six rigid-body modes deflated (M-orthogonal projection), never reported as tiny frequencies;
//! * block inverse (subspace) iteration, K^-1 M by SA-PCG solves, with Rayleigh-Ritz: the comparison.
//! Buckling solves the pencil (Kg, K): K is the positive-definite side, nu = -1/lambda; the smallest nu gives the
//! first buckling factor under the load, the largest the factor under the reversed load.
//! Every loop is in index order; the start vectors are splitmix64 from a fixed seed: the same bits on every run.
#[path = "../../../test_fetch.rs"]
mod test_fetch;

mod bench;
use bench::{T, extrude_sized, lines, rect};
use fea_core::{Order, assemble, constitutive, face_traction};
use geom_core::Vec3;
use geom_core::linalg::sa::Sa;
use geom_core::linalg::{SplitMix64, SymCsr, jacobi_sym, norm_inf, solve_pcg_sa_watched};
use sketch_core::Profile;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
use volmesh_core::VolMesh;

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

const E: f64 = 200_000.0;
const NU: f64 = 0.3;
const RHO: f64 = 7.85e-9; // t/mm^3 (steel)

fn mat() -> material_core::Material {
    bench::iso_fixture()
}

fn cells(m: &VolMesh) -> Vec<usize> {
    m.tets.iter().flat_map(|t| t[..10].iter().map(|&n| n as usize)).collect()
}

/// The element's 10 nodes' coordinates.
fn coords(m: &VolMesh, t: &[u32]) -> [Vec3; 10] {
    let mut c = [Vec3::ZERO; 10];
    for (k, &n) in t[..10].iter().enumerate() {
        c[k] = m.nodes[n as usize];
    }
    c
}

/// A node-scalar element matrix (10 x 10) expanded to 3 DOF per node, upper triplets.
fn push_scalar(t: &mut Vec<(usize, usize, f64)>, nodes: &[u32], s: &[[f64; 10]; 10]) {
    for a in 0..10 {
        for b in 0..10 {
            for i in 0..3 {
                let (r, c) = (3 * nodes[a] as usize + i, 3 * nodes[b] as usize + i);
                if r <= c {
                    t.push((r, c, s[a][b]));
                }
            }
        }
    }
}

/// THE CONSISTENT T10 MASS: rho int N_a N_b dV per element (TET11: degree 4, exact on a straight T10).
fn mass(m: &VolMesh, rho: f64) -> SymCsr {
    let mut t = Vec::with_capacity(m.tets.len() * 165);
    for tet in &m.tets {
        let c = coords(m, &tet[..]);
        let mut s = [[0.0f64; 10]; 10];
        for (p, w) in fea_core::quad::TET11.points {
            let sh = fea_core::shape(Order::T10, [p[1], p[2], p[3]]);
            let j = fea_core::jacobian(&c, &sh.dn).determinant();
            for a in 0..10 {
                for b in 0..10 {
                    s[a][b] += rho * w * j / 6.0 * sh.n[a] * sh.n[b];
                }
            }
        }
        push_scalar(&mut t, &tet[..], &s);
    }
    SymCsr::from_triplets(3 * m.nodes.len(), &t, usize::MAX).unwrap()
}

/// THE GEOMETRIC STIFFNESS of the displacement field u (node-major): int grad N_a . sigma grad N_b dV (TET5, degree 3).
fn geometric(m: &VolMesh, u: &[f64]) -> SymCsr {
    let d = constitutive(&mat(), None).unwrap().value;
    let mut t = Vec::with_capacity(m.tets.len() * 165);
    for (e, tet) in m.tets.iter().enumerate() {
        let c = coords(m, &tet[..]);
        let ue: Vec<f64> = tet[..10].iter().flat_map(|&n| [u[3 * n as usize], u[3 * n as usize + 1], u[3 * n as usize + 2]]).collect();
        let mut s = [[0.0f64; 10]; 10];
        for (q, (p, w)) in fea_core::quad::TET5.points.iter().enumerate() {
            let bm = fea_core::b_matrix(Order::T10, &c, [p[1], p[2], p[3]], e, q).unwrap();
            let mut eps = [0.0; 6];
            for r in 0..6 {
                eps[r] = (0..30).map(|k| bm.b[r][k] * ue[k]).sum();
            }
            let mut sig = [0.0; 6];
            for r in 0..6 {
                sig[r] = (0..6).map(|k| d[r][k] * eps[k]).sum();
            }
            // Voigt: xx yy zz yz xz xy.
            let st = [[sig[0], sig[5], sig[4]], [sig[5], sig[1], sig[3]], [sig[4], sig[3], sig[2]]];
            let g: Vec<[f64; 3]> = (0..10).map(|k| [bm.b[0][3 * k], bm.b[1][3 * k + 1], bm.b[2][3 * k + 2]]).collect();
            let dv = w * bm.det_j / 6.0;
            for a in 0..10 {
                for b in 0..10 {
                    let mut v = 0.0;
                    for i in 0..3 {
                        for jj in 0..3 {
                            v += g[a][i] * st[i][jj] * g[b][jj];
                        }
                    }
                    s[a][b] += dv * v;
                }
            }
        }
        push_scalar(&mut t, &tet[..], &s);
    }
    SymCsr::from_triplets(3 * m.nodes.len(), &t, usize::MAX).unwrap()
}

/// K with the held DOFs' rows and columns dropped, their diagonal `diag` (fea_core's elimination); `diag` 0 for M / Kg.
fn held_out(a: &SymCsr, held: &[bool], diag: f64) -> SymCsr {
    let n = a.n();
    let mut rs = vec![0usize; n + 1];
    let (mut col, mut val) = (vec![], vec![]);
    for r in 0..n {
        let (c, v) = a.row(r);
        if held[r] {
            col.push(r);
            val.push(diag);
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
    SymCsr::from_parts(n, rs, col, val).unwrap()
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The six rigid-body vectors about the centroid (column j at r[j]).
fn rigid(xyz: &[Vec3]) -> Vec<Vec<f64>> {
    let c = xyz.iter().fold(Vec3::ZERO, |a, &p| a + p) * (1.0 / xyz.len() as f64);
    (0..6)
        .map(|j| {
            xyz.iter()
                .flat_map(|&p| {
                    let d = p - c;
                    match j {
                        0 => [1.0, 0.0, 0.0],
                        1 => [0.0, 1.0, 0.0],
                        2 => [0.0, 0.0, 1.0],
                        3 => [0.0, -d.z, d.y],
                        4 => [d.z, 0.0, -d.x],
                        _ => [-d.y, d.x, 0.0],
                    }
                })
                .collect()
        })
        .collect()
}

/// A block column with its A and B images (kept by linearity).
#[derive(Clone)]
struct Col {
    v: Vec<f64>,
    av: Vec<f64>,
    bv: Vec<f64>,
}

fn axpy(y: &mut [f64], c: f64, x: &[f64]) {
    for i in 0..y.len() {
        y[i] += c * x[i];
    }
}

/// B-orthonormal basis of `s` (MGS, two passes, A s and B s kept by linearity), a column whose B-norm falls under
/// 1e-8 of its own dropped; returns (Q, how many of Q came from the first `first` columns).
fn b_orth(s: Vec<Col>, first: usize, fresh: &dyn Fn(&mut Col), recomputed: &mut usize) -> (Vec<Col>, usize) {
    let mut q: Vec<Col> = vec![];
    let mut qx = 0;
    for (j, mut c) in s.into_iter().enumerate() {
        let n0 = dot(&c.v, &c.bv).max(0.0).sqrt();
        if n0 == 0.0 {
            continue;
        }
        for _pass in 0..2 {
            for qi in &q {
                let h = dot(&c.v, &qi.bv);
                axpy(&mut c.v, -h, &qi.v);
                axpy(&mut c.av, -h, &qi.av);
                axpy(&mut c.bv, -h, &qi.bv);
            }
        }
        let mut nn = dot(&c.v, &c.bv).max(0.0).sqrt();
        if nn > 1e-8 * n0 && nn < 0.5 * n0 {
            // Cancellation: the images kept by linearity have lost their digits; recompute them, and the norm.
            fresh(&mut c);
            *recomputed += 1;
            nn = dot(&c.v, &c.bv).max(0.0).sqrt();
        }
        if nn > 1e-8 * n0 {
            for w in [&mut c.v, &mut c.av, &mut c.bv] {
                w.iter_mut().for_each(|x| *x /= nn);
            }
            q.push(c);
            if j < first {
                qx += 1;
            }
        }
    }
    (q, qx)
}

struct Eig {
    vals: Vec<f64>,
    vecs: Vec<Vec<f64>>,
    iters: usize,
    resid: Vec<f64>,
    precond_calls: usize,
}

/// LOBPCG (Knyazev 2001; the basis B-orthonormalised each step, Hetmaniuk-Lehoucq 2006) for the `nev` smallest of
/// A x = l B x (block `m`), `t` the preconditioner, `proj` the constraint projection (held rows, rigid modes). One A
/// and one B product per block column per step; the residual of record is recomputed from scratch at the end.
#[allow(clippy::too_many_arguments)]
fn lobpcg(
    n: usize,
    a: &dyn Fn(&[f64], &mut [f64]),
    b: &dyn Fn(&[f64], &mut [f64]),
    t: &mut dyn FnMut(&[f64], &mut [f64]),
    proj: &dyn Fn(&mut [f64]),
    nev: usize,
    m: usize,
    tol: f64,
    max_it: usize,
    na: f64,
    nb: f64,
) -> Eig {
    let eta_tol = std::env::var("KINDS_ETA").map_or(0.0, |v| v.parse().unwrap());
    let ninf = |v: &[f64]| v.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let mut eta = vec![1.0; m];
    let image = |v: Vec<f64>| {
        let mut av = vec![0.0; n];
        let mut bv = vec![0.0; n];
        a(&v, &mut av);
        b(&v, &mut bv);
        Col { v, av, bv }
    };
    let mut rng = SplitMix64::new(0x5EED_1491);
    let mut x: Vec<Col> = (0..m)
        .map(|_| {
            let mut v: Vec<f64> = (0..n).map(|_| rng.next_f64() - 0.5).collect();
            proj(&mut v);
            image(v)
        })
        .collect();
    let mut p: Vec<Col> = vec![];
    let mut vals = vec![0.0; m];
    let mut resid = vec![1.0; m];
    let mut calls = 0;
    let mut iters = max_it;
    let mut recomputed = 0usize;
    for it in 0..max_it {
        let mut s: Vec<Col> = x.clone();
        if it > 0 {
            for j in 0..x.len() {
                let mut r = x[j].av.clone();
                axpy(&mut r, -vals[j], &x[j].bv);
                let mut w = vec![0.0; n];
                t(&r, &mut w);
                calls += 1;
                proj(&mut w);
                s.push(image(w));
            }
            s.extend(p.iter().cloned());
        }
        let first = x.len();
        let fresh = |c: &mut Col| {
            a(&c.v, &mut c.av);
            b(&c.v, &mut c.bv);
        };
        let (q, qx) = b_orth(s, first, &fresh, &mut recomputed);
        let k = q.len();
        let mut ga = vec![0.0; k * k];
        for i in 0..k {
            for j in i..k {
                let va = 0.5 * (dot(&q[i].v, &q[j].av) + dot(&q[j].v, &q[i].av));
                ga[i * k + j] = va;
                ga[j * k + i] = va;
            }
        }
        let (lv, vecs) = jacobi_sym(&ga, k);
        let take = m.min(k);
        let zero = || Col { v: vec![0.0; n], av: vec![0.0; n], bv: vec![0.0; n] };
        let mut nx: Vec<Col> = (0..take).map(|_| zero()).collect();
        let mut np: Vec<Col> = (0..take).map(|_| zero()).collect();
        for c in 0..take {
            for j in 0..k {
                let coef = vecs[j * k + c];
                axpy(&mut nx[c].v, coef, &q[j].v);
                axpy(&mut nx[c].av, coef, &q[j].av);
                axpy(&mut nx[c].bv, coef, &q[j].bv);
                if j >= qx {
                    axpy(&mut np[c].v, coef, &q[j].v);
                    axpy(&mut np[c].av, coef, &q[j].av);
                    axpy(&mut np[c].bv, coef, &q[j].bv);
                }
            }
        }
        x = nx;
        p = if it > 0 { np } else { vec![] };
        vals = lv[..take].to_vec();
        let mut done = 0;
        for j in 0..take {
            let mut r = x[j].av.clone();
            axpy(&mut r, -vals[j], &x[j].bv);
            let scale = dot(&x[j].av, &x[j].av).sqrt() + vals[j].abs() * dot(&x[j].bv, &x[j].bv).sqrt();
            resid[j] = dot(&r, &r).sqrt() / scale.max(f64::MIN_POSITIVE);
            eta[j] = ninf(&r) / ((na + vals[j].abs() * nb) * ninf(&x[j].v));
            if j < nev && (resid[j] <= tol || eta[j] <= eta_tol) {
                done += 1;
            }
        }
        if std::env::var("KINDS_TRACE").is_ok() && it % 10 == 0 {
            eprintln!(
                "    it {it}: k {k} lambda {:?} resid {:?} eta {:?}",
                vals[..nev].iter().map(|v| format!("{v:.9e}")).collect::<Vec<_>>(),
                resid[..nev].iter().map(|v| format!("{v:.0e}")).collect::<Vec<_>>(),
                eta[..nev].iter().map(|v| format!("{v:.0e}")).collect::<Vec<_>>()
            );
        }
        if done == nev {
            iters = it + 1;
            break;
        }
    }
    // The residual of record, from fresh products.
    for j in 0..x.len() {
        let c = image(x[j].v.clone());
        let mut r = c.av.clone();
        axpy(&mut r, -vals[j], &c.bv);
        let scale = dot(&c.av, &c.av).sqrt() + vals[j].abs() * dot(&c.bv, &c.bv).sqrt();
        resid[j] = dot(&r, &r).sqrt() / scale.max(f64::MIN_POSITIVE);
        eta[j] = ninf(&r) / ((na + vals[j].abs() * nb) * ninf(&x[j].v));
    }
    if std::env::var("KINDS_TRACE").is_ok() {
        eprintln!("    recomputed images: {recomputed}; final eta {:?}", eta[..nev].iter().map(|v| format!("{v:.0e}")).collect::<Vec<_>>());
    }
    Eig { vals, vecs: x.into_iter().map(|c| c.v).collect(), iters, resid, precond_calls: calls }
}

/// Block inverse (subspace) iteration: Y = K^-1 M X by SA-PCG (1e-10), B-orthonormalised, Rayleigh-Ritz; the comparison.
#[allow(clippy::too_many_arguments)]
fn subspace(kc: &SymCsr, mm: &SymCsr, sa: &mut Sa, held: &[bool], nev: usize, m: usize, tol: f64, max_it: usize) -> (Eig, usize) {
    let n = kc.n();
    let mut rng = SplitMix64::new(0x5EED_1491);
    let mut x: Vec<Vec<f64>> = (0..m).map(|_| (0..n).map(|i| if held[i] { 0.0 } else { rng.next_f64() - 0.5 }).collect()).collect();
    let mut pcg_its = 0;
    let mut resid = vec![1.0; m];
    let mut vals = vec![0.0; m];
    let image = |v: Vec<f64>| {
        let mut av = vec![0.0; n];
        let mut bv = vec![0.0; n];
        kc.mul(&v, &mut av).unwrap();
        mm.mul(&v, &mut bv).unwrap();
        Col { v, av, bv }
    };
    for it in 0..max_it {
        let y: Vec<Col> = x
            .iter()
            .map(|v| {
                let mut b = vec![0.0; n];
                mm.mul(v, &mut b).unwrap();
                for i in 0..n {
                    if held[i] {
                        b[i] = 0.0;
                    }
                }
                let s = solve_pcg_sa_watched(kc, &b, sa, 1e-10, 5000, usize::MAX, &mut |_| true).unwrap();
                pcg_its += s.iterations;
                image(s.x)
            })
            .collect();
        let mut rc = 0;
        let fresh = |c: &mut Col| {
            kc.mul(&c.v, &mut c.av).unwrap();
            mm.mul(&c.v, &mut c.bv).unwrap();
        };
        let (q, _) = b_orth(y, 0, &fresh, &mut rc);
        let k = q.len();
        let mut ga = vec![0.0; k * k];
        for i in 0..k {
            for j in i..k {
                let va = 0.5 * (dot(&q[i].v, &q[j].av) + dot(&q[j].v, &q[i].av));
                ga[i * k + j] = va;
                ga[j * k + i] = va;
            }
        }
        let (lv, vecs) = jacobi_sym(&ga, k);
        let take = m.min(k);
        let mut done = 0;
        let mut nx = vec![];
        for c in 0..take {
            let mut col = Col { v: vec![0.0; n], av: vec![0.0; n], bv: vec![0.0; n] };
            for j in 0..k {
                let coef = vecs[j * k + c];
                axpy(&mut col.v, coef, &q[j].v);
                axpy(&mut col.av, coef, &q[j].av);
                axpy(&mut col.bv, coef, &q[j].bv);
            }
            let mut r = col.av.clone();
            axpy(&mut r, -lv[c], &col.bv);
            let scale = dot(&col.av, &col.av).sqrt() + lv[c].abs() * dot(&col.bv, &col.bv).sqrt();
            resid[c] = dot(&r, &r).sqrt() / scale;
            if c < nev && resid[c] <= tol {
                done += 1;
            }
            nx.push(col.v);
        }
        x = nx;
        vals = lv[..take].to_vec();
        if done == nev {
            return (Eig { vals, vecs: x, iters: it + 1, resid, precond_calls: 0 }, pcg_its);
        }
    }
    (Eig { vals, vecs: x, iters: max_it, resid, precond_calls: 0 }, pcg_its)
}

fn tol() -> f64 {
    std::env::var("KINDS_TOL").map_or(1e-6, |v| v.parse().unwrap())
}

fn hz(l: f64) -> f64 {
    l.max(0.0).sqrt() / (2.0 * std::f64::consts::PI)
}

/// A mode's effective-mass fractions in the three translations and three rotations (about the centroid), each
/// (phi^T M r)^2 / (phi^T M phi r^T M r): which motion it carries, printed where above 5 %.
fn kind(phi: &[f64], mm: &SymCsr, r: &[Vec<f64>]) -> String {
    let mut mp = vec![0.0; phi.len()];
    mm.mul(phi, &mut mp).unwrap();
    let pp = dot(phi, &mp);
    let names = ["x", "y", "z", "rx", "ry", "rz"];
    let mut s = String::new();
    for (i, v) in r.iter().enumerate() {
        let mut mr = vec![0.0; v.len()];
        mm.mul(v, &mut mr).unwrap();
        let g = dot(v, &mp);
        let f = g * g / (pp * dot(v, &mr));
        if f > 0.05 {
            s.push_str(&format!("{} {:.0}% ", names[i], 100.0 * f));
        }
    }
    s
}

struct Setup {
    m: VolMesh,
    held: Vec<bool>,
}

fn nodes_where(m: &VolMesh, f: impl Fn(Vec3) -> bool) -> Vec<usize> {
    (0..m.nodes.len()).filter(|&i| f(m.nodes[i])).collect()
}

/// The modal case: K, M, the held set; LOBPCG (SA) and subspace (SA-PCG); against the closed forms given.
fn modal(label: &str, s: &Setup, nev: usize, free: bool, closed: &[(&str, f64)]) {
    let n = 3 * s.m.nodes.len();
    if std::env::var("KINDS_DRY").is_ok() {
        println!("{label}: {n} DOF (dry)");
        return;
    }
    let h0 = NOW.load(Relaxed);
    PEAK.store(h0, Relaxed);
    let t0 = Instant::now();
    let k = assemble(Order::T10, &s.m.nodes, &cells(&s.m), &constitutive(&mat(), None).unwrap(), T, usize::MAX).unwrap().k;
    let mm0 = mass(&s.m, RHO);
    let dmean = (0..n).map(|r| k.row(r).1[0]).sum::<f64>() / n as f64;
    let kc = held_out(&k, &s.held, dmean);
    let mm = held_out(&mm0, &s.held, 0.0);
    drop(mm0);
    let t_asm = t0.elapsed().as_secs_f64();
    let r = rigid(&s.m.nodes);
    // Free part: the rigid modes, M-orthonormalised, deflated; SA on K + sigma M.
    let mut rb: Vec<Vec<f64>> = vec![];
    if free {
        for v in &r {
            let mut w = v.clone();
            for q in &rb {
                let mut mq = vec![0.0; n];
                mm.mul(q, &mut mq).unwrap();
                let c = dot(&w, &mq);
                for i in 0..n {
                    w[i] -= c * q[i];
                }
            }
            let mut mw = vec![0.0; n];
            mm.mul(&w, &mut mw).unwrap();
            let nn = dot(&w, &mw).sqrt();
            w.iter_mut().for_each(|x| *x /= nn);
            rb.push(w);
        }
        // The rigid quotients: the part is free, these are its six zero modes (said, not reported as frequencies).
        let q: Vec<f64> = rb.iter().map(|v| {
            let mut kv = vec![0.0; n];
            kc.mul(v, &mut kv).unwrap();
            dot(v, &kv)
        }).collect();
        println!("{label}: unheld: six rigid-body modes, their Rayleigh quotients {:?} (1/s^2; the first elastic is ~1e8)", q.iter().map(|v| format!("{v:.1e}")).collect::<Vec<_>>());
    }
    let ks = if free {
        // sigma: 1e-3 of the first elastic estimate is unknown; take dmean / mean(M diag) x 1e-6.
        let mdiag = (0..n).map(|i| mm.row(i).1[0]).sum::<f64>() / n as f64;
        let sigma = 1e-6 * dmean / mdiag;
        let mut rs = vec![0usize; n + 1];
        let (mut col, mut val) = (vec![], vec![]);
        for i in 0..n {
            let (kc_c, kc_v) = kc.row(i);
            let (m_c, m_v) = mm.row(i);
            let mut a = 0;
            for (&c, &v) in kc_c.iter().zip(kc_v) {
                while a < m_c.len() && m_c[a] < c {
                    a += 1;
                }
                let add = if a < m_c.len() && m_c[a] == c { m_v[a] } else { 0.0 };
                col.push(c);
                val.push(v + sigma * add);
            }
            rs[i + 1] = col.len();
        }
        Some(SymCsr::from_parts(n, rs, col, val).unwrap())
    } else {
        None
    };
    let pre_k = ks.as_ref().unwrap_or(&kc);
    let c = s.m.nodes.iter().fold(Vec3::ZERO, |a, &p| a + p) * (1.0 / s.m.nodes.len() as f64);
    let null = |rr: usize, col: usize| -> f64 {
        if s.held[rr] {
            return 0.0;
        }
        let p = s.m.nodes[rr / 3] - c;
        [[1.0, 0.0, 0.0, 0.0, p.z, -p.y], [0.0, 1.0, 0.0, -p.z, 0.0, p.x], [0.0, 0.0, 1.0, p.y, -p.x, 0.0]][rr % 3][col]
    };
    let t1 = Instant::now();
    let mut sa = Sa::build_watched(pre_k, &null, &s.held, usize::MAX, &mut || true).unwrap();
    let t_sa = t1.elapsed().as_secs_f64();
    let held = s.held.clone();
    let proj = |v: &mut [f64]| {
        for i in 0..v.len() {
            if held[i] {
                v[i] = 0.0;
            }
        }
        for q in &rb {
            let mut mq = vec![0.0; v.len()];
            mm.mul(q, &mut mq).unwrap();
            let c = dot(v, &mq);
            for i in 0..v.len() {
                v[i] -= c * q[i];
            }
        }
    };
    let a = |x: &[f64], y: &mut [f64]| kc.mul(x, y).unwrap();
    let b = |x: &[f64], y: &mut [f64]| mm.mul(x, y).unwrap();
    let mut tp = |rr: &[f64], z: &mut [f64]| sa.apply(pre_k, rr, z);
    let t2 = Instant::now();
    let eg = lobpcg(n, &a, &b, &mut tp, &proj, nev, nev + 4, tol(), 300, norm_inf(&kc, &mut vec![0.0; n]), norm_inf(&mm, &mut vec![0.0; n]));
    let t_lob = t2.elapsed().as_secs_f64();
    let peak = PEAK.load(Relaxed) - h0;
    println!(
        "{label}: {n} DOF; assembly (K, M) {t_asm:.2} s; SA {t_sa:.2} s; LOBPCG {} iterations ({} V-cycles), {t_lob:.2} s; peak heap {:.0} MB; residuals {:?}",
        eg.iters,
        eg.precond_calls,
        peak as f64 / 1e6,
        eg.resid[..nev].iter().map(|v| format!("{v:.0e}")).collect::<Vec<_>>()
    );
    for j in 0..nev {
        println!("  mode {}: {:.4} Hz  [{}]", j + 1, hz(eg.vals[j]), kind(&eg.vecs[j], &mm, &r));
    }
    for (name, f) in closed {
        let best = eg.vals[..nev].iter().map(|&l| hz(l)).min_by(|x, y| ((x - f).abs()).total_cmp(&(y - f).abs())).unwrap();
        println!("  CLOSED {label} | {name} | {f:.4} Hz | FE {best:.4} Hz | {:+.3} %", 100.0 * (best - f) / f);
    }
    if std::env::var("KINDS_SUBSPACE").is_ok() && !free {
        let t3 = Instant::now();
        let mut sa2 = Sa::build_watched(&kc, &null, &s.held, usize::MAX, &mut || true).unwrap();
        let (es, pcg) = subspace(&kc, &mm, &mut sa2, &s.held, nev, nev + 4, tol(), 300);
        println!(
            "  SUBSPACE {label}: {} outer iterations, {pcg} PCG iterations, {:.2} s; mode 1 {:.4} Hz (LOBPCG {:.4})",
            es.iters,
            t3.elapsed().as_secs_f64(),
            hz(es.vals[0]),
            hz(eg.vals[0])
        );
    }
}

/// A static solve of Kc u = f (SA-PCG to 1e-12).
fn static_u(kc: &SymCsr, f: &[f64], s: &Setup) -> Vec<f64> {
    let c = s.m.nodes.iter().fold(Vec3::ZERO, |a, &p| a + p) * (1.0 / s.m.nodes.len() as f64);
    let null = |rr: usize, col: usize| -> f64 {
        if s.held[rr] {
            return 0.0;
        }
        let p = s.m.nodes[rr / 3] - c;
        [[1.0, 0.0, 0.0, 0.0, p.z, -p.y], [0.0, 1.0, 0.0, -p.z, 0.0, p.x], [0.0, 0.0, 1.0, p.y, -p.x, 0.0]][rr % 3][col]
    };
    let mut sa = Sa::build_watched(kc, &null, &s.held, usize::MAX, &mut || true).unwrap();
    solve_pcg_sa_watched(kc, f, &mut sa, 1e-12, 20000, usize::MAX, &mut |_| true).unwrap().x
}

/// A uniform traction `t` on the boundary triangles whose 6 nodes all satisfy `on`.
fn traction(m: &VolMesh, on: impl Fn(Vec3) -> bool, t: Vec3) -> Vec<f64> {
    let mut f = vec![0.0; 3 * m.nodes.len()];
    for b in &m.boundary {
        let ns = &b.nodes[..6];
        if ns.iter().all(|&i| on(m.nodes[i as usize])) {
            let cs: Vec<Vec3> = ns.iter().map(|&i| m.nodes[i as usize]).collect();
            let fe = face_traction(&cs, t).unwrap();
            for (k, &i) in ns.iter().enumerate() {
                for d in 0..3 {
                    f[3 * i as usize + d] += fe[3 * k + d];
                }
            }
        }
    }
    f
}

/// The buckling case: the static field of the reference load, Kg, the pencil (Kg, K).
fn buckling(label: &str, s: &Setup, f: &[f64], p_ref: f64, closed: &[(&str, f64)]) {
    let n = 3 * s.m.nodes.len();
    let h0 = NOW.load(Relaxed);
    PEAK.store(h0, Relaxed);
    let t0 = Instant::now();
    let k = assemble(Order::T10, &s.m.nodes, &cells(&s.m), &constitutive(&mat(), None).unwrap(), T, usize::MAX).unwrap().k;
    let dmean = (0..n).map(|r| k.row(r).1[0]).sum::<f64>() / n as f64;
    let kc = held_out(&k, &s.held, dmean);
    drop(k);
    let mut fz = f.to_vec();
    for i in 0..n {
        if s.held[i] {
            fz[i] = 0.0;
        }
    }
    let u = static_u(&kc, &fz, s);
    let kg = held_out(&geometric(&s.m, &u), &s.held, 0.0);
    let t_setup = t0.elapsed().as_secs_f64();
    let c = s.m.nodes.iter().fold(Vec3::ZERO, |a, &p| a + p) * (1.0 / s.m.nodes.len() as f64);
    let null = |rr: usize, col: usize| -> f64 {
        if s.held[rr] {
            return 0.0;
        }
        let p = s.m.nodes[rr / 3] - c;
        [[1.0, 0.0, 0.0, 0.0, p.z, -p.y], [0.0, 1.0, 0.0, -p.z, 0.0, p.x], [0.0, 0.0, 1.0, p.y, -p.x, 0.0]][rr % 3][col]
    };
    let mut sa = Sa::build_watched(&kc, &null, &s.held, usize::MAX, &mut || true).unwrap();
    let held = s.held.clone();
    let proj = |v: &mut [f64]| {
        for i in 0..v.len() {
            if held[i] {
                v[i] = 0.0;
            }
        }
    };
    let bk = |x: &[f64], y: &mut [f64]| kc.mul(x, y).unwrap();
    let t1 = Instant::now();
    // Smallest nu of Kg x = nu K x: lambda = -1 / nu (the load factor); then the largest (the reversed load).
    let akg = |x: &[f64], y: &mut [f64]| kg.mul(x, y).unwrap();
    let mut tp = |rr: &[f64], z: &mut [f64]| sa.apply(&kc, rr, z);
    let (nkg, nk) = (norm_inf(&kg, &mut vec![0.0; n]), norm_inf(&kc, &mut vec![0.0; n]));
    let eg = lobpcg(n, &akg, &bk, &mut tp, &proj, 2, 6, tol(), 400, nkg, nk);
    let neg = |x: &[f64], y: &mut [f64]| {
        kg.mul(x, y).unwrap();
        y.iter_mut().for_each(|v| *v = -*v);
    };
    let mut tp2 = |rr: &[f64], z: &mut [f64]| sa.apply(&kc, rr, z);
    let er = lobpcg(n, &neg, &bk, &mut tp2, &proj, 1, 4, tol(), 3 * eg.iters, nkg, nk);
    let t_eig = t1.elapsed().as_secs_f64();
    let peak = PEAK.load(Relaxed) - h0;
    let lam: Vec<f64> = eg.vals[..2].iter().map(|&nu| -1.0 / nu).collect();
    let rev = 1.0 / er.vals[0];
    println!(
        "{label}: {n} DOF; setup (K, static, Kg) {t_setup:.2} s; eigen {} + {} iterations, {t_eig:.2} s; peak {:.0} MB; factors {:.4} {:.4} (a pair?) ; reversed load {:.4} ({}); residuals {:.0e} {:.0e}",
        eg.iters,
        er.iters,
        peak as f64 / 1e6,
        lam[0],
        lam[1],
        -rev,
        if er.resid[0] <= tol() { "settled" } else { "NOT settled at 3x the forward iterations" },
        eg.resid[0],
        eg.resid[1]
    );
    for (name, pcr) in closed {
        println!("  CLOSED {label} | {name} | P_cr {pcr:.1} N | FE {:.1} N | {:+.3} %", lam[0] * p_ref, 100.0 * (lam[0] * p_ref - pcr) / pcr);
    }
}

fn beam(l: f64, b: f64, h: f64) -> VolMesh {
    extrude_sized(&rect(b, b), l, h, None)
}

#[test]
#[ignore]
fn sr1491_kinds() {
    // A measuring tool, not a check: without what it reads it says so and stops, so that a run of every ignored test shows true reds only.
    if let Some(v) = ["KINDS_CASE"].into_iter().find(|v| std::env::var(v).is_err()) {
        test_fetch::skipped(&format!("sr1491_kinds: nothing measured, {v} is not set"));
        return;
    }
    let case = std::env::var("KINDS_CASE").unwrap();
    let hs: Vec<f64> = std::env::var("KINDS_H").unwrap_or("5".into()).split(',').map(|v| v.parse().unwrap()).collect();
    let (b, l): (f64, f64) = (10.0, 400.0);
    let ei = E * b.powi(4) / 12.0;
    let ra = RHO * b * b;
    let fb = |bl: f64, len: f64| bl * bl / (2.0 * std::f64::consts::PI * len * len) * (ei / ra).sqrt();
    match case.as_str() {
        "beams" => {
            for h in hs {
                // The cantilever (z = 0 clamped) and the simply supported beam (both ends' transverse held, axial free,
                // one end's centre node axial held): Euler-Bernoulli, L / b = 40.
                let m = beam(l, b, h);
                let held: Vec<bool> = (0..3 * m.nodes.len()).map(|r| m.nodes[r / 3].z == 0.0).collect();
                modal(
                    &format!("cantilever h {h}"),
                    &Setup { m: m.clone(), held },
                    6,
                    false,
                    &[("cantilever 1 (pair)", fb(1.875104069, l)), ("cantilever 2 (pair)", fb(4.694091133, l)), ("cantilever 3 (pair)", fb(7.854757438, l))],
                );
                if std::env::var("KINDS_ONLY_CANT").is_ok() {
                    continue;
                }
                let ends = nodes_where(&m, |p| p.z == 0.0 || p.z == l);
                let centre = (0..m.nodes.len()).filter(|&i| m.nodes[i].z == 0.0).min_by(|&i, &j| {
                    let d = |k: usize| (m.nodes[k].x - b / 2.0).hypot(m.nodes[k].y - b / 2.0);
                    d(i).total_cmp(&d(j))
                }).unwrap();
                let mut held = vec![false; 3 * m.nodes.len()];
                for &i in &ends {
                    held[3 * i] = true;
                    held[3 * i + 1] = true;
                }
                held[3 * centre + 2] = true;
                let pi = std::f64::consts::PI;
                modal(
                    &format!("simply supported h {h}"),
                    &Setup { m, held },
                    6,
                    false,
                    &[("simply supported 1 (pair)", fb(pi, l)), ("simply supported 2 (pair)", fb(2.0 * pi, l)), ("simply supported 3 (pair)", fb(3.0 * pi, l))],
                );
            }
        }
        "freefree" => {
            for h in hs {
                // The free-free bar 10 x 10 x 100: six rigid modes, then bending pairs, torsion, the first AXIAL mode.
                let lb = 100.0;
                let m = beam(lb, b, h);
                let held = vec![false; 3 * m.nodes.len()];
                let fa = 1.0 / (2.0 * lb) * (E / RHO).sqrt();
                let ffb = 4.730040745 * 4.730040745 / (2.0 * std::f64::consts::PI * lb * lb) * (ei / ra).sqrt();
                modal(&format!("free-free bar h {h}"), &Setup { m, held }, 8, true, &[("free-free bending 1 (pair)", ffb), ("free-free axial 1", fa)]);
            }
        }
        "plate" => {
            for h in hs {
                // A square cantilever plate 100 x 100 x 4 (one edge clamped): Leissa (1969) lambda^2 = 3.4917 (nu 0.3).
                let (a, t) = (100.0, 4.0);
                let m = extrude_sized(&rect(a, a), t, h, None);
                let held: Vec<bool> = (0..3 * m.nodes.len()).map(|r| m.nodes[r / 3].x == 0.0).collect();
                let dd = E * t.powi(3) / (12.0 * (1.0 - NU * NU));
                let f1 = 3.4917 / (2.0 * std::f64::consts::PI * a * a) * (dd / (RHO * t)).sqrt();
                modal(&format!("cantilever plate h {h}"), &Setup { m, held }, 4, false, &[("plate 1 (Leissa)", f1)]);
            }
        }
        "columns" => {
            for h in hs {
                // Euler columns 10 x 10 x 200 under 1 kN: fixed-free (the base clamped) and pinned-pinned (both ends'
                // transverse held, the base centre node axial held), the load a uniform compression on the top.
                let lc = 200.0;
                let m = beam(lc, b, h);
                let f = traction(&m, |p| p.z == lc, Vec3::new(0.0, 0.0, -1000.0 / (b * b)));
                let held: Vec<bool> = (0..3 * m.nodes.len()).map(|r| m.nodes[r / 3].z == 0.0).collect();
                let pi2 = std::f64::consts::PI.powi(2);
                buckling(&format!("fixed-free column h {h}"), &Setup { m: m.clone(), held }, &f, 1000.0, &[("Euler fixed-free pi^2 EI / 4 L^2", pi2 * ei / (4.0 * lc * lc))]);
                let ends = nodes_where(&m, |p| p.z == 0.0 || p.z == lc);
                let centre = (0..m.nodes.len()).filter(|&i| m.nodes[i].z == 0.0).min_by(|&i, &j| {
                    let d = |k: usize| (m.nodes[k].x - b / 2.0).hypot(m.nodes[k].y - b / 2.0);
                    d(i).total_cmp(&d(j))
                }).unwrap();
                let mut held = vec![false; 3 * m.nodes.len()];
                for &i in &ends {
                    held[3 * i] = true;
                    held[3 * i + 1] = true;
                }
                held[3 * centre + 2] = true;
                buckling(&format!("pinned-pinned column h {h}"), &Setup { m, held }, &f, 1000.0, &[("Euler pinned-pinned pi^2 EI / L^2", pi2 * ei / (lc * lc))]);
            }
        }
        "strip" => {
            for h in hs {
                // A plate strip 200 x 50 x 2 in uniaxial compression, its four edges simply supported (out-of-plane held
                // on the edge faces), x = 0 held in x, one node held in y: sigma_cr = 4 pi^2 D / (b^2 t).
                let (aa, bb, t) = (200.0, 50.0, 2.0);
                let m = extrude_sized(&rect(aa, bb), t, h, None);
                let f = traction(&m, |p| p.x == aa, Vec3::new(-100.0 / (bb * t), 0.0, 0.0));
                let mut held = vec![false; 3 * m.nodes.len()];
                for i in 0..m.nodes.len() {
                    let p = m.nodes[i];
                    let mid = std::env::var("KINDS_STRIP_MID").is_ok();
                    if (p.x == 0.0 || p.x == aa || p.y == 0.0 || p.y == bb) && (!mid || (p.z - t / 2.0).abs() < 1e-9) {
                        held[3 * i + 2] = true;
                    }
                    if p.x == 0.0 {
                        held[3 * i] = true;
                    }
                }
                let corner = (0..m.nodes.len()).find(|&i| m.nodes[i].x == 0.0 && m.nodes[i].y == 0.0).unwrap();
                held[3 * corner + 1] = true;
                let dd = E * t.powi(3) / (12.0 * (1.0 - NU * NU));
                let scr = 4.0 * std::f64::consts::PI.powi(2) * dd / (bb * bb * t);
                buckling(&format!("plate strip h {h}"), &Setup { m, held }, &f, 100.0, &[("strip 4 pi^2 D b t / b^2 (as a force)", scr * bb * t)]);
            }
        }
        "cost" => {
            // The cost at 17k / 55k / 300k DOF for 6 modes: the thick lug (x = 60 clamped).
            let qs: Vec<(f64, u32)> = std::env::var("KINDS_COST_H").unwrap().split(',').map(|v| {
                let mut it = v.split(':');
                (it.next().unwrap().parse().unwrap(), it.next().unwrap().parse().unwrap())
            }).collect();
            for (h, q) in qs {
                let p = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![bench::circle(10.0, 10.0, 5.0, -2.0 * std::f64::consts::PI, 4)] };
                let m = extrude_sized(&p, 10.0, h, Some(q));
                let held: Vec<bool> = (0..3 * m.nodes.len()).map(|r| m.nodes[r / 3].x == 60.0).collect();
                modal(&format!("lug h {h} q {q}"), &Setup { m, held }, 6, false, &[]);
            }
        }
        _ => panic!("KINDS_CASE"),
    }
}
