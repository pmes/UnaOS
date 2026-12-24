// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-TORUS (LEDGER SR1721): cuts across a rounded edge: a keyway into a shoulder's round, a bolt hole through a boss's foot round, a flat
//! milled across a rounded rim, grooves in a grip. Volume and area against integrals over slices, watertight at three chords.

mod common;

use brep_core::boolean::{difference, intersection, union};
use brep_core::curve::Frame;
use brep_core::{Brep, Curve, Id, Refusal, Surface, Tol, Vec3, Where, area, chamfer, fillet, point_in_solid, shell, tessellate, validate, volume};
use brep_core::primitives::{box_, cylinder, torus};
use common::{manifold_chi, mesh_volume, rule};
use core::f64::consts::{FRAC_PI_2, PI};
use brep_core::{Arc2, EntityId, Profile, Quat, Transform, Vec2, revolve, sketch_core};

const T: Tol = Tol::DEFAULT;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
fn moved(b: &Brep, d: Vec3) -> Brep {
    b.transformed(&Transform::from_translation(d)).unwrap()
}
/// Turned about the z axis: its seam stands elsewhere.
fn spun(b: &Brep, a: f64) -> Brep {
    b.transformed(&Transform::from_rotation(Quat::from_axis_angle(Vec3::Z, a).unwrap()).unwrap()).unwrap()
}
/// Tipped about the x axis.
fn tipped(b: &Brep, a: f64) -> Brep {
    b.transformed(&Transform::from_rotation(Quat::from_axis_angle(Vec3::X, a).unwrap()).unwrap()).unwrap()
}

/// The circle edge of radius r at height z.
fn rim(b: &Brep, r: f64, z: f64) -> Id {
    let hit: Vec<Id> = b
        .edges
        .iter()
        .filter(|e| matches!(&e.curve, Curve::Circle { f, r: q } if (q - r).abs() < 1e-9 && (f.o.z - z).abs() < 1e-9 && f.z.z.abs() > 0.9))
        .map(|e| e.id)
        .collect();
    assert_eq!(hit.len(), 1, "one rim r {r} at z {z}");
    hit[0]
}

/// A rod r 10, 30 long, its far end rounded by `m`.
fn rod(m: f64) -> Brep {
    let b = cylinder(10.0, 30.0, T).unwrap();
    fillet(&b, &[rim(&b, 10.0, 30.0)], m, T).unwrap()
}

/// A plate 60 square, 10 thick, with a boss r 10 to z 30, its foot rounded by `m`.
fn boss(m: f64) -> Brep {
    let b = union(&moved(&box_(60.0, 60.0, 10.0, T).unwrap(), v(-30.0, -30.0, 0.0)), &moved(&cylinder(10.0, 25.0, T).unwrap(), v(0.0, 0.0, 5.0)), T).unwrap();
    fillet(&b, &[rim(&b, 10.0, 10.0)], m, T).unwrap()
}

/// The integral of f over [a, b] whose ends may go as roots: x = a + (b - a) sin^2, 60 stretches of 16 points.
fn roots(a: f64, b: f64, mut f: impl FnMut(f64) -> f64) -> f64 {
    if b <= a {
        return 0.0;
    }
    let parts: Vec<(f64, f64)> = (0..60).map(|i| (i as f64 / 60.0 * FRAC_PI_2, (i + 1) as f64 / 60.0 * FRAC_PI_2)).collect();
    rule(&parts, |s| f(a + (b - a) * s.sin().powi(2)) * (b - a) * 2.0 * s.sin() * s.cos())
}
/// Over [a, b], broken at every one of `at` that lies inside.
fn broken(a: f64, b: f64, at: &[f64], mut f: impl FnMut(f64) -> f64) -> f64 {
    let mut xs: Vec<f64> = at.iter().copied().filter(|x| *x > a && *x < b).chain([a, b]).collect();
    xs.sort_by(f64::total_cmp);
    xs.windows(2).map(|w| roots(w[0], w[1], &mut f)).sum()
}

