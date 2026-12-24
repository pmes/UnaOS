// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SLANTED-MOUTH-RIM (LEDGER SR1727): a collar whose rim runs across the mouth of a hole drilled at a slant; a pipe sawn square through
//! such a mouth. The hole is measured line by line along its own axis: a line h off the pipe's axis is in the wall for
//! (sqrt(R^2 - h^2) - sqrt(B^2 - h^2)) / cos(lean).

mod common;

use brep_core::{Arc2, Brep, Curve, Frame, Refusal, Surface, Tol, Vec2, Vec3, difference, extrude, intersection, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;
const R: f64 = 17.0;
const B: f64 = 14.0;
const HOLE: f64 = 3.0;

fn circle(r: f64, sweep: f64) -> Loop {
    Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: 0.0, sweep }, src: EntityId(0) }], area: PI * r * r * sweep.signum() }
}

/// A ring about the z axis, its seam at angle `seam`.
fn round(ri: f64, ro: f64, z0: f64, z1: f64, seam: f64) -> Brep {
    let p = Profile { outer: circle(ro, TAU), holes: if ri > 0.0 { vec![circle(ri, -TAU)] } else { vec![] } };
    extrude(&p, &Frame::new(Vec3::Z * z0, Vec3::Z, Vec3::new(seam.cos(), seam.sin(), 0.0)).unwrap(), Vec3::Z, z1 - z0, T).unwrap()
}

/// A hole from the axis at height z out through the wall at angle `a`, leaning `up` from square to it.
fn drill(z: f64, a: f64, up: f64) -> Brep {
    let d = Vec3::new(a.cos() * up.cos(), a.sin() * up.cos(), up.sin());
    extrude(&Profile { outer: circle(HOLE, TAU), holes: vec![] }, &Frame::new(Vec3::Z * z, d, Vec3::new(-a.sin(), a.cos(), 0.0)).unwrap(), d, 70.0, T).unwrap()
}

/// What the hole takes of a wall from radius `lo` to `hi`.
fn taken(lo: f64, hi: f64, up: f64) -> f64 {
    let quarters: Vec<(f64, f64)> = (0..8).map(|i| (TAU * i as f64 / 8.0, TAU * (i + 1) as f64 / 8.0)).collect();
    common::rule(&[(0.0, HOLE)], |q| {
        q * common::rule(&quarters, |t| {
            let h = q * t.cos();
            ((hi * hi - h * h).sqrt() - (lo * lo - h * h).sqrt()) / up.cos()
        })
    })
}

fn wall(lo: f64, hi: f64) -> f64 {
    PI * (hi * hi - lo * lo)
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap().mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
        assert!((m.volume(T).unwrap() - want).abs() <= brep_core::area(b).unwrap() * chord, "{what}: the mesh is the body at {chord}");
    }
}

/// The lowest and highest point of the mouth on the wall of radius `r`, by its own curve: 3,600 points, then thirds.
fn mouth(b: &Brep, r: f64) -> (f64, f64) {
    let c = b.edges.iter().find_map(|e| match &e.curve {
        Curve::CylCyl(c) if (c.big - r).abs() < 1e-9 => Some(**c),
        _ => None,
    }).unwrap();
    let find = |s: f64| {
        let z = |t: f64| s * c.point(t).z;
        let i = (0..3600).max_by(|&i, &j| z(TAU * i as f64 / 3600.0).total_cmp(&z(TAU * j as f64 / 3600.0))).unwrap();
        let (mut a, mut b) = (TAU * (i as f64 - 1.0) / 3600.0, TAU * (i as f64 + 1.0) / 3600.0);
        for _ in 0..80 {
            let (p, q) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
            if z(p) < z(q) { a = p } else { b = q }
        }
        s * z((a + b) * 0.5)
    };
    (find(-1.0), find(1.0))
}

const LEANS: [f64; 3] = [10.0, 30.0, 60.0];

/// Five heights over each of three holes, the hole off, beside and on the seam, the collar's seam at two, either body first. The collar's
/// metal is all outside the pipe's: the pipe, less the hole measured line by line, plus the ring.
#[test]
fn a_collar_over_a_slanted_hole() {
    let mut n = 0;
    for lean in LEANS {
        let up = lean.to_radians();
        for at in [1.0, 0.1, 0.0] {
            let h = difference(&round(B, R, 0.0, 80.0, 0.0), &drill(20.0, at, up), T).unwrap();
            let bare = wall(B, R) * 80.0 - taken(B, R, up);
            check(&format!("the pipe, lean {lean}, at {at}"), &h, bare);
            let (lo, hi) = mouth(&h, R);
            let mid = (lo + hi) * 0.5;
            // Its top in the mouth, its foot in it, both ends in it, over all but a hair of it, and just under its top.
            for (z0, z1) in [(lo - 6.0, mid), (mid + 0.4, hi + 5.0), (mid - 1.0, mid + 1.5), (lo - 4.0, hi - 0.01), (lo - 3.0, lo + 0.3)] {
                for seam in [0.0, 0.7] {
                    let c = round(R, 32.0, z0, z1, seam);
                    for (first, g) in [("pipe", union(&h, &c, T)), ("collar", union(&c, &h, T))] {
                        let what = format!("lean {lean}, hole at {at}, collar {z0:.3} to {z1:.3}, seam {seam}, {first} first");
                        let g = g.unwrap_or_else(|e| panic!("{what}: {e:?}"));
                        check(&what, &g, bare + wall(R, 32.0) * (z1 - z0));
                        // (Above a rim that crosses the mouth's lower half the pipe's own seam can part a corner of its own wall, as it always did.)
                        let patch = g.faces.iter().filter(|f| matches!(f.surface, Surface::Cylinder { r, .. } if r == R) && f.uv.is_some_and(|u| {
                            let z = [u.v0, u.v1].map(|v| f.surface.point(0.0, v).z);
                            z[0].min(z[1]) >= z0 - 1e-9 && z[0].max(z[1]) <= z1 + 1e-9
                        })).count();
                        assert_eq!(patch, 1, "{what}: the wall in the mouth is one patch");
                        n += 1;
                    }
                }
            }
        }
    }
    println!("{n} collars");
    assert_eq!(n, 180);
}

