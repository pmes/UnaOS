// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-RIM-TIE (SR1848): a flat ring held by friction and TWISTED, a flange or a washer, against mu times what presses each place by how far it is
//! from what it turns about. Until then a mid node on the ring's curved rim read the mean of its two corners, and in a turn that tie carried torque
//! no friction caps: 1.5 times the hand figure was answered as held.

mod bench;
mod bonded_common;
use bench::{iso_nu, name_where};
use bonded_common::*;
use fea_core::bonded::{BondedResult, BondedStudy, run};
use fea_core::contact::Contact;
use fea_core::{FeaError, Load, Support};
use geom_core::Vec3;
use material_core::Material;
use sketch_core::Profile;
use std::f64::consts::PI;

const MU: f64 = 0.15;

fn polar(x: Vec3) -> Vec3 {
    let (c, s) = if x.y == 0.0 || x.y == 2.0 * PI { (1.0, 0.0) } else { (x.y.cos(), x.y.sin()) };
    Vec3::new(x.x * c, x.x * s, x.z)
}

/// Two rings of `a` to `b`, 4 thick, one on the other, `n` steps round.
fn rings(a: f64, b: f64, n: usize) -> Pieces {
    across(a, b, 2, n)
}

fn across(a: f64, b: f64, cells: usize, n: usize) -> Pieces {
    let ring = || Profile { outer: bench::circle(0.0, 0.0, b, 2.0 * PI, 0), holes: vec![bench::circle(0.0, 0.0, a, -2.0 * PI, 1)] };
    pieces(vec![body(&ring(), 0.0, 4.0), body(&ring(), 4.0, 8.0)], [&steps(a, b, cells), &steps(0.0, 2.0 * PI, n), &steps(0.0, 8.0, 2)], |c| (c.z > 4.0) as usize, polar)
}

/// Pressed by 12,000 N and turned by `moment`; about its own middle, or about a pin that holds the upper ring's top at `pin`.
fn turned<'a>(p: &'a Pieces, m: &'a Material, moment: f64, pin: Option<Vec3>, reduced: bool) -> BondedStudy<'a> {
    let mut s = p.study(&[m, m]);
    s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
    s.supports.extend(pin.map(|at| (1, Support::Point { at, axes: [true, true, false] })));
    let top = || name_where(&p.mesh[1], |x: Vec3| x.z == 8.0);
    s.loads = vec![(1, Load::Force { face: top(), total: Vec3::Z * -12000.0 }), (1, Load::Moment { face: top(), moment: Vec3::Z * moment })];
    s.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: Some(MU), over: 0.0, crown: None, conductance: None }];
    s.reduced = reduced;
    s.most_sweeps = 3000;
    s
}

/// What friction holds of a turn about `c`, by hand, where the faces press now.
fn hand(r: &BondedResult, c: Vec3) -> f64 {
    r.contacts[0].corners.iter().map(|x| MU * x.pressure.unwrap() * x.area * (x.at.x - c.x).hypot(x.at.y - c.y)).sum()
}

fn held_and_refused(what: &str, p: &Pieces, pin: Option<Vec3>) {
    let st = lib("steel-s235");
    let about = pin.unwrap_or(Vec3::ZERO);
    for reduced in [false, true] {
        let go = |moment: f64| run(&turned(p, &st, moment, pin, reduced));
        let mut most = hand(&go(3000.0).unwrap(), about);
        for _ in 0..2 {
            most = hand(&go(0.98 * most).unwrap_or_else(|e| panic!("{what}: {e}")), about);
        }
        let r = go(0.99 * most).unwrap_or_else(|e| panic!("{what}: {e}"));
        let now = hand(&r, about);
        println!("{what}, on {} road: {:.1} N mm is held, {:.4} of {now:.1} by hand; slid by {:.1e} mm", if reduced { "the corners'" } else { "the old" }, 0.99 * most, 0.99 * most / now, r.contacts[0].rub.unwrap().far);
        assert!((0.99 * most / now - 0.99).abs() < 0.002);
        let e = go(1.01 * now).unwrap_err();
        println!("   1.01 of it: {}", e.to_string().chars().take(200).collect::<String>());
        assert!(matches!(e, FeaError::ContactSlips { .. } | FeaError::FrictionNotSettled { .. } | FeaError::JointNotSettled { .. }), "{e}");
        assert!(go(1.2 * now).is_err() && go(1.5 * now).is_err());
    }
}

