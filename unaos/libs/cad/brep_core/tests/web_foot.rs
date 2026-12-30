// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! WEB-FOOT (LEDGER SR1989): edges whose ends stand on something other than a square flat, rounded and chamfered: a web's foot against a round boss, straight and
//! drafted; the feet and the end in one go; a leaning web; the side of a drafted block; a curved vane into its hub. Against sums done apart, by strips.

mod common;

use brep_core::primitives::{box_, cylinder};
use brep_core::{Brep, Curve, Frame, Id, Refusal, Surface, Tol, Transform, Vec2, Vec3, area, chamfer, difference, extrude, extrude_tapered, fillet, tessellate, union, validate, volume};
use common::{manifold_chi, mesh_volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI};

const T: Tol = Tol::DEFAULT;

fn at(b: Brep, x: f64, y: f64, z: f64) -> Brep {
    b.transformed(&Transform::from_translation(Vec3::new(x, y, z))).unwrap()
}
fn turned(b: Brep, a: f64) -> Brep {
    b.transformed(&Transform::from_rotation(brep_core::Quat::from_axis_angle(Vec3::Z, a).unwrap()).unwrap()).unwrap()
}
fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    Profile { outer: Loop { edges: (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect(), area }, holes: vec![] }
}
fn level() -> Frame {
    Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap()
}

/// The plate, its top at z = 0; a boss of radius 20 on it, its seam at `seam`, drafted by `lean`; a web 8 thick from its middle to x = 45, 20 high, drafted by `tilt`.
fn lever(seam: f64, lean: f64, tilt: f64) -> Brep {
    let plate = at(box_(140.0, 80.0, 12.0, T).unwrap(), -50.0, -40.0, -12.0);
    let disc = Profile { outer: Loop { edges: vec![Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: 20.0, start: 0.0, sweep: 2.0 * PI }, src: EntityId(0) }], area: 400.0 * PI }, holes: vec![] };
    let boss = turned(extrude_tapered(&disc, &level(), Vec3::Z, 33.0, lean, T).unwrap(), seam);
    let web = extrude_tapered(&poly(&[(0.0, -4.0), (45.0, -4.0), (45.0, 4.0), (0.0, 4.0)]), &level(), Vec3::Z, 20.0, tilt, T).unwrap();
    union(&union(&plate, &boss, T).unwrap(), &web, T).unwrap()
}

/// The straight edges on z = 0 whose middle is where `on` says.
fn edges(b: &Brep, on: impl Fn(Vec3) -> bool) -> Vec<Id> {
    b.edges.iter().filter(|e| {
        let p = e.curve.point((e.t0 + e.t1) * 0.5);
        p.z.abs() < 1e-9 && on(p)
    }).map(|e| e.id).collect()
}

/// Sound; its volume `more` than `was` holds, to 1e-9 mm3 (`tol`); closed at two chords; the two faces along each edge of a blend of one normal there.
fn check(what: &str, was: &Brep, b: &Brep, more: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap() - volume(was).unwrap();
    println!("{what}: {got:.12} and by strips {more:.12}, apart by {:.1e}", (got - more).abs());
    assert!((got - more).abs() < 2e-9, "{what}: {got} and {more}");
    for chord in [0.3, 0.05] {
        let m = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}")).mesh;
        manifold_chi(&m).unwrap_or_else(|e| panic!("{what} at {chord}: {e}"));
        assert!((mesh_volume(&m) - volume(b).unwrap()).abs() < area(b).unwrap() * chord, "{what} at {chord}");
    }
}

