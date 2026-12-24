// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-BALL-FACE (LEDGER SR1930): a ball face cut clear of its poles. The ball here is a barrel turned about z: a ball of radius R about the
//! origin between the flats z = -H and z = H. Every volume and area is held to a sum of spherical caps, segments and round bars written here.

use brep_core::trim::{self, NEARLY, Region, is_cut, uv_region};
use brep_core::*;
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use sketch_core::{Edge, Loop};

const T: Tol = Tol::DEFAULT;
const R: f64 = 26.0;
const H: f64 = 20.0;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
fn circle(x: f64, y: f64, r: f64, start: f64) -> Loop {
    Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(x, y), radius: r, start, sweep: TAU }, src: EntityId(7) }], area: PI * r * r }
}
fn poly(q: &[(f64, f64)]) -> Loop {
    let q: Vec<Vec2> = q.iter().map(|p| Vec2::new(p.0, p.1)).collect();
    let n = q.len();
    let area = (0..n).map(|i| q[i].cross(q[(i + 1) % n])).sum::<f64>() * 0.5;
    Loop { edges: (0..n).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % n], src: EntityId(i as u32) }).collect(), area }
}
/// A round bar of radius r from `o` along `d` for `l`, its seam turned by `start`.
fn bar(o: Vec3, d: Vec3, r: f64, l: f64, start: f64) -> Brep {
    let d = d.normalize().unwrap();
    let hint = if d.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    extrude(&Profile { outer: circle(0.0, 0.0, r, start), holes: vec![] }, &Frame::new(o, d, hint).unwrap(), d, l, T).unwrap()
}
/// The half space past `o` along `n`, as a box big enough.
fn half(o: Vec3, n: Vec3) -> Brep {
    let n = n.normalize().unwrap();
    let hint = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    extrude(&Profile { outer: poly(&[(-90.0, -80.0), (85.0, -80.0), (85.0, 95.0), (-90.0, 95.0)]), holes: vec![] }, &Frame::new(o, n, hint).unwrap(), n, 90.0, T).unwrap()
}
/// The barrel between z = lo and z = hi, turned about z from the direction `u` of the x axis.
fn barrel(lo: f64, hi: f64, u: f64) -> Brep {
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
fn cap(h: f64) -> f64 {
    PI * h * h * (3.0 * R - h) / 3.0
}
fn segment(lo: f64, hi: f64) -> f64 {
    PI * (R * R * (hi - lo) - (hi.powi(3) - lo.powi(3)) / 3.0)
}
/// What a hole of radius a right through the middle takes: a bar and two caps.
fn through(a: f64) -> f64 {
    let c = (R * R - a * a).sqrt();
    4.0 * PI / 3.0 * (R.powi(3) - c.powi(3))
}
fn near(got: f64, want: f64, of: f64, what: &str) {
    assert!((got - want).abs() <= of * want.abs(), "{what}: {got} against {want}, {:e} of it", (got - want) / want);
}
fn cut_balls(b: &Brep) -> usize {
    (0..b.faces.len()).filter(|&i| b.faces[i].surface.kind() == SurfaceKind::Sphere && is_cut(b, i as u32)).count()
}
/// Closed, right way out, within its chord of the volume, no triangle turned over: at 0.3 and 0.05 mm.
fn meshes(b: &Brep, what: &str) {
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

#[test]
fn a_hole_through_the_middle_takes_two_caps_and_a_bar() {
    let ball = segment(-H, H);
    for (deg, a) in [(90.0f64, 8.0), (90.0, 14.0), (60.0, 6.0), (75.0, 3.0)] {
        let d = v(deg.to_radians().sin(), 0.0, deg.to_radians().cos());
        for turn in [0.0, 0.7, 2.0, 4.5] {
            for start in [0.0, 1.1, 3.0] {
                let b = barrel(-H, H, turn);
                let tool = bar(d * -40.0, d, a, 80.0, start);
                let what = format!("{deg} degrees, r {a}, turned {turn}, {start}");
                let cut = difference(&b, &tool, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                near(volume(&cut).unwrap(), ball - through(a), 1e-12, &what);
                let c = (R * R - a * a).sqrt();
                // The skin between the flats, the flats, less the two caps' skin, and the hole's wall.
                let skin = 2.0 * TAU * R * H + TAU * (R * R - H * H) - 2.0 * TAU * R * (R - c) + 2.0 * TAU * a * c;
                near(area(&cut).unwrap(), skin, 1e-12, &format!("{what}, area"));
                assert_eq!(cut_balls(&cut), 1, "{what}");
                assert_eq!(validate(&cut, T).unwrap().genus, vec![1], "{what}");
                for core in [intersection(&b, &tool, T).unwrap(), intersection(&tool, &b, T).unwrap()] {
                    near(volume(&core).unwrap(), through(a), 1e-12, &format!("{what}, core"));
                }
                let both = [union(&b, &tool, T).unwrap(), union(&tool, &b, T).unwrap()];
                for u in both {
                    near(volume(&u).unwrap(), ball + PI * a * a * 80.0 - through(a), 1e-12, &format!("{what}, joined"));
                }
                if turn == 0.7 && start == 1.1 {
                    meshes(&cut, &what);
                }
            }
        }
    }
}

#[test]
fn a_flat_takes_a_cap_and_a_neck_adds_what_stands_out() {
    let ball = segment(-H, H);
    for (d, n) in [(18.0, v(1.0, 0.0, 0.0)), (22.0, v(1.0, 0.4, 0.3)), (25.5, v(-0.2, 1.0, -0.4)), (18.0, v(0.6, -0.8, 0.05))] {
        let n = n.normalize().unwrap();
        for turn in [0.0, 1.3, 3.9] {
            let what = format!("a flat {d} along {n:?}, turned {turn}");
            let cut = difference(&barrel(-H, H, turn), &half(n * d, n), T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            near(volume(&cut).unwrap(), ball - cap(R - d), 1e-12, &what);
            near(area(&cut).unwrap(), 2.0 * TAU * R * H + TAU * (R * R - H * H) - TAU * R * (R - d) + PI * (R * R - d * d), 1e-12, &format!("{what}, area"));
            meshes(&cut, &what);
        }
    }
    for (a, l) in [(14.0, 40.0), (5.0, 33.0)] {
        for turn in [0.0, 2.2] {
            let what = format!("a neck {a} to {l}, turned {turn}");
            let (b, neck) = (barrel(-H, H, turn), bar(Vec3::ZERO, Vec3::Y, a, l, 0.3));
            let c = (R * R - a * a).sqrt();
            let want = ball + PI * a * a * (l - c) - cap(R - c);
            for u in [union(&b, &neck, T).unwrap(), union(&neck, &b, T).unwrap()] {
                near(volume(&u).unwrap(), want, 1e-12, &what);
                assert_eq!(cut_balls(&u), 1, "{what}");
                meshes(&u, &what);
            }
        }
    }
}

/// Cuts whose edges on the ball cross each other: no sum of whole caps, so cut and core are held to the whole, and to counted points.
#[test]
fn cuts_that_cross_on_the_ball() {
    let b = barrel(-H, H, 0.4);
    let (n1, n2) = (v(1.0, 0.0, 0.2).normalize().unwrap(), v(0.6, 0.8, -0.1).normalize().unwrap());
    let one = difference(&b, &half(n1 * 19.0, n1), T).unwrap();
    let tool = half(n2 * 20.0, n2);
    let two = difference(&one, &tool, T).unwrap();
    let core = intersection(&one, &tool, T).unwrap();
    near(volume(&two).unwrap() + volume(&core).unwrap(), volume(&one).unwrap(), 1e-13, "two flats");
    meshes(&two, "two flats that cross");
    let hole = bar(Vec3::ZERO, v(1.0, 0.25, 0.2), 9.0, 40.0, 0.9);
    let three = difference(&two, &hole, T).unwrap();
    let core = intersection(&two, &hole, T).unwrap();
    near(volume(&three).unwrap() + volume(&core).unwrap(), volume(&two).unwrap(), 1e-13, "and a hole over their crossing");
    meshes(&three, "and a hole over their crossing");
    let d = v(1.0, 0.25, 0.2).normalize().unwrap();
    let inside = |p: Vec3| {
        let r2 = p.dot(p);
        r2 < R * R && p.z.abs() < H && p.dot(n1) < 19.0 && p.dot(n2) < 20.0 && !(p.dot(d) > 0.0 && r2 - p.dot(d) * p.dot(d) < 81.0)
    };
    let (n, side) = (2_000_000u32, 2.0 * R);
    let mut hits = 0u32;
    for i in 0..n {
        // A Kronecker sequence: the plastic number's three powers.
        let at = |g: f64| (0.5 + i as f64 * g).fract() - 0.5;
        hits += inside(v(at(0.8191725133961645), at(0.6710436067037893), at(0.5497004779019703)) * side) as u32;
    }
    near(volume(&three).unwrap(), side.powi(3) * hits as f64 / n as f64, 2e-4, "counted");
}

/// The two readings of one circle agree where one takes over from the other (trim.rs `NEARLY`): a flat that leans from square to the axis, and one
/// that leans from holding it, by a hair less and a hair more.
#[test]
fn a_circle_a_hair_off_level_or_off_upright_is_read_the_same() {
    let ball = segment(-H, H);
    for (stray, slanted) in [(0.9 * NEARLY, false), (1.1 * NEARLY, true)] {
        // Off level: a flat at height 6, its circle of radius rho; the most a point of it strays, by the lean k, is rho k + 6 k.
        let rho = (R * R - 36.0f64).sqrt();
        let k = stray / (rho + 6.0);
        let n = v(k, 0.0, 1.0).normalize().unwrap();
        let cut = difference(&barrel(-H, H, 0.4), &half(n * 6.0, n), T).unwrap();
        // Read as the plain circle it is off by no more than the band over the cut's own disc; past the band it is exact.
        let miss = volume(&cut).unwrap() - (ball - (segment(6.0, H)));
        println!("off level by {stray:e}: {miss:e} mm3");
        assert!(miss.abs() <= if slanted { 1e-13 * ball } else { NEARLY * PI * rho * rho }, "off level by {stray:e}: {miss:e}");
        let fi = (0..cut.faces.len() as u32).find(|&i| cut.faces[i as usize].surface.kind() == SurfaceKind::Sphere).unwrap();
        let tilted = matches!(uv_region(&cut, fi).unwrap(), Region::Traced(l) if l.iter().flatten().any(|p| p.bow.is_some()));
        assert_eq!(tilted, slanted, "off level by {stray:e}");
        // Off upright: a flat through the middle, which leans by k over the great circle's own radius.
        let k = stray / R;
        let n = v(1.0, 0.0, k).normalize().unwrap();
        let cut = difference(&barrel(-H, H, 0.4), &half(Vec3::ZERO, n), T).unwrap();
        // Read as the plain circle it is off by no more than the band over the cut's own disc; past the band it is exact.
        let miss = volume(&cut).unwrap() - (ball * 0.5);
        println!("off upright by {stray:e}: {miss:e} mm3");
        assert!(miss.abs() <= if slanted { 1e-13 * ball } else { NEARLY * PI * R * R }, "off upright by {stray:e}: {miss:e}");
        let fi = (0..cut.faces.len() as u32).find(|&i| cut.faces[i as usize].surface.kind() == SurfaceKind::Sphere).unwrap();
        let tilted = matches!(uv_region(&cut, fi).unwrap(), Region::Traced(l) if l.iter().flatten().any(|p| p.bow.is_some()));
        assert_eq!(tilted, slanted, "off upright by {stray:e}");
    }
}

/// A ball's middle on the axis of a torus of no ring radius: every module that reads a round face through `Round` is asked at r0 = 0, against
/// the plain ball's own figures (mass, the test of inside, the parting of a face; the mesh is asked by every test here).
#[test]
fn a_ball_read_as_a_ring_of_no_radius() {
    let b = barrel(-H, H, 0.0);
    let hole = bar(Vec3::ZERO, Vec3::X, 5.0, 40.0, 0.2);
    let cut = difference(&b, &hole, T).unwrap();
    let c = (R * R - 25.0f64).sqrt();
    near(volume(&cut).unwrap(), segment(-H, H) - through(5.0) / 2.0, 1e-12, "mass");
    let m = properties(&cut, T).unwrap();
    // What is gone: a bar from 0 to c and the cap past it, first moment pi a^2 c^2 / 2 + pi (R^2 - c^2)^2 / 4.
    near(m.centroid.x * m.volume, -(PI * 25.0 * c * c / 2.0 + PI * 625.0 / 4.0), 1e-10, "its middle");
    let mut told = [0; 2];
    for i in 0..40 {
        for j in 0..19 {
            let (u, w) = ((i as f64 + 0.3) / 40.0 * TAU, (j as f64 - 9.0) * 0.095);
            let p = v(u.cos() * w.cos(), u.sin() * w.cos(), w.sin()) * R;
            let gone = p.x > 0.0 && p.y.hypot(p.z) < 5.0;
            told[gone as usize] += 1;
            let want = if gone { Where::Outside } else { Where::Boundary };
            assert_eq!(point_in_solid(&cut, p, T).unwrap(), want, "{p:?}");
            assert_eq!(point_in_solid(&cut, p * 0.999, T).unwrap(), if gone { Where::Outside } else { Where::Inside }, "under {p:?}");
        }
    }
    assert!(told[0] > 600 && told[1] >= 4, "both asked: {told:?}");
}

/// A ball face is cut while more than the tolerance clear of its poles, and refused at it.
#[test]
fn near_a_pole_the_margin_is_stated() {
    let neck = bar(Vec3::ZERO, Vec3::X, 6.0, 40.0, 0.0);
    // The flat at the top leaves a disc of radius rho round the pole.
    for (rho, ok) in [(1e-2, true), (1.2e-6, true), (0.8e-6, false)] {
        let hi = (R * R - rho * rho as f64).sqrt();
        // A disc smaller than the tolerance is no profile to turn: the face is made by hand from the wider one's.
        let b = if ok { barrel(-H, hi, 0.0) } else { whole_top() };
        let got = difference(&b, &neck, T);
        if ok {
            near(volume(&got.unwrap()).unwrap(), segment(-H, hi) - through(6.0) / 2.0, 1e-11, &format!("{rho}"));
        } else {
            assert_eq!(got, Err(Refusal::Unsupported(trim::ON_POLE)));
        }
    }
}
/// The barrel with its dome left on.
fn whole_top() -> Brep {
    let rho = (R * R - H * H).sqrt();
    let edges = vec![
        Edge::Line { from: Vec2::new(0.0, -H), to: Vec2::new(rho, -H), src: EntityId(1) },
        Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: R, start: -(H.atan2(rho)), sweep: FRAC_PI_2 + H.atan2(rho) }, src: EntityId(2) },
        Edge::Line { from: Vec2::new(0.0, R), to: Vec2::new(0.0, -H), src: EntityId(4) },
    ];
    let f = Frame { o: Vec3::ZERO, x: Vec3::X, y: Vec3::Z, z: Vec3::X.cross(Vec3::Z) };
    revolve(&Profile { outer: Loop { edges, area: 1.0 }, holes: vec![] }, &f, Vec2::ZERO, Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// An edge that runs close by a pole turns fast about the axis there: it has nodes enough for the face beside it to be meshed.
#[test]
fn an_edge_close_by_a_pole_is_meshed() {
    // The top flat leaves a disc of 2.27 round the pole; the flat milled beside it passes 0.08 from that disc's rim.
    let (b, alpha) = (barrel(-H, 25.9, 0.0), 0.4f64);
    let beta = alpha + (2.35f64 / R).asin();
    let n = v(beta.sin() * 0.8, beta.sin() * 0.6, beta.cos());
    let d = R * alpha.cos();
    let cut = difference(&b, &half(n * d, n), T).unwrap();
    near(volume(&cut).unwrap(), segment(-H, 25.9) - cap(R - d), 1e-12, "beside the pole");
    meshes(&cut, "beside the pole");
}

/// A hole's line through the middle, and beside it: a circle, not quite one, and an edge that is not built.
#[test]
fn a_hole_beside_the_middle_is_refused() {
    let b = barrel(-H, H, 0.0);
    // A hole nearly as wide as the ball between its flats meets it at a shallow angle: the same miss moves its edge further.
    for (a, d, want) in [
        (8.0, 0.0, None),
        (8.0, 0.9e-9 * (1.0 - 64.0 / (R * R)).sqrt(), None),
        (8.0, 1.1e-9 * (1.0 - 64.0 / (R * R)).sqrt(), Some(Refusal::Unsupported(surface::NEARLY_MIDDLE))),
        (8.0, 0.9e-6, Some(Refusal::Unsupported(surface::NEARLY_MIDDLE))),
        (8.0, 1.1e-6, Some(Refusal::NotClosedForm { a: SurfaceKind::Cylinder, b: SurfaceKind::Sphere })),
        (8.0, 3.0, Some(Refusal::NotClosedForm { a: SurfaceKind::Cylinder, b: SurfaceKind::Sphere })),
    ] {
        let got = difference(&b, &bar(v(-40.0, d, 0.0), Vec3::X, a, 80.0, 0.0), T);
        match want {
            None => near(volume(&got.unwrap()).unwrap(), segment(-H, H) - through(a), 1e-11, &format!("{d:e} beside")),
            Some(e) => {
                assert_eq!(got, Err(e), "{d:e} beside");
                assert!(!e.words().contains("Form") && e.words().contains("middle"), "{}", e.words());
            }
        }
    }
}

/// The same miss at a hole almost as wide as the ball: the faces meet at a sine of 0.039, 2.2 degrees, the shallowest tried, and a miss 25 times
/// smaller moves the edge as far.
#[test]
fn a_shallow_hole_through_the_middle() {
    let (h, a) = (25.99, 25.98);
    let sine = (R * R - a * a as f64).sqrt() / R;
    assert!((0.0391..0.0393).contains(&sine), "{sine}");
    for (miss, ok) in [(0.0, true), (0.9, true), (1.1, false), (25.0, false)] {
        let d = miss * NEARLY * sine;
        let got = difference(&barrel(-h, h, 0.3), &bar(v(-40.0, d, 0.0), Vec3::X, a, 80.0, 0.0), T);
        // The ball is all but gone: what is left hangs together as a thin ring or not at all, so the core is asked.
        let core = intersection(&barrel(-h, h, 0.3), &bar(v(-40.0, d, 0.0), Vec3::X, a, 80.0, 0.0), T);
        if ok {
            near(volume(&core.unwrap()).unwrap(), through(a), 1e-11, &format!("{d:e} beside"));
            near(volume(&got.unwrap()).unwrap(), segment(-h, h) - through(a), 1e-6, &format!("{d:e} beside, what is left"));
        } else {
            assert_eq!(got, Err(Refusal::Unsupported(surface::NEARLY_MIDDLE)), "{d:e} beside");
        }
    }
}

#[test]
fn moved_and_mirrored_it_is_the_same() {
    let cut = difference(&barrel(-H, H, 0.4), &bar(Vec3::ZERO, v(1.0, 0.3, 0.3), 7.0, 40.0, 0.9), T).unwrap();
    let vol = volume(&cut).unwrap();
    near(vol, segment(-H, H) - through(7.0) / 2.0, 1e-12, "as made");
    let m = cut.mirrored(&Plane::from_point_normal(v(3.0, 1.0, 2.0), v(1.0, 2.0, -1.0)).unwrap()).unwrap();
    near(volume(&m).unwrap(), vol, 1e-12, "mirrored");
    meshes(&m, "mirrored");
    let again = difference(&m, &half(m.vertices[0].p, Vec3::X), T);
    assert!(again.is_ok() || matches!(again, Err(Refusal::Contact { .. })), "{again:?}");
}
