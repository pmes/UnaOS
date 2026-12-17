// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-SCALE SR1470: smoothed aggregation (`linalg::sa`), on a real elasticity system built here: linear tetrahedra
//! (six per cube of a grid), E 1, nu 0.3, the x = 0 face held (row and column dropped, the diagonal the mean diagonal,
//! fea_core's elimination), a unit pull down on the far face. PCG with SA reaches the stop and agrees with IC(0);
//! the setup's own byte figures are the heap a counting allocator sees, to the byte, and a budget one byte short refuses;
//! two builds and solves give the same bits; a malformed call refuses by name.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use geom_core::linalg::sa::Sa;
use geom_core::linalg::{FLOOR_K, Pcg, Precond, SolveRefusal, SymCsr, floor_bound, norm_inf, rcm, solve_pcg, solve_pcg_sa_watched};

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
}
// SAFETY: forwards to the system allocator unchanged; the counters are relaxed atomics read only by this test.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() && ON.with(|o| o.get()) {
            let c = CUR.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(c, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        if ON.with(|o| o.get()) {
            CUR.fetch_sub(l.size(), Relaxed);
        }
    }
}
#[global_allocator]
static A: Counting = Counting;

/// The grid's system: (K with the held rows eliminated, f, node coordinates, held rows).
fn elasticity(nx: usize, ny: usize, nz: usize) -> (SymCsr, Vec<f64>, Vec<[f64; 3]>, Vec<bool>) {
    let id = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
    let nn = nx * ny * nz;
    let xyz: Vec<[f64; 3]> = (0..nn).map(|p| [(p % nx) as f64, ((p / nx) % ny) as f64, (p / (nx * ny)) as f64]).collect();
    let (e, nu) = (1.0, 0.3);
    let lam = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
    let mu = e / (2.0 * (1.0 + nu));
    let mut d = [[0.0f64; 6]; 6];
    for a in 0..3 {
        for b in 0..3 {
            d[a][b] = lam;
        }
        d[a][a] += 2.0 * mu;
        d[a + 3][a + 3] = mu;
    }
    let mut t: Vec<(usize, usize, f64)> = vec![];
    // The six Kuhn tetrahedra of each cube (corners c0..c7 by bits x, y, z).
    const KUHN: [[usize; 4]; 6] = [[0, 1, 3, 7], [0, 1, 5, 7], [0, 2, 3, 7], [0, 2, 6, 7], [0, 4, 5, 7], [0, 4, 6, 7]];
    for k in 0..nz - 1 {
        for j in 0..ny - 1 {
            for i in 0..nx - 1 {
                let c = |b: usize| id(i + (b & 1), j + ((b >> 1) & 1), k + ((b >> 2) & 1));
                for tet in KUHN {
                    let v: Vec<usize> = tet.iter().map(|&b| c(b)).collect();
                    let p0 = xyz[v[0]];
                    let mut j3 = [[0.0f64; 3]; 3];
                    for r in 0..3 {
                        for q in 0..3 {
                            j3[r][q] = xyz[v[r + 1]][q] - p0[q];
                        }
                    }
                    let det = j3[0][0] * (j3[1][1] * j3[2][2] - j3[1][2] * j3[2][1]) - j3[0][1] * (j3[1][0] * j3[2][2] - j3[1][2] * j3[2][0])
                        + j3[0][2] * (j3[1][0] * j3[2][1] - j3[1][1] * j3[2][0]);
                    let vol = det.abs() / 6.0;
                    // Gradients of the barycentric functions: rows of J^-1 (as columns), the first minus their sum.
                    let mut inv = [[0.0f64; 3]; 3];
                    for r in 0..3 {
                        for q in 0..3 {
                            let (r1, r2, q1, q2) = ((r + 1) % 3, (r + 2) % 3, (q + 1) % 3, (q + 2) % 3);
                            inv[q][r] = (j3[r1][q1] * j3[r2][q2] - j3[r1][q2] * j3[r2][q1]) / det;
                        }
                    }
                    let mut g = [[0.0f64; 3]; 4];
                    for a in 0..3 {
                        for q in 0..3 {
                            g[a + 1][q] = inv[q][a];
                            g[0][q] -= inv[q][a];
                        }
                    }
                    let mut bm = [[0.0f64; 12]; 6];
                    for a in 0..4 {
                        let (gx, gy, gz) = (g[a][0], g[a][1], g[a][2]);
                        bm[0][3 * a] = gx;
                        bm[1][3 * a + 1] = gy;
                        bm[2][3 * a + 2] = gz;
                        bm[3][3 * a] = gy;
                        bm[3][3 * a + 1] = gx;
                        bm[4][3 * a + 1] = gz;
                        bm[4][3 * a + 2] = gy;
                        bm[5][3 * a] = gz;
                        bm[5][3 * a + 2] = gx;
                    }
                    for r in 0..12 {
                        for q in 0..12 {
                            let mut s = 0.0;
                            for x in 0..6 {
                                for y in 0..6 {
                                    s += bm[x][r] * d[x][y] * bm[y][q];
                                }
                            }
                            let (gr, gq) = (3 * v[r / 3] + r % 3, 3 * v[q / 3] + q % 3);
                            if gr <= gq {
                                t.push((gr, gq, vol * s));
                            }
                        }
                    }
                }
            }
        }
    }
    let n = 3 * nn;
    let full = SymCsr::from_triplets(n, &t, usize::MAX).unwrap();
    let held: Vec<bool> = (0..n).map(|r| xyz[r / 3][0] == 0.0).collect();
    let dmean = (0..n).map(|r| full.row(r).1[0]).sum::<f64>() / n as f64;
    let mut rs = vec![0usize; n + 1];
    let (mut col, mut val) = (vec![], vec![]);
    for r in 0..n {
        let (c, v) = full.row(r);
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
    let k = SymCsr::from_parts(n, rs, col, val).unwrap();
    let f: Vec<f64> = (0..n).map(|r| if xyz[r / 3][0] == (nx - 1) as f64 && r % 3 == 1 { -1.0 } else { 0.0 }).collect();
    (k, f, xyz, held)
}

fn null_of(xyz: &[[f64; 3]], held: &[bool]) -> impl Fn(usize, usize) -> f64 {
    let c = xyz.iter().fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]).map(|s| s / xyz.len() as f64);
    let (xyz, held) = (xyz.to_vec(), held.to_vec());
    move |r: usize, col: usize| {
        if held[r] {
            return 0.0;
        }
        let p = xyz[r / 3];
        let (x, y, z) = (p[0] - c[0], p[1] - c[1], p[2] - c[2]);
        let rows = [[1.0, 0.0, 0.0, 0.0, z, -y], [0.0, 1.0, 0.0, -z, 0.0, x], [0.0, 0.0, 1.0, y, -x, 0.0]];
        rows[r % 3][col]
    }
}