/// One normal on both sides of every line a blend shares with a flat it touches.
fn smooth(what: &str, b: &Brep, r: f64) {
    let mut n = 0;
    for (i, e) in b.edges.iter().enumerate() {
        let fs: Vec<_> = b.coedges.iter().filter(|c| c.edge as usize == i).map(|c| &b.faces[b.loops[c.loop_ as usize].face as usize]).collect();
        let [f, g] = fs[..] else { panic!("{what}: {} faces on an edge", fs.len()) };
        let blend = |f: &brep_core::Face| matches!(f.surface, Surface::Cylinder { r: q, .. } if (q - r).abs() < 1e-12) || matches!(f.surface, Surface::Torus { minor, .. } if (minor - r).abs() < 1e-12);
        let flat = |f: &brep_core::Face| matches!(f.surface, Surface::Plane { .. });
        if !(blend(f) && flat(g) || blend(g) && flat(f)) || !matches!(e.curve, Curve::Line { .. } | Curve::Circle { .. }) {
            continue;
        }
        let normal = |f: &brep_core::Face, p: Vec3| {
            let (u, v) = f.surface.uv_raw(p);
            f.surface.normal(u, v).unwrap() * if f.reversed { -1.0 } else { 1.0 }
        };
        let turn = (0..=8).map(|k| e.curve.point(e.t0 + (e.t1 - e.t0) * k as f64 / 8.0)).map(|p| normal(f, p).cross(normal(g, p)).mag()).fold(0.0, f64::max);
        // An end of the blend is square to the flat it stops in.
        if turn < 0.5 {
            assert!(turn < 1e-7, "{what}: {turn}");
            n += 1;
        }
    }
    assert!(n >= 2, "{what}: {n} smooth lines");
}

/// A sum over the corner's cross section, by tanh-sinh steps in the angle about the ball: `long(d, h)` how long the corner is there, d out along the flat, h up the wall,
/// for walls square to the flat. The corner is the square of r less the quarter disc.
fn corner(r: f64, long: impl Fn(f64, f64) -> f64) -> f64 {
    let gauss = |a: f64, b: f64, f: &dyn Fn(f64) -> f64| -> f64 {
        let (h, m, w) = (1.0 / 32.0, (a + b) / 2.0, (b - a) / 2.0);
        (-130..=130).map(|i| {
            let t = i as f64 * h;
            let u = FRAC_PI_2 * t.sinh();
            f(m + w * u.tanh()) * w * FRAC_PI_2 * t.cosh() / u.cosh().powi(2) * h
        }).sum()
    };
    // At d out, from the flat up to where the ball is: r - sqrt(r^2 - (r - d)^2).
    gauss(0.0, r, &|d| {
        let top = r - (r * r - (r - d) * (r - d)).max(0.0).sqrt();
        gauss(0.0, top, &|h| long(d, h))
    })
}

const SQUARE: f64 = 1.0 - PI / 4.0;

/// The foot of an upright web on one side, from an upright boss to the web's end at 45.
fn foot(r: f64) -> f64 {
    corner(r, |d, _| 45.0 - (400.0 - (4.0 + d) * (4.0 + d)).sqrt())
}

#[test]
fn a_webs_foot_against_a_round_boss() {
    for seam in [0.0, 0.1, 0.3, 2.0, PI] {
        let b = lever(seam, 0.0, 0.0);
        for r in [0.5, 1.5, 6.0] {
            for (n, side) in [(1.0, "one"), (2.0, "both")] {
                let es = edges(&b, |p| (p.y.abs() - 4.0).abs() < 1e-9 && p.x > 15.0 && (n == 2.0 || p.y > 0.0));
                assert_eq!(es.len(), n as usize);
                let g = fillet(&b, &es, r, T).unwrap_or_else(|e| panic!("{seam} {r} {side}: {}", e.words()));
                check(&format!("{side}, r {r}, seam {seam}"), &b, &g, n * foot(r));
                smooth("a foot", &g, r);
                assert_eq!(g.faces.len(), b.faces.len() + n as usize);
            }
        }
    }
}

#[test]
fn both_feet_and_the_end_in_one_go() {
    let b = lever(0.1, 0.0, 0.0);
    let es = edges(&b, |p| (p.y.abs() < 4.0 + 1e-9 && (p.x - 45.0).abs() < 0.1) || (p.y.abs() - 4.0).abs() < 1e-9 && p.x > 15.0);
    assert_eq!(es.len(), 3);
    for r in [0.5, 1.5] {
        // The end is 8 wide, and at each of its two corners both feet run on to the plane that halves it: a corner d out is d longer there, on both.
        let more = 2.0 * foot(r) + 8.0 * r * r * SQUARE + 4.0 * corner(r, |d, _| d);
        let g = fillet(&b, &es, r, T).unwrap_or_else(|e| panic!("{r}: {}", e.words()));
        check(&format!("three edges, r {r}"), &b, &g, more);
        assert_eq!(g.faces.len(), b.faces.len() + 3);
        let c = chamfer(&b, &es, r, r, T).unwrap_or_else(|e| panic!("chamfer {r}: {}", e.words()));
        validate(&c, T).unwrap();
        assert_eq!(c.faces.len(), b.faces.len() + 3);
    }
}

