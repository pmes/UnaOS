// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGLINALGSPARSE (SR1324): the sparse symmetric roads of `geom_core::linalg` against closed-form references.
//! Every tolerance below was MEASURED (the printed lines, `cargo test -p geom_core --test sparse -- --nocapture`, logged
//! in docs/dev/evidence/wave36-seat/vuglinalg/) and then pinned a little above the measurement; the published bound
//! each test also asserts is named in its comment.

use geom_core::linalg::{
    BLOCK, EnvelopeFactor, Pcg, Precond, Solution, SolveRefusal, SplitMix64, SymCsr, jacobi_sym, profile, rcm, solve_pcg,
};

const ANY: usize = usize::MAX;
const PI: f64 = std::f64::consts::PI;

fn norm(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn rel_err(x: &[f64], want: &[f64]) -> f64 {
    let d: Vec<f64> = x.iter().zip(want).map(|(a, b)| a - b).collect();
    norm(&d) / norm(want)
}

fn pcg(precond: Precond) -> Pcg {
    Pcg { precond, rel_tol: 1e-12, max_iter: 10_000 }
}

/// The 5-point Laplacian (4 on the diagonal, -1 to each neighbour, homogeneous Dirichlet) on a k x k interior grid,
/// node (i, j) -> i + k j, as UPPER triplets.
fn grid2(k: usize) -> Vec<(usize, usize, f64)> {
    let mut t = Vec::new();
    for j in 0..k {
        for i in 0..k {
            let v = i + k * j;
            t.push((v, v, 4.0));
            if i + 1 < k {
                t.push((v, v + 1, -1.0));
            }
            if j + 1 < k {
                t.push((v, v + k, -1.0));
            }
        }
    }
    t
}

/// The 7-point Laplacian (6 on the diagonal) on a k x k x k interior grid, node (i, j, l) -> i + k (j + k l).
fn grid3(k: usize) -> Vec<(usize, usize, f64)> {
    let mut t = Vec::new();
    for l in 0..k {
        for j in 0..k {
            for i in 0..k {
                let v = i + k * (j + k * l);
                t.push((v, v, 6.0));
                if i + 1 < k {
                    t.push((v, v + 1, -1.0));
                }
                if j + 1 < k {
                    t.push((v, v + k, -1.0));
                }
                if l + 1 < k {
                    t.push((v, v + k * k, -1.0));
                }
            }
        }
    }
    t
}

/// Solve on all three roads; print and return (road, solution).
fn three_roads(a: &SymCsr, b: &[f64], label: &str) -> Vec<(&'static str, Solution)> {
    let f = EnvelopeFactor::factor(a, ANY).expect("envelope factor");
    let env = f.solve(a, b, ANY).expect("envelope solve");
    let j3 = solve_pcg(a, b, &pcg(Precond::Jacobi3), ANY).expect("pcg jacobi3");
    let ic = solve_pcg(a, b, &pcg(Precond::Ic0), ANY).expect("pcg ic0");
    println!("{label}: n {} nnz {} envelope profile {}", a.n(), a.nnz(), f.profile());
    vec![("envelope", env), ("pcg-jacobi3", j3), ("pcg-ic0", ic)]
}

/// The residual is itself evaluated in floating point; its floor is n·ε (the inner-product error bound γ_n, Higham,
/// "Accuracy and Stability of Numerical Algorithms" 2nd ed. §3.1), so the forward-error bound is κ · max(r, n·ε).
fn bound(kappa: f64, residual: f64, n: usize) -> f64 {
    kappa * residual.max(n as f64 * f64::EPSILON)
}

/// Assembly by triplets: 1D two-node bar elements k_e = [[1, -1], [-1, 1]] on nodes (e, e + 1), e = 0..5, sum to the
/// closed-form tridiagonal (diagonal 1, 2, 2, 2, 2, 1; off-diagonal -1) exactly (1 + 1 is exact in binary); node 6 has
/// no element, so its diagonal is an explicit 0.0; each refusal names its entry; `mul` equals a dense product the test
/// computes itself (exact here: small integers).
#[test]
fn triplets_sum_duplicates_and_refuse_by_name() {
    let mut t = Vec::new();
    for e in 0..5 {
        t.push((e, e, 1.0));
        t.push((e, e + 1, -1.0));
        t.push((e + 1, e + 1, 1.0));
    }
    let a = SymCsr::from_triplets(7, &t, ANY).unwrap();
    assert_eq!(a.n(), 7);
    assert_eq!(a.nnz(), 7 + 5);
    let want_diag: [f64; 7] = [1.0, 2.0, 2.0, 2.0, 2.0, 1.0, 0.0];
    for i in 0..7 {
        let (c, v) = a.row(i);
        assert_eq!(c[0], i, "diagonal first in row {i}");
        assert_eq!(v[0].to_bits(), want_diag[i].to_bits(), "diag {i}");
        if i < 5 {
            assert_eq!((c.len(), c[1], v[1]), (2, i + 1, -1.0), "row {i}");
        } else {
            assert_eq!(c.len(), 1, "row {i}");
        }
    }
    assert_eq!(a.row(7), (&[][..], &[][..]));
    // mul against the dense product.
    let mut dense = [[0.0f64; 7]; 7];
    for &(r, c, v) in &t {
        dense[r][c] += v;
        if r != c {
            dense[c][r] += v;
        }
    }
    let x = [0.5, -1.0, 2.0, 3.0, -0.25, 1.5, 7.0];
    let mut y = [0.0; 7];
    a.mul(&x, &mut y).unwrap();
    for i in 0..7 {
        let want: f64 = (0..7).map(|k| dense[i][k] * x[k]).sum();
        assert_eq!(y[i], want, "y[{i}]");
    }
    assert_eq!(a.mul(&x[..6], &mut y), Err(SolveRefusal::Dimension { what: "x", expected: 7, got: 6 }));
    // Refusals by entry index.
    let bad = [(0, 0, 1.0), (0, 7, 1.0)];
    assert_eq!(SymCsr::from_triplets(7, &bad, ANY), Err(SolveRefusal::OutOfRange { entry: 1, row: 0, col: 7, n: 7 }));
    let bad = [(0, 0, 1.0), (1, 1, 1.0), (2, 1, 1.0)];
    assert_eq!(SymCsr::from_triplets(7, &bad, ANY), Err(SolveRefusal::Lower { entry: 2, row: 2, col: 1 }));
    let bad = [(0, 0, f64::NAN)];
    assert_eq!(SymCsr::from_triplets(7, &bad, ANY), Err(SolveRefusal::NonFinite { what: "triplet", index: 0 }));
}

/// Full symmetric element triplets (MEASURE condition (b), for fea_core): the same bar elements given whole equal the
/// upper-triangle assembly; a pair that differs past the caller's relative tolerance refuses `Asymmetric` by its row and
/// column, an entry on one side only is compared with 0, and a bad tolerance refuses by name.
#[test]
fn full_triplets_keep_the_upper_and_refuse_asymmetry() {
    let (mut up, mut full) = (Vec::new(), Vec::new());
    for e in 0..5 {
        up.extend([(e, e, 1.0), (e, e + 1, -1.0), (e + 1, e + 1, 1.0)]);
        full.extend([(e, e, 1.0), (e, e + 1, -1.0), (e + 1, e, -1.0), (e + 1, e + 1, 1.0)]);
    }
    let a = SymCsr::from_triplets(6, &up, ANY).unwrap();
    assert_eq!(SymCsr::from_full_triplets(6, &full, 0.0, ANY).unwrap(), a);
    let skew = [(0, 0, 2.0), (0, 1, -1.0), (1, 0, -1.1), (1, 1, 2.0)];
    assert_eq!(
        SymCsr::from_full_triplets(2, &skew, 1e-12, ANY),
        Err(SolveRefusal::Asymmetric { row: 0, col: 1, upper: -1.0, lower: -1.1 })
    );
    assert!(SymCsr::from_full_triplets(2, &skew, 0.1, ANY).is_ok(), "|0.1| <= 0.1 * 1.1");
    let one_sided = [(0, 0, 1.0), (2, 4, 0.5), (4, 4, 1.0)];
    assert_eq!(
        SymCsr::from_full_triplets(5, &one_sided, 1e-9, ANY),
        Err(SolveRefusal::Asymmetric { row: 2, col: 4, upper: 0.5, lower: 0.0 })
    );
    let lower_only = [(3, 1, 0.5)];
    assert_eq!(
        SymCsr::from_full_triplets(5, &lower_only, 1e-9, ANY),
        Err(SolveRefusal::Asymmetric { row: 1, col: 3, upper: 0.0, lower: 0.5 })
    );
    assert_eq!(SymCsr::from_full_triplets(2, &skew, f64::NAN, ANY), Err(SolveRefusal::Parameter { name: "rel_tol" }));
    assert_eq!(
        SymCsr::from_full_triplets(2, &[(0, 2, 1.0)], 0.0, ANY),
        Err(SolveRefusal::OutOfRange { entry: 0, row: 0, col: 2, n: 2 })
    );
}

/// 2D Poisson with a manufactured solution: x* = sin(πx) sin(πy) eˣ at the nodes of the k = 30 grid (h = 1/31), b
/// computed by the TEST from the stencil (not by `mul`), so b = A x* exactly up to b's own rounding. Reference: the
/// 5-point spectrum λ_pq = 4 − 2cos(pπh) − 2cos(qπh) (LeVeque, "Finite Difference Methods for ODEs and PDEs" §3.4), so
/// κ₂ = cot²(πh/2); the forward error obeys ‖x − x*‖/‖x*‖ <= κ₂ ‖b − A x‖/‖b‖ (Golub & Van Loan, "Matrix Computations"
/// 4th ed. §2.6.2). Each road meets its residual and the bound; the measured errors are pinned in ERR2.
#[test]
fn poisson_2d_manufactured_both_roads() {
    const K: usize = 30;
    let h = 1.0 / (K as f64 + 1.0);
    let u = |i: isize, j: isize| -> f64 {
        if i < 0 || j < 0 || i >= K as isize || j >= K as isize {
            return 0.0;
        }
        let (x, y) = ((i + 1) as f64 * h, (j + 1) as f64 * h);
        (PI * x).sin() * (PI * y).sin() * x.exp()
    };
    let mut xs = vec![0.0; K * K];
    let mut b = vec![0.0; K * K];
    for j in 0..K as isize {
        for i in 0..K as isize {
            let v = i as usize + K * j as usize;
            xs[v] = u(i, j);
            b[v] = 4.0 * u(i, j) - u(i - 1, j) - u(i + 1, j) - u(i, j - 1) - u(i, j + 1);
        }
    }
    let a = SymCsr::from_triplets(K * K, &grid2(K), ANY).unwrap();
    let kappa = 1.0 / (PI * h / 2.0).tan().powi(2);
    for (road, s) in three_roads(&a, &b, "poisson2d k=30") {
        let err = rel_err(&s.x, &xs);
        println!(
            "poisson2d {road}: iterations {} residual {:.3e} forward error {:.3e} bound {:.3e} (kappa {kappa:.1})",
            s.iterations,
            s.residual,
            err,
            bound(kappa, s.residual, a.n())
        );
        assert!(s.residual <= 1e-12, "{road} residual {}", s.residual);
        assert!(err <= bound(kappa, s.residual, a.n()), "{road} error {err} past the Golub-Van Loan bound");
        assert!(err <= ERR2, "{road} error {err} past the pinned {ERR2}");
    }
}

/// 3D Poisson, the same construction on the 7-point k = 12 grid (n = 1728): x* = sin(πx) sin(πy) sin(πz) eˣ;
/// κ₂ = (6 − 6cos(πh)) / (6 − 6cos(kπh)) inverted (the 7-point spectrum 6 − 2Σcos, LeVeque §3.4 in three dimensions).
#[test]
fn poisson_3d_manufactured_both_roads() {
    const K: usize = 12;
    let h = 1.0 / (K as f64 + 1.0);
    let k = K as isize;
    let u = |i: isize, j: isize, l: isize| -> f64 {
        if i < 0 || j < 0 || l < 0 || i >= k || j >= k || l >= k {
            return 0.0;
        }
        let (x, y, z) = ((i + 1) as f64 * h, (j + 1) as f64 * h, (l + 1) as f64 * h);
        (PI * x).sin() * (PI * y).sin() * (PI * z).sin() * x.exp()
    };
    let n = K * K * K;
    let (mut xs, mut b) = (vec![0.0; n], vec![0.0; n]);
    for l in 0..k {
        for j in 0..k {
            for i in 0..k {
                let v = (i + k * (j + k * l)) as usize;
                xs[v] = u(i, j, l);
                b[v] = 6.0 * u(i, j, l)
                    - u(i - 1, j, l)
                    - u(i + 1, j, l)
                    - u(i, j - 1, l)
                    - u(i, j + 1, l)
                    - u(i, j, l - 1)
                    - u(i, j, l + 1);
            }
        }
    }
    let a = SymCsr::from_triplets(n, &grid3(K), ANY).unwrap();
    let kappa = (6.0 - 6.0 * (K as f64 * PI * h).cos()) / (6.0 - 6.0 * (PI * h).cos());
    for (road, s) in three_roads(&a, &b, "poisson3d k=12") {
        let err = rel_err(&s.x, &xs);
        println!(
            "poisson3d {road}: iterations {} residual {:.3e} forward error {:.3e} bound {:.3e} (kappa {kappa:.1})",
            s.iterations,
            s.residual,
            err,
            bound(kappa, s.residual, a.n())
        );
        assert!(s.residual <= 1e-12, "{road} residual {}", s.residual);
        assert!(err <= bound(kappa, s.residual, a.n()), "{road} error {err} past the Golub-Van Loan bound");
        assert!(err <= ERR3, "{road} error {err} past the pinned {ERR3}");
    }
}

/// Three DOF per node (the elasticity block shape): K = L₃ ⊗ D on the k = 8 grid (n = 1536), D a fixed SPD 3x3,
/// numbered node-major (DOF 3v + i). The Kronecker spectrum is the products λ(L₃)·λ(D) (Horn & Johnson, "Topics in
/// Matrix Analysis" Thm 4.2.12), so κ(K) = κ(L₃)·κ(D) with D's eigenvalues by `jacobi_sym`. x* from SplitMix64, b by the
/// test's own stencil loop. PCG (both preconditioners) and the envelope agree to AGREE (pinned; the plan's target is
/// 1e-10) and each meets its residual and the forward-error bound.
#[test]
fn pcg_and_envelope_agree_on_three_dof_nodes() {
    const K: usize = 8;
    let d = [4.0, 1.0, 0.5, 1.0, 3.0, 0.25, 0.5, 0.25, 2.0];
    let nodes = K * K * K;
    let n = 3 * nodes;
    let lap = grid3(K);
    let mut t = Vec::new();
    for &(p, q, lv) in &lap {
        for i in 0..3 {
            for j in 0..3 {
                let (r, c) = (3 * p + i, 3 * q + j);
                if r <= c {
                    t.push((r, c, lv * d[i * 3 + j]));
                }
            }
        }
    }
    let a = SymCsr::from_triplets(n, &t, ANY).unwrap();
    let mut rng = SplitMix64::new(0x5EED_1324);
    let xs: Vec<f64> = (0..n).map(|_| rng.next_f64() * 2.0 - 1.0).collect();
    let mut b = vec![0.0; n];
    for &(p, q, lv) in &lap {
        for i in 0..3 {
            for j in 0..3 {
                b[3 * p + i] += lv * d[i * 3 + j] * xs[3 * q + j];
                if p != q {
                    b[3 * q + j] += lv * d[i * 3 + j] * xs[3 * p + i];
                }
            }
        }
    }
    let h = 1.0 / (K as f64 + 1.0);
    let kl = (6.0 - 6.0 * (K as f64 * PI * h).cos()) / (6.0 - 6.0 * (PI * h).cos());
    let (ev, _) = jacobi_sym(&d, 3);
    let kappa = kl * ev[2] / ev[0];
    let roads = three_roads(&a, &b, "kron3 k=8");
    let env = roads[0].1.x.clone();
    for (road, s) in &roads {
        let err = rel_err(&s.x, &xs);
        let agree = rel_err(&s.x, &env);
        println!(
            "kron3 {road}: iterations {} residual {:.3e} forward error {:.3e} bound {:.3e} vs envelope {:.3e} (kappa {kappa:.1})",
            s.iterations,
            s.residual,
            err,
            bound(kappa, s.residual, n),
            agree
        );
        assert!(s.residual <= 1e-12, "{road} residual {}", s.residual);
        assert!(err <= bound(kappa, s.residual, n), "{road} error {err}");
        assert!(agree <= AGREE, "{road} differs from the envelope by {agree}, past the pinned {AGREE}");
    }
}

/// Refusals by name on matrices whose (in)definiteness is closed form. A = [[I₃, 2I₃], [2I₃, I₃]] has eigenvalues 3 and
/// −1 (eigenvectors (e, e) and (e, −e)). Envelope: the second pivot of each coupled pair is 1 − 2²/1 = −3. IC(0) in
/// natural order: u₀₀ = 1, u₀₃ = 2, so a₃₃ becomes 1 − 4 = −3 at pivot 3. PCG Jacobi3: the diagonal blocks are I, so
/// M = I, and b = (1, 1, 1, −1, −1, −1) is the −1 eigenvector: p₀ = b, p₀ᵀAp₀ = −‖b‖² = −6 at iteration 0.
#[test]
fn indefinite_refuses_by_name() {
    let mut t = Vec::new();
    for i in 0..6 {
        t.push((i, i, 1.0));
    }
    for i in 0..3 {
        t.push((i, i + 3, 2.0));
    }
    let a = SymCsr::from_triplets(6, &t, ANY).unwrap();
    let env = EnvelopeFactor::factor(&a, ANY);
    println!("indefinite: envelope {env:?}");
    assert_eq!(env, Err(SolveRefusal::NotPositiveDefinite { pivot: ENV_PIVOT, value: -3.0 }));
    let b = [1.0, 1.0, 1.0, -1.0, -1.0, -1.0];
    assert_eq!(solve_pcg(&a, &b, &pcg(Precond::Ic0), ANY), Err(SolveRefusal::IcBreakdown { pivot: 3, value: -3.0 }));
    assert_eq!(
        solve_pcg(&a, &b, &pcg(Precond::Jacobi3), ANY),
        Err(SolveRefusal::Indefinite { iteration: 0, curvature: -6.0 })
    );
    // A negative diagonal block refuses block-Jacobi by its pivot (d = −1 at row 1).
    let neg = SymCsr::from_triplets(3, &[(0, 0, 1.0), (1, 1, -1.0), (2, 2, 1.0)], ANY).unwrap();
    assert_eq!(
        solve_pcg(&neg, &[1.0, 1.0, 1.0], &pcg(Precond::Jacobi3), ANY),
        Err(SolveRefusal::NotPositiveDefinite { pivot: 1, value: -1.0 })
    );
    // Shifted 2D Poisson A − I: every diagonal is 3 > 0, but λ_min = 8 sin²(πh/2) − 1 < 0 (k = 30, h = 1/31).
    let shifted: Vec<_> = grid2(30).into_iter().map(|(r, c, v)| if r == c { (r, c, v - 1.0) } else { (r, c, v) }).collect();
    let s = SymCsr::from_triplets(900, &shifted, ANY).unwrap();
    let r = EnvelopeFactor::factor(&s, ANY);
    match r {
        Err(SolveRefusal::NotPositiveDefinite { pivot, value }) => {
            println!("shifted poisson2d: envelope refuses NotPositiveDefinite pivot {pivot} value {value:.3e}");
            assert!(pivot < 900 && !(value > 0.0));
        }
        other => panic!("shifted Poisson not refused by name: {other:?}"),
    }
}

/// RCM against the natural order on the 7-point k = 10 grid (n = 1000). The natural (lexicographic) envelope is closed
/// form: row (i, j, l) starts at i − k² when l > 0, else i − k when j > 0, else i − 1 when i > 0, so the profile is
/// k⁴(k − 1) + k²(k − 1) + (k − 1) = 90,909. RCM must be strictly smaller (pinned exactly: it is deterministic);
/// a SplitMix64-shuffled numbering and RCM from that shuffle are printed beside them.
#[test]
fn rcm_profile_beats_natural_on_a_3d_grid() {
    const K: usize = 10;
    let n = K * K * K;
    let a = SymCsr::from_triplets(n, &grid3(K), ANY).unwrap();
    let natural = profile(&a, None, ANY).unwrap();
    let closed = K.pow(4) * (K - 1) + K * K * (K - 1) + (K - 1);
    let p = rcm(&a, ANY).unwrap();
    let mut seen = vec![false; n];
    for &v in &p {
        assert!(!seen[v], "rcm repeats {v}");
        seen[v] = true;
    }
    let ordered = profile(&a, Some(&p), ANY).unwrap();
    let f = EnvelopeFactor::factor(&a, ANY).unwrap();
    // A shuffled numbering of the same grid.
    let mut rng = SplitMix64::new(0x0BAD_5EED);
    let mut lab: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        lab.swap(i, rng.below(i + 1));
    }
    let shuffled_t: Vec<_> = grid3(K)
        .into_iter()
        .map(|(r, c, v)| {
            let (x, y) = (lab[r], lab[c]);
            if x <= y { (x, y, v) } else { (y, x, v) }
        })
        .collect();
    let s = SymCsr::from_triplets(n, &shuffled_t, ANY).unwrap();
    let shuffled = profile(&s, None, ANY).unwrap();
    let shuffled_rcm = profile(&s, Some(&rcm(&s, ANY).unwrap()), ANY).unwrap();
    println!(
        "profile k=10 grid: natural {natural} (closed form {closed}) rcm {ordered} shuffled {shuffled} rcm-of-shuffled {shuffled_rcm}"
    );
    assert_eq!(natural, closed);
    assert_eq!(f.profile(), ordered, "the factor's envelope is the RCM profile");
    assert!(ordered < natural, "rcm {ordered} not below natural {natural}");
    assert!(shuffled_rcm < shuffled, "rcm of the shuffle {shuffled_rcm} not below the shuffle {shuffled}");
    assert_eq!(ordered, RCM_PROFILE, "pinned RCM profile");
    // Refusals of a bad permutation.
    assert_eq!(profile(&a, Some(&p[..5]), ANY), Err(SolveRefusal::Dimension { what: "perm", expected: n, got: 5 }));
    let mut dup = p.clone();
    dup[7] = dup[3];
    assert_eq!(profile(&a, Some(&dup), ANY), Err(SolveRefusal::NotPermutation { position: 7, value: dup[3] }));
}

