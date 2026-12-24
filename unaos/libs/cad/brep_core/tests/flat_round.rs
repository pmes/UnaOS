// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FLAT-INTO-ROUND (LEDGER SR1751): a flat that touches a round along the flat's own edge: a bar with a disc of its own width on its end,
//! a slot cut as a box and two holes, an ear, a hinge's knuckles standing on its leaf. Each to its closed form.

use brep_core::{Arc2, Brep, Frame, Refusal, Surface, Tol, Vec2, Vec3, difference, extrude, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

fn frame(o: Vec3, z: Vec3, x: Vec3) -> Frame {
    Frame::new(o, z, x).unwrap()
}
/// A box over [x0, x1] x [y0, y1] of `f`, `h` along its z.
fn block(f: &Frame, x: (f64, f64), y: (f64, f64), h: f64) -> Brep {
    let q = [(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1)].map(|(a, b)| Vec2::new(a, b));
    let edges = (0..4).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(i as u32) }).collect();
    extrude(&Profile { outer: Loop { edges, area: (x.1 - x.0) * (y.1 - y.0) }, holes: vec![] }, f, f.z, h, T).unwrap()
}
fn rod(f: &Frame, x: f64, y: f64, r: f64, h: f64) -> Brep {
    let arc = Edge::Arc { arc: Arc2 { centre: Vec2::new(x, y), radius: r, start: 0.0, sweep: TAU }, src: EntityId(9) };
    extrude(&Profile { outer: Loop { edges: vec![arc], area: PI * r * r }, holes: vec![] }, f, f.z, h, T).unwrap()
}
/// Sound, to `want` within 1e-12, watertight at three chords; the number of faces it should have.
fn check(what: &str, b: Result<Brep, Refusal>, want: f64, faces: usize) -> Brep {
    let b = b.unwrap_or_else(|e| panic!("{what}: {e:?}"));
    validate(&b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(&b).unwrap();
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(&b, chord, T).unwrap().mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
    }
    assert_eq!(b.faces.len(), faces, "{what}: faces");
    b
}
fn up() -> Frame {
    frame(Vec3::ZERO, Vec3::Z, Vec3::X)
}
fn says(r: Result<Brep, Refusal>) -> String {
    let e = r.expect_err("refused");
    e.sentence().unwrap_or_else(|| panic!("no sentence: {e:?}"))
}

/// The bar 60 by 20 by 8, a disc r 10 at each end, as thick as the bar, thicker, thinner; either body first; the discs' seams anywhere.
#[test]
fn a_bar_with_a_disc_on_each_end() {
    let half = PI * 100.0 / 2.0;
    for turn in [0.0, 0.4, PI / 2.0, 2.0, -PI / 2.0, 4.0] {
        // The same disc, its frame turned about it.
        let disc = |x: f64, h: f64| rod(&frame(Vec3::new(x, 0.0, 0.0), Vec3::Z, Vec3::new(turn.cos(), turn.sin(), 0.0)), 0.0, 0.0, 10.0, h);
        for (h, faces) in [(8.0, 6), (12.0, 8), (5.0, 10)] {
            let bar = block(&up(), (0.0, 60.0), (-10.0, 10.0), 8.0);
            let more = 2.0 * (half * h + half * (h - 8.0_f64).max(0.0));
            let one = |a: &Brep, x: f64, first: bool| if first { union(a, &disc(x, h), T) } else { union(&disc(x, h), a, T) };
            for first in [true, false] {
                let what = format!("discs {h} thick, seam {turn:.2}, bar first {first}");
                let a = one(&bar, 0.0, first).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                check(&what, one(&a, 60.0, first), 9600.0 + more, faces);
            }
        }
    }
}

