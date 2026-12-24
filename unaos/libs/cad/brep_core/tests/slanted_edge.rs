// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SLANTED-MOUTH-RIM, the second form (LEDGER SR1811): a hole drilled at a slant across a shaft's end edge, or across a step's. The metal the
//! drill takes is measured apart, line by line along the drill: each line is in the round for a stretch and under the end for a stretch.

use brep_core::{Arc2, Brep, Frame, Refusal, Tol, Vec2, Vec3, difference, extrude, intersection, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;
const R: f64 = 12.0;
const H: f64 = 40.0;

fn disc(r: f64) -> Profile {
    Profile { outer: Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: 0.0, sweep: TAU }, src: EntityId(0) }], area: PI * r * r }, holes: vec![] }
}

/// A rod from `o` along `d`, its seam towards `x`.
fn rod(r: f64, o: Vec3, d: Vec3, x: Vec3, len: f64) -> Brep {
    let f = Frame::new(o, d, x).unwrap();
    extrude(&disc(r), &f, f.z, len, T).unwrap()
}

/// What a drill of radius `r` along unit `d` through `p` takes of the shaft R by H standing on z 0, by n rings of 4 n lines.
fn taken(r: f64, p: Vec3, d: Vec3, n: usize) -> f64 {
    let x = d.cross(Vec3::X).normalize_or(Vec3::Y);
    let y = d.cross(x);
    let mut sum = 0.0;
    for i in 0..n {
        let q = r * (i as f64 + 0.5) / n as f64;
        for j in 0..4 * n {
            let t = TAU * (j as f64 + 0.5) / (4 * n) as f64;
            let o = p + x * (q * t.cos()) + y * (q * t.sin());
            // In the round: |o + s d| <= R across z; under the end and over the foot.
            let (a, b, c) = (d.x * d.x + d.y * d.y, o.x * d.x + o.y * d.y, o.x * o.x + o.y * o.y - R * R);
            let disc = b * b - a * c;
            if disc <= 0.0 { continue; }
            let (mut lo, mut hi) = ((-b - disc.sqrt()) / a, (-b + disc.sqrt()) / a);
            let (z0, z1) = (-o.z / d.z, (H - o.z) / d.z);
            lo = lo.max(z0.min(z1));
            hi = hi.min(z0.max(z1));
            sum += (hi - lo).max(0.0) * q * (r / n as f64) * (TAU / (4 * n) as f64);
        }
    }
    sum
}

trait Unit { fn normalize_or(self, o: Vec3) -> Vec3; }
impl Unit for Vec3 { fn normalize_or(self, o: Vec3) -> Vec3 { let m = self.mag(); if m > 1e-6 { self / m } else { o } } }

fn sound(what: &str, b: &Brep) -> f64 {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let v = volume(b).unwrap();
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what}: {e:?}")).mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
        assert!((m.volume(T).unwrap() - v).abs() <= brep_core::area(b).unwrap() * chord, "{what}: the mesh is the body at {chord}");
    }
    v
}

