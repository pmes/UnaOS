// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-FATIGUE (SR1731): the stress of a solved study under loads that swing, against figures worked out by hand here.
//! * A ROUND BAR IN ROTATING BENDING, 32 M / (pi d^3), swung both ways.
//! * A BAR PULLED FROM NOTHING TO 200 MPa: 1 / (100 / 180 + 100 / 360) = 1.2, above its 235 / 200 = 1.175 against yield.
//! * One life on Basquin's line, and what has no figure refused by name.

mod bench;

use bench::{circle, extrude_sized, mesh, name_where, rect, s235, ti_fixture, timed};
use fea_core::{Cycle, FeaError, Life, Load, Study, Support, fatigue};
use geom_core::{Tol, Vec3};
use material_core::{Field, Library, MaterialError};
use sketch_core::Profile;

fn lib(id: &str) -> material_core::Material {
    Library::builtin().get(id).unwrap().clone()
}

#[test]
fn a_round_bar_in_rotating_bending() {
    let (d, l, m) = (10.0f64, 30.0, 10_000.0);
    let by_hand = 32.0 * m / (std::f64::consts::PI * d * d * d);
    let p = Profile { outer: circle(0.0, 0.0, 0.5 * d, std::f64::consts::TAU, 0), holes: vec![] };
    let vm = extrude_sized(&p, l, 2.5, Some(6));
    let mat = s235();
    let mut s = Study::new(&vm, &mat, Tol::DEFAULT);
    s.supports.push(Support::Roller { face: name_where(&vm, |x| x.z == 0.0) });
    // The two outermost corners of that end: no turn and no drift, and the ends may shrink.
    let ends: Vec<Vec3> = vm.nodes[..vm.corners as usize].iter().copied().filter(|x| x.z == 0.0).collect();
    let (a, b) = ends.iter().fold((ends[0], ends[0]), |(a, b), x| (if x.x < a.x { *x } else { a }, if x.x > b.x { *x } else { b }));
    s.supports.push(Support::Point { at: a, axes: [true, true, false] });
    s.supports.push(Support::Point { at: b, axes: [false, true, false] });
    s.loads.push(Load::Moment { face: name_where(&vm, |x| x.z == l), moment: Vec3::Y * m });
    let (r, _) = timed("bending", &s);
    let read = r.worst.von_mises;
    let f = fatigue(&mat, Cycle::Reversed, read).unwrap();
    println!("read {read:.3} MPa, by hand {by_hand:.3} ({:+.2} %); factor {:.4}, by hand {:.4}", 100.0 * (read / by_hand - 1.0), f.factor.unwrap(), 180.0 / by_hand);
    assert!((read / by_hand - 1.0).abs() < 0.02);
    assert!((f.factor.unwrap() * by_hand / 180.0 - 1.0).abs() < 0.02);
    assert_eq!((f.amplitude, f.mean, f.life), (read, 0.0, Life::Beyond(1e6)));
}

#[test]
fn a_bar_pulled_on_and_off_yields_before_goodman() {
    let vm = mesh(&rect(10.0, 10.0), 40.0, 10.0);
    let mat = s235();
    let mut s = Study::new(&vm, &mat, Tol::DEFAULT);
    for on in [(|x: Vec3| x.z == 0.0) as fn(Vec3) -> bool, |x| x.x == 0.0, |x| x.y == 0.0] {
        s.supports.push(Support::Roller { face: name_where(&vm, on) });
    }
    s.loads.push(Load::Force { face: name_where(&vm, |x| x.z == 40.0), total: Vec3::Z * 20_000.0 });
    let (r, _) = timed("pulled", &s);
    let f = fatigue(&mat, Cycle::ZeroToMax, r.worst.von_mises).unwrap();
    let (goodman, still) = (f.factor.unwrap(), r.safety.unwrap().factor.unwrap());
    println!("{:.9} MPa: Goodman {goodman:.9}, against yield {still:.9}", r.worst.von_mises);
    assert!((goodman - 1.2).abs() < 1e-9 && (still - 1.175).abs() < 1e-9);
    assert!((f.amplitude - 100.0).abs() < 1e-7 && (f.mean - 100.0).abs() < 1e-7);
    assert_eq!(f.life, Life::Beyond(1e6));
}

