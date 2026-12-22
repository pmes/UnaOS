// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FOOT-ROUND (LEDGER SR1650): the foot of a wall narrower than the plate it stands on, rounded or chamfered: the round runs the wall's
//! width and its ends lie in the wall's own sides. Volumes to 1e-12 of the closed form, watertight at three chords; what bounds the
//! radius; all four sides at once still refused.

use brep_core::{Brep, Frame, Refusal, Surface, Tol, Vec2, Vec3, chamfer, difference, extrude, fillet, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::PI;

const T: Tol = Tol::DEFAULT;

fn block(x: (f64, f64), y: (f64, f64), z: (f64, f64)) -> Brep {
    let q = [(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1)];
    let edges = (0..4).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % 4].0, q[(i + 1) % 4].1), src: EntityId(i as u32) }).collect();
    let p = Profile { outer: Loop { edges, area: (x.1 - x.0) * (y.1 - y.0) }, holes: vec![] };
    extrude(&p, &Frame::new(Vec3::Z * z.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, z.1 - z.0, T).unwrap()
}

/// A plate 40 x 30 x 3 with a wall x 18..20, y 10..20, 8 high on it.
fn clip() -> Brep {
    union(&block((0.0, 40.0), (0.0, 30.0), (0.0, 3.0)), &block((18.0, 20.0), (10.0, 20.0), (3.0, 11.0)), T).unwrap()
}

/// The edge whose middle is `m`.
fn at(b: &Brep, m: [f64; 3]) -> brep_core::Id {
    let m = Vec3::new(m[0], m[1], m[2]);
    b.edges.iter().find(|e| e.curve.point((e.t0 + e.t1) * 0.5).dist(m) < 1e-9).expect("the edge").id
}

const FRONT: [f64; 3] = [20.0, 15.0, 3.0];
const BACK: [f64; 3] = [18.0, 15.0, 3.0];

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    println!("{what}: {got} want {want}");
    assert!((got / want - 1.0).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap().mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
    }
}

#[test]
fn the_foot_of_a_narrow_wall_rounds_to_its_closed_form() {
    let b = clip();
    let v = 3600.0 + 160.0;
    let cove = |r: f64| (1.0 - PI / 4.0) * r * r * 10.0;
    for r in [0.5, 1.0, 3.0, 7.5] {
        let one = fillet(&b, &[at(&b, FRONT)], r, T).unwrap();
        check(&format!("one side r {r}"), &one, v + cove(r));
        assert_eq!(one.faces.len(), b.faces.len() + 1, "the round's ends are the wall's own sides");
        check(&format!("both sides r {r}"), &fillet(&b, &[at(&b, FRONT), at(&b, BACK)], r, T).unwrap(), v + 2.0 * cove(r));
    }
    let c = chamfer(&b, &[at(&b, FRONT)], 2.0, 4.0, T).unwrap();
    check("chamfered 2 by 4", &c, v + 10.0 * 4.0);
    // One side, then the other, each its own operation; and a hole through the round after it.
    let two = fillet(&b, &[at(&b, FRONT)], 1.0, T).unwrap();
    check("one after the other", &fillet(&two, &[at(&two, BACK)], 2.0, T).unwrap(), v + cove(1.0) + cove(2.0));
    let slot = difference(&two, &block((15.0, 25.0), (14.0, 16.0), (2.5, 12.0)), T).unwrap();
    check("slotted across", &slot, 3590.0 + 128.0 + cove(1.0) * 0.8);
    // The patch is a cylinder of the radius asked, hollow side out.
    assert!(two.faces.iter().any(|f| matches!(f.surface, Surface::Cylinder { r, .. } if r == 1.0) && f.reversed));
}

#[test]
fn what_bounds_the_round() {
    // The wall 3 from the plate's side, which crosses the round's strip with neither end in it.
    let near = union(&block((0.0, 23.0), (0.0, 30.0), (0.0, 3.0)), &block((18.0, 20.0), (10.0, 20.0), (3.0, 11.0)), T).unwrap();
    assert!(fillet(&near, &[at(&near, FRONT)], 2.9, T).is_ok());
    for r in [3.0, 3.1, 7.0] {
        match fillet(&near, &[at(&near, FRONT)], r, T) {
            Err(Refusal::RadiusTooLarge { max, .. }) => assert!((max - 3.0).abs() < 1e-12, "{max}"),
            other => panic!("{r}: {other:?}"),
        }
    }
    // Its height, as ever.
    let b = clip();
    assert!(matches!(fillet(&b, &[at(&b, FRONT)], 8.0, T), Err(Refusal::RadiusTooLarge { max, .. }) if (max - 8.0).abs() < 1e-12));
    // A bore in the plate reaching into the strip from the side.
    let circle = Profile { outer: Loop { edges: vec![Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(24.0, 21.0), radius: 3.0, start: 0.0, sweep: 2.0 * PI }, src: EntityId(9) }], area: 9.0 * PI }, holes: vec![] };
    let bored = difference(&b, &extrude(&circle, &Frame::new(Vec3::Z * -1.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 6.0, T).unwrap(), T).unwrap();
    let reach = 4.0 - 8f64.sqrt();
    assert!(fillet(&bored, &[at(&bored, FRONT)], reach - 0.01, T).is_ok());
    assert!(matches!(fillet(&bored, &[at(&bored, FRONT)], 1.3, T), Err(Refusal::RadiusTooLarge { max, .. }) if (max - reach).abs() < 1e-9));
    // All four sides, old -> new: refused ("partial") until FOOT-ALL-ROUND (SR1667), built since: the spandrel along the wall's 2 and 10 mm
    // sides and once round its four corners.
    let four = [FRONT, BACK, [19.0, 10.0, 3.0], [19.0, 20.0, 3.0]].map(|m| at(&b, m));
    let (a, d) = (1.0 - PI / 4.0, (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI)));
    check("all four sides", &fillet(&b, &four, 1.0, T).unwrap(), volume(&b).unwrap() + a * (24.0 + 2.0 * PI * d));
}
