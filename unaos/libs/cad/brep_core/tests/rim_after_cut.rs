// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! RIM-AFTER-CUT (LEDGER SR1691): the end of a shaft or a taper rounded or chamfered after a hole or a keyway has cut its wall. The rim is
//! still a whole circle, so the body is the one rounded first and cut after: the same volume, faces, edges and vertices. How large the
//! round may be is the wall left whole.

mod common;
use brep_core::{Arc2, Brep, Curve, Frame, Id, Refusal, Tol, Vec2, Vec3, chamfer, difference, extrude, fillet, revolve, tessellate, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};
const T: Tol = Tol::DEFAULT;
fn poly(q: &[(f64, f64)]) -> Loop {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    Loop { edges: (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect(), area }
}
fn cyl(o: Vec3, z: Vec3, r: f64, h: f64, start: f64) -> Brep {
    let arc = Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start, sweep: TAU };
    let x = if z.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    extrude(&Profile { outer: Loop { edges: vec![Edge::Arc { arc, src: EntityId(7) }], area: PI * r * r }, holes: vec![] }, &Frame::new(o, z, x).unwrap(), z, h, T).unwrap()
}
fn bx(a: Vec3, c: Vec3) -> Brep {
    extrude(&Profile { outer: poly(&[(a.x, a.y), (c.x, a.y), (c.x, c.y), (a.x, c.y)]), holes: vec![] }, &Frame::new(Vec3::Z * a.z, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, c.z - a.z, T).unwrap()
}
fn taper(r0: f64, r1: f64, h: f64) -> Brep {
    revolve(&Profile { outer: poly(&[(0.0, 0.0), (r0, 0.0), (r1, h), (0.0, h)]), holes: vec![] }, &Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}
fn rim(b: &Brep, z: f64) -> Id {
    let v: Vec<Id> = b.edges.iter().filter(|e| matches!(&e.curve, Curve::Circle { f, r } if (f.o.z - z).abs() < 1e-9 && f.z.z.abs() > 0.9 && *r > 5.0)).map(|e| e.id).collect();
    assert_eq!(v.len(), 1);
    v[0]
}

/// The order does not matter: the rim first and the cut after is the same body.
#[test]
fn a_rim_rounded_after_the_cut_is_the_rim_rounded_before_it() {
    let mut worst = 0.0f64;
    for (w, body) in [("shaft", cyl(Vec3::ZERO, Vec3::Z, 10.0, 60.0, 0.3)), ("taper", taper(12.0, 9.0, 60.0))] {
        for (c, tool) in [
            ("hole", cyl(Vec3::new(-30.0, 0.0, 12.0), Vec3::X, 3.0, 60.0, 0.0)),
            ("hole on the seam", cyl(Vec3::new(0.0, -30.0, 12.0), Vec3::Y, 3.0, 60.0, 0.0)),
            ("hole off centre", cyl(Vec3::new(-30.0, 2.5, 12.0), Vec3::X, 2.0, 60.0, 0.0)),
            ("keyway", bx(Vec3::new(-2.0, 6.0, 9.0), Vec3::new(2.0, 30.0, 30.0))),
            ("keyway out the far end", bx(Vec3::new(-2.0, 6.0, 9.0), Vec3::new(2.0, 30.0, 70.0))),
        ] {
            for (op, r) in [("r", 1.0), ("r", 4.0), ("c", 2.0)] {
                let ed = |b: &Brep| { let e = [rim(b, 0.0)]; if op == "r" { fillet(b, &e, r, T) } else { chamfer(b, &e, r, r * 1.5, T) } };
                let want = difference(&ed(&body).unwrap(), &tool, T).unwrap_or_else(|e| panic!("{w} {c} before: {e:?}"));
                let cut = difference(&body, &tool, T).unwrap();
                let got = ed(&cut).unwrap_or_else(|e| panic!("{w} {c} {op}{r}: {e:?}"));
                validate(&got, T).unwrap();
                let rel = (volume(&got).unwrap() / volume(&want).unwrap() - 1.0).abs();
                worst = worst.max(rel);
                assert!(rel < 1e-12, "{w} {c} {rel:e}");
                assert_eq!((got.faces.len(), got.edges.len(), got.vertices.len()), (want.faces.len(), want.edges.len(), want.vertices.len()));
                for ch in [0.3, 0.1, 0.03] { common::manifold_chi(&tessellate(&got, ch, T).unwrap().mesh).unwrap(); }
            }
            let cut = difference(&body, &tool, T).unwrap();
            // As far as the wall is whole: 9 mm up on the shaft (10 below the smaller hole); on the taper the same along its side, times what
            // a radius takes of it.
            let up = if c == "hole off centre" { 10.0 } else { 9.0 };
            let long = |r: f64| fillet(&cut, &[rim(&cut, 0.0)], r, T).map(|_| ());
            let max = if w == "shaft" { up } else { up * (1.0f64 + 0.0025).sqrt() * ((PI / 2.0 - 0.05f64.atan()) / 2.0).tan() };
            if max < 9.9 {
                match long(9.9) {
                    Err(Refusal::RadiusTooLarge { max: m, .. }) => assert!((m - max).abs() < 1e-9, "{w} {c}: {m} {max}"),
                    r => panic!("{w} {c}: {r:?}"),
                }
                assert!(long(max - 1e-3).is_ok(), "{w} {c}");
            } else {
                assert_eq!(long(9.9), Ok(()), "{w} {c}");
            }
        }
    }
    println!("worst {worst:e}");
}
