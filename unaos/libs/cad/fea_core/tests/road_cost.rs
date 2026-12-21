// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEAROUNDHOLE (LEDGER SR1407): `Road::Auto` chooses by COST as well as bytes, and IC(0) retries with a diagonal shift.
//!
//! * THE BOUNDARY through two real studies either side of [`ENVELOPE_FLOPS`] (FEA-SCALE SR1470 moved it from 2e9 to 7e8
//!   multiply-adds, re-derived against smoothed aggregation at the constant; the pinned meshes moved with it from h 3.1 /
//!   3.05): the plain cantilever (10 x 10 x 100, swept) at h 3.8 plans 6.83e8 and Auto takes the envelope; at h 3.7 it
//!   plans 7.05e8 and Auto takes PCG; the same h 3.7 study forced onto the envelope
//!   agrees with Auto's PCG answer within the balance tolerance (strain energy, relative) and states its cost BEFORE the
//!   factor starts (`Progress::work`, in words). The exact boundary (inclusive, one ulp past it) is the pure
//!   `choose_road` unit test.
//! * THE SHIFT on the SR1349 lug (tests/bearing.rs's mesh at h 5, 4 per quarter turn): unshifted IC(0) breaks down there
//!   (measured: a pivot −1.73e6 at row 1472); PCG with IC(0) now factors it at alpha 1e-3 ([`IC0_SHIFTS`]), reports the
//!   shift in `Cost::shift`, and agrees with the envelope. A study whose factor holds unshifted reports shift 0.

mod bench;

use std::f64::consts::PI;

use bench::{T, circle, extrude_sized, hole_at, iso_fixture, lines, mesh, name_where, rect};
use fea_core::{BALANCE_REL, ENVELOPE_FLOPS, IC0_SHIFTS, Load, Precond, Road, Stage, Study, StudyResult, Support, VolMesh, run, run_watched};
use geom_core::Vec3;
use sketch_core::Profile;

fn cantilever<'a>(m: &'a VolMesh, mat: &'a material_core::Material, road: Road) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    s.road = road;
    s
}

/// The study run with a watch that records the envelope plan's work (the first `Factoring` progress) and its words.
fn watched(s: &Study) -> (StudyResult, Option<f64>, Option<String>) {
    let (mut work, mut words) = (None, None);
    let r = run_watched(s, &mut |p| {
        if p.stage == Stage::Factoring && work.is_none() {
            work = p.work;
            words = Some(p.words());
        }
        true
    })
    .unwrap();
    (r, work, words)
}

fn max_rel(a: &StudyResult, b: &StudyResult) -> f64 {
    let um = a.displacement.iter().fold(0.0f64, |m, v| m.max(v.mag()));
    a.displacement.iter().zip(&b.displacement).fold(0.0f64, |m, (x, y)| m.max((*x - *y).mag())) / um
}

#[test]
fn auto_takes_the_envelope_just_under_the_cost_and_pcg_just_over_and_they_agree() {
    let mat = iso_fixture();
    let under = mesh(&rect(10.0, 10.0), 100.0, 3.8);
    let (r, work, _) = watched(&cantilever(&under, &mat, Road::Auto));
    let w_under = work.expect("the envelope road states its plan");
    println!("h 3.8: DOF {}, plan {w_under:.4e} multiply-adds (ENVELOPE_FLOPS {ENVELOPE_FLOPS:.1e}): road {:?}", r.cost.dofs, r.cost.road);
    assert!(w_under <= ENVELOPE_FLOPS && w_under > 0.8 * ENVELOPE_FLOPS, "just under: {w_under:.4e}");
    assert_eq!(r.cost.road, Road::Envelope);

    let over = mesh(&rect(10.0, 10.0), 100.0, 3.7);
    let (auto, work, _) = watched(&cantilever(&over, &mat, Road::Auto));
    assert_eq!(work, None, "Auto past the cost never starts the factor");
    assert_eq!((auto.cost.road, auto.cost.precond, auto.cost.shift), (Road::Pcg, Some(Precond::Sa), 0.0), "PCG with the default, smoothed aggregation (SR1470)");
    let (forced, work, words) = watched(&cantilever(&over, &mat, Road::Envelope));
    let w_over = work.expect("the forced envelope states its plan before the factor");
    let words = words.unwrap();
    println!("h 3.7: DOF {}, plan {w_over:.4e}: Auto took {:?} ({} iterations); forced: {words}", auto.cost.dofs, auto.cost.road, auto.cost.iterations);
    assert!(w_over > ENVELOPE_FLOPS && w_over < 1.2 * ENVELOPE_FLOPS, "just over: {w_over:.4e}");
    assert!(words.contains("multiply-adds: seconds"), "SR1470: the words keep their own scale (WORK_SECONDS 2e9): {words}");
    let de = (auto.energy - forced.energy).abs() / forced.energy;
    let du = max_rel(&forced, &auto);
    println!("h 3.7: |energy_pcg - energy_env| / energy_env = {de:.3e}; max |u_pcg - u_env| / max |u_env| = {du:.3e}");
    assert!(de <= BALANCE_REL, "the two answers agree within the balance tolerance: {de:.3e}");
    assert!(auto.balance.force_rel <= BALANCE_REL && forced.balance.force_rel <= BALANCE_REL);
}

/// The SR1349 lug (tests/bearing.rs): 60 x 20 x 2, a hole d 10 at (10, 10), the far end fixed, 2,000 N through the pin.
fn lug_study<'a>(m: &'a VolMesh, mat: &'a material_core::Material, road: Road, pre: Precond) -> Study<'a> {
    let hole = hole_at(m, 10.0, 10.0, 5.0);
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.x == 60.0) }];
    s.loads = vec![Load::Bearing { face: hole, total: Vec3::new(-2000.0, 0.0, 0.0) }];
    s.road = road;
    s.precond = pre;
    s
}

#[test]
fn ic0_on_the_sr1349_lug_retries_with_a_shift_and_says_so() {
    let mat = iso_fixture();
    let lug = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![circle(10.0, 10.0, 5.0, -2.0 * PI, 4)] };
    let m = extrude_sized(&lug, 2.0, 5.0, Some(4));
    let env = run(&lug_study(&m, &mat, Road::Envelope, Precond::Ic0)).unwrap();
    let pcg = run(&lug_study(&m, &mat, Road::Pcg, Precond::Ic0)).unwrap();
    let x = max_rel(&env, &pcg);
    println!("lug h 5: IC(0) shift {} ({} iterations), max |u_pcg - u_env| / max |u_env| = {x:.3e}", pcg.cost.shift, pcg.cost.iterations);
    assert_eq!(IC0_SHIFTS[0], 0.0, "the unshifted factor is tried first");
    assert_eq!(pcg.cost.shift, 1e-3, "the first shift that holds on this lug");
    assert!(x <= 5e-9, "the shifted preconditioner changes the road, not the answer: {x:.3e}");
    // A factor that holds unshifted reports 0.
    let bar = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let plain = run(&cantilever(&bar, &mat, Road::Pcg)).unwrap();
    assert_eq!(plain.cost.shift, 0.0);
}