/// A slot is one body whichever of its box and its two round ends is cut first, and the hole drawn as one outline.
#[test]
fn a_slot_cut_as_a_box_and_two_holes() {
    let plate = block(&up(), (-30.0, 30.0), (-15.0, 15.0), 6.0);
    let (mid, a, b) = (block(&up(), (-8.0, 8.0), (-4.0, 4.0), 6.0), rod(&up(), -8.0, 0.0, 4.0, 6.0), rod(&up(), 8.0, 0.0, 4.0, 6.0));
    let want = 10800.0 - 768.0 - PI * 16.0 * 6.0;
    for (i, order) in [[&mid, &a, &b], [&a, &mid, &b], [&a, &b, &mid]].into_iter().enumerate() {
        let mut g = Ok(plate.clone());
        for t in order {
            g = difference(&g.unwrap_or_else(|e| panic!("order {i}: {e:?}")), t, T);
        }
        check(&format!("order {i}"), g, want, 10);
    }
}

/// An ear: a round as wide as the fork, on its top.
#[test]
fn an_ear_drawn_as_a_round_on_a_box() {
    let f = frame(Vec3::new(0.0, -15.0, 0.0), -Vec3::Y, Vec3::X);
    let f = Frame { o: Vec3::new(0.0, 15.0, 0.0), ..f };
    let (box_, round) = (block(&f, (-15.0, 15.0), (0.0, 40.0), 30.0), rod(&f, 0.0, 40.0, 15.0, 30.0));
    check("ear", union(&box_, &round, T), 36000.0 + PI * 225.0 / 2.0 * 30.0, 6);
    check("round first", union(&round, &box_, T), 36000.0 + PI * 225.0 / 2.0 * 30.0, 6);
}

/// Knuckles standing on a leaf, their undersides in its underside; the pin's hole just touches the leaf's top.
#[test]
fn knuckles_on_a_leaf() {
    let f = frame(Vec3::ZERO, -Vec3::Y, Vec3::X);
    let mut g = block(&f, (0.0, 30.0), (0.0, 2.0), 60.0);
    for i in 0..3 {
        g = union(&g, &rod(&Frame { o: Vec3::new(0.0, -24.0 * i as f64, 0.0), ..f }, 0.0, 4.5, 4.5, 12.0), T).unwrap_or_else(|e| panic!("knuckle {i}: {e:?}"));
    }
    // The leaf's part inside a knuckle: from the knuckle's underside to z 2, over x 0 to sqrt(4.5^2 - 2.5^2).
    let x = (4.5f64 * 4.5 - 2.5 * 2.5).sqrt();
    let shared = x * 2.0 - 4.5 * x + (x * 2.5 + 4.5 * 4.5 * (x / 4.5).asin()) / 2.0;
    let solid = 3600.0 + 36.0 * (PI * 4.5 * 4.5 - shared);
    check("the leaf with its knuckles", Ok(g.clone()), solid, 14);
    let pin = rod(&Frame { o: Vec3::new(0.0, 1.0, 0.0), ..f }, 0.0, 4.5, 2.5, 62.0);
    check("and the pin's hole", difference(&g, &pin, T), solid - 36.0 * PI * 6.25, 17);
}

