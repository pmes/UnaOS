// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! NEAR-OUTLINES (LEDGER SR1999): a flat face whose outlines run nearer each other than a coarse chord, drawn finer instead of refused.

mod common;

use brep_core::primitives::cylinder;
use brep_core::{Refusal, Tol, Transform, Vec3, area, difference, tessellate, union, volume};
use common::{manifold_chi, mesh_volume};

const T: Tol = Tol::DEFAULT;

/// A plate 50 round and 4 thick with a boss 20 round on it, `gap` in from the plate's edge, the boss's seam turned by `seam`.
fn plate(gap: f64, seam: f64) -> brep_core::Brep {
    let turn = Transform::from_rotation(brep_core::Quat::from_axis_angle(Vec3::Z, seam).unwrap()).unwrap();
    let boss = cylinder(20.0, 10.0, T).unwrap().transformed(&turn).unwrap().transformed(&Transform::from_translation(Vec3::new(30.0 - gap, 0.0, 4.0))).unwrap();
    union(&cylinder(50.0, 4.0, T).unwrap(), &boss, T).unwrap()
}

#[test]
fn a_boss_near_the_plates_edge() {
    let mut n = [0, 0];
    for gap in [0.33, 0.1, 0.02, 0.002] {
        for seam in [0.0, 0.05, 0.4, 1.0] {
            let b = plate(gap, seam);
            for chord in [1.0, 0.3, 0.05] {
                let m = tessellate(&b, chord, T).unwrap_or_else(|e| panic!("{gap} {seam} {chord}: {e:?}")).mesh;
                assert_eq!(manifold_chi(&m), Ok(2), "{gap} {seam} {chord}");
                let off = (mesh_volume(&m) - volume(&b).unwrap()).abs();
                assert!(off < area(&b).unwrap() * chord, "{gap} {seam} {chord}: {off}");
                n[(m.triangles.len() > 1000) as usize] += 1;
            }
        }
    }
    println!("{n:?} under and over a thousand triangles");
}

/// Nearer than the finest drawing tried: the refusal it was, the face named.
#[test]
fn nearer_than_the_finest() {
    let b = plate(3e-6, 0.4);
    let e = tessellate(&b, 1.0, T).map(|m| m.mesh.triangles.len());
    println!("{e:?}");
    assert!(matches!(e, Err(Refusal::Triangulation { .. })), "{e:?}");
    assert_eq!(e.unwrap_err().words(), "two edges of a face run so close to each other there that the face cannot be drawn between them; move one of them further off, or onto the other");
}

/// No long wait before a refusal: a face of more than 1,500 points is not drawn finer. At 1e-4 mm and a fine chord it would be found at 12,716 triangles, in 1.2 s
/// (release) where the refusal takes 0.14; it was refused before too.
#[test]
fn it_gives_up_while_it_is_quick() {
    let said: Vec<bool> = [0.0, 0.05, 0.4, 1.0].iter().map(|&s| tessellate(&plate(1e-4, s), 0.05, T).is_ok()).collect();
    println!("{said:?}");
    assert!(said.contains(&false));
}

/// A through hole is as long as the farthest point of the body's drawing at 1 mm needs (doc_core hole.rs). Which drawing that was makes no body: the farthest point of a
/// coarse one and of finer ones differ by no more than the chord allows, the length's own margin is a whole chord, and the drilled bodies are one to the last bit.
#[test]
fn which_drawing_it_was_makes_no_other_hole() {
    // A corner is the farthest point: the length is the same. On a round plate it is a point of the rim.
    let block = union(&brep_core::primitives::box_(80.0, 60.0, 12.0, T).unwrap(), &cylinder(9.0, 20.0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(30.0, 30.0, 0.0))).unwrap(), T).unwrap();
    for (what, b, at, same) in [("a block", block, Vec3::new(60.0, 20.0, 0.0), true), ("a round plate", plate(0.6, 0.4), Vec3::new(-20.0, 7.0, 0.0), false)] {
        let far = |chord: f64| tessellate(&b, chord, T).unwrap().mesh.positions.iter().map(|p| (*p - at).mag()).fold(0.0, f64::max);
        let drilled = |far: f64| {
            let long = 2.0 * (far + 1.0) + 1.0;
            let d = cylinder(3.0, long, T).unwrap().transformed(&Transform::from_translation(Vec3::new(at.x, at.y, at.z - 1.0))).unwrap();
            difference(&b, &d, T).unwrap()
        };
        let (coarse, first) = (far(1.0), drilled(far(1.0)));
        for chord in [0.25, 0.0625, 0.01] {
            let (fine, g) = (far(chord), drilled(far(chord)));
            println!("{what}: {coarse} at 1 mm, {fine} at {chord}");
            assert!((fine - coarse).abs() <= if same { 1e-12 } else { 0.5 }, "{what}");
            assert_eq!((volume(&g).unwrap().to_bits(), area(&g).unwrap().to_bits(), g.faces.len()), (volume(&first).unwrap().to_bits(), area(&first).unwrap().to_bits(), first.faces.len()), "{what}");
        }
        assert!((volume(&first).unwrap() - volume(&b).unwrap() + 9.0 * std::f64::consts::PI * if same { 12.0 } else { 4.0 }).abs() < 1e-9, "{what}");
    }
}

