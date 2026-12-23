// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): FEA-RESULT-BYTES (owed by SR1342): the figure a face shows, `Cost.bytes`, bounds the
//! heap a study actually takes, its result included.
//!
//! A counting global allocator (this binary's only, so ONE test; the core allocates through `alloc` and knows nothing of
//! it). For every benchmark study of the suite that runs in seconds in the test profile (the seat's condition 7), on the
//! roads the benchmark uses: the heap peak of `run` above what was live before it is AT MOST `Cost.bytes`, and the gap
//! (Cost.bytes − heap) / Cost.bytes is printed, the largest named. BEFORE this arc (SR1342 results.md §5) the heap ran
//! 3.4 / 4.3 / 8.3 % ABOVE Cost.bytes on SR1335's three studies: the result's vectors, the active view, the frames, the
//! load vector and the estimate's per-node fits were not counted.
//!
//! Exact boundary: on four studies, at budget = Cost.bytes the study runs to the same figure, and at Cost.bytes − 1 it
//! refuses `TooLarge` naming Cost.bytes (the stage that set the figure checks it before allocating).
//!
//! Counted BY BOUND rather than exactly (results.md §3 says each): one element's transients in the result stage, one
//! patch's scratch in the recovery (at most the whole mesh's elements and Gauss points), the two factor-of-safety note
//! lines (256 bytes each), and the residual stage after the road (four n-vectors). Not counted, below every counted stage
//! by construction: the resolution's transients (the roller-edge map and the cylinder fits' point lists, O(boundary)),
//! one element's load vector during load assembly, the coarse-mesh check's maps (O(boundary), beside K and u only).

mod bench;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f64::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use bench::{T, circle, extrude_sized, hole_at, iso_fixture, iso_nu, lines, mesh, name_where, quarter_annulus, quarter_plate, rect, ti_fixture, two_hole_plate};
use fea_core::{FeaError, Load, Order, Precond, Road, Study, Support, VolMesh, run};
use geom_core::Vec3;
use sketch_core::Profile;

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    /// Count this thread's allocations only, and only inside `measured`: the test harness's own thread allocates while a
    /// long test runs (its "has been running for over 60 seconds" notice measured 758 bytes inside one study's peak in
    /// the arc's first run; the same study alone, in a probe, equals its Cost.bytes exactly).
    static ON: Cell<bool> = const { Cell::new(false) };
}
// SAFETY: forwards to the system allocator unchanged; the counters are relaxed atomics read only by this test, and the
// thread-local flag is a const-initialised Cell (no allocation).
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
static COUNTING: Counting = Counting;

/// The heap peak of `f` on this thread (`run` frees only what it allocated, so the count starts at zero).
fn measured<R>(f: impl FnOnce() -> R) -> (R, usize) {
    CUR.store(0, Relaxed);
    PEAK.store(0, Relaxed);
    ON.with(|o| o.set(true));
    let r = f();
    ON.with(|o| o.set(false));
    (r, PEAK.load(Relaxed))
}

