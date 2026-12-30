// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-KINDS (SR1492): NATURAL FREQUENCIES through the product path (`run_modal_watched`), at sizes the unoptimised
//! profile runs (10k DOF or less). The closed forms are each checked within a stated tolerance with its reason:
//!
//! * THE CANTILEVER (10 x 10 x 200, z = 0 fixed, h 5, steel-s235 read in its PUBLISHED units, 7850 kg/m³ and 210000
//!   MPa): the first bending pair against Euler-Bernoulli (β L = 1.8751), the second pair (4.6941); a 1e3 or 31.6 x unit
//!   slip in the density or the frequency cannot pass (FEA-KINDS K5).
//! * THE FREE BAR (10 x 10 x 100, no support): six free motions SAID (not frequencies), the first axial mode against
//!   Rayleigh-Love (lateral inertia: ½ ν² (π r_p / L)², r_p² = b² / 6).
//! * THE ZERO THRESHOLD (K4): the free bar's rigid motions against a nearly free rod's real first mode.
//! * THE BOUND: on straight meshes a finer mesh never raises a frequency.
//! * The pair, the effective masses, the refusals, the stop, the bits, the bytes.

mod bench;
use bench::{T, circle, extrude_sized, iso_fixture, name_where, rect, s235};
use fea_core::kinds::{Kind, MODES_MAX, ZERO_REL, modal_lines};
use fea_core::{FeaError, Modal, Stage, Study, Support, VolMesh, run_modal_watched};
use material_core::{Field, MaterialError};
use sketch_core::Profile;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f64::consts::PI;
use std::time::Instant;

struct Counting;
thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    // HEAP-PER-THREAD (SR1978): each thread's own. Two tests count here, and one count for both had the other's heap in it. The product starts no thread.
    static CUR: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}
// SAFETY: forwards to the system allocator unchanged; the counters are this thread's cells, which allocate nothing.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() && ON.with(|o| o.get()) {
            let c = CUR.get().wrapping_add(l.size());
            CUR.set(c);
            PEAK.set(PEAK.get().max(c));
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        if ON.with(|o| o.get()) {
            CUR.set(CUR.get().wrapping_sub(l.size()));
        }
    }
}
#[global_allocator]
static A: Counting = Counting;

/// Published, written here independently of material_core's conversion: 7850 kg/m³ is 7.85e-9 t/mm³.
const RHO_S235: f64 = 7850.0 * 1e-12;
const E_S235: f64 = 210000.0;
const NU: f64 = 0.3;

fn bar(l: f64, b: f64, h: f64) -> VolMesh {
    extrude_sized(&rect(b, b), l, h, None)
}

fn modal(s: &Study, modes: usize) -> Modal {
    let t = Instant::now();
    let m = run_modal_watched(s, modes, &mut |_| true).unwrap_or_else(|e| panic!("{e}"));
    println!(
        "{} DOF: {} iterations, {:.2} s, {} bytes; {:?} Hz",
        m.dofs,
        m.iterations,
        t.elapsed().as_secs_f64(),
        m.bytes,
        m.modes.iter().map(|x| x.hz).collect::<Vec<_>>()
    );
    m
}

fn cantilever<'a>(m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.kind = Kind::Modal { modes: 4 };
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s
}

/// Euler-Bernoulli: f = (β L)² / (2 π L²) √(E I / ρ A), square section b.
fn eb(bl: f64, l: f64, b: f64) -> f64 {
    bl * bl / (2.0 * PI * l * l) * (E_S235 * b * b / 12.0 / RHO_S235).sqrt()
}