/// Walls that lean by the draft: the corner between flat and wall holds phi = 90 + draft; its cross section is two triangles less a sector.
#[test]
fn a_drafted_web_on_a_drafted_boss() {
    for (deg, lean) in [(1.0f64, 1.0f64), (2.0, 2.0), (5.0, 5.0), (5.0, 0.0), (0.0, 5.0)] {
        let (a, bl) = (deg.to_radians(), lean.to_radians());
        let b = lever(0.3, bl, a);
        for r in [0.5, 1.5] {
            let es = edges(&b, |p| (p.y.abs() - 4.0).abs() < 1e-9 && p.x > 15.0);
            assert_eq!(es.len(), 2);
            let g = fillet(&b, &es, r, T).unwrap_or_else(|e| panic!("{deg} {r}: {}", e.words()));
            // By points: at (y, z) in the corner the web's foot runs from the boss's side to the end's leaning flat.
            let phi = FRAC_PI_2 + a;
            let s = r / (phi / 2.0).tan();
            let (cy, cz) = (4.0 + s, r);
            let (n, mut sum) = (1500, 0.0);
            // Strips in z, exact in y by Gauss over each.
            let zt = r - r * a.sin();
            let nodes = [(-0.9061798459386640, 0.2369268850561891), (-0.5384693101056831, 0.4786286704993665), (0.0, 0.5688888888888889), (0.5384693101056831, 0.4786286704993665), (0.9061798459386640, 0.2369268850561891)];
            for i in 0..n {
                for (x, w) in nodes {
                    // Crowded to z = 0, where the ball leaves the flat as a root.
                    let u = (i as f64 + (x + 1.0) / 2.0) / n as f64;
                    let (z, dz) = (zt * u * u, 2.0 * zt * u);
                    let y0 = 4.0 - z * a.tan();
                    let y1 = cy - (r * r - (cz - z) * (cz - z)).max(0.0).sqrt();
                    for (x2, w2) in nodes {
                        let y = y0 + (y1 - y0) * (x2 + 1.0) / 2.0;
                        let boss = 20.0 - z * bl.tan();
                        sum += w / 2.0 / n as f64 * dz * (y1 - y0) * w2 / 2.0 * (45.0 - z * a.tan() - (boss * boss - y * y).sqrt());
                    }
                }
            }
            check(&format!("draft {deg} on {lean}, r {r}"), &b, &g, 2.0 * sum);
            smooth("a drafted foot", &g, r);
        }
    }
}

/// The long top edge of a drafted block, whose two ends lean: taken off along it, its section times the length at each height.
#[test]
fn one_side_of_a_drafted_block() {
    for (deg, way) in [(2.0f64, 1.0), (15.0, 1.0), (5.0, -1.0)] {
        let a = deg.to_radians() * way;
        let b = extrude_tapered(&poly(&[(-40.0, -25.0), (40.0, -25.0), (40.0, 25.0), (-40.0, 25.0)]), &level(), Vec3::Z, 12.0, a, T).unwrap();
        let top = 25.0 - 12.0 * a.tan();
        let e: Vec<Id> = b.edges.iter().filter(|e| {
            let p = e.curve.point((e.t0 + e.t1) * 0.5);
            (p.z - 12.0).abs() < 1e-9 && (p.y - top).abs() < 1e-9
        }).map(|e| e.id).collect();
        assert_eq!(e.len(), 1);
        let r = 3.0;
        let g = fillet(&b, &e, r, T).unwrap_or_else(|x| panic!("{deg} {way}: {}", x.words()));
        // Down from the top by h the block is 80 - 2 (12 - h) tan a long, and the corner there from the ball out to the leaning wall.
        let phi = FRAC_PI_2 + a;
        let s = r / (phi / 2.0).tan();
        let ht = r - r * a.sin(); // where the ball leaves the wall
        let n = 200_000;
        let took: f64 = (0..n).map(|i| {
            let u = (i as f64 + 0.5) / n as f64;
            let (h, dh) = (ht * u * u, 2.0 * ht * u / n as f64);
            let wall = top + h * a.tan();
            let ball = top - s + (r * r - (r - h) * (r - h)).max(0.0).sqrt();
            (wall - ball) * (80.0 - 2.0 * (12.0 - h) * a.tan()) * dh
        }).sum();
        validate(&g, T).unwrap();
        let got = volume(&b).unwrap() - volume(&g).unwrap();
        println!("draft {deg} way {way}: {got} by strips {took}");
        assert!((got / took - 1.0).abs() < 1e-7, "{got} {took}");
        assert_eq!(g.faces.len(), b.faces.len() + 1);
        smooth("a block's side", &g, r);
    }
}