#[test]
fn sa_solves_elasticity_and_agrees_with_ic0() {
    let (k, f, xyz, held) = elasticity(14, 10, 10);
    let null = null_of(&xyz, &held);
    let mut sa = Sa::build_watched(&k, &null, &held, usize::MAX, &mut || true).unwrap();
    assert!(sa.levels.len() >= 2, "{:?}", sa.levels);
    let s = solve_pcg_sa_watched(&k, &f, &mut sa, 1e-9, 2000, usize::MAX, &mut |_| true).unwrap();
    assert!(s.residual <= 1e-9);
    // IC(0) on RCM: the reference.
    let perm = rcm(&k, usize::MAX).unwrap();
    let mut inv = vec![0usize; perm.len()];
    perm.iter().enumerate().for_each(|(new, &old)| inv[old] = new);
    let mut t = vec![];
    for r in 0..k.n() {
        let (c, v) = k.row(r);
        for (&j, &w) in c.iter().zip(v) {
            let (a, b) = (inv[r].min(inv[j]), inv[r].max(inv[j]));
            t.push((a, b, w));
        }
    }
    let kp = SymCsr::from_triplets(k.n(), &t, usize::MAX).unwrap();
    let fp: Vec<f64> = perm.iter().map(|&o| f[o]).collect();
    let ic = solve_pcg(&kp, &fp, &Pcg { precond: Precond::Ic0, rel_tol: 1e-9, max_iter: 20_000 }, usize::MAX).unwrap();
    let mut x0 = vec![0.0; k.n()];
    perm.iter().enumerate().for_each(|(new, &old)| x0[old] = ic.x[new]);
    let umax = x0.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let dmax = s.x.iter().zip(&x0).fold(0.0f64, |m, (a, b)| m.max((a - b).abs()));
    println!("{} DOF: SA {} iterations, levels {:?}; IC(0) {} iterations; max |x_sa - x_ic| / max |x| {:.1e}", k.n(), s.iterations, sa.levels, ic.iterations, dmax / umax);
    assert!(dmax / umax < 1e-7);
    assert!(s.iterations * 2 < ic.iterations, "SA {} against IC(0) {}", s.iterations, ic.iterations);
}

