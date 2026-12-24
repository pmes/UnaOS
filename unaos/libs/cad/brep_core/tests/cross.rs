// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-CROSS (LEDGER SR1562): a hole across a shaft at any angle and offset, and a keyway with round ends.
//! The shaft is R 12 about z, z in [-H, H]. A hole of radius r whose axis is tilted alpha from z and passes d from it
//! removes V = (1 / sin alpha) times the integral over the hole's own disc of the chord 2 sqrt(R^2 - x^2). At d = 0 that is
//! 8 R / (3 sin alpha) [(R^2 + r^2) E(k) - (R^2 - r^2) K(k)], k = r / R, K and E by the arithmetic-geometric mean; off centre it
//! is integrated here in a variable of its own (x = d + r sin th, the trapezoid rule on a whole period, which converges
//! geometrically), nothing of brep_core's.

mod common;

use brep_core::{
    Brep, Curve, CylCyl, Frame, Intersection, Plane, Refusal, Surface, Tol, Transform, Vec2, Vec3, cylcyl, difference, extrude, intersect,
    revolve, tessellate, union, validate, volume,
};
use common::{manifold_chi, max_deviation, mesh_volume, rel};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const T: Tol = Tol::DEFAULT;
const R: f64 = 12.0;

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// A solid cylinder about `f.z` from f.o, its seam on f.x.
fn rod(f: &Frame, r: f64, len: f64) -> Brep {
    let xz = Frame::new(f.o, f.z.cross(f.x) * -1.0, f.x).unwrap();
    revolve(&poly(&[(0.0, 0.0), (r, 0.0), (r, len), (0.0, len)]), &xz, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// The shaft, its seam at `turn`, half length `h`.
fn shaft(h: f64, turn: f64) -> Brep {
    rod(&Frame::new(Vec3::new(0.0, 0.0, -h), Vec3::Z, Vec3::new(turn.cos(), turn.sin(), 0.0)).unwrap(), R, 2.0 * h)
}

/// A drill of radius r through (d, 0, z), its axis in the plane x = d tilted alpha from z, its seam turned by `turn`,
/// reaching `l` each way.
fn drill(r: f64, d: f64, z: f64, alpha: f64, l: f64, turn: f64) -> Brep {
    let dir = Vec3::new(0.0, alpha.sin(), alpha.cos());
    let x = Vec3::X * turn.cos() + dir.cross(Vec3::X) * turn.sin();
    rod(&Frame::new(Vec3::new(d, 0.0, z) - dir * l, dir, x).unwrap(), r, 2.0 * l)
}

/// K and E by the arithmetic-geometric mean.
fn ke(k: f64) -> (f64, f64) {
    let (mut a, mut b, mut c, mut p) = (1.0f64, (1.0 - k * k).sqrt(), k, 0.5);
    let mut s = 0.5 * c * c;
    while c.abs() > 1e-17 {
        (a, b, c) = ((a + b) / 2.0, (a * b).sqrt(), (a - b) / 2.0);
        p *= 2.0;
        s += p * c * c;
        if p > 1e4 {
            break;
        }
    }
    let kk = FRAC_PI_2 / a;
    (kk, kk * (1.0 - s))
}

fn closed(r: f64, alpha: f64) -> f64 {
    let (k, e) = ke(r / R);
    8.0 * R / 3.0 * ((R * R + r * r) * e - (R * R - r * r) * k) / alpha.sin()
}

fn off_centre(r: f64, d: f64, alpha: f64) -> f64 {
    let n = 4000;
    let s: f64 = (0..n)
        .map(|i| {
            let th = TAU * i as f64 / n as f64;
            let x = d + r * th.sin();
            2.0 * r * r * th.cos().powi(2) * ((R - x) * (R + x)).sqrt()
        })
        .sum();
    s * TAU / n as f64 / alpha.sin()
}

fn removed(b: &Brep, c: &Brep) -> (Brep, f64) {
    let out = difference(b, c, T).unwrap();
    let v = volume(b).unwrap() - volume(&out).unwrap();
    (out, v)
}

/// Condition 5: at three chord steps every edge of the mesh is two triangles' (chi 2 - 2 genus), every node of a triangle
/// within the chord of the exact face, and the volume closes on the exact one.
fn watertight(what: &str, b: &Brep, chi: i64) {
    let exact = volume(b).unwrap();
    let mut last = f64::INFINITY;
    for chord in [0.4, 0.1, 0.02] {
        let t = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}"));
        assert_eq!(manifold_chi(&t.mesh).unwrap(), chi, "{what} at {chord}");
        let far = max_deviation(b, &t);
        assert!(far <= chord * 1.05, "{what} at {chord}: a triangle {far} off its face");
        let e = rel(mesh_volume(&t.mesh), exact);
        assert!((e < last || e < 1e-14) && e < chord * 0.2, "{what} at {chord}: volume off by {e}");
        last = e;
    }
}

#[test]
fn a_cross_hole_is_the_closed_form() {
    let mut worst = (0.0f64, 0.0f64);
    for deg in [90.0f64, 60.0, 30.0] {
        let alpha = deg.to_radians();
        let h = 16.0 + 2.0 * R / alpha.tan() + 2.0 * R / alpha.sin();
        let l = 2.0 * R / alpha.sin() + 2.0 * R;
        for k in [0.05, 0.25, 0.5, 0.75, 0.95] {
            let r = k * R;
            let room = R - r;
            for d in [0.0, 0.5 * room, 0.97 * room] {
                // Off the seam, and across it: the shaft's seam at -y is where this hole leaves.
                for (st, dt) in [(0.3, 0.9), (-FRAC_PI_2, 0.0)] {
                    let (out, got) = removed(&shaft(h, st), &drill(r, d, 0.0, alpha, l, dt));
                    let rep = validate(&out, T).unwrap();
                    assert_eq!(rep.genus, [1]);
                    let want = off_centre(r, d, alpha);
                    if d == 0.0 {
                        assert!(rel(want, closed(r, alpha)) < 1e-13, "the two references: {want} {}", closed(r, alpha));
                    }
                    // The part's own mass; and the hole alone, whose figure is a difference of two volumes and so carries
                    // the body's rounding.
                    let body = PI * R * R * 2.0 * h;
                    let (e, eh) = ((got - want).abs() / (body - want), rel(got, want));
                    worst = (worst.0.max(e), worst.1.max(eh));
                    println!("{deg} deg r/R {k} d {d:.4} seam {st:.2}: mass off by {e:.1e}; hole {got} want {want}, off by {eh:.1e}");
                    assert!(e <= 1e-13, "{deg} deg r/R {k} d {d}: {got} vs {want}: {e:e}");
                    assert!(eh <= 1e-12 + 1e-14 * body / want, "{deg} deg r/R {k} d {d}: the hole {eh:e}");
                    assert_eq!(rep.faces, 4, "two ends, the shaft, the bore");
                }
            }
        }
    }
    println!("worst: the part {:.2e}, the hole {:.2e}", worst.0, worst.1);
}

#[test]
fn a_cross_drilled_shaft_is_watertight() {
    for (what, r, d, deg, st, dt) in [
        ("square", 3.0, 0.0, 90.0f64, 0.3, 0.9),
        ("on both seams", 3.0, 0.0, 90.0, -FRAC_PI_2, 0.0),
        ("off centre", 3.0, 7.0, 90.0, 0.3, 0.9),
        ("tilted", 4.0, 2.0, 60.0, 0.3, 0.9),
        ("steep", 4.0, 0.0, 30.0, 1.9, 2.0),
        ("wide", 11.0, 0.0, 90.0, 0.3, 0.9),
        ("wide, on the seams", 11.0, 0.0, 90.0, -FRAC_PI_2, 0.0),
        ("fine", 0.6, 11.0, 90.0, 0.3, 0.9),
    ] {
        let b = difference(&shaft(60.0, st), &drill(r, d, 0.0, deg.to_radians(), 60.0, dt), T).unwrap();
        watertight(what, &b, 0);
        // The mesh is the size of the part's, not of the ear-cut's long triangles halved (that was 740 times the shaft's).
        let n = |b: &Brep| tessellate(b, 0.02, T).unwrap().mesh.triangles.len();
        let (cut, whole) = (n(&b), n(&shaft(60.0, st)));
        println!("{what}: {cut} triangles, the uncut shaft {whole}");
        assert!(cut <= 8 * whole, "{what}: {cut} triangles");
    }
}

/// A prism with round ends: half width a, the two end centres `len` apart along z about `z`, floor at rho zb, top past the
/// surface, turned by `turn` about the shaft's axis.
fn round_key(a: f64, len: f64, z: f64, zb: f64, turn: f64) -> Brep {
    let out = Vec3::new(turn.cos(), turn.sin(), 0.0);
    // The sketch: x along the shaft, y across it, the extrude outward.
    let f = Frame::new(out * zb + Vec3::Z * z, out, Vec3::Z).unwrap();
    let h = len * 0.5;
    let arc = |cx: f64, start: f64| Edge::Arc {
        arc: brep_core::Arc2 { centre: Vec2::new(cx, 0.0), radius: a, start, sweep: PI },
        src: EntityId(0),
    };
    let line = |x0: f64, x1: f64, y: f64| Edge::Line { from: Vec2::new(x0, y), to: Vec2::new(x1, y), src: EntityId(1) };
    let edges = vec![line(-h, h, -a), arc(h, -FRAC_PI_2), line(h, -h, a), arc(-h, FRAC_PI_2)];
    let p = Profile { outer: Loop { edges, area: 2.0 * a * len + PI * a * a }, holes: vec![] };
    extrude(&p, &f, out, R - zb + 3.0, T).unwrap()
}

/// The straight part by the segment formula, the two half ends by the cross hole's half less the disc under the floor.
fn round_key_volume(a: f64, len: f64, zb: f64) -> f64 {
    let area = a * (R * R - a * a).sqrt() + R * R * (a / R).asin() - 2.0 * a * zb;
    area * len + closed(a, FRAC_PI_2) / 2.0 - PI * a * a * zb
}

#[test]
fn a_round_ended_keyway_is_the_closed_form() {
    for (what, turn, st) in [("off the seam", 0.0, 0.8), ("across the seam", 0.0, 0.0), ("beside the seam", 0.0, 0.1)] {
        let s = shaft(30.0, st);
        let (b, got) = removed(&s, &round_key(2.0, 16.0, 3.0, 9.5, turn));
        let want = round_key_volume(2.0, 16.0, 9.5);
        println!("round keyway {what}: removed {got} want {want}");
        assert!((got - want).abs() <= 1e-12 * volume(&s).unwrap(), "{what}: {got} vs {want}");
        assert_eq!(validate(&b, T).unwrap().faces, 3 + 5, "{what}: the shaft's three, the floor, two walls, two round ends");
        watertight(what, &b, 2);
        // A second one a third of a turn on, into the face already cut.
        let (c, more) = removed(&b, &round_key(2.0, 16.0, 3.0, 9.5, TAU / 3.0));
        assert!((more - want).abs() <= 1e-12 * volume(&s).unwrap(), "{what}, the second: {more} vs {want}");
        watertight(what, &c, 2);
    }
}

/// Condition 2, near the side: the mass holds to the stated margin, and past it the cut is refused.
#[test]
fn near_the_side_the_margin_is_stated() {
    let s = shaft(40.0, 0.3);
    for (r, wall) in [(3.0, 0.0121), (3.0, 0.1), (11.9, 0.0121)] {
        let d = R - r - wall;
        let (b, got) = removed(&s, &drill(r, d, 0.0, FRAC_PI_2, 40.0, 0.9));
        let want = off_centre(r, d, FRAC_PI_2);
        let e = (got - want).abs() / volume(&b).unwrap();
        println!("r {r}, {wall} mm of wall: mass off by {e:.1e}, pieces a turn {}", TAU / cross_of(r, d).piece());
        assert!(e < 1e-12, "r {r}, wall {wall}: {got} vs {want}");
    }
    assert_eq!(difference(&s, &drill(3.0, 9.0 - 0.011, 0.0, FRAC_PI_2, 40.0, 0.9), T), Err(Refusal::Unsupported(cylcyl::THIN_WALL)));
    let nc = |r: f64, d: f64| matches!(difference(&s, &drill(r, d, 0.0, FRAC_PI_2, 40.0, 0.9), T), Err(Refusal::NotClosedForm { .. }));
    assert!(nc(3.0, 9.0) && nc(3.0, 10.0) && nc(12.0, 0.5), "breaking out at the side");
    // Old -> new (EQUAL-ROUNDS, SR1816): a hole as wide as the shaft was refused `NotClosedForm`; it leaves two pieces that hang together at two points.
    let halves = difference(&s, &drill(12.0, 0.0, 0.0, FRAC_PI_2, 40.0, 0.9), T);
    assert!(matches!(halves, Err(Refusal::Contact { what: "solids meet at a vertex", .. })), "{halves:?}");
    // Wider than the shaft: the shaft is the smaller of the two, cut in two pieces along the same curve.
    let two = difference(&s, &drill(13.0, 0.5, 0.0, FRAC_PI_2, 40.0, 0.9), T).unwrap();
    assert_eq!(two.solids.len(), 2);
    let gone = |n: usize| -> f64 {
        // The shaft's disc, each chord 2 sqrt(13^2 - (x - 0.5)^2) long.
        (0..n).map(|i| TAU * i as f64 / n as f64).map(|t| (R * t.sin(), 2.0 * (R * t.cos()).powi(2))).map(|(x, w)| w * (169.0 - (x - 0.5) * (x - 0.5)).sqrt()).sum::<f64>() * TAU / n as f64
    };
    assert!((volume(&s).unwrap() - volume(&two).unwrap() - gone(4000)).abs() <= 1e-12 * volume(&s).unwrap());
    // Clear of the shaft altogether: nothing is cut.
    let out = difference(&s, &drill(3.0, 15.5, 0.0, FRAC_PI_2, 40.0, 0.9), T).unwrap();
    assert_eq!(volume(&out).unwrap(), volume(&s).unwrap());
}

fn cross_of(r: f64, d: f64) -> CylCyl {
    let a = Surface::Cylinder { f: Frame::WORLD, r: R };
    let b = Surface::Cylinder { f: Frame::new(Vec3::new(d, 0.0, 0.0), Vec3::Y, Vec3::X).unwrap(), r };
    match intersect(&a, &b, T) {
        Ok(Intersection::Curves(c)) => match &c[1] {
            Curve::CylCyl(c) => **c,
            _ => panic!(),
        },
        x => panic!("{x:?}"),
    }
}

/// Condition 3: containment is read on the exact curve. The nearest a small flat-bottomed pocket can stand to a cross hole's
/// mouth inside the shaft's face, its rim between the mouth and that mouth's 64-chord polyline, is judged by the curve.
#[test]
fn containment_is_the_exact_curve_s() {
    let c = cross_of(6.0, 0.0);
    let b = difference(&shaft(30.0, 0.3), &drill(6.0, 0.0, 0.0, FRAC_PI_2, 30.0, 0.9), T).unwrap();
    // Points just outside and just inside the mouth, where a chord between two of 64 samples passes on the wrong side.
    let mut wrong = 0;
    for i in 0..64 {
        let (t0, t1) = (TAU * i as f64 / 64.0, TAU * (i + 1) as f64 / 64.0);
        let m = (t0 + t1) * 0.5;
        let p = c.point(m);
        let chord = (c.point(t0) + c.point(t1)) * 0.5;
        for (scale, material) in [(1.0 + 1e-3, true), (1.0 - 1e-3, false)] {
            // On the shaft's surface, moved off the mouth along the hole's own radius, then 1e-3 under the skin.
            let axis = Vec3::new(0.0, p.y, 0.0);
            let q = axis + (p - axis) * scale;
            let rho = (q.x * q.x + q.y * q.y).sqrt();
            let q = Vec3::new(q.x / rho * (R - 1e-3), q.y / rho * (R - 1e-3), q.z);
            let by_chord = (q - axis).mag() > (chord - axis).mag();
            wrong += (by_chord != material) as u32;
            let got = brep_core::point_in_solid(&b, q, T).unwrap();
            assert_eq!(got == brep_core::Where::Inside, material, "at {i}: {got:?}");
        }
    }
    println!("a 64-chord polyline would have answered {wrong} of 128 wrongly");
    assert!(wrong > 20);
}

/// Condition 7: two cross holes meeting inside the shaft; a cross hole meeting a keyway.
#[test]
fn holes_that_meet() {
    let s = shaft(30.0, 0.3);
    let v0 = volume(&s).unwrap();
    // Unequal bores crossing on the axis at right angles: each its own volume, less the smaller's length inside the larger.
    let steinmetz = |big: f64, r: f64| {
        let (k, e) = ke(r / big);
        8.0 * big / 3.0 * ((big * big + r * r) * e - (big * big - r * r) * k)
    };
    let one = drill(4.0, 0.0, 0.0, FRAC_PI_2, 30.0, 0.9);
    let x = rod(&Frame::new(Vec3::new(-30.0, 0.0, 0.0), Vec3::X, Vec3::new(0.0, 0.6, 0.8)).unwrap(), 2.5, 60.0);
    let want = closed(4.0, FRAC_PI_2) + closed(2.5, FRAC_PI_2) - steinmetz(4.0, 2.5);
    for (a, b) in [(&one, &x), (&x, &one)] {
        let c = difference(&difference(&s, a, T).unwrap(), b, T).unwrap();
        let got = v0 - volume(&c).unwrap();
        println!("two bores crossing: removed {got} want {want}");
        assert!((got - want).abs() <= 1e-12 * v0, "{got} vs {want}");
        watertight("two bores crossing", &c, -4);
    }
    // Old -> new (EQUAL-ROUNDS, SR1816): two of one width meet in two ellipses that cross, and were refused `NotClosedForm`; what they share is
    // 16 r^3 / 3.
    let y = rod(&Frame::new(Vec3::new(-30.0, 0.0, 0.0), Vec3::X, Vec3::new(0.0, 0.6, 0.8)).unwrap(), 4.0, 60.0);
    let r = difference(&difference(&s, &one, T).unwrap(), &y, T);
    let (got, want) = (v0 - volume(&r.unwrap()).unwrap(), 2.0 * closed(4.0, FRAC_PI_2) - 16.0 * 64.0 / 3.0);
    assert!((got - want).abs() <= 1e-12 * v0, "equal bores crossing: {got} and {want}");
    // A keyway clear of the hole, along the same side: built. Running into its mouth: refused, both orders.
    let key = |z: f64| round_key(2.0, 16.0, z, 9.5, FRAC_PI_2);
    let small = drill(1.5, 0.0, 0.0, FRAC_PI_2, 30.0, 0.9);
    let holed = difference(&s, &small, T).unwrap();
    let c = difference(&holed, &key(13.0), T).unwrap();
    let got = v0 - volume(&c).unwrap();
    let want = closed(1.5, FRAC_PI_2) + round_key_volume(2.0, 16.0, 9.5);
    assert!((got - want).abs() <= 1e-12 * v0, "beside each other: {got} vs {want}");
    watertight("hole and keyway", &c, 0);
    for z in [9.0, 0.0] {
        for r in [difference(&holed, &key(z), T), difference(&difference(&s, &key(z), T).unwrap(), &small, T)] {
            match r {
                Ok(b) => {
                    let got = v0 - volume(&b).unwrap();
                    // z 0: the hole starts at the keyway's floor.
                    let q = closed(1.5, FRAC_PI_2) / 2.0;
                    let want = round_key_volume(2.0, 16.0, 9.5) + q + PI * 2.25 * 9.5;
                    println!("keyway over the hole at {z}: removed {got} want {want}");
                    assert!(z == 0.0 && (got - want).abs() <= 1e-12 * v0, "{got} vs {want}");
                    watertight("hole in a keyway", &b, 0);
                }
                Err(e) => println!("keyway over the hole at {z}: {e:?}"),
            }
        }
    }
}

/// Condition 4: a later body near a cross edge. Clear by the bound: built, to its volume. Touching or within the tolerance:
/// refused in the sentence, never a wrong solid.
#[test]
fn a_later_body_near_the_mouth() {
    let s = difference(&shaft(30.0, 0.3), &drill(3.0, 0.0, 0.0, FRAC_PI_2, 30.0, 0.9), T).unwrap();
    let v0 = volume(&s).unwrap();
    // A slab taking the top end off at z = c: the mouth's highest point is z = 3.
    let slab = |c: f64| {
        let f = Frame::new(Vec3::new(0.0, 0.0, c), Vec3::Z, Vec3::X).unwrap();
        extrude(&poly(&[(-20.0, -20.0), (20.0, -20.0), (20.0, 20.0), (-20.0, 20.0)]), &f, Vec3::Z, 60.0, T).unwrap()
    };
    for gap in [2.0, 0.1, 1e-3, 1e-5] {
        let b = difference(&s, &slab(3.0 + gap), T).unwrap_or_else(|e| panic!("gap {gap}: {e:?}"));
        let want = PI * R * R * (27.0 - gap);
        assert!((v0 - volume(&b).unwrap() - want).abs() <= 1e-12 * v0, "gap {gap}");
    }
    // Old -> new (COLLAR-OVER-CUT, SR1726): the slab through the mouth was refused `CROSS_NEAR`. A flat square to the shaft meets the mouth
    // of a hole square to it in closed form, so touching is a named contact and through it the shaft is sawn.
    for gap in [5e-7, 0.0] {
        let r = difference(&s, &slab(3.0 + gap), T);
        assert!(matches!(r, Err(Refusal::Contact { what: "edge tangent to face", .. })), "gap {gap}: {:?}", r.map(|b| volume(&b)));
    }
    // The hole's slice at height z: a strip 2 w wide across the disc R.
    let slice = |z: f64| {
        let w = (9.0 - z * z).max(0.0).sqrt();
        2.0 * (w * (R * R - w * w).sqrt() + R * R * (w / R).asin())
    };
    let hole = |c: f64| {
        // z = -3 cos t takes the roots out of both ends; 4,000 halves of Simpson.
        let (n, top) = (4000, (-c / 3.0f64).acos());
        (0..=n).map(|i| {
            let t = top * i as f64 / n as f64;
            slice(-3.0 * t.cos()) * 3.0 * t.sin() * if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }
        }).sum::<f64>() * top / (3.0 * n as f64)
    };
    let through = (PI * R * R * 60.0 - v0) / hole(3.0);
    assert!((through - 0.5).abs() < 1e-11 || (through - 1.0).abs() < 1e-11, "the drill goes in to the axis, or through: {through}");
    for gap in [-1e-3, -1.0, -3.0, -5.0] {
        let c = 3.0 + gap;
        let (kept, off) = (difference(&s, &slab(c), T).unwrap(), brep_core::intersection(&s, &slab(c), T).unwrap());
        let want = PI * R * R * (30.0 + c) - through * hole(c);
        assert!((volume(&kept).unwrap() - want).abs() <= 1e-11 * v0, "gap {gap}: {} {want}", volume(&kept).unwrap());
        assert!((volume(&kept).unwrap() + volume(&off).unwrap() - v0).abs() <= 1e-12 * v0, "gap {gap}: what is kept and what is sawn off");
        for b in [&kept, &off] {
            validate(b, T).unwrap();
            assert_eq!(tessellate(b, 0.1, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "gap {gap}");
        }
    }
}

/// A tilted hole whose cutter ends in planes far off the shaft; a cross rod added, and what two bodies share.
#[test]
fn unions_intersections_and_a_blind_hole() {
    let s = shaft(30.0, 0.3);
    let v0 = volume(&s).unwrap();
    for (deg, r, d) in [(90.0f64, 4.0, 0.0), (60.0, 3.0, 5.0)] {
        let al = deg.to_radians();
        let c = drill(r, d, 0.0, al, 30.0, 0.9);
        let (cut, vc) = (off_centre(r, d, al), volume(&c).unwrap());
        let u = union(&s, &c, T).unwrap();
        assert!((volume(&u).unwrap() - (v0 + vc - cut)).abs() <= 1e-12 * (v0 + vc), "union at {deg}");
        watertight("a cross rod", &u, 2);
        let i = brep_core::intersection(&s, &c, T).unwrap();
        assert!((volume(&i).unwrap() - cut).abs() <= 1e-12 * v0, "intersection at {deg}");
        watertight("the shared plug", &i, 2);
        let back = difference(&c, &s, T).unwrap();
        assert!((volume(&back).unwrap() - (vc - cut)).abs() <= 1e-12 * v0);
        assert_eq!(back.solids.len(), 2, "the rod in two pieces");
    }
    // Blind: from the crown down to the axis is half a hole, less nothing (the floor at y = 0 is flat, on the axis).
    let f = Frame::new(Vec3::new(0.0, 0.0, 5.0), Vec3::Y, Vec3::Z).unwrap();
    let b = difference(&s, &rod(&f, 4.0, 30.0), T).unwrap();
    assert!((v0 - volume(&b).unwrap() - closed(4.0, FRAC_PI_2) / 2.0).abs() <= 1e-12 * v0);
    watertight("a blind cross hole", &b, 2);
}

/// Moved and mirrored: the same volume, the same parameters, the edges still on their faces.
#[test]
fn a_cross_drilled_shaft_moves_and_mirrors() {
    let b = difference(&shaft(30.0, 0.3), &drill(3.0, 2.0, 4.0, 1.1, 40.0, 0.9), T).unwrap();
    let v = volume(&b).unwrap();
    let m = b.mirrored(&Plane::from_point_normal(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.3, -0.5, 0.8)).unwrap()).unwrap();
    validate(&m, T).unwrap();
    assert!(rel(volume(&m).unwrap(), v) < 1e-13);
    watertight("mirrored", &m, 0);
    let q = brep_core::Quat::from_axis_angle(Vec3::new(1.0, 1.0, 0.2), 0.7).unwrap();
    let t = b.transformed(&Transform::new(q, 1.0, Vec3::new(5.0, -7.0, 11.0)).unwrap()).unwrap();
    validate(&t, T).unwrap();
    assert!(rel(volume(&t).unwrap(), v) < 1e-13);
    for (x, y) in b.edges.iter().zip(&t.edges) {
        assert_eq!((x.t0, x.t1), (y.t0, y.t1));
    }
}

