// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-KINDS SR1491: LOBPCG (`linalg::lobpcg`) on sparse pencils built here: the 5-point Laplacian of a 12 x 12 grid
//! (Dirichlet) against a diagonal B that varies across the grid, and against B = I, whose spectrum is known in closed
//! form (λ = 4 − 2 cos(iπ/13) − 2 cos(jπ/13)) with its repeated pairs (i, j) / (j, i). The preconditioner is A's
//! diagonal inverted. Checked: the lowest pairs against a dense reference (geom_core `jacobi_sym` on B^-1/2 A B^-1/2),
//! B-orthonormal vectors, the stop's backward error, a pair returned as a pair, a held set projected out, the same bits
//! on two runs, a stop that holds nothing, an unsettled block refused, the counted heap inside the stated bound, the
//! floor, and the parameter refusals.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use geom_core::linalg::lobpcg::{LOBPCG_ETA, LOBPCG_MAX_ITER, Pencil, lobpcg_bytes, lobpcg_dense_bytes, lobpcg_watched};
use geom_core::linalg::{SolveRefusal, SymCsr, jacobi_sym, norm_inf};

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

const G: usize = 12;
const N: usize = G * G;

fn laplacian() -> SymCsr {
    let mut t = Vec::new();
    for i in 0..G {
        for j in 0..G {
            let r = i * G + j;
            t.push((r, r, 4.0));
            if j + 1 < G {
                t.push((r, r + 1, -1.0));
            }
            if i + 1 < G {
                t.push((r, r + G, -1.0));
            }
        }
    }
    SymCsr::from_triplets(N, &t, usize::MAX).unwrap()
}

/// B: 1 + (i + 2 j) / 40 on the diagonal.
fn bdiag() -> Vec<f64> {
    (0..N).map(|r| 1.0 + ((r / G) as f64 + 2.0 * (r % G) as f64) / 40.0).collect()
}

struct Run {
    vals: Vec<f64>,
    vecs: Vec<f64>,
    eta: Vec<f64>,
    floor: bool,
    iterations: usize,
}

fn run(bd: &[f64], held: &[bool], nev: usize, block: usize, tol: f64, max_iter: usize, stop_at: Option<usize>) -> Result<Run, SolveRefusal> {
    let a = laplacian();
    let av = |x: &[f64], y: &mut [f64]| {
        a.mul(x, y).unwrap();
        for i in 0..N {
            if held[i] {
                y[i] = 0.0;
            }
        }
    };
    let bv = |x: &[f64], y: &mut [f64]| {
        for i in 0..N {
            y[i] = if held[i] { 0.0 } else { bd[i] * x[i] };
        }
    };
    let a_inf = norm_inf(&a, &mut vec![0.0; N]);
    let b_inf = bd.iter().cloned().fold(0.0, f64::max);
    let p = Pencil { n: N, a: &av, b: &bv, a_inf, b_inf };
    let mut t = |r: &[f64], z: &mut [f64]| {
        for i in 0..N {
            z[i] = r[i] / 4.0;
        }
    };
    let proj = |v: &mut [f64]| {
        for i in 0..N {
            if held[i] {
                v[i] = 0.0;
            }
        }
    };
    let mut watch = |it: usize, _w: f64| stop_at.is_none_or(|s| it < s);
    let e = lobpcg_watched(&p, &mut t, &proj, nev, block, tol, max_iter, usize::MAX, &mut watch)?;
    Ok(Run { vals: e.values, vecs: e.vectors, eta: e.eta, floor: e.floor, iterations: e.iterations })
}

/// The dense reference: the free rows of B^-1/2 A B^-1/2, its eigenvalues ascending.
fn reference(bd: &[f64], held: &[bool]) -> Vec<f64> {
    let a = laplacian();
    let free: Vec<usize> = (0..N).filter(|&i| !held[i]).collect();
    let m = free.len();
    let mut d = vec![0.0; m * m];
    let mut x = vec![0.0; N];
    let mut y = vec![0.0; N];
    for (cj, &j) in free.iter().enumerate() {
        x.iter_mut().for_each(|v| *v = 0.0);
        x[j] = 1.0;
        a.mul(&x, &mut y).unwrap();
        for (ci, &i) in free.iter().enumerate() {
            d[ci * m + cj] = y[i] / (bd[i].sqrt() * bd[j].sqrt());
        }
    }
    jacobi_sym(&d, m).0
}

