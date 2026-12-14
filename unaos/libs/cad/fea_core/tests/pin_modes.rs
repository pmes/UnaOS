// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): benchmark (g), the rigid-mode check understands a pin, in words, before any solve;
//! the seat's condition 2 on the same plate moved rigidly.
//!
//! The plate of two_pins.rs (80 x 30 x 5, holes r 5 at (15, 15) and (45, 15); bounding-box centre (40, 15, 2.5)). By
//! hand, from the held directions:
//! * ONE FRICTIONLESS PIN (`Cylinder { radial }` in hole 1): the radial directions around the hole span the plane normal
//!   to z at every height, so the slides along x and y and the tilts about x and y are held; a slide along z moves every
//!   node along z (no radial component) and a turn about the pin's axis moves every hole node tangentially: FREE to
//!   slide along z and to rotate about the axis along z through (15, 15, 2.5) (the point of the axis nearest the centre).
//! * THE PIN WITH AXIAL HELD: the slide is held; the turn stays free.
//! * TWO PARALLEL PINS (pin 1 radial + axial, pin 2 radial): a turn about pin 1's axis moves hole 2 radially: held.
//! * A FRICTIONLESS PIN AND A ROLLER on the end face x = 80: the roller holds x, and a turn about the pin moves the end
//!   face along x (velocity ω (y − 15) along −x, not zero over the face): held; the slide along z stays free.

mod bench;

use bench::{T, extrude_sized, iso_fixture, name_where, rotated, two_hole_plate};
use fea_core::{FeaError, FreeMode, Load, Study, Support, VolMesh, free_modes, run};
use geom_core::{Mat3, Quat, Vec3};

fn supports(m: &VolMesh, back: &dyn Fn(Vec3) -> Vec3, case: usize) -> Vec<Support> {
    let f = |pred: &dyn Fn(Vec3) -> bool| name_where(m, |x| pred(back(x)));
    let hole = |cx: f64| f(&|x| (((x.x - cx).powi(2) + (x.y - 15.0).powi(2)).sqrt() - 5.0).abs() <= 1e-9);
    let pin = |cx: f64, axial: bool| Support::Cylinder { face: hole(cx), radial: true, axial, tangential: false };
    match case {
        0 => vec![pin(15.0, false)],
        1 => vec![pin(15.0, true)],
        2 => vec![pin(15.0, true), pin(45.0, false)],
        _ => vec![pin(15.0, false), Support::Roller { face: f(&|x| (x.x - 80.0).abs() <= 1e-9) }],
    }
}

/// The modes of `case` on mesh `m`, checked against the expected motions moved by `rot`.
fn check(m: &VolMesh, mat: &material_core::Material, back: &dyn Fn(Vec3) -> Vec3, rot: Mat3, case: usize) -> Vec<FreeMode> {
    let mut s = Study::new(m, mat, T);
    s.supports = supports(m, back, case);
    let modes = free_modes(&s).unwrap();
    let axis = rot.mul_vec3(Vec3::Z);
    let on_axis = |p: Vec3| {
        let d = p - rot.mul_vec3(Vec3::new(15.0, 15.0, 2.5));
        (d - axis * axis.dot(d)).mag()
    };
    let slide = |v: &FreeMode| matches!(v, FreeMode::Slide { along } if along.cross(axis).mag() <= 1e-9);
    let turn = |v: &FreeMode| matches!(v, FreeMode::Rotate { axis: a, through } if a.cross(axis).mag() <= 1e-9 && on_axis(*through) <= 1e-6);
    match case {
        0 => assert!(modes.len() == 2 && slide(&modes[0]) && turn(&modes[1]), "case 0: {:?}", modes),
        1 => assert!(modes.len() == 1 && turn(&modes[0]), "case 1: {:?}", modes),
        2 => assert!(modes.is_empty(), "case 2: {:?}", modes),
        _ => assert!(modes.len() == 1 && slide(&modes[0]), "case 3: {:?}", modes),
    }
    modes
}

#[test]
fn a_pin_leaves_exactly_the_slide_and_the_turn_it_should_in_words() {
    let mat = iso_fixture();
    let m = extrude_sized(&two_hole_plate(), 5.0, 5.0, Some(4));
    let id = Mat3::from_cols(Vec3::X, Vec3::Y, Vec3::Z);
    let labels = ["one frictionless pin", "the pin with axial held", "two parallel pins held", "a frictionless pin and a roller on x = 80"];
    for case in 0..4 {
        let modes = check(&m, &mat, &|x| x, id, case);
        let words: Vec<String> = modes.iter().map(|x| format!("{}", x)).collect();
        println!("{}: {:?}", labels[case], words);
        match case {
            0 => assert_eq!(words, ["free to slide along z", "free to rotate about the axis along z through (15.000, 15.000, 2.500)"]),
            1 => assert_eq!(words, ["free to rotate about the axis along z through (15.000, 15.000, 2.500)"]),
            2 => assert!(words.is_empty()),
            _ => assert_eq!(words, ["free to slide along z"]),
        }
    }
    // run() refuses before any solve with the same words.
    let mut s = Study::new(&m, &mat, T);
    s.supports = supports(&m, &|x| x, 0);
    s.loads = vec![Load::Force { face: name_where(&m, |x| (x.x - 80.0).abs() <= 1e-9), total: Vec3::new(0.0, -1000.0, 0.0) }];
    let e = run(&s).unwrap_err();
    println!("run: {}", e);
    assert!(matches!(e, FeaError::Unconstrained { .. }));
    assert!(format!("{}", e).contains("free to slide along z; free to rotate about the axis along z through (15.000, 15.000, 2.500)"));

    // The same four on the plate moved by one rigid rotation: the modes name the moved axis and a point on it.
    let rot = Mat3::from_quat(Quat::from_axis_angle(Vec3::new(0.3, -0.5, 0.8), 0.7).unwrap()).unwrap();
    let back = rot.transpose();
    let mr = rotated(&m, rot);
    for case in 0..4 {
        let modes = check(&mr, &mat, &|x| back.mul_vec3(x), rot, case);
        println!("rotated, {}: {:?}", labels[case], modes.iter().map(|x| format!("{}", x)).collect::<Vec<_>>());
    }
}
