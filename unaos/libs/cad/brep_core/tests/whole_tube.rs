// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-WHOLE-TUBE (LEDGER SR1756): cuts of a face that goes right round its tube, a ring's or a pipe bend's: a hand wheel's spokes and its web, a
//! drain in a bend, a ring sawn through or milled flat. Volume against integrals over slices, watertight at three chords.

mod common;

use brep_core::boolean::{difference, intersection, union};
use brep_core::primitives::{box_, cylinder};
use brep_core::{Arc2, Brep, Frame, Quat, Tol, Transform, Vec2, Vec3, Where, area, point_in_solid, revolve, tessellate, validate, volume};
use common::{manifold_chi, mesh_volume, rule};
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use sketch_core::{Edge, EntityId, Loop, Profile};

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
/// A round bar of radius m bent round the z axis at radius `major` through `angle`, its own seam at angle `seam` of the tube.
fn bent(major: f64, m: f64, angle: f64, seam: f64) -> Brep {
    let circle = Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(major, 0.0), radius: m, start: seam, sweep: TAU }, src: EntityId(1) }], area: PI * m * m };
    revolve(&Profile { outer: circle, holes: vec![] }, &Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap(), Vec2::ZERO, Vec2::new(0.0, 1.0), angle, T).unwrap()
}
fn ring(seam: f64) -> Brep {
    bent(20.0, 4.0, TAU, seam)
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
/// The part of a disc rho beyond x = d.
fn cap(rho: f64, d: f64) -> f64 {
    if d >= rho { 0.0 } else if d <= -rho { PI * rho * rho } else { rho * rho * (d / rho).acos() - d * (rho * rho - d * d).sqrt() }
}
/// Two discs' shared part, their centres l apart.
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
/// The ring 20 / 4's outer and inner radius at height z.
fn out(z: f64) -> f64 {
    20.0 + (16.0 - z * z).max(0.0).sqrt()
}
fn inn(z: f64) -> f64 {
    20.0 - (16.0 - z * z).max(0.0).sqrt()
}
const RING: f64 = 2.0 * PI * PI * 20.0 * 16.0;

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

/// Ring seams all round the tube: on the outside, on top, inside, and at no special place.
const SEAMS: [f64; 5] = [0.0, FRAC_PI_2, PI, 2.0, -0.7];

#[test]
fn a_hole_square_to_a_ring() {
    for seam in SEAMS {
        for (r, z, off) in [(1.5, 0.0, 0.0), (2.0, 1.0, 3.0), (3.5, 0.0, -1.0)] {
            let what = format!("a hole {r} at {z} {off}, seam {seam:.1}");
            let b = difference(&ring(seam), &pin(r, z, off, -30.0, 30.0), T).unwrap_or_else(|e| panic!("{what}: {}", e.words()));
            let cut = broken(z - r, z + r, &[], |h| {
                let w = ((r - (h - z)) * (r + (h - z))).max(0.0).sqrt();
                strip(out(h), off - w, off + w) - strip(inn(h), off - w, off + w)
            });
            same(volume(&b).unwrap(), RING - cut, &what);
            sound(&b, &what);
        }
    }
}

/// A hand wheel: three round spokes from a hub into the ring's inner side, then the same with flat ones; and a web.
#[test]
fn a_wheel() {
    for seam in SEAMS {
        let hub = moved(&cylinder(6.0, 12.0, T).unwrap(), v(0.0, 0.0, -6.0));
        let (mut round, mut flat) = (union(&ring(seam), &hub, T), union(&ring(seam), &hub, T));
        for i in 0..3 {
            let a = TAU * i as f64 / 3.0;
            let s = turned(&pin(2.0, 0.0, 0.0, 3.0, 20.0), Vec3::Z, a);
            round = round.and_then(|w| union(&w, &s, T));
            let f = turned(&moved(&box_(4.0, 17.0, 3.0, T).unwrap(), v(-2.0, 3.0, -1.0)), Vec3::Z, a);
            flat = flat.and_then(|w| union(&w, &f, T));
        }
        let hubs = PI * 36.0 * 12.0;
        let arm = |lo: f64, hi: f64, w: &dyn Fn(f64) -> f64| broken(lo, hi, &[], |h| (strip(inn(h), -w(h), w(h)) - strip(6.0, -w(h), w(h))) * 0.5);
        let b = round.unwrap_or_else(|e| panic!("round spokes, seam {seam:.1}: {}", e.words()));
        same(volume(&b).unwrap(), RING + hubs + 3.0 * arm(-2.0, 2.0, &|h| (4.0 - h * h).max(0.0).sqrt()), "round spokes");
        assert_eq!(b.solids.len(), 1);
        sound(&b, "round spokes");
        let b = flat.unwrap_or_else(|e| panic!("flat spokes, seam {seam:.1}: {}", e.words()));
        same(volume(&b).unwrap(), RING + hubs + 3.0 * arm(-1.0, 2.0, &|_| 2.0), "flat spokes");
        sound(&b, "flat spokes");
        let web = moved(&cylinder(20.0, 3.0, T).unwrap(), v(0.0, 0.0, -1.0));
        let b = union(&ring(seam), &web, T).unwrap_or_else(|e| panic!("a web, seam {seam:.1}: {}", e.words()));
        same(volume(&b).unwrap(), RING + broken(-1.0, 2.0, &[], |h| PI * inn(h) * inn(h)), "a web");
        sound(&b, "a web");
    }
}

/// Holes along the ring's axis, one through its middle and one over its outer edge; a flat milled on it; the ring sawn in two.
#[test]
fn cuts_that_cross_its_seam() {
    for seam in SEAMS {
        for (r, x) in [(2.0, 20.0), (2.0, 23.0)] {
            let what = format!("a hole {r} at {x}, seam {seam:.1}");
            let b = difference(&ring(seam), &moved(&cylinder(r, 30.0, T).unwrap(), v(x, 0.0, -15.0)), T).unwrap_or_else(|e| panic!("{what}: {}", e.words()));
            let at = |rho: f64| (16.0 - (rho - 20.0) * (rho - 20.0)).max(0.0).sqrt();
            let breaks: Vec<f64> = [x - r, x + r].iter().flat_map(|&q| [at(q), -at(q)]).collect();
            same(volume(&b).unwrap(), RING - broken(-4.0, 4.0, &breaks, |h| lens(out(h), r, x) - lens(inn(h), r, x)), &what);
            sound(&b, &what);
        }
        for d in [19.0, 22.0, 5.0] {
            let what = format!("milled at {d}, seam {seam:.1}");
            let b = difference(&ring(seam), &moved(&box_(60.0, 80.0, 40.0, T).unwrap(), v(d, -40.0, -20.0)), T).unwrap_or_else(|e| panic!("{what}: {}", e.words()));
            let q = (16.0 - (d - 20.0) * (d - 20.0)).max(0.0).sqrt();
            same(volume(&b).unwrap(), RING - broken(-4.0, 4.0, &[q, -q], |h| cap(out(h), d) - cap(inn(h), d)), &what);
            sound(&b, &what);
        }
    }
}

/// A drain in the bend of a bar, from outside, from inside, and along the ring's axis; the bend shortened by a cut through its axis.
#[test]
fn a_drain_in_a_bend() {
    for seam in SEAMS {
        for turn in [FRAC_PI_2, PI] {
            let b = bent(20.0, 4.0, turn, seam);
            let plain = RING * turn / TAU;
            let s = turned(&pin(1.5, 0.5, 1.0, 5.0, 40.0), Vec3::Z, if b.vertices.iter().any(|p| p.p.y > 1.0) || turn == PI { -FRAC_PI_2 + turn * 0.5 } else { -FRAC_PI_2 - turn * 0.5 });
            let what = format!("a drain, {turn:.1}, seam {seam:.1}");
            let d = difference(&b, &s, T).unwrap_or_else(|e| panic!("{what}: {}", e.words()));
            let cut = broken(-1.0, 2.0, &[], |h| {
                let w = (2.25 - (h - 0.5) * (h - 0.5)).max(0.0).sqrt();
                (strip(out(h), 1.0 - w, 1.0 + w) - strip(inn(h), 1.0 - w, 1.0 + w)) * 0.5
            });
            same(volume(&d).unwrap(), plain - cut, &what);
            sound(&d, &what);
            // The bend cut short by a flat that holds its axis.
            let half = turned(&moved(&box_(80.0, 80.0, 80.0, T).unwrap(), v(-40.0, 0.0, -40.0)), Vec3::Z, 0.0);
            if turn == PI {
                let q = turned(&half, Vec3::Z, 0.6);
                let (left, taken) = (difference(&b, &q, T).unwrap_or_else(|e| panic!("cut short, seam {seam:.1}: {}", e.words())), intersection(&b, &q, T).unwrap());
                same(volume(&left).unwrap() + volume(&taken).unwrap(), plain, "cut short");
                let short = volume(&left).unwrap().min(volume(&taken).unwrap());
                same(short, RING * 0.6 / TAU, "the short piece");
                sound(&left, "cut short");
                sound(&taken, "cut short");
            }
        }
    }
}

/// A point's place is read off the cut ring; and the cut ring is cut again.
#[test]
fn asked_and_cut_again() {
    for seam in SEAMS {
        let b = difference(&ring(seam), &pin(2.0, 0.0, 0.0, 0.0, 30.0), T).unwrap();
        let at = |x, y, z| point_in_solid(&b, v(x, y, z), T).unwrap();
        assert_eq!((at(0.0, 20.0, 0.0), at(0.0, -20.0, 0.0), at(0.0, 20.0, 3.0), at(0.0, 0.0, 0.0), at(17.0, 0.0, 0.5)), (Where::Outside, Where::Inside, Where::Inside, Where::Outside, Where::Inside), "seam {seam}");
        let c = difference(&b, &turned(&pin(2.0, 0.0, 0.0, 0.0, 30.0), Vec3::Z, 1.0), T).unwrap_or_else(|e| panic!("again, seam {seam:.1}: {}", e.words()));
        same(RING - volume(&c).unwrap(), 2.0 * (RING - volume(&b).unwrap()), "two holes");
        sound(&c, "two holes");
    }
}
/// A spoke whose own seam lies anywhere round it: on the plane of the ring, where the edge turns back about the ring's axis, too.
#[test]
fn a_spoke_s_own_seam() {
    for seam in [0.0, 1.0] {
        let mut got = Vec::new();
        for q in [0.0, FRAC_PI_2, PI, -FRAC_PI_2, 0.3] {
            let bar = moved(&turned(&cylinder(6.0, 70.0, T).unwrap(), Vec3::Z, q), v(0.0, 0.0, 10.0));
            let b = union(&bent(80.0, 9.0, TAU, seam), &turned(&bar, Vec3::Y, FRAC_PI_2), T).unwrap_or_else(|e| panic!("{seam} {q}: {}", e.words()));
            got.push(volume(&b).unwrap());
        }
        assert!(got.iter().all(|x| (x - got[0]).abs() <= 1e-12 * got[0]), "{got:?}");
    }
}

/// Coarse meshes of three drilled rings where two nodes of the hole's edge were joined twice: one edge in space, four triangles.
#[test]
fn no_edge_is_joined_twice() {
    for (seam, r, x) in [(2.0, 0.4, 17.0), (2.0, 0.4, 23.0), (-0.7, 5.0, 18.5)] {
        let b = difference(&ring(seam), &turned(&moved(&cylinder(r, 30.0, T).unwrap(), v(x, 0.0, -15.0)), Vec3::Z, 1.0), T).unwrap();
        manifold_chi(&tessellate(&b, 1.0, T).unwrap().mesh).unwrap_or_else(|e| panic!("a hole {r} at {x}, seam {seam}: {e}"));
    }
}
