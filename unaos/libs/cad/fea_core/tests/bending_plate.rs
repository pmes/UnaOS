// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-SCALE SR1470 (C7, ruling (a) F2 / F3): THE BENDING PLATE today's product refused on both roads now solves, on the
//! product path, AT THE ROUNDING FLOOR, and its answer is checked, not only accepted.
//!
//! The plate: 120 x 60 x 2 (thickness / span 1/60), x = 0 fixed, 50 N down on the x = 120 face, the benchmark iso
//! material (E 200 GPa, nu 0.3), h 6 (15,894 DOF). Before SR1470: PCG + IC(0) NotConverged after 63,576 iterations
//! (stalled at 8.3e-8), the envelope's answer Unbalanced 5.5e-9. Its true residual cannot go below about 4e-8 on any
//! road (the floor table at geom_core `FLOOR_K`).
//!
//! THE CHECKS (F3): the tip deflection lies inside the closed-form bracket (a beam P L^3 / 3 E I = 3.600 mm; the wide
//! plate's plane strain, times 1 - nu^2: 3.276 mm), and is the same to seven digits on the two roads (smoothed
//! aggregation, the direct envelope) and to six across PCG stops from 1e-6 down to the floor; PeakTrust is computed
//! exactly as for any result and says the same on both roads. The floor sentence (F2) is said on this study and on no
//! study that met the tolerance.

mod bench;
use bench::{T, extrude_sized, face_mean, iso_fixture, lines, mesh, name_where, rect};
use fea_core::{Companion, Level, Load, Precond, Road, Study, StudyResult, Support, Unchecked, VolMesh, peak_trust, run};
use geom_core::Vec3;
use sketch_core::Profile;

fn plate<'a>(m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.x == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.x == 120.0), total: Vec3::new(0.0, 0.0, -50.0) }];
    s
}

fn tip(m: &VolMesh, r: &StudyResult) -> f64 {
    -face_mean(m, &name_where(m, |x| x.x == 120.0), r).z
}

#[test]
fn bendingplate_solves_at_the_floor_and_its_answer_is_checked() {
    let mat = iso_fixture();
    let p = Profile { outer: lines(&[(0.0, 0.0), (120.0, 0.0), (120.0, 60.0), (0.0, 60.0)]), holes: vec![] };
    let m = &extrude_sized(&p, 2.0, 6.0, None);
    assert_eq!(3 * m.nodes.len(), 15_894);
    let s = plate(m, &mat);
    // The product path.
    let r = run(&s).expect("the bending plate solves");
    let f = r.cost.floor.expect("it stands at the rounding floor");
    let d = tip(m, &r);
    println!(
        "Auto: {} ({:?}, {} iterations); true residual {:.2e}, backward error {:.2e} (bound {:.2e}); forces balance {:.2e}; tip {d:.9} mm; energy {}",
        r.cost.road_words(),
        r.cost.precond,
        r.cost.iterations,
        f.residual,
        f.backward,
        f.bound,
        f.force_rel,
        r.energy
    );
    assert_eq!(f.bound, geom_core::linalg::FLOOR_K * f64::EPSILON);
    assert!(f.backward <= f.bound && f.residual > s.pcg_rel_tol, "met the floor, not the stop");
    assert_eq!(r.cost.floor_sentence().as_deref(), Some("solved as far as the arithmetic allows: the forces balance to 4 parts in a billion"));
    // The closed-form bracket.
    let (e, nu, load, l, b, t) = (200_000.0, 0.3, 50.0, 120.0, 60.0, 2.0);
    let beam = load * l * l * l / (3.0 * e * (b * t * t * t / 12.0));
    let wide = beam * (1.0 - nu * nu);
    println!("closed forms: beam {beam:.4} mm, wide plate {wide:.4} mm");
    assert!(wide < d && d < beam, "the tip {d} between {wide} and {beam}");
    // The other road: the direct envelope, at the floor too; the same answer to seven digits.
    let mut env = s.clone();
    env.road = Road::Envelope;
    let re = run(&env).expect("the direct road answers at the floor");
    let de = tip(m, &re);
    println!("envelope: {}; floor {:?}; tip {de:.9} mm; energy {}", re.cost.road_words(), re.cost.floor, re.energy);
    assert!(re.cost.floor.is_some());
    assert!((d - de).abs() / de <= 1e-7, "two roads: {d} {de}");
    assert!((r.energy - re.energy).abs() / re.energy <= 1e-7);
    // PCG stops from 1e-6 down: the tip to six digits (the balance at those stops is the stop's, not 1e-9).
    for tol in [1e-6, 1e-7] {
        let mut x = s.clone();
        x.road = Road::Pcg;
        x.precond = Precond::Sa;
        x.pcg_rel_tol = tol;
        x.balance_rel = 1.0;
        let rx = run(&x).unwrap();
        let dx = tip(m, &rx);
        println!("SA stop {tol:e}: {} iterations, residual {:.3e}, floor {:?}, tip {dx:.9} mm", rx.cost.iterations, rx.cost.residual, rx.cost.floor);
        assert!((dx - d).abs() / d <= 1e-6, "stop {tol:e}: {dx} against {d}");
        // The floor is said exactly when the stop was missed (at 1e-7 the first true residual is 1.009e-7, whose backward
        // error 8.8e-16 is already inside the bound: this plate's |K| |u| dwarfs |f|).
        assert_eq!(rx.cost.floor.is_some(), rx.cost.residual > tol, "stop {tol:e}: residual {:.3e}", rx.cost.residual);
    }
    // PeakTrust, computed exactly as for any result: the same sentences on both roads.
    let pa = peak_trust(Level { study: &s, result: &r }, Companion::Unchecked(Unchecked::Off));
    let pe = peak_trust(Level { study: &env, result: &re }, Companion::Unchecked(Unchecked::Off));
    println!("peak {:.4} MPa / {:.4} MPa: {:?}", pa.peak, pe.peak, pa.sentences());
    assert_eq!(pa.sentences(), pe.sentences());
    assert!((pa.peak - pe.peak).abs() / pe.peak <= 1e-6);
}

#[test]
fn bendingplate_a_study_that_meets_the_tolerance_says_no_floor() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    for road in [Road::Auto, Road::Pcg, Road::Envelope] {
        s.road = road;
        let r = run(&s).unwrap();
        assert_eq!((r.cost.floor, r.cost.floor_sentence()), (None, None), "{road:?}");
    }
}
