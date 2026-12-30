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
