// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFEASTREAM (SR1342): `SymCsr::csr_bytes` is the heap a `SymCsr` holds, and `SymCsr::from_parts` allocates nothing
//! (it moves the caller's parts in). A counting global allocator (tests/sparse_budget.rs's shape; the `unsafe impl` is
//! this TEST crate's, the library stays `forbid(unsafe_code)`) and ONE test, because the counter is
//! global; it counts the test's own thread only (SR1600).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

use geom_core::linalg::SymCsr;

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    /// Set on the test's own thread. libtest's main thread allocates while the test runs (its running-test table, and 48
    /// + 96 bytes the first time it blocks waiting for the result: the 144 of SR1574), and that is not the library's heap.
    static ON: Cell<bool> = const { Cell::new(false) };
}

// SAFETY: forwards to the system allocator unchanged; the counters are atomics read only by this test.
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

#[test]
fn csr_bytes_is_the_held_heap_and_from_parts_allocates_nothing() {
    ON.with(|o| o.set(true));
    // A tridiagonal n = 1000: row r holds (r, r) and (r, r + 1).
    let n = 1000;
    let base = CUR.load(Ordering::SeqCst);
    let mut rs = vec![0usize; n + 1];
    let mut c = vec![0usize; 2 * n - 1];
    let mut v = vec![0.0f64; 2 * n - 1];
    let mut q = 0;
    for r in 0..n {
        c[q] = r;
        v[q] = 2.0;
        q += 1;
        if r + 1 < n {
            c[q] = r + 1;
            v[q] = -1.0;
            q += 1;
        }
        rs[r + 1] = q;
    }
    let parts = CUR.load(Ordering::SeqCst) - base;
    PEAK.store(CUR.load(Ordering::SeqCst), Ordering::SeqCst);
    let before = CUR.load(Ordering::SeqCst);
    let a = SymCsr::from_parts(n, rs, c, v).unwrap();
    let moved = PEAK.load(Ordering::SeqCst) - before;
    let held = CUR.load(Ordering::SeqCst) - base;
    let want = SymCsr::csr_bytes(n, a.nnz());
    assert_eq!(moved, 0, "from_parts moves the parts in");
    assert_eq!(held, want);
    assert_eq!(parts, want);
    drop(a);
    assert_eq!(CUR.load(Ordering::SeqCst), base);
    // Printed last: under the harness's output capture a print allocates its buffer, which outlives the drop above.
    println!("parts {parts} B, from_parts allocated {moved} B, held {held} B, csr_bytes {want}");
}