/// The plate and hub below, and the vane.
fn vaned(seam: f64) -> Brep {
    let plate = at(box_(140.0, 80.0, 12.0, T).unwrap(), -50.0, -40.0, -12.0);
    let arc = |r: f64, a: f64, s: f64, k: u32| Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: a, sweep: s }, src: EntityId(k) };
    let vane = Profile { outer: Loop { edges: vec![
        Edge::Line { from: Vec2::new(33.0, 0.0), to: Vec2::new(37.0, 0.0), src: EntityId(0) }, arc(37.0, 0.0, 1.2, 1),
        Edge::Line { from: Vec2::new(37.0 * 1.2f64.cos(), 37.0 * 1.2f64.sin()), to: Vec2::new(33.0 * 1.2f64.cos(), 33.0 * 1.2f64.sin()), src: EntityId(2) }, arc(33.0, 1.2, -1.2, 3)], area: 1.0 }, holes: vec![] };
    let hub = at(turned(cylinder(9.0, 20.0, T).unwrap(), seam), 35.0, 0.0, 0.0);
    union(&union(&plate, &hub, T).unwrap(), &extrude(&vane, &level(), Vec3::Z, 14.0, T).unwrap(), T).unwrap()
}

/// A vane 4 thick on an arc of 35 about the plate's own middle, from a hub at (35, 0) of 9 round to its free end, square to it.
#[test]
fn a_curved_vanes_foot_into_its_hub() {
    for seam in [0.0, 1.0, 2.5] {
        let b = vaned(seam);
        let on = |q: f64| edges(&b, move |p| (p.x.hypot(p.y) - q).abs() < 1e-9 && p.y > 5.0);
        for r in [0.5, 1.0] {
            // At q from the middle the hub is left where the two circles cross.
            let from = |q: f64| ((q * q + 35.0 * 35.0 - 81.0) / (70.0 * q)).acos();
            let out = corner(r, |d, _| (37.0 + d) * (1.2 - from(37.0 + d)));
            let inn = corner(r, |d, _| (33.0 - d) * (1.2 - from(33.0 - d)));
            for (es, more, what) in [(on(37.0), out, "outside"), (on(33.0), inn, "inside"), ([on(37.0), on(33.0)].concat(), out + inn, "both")] {
                assert!(!es.is_empty());
                let g = fillet(&b, &es, r, T).unwrap_or_else(|e| panic!("{what} {r} {seam}: {}", e.words()));
                check(&format!("{what} of the vane, r {r}, seam {seam}"), &b, &g, more);
            }
        }
    }
}

/// How large, and where it stops: in words, never a shape that is wrong.
#[test]
fn how_large_and_where_it_stops() {
    let b = lever(0.3, 0.0, 0.0);
    let one = edges(&b, |p| (p.y - 4.0).abs() < 1e-9 && p.x > 15.0);
    // Until it reaches past the boss's widest place, 16 from the web, or the web's own top at 20.
    let Err(Refusal::RadiusTooLarge { max, .. }) = fillet(&b, &one, 21.0, T) else { panic!("{:?}", fillet(&b, &one, 21.0, T).map(|b| b.faces.len())) };
    println!("the largest: {max}");
    assert!(fillet(&b, &one, max, T).is_ok() && fillet(&b, &one, max + 2e-4, T).is_err());
}

