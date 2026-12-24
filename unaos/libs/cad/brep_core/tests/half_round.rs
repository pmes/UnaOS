// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! HALF-ROUND-KEY (LEDGER SR1935): a disc cutter set part way into a shaft: the seat of a half-round key. Neither round passes through the other. Every
//! figure is held to a sum of strips done apart from the program; what is not built says by how much.

use brep_core::cylcyl::AT_SIDE;
use brep_core::*;
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use sketch_core::{Edge, Loop};

const T: Tol = Tol::DEFAULT;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
/// A round bar of radius r from `o` along `d` for `l`, its seam turned by `seam`.
fn bar(o: Vec3, d: Vec3, r: f64, l: f64, seam: f64) -> Brep {
    let edge = Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: seam, sweep: TAU }, src: EntityId(7) };
    let hint = if d.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    extrude(&Profile { outer: Loop { edges: vec![edge], area: PI * r * r }, holes: vec![] }, &Frame::new(o, d, hint).unwrap(), d, l, T).unwrap()
}
/// A shaft of radius r along z, 80 long.
fn shaft(r: f64, seam: f64) -> Brep {
    bar(v(0.0, 0.0, -40.0), Vec3::Z, r, 80.0, seam)
}
/// A disc of radius `big` whose middle is `h` over the shaft's line, from x0 to x1.
fn disc(big: f64, h: f64, x0: f64, x1: f64, seam: f64) -> Brep {
    bar(v(x0, h, 0.0), Vec3::X, big, x1 - x0, seam)
}
/// What the disc takes: at each x the part of its circle under the shaft's height there, a circle's segment, by tanh-sinh steps over x.
fn seat(r: f64, big: f64, h: f64, x0: f64, x1: f64) -> f64 {
    let f = |x: f64| {
        let k = h - (r * r - x * x).sqrt();
        let under = |k: f64| big * big * (k / big).acos() - k * (big * big - k * k).sqrt();
        // Under the shaft's far side there is none to take.
        let far = h + (r * r - x * x).sqrt();
        under(k) - if far < big { under(far) } else { 0.0 }
    };
    let (m, w) = ((x0 + x1) * 0.5, (x1 - x0) * 0.5);
    (-120..=120).map(|i| i as f64 / 32.0).map(|t| {
        let u = FRAC_PI_2 * t.sinh();
        f(m + w * u.tanh()) * w * FRAC_PI_2 * t.cosh() / u.cosh().powi(2) / 32.0
    }).sum()
}
fn near(got: f64, want: f64, of: f64, what: &str) {
    assert!((got - want).abs() <= of * want.abs(), "{what}: {got} against {want}, {:e} of it", (got - want) / want);
}
fn leaning() -> Transform {
    Transform::from_rotation(Quat::from_axis_angle(v(0.3, 1.0, -0.6), 2.1).unwrap()).unwrap()
}
/// Closed, within its chord, no triangle of no area or off its face.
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
/// How far out the edge of this pair is followed: where the shaft's height is h - R (1 - AT_SIDE).
fn reach(r: f64, big: f64, h: f64) -> f64 {
    let y = h - big * (1.0 - AT_SIDE);
    (r * r - y * y).sqrt()
}

