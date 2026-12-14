// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTREAM (LEDGER SR1342): the assembly's peak is the matrix plus one element matrix.
//!
//! A counting global allocator (this binary's only, so ONE test; the core allocates through `alloc` and knows nothing of
//! it). BEFORE, at the cut 629f6cd40 (the arc's design probe, same allocator, probe-asm.txt): `assemble`'s heap peak was
//! 15.92 / 33.13 / 14.72 / 14.48 / 16.27 times the stiffness matrix's own bytes on the cantilever h 3.333 (T10 / T4), the
//! uniform and graded plate with a hole and the Lamé annulus h 2.5; the plan's target is at most 1.5 times. AFTER (this
//! run): the measured heap peak of `assemble` <= the exact bytes it reports (`Assembled::bytes`) <= 1.5 x the matrix.
//! A refusal for bytes allocates nothing past the budget it refuses (nothing at all when even the pattern's index
//! arrays do not fit). The heap peaks of SR1335's three studies (at the cut: 48,955,952 / 11,949,056 / 100,046,752
//! bytes) are printed and pinned.

mod bench;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use bench::{T, iso_fixture, mesh, name_where, quarter_annulus, quarter_plate, rect};
use fea_core::{FeaError, Load, Order, Road, SolveRefusal, Study, Support, VolMesh, assemble, constitutive, run};
use geom_core::Vec3;
use geom_core::linalg::SymCsr;
use volmesh_core::{Frame, MeshParams, SizeField, Sweep, mesh_sweep_sized};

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
static COUNTING: Counting = Counting;

/// The heap peak of `f` above what was live when it started, its result and its time (s).
fn measured<R>(f: impl FnOnce() -> R) -> (R, usize, f64) {
    let base = CUR.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = Instant::now();
    let r = f();
    (r, PEAK.load(Relaxed) - base, t.elapsed().as_secs_f64())
}

fn graded16() -> VolMesh {
    let p = quarter_plate();
    let sw = Sweep::Extrude { profile: &p, frame: Frame::WORLD, dir: Vec3::Z, length: 2.0 };
    let f = SizeField { per_quarter_turn: Some(16), faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
    mesh_sweep_sized(&sw, &MeshParams { h: 10.0, max_elements: 10_000_000 }, &f, T).unwrap().mesh
}

/// The heap peaks of SR1335's three studies after this arc (measured 12,025,331 / 2,832,638 / 16,678,902; deterministic,
/// the same allocations every run), pinned as upper bounds.
const PIN_STUDY_PEAK: [usize; 3] = [12_025_331, 2_832_638, 16_678_902];

#[test]
fn the_assembly_peak_is_the_matrix_and_refusals_allocate_nothing_past_the_budget() {
    let d = constitutive(&iso_fixture(), None).unwrap();
    let bar = mesh(&rect(10.0, 10.0), 100.0, 10.0 / 3.0);
    let cases: Vec<(&str, VolMesh, Order)> = vec![
        ("cantilever h 3.333 T10", bar.clone(), Order::T10),
        ("cantilever h 3.333 T4", bar, Order::T4),
        ("Kirsch uniform h 3.93", mesh(&quarter_plate(), 2.0, 3.93), Order::T10),
        ("Kirsch graded n 16", graded16(), Order::T10),
        ("Lame h 2.5", mesh(&quarter_annulus(10.0, 20.0), 10.0, 2.5), Order::T10),
    ];
    println!("| mesh | DOF | stored entries | matrix bytes | assemble heap peak | Assembled.bytes | bytes / matrix | time s |");
    for (label, m, order) in &cases {
        let (nn, k) = if *order == Order::T10 { (m.nodes.len(), 10) } else { (m.corners as usize, 4) };
        let nodes = &m.nodes[..nn];
        let cells: Vec<usize> = m.tets.iter().flat_map(|t| t[..k].iter().map(|&x| x as usize)).collect();
        let (asm, heap, s) = measured(|| assemble(*order, nodes, &cells, &d, T, usize::MAX).unwrap());
        let matrix = SymCsr::csr_bytes(asm.dofs, asm.k.nnz());
        let ratio = asm.bytes as f64 / matrix as f64;
        println!("| {} | {} | {} | {} | {} | {} | {:.4} | {:.3} |", label, asm.dofs, asm.k.nnz(), matrix, heap, asm.bytes, ratio, s);
        assert!(heap <= asm.bytes, "{label}: heap {heap} past the accounted {}", asm.bytes);
        assert!(ratio <= 1.5, "{label}: the assembly peak is {ratio} times the matrix");
        let full = asm.bytes;
        drop(asm);
        // At one byte short the call refuses with the exact figure and never allocates past its budget.
        let (r, heap, _) = measured(|| assemble(*order, nodes, &cells, &d, T, full - 1));
        assert_eq!(r.unwrap_err(), FeaError::Solve(SolveRefusal::TooLarge { n: 3 * nn, bytes: full, budget: full - 1 }));
        assert!(heap <= full - 1, "{label}: the refusal allocated {heap}");
        // Below the pattern's index arrays it allocates nothing at all.
        let (r, heap, _) = measured(|| assemble(*order, nodes, &cells, &d, T, 1000));
        assert!(matches!(r, Err(FeaError::Solve(SolveRefusal::TooLarge { .. }))));
        assert_eq!(heap, 0, "{label}: a refusal before the pattern allocated {heap}");
    }
    // SR1335's three studies (estimate_cost.rs's set-up).
    let mat = iso_fixture();
    let bar = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let annulus = mesh(&quarter_annulus(10.0, 20.0), 10.0, 5.0);
    let plate = mesh(&quarter_plate(), 2.0, 7.86);
    let mut cant = Study::new(&bar, &mat, T);
    cant.road = Road::Envelope;
    cant.supports = vec![Support::Fixed { face: name_where(&bar, |x| x.z == 0.0) }];
    cant.loads = vec![Load::Force { face: name_where(&bar, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    let rollers = |m: &VolMesh| {
        vec![
            Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
        ]
    };
    let mut lame = Study::new(&annulus, &mat, T);
    lame.road = Road::Envelope;
    lame.supports = rollers(&annulus);
    lame.loads = vec![Load::Pressure { face: name_where(&annulus, |x| ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs() <= 1e-9), p: 100.0 }];
    let mut kirsch = Study::new(&plate, &mat, T);
    kirsch.road = Road::Pcg;
    kirsch.supports = rollers(&plate);
    kirsch.loads = vec![Load::Force { face: name_where(&plate, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(20000.0, 0.0, 0.0) }];
    println!("| study | heap peak at the cut | heap peak now | Cost.bytes now | run s |");
    for ((label, s, before), pin) in [
        ("cantilever h 5 envelope", &cant, 48_955_952usize),
        ("Lame h 5 envelope", &lame, 11_949_056),
        ("Kirsch h 7.86 PCG (IC(0))", &kirsch, 100_046_752),
    ]
    .into_iter()
    .zip(PIN_STUDY_PEAK)
    {
        let (r, heap, sec) = measured(|| run(s).unwrap());
        println!("| {} | {} | {} | {} | {:.2} |", label, before, heap, r.cost.bytes, sec);
        assert!(heap < before, "{label}: the study's heap peak did not fall");
        assert!(heap <= pin, "{label}: heap peak {heap} past the pinned {pin}");
    }
}
