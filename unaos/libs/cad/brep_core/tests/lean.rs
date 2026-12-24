// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SLANTED-ROUND (LEDGER SR1813): a hole drilled at a slant across a rounded edge, and into a pipe's bend. What is left and what comes off are the body;
//! what comes off is told a second way, ruling by ruling along the drill, each from where it goes into the drawing to where it leaves it, found by
//! halving on the drawing's own inequality: nothing of src/lean.rs, nor of any surface of brep_core's.

mod common;

use brep_core::{Arc2, Brep, area, Curve, Frame, Lean, Surface, Tol, Transform, Vec2, Vec3, difference, extrude, fillet, intersection, lean, tessellate, validate, volume};
use common::{manifold_chi, max_deviation, mesh_volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_4, PI, TAU};

const T: Tol = Tol::DEFAULT;
const R: f64 = 12.0;
const H: f64 = 30.0;

fn rod(r: f64, o: Vec3, d: Vec3, x: Vec3, l: f64) -> Brep {
    let p = Profile { outer: Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: 0.0, sweep: TAU }, src: EntityId(0) }], area: PI * r * r }, holes: vec![] };
    extrude(&p, &Frame::new(o, d, x).unwrap(), d, l, T).unwrap()
}

/// The 24 mm shaft, its end rounded.
fn shaft(rr: f64, seam: f64) -> Brep {
    let s = rod(R, Vec3::ZERO, Vec3::Z, Vec3::new(seam.cos(), seam.sin(), 0.0), H);
    let rim = s.edges.iter().find(|e| matches!(e.curve, Curve::Circle { f, .. } if f.o.z > 1.0)).unwrap().id;
    fillet(&s, &[rim], rr, T).unwrap()
}

/// The shaft again, as a drawing says it.
fn inside(rr: f64, p: Vec3) -> bool {
    let rho = p.x.hypot(p.y);
    let (a, b) = (rho - (R - rr), p.z - (H - rr));
    p.z > 0.0 && p.z < H && rho < R && !(a > 0.0 && b > 0.0 && a.hypot(b) > rr)
}

/// The drill's own rulings, n x n of them, from outside along d: through a convex body each has one stretch in it, about `deep` along.
fn core(rr: f64, r: f64, o: Vec3, d: Vec3, deep: f64, n: usize) -> f64 {
    let f = Frame::new(o, d, Vec3::Y).unwrap();
    let mut v = 0.0;
    for i in 0..n {
        let rho = r * (i as f64 + 0.5) / n as f64;
        for j in 0..n {
            let a = TAU * (j as f64 + 0.5) / n as f64;
            let b = f.o + f.x * (rho * a.cos()) + f.y * (rho * a.sin());
            assert!(inside(rr, b + d * deep), "the middle is in the shaft");
            let end = |mut out: f64| {
                let mut in_ = deep;
                for _ in 0..50 {
                    let m = (out + in_) * 0.5;
                    if inside(rr, b + d * m) { in_ = m } else { out = m }
                }
                in_
            };
            v += (end(200.0) - end(-200.0)) * rho * (r / n as f64) * (TAU / n as f64);
        }
    }
    v
}

fn sound(what: &str, b: &Brep) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let v = volume(b).unwrap();
    for chord in [0.3, 0.1, 0.05] {
        let t = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}"));
        manifold_chi(&t.mesh).unwrap_or_else(|e| panic!("{what} at {chord}: {e}"));
        let far = max_deviation(b, &t);
        assert!(far <= chord * 1.05, "{what} at {chord}: a triangle {far} off its face");
        let off = (mesh_volume(&t.mesh) - v).abs() / (area(b).unwrap() * chord);
        assert!(off <= 0.26, "{what} at {chord}: {off} of area x chord");
    }
}

/// A place on the rounding, half way up it, `y` beside the middle; and the way in from there, leaning `a` from the shaft's axis.
fn aim(rr: f64, y: f64, a: f64) -> (Vec3, Vec3) {
    let rho = R - rr + rr * FRAC_PI_4.cos();
    (Vec3::new((rho * rho - y * y).sqrt(), y, H - rr + rr * FRAC_PI_4.sin()), Vec3::new(-a.sin(), 0.0, -a.cos()))
}