/// Near misses. Within Tol.lin of touching it is the touching body, or refused; past it, a bar that sticks out keeps the strip it
/// sticks out by, to the sum of its parts, and one that falls short is cut where it meets the disc. No face is narrower than Tol.lin.
#[test]
fn a_bar_a_little_too_wide_or_narrow() {
    let disc = rod(&up(), 0.0, 0.0, 10.0, 8.0);
    let mut built = 0;
    for m in [1e-8, 1e-7, 5e-7, 1e-6, 1.5e-6, 2e-6, 3e-6, 1e-5, 1e-4, 1e-3, 1e-2] {
        for d in [m, -m] {
            let bar = block(&up(), (0.0, 60.0), (-10.0 - d, 10.0 + d), 8.0);
            let w = 10.0 + d;
            // Outside the disc: the bar less the half disc, but for the caps of a disc wider than the bar, which the bar never held.
            let x = (100.0 - w * w).max(0.0).sqrt();
            let caps = if d < 0.0 { 100.0 * (x / 10.0).asin() - w * x } else { 0.0 };
            for (b, first) in [(union(&bar, &disc, T), "bar"), (union(&disc, &bar, T), "disc")] {
                let what = format!("{d:e}, {first} first");
                match b {
                    Ok(b) => {
                        built += 1;
                        let faces = if d > 1e-6 { 8 } else { 6 };
                        let want = (120.0 * w + PI * 50.0 + caps) * 8.0;
                        validate(&b, T).unwrap();
                        let got = volume(&b).unwrap();
                        // The strip's place is known to Tol.lin on a face of 2 (60 + 10) by 8.
                        assert!((got - want).abs() <= 1120.0 * 1e-6, "{what}: {got} vs {want}");
                        assert_eq!(b.faces.len(), faces, "{what}");
                        for e in &b.edges {
                            let long = (0..16).map(|i| e.curve.point(e.t0 + (e.t1 - e.t0) * i as f64 / 16.0).dist(e.curve.point(e.t0 + (e.t1 - e.t0) * (i + 1) as f64 / 16.0))).sum::<f64>();
                            assert!(long > T.lin, "{what}: an edge {long:e} long");
                        }
                    }
                    Err(e) => {
                        assert!((1e-6..=2e-6).contains(&d), "{what}: {e:?}");
                        assert!(e.sentence().unwrap().starts_with("two edges lie within a few millionths of a millimetre"), "{what}: {e:?}");
                    }
                }
            }
        }
    }
    assert_eq!(built, 38, "all but three widths, either way round");
}

/// What stays refused, in words: a round that lies on a flat's middle or on its edge, a hole that grazes a side, a disc of the bar's width
/// part way along it.
#[test]
fn what_only_touches_is_refused_in_words() {
    let plate = block(&up(), (0.0, 60.0), (-10.0, 10.0), 8.0);
    let f = frame(Vec3::new(0.0, 12.0, 0.0), -Vec3::Y, Vec3::X);
    let lying = |x: f64| rod(&f, x, 13.0, 5.0, 24.0);
    let disc = |z: f64, h: f64| rod(&Frame { o: Vec3::Z * z, ..up() }, 30.0, 0.0, 10.0, h);
    let (face, edge, along) = ("an edge only touches a round face there", "an edge only touches a round edge there", "the bodies would hang together along one edge only");
    for (what, r, words) in [
        ("a rod lying on the plate", union(&plate, &lying(30.0), T), face),
        ("a rod on the plate's edge", union(&plate, &lying(0.0), T), along),
        ("a hole that grazes the end", difference(&plate, &rod(&f, 5.0, 4.0, 4.0, 24.0), T), face),
        ("a hole that grazes a side", difference(&plate, &rod(&up(), 30.0, 5.0, 5.0, 8.0), T), edge),
        ("a hole of the bar's width part way along", difference(&plate, &disc(-1.0, 10.0), T), face),
        ("a pocket of the bar's width", difference(&plate, &disc(4.0, 5.0), T), face),
    ] {
        let said = says(r);
        assert!(said.starts_with(words) && said.contains("; "), "{what}: {said}");
    }
    // Nothing of a rod on the edge is inside the plate: taking it away leaves the plate.
    assert_eq!(volume(&difference(&plate, &lying(0.0), T).unwrap()).unwrap(), 9600.0);
}

/// The disc's wall past the bar is one face, its seam on the line the bar's side touches.
#[test]
fn the_wall_left_is_one_face() {
    let b = union(&block(&up(), (0.0, 60.0), (-10.0, 10.0), 8.0), &rod(&up(), 60.0, 0.0, 10.0, 8.0), T).unwrap();
    let round: Vec<_> = b.faces.iter().filter(|f| matches!(f.surface, Surface::Cylinder { .. })).collect();
    assert_eq!(round.len(), 1);
    let uv = round[0].uv.unwrap();
    assert!((uv.u1 - uv.u0 - PI).abs() < 1e-12);
}
