// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ROOT-ON-BALL (LEDGER SR1932): the root of a neck on a ball, its rim whole or in pieces (SEAM-SPLIT-RIM, SR1931), or a hole's mouth, is rounded. Every figure is held to an integral over the corner's own half-plane.

#[path = "common/ball.rs"]
mod ball;

use ball::*;
use brep_core::fillet::turn_of;
use brep_core::*;
use core::f64::consts::{FRAC_PI_2, PI};

/// The rim edges between a ball and a wall of radius a on the side `d` of the middle.
fn rim(b: &Brep, a: f64, d: Vec3) -> Vec<Id> {
    let d = d.normalize().unwrap();
    let on = |e: &Edge| matches!(&e.curve, Curve::Circle { f, r } if (r - a).abs() < 1e-9 && f.o.dist(d * (R * R - a * a).sqrt()) < 1e-9);
    b.edges.iter().filter(|e| on(e)).map(|e| e.id).collect()
}
/// The corner between a ball of radius R, a wall of radius a and a ball of radius r rolling round them, turned about the wall's line: the volume between
/// the blend and the big ball from the wall out to where the rolling ball touches it, all closed. `s` +1 at a root, -1 at a mouth.
fn corner(a: f64, r: f64, s: f64) -> f64 {
    let (m, far) = (a + r, R + s * r);
    let (h, q) = ((far * far - m * m).sqrt(), m * R / far);
    // The integrals of x sqrt(R^2 - x^2) and of x (h - s sqrt(r^2 - (x - m)^2)).
    let ball = |x: f64| -(R * R - x * x).powf(1.5) / 3.0;
    let roll = |x: f64| {
        let t = x - m;
        let w = (r * r - t * t).max(0.0).sqrt();
        h * x * x / 2.0 - s * (-w.powi(3) / 3.0 + m * (t * w + r * r * (t / r).clamp(-1.0, 1.0).asin()) / 2.0)
    };
    s * 2.0 * PI * ((roll(q) - roll(a)) - (ball(q) - ball(a)))
}
/// What makes it a rounding: along both rims of the blend the two faces look one way. The most they differ by, in radians.
fn turn_at_the_rims(b: &Brep) -> f64 {
    let out = |f: &Face, p: Vec3| {
        let (u, v) = f.surface.uv_raw(p);
        f.surface.normal(u, v).unwrap() * if f.reversed { -1.0 } else { 1.0 }
    };
    let (mut most, mut seen) = (0.0f64, 0);
    for (i, e) in b.edges.iter().enumerate() {
        let f: Vec<&Face> = b.coedges.iter().filter(|c| c.edge as usize == i).map(|c| &b.faces[b.loops[c.loop_ as usize].face as usize]).collect();
        if f[0].id == f[1].id || !f.iter().any(|f| f.surface.kind() == SurfaceKind::Torus) {
            continue;
        }
        for k in 0..24 {
            let p = e.curve.point(e.t0 + (e.t1 - e.t0) * k as f64 / 24.0);
            let (n, m) = (out(f[0], p), out(f[1], p));
            most = most.max(n.cross(m).mag().atan2(n.dot(m)));
            seen += 1;
        }
    }
    assert!(seen >= 48, "both rims asked");
    most
}
/// The angle the pins of [`turn_at_the_rims`] allow: a ten-millionth of a radian.
const SMOOTH: f64 = 1e-7;
/// No two triangles that share an edge lie folded back on each other within 2 mm of a blend's rims.
fn unfolded(b: &Brep, what: &str) {
    for chord in [0.3, 0.05] {
        let m = tessellate(b, chord, T).unwrap().mesh;
        let n: Vec<Vec3> = m.triangles.iter().map(|t| { let p = t.map(|i| m.positions[i as usize]); (p[1] - p[0]).cross(p[2] - p[0]).normalize().unwrap() }).collect();
        let mut at = std::collections::BTreeMap::new();
        for (i, t) in m.triangles.iter().enumerate() {
            for k in 0..3 {
                at.insert((t[k], t[(k + 1) % 3]), i);
            }
        }
        for (&(p, q), &i) in &at {
            let j = at[&(q, p)];
            assert!(n[i].dot(n[j]) > -0.5, "{what} at {chord}: folded at {:?}", m.positions[p as usize]);
        }
    }
}

