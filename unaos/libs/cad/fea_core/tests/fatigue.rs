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

// ---- SR1761: some loads stand while the others swing ----

/// The 10 x 10 x 60 bar on rollers at its foot and its two symmetry-free sides, `loads` on its far end, `stands` of them standing.
fn beside_of(loads: Vec<Load>, stands: &[bool], cycle: Cycle, vm: &fea_core::VolMesh, mat: &material_core::Material, heat: Option<&fea_core::Temperatures>) -> fea_core::Beside {
    let mut s = Study::new(vm, mat, Tol::DEFAULT);
    s.supports = vec![
        Support::Roller { face: name_where(vm, |x| x.z == 0.0) },
        Support::Point { at: Vec3::ZERO, axes: [true, true, false] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, false] },
    ];
    if heat.is_some() {
        s.supports.push(Support::Roller { face: name_where(vm, |x| x.z == 60.0) });
    }
    s.loads = loads;
    s.heat = heat.map(|h| h.whole());
    let w = fea_core::swinging(&s, stands, &[]).unwrap();
    let (all, swing) = (fea_core::run(&s).unwrap(), fea_core::run(&w).unwrap());
    fea_core::beside(mat, cycle, &vm.nodes, (&all, None), (&swing, None)).unwrap().unwrap()
}

/// A pull of 10 kN that stands (100 MPa) and a bending that swings both ways, M / (b h^2 / 6) = 60 MPa: 1 / (60 / 180 + 100 / 360)
/// and 235 / 160. The same with the pull turned into a push: the far end of the swing is the higher at the other side.
#[test]
fn a_steady_pull_beside_a_swinging_bending() {
    let vm = mesh(&rect(10.0, 10.0), 60.0, 5.0);
    let mat = s235();
    let end = || name_where(&vm, |x| x.z == 60.0);
    let bend = Load::Moment { face: end(), moment: Vec3::X * 10_000.0 };
    for f in [10_000.0, -10_000.0] {
        let b = beside_of(vec![Load::Force { face: end(), total: Vec3::Z * f }, bend.clone()], &[true, false], Cycle::Reversed, &vm, &mat, None);
        println!("{f} N: {b:?}");
        assert!((b.fatigue.factor.unwrap() - 1.0 / (60.0 / 180.0 + 100.0 / 360.0)).abs() < 1e-6);
        assert!((b.fatigue.amplitude - 60.0).abs() < 1e-5 && (b.fatigue.mean - 100.0).abs() < 1e-5);
        assert!((b.highest - 160.0).abs() < 1e-5 && (b.against_yield.unwrap() - 235.0 / 160.0).abs() < 1e-6);
    }
}

/// A standing push of 80 MPa with a pull that swings by 60: all loads as written read 20 MPa, the other end 140.
#[test]
fn the_other_end_of_the_swing_can_govern_the_yield() {
    let vm = mesh(&rect(10.0, 10.0), 60.0, 10.0);
    let mat = s235();
    let end = || name_where(&vm, |x| x.z == 60.0);
    let loads = vec![Load::Force { face: end(), total: Vec3::Z * -8_000.0 }, Load::Force { face: end(), total: Vec3::Z * 6_000.0 }];
    let b = beside_of(loads.clone(), &[true, false], Cycle::Reversed, &vm, &mat, None);
    println!("{b:?}");
    assert!(b.end == fea_core::End::Other && (b.highest - 140.0).abs() < 1e-6 && (b.against_yield.unwrap() - 235.0 / 140.0).abs() < 1e-8);
    assert!((b.fatigue.factor.unwrap() - 1.0 / (60.0 / 180.0 + 80.0 / 360.0)).abs() < 1e-8);
    // On and off, the other end is the push alone: 80; about a mean of 50.
    let b = beside_of(loads, &[true, false], Cycle::ZeroToMax, &vm, &mat, None);
    println!("{b:?}");
    assert!(b.end == fea_core::End::Other && (b.highest - 80.0).abs() < 1e-6 && (b.fatigue.factor.unwrap() - 1.0 / (30.0 / 180.0 + 50.0 / 360.0)).abs() < 1e-8);
}

/// Half a pull standing, half swinging on and off: s / 4 about 3 s / 4. A load of nothing that stands: today's figure.
#[test]
fn a_load_split_in_two_and_a_load_of_nothing() {
    let vm = mesh(&rect(10.0, 10.0), 60.0, 10.0);
    let mat = s235();
    let end = || name_where(&vm, |x| x.z == 60.0);
    let pull = |f: f64| Load::Force { face: end(), total: Vec3::Z * f };
    let b = beside_of(vec![pull(8_000.0), pull(8_000.0)], &[true, false], Cycle::ZeroToMax, &vm, &mat, None);
    assert!((b.fatigue.factor.unwrap() - 1.0 / (40.0 / 180.0 + 120.0 / 360.0)).abs() < 1e-8, "{b:?}");
    for c in [Cycle::Reversed, Cycle::ZeroToMax] {
        let b = beside_of(vec![pull(0.0), pull(16_000.0)], &[true, false], c, &vm, &mat, None);
        let one = fatigue(&mat, c, 160.0).unwrap();
        assert!((b.fatigue.factor.unwrap() - one.factor.unwrap()).abs() < 1e-9 && b.fatigue.life == one.life && b.end == fea_core::End::Loaded, "{b:?} {one:?}");
    }
    let mut s = Study::new(&vm, &mat, Tol::DEFAULT);
    s.loads = vec![pull(1.0)];
    assert_eq!(fea_core::swinging(&s, &[true], &[]).unwrap_err(), FeaError::NothingSwings);
    assert_eq!(fea_core::peak::percent(1e-14, true), "0.00 %");
    // Past yield at either end no life is read.
    let b = beside_of(vec![pull(-15_000.0), pull(10_000.0)], &[true, false], Cycle::Reversed, &vm, &mat, None);
    assert_eq!(b.fatigue.life, Life::Yields(235.0));
}