/// The drawn seat, 5 wide by a disc of 19, and others: to one side, in a thick shaft, a wide shallow trough by a big round, a deep one past the shaft's line.
#[test]
fn a_seat_builds() {
    for (what, r, big, h, x0, x1) in [
        ("as drawn", 10.0, 9.5, 14.0, -2.5, 2.5),
        ("to one side", 10.0, 9.5, 14.0, 0.5, 6.0),
        ("a thick shaft", 30.0, 9.5, 32.0, -2.0, 2.0),
        ("a big round", 10.0, 40.0, 45.0, -3.0, 3.0),
        ("past the middle", 10.0, 9.5, 5.0, -2.5, 2.5),
        ("nearly out to the side", 10.0, 9.5, 14.0, -0.95 * reach(10.0, 9.5, 14.0), 0.95 * reach(10.0, 9.5, 14.0)),
        ("out to the last of it", 10.0, 9.5, 14.0, -8.92, 8.92),
    ] {
        let took = seat(r, big, h, x0, x1);
        let mut worst = 0.0f64;
        for (s, c) in [(0.0, 0.0), (FRAC_PI_2, 1.0), (1.4, 4.7), (4.0, 3.0 * FRAC_PI_2)] {
            for lean in [false, true] {
                let what = format!("{what}, seams {s} {c}, {lean}");
                let m = if lean { leaning() } else { Transform::from_translation(Vec3::ZERO) };
                let (a, b) = (shaft(r, s).transformed(&m).unwrap(), disc(big, h, x0, x1, c).transformed(&m).unwrap());
                let got = difference(&a, &b, T).unwrap_or_else(|e| panic!("{what}: {e:?} {}", e.words()));
                validate(&got, T).unwrap();
                let core = intersection(&a, &b, T).unwrap_or_else(|e| panic!("{what}, core: {e:?}"));
                validate(&core, T).unwrap();
                worst = worst.max((volume(&core).unwrap() / took - 1.0).abs());
                near(volume(&core).unwrap(), took, 1e-12, &format!("{what}, core"));
                near(volume(&got).unwrap(), PI * r * r * 80.0 - took, 1e-12, &what);
                if lean {
                    let both = union(&a, &b, T).unwrap_or_else(|e| panic!("{what}, joined: {e:?}"));
                    near(volume(&both).unwrap(), PI * r * r * 80.0 + PI * big * big * (x1 - x0) - took, 1e-12, &format!("{what}, joined"));
                    if s == 1.4 {
                        meshes(&got, &what);
                        meshes(&core, &what);
                        let k = got.mirrored(&Plane::from_point_normal(v(1.0, 2.0, 3.0), v(1.0, -0.4, 0.7)).unwrap()).unwrap();
                        near(volume(&k).unwrap(), PI * r * r * 80.0 - took, 1e-12, &what);
                    }
                }
            }
        }
        println!("{what}: the seat {took:.9}, off by {worst:.1e}");
    }
}

/// The new edges are the two on the disc's own round; the rest the kernel had: two lines on the shaft, and each cheek's part of the disc's rim.
#[test]
fn the_edges_of_a_seat() {
    let core = intersection(&shaft(10.0, FRAC_PI_2 * 3.0), &disc(9.5, 14.0, -2.5, 2.5, FRAC_PI_2), T).unwrap();
    let count = |f: &dyn Fn(&Curve) -> bool| core.edges.iter().filter(|e| f(&e.curve)).count();
    let open = count(&|c| matches!(c, Curve::CylCyl(k) if k.open().is_some()));
    assert_eq!((open, count(&|c| matches!(c, Curve::Line { .. })), count(&|c| matches!(c, Curve::Circle { .. })), core.edges.len()), (2, 2, 2, 6));
    // Each stands on both rounds all along.
    for e in core.edges.iter().filter(|e| matches!(e.curve, Curve::CylCyl(_))) {
        for i in 0..=50 {
            let p = e.curve.point(e.t0 + (e.t1 - e.t0) * i as f64 / 50.0);
            assert!((p.x.hypot(p.y) - 10.0).abs() < 1e-13 && ((p.y - 14.0).hypot(p.z) - 9.5).abs() < 1e-13 && p.x.abs() <= 2.5 + 1e-12);
        }
    }
}

/// Of two rounds that both may be walked, the one whose ends are farther off: for a seat that keeps half a millimetre from the shaft's crown line the disc's walk
/// would turn a thousand times as sharply.
#[test]
fn the_gentler_walk_is_taken() {
    let core = intersection(&shaft(10.0, 0.0), &disc(9.5, 14.0, 0.5, 6.0, 0.0), T).unwrap();
    let mut n = 0;
    for e in &core.edges {
        if let Curve::CylCyl(k) = &e.curve {
            n += 1;
            assert!(k.r == 10.0 && k.bend_on(e.t0, e.t1) < 40.0, "{} {}", k.r, k.bend_on(e.t0, e.t1));
        }
    }
    assert!(n > 0);
}