#[test]
fn the_cantilever_in_published_units_against_beam_theory() {
    let mat = s235();
    let m = bar(200.0, 10.0, 5.0);
    let r = modal(&cantilever(&m, &mat), 4);
    assert_eq!(r.free_count, 0);
    let rho = r.masses[0].density.value;
    assert!((rho - RHO_S235).abs() <= 1e-12 * RHO_S235, "density {rho} t/mm³");
    let (f1, f2) = (eb(1.875104069, 200.0, 10.0), eb(4.694091133, 200.0, 10.0));
    for j in 0..2 {
        let e = (r.modes[j].hz - f1) / f1;
        println!("mode {}: {:.4} Hz against Euler-Bernoulli {f1:.4} Hz: {:+.3} %", j + 1, r.modes[j].hz, 100.0 * e);
        // L/b 20: shear and rotary inertia lower it (Timoshenko about -0.25 %), the 3D clamp raises it; h 5 adds +0.1 %.
        assert!(e.abs() <= 0.01, "mode {}: {:+.3} %", j + 1, 100.0 * e);
    }
    for j in 2..4 {
        let e = (r.modes[j].hz - f2) / f2;
        println!("mode {}: {:.4} Hz against Euler-Bernoulli {f2:.4} Hz: {:+.3} %", j + 1, r.modes[j].hz, 100.0 * e);
        // The second pair at L/b 20: Timoshenko about -1.5 %.
        assert!(e.abs() <= 0.03, "mode {}: {:+.3} %", j + 1, 100.0 * e);
    }
    // The pairs are pairs.
    assert_eq!(r.groups, vec![(0, 2), (2, 2)]);
    let lines = modal_lines(&r);
    println!("{lines:#?}");
    assert!(lines.iter().any(|l| l.starts_with("modes 1-2: ") && l.contains(" Hz") && l.contains("a pair")), "{lines:?}");
    // The pair together moves about 61 % of the mass in x and y (Euler-Bernoulli 61.3 %).
    let (sx, sy): (f64, f64) = (r.modes[0].mass[0] + r.modes[1].mass[0], r.modes[0].mass[1] + r.modes[1].mass[1]);
    println!("pair 1 effective mass: x {sx:.4} y {sy:.4}");
    assert!((sx - 0.613).abs() <= 0.02 && (sy - 0.613).abs() <= 0.02, "x {sx} y {sy}");
    assert!(r.straight);
    assert!(lines.iter().any(|l| l.starts_with("undamped, linear, small motion; not yet:")));
}

/// steel-a36 states its density in lb/ft³ (490): the same bar rings in proportion √(E/ρ) to s235's.
#[test]
fn a_density_published_in_pounds_per_cubic_foot() {
    let a36 = material_core::Library::builtin().get("steel-a36").unwrap().clone();
    let rho = a36.density().unwrap().value;
    // 490 lb/ft³ = 490 × 0.45359237 / 0.3048³ kg/m³ = 7849.05 kg/m³.
    assert!((rho - 7849.05e-12).abs() <= 1e-3 * 7849.05e-12, "{rho}");
}

#[test]
fn the_free_bar_says_six_free_motions_and_rings_axially() {
    let mat = s235();
    let m = bar(100.0, 10.0, 5.0);
    let mut s = Study::new(&m, &mat, T);
    s.kind = Kind::Modal { modes: 8 };
    let r = modal(&s, 8);
    assert_eq!(r.free_count, 6);
    assert_eq!(r.zero, 0);
    let lines = modal_lines(&r);
    assert!(lines[0].starts_with("it is not held: it can move 6 ways without bending (0 Hz"), "{}", lines[0]);
    let fa = 1.0 / 200.0 * (E_S235 / RHO_S235).sqrt();
    let frl = fa * (1.0 - 0.5 * NU * NU * PI * PI * (100.0 / 6.0) / (100.0 * 100.0));
    let axial = r
        .modes
        .iter()
        .find(|x| {
            let (z, t): (f64, f64) = x.shape.iter().fold((0.0, 0.0), |(z, t), u| (z + u.z.abs(), t + u.x.abs() + u.y.abs()));
            z > 2.0 * t
        })
        .expect("an axial mode among the 8");
    let e = (axial.hz - frl) / frl;
    println!("axial {:.3} Hz against Rayleigh-Love {frl:.3} Hz: {:+.4} %", axial.hz, 100.0 * e);
    // Measured -0.0004 % at h 2.5 (the prototype); h 5 adds discretisation.
    assert!(e.abs() <= 1e-3, "{:+.4} %", 100.0 * e);
    // K4: the rigid motions, NOT deflated, against the threshold: a translation's quotient rᵀ K r / ρ V.
    let d = fea_core::constitutive(&mat, None).unwrap();
    let cells: Vec<usize> = m.tets.iter().flat_map(|t| t[..10].iter().map(|&i| i as usize)).collect();
    let k = fea_core::assemble(fea_core::Order::T10, &m.nodes, &cells, &d, T, usize::MAX).unwrap().k;
    let mut worst: f64 = 0.0;
    for dir in 0..3 {
        let rv: Vec<f64> = (0..k.n()).map(|i| if i % 3 == dir { 1.0 } else { 0.0 }).collect();
        let mut kr = vec![0.0; k.n()];
        k.mul(&rv, &mut kr).unwrap();
        let q = rv.iter().zip(&kr).map(|(a, b)| a * b).sum::<f64>().abs() / r.mass_total;
        worst = worst.max(q / r.scale);
    }
    let first = r.modes[0].lambda / r.scale;
    println!("K4: scale {:.3e} 1/s²; rigid quotient / scale {worst:.1e}; first elastic / scale {first:.1e}; ZERO_REL {ZERO_REL:.0e}", r.scale);
    assert!(worst < ZERO_REL * 1e-2 && first > ZERO_REL * 1e2, "rigid {worst:.1e}, first {first:.1e}");
}