/// The stop is met only by a drawing that has crossed itself, which was refused before there was one: a face of far more points that is drawn at the first try is drawn.
/// A plate with 300 holes, and a wheel of 400 teeth with round roots, at the screen's chord, a thousandth of their size.
#[test]
fn a_face_of_many_points_is_drawn() {
    use brep_core::{Arc2, Frame, Vec2, extrude};
    use sketch_core::{Edge, EntityId, Loop, Profile};
    use std::f64::consts::{PI, TAU};
    let up = Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap();
    let line = |a: Vec2, b: Vec2, k: usize| Edge::Line { from: a, to: b, src: EntityId(k as u32) };
    let (a, b) = (200.0, 150.0);
    let q = [Vec2::new(0.0, 0.0), Vec2::new(a, 0.0), Vec2::new(a, b), Vec2::new(0.0, b)];
    let holes: Vec<Loop> = (0..300).map(|i| Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(5.0 + 10.0 * (i % 20) as f64, 5.0 + 10.0 * (i / 20) as f64), radius: 3.0, start: 0.0, sweep: -TAU }, src: EntityId(10 + i) }], area: -9.0 * PI }).collect();
    let sieve = extrude(&Profile { outer: Loop { edges: (0..4).map(|i| line(q[i], q[(i + 1) % 4], i)).collect(), area: a * b }, holes }, &up, Vec3::Z, 5.0, T).unwrap();
    // A tooth: out along a radius, a round tip, back in, a round root.
    let n = 400;
    let at = |r: f64, t: f64| Vec2::new(r * t.cos(), r * t.sin());
    let mut edges = Vec::new();
    for i in 0..n {
        let t = TAU / n as f64 * i as f64;
        let (p, s) = (TAU / n as f64 / 2.0, 4 * i);
        let arc = |r: f64, t: f64, k: usize| Edge::Arc { arc: Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: t, sweep: p }, src: EntityId(k as u32) };
        edges.extend([arc(100.0, t, s), line(at(100.0, t + p), at(98.0, t + p), s + 1), arc(98.0, t + p, s + 2), line(at(98.0, t + 2.0 * p), at(100.0, t + 2.0 * p), s + 3)]);
    }
    let area2 = PI * (100.0 * 100.0 + 98.0 * 98.0) / 2.0;
    let wheel = extrude(&Profile { outer: Loop { edges, area: area2 }, holes: vec![] }, &up, Vec3::Z, 5.0, T).unwrap();
    for (what, b, size, want, chi) in [("the sieve", sieve, 250.0, 5.0 * (a * b - 300.0 * 9.0 * PI), 2 - 600), ("the wheel", wheel, 283.0, 5.0 * area2, 2)] {
        let m = tessellate(&b, size * 1e-3, T).unwrap().mesh;
        assert_eq!(manifold_chi(&m), Ok(chi), "{what}");
        assert!((volume(&b).unwrap() / want - 1.0).abs() < 1e-12 && (mesh_volume(&m) - want).abs() < area(&b).unwrap() * size * 1e-3, "{what}");
        // Points of its top: each stands on the rim of that one face.
        let top = m.positions.iter().filter(|p| (p.z - 5.0).abs() < 1e-9).count();
        println!("{what}: {top} points round its top");
        assert!(top > 1500, "{what}: {top}");
    }
}
