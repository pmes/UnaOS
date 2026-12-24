// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ROOT-ON-BALL (LEDGER SR1932), the boolean's part of it: two bodies with parts of ONE ball in their skins, those parts lying on each other, joined,
//! cut and what both hold, against spherical segments and caps.

#[path = "common/ball.rs"]
mod ball;

use ball::*;
use brep_core::*;

/// The part of the ball past the flat d from the middle along x, its face turned about z like the barrel's: clear of its own poles.
fn past(d: f64) -> Brep {
    intersection(&barrel(-24.0, 24.0, 2.0), &half(Vec3::X * d, Vec3::X), T).unwrap()
}
fn all(a: &Brep, b: &Brep, va: f64, vb: f64, both: f64, what: &str) {
    for (x, y, vx, vy) in [(a, b, va, vb), (b, a, vb, va)] {
        near(volume(&union(x, y, T).unwrap_or_else(|e| panic!("{what}, joined: {e:?}"))).unwrap(), vx + vy - both, 1e-12, &format!("{what}, joined"));
        near(volume(&intersection(x, y, T).unwrap_or_else(|e| panic!("{what}, both: {e:?}"))).unwrap(), both, 1e-12, &format!("{what}, both"));
        let cut = difference(x, y, T).unwrap_or_else(|e| panic!("{what}, cut: {e:?}"));
        if vx - both > 1e-9 {
            near(volume(&cut).unwrap(), vx - both, 1e-12, &format!("{what}, cut"));
            meshes(&cut, &format!("{what}, cut"));
        } else {
            assert!(cut.solids.is_empty(), "{what}: nothing left");
        }
    }
    meshes(&union(a, b, T).unwrap(), &format!("{what}, joined"));
}

#[test]
fn parts_of_one_ball_lie_on_each_other() {
    // A zone over a part of another, their seams apart and together.
    for turn in [0.0, 1.0] {
        all(&barrel(-20.0, 8.0, 0.0), &barrel(-5.0, 18.0, turn), segment(-20.0, 8.0), segment(-5.0, 18.0), segment(-5.0, 8.0), "zones that overlap");
        all(&barrel(-20.0, 18.0, 0.0), &barrel(-5.0, 8.0, turn), segment(-20.0, 18.0), segment(-5.0, 8.0), segment(-5.0, 8.0), "a zone within a zone");
        // One edge shared, the zones on one side of it, then on either.
        all(&barrel(-20.0, 8.0, 0.0), &barrel(-5.0, 8.0, turn), segment(-20.0, 8.0), segment(-5.0, 8.0), segment(-5.0, 8.0), "zones that end on one edge");
    }
    // A cap on a zone, wholly on it.
    let (a, b) = (barrel(-20.0, 20.0, 0.0), past(18.0));
    let c = cap(R - 18.0);
    near(volume(&b).unwrap(), c, 1e-12, "the cap");
    all(&a, &b, segment(-20.0, 20.0), c, c, "a cap on a zone");
    // Two caps, one within the other.
    all(&past(16.0), &b, cap(R - 16.0), c, c, "a cap within a cap");
}

/// Two zones that only share an edge: one body with the flat between them gone; what both hold is nothing.
#[test]
fn zones_that_meet_in_an_edge() {
    let (a, b) = (barrel(-20.0, 3.0, 0.0), barrel(3.0, 18.0, 0.0));
    let u = union(&a, &b, T).unwrap();
    near(volume(&u).unwrap(), segment(-20.0, 18.0), 1e-12, "joined");
    assert_eq!(u.solids.len(), 1);
    meshes(&u, "zones end to end");
    assert!(intersection(&a, &b, T).unwrap().solids.is_empty());
    near(volume(&difference(&a, &b, T).unwrap()).unwrap(), segment(-20.0, 3.0), 1e-12, "cut");
}

/// Two caps of one ball whose rims only touch at a point: their flats cross there on the ball. Joined they would hang together at it.
#[test]
fn caps_that_touch_at_a_point_are_refused() {
    let a = past(20.0);
    // The rim of a cap of half-angle g, centred at the angle 2 g from the other's, touches the other's rim.
    let g = (20.0f64 / R).acos();
    let n = v((2.0 * g).cos(), (2.0 * g).sin(), 0.0);
    let b = intersection(&barrel(-24.0, 24.0, 4.0), &half(n * 20.0, n), T).unwrap();
    let got = union(&a, &b, T);
    println!("{:?}", got.as_ref().err());
    let said = got.expect_err("a point is no joint").words();
    println!("{said}");
    assert!(!said.is_empty());
}

/// One ball: middles and radii that differ by a thousandth of the tolerance in all, and no more.
#[test]
fn what_one_ball_is() {
    let a = barrel(-20.0, 8.0, 0.0);
    let moved = |d: Vec3| barrel(-5.0, 18.0, 1.0).transformed(&Transform::from_translation(d)).unwrap();
    for (d, ok) in [(0.9e-9, true), (1.1e-9, false), (0.9e-6, false)] {
        for way in [Vec3::X, Vec3::Z] {
            let got = union(&a, &moved(way * d), T);
            if ok {
                // Off by no more than the move over a zone's widest disc.
                let miss = volume(&got.unwrap()).unwrap() - segment(-20.0, 18.0);
                assert!(miss.abs() <= d * core::f64::consts::PI * R * R, "{miss:e}");
            } else {
                assert_eq!(got, Err(Refusal::Unsupported(boolean::NEARLY_ONE_BALL)), "{d:e} along {way:?}");
            }
        }
    }
}

/// A part that holds a pole is refused in words, and two whole balls as they were.
#[test]
fn a_part_with_a_pole_is_refused() {
    let s = primitives::sphere(R, T).unwrap();
    for (a, b) in [(barrel(-20.0, 8.0, 0.0), s.clone()), (s.clone(), s)] {
        match union(&a, &b, T) {
            Err(e @ Refusal::Contact { what: "coincident cone, sphere or torus faces", .. }) => assert!(e.words().starts_with("two tapered or rounded faces lie on each other"), "{}", e.words()),
            x => panic!("{:?}", x.map(|b| volume(&b))),
        }
    }
}