/// K4: a nearly free part (a 1 x 1 x 100 rod held at one end face): its first mode is real and very low, and is reported
/// in Hz, not called a free motion.
#[test]
fn a_nearly_free_parts_low_mode_is_a_frequency() {
    let mat = s235();
    let m = bar(100.0, 1.0, 1.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    let r = modal(&s, 2);
    let f1 = (1.875104069f64).powi(2) / (2.0 * PI * 1e4) * (E_S235 / 12.0 / RHO_S235).sqrt();
    let rel = r.modes[0].lambda / r.scale;
    println!("rod: first {:.3} Hz (Euler-Bernoulli {f1:.3}); lambda / scale {rel:.1e}", r.modes[0].hz);
    assert_eq!(r.zero, 0);
    assert!(rel > ZERO_REL * 1e2);
    // One element across: stiff in bending; within 5 % of the beam.
    assert!((r.modes[0].hz - f1).abs() <= 0.05 * f1);
}

/// THE BOUND: straight meshes, h 10 then h 6: every frequency comes down (or stays). A curved mesh is not claimed.
#[test]
fn refinement_only_brings_a_frequency_down() {
    let mat = s235();
    let (m10, m5) = (bar(200.0, 10.0, 10.0), bar(200.0, 10.0, 6.0));
    let (a, b) = (modal(&cantilever(&m10, &mat), 4), modal(&cantilever(&m5, &mat), 4));
    assert!(a.straight && b.straight);
    for j in 0..4 {
        assert!(b.modes[j].hz <= a.modes[j].hz * (1.0 + 1e-9), "mode {}: {} then {}", j + 1, a.modes[j].hz, b.modes[j].hz);
    }
    let round = extrude_sized(&Profile { outer: circle(0.0, 0.0, 5.0, 2.0 * PI, 1), holes: vec![] }, 50.0, 5.0, Some(4));
    let mut s = Study::new(&round, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&round, |x| x.z == 0.0) }];
    let r = modal(&s, 2);
    assert!(!r.straight, "a curved mesh claims no bound");
    assert!(!fea_core::kinds::mode_lines(&r, 0).iter().any(|l| l.contains("can only come down")));
    assert!(fea_core::kinds::mode_lines(&b, 0).iter().any(|l| l == "this frequency can only come down as the mesh is refined"));
}

