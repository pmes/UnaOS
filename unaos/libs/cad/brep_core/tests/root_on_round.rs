// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ROOT-ON-ROUND (LEDGER SR1938): a straight edge between a flat and a round face, along the round's line, rounded and chamfered: a web's root on an eye and in a
//! bore, a slot's lips on a shaft and on a bore. The corner's area is closed: a polygon less its arcs' parts.

use brep_core::*;
use core::f64::consts::{PI, TAU};
use sketch_core::{Edge, Loop};

const T: Tol = Tol::DEFAULT;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
fn push(edges: Vec<Edge>, z0: f64, z1: f64) -> Brep {
    extrude(&Profile { outer: Loop { edges, area: 1.0 }, holes: vec![] }, &Frame::new(v(0.0, 0.0, z0), Vec3::Z, Vec3::X).unwrap(), Vec3::Z, z1 - z0, T).unwrap()
}
fn round(r: f64, s: f64, z0: f64, z1: f64) -> Brep {
    push(vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: s, sweep: TAU }, src: EntityId(9) }], z0, z1)
}
fn slab(x0: f64, x1: f64, y0: f64, y1: f64, z0: f64, z1: f64) -> Brep {
    let q = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|p| Vec2::new(p.0, p.1));
    push((0..4).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(i as u32) }).collect(), z0, z1)
}
/// The edges along z at (+-x, y) and (x, +-y) as asked: on the round of radius r about z, at height |y| = h, x > 0.
fn at(b: &Brep, m: &Transform, r: f64, h: f64) -> Vec<Id> {
    let back = m.invert().unwrap();
    b.edges.iter().filter(|e| matches!(e.curve, Curve::Line { .. })).filter(|e| {
        let p = back.apply_point(e.curve.point((e.t0 + e.t1) * 0.5));
        let q = back.apply_point(e.curve.point(e.t0));
        (p.x.hypot(p.y) - r).abs() < 1e-9 && (p.y.abs() - h).abs() < 1e-9 && p.x > 0.0 && (p.x - q.x).abs() < 1e-9
    }).map(|e| e.id).collect()
}
/// The corner between the flat |y| = h and the round r: the rolling ball s off the flat (outside the slab or in it: `up`) and r + `out` s off the line. Its area.
fn corner(r: f64, h: f64, s: f64, up: f64, out: f64) -> f64 {
    let (cy, far) = (h + up * s, r + out * s);
    let c = Vec2::new((far * far - cy * cy).sqrt(), cy);
    let (e, a, t) = (Vec2::new((r * r - h * h).sqrt(), h), Vec2::new(c.x, h), c * (r / far));
    let q = [e, a, c, t];
    let poly: f64 = (0..4).map(|i| q[i].cross(q[(i + 1) % 4])).sum::<f64>().abs() * 0.5;
    let ang = |p: Vec2, o: Vec2| (p.y - o.y).atan2(p.x - o.x);
    let w = libm_abs(rem(ang(a, c) - ang(t, c)));
    let u = libm_abs(ang(t, Vec2::ZERO) - ang(e, Vec2::ZERO));
    // The blend's sector goes; the round's bow between t and e goes where the round bulges into the corner, and comes where it falls away.
    poly - 0.5 * s * s * w - out * 0.5 * r * r * (u - u.sin())
}
fn rem(a: f64) -> f64 {
    a - TAU * (a / TAU).round()
}
fn libm_abs(a: f64) -> f64 {
    a.abs()
}
fn near(got: f64, want: f64, of: f64, what: &str) {
    assert!((got - want).abs() <= of, "{what}: {got} against {want}, {:e}", got - want);
}
fn poses() -> [Transform; 2] {
    [Transform::from_rotation(Quat::from_axis_angle(Vec3::Z, 0.0).unwrap()).unwrap(), Transform::from_rotation(Quat::from_axis_angle(v(0.3, 1.0, -0.6), 2.1).unwrap()).unwrap()]
}
/// Closed, two triangles to an edge, within its chord.
fn meshes(b: &Brep, what: &str) {
    for chord in [0.3, 0.05] {
        let t = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}"));
        assert!(mesh_core::HalfEdge::build(&t.mesh).is_ok_and(|h| h.boundary_loops().is_empty()), "{what} at {chord}");
        near(t.mesh.volume(T).unwrap(), volume(b).unwrap(), chord * area(b).unwrap(), what);
    }
}
/// The four corners: which body, the round's radius, the flat's height, the corner's way, how long, whether metal comes on.
fn bodies(s: f64) -> Vec<(&'static str, Brep, f64, f64, f64, f64, f64, f64)> {
    let eye = |z| round(22.0, s, -z, z);
    let ring = difference(&round(30.0, s + 1.0, -10.0, 10.0), &round(18.0, s, -12.0, 12.0), T).unwrap();
    vec![
        ("a web on an eye", union(&eye(10.0), &slab(0.0, 100.0, -12.0, 12.0, -6.0, 6.0), T).unwrap(), 22.0, 12.0, 1.0, 1.0, 12.0, 1.0),
        ("a web as high as its eye", union(&eye(10.0), &slab(0.0, 100.0, -12.0, 12.0, -10.0, 10.0), T).unwrap(), 22.0, 12.0, 1.0, 1.0, 20.0, 1.0),
        ("a slot down a shaft", difference(&eye(10.0), &slab(12.0, 30.0, -4.0, 4.0, -12.0, 12.0), T).unwrap(), 22.0, 4.0, 1.0, -1.0, 20.0, -1.0),
        ("a slot to a square end", difference(&eye(10.0), &slab(12.0, 30.0, -4.0, 4.0, -3.0, 12.0), T).unwrap(), 22.0, 4.0, 1.0, -1.0, 13.0, -1.0),
        ("a tongue in a bore", union(&ring, &slab(10.0, 24.0, -4.0, 4.0, -6.0, 6.0), T).unwrap(), 18.0, 4.0, 1.0, -1.0, 12.0, 1.0),
        ("a keyway in a bore", difference(&ring, &slab(10.0, 24.0, -4.0, 4.0, -12.0, 12.0), T).unwrap(), 18.0, 4.0, 1.0, 1.0, 20.0, -1.0),
    ]
}

