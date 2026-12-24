// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ROUND-SPECKS (LEDGER SR1759): the mesh of a rounding with a cut in it: closed, no edge joined on both the faces beside it (four triangles on one
//! edge), true to its chord, and of well-shaped triangles. Shaft ends rounded and then drilled across, slotted, milled flat and sawn.

mod common;

use brep_core::{Arc2, Brep, Curve, Entity, Frame, Surface, Tol, Vec2, Vec3, area, difference, extrude, fillet, intersection, tessellate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

fn rod(r: f64, o: Vec3, d: Vec3, x: Vec3, l: f64) -> Brep {
    let p = Profile { outer: Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: 0.0, sweep: TAU }, src: EntityId(0) }], area: PI * r * r }, holes: vec![] };
    extrude(&p, &Frame::new(o, d, x).unwrap(), d, l, T).unwrap()
}

fn block(x0: f64, y: (f64, f64), z0: f64) -> Brep {
    let q = [(x0, y.0), (90.0, y.0), (90.0, y.1), (x0, y.1)].map(|(x, y)| Vec2::new(x, y));
    let edges = (0..4).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(i as u32) }).collect();
    extrude(&Profile { outer: Loop { edges, area: (90.0 - x0) * (y.1 - y.0) }, holes: vec![] }, &Frame::new(Vec3::Z * z0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 90.0 - z0, T).unwrap()
}

