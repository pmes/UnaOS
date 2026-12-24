// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! EQUAL-ROUNDS (LEDGER SR1816): two rounds of one width that cross: a pipe tee, a wye, two bores of one drill that meet. They cut each other in two
//! flat ellipses that cross at two points. Where their axes meet at angle a, what both hold is 16 r^3 / (3 sin a) (Archimedes' figure, squeezed), and
//! a branch that starts on the other's axis shares half of that: every volume here is from that sum.

mod common;

use brep_core::{Arc2, Brep, Curve, Frame, Intersection, Refusal, Surface, Tol, Vec2, Vec3, difference, extrude, intersect, intersection, tessellate, union, validate, volume};
use common::{manifold_chi, max_deviation, mesh_volume, rule};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const T: Tol = Tol::DEFAULT;

/// A rod from `o` along `d`, its seam turned by `turn`.
fn rod(r: f64, o: Vec3, d: Vec3, turn: f64, l: f64) -> Brep {
    let p = Profile { outer: Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: 0.0, sweep: TAU }, src: EntityId(0) }], area: PI * r * r }, holes: vec![] };
    let x = if d.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let f = Frame::new(o, d, x).unwrap();
    extrude(&p, &Frame::new(o, d, f.x * turn.cos() + f.y * turn.sin()).unwrap(), d, l, T).unwrap()
}

/// A block, from corner to corner.
fn block(a: Vec3, b: Vec3) -> Brep {
    let q = [(a.x, a.y), (b.x, a.y), (b.x, b.y), (a.x, b.y)].map(|(x, y)| Vec2::new(x, y));
    let edges = (0..4).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(i as u32) }).collect();
    extrude(&Profile { outer: Loop { edges, area: (b.x - a.x) * (b.y - a.y) }, holes: vec![] }, &Frame::new(Vec3::Z * a.z, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, b.z - a.z, T).unwrap()
}

/// What two rods of radius r share, their axes meeting at angle a.
fn shared(r: f64, a: f64) -> f64 {
    16.0 * r * r * r / (3.0 * a.sin())
}

/// Sound, one solid, its volume `want` to 1e-12 of it, and closed and true to its chord as a mesh.
fn sound(what: &str, b: &Brep, want: f64, chi: i64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    assert_eq!(b.solids.len(), 1, "{what}");
    let got = volume(b).unwrap();
    assert!((got - want).abs() <= 1e-12 * want, "{what}: {got} and {want}, {:e}", (got - want) / want);
    for chord in [0.3, 0.05] {
        let t = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}"));
        assert_eq!(manifold_chi(&t.mesh).unwrap_or_else(|e| panic!("{what} at {chord}: {e}")), chi, "{what} at {chord}");
        let far = max_deviation(b, &t);
        assert!(far <= chord * 1.05, "{what} at {chord}: a triangle {far} off its face");
        assert!((mesh_volume(&t.mesh) - want).abs() <= want * chord * 0.2, "{what} at {chord}");
    }
}

fn along(a: f64) -> Vec3 {
    Vec3::new(a.cos(), 0.0, a.sin())
}

const ANGLES: [f64; 4] = [FRAC_PI_2, PI / 3.0, PI / 4.0, 0.43633231299858]; // the last 25 degrees
const TURNS: [(f64, f64); 4] = [(0.0, 0.0), (0.4, 1.1), (FRAC_PI_2, 0.0), (0.0, FRAC_PI_2)];

/// The section itself: two ellipses, every point on both rounds.
#[test]
fn the_section_is_two_ellipses() {
    for a in ANGLES {
        let f = |d: Vec3, o: Vec3| Frame::new(o, d, Vec3::Y).unwrap();
        let (s, t) = (Surface::Cylinder { f: f(Vec3::X, Vec3::new(-7.0, 1.0, 2.0)), r: 5.0 }, Surface::Cylinder { f: f(along(a), Vec3::new(0.0, 1.0, 2.0) + along(a) * 3.0), r: 5.0 });
        let Ok(Intersection::Curves(cs)) = intersect(&s, &t, T) else { panic!("{:?}", intersect(&s, &t, T)) };
        assert_eq!(cs.len(), 2);
        for c in &cs {
            assert!(matches!(c, Curve::Ellipse { .. }));
            for i in 0..50 {
                let p = c.point(i as f64 * 0.13);
                assert!(s.distance(p) < 1e-13 && t.distance(p) < 1e-13);
            }
        }
        assert!([-1.0, 1.0].iter().all(|k| cs.iter().all(|c| (0..2).any(|i| c.point(FRAC_PI_2 + PI * i as f64).dist(Vec3::new(0.0, 1.0 + 5.0 * k, 2.0)) < 1e-13))), "they cross at two points, the width apart");
    }
}