/// The lengths, each twice the last, up to sixteen setbacks. A web's side 0.1 inside the boss's: a prism that is to end wholly in the boss runs on from sqrt(400 - 19.9^2)
/// to sqrt(400 - (19.9 + r)^2), eleven times 0.04 at r 0.04, so of the lengths only the last does. A larger one is stopped by the boolean's own rule, a wall left
/// thinner than it can hold, before sixteen are too few.
#[test]
fn how_far_it_runs_on() {
    let plate = at(box_(140.0, 80.0, 12.0, T).unwrap(), -50.0, -40.0, -12.0);
    let boss = turned(cylinder(20.0, 33.0, T).unwrap(), 0.3);
    let web = at(box_(45.0, 8.0, 20.0, T).unwrap(), 0.0, 11.9, 0.0);
    let b = union(&union(&plate, &boss, T).unwrap(), &web, T).unwrap();
    let one = edges(&b, |p| (p.y - 19.9).abs() < 1e-9 && p.x > 0.0);
    assert_eq!(one.len(), 1);
    let left = |y: f64| (400.0 - y * y).sqrt();
    let need = (left(19.9) - left(19.94)) / 0.04;
    assert!(need > 8.0 && need < 16.0, "{need}");
    let g = fillet(&b, &one, 0.04, T).unwrap();
    check("0.04, the last length", &b, &g, corner(0.04, |d, _| 45.0 - left(19.9 + d)));
    let Err(Refusal::RadiusTooLarge { max, .. }) = fillet(&b, &one, 0.0999, T) else { panic!() };
    println!("the largest {max}");
    assert!((left(19.9) - left(19.9 + max)) / max < 16.0 && fillet(&b, &one, max + 2e-4, T).is_err());
}

/// A thin tube for a boss: the prism stops in its wall, and never comes out inside it.
#[test]
fn into_a_thin_tube() {
    let b = lever(0.3, 0.0, 0.0);
    for wall in [6.0, 2.0, 0.8, 0.2] {
        let tube = difference(&b, &at(cylinder(20.0 - wall, 50.0, T).unwrap(), 0.0, 0.0, -13.0), T).unwrap();
        let es = edges(&tube, |p| (p.y - 4.0).abs() < 1e-9 && p.x > 15.0);
        let mut r = 1.5;
        let g = match fillet(&tube, &es, r, T) {
            Err(Refusal::RadiusTooLarge { max, .. }) => {
                println!("a wall of {wall}: the largest {max}");
                assert!(wall < 0.3 && (max - 0.816).abs() < 0.01 && fillet(&tube, &es, max + 2e-4, T).is_err(), "{wall}: {max}");
                r = max;
                fillet(&tube, &es, r, T).unwrap()
            }
            g => g.unwrap(),
        };
        check(&format!("a tube's wall of {wall}, r {r}"), &tube, &g, foot(r));
    }
}

/// A drafted block, its four top edges rounded, every corner of it sharp: each corner is a mitre, the two rounds cut off in the plane that halves it, where they meet in
/// one ellipse; so at every height what is left is a rectangle, smaller by the same strip all round.
#[test]
fn all_round_the_top_of_a_drafted_block() {
    for (a, r) in [(0.05f64, 1.0), (2f64.to_radians(), 1.0), (15f64.to_radians(), 2.0), (-5f64.to_radians(), 1.0)] {
        let (x, y, z) = (15.0, 10.0, 10.0);
        let b = extrude_tapered(&poly(&[(0.0, 0.0), (x, 0.0), (x, y), (0.0, y)]), &level(), Vec3::Z, z, a, T).unwrap();
        let top: Vec<Id> = b.edges.iter().filter(|e| (e.curve.point((e.t0 + e.t1) * 0.5).z - z).abs() < 1e-9).map(|e| e.id).collect();
        assert_eq!(top.len(), 4);
        let g = fillet(&b, &top, r, T).unwrap_or_else(|e| panic!("{a} {r}: {}", e.words()));
        let s = r / ((FRAC_PI_2 + a) / 2.0).tan();
        let took = strips(r - r * a.sin(), |h| {
            let grown = 2.0 * (h - z) * a.tan();
            let w = s + h * a.tan() - (r * r - (r - h) * (r - h)).max(0.0).sqrt();
            let (p, q) = (x + grown, y + grown);
            p * q - (p - 2.0 * w) * (q - 2.0 * w)
        });
        check(&format!("all round, leaning {a:.3}, r {r}"), &b, &g, -took);
        smooth("all round", &g, r);
        assert_eq!((g.faces.len(), g.edges.len(), g.vertices.len()), (10, 20, 12));
        assert_eq!(g.edges.iter().filter(|e| matches!(e.curve, Curve::Ellipse { .. })).count(), 4, "a mitre at each corner");
    }
}

