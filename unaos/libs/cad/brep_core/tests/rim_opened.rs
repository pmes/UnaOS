// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! RIM-OPENED (LEDGER SR1752): a rim rounded or chamfered after a keyway, a flat, grooves or a rib has cut it into arcs. The figure each
//! must meet is the same body eased FIRST, while its rim was whole (roads checked to closed forms of their own), and cut after.

use brep_core::{Arc2, Brep, Curve, Frame, Id, Refusal, Source, Surface, Tol, Vec2, Vec3, area, chamfer, difference, extrude, fillet, rim_of, rim_pieces, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

fn up(z: f64) -> Frame {
    Frame::new(Vec3::Z * z, Vec3::Z, Vec3::X).unwrap()
}
fn prism(f: &Frame, q: &[(f64, f64)], h: f64) -> Brep {
    let p: Vec<Vec2> = q.iter().map(|&(a, b)| Vec2::new(a, b)).collect();
    let n = p.len();
    let edges = (0..n).map(|i| Edge::Line { from: p[i], to: p[(i + 1) % n], src: EntityId(i as u32) }).collect();
    let area = (0..n).map(|i| p[i].cross(p[(i + 1) % n])).sum::<f64>() * 0.5;
    extrude(&Profile { outer: Loop { edges, area }, holes: vec![] }, f, f.z, h, T).unwrap()
}
fn boxed(x: (f64, f64), y: (f64, f64), z: (f64, f64)) -> Brep {
    prism(&up(z.0), &[(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1)], z.1 - z.0)
}
fn rod(r: f64, z: (f64, f64)) -> Brep {
    let arc = Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: 0.1, sweep: TAU }, src: EntityId(9) };
    extrude(&Profile { outer: Loop { edges: vec![arc], area: PI * r * r }, holes: vec![] }, &up(z.0), Vec3::Z, z.1 - z.0, T).unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Ease {
    Round(f64),
    Chamfer(f64, f64),
}
/// The round edges about the z axis at height `z`, radius `r`.
fn at(b: &Brep, r: f64, z: f64) -> Vec<Id> {
    b.edges.iter().filter(|e| matches!(&e.curve, Curve::Circle { f, r: q } if (q - r).abs() < 1e-6 && f.o.dist(Vec3::Z * z) < 1e-6 && f.z.cross(Vec3::Z).mag() < 1e-9)).map(|e| e.id).collect()
}
fn ease(b: &Brep, ids: &[Id], how: Ease) -> Result<Brep, Refusal> {
    match how {
        Ease::Round(r) => fillet(b, ids, r, T),
        Ease::Chamfer(a, d) => chamfer(b, ids, a, d, T),
    }
}
/// `whole` opened by `cuts` and eased at the rims (radius, height), against `whole` eased there and opened after.
fn same(what: &str, whole: &Brep, open: &dyn Fn(&Brep) -> Brep, rims: &[(f64, f64)], how: Ease) -> f64 {
    let ids = |b: &Brep| -> Vec<Id> { rims.iter().map(|&(r, z)| at(b, r, z)[0]).collect() };
    let first = open(&ease(whole, &ids(whole), how).unwrap_or_else(|e| panic!("{what}: {e:?}")));
    let cut = open(whole);
    for &(r, z) in rims {
        let n = at(&cut, r, z);
        assert!(!n.is_empty() && cut.edges.iter().filter(|e| n.contains(&e.id)).all(|e| e.v[0] != e.v[1]), "{what}: the rim is opened");
    }
    let last = ease(&cut, &ids(&cut), how).unwrap_or_else(|e| panic!("{what}: {e:?} {:?}", e.sentence()));
    validate(&last, T).unwrap();
    let mut worst = 0.0f64;
    for (a, b) in [(volume(&last).unwrap(), volume(&first).unwrap()), (area(&last).unwrap(), area(&first).unwrap())] {
        worst = worst.max(((a - b) / b).abs());
    }
    assert!(worst <= 1e-13, "{what}: {worst:e}");
    assert_eq!((last.faces.len(), last.edges.len(), last.vertices.len()), (first.faces.len(), first.edges.len(), first.vertices.len()), "{what}");
    for chord in [0.3, 0.1, 0.03] {
        assert_eq!(tessellate(&last, chord, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
    }
    // Every face keeps the word it had; the blend is named by the two faces it joins.
    let is_blend = |s: &Source| matches!(s, Source::Blend { .. });
    assert!(last.faces.iter().any(|f| is_blend(&f.src)), "{what}: a blend by its word");
    for f in last.faces.iter().filter(|f| !is_blend(&f.src)) {
        assert!(cut.faces.iter().any(|g| g.src == f.src), "{what}: {:?} is a word the body had", f.src);
    }
    worst
}

/// Shafts r 10: a keyway out at the end, a flat, twelve grooves.
#[test]
fn a_shaft_end_eased_last() {
    let shaft = rod(10.0, (0.0, 50.0));
    let grooves = |b: &Brep| {
        (0..12).fold(b.clone(), |b, i| {
            let (s, c) = (i as f64 * PI / 6.0).sin_cos();
            let q = [(9.2, 0.0), (10.6, -1.4), (10.6, 1.4)].map(|(x, y)| (x * c - y * s, x * s + y * c));
            difference(&b, &prism(&up(30.0), &q, 30.0), T).unwrap()
        })
    };
    let key = |b: &Brep| difference(b, &boxed((6.0, 12.0), (-3.0, 3.0), (30.0, 60.0)), T).unwrap();
    let flat = |b: &Brep| difference(b, &boxed((8.0, 12.0), (-12.0, 12.0), (30.0, 60.0)), T).unwrap();
    // Two keyways of different widths, one through the whole shaft.
    let two = |b: &Brep| difference(&key(b), &boxed((-12.0, -7.0), (-2.0, 2.0), (-1.0, 60.0)), T).unwrap();
    let opens: [(&str, &dyn Fn(&Brep) -> Brep); 4] = [("keyway", &key), ("flat", &flat), ("grooves", &grooves), ("two keyways", &two)];
    let (mut n, mut worst) = (0, 0.0f64);
    for (what, open) in opens {
        for how in [Ease::Round(1.0), Ease::Round(2.5), Ease::Chamfer(1.0, 1.0), Ease::Chamfer(2.5, 2.5), Ease::Chamfer(1.0, 3.0)] {
            worst = worst.max(same(&format!("{what}, {how:?}"), &shaft, open, &[(10.0, 50.0)], how));
            n += 1;
        }
    }
    println!("{n} shaft ends, {worst:.1e} at worst");
}

/// A bore keyed from end to end, both mouths at once; and a boss's foot with a rib standing against it.
#[test]
fn a_keyed_bore_and_a_ribbed_foot() {
    let hub = difference(&rod(16.0, (0.0, 20.0)), &rod(8.0, (-1.0, 21.0)), T).unwrap();
    let key = |b: &Brep| difference(b, &boxed((0.0, 10.3), (-2.5, 2.5), (-1.0, 21.0)), T).unwrap();
    for how in [Ease::Round(1.0), Ease::Chamfer(1.0, 1.0), Ease::Chamfer(0.5, 2.0)] {
        same(&format!("bore, {how:?}"), &hub, &key, &[(8.0, 0.0), (8.0, 20.0)], how);
    }
    let boss = union(&boxed((-40.0, 40.0), (-40.0, 40.0), (0.0, 8.0)), &rod(12.0, (8.0, 28.0)), T).unwrap();
    let f = Frame::new(Vec3::new(0.0, 3.0, 0.0), Vec3::Y * -1.0, Vec3::X).unwrap();
    let rib = |b: &Brep| union(b, &prism(&f, &[(8.0, 8.0), (35.0, 8.0), (8.0, 26.0)], 6.0), T).unwrap();
    for how in [Ease::Round(3.0), Ease::Chamfer(3.0, 3.0), Ease::Chamfer(1.0, 4.0)] {
        same(&format!("foot, {how:?}"), &boss, &rib, &[(12.0, 8.0)], how);
    }
}

/// A keyway shallower than the round, and one a key fills to below the flat and the wall: one shape, and the body eased first.
#[test]
fn a_shallow_keyway_and_a_sunk_key() {
    let shaft = rod(10.0, (0.0, 50.0));
    let shallow = |b: &Brep| difference(b, &boxed((9.0, 12.0), (-3.0, 3.0), (30.0, 60.0)), T).unwrap();
    // The key fills a deeper keyway up to x 9, its end 1 below the shaft's.
    let sunk = |b: &Brep| {
        let k = difference(b, &boxed((6.0, 12.0), (-3.0, 3.0), (30.0, 60.0)), T).unwrap();
        union(&k, &boxed((6.0, 9.0), (-3.0, 3.0), (30.0, 49.0)), T).unwrap()
    };
    // The same recess cut in one: down to x 6 over the last millimetre, to x 9 below it.
    let f = Frame::new(Vec3::new(0.0, 3.0, 0.0), Vec3::Y * -1.0, Vec3::X).unwrap();
    let recess = |b: &Brep| difference(b, &prism(&f, &[(6.0, 49.0), (9.0, 49.0), (9.0, 30.0), (12.0, 30.0), (12.0, 60.0), (6.0, 60.0)], 6.0), T).unwrap();
    for how in [Ease::Round(2.5), Ease::Chamfer(2.0, 3.0)] {
        same("a shallow keyway", &shaft, &shallow, &[(10.0, 50.0)], how);
        // The key was put in before the easing: what the ring takes off it is what it takes off the recess it leaves.
        let of = |b: &Brep| volume(&ease(b, &[at(b, 10.0, 50.0)[0]], how).unwrap()).unwrap();
        let first = volume(&recess(&ease(&shaft, &at(&shaft, 10.0, 50.0), how).unwrap())).unwrap();
        let (a, b) = (of(&sunk(&shaft)), of(&recess(&shaft)));
        assert!(((a - b) / b).abs() <= 1e-13 && ((a - first) / first).abs() <= 1e-13, "{a} {b} {first}");
    }
}

/// One arc named, or every one: the rim, either way. And with a straight edge in the same list.
#[test]
fn one_arc_is_the_rim() {
    let shaft = rod(10.0, (0.0, 50.0));
    let two = [(6.0, 12.0), (-12.0, -7.0)].iter().fold(shaft, |b, &x| difference(&b, &boxed(x, (-3.0, 3.0), (30.0, 60.0)), T).unwrap());
    let arcs = at(&two, 10.0, 50.0);
    assert_eq!(arcs.len(), 2);
    for &a in &arcs {
        let mut r = rim_of(&two, a, T);
        r.sort();
        assert_eq!(r, arcs, "the rim of one arc is both");
        assert_eq!(rim_pieces(&two, a, T), 2);
    }
    let one = fillet(&two, &arcs[..1], 1.5, T).unwrap();
    let all = fillet(&two, &arcs, 1.5, T).unwrap();
    assert!((volume(&one).unwrap() - volume(&all).unwrap()).abs() < 1e-9);
    assert_eq!(at(&one, 10.0, 50.0).len(), 0, "no arc of the old rim is left");
    assert_eq!(at(&one, 8.5, 50.0).len(), 2);
    // The two keyways end at one height: their two ends lie on one circle and are two edges, not one rim.
    for &a in &at(&two, 10.0, 30.0) {
        let side = |i: Id| { let e = two.edges.iter().find(|e| e.id == i).unwrap(); e.curve.point((e.t0 + e.t1) * 0.5).x > 0.0 };
        assert!(rim_of(&two, a, T).iter().all(|&i| side(i) == side(a)));
        assert!(matches!(fillet(&two, &[a], 0.5, T), Err(Refusal::RimBlocked { .. })));
    }
    // A keyway away from the shaft's seam: the arc stands in two edges, and is one piece to look at.
    let across = difference(&rod(10.0, (0.0, 50.0)), &boxed((-3.0, 3.0), (6.0, 12.0), (30.0, 60.0)), T).unwrap();
    let ids = at(&across, 10.0, 50.0);
    assert_eq!((ids.len(), rim_pieces(&across, ids[0], T)), (2, 1));
    // A whole circle, and a straight edge, are no opened rim.
    assert!(rim_of(&two, at(&two, 10.0, 0.0)[0], T).is_empty());
    // A block on the shaft's side: one of its upright edges in the same list as the rim.
    let b = union(&two, &boxed((0.0, 6.0), (5.0, 20.0), (5.0, 25.0)), T).unwrap();
    let upright = b.edges.iter().find(|e| matches!(e.curve, Curve::Line { .. }) && [0, 1].iter().all(|&i| { let p = b.vertices[e.v[i] as usize].p; (p.x - 6.0).abs() < 1e-9 && (p.y - 20.0).abs() < 1e-9 })).unwrap().id;
    let rim = at(&b, 10.0, 50.0)[0];
    let both = fillet(&b, &[rim, upright], 1.5, T).unwrap();
    let want = volume(&b).unwrap() - (volume(&two).unwrap() - volume(&all).unwrap()) - (1.0 - PI / 4.0) * 1.5 * 1.5 * 20.0;
    assert!((volume(&both).unwrap() - want).abs() < 1e-9);
}

/// What stands proud across the rim, or a pocket across a foot, is refused and named; so is a ring past the wall's end.
#[test]
fn what_stands_in_the_way_is_named() {
    let shaft = rod(10.0, (0.0, 50.0));
    let blocked = |what: &str, b: &Brep, id: Id| -> Surface {
        match fillet(b, &[id], 1.5, T) {
            Err(e @ Refusal::RimBlocked { by, .. }) => {
                assert!(e.sentence().unwrap().starts_with("something stands in the way of that rounding"));
                b.faces.iter().find(|f| f.id == by).unwrap_or_else(|| panic!("{what}: names a face of the body")).surface
            }
            r => panic!("{what}: {:?}", r.map(|b| volume(&b))),
        }
    };
    let side = |s: Surface| matches!(s, Surface::Plane { f } if f.z.y.abs() > 0.99);
    // A fin standing on the end, and one proud of the wall; a key above its shaft.
    let fin = union(&shaft, &boxed((5.0, 14.0), (-1.5, 1.5), (20.0, 58.0)), T).unwrap();
    assert!(side(blocked("a fin", &fin, at(&fin, 10.0, 50.0)[0])));
    let keyed = difference(&shaft, &boxed((6.0, 12.0), (-3.0, 3.0), (30.0, 60.0)), T).unwrap();
    let key = union(&keyed, &boxed((6.0, 12.0), (-3.0, 3.0), (30.0, 50.0)), T).unwrap();
    assert!(side(blocked("a key", &key, at(&key, 10.0, 50.0)[0])));
    // A pocket cut across a boss's foot.
    let boss = union(&boxed((-40.0, 40.0), (-40.0, 40.0), (0.0, 8.0)), &rod(12.0, (8.0, 28.0)), T).unwrap();
    let pocket = difference(&boss, &boxed((5.0, 30.0), (-4.0, 4.0), (5.0, 30.0)), T).unwrap();
    blocked("a pocket", &pocket, at(&pocket, 12.0, 8.0)[0]);
    // The keyway stops 20 below the end and the flange is 30 below it: the wall is whole from the rim as far as the flange.
    let flanged = union(&keyed, &rod(15.0, (0.0, 47.0)), T).unwrap();
    let id = at(&flanged, 10.0, 50.0)[0];
    match fillet(&flanged, &[id], 4.0, T) {
        Err(Refusal::RadiusTooLarge { max, .. }) => assert!((max - 3.0).abs() < 1e-9, "{max}"),
        r => panic!("{:?}", r.map(|b| volume(&b))),
    }
    assert!(fillet(&flanged, &[id], 2.9, T).is_ok());
}

/// RIM-PARTED (LEDGER SR1998): a rim that the wall's own seam parts beside what opened it, with every arc of it listed. The body is that of one arc listed.
#[test]
fn every_arc_listed_where_the_seam_parts_them() {
    let plate = boxed((-40.0, 40.0), (-40.0, 40.0), (0.0, 8.0));
    let boss = union(&plate, &rod(12.0, (8.0, 28.0)), T).unwrap();
    // The seam stands at 0.1; the rib goes out along -x, so the foot is one arc in two pieces.
    let f = Frame::new(Vec3::new(0.0, 3.0, 0.0), Vec3::Y * -1.0, Vec3::X).unwrap();
    let rib = |b: &Brep| union(b, &prism(&f, &[(-35.0, 8.0), (-8.0, 8.0), (-8.0, 26.0)], 6.0), T).unwrap();
    let cut = rib(&boss);
    let arcs = at(&cut, 12.0, 8.0);
    assert_eq!((arcs.len(), rim_pieces(&cut, arcs[0], T)), (2, 1));
    for how in [Ease::Round(3.0), Ease::Chamfer(3.0, 3.0), Ease::Chamfer(1.0, 4.0)] {
        let first = rib(&ease(&boss, &at(&boss, 12.0, 8.0), how).unwrap());
        let one = ease(&cut, &arcs[..1], how).unwrap();
        for ids in [vec![arcs[0], arcs[1]], vec![arcs[1], arcs[0]]] {
            let all = ease(&cut, &ids, how).unwrap_or_else(|e| panic!("{how:?}: {e:?}"));
            validate(&all, T).unwrap();
            let (v, w) = (volume(&all).unwrap(), volume(&first).unwrap());
            println!("{how:?}: {v:.9}, eased first {w:.9}");
            assert!((v - w).abs() <= 1e-12 * w);
            assert_eq!((volume(&one).unwrap(), one.faces.len()), (v, all.faces.len()));
        }
        // And with another edge in the list.
        let side = cut.edges.iter().find(|e| { let p = e.curve.point((e.t0 + e.t1) * 0.5); p.dist(Vec3::new(40.0, 40.0, 4.0)) < 1e-9 }).unwrap().id;
        let with = ease(&cut, &[arcs[0], side, arcs[1]], how).unwrap();
        let alone = volume(&cut).unwrap() - volume(&ease(&cut, &[side], how).unwrap()).unwrap();
        assert!((volume(&with).unwrap() - volume(&one).unwrap() + alone).abs() < 1e-8);
    }
    // A pocket across the foot is in the way whichever arcs are listed, and named the same.
    let pocket = difference(&cut, &boxed((-3.0, 3.0), (10.0, 20.0), (5.0, 9.0)), T).unwrap();
    let arcs = at(&pocket, 12.0, 8.0);
    assert!(arcs.len() > 2, "{}", arcs.len());
    let by = |ids: &[Id]| match fillet(&pocket, ids, 0.5, T) { Err(Refusal::RimBlocked { by, .. }) => by, r => panic!("{:?}", r.map(|b| volume(&b))) };
    assert_eq!(by(&arcs), by(&arcs[..1]));
    // Where the chain's own road builds, it is still that road: half a disc on the plate, its flat through the axis, the seam's two pieces square to it at both ends.
    let half = difference(&rod(12.0, (0.0, 20.0)), &boxed((-20.0, 0.0), (-20.0, 20.0), (-1.0, 21.0)), T).unwrap();
    let top = at(&half, 12.0, 20.0);
    assert_eq!(top.len(), 2);
    let b = fillet(&half, &top, 2.0, T).unwrap();
    assert_eq!(b.faces.iter().filter(|f| matches!(f.surface, Surface::Torus { .. })).count(), 2, "a blend for each arc, as it was");
}
