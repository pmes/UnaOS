// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DRAFT-RIM (LEDGER SR1988): a whole rim rounded or chamfered where the walls lean, all by one angle: a drafted plate with round corners, its top, the foot of a drafted
//! boss, a drafted pocket's mouth and floor. At every height such a body is one outline, and what is worked is a strip of one width all round it: that is the sum.

mod common;

use brep_core::primitives::box_;
use brep_core::{Arc2, Brep, Curve, Frame, Id, Refusal, Surface, Tol, Transform, Vec2, Vec3, area, chamfer, difference, extrude_tapered, fillet, tessellate, union, validate, volume};
use common::{manifold_chi, mesh_volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI};

const T: Tol = Tol::DEFAULT;

/// 2a by 2b, its corners round by c (0: sharp), its area at a strip w narrower all round (wider where w is less than nothing).
#[derive(Clone, Copy)]
struct Plan {
    a: f64,
    b: f64,
    c: f64,
}
impl Plan {
    fn area(&self, w: f64) -> f64 {
        let (a, b, c) = (self.a - w, self.b - w, if self.c > 0.0 { self.c - w } else { 0.0 });
        4.0 * a * b - (4.0 - PI) * c * c
    }
    /// From z = 0 up `h`, each side leaning in by `lean`.
    fn up(&self, h: f64, lean: f64) -> Brep {
        let (a, b, c) = (self.a, self.b, self.c);
        let mut edges = Vec::new();
        for (i, (x, y)) in [(a - c, -(b - c)), (a - c, b - c), (-(a - c), b - c), (-(a - c), -(b - c))].into_iter().enumerate() {
            let t = (i as f64 - 1.0) * FRAC_PI_2;
            if c > 0.0 {
                edges.push(Edge::Arc { arc: Arc2 { centre: Vec2::new(x, y), radius: c, start: t, sweep: FRAC_PI_2 }, src: EntityId(2 * i as u32) });
            }
            let (from, to) = match i {
                0 => (Vec2::new(a, y), Vec2::new(a, -y)),
                1 => (Vec2::new(x, b), Vec2::new(-x, b)),
                2 => (Vec2::new(-a, y), Vec2::new(-a, -y)),
                _ => (Vec2::new(x, -b), Vec2::new(-x, -b)),
            };
            edges.push(Edge::Line { from, to, src: EntityId(2 * i as u32 + 1) });
        }
        extrude_tapered(&Profile { outer: Loop { edges, area: self.area(0.0) }, holes: vec![] }, &Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, h, lean, T).unwrap()
    }
}
const PLATE: Plan = Plan { a: 40.0, b: 25.0, c: 8.0 };

fn at(b: Brep, z: f64) -> Brep {
    b.transformed(&Transform::from_translation(Vec3::new(0.0, 0.0, z))).unwrap()
}

/// The edges in the flat at `z`, but for those `far` from the middle or farther.
fn rim(b: &Brep, z: f64, far: f64) -> Vec<Id> {
    b.edges.iter().filter(|e| [0.0, 0.5, 1.0].iter().all(|t| { let p = e.curve.point(e.t0 + (e.t1 - e.t0) * t); (p.z - z).abs() < 1e-9 && p.x.abs() < far })).map(|e| e.id).collect()
}

#[derive(Clone, Copy, Debug)]
enum Ease {
    Round(f64),
    Chamfer(f64, f64),
}
impl Ease {
    fn on(self, b: &Brep, es: &[Id]) -> Result<Brep, Refusal> {
        match self {
            Ease::Round(r) => fillet(b, es, r, T),
            Ease::Chamfer(a, d) => chamfer(b, es, a, d, T),
        }
    }
    /// How far from the flat it reaches, and how far it stands from the wall at h from the flat; `phi` between the two, through what is worked.
    fn strip(self, phi: f64) -> (f64, Box<dyn Fn(f64) -> f64>) {
        match self {
            Ease::Round(r) => {
                let s = r / (phi / 2.0).tan();
                (s * phi.sin(), Box::new(move |h| s - h / phi.tan() - (r * r - (r - h) * (r - h)).max(0.0).sqrt()))
            }
            Ease::Chamfer(d1, d2) => {
                let deep = d2 * phi.sin();
                (deep, Box::new(move |h| d1 * (1.0 - h / deep)))
            }
        }
    }
}