#[test]
fn a_neck_s_root_is_rounded() {
    let ball = segment(-H, H);
    let mut most = 0.0f64;
    // The barrel's own seam under the neck, or clear of it; the neck square to the axis, or leaning.
    for (d, turn, parted) in [(Vec3::Y, FRAC_PI_2, true), (Vec3::Y, 0.0, false), (v(1.0, 0.0, 0.25), 0.0, true), (v(0.3, -1.0, -0.2), 0.0, false)] {
        for (a, l) in [(8.0, 40.0), (12.0, 36.0)] {
            for r in [0.5, 3.0] {
                let what = format!("a neck {a} along {d:?}, turned {turn}, rounded {r}");
                let b = union(&barrel(-H, H, turn), &bar(Vec3::ZERO, d, a, l, 0.3), T).unwrap();
                let e = rim(&b, a, d);
                // The ball's seam comes in at one place and goes out at another; the neck's own seam may stand at a third.
                assert_eq!(e.len() > 1, parted, "{what}: {}", e.len());
                assert_eq!(turn_of(&b, e[0], T).len(), if parted { e.len() } else { 0 }, "{what}");
                let got = fillet(&b, &e, r, T).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                let c = (R * R - a * a).sqrt();
                let want = ball + PI * a * a * (l - c) - cap(R - c) + corner(a, r, 1.0);
                near(volume(&got).unwrap(), want, 1e-12, &what);
                // One piece named rounds the whole: an edge is a whole edge to a person.
                assert_eq!(volume(&fillet(&b, &e[..1], r, T).unwrap()).unwrap(), volume(&got).unwrap(), "{what}, one piece");
                assert!(rim(&got, a, d).is_empty(), "{what}: the old edge is gone");
                assert_eq!(got.faces.iter().filter(|f| f.surface.kind() == SurfaceKind::Torus).count(), 1, "{what}: one blend");
                assert_eq!(got.faces.len(), b.faces.len() + 1, "{what}");
                validate(&got, T).unwrap();
                most = most.max(turn_at_the_rims(&got));
                meshes(&got, &what);
                unfolded(&got, &what);
            }
        }
    }
    println!("the faces turn by at most {most:e} at a root's rims");
    assert!(most <= SMOOTH, "{most:e}");
}

#[test]
fn a_hole_s_mouths_are_rounded() {
    let mut most = 0.0f64;
    for (d, turn) in [(Vec3::X, 0.0), (Vec3::X, 1.0), (v(1.0, 0.2, 0.3), 0.0)] {
        for (a, r) in [(6.0, 1.0), (9.0, 2.5)] {
            let what = format!("a hole {a} along {d:?}, turned {turn}, rounded {r}");
            let n = d.normalize().unwrap();
            let b = difference(&barrel(-H, H, turn), &bar(n * -40.0, d, a, 80.0, 0.7), T).unwrap();
            let one = segment(-H, H) - through(a);
            let (near_side, far_side) = (rim(&b, a, d), rim(&b, a, -d));
            let got = fillet(&b, &near_side, r, T).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            near(volume(&got).unwrap(), one - corner(a, r, -1.0), 1e-12, &what);
            let both: Vec<Id> = near_side.iter().chain(&far_side).copied().collect();
            let got = fillet(&b, &both, r, T).unwrap_or_else(|x| panic!("{what}, both: {x:?}"));
            near(volume(&got).unwrap(), one - 2.0 * corner(a, r, -1.0), 1e-12, &format!("{what}, both mouths"));
            most = most.max(turn_at_the_rims(&got));
            meshes(&got, &what);
            unfolded(&got, &what);
            let m = got.mirrored(&Plane::from_point_normal(v(1.0, 0.0, 2.0), v(1.0, 1.0, -0.4)).unwrap()).unwrap();
            near(volume(&m).unwrap(), volume(&got).unwrap(), 1e-13, &format!("{what}, mirrored"));
        }
    }
    println!("the faces turn by at most {most:e} at a mouth's rims");
    assert!(most <= SMOOTH, "{most:e}");
}

