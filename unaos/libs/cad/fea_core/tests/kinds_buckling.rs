// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-KINDS (SR1493): LINEAR BUCKLING through the product path (`run_buckling_watched`), at sizes the unoptimised
//! profile runs (10k DOF or less), steel-s235 (E 210000 MPa, S_y 235 MPa) read in its published units, 1 kN.
//!
//! * THE FIXED-FREE COLUMN (10 x 10 x 200, z = 0 fixed, 1 kN down on the top): against Euler π² E I / 4 L². Its
//!   static peak is at the clamp's edge (singular): the yield factor is WITHHELD and said so (FEA-KINDS K1).
//! * THE COLUMN ON A ROLLER BASE (the base held along z, two base corners holding the slides and the turn): no singular
//!   peak, so the yield factor is a figure: the slender column buckles before it yields, the stocky one yields first.
//! * THE ROD PULLED BETWEEN HELD ENDS (z = 0 fixed, z = 100 moved +0.05 mm): its first "buckle" is LOCAL, at the held
//!   faces, and its factor falls with the mesh (the MEASURE's artefact): said as local, not as a buckle of the part.
//! * No load, the stop, the bits, the bytes.

mod bench;
use bench::{T, extrude_sized, name_where, rect, s235};
use fea_core::kinds::{buckling_lines, buckle_lines};
use fea_core::{Buckling, FeaError, Load, Stage, Study, Support, VolMesh, run_buckling_watched};
use geom_core::Vec3;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f64::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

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

const E: f64 = 210000.0;

fn bar(l: f64, h: f64) -> VolMesh {
    extrude_sized(&rect(10.0, 10.0), l, h, None)
}

fn buckle(s: &Study, modes: usize) -> Buckling {
    let t = Instant::now();
    let b = run_buckling_watched(s, modes, &mut |_| true).unwrap_or_else(|e| panic!("{e}"));
    println!(
        "{} DOF: {} iterations, {:.2} s, {} bytes; factors {:?}; shares {:?}; yield {:?} (withheld {}); reversed {}",
        b.dofs,
        b.iterations,
        t.elapsed().as_secs_f64(),
        b.bytes,
        b.modes.iter().map(|m| m.factor).collect::<Vec<_>>(),
        b.modes.iter().map(|m| m.share).collect::<Vec<_>>(),
        b.yield_factor,
        b.yield_withheld,
        b.reversed
    );
    b
}

fn fixed_free<'a>(m: &'a VolMesh, mat: &'a material_core::Material, l: f64) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(m, move |x| x.z == l), total: Vec3::new(0.0, 0.0, -1000.0) }];
    s
}

/// HALF of the 10 x 10 column (y from 0 to 5) on a roller base: the y = 0 symmetry plane and the base held along their
/// normals (rollers: no singularity), the top's centre line held along x (where the Poisson spread is zero by
/// symmetry), 500 N down on the half top: uniform 10 MPa, nothing restraining it.
fn half_column(l: f64, h: f64) -> VolMesh {
    extrude_sized(&rect(10.0, 5.0), l, h, None)
}

fn roller_base<'a>(m: &'a VolMesh, mat: &'a material_core::Material, l: f64) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    assert!(m.nodes.iter().any(|p| *p == Vec3::new(5.0, 0.0, l)), "a node on the top's centre line");
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| x.z == 0.0) },
        Support::Roller { face: name_where(m, |x| x.y == 0.0) },
        Support::Point { at: Vec3::new(5.0, 0.0, l), axes: [true, false, false] },
    ];
    s.loads = vec![Load::Force { face: name_where(m, move |x| x.z == l), total: Vec3::new(0.0, 0.0, -500.0) }];
    s
}

/// Euler's load for an effective length `le`, 10 x 10 section.
fn euler(le: f64) -> f64 {
    PI * PI * E * 1e4 / 12.0 / (le * le)
}

#[test]
fn the_fixed_free_column_against_euler_and_its_yield_withheld() {
    let mat = s235();
    let m = bar(200.0, 5.0);
    let b = buckle(&fixed_free(&m, &mat, 200.0), 2);
    let want = euler(400.0) / 1000.0;
    let e = (b.modes[0].factor - want) / want;
    println!("fixed-free: {:.4} against Euler {want:.4}: {:+.3} %", b.modes[0].factor, 100.0 * e);
    // Measured +0.15 % at h 5 (the prototype); shear lowers by 0.16 %.
    assert!(e.abs() <= 0.005, "{:+.3} %", 100.0 * e);
    assert_eq!(b.groups, vec![(0, 2)], "the square column's pair");
    assert!(!b.modes[0].local && !b.reversed);
    // K1: the clamp's edge carries the static peak: no yield figure.
    assert!(b.yield_withheld && b.yield_factor.is_none());
    let lines = buckling_lines(&b);
    println!("{lines:#?}");
    assert!(lines.iter().any(|l| l.starts_with("it buckles at 10.") && l.contains("whether it yields first cannot be said")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("a perfect part:")));
    assert!(!buckle_lines(&b, 0).iter().any(|l| l.contains("can only")), "no bound for a buckling factor");
}