#[test]
fn a_slanted_hole_across_a_rounded_edge() {
    let mut worst = (0.0f64, 0.0f64);
    for rr in [1.0, 3.0, 5.0] {
        for deg in [20.0f64, 45.0, 70.0] {
            for (r, y) in [(0.4, 0.0), (1.5, 0.0), (1.5, 4.0), (2.5, 2.0)] {
                for (seam, turn) in if y > 0.0 { vec![(0.7, 1.9)] } else { vec![(0.0, 0.0), (0.7, 1.9)] } {
                    let what = format!("round {rr}, {deg} degrees, hole {r}, {y} beside, seams {seam} {turn}");
                    let s = shaft(rr, seam);
                    let (p, d) = aim(rr, y, deg.to_radians());
                    let f = Frame::new(p, d, Vec3::Y).unwrap();
                    let drill = rod(r, p - d * 20.0, d, f.x * f64::cos(turn) + f.y * f64::sin(turn), 90.0);
                    let rest = difference(&s, &drill, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                    let gone = intersection(&s, &drill, T).unwrap_or_else(|e| panic!("{what}, the core: {e:?}"));
                    assert!(rest.edges.iter().any(|e| matches!(e.curve, Curve::Lean(_))), "{what}");
                    let (v, a, b) = (volume(&s).unwrap(), volume(&rest).unwrap(), volume(&gone).unwrap());
                    worst.0 = worst.0.max((a + b - v).abs() / v);
                    assert!((a + b - v).abs() <= 1e-12 * v, "{what}: {a} and {b} of {v}");
                    let c = core(rr, r, p, d, 7.0, 100);
                    worst.1 = worst.1.max((b / c - 1.0).abs());
                    assert!((b / c - 1.0).abs() < 1e-4, "{what}: {b}, ruling by ruling {c}");
                    if y > 0.0 && (r > 2.0 || rr == 3.0) {
                        sound(&what, &rest);
                        sound(&what, &gone);
                    }
                }
            }
        }
    }
    println!("cut and core add up to {:.1e}; the core and its rulings differ by {:.1e} at worst", worst.0, worst.1);
}

/// The curve itself where the ring stands square to the cylinder: spoke.rs has it in closed form there.
#[test]
fn square_it_is_the_spoke() {
    let g = Frame::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 0.6, 0.8), Vec3::X).unwrap();
    let ring = Surface::Torus { f: g, major: 9.0, minor: 3.0 };
    for (y, z) in [(0.0, 0.0), (2.0, 0.7), (-3.0, -1.0)] {
        let cyl = Surface::Cylinder { f: Frame::new(g.o + g.y * y + g.z * z, g.x, g.y).unwrap(), r: 1.5 };
        for c in brep_core::square_cuts(&cyl, &ring, [true, true], T).unwrap().unwrap() {
            let Curve::Spoke(c) = c else { panic!() };
            let l = Lean::through(&cyl, &ring, &[c.point(0.3), c.point(1.0), c.point(2.5)]).unwrap();
            for i in 0..100 {
                let t = i as f64 * 0.0628;
                let (a, b) = (c.eval(t), l.eval(t));
                assert!(a.0.dist(b.0) < 1e-13 && a.1.dist(b.1) < 1e-12 && a.2.dist(b.2) < 1e-11, "{t}: {:?} {:?}", a, b);
            }
        }
    }
}

/// The core of three of them against 90,000 rulings and, the widest hole across the smallest rounding, 400,000.
#[test]
fn against_four_hundred_thousand_rulings() {
    for (rr, deg, r, y, n) in [(3.0, 45.0f64, 1.5, 0.0, 300), (1.0, 20.0, 2.5, 2.0, 633), (5.0, 70.0, 1.5, 4.0, 300)] {
        let (p, d) = aim(rr, y, deg.to_radians());
        let gone = intersection(&shaft(rr, 0.7), &rod(r, p - d * 20.0, d, d.cross(Vec3::Y), 90.0), T).unwrap();
        let (b, c) = (volume(&gone).unwrap(), core(rr, r, p, d, 7.0, n));
        println!("round {rr}, {deg} degrees, hole {r}, {y} beside: {b:.6}, rulings {c:.6}, apart {:.1e}", (b / c - 1.0).abs());
        assert!((b / c - 1.0).abs() < 2e-7);
    }
}

