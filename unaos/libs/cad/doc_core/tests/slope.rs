// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-SLOPE (LEDGER SR1626): the bearing housing with four sloped ribs as a document, against its closed form; the words of a
//! rib's slope, of its copy a quarter round and of the boss it runs into, typed back; and what the mesher says of it.

use brep_core::{Surface, properties};
use doc_core::{Tol, read, replay, write};
use std::f64::consts::PI;

/// A disc r 50 x 10 with a boss r 30 to z 35; ribs 6 thick from inside the boss out to x 48, their tops from (48, 12) up at 23 in
/// 18.5 to the boss, their feet 2 into the disc.
const HOUSING: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point c1 sketch=s1 x=0 y=0
circle fl sketch=s1 centre=c1 r=50
extrude flange sketch=s1 outer=fl dir=[0 0 1] length=10
sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]
point c2 sketch=s2 x=0 y=0
circle bo sketch=s2 centre=c2 r=30
extrude boss sketch=s2 outer=bo dir=[0 0 1] length=25 as=join into=flange
sketch s3 o=[0 3 0] z=[0 -1 0] x=[1 0 0]
point p1 sketch=s3 x=25 y=8
point p2 sketch=s3 x=48 y=8
point p3 sketch=s3 x=48 y=12
point p4 sketch=s3 x=25 y=33
line r1 sketch=s3 a=p1 b=p2
line r2 sketch=s3 a=p2 b=p3
line r3 sketch=s3 a=p3 b=p4
line r4 sketch=s3 a=p4 b=p1
extrude rib sketch=s3 outer=r1 dir=[0 -1 0] length=6 as=join into=flange
pattern ribs of=rib kind=circular axis_o=[0 0 0] axis_d=[0 0 1] angle=full count=4
";

/// What a rib adds: above the disc (z 10), outside the boss (R 30), |y| <= 3, x to 48, under z = a - m x.
fn rib() -> f64 {
    let (rr, w, e) = (30.0f64, 3.0f64, 48.0f64);
    let m = 21.0 / 23.0;
    let a = 12.0 + 48.0 * m - 10.0;
    let s = w * (rr * rr - w * w).sqrt() + rr * rr * (w / rr).asin();
    2.0 * w * a * e - a * s - m * (2.0 * w * e * e - (2.0 * w * rr * rr - 2.0 * w * w * w / 3.0)) / 2.0
}

#[test]
fn a_housing_with_four_sloped_ribs_is_its_closed_form() {
    let d = read(HOUSING).unwrap();
    assert_eq!(write(&d), HOUSING, "canonical");
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let b = &r.bodies[0].brep;
    let (got, want) = (properties(b, d.tol).unwrap().volume, PI * (2500.0 * 10.0 + 900.0 * 25.0) + 4.0 * rib());
    println!("{got} want {want}");
    assert!((got / want - 1.0).abs() <= 1e-12);
    for chord in [0.4, 0.1, 0.03] {
        assert_eq!(brep_core::tessellate(b, chord, Tol::default()).unwrap().mesh.boundary_loops().unwrap().len(), 0);
    }
}

#[test]
fn the_slopes_and_the_boss_keep_their_words() {
    let up = (23.0f64 / 21.0).atan();
    for (w, at) in [("[operand 1 [swept extrude r3]]", Some((1.0, 0.0))), ("[operand 1 [instance 1 [swept extrude r3]]]", Some((0.0, 1.0))), ("[operand 1 [swept extrude bo]]", None)] {
        let d = read(&format!("{HOUSING}material m1 of=flange lib=steel-s235\nstudy t1 of=flange h=5\nload w1 study=t1 face={w} force=[0 0 -10]\n")).unwrap();
        assert!(write(&d).contains(&format!("face={w} ")), "written back as typed");
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let s = &r.studies[0];
        let fea_core::Load::Force { face, .. } = &s.loads[0].1 else { panic!() };
        let f = &s.body.faces[s.body.resolve_face(face).unwrap() as usize];
        match (f.surface, at) {
            (Surface::Plane { f: g }, Some((x, y))) => {
                let n = g.z * if f.reversed { -1.0 } else { 1.0 };
                assert!((n.x - x * up.cos()).abs() < 1e-12 && (n.y - y * up.cos()).abs() < 1e-12 && (n.z - up.sin()).abs() < 1e-12, "{w}: {n:?}");
            }
            (Surface::Cylinder { r, .. }, None) => assert_eq!(r, 30.0),
            _ => panic!("{w}"),
        }
        // Not yet studied: the mesher takes line and circle edges only, and says so.
        let said = match doc_core::solve_study(s, doc_core::Limits::new(400_000, 1 << 30), d.tol) {
            Err(e) => e.to_string(),
            Ok(_) => String::from("meshes and solves"),
        };
        println!("the mesher: {said}");
        assert!(said.contains("can be modelled and exported but not yet studied"), "{said}");
    }
}
