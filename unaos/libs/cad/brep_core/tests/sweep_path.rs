// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SWEEP-PATH (LEDGER SR1629): a profile carried along straight runs and arcs, to Pappus: V = A (sum of lengths + sum of angle x
//! (R - b)) to 1e-12, on a pipe, a bar off the path's line, an outline of every segment kind, S and U bends, both ways round;
//! watertight at three chords; and every path it does not take, by its sentence.

use brep_core::sweep::*;
use brep_core::{Arc2, Brep, Frame, Refusal, Source, Surface, Tol, Vec2, Vec3, sweep, tessellate, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const T: Tol = Tol::DEFAULT;
const Q: f64 = FRAC_PI_2;

fn v2(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn line(a: (f64, f64), b: (f64, f64), k: u32) -> Edge {
    Edge::Line { from: v2(a.0, a.1), to: v2(b.0, b.1), src: EntityId(k) }
}

fn arc(c: (f64, f64), r: f64, start: f64, sweep: f64, k: u32) -> Edge {
    Edge::Arc { arc: Arc2 { centre: v2(c.0, c.1), radius: r, start, sweep }, src: EntityId(k) }
}

fn ring(x: f64, y: f64, r: f64, k: u32, hole: bool) -> Loop {
    let s = if hole { -1.0 } else { 1.0 };
    Loop { edges: vec![arc((x, y), r, 0.0, s * TAU, k)], area: s * PI * r * r }
}

/// A pipe r 17 outside, 14 inside, about the path.
fn pipe() -> Profile {
    Profile { outer: ring(0.0, 0.0, 17.0, 1, false), holes: vec![ring(0.0, 0.0, 14.0, 2, true)] }
}

fn poly(q: &[(f64, f64)]) -> (Loop, (f64, f64)) {
    let n = q.len();
    let c = |i: usize| q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1;
    let a = (0..n).map(c).sum::<f64>() / 2.0;
    let m = |g: &dyn Fn(usize) -> f64| (0..n).map(|i| (g(i) + g((i + 1) % n)) * c(i)).sum::<f64>() / (6.0 * a);
    let at = (m(&|i| q[i].0), m(&|i| q[i].1));
    (Loop { edges: (0..n).map(|i| line(q[i], q[(i + 1) % n], 1 + i as u32)).collect(), area: a }, at)
}

/// Runs: ('l', length) or ('a', radius, degrees, left positive); from the origin along +y in the path's sketch.
#[derive(Clone, Copy)]
enum Run {
    L(f64),
    A(f64, f64),
}

fn path(runs: &[Run]) -> Vec<Edge> {
    let (mut p, mut h, mut out) = (v2(0.0, 0.0), Q, Vec::new());
    for (i, r) in runs.iter().enumerate() {
        match *r {
            Run::L(l) => {
                let q = p + v2(h.cos(), h.sin()) * l;
                out.push(Edge::Line { from: p, to: q, src: EntityId(100 + i as u32) });
                p = q;
            }
            Run::A(rad, deg) => {
                let (s, th) = (deg.signum(), deg.to_radians());
                let c = p + v2(-h.sin(), h.cos()) * (s * rad);
                let k = Arc2 { centre: c, radius: rad, start: h - s * Q, sweep: th };
                out.push(Edge::Arc { arc: k, src: EntityId(100 + i as u32) });
                h += th;
                p = c + v2((k.start + th).cos(), (k.start + th).sin()) * rad;
            }
        }
    }
    out
}

/// The path's sketch lies in the plane z = 0; the profile's sketch stands across it at the origin: its x is the path's
/// right (+x), its y up, facing back along the path.
fn standing() -> Frame {
    Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap()
}

fn go(p: &Profile, runs: &[Run]) -> Result<Brep, Refusal> {
    sweep(p, &standing(), &path(runs), &Frame::WORLD, &|e, r| EntityId(1000 * r.0 + e.0), T)
}

/// `x` the centroid's place right of the path.
fn check(what: &str, p: &Profile, x: f64, runs: &[Run]) -> Brep {
    let a = p.outer.area + p.holes.iter().map(|h| h.area).sum::<f64>();
    let want = a * runs.iter().map(|r| match *r {
        Run::L(l) => l,
        Run::A(rad, deg) => deg.to_radians().abs() * (rad + deg.signum() * x),
    }).sum::<f64>();
    let b = go(p, runs).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    validate(&b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(&b).unwrap();
    println!("{what}: {got} want {want}");
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.8, 0.2, 0.05] {
        assert_eq!(tessellate(&b, chord, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
    }
    let sides = p.outer.edges.len() + p.holes.iter().map(|h| h.edges.len()).sum::<usize>();
    assert_eq!(b.faces.len(), 2 + runs.len() * sides, "{what}: one wall a run and no cap between");
    // The path given backwards and out of order is the same path.
    let mut mixed = path(runs);
    mixed.reverse();
    let c = sweep(p, &standing(), &mixed, &Frame::WORLD, &|e, r| EntityId(1000 * r.0 + e.0), T).unwrap();
    assert_eq!(format!("{b:?}"), format!("{c:?}"), "{what}: the order of the path's pieces does not matter");
    b
}

#[test]
fn a_pipe_with_legs_is_pappus() {
    use Run::*;
    check("straight", &pipe(), 0.0, &[L(40.0)]);
    for deg in [90.0, -90.0, 30.0, 180.0, -200.0] {
        check(&format!("elbow {deg}"), &pipe(), 0.0, &[L(30.0), A(50.0, deg), L(30.0)]);
    }
    check("S", &pipe(), 0.0, &[L(10.0), A(50.0, 60.0), L(20.0), A(40.0, -60.0), L(10.0)]);
    check("S with no straight between", &pipe(), 0.0, &[A(50.0, 60.0), A(40.0, -60.0)]);
}

#[test]
fn an_outline_of_every_kind_off_the_path_is_pappus() {
    use Run::*;
    // A trapezium well to the right of the path: flat, upright and slanted sides sweep planes, cylinders and cones.
    let (outer, at) = poly(&[(4.0, -3.0), (16.0, -3.0), (13.0, 5.0), (4.0, 5.0)]);
    let p = Profile { outer, holes: vec![] };
    for deg in [90.0, -90.0] {
        let b = check(&format!("trapezium {deg}"), &p, at.0, &[L(12.0), A(25.0, deg), L(7.0)]);
        let n = |f: fn(&Surface) -> bool| b.faces.iter().filter(|x| f(&x.surface)).count();
        assert_eq!((n(|s| matches!(s, Surface::Cylinder { .. })), n(|s| matches!(s, Surface::Cone { .. }))), (1, 1));
    }
    // A half round against a flat: a torus wall.
    let half = Profile { outer: Loop { edges: vec![arc((0.0, 0.0), 6.0, -Q, PI, 1), line((0.0, 6.0), (0.0, -6.0), 2)], area: 18.0 * PI }, holes: vec![] };
    check("half round", &half, 8.0 / PI, &[L(12.0), A(25.0, 90.0), A(20.0, -45.0), L(7.0)]);
}

#[test]
fn each_wall_and_end_has_its_own_word() {
    let b = go(&pipe(), &[Run::L(30.0), Run::A(50.0, 90.0), Run::L(30.0)]).unwrap();
    for f in 0..b.faces.len() as u32 {
        let r = b.face_ref(f).unwrap();
        assert_eq!(b.resolve_face(&r), Ok(f), "{}", r.to_word());
    }
    let bend: Vec<_> = b.faces.iter().filter(|f| f.src == Source::Swept { op: brep_core::OpKind::Sweep, entity: EntityId(101_001) }).collect();
    assert!(matches!(bend[..], [f] if matches!(f.surface, Surface::Torus { major, minor, .. } if major == 50.0 && minor == 17.0)));
    let word = |w: &str| b.resolve_face(&brep_core::Ref::from_word(w).unwrap()).unwrap();
    let z = |f: u32| b.faces[f as usize].surface.frame().o;
    assert!(z(word("[sweep cap_start 0 0]")).y.abs() < 1e-12 && z(word("[sweep cap_end 0 0]")).x < -79.0);
}

#[test]
fn what_a_sweep_does_not_take_is_said() {
    use Run::*;
    let said = |runs: &[Edge]| sweep(&pipe(), &standing(), runs, &Frame::WORLD, &|e, _| e, T).err();
    let no = |s| Some(Refusal::Unsupported(s));
    assert_eq!(said(&[line((0.0, 0.0), (0.0, 30.0), 9), line((0.0, 30.0), (30.0, 30.0), 10)]), no(SWEEP_CORNER));
    assert_eq!(said(&[line((0.0, 0.0), (0.0, 30.0), 9), line((0.0, 40.0), (0.0, 60.0), 10)]), no(SWEEP_CHAIN));
    assert_eq!(said(&[]), no(SWEEP_CHAIN));
    assert_eq!(said(&[arc((-50.0, 0.0), 50.0, 0.0, TAU, 9)]), no(SWEEP_CLOSED));
    assert_eq!(said(&[arc((-50.0, 0.0), 50.0, 0.0, PI, 9), arc((-50.0, 0.0), 50.0, PI, PI, 10)]), no(SWEEP_CLOSED));
    assert_eq!(said(&[line((0.0, 5.0), (0.0, 30.0), 9)]), no(SWEEP_START));
    assert_eq!(said(&[line((0.0, 0.0), (9.0, 30.0), 9)]), no(SWEEP_START));
    // Three quarters round and on: the leg comes back through the first one. Just clear of it, it builds.
    let loops = |last: f64| go(&pipe(), &[L(60.0), A(30.0, 180.0), L(20.0), A(20.0, 90.0), L(last)]);
    assert_eq!(loops(40.0).err(), no(SWEEP_MEETS));
    // The last leg heads from x -40 toward the first leg's side at x -17: 17 and more short of it, clear.
    let ok = loops(22.0).unwrap();
    validate(&ok, T).unwrap();
    assert_eq!(loops(23.0 + 1e-9).err(), no(SWEEP_MEETS));
    // A bend on the outline's own side is as tight as its reach allows, and no tighter.
    for deg in [90.0, -90.0] {
        assert_eq!(go(&pipe(), &[L(5.0), A(17.0, deg)]).err(), Some(Refusal::SweepBend { radius: 17.0, reach: 17.0 }));
        validate(&go(&pipe(), &[L(5.0), A(17.01, deg)]).unwrap(), T).unwrap();
    }
    let s = go(&pipe(), &[A(12.0, 90.0)]).unwrap_err().sentence().unwrap();
    println!("{s}");
    assert_eq!(s, "a bend of radius 12 mm in the path is tighter than the profile, which reaches 17 mm toward its centre; make the bend's radius more than that");
}