fn on(mut s: Study<'_>, road: Road, precond: Precond) -> Study<'_> {
    s.road = road;
    s.precond = precond;
    s
}

#[test]
fn the_figure_a_face_shows_bounds_the_heap_result_included() {
    let iso = iso_fixture();
    let ti = ti_fixture();
    let nu0 = iso_nu(200000.0, 0.0);
    let bar10 = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let bar5 = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let annulus = mesh(&quarter_annulus(10.0, 20.0), 10.0, 5.0);
    let plate = mesh(&quarter_plate(), 2.0, 7.86);
    let full = extrude_sized(&Profile { outer: circle(0.0, 0.0, 20.0, 2.0 * PI, 0), holes: vec![circle(0.0, 0.0, 10.0, -2.0 * PI, 1)] }, 10.0, 5.0, Some(4));
    let round = extrude_sized(&Profile { outer: circle(0.0, 0.0, 5.0, 2.0 * PI, 0), holes: vec![] }, 50.0, 5.0, Some(4));
    let two = extrude_sized(&two_hole_plate(), 5.0, 5.0, Some(4));
    let lug = |h: f64, n: u32| extrude_sized(&Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![circle(10.0, 10.0, 5.0, -2.0 * PI, 4)] }, 2.0, h, Some(n));
    let lug10 = lug(10.0, 2);
    let lug5 = lug(5.0, 4);

    let cant = |m: &'static VolMesh, mat: &'static material_core::Material, order: Order| {
        let mut s = Study::new(m, mat, T);
        s.order = order;
        s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
        s.loads = vec![Load::Force { face: name_where(m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
        s
    };
    // The meshes and materials live for the whole test: leak them so the studies can borrow them freely.
    let leak = |m: VolMesh| -> &'static VolMesh { Box::leak(Box::new(m)) };
    let leakm = |m: material_core::Material| -> &'static material_core::Material { Box::leak(Box::new(m)) };
    let (iso, ti, nu0) = (leakm(iso), leakm(ti), leakm(nu0));
    let steel = leakm(bench::s235());
    let (bar10, bar5, annulus, plate, full, round, two, lug10, lug5) =
        (leak(bar10), leak(bar5), leak(annulus), leak(plate), leak(full), leak(round), leak(two), leak(lug10), leak(lug5));
    let rollers = |m: &'static VolMesh| {
        vec![
            Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
        ]
    };
    let mut studies: Vec<(&str, Study<'static>)> = Vec::new();
    let (env, pcg, ic0, j3) = (Road::Envelope, Road::Pcg, Precond::Ic0, Precond::Jacobi3);
    // SR1333 / SR1335 benchmarks.
    studies.push(("cantilever h 10 T10 envelope", on(cant(bar10, iso, Order::T10), env, ic0)));
    studies.push(("cantilever h 10 T10 PCG IC(0)", on(cant(bar10, iso, Order::T10), pcg, ic0)));
    studies.push(("cantilever h 10 T10 PCG block-Jacobi", on(cant(bar10, iso, Order::T10), pcg, j3)));
    studies.push(("cantilever h 10 T4 envelope", on(cant(bar10, iso, Order::T4), env, ic0)));
    studies.push(("cantilever h 5 envelope", on(cant(bar5, iso, Order::T10), env, ic0)));
    studies.push(("cantilever h 5 PCG IC(0)", on(cant(bar5, iso, Order::T10), pcg, ic0)));
    studies.push(("transversely isotropic cantilever h 10", on(cant(bar10, ti, Order::T10), env, ic0)));
    let mut gravity = Study::new(bar10, steel, T);
    gravity.supports = vec![Support::Fixed { face: name_where(bar10, |x| x.z == 100.0) }];
    gravity.loads = vec![Load::Gravity { g: Vec3::new(0.0, 0.0, -9810.0) }];
    studies.push(("hanging bar h 10", gravity));
    let mut lame = Study::new(annulus, iso, T);
    lame.supports = rollers(annulus);
    lame.loads = vec![Load::Pressure { face: hole_at(annulus, 0.0, 0.0, 10.0), p: 100.0 }];
    studies.push(("Lame h 5 envelope", on(lame.clone(), env, ic0)));
    studies.push(("Lame h 5 PCG IC(0)", on(lame, pcg, ic0)));
    let mut kirsch = Study::new(plate, iso, T);
    kirsch.supports = rollers(plate);
    kirsch.loads = vec![Load::Force { face: name_where(plate, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(20000.0, 0.0, 0.0) }];
    studies.push(("Kirsch h 7.86 PCG IC(0)", on(kirsch, pcg, ic0)));
    // This arc's benchmarks.
    let mut bore = Study::new(full, iso, T);
    bore.supports = vec![
        Support::Cylinder { face: hole_at(full, 0.0, 0.0, 10.0), radial: true, axial: false, tangential: false },
        Support::Roller { face: name_where(full, |x| x.z == 0.0) },
        Support::Point { at: Vec3::new(20.0, 0.0, 0.0), axes: [false, true, false] },
    ];
    bore.loads = vec![Load::Pressure { face: hole_at(full, 0.0, 0.0, 20.0), p: 100.0 }];
    studies.push(("bore-held Lame h 5 envelope", on(bore.clone(), env, ic0)));
    studies.push(("bore-held Lame h 5 PCG IC(0)", on(bore, pcg, ic0)));
    let mut roller_bore = Study::new(annulus, iso, T);
    roller_bore.supports = rollers(annulus);
    roller_bore.supports.push(Support::Roller { face: hole_at(annulus, 0.0, 0.0, 10.0) });
    roller_bore.loads = vec![Load::Pressure { face: hole_at(annulus, 0.0, 0.0, 20.0), p: 100.0 }];
    studies.push(("quarter, roller on the bore h 5", on(roller_bore, env, ic0)));
    let mut torsion = Study::new(round, iso, T);
    torsion.supports = vec![Support::Fixed { face: name_where(round, |x| x.z == 0.0) }];
    torsion.loads = vec![Load::Moment { face: name_where(round, |x| x.z == 50.0), moment: Vec3::new(0.0, 0.0, 10000.0) }];
    studies.push(("torsion h 5 PCG IC(0)", on(torsion, pcg, ic0)));
    let mut stretched = Study::new(bar5, nu0, T);
    stretched.supports =
        vec![Support::Fixed { face: name_where(bar5, |x| x.z == 0.0) }, Support::Moved { face: name_where(bar5, |x| x.z == 100.0), by: Vec3::new(0.0, 0.0, 0.1) }];
    studies.push(("bar moved 0.1 envelope", on(stretched.clone(), env, ic0)));
    studies.push(("bar moved 0.1 PCG IC(0)", on(stretched, pcg, ic0)));
    let mut guided = Study::new(bar5, iso, T);
    guided.supports =
        vec![Support::Fixed { face: name_where(bar5, |x| x.z == 0.0) }, Support::Moved { face: name_where(bar5, |x| x.z == 100.0), by: Vec3::new(0.0, -0.1, 0.0) }];
    studies.push(("guided cantilever h 5 PCG IC(0)", on(guided, pcg, ic0)));
    let mut pins = Study::new(two, iso, T);
    pins.supports = vec![
        Support::Cylinder { face: hole_at(two, 15.0, 15.0, 5.0), radial: true, axial: true, tangential: false },
        Support::Cylinder { face: hole_at(two, 45.0, 15.0, 5.0), radial: true, axial: false, tangential: false },
    ];
    pins.loads = vec![Load::Force { face: name_where(two, |x| (x.x - 80.0).abs() <= 1e-9), total: Vec3::new(0.0, -1000.0, 0.0) }];
    studies.push(("two pins h 5 PCG IC(0)", on(pins.clone(), pcg, ic0)));
    let mut slid = pins.clone();
    slid.loads = vec![];
    slid.supports = vec![
        Support::Cylinder { face: hole_at(two, 15.0, 15.0, 5.0), radial: true, axial: true, tangential: true },
        Support::CylinderMoved { face: hole_at(two, 45.0, 15.0, 5.0), radial: true, tangential: false, by: Vec3::new(0.0, 0.0, 0.01) },
    ];
    studies.push(("hole slid 0.01, no load, PCG IC(0)", on(slid, pcg, ic0)));
    for (label, m) in [("lug h 10", lug10), ("lug h 5", lug5)] {
        let mut s = Study::new(m, iso, T);
        s.supports = vec![Support::Fixed { face: name_where(m, |x| x.x == 60.0) }];
        s.loads = vec![Load::Bearing { face: hole_at(m, 10.0, 10.0, 5.0), total: Vec3::new(-2000.0, 0.0, 0.0) }];
        if label == "lug h 10" {
            studies.push(("lug h 10 envelope", on(s.clone(), env, ic0)));
        }
        studies.push((if label == "lug h 10" { "lug h 10 PCG block-Jacobi" } else { "lug h 5 PCG block-Jacobi" }, on(s, pcg, j3)));
    }
    let mut remote = cant(bar5, iso, Order::T10);
    remote.loads = vec![Load::Remote { face: name_where(bar5, |x| x.z == 100.0), force: Vec3::new(0.0, -100.0, 0.0), at: Vec3::new(5.0, 5.0, 150.0) }];
    studies.push(("remote h 5 PCG IC(0)", on(remote.clone(), pcg, ic0)));
    let mut couple = remote;
    couple.loads = vec![Load::Moment { face: name_where(bar5, |x| x.z == 100.0), moment: Vec3::new(5000.0, 0.0, 0.0) }];
    studies.push(("moment h 5 PCG IC(0)", on(couple, pcg, ic0)));

    // FEA-CONDUCTION (SR1736): the temperatures' own figure on both roads, and a warmed study's, which holds them.
    let mut warm = Study::new(annulus, steel, T);
    warm.supports = rollers(annulus);
    let ring = |r| hole_at(annulus, 0.0, 0.0, r);
    for road in [env, pcg] {
        warm.road = road;
        let heats = [fea_core::Heat::Held { face: ring(10.0), at: 100.0 }, fea_core::Heat::Film { face: ring(20.0), h: 50.0, air: 0.0 }];
        let (t, heap) = measured(|| fea_core::temperatures(&warm, &heats, &mut |_| true).unwrap());
        println!("temperatures, {:?}: heap {heap} of {} bytes", t.road, t.bytes);
        assert!(heap <= t.bytes && t.bytes < 2 * heap, "{heap} against {}", t.bytes);
        warm.heat = Some(Box::leak(Box::new(t)).whole());
        studies.push((if road == env { "warmed ring h 5 envelope" } else { "warmed ring h 5 PCG" }, warm.clone()));
    }

    println!("| study | road | DOF | heap peak (bytes) | Cost.bytes | (Cost.bytes - heap) / Cost.bytes |");
    let mut worst: (f64, &str) = (f64::NEG_INFINITY, "");
    let mut largest: (f64, &str) = (0.0, "");
    for (label, s) in &studies {
        let (r, heap) = measured(|| run(s).unwrap_or_else(|e| panic!("{label}: {e}")));
        let gap = (r.cost.bytes as f64 - heap as f64) / r.cost.bytes as f64;
        println!("| {} | {:?} | {} | {} | {} | {:+.2} % |", label, r.cost.road, r.cost.dofs, heap, r.cost.bytes, 100.0 * gap);
        assert!(heap <= r.cost.bytes, "{label}: heap {heap} past Cost.bytes {}", r.cost.bytes);
        if gap > largest.0 {
            largest = (gap, label);
        }
        if -gap > worst.0 {
            worst = (-gap, label);
        }
    }
    println!("{} studies: the heap never above Cost.bytes; the largest gap {:.2} % ({}), the smallest {:.2} % ({})", studies.len(), 100.0 * largest.0, largest.1, -100.0 * worst.0, worst.1);
    assert!(largest.0 <= PIN_GAP, "the largest gap {} past the pinned {}", largest.0, PIN_GAP);

    // The exact boundary.
    for k in [4usize, 9, 16, 21] {
        let (label, s) = &studies[k];
        let full = run(s).unwrap().cost.bytes;
        let mut at = s.clone();
        at.budget = full;
        let r = run(&at).unwrap_or_else(|e| panic!("{label} at its own figure: {e}"));
        assert_eq!(r.cost.bytes, full, "{label}");
        drop(r);
        at.budget = full - 1;
        let (e, heap) = measured(|| run(&at).unwrap_err());
        println!("  boundary {}: runs at {}, refuses at {} ({}); the refusal's heap {}", label, full, full - 1, e, heap);
        match e {
            FeaError::TooLarge { bytes, budget, .. } => assert_eq!((bytes, budget), (full, full - 1), "{label}"),
            other => panic!("{label}: {other:?}"),
        }
    }
}

/// The largest measured (Cost.bytes − heap) / Cost.bytes over the 27 studies, pinned with margin: 8.10 % on the T4
/// cantilever h 10 (165 DOF: the fixed bounds, a patch's scratch and the note lines, weigh most on the smallest study);
/// 0.57 to 1.48 % on every envelope road; 0.00 % on every PCG road (the figure IS the heap there, measured).
const PIN_GAP: f64 = 0.09;