#[test]
fn refusals_by_name() {
    let m = bar(100.0, 10.0, 10.0);
    let iso = iso_fixture();
    let mut s = Study::new(&m, &iso, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    assert_eq!(
        run_modal_watched(&s, 2, &mut |_| true).err(),
        Some(FeaError::Material(MaterialError::MaterialField { id: "iso-benchmark".into(), field: Field::Density }))
    );
    let mat = s235();
    let s = cantilever(&m, &mat);
    assert_eq!(run_modal_watched(&s, 0, &mut |_| true).err(), Some(FeaError::Modes { asked: 0, max: MODES_MAX }));
    assert_eq!(run_modal_watched(&s, MODES_MAX + 1, &mut |_| true).err(), Some(FeaError::Modes { asked: 21, max: 20 }));
}

#[test]
fn a_stop_holds_nothing() {
    let mat = s235();
    let m = bar(200.0, 10.0, 10.0);
    let s = cantilever(&m, &mat);
    ON.with(|o| o.set(true));
    let base = CUR.get();
    let mut step1 = false;
    let e = run_modal_watched(&s, 4, &mut |p| {
        if p.stage == (Stage::Modes { step: 1 }) {
            ON.with(|o| o.set(false));
            step1 = p.words() == "finding the mode shapes: step 1";
            ON.with(|o| o.set(true));
        }
        !matches!(p.stage, Stage::Modes { step } if step >= 2)
    });
    ON.with(|o| o.set(false));
    assert!(matches!(e, Err(FeaError::Stopped { stage: Stage::Modes { .. } })), "{e:?}");
    assert_eq!(CUR.get(), base, "a stopped study held something");
    assert!(step1, "the progress says its step");
}

/// K7: the same bits on two runs, at two sizes.
#[test]
fn the_same_bits_twice() {
    let mat = s235();
    for h in [10.0, 6.0] {
        let m = bar(200.0, 10.0, h);
        let s = cantilever(&m, &mat);
        let (a, b) = (modal(&s, 4), modal(&s, 4));
        let bits = |r: &Modal| -> Vec<u64> { r.modes.iter().flat_map(|x| std::iter::once(x.hz.to_bits()).chain(x.shape.iter().flat_map(|u| [u.x.to_bits(), u.y.to_bits(), u.z.to_bits()]))).collect() };
        assert_eq!(bits(&a), bits(&b), "h {h}");
    }
}

/// K2: the bytes the result states against the counted heap, at three sizes; one byte short refuses for size.
#[test]
fn the_stated_bytes_are_the_counted_heap() {
    let mat = s235();
    for h in [12.0, 9.0, 7.0] {
        let m = bar(200.0, 10.0, h);
        let s = cantilever(&m, &mat);
        ON.with(|o| o.set(true));
        let base = CUR.get();
        PEAK.set(base);
        let r = run_modal_watched(&s, 4, &mut |_| true).unwrap();
        let peak = PEAK.get() - base;
        ON.with(|o| o.set(false));
        println!("h {h}: {} DOF: counted {peak} B, stated {} B ({:+.3} %)", r.dofs, r.bytes, 100.0 * (r.bytes as f64 - peak as f64) / peak as f64);
        // THE STATED BOUND: the figure is never under the counted heap and at most 3 % over it (measured +1.4 to +2.1 %:
        // the stage figures count whole matrices at their final sizes beside each other). FEA-KINDS-PROFILE (SR1501): Mc
        // keeps the mass's own pattern, a third of K's, so the heap is smaller while the over-statement is the same bytes
        // (67,552 B at 1,365 DOF before and after): +2.21 % became +2.59 % there, and the pin moved from 2.5 % to 3 %.
        assert!(peak <= r.bytes && r.bytes as f64 <= 1.03 * peak as f64, "h {h}: counted {peak}, stated {}", r.bytes);
        if h == 12.0 {
            // SR1501: Mc on the mass's own pattern (2,674,125 B stated here; 3,120,141 B with Mc on K's block pattern).
            assert!(r.bytes < 2_800_000, "h {h}: Mc is on K's block pattern again: stated {}", r.bytes);
            let mut short = cantilever(&m, &mat);
            short.budget = r.bytes - 1;
            assert!(matches!(run_modal_watched(&short, 4, &mut |_| true), Err(FeaError::TooLarge { .. })), "h {h}");
        }
    }
}