/// Chamfers: the corner is a triangle, d1 along the first face and d2 along the other.
#[test]
fn chamfered() {
    let b = lever(0.3, 0.0, 0.0);
    let es = edges(&b, |p| (p.y.abs() - 4.0).abs() < 1e-9 && p.x > 15.0);
    let by = |out: f64, up: f64| 2.0 * out * strips(1.0, |t| up * (1.0 - t) * (45.0 - (400.0 - (4.0 + out * t) * (4.0 + out * t)).sqrt()));
    check("a foot chamfered 1.5", &b, &chamfer(&b, &es, 1.5, 1.5, T).unwrap(), by(1.5, 1.5));
    let g = chamfer(&b, &es[..1], 1.0, 2.5, T).unwrap();
    let got = volume(&g).unwrap() - volume(&b).unwrap();
    let (p, q) = (by(1.0, 2.5) / 2.0, by(2.5, 1.0) / 2.0);
    println!("1 by 2.5: {got}, {p} or {q}");
    check("a foot chamfered 1 by 2.5", &b, &g, if (got - p).abs() < (got - q).abs() { p } else { q });
}

/// What it does not take, in words, never a shape that is wrong; and what the words say does build, does.
#[test]
fn what_is_still_refused() {
    use brep_core::fillet::{ROUND_AND_STRAIGHT, THIRD_ROUNDING};
    let said = |what: &str, b: &Brep, es: &[Id], r: f64| {
        let e = fillet(b, es, r, T).map(|b| b.faces.len()).expect_err(what);
        println!("{what}: {}", e.words());
        e
    };
    let b = lever(0.3, 0.0, 0.0);
    let rim: Vec<Id> = edges(&b, |p| (p.x.hypot(p.y) - 20.0).abs() < 1e-9);
    let feet = |b: &Brep| edges(b, |p| (p.y.abs() - 4.0).abs() < 1e-9 && p.x > 15.0);
    // The boss's own foot rounded first: three roundings would meet in one corner. And the web's first.
    let g = fillet(&b, &rim, 1.5, T).unwrap();
    assert_eq!(said("the boss's foot first", &g, &feet(&g), 1.5), Refusal::Unsupported(THIRD_ROUNDING));
    let g = fillet(&b, &feet(&b), 1.5, T).unwrap();
    for r in [0.5, 1.5, 3.0] {
        // At 1.5 it said "keep it under 1.5 mm", and under it nothing builds.
        assert_eq!(said("the web's feet first", &g, &edges(&g, |p| (p.x.hypot(p.y) - 20.0).abs() < 1e-9), r), Refusal::Unsupported(THIRD_ROUNDING));
    }
    // Both in one list.
    assert_eq!(said("both at once", &b, &[rim, feet(&b)].concat(), 1.5), Refusal::Unsupported(ROUND_AND_STRAIGHT));
    // A vane's two sides and its free end; its sides alone build.
    let v = vaned(1.0);
    let all: Vec<Id> = edges(&v, |p| p.y > 5.0 && p.x.hypot(p.y) < 38.0);
    assert_eq!(all.len(), 3);
    assert_eq!(said("a vane all round", &v, &all, 0.5), Refusal::Unsupported(ROUND_AND_STRAIGHT));
    let round: Vec<Id> = all.iter().copied().filter(|i| v.edges.iter().any(|e| e.id == *i && matches!(e.curve, Curve::Circle { .. }))).collect();
    assert_eq!(round.len(), 2);
    fillet(&v, &round, 0.5, T).unwrap();
}

/// The integral of f from 0 to b, the steps crowded to 0 where a ball leaves a flat as a root: 400 panels of five Gauss points.
fn strips(b: f64, f: impl Fn(f64) -> f64) -> f64 {
    let nodes = [(-0.9061798459386640, 0.2369268850561891), (-0.5384693101056831, 0.4786286704993665), (0.0, 0.5688888888888889), (0.5384693101056831, 0.4786286704993665), (0.9061798459386640, 0.2369268850561891)];
    let n = 400;
    (0..n).flat_map(|i| nodes.map(|(x, w)| {
        let u = (i as f64 + (x + 1.0) / 2.0) / n as f64;
        f(b * u * u) * 2.0 * b * u * w / 2.0 / n as f64
    })).sum()
}