/// The disc at a slant to the shaft: what is left and what is taken make the shaft, and the piece's figure is a count of strips along the disc's line.
#[test]
fn a_disc_at_a_slant() {
    let q = Quat::from_axis_angle(Vec3::Y, 0.25).unwrap();
    let turn = Transform::from_rotation(q).unwrap();
    let (a, b) = (shaft(10.0, 0.7), disc(9.5, 14.0, -2.5, 2.5, 0.2).transformed(&turn).unwrap());
    let (got, core) = (difference(&a, &b, T).unwrap(), intersection(&a, &b, T).unwrap());
    near(volume(&got).unwrap() + volume(&core).unwrap(), PI * 100.0 * 80.0, 1e-13, "both");
    meshes(&got, "at a slant");
    // In the disc's own frame, strips along its line: midpoints over x and the angle, the depth in closed form.
    let (n, m, mut sum) = (400, 4000, 0.0);
    for i in 0..n {
        let x = -2.5 + 5.0 * (i as f64 + 0.5) / n as f64;
        for j in 0..m {
            let z = -9.5 + 19.0 * (j as f64 + 0.5) / m as f64;
            let across = x * 0.25f64.cos() + z * 0.25f64.sin();
            let top = (100.0 - across * across).max(0.0).sqrt();
            let low = 14.0 - (9.5f64 * 9.5 - z * z).sqrt();
            sum += (top - low).max(0.0);
        }
    }
    near(volume(&core).unwrap(), sum * 5.0 * 19.0 / (n * m) as f64, 2e-6, "the piece");
}

/// How far out, from both sides of the bound; and the figure said builds.
#[test]
fn the_bounds_hold() {
    let (s, x) = (shaft(10.0, 0.0), reach(10.0, 9.5, 14.0));
    let cut = |x0: f64, x1: f64| difference(&s, &disc(9.5, 14.0, x0, x1, 0.0), T);
    for e in [2e-6, 1e-4, 0.05] {
        let took = seat(10.0, 9.5, 14.0, e - x, x - e);
        near(volume(&cut(e - x, x - e).unwrap()).unwrap(), PI * 8000.0 - took, 1e-12, &format!("{e} inside"));
    }
    for (x1, by) in [(x - 0.5e-6, 1e-3), (x + 1e-4, 1e-3), (x + 0.3, 0.301), (9.9, 0.975)] {
        let e = cut(-2.5, x1).unwrap_err();
        let said = e.words();
        println!("{x1}: {said}");
        assert!(matches!(e, Refusal::PastSide { .. }) && said.contains(&format!("end the cut {by} mm sooner on that side")), "{x1}: {said}");
        assert!(cut(-2.5, x1 - by).is_ok(), "{x1}: the figure said");
        assert!(cut(-x1, 2.5).unwrap_err().words() == said, "the other side");
        assert!(matches!(cut(-x1, x1), Err(Refusal::PastSide { .. })), "both");
    }
    // Right across the shaft, past both its sides: no end to shorten, and the words it had.
    let through = cut(-12.0, 12.0).unwrap_err();
    assert_eq!(through, Refusal::NotClosedForm { a: SurfaceKind::Cylinder, b: SurfaceKind::Cylinder });
    // A cutter that only touches the shaft, and one a hundredth in, which is the least depth: a thousandth of its radius.
    for (h, want) in [(19.5 + 1.1e-6, Some(0.0)), (19.5 + 0.9e-6, None), (19.5, None), (19.5 - 0.9e-6, None), (19.5 - 0.9 * 9.5e-3, None), (19.5 - 1.1 * 9.5e-3, Some(1.0))] {
        let got = difference(&s, &disc(9.5, h, -0.1, 0.1, 0.0), T);
        match want {
            Some(w) => near(volume(&got.unwrap()).unwrap(), PI * 8000.0 - if w > 0.0 { seat(10.0, 9.5, h, -0.1, 0.1) } else { 0.0 }, 1e-12, &format!("{h}")),
            None => assert!(matches!(got, Err(Refusal::NotClosedForm { .. })), "{h}: {got:?}"),
        }
    }
    // As deep as the far side of a thinner shaft, r + d = R. A hundredth short of it the shaft passes whole inside the disc's round: the curve that runs right
    // round, as before. Past it by a hundredth the edge comes to its ends within a third of a millimetre of the middle.
    let thin = |h: f64, x: f64| difference(&shaft(5.0, 0.0), &disc(9.0, h, -x, x, 0.0), T);
    near(volume(&thin(3.99, 1.0).unwrap()).unwrap(), PI * 2000.0 - seat(5.0, 9.0, 3.99, -1.0, 1.0), 1e-12, "short of it");
    assert!(matches!(thin(4.0, 1.0), Err(Refusal::NotClosedForm { .. })));
    assert!(thin(4.01, 1.0).unwrap_err().words().contains("end the cut 0.684 mm sooner on that side, or on both"));
    near(volume(&thin(4.01, 0.316).unwrap()).unwrap(), PI * 2000.0 - seat(5.0, 9.0, 4.01, -0.316, 0.316), 1e-12, "past it, the figure said");
}
