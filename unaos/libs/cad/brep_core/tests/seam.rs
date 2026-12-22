// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SEAM-TURN (LEDGER SR1652): booleans of bodies whose round faces lie on one cylinder with their seams apart: a turned sketch, a
//! cutter drawn from the other side, a flange slid on a bent pipe. Each gives the solid, face for face, that seams on one line give;
//! volumes to 1e-12 of the closed form; what keeps its seam and what is still refused.

use brep_core::{Arc2, Brep, Curve, Frame, Op, Refusal, Tol, Vec2, Vec3, extrude, fillet, sweep, tessellate, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const T: Tol = Tol::DEFAULT;

fn ring(r: f64, s: f64, k: u32) -> Loop {
    let arc = Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: 0.0, sweep: s * TAU };
    Loop { edges: vec![Edge::Arc { arc, src: EntityId(k) }], area: s * PI * r * r }
}

/// A disc r (bored q when positive) from `o` along `z`, h long, its sketch's x (and so its seam) along `x`.
fn disc(o: Vec3, z: Vec3, x: Vec3, r: f64, q: f64, h: f64) -> Brep {
    let holes = if q > 0.0 { vec![ring(q, -1.0, 2)] } else { vec![] };
    extrude(&Profile { outer: ring(r, 1.0, 1), holes }, &Frame::new(o, z, x).unwrap(), z, h, T).unwrap()
}

fn check(what: &str, b: &Brep, want: f64, faces: usize) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    println!("{what}: {got} want {want}");
    assert!((got / want - 1.0).abs() <= 1e-12, "{what}: {got} vs {want}");
    assert_eq!(b.faces.len(), faces, "{what}");
    for chord in [0.3, 0.1, 0.03] {
        assert_eq!(tessellate(b, chord, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
    }
}

fn go(a: &Brep, b: &Brep, op: Op) -> Result<Brep, Refusal> {
    brep_core::boolean::combine(a, b, op, T).map(|r| r.0)
}

#[test]
fn overlapping_bands_meet_whatever_way_their_sketches_face() {
    let a = disc(Vec3::ZERO, Vec3::Z, Vec3::X, 2.0, 0.0, 10.0);
    for deg in [0.0f64, 1.0, 90.0, 180.0, 299.0] {
        let x = Vec3::new(deg.to_radians().cos(), deg.to_radians().sin(), 0.0);
        for (way, o, z) in [("up", 5.0, Vec3::Z), ("down", 15.0, -Vec3::Z)] {
            let b = disc(Vec3::Z * o, z, x, 2.0, 0.0, 10.0);
            let what = |w: &str| format!("{w}, {way}, {deg} degrees");
            // Two axes that oppose leave the joined wall as two faces, seams on one line or not.
            check(&what("join"), &go(&a, &b, Op::Union).unwrap(), 60.0 * PI, if way == "up" { 3 } else { 4 });
            check(&what("common"), &go(&a, &b, Op::Intersection).unwrap(), 20.0 * PI, 3);
            check(&what("cut"), &go(&a, &b, Op::Difference).unwrap(), 20.0 * PI, 3);
            check(&what("cut the other way"), &go(&b, &a, Op::Difference).unwrap(), 20.0 * PI, 3);
        }
    }
}

/// A pipe 17 / 14 with a bend and a straight end 30 long. Its wall borders the bend, so its seam stays; the flange's turns, whichever
/// body comes first.
#[test]
fn a_flange_slides_on_a_bent_pipe() {
    let profile = Profile { outer: ring(17.0, 1.0, 1), holes: vec![ring(14.0, -1.0, 2)] };
    let across = Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap();
    let path = [
        Edge::Arc { arc: Arc2 { centre: Vec2::new(50.0, 0.0), radius: 50.0, start: PI, sweep: -FRAC_PI_2 }, src: EntityId(12) },
        Edge::Line { from: Vec2::new(50.0, 50.0), to: Vec2::new(80.0, 50.0), src: EntityId(13) },
    ];
    let pipe = sweep(&profile, &across, &path, &Frame::WORLD, &|e, r| EntityId(100 * r.0 + e.0), T).unwrap();
    let want = PI * 93.0 * (25.0 * PI + 30.0) + PI * (900.0 - 289.0) * 8.0;
    let seams = |b: &Brep| -> Vec<Vec3> { b.edges.iter().filter(|e| matches!(e.curve, Curve::Line { .. })).map(|e| e.curve.point(e.t0)).collect() };
    let mut count = Vec::new();
    for x in [Vec3::Z, -Vec3::Y, Vec3::new(0.0, 0.6, 0.8)] {
        let flange = disc(Vec3::new(80.0, 50.0, 0.0), -Vec3::X, x, 30.0, 14.0, 8.0);
        for (k, (a, b)) in [(&pipe, &flange), (&flange, &pipe)].into_iter().enumerate() {
            let r = go(a, b, Op::Union).unwrap();
            count.push(r.faces.len());
            check(&format!("flange, x {x:?}"), &r, want, count[k]);
            // The pipe's own seams are where they were: one along each wall of the straight run.
            assert!(seams(&pipe).iter().filter(|p| seams(&r).iter().any(|q| q.dist(**p) < 1e-9)).count() >= 1);
        }
    }
}

#[test]
fn a_band_between_two_rounded_rims_keeps_its_seam_and_the_pair_is_refused() {
    let peg = |x: Vec3, o: f64| {
        let b = disc(Vec3::Z * o, Vec3::Z, x, 2.0, 0.0, 10.0);
        let rims: Vec<_> = b.edges.iter().filter(|e| matches!(e.curve, Curve::Circle { .. })).map(|e| e.id).collect();
        fillet(&b, &rims, 0.5, T).unwrap()
    };
    let got = go(&peg(Vec3::X, 0.0), &peg(Vec3::Y, 5.0), Op::Union);
    assert!(matches!(got, Err(Refusal::Contact { what: "partial overlap of coincident cylinder faces", .. })), "{got:?}");
    // One of them plain, within the other's band: its seam turns, either way round.
    let (a, plain) = (peg(Vec3::X, 0.0), disc(Vec3::Z * 2.0, Vec3::Z, Vec3::Y, 2.0, 0.0, 5.0));
    check("a peg and a disc in it", &go(&a, &plain, Op::Union).unwrap(), volume(&a).unwrap(), a.faces.len());
    check("a disc and the peg round it", &go(&plain, &a, Op::Intersection).unwrap(), 20.0 * PI, 3);
}
