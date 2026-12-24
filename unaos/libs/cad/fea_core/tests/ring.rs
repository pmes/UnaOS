// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-RIM-TIE (SR1848): a flat ring held by friction and TWISTED, a flange or a washer, against mu times what presses each place by how far it is
//! from what it turns about. Until then a mid node on the ring's curved rim read the mean of its two corners, and in a turn that tie carried torque
//! no friction caps: 1.5 times the hand figure was answered as held.

mod bench;
mod bonded_common;
use bench::name_where;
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
    let ring = || Profile { outer: bench::circle(0.0, 0.0, b, 2.0 * PI, 0), holes: vec![bench::circle(0.0, 0.0, a, -2.0 * PI, 1)] };
    pieces(vec![body(&ring(), 0.0, 4.0), body(&ring(), 4.0, 8.0)], [&steps(a, b, 2), &steps(0.0, 2.0 * PI, n), &steps(0.0, 8.0, 2)], |c| (c.z > 4.0) as usize, polar)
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