/// Edges of `b` both of whose ends (`both`) or one of them lie in the plane q . n = c.
fn edges_on(b: &Brep, n: Vec3, c: f64, both: bool) -> Vec<brep_core::Id> {
    let on = |p: Vec3| (p.dot(n) - c).abs() < 1e-9;
    let hit = |e: &brep_core::Edge| {
        let (p, q) = (on(e.curve.point(e.t0)), on(e.curve.point(e.t1)));
        if both { p && q } else { p || q }
    };
    b.edges.iter().filter(|e| hit(e)).map(|e| e.id).collect()
}

fn square_key(turn: f64) -> Brep {
    let out = Vec3::new(turn.cos(), turn.sin(), 0.0);
    let f = Frame::new(out * 9.5, out, Vec3::Z).unwrap();
    extrude(&poly(&[(-8.0, -2.0), (8.0, -2.0), (8.0, 2.0), (-8.0, 2.0)]), &f, out, 5.5, T).unwrap()
}

/// The area a corner of radius q cut square leaves outside its quarter disc.
const SPANDREL: f64 = 1.0 - PI / 4.0;

/// KEYWAY-END-CORNERS (LEDGER SR1601): a keyway whose cutter was rounded first. The rounding lies wholly under the shaft's
/// surface but for the square cutter's upright edges, so:
/// - round ends, root r q: the cutter loses, along its floor loop, the spandrel q^2 (1 - pi / 4) swept: straight 2 L of it, and
///   round the two ends once at its centroid's distance from the end's axis, a - q x, x = (5/6 - pi/4) / (1 - pi/4)
///   (Pappus): so the keyway is smaller by exactly that;
/// - square, all eight edges: the four uprights take 4 spandrels times the height to the surface, integrated here over the
///   spandrel by Simpson's rule; the floor edges and corners as the box corner's (SR512) formula.
#[test]
fn a_keyway_with_a_root_radius() {
    let s = shaft(30.0, 0.8);
    let v0 = volume(&s).unwrap();
    let xg = (5.0 / 6.0 - PI / 4.0) / SPANDREL;
    for q in [0.3, 1.0] {
        let k = round_key(2.0, 16.0, 0.0, 9.5, 0.0);
        let floor = edges_on(&k, Vec3::X, 9.5, true);
        assert_eq!(floor.len(), 4);
        let (b, got) = removed(&s, &brep_core::fillet(&k, &floor, q, T).unwrap());
        let less = SPANDREL * q * q * (2.0 * 16.0 + TAU * (2.0 - q * xg));
        let want = round_key_volume(2.0, 16.0, 9.5) - less;
        println!("round keyway, root {q}: removed {got} want {want}");
        assert!((got - want).abs() <= 1e-12 * v0, "{got} vs {want}");
        watertight("round keyway, root radius", &b, 2);
    }
    for q in [0.3, 1.0] {
        let k = square_key(0.0);
        let eight = edges_on(&k, Vec3::X, 9.5, false);
        assert_eq!(eight.len(), 8);
        let (b, got) = removed(&s, &brep_core::fillet(&k, &eight, q, T).unwrap());
        let area = |x: f64| x * (R * R - x * x).sqrt() + R * R * (x / R).asin() - 2.0 * x * 9.5;
        // The square prism, less the uprights' spandrels up to the surface (y from 2 - q, the shaft falls with y), measured
        // from the floor's roundness up, less the floor edges and the four corners below q.
        let upright = {
            // Over the spandrel at the corner (2, 8): integral of (sqrt(R^2 - y^2) - 9.5 - q), in y; its
            // width at y is q - sqrt(q^2 - (y - 2 + q)^2). Substituting y = 2 - q + q sin th keeps it smooth.
            let n = 2000;
            let g = |i: usize| {
                let th = FRAC_PI_2 * i as f64 / n as f64;
                let y = 2.0 - q + q * th.sin();
                (q - q * th.cos()) * q * th.cos() * ((R * R - y * y).sqrt() - 9.5 - q)
            };
            // Simpson: its error falls as n^-4, under 1e-13 here.
            (0..=n).map(|i| g(i) * if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }).sum::<f64>() * FRAC_PI_2 / (3 * n) as f64
        };
        let below = SPANDREL * q * q * 2.0 * ((16.0 - 2.0 * q) + (4.0 - 2.0 * q)) + 4.0 * q * q * q * (1.0 - PI / 6.0);
        let want = area(2.0) * 16.0 - 4.0 * upright - below;
        println!("square keyway, every edge {q}: removed {got} want {want}");
        assert!((got - want).abs() <= 1e-12 * v0, "{got} vs {want}");
        watertight("square keyway, every edge round", &b, 2);
    }
}