#[test]
fn a_ring_turned_about_its_middle() {
    for n in [12, 24] {
        held_and_refused(&format!("a ring of 5 to 9, {n} steps round"), &rings(5.0, 9.0, n), None);
    }
    held_and_refused("a wide washer of 6 to 16, 12 steps round", &rings(6.0, 16.0, 12), None);
}

/// A flange held by one bolt off its middle: it turns about that.
#[test]
fn a_flange_turned_about_a_pin_off_its_middle() {
    held_and_refused("a flange of 5 to 9 on a pin at (9, 0)", &rings(5.0, 9.0, 12), Some(Vec3::new(9.0, 0.0, 8.0)));
}

/// The fault itself: 1.2 of what friction holds by hand (12,943 N mm for this ring) was answered as held.
#[test]
fn a_ring_turned_past_its_friction_is_not_held() {
    let st = lib("steel-s235");
    let p = rings(5.0, 9.0, 12);
    let by_hand = MU * 12000.0 * 2.0 / 3.0 * (729.0 - 125.0) / (81.0 - 25.0);
    for reduced in [false, true] {
        assert!(run(&turned(&p, &st, 1.2 * by_hand, None, reduced)).is_err(), "held at 1.2 of {by_hand:.0} N mm");
    }
}

/// The lower ring on rollers, the upper pressed by 10 MPa, neither free to wander.
fn evenly<'a>(p: &'a Pieces, m: &'a Material, b: f64, slides: bool, mu: Option<f64>) -> BondedStudy<'a> {
    let mut s = p.study(&[m, m]);
    s.supports = vec![(0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
    for (x, axes) in [(b, [true, true, false]), (-b, [false, true, false])] {
        s.supports.push((0, Support::Point { at: Vec3::new(x, 0.0, 0.0), axes }));
        s.supports.push((1, Support::Point { at: Vec3::new(x, 0.0, 8.0), axes }));
    }
    s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 8.0), p: 10.0 })];
    s.contacts = vec![Contact { bodies: [0, 1], slides, mu, over: 0.0, crown: None, conductance: None }];
    s
}

/// Every kind of contact: it grips, slides freely, is held by friction.
const KINDS: [(&str, bool, Option<f64>); 3] = [("grips", false, None), ("slides", true, None), ("friction", false, Some(MU))];

/// Pressed evenly the pressure is the same at every corner, on the rims too, whatever the contact: a corner's area is shared out as the force is.
/// (Between SR1848 and SR1852 under friction the force went by the new shares and the area by the old, and 10 MPa read as 6.0 to 13.8.)
#[test]
fn an_even_pressure_reads_even() {
    let st = lib("steel-s235");
    for (a, b, n) in [(5.0, 9.0, 12), (6.0, 16.0, 12), (6.0, 16.0, 24)] {
        let p = rings(a, b, n);
        for (kind, slides, mu) in KINDS {
            for reduced in [false, true] {
                let mut s = evenly(&p, &st, b, slides, mu);
                s.reduced = reduced;
                let c = run(&s).unwrap().contacts.remove(0);
                let off = c.corners.iter().map(|x| (x.pressure.unwrap() / 10.0 - 1.0).abs()).fold(0.0, f64::max);
                println!("{a} to {b}, {n} steps round, {kind}: 10 MPa to {off:.1e} at every corner, over {:.3} mm2", c.area);
                assert!(off < 1e-9 && c.thin == 0 && (c.pressed - c.area).abs() < 1e-9 * c.area && (c.area / (PI * (b * b - a * a)) - 1.0).abs() < 1e-3);
            }
        }
    }
}