/// Holes through the end edge at three slants, near the axis and beside it, the shaft's seam and the drill's at three turns.
#[test]
fn a_slanted_hole_across_the_end_edge() {
    let whole = PI * R * R * H;
    let (mut n, mut worst) = (0, 0.0f64);
    for lean in [20.0f64, 45.0, 70.0] {
        for beside in [0.0, 2.0, 7.0] {
            for r in [1.5, 3.0] {
                for turn in [0.0f64, 0.4, 2.0] {
                    // Through a point of the end edge, out and up.
                    let up = lean.to_radians();
                    let (c, s) = (turn.cos(), turn.sin());
                    let to = |x: f64, y: f64, z: f64| Vec3::new(x * c - y * s, x * s + y * c, z);
                    let edge = to((R * R - beside * beside).sqrt(), beside, H);
                    let d = to(up.cos(), 0.0, up.sin());
                    let what = format!("lean {lean}, {beside} beside, r {r}, turn {turn}");
                    let shaft = rod(R, Vec3::ZERO, Vec3::Z, Vec3::X, H);
                    let drill = rod(r, edge - d * 90.0, d, to(0.0, 1.0, 0.0), 180.0);
                    let cut = difference(&shaft, &drill, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                    let core = intersection(&shaft, &drill, T).unwrap_or_else(|e| panic!("{what}, the core: {e:?}"));
                    let (vc, vk) = (sound(&what, &cut), sound(&what, &core));
                    assert!((vc + vk - whole).abs() <= 1e-12 * whole, "{what}: {vc} and {vk} of {whole}");
                    let want = taken(r, edge, d, 300);
                    worst = worst.max((vk - want).abs() / want);
                    assert!((vk - want).abs() <= 2e-4 * want, "{what}: {vk} vs {want}");
                    let both = union(&shaft, &drill, T).unwrap_or_else(|e| panic!("{what}, joined: {e:?}"));
                    let v = sound(&what, &both);
                    assert!((v - (PI * r * r * 180.0 + vc)).abs() <= 1e-12 * whole, "{what}, joined");
                    n += 1;
                }
            }
        }
    }
    println!("{n} holes, {worst:.1e} at worst against the lines");
    assert_eq!(n, 54);
}

/// One that only touches the end edge from below is refused; clear of it by a ten thousandth, or through it by one, it builds.
#[test]
fn one_that_only_touches_the_edge() {
    let up = 30f64.to_radians();
    let shaft = rod(R, Vec3::ZERO, Vec3::Z, Vec3::X, H);
    let whole = PI * R * R * H;
    // The drill's highest line leaves the round at z = H + off.
    let drill = |off: f64| {
        let d = Vec3::new(up.cos(), 0.0, up.sin());
        rod(2.0, Vec3::new(R, 0.0, H + off - 2.0 / up.cos()) - d * 90.0, d, Vec3::Y, 180.0)
    };
    for off in [0.0, 2e-7, -2e-7] {
        let r = difference(&shaft, &drill(off), T);
        let r = r.map(|b| volume(&b).unwrap()).unwrap_err();
        assert!(matches!(r, Refusal::Contact { .. } | Refusal::Unsupported(_)), "{off:e}: {r:?}");
        let said = r.words();
        println!("{off:e}: {said}");
        assert!(said.contains("; move one of ") && said.contains("a little") && !["{", "::", "Id(", "oblique"].iter().any(|x| said.contains(x)), "{said}");
    }
    for off in [-1e-2, -1e-4, 1e-4, 1e-2] {
        let (c, k) = (difference(&shaft, &drill(off), T).unwrap_or_else(|e| panic!("{off:e}: {e:?}")), intersection(&shaft, &drill(off), T).unwrap());
        assert!((sound(&format!("{off:e}"), &c) + sound(&format!("{off:e}"), &k) - whole).abs() <= 1e-12 * whole, "{off:e}");
    }
}

/// The same edge chamfered first: the drill goes through the taper too, and through both its rims. Its core against the lines, less what each
/// line has in the ring the chamfer took: a line's stretch where it is farther from the axis than R - 2 + (H - z), by 4,000 steps.
/// Rounded first it is refused, in a sentence that says what to do.
#[test]
fn a_chamfered_edge_and_a_rounded_one() {
    let shaft = rod(R, Vec3::ZERO, Vec3::Z, Vec3::X, H);
    let edge = shaft.edges.iter().find(|e| matches!(e.curve, brep_core::Curve::Circle { f, .. } if f.o.z > 1.0)).unwrap().id;
    let eased = brep_core::chamfer(&shaft, &[edge], 2.0, 2.0, T).unwrap();
    let whole = volume(&eased).unwrap();
    for lean in [30f64, 60.0, 75.0] {
        let up = lean.to_radians();
        let d = Vec3::new(up.cos(), 0.0, up.sin());
        let p = Vec3::new(R - 1.0, 0.0, H - 1.0);
        let drill = rod(2.0, p - d * 60.0, d, Vec3::Y, 120.0);
        let (cut, core) = (difference(&eased, &drill, T).unwrap(), intersection(&eased, &drill, T).unwrap());
        let (vc, vk) = (sound(&format!("{lean}, cut"), &cut), sound(&format!("{lean}, core"), &core));
        assert!((vc + vk - whole).abs() <= 1e-12 * whole, "{lean}: {vc} and {vk} of {whole}");
        let (x, y, n) = (Vec3::Y, d.cross(Vec3::Y), 40);
        let mut want = 0.0;
        for i in 0..n {
            let q = 2.0 * (i as f64 + 0.5) / n as f64;
            for j in 0..4 * n {
                let t = TAU * (j as f64 + 0.5) / (4 * n) as f64;
                let o = p + x * (q * t.cos()) + y * (q * t.sin());
                let m = 4000;
                let inside = (0..m).filter(|k| {
                    let s = o + d * (-60.0 + 120.0 * (*k as f64 + 0.5) / m as f64);
                    let rho = s.x.hypot(s.y);
                    s.z > 0.0 && s.z < H && rho < R && rho < R - 2.0 + (H - s.z)
                }).count();
                want += inside as f64 * 120.0 / m as f64 * q * (2.0 / n as f64) * (TAU / (4 * n) as f64);
            }
        }
        assert!((vk - want).abs() <= 1e-3 * want, "{lean}: {vk} vs {want}");
    }
    let round = brep_core::fillet(&shaft, &[edge], 2.0, T).unwrap();
    let d = Vec3::new(0.5, 0.0, 0.75f64.sqrt());
    // Old -> new (SLANTED-ROUND, SR1813): the rounded one was refused, "runs at a slant across a rounded edge ..". What is left and what comes off are the
    // shaft (tests/lean.rs has the rulings).
    let drill = rod(2.0, Vec3::new(R, 0.0, H) - d * 60.0, d, Vec3::Y, 120.0);
    let (rest, gone) = (difference(&round, &drill, T).unwrap(), brep_core::intersection(&round, &drill, T).unwrap());
    let v = volume(&round).unwrap();
    assert!((volume(&rest).unwrap() + volume(&gone).unwrap() - v).abs() <= 1e-12 * v);
}