/// Between 0 and b, the steps crowded to 0, where a ball leaves the flat as a root.
fn sum(b: f64, f: impl Fn(f64) -> f64) -> f64 {
    let nodes = [(-0.9061798459386640, 0.2369268850561891), (-0.5384693101056831, 0.4786286704993665), (0.0, 0.5688888888888889), (0.5384693101056831, 0.4786286704993665), (0.9061798459386640, 0.2369268850561891)];
    let n = 400;
    (0..n).flat_map(|i| nodes.map(|(x, w)| {
        let u = (i as f64 + (x + 1.0) / 2.0) / n as f64;
        f(b * u * u) * 2.0 * b * u * w / 2.0 / n as f64
    })).sum()
}

/// Sound, closed at two chords, `more` than it was; and smooth along both sides of every blend, where it is a rounding.
fn check(what: &str, was: &Brep, g: &Brep, more: f64, r: Option<f64>) {
    validate(g, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(g).unwrap() - volume(was).unwrap();
    println!("{what}: {got:.12} for {more:.12}, apart by {:.1e}", (got - more).abs());
    assert!((got - more).abs() < 1e-12 * volume(was).unwrap(), "{what}: {got} for {more}");
    for chord in [0.3, 0.05] {
        let m = tessellate(g, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}")).mesh;
        manifold_chi(&m).unwrap_or_else(|e| panic!("{what} at {chord}: {e}"));
        assert!((mesh_volume(&m) - volume(g).unwrap()).abs() < area(g).unwrap() * chord, "{what} at {chord}");
    }
    let Some(r) = r else { return };
    let blend = |f: &brep_core::Face| matches!(f.surface, Surface::Cylinder { r: q, .. } | Surface::Torus { minor: q, .. } if (q - r).abs() < 1e-12);
    let mut n = 0;
    for (i, e) in g.edges.iter().enumerate() {
        let fs: Vec<_> = g.coedges.iter().filter(|c| c.edge as usize == i).map(|c| &g.faces[g.loops[c.loop_ as usize].face as usize]).collect();
        assert_eq!(fs.len(), 2, "{what}");
        // A mitre is a crease; and a blend's cut end.
        if !(blend(fs[0]) || blend(fs[1])) || matches!(e.curve, Curve::Ellipse { .. }) || matches!(fs[0].surface, Surface::Plane { f } if f.z.x.abs() == 1.0) || matches!(fs[1].surface, Surface::Plane { f } if f.z.x.abs() == 1.0) {
            continue;
        }
        for k in 0..=8 {
            let p = e.curve.point(e.t0 + (e.t1 - e.t0) * k as f64 / 8.0);
            let nm = |f: &brep_core::Face| {
                let (u, v) = f.surface.uv_raw(p);
                f.surface.normal(u, v).unwrap() * if f.reversed { -1.0 } else { 1.0 }
            };
            let off = nm(fs[0]).cross(nm(fs[1])).mag();
            assert!(off < 1e-7 && nm(fs[0]).dot(nm(fs[1])) > 0.0, "{what}: a crease of {off} along edge {i}");
        }
        n += 1;
    }
    assert!(n >= 4, "{what}: {n}");
}

const LEANS: [f64; 8] = [1.0, 2.0, 5.0, 15.0, -1.0, -2.0, -5.0, -15.0];
const HOW: [Ease; 5] = [Ease::Round(0.5), Ease::Round(3.0), Ease::Chamfer(1.0, 1.0), Ease::Chamfer(0.5, 2.0), Ease::Chamfer(2.0, 0.5)];

/// The top of a drafted plate, all round: walls that lean in, and out.
#[test]
fn the_top_of_a_drafted_plate() {
    for deg in LEANS {
        let a = f64::to_radians(deg);
        let b = PLATE.up(12.0, a);
        let es = rim(&b, 12.0, 1e9);
        assert_eq!(es.len(), 8);
        for how in HOW {
            let g = how.on(&b, &es).unwrap_or_else(|e| panic!("{deg} {how:?}: {}", e.words()));
            // Through the metal: 90 and what the wall leans in.
            let (deep, w) = how.strip(FRAC_PI_2 + a);
            let plan = |h: f64| (12.0 - h) * a.tan();
            let took = sum(deep, |h| PLATE.area(plan(h)) - PLATE.area(plan(h) + w(h)));
            check(&format!("a top leaning {deg}, {how:?}"), &b, &g, -took, if let Ease::Round(r) = how { Some(r) } else { None });
            assert_eq!(g.faces.len(), b.faces.len() + 8);
        }
    }
}

/// The foot of a drafted boss on a plate: metal added, through the air.
#[test]
fn the_foot_of_a_drafted_boss() {
    let base = at(box_(140.0, 100.0, 10.0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(-70.0, -50.0, 0.0))).unwrap(), -10.0);
    for deg in LEANS {
        let a = f64::to_radians(deg);
        let b = union(&base, &PLATE.up(12.0, a), T).unwrap();
        let es = rim(&b, 0.0, 41.0);
        assert_eq!(es.len(), 8);
        for how in HOW {
            let g = how.on(&b, &es).unwrap_or_else(|e| panic!("{deg} {how:?}: {}", e.words()));
            let (deep, w) = how.strip(FRAC_PI_2 + a);
            let more = sum(deep, |h| PLATE.area(h * a.tan() - w(h)) - PLATE.area(h * a.tan()));
            check(&format!("a foot leaning {deg}, {how:?}"), &b, &g, more, if let Ease::Round(r) = how { Some(r) } else { None });
        }
    }
}

