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
        assert!(e < last && e < chord * 0.2, "{what} at {chord}: volume off by {e}");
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
    assert!(nc(3.0, 9.0) && nc(3.0, 10.0) && nc(12.0, 0.0), "breaking out at the side, and a hole as wide as the shaft");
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
        Ok(Intersection::Curves(c)) => match c[1] {
            Curve::CylCyl(c) => c,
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
    // Two of one width meet in two ellipses that cross: refused by name, nothing built.
    let y = rod(&Frame::new(Vec3::new(-30.0, 0.0, 0.0), Vec3::X, Vec3::new(0.0, 0.6, 0.8)).unwrap(), 4.0, 60.0);
    let r = difference(&difference(&s, &one, T).unwrap(), &y, T);
    println!("equal bores crossing: {r:?}", r = r.as_ref().map(|_| ()));
    assert!(matches!(r, Err(Refusal::NotClosedForm { .. })));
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
    for gap in [5e-7, 0.0, -1e-3, -1.0, -3.0] {
        let r = difference(&s, &slab(3.0 + gap), T);
        assert!(matches!(r, Err(Refusal::Unsupported(brep_core::boolean::CROSS_NEAR))), "gap {gap}: {:?}", r.map(|b| volume(&b)));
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