/// The part of a disc r beyond a chord at distance d.
fn cap(r: f64, d: f64) -> f64 {
    if d >= r { 0.0 } else if d <= -r { PI * r * r } else { r * r * (d / r).acos() - d * (r * r - d * d).sqrt() }
}
/// Two discs' shared part, r and s, their centres l apart.
fn lens(r: f64, s: f64, l: f64) -> f64 {
    if l >= r + s {
        return 0.0;
    }
    if l <= (r - s).abs() {
        return PI * r.min(s).powi(2);
    }
    let (x, y) = ((l * l + r * r - s * s) / (2.0 * l), (l * l + s * s - r * r) / (2.0 * l));
    cap(r, x) + cap(s, y)
}

/// Sound: valid, watertight at three chords, the mesh's volume closing on the exact one, points of the exact edges on both faces.
fn sound(b: &Brep, what: &str) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let exact = volume(b).unwrap();
    for (e, i) in b.edges.iter().zip(0u32..) {
        for ce in b.coedges.iter().filter(|c| c.edge == i) {
            let s = &b.faces[b.loops[ce.loop_ as usize].face as usize].surface;
            for k in 0..=40 {
                let p = e.curve.point(e.t0 + (e.t1 - e.t0) * k as f64 / 40.0);
                assert!(s.distance(p) <= 1e-12 * 40.0, "{what}: {:e} off {:?}", s.distance(p), s.kind());
            }
        }
    }
    for chord in [0.3, 0.1, 0.03] {
        let t = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}"));
        manifold_chi(&t.mesh).unwrap_or_else(|e| panic!("{what} at {chord}: {e}"));
        assert!(common::max_deviation(b, &t) <= chord, "{what} at {chord}");
        let (got, side) = (mesh_volume(&t.mesh), area(b).unwrap());
        assert!((got - exact).abs() <= side * chord, "{what} at {chord}: {got} {exact}");
    }
}
fn same(got: f64, want: f64, what: &str) {
    println!("{what}: {got} against {want}, {:.1e}", ((got - want) / want).abs());
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} {want}");
}
fn rings(b: &Brep) -> usize {
    b.edges.iter().filter(|e| matches!(e.curve, Curve::Torus(_))).count()
}

/// The height the rounded end of the rod has lost at radius rho, and its radius at height z.
fn wide(m: f64, z: f64) -> f64 {
    if z <= 30.0 - m { 10.0 } else { 10.0 - m + (m * m - (z - 30.0 + m).powi(2)).max(0.0).sqrt() }
}

