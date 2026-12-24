// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SPOKE (LEDGER SR1755): a round hole or bar square to the axis of a rounding: a cross hole through a shaft's rounded end, a pin through a
//! boss at its foot's round. Volume against integrals over slices, watertight at three chords.

mod common;

use brep_core::boolean::{difference, intersection, union};
use brep_core::primitives::{box_, cylinder};
use brep_core::{Brep, Curve, Frame, Id, Quat, Surface, Tol, Transform, Vec3, area, fillet, point_in_solid, square_cuts, tessellate, validate, volume};
use common::{manifold_chi, mesh_volume, rule};
use core::f64::consts::{FRAC_PI_2, TAU};

const T: Tol = Tol::DEFAULT;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
fn moved(b: &Brep, d: Vec3) -> Brep {
    b.transformed(&Transform::from_translation(d)).unwrap()
}
fn turned(b: &Brep, axis: Vec3, a: f64) -> Brep {
    b.transformed(&Transform::from_rotation(Quat::from_axis_angle(axis, a).unwrap()).unwrap()).unwrap()
}
fn rim(b: &Brep, r: f64, z: f64) -> Id {
    let hit: Vec<Id> = b.edges.iter().filter(|e| matches!(&e.curve, Curve::Circle { f, r: q } if (q - r).abs() < 1e-9 && (f.o.z - z).abs() < 1e-9 && f.z.z.abs() > 0.9)).map(|e| e.id).collect();
    assert_eq!(hit.len(), 1);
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
/// A pin of radius r along y, its middle at height z and `off` beside the axis, from y0 to y1.
fn pin(r: f64, z: f64, off: f64, y0: f64, y1: f64) -> Brep {
    moved(&turned(&cylinder(r, y1 - y0, T).unwrap(), Vec3::X, -FRAC_PI_2), v(off, y0, z))
}

/// The integral over [a, b], broken at `at`, whose ends may go as roots.
fn broken(a: f64, b: f64, at: &[f64], mut f: impl FnMut(f64) -> f64) -> f64 {
    let mut xs: Vec<f64> = at.iter().copied().filter(|x| *x > a && *x < b).chain([a, b]).collect();
    xs.sort_by(f64::total_cmp);
    xs.windows(2)
        .map(|w| {
            let parts: Vec<(f64, f64)> = (0..60).map(|i| (i as f64 / 60.0 * FRAC_PI_2, (i + 1) as f64 / 60.0 * FRAC_PI_2)).collect();
            rule(&parts, |s| f(w[0] + (w[1] - w[0]) * s.sin().powi(2)) * (w[1] - w[0]) * 2.0 * s.sin() * s.cos())
        })
        .sum()
}
/// The part of a disc of radius rho between x = lo and hi.
fn strip(rho: f64, lo: f64, hi: f64) -> f64 {
    let g = |x: f64| x * (rho * rho - x * x).max(0.0).sqrt() + rho * rho * (x / rho).clamp(-1.0, 1.0).asin();
    g(hi) - g(lo)
}
/// What a pin (r, z, off) through and through shares with a body whose slice at a height is the disc `wide`.
fn shared(r: f64, z: f64, off: f64, at: &[f64], wide: impl Fn(f64) -> f64) -> f64 {
    broken(z - r, z + r, at, |h| {
        let w = ((r - (h - z)) * (r + (h - z))).max(0.0).sqrt();
        strip(wide(h), off - w, off + w)
    })
}
fn end(m: f64) -> impl Fn(f64) -> f64 {
    move |z| if z <= 30.0 - m { 10.0 } else { 10.0 - m + (m * m - (z - 30.0 + m).powi(2)).sqrt() }
}
fn foot(m: f64) -> impl Fn(f64) -> f64 {
    move |z| if z >= 10.0 + m { 10.0 } else { 10.0 + m - (m * m - (10.0 + m - z).powi(2)).sqrt() }
}

fn sound(b: &Brep, what: &str) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let exact = volume(b).unwrap();
    for (e, i) in b.edges.iter().zip(0u32..) {
        for ce in b.coedges.iter().filter(|c| c.edge == i) {
            let s = &b.faces[b.loops[ce.loop_ as usize].face as usize].surface;
            for k in 0..=40 {
                let p = e.curve.point(e.t0 + (e.t1 - e.t0) * k as f64 / 40.0);
                assert!(s.distance(p) <= 4e-11, "{what}: {:e} off {:?}", s.distance(p), s.kind());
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
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} {want} {:e}", (got - want) / want);
}
fn spokes(b: &Brep) -> usize {
    b.edges.iter().filter(|e| matches!(e.curve, Curve::Spoke(_))).count()
}

/// The curve itself: on both surfaces, its slope and bend its own, at 4,000 placings; and read in a face's (u, v) it is the same points.
#[test]
fn the_curve_is_on_both() {
    let mut seed = 7u64;
    let mut any = |lo: f64, hi: f64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        lo + (hi - lo) * ((seed >> 33) as f64 / (1u64 << 31) as f64)
    };
    let (mut n, mut worst, mut drift) = (0, 0.0f64, 0.0f64);
    while n < 4000 {
        let (major, minor) = (any(2.0, 40.0), any(0.5, 12.0));
        let g = Frame::new(v(any(-9.0, 9.0), any(-9.0, 9.0), any(-9.0, 9.0)), v(any(-1.0, 1.0), any(-1.0, 1.0), any(-1.0, 1.0)), v(any(-1.0, 1.0), any(0.1, 1.0), any(-1.0, 1.0)));
        let Ok(g) = g else { continue };
        let r = minor * any(0.05, 0.95);
        let a = any(0.0, TAU);
        let f = Frame::new(g.o + g.z * any(-minor, minor) + g.x * any(-major, major), g.x * a.cos() + g.y * a.sin(), g.z).unwrap();
        let (c, t) = (Surface::Cylinder { f, r }, Surface::Torus { f: g, major, minor });
        let Some(Ok(cs)) = square_cuts(&c, &t, [true, major > minor], T) else { continue };
        for k in &cs {
            let Curve::Spoke(s) = k else { panic!() };
            let at = any(0.0, TAU);
            let (p, d, dd) = s.eval(at);
            worst = worst.max(c.distance(p)).max(t.distance(p));
            let h = 1e-5 * s.piece();
            let (e, b) = (s.eval(at + h), s.eval(at - h));
            assert!(((e.0 - b.0) / (2.0 * h)).dist(d) <= 1e-5 * (1.0 + d.mag() + s.speed()), "slope");
            assert!(((e.1 - b.1) / (2.0 * h)).dist(dd) <= 1e-4 * (1.0 + dd.mag() + s.speed()), "bend");
            assert!(d.mag() <= s.speed() * (1.0 + 1e-12), "speed {} {}", d.mag(), s.speed());
            assert!((s.param(p) - at).abs() < 1e-9 && s.dist(p) < 1e-9);
            // The arc it says a 16-point rule takes: the area under it on the ring against one four times finer.
            let on = s.on(&g);
            let under = |k: f64| {
                let n = (TAU / s.piece() * k).ceil() as usize;
                let parts: Vec<(f64, f64)> = (0..n).map(|i| (TAU * i as f64 / n as f64, TAU * (i + 1) as f64 / n as f64)).collect();
                rule(&parts, |t| on.v(t) * on.speed(t).0)
            };
            if n % 8 == 0 {
                drift = drift.max((under(1.0) - under(4.0)).abs());
            }
            for (surf, fr) in [(&c, f), (&t, g)] {
                let on = s.on(&fr);
                let (x, y, _) = fr.local(s.point(0.0));
                let q = surf.point(y.atan2(x) + on.du(0.0, at), on.v(at));
                assert!(q.dist(p) <= 1e-9, "in (u, v): {:e}", q.dist(p));
                let u = {
                    let (x, y, _) = fr.local(p);
                    y.atan2(x)
                };
                assert!(on.cross_u(0.0, TAU, u).iter().any(|x| (x.0 - at).abs() < 1e-6 || s.speed() * (x.0 - at).abs() < 1e-3), "found by its angle");
            }
        }
        n += 1;
    }
    println!("{n} placings, {worst:.1e} mm off either surface, the area under it to {drift:.1e}");
    assert!(drift < 1e-11, "{drift:e}");
    assert!(worst < 1e-12);
}

/// A cross hole through a rounded end, on the middle and beside it, below the round's edge and across it, its seams turned.
#[test]
fn a_cross_hole_through_a_rounded_end() {
    for (m, r, z, off) in [(3.0, 1.0, 28.5, 0.0), (3.0, 1.0, 28.5, 4.0), (6.0, 2.5, 25.0, 0.0), (6.0, 2.5, 25.0, -3.0), (8.0, 1.5, 27.0, 1.0), (3.0, 1.4, 28.59, 0.0), (8.0, 1.5, 27.0, 5.0)] {
        for a in [0.0, FRAC_PI_2, 1.0] {
            let b = turned(&rod(m), Vec3::Z, a);
            let c = pin(r, z, off, -20.0, 20.0);
            let what = format!("round {m}, hole {r} at {z} {off}, turned {a:.1}");
            let left = difference(&b, &c, T).unwrap_or_else(|e| panic!("{what}: {}", e.words()));
            let cut = shared(r, z, off, &[30.0 - m], end(m));
            same(volume(&left).unwrap(), volume(&b).unwrap() - cut, &what);
            assert!(spokes(&left) >= 2, "{what}");
            sound(&left, &what);
        }
    }
}

/// The three operations are the whole; half way in; and a pin that stands out of the round.
#[test]
fn left_taken_and_joined() {
    let (b, c) = (rod(6.0), pin(2.0, 25.5, 1.0, 0.0, 25.0));
    let half = shared(2.0, 25.5, 1.0, &[24.0], end(6.0)) * 0.5;
    let (d, i, u) = (difference(&b, &c, T).unwrap(), intersection(&b, &c, T).unwrap(), union(&b, &c, T).unwrap());
    let vol = |b: &Brep| volume(b).unwrap();
    same(vol(&i), half, "taken");
    same(vol(&d), vol(&b) - half, "left");
    same(vol(&u), vol(&b) + vol(&c) - half, "joined");
    for (b, w) in [(&d, "left"), (&i, "taken"), (&u, "joined")] {
        sound(b, w);
    }
    let at = |b: &Brep, p| point_in_solid(b, p, T).unwrap() == brep_core::Where::Inside;
    let p = v(1.0, 5.0, 26.0);
    assert!(!at(&d, p) && at(&i, p) && at(&u, p) && at(&u, v(1.0, 20.0, 25.5)) && !at(&u, v(1.0, -20.0, 25.5)));
}

/// The inner side of a ring: a hole through a boss at its foot's round.
#[test]
fn a_hole_through_a_foot_round() {
    for (m, r, z, off) in [(4.0, 1.0, 13.5, 0.0), (4.0, 1.0, 12.0, 2.0), (8.0, 3.0, 16.0, -1.5)] {
        let b = boss(m);
        let c = pin(r, z, off, -29.0, 29.0);
        let left = difference(&b, &c, T).unwrap_or_else(|e| panic!("foot {m} {r} {z}: {}", e.words()));
        same(volume(&left).unwrap(), volume(&b).unwrap() - shared(r, z, off, &[10.0 + m], foot(m)), "a foot");
        sound(&left, "a foot");
    }
}

/// Cut again: a flat through the hole's own edge on the round, a second hole across the first; and the part mirrored.
#[test]
fn cut_again_and_mirrored() {
    let b = difference(&rod(6.0), &pin(1.5, 26.0, 0.0, -20.0, 20.0), T).unwrap();
    // A slab off one side, x > 1: through both of the hole's mouths.
    let flat = moved(&box_(40.0, 60.0, 60.0, T).unwrap(), v(1.0, -30.0, -10.0));
    let two = difference(&b, &flat, T).unwrap_or_else(|e| panic!("{}", e.words()));
    let wide = end(6.0);
    let kept = broken(0.0, 24.0, &[], |_| strip(10.0, -10.0, 1.0)) + broken(24.0, 30.0, &[], |h| strip(wide(h), -wide(h), 1.0));
    let hole = broken(24.5, 27.5, &[26.0 - 1.25f64.sqrt(), 26.0 + 1.25f64.sqrt()], |h| {
        let w = (2.25 - (h - 26.0).powi(2)).max(0.0).sqrt();
        strip(wide(h), -w, w.min(1.0))
    });
    same(volume(&two).unwrap(), kept - hole, "a flat through the mouths");
    sound(&two, "a flat through the mouths");
    let pl = brep_core::Plane::from_point_normal(v(1.0, 2.0, 3.0), v(0.3, -0.5, 0.8).normalize().unwrap()).unwrap();
    let m = two.mirrored(&pl).unwrap();
    same(volume(&m).unwrap(), volume(&two).unwrap(), "mirrored");
    sound(&m, "mirrored");
}

/// A hole through a rounding has two mouths, each with a word of its own.
#[test]
fn each_mouth_has_a_word() {
    let b = difference(&rod(6.0), &pin(1.5, 27.0, 0.0, -20.0, 20.0), T).unwrap();
    let mouths: Vec<u32> = (0..b.edges.len() as u32).filter(|&e| matches!(b.edges[e as usize].curve, Curve::Spoke(_))).collect();
    assert_eq!(mouths.len(), 2);
    let words: Vec<String> = mouths.iter().map(|&e| format!("{:?}", b.edge_ref(e).unwrap())).collect();
    assert_ne!(words[0], words[1]);
    for &e in &mouths {
        assert_eq!(b.resolve_edge(&b.edge_ref(e).unwrap()).unwrap(), e);
    }
}

/// What is refused, each in its own words.
#[test]
fn what_is_refused_says_so() {
    let b = rod(3.0);
    let said = |c: &Brep| difference(&b, c, T).map(|_| ()).map_err(|e| e.words()).unwrap_err();
    assert_eq!(said(&pin(1.0, 29.0, 0.0, -20.0, 20.0)), brep_core::spoke::OVER_TOP, "as high as the round's top");
    assert_eq!(said(&pin(4.0, 25.5, 0.0, -20.0, 20.0)), brep_core::spoke::OVER_TOP, "wider than the round is high");
    assert_eq!({
        let c = pin(0.5, 29.0, 5.0, -20.0, 20.0);
        difference(&rod(8.0), &c, T).unwrap_err().words()
    }, brep_core::spoke::PAST_SIDE);
    let slant = moved(&turned(&cylinder(1.0, 40.0, T).unwrap(), Vec3::X, FRAC_PI_2 - 0.1), v(0.0, 20.0, 28.0));
    // Old -> new (SLANTED-ROUND, SR1813): `spoke::SLANTED`, any slant at all; this one leaves over the round's top nearly along it.
    assert_eq!(said(&slant), brep_core::lean::GRAZES);
    // Beside the round and clear of it: nothing to refuse.
    let c = pin(4.0, 20.0, 0.0, -20.0, 20.0);
    same(volume(&difference(&b, &c, T).unwrap()).unwrap(), volume(&b).unwrap() - shared(4.0, 20.0, 0.0, &[], |_| 10.0), "clear of the round");
}