/// Determinism: every road, solved twice from a fresh assembly of the same triplets, returns the same bits.
#[test]
fn same_bits_every_run() {
    let b: Vec<f64> = (0..1728).map(|i| ((i * 37 % 101) as f64 - 50.0) / 7.0).collect();
    let run = || {
        let a = SymCsr::from_triplets(1728, &grid3(12), ANY).unwrap();
        let e = EnvelopeFactor::factor(&a, ANY).unwrap().solve(&a, &b, ANY).unwrap();
        let j = solve_pcg(&a, &b, &pcg(Precond::Jacobi3), ANY).unwrap();
        let i = solve_pcg(&a, &b, &pcg(Precond::Ic0), ANY).unwrap();
        (a, e, j, i)
    };
    let (a1, e1, j1, i1) = run();
    let (a2, e2, j2, i2) = run();
    assert_eq!(a1, a2);
    for (s1, s2, road) in [(&e1, &e2, "envelope"), (&j1, &j2, "jacobi3"), (&i1, &i2, "ic0")] {
        assert_eq!(s1.iterations, s2.iterations, "{road}");
        assert_eq!(s1.residual.to_bits(), s2.residual.to_bits(), "{road}");
        for k in 0..s1.x.len() {
            assert_eq!(s1.x[k].to_bits(), s2.x[k].to_bits(), "{road} x[{k}]");
        }
    }
}