/// A flat milled along the rod through its rounded end: at every depth, also where the endless curve crosses itself (6 mm from the
/// axis with a 2 mm round: condition 3), on and off the seam.
#[test]
fn a_flat_across_a_rounded_rim() {
    for m in [2.0, 6.0] {
        for (d, a) in [(9.0, 0.3), (7.5, PI), (6.0, 0.0), (3.0, 2.0), (0.5, 0.0)] {
            let what = format!("round {m}, flat {d} from the axis, seam {a}");
            let cutter = moved(&box_(20.0, 40.0, 50.0, T).unwrap(), v(d, -20.0, -10.0));
            let b = difference(&spun(&rod(m), a), &cutter, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            // Past where the round is narrower than the flat stands off nothing is cut.
            let top = if d > 10.0 - m { 30.0 - m + (m * m - (d - 10.0 + m).powi(2)).sqrt() } else { 30.0 };
            let want = volume(&rod(m)).unwrap() - roots(0.0, 30.0 - m, |_| cap(10.0, d)) - roots(30.0 - m, top, |z| cap(wide(m, z), d));
            same(volume(&b).unwrap(), want, &what);
            // The area: the rod's less the walls' part beyond the flat, plus the flat's own.
            let gone = |z: f64| 2.0 * (d / wide(m, z)).min(1.0).acos();
            // On the round dA = rho m dv; v = asin((z - 28) / m).
            let vt = ((top - 30.0 + m) / m).min(1.0).asin();
            let off = roots(0.0, 30.0 - m, |z| gone(z) * 10.0) + roots(0.0, vt, |v| gone(30.0 - m + m * v.sin()) * (10.0 - m + m * v.cos()) * m);
            let ends = cap(10.0, d) + cap(10.0 - m, d);
            let flat = roots(0.0, 30.0 - m, |_| 2.0 * (100.0 - d * d).sqrt()) + roots(30.0 - m, top, |z| 2.0 * (wide(m, z).powi(2) - d * d).max(0.0).sqrt());
            same(area(&b).unwrap(), area(&rod(m)).unwrap() - off - ends + flat, &format!("{what}, area"));
            assert!(rings(&b) >= 1);
            sound(&b, &what);
        }
    }
}

/// A flat that slopes across the rounded end, one side only and right across; against slices square to the rod.
#[test]
fn a_sloped_flat() {
    for (deg, z0, a) in [(20.0f64, 31.5, 0.4), (45.0, 38.0, 0.0), (70.0, 45.0, 1.0), (10.0, 29.0, 0.7)] {
        let what = format!("{deg} degrees through ({z0})");
        let t = deg.to_radians();
        // The metal above y sin t + z cos t = z0 cos t goes.
        let b = difference(&spun(&rod(3.0), a), &tipped(&moved(&box_(200.0, 200.0, 100.0, T).unwrap(), v(-100.0, -100.0, z0 * t.cos())), -t), T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        let gone = |z: f64| cap(wide(3.0, z), (z0 - z) * t.cos() / t.sin());
        // Where a slice begins and ceases to meet the flat, found to rounding.
        let (mut brk, n) = (vec![27.0], 4000);
        for s in [1.0, -1.0] {
            let f = |z: f64| (z0 - z) * t.cos() / t.sin() - s * wide(3.0, z);
            for i in 0..n {
                let (mut x, mut y) = (30.0 * i as f64 / n as f64, 30.0 * (i + 1) as f64 / n as f64);
                if (f(x) > 0.0) != (f(y) > 0.0) {
                    for _ in 0..60 {
                        let k = 0.5 * (x + y);
                        if (f(k) > 0.0) == (f(x) > 0.0) { x = k } else { y = k }
                    }
                    brk.push(x);
                }
            }
        }
        same(volume(&b).unwrap(), volume(&rod(3.0)).unwrap() - broken(0.0, 30.0, &brk, gone), &what);
        assert!(rings(&b) >= 1);
        sound(&b, &what);
    }
}

/// Condition 3: the 4 mm keyway in a 20 mm shaft with a 2 mm round, run out at the end; and one that ends inside the round of a shoulder.
#[test]
fn keyways() {
    // 5 wide, its floor 6 from the axis.
    let key = |z0: f64, z1: f64| moved(&box_(10.0, 5.0, z1 - z0, T).unwrap(), v(6.0, -2.5, z0));
    let slot = |r: f64| {
        // The part of a disc r with x > 6 and |y| < 2.5.
        roots(-2.5, 2.5, |y| ((r * r - y * y).max(0.0).sqrt() - 6.0).max(0.0))
    };
    let b = difference(&rod(2.0), &key(15.0, 40.0), T).unwrap();
    same(volume(&b).unwrap(), volume(&rod(2.0)).unwrap() - 13.0 * slot(10.0) - roots(28.0, 30.0, |z| slot(wide(2.0, z))), "a keyway run out through the rounded end");
    assert_eq!(rings(&b), 2, "its walls"); // the floor leaves the round's own edge outside the walls
    sound(&b, "run out");
    // Into a shoulder's round: the wall it runs up to is the round itself, the key's end 1 above the plate.
    for m in [3.0, 5.0] {
        let b = boss(m);
        let zc = 10.0 + m;
        let r = |z: f64| if z >= zc { 10.0 } else { 10.0 + m - (m * m - (zc - z).powi(2)).max(0.0).sqrt() };
        let end = 11.0;
        let got = difference(&b, &moved(&box_(30.0, 5.0, 30.0, T).unwrap(), v(6.0, -2.5, end)), T).unwrap();
        same(volume(&got).unwrap(), volume(&b).unwrap() - roots(zc, 30.0, |z| slot(r(z))) - roots(end, zc, |z| slot(r(z))), &format!("a keyway into a {m} mm shoulder round"));
        assert!(got.edges.iter().any(|e| matches!(&e.curve, Curve::Circle { f, .. } if (f.o.z - end).abs() < 1e-12)), "its end wall leaves a circle");
        sound(&got, "into the shoulder");
    }
}

/// A bolt hole down through a boss's foot round: beside the boss, into it, and wholly inside the round.
#[test]
fn holes_through_a_foot_round() {
    let m = 5.0;
    let b = boss(m);
    let r = |z: f64| if z >= 15.0 { 10.0 } else { 15.0 - (25.0 - (15.0 - z).powi(2)).max(0.0).sqrt() };
    for (x, q, a) in [(14.0, 2.0, 0.0), (12.5, 2.0, 1.0), (11.0, 2.0, 0.0), (12.5, 1.0, 2.5), (18.0, 6.0, 0.3), (16.0, 2.5, 0.0)] {
        let what = format!("a hole r {q} at {x}, seam {a}");
        let hole = moved(&cylinder(q, 40.0, T).unwrap(), v(x, 0.0, -5.0));
        let got = difference(&spun(&b, a), &hole, T);
        let got = got.unwrap_or_else(|e| panic!("{what}: {e:?}"));
        // Slices: where the round's radius passes the hole's near and far side.
        let brk: Vec<f64> = [x - q, x + q].iter().filter(|s| **s > 10.0 && **s < 15.0).map(|s| 15.0 - (25.0 - (15.0 - s).powi(2)).sqrt()).collect();
        let want = volume(&b).unwrap() - 10.0 * PI * q * q - broken(10.0, 15.0, &brk, |z| lens(r(z), q, x)) - 15.0 * lens(10.0, q, x);
        same(volume(&got).unwrap(), want, &what);
        assert!(rings(&got) >= 1);
        sound(&got, &what);
    }
}

/// Finger grooves down a grip whose rim is rounded, one after another, and the rim of a ball nose (rounded past half its width).
#[test]
fn grooves_across_a_rounded_rim() {
    for m in [3.0, 7.0] {
        let mut b = rod(m);
        for i in 0..5 {
            let at = v(12.0, 0.0, -5.0);
            b = difference(&b, &spun(&moved(&cylinder(4.0, 50.0, T).unwrap(), at), PI * 2.0 * i as f64 / 5.0), T).unwrap_or_else(|e| panic!("round {m}, groove {i}: {e:?}"));
        }
        let z0 = 30.0 - m;
        let brk = if 8.0 > 10.0 - m { vec![z0 + (m * m - (8.0f64 - 10.0 + m).powi(2)).sqrt()] } else { vec![] };
        let want = volume(&rod(m)).unwrap() - 5.0 * (z0 * lens(10.0, 4.0, 12.0) + broken(z0, 30.0, &brk, |z| lens(wide(m, z), 4.0, 12.0)));
        same(volume(&b).unwrap(), want, &format!("five grooves, round {m}"));
        assert_eq!(rings(&b), 6, "one of them on the seam");
        sound(&b, "grooves");
    }
}

/// What is left and what is taken are the whole; and a rod joined on past the round gives the round a cut from the other side.
#[test]
fn all_three_operations() {
    let (b, c) = (rod(3.0), moved(&cylinder(5.0, 12.0, T).unwrap(), v(9.0, 0.0, 22.0)));
    let (d, i, u) = (difference(&b, &c, T).unwrap(), intersection(&b, &c, T).unwrap(), union(&b, &c, T).unwrap());
    let vol = |b: &Brep| volume(b).unwrap();
    same(vol(&d) + vol(&i), vol(&b), "left and taken");
    same(vol(&u) + vol(&i), vol(&b) + vol(&c), "joined");
    for (b, w) in [(&d, "left"), (&i, "taken"), (&u, "joined")] {
        sound(b, w);
    }
    // A point's place is read off the cut face.
    let on = |z: f64| point_in_solid(&u, v(9.5, 0.0, z), T).unwrap();
    assert_eq!((on(29.0), on(33.0), on(34.5)), (Where::Inside, Where::Inside, Where::Outside));
    assert_eq!(point_in_solid(&d, v(9.5, 0.0, 29.0), T).unwrap(), Where::Outside);
    assert_eq!(point_in_solid(&d, v(-9.0, 0.0, 29.0), T).unwrap(), Where::Inside);
}

/// Cut again: a second flat across the first one's edge on the round, a hole beside a groove, the cut part mirrored.
#[test]
fn a_cut_face_is_cut_again() {
    let b = difference(&rod(3.0), &moved(&box_(20.0, 40.0, 50.0, T).unwrap(), v(8.0, -20.0, -10.0)), T).unwrap();
    let two = difference(&b, &moved(&box_(40.0, 20.0, 50.0, T).unwrap(), v(-20.0, 5.0, -10.0)), T).unwrap();
    // The corner both take, x > 8 and y > 5.
    let both = |r: f64| roots(5.0, (r * r - 64.0).max(25.0).sqrt(), |y| (r * r - y * y).sqrt() - 8.0);
    // The round is 9.434 from the axis at the corner's own height.
    let zc = 27.0 + (9.0 - (89f64.sqrt() - 7.0).powi(2)).sqrt();
    let cut = |d: f64| {
        let top = if d > 7.0 { 27.0 + (9.0 - (d - 7.0).powi(2)).sqrt() } else { 30.0 };
        27.0 * cap(10.0, d) + roots(27.0, top, |z| cap(wide(3.0, z), d))
    };
    same(volume(&two).unwrap(), volume(&rod(3.0)).unwrap() - cut(8.0) - cut(5.0) + 27.0 * both(10.0) + roots(27.0, zc, |z| both(wide(3.0, z))), "two flats that meet on the round");
    sound(&two, "two flats");
    let pl = geom_core::Plane::from_point_normal(v(1.0, 2.0, 3.0), v(0.3, -0.5, 0.8).normalize().unwrap()).unwrap();
    let m = two.mirrored(&pl).unwrap();
    same(volume(&m).unwrap(), volume(&two).unwrap(), "mirrored");
    sound(&m, "mirrored");
}

/// Condition 6 and the design's list: what stays refused, each in words.
#[test]
fn what_is_refused_says_so() {
    let words = |r: Result<Brep, Refusal>| {
        let e = r.unwrap_err();
        e.sentence().unwrap_or_else(|| if let Refusal::Unsupported(w) = e { w.into() } else { format!("{e:?}") })
    };
    let b = rod(3.0);
    // A cross hole through the rounded rim.
    let across = tipped(&cylinder(1.0, 40.0, T).unwrap(), FRAC_PI_2);
    let got = words(difference(&b, &moved(&across, v(0.0, 20.0, 29.0)), T));
    assert_eq!(got, brep_core::spoke::OVER_TOP, "a cross hole as high as the round itself (SPOKE, SR1755: tests/spoke.rs builds the others)");
    let slant = tipped(&cylinder(1.0, 40.0, T).unwrap(), FRAC_PI_2 - 0.1);
    assert_eq!(words(difference(&b, &moved(&slant, v(0.0, 20.0, 28.0)), T)), brep_core::lean::GRAZES, "one that leaves over the round's top nearly along it (old: `spoke::SLANTED`, any slant at all; SLANTED-ROUND, SR1813)");
    // A whole ring was refused; it builds (CUT-WHOLE-TUBE, SR1756: tests/whole_tube.rs), against its slices.
    let ring = torus(20.0, 4.0, T).unwrap();
    let milled = difference(&ring, &moved(&box_(40.0, 80.0, 40.0, T).unwrap(), v(19.0, -40.0, -20.0)), T).unwrap_or_else(|e| panic!("{}", e.words()));
    let q = |z: f64| (16.0 - z * z).max(0.0).sqrt();
    let off = broken(-4.0, 4.0, &[-(15f64.sqrt()), 15f64.sqrt()], |z| cap(20.0 + q(z), 19.0) - cap(20.0 - q(z), 19.0));
    same(volume(&milled).unwrap(), 2.0 * PI * PI * 20.0 * 16.0 - off, "a ring milled");
    // The corner of a post's foot rounded all round comes to a point.
    let nose = {
        let b = union(&moved(&box_(60.0, 60.0, 10.0, T).unwrap(), v(-30.0, -30.0, 0.0)), &moved(&box_(20.0, 20.0, 25.0, T).unwrap(), v(-10.0, -10.0, 5.0)), T).unwrap();
        let foot: Vec<Id> = b.edges.iter().filter(|e| {
            let (p, q) = (e.curve.point(e.t0), e.curve.point(e.t1));
            [p, q].iter().all(|p| (p.z - 10.0).abs() < 1e-9 && p.x.abs() < 11.0 && p.y.abs() < 11.0)
        }).map(|e| e.id).collect();
        assert_eq!(foot.len(), 4);
        fillet(&b, &foot, 3.0, T).unwrap()
    };
    let got = words(difference(&nose, &moved(&box_(20.0, 40.0, 50.0, T).unwrap(), v(11.0, -20.0, -10.0)), T));
    assert_eq!(got, brep_core::trim::ON_AXIS);
    // Rounding the new edge, and a wall inside.
    let cut = difference(&b, &moved(&box_(20.0, 40.0, 50.0, T).unwrap(), v(8.0, -20.0, -10.0)), T).unwrap();
    let edge = cut.edges.iter().find(|e| matches!(e.curve, Curve::Torus(_))).unwrap().id;
    for r in [fillet(&cut, &[edge], 0.2, T), chamfer(&cut, &[edge], 0.2, 0.2, T)] {
        // Through `Refusal::words`, whole.
        assert_eq!(words(r), "a rounding or a chamfer runs along a straight edge or a round one, and this edge is neither; leave it square");
        assert_eq!(brep_core::fillet::EDGE_BENDS, "a rounding or a chamfer runs along a straight edge or a round one, and this edge is neither; leave it square");
    }
    let floor = cut.faces.iter().find(|f| matches!(f.surface, Surface::Plane { f } if f.o.z.abs() < 1e-9 && f.z.z.abs() > 0.9)).unwrap().id;
    assert_eq!(words(shell(&cut, floor, 1.0, T)), "shell of a body with a cut cylinder face: shell the body first, then cut the keyway or slot");
}

/// A rim rounded past half its width: the ring is narrower than its tube, and the torus has an inside sheet that no face has. A ray that
/// met it was counted, uncut body or cut.
#[test]
fn inside_a_nose_rounded_past_half_its_width() {
    let b = rod(7.0);
    let mut n = 0;
    for i in 0..12 {
        for j in 0..12 {
            for k in 0..20 {
                let p = v(-10.3 + 1.87 * i as f64, -10.1 + 1.83 * j as f64, 21.13 + 0.47 * k as f64);
                let far = p.x.hypot(p.y) - if p.z < 30.0 { wide(7.0, p.z) } else { 0.0 };
                let want = if p.z < 30.0 && far < 0.0 { Where::Inside } else { Where::Outside };
                assert_eq!(point_in_solid(&b, p, T).unwrap(), want, "{p:?}");
                n += 1;
            }
        }
    }
    assert_eq!(n, 2880);
}

/// A shaft r 10, 20 long, with a round groove 2 deep turned in its middle: its rounding runs through the ring's inner side.
fn grooved() -> Brep {
    use sketch_core::{Edge as ProfileEdge, Loop};
    let id = EntityId;
    let p = |x: f64, y: f64| Vec2::new(x, y);
    let line = |a: Vec2, b: Vec2, i: u32| ProfileEdge::Line { from: a, to: b, src: id(i) };
    let arc = Arc2 { centre: p(10.0, 10.0), radius: 2.0, start: -FRAC_PI_2, sweep: -PI };
    let edges = vec![line(p(0.0, 0.0), p(10.0, 0.0), 0), line(p(10.0, 0.0), p(10.0, 8.0), 1), ProfileEdge::Arc { arc, src: id(2) }, line(p(10.0, 12.0), p(10.0, 20.0), 3), line(p(10.0, 20.0), p(0.0, 20.0), 4), line(p(0.0, 20.0), p(0.0, 0.0), 5)];
    let prof = Profile { outer: Loop { edges, area: 200.0 - 2.0 * PI }, holes: vec![] };
    revolve(&prof, &Frame { o: Vec3::ZERO, x: Vec3::X, y: Vec3::Z, z: -Vec3::Y }, p(0.0, 0.0), p(0.0, 1.0), 2.0 * PI, T).unwrap()
}

/// Condition 3: a flat just as deep as the groove meets its rounding where the edge crosses itself: refused, with the figures that build.
#[test]
fn a_flat_as_deep_as_a_groove() {
    let b = grooved();
    let r = |z: f64| if (z - 10.0).abs() >= 2.0 { 10.0 } else { 10.0 - (4.0 - (z - 10.0).powi(2)).sqrt() };
    let cut = |d: f64| difference(&b, &moved(&box_(20.0, 40.0, 40.0, T).unwrap(), v(d, -20.0, -10.0)), T);
    for d in [8.0, 8.0019, 7.9981] {
        let e = cut(d).unwrap_err();
        assert_eq!(e.sentence().unwrap_or_default(), "the edge of the cut would run where it crosses itself on the rounded edge; keep the flat, or the side of the round cut, less than 7.998 mm or more than 8.002 mm from the middle of the ring that rounds it", "{d}");
    }
    for d in [8.002, 7.998, 9.0, 5.0, 0.0] {
        let got = cut(d).unwrap_or_else(|e| panic!("{d}: {e:?}"));
        let mut brk = vec![8.0, 12.0, 10.0];
        if d > 8.0 {
            let h = (4.0 - (10.0f64 - d).powi(2)).sqrt();
            brk.extend([10.0 - h, 10.0 + h]);
        }
        same(volume(&got).unwrap(), volume(&b).unwrap() - broken(0.0, 20.0, &brk, |z| cap(r(z), d)), &format!("a flat {d} from the axis of a grooved shaft"));
        sound(&got, &format!("grooved, {d}"));
    }
}

/// Condition 4: a section that is a circle stays one: the rod sawn off square through its round, split through its axis, bored out through
/// the round; no new curve in any of them.
#[test]
fn circles_stay_circles() {
    let b = rod(3.0);
    let whole = volume(&b).unwrap();
    let sawn = difference(&b, &moved(&cylinder(20.0, 10.0, T).unwrap(), v(0.0, 0.0, 29.0)), T).unwrap();
    same(volume(&sawn).unwrap(), whole - roots(29.0, 30.0, |z| PI * wide(3.0, z).powi(2)), "sawn off");
    let half = difference(&b, &moved(&box_(20.0, 40.0, 50.0, T).unwrap(), v(0.0, -20.0, -10.0)), T).unwrap();
    same(volume(&half).unwrap(), whole / 2.0, "split");
    let bored = difference(&b, &moved(&cylinder(8.0, 50.0, T).unwrap(), v(0.0, 0.0, -10.0)), T).unwrap();
    let top = 27.0 + 8f64.sqrt();
    same(volume(&bored).unwrap(), PI * 36.0 * 27.0 + roots(27.0, top, |z| PI * (wide(3.0, z).powi(2) - 64.0)), "bored");
    // The split in quarters: both flats hold the axis.
    let quarter = difference(&half, &moved(&box_(40.0, 20.0, 50.0, T).unwrap(), v(-20.0, 0.0, -10.0)), T).unwrap();
    same(volume(&quarter).unwrap(), whole / 4.0, "in quarters");
    for (b, w) in [(&sawn, "sawn off"), (&half, "split"), (&bored, "bored"), (&quarter, "in quarters")] {
        assert_eq!(rings(b), 0, "{w}");
        assert!(b.edges.iter().all(|e| matches!(e.curve, Curve::Line { .. } | Curve::Circle { .. })), "{w}");
        sound(b, w);
    }
}

/// A cut whose own flat end lies on the round, and one that ends just on the round's rim: the round is whole, and its rim carries the
/// cut's two corners, which no even grid of it has.
#[test]
fn a_cut_that_ends_on_the_round_or_at_its_rim() {
    let b = boss(5.0);
    let r = |z: f64| if z >= 15.0 { 10.0 } else { 15.0 - (25.0 - (15.0 - z).powi(2)).max(0.0).sqrt() };
    let got = difference(&b, &moved(&cylinder(2.0, 40.0, T).unwrap(), v(11.5, 0.0, 11.5)), T).unwrap();
    let want = volume(&b).unwrap() - broken(11.5, 15.0, &[15.0 - (25.0f64 - 1.5 * 1.5).sqrt()], |z| lens(r(z), 2.0, 11.5)) - 15.0 * lens(10.0, 2.0, 11.5);
    same(volume(&got).unwrap(), want, "a blind hole that ends on the foot's round");
    sound(&got, "blind");
    let b = rod(3.0);
    let got = difference(&b, &moved(&box_(20.0, 40.0, 17.0, T).unwrap(), v(8.0, -20.0, 10.0)), T).unwrap();
    same(volume(&got).unwrap(), volume(&b).unwrap() - 17.0 * cap(10.0, 8.0), "a flat that ends at the rim");
    assert_eq!(rings(&got), 0);
    sound(&got, "at the rim");
}
