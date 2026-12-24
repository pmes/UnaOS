// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! HALF-ROUND-KEY (LEDGER SR1936): the same seat on a tapered shaft. Every figure is held to strips in two directions done apart from the program.

use brep_core::*;
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use sketch_core::{Edge, Loop};

const T: Tol = Tol::DEFAULT;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
fn disc(big: f64, h: f64, x0: f64, x1: f64, seam: f64) -> Brep {
    let edge = Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: big, start: seam, sweep: TAU }, src: EntityId(7) };
    extrude(&Profile { outer: Loop { edges: vec![edge], area: PI * big * big }, holes: vec![] }, &Frame::new(v(x0, h, 0.0), Vec3::X, Vec3::Y).unwrap(), Vec3::X, x1 - x0, T).unwrap()
}
/// A shaft along z from -20 to 20, its radius r + k z, its seam at `u`.
fn taper(r: f64, k: f64, u: f64) -> Brep {
    let q = [(0.0, -20.0), (r - 20.0 * k, -20.0), (r + 20.0 * k, 20.0), (0.0, 20.0)].map(|p| Vec2::new(p.0, p.1));
    let edges = (0..4).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(i as u32) }).collect();
    let x = v(u.cos(), u.sin(), 0.0);
    revolve(&Profile { outer: Loop { edges, area: 1.0 }, holes: vec![] }, &Frame { o: Vec3::ZERO, x, y: Vec3::Z, z: x.cross(Vec3::Z) }, Vec2::ZERO, Vec2::new(0.0, 1.0), TAU, T).unwrap()
}
fn whole(r: f64, k: f64) -> f64 {
    let (a, b) = (r - 20.0 * k, r + 20.0 * k);
    PI * 40.0 / 3.0 * (a * a + a * b + b * b)
}
/// The tanh-sinh sum of f from a to b.
fn sum(a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
    let (m, w) = ((a + b) * 0.5, (b - a) * 0.5);
    (-120..=120).map(|i| i as f64 / 32.0).map(|t| {
        let u = FRAC_PI_2 * t.sinh();
        f(m + w * u.tanh()) * w * FRAC_PI_2 * t.cosh() / u.cosh().powi(2) / 32.0
    }).sum()
}
/// What the disc takes: over x and then over z between the two places where the disc's round leaves the cone's, the height between them.
fn seat(r: f64, k: f64, big: f64, h: f64, x0: f64, x1: f64) -> f64 {
    sum(x0, x1, |x| {
        let up = |z: f64| ((r + k * z).powi(2) - x * x).sqrt() - (h - (big * big - z * z).max(0.0).sqrt());
        let end = |way: f64| {
            let (mut a, mut b) = (0.0, big);
            for _ in 0..80 {
                let m = (a + b) * 0.5;
                if up(way * m) > 0.0 { a = m } else { b = m }
            }
            way * a
        };
        sum(end(-1.0), end(1.0), up)
    })
}
fn near(got: f64, want: f64, of: f64, what: &str) {
    assert!((got - want).abs() <= of * want.abs(), "{what}: {got} against {want}, {:e} of it", (got - want) / want);
}
fn meshes(b: &Brep, what: &str) {
    for chord in [0.3, 0.05] {
        let t = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}"));
        assert!(mesh_core::HalfEdge::build(&t.mesh).is_ok_and(|h| h.boundary_loops().is_empty()), "{what} at {chord}: open");
        near(t.mesh.volume(T).unwrap(), volume(b).unwrap(), chord * area(b).unwrap() / volume(b).unwrap(), what);
        for (n, q) in t.mesh.triangles.iter().enumerate() {
            let p = q.map(|i| t.mesh.positions[i as usize]);
            let f = b.faces.iter().find(|f| f.id == t.face_of[n]).unwrap();
            assert!((p[1] - p[0]).cross(p[2] - p[0]).mag() > 0.0 && f.surface.distance((p[0] + p[1] + p[2]) / 3.0) <= chord, "{what} at {chord}: triangle {n}");
        }
    }
}