#[test]
fn sa_bytes_are_the_heap_and_the_same_bits_twice() {
    let (k, f, xyz, held) = elasticity(12, 9, 9);
    let null = null_of(&xyz, &held);
    let run = |budget: usize| -> Result<(Sa, usize, usize), SolveRefusal> {
        ON.with(|o| o.set(true));
        let before = CUR.load(Relaxed);
        PEAK.store(before, Relaxed);
        let r = Sa::build_watched(&k, &null, &held, budget, &mut || true);
        let (peak, kept) = (PEAK.load(Relaxed) - before, CUR.load(Relaxed) - before);
        ON.with(|o| o.set(false));
        r.map(|s| (s, peak, kept))
    };
    let (mut sa, peak, kept) = run(usize::MAX).unwrap();
    assert_eq!((sa.peak, sa.bytes), (peak, kept), "the setup's figures are the heap it took, to the byte");
    // The boundary: at the peak it builds, one byte short it refuses naming the figure.
    let (again, _, _) = run(sa.peak).unwrap();
    assert_eq!(again.peak, sa.peak);
    match run(sa.peak - 1) {
        Err(SolveRefusal::TooLarge { bytes, budget, .. }) => assert_eq!((bytes, budget), (sa.peak, sa.peak - 1)),
        other => panic!("{:?}", other.map(|x| x.1)),
    }
    let mut sa2 = again;
    let a = solve_pcg_sa_watched(&k, &f, &mut sa, 1e-9, 2000, usize::MAX, &mut |_| true).unwrap();
    let b = solve_pcg_sa_watched(&k, &f, &mut sa2, 1e-9, 2000, usize::MAX, &mut |_| true).unwrap();
    assert_eq!(a.x.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), b.x.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), "the same bits");
    assert_eq!(a.iterations, b.iterations);
    println!("{} DOF: setup peak {} B, kept {} B ({:.0} B per DOF), {} iterations", k.n(), sa.peak, sa.bytes, sa.bytes as f64 / k.n() as f64, a.iterations);
}

#[test]
fn sa_refusals_are_named() {
    let (k, f, xyz, held) = elasticity(5, 4, 4);
    let null = null_of(&xyz, &held);
    assert_eq!(solve_pcg(&k, &f, &Pcg { precond: Precond::Sa, rel_tol: 1e-9, max_iter: 10 }, usize::MAX).unwrap_err(), SolveRefusal::Parameter { name: "precond" });
    assert_eq!(Sa::build_watched(&k, &null, &held[1..], usize::MAX, &mut || true).err(), Some(SolveRefusal::Dimension { what: "held", expected: k.n(), got: k.n() - 1 }));
    assert_eq!(Sa::build_watched(&k, &null, &held, usize::MAX, &mut || false).err(), Some(SolveRefusal::Stopped { at: "sa" }));
    assert!(matches!(Sa::build_watched(&k, &null, &held, 10, &mut || true), Err(SolveRefusal::TooLarge { .. })));
}

/// FEA-SCALE SR1470 (ruling (a), F1 / F4): a stop no f64 reaches ends AT THE ROUNDING FLOOR, its backward error the TRUE
/// residual's (recomputed here from K, x, f: the same bits), within `floor_bound`; a stall far above the floor (three
/// iterations) is still NotConverged. Go-reds (SR1470's evidence): FLOOR_K made 1e15 accepts the three-iteration solve;
/// the floor test fed the recurrence residual reports a backward error that is not the true one.
#[test]
fn floor_stop_is_the_true_residual_and_a_stall_above_it_is_not() {
    let (k, f, xyz, held) = elasticity(12, 9, 9);
    let null = null_of(&xyz, &held);
    let mut sa = Sa::build_watched(&k, &null, &held, usize::MAX, &mut || true).unwrap();
    let s = solve_pcg_sa_watched(&k, &f, &mut sa, 1e-18, 2000, usize::MAX, &mut |_| true).unwrap();
    let eta = s.floor.expect("a stop below f64's reach stands at the rounding floor");
    let mut ax = vec![0.0; k.n()];
    k.mul(&s.x, &mut ax).unwrap();
    let r: Vec<f64> = f.iter().zip(&ax).map(|(b, a)| b - a).collect();
    let inf = |v: &[f64]| v.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let mut tmp = vec![0.0; k.n()];
    let kinf = norm_inf(&k, &mut tmp);
    println!("{} DOF: stopped at the floor after {} iterations, true residual {:.2e}, backward error {:.2e} ({:.2} eps; bound {} eps)", k.n(), s.iterations, s.residual, eta, eta / f64::EPSILON, FLOOR_K);
    assert_eq!(eta, inf(&r) / (kinf * inf(&s.x) + inf(&f)), "the backward error is the TRUE residual's");
    assert!(inf(&r) <= floor_bound(kinf, inf(&s.x), inf(&f)));
    assert!(s.residual > 1e-18, "it did not meet the stop");
    let mut sa2 = Sa::build_watched(&k, &null, &held, usize::MAX, &mut || true).unwrap();
    match solve_pcg_sa_watched(&k, &f, &mut sa2, 1e-9, 3, usize::MAX, &mut |_| true) {
        Err(SolveRefusal::NotConverged { iterations, residual }) => {
            println!("capped at 3: NotConverged, residual {residual:.2e}");
            assert_eq!(iterations, 3);
        }
        other => panic!("a stall above the floor is not an answer: {:?}", other.map(|x| (x.iterations, x.floor))),
    }
}
