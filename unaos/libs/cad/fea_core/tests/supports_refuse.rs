// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): (h) every new refusal of a support by name, never a wrong number and never a panic,
//! each printing its Display line (the words a face shows); and the legal case the arc opens: a study whose only
//! load is a prescribed motion.

mod bench;

use bench::{T, cone_face, cone_ring, extrude_sized, hole_at, iso_fixture, mesh, name_where, rect, two_hole_plate};
use fea_core::{FeaError, Load, Study, Support, free_modes, run};
use geom_core::Vec3;

fn show(what: &str, e: &FeaError) {
    println!("{}: {}", what, e);
}

#[test]
fn every_new_support_refusal_names_what_and_where() {
    let mat = iso_fixture();
    let plate = extrude_sized(&two_hole_plate(), 5.0, 5.0, Some(4));
    let cap = name_where(&plate, |x| x.z == 0.0);
    let end = name_where(&plate, |x| (x.x - 80.0).abs() <= 1e-9);
    let h1 = hole_at(&plate, 15.0, 15.0, 5.0);
    let h2 = hole_at(&plate, 45.0, 15.0, 5.0);
    let study = |sup: Vec<Support>, loads: Vec<Load>| {
        let mut s = Study::new(&plate, &mat, T);
        s.supports = sup;
        s.loads = loads;
        s
    };
    let force = vec![Load::Force { face: end.clone(), total: Vec3::new(0.0, -100.0, 0.0) }];
    // A cylinder support on a plane.
    let e = run(&study(vec![Support::Cylinder { face: cap.clone(), radial: true, axial: true, tangential: true }], force.clone())).unwrap_err();
    show("Cylinder on a plane", &e);
    assert_eq!(e, FeaError::NotCylindrical { face: cap.clone(), item: "support", index: 0, deviation: f64::INFINITY });
    // A moved cylinder on a plane.
    let e = free_modes(&study(vec![Support::CylinderMoved { face: cap.clone(), radial: true, tangential: false, by: Vec3::ZERO }], vec![])).unwrap_err();
    assert!(matches!(e, FeaError::NotCylindrical { item: "support", index: 0, .. }));
    // A cylinder support on the cone.
    let ring = cone_ring(5.0);
    let cone = cone_face(&ring);
    let mut s = Study::new(&ring, &mat, T);
    s.supports = vec![Support::Cylinder { face: cone.clone(), radial: true, axial: false, tangential: false }];
    let e = free_modes(&s).unwrap_err();
    show("Cylinder on the cone", &e);
    assert!(matches!(e, FeaError::NotCylindrical { face: name, deviation, .. } if name == cone && deviation > 0.5 && deviation.is_finite()));
    // A moved cylinder slid off its axis.
    let e = free_modes(&study(vec![Support::CylinderMoved { face: h1.clone(), radial: true, tangential: false, by: Vec3::new(0.1, 0.0, 0.1) }], vec![]))
        .unwrap_err();
    show("CylinderMoved off its axis", &e);
    match e {
        FeaError::MovedOffAxis { support: 0, angle } => assert!((angle - std::f64::consts::FRAC_PI_4).abs() <= 1e-12, "{angle}"),
        other => panic!("{other:?}"),
    }
    // A moved point moving along an axis it does not hold.
    let e = free_modes(&study(vec![Support::PointMoved { at: Vec3::ZERO, axes: [true, false, false], by: Vec3::new(0.0, 0.1, 0.0) }], vec![]))
        .unwrap_err();
    show("PointMoved on a free axis", &e);
    assert_eq!(e, FeaError::MovedFree { support: 0, axis: 1 });
    // A non-finite displacement.
    let e = free_modes(&study(vec![Support::Moved { face: end.clone(), by: Vec3::new(f64::NAN, 0.0, 0.0) }], vec![])).unwrap_err();
    show("Moved by NaN", &e);
    assert_eq!(e, FeaError::NonFinite { what: "support", index: 0 });
    // A load on a pinned face, and on a moved face.
    let e = run(&study(vec![Support::Cylinder { face: h1.clone(), radial: true, axial: true, tangential: true }], vec![Load::Pressure { face: h1.clone(), p: 1.0 }]))
        .unwrap_err();
    show("load on a pin", &e);
    assert_eq!(e, FeaError::LoadOnSupport { load: 0, support: 0, face: h1.clone() });
    let e = run(&study(vec![Support::Moved { face: end.clone(), by: Vec3::new(0.0, 0.0, 0.1) }], force.clone())).unwrap_err();
    assert_eq!(e, FeaError::LoadOnSupport { load: 0, support: 0, face: end.clone() });
    // NoLoad: a moved support that does not move, and no load.
    let e = run(&study(vec![Support::Cylinder { face: h1.clone(), radial: true, axial: true, tangential: true }, Support::Moved { face: h2.clone(), by: Vec3::ZERO }], vec![]))
        .unwrap_err();
    show("Moved by zero, no load", &e);
    assert_eq!(e, FeaError::NoLoad);
    // ... and the legal case: the same study with the second hole slid 0.01 mm along its axis runs, with no load.
    let r = run(&study(
        vec![
            Support::Cylinder { face: h1.clone(), radial: true, axial: true, tangential: true },
            Support::CylinderMoved { face: h2.clone(), radial: true, tangential: false, by: Vec3::new(0.0, 0.0, 0.01) },
        ],
        vec![],
    ))
    .unwrap();
    println!(
        "hole 2 slid 0.01 mm along z, no load: reactions {:?} / {:?}, energy {:.6e}, work supports {:.6e}",
        r.reactions[0].force, r.reactions[1].force, r.energy, r.work.supports
    );
    assert!(r.reactions[1].force.z > 0.0 && (r.reactions[0].force + r.reactions[1].force).mag() <= fea_core::BALANCE_REL * r.reactions[1].force.mag() * 10.0);
    assert!((r.energy - 0.5 * r.work.supports).abs() <= 1e-9 * r.energy);

    // Two supports prescribing different displacements at shared nodes: the bar's x = 0 roller and its tip moved in x.
    let bar = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let mut s = Study::new(&bar, &mat, T);
    s.supports = vec![
        Support::Roller { face: name_where(&bar, |x| x.x == 0.0) },
        Support::Moved { face: name_where(&bar, |x| x.z == 100.0), by: Vec3::new(0.1, 0.0, 0.0) },
    ];
    let e = free_modes(&s).unwrap_err();
    show("Moved beside a roller", &e);
    match e {
        FeaError::SupportsConflict { support: 1, other: 0, gap, node } => {
            assert!((gap - 0.1).abs() <= 1e-15, "{gap}");
            assert_eq!(bar.nodes[node].x, 0.0);
            assert_eq!(bar.nodes[node].z, 100.0);
        }
        other => panic!("{other:?}"),
    }
    // The same pair moving along z agrees on x (both zero): no conflict.
    s.supports[1] = Support::Moved { face: name_where(&bar, |x| x.z == 100.0), by: Vec3::new(0.0, 0.0, 0.1) };
    assert!(free_modes(&s).is_ok());
}