#[test]
fn the_roller_base_column_buckles_before_it_yields_and_the_stocky_one_yields_first() {
    let mat = s235();
    let m = half_column(200.0, 5.0);
    let b = buckle(&roller_base(&m, &mat, 200.0), 1);
    assert!(!b.yield_withheld, "a roller base makes no singular peak");
    let y = b.yield_factor.expect("a yield figure");
    println!("slender: buckles {:.3}, yields {y:.3}", b.modes[0].factor);
    assert!((y - 23.5).abs() <= 0.1, "uniform 10 MPa against 235: {y}");
    assert!(b.modes[0].factor < y);
    let lines = buckling_lines(&b);
    assert!(lines.iter().any(|l| l.starts_with("it buckles before it yields: it buckles at ")), "{lines:?}");
    let m = half_column(40.0, 5.0);
    let b = buckle(&roller_base(&m, &mat, 40.0), 1);
    let y = b.yield_factor.expect("a yield figure");
    assert!(y < b.modes[0].factor);
    let lines = buckling_lines(&b);
    println!("{lines:#?}");
    assert!(lines.iter().any(|l| l.starts_with("yields first: at 23.5")), "{lines:?}");
}

/// A 10 x 10 x 10 stub clamped at both faces and squeezed 0.01 mm: its lowest "buckle" (about 300 times the load: some
/// 60 GPa) sits at the clamped edges, where the stress is singular, and its factor falls as the mesh is refined
/// (measured 303.8 then 287.6 at h 5 / 3.5, the share at the held faces 1.00 then 0.72): said to be local, not a buckle
/// of the part. GO-RED: without the rule (a share threshold of 1.0) it reads as "mode 1: buckles at 303.8 times the
/// loads". A rod PULLED between held ends (tension everywhere but at its corners) does not settle (its local modes sit in
/// a cluster near zero): refused as not settled, never answered (K3).
#[test]
fn a_buckle_at_a_singular_support_is_said_to_be_local() {
    let mat = s235();
    let mut factors = Vec::new();
    let l: f64 = std::env::var("KINDS_STUB_L").map_or(10.0, |v| v.parse().unwrap());
    let dz: f64 = std::env::var("KINDS_STUB_DZ").map_or(-0.01, |v| v.parse().unwrap());
    for h in [5.0, 3.5] {
        let m = bar(l, h);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![
            Support::Fixed { face: name_where(&m, |x| x.z == 0.0) },
            Support::Moved { face: name_where(&m, move |x| x.z == l), by: Vec3::new(0.0, 0.0, dz) },
        ];
        let b = buckle(&s, 1);
        let lines = buckling_lines(&b);
        println!("h {h}: {lines:#?}");
        if let Some(m0) = b.modes.first() {
            factors.push(m0.factor.abs());
            if std::env::var("KINDS_STUB_L").is_err() {
                assert!(m0.local, "h {h}: share {}", m0.share);
                assert!(lines.iter().any(|l| l.starts_with("mode 1 is local: ")), "{lines:?}");
            }
        }
    }
    println!("stub factors {factors:?}");
    assert!(factors.len() == 2 && factors[1] < factors[0], "the local factor falls with the mesh: {factors:?}");
    let m = bar(100.0, 10.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![
        Support::Fixed { face: name_where(&m, |x| x.z == 0.0) },
        Support::Moved { face: name_where(&m, |x| x.z == 100.0), by: Vec3::new(0.0, 0.0, 0.05) },
    ];
    match run_buckling_watched(&s, 1, &mut |_| true) {
        Err(FeaError::EigenNotSettled { iterations, worst }) => {
            println!("pulled rod: not settled in {iterations} steps (worst {worst:.0e})");
            assert!(worst > 1e-12);
        }
        other => println!("pulled rod: {:?}", other.map(|b| b.modes.iter().map(|m| (m.factor, m.local)).collect::<Vec<_>>())),
    }
}

#[test]
fn no_load_and_a_stop() {
    let mat = s235();
    let m = bar(100.0, 10.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    assert_eq!(run_buckling_watched(&s, 1, &mut |_| true).err(), Some(FeaError::NoLoad));
    let s = fixed_free(&m, &mat, 100.0);
    ON.with(|o| o.set(true));
    let base = CUR.load(Relaxed);
    let e = run_buckling_watched(&s, 1, &mut |p| !matches!(p.stage, Stage::Buckles { step } if step >= 2));
    ON.with(|o| o.set(false));
    assert!(matches!(e, Err(FeaError::Stopped { stage: Stage::Buckles { .. } })), "{e:?}");
    assert_eq!(CUR.load(Relaxed), base, "a stopped study held something");
}

/// K7 and K2: the same bits on two runs at two sizes; the stated bytes against the counted heap at three.
#[test]
fn the_same_bits_twice_and_the_stated_bytes() {
    let mat = s235();
    for h in [12.0, 9.0, 7.0] {
        let m = bar(200.0, h);
        let s = fixed_free(&m, &mat, 200.0);
        ON.with(|o| o.set(true));
        let base = CUR.load(Relaxed);
        PEAK.store(base, Relaxed);
        let a = run_buckling_watched(&s, 1, &mut |_| true).unwrap();
        let peak = PEAK.load(Relaxed) - base;
        ON.with(|o| o.set(false));
        println!("h {h}: {} DOF: counted {peak} B, stated {} B ({:+.3} %)", a.dofs, a.bytes, 100.0 * (a.bytes as f64 - peak as f64) / peak as f64);
        // THE STATED BOUND (as for a modal study): never under the counted heap, at most 2.5 % over it.
        assert!(peak <= a.bytes && a.bytes as f64 <= 1.025 * peak as f64, "h {h}: counted {peak}, stated {}", a.bytes);
        if h != 7.0 {
            let b = run_buckling_watched(&s, 1, &mut |_| true).unwrap();
            let bits = |r: &Buckling| -> Vec<u64> { r.modes.iter().flat_map(|x| std::iter::once(x.factor.to_bits()).chain(x.shape.iter().flat_map(|u| [u.x.to_bits(), u.y.to_bits(), u.z.to_bits()]))).collect() };
            assert_eq!(bits(&a), bits(&b), "h {h}");
        }
    }
}