#[test]
fn both_edges_rounded() {
    for s in [0.05, 2.5] {
        for (what, b, r, h, up, out, long, way) in bodies(s) {
            for m in poses() {
                let b = b.transformed(&m).unwrap();
                let es = at(&b, &m, r, h);
                assert_eq!(es.len(), 2, "{what}");
                for size in [0.5, 2.0] {
                    let what = format!("{what}, {size}");
                    let g = fillet(&b, &es, size, T).unwrap_or_else(|e| panic!("{what}: {e:?} {}", e.words()));
                    validate(&g, T).unwrap();
                    near(volume(&g).unwrap() - volume(&b).unwrap(), way * 2.0 * long * corner(r, h, size, up, out), 1e-9, &what);
                    let blends: Vec<&Face> = g.faces.iter().filter(|f| f.name.op == OpKind::Fillet).collect();
                    assert!(blends.len() == 2 && blends.iter().all(|f| matches!(f.surface, Surface::Cylinder { r, .. } if (r - size).abs() < 1e-9)), "{what}");
                    meshes(&g, &what);
                    let k = g.mirrored(&Plane::from_point_normal(v(1.0, 2.0, 3.0), v(1.0, -0.4, 0.7)).unwrap()).unwrap();
                    near(volume(&k).unwrap(), volume(&g).unwrap(), 1e-8, &what);
                }
            }
        }
    }
}

/// The faces on both sides of each new line have one normal there.
#[test]
fn the_blend_flows_into_both() {
    for (what, b, r, h, ..) in bodies(2.5) {
        let g = fillet(&b, &at(&b, &poses()[0], r, h), 1.5, T).unwrap();
        let mut n = 0;
        for (ei, e) in g.edges.iter().enumerate() {
            let fs: Vec<&Face> = g.coedges.iter().filter(|c| c.edge as usize == ei).map(|c| &g.faces[g.loops[c.loop_ as usize].face as usize]).collect();
            if !matches!(e.curve, Curve::Line { .. }) || !fs.iter().any(|f| f.name.op == OpKind::Fillet) {
                continue;
            }
            let p = e.curve.point((e.t0 + e.t1) * 0.5);
            let out = |f: &Face| {
                let g = f.surface.frame();
                let d = if let Surface::Cylinder { .. } = f.surface { ((p - g.o) - g.z * (p - g.o).dot(g.z)).normalize().unwrap() } else { g.z };
                if f.reversed { -d } else { d }
            };
            assert!(out(fs[0]).cross(out(fs[1])).mag() < 1e-7 && out(fs[0]).dot(out(fs[1])) > 0.0, "{what}");
            n += 1;
        }
        assert_eq!(n, 4, "{what}");
    }
}