/// A drill that leans outward goes into the rounding above the place it would only touch, half way up, and out below it: one ruling, in and out. As the hole
/// is brought nearer that place the angle at which its nearest ruling goes in falls: built down to a sine of 0.05, and refused past it, saying so.
#[test]
fn in_and_out_of_one_rounding() {
    let (rr, r) = (5.0, 0.2);
    let s = shaft(rr, 0.7);
    let d = Vec3::new(FRAC_PI_4.sin(), 0.0, -FRAC_PI_4.cos());
    let across = Vec3::new(FRAC_PI_4.cos(), 0.0, FRAC_PI_4.sin());
    // The tube's middle, and the drill's axis `out` from it: its outermost ruling, r further, goes in at a sine of sqrt(1 - (out + r)^2 / rr^2).
    let mid = Vec3::new(R - rr, 0.0, H - rr);
    let cut = |sine: f64| {
        let out = rr * (1.0 - sine * sine).sqrt() - r;
        let o = mid + across * out;
        difference(&s, &rod(r, o - d * 20.0, d, across, 40.0), T)
    };
    for sine in [0.4, 0.1, 0.0501] {
        let b = cut(sine).unwrap_or_else(|e| panic!("{sine}: {e:?}"));
        assert_eq!(b.edges.iter().filter(|e| matches!(e.curve, Curve::Lean(_))).count(), 2, "{sine}: a mouth in and a mouth out");
        validate(&b, T).unwrap();
        // The metal left over the hole is rr sine^2 / 2 thick at its thinnest, 0.006 mm at the last: a mesh coarser than that had its two sides share an edge,
        // four triangles on it, and is made finer now until they part (tess.rs `shares_an_edge`).
        for chord in [0.3, 0.05, 0.01] {
            assert_eq!(tessellate(&b, chord, T).unwrap().mesh.boundary_loops().unwrap_or_else(|e| panic!("{sine} at {chord}: {e:?}")).len(), 0);
        }
        // The groove's own volume, from its rulings.
        let (n, mut v) = (200, 0.0);
        for i in 0..n {
            let rho = r * (i as f64 + 0.5) / n as f64;
            for j in 0..n {
                let a = TAU * (j as f64 + 0.5) / n as f64;
                let b = mid + across * (rr * (1.0 - sine * sine).sqrt() - r + rho * a.cos()) + Vec3::Y * (rho * a.sin());
                let end = |mut out: f64| {
                    let mut in_ = 0.0;
                    for _ in 0..40 {
                        let m = (out + in_) * 0.5;
                        if inside(rr, b + d * m) { in_ = m } else { out = m }
                    }
                    in_
                };
                v += (end(9.0) - end(-9.0)) * rho * (r / n as f64) * (TAU / n as f64);
            }
        }
        let got = volume(&s).unwrap() - volume(&b).unwrap();
        println!("sine {sine}: {got:.7}, rulings {v:.7}");
        assert!((got / v - 1.0).abs() < 1e-4, "{sine}: {got} and {v}");
    }
    for sine in [0.0499, 0.02, 0.0] {
        assert_eq!(cut(sine).unwrap_err().words(), lean::GRAZES, "{sine}");
    }
}

/// A drain drilled at a slant into a pipe's bend, a quarter turn of a ring; the same moved and mirrored first.
#[test]
fn into_a_bend() {
    let round = Profile { outer: Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(30.0, 0.0), radius: 8.0, start: 0.4, sweep: TAU }, src: EntityId(0) }], area: PI * 64.0 }, holes: vec![] };
    let up = Frame::new(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0), Vec3::X).unwrap();
    let bend = brep_core::revolve(&round, &up, Vec2::ZERO, Vec2::new(0.0, 1.0), PI / 2.0, T).unwrap();
    let whole = volume(&bend).unwrap();
    // The bend lies about z in the quarter its caps bound; its middle:
    let c = brep_core::properties(&bend, T).unwrap().centroid;
    let mid = Vec3::new(c.x, c.y, 0.0) * (30.0 / c.x.hypot(c.y));
    let out = mid * (1.0 / 30.0);
    for lean_ in [20.0f64, 50.0] {
        let a = lean_.to_radians();
        let d = (out * -a.cos() - Vec3::Z * a.sin() + Vec3::Z.cross(out) * 0.2).normalize().unwrap();
        let drill = rod(2.0, mid - d * 30.0, d, Vec3::Z.cross(d), 60.0);
        let (rest, gone) = (difference(&bend, &drill, T).unwrap(), intersection(&bend, &drill, T).unwrap());
        let (x, y) = (volume(&rest).unwrap(), volume(&gone).unwrap());
        assert!((x + y - whole).abs() < 1e-12 * whole, "{lean_}: {x} {y} {whole}");
        assert!(rest.edges.iter().filter(|e| matches!(e.curve, Curve::Lean(_))).count() >= 2, "in and out, and where the bend's own seam runs through a mouth");
        sound("the bend", &rest);
        sound("its core", &gone);
        let m = Transform::new(brep_core::Quat::from_axis_angle(Vec3::new(0.6, 0.0, 0.8), 1.1).unwrap(), 1.0, Vec3::new(3.0, -4.0, 5.0)).unwrap();
        for (what, b) in [("moved", rest.transformed(&m).unwrap()), ("mirrored", rest.mirrored(&brep_core::Plane::from_point_normal(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.6, 0.8, 0.0)).unwrap()).unwrap())] {
            sound(what, &b);
            assert!((volume(&b).unwrap() - x).abs() < 1e-12 * x, "{what}");
        }
        let (moved, tool) = (bend.transformed(&m).unwrap(), drill.transformed(&m).unwrap());
        assert!((volume(&difference(&moved, &tool, T).unwrap()).unwrap() - x).abs() < 1e-12 * x, "moved first");
    }
}