/// The drawn taper, 1 in 8 across, and others: the other way up, a slight one, a steep one, to one side, deep.
#[test]
fn a_seat_in_a_taper_builds() {
    for (what, r, k, big, h, x0, x1) in [
        ("as drawn", 8.75, -0.0625, 9.5, 12.75, -2.5, 2.5),
        ("the other way up", 8.75, 0.0625, 9.5, 12.75, -2.5, 2.5),
        ("a slight one", 10.0, 1e-4, 9.5, 14.0, -2.5, 2.5),
        ("a steep one", 12.0, 0.4, 9.5, 17.0, -2.0, 2.0),
        ("to one side", 8.75, -0.0625, 9.5, 12.75, 0.5, 5.0),
        ("a big round", 10.0, -0.1, 19.0, 24.0, -3.0, 3.0),
        ("past the middle", 10.0, -0.05, 12.0, 11.0, -2.5, 2.5),
    ] {
        let (took, all) = (seat(r, k, big, h, x0, x1), whole(r, k));
        let mut worst = 0.0f64;
        for (s, c) in [(0.0, 0.0), (FRAC_PI_2, 1.0), (1.4, 4.7), (4.0, 3.0 * FRAC_PI_2)] {
            for lean in [false, true] {
                let what = format!("{what}, seams {s} {c}, {lean}");
                let m = if lean { Transform::from_rotation(Quat::from_axis_angle(v(0.3, 1.0, -0.6), 2.1).unwrap()).unwrap() } else { Transform::from_translation(Vec3::ZERO) };
                let (a, b) = (taper(r, k, s).transformed(&m).unwrap(), disc(big, h, x0, x1, c).transformed(&m).unwrap());
                let got = difference(&a, &b, T).unwrap_or_else(|e| panic!("{what}: {e:?} {}", e.words()));
                validate(&got, T).unwrap();
                let core = intersection(&a, &b, T).unwrap_or_else(|e| panic!("{what}, core: {e:?}"));
                worst = worst.max((volume(&core).unwrap() / took - 1.0).abs());
                near(volume(&core).unwrap(), took, 1e-11, &format!("{what}, core"));
                near(volume(&got).unwrap(), all - took, 1e-11, &what);
                if lean && s == 1.4 {
                    meshes(&got, &what);
                    meshes(&core, &what);
                    let k = got.mirrored(&Plane::from_point_normal(v(1.0, 2.0, 3.0), v(1.0, -0.4, 0.7)).unwrap()).unwrap();
                    near(volume(&k).unwrap(), all - took, 1e-11, &what);
                }
            }
        }
        println!("{what}: the seat {took:.9}, off by {worst:.1e}");
    }
}

/// A bar of radius 4 that all but breaks out through the taper's side has a stretch on each flank, with a gap between them at the crown as short as the wall there is
/// thin. A gap too short to be met by a try is known to be there, and then nothing is offered rather than two stretches run into one.
#[test]
fn a_sliver_between_two_tries_is_not_passed_over() {
    let lean = (1.0f64 + 0.0625 * 0.0625).sqrt();
    let cone = Frame::new(Vec3::ZERO, Vec3::Z, v(0.0043f64.cos(), 0.0043f64.sin(), 0.0)).unwrap();
    let curves = |wall: f64| conewalk::sided(&Frame::new(v(0.0, 8.75 - (4.0 + wall) * lean, 0.0), Vec3::X, Vec3::Y).unwrap(), 4.0, &cone, 8.75, -0.0625).len();
    // Both branches on each stretch; broken out, one stretch over the crown.
    for (wall, n) in [(0.05, 4), (1e-2, 4), (1e-5, 0), (3e-6, 0), (-1e-2, 2), (-0.05, 2)] {
        assert_eq!(curves(wall), n, "{wall}");
    }
}

/// How far out, from both sides, and that the figure said builds; a hole right across that breaks out keeps its words.
#[test]
fn the_bounds_hold_on_a_taper() {
    let s = taper(8.75, -0.0625, 0.0);
    let cut = |x0: f64, x1: f64| difference(&s, &disc(9.5, 12.75, x0, x1, 0.0), T);
    let said = cut(-2.5, 8.2).unwrap_err().words();
    println!("{said}");
    let by: f64 = said.split("end the cut ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let x = 8.2 - by;
    near(volume(&cut(-2.5, x).unwrap()).unwrap(), whole(8.75, -0.0625) - seat(8.75, -0.0625, 9.5, 12.75, -2.5, x), 1e-11, "the figure said");
    assert!(matches!(cut(-2.5, x + 2e-3), Err(Refusal::PastSide { .. })), "{x}");
    near(volume(&cut(-0.95 * x, 0.95 * x).unwrap()).unwrap(), whole(8.75, -0.0625) - seat(8.75, -0.0625, 9.5, 12.75, -0.95 * x, 0.95 * x), 1e-11, "0.95 of it");
    assert_eq!(cut(-15.0, 15.0).unwrap_err(), Refusal::Unsupported(conecyl::BREAKS_OUT));
    // How shallow (nearer than a tenth of a micron the two faces are not told apart, and it says so): from the taper's own side at the place where the disc comes nearest, 9.5 over it.
    let lean = (1.0f64 + 0.0625 * 0.0625).sqrt();
    let touch = 9.5 * lean + 8.75;
    let shallow = |deep: f64| difference(&s, &disc(9.5, touch - deep * lean, -0.01, 0.01, 0.0), T);
    near(volume(&shallow(-1e-3).unwrap()).unwrap(), whole(8.75, -0.0625), 1e-13, "clear of it");
    for deep in [-1e-4, -0.9e-6, 0.0, 0.9e-6] {
        assert!(matches!(shallow(deep), Err(Refusal::Unsupported(conecyl::BREAKS_OUT))), "{deep}: {:?}", shallow(deep).map(|b| volume(&b)));
    }
    assert!((whole(8.75, -0.0625) - volume(&shallow(1e-5).unwrap()).unwrap()).abs() < 1e-8);
    for deep in [1e-4, 1e-3, 0.02] {
        let got = whole(8.75, -0.0625) - volume(&shallow(deep).unwrap()).unwrap();
        // A lens of the disc's round against the side, nearly flat across its 0.02: 4/3 deep sqrt(2 R deep), R the two rounds' own, 9.5 against a straight side.
        let want = 0.02 * 4.0 / 3.0 * deep * (2.0 * 9.5 * deep).sqrt();
        println!("{deep}: {got:e} {want:e}");
        assert!((got - want).abs() < 0.03 * want, "{deep}: {got} {want}");
    }
}