#[test]
fn two_hundred_meshes_of_cut_roundings() {
    let (mut n, mut on_ring, mut thin, mut worst) = (0, 0usize, 0usize, 0.0f64);
    for (big, rr, seam) in [(12.0, 1.0, 0.0f64), (12.0, 3.0, 0.6), (12.0, 6.0, 0.0), (40.0, 2.0, 0.6)] {
        let shaft = rod(big, Vec3::ZERO, Vec3::Z, Vec3::new(seam.cos(), seam.sin(), 0.0), 30.0);
        let rim = shaft.edges.iter().find(|e| matches!(e.curve, Curve::Circle { f, .. } if f.o.z > 1.0)).unwrap().id;
        let round = fillet(&shaft, &[rim], rr, T).unwrap();
        let hole = |r: f64, dz: f64, y: f64| rod(r, Vec3::new(-90.0, y, 30.0 - rr + dz), Vec3::X, Vec3::Y, 180.0);
        let all = (-90.0, 90.0);
        let cuts = [
            ("a hole", hole(0.3 * rr, 0.0, 0.0)), ("a hole beside the middle", hole(0.3 * rr, 0.0, 0.4 * big)), ("a hole nearly to the top", hole(0.99 * rr, 0.0, 0.0)),
            ("a hole over the rim", hole(0.35 * rr, -0.6 * rr, 0.4 * big)), ("a thin slot", block(big - 0.7 * rr, (-0.2, 0.2), 10.0)), ("a shallow keyway", block(big - 0.3 * rr, (-0.5 * rr, 0.5 * rr), 10.0)),
            ("a deep keyway", block(big - 1.5 * rr, (-0.3 * big, 0.3 * big), 10.0)), ("a flat that grazes", block(big - 0.1 * rr, all, 5.0)), ("a flat", block(big - 0.9 * rr, all, 5.0)),
            ("a flat past the round", block(big - 1.2 * rr, all, 5.0)), ("half its top sawn", block(0.05 * big, all, 30.0 - 0.7 * rr)),
        ];
        for (what, t) in &cuts {
            let what = format!("R {big}, round {rr}, {what}");
            let b = difference(&round, t, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            let (v, a) = (volume(&b).unwrap(), area(&b).unwrap());
            for chord in [1.0, 0.3, 0.1, 0.05, 0.02] {
                let t = tessellate(&b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}"));
                // `boundary_loops` refuses an edge with more than two triangles.
                assert_eq!(t.mesh.boundary_loops().unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}")).len(), 0, "{what} at {chord}: closed");
                let off = (t.mesh.volume(T).unwrap() - v).abs() / (a * chord);
                worst = off.max(worst);
                assert!(off <= 0.26, "{what} at {chord}: {off} of area x chord");
                if chord == 0.05 {
                    assert!(common::max_deviation(&b, &t) <= chord, "{what}: true to its chord");
                }
                for (tri, id) in t.mesh.triangles.iter().zip(&t.face_of) {
                    let Some(Entity::Face(f)) = b.find(*id) else { panic!() };
                    if matches!(b.faces[f as usize].surface, Surface::Torus { .. }) {
                        let p = tri.map(|i| t.mesh.positions[i as usize]);
                        let long = p[0].dist(p[1]).max(p[1].dist(p[2])).max(p[2].dist(p[0]));
                        on_ring += 1;
                        thin += ((p[1] - p[0]).cross(p[2] - p[0]).mag() < 0.05 * long * long) as usize;
                    }
                }
                n += 1;
            }
        }
    }
    println!("{n} meshes, {on_ring} triangles on the roundings, {thin} of them longer than twenty times their height; volume off by {worst:.3} of area x chord at worst");
    assert_eq!(n, 220);
    // Measured: 220,719 triangles, 21,105 of them thin; before SR1759 4,409,493 and 640,769.
    assert!(on_ring < 230_000 && thin < 23_000, "{on_ring} {thin}");
}

/// SAWN-IN-HALF (LEDGER SR1814): half the top of a rounded shaft end sawn off, the saw exactly through the axis, the shaft turned three ways: what is
/// left and what comes off are the shaft, and the turn does not matter. With the shaft's seam square to the saw it was refused, "a sliver thinner than
/// the tolerance": the point asked about lay on the sawn edge.
#[test]
fn half_the_top_sawn_off_through_the_axis() {
    for (big, rr) in [(12.0, 1.0), (12.0, 3.0), (12.0, 6.0), (40.0, 2.0)] {
        let mut left = Vec::new();
        for seam in [0.0f64, 0.6, PI / 2.0] {
            let shaft = rod(big, Vec3::ZERO, Vec3::Z, Vec3::new(seam.cos(), seam.sin(), 0.0), 30.0);
            let rim = shaft.edges.iter().find(|e| matches!(e.curve, Curve::Circle { f, .. } if f.o.z > 1.0)).unwrap().id;
            let round = fillet(&shaft, &[rim], rr, T).unwrap();
            let saw = block(0.0, (-90.0, 90.0), 30.0 - 0.7 * rr);
            let what = format!("R {big}, round {rr}, seam {seam:.2}");
            let (rest, off) = (difference(&round, &saw, T).unwrap_or_else(|e| panic!("{what}: {e:?}")), intersection(&round, &saw, T).unwrap_or_else(|e| panic!("{what}, off: {e:?}")));
            let (v, r, o) = (volume(&round).unwrap(), volume(&rest).unwrap(), volume(&off).unwrap());
            assert!((r + o - v).abs() <= 1e-12 * v, "{what}: {r} and {o} of {v}");
            assert_eq!(tessellate(&rest, 0.1, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{what}");
            left.push(r);
        }
        assert!(left.iter().all(|x| (x - left[0]).abs() <= 1e-12 * x), "{left:?}");
    }
}

/// SAWN-IN-HALF (SR1814): where no point of a strip is clear of its edges, none is taken: it is refused, in a sentence. A strip 5 mm tall on a round of
/// 10 mm, wider and wider.
#[test]
fn a_strip_with_no_point_clear_of_its_edges_is_refused() {
    use brep_core::trim::{Piece, Round, TOO_THIN, sample};
    let s = Round::of(&Surface::Cylinder { f: Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), r: 10.0 }).unwrap();
    let strip = |w: f64| {
        let q = [(0.0, 0.0), (w / 10.0, 0.0), (w / 10.0, 5.0), (0.0, 5.0)];
        vec![(0..4).map(|i| Piece { ua: q[i].0, va: q[i].1, ub: q[(i + 1) % 4].0, vb: q[(i + 1) % 4].1, bow: None }).collect::<Vec<_>>()]
    };
    for w in [1e-7, 1e-6, 2e-6, 3e-6, 3.9e-6] {
        let e = sample(&strip(w), &s, T).unwrap_err();
        assert_eq!(e.words(), TOO_THIN, "{w:e} mm wide");
    }
    for w in [5e-6, 1e-5, 1e-3, 1.0] {
        let (u, v) = sample(&strip(w), &s, T).unwrap();
        assert!(u * 10.0 > 2e-6 && w - u * 10.0 > 2e-6 && v == 2.5, "{w:e} mm wide: {u} {v}");
    }
}

/// HALF-ROUND-FOOT (LEDGER SR1815): a shaft end rounded by half its radius, cut at the very height where the rounding begins: sawn off, sawn half away,
/// turned down to a pin. The ring's tube just reaches the shaft's axis there, so the flat meets the whole ring in a circle and a point, and the rounding
/// holds the circle only. Refused, "a flat face and a rounded edge or a bend only touch there".
#[test]
fn cut_where_half_a_round_begins() {
    let big = 12.0;
    // Half, and a hair to either side: a thousandth of the tolerance, the tolerance, ten of it, a thousandth of a millimetre.
    for hair in [0.0, 1e-9, -1e-9, 1e-6, -1e-6, 1e-5, -1e-5, 1e-3, -1e-3, 1.0, -1.0] {
        let rr = 6.0 + hair;
        for seam in [0.0f64, 0.6, PI / 2.0, 3.0] {
            let shaft = rod(big, Vec3::ZERO, Vec3::Z, Vec3::new(seam.cos(), seam.sin(), 0.0), 30.0);
            let rim = shaft.edges.iter().find(|e| matches!(e.curve, Curve::Circle { f, .. } if f.o.z > 1.0)).unwrap().id;
            let round = fillet(&shaft, &[rim], rr, T).unwrap();
            // Above the foot: the flat's own disc and a quarter round turned about the axis (Pappus: its area and its middle).
            let (d, foot) = (big - rr, 30.0 - rr);
            let cap = PI * d * d * rr + TAU * (d + 4.0 * rr / (3.0 * PI)) * PI * rr * rr / 4.0;
            let all = (-90.0, 90.0);
            let pin = rod(3.0, Vec3::Z * foot, Vec3::Z, Vec3::X, 40.0);
            let ring = difference(&rod(50.0, Vec3::Z * foot, Vec3::Z, Vec3::X, 40.0), &pin, T).unwrap();
            for (what, tool, off) in [("sawn off", block(-90.0, all, foot), cap), ("sawn half away", block(0.0, all, foot), cap / 2.0), ("turned down", ring, cap - PI * 9.0 * rr)] {
                let what = format!("round {rr}, seam {seam:.1}, {what}");
                let (rest, gone) = (difference(&round, &tool, T).unwrap_or_else(|e| panic!("{what}: {e:?}")), intersection(&round, &tool, T).unwrap_or_else(|e| panic!("{what}, off: {e:?}")));
                let (v, r, o) = (PI * big * big * foot + cap, volume(&rest).unwrap(), volume(&gone).unwrap());
                assert!((o - off).abs() <= 1e-12 * v && (r - (v - off)).abs() <= 1e-12 * v, "{what}: {o} and {off}, {r} of {v}");
                for chord in [0.3, 0.05] {
                    for b in [&rest, &gone] {
                        assert_eq!(tessellate(b, chord, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{what}");
                    }
                }
            }
        }
    }
}

/// HALF-ROUND-FOOT (SR1815): a turned cup whose round wall does come down to a point in its middle, and a cutter whose flat floor runs through that point:
/// refused, saying what to do; a tenth of a millimetre lower it takes the point away, and cuts.
#[test]
fn a_floor_through_the_point_in_the_middle() {
    // The wall: a quarter of a ring's tube, from the axis at height 0 up and out to 6 mm at height 6.
    let line = |a: (f64, f64), b: (f64, f64), i: u32| Edge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(i) };
    let edges = vec![
        line((0.0, -10.0), (10.0, -10.0), 0), line((10.0, -10.0), (10.0, 6.0), 1), line((10.0, 6.0), (6.0, 6.0), 2),
        Edge::Arc { arc: Arc2 { centre: Vec2::new(6.0, 0.0), radius: 6.0, start: PI / 2.0, sweep: PI / 2.0 }, src: EntityId(3) }, line((0.0, 0.0), (0.0, -10.0), 4),
    ];
    let area = 160.0 - (36.0 - 9.0 * PI);
    let cup = brep_core::revolve(&Profile { outer: Loop { edges, area }, holes: vec![] }, &Frame::new(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0), Vec3::X).unwrap(), Vec2::ZERO, Vec2::new(0.0, 1.0), TAU, T).unwrap();
    let cutter = |z: f64| rod(20.0, Vec3::Z * z, Vec3::Z, Vec3::X, 40.0);
    let e = difference(&cup, &cutter(0.0), T).unwrap_err();
    assert_eq!(e.words(), "a rounded or tapered face comes to a point in its middle, and the other body's face runs through that point; move the cut so that it takes the point right away, or blunt the point by a small flat first");
    let below = difference(&cup, &cutter(-0.1), T).unwrap();
    assert!((volume(&below).unwrap() - PI * 100.0 * 9.9).abs() < 1e-9);
    // A tenth up the point stays, and a cut across a face that comes to one is refused for that (SR1724).
    assert_eq!(difference(&cup, &cutter(0.1), T).unwrap_err().words(), brep_core::trim::ON_AXIS);
}