/// HEAT STANDS: a bar held at both ends, warmed by 40 K on average, presses itself with E alpha 40 = 100.8 MPa; a load between them
/// swings. The far half's ends are held, so 12 kN at one end of a held bar moves nothing: the swing is a side pressure instead, 50 MPa
/// both ways on two faces across the bar, which the bar is free to answer (von Mises 50 alone).
#[test]
fn heat_beside_a_swinging_load() {
    let vm = mesh(&rect(10.0, 10.0), 60.0, 10.0);
    // nu 0: a side pressure asks nothing of the held length.
    let mut mat = s235();
    if let material_core::Model::Isotropic(i) = &mut mat.model {
        i.poisson = bench::iso_nu(210_000.0, 0.0).field(Field::Poisson).ok().cloned();
    }
    let s = Study::new(&vm, &mat, Tol::DEFAULT);
    let on = |z: f64| name_where(&vm, move |x| x.z == z);
    let t = fea_core::temperatures(&s, &[fea_core::Heat::Held { face: on(0.0), at: 40.0 }, fea_core::Heat::Held { face: on(60.0), at: 40.0 }], &mut |_| true).unwrap();
    let side = |x0: f64| Load::Pressure { face: name_where(&vm, move |x| x.x == x0), p: 50.0 };
    let b = beside_of(vec![side(0.0), side(10.0)], &[], Cycle::Reversed, &vm, &mat, Some(&t));
    let held = 210_000.0 * 12e-6 * 40.0;
    // Both ends of the swing: the push along the bar with 50 across it, one way and the other: sqrt(a^2 - a b + b^2).
    let (a, c) = (held, 50.0f64);
    let high = (a * a + a * c + c * c).sqrt();
    println!("{b:?}; held {held}, highest by hand {high}");
    assert!((b.fatigue.mean - held).abs() < 1e-6 && (b.fatigue.amplitude - 50.0).abs() < 1e-6);
    assert!((b.fatigue.factor.unwrap() - 1.0 / (50.0 / 180.0 + held / 360.0)).abs() < 1e-8);
    assert!((b.highest - high).abs() < 1e-6 && b.end == fea_core::End::Other);
}

/// MOVED-STANDS (SR1799): a bar pulled out by a moved end that stands, E d / L = 105 MPa, and pressed on two sides by p = 40 that swings.
/// Its end cannot follow, so the swing is (-p, 0, -nu p) and its von Mises p sqrt(1 - nu + nu^2); about a mean of 105.
#[test]
fn a_moved_support_that_stands_beside_a_swinging_push() {
    let vm = mesh(&rect(10.0, 10.0), 60.0, 10.0);
    let mat = s235();
    let (e, nu, p) = (210_000.0, 0.3f64, 40.0);
    let mut s = Study::new(&vm, &mat, Tol::DEFAULT);
    let on = |f: fn(Vec3) -> bool| name_where(&vm, f);
    s.supports = vec![
        Support::Roller { face: on(|x| x.z == 0.0) },
        Support::Point { at: Vec3::ZERO, axes: [true, true, false] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, false] },
    ];
    // Every node of the far end moved along the bar alone, so its sides stay free.
    s.supports.extend(vm.nodes.iter().filter(|x| x.z == 60.0).map(|&at| Support::PointMoved { at, axes: [false, false, true], by: Vec3::Z * 0.03 }));
    s.loads = [on(|x| x.x == 0.0), on(|x| x.x == 10.0)].map(|face| Load::Pressure { face, p }).into();
    let ends = s.supports.len();
    let read = |held: &[bool]| {
        let w = fea_core::swinging(&s, &[], held).unwrap();
        fea_core::beside(&mat, Cycle::Reversed, &vm.nodes, (&fea_core::run(&s).unwrap(), None), (&fea_core::run(&w).unwrap(), None)).unwrap().unwrap()
    };
    let b = read(&vec![true; ends]);
    let (a, m) = (p * (1.0 - nu + nu * nu).sqrt(), e * 0.03 / 60.0);
    let end = |t: f64| { let (x, z) = (-p * t, m - nu * p * t); (x * x - x * z + z * z).sqrt() };
    println!("{b:?}; by hand {a} about {m}, {} and {} MPa at the ends", end(1.0), end(-1.0));
    assert!((b.fatigue.amplitude - a).abs() < 1e-6 && (b.fatigue.mean - m).abs() < 1e-6);
    assert!((b.fatigue.factor.unwrap() - 1.0 / (a / 180.0 + m / 360.0)).abs() < 1e-8);
    assert!((b.highest - end(1.0)).abs() < 1e-6 && b.end == fea_core::End::Loaded);
    // Not said to stand it swings with the push, as it did: nothing is left to stand.
    let b = read(&[]);
    assert!((b.fatigue.amplitude - end(1.0)).abs() < 1e-6 && b.fatigue.mean < 1e-6, "{b:?}");
    s.loads.clear();
    assert_eq!(fea_core::swinging(&s, &[], &vec![true; ends]).unwrap_err(), FeaError::NothingSwings);
}
