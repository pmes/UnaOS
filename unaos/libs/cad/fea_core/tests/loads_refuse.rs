// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): (h) every new refusal of a LOAD by name, each with its Display line: a bearing on a
//! face that is not a cylinder (a plane, the cone), a bearing pushing along its pin (`BearingAlongAxis`), a bearing on a
//! half-hole facing away from the force (`FaceSingular`), the new loads on a held face (`LoadOnSupport`) and non-finite
//! inputs (`NonFinite`); `bearing_pressure` refuses the same way.

mod bench;

use std::f64::consts::PI;

use bench::{T, cone_face, cone_ring, extrude_sized, iso_fixture, lines, name_where};
use fea_core::{FeaError, Load, Study, Support, bearing_pressure, free_modes, run};
use geom_core::{Arc2, Vec2, Vec3};
use sketch_core::{Edge, EntityId, Loop, Profile};

fn show(what: &str, e: &FeaError) {
    println!("{}: {}", what, e);
}

/// The lug of bearing.rs with its hole drawn as two half circles (two face Names): the right half (x > 10) and the
/// left half.
fn split_lug() -> Profile {
    let c = Vec2::new(10.0, 10.0);
    let right = Edge::Arc { arc: Arc2 { centre: c, radius: 5.0, start: PI / 2.0, sweep: -PI }, src: EntityId(4) };
    let left = Edge::Arc { arc: Arc2 { centre: c, radius: 5.0, start: -PI / 2.0, sweep: -PI }, src: EntityId(5) };
    Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![Loop { edges: vec![right, left], area: -25.0 * PI }] }
}

#[test]
fn every_new_load_refusal_names_what_and_where() {
    let mat = iso_fixture();
    let m = extrude_sized(&split_lug(), 2.0, 5.0, Some(4));
    let fixed = name_where(&m, |x| x.x == 60.0);
    let right = name_where(&m, |x| (((x.x - 10.0).powi(2) + (x.y - 10.0).powi(2)).sqrt() - 5.0).abs() <= 1e-9 && x.x >= 10.0 - 1e-9);
    let left = name_where(&m, |x| (((x.x - 10.0).powi(2) + (x.y - 10.0).powi(2)).sqrt() - 5.0).abs() <= 1e-9 && x.x <= 10.0 + 1e-9);
    let study = |sup: Vec<Support>, loads: Vec<Load>| {
        let mut s = Study::new(&m, &mat, T);
        s.supports = sup;
        s.loads = loads;
        s
    };
    let held = vec![Support::Fixed { face: fixed.clone() }];
    // The half facing away from the force: no area faces it.
    let e = run(&study(held.clone(), vec![Load::Bearing { face: right.clone(), total: Vec3::new(-1000.0, 0.0, 0.0) }])).unwrap_err();
    show("bearing on the half facing away", &e);
    assert_eq!(e, FeaError::FaceSingular { load: 0, face: right.clone() });
    assert_eq!(bearing_pressure(&m, &right, Vec3::new(-1000.0, 0.0, 0.0), T).unwrap_err(), FeaError::FaceSingular { load: 0, face: right.clone() });
    // The half facing it carries it, exactly.
    let r = run(&study(held.clone(), vec![Load::Bearing { face: left.clone(), total: Vec3::new(-1000.0, 0.0, 0.0) }])).unwrap();
    println!("bearing on the half facing the force: applied {:?}", r.balance.applied_force);
    assert!((r.balance.applied_force - Vec3::new(-1000.0, 0.0, 0.0)).mag() <= 1e-12 * 1000.0);
    // Along the axis: refused before any solve (free_modes runs the same checks).
    let e = free_modes(&study(held.clone(), vec![Load::Bearing { face: left.clone(), total: Vec3::new(-1000.0, 0.0, 10.0) }])).unwrap_err();
    show("bearing with an axial part", &e);
    assert_eq!(e, FeaError::BearingAlongAxis { load: 0, face: left.clone(), axial: 10.0 });
    // On a plane and on the cone.
    let cap = name_where(&m, |x| x.z == 0.0);
    let e = free_modes(&study(held.clone(), vec![Load::Bearing { face: cap.clone(), total: Vec3::new(-1000.0, 0.0, 0.0) }])).unwrap_err();
    show("bearing on a plane", &e);
    assert_eq!(e, FeaError::NotCylindrical { face: cap.clone(), item: "load", index: 0, deviation: f64::INFINITY });
    let ring = cone_ring(5.0);
    let cone = cone_face(&ring);
    let e = bearing_pressure(&ring, &cone, Vec3::new(1.0, 0.0, 0.0), T).unwrap_err();
    show("bearing_pressure on the cone", &e);
    assert!(matches!(e, FeaError::NotCylindrical { face: name, item: "load", index: 0, deviation } if name == cone && deviation > 0.5));
    // On a held face.
    let pinned = vec![Support::Fixed { face: fixed.clone() }, Support::Cylinder { face: left.clone(), radial: true, axial: false, tangential: false }];
    for (k, load) in [
        Load::Bearing { face: left.clone(), total: Vec3::new(-1.0, 0.0, 0.0) },
        Load::Remote { face: left.clone(), force: Vec3::new(-1.0, 0.0, 0.0), at: Vec3::ZERO },
        Load::Moment { face: left.clone(), moment: Vec3::new(0.0, 0.0, 1.0) },
    ]
    .into_iter()
    .enumerate()
    {
        let e = run(&study(pinned.clone(), vec![load.clone()])).unwrap_err();
        if k == 0 {
            show("a load on a pinned face", &e);
        }
        assert_eq!(e, FeaError::LoadOnSupport { load: 0, support: 1, face: left.clone() });
    }
    // Non-finite inputs.
    for load in [
        Load::Bearing { face: left.clone(), total: Vec3::new(f64::NAN, 0.0, 0.0) },
        Load::Remote { face: cap.clone(), force: Vec3::new(1.0, 0.0, 0.0), at: Vec3::new(0.0, f64::INFINITY, 0.0) },
        Load::Moment { face: cap.clone(), moment: Vec3::new(0.0, f64::NAN, 0.0) },
    ] {
        let e = run(&study(held.clone(), vec![load.clone()])).unwrap_err();
        assert_eq!(e, FeaError::NonFinite { what: "load", index: 0 }, "{load:?}");
    }
    show("a non-finite moment", &FeaError::NonFinite { what: "load", index: 0 });
}
