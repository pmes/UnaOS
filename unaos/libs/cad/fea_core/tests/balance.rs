// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTATIC (LEDGER SR1333): the reactions, THE BALANCE CHECK and the energy.
//!
//! * The balance sees only the rigid-body projection of the solve's residual: a PCG stop of 1e-3 leaves a free residual
//!   whose sum is far past 1e-9, and the study refuses Unbalanced rather than returning that field.
//! * Clapeyron's theorem (linear elasticity, zero support displacements): the strain energy ½ uᵀ K u equals half the
//!   work of the loads, ½ fᵀ u; for a uniform traction fᵀ u = P · (the area-weighted mean displacement of the face).
//! * A roller's reaction is purely along its normal (reactions are projected onto each node's held directions); the
//!   reactions per support sum to the total.
//! * The factor of safety carries material_core's StrengthNote line and the recalled flag: a printed part on a material
//!   with an ultimate strength only uses the max-principal criterion and says "printed: no interlayer data, factor of
//!   safety is an upper bound".

mod bench;

use bench::{T, brittle_fixture, face_mean, iso_fixture, mesh, name_where, rect, timed};
use fea_core::{Criterion, FeaError, Load, Road, Study, Support, run};
use geom_core::Vec3;
use material_core::Process;

#[test]
fn a_loose_pcg_stop_is_refused_unbalanced() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    s.road = Road::Pcg;
    s.pcg_rel_tol = 1e-3;
    let e = run(&s).unwrap_err();
    println!("pcg stop 1e-3: {}", e);
    match e {
        FeaError::Unbalanced { force_rel, moment_rel, tolerance } => {
            assert_eq!(tolerance, fea_core::BALANCE_REL);
            assert!(force_rel > tolerance || moment_rel > tolerance);
        }
        other => panic!("{:?}", other),
    }
}

#[test]
fn energy_is_half_the_work_and_reactions_add_up() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let tip = name_where(&m, |x| x.z == 100.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: tip.clone(), total: Vec3::new(0.0, -100.0, 0.0) }];
    let (r, _) = timed("clapeyron h 5", &s);
    let work = 0.5 * Vec3::new(0.0, -100.0, 0.0).dot(face_mean(&m, &tip, &r));
    let rel = (r.energy / work - 1.0).abs();
    println!("strain energy {:.12e} N mm, half the work {:.12e} N mm, rel {:.2e}", r.energy, work, rel);
    assert!(rel <= PIN_CLAPEYRON);
    let total = r.reactions.iter().fold(Vec3::ZERO, |a, x| a + x.force);
    assert_eq!(total, r.balance.reaction_force);
    assert!((r.balance.reaction_force + r.balance.applied_force).mag() <= fea_core::BALANCE_REL * 100.0);
}

#[test]
fn a_roller_reaction_is_normal_and_a_printed_part_says_so() {
    let mat = brittle_fixture();
    let m = mesh(&rect(10.0, 10.0), 20.0, 5.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![
        Support::Point { at: Vec3::ZERO, axes: [true, true, false] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, false] },
        Support::Roller { face: name_where(&m, |x| x.z == 0.0) },
    ];
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 20.0), total: Vec3::new(0.0, 0.0, 100.0) }];
    s.process = Process::Printed { infill: 1.0 };
    let (r, _) = timed("roller reaction", &s);
    let roller = r.reactions[2].force;
    println!("roller reaction {:?}; points {:?} {:?}", roller, r.reactions[0].force, r.reactions[1].force);
    assert_eq!((roller.x, roller.y), (0.0, 0.0));
    assert!((roller.z + 100.0).abs() <= 1e-9 * 100.0);
    let sf = r.safety.as_ref().unwrap();
    println!("safety: {:?} {:?} note {:?} recalled {}", sf.criterion, sf.factor, sf.note, sf.recalled);
    assert_eq!(sf.criterion, Criterion::MaxPrincipal);
    assert_eq!(sf.note.as_deref(), Some("printed: no interlayer data, factor of safety is an upper bound"));
    assert!(sf.recalled && r.recalled);
    // Uniaxial 1 MPa tension: s1 = 1 MPa, the factor 50 / 1.
    assert!((sf.factor.unwrap() - 50.0).abs() <= 1e-6);
}

/// Measured 1.6e-11 (printed above), pinned with margin.
const PIN_CLAPEYRON: f64 = 1e-10;