/// A tee and a wye: the branch from the run's own axis outward, the seams turned four ways, joined either way round.
#[test]
fn a_branch_as_wide_as_its_run() {
    let r = 17.0;
    for a in ANGLES {
        for (i, (ta, tb)) in TURNS.into_iter().enumerate() {
            let (run, branch) = (rod(r, Vec3::X * -120.0, Vec3::X, ta, 240.0), rod(r, Vec3::ZERO, along(a), tb, 110.0));
            let want = PI * r * r * 350.0 - shared(r, a) / 2.0;
            for (k, (x, y)) in [(&run, &branch), (&branch, &run)].into_iter().enumerate() {
                let what = format!("{:.0} degrees, turn {i}, order {k}", a.to_degrees());
                let b = union(x, y, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                sound(&what, &b, want, 2);
                assert_eq!(b.faces.len(), 5, "{what}: two walls, three ends");
            }
        }
    }
}

/// How often the face loops of a body come to point `p`, and how many of its edges end there.
fn at(b: &Brep, p: Vec3) -> (usize, usize) {
    let v = b.vertices.iter().position(|v| v.p.dist(p) <= 1e-9).unwrap() as u32;
    let walk = b.loops.iter().flat_map(|l| &l.coedges).filter(|&&ce| b.coedge_ends(ce).0 == v).count();
    (walk, b.edges.iter().map(|e| e.v.iter().filter(|&&x| x == v).count()).sum())
}

/// The mesh about a point where the two rounds touch: no triangle there of no area, none turned away from its face.
fn unfolded(what: &str, b: &Brep, p: Vec3) {
    for chord in [0.3, 0.05] {
        let t = tessellate(b, chord, T).unwrap();
        let mut n = 0;
        for (tri, id) in t.mesh.triangles.iter().zip(&t.face_of) {
            let q = tri.map(|i| t.mesh.positions[i as usize]);
            if !q.iter().any(|x| x.dist(p) <= chord) {
                continue;
            }
            n += 1;
            let up = (q[1] - q[0]).cross(q[2] - q[0]);
            let long = q[0].dist(q[1]).max(q[1].dist(q[2])).max(q[2].dist(q[0]));
            assert!(up.mag() > 1e-9 * long * long, "{what} at {chord}: a triangle of no area");
            let Some(brep_core::Entity::Face(f)) = b.find(*id) else { panic!() };
            let f = &b.faces[f as usize];
            if let Surface::Cylinder { f: g, .. } = f.surface {
                let c = (q[0] + q[1] + q[2]) * (1.0 / 3.0);
                let (x, y, _) = g.local(c);
                let out = (g.x * x + g.y * y) * if f.reversed { -1.0 } else { 1.0 };
                assert!(up.dot(out) > 0.0, "{what} at {chord}: a triangle folded over");
            }
        }
        assert!(n >= 2, "{what} at {chord}: {n} triangles about the point");
    }
}

/// A pipe tee: both bored after, the bores of one width too. What the walk of its faces finds, counted.
#[test]
fn a_pipe_tee_bored_through() {
    let (r, q) = (17.0, 14.0);
    for (ta, tb) in TURNS {
        let solid = union(&rod(r, Vec3::X * -60.0, Vec3::X, ta, 120.0), &rod(r, Vec3::ZERO, Vec3::Z, tb, 60.0), T).unwrap();
        let once = difference(&solid, &rod(q, Vec3::X * -61.0, Vec3::X, ta, 122.0), T).unwrap();
        let tee = difference(&once, &rod(q, Vec3::ZERO, Vec3::Z, tb, 61.0), T).unwrap();
        sound("the tee", &tee, 180.0 * PI * (r * r - q * q) - 8.0 * (r * r * r - q * q * q) / 3.0, -2);
        let rep = validate(&tee, T).unwrap();
        println!("{} faces {} edges {} vertices {} loops, genus {:?}", rep.faces, tee.edges.len(), tee.vertices.len(), tee.loops.len(), rep.genus);
        assert_eq!((rep.faces, &rep.genus[..]), (7, &[2][..]), "two walls outside, two in, three ends");
        // Euler with rings: V - E + F - (L - F) = 2 (1 - g).
        assert_eq!(tee.vertices.len() as i64 - tee.edges.len() as i64 + 2 * tee.faces.len() as i64 - tee.loops.len() as i64, -2);
        for s in [r, q] {
            for side in [-1.0, 1.0] {
                let p = Vec3::Y * (s * side);
                let (walk, ends) = at(&tee, p);
                assert_eq!(walk, ends, "once for each edge that ends there");
                assert!((2..=5).contains(&ends), "the two arcs, the run's seam where it runs through, the branch's where it starts: {ends}");
                unfolded("the tee", &tee, p);
            }
        }
    }
}

/// Right through each other: joined, what both hold, and one taken from the other, which leaves two pieces hanging together at two points.
#[test]
fn two_bars_right_through_each_other() {
    let r = 6.0;
    for a in ANGLES {
        for (i, (ta, tb)) in TURNS.into_iter().enumerate() {
            let what = format!("{:.0} degrees, turn {i}", a.to_degrees());
            let (x, y) = (rod(r, Vec3::X * -45.0, Vec3::X, ta, 90.0), rod(r, along(a) * -45.0, along(a), tb, 90.0));
            let (cross, both) = (union(&x, &y, T).unwrap_or_else(|e| panic!("{what}: {e:?}")), intersection(&x, &y, T).unwrap_or_else(|e| panic!("{what}: {e:?}")));
            sound(&format!("{what}, joined"), &cross, 180.0 * PI * r * r - shared(r, a), 2);
            sound(&format!("{what}, shared"), &both, shared(r, a), 2);
            for p in [Vec3::Y * r, Vec3::Y * -r] {
                unfolded(&what, &cross, p);
                unfolded(&what, &both, p);
            }
            let e = difference(&x, &y, T).unwrap_err();
            assert!(matches!(e, Refusal::Contact { what: "solids meet at a vertex", .. }), "{what}: {e:?}");
        }
    }
}

/// Two bores of one drill that meet in a block: right through; and a blind one whose flat floor stands on the gallery's axis, short of it and past it.
/// Past it the gallery's wall is one face whose edge comes to one point twice.
#[test]
fn two_bores_of_one_drill() {
    let r = 5.0;
    let b = block(Vec3::new(-20.0, -20.0, -20.0), Vec3::new(20.0, 20.0, 20.0));
    for (ta, tb) in TURNS {
        let bored = difference(&b, &rod(r, Vec3::X * -21.0, Vec3::X, ta, 42.0), T).unwrap();
        let both = difference(&bored, &rod(r, Vec3::Z * -21.0, Vec3::Z, tb, 42.0), T).unwrap();
        sound("right through", &both, 64_000.0 - 80.0 * PI * r * r + shared(r, FRAC_PI_2), -4);
        for floor in [0.0, 0.01, 2.0, 4.9, -0.01, -2.0, -4.9, -5.5] {
            let what = format!("floor at {floor}, seams {ta:.2} {tb:.2}");
            let c = difference(&bored, &rod(r, Vec3::Z * floor, Vec3::Z, tb, 21.0 - floor), T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            // The drill inside the gallery, at y = r sin t from its middle: 2 r cos t wide, from the floor (or the gallery's own) to its roof.
            let part = |t: f64| {
                let half = r * t.cos();
                2.0 * half * (half - floor.max(-half)).max(0.0) * half
            };
            let k = (floor.abs() / r).min(1.0).acos();
            let inside = 2.0 * rule(&[(0.0, k * 0.5), (k * 0.5, k), (k, (k + FRAC_PI_2) * 0.5), ((k + FRAC_PI_2) * 0.5, FRAC_PI_2)], part);
            sound(&what, &c, 64_000.0 - 40.0 * PI * r * r - PI * r * r * (20.0 - floor) + inside, -2);
        }
    }
}

/// Three of one width through one point, square to each other: a block bored three ways, by the three rounds' own shared figure 8 (2 - sqrt 2) r^3.
#[test]
fn three_bores_through_one_point() {
    let r = 5.0;
    let b = block(Vec3::new(-20.0, -20.0, -20.0), Vec3::new(20.0, 20.0, 20.0));
    let rods = |t: f64| [Vec3::X, Vec3::Y, Vec3::Z].map(|d| rod(r, d * -21.0, d, t, 42.0));
    for t in [0.0, 0.4] {
        let [x, y, z] = rods(t);
        let two = difference(&difference(&b, &x, T).unwrap(), &y, T).unwrap();
        let three = difference(&two, &z, T);
        println!("{t}: {:?}", three.as_ref().map(|b| volume(b).unwrap()).map_err(|e| e.words()));
        let want = 64_000.0 - (120.0 * PI * r * r - 3.0 * shared(r, FRAC_PI_2) + 8.0 * (2.0 - 2f64.sqrt()) * r * r * r);
        sound("three bores", &three.unwrap(), want, -8);
    }
}

/// The band: rounds that miss each other by a thousandth of the tolerance are of one width and on one axis; by more, refused as before. By the whole
/// tolerance the true cut would leave the ellipse by several times as much near the points where the two touch.
#[test]
fn beside_each_other_or_a_hair_apart() {
    let up = |r: f64, y: f64, turn: f64| rod(r, Vec3::new(0.0, y, -30.0), Vec3::Z, turn, 60.0);
    for turn in [0.0, 0.3, 1.5, FRAC_PI_2] {
        let x = rod(6.0, Vec3::X * -30.0, Vec3::X, turn, 60.0);
        for (r, y) in [(6.0, 1.0), (6.0, 1.1e-6), (6.0, 1.1e-9), (6.0 - 1.1e-6, 0.0), (6.0 - 1.1e-9, 0.0), (6.0 + 1.1e-9, 0.0)] {
            let e = union(&x, &up(r, y, turn), T).unwrap_err();
            if y >= 1e-6 {
                assert!(matches!(e, Refusal::NotClosedForm { .. }), "{r} {y}: {e:?}");
            } else {
                assert_eq!(e.words(), if (r - 6.0f64).abs() > 1e-6 { brep_core::cylcyl::THIN_WALL } else { brep_core::surface::NEARLY_EVEN }, "{r} {y}");
            }
        }
        for (r, y) in [(6.0, 0.9e-9), (6.0 - 0.9e-9, 0.0), (6.0 + 0.9e-9, 0.0), (6.0, 1e-13)] {
            let c = union(&x, &up(r, y, turn), T).unwrap_or_else(|e| panic!("{turn} {r} {y}: {e:?}"));
            assert!((volume(&c).unwrap() / (120.0 * PI * 36.0 - shared(6.0, FRAC_PI_2)) - 1.0).abs() < 1e-9);
            assert_eq!(tessellate(&c, 0.1, T).unwrap().mesh.boundary_loops().unwrap().len(), 0);
        }
    }
}

/// A floor that stands a hair above or below the gallery's axis: within some three thousandths of a millimetre its rim touches the gallery's wall and
/// runs on past it, by less than the tolerance. Refused, in words.
#[test]
fn a_floor_a_hair_from_the_middle() {
    let r = 5.0;
    let bored = difference(&block(Vec3::new(-20.0, -20.0, -20.0), Vec3::new(20.0, 20.0, 20.0)), &rod(r, Vec3::X * -21.0, Vec3::X, 0.4, 42.0), T).unwrap();
    for floor in [1e-5, 1e-3, 3e-3, -1e-5, -1e-3, -3e-3] {
        let e = difference(&bored, &rod(r, Vec3::Z * floor, Vec3::Z, 1.1, 21.0), T).unwrap_err();
        assert!(e.words().starts_with("an edge only touches a round face there and runs on past it; move one of them a little"), "{floor}: {}", e.words());
    }
    for floor in [1e-7, 0.01, -1e-7, -0.01] {
        validate(&difference(&bored, &rod(r, Vec3::Z * floor, Vec3::Z, 1.1, 21.0), T).unwrap_or_else(|e| panic!("{floor}: {e:?}")), T).unwrap();
    }
}
