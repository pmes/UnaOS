// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-REACTIONS (SR1517): each support's force in newtons and its moment about a point of that support, said in
//! words, with the balance of what is said. Three closed cases:
//! * THE CANTILEVER (10 x 10 x 100 along z, z = 0 fixed, P = 1000 N down along −y on the end face): the clamp carries
//!   [0 P 0] N and, about its face's centre (5, 5, 0) mm, the moment −(0, 0, 100) × (0, −P, 0) = [−100 P 0 0] N mm.
//! * THE TWO-PIN PLATE (tests/two_pins.rs: holes at x 15 and 45, the load P on x = 80): by statics the second pin
//!   carries R2y = 65 P / 30 = 2166.67 N and the first R1y = P − R2y = −1166.67 N; the first pin carries nothing along z.
//! * THE BAR UNDER ITS OWN WEIGHT (tests/gravity.rs (b), steel-s235 rho 7.85e-9 t/mm³, g 9810 mm/s²): the clamp carries
//!   rho g V = 7.70085 N, up.
//! In each the balance of the said reactions against the loads is a small figure. GO-RED: one support's force said with
//! its sign reversed reds the balance (and the closed figure).

mod bench;
use bench::{T, extrude_sized, iso_fixture, name_where, rect, s235, two_hole_plate};
use fea_core::reaction::{reaction_lines, reactions};
use fea_core::{Load, Study, Support, run};
use geom_core::Vec3;

const P: f64 = 1000.0;

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

#[test]
fn the_cantilever_clamp_carries_the_load_and_its_moment() {
    let mat = s235();
    let m = extrude_sized(&rect(10.0, 10.0), 100.0, 5.0, None);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -P, 0.0) }];
    let r = run(&s).unwrap();
    let x = reactions(&s, &r).unwrap();
    let lines = reaction_lines(&x, &["ROOT"]);
    println!("{x:#?}\n{lines:#?}");
    let c = &x.supports[0];
    assert!(close(c.force.y, P, 1e-9) && c.force.x.abs() < 1e-6 && c.force.z.abs() < 1e-6, "{:?}", c.force);
    assert!((c.about - Vec3::new(5.0, 5.0, 0.0)).mag() < 1e-9, "the clamp face's centre: {:?}", c.about);
    assert!(close(c.moment.x, -100.0 * P, 1e-6) && c.moment.y.abs() < 1e-3 && c.moment.z.abs() < 1e-3, "{:?}", c.moment);
    let (f, mo) = x.residual();
    assert!(f <= 1e-9 * P && mo <= 1e-9 * P * 100.0, "balance {f:e} N, {mo:e} N mm");
    assert_eq!(lines[0], "reaction at ROOT: 1000 N [0 1000 0] N on the part; its moment 100000 N mm [-100000 0 0] N mm about (5, 5, 0) mm");
    assert!(lines.iter().any(|l| l.starts_with("balance: the loads [0 -1000 0] N and the reactions above [0 1000 0] N sum to ")), "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains("share")), "one support shares nothing: {lines:?}");
    assert!(lines.last().unwrap().contains("no fastener's strength is checked"));
}

#[test]
fn two_pins_carry_the_statics_in_words() {
    let mat = iso_fixture();
    let m = extrude_sized(&two_hole_plate(), 5.0, 5.0, Some(4));
    let hole = |cx: f64| name_where(&m, move |x| (((x.x - cx).powi(2) + (x.y - 15.0).powi(2)).sqrt() - 5.0).abs() <= 1e-9);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![
        Support::Cylinder { face: hole(15.0), radial: true, axial: true, tangential: false },
        Support::Cylinder { face: hole(45.0), radial: true, axial: false, tangential: false },
    ];
    s.loads = vec![Load::Force { face: name_where(&m, |x| (x.x - 80.0).abs() <= 1e-9), total: Vec3::new(0.0, -P, 0.0) }];
    let r = run(&s).unwrap();
    let x = reactions(&s, &r).unwrap();
    let lines = reaction_lines(&x, &["PIN1", "PIN2"]);
    println!("{lines:#?}");
    assert!(close(x.supports[0].force.y, P - 65.0 * P / 30.0, 1e-6), "R1y {}", x.supports[0].force.y);
    assert!(close(x.supports[1].force.y, 65.0 * P / 30.0, 1e-6), "R2y {}", x.supports[1].force.y);
    for (i, s) in x.supports.iter().enumerate() {
        let c = if i == 0 { 15.0 } else { 45.0 };
        assert!((s.about - Vec3::new(c, 15.0, 2.5)).mag() < 1e-6, "pin {i} about the hole's centre: {:?}", s.about);
    }
    let (f, mo) = x.residual();
    assert!(f <= 1e-6 * P && mo <= 1e-6 * P * 80.0, "balance {f:e} N, {mo:e} N mm");
    assert!(lines.iter().any(|l| l.starts_with("PIN1 as a pin (axis [0 0 1]): ") && l.ends_with(" N along it")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("PIN2 as a pin (axis [0 0 1]): ")), "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains("share")), "{lines:?}");
}

#[test]
fn the_bar_under_its_own_weight_hangs_on_its_clamp() {
    let mat = s235();
    let m = extrude_sized(&rect(10.0, 10.0), 100.0, 5.0, None);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Gravity { g: Vec3::new(0.0, -9810.0, 0.0) }];
    let r = run(&s).unwrap();
    let x = reactions(&s, &r).unwrap();
    let w = 7.85e-9 * 9810.0 * 10_000.0;
    println!("weight {w} N: {:?}\n{:#?}", x.supports[0].force, reaction_lines(&x, &["ROOT"]));
    assert!(close(x.supports[0].force.y, w, 1e-9), "{} against {w}", x.supports[0].force.y);
    let (f, _) = x.residual();
    assert!(f <= 1e-9 * w, "balance {f:e} N");
}

/// The shared-node rule is said only where it happens, naming both supports: a clamp at z = 0 and a roller on the side
/// x = 0 share the nodes of their common edge (counted on the clamp, the first).
#[test]
fn touching_supports_say_whose_nodes_they_are() {
    let mat = s235();
    let m = extrude_sized(&rect(10.0, 10.0), 100.0, 5.0, None);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }, Support::Roller { face: name_where(&m, |x| x.x == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -P, 0.0) }];
    let r = run(&s).unwrap();
    let x = reactions(&s, &r).unwrap();
    let lines = reaction_lines(&x, &["ROOT", "SIDE"]);
    println!("{:?}\n{lines:#?}", x.shared);
    assert_eq!(x.shared.len(), 1);
    assert_eq!((x.shared[0].first, x.shared[0].second), (0, 1));
    assert!(x.shared[0].nodes >= 3, "{:?}", x.shared);
    let want = format!("ROOT and SIDE share {} nodes: their reaction is counted on ROOT, the first in the study", x.shared[0].nodes);
    assert!(lines.contains(&want), "{lines:?}");
    let (f, mo) = x.residual();
    assert!(f <= 1e-9 * P && mo <= 1e-9 * P * 100.0, "balance {f:e} N, {mo:e} N mm");
}
