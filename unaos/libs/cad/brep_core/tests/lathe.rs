// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! LATHE-RIM (LEDGER SR1650): the rim between two faces turned about one axis, rounded or chamfered: a V groove's outer edges and its
//! floor's, a tapered shoulder, inside a bore, on a chamfer. Each to 1e-12 of the revolve that draws the same round in its outline,
//! whose own volume is Pappus's; watertight at three chords; what bounds the radius.

use brep_core::{Arc2, Brep, Frame, Refusal, Surface, Tol, Vec2, Vec3, chamfer, fillet, revolve, tessellate, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::TAU;

const T: Tol = Tol::DEFAULT;

/// The outline (radius, z) turned about z; a corner given a radius is drawn round.
fn turned(q: &[(f64, f64)], round: &[(usize, f64)]) -> Brep {
    let n = q.len();
    let v = |i: usize| Vec2::new(q[i % n].0, q[i % n].1);
    let mut edges: Vec<Edge> = Vec::new();
    let mut ends: Vec<(Vec2, Vec2)> = Vec::new();
    for i in 0..n {
        let r = round.iter().find(|x| x.0 == i).map_or(0.0, |x| x.1);
        let (a, b) = ((v(i + n - 1) - v(i)).normalize().unwrap(), (v(i + 1) - v(i)).normalize().unwrap());
        let half = a.dot(b).acos() / 2.0;
        ends.push((v(i) + a * (r / half.tan()), v(i) + b * (r / half.tan())));
    }
    for i in 0..n {
        let r = round.iter().find(|x| x.0 == i).map_or(0.0, |x| x.1);
        if r > 0.0 {
            let (p, s) = ends[i];
            let (a, b) = ((v(i + n - 1) - v(i)).normalize().unwrap(), (v(i + 1) - v(i)).normalize().unwrap());
            let c = v(i) + (a + b).normalize().unwrap() * (r / (a.dot(b).acos() / 2.0).sin());
            let ang = |x: Vec2| (x - c).y.atan2((x - c).x);
            let sweep = libm::remainder(ang(s) - ang(p), TAU);
            edges.push(Edge::Arc { arc: Arc2 { centre: c, radius: r, start: ang(p), sweep }, src: EntityId(100 + i as u32) });
        }
        edges.push(Edge::Line { from: ends[i].1, to: ends[(i + 1) % n].0, src: EntityId(i as u32) });
    }
    let area = (0..n).map(|i| v(i).cross(v(i + 1)) / 2.0).sum();
    let f = Frame::new(Vec3::ZERO, Vec3::new(0.6, 0.8, 0.0).cross(Vec3::Z), Vec3::new(0.6, 0.8, 0.0)).unwrap();
    revolve(&Profile { outer: Loop { edges, area }, holes: vec![] }, &f, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// The rim of radius `r` at height `z`.
fn rim(b: &Brep, r: f64, z: f64) -> brep_core::Id {
    b.edges.iter().find(|e| matches!(e.curve, brep_core::Curve::Circle { f, r: q } if (q - r).abs() < 1e-9 && (f.o.z - z).abs() < 1e-9)).expect("the rim").id
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    println!("{what}: {got} want {want}");
    assert!((got / want - 1.0).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        assert_eq!(tessellate(b, chord, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
    }
}

/// A pulley: r 30, a V groove down to a floor r 20, bored r 5.
const PULLEY: [(f64, f64); 8] = [(5.0, 0.0), (30.0, 0.0), (30.0, 5.0), (20.0, 9.0), (20.0, 11.0), (30.0, 15.0), (30.0, 20.0), (5.0, 20.0)];

#[test]
fn a_groove_s_rims_and_floor_round_as_they_would_be_drawn() {
    let b = turned(&PULLEY, &[]);
    for (what, picks) in [
        ("one rim", &[(2usize, 1.0f64)][..]),
        ("both rims", &[(2, 1.0), (5, 1.0)]),
        ("the floor's edges", &[(3, 0.8), (4, 0.8)]),
        ("all four", &[(2, 0.7), (3, 0.7), (4, 0.7), (5, 0.7)]),
        ("a large round", &[(2, 7.0)]),
    ] {
        let ids: Vec<_> = picks.iter().map(|p| rim(&b, PULLEY[p.0].0, PULLEY[p.0].1)).collect();
        let got = fillet(&b, &ids, picks[0].1, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        check(what, &got, volume(&turned(&PULLEY, picks)).unwrap());
        assert_eq!(got.faces.iter().filter(|f| matches!(f.surface, Surface::Torus { .. })).count(), picks.len());
    }
    // Beside a rim of the plane kind, in one statement: the groove's edge and the pulley's own.
    let got = fillet(&b, &[rim(&b, 30.0, 0.0), rim(&b, 30.0, 5.0)], 1.0, T).unwrap();
    check("two kinds of rim", &got, volume(&turned(&PULLEY, &[(1, 1.0), (2, 1.0)])).unwrap());
}

#[test]
fn a_taper_s_shoulder_and_a_bore_s_inside() {
    // A spindle: a cone up to a cylinder, and the same turned inside out as a bore.
    let out = [(0.0, 0.0), (12.0, 0.0), (8.0, 20.0), (8.0, 30.0), (0.0, 30.0)];
    let b = turned(&out, &[]);
    check("a shoulder", &fillet(&b, &[rim(&b, 8.0, 20.0)], 6.0, T).unwrap(), volume(&turned(&out, &[(2, 6.0)])).unwrap());
    let bore = [(6.0, 0.0), (20.0, 0.0), (20.0, 30.0), (9.0, 30.0), (9.0, 15.0)];
    let b = turned(&bore, &[]);
    check("inside a bore", &fillet(&b, &[rim(&b, 9.0, 15.0)], 4.0, T).unwrap(), volume(&turned(&bore, &[(4, 4.0)])).unwrap());
    // Two cones, tip to tip outward.
    let spool = [(0.0, 0.0), (10.0, 0.0), (4.0, 8.0), (10.0, 16.0), (0.0, 16.0)];
    let b = turned(&spool, &[]);
    check("a spool's waist", &fillet(&b, &[rim(&b, 4.0, 8.0)], 3.0, T).unwrap(), volume(&turned(&spool, &[(2, 3.0)])).unwrap());
}

#[test]
fn a_rim_chamfered_is_the_cone_between_its_two_lengths() {
    let b = turned(&PULLEY, &[]);
    let id = rim(&b, 30.0, 5.0);
    let w = Vec2::new(-10.0, 4.0).normalize().unwrap();
    // d1 goes along the face that runs the edge forward, as on a straight edge: here the groove's flank.
    let drawn = |on_rim: f64, on_flank: f64| {
        let mut q = PULLEY.to_vec();
        q.splice(2..3, [(30.0, 5.0 - on_rim), (30.0 + w.x * on_flank, 5.0 + w.y * on_flank)]);
        volume(&turned(&q, &[])).unwrap()
    };
    check("chamfered 1 by 2", &chamfer(&b, &[id], 1.0, 2.0, T).unwrap(), drawn(2.0, 1.0));
    check("chamfered evenly", &chamfer(&b, &[id], 1.5, 1.5, T).unwrap(), drawn(1.5, 1.5));
}

#[test]
fn what_bounds_it_and_what_is_refused() {
    let b = turned(&PULLEY, &[]);
    let id = rim(&b, 30.0, 5.0);
    // The rim's land is 5 wide, the flank longer: r / tan(half the angle between them) = 5.
    let half = (Vec2::new(0.0, -1.0).dot(Vec2::new(-10.0, 4.0).normalize().unwrap())).acos() / 2.0;
    match fillet(&b, &[id], 20.0, T) {
        Err(Refusal::RadiusTooLarge { edge, max }) => assert!(edge == id && (max - 5.0 * half.tan()).abs() < 1e-12, "{max}"),
        other => panic!("{other:?}"),
    }
    assert!(fillet(&b, &[id], 5.0 * half.tan() - 1e-3, T).is_ok());
    // A round that would reach the axis: a peg's bulge so sharp its ball's centre is across it.
    let peg = [(0.0, 0.0), (0.5, 0.0), (3.0, 4.0), (0.5, 8.0), (0.0, 8.0)];
    let b = turned(&peg, &[]);
    let reach = 3.0 * (Vec2::new(-2.5, -4.0).normalize().unwrap().dot(Vec2::new(-2.5, 4.0).normalize().unwrap()).acos() / 2.0).sin();
    check("a ball on the axis but for a hair", &fillet(&b, &[rim(&b, 3.0, 4.0)], 2.5, T).unwrap(), volume(&turned(&peg, &[(2, 2.5)])).unwrap());
    assert!(matches!(fillet(&b, &[rim(&b, 3.0, 4.0)], 2.6, T), Err(Refusal::RadiusTooLarge { max, .. }) if (max - reach).abs() < 1e-12));
}

/// TAPER-RIM (LEDGER SR1668): a flat's rim against a taper: a spindle's two ends (wider and narrower than it), a bored one's mouths, the foot
/// of a leaning boss on its plate, a countersink's mouth. Fillet and chamfer, each against the same round drawn in the outline.
#[test]
fn a_flat_s_rim_against_a_taper() {
    let spindle = [(0.0, 0.0), (12.0, 0.0), (8.0, 40.0), (0.0, 40.0)];
    let bored = [(3.0, 0.0), (12.0, 0.0), (8.0, 40.0), (5.0, 40.0)];
    let boss = [(0.0, 0.0), (30.0, 0.0), (30.0, 5.0), (12.0, 5.0), (9.0, 17.0), (0.0, 17.0)];
    let sunk = [(4.0, 0.0), (30.0, 0.0), (30.0, 10.0), (9.0, 10.0), (4.0, 5.0)];
    for (what, q, i, r) in [
        ("the big end", &spindle[..], 1, 2.0),
        ("the small end", &spindle[..], 2, 1.5),
        ("a bored end", &bored[..], 1, 1.0),
        ("a bore's mouth, narrowing", &bored[..], 0, 1.0),
        ("a bore's mouth, wide end", &bored[..], 3, 1.0),
        ("a boss's foot", &boss[..], 3, 3.0),
        ("a boss's top", &boss[..], 4, 2.0),
        ("a countersink's mouth", &sunk[..], 3, 1.0),
    ] {
        let b = turned(q, &[]);
        let e = rim(&b, q[i].0, q[i].1);
        let x = fillet(&b, &[e], r, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        check(what, &x, volume(&turned(q, &[(i, r)])).unwrap());
        assert_eq!(x.faces.len(), b.faces.len() + 1, "{what}");
        // Chamfered: d1 along the flat, d2 along the taper, drawn as two corners.
        let n = q.len();
        let (p, a, c) = (q[i], q[(i + n - 1) % n], q[(i + 1) % n]);
        let to = |s: (f64, f64), d: f64| { let l = (s.0 - p.0).hypot(s.1 - p.1); (p.0 + (s.0 - p.0) * d / l, p.1 + (s.1 - p.1) * d / l) };
        let (da, dc) = if (a.1 - p.1).abs() < 1e-12 { (1.0, 0.7) } else { (0.7, 1.0) };
        let mut cut = q.to_vec();
        cut.splice(i..=i, [to(a, da), to(c, dc)]);
        check(&format!("{what} chamfered"), &chamfer(&b, &[e], 1.0, 0.7, T).unwrap_or_else(|e| panic!("{what}: {e:?}")), volume(&turned(&cut, &[])).unwrap());
    }
    // Both ends of the spindle at once.
    let b = turned(&spindle, &[]);
    check("both ends", &fillet(&b, &[rim(&b, 12.0, 0.0), rim(&b, 8.0, 40.0)], 1.5, T).unwrap(), volume(&turned(&spindle, &[(1, 1.5), (2, 1.5)])).unwrap());
}

#[test]
fn what_bounds_a_taper_s_rim() {
    let max = |r: Result<Brep, Refusal>| match r {
        Err(Refusal::RadiusTooLarge { max, .. }) => max,
        x => panic!("{:?}", x.map(|b| b.faces.len())),
    };
    // A bored end: the flat left between the bore r 6 and the rim r 8 is 2 wide; the round takes r / tan(half) of it.
    let q = [(6.0, 0.0), (12.0, 0.0), (8.0, 40.0), (6.0, 40.0)];
    let b = turned(&q, &[]);
    let e = rim(&b, 8.0, 40.0);
    let half = (PI_2 + (4.0f64 / 40.0).atan()) / 2.0;
    assert!((max(fillet(&b, &[e], 2.5, T)) - 2.0 * half.tan()).abs() < 1e-9);
    assert!(fillet(&b, &[e], 2.0 * half.tan() - 0.01, T).is_ok());
    // A boss's foot: the plate's edge, 18 beyond it.
    let b = turned(&[(0.0, 0.0), (15.0, 0.0), (15.0, 5.0), (12.0, 5.0), (9.0, 17.0), (0.0, 17.0)], &[]);
    let half = (PI_2 + (3.0f64 / 12.0).atan()) / 2.0;
    assert!((max(fillet(&b, &[rim(&b, 12.0, 5.0)], 9.0, T)) - 3.0 * half.tan()).abs() < 1e-9);
}

const PI_2: f64 = std::f64::consts::FRAC_PI_2;
