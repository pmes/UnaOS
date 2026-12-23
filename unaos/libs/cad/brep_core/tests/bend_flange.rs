// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FLANGE-ON-BEND (LEDGER SR1753): a flange, a straight pipe or a second bend set straight on the end of a pipe's bare bend. Pappus for the
//! bend, a ring for the rest.

use brep_core::{Arc2, Brep, Frame, Refusal, Tol, Vec2, Vec3, difference, extrude, intersection, revolve, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

fn ring(ri: f64, ro: f64, x: f64) -> Profile {
    let circle = |r: f64, turn: f64, id: u32| Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(x, 0.0), radius: r, start: 0.0, sweep: turn }, src: EntityId(id) }], area: turn * r * r / 2.0 };
    Profile { outer: circle(ro, TAU, 0), holes: if ri > 0.0 { vec![circle(ri, -TAU, 1)] } else { vec![] } }
}
fn area(ri: f64, ro: f64) -> f64 {
    PI * (ro * ro - ri * ri)
}
/// A pipe `ri` to `ro` bent `turn` round the y axis at radius 50, its first end at x 50 in the flat z 0; it bends towards -z.
fn bend(ri: f64, ro: f64, turn: f64) -> Brep {
    let f = Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap();
    revolve(&ring(ri, ro, 50.0), &f, Vec2::ZERO, Vec2::new(0.0, 1.0), turn, T).unwrap()
}
/// A ring about the line x 50, y 0, from z 0 up (or, `h` negative, down).
fn flange(ri: f64, ro: f64, h: f64) -> Brep {
    turned(ri, ro, h, 0.0)
}
/// The same, its seams at angle `seam`.
fn turned(ri: f64, ro: f64, h: f64, seam: f64) -> Brep {
    let d = if h > 0.0 { Vec3::Z } else { -Vec3::Z };
    extrude(&ring(ri, ro, 0.0), &Frame::new(Vec3::X * 50.0, d, Vec3::new(seam.cos(), seam.sin(), 0.0)).unwrap(), d, h.abs(), T).unwrap()
}
fn check(what: &str, b: Result<Brep, Refusal>, want: f64) {
    let b = b.unwrap_or_else(|e| panic!("{what}: {e:?} {}", e.words()));
    validate(&b, T).unwrap();
    let got = volume(&b).unwrap();
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    assert_eq!(b.solids.len(), 1);
    for chord in [0.3, 0.1, 0.03] {
        assert_eq!(tessellate(&b, chord, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
    }
}

#[test]
fn a_flange_on_the_end_of_a_bare_bend() {
    for turn in [PI / 2.0, PI / 6.0, PI] {
        let tube = area(14.0, 17.0) * 50.0 * turn;
        for (what, ri, ro) in [("a flange", 14.0, 32.0), ("a straight pipe", 14.0, 17.0), ("a narrower collar", 14.0, 15.5), ("one with a wider bore", 15.0, 32.0)] {
            let (b, f) = (bend(14.0, 17.0, turn), flange(ri, ro, 8.0));
            // Which way the bend goes from its end is the revolve's; the flange stands on the other side.
            let out = if b.vertices.iter().any(|v| v.p.z > 1.0) { flange(ri, ro, -8.0) } else { f };
            check(&format!("{what}, {turn:.2} turned"), union(&b, &out, T), tube + area(ri, ro) * 8.0);
            check(&format!("{what} first, {turn:.2} turned"), union(&out, &b, T), tube + area(ri, ro) * 8.0);
            // They share no metal, and taking one from the other leaves it whole.
            assert_eq!(intersection(&b, &out, T).unwrap().solids.len(), 0, "{what}");
            assert!((volume(&difference(&b, &out, T).unwrap()).unwrap() - tube).abs() < 1e-8, "{what}");
        }
    }
    // The flange drawn at any turn: its seams are brought to the bend's.
    for seam in [0.4, PI / 2.0, 3.0] {
        for (ri, ro) in [(14.0, 32.0), (14.0, 17.0), (15.0, 32.0)] {
            let b = bend(14.0, 17.0, PI / 2.0);
            let f = turned(ri, ro, if b.vertices.iter().any(|v| v.p.z > 1.0) { -8.0 } else { 8.0 }, seam);
            let want = area(14.0, 17.0) * 25.0 * PI + area(ri, ro) * 8.0;
            check(&format!("{ri} to {ro}, seam {seam}"), union(&b, &f, T), want);
            check(&format!("{ri} to {ro}, seam {seam}, flange first"), union(&f, &b, T), want);
        }
    }
    // A solid bar's bend and a blind flange over it.
    let b = bend(0.0, 17.0, PI / 2.0);
    let h = if b.vertices.iter().any(|v| v.p.z > 1.0) { -8.0 } else { 8.0 };
    check("a blind flange", union(&b, &flange(0.0, 32.0, h), T), area(0.0, 17.0) * 25.0 * PI + area(0.0, 32.0) * 8.0);
}

/// Drawn back over the bend the flange's straight bore and the bent one are two shapes: refused, with what to do.
#[test]
fn over_the_bend_it_says_which_way_to_draw_it() {
    let b = bend(14.0, 17.0, PI / 2.0);
    let back = if b.vertices.iter().any(|v| v.p.z > 1.0) { 8.0 } else { -8.0 };
    for (ri, ro) in [(14.0, 32.0), (17.0, 32.0), (14.0, 17.0)] {
        let e = union(&b, &flange(ri, ro, back), T).unwrap_err();
        assert_eq!(e, Refusal::Unsupported(brep_core::boolean::OVER_BEND), "{ri} to {ro}");
        assert!(e.words().ends_with("draw the flange or the collar outward from the end of the bend, or give the bend a straight end, a line before the arc in its path"));
    }
}

/// Every refusal has words, and none is the program's own dump.
#[test]
fn every_refusal_has_words() {
    use brep_core::{Id, SurfaceKind::*};
    let (a, b) = (Id(1), Id(2));
    for r in [
        Refusal::Undecidable, Refusal::Unsupported("a thing said"), Refusal::NotClosedForm { a: Cylinder, b: Cone }, Refusal::BadParam("profile arc radius"), Refusal::NotClosed { edge: a },
        Refusal::RadiusTooLarge { edge: a, max: 3.0 }, Refusal::CornerNotBlended { vertex: a, reason: "partial" }, Refusal::Contact { what: "something new", a, b }, Refusal::CoEdgeCount { edge: a, uses: 4 },
        Refusal::ObliqueArc, Refusal::ProfileCrossesAxis, Refusal::Euler { shell: 0, chi: 3 }, Refusal::RimBlocked { edge: a, by: b },
    ] {
        let w = r.words();
        assert!(w.contains(' ') && !w.contains("Id(") && !w.contains('{') && !w.contains("::"), "{w}");
    }
    assert_eq!(Refusal::BadParam("profile arc radius").words(), "the profile arc radius given makes no shape; it must be greater than zero");
}