#[test]
fn a_life_on_basquins_line_and_its_two_ends() {
    let st = s235();
    // 0.9 x 360 = 324 MPa at 1e3, 180 at 1e6: at 200 both ways the exponent is 3 / log10(324 / 180) = 11.752, and
    // 1e6 x (180 / 200)^11.752 = 289,900 cycles.
    let by_hand = 1e6 * (180.0f64 / 200.0).powf(3.0 / (324.0f64 / 180.0).log10());
    let f = fatigue(&st, Cycle::Reversed, 200.0).unwrap();
    println!("{:?}, by hand {by_hand:.0}; factor {:?}", f.life, f.factor);
    let Life::About(n) = f.life else { panic!("{:?}", f.life) };
    assert!((n - 280_000.0).abs() < 1e-3 && n <= by_hand && by_hand - n < 1e4, "two digits, rounded down");
    assert!((f.factor.unwrap() - 0.9).abs() < 1e-12);
    assert_eq!(f.origin.as_deref(), Some("derived: half the recalled ultimate"));
    // At the figure itself, and past yield.
    assert_eq!(fatigue(&st, Cycle::Reversed, 180.0).unwrap().life, Life::Beyond(1e6));
    assert_eq!(fatigue(&st, Cycle::Reversed, 235.0).unwrap().life, Life::Yields(235.0));
    // Aluminium: 5e8 cycles is as far as its figure goes, and it has no limit there.
    let al = lib("al-6061-t6");
    let f = fatigue(&al, Cycle::Reversed, 96.5).unwrap();
    assert_eq!((f.life, f.limit, f.origin.as_deref()), (Life::Beyond(5e8), false, Some("recalled")));
    // On and off at 250 MPa: 125 / (1 - 125 / 310) = 209.459 both ways; 279 at 1e3, 96.5 at 5e8.
    let share = (209.4594594594f64 / 96.5).ln() / (279.0f64 / 96.5).ln();
    let by_hand = 5e8 * (1e3f64 / 5e8).powf(share);
    let Life::About(n) = fatigue(&al, Cycle::ZeroToMax, 250.0).unwrap().life else { panic!() };
    println!("aluminium, on and off at 250: about {n}, by hand {by_hand:.0}");
    assert!(n <= by_hand && n > 0.9 * by_hand);
    // A metal that does not yield before 0.9 of its ultimate has no life read there.
    let mut hard = al.clone();
    if let material_core::Model::Isotropic(i) = &mut hard.model {
        i.yield_strength = None;
    }
    assert_eq!(fatigue(&hard, Cycle::Reversed, 279.1).unwrap().life, Life::Few);
    // Nothing swings: no factor, no life ended.
    let f = fatigue(&st, Cycle::Reversed, 0.0).unwrap();
    assert_eq!((f.factor, f.life), (None, Life::Beyond(1e6)));
}

#[test]
fn what_has_no_figure_is_refused_by_name() {
    let e = fatigue(&lib("ss-304"), Cycle::Reversed, 100.0).unwrap_err();
    println!("{e}");
    assert_eq!(e, FeaError::Material(MaterialError::MaterialField { id: "ss-304".into(), field: Field::Endurance }));
    let e = fatigue(&ti_fixture(), Cycle::Reversed, 1.0).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, FeaError::CyclePrinted { id } if id == "ti-fixture") && e.to_string().contains("across its layers"));
    assert!(matches!(fatigue(&s235(), Cycle::Reversed, f64::NAN), Err(FeaError::NonFinite { .. })));
    assert_eq!((Cycle::of("reversed"), Cycle::of("zero-to-max"), Cycle::of("sometimes")), (Some(Cycle::Reversed), Some(Cycle::ZeroToMax), None));
}