/// Condition 1: a rounded patch that touches the shaft's surface, crosses it, or comes within the tolerance of it is still
/// refused as it was; one clear of it is built. The ball end r 1 of a cutter, its lowest point `deep` under the r 12 surface.
#[test]
fn a_patch_that_touches_stays_refused() {
    let s = shaft(30.0, 0.8);
    let q = 1.0;
    // The upright cutter 4 x 4 with its floor corners round, its floor at rho zb: the sphere patches reach from zb to zb + q
    // at up to 2 from the plane of symmetry. The corner's shoulder (rho zb + q, y 2) meets the surface at zb = sqrt(140) - q.
    let key = |zb: f64| {
        let f = Frame::new(Vec3::X * zb, Vec3::X, Vec3::Z).unwrap();
        let k = extrude(&poly(&[(-2.0, -2.0), (2.0, -2.0), (2.0, 2.0), (-2.0, 2.0)]), &f, Vec3::X, 5.0, T).unwrap();
        brep_core::fillet(&k, &edges_on(&k, Vec3::X, zb, false), q, T).unwrap()
    };
    // The patch's nearest point to the surface: over the sphere octant centred (zb + 1, 1) of radius 1, the largest rho is
    // |centre| + 1 along the centre's direction when that lies in the octant's plane span, else its rim.
    let rim = |zb: f64| ((zb + q).powi(2) + 4.0).sqrt();
    for (zb, clear) in [(9.5, true), (10.0, true), (10.8, true), (10.8321, true), (10.8322, false), (10.8325, false), (11.0, false), (11.5, false)] {
        let r = difference(&s, &key(zb), T);
        println!("floor at {zb}: the patch's rim at rho {:.7}: {:?}", rim(zb), r.as_ref().map(|b| volume(b).unwrap()).map_err(|e| *e));
        match r {
            Ok(b) => {
                assert!(clear, "floor {zb}");
                validate(&b, T).unwrap();
            }
            Err(e) => assert!(!clear && matches!(e, Refusal::NotClosedForm { .. }), "floor {zb}: {e:?}"),
        }
    }
    // The rim within the tolerance, not across: 5e-7 under the surface.
    let near = ((R - 5e-7).powi(2) - 4.0).sqrt() - q;
    assert!(rim(near) < R);
    assert!(matches!(difference(&s, &key(near), T), Err(Refusal::NotClosedForm { .. })), "within the tolerance");
    // There the proof runs out of pieces first. At a tolerance of 1e-4 mm it does not, and only the tolerance decides:
    // 5e-5 under the surface is refused, 5e-4 under it is built.
    let wide = Tol { lin: 1e-4, ..T };
    for (under, clear) in [(5e-5, false), (5e-4, true)] {
        let r = difference(&s, &key(((R - under).powi(2) - 4.0).sqrt() - q), wide);
        assert!(if clear { r.is_ok() } else { matches!(r, Err(Refusal::NotClosedForm { .. })) }, "{under} under: {:?}", r.map(|_| ()));
    }
    let off = ((R - 1e-3).powi(2) - 4.0).sqrt() - q;
    assert!(difference(&s, &key(off), T).is_ok(), "a micron clear is clear");
}