/// Chamfered: a triangle and the round's bow.
#[test]
fn both_edges_chamfered() {
    for (what, b, r, h, _, out, long, way) in bodies(2.5) {
        let (d1, d2) = (1.5, 2.0);
        let g = chamfer(&b, &at(&b, &poses()[0], r, h), d1, d2, T).unwrap_or_else(|e| panic!("{what}: {e:?} {}", e.words()));
        validate(&g, T).unwrap();
        // d1 along the flat, away from the round's line where the corner is outside it; d2 straight across the round.
        let e = Vec2::new((r * r - h * h).sqrt(), h);
        let u = 2.0 * (d2 / (2.0 * r)).asin();
        let w = h.atan2(e.x) + u;
        let t = Vec2::new(r * w.cos(), r * w.sin());
        let a = Vec2::new(e.x + out * d1, h);
        let flat = ((a - e).cross(t - e)).abs() * 0.5;
        near(volume(&g).unwrap() - volume(&b).unwrap(), way * 2.0 * long * (flat - out * 0.5 * r * r * (u - u.sin())), 1e-9, what);
    }
}

/// The largest is said, to a tenth of a micron: it builds and a little more does not. One round of 22 has no ball between it and the web past the web's end.
#[test]
fn the_largest_is_said() {
    for (what, b, r, h, up, out, long, way) in bodies(2.5) {
        let es = &at(&b, &poses()[0], r, h)[..1];
        let e = fillet(&b, es, 5000.0, T).unwrap_err();
        println!("{what}: {}", e.words());
        let Refusal::RadiusTooLarge { max, .. } = e else { panic!("{what}: {e:?} {}", e.words()) };
        let g = fillet(&b, es, max, T).unwrap_or_else(|e| panic!("{what} at {max}: {e:?}"));
        near(volume(&g).unwrap() - volume(&b).unwrap(), way * long * corner(r, h, max, up, out), 1e-8, what);
        assert!(fillet(&b, es, max + 2e-4, T).is_err(), "{what} past {max}");
    }
}

/// What stays refused, in its words: an end that is no square flat.
#[test]
fn an_end_that_is_not_square_stays() {
    let lean = Transform::from_rotation(Quat::from_axis_angle(Vec3::Y, 0.2).unwrap()).unwrap();
    let web = union(&round(22.0, 2.5, -10.0, 10.0), &slab(0.0, 100.0, -12.0, 12.0, -6.0, 6.0), T).unwrap();
    let cut = difference(&web, &slab(-90.0, 190.0, -50.0, 50.0, 3.0, 60.0).transformed(&lean).unwrap(), T).unwrap();
    let es = at(&cut, &poses()[0], 22.0, 12.0);
    assert!(!es.is_empty());
    assert_eq!(fillet(&cut, &es, 1.0, T), Err(Refusal::Unsupported(brep_core::fillet::FILLET_CUT)));
}

/// A keyway down a shaft worked whole: both lips and both corners of its floor by one radius in one go, and by two in either order.
#[test]
fn lips_and_floor_together() {
    let b = difference(&round(22.0, 2.5, -10.0, 10.0), &slab(12.0, 30.0, -4.0, 4.0, -12.0, 12.0), T).unwrap();
    let floor = |b: &Brep| -> Vec<Id> {
        b.edges.iter().filter(|e| { let (p, q) = (e.curve.point(e.t0), e.curve.point(e.t1)); [p, q].iter().all(|p| (p.x - 12.0).abs() < 1e-9 && (p.y.abs() - 4.0).abs() < 1e-9) && (p.y - q.y).abs() < 1e-9 }).map(|e| e.id).collect()
    };
    let lips = |b: &Brep| at(b, &poses()[0], 22.0, 4.0);
    let (lip, foot) = (|s: f64| -2.0 * 20.0 * corner(22.0, 4.0, s, 1.0, -1.0), |s: f64| 2.0 * 20.0 * s * s * (1.0 - PI / 4.0));
    let v0 = volume(&b).unwrap();
    let all: Vec<Id> = lips(&b).into_iter().chain(floor(&b)).collect();
    assert_eq!((lips(&b).len(), floor(&b).len()), (2, 2));
    let g = fillet(&b, &all, 1.0, T).unwrap();
    near(volume(&g).unwrap() - v0, lip(1.0) + foot(1.0), 1e-9, "one go");
    let g = fillet(&b, &lips(&b), 0.5, T).unwrap();
    let g = fillet(&g, &floor(&g), 2.0, T).unwrap();
    near(volume(&g).unwrap() - v0, lip(0.5) + foot(2.0), 1e-9, "lips first");
    let g = fillet(&b, &floor(&b), 2.0, T).unwrap();
    let g = fillet(&g, &lips(&g), 0.5, T).unwrap();
    near(volume(&g).unwrap() - v0, lip(0.5) + foot(2.0), 1e-9, "floor first");
    meshes(&g, "both");
}