/// Parameters and dimensions refuse by name; n = 0 and b = 0 are answered exactly (x = 0, residual 0); a cap of one
/// iteration refuses NotConverged with the true residual.
#[test]
fn bad_parameters_and_dimensions_refuse() {
    let a = SymCsr::from_triplets(900, &grid2(30), ANY).unwrap();
    let b = vec![1.0; 900];
    for tol in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let p = Pcg { precond: Precond::Ic0, rel_tol: tol, max_iter: 10 };
        assert_eq!(solve_pcg(&a, &b, &p, ANY), Err(SolveRefusal::Parameter { name: "rel_tol" }), "tol {tol}");
    }
    assert_eq!(
        solve_pcg(&a, &b[..899], &pcg(Precond::Ic0), ANY),
        Err(SolveRefusal::Dimension { what: "rhs", expected: 900, got: 899 })
    );
    let mut bn = b.clone();
    bn[17] = f64::NAN;
    assert_eq!(solve_pcg(&a, &bn, &pcg(Precond::Ic0), ANY), Err(SolveRefusal::NonFinite { what: "rhs", index: 17 }));
    let f = EnvelopeFactor::factor(&a, ANY).unwrap();
    assert_eq!(f.solve(&a, &bn, ANY), Err(SolveRefusal::NonFinite { what: "rhs", index: 17 }));
    let four = SymCsr::from_triplets(4, &[(0, 0, 1.0), (1, 1, 1.0), (2, 2, 1.0), (3, 3, 1.0)], ANY).unwrap();
    assert_eq!(solve_pcg(&four, &[1.0; 4], &pcg(Precond::Jacobi3), ANY), Err(SolveRefusal::BlockSize { n: 4 }));
    assert_eq!(f.solve(&four, &[1.0; 4], ANY), Err(SolveRefusal::Dimension { what: "matrix", expected: 900, got: 4 }));
    let zero = vec![0.0; 900];
    for s in [
        f.solve(&a, &zero, ANY).unwrap(),
        solve_pcg(&a, &zero, &pcg(Precond::Jacobi3), ANY).unwrap(),
        solve_pcg(&a, &zero, &pcg(Precond::Ic0), ANY).unwrap(),
    ] {
        assert!(s.x.iter().all(|&v| v == 0.0) && s.residual == 0.0 && s.iterations == 0);
    }
    let empty = SymCsr::from_triplets(0, &[], ANY).unwrap();
    assert_eq!(EnvelopeFactor::factor(&empty, ANY).unwrap().solve(&empty, &[], ANY).unwrap().x, Vec::<f64>::new());
    assert_eq!(solve_pcg(&empty, &[], &pcg(Precond::Jacobi3), ANY).unwrap().x, Vec::<f64>::new());
    let capped = Pcg { precond: Precond::Jacobi3, rel_tol: 1e-12, max_iter: 1 };
    match solve_pcg(&a, &b, &capped, ANY) {
        Err(SolveRefusal::NotConverged { iterations: 1, residual }) => {
            println!("capped at 1 iteration: NotConverged residual {residual:.3e}");
            assert!(residual > 1e-12 && residual.is_finite(), "one CG step's true residual may exceed |b|");
        }
        other => panic!("cap not refused by name: {other:?}"),
    }
}