/// Condition 4: a pocket's bottom corners. The pocket a x b x h gains, at radius q on all eight edges: the uprights' and the
/// floor's spandrels between corners, and q^3 (1 - pi / 6) a corner.
#[test]
fn a_pocket_s_corners_round() {
    let block = extrude(&poly(&[(-20.0, -20.0), (20.0, -20.0), (20.0, 20.0), (-20.0, 20.0)]), &Frame::WORLD, Vec3::Z, 20.0, T).unwrap();
    let g = Frame::new(Vec3::Z * 12.0, Vec3::Z, Vec3::X).unwrap();
    let pocket = difference(&block, &extrude(&poly(&[(-8.0, -6.0), (8.0, -6.0), (8.0, 6.0), (-8.0, 6.0)]), &g, Vec3::Z, 9.0, T).unwrap(), T).unwrap();
    let eight = edges_on(&pocket, Vec3::Z, 12.0, false);
    assert_eq!(eight.len(), 8);
    let v0 = volume(&pocket).unwrap();
    for q in [1.0, 3.5] {
        let b = brep_core::fillet(&pocket, &eight, q, T).unwrap();
        let len = 4.0 * (8.0 - q) + 2.0 * (16.0 - 2.0 * q) + 2.0 * (12.0 - 2.0 * q);
        let want = SPANDREL * q * q * len + 4.0 * q * q * q * (1.0 - PI / 6.0);
        let got = volume(&b).unwrap() - v0;
        println!("a pocket's corners r {q}: gains {got} want {want}");
        assert!((got - want).abs() <= 1e-12 * v0, "{got} vs {want}");
        watertight("a rounded pocket", &b, 2);
        let c = brep_core::chamfer(&pocket, &eight, q, q, T).unwrap();
        // Each corner: the cube q^3 less the tetrahedron the plane through the three trim points leaves in the void side, q^3 / 6.
        let want = q * q / 2.0 * (4.0 * (8.0 - q) + 2.0 * (16.0 - 2.0 * q) + 2.0 * (12.0 - 2.0 * q)) + 4.0 * q * q * q * 5.0 / 6.0;
        let got = volume(&c).unwrap() - v0;
        println!("a pocket's corners chamfered {q}: gains {got} want {want}");
        assert!((got - want).abs() <= 1e-12 * v0, "{got} vs {want}");
        watertight("a chamfered pocket", &c, 2);
    }
    // A mixed corner (a step's: one concave edge, two convex) keeps its refusal.
    let step = extrude(&poly(&[(0.0, 0.0), (20.0, 0.0), (20.0, 5.0), (10.0, 5.0), (10.0, 12.0), (0.0, 12.0)]), &Frame::WORLD, Vec3::Z, 10.0, T).unwrap();
    let at: Vec<_> = step.edges.iter().filter(|e| [e.t0, e.t1].iter().any(|&t| e.curve.point(t).dist(Vec3::new(10.0, 5.0, 10.0)) < 1e-9)).map(|e| e.id).collect();
    assert_eq!(at.len(), 3);
    assert!(matches!(brep_core::fillet(&step, &at, 1.0, T), Err(Refusal::CornerNotBlended { reason: "concave", .. })));
}

/// Every edge of every body holds a `Curve`: the new kind is boxed so an ordinary edge is no larger than it was (unboxed, 96
/// bytes an edge more, and a study's pinned byte count moved: doc_core tests/study_bench.rs).
#[test]
fn an_edge_is_no_larger_for_it() {
    assert!(std::mem::size_of::<Curve>() <= 120, "{}", std::mem::size_of::<Curve>());
}
