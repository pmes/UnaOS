// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-KINDS (SR1495, K8): THE PRODUCT'S COST, the slow measure (ignored; release): `run_modal_watched` for 6 modes and
//! `run_buckling_watched` for 1 on the lug (60 x 20 x 10, a hole r 5, x = 60 clamped; buckling under 10 kN along -x on
//! the x = 0 face), at the prototype's three sizes (17,451 / 46,062 / 294,627 DOF), one size at a time:
//! `KINDS_COST_H=4:4,2.5:5,1.3:8 cargo test --release -p fea_core --test sr1495_cost -- --ignored --nocapture`. Each row:
//! the time, the iterations, the stated bytes against the counted heap. Its figures are pinned in the evidence
//! (docs/dev/evidence/wave36-seat/feakinds/sr1495.md).

mod bench;
use bench::{T, circle, extrude_sized, lines, name_where, s235};
use fea_core::{Load, Study, Support, run_buckling_watched, run_modal_watched};
use geom_core::Vec3;
use sketch_core::Profile;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
// SAFETY: forwards to the system allocator unchanged; the counters are relaxed atomics read only by this test.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let c = CUR.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(c, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        CUR.fetch_sub(l.size(), Relaxed);
    }
}
#[global_allocator]
static A: Counting = Counting;

#[test]
#[ignore]
fn sr1495_cost() {
    let mat = s235();
    let sizes: Vec<(f64, u32)> = std::env::var("KINDS_COST_H")
        .unwrap_or("4:4".into())
        .split(',')
        .map(|v| {
            let mut it = v.split(':');
            (it.next().unwrap().parse().unwrap(), it.next().unwrap().parse().unwrap())
        })
        .collect();
    let what = std::env::var("KINDS_COST_KIND").unwrap_or("modal,buckling".into());
    for (h, q) in sizes {
        let p = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![circle(10.0, 10.0, 5.0, -2.0 * std::f64::consts::PI, 4)] };
        let m = extrude_sized(&p, 10.0, h, Some(q));
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.x == 60.0) }];
        if what.contains("modal") {
            let base = CUR.load(Relaxed);
            PEAK.store(base, Relaxed);
            let t = Instant::now();
            let r = run_modal_watched(&s, 6, &mut |_| true).unwrap();
            let secs = t.elapsed().as_secs_f64();
            let peak = PEAK.load(Relaxed) - base;
            println!(
                "MODAL lug h {h} q {q}: {} DOF, 6 modes, {} iterations, {secs:.2} s; stated {} B, counted {peak} B ({:+.2} %); {:?} Hz",
                r.dofs,
                r.iterations,
                r.bytes,
                100.0 * (r.bytes as f64 - peak as f64) / peak as f64,
                r.modes.iter().map(|x| (x.hz * 10.0).round() / 10.0).collect::<Vec<_>>()
            );
        }
        if what.contains("buckling") {
            let mut b = s.clone();
            b.loads = vec![Load::Force { face: name_where(&m, |x| x.x == 0.0), total: Vec3::new(10000.0, 0.0, 0.0) }];
            let base = CUR.load(Relaxed);
            PEAK.store(base, Relaxed);
            let t = Instant::now();
            let r = run_buckling_watched(&b, 1, &mut |_| true).unwrap();
            let secs = t.elapsed().as_secs_f64();
            let peak = PEAK.load(Relaxed) - base;
            println!(
                "BUCKLING lug h {h} q {q}: {} DOF, {} iterations, {secs:.2} s; stated {} B, counted {peak} B ({:+.2} %); factors {:?} reversed {}",
                r.dofs,
                r.iterations,
                r.bytes,
                100.0 * (r.bytes as f64 - peak as f64) / peak as f64,
                r.modes.iter().map(|x| x.factor).collect::<Vec<_>>(),
                r.reversed
            );
        }
    }
}