/// The largest rounding: of a root by the neck's length, of a mouth by the hole's depth. Just under it builds, just over it says the figure.
#[test]
fn the_largest_rounding_is_said() {
    let check = |b: &Brep, e: &[Id], max: f64, what: &str| {
        let under = fillet(b, e, max - 1e-3, T);
        assert!(under.is_ok(), "{what} under {max}: {under:?}");
        let over = fillet(b, e, max + 1e-6, T);
        match &over {
            Err(Refusal::RadiusTooLarge { max: m, .. }) => assert!((m - max).abs() < 1e-9, "{what}: {m} and {max}"),
            x => panic!("{what}: {x:?}"),
        }
        let said = over.unwrap_err().words();
        println!("{what}: {said}");
        assert_eq!(said, format!("the rounding or chamfer runs into another edge there; keep it under {} mm", (max * 1e3).floor() / 1e3));
    };
    // A neck of 8 to 28 from the middle: the rolling ball touches its end when (R + r)^2 - (a + r)^2 = 28^2.
    let b = union(&barrel(-H, H, 0.0), &bar(Vec3::ZERO, Vec3::Y, 8.0, 28.0, 0.0), T).unwrap();
    check(&b, &rim(&b, 8.0, Vec3::Y), (28.0f64.powi(2) / 18.0 - 34.0) / 2.0, "a short neck");
    // A blind hole of 5, its floor 20 from the middle: (R - r)^2 - (a + r)^2 = 20^2.
    let b = difference(&barrel(-H, H, 0.0), &bar(Vec3::Y * 20.0, Vec3::Y, 5.0, 20.0, 0.0), T).unwrap();
    check(&b, &rim(&b, 5.0, Vec3::Y), (21.0 - 400.0 / 31.0) / 2.0, "a shallow hole");
}

/// A wall whose line misses the ball's middle has no such rounding: joined so it is refused already; a body from elsewhere, whose wall stands a
/// little off, is refused here.
#[test]
fn a_wall_beside_the_middle_is_not_rounded() {
    let good = union(&barrel(-H, H, 0.0), &bar(Vec3::ZERO, Vec3::Y, 8.0, 40.0, 0.3), T).unwrap();
    let sine = (1.0 - 64.0 / (R * R)).sqrt();
    for (off, ok) in [(0.9e-9 * sine, true), (1.1e-9 * sine, false), (5e-7, false)] {
        let mut b = good.clone();
        for f in &mut b.faces {
            if let Surface::Cylinder { f, .. } = &mut f.surface {
                f.o = f.o + Vec3::Z * off;
            }
        }
        let got = fillet(&b, &rim(&b, 8.0, Vec3::Y), 2.0, T);
        if ok { assert!(got.is_ok(), "{off:e}: {got:?}") } else { assert_eq!(got, Err(Refusal::Unsupported(surface::NEARLY_MIDDLE)), "{off:e}") }
    }
    let beside = union(&barrel(-H, H, 0.0), &bar(Vec3::Z * 2.0, Vec3::Y, 8.0, 40.0, 0.3), T);
    assert!(beside.unwrap_err().words().contains("let its line run through the ball's middle"));
}

/// SEAM-SPLIT-RIM (SR1931): the other half of what one name may stand for: a rim whose pieces lie between different faces is not one edge.
#[test]
fn a_rim_between_different_faces_is_not_one_edge() {
    // One circle, but on a ball drawn as two bodies: a part of the rim is one's and a part the other's, and neither has a whole turn.
    let halves = union(&barrel(-H, 3.0, 0.0), &barrel(3.0, H, 0.0), T).unwrap();
    let parted = union(&halves, &bar(Vec3::ZERO, Vec3::Y, 8.0, 40.0, 0.3), T).unwrap();
    let e = rim(&parted, 8.0, Vec3::Y);
    assert!(e.len() > 1 && e.iter().all(|&i| turn_of(&parted, i, T).is_empty()), "{}", e.len());
}
