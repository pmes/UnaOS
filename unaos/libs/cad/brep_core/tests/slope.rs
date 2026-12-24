// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-SLOPE (LEDGER SR1626): a flat sloped across a round face, each case against its closed form to 1e-12 of the body, valid and
//! watertight at three chords, at several seams: the mitred rod and tube (area times mean height), the cylindrical wedge (ungula),
//! a chisel tip whose two ellipses cross, a rib running up to a boss and a ring of them, a later flat and a later bore across the
//! new edge; the curve itself read on its cylinder; and what is still refused.

use brep_core::section::{Oval, Section};
use brep_core::{Brep, Curve, Frame, Refusal, Surface, Tol, Vec2, Vec3, difference, extrude, fillet, intersection, pattern, revolve, shell, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// A tube about z from z 0 to `h`, radii `ri` (0: a rod) and `r`, its seam at `seam`.
fn tube(ri: f64, r: f64, h: f64, seam: f64) -> Brep {
    let e = Vec3::new(seam.cos(), seam.sin(), 0.0);
    let f = Frame::new(Vec3::ZERO, e.cross(Vec3::Z), e).unwrap();
    revolve(&poly(&[(ri, 0.0), (r, 0.0), (r, h), (ri, h)]), &f, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// The outline (x, z) drawn in y = 0, turned by `az` about z, thick from y -`w` to `w`.
fn slab(q: &[(f64, f64)], w: f64, az: f64) -> Brep {
    let x = Vec3::new(az.cos(), az.sin(), 0.0);
    let back = x.cross(Vec3::Z); // -y turned
    extrude(&poly(q), &Frame::new(back * w, back, x).unwrap(), -back, 2.0 * w, T).unwrap()
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    println!("{what}: {got} want {want}");
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap().mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
        // No triangle leaves the body by more than the chord, so the mesh's volume is within the surface times it.
        assert!((m.volume(T).unwrap() - want).abs() <= brep_core::area(b).unwrap() * chord, "{what}: the mesh is the body at {chord}");
    }
}

const SEAMS: [f64; 4] = [0.0, 0.7, 2.0, PI];

#[test]
fn the_ellipse_is_read_on_its_cylinder_exactly() {
    // Leaning 35 degrees across a cylinder r 12 whose frame is turned and runs either way.
    let (th, r) = (35f64.to_radians(), 12.0);
    let n = Vec3::new(-th.sin(), 0.0, th.cos());
    let f = Frame::new(Vec3::new(0.0, 0.0, 20.0), n, Vec3::new(th.cos(), 0.0, th.sin())).unwrap();
    let c = Curve::Ellipse { f, a: r / th.cos(), b: r };
    let s = Section::of(&c).unwrap();
    for z in [1.0, -1.0] {
        let g = Frame::new(Vec3::new(0.0, 0.0, 3.0), Vec3::Z * z, Vec3::new(0.6, 0.8, 0.0)).unwrap();
        let on = s.on(&g);
        for i in 0..24 {
            let t = i as f64 * 0.3 - 2.0;
            let (x, y, v) = g.local(c.point(t));
            assert!((x.hypot(y) - r).abs() < 1e-13 && (on.v(t) - v).abs() < 1e-13);
            let (x0, y0, _) = g.local(c.point(-2.0));
            let turned = (y.atan2(x) - y0.atan2(x0) - on.du(-2.0, t)).rem_euclid(TAU);
            assert!(turned.min(TAU - turned) < 1e-12, "u at {t}");
            assert!((s.param(c.point(t)) - t.rem_euclid(TAU)).abs() < 1e-12);
            // Where the curve is at that angle it is found again, once.
            let hits = on.cross_u(-2.0, -2.0 + TAU, y.atan2(x));
            assert!(hits.len() == 1 && (hits[0].1 - v).abs() < 1e-11, "{hits:?} {v}");
        }
        let (lo, hi) = on.v_range(-1.0, 1.0);
        let mid = 17.0 * z;
        let tip = mid + r * th.tan() * z;
        let end = mid + r * th.tan() * 1f64.cos() * z;
        assert!((lo - tip.min(end)).abs() < 1e-12 && (hi - tip.max(end)).abs() < 1e-12);
    }
    let o = Oval { f, a: r / th.cos(), b: r };
    assert!((o.dist(c.point(0.4) + n * 0.25) - 0.25).abs() < 1e-12);
    assert!((o.arc_dist(0.0, 1.0, c.point(2.0)) - c.point(1.0).dist(c.point(2.0))).abs() < 1e-12);
}

#[test]
fn a_mitred_rod_and_tube_are_area_times_mean_height() {
    for deg in [3.0f64, 30.0, 45.0, 72.0] {
        let m = deg.to_radians().tan();
        for (i, seam) in SEAMS.into_iter().enumerate() {
            let az = i as f64 * 1.1;
            // Below the plane z = 60 + m x' (x' along az), cut away what is above.
            let top = 60.0 + 14.0 * m;
            let cut = slab(&[(-14.0, 60.0 - 14.0 * m), (14.0, top), (14.0, top + 40.0), (-14.0, top + 40.0)], 14.0, az);
            check(&format!("rod {deg}, seam {seam}"), &difference(&tube(0.0, 12.0, top + 20.0, seam), &cut, T).unwrap(), PI * 144.0 * 60.0);
            let b = difference(&tube(9.0, 12.0, top + 20.0, seam), &cut, T).unwrap();
            check(&format!("tube {deg}, seam {seam}"), &b, PI * 63.0 * 60.0);
            assert_eq!(b.faces.len(), 4);
            // Bored after the mitre: the bore meets the slope, its wall seen from inside.
            let bored = difference(&difference(&tube(0.0, 12.0, top + 20.0, seam), &cut, T).unwrap(), &tube(0.0, 9.0, top + 20.0, 1.0), T).unwrap();
            check(&format!("bored after {deg}, seam {seam}"), &bored, PI * 63.0 * 60.0);
        }
    }
}

/// tan th (2/3 (r^2 - c^2)^(3/2) - c segment(c)): the wedge between the floor and a plane rising from the chord x = c.
fn ungula(r: f64, c: f64, m: f64) -> f64 {
    let s = (r * r - c * c).sqrt();
    m * (2.0 / 3.0 * s * s * s - c * (r * r * (c / r).acos() - c * s))
}

#[test]
fn a_cylindrical_wedge_is_the_ungula() {
    let r = 10.0f64;
    for deg in [10.0f64, 45.0, 70.0] {
        let m = deg.to_radians().tan();
        for (i, c) in [-7.0f64, -2.5, 0.0, 4.0, 9.0].into_iter().enumerate() {
            let (seam, az) = (SEAMS[i % 4], 0.4 * i as f64);
            let rod = tube(0.0, r, m * 25.0 + 5.0, seam);
            let under = slab(&[(c, 0.0), (12.0, 0.0), (12.0, m * (12.0 - c))], 12.0, az);
            let v = ungula(r, c, m);
            check(&format!("wedge {deg} from {c}"), &intersection(&rod, &under, T).unwrap(), v);
            check(&format!("the rod without it {deg} from {c}"), &difference(&rod, &under, T).unwrap(), PI * r * r * (m * 25.0 + 5.0) - v);
        }
    }
}

#[test]
fn a_chisel_tip_and_a_flat_cross_the_ellipse() {
    let (r, h, m) = (10.0f64, 40.0f64, 0.8f64);
    // Under z = h - m |x|: two ellipses meeting on the ridge.
    let above = |s: f64, az: f64| slab(&if s > 0.0 { [(0.0, h), (12.0, h - 12.0 * m), (12.0, h + 9.0), (0.0, h + 9.0)] } else { [(-12.0, h - 12.0 * m), (0.0, h), (0.0, h + 9.0), (-12.0, h + 9.0)] }, 12.0, az);
    for seam in SEAMS {
        let one = difference(&tube(0.0, r, h + 5.0, seam), &above(1.0, 0.3), T).unwrap();
        let tip = difference(&one, &above(-1.0, 0.3), T).unwrap();
        check(&format!("chisel, seam {seam}"), &tip, PI * r * r * h - m * 4.0 / 3.0 * r * r * r);
        // A flat along the rod through the tip, square to the ridge: x' > 6 goes; its wedge and segment by integral.
        let flat = slab(&[(6.0, -1.0), (12.0, -1.0), (12.0, h + 9.0), (6.0, h + 9.0)], 12.0, 0.3);
        let seg = r * r * (0.6f64).acos() - 6.0 * 8.0;
        let gone = h * seg - m * 2.0 / 3.0 * 512.0;
        check(&format!("chisel with a flat, seam {seam}"), &difference(&tip, &flat, T).unwrap(), PI * r * r * h - m * 4.0 / 3.0 * r * r * r - gone);
    }
}

/// A rib `2 w` thick from a boss R out to x = e, its top falling from z = a at the axis by m each mm, its foot at z = 0.
fn rib(rr: f64, w: f64, e: f64, a: f64, m: f64) -> f64 {
    let s = w * (rr * rr - w * w).sqrt() + rr * rr * (w / rr).asin();
    2.0 * w * a * e - a * s - m * (2.0 * w * e * e - (2.0 * w * rr * rr - 2.0 * w * w * w / 3.0)) / 2.0
}

#[test]
fn a_rib_runs_up_to_a_boss_and_goes_round_it() {
    let (rr, w, e, a, m) = (15.0f64, 2.5f64, 30.0f64, 34.0f64, 0.9f64);
    let boss = |seam: f64| tube(8.0, rr, 40.0, seam);
    let one = |az: f64, from: f64| slab(&[(from, 0.0), (e, 0.0), (e, a - m * e), (from, a - m * from)], w, az);
    let base = PI * (rr * rr - 64.0) * 40.0;
    for (i, seam) in SEAMS.into_iter().enumerate() {
        // The rib's own back stands anywhere in the wall.
        let b = union(&boss(seam), &one(0.9 * i as f64, 10.0 + i as f64), T).unwrap();
        check(&format!("a rib, seam {seam}"), &b, base + rib(rr, w, e, a, m));
        assert_eq!(b.faces.iter().filter(|f| matches!(f.surface, Surface::Cylinder { r, .. } if r == rr)).count(), 1, "the boss stays one face");
    }
    let tool = one(0.0, 11.0);
    let first = union(&boss(0.7), &tool, T).unwrap();
    let four = brep_core::Layout::Circular { axis_o: Vec3::ZERO, axis_d: Vec3::Z, step: brep_core::Step::Full, count: 4 };
    let all = pattern(&first, &tool, brep_core::Op::Union, &four, 1, T).unwrap().brep;
    check("four ribs", &all, base + 4.0 * rib(rr, w, e, a, m));
}

#[test]
fn what_a_sloped_edge_still_refuses() {
    let rod = tube(0.0, 12.0, 80.0, 0.7);
    let cut = slab(&[(-14.0, 46.0), (14.0, 74.0), (14.0, 99.0), (-14.0, 99.0)], 14.0, 0.0);
    let b = difference(&rod, &cut, T).unwrap();
    let e = b.edges.iter().find(|e| matches!(e.curve, Curve::Ellipse { .. })).unwrap().id;
    let said = |r: Result<Brep, Refusal>| if let Some(Refusal::Unsupported(s)) = r.err() { s } else { "" };
    // Old -> new (SADDLE-ROUND, SR1817): `FILLET_CUT`, which blamed a keyway or a slot; there is none, and an ellipse is neither straight nor round.
    assert_eq!(said(fillet(&b, &[e], 1.0, T)), brep_core::fillet::EDGE_BENDS);
    assert!(said(shell(&b, b.faces[0].id, 1.0, T)).starts_with("shell of a body with a cut cylinder face"));
    // A cross hole whose wall runs into the sloped edge; and one clear of it, which builds.
    let across = |z: f64| {
        let f = Frame::new(Vec3::new(-20.0, 0.0, z), Vec3::Y, Vec3::X).unwrap();
        revolve(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 3.0), (0.0, 3.0)]), &f, Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), TAU, T).unwrap()
    };
    // Old -> new (EQUAL-ROUNDS, SR1816): it was refused `SLOPE_NEAR`; where an ellipse's edge meets a round is known now. Along the hole, from the
    // slope z = 60 + x or the shaft, whichever it comes to first, to the shaft's far side.
    let c = difference(&b, &across(49.0), T).unwrap();
    validate(&c, T).unwrap();
    let n = 4000;
    let want: f64 = (0..n)
        .map(|i| {
            let t = PI * ((i as f64 + 0.5) / n as f64 - 0.5);
            let (y, half) = (3.0 * t.sin(), 3.0 * t.cos());
            let r = (144.0 - y * y).sqrt();
            // Over z in 49 -+ half: r + min(r, 60 - z).
            let from = (60.0 - r).clamp(49.0 - half, 49.0 + half);
            let short = |a: f64, b: f64| (60.0 - (a + b) * 0.5) * (b - a);
            (2.0 * half * r + r * (from - 49.0 + half) + short(from, 49.0 + half)) * half
        })
        .sum::<f64>()
        * PI
        / n as f64;
    let got = volume(&b).unwrap() - volume(&c).unwrap();
    assert!((got - want).abs() < 1e-8, "{got} and {want}"); // its own step error 1e-10; of the hole 640.114, counted 640.112
    assert_eq!(tessellate(&c, 0.05, T).unwrap().mesh.boundary_loops().unwrap().len(), 0);
    validate(&difference(&b, &across(20.0), T).unwrap(), T).unwrap();
}
