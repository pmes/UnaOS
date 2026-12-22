// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGLINALGSPARSE (SR1324): the byte budget is checked BEFORE the allocation that would pass it. This binary installs
//! a counting global allocator (the shape of unaos/libs/fs/unafs/tests/map_bench.rs; the `unsafe impl GlobalAlloc` is
//! the TEST crate's, the library stays `forbid(unsafe_code)`) and holds ONE test, because the counter is
//! global; it counts the test's own thread only (SR1600, tests/lobpcg.rs's `ON` flag).
//!
//! For every allocating road: with an unlimited budget the measured peak heap of the call is <= the bytes the road
//! reports for itself (the bound is honest: `SymCsr::assembly_bytes`, `EnvelopeFactor::bytes`, `Solution::bytes`, the
//! rcm bytes its own refusal names); with budget = bytes − 1 the call refuses `TooLarge` and its measured peak heap is
//! <= that budget (it never allocated past it). The reference is the byte formulas in the linalg docs: assembly
//! 8·(2t + 2(n + 1)) + 16·(t + n), rcm 8·(n + 1 + 2·offdiag + 3n), envelope max(rcm, 8·(4n + 1) + 8·packed), solve 24n,
//! PCG 40n + 24n (block-Jacobi) or 40n + 8·nnz (IC(0)).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

use geom_core::linalg::{EnvelopeFactor, Pcg, Precond, SolveRefusal, SymCsr, rcm, solve_pcg};

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    /// Set on the test's own thread. libtest's main thread allocates while the test runs (its running-test table, and 48
    /// + 96 bytes the first time it blocks waiting for the result: the 144 of SR1574), and that is not the library's heap.
    static ON: Cell<bool> = const { Cell::new(false) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() && ON.with(|o| o.get()) {
            let now = CUR.fetch_add(l.size(), Ordering::SeqCst) + l.size();
            PEAK.fetch_max(now, Ordering::SeqCst);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        if ON.with(|o| o.get()) {
            CUR.fetch_sub(l.size(), Ordering::SeqCst);
        }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Run `f`, returning its value and the peak heap it added above the live heap at entry.
fn peak<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = CUR.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let v = f();
    (v, PEAK.load(Ordering::SeqCst).saturating_sub(base))
}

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

fn refused(r: Result<impl std::fmt::Debug, SolveRefusal>, budget: usize, what: &str) {
    match r {
        Err(SolveRefusal::TooLarge { bytes, budget: b, .. }) => {
            assert_eq!(b, budget, "{what}");
            assert!(bytes > budget, "{what}: {bytes} <= {budget}");
        }
        other => panic!("{what}: not refused TooLarge: {other:?}"),
    }
}

#[test]
fn budget_refuses_before_allocating() {
    ON.with(|o| o.set(true));
    const K: usize = 12;
    let n = K * K * K;
    let t = grid3(K);
    let b: Vec<f64> = (0..n).map(|i| (i % 7) as f64 - 3.0).collect();
    let p_j = Pcg { precond: Precond::Jacobi3, rel_tol: 1e-10, max_iter: 10_000 };
    let p_i = Pcg { precond: Precond::Ic0, rel_tol: 1e-10, max_iter: 10_000 };

    // Assembly.
    let bytes = SymCsr::assembly_bytes(n, t.len());
    let (a, used) = peak(|| SymCsr::from_triplets(n, &t, usize::MAX).unwrap());
    println!("from_triplets: bound {bytes} measured peak {used}");
    assert!(used <= bytes, "assembly peak {used} > bound {bytes}");
    let (r, used) = peak(|| SymCsr::from_triplets(n, &t, bytes - 1));
    refused(r, bytes - 1, "from_triplets");
    assert!(used <= bytes - 1, "refused assembly allocated {used}");

    // Full triplets.
    let mut full = t.clone();
    full.extend(t.iter().filter(|&&(r, c, _)| r != c).map(|&(r, c, v)| (c, r, v)));
    let (fa, used_full) = peak(|| SymCsr::from_full_triplets(n, &full, 0.0, usize::MAX).unwrap());
    assert_eq!(fa, a);
    drop(fa);
    let full_bytes = match SymCsr::from_full_triplets(n, &full, 0.0, 0) {
        Err(SolveRefusal::TooLarge { bytes, .. }) => bytes,
        other => panic!("full triplets: {other:?}"),
    };
    println!("from_full_triplets: bound {full_bytes} measured peak {used_full}");
    assert!(used_full <= full_bytes);
    let (r, used) = peak(|| SymCsr::from_full_triplets(n, &full, 0.0, full_bytes - 1));
    refused(r, full_bytes - 1, "from_full_triplets");
    assert!(used <= full_bytes - 1);

    // RCM.
    let rb = match rcm(&a, 0) {
        Err(SolveRefusal::TooLarge { bytes, .. }) => bytes,
        other => panic!("rcm: {other:?}"),
    };
    let (perm, used) = peak(|| rcm(&a, usize::MAX).unwrap());
    println!("rcm: bound {rb} measured peak {used}");
    assert!(used <= rb);
    drop(perm);
    let (r, used) = peak(|| rcm(&a, rb - 1));
    refused(r, rb - 1, "rcm");
    assert!(used <= rb - 1);

    // Envelope factor (both stages) and solve.
    let (f, used) = peak(|| EnvelopeFactor::factor(&a, usize::MAX).unwrap());
    println!("envelope factor: bound {} measured peak {used} profile {}", f.bytes(), f.profile());
    assert!(used <= f.bytes());
    let (r, used) = peak(|| EnvelopeFactor::factor(&a, f.bytes() - 1));
    refused(r, f.bytes() - 1, "envelope factor");
    assert!(used <= f.bytes() - 1, "refused factor allocated {used}");
    let (s, used) = peak(|| f.solve(&a, &b, usize::MAX).unwrap());
    println!("envelope solve: bound {} measured peak {used}", s.bytes);
    assert!(used <= s.bytes);
    let (r, used) = peak(|| f.solve(&a, &b, s.bytes - 1));
    refused(r, s.bytes - 1, "envelope solve");
    assert!(used <= s.bytes - 1);

    // PCG, both preconditioners.
    for (p, name) in [(p_j, "pcg jacobi3"), (p_i, "pcg ic0")] {
        let (s, used) = peak(|| solve_pcg(&a, &b, &p, usize::MAX).unwrap());
        println!("{name}: bound {} measured peak {used}", s.bytes);
        assert!(used <= s.bytes, "{name} peak {used} > bound {}", s.bytes);
        let (r, used) = peak(|| solve_pcg(&a, &b, &p, s.bytes - 1));
        refused(r, s.bytes - 1, name);
        assert!(used <= s.bytes - 1, "{name}: refused call allocated {used}");
    }
}