/// Part of it open: a stiff ring tilted about its own middle on a soft one is off on one side and on on the other. By hand it presses half.
#[test]
fn half_a_ring_pressed_reads_half() {
    let (soft, stiff) = (iso_nu(1000.0, 0.0), iso_nu(1e8, 0.0));
    let p = rings(6.0, 16.0, 24);
    for reduced in [false, true] {
        let mut s = p.study(&[&soft, &stiff]);
        s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
        for (x, y, axes) in [(16.0, 0.0, [true, true, true]), (-16.0, 0.0, [false, true, true]), (0.0, 16.0, [false, false, true])] {
            s.supports.push((1, Support::PointMoved { at: Vec3::new(x, y, 8.0), axes, by: Vec3::Z * (1e-4 * x) }));
        }
        s.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: Some(MU), over: 0.0, crown: None, conductance: None }];
        s.reduced = reduced;
        let c = run(&s).unwrap().contacts.remove(0);
        println!("tilted: {:.4} of the ring is pressed, by hand 0.5 (a corner's width is {:.3} of it)", c.pressed / c.area, 2.0 / 24.0);
        assert!((c.pressed / c.area - 0.5).abs() < 0.5 * 2.0 / 24.0 + 1e-6 && c.thin == 0);
        assert!(c.corners.iter().all(|x| x.closed == (x.at.x < 1e-9) || x.at.x.abs() < 1.0));
    }
}

/// Cells thin against 45 degree steps leave some corners of a rim no area: they are counted, not read as open, and carry next to nothing.
#[test]
fn a_corner_with_no_area_is_not_read_as_open() {
    let st = lib("steel-s235");
    let p = across(8.0, 12.0, 3, 8);
    for ((kind, slides, mu), reduced) in KINDS.into_iter().flat_map(|k| [(k, false), (k, true)]) {
        let mut s = evenly(&p, &st, 12.0, slides, mu);
        s.reduced = reduced;
        let c = run(&s).unwrap().contacts.remove(0);
        print!("{kind}: ");
        let theirs: f64 = c.force - c.corners.iter().filter_map(|x| Some(x.pressure? * x.area)).sum::<f64>();
        println!("{} thin corners carry {:.2e} of the force; {:.3} to {:.3} MPa on the rest, {:.6} of it pressed", c.thin, theirs / c.force, c.lowest().unwrap().0, c.highest().unwrap().0, c.pressed / c.area);
        assert!(c.thin > 0 && c.pressed == c.area && theirs.abs() < 0.01 * c.force);
    }
}

/// The upper ring held at three points of its top and moved 0.2 off the lower one, straight, or tilted besides by 0.01 rad.
fn lifted<'a>(p: &'a Pieces, m: &'a Material, b: f64, tilt: f64) -> BondedStudy<'a> {
    let mut s = p.study(&[m, m]);
    s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
    for (x, y, axes) in [(b, 0.0, [true, true, true]), (-b, 0.0, [false, true, true]), (0.0, b, [false, false, true])] {
        s.supports.push((1, Support::PointMoved { at: Vec3::new(x, y, 8.0), axes, by: Vec3::Z * (0.2 + tilt * x) }));
    }
    s
}

/// FEA-RIM-OPEN (SR1850): a face that is off its seat pulls on nothing. The tie of the rim's mid nodes to the mean of their corners pulled across
/// the gap of a tilted ring: 36.2 MPa where it grips, 34.8 where it slides. On cells too thin for the rim as well. FEA-FALSE-REST (SR1851): and
/// whichever way it is started; started open, under friction, the passes came to rest on 1,213 MPa.
#[test]
fn a_ring_off_its_seat_carries_nothing() {
    let st = lib("steel-s235");
    for (p, b) in [(rings(6.0, 9.0, 12), 9.0), (across(8.0, 12.0, 3, 8), 12.0)] {
        for (kind, slides, mu) in KINDS {
            for tilt in [0.0, 0.01] {
                for (reduced, open) in [(false, false), (false, true), (true, false), (true, true)] {
                    let mut s = lifted(&p, &st, b, tilt);
                    s.contacts = vec![Contact { bodies: [0, 1], slides, mu, over: 0.0, crown: None, conductance: None }];
                    (s.reduced, s.start_open) = (reduced, open);
                    let r = run(&s).unwrap();
                    let worst = r.bodies.iter().map(|x| x.result.worst.von_mises).fold(0.0, f64::max);
                    println!("to {b}, {kind}, tilted by {tilt}: {worst:.1e} MPa, {} pressed", r.contacts[0].pressed);
                    assert!(worst < 1e-7 && r.contacts[0].pressed == 0.0 && r.contacts[0].force == 0.0);
                }
            }
        }
    }
}