/// A sleeve as thick as the wall and more plugs the stretch it covers; what is taken and what is left add up. Its rims cross both mouths.
#[test]
fn a_sleeve_across_both_mouths() {
    for lean in LEANS {
        let up = lean.to_radians();
        let h = difference(&round(B, R, 0.0, 80.0, 0.0), &drill(20.0, 1.0, up), T).unwrap();
        let bare = volume(&h).unwrap();
        let (_, top) = mouth(&h, B);
        let (low, _) = mouth(&h, R);
        for z in [top - 1.0, low + 1.0] {
            let s = round(B, 32.0, z - 9.0, z, 0.7);
            let (both, kept, left) = (union(&h, &s, T).unwrap(), intersection(&h, &s, T).unwrap(), difference(&h, &s, T).unwrap());
            let (k, l) = (volume(&kept).unwrap(), volume(&left).unwrap());
            let what = format!("lean {lean}, sleeve up to {z:.3}");
            check(&format!("{what}, joined"), &both, bare + wall(B, 32.0) * 9.0 - k);
            check(&format!("{what}, what both hold"), &kept, k);
            check(&format!("{what}, taken away"), &left, bare - k);
            assert!((k + l - bare).abs() <= 1e-12 * bare, "{what}: {k} and {l} of {bare}");
        }
    }
}

/// The pipe sawn square through the mouth: both pieces, and the lower one by its own sum: a line of the hole is in it as far as the saw.
#[test]
fn a_pipe_sawn_square_through_the_mouth() {
    for lean in LEANS {
        let up = lean.to_radians();
        let h = difference(&round(B, R, 0.0, 80.0, 0.0), &drill(20.0, 1.0, up), T).unwrap();
        let bare = volume(&h).unwrap();
        let (lo, hi) = mouth(&h, R);
        for part in [0.2, 0.5, 0.9] {
            let z = lo + (hi - lo) * part;
            let above = round(0.0, 40.0, z, 90.0, 0.3);
            let (low, high) = (difference(&h, &above, T).unwrap(), intersection(&h, &above, T).unwrap());
            let what = format!("lean {lean}, sawn at {z:.3}");
            let (vl, vh) = (volume(&low).unwrap(), volume(&high).unwrap());
            check(&what, &low, vl);
            check(&what, &high, vh);
            assert!((vl + vh - bare).abs() <= 1e-12 * bare, "{what}: {vl} and {vh} of {bare}");
            // 400 by 400 lines over the hole's round, each cut at the saw: good to a few in 1e5 of the pipe.
            let (n, mut gone) = (400, 0.0);
            for i in 0..n {
                let q = HOLE * (i as f64 + 0.5) / n as f64;
                for j in 0..n {
                    let t = TAU * (j as f64 + 0.5) / n as f64;
                    // Across the hole: h beside the pipe's axis, k up the lean.
                    let (h, k) = (q * t.cos(), q * t.sin());
                    let along = |r: f64| (((r * r - h * h).sqrt() + k * up.sin()) / up.cos()).max(0.0);
                    let stop = (z - 20.0 - k * up.cos()) / up.sin();
                    gone += (along(R).min(stop) - along(B).min(stop)).max(0.0) * q * (HOLE / n as f64) * (TAU / n as f64);
                }
            }
            assert!((vl - (wall(B, R) * z - gone)).abs() <= 5e-6 * bare, "{what}: {vl} vs {}", wall(B, R) * z - gone);
        }
    }
}

/// A rim that only touches the mouth is refused; a hundredth of a millimetre either way, and a ten thousandth, it builds, crossing it or
/// clear of it. A hair under the top, the rim's arc and the mouth's are each one straight piece between the same two corners, and were one edge
/// of the mesh with four triangles on it, for a hole square to the wall too (src/tess.rs `part_twins`).
#[test]
fn a_rim_that_only_touches() {
    for lean in [0.0f64, 10.0, 30.0, 60.0] {
        let up = lean.to_radians();
        let h = difference(&round(B, R, 0.0, 80.0, 0.0), &drill(20.0, 1.0, up), T).unwrap();
        let bare = volume(&h).unwrap();
        let (lo, hi) = mouth(&h, R);
        for (z, way) in [(lo, -1.0), (hi, 1.0)] {
            for off in [0.0, 3e-7, -3e-7] {
                let r = union(&h, &round(R, 32.0, z + off - if way > 0.0 { 30.0 } else { 5.0 }, z + off, 0.7), T);
                assert!(matches!(r, Err(Refusal::Contact { .. })), "lean {lean}, {z} and {off:e}: {:?}", r.map(|b| volume(&b)));
            }
            for off in [1e-2, 1e-4, -1e-4, -1e-2] {
                let c = round(R, 32.0, z + off - 5.0, z + off, 0.7);
                check(&format!("lean {lean}, {off:e} off"), &union(&h, &c, T).unwrap_or_else(|e| panic!("lean {lean}, {z} and {off:e}: {e:?}")), bare + wall(R, 32.0) * 5.0);
            }
        }
    }
}
