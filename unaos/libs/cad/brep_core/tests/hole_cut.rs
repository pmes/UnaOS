// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! What a hole asks of the boolean (VUG-HOLE-FEATURE, LEDGER SR1560), each against its closed form to 1e-12 of the body:
//! a countersink whose rim is flush with the plate (the cone's own rim circle in the plate's plane is an imprint, never a
//! section of the cone); a blind hole cut part way into a through hole's WALL (a cylinder face seen from inside), at every
//! turn of the two seams and in both orders; and a countersink over the plate's edge, still refused by name.

use brep_core::{Brep, Frame, Refusal, Tol, Vec2, Vec3, difference, extrude, revolve, tessellate, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;
const V0: f64 = 60_000.0;

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// The plate 100 x 60 x 10.
fn plate() -> Brep {
    extrude(&poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 60.0), (0.0, 60.0)]), &Frame::WORLD, Vec3::Z, 10.0, T).unwrap()
}

/// The profile (radius, depth) turned about the vertical axis through (x, y), its mouth at z 10, its seam at `turn`.
fn cutter(x: f64, y: f64, turn: f64, q: &[(f64, f64)]) -> Brep {
    let e = Vec3::new(turn.cos(), turn.sin(), 0.0);
    let f = Frame::new(Vec3::new(x, y, 10.0), e.cross(-Vec3::Z), e).unwrap();
    revolve(&poly(q), &f, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

fn bore(x: f64, turn: f64, deep: f64) -> Brep {
    cutter(x, 30.0, turn, &[(0.0, 0.0), (3.3, 0.0), (3.3, deep), (0.0, deep)])
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap();
    let got = V0 - volume(b).unwrap();
    println!("{what}: removes {got} want {want}");
    assert!(((got - want) / V0).abs() <= 1e-12, "{what}: {got} vs {want}");
    let m = tessellate(b, 0.05, T).unwrap().mesh;
    assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight");
}

#[test]
fn a_flush_countersink_is_the_frustum_and_the_bore() {
    let (r, big) = (3.3f64, 6.0f64);
    for deg in [60.0f64, 90.0, 120.0] {
        let hc = (big - r) / (deg.to_radians() / 2.0).tan();
        let c = |x: f64| cutter(x, 30.0, 0.7, &[(0.0, 0.0), (big, 0.0), (r, hc), (r, 12.0), (0.0, 12.0)]);
        let one = PI * hc * (big * big + big * r + r * r) / 3.0 + PI * r * r * (10.0 - hc);
        let b = difference(&plate(), &c(30.0), T).unwrap();
        check(&format!("countersink {deg}"), &b, one);
        check(&format!("two countersinks {deg}"), &difference(&b, &c(60.0), T).unwrap(), 2.0 * one);
    }
    let over = cutter(4.0, 30.0, 0.7, &[(0.0, 0.0), (big, 0.0), (r, 2.7), (r, 12.0), (0.0, 12.0)]);
    assert!(matches!(difference(&plate(), &over, T), Err(Refusal::Unsupported(_))), "a countersink over the edge meets the side in a hyperbola");
}

#[test]
fn a_blind_hole_cut_into_a_hole_s_wall() {
    let r = 3.3f64;
    let lens = 2.0 * (r * r * (2.5 / r).acos() - 2.5 * (r * r - 2.5 * 2.5).sqrt());
    let want = PI * r * r * 16.0 - lens * 6.0;
    for (ta, tb) in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 2.0), (PI, PI), (3.0, 4.5)] {
        let (a, b) = (bore(30.0, ta, 12.0), bore(35.0, tb, 6.0));
        check(&format!("through then blind, seams {ta} {tb}"), &difference(&difference(&plate(), &a, T).unwrap(), &b, T).unwrap(), want);
        check(&format!("blind then through, seams {ta} {tb}"), &difference(&difference(&plate(), &b, T).unwrap(), &a, T).unwrap(), want);
    }
}
