// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-SCALE SR1470: the smoothed-aggregation road in the product (fea_core solve.rs `sa_road`).
//!
//! * C5: on the SA road `Cost.bytes` IS the heap a counting allocator sees at the study's peak, to the byte; the study answers at exactly its
//!   figure and refuses one byte short naming it, at two sizes; the hierarchy is inside the figure.
//! * C6: the result says which road answered (`Cost::road_words`).
//! * C8: smoothed aggregation that cannot answer within its cap is no refused study: IC(0) answers, and says so.
//! * C10: two runs give the same bits, at two sizes.

mod bench;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use bench::{T, bits, cross, iso_fixture, mesh, name_where, rect};
use fea_core::{Load, Precond, Road, Study, Support, VolMesh, run};
use geom_core::Vec3;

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

fn cantilever<'a>(m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    s.road = Road::Pcg;
    s
}

#[test]
fn saroad_bytes_bits_and_words() {
    let mat = iso_fixture();
    for h in [5.0, 3.5] {
        let m = mesh(&rect(10.0, 10.0), 100.0, h);
        let s = cantilever(&m, &mat);
        assert_eq!(s.precond, Precond::Sa, "the default");
        ON.with(|o| o.set(true));
        let before = CUR.load(Relaxed);
        PEAK.store(before, Relaxed);
        let r = run(&s).unwrap();
        let heap = PEAK.load(Relaxed) - before;
        ON.with(|o| o.set(false));
        let again = run(&s).unwrap();
        println!("cantilever h {h}: {} DOF, SA {} iterations, Cost.bytes {}, counted peak {}, {}", r.cost.dofs, r.cost.iterations, r.cost.bytes, heap, r.cost.road_words());
        assert_eq!((r.cost.road, r.cost.precond, r.cost.fell_back), (Road::Pcg, Some(Precond::Sa), false));
        assert_eq!(heap, r.cost.bytes, "h {h}: Cost.bytes is the heap the study took, to the byte");
        assert_eq!(bits(&r), bits(&again), "h {h}: the same bits twice");
        assert_eq!(r.cost.road_words(), "solved iteratively with multigrid (smoothed aggregation)");
        let mut at = s.clone();
        at.budget = r.cost.bytes;
        assert_eq!(run(&at).unwrap().cost.bytes, r.cost.bytes);
        at.budget = r.cost.bytes - 1;
        match run(&at).unwrap_err() {
            fea_core::FeaError::TooLarge { bytes, budget, .. } => assert_eq!((bytes, budget), (r.cost.bytes, r.cost.bytes - 1)),
            e => panic!("{e:?}"),
        }
    }
}

#[test]
fn saroad_that_cannot_answer_falls_back_to_ic0_and_says_so() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let s = cantilever(&m, &mat);
    let sa = run(&s).unwrap();
    let mut capped = s.clone();
    capped.sa_max_iter = 3;
    let r = run(&capped).expect("IC(0) answers");
    println!("capped at 3: {} ({} iterations); SA {} iterations; agreement {:.2e}", r.cost.road_words(), r.cost.iterations, sa.cost.iterations, cross(&sa, &r));
    assert_eq!((r.cost.road, r.cost.precond, r.cost.fell_back), (Road::Pcg, Some(Precond::Ic0), true));
    assert_eq!(r.cost.road_words(), "solved iteratively with IC(0): multigrid could not answer");
    assert!(cross(&sa, &r) <= 5e-9);
    assert!(r.cost.bytes >= sa.cost.bytes, "the SA attempt's own stages count in the figure");
}