/// A drafted pocket: its mouth, its floor.
#[test]
fn a_drafted_pocket() {
    let block = box_(140.0, 100.0, 30.0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(-70.0, -50.0, -18.0))).unwrap();
    for deg in LEANS {
        let a = f64::to_radians(deg);
        // From z = 0, its floor, up through the block's top at 12; past it the tool goes on.
        let b = difference(&block, &PLATE.up(20.0, -a), T).unwrap();
        for how in HOW {
            let e = if let Ease::Round(r) = how { Some(r) } else { None };
            // The floor: its walls lean out as they rise, so the air there holds 90 + a.
            let (deep, w) = how.strip(FRAC_PI_2 + a);
            let more = sum(deep, |h| PLATE.area(-h * a.tan()) - PLATE.area(-h * a.tan() + w(h)));
            let floor = rim(&b, 0.0, 1e9);
            assert_eq!(floor.len(), 8);
            check(&format!("a pocket's floor leaning {deg}, {how:?}"), &b, &how.on(&b, &floor).unwrap_or_else(|e| panic!("{deg} {how:?}: {}", e.words())), more, e);
            // The mouth: the wall goes down and in, so the metal holds 90 + a, and the strip goes out into it.
            let took = sum(deep, |h| PLATE.area(-(12.0 - h) * a.tan() - w(h)) - PLATE.area(-(12.0 - h) * a.tan()));
            let mouth = rim(&b, 12.0, 60.0);
            assert_eq!(mouth.len(), 8);
            let g = how.on(&b, &mouth).unwrap_or_else(|e| panic!("{deg} {how:?}: {}", e.words()));
            check(&format!("a pocket's mouth leaning {deg}, {how:?}"), &b, &g, -took, e);
        }
    }
}