/// A FLANGE clamped by 12,000 N and tipped. All pressed, the reading of its rim makes no difference; half open, the old one had it at 115 MPa on
/// this mesh, and the gap pulled.
#[test]
fn a_flange_tipped_until_it_opens() {
    let st = lib("steel-s235");
    let tipped = |n: usize, tip: f64| {
        let p = rings(6.0, 16.0, n);
        let mut s = p.study(&[&st, &st]);
        s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
        for (x, axes) in [(16.0, [true, true, false]), (-16.0, [false, true, false])] {
            s.supports.push((1, Support::Point { at: Vec3::new(x, 0.0, 8.0), axes }));
        }
        let top = || name_where(&p.mesh[1], |x: Vec3| x.z == 8.0);
        s.loads = vec![(1, Load::Force { face: top(), total: Vec3::Z * -12000.0 }), (1, Load::Moment { face: top(), moment: Vec3::Y * tip })];
        s.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: None, over: 0.0, crown: None, conductance: None }];
        let r = run(&s).unwrap();
        let c = &r.contacts[0];
        println!("{n} steps round, tipped by {tip}: {:.4} of it pressed, highest {:.2} MPa, stress {:.2} MPa", c.pressed / c.area, c.highest().unwrap().0, r.bodies[1].result.worst.von_mises);
        assert!((c.force - 12000.0).abs() < 1e-3 && c.thin == 0);
        (c.pressed / c.area, c.highest().unwrap().0, r.bodies[1].result.worst.von_mises)
    };
    // Before SR1850: 30.75 MPa. SR1908: at the place itself 34.29, 34.62 and 34.38 with 12, 24 and 48 steps, where the means were 32.42, 33.30 and 33.51.
    let (pressed, highest, stress) = tipped(12, 60_000.0);
    assert!(pressed == 1.0 && (highest / 34.29 - 1.0).abs() < 2.5e-3 && (stress / 30.75 - 1.0).abs() < 1e-3);
    // Before: 114.95 MPa with 0.444 pressed.
    let (pressed, _, stress) = tipped(12, 120_000.0);
    assert!((pressed - 0.42).abs() < 0.01 && (stress / 158.8 - 1.0).abs() < 0.01);
}

/// Bits of friction on the passes' road, started closed as every document's study is: a ring held, one turned until places slide, one half off its
/// seat and one lifted clear. The digests are those of c0c88b460, before SR1851 touched how a start with open faces begins.
#[test]
fn friction_started_closed_keeps_its_bits() {
    let st = lib("steel-s235");
    let p = rings(5.0, 9.0, 12);
    let mut lift = lifted(&p, &st, 9.0, 0.01);
    lift.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: Some(MU), over: 0.0, crown: None, conductance: None }];
    let mut half = lifted(&p, &st, 9.0, 1e-4);
    half.supports.iter_mut().for_each(|x| if let Support::PointMoved { by, .. } = &mut x.1 { by.z -= 0.2 });
    half.contacts = lift.contacts.clone();
    let got = [turned(&p, &st, 3000.0, None, false), turned(&p, &st, 12_500.0, None, false), half, lift].map(|s| {
        let r = run(&s).unwrap();
        let all = r.bodies.iter().flat_map(|b| b.result.displacement.iter().flat_map(|x| [x.x, x.y, x.z]));
        all.fold(0xcbf29ce484222325u64, |h, x| x.to_bits().to_le_bytes().iter().fold(h, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3)))
    });
    println!("{got:#x?}");
    assert_eq!(got, [0x48a5b2694b690ce1, 0x269b3fd38800c6bd, 0xbd0d183470bd7998, 0xec36146d69fa4922]);
}