#[test]
fn the_lowest_pairs_against_a_dense_reference() {
    let bd = bdiag();
    let held = vec![false; N];
    let r = run(&bd, &held, 4, 8, LOBPCG_ETA, LOBPCG_MAX_ITER, None).unwrap();
    let want = reference(&bd, &held);
    for j in 0..4 {
        assert!((r.vals[j] - want[j]).abs() <= 1e-10 * want[j], "pair {j}: {} against {}", r.vals[j], want[j]);
        assert!(r.eta[j] <= 10.0 * LOBPCG_ETA, "pair {j}: eta {}", r.eta[j]);
    }
    // B-orthonormal.
    for i in 0..4 {
        for j in 0..4 {
            let g: f64 = (0..N).map(|k| r.vecs[i * N + k] * bd[k] * r.vecs[j * N + k]).sum();
            let want = if i == j { 1.0 } else { 0.0 };
            assert!((g - want).abs() <= 1e-10, "V^T B V [{i}][{j}] = {g}");
        }
    }
    assert!(!r.floor);
}

#[test]
fn a_square_grids_repeated_pair_comes_out_as_a_pair() {
    let bd = vec![1.0; N];
    let r = run(&bd, &[false; N], 3, 8, LOBPCG_ETA, LOBPCG_MAX_ITER, None).unwrap();
    let c = |i: f64| (i * std::f64::consts::PI / 13.0).cos();
    let l11 = 4.0 - 4.0 * c(1.0);
    let l12 = 4.0 - 2.0 * c(1.0) - 2.0 * c(2.0);
    assert!((r.vals[0] - l11).abs() <= 1e-12 * l11, "{} against {l11}", r.vals[0]);
    assert!((r.vals[1] - l12).abs() <= 1e-12 * l12 && (r.vals[2] - l12).abs() <= 1e-12 * l12, "{:?} against {l12} twice", r.vals);
}

#[test]
fn a_held_set_is_projected_out() {
    let bd = bdiag();
    let held: Vec<bool> = (0..N).map(|r| r % G == 0 || r % 7 == 3).collect();
    let r = run(&bd, &held, 4, 8, LOBPCG_ETA, LOBPCG_MAX_ITER, None).unwrap();
    let want = reference(&bd, &held);
    for j in 0..4 {
        assert!((r.vals[j] - want[j]).abs() <= 1e-10 * want[j], "pair {j}: {} against {}", r.vals[j], want[j]);
        for i in 0..N {
            if held[i] {
                assert_eq!(r.vecs[j * N + i], 0.0, "a held row moved");
            }
        }
    }
}

#[test]
fn the_same_bits_on_two_runs() {
    let bd = bdiag();
    let held = vec![false; N];
    let a = run(&bd, &held, 4, 8, LOBPCG_ETA, LOBPCG_MAX_ITER, None).unwrap();
    let b = run(&bd, &held, 4, 8, LOBPCG_ETA, LOBPCG_MAX_ITER, None).unwrap();
    assert_eq!(a.vals.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), b.vals.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
    assert_eq!(a.vecs.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), b.vecs.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
    assert_eq!(a.iterations, b.iterations);
}