// Measured, then pinned (the printed lines in docs/dev/evidence/wave36-seat/vuglinalg/sparse-measure.txt).
/// 2D forward error: measured max 2.470e-14 (pcg-ic0; envelope 1.416e-15, pcg-jacobi3 2.576e-15).
const ERR2: f64 = 5e-14;
/// 3D forward error: measured max 4.547e-14 (pcg-ic0; envelope 1.420e-15, pcg-jacobi3 1.717e-14).
const ERR3: f64 = 1e-13;
/// PCG against the envelope on L3 (x) D: measured max 1.077e-12 (pcg-jacobi3; pcg-ic0 5.169e-13).
const AGREE: f64 = 2e-12;
/// The envelope's refused pivot on [[I, 2I], [2I, I]] in RCM order: measured row 2 (value -3 exactly).
const ENV_PIVOT: usize = 2;
/// The RCM envelope of the k = 10 7-point grid: measured 57,462 (natural 90,909; shuffled 370,595; RCM of the shuffle 57,462).
const RCM_PROFILE: usize = 57_462;

/// LINALG-BLOCK (SR1844): eight right sides at once give what each gives alone, to rounding.
#[test]
fn a_block_of_right_sides_gives_each_ones_answer() {
    let k = 9;
    let a = SymCsr::from_triplets(k * k * k, &grid3(k), ANY).unwrap();
    let n = a.n();
    let f = EnvelopeFactor::factor(&a, ANY).unwrap();
    let mut rng = SplitMix64::new(7);
    let sides: Vec<Vec<f64>> = (0..BLOCK).map(|c| (0..n).map(|_| if c == BLOCK - 1 { 0.0 } else { rng.next_f64() - 0.5 }).collect()).collect();
    let mut b: Vec<[f64; BLOCK]> = (0..n).map(|i| std::array::from_fn(|c| sides[c][i])).collect();
    f.solve_block(&mut b).unwrap();
    let worst = (0..BLOCK - 1).map(|c| rel_err(&b.iter().map(|r| r[c]).collect::<Vec<_>>(), &f.solve(&a, &sides[c], ANY).unwrap().x)).fold(0.0, f64::max);
    println!("a block of {BLOCK} on {n} unknowns: {worst:.1e} from each alone");
    assert!(worst < 1e-14 && b.iter().all(|r| r[BLOCK - 1] == 0.0));
    assert!(matches!(f.solve_block(&mut b[1..]), Err(SolveRefusal::Dimension { expected, got, .. }) if (expected, got) == (n, n - 1)));
}
