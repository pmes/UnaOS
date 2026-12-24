// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The bodies and sums of tests/ball_cut.rs, tests/ball_root.rs and tests/ball_on_ball.rs: a barrel, a ball of radius R about the origin between two
//! flats square to z.
#![allow(dead_code)]

use brep_core::trim::is_cut;
use brep_core::*;
use core::f64::consts::{PI, TAU};
use sketch_core::{Edge, Loop};

pub const T: Tol = Tol::DEFAULT;
pub const R: f64 = 26.0;
pub const H: f64 = 20.0;

pub fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
pub fn circle(x: f64, y: f64, r: f64, start: f64) -> Loop {
    Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(x, y), radius: r, start, sweep: TAU }, src: EntityId(7) }], area: PI * r * r }
}
pub fn poly(q: &[(f64, f64)]) -> Loop {
    let q: Vec<Vec2> = q.iter().map(|p| Vec2::new(p.0, p.1)).collect();
    let n = q.len();
    let area = (0..n).map(|i| q[i].cross(q[(i + 1) % n])).sum::<f64>() * 0.5;
    Loop { edges: (0..n).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % n], src: EntityId(i as u32) }).collect(), area }
}
/// A round bar of radius r from `o` along `d` for `l`, its seam turned by `start`.
pub fn bar(o: Vec3, d: Vec3, r: f64, l: f64, start: f64) -> Brep {
    let d = d.normalize().unwrap();
    let hint = if d.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    extrude(&Profile { outer: circle(0.0, 0.0, r, start), holes: vec![] }, &Frame::new(o, d, hint).unwrap(), d, l, T).unwrap()
}
/// The half space past `o` along `n`, as a box big enough.
pub fn half(o: Vec3, n: Vec3) -> Brep {
    let n = n.normalize().unwrap();
    let hint = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    extrude(&Profile { outer: poly(&[(-90.0, -80.0), (85.0, -80.0), (85.0, 95.0), (-90.0, 95.0)]), holes: vec![] }, &Frame::new(o, n, hint).unwrap(), n, 90.0, T).unwrap()
}
/// The barrel between z = lo and z = hi, turned about z from the direction `u` of the x axis.
pub fn barrel(lo: f64, hi: f64, u: f64) -> Brep {
    let rho = |z: f64| (R * R - z * z).sqrt();
    let (a, b) = (lo.atan2(rho(lo)), hi.atan2(rho(hi)));
    let edges = vec![
        Edge::Line { from: Vec2::new(0.0, lo), to: Vec2::new(rho(lo), lo), src: EntityId(1) },
        Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: R, start: a, sweep: b - a }, src: EntityId(2) },
        Edge::Line { from: Vec2::new(rho(hi), hi), to: Vec2::new(0.0, hi), src: EntityId(3) },
        Edge::Line { from: Vec2::new(0.0, hi), to: Vec2::new(0.0, lo), src: EntityId(4) },
    ];
    // Half the loop's signed double area is not read by `revolve`; its sign is.
    let f = Frame { o: Vec3::ZERO, x: v(u.cos(), u.sin(), 0.0), y: Vec3::Z, z: v(u.cos(), u.sin(), 0.0).cross(Vec3::Z) };
    revolve(&Profile { outer: Loop { edges, area: 1.0 }, holes: vec![] }, &f, Vec2::ZERO, Vec2::new(0.0, 1.0), TAU, T).unwrap()
}
/// A ball's cap of height h; a segment between z = lo and hi.
pub fn cap(h: f64) -> f64 {
    PI * h * h * (3.0 * R - h) / 3.0
}
pub fn segment(lo: f64, hi: f64) -> f64 {
    PI * (R * R * (hi - lo) - (hi.powi(3) - lo.powi(3)) / 3.0)
}
/// What a hole of radius a right through the middle takes: a bar and two caps.
pub fn through(a: f64) -> f64 {
    let c = (R * R - a * a).sqrt();
    4.0 * PI / 3.0 * (R.powi(3) - c.powi(3))
}
pub fn near(got: f64, want: f64, of: f64, what: &str) {
    assert!((got - want).abs() <= of * want.abs(), "{what}: {got} against {want}, {:e} of it", (got - want) / want);
}
pub fn cut_balls(b: &Brep) -> usize {
    (0..b.faces.len()).filter(|&i| b.faces[i].surface.kind() == SurfaceKind::Sphere && is_cut(b, i as u32)).count()
}
/// Closed, right way out, within its chord of the volume, no triangle turned over: at 0.3 and 0.05 mm.
pub fn meshes(b: &Brep, what: &str) {
    let vol = volume(b).unwrap();
    for chord in [0.3, 0.05] {
        let t = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}"));
        let m = &t.mesh;
        let got = m.volume(T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}"));
        assert!(mesh_core::HalfEdge::build(m).is_ok_and(|h| h.boundary_loops().is_empty()), "{what} at {chord}: open");
        assert!((got - vol).abs() <= chord * area(b).unwrap(), "{what} at {chord}: {} against {vol}", got);
        for (n, q) in m.triangles.iter().enumerate() {
            let p = q.map(|i| m.positions[i as usize]);
            let w = (p[1] - p[0]).cross(p[2] - p[0]);
            assert!(w.mag() > 0.0, "{what} at {chord}: triangle {n} of no area");
            let f = b.faces.iter().find(|f| f.id == t.face_of[n]).unwrap();
            let c = (p[0] + p[1] + p[2]) / 3.0;
            assert!(f.surface.distance(c) <= chord, "{what} at {chord}: triangle {n} off its face");
            if let Surface::Sphere { f: g, .. } = f.surface {
                let out = (c - g.o) * if f.reversed { -1.0 } else { 1.0 };
                assert!(w.dot(out) > 0.0, "{what} at {chord}: triangle {n} turned over");
            }
        }
    }
}
/// The ball from the flat z = lo up to its pole, turned about z from the direction `u`.
pub fn dome(lo: f64, u: f64) -> Brep {
    let rho = (R * R - lo * lo).sqrt();
    let a = lo.atan2(rho);
    let edges = vec![
        Edge::Line { from: Vec2::new(0.0, lo), to: Vec2::new(rho, lo), src: EntityId(1) },
        Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: R, start: a, sweep: PI / 2.0 - a }, src: EntityId(2) },
        Edge::Line { from: Vec2::new(0.0, R), to: Vec2::new(0.0, lo), src: EntityId(4) },
    ];
    let x = v(u.cos(), u.sin(), 0.0);
    revolve(&Profile { outer: Loop { edges, area: 1.0 }, holes: vec![] }, &Frame { o: Vec3::ZERO, x, y: Vec3::Z, z: x.cross(Vec3::Z) }, Vec2::ZERO, Vec2::new(0.0, 1.0), TAU, T).unwrap()
}
/// The whole ball, its poles on z.
pub fn whole() -> Brep {
    primitives::sphere(R, T).unwrap()
}
pub const BALL: f64 = 4.0 / 3.0 * PI * R * R * R;
/// What a round of radius s whose line is parallel to z, l off it, takes from the ball above z = lo: its angle at each distance from z by the height there,
/// summed on each stretch between the places where either changes its form, by steps that crowd to the stretch's ends (tanh-sinh), where the roots are.
pub fn scallop(l: f64, s: f64, lo: f64) -> f64 {
    let f = |rho: f64| {
        let open = ((rho * rho + l * l - s * s) / (2.0 * rho * l).max(1e-300)).clamp(-1.0, 1.0).acos();
        let h = (R * R - rho * rho).max(0.0).sqrt();
        2.0 * open * rho * (h + h.min(-lo))
    };
    let foot = (R * R - lo * lo).max(0.0).sqrt();
    let mut at: Vec<f64> = [0.0, (l - s).abs(), foot, l + s, R].into_iter().filter(|&x| x <= R && x <= l + s && (l < s || x >= l - s)).collect();
    at.sort_by(f64::total_cmp);
    at.windows(2).filter(|w| w[1] > w[0]).map(|w| {
        let (m, h) = ((w[0] + w[1]) * 0.5, (w[1] - w[0]) * 0.5);
        (-120..=120).map(|i| i as f64 / 32.0).map(|t| {
            let u = PI / 2.0 * t.sinh();
            f(m + h * u.tanh()) * h * PI / 2.0 * t.cosh() / u.cosh().powi(2) / 32.0
        }).sum::<f64>()
    }).sum()
}