#[test]
fn a_stop_holds_nothing_and_the_heap_is_inside_the_stated_bound() {
    let bd = bdiag();
    let held = vec![false; N];
    let (nev, block) = (4, 8);
    // Warm the reference allocations outside the count.
    let _ = laplacian();
    ON.with(|o| o.set(true));
    let base = CUR.load(Relaxed);
    let e = run(&bd, &held, nev, block, LOBPCG_ETA, LOBPCG_MAX_ITER, Some(3));
    ON.with(|o| o.set(false));
    assert_eq!(e.err(), Some(SolveRefusal::Stopped { at: "eigen" }));
    assert_eq!(CUR.load(Relaxed), base, "a stopped solve held something");
    // The counted heap: the run's own pencil (A, n values of the norm scratch) is outside lobpcg_bytes; count the solve
    // alone by building those first.
    let a = laplacian();
    let av = |x: &[f64], y: &mut [f64]| a.mul(x, y).unwrap();
    let bv = |x: &[f64], y: &mut [f64]| {
        for i in 0..N {
            y[i] = bd[i] * x[i];
        }
    };
    let p = Pencil { n: N, a: &av, b: &bv, a_inf: 8.0, b_inf: 2.0 };
    let mut t = |r: &[f64], z: &mut [f64]| {
        for i in 0..N {
            z[i] = r[i] / 4.0;
        }
    };
    let proj = |_: &mut [f64]| {};
    ON.with(|o| o.set(true));
    let base = CUR.load(Relaxed);
    PEAK.store(base, Relaxed);
    let e = lobpcg_watched(&p, &mut t, &proj, nev, block, LOBPCG_ETA, LOBPCG_MAX_ITER, usize::MAX, &mut |_, _| true).unwrap();
    let peak = PEAK.load(Relaxed) - base;
    ON.with(|o| o.set(false));
    let stated = lobpcg_bytes(N, nev, block);
    assert_eq!(e.bytes, stated);
    assert!(peak <= stated && peak + lobpcg_dense_bytes(block) >= stated, "counted {peak} against stated {stated} (small work {})", lobpcg_dense_bytes(block));
    // One byte short refuses before anything is allocated.
    let r = lobpcg_watched(&p, &mut t, &proj, nev, block, LOBPCG_ETA, LOBPCG_MAX_ITER, stated - 1, &mut |_, _| true);
    assert_eq!(r.err(), Some(SolveRefusal::TooLarge { n: N, bytes: stated, budget: stated - 1 }));
}

/// GO-RED: a block that cannot settle in its steps refuses; no pair of it is returned.
#[test]
fn an_unsettled_block_refuses() {
    let bd = bdiag();
    match run(&bd, &[false; N], 4, 8, LOBPCG_ETA, 2, None) {
        Err(SolveRefusal::NotConverged { iterations: 2, residual }) => assert!(residual > LOBPCG_ETA),
        other => panic!("{:?}", other.map(|r| r.vals)),
    }
}

/// A stop past the arithmetic (1e-30) ends at the floor and says so, with the right values.
#[test]
fn the_floor_is_said() {
    let bd = bdiag();
    let held = vec![false; N];
    let r = run(&bd, &held, 4, 8, 1e-30, LOBPCG_MAX_ITER, None).unwrap();
    assert!(r.floor, "the floor");
    let want = reference(&bd, &held);
    for j in 0..4 {
        assert!((r.vals[j] - want[j]).abs() <= 1e-10 * want[j]);
    }
}

#[test]
fn malformed_calls_refuse_by_name() {
    let bd = bdiag();
    let held = vec![false; N];
    assert_eq!(run(&bd, &held, 0, 8, LOBPCG_ETA, 10, None).err(), Some(SolveRefusal::Parameter { name: "nev" }));
    assert_eq!(run(&bd, &held, 9, 8, LOBPCG_ETA, 10, None).err(), Some(SolveRefusal::Parameter { name: "nev" }));
    assert_eq!(run(&bd, &held, 4, N + 1, LOBPCG_ETA, 10, None).err(), Some(SolveRefusal::Parameter { name: "block" }));
    assert_eq!(run(&bd, &held, 4, 8, 0.0, 10, None).err(), Some(SolveRefusal::Parameter { name: "eta_tol" }));
    // A subspace of 3 free rows cannot hold 4 modes.
    let few: Vec<bool> = (0..N).map(|r| r >= 3).collect();
    assert_eq!(run(&bd, &few, 4, 8, LOBPCG_ETA, 10, None).err(), Some(SolveRefusal::Dimension { what: "modes", expected: 4, got: 3 }));
}
