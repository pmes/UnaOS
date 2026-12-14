// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTATIC (LEDGER SR1333): THE RIGID-MODE CHECK. The six rigid motions of a body (three translations, three
//! rotations) are worked out by hand for each support set below; the check must name exactly the free ones, in words,
//! before any solve.
//!
//! * A body held only by a frictionless roller on one face (the bar's z = 0 end): free to slide in that plane (x and y)
//!   and to turn about any axis normal to it; the check names the plane and the turn about z through the box centre
//!   (5, 5, 50).
//! * The same face Fixed: held. Rollers on three orthogonal faces: held (each kills one slide; together the turns).
//! * One point held in x, y and z: free to rotate about any axis through that point.
//! * No support: free to translate and to rotate about any axis (through the centre).
//! * A Fixed face about 1/100 of the body's size still holds it: its rows give eigenvalue ratios about (1/100)², far
//!   above Tol.ang = 1e-9 (the threshold's limit is about 3e-5 of the body size).

mod bench;

use bench::{T, iso_fixture, lines, mesh, name_where, rect};
use fea_core::{FeaError, FreeMode, Load, Study, Support, free_modes, run};
use geom_core::Vec3;
use sketch_core::Profile;

fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).mag() <= 1e-9
}

#[test]
fn a_roller_on_one_face_leaves_a_slide_plane_and_a_turn() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let start = name_where(&m, |x| x.z == 0.0);
    let end = name_where(&m, |x| x.z == 100.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Roller { face: start.clone() }];
    s.loads = vec![Load::Force { face: end.clone(), total: Vec3::new(0.0, 0.0, 100.0) }];
    let modes = free_modes(&s).unwrap();
    println!("roller on one face: {:?}", modes);
    assert_eq!(modes.len(), 2);
    assert_eq!(modes[0], FreeMode::SlidePlane { normal: Vec3::Z });
    match modes[1] {
        FreeMode::Rotate { axis, through } => {
            assert_eq!(axis, Vec3::Z);
            assert!(near(Vec3::new(through.x, through.y, 0.0), Vec3::new(5.0, 5.0, 0.0)), "through {:?}", through);
        }
        other => panic!("expected a turn about z, got {:?}", other),
    }
    let err = run(&s).unwrap_err();
    let words = format!("{}", err);
    println!("{}", words);
    assert!(matches!(err, FeaError::Unconstrained { .. }));
    assert!(words.contains("leave 3 rigid motion(s) free"));
    assert!(words.contains("free to slide in the plane normal to z"));
    assert!(words.contains("free to rotate about the axis along z through (5.000, 5.000,"));
}

#[test]
fn held_free_and_pinned_bodies() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let start = name_where(&m, |x| x.z == 0.0);
    let s = |sup: Vec<Support>| {
        let mut s = Study::new(&m, &mat, T);
        s.supports = sup;
        s
    };
    assert!(free_modes(&s(vec![Support::Fixed { face: start.clone() }])).unwrap().is_empty());
    let three = vec![
        Support::Roller { face: name_where(&m, |x| x.x == 0.0) },
        Support::Roller { face: name_where(&m, |x| x.y == 0.0) },
        Support::Roller { face: start.clone() },
    ];
    assert!(free_modes(&s(three)).unwrap().is_empty());
    let pinned = free_modes(&s(vec![Support::Point { at: Vec3::ZERO, axes: [true; 3] }])).unwrap();
    println!("one point: {:?}", pinned);
    assert_eq!(pinned.len(), 1);
    match pinned[0] {
        FreeMode::RotateAny { through } => assert!(near(through, Vec3::ZERO), "through {:?}", through),
        other => panic!("{:?}", other),
    }
    let none = free_modes(&s(vec![])).unwrap();
    println!("no support: {:?}", none);
    assert_eq!(none.len(), 2);
    assert_eq!(none[0], FreeMode::TranslateAny);
    match none[1] {
        FreeMode::RotateAny { through } => assert!(near(through, Vec3::new(5.0, 5.0, 50.0)), "through {:?}", through),
        other => panic!("{:?}", other),
    }
    assert_eq!(none.iter().map(|m| m.count()).sum::<usize>(), 6);
}

#[test]
fn a_small_fixed_face_still_holds_the_body() {
    // A 100 x 10 plate (thickness 1) with one corner cut by a 0.99 mm chamfer; the chamfer face is Fixed.
    let p = Profile { outer: lines(&[(0.0, 0.0), (100.0, 0.0), (100.0, 10.0), (0.7, 10.0), (0.0, 9.3)]), holes: vec![] };
    let mat = iso_fixture();
    let m = mesh(&p, 1.0, 1.0);
    let small = name_where(&m, |x| (x.y - x.x - 9.3).abs() <= 1e-9);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: small.clone() }];
    let modes = free_modes(&s).unwrap();
    println!("chamfer face 0.99 x 1 mm Fixed on a 100 x 10 x 1 body: free modes {:?}", modes);
    assert!(modes.is_empty());
}