/// Half of the plate, cut square across: a run of a side, a round corner, a side, a corner, a side, that ends on the cut at both ends.
#[test]
fn an_open_run_with_round_corners() {
    for deg in [2.0, 15.0, -5.0] {
        let a = f64::to_radians(deg);
        let b = difference(&PLATE.up(12.0, a), &at(box_(100.0, 100.0, 30.0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(-100.0, -50.0, 0.0))).unwrap(), -5.0), T).unwrap();
        let es: Vec<Id> = b.edges.iter().filter(|e| { let p = e.curve.point((e.t0 + e.t1) / 2.0); (p.z - 12.0).abs() < 1e-9 && p.x > 1e-6 }).map(|e| e.id).collect();
        assert_eq!(es.len(), 5);
        for how in HOW {
            let g = how.on(&b, &es).unwrap_or_else(|e| panic!("{deg} {how:?}: {}", e.words()));
            let (deep, w) = how.strip(FRAC_PI_2 + a);
            let half = |h: f64, w: f64| { let d = (12.0 - h) * a.tan(); (PLATE.area(d) - PLATE.area(d + w)) / 2.0 };
            check(&format!("half a top leaning {deg}, {how:?}"), &b, &g, -sum(deep, |h| half(h, w(h))), if let Ease::Round(r) = how { Some(r) } else { None });
        }
    }
}

/// Sharp corners: mitres, two sides and four; chamfered too.
#[test]
fn sharp_corners_are_mitres() {
    let plan = Plan { a: 7.5, b: 5.0, c: 0.0 };
    for deg in LEANS {
        let a = f64::to_radians(deg);
        let b = plan.up(10.0, a);
        let es = rim(&b, 10.0, 1e9);
        assert_eq!(es.len(), 4);
        for how in [Ease::Round(1.0), Ease::Chamfer(1.0, 1.0), Ease::Chamfer(0.5, 1.5)] {
            let g = how.on(&b, &es).unwrap_or_else(|e| panic!("{deg} {how:?}: {}", e.words()));
            let (deep, w) = how.strip(FRAC_PI_2 + a);
            let d = |h: f64| (10.0 - h) * a.tan();
            check(&format!("sharp corners leaning {deg}, {how:?}"), &b, &g, -sum(deep, |h| plan.area(d(h)) - plan.area(d(h) + w(h))), if let Ease::Round(r) = how { Some(r) } else { None });
            assert_eq!((g.faces.len(), g.edges.len()), (10, 20));
        }
    }
}

/// How large: what is told builds, and a hair more does not. And walls of different leans are refused in words that say what builds.
#[test]
fn how_large_and_what_is_refused() {
    for deg in [2.0, 15.0, -5.0, -15.0] {
        let a = f64::to_radians(deg);
        for (what, plan, h) in [("round corners", Plan { a: 40.0, b: 25.0, c: 8.0 }, 25.0), ("a thin plate", PLATE, 3.0), ("sharp corners", Plan { a: 7.5, b: 5.0, c: 0.0 }, 10.0)] {
            let b = plan.up(h, a);
            let es = rim(&b, h, 1e9);
            let Err(e @ Refusal::RadiusTooLarge { max, .. }) = fillet(&b, &es, 20.0, T) else { panic!("{deg} {what}: {:?}", fillet(&b, &es, 20.0, T).map(|b| b.faces.len())) };
            println!("{what}, leaning {deg}: {max:.6}; {}", e.words());
            let g = fillet(&b, &es, max - 4e-6, T).unwrap_or_else(|e| panic!("{deg} {what}: {max}: {e:?}"));
            validate(&g, T).unwrap();
            assert!(fillet(&b, &es, max + 4e-6, T).is_err(), "{deg} {what}");
        }
    }
    // Three sides lean by 5 degrees and one stands upright.
    let b = difference(&Plan { a: 20.0, b: 15.0, c: 0.0 }.up(10.0, 5f64.to_radians()), &box_(40.0, 40.0, 40.0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(10.0, -20.0, -5.0))).unwrap(), T).unwrap();
    let es = rim(&b, 10.0, 1e9);
    assert_eq!(es.len(), 4);
    let e = fillet(&b, &es, 1.0, T).unwrap_err();
    println!("{}", e.words());
    assert_eq!(e, Refusal::Unsupported(brep_core::fillet::LEANS));
}
