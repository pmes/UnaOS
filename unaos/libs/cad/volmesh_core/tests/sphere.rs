//! VOLMESH-SPHERE (LEDGER SR1566): the general road on sphere faces reaching at most one of the sphere's poles: a ball
//! end, a dome, a ball on a rod, a round-bottomed hole (the stereographic picture from the far pole), a band (the conformal
//! strip). Each body against its closed-form volume, every node on its true sphere, the generic checks of tests/bodies
//! `verify`. Every body keeps the 9-degree band, the hollow ones since MEND (SR1618). The stress on such meshes: fea_core tests/sphere.rs.

mod bodies;
mod common;
use bodies::*;
use brep_core::SurfaceKind;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use volmesh_core::{BAND_DIHEDRAL_DEG, EntityId, GeneralMesh, MAX_CAP_DEG, MeshParams, Profile, Refusal, SizeField, Vec2, Vec3, mesh_general};

/// A profile vertex (rho, z) and the arc (centre rho, centre z, r, start, sweep) that leaves it, or None: a line.
type V = (f64, f64, Option<(f64, f64, f64, f64, f64)>);

/// The profile revolved `angle` about z.
fn turned(p: &[V], angle: f64) -> brep_core::Brep {
    let n = p.len();
    let (mut area, mut edges) = (0.0, Vec::new());
    for i in 0..n {
        let ((x0, y0, a), (x1, y1, _)) = (p[i], p[(i + 1) % n]);
        area += 0.5 * (x0 * y1 - x1 * y0);
        edges.push(match a {
            None => PEdge::Line { from: Vec2::new(x0, y0), to: Vec2::new(x1, y1), src: EntityId(i as u32) },
            Some((cx, cy, r, start, sweep)) => {
                area += 0.5 * r * r * (sweep - sweep.sin());
                PEdge::Arc { arc: geom_core::Arc2 { centre: Vec2::new(cx, cy), radius: r, start, sweep }, src: EntityId(i as u32) }
            }
        });
    }
    let xz = brep_core::Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap();
    brep_core::revolve(&Profile { outer: PLoop { edges, area }, holes: vec![] }, &xz, Vec2::ZERO, Vec2::new(0.0, 1.0), angle, T).unwrap()
}

/// The ball r 10 cut by a plane, kept from the pole (top, or bottom) out to `deg` of it: V = pi r^3 (2 - 3 c + c^3) / 3.
fn cap(deg: f64, top: bool) -> (brep_core::Brep, f64) {
    let t = deg.to_radians();
    let (c, s) = (10.0 * t.cos(), 10.0 * t.sin());
    let b = if top {
        turned(&[(0.0, c, None), (s, c, Some((0.0, 0.0, 10.0, FRAC_PI_2 - t, t))), (0.0, 10.0, None)], TAU)
    } else {
        turned(&[(0.0, -10.0, Some((0.0, 0.0, 10.0, -FRAC_PI_2, t))), (s, -c, None), (0.0, -c, None)], TAU)
    };
    (b, 1000.0 * PI * (2.0 - 3.0 * t.cos() + t.cos().powi(3)) / 3.0)
}

/// A ball r 10 on a rod r `r`, 15 long: the cap plus the rod.
fn knob(r: f64) -> (brep_core::Brep, f64) {
    let c = -(100.0 - r * r).sqrt();
    let a = (c / 10.0).asin();
    let b = turned(&[(0.0, c - 15.0, None), (r, c - 15.0, None), (r, c, Some((0.0, 0.0, 10.0, a, FRAC_PI_2 - a))), (0.0, 10.0, None)], TAU);
    let k = c / 10.0;
    (b, 1000.0 * PI * (2.0 - 3.0 * k + k.powi(3)) / 3.0 + 15.0 * PI * r * r)
}

/// A pin r 5, 20 long, with a ball end.
fn pin() -> (brep_core::Brep, f64) {
    (turned(&[(0.0, 0.0, None), (5.0, 0.0, None), (5.0, 20.0, Some((0.0, 20.0, 5.0, 0.0, FRAC_PI_2))), (0.0, 25.0, None)], TAU), 500.0 * PI + 250.0 * PI / 3.0)
}

/// A round block r 12, 20 tall, with a round-bottomed hole r 5, 15 deep (a sphere face seen from its hollow side).
fn hole() -> (brep_core::Brep, f64) {
    let b = turned(&[(0.0, 0.0, None), (12.0, 0.0, None), (12.0, 20.0, None), (5.0, 20.0, None), (5.0, 10.0, Some((0.0, 10.0, 5.0, 0.0, -FRAC_PI_2))), (0.0, 5.0, None)], TAU);
    (b, 2880.0 * PI - 250.0 * PI - 250.0 * PI / 3.0)
}

/// The thick sphere's octant, 10 .. 20.
fn octant() -> (brep_core::Brep, f64) {
    let q = FRAC_PI_2;
    (turned(&[(10.0, 0.0, None), (20.0, 0.0, Some((0.0, 0.0, 20.0, 0.0, q))), (0.0, 20.0, None), (0.0, 10.0, Some((0.0, 0.0, 10.0, q, -q)))], q), PI * 7000.0 / 6.0)
}

/// A band clear of both poles: rho 4 out to the sphere r 10 between latitudes -30 and 30: pi (840 - 250 / 3).
fn band() -> (brep_core::Brep, f64) {
    let a = PI / 6.0;
    let (c, s) = (10.0 * a.cos(), 10.0 * a.sin());
    (turned(&[(4.0, -s, None), (c, -s, Some((0.0, 0.0, 10.0, -a, 2.0 * a))), (c, s, None), (4.0, s, None)], TAU), PI * (840.0 - 250.0 / 3.0))
}

fn sphere_nodes_off(b: &brep_core::Brep, g: &GeneralMesh) -> (usize, f64) {
    let (mut n, mut worst) = (0, 0.0f64);
    for bt in &g.mesh.boundary {
        let Some(brep_core::Entity::Face(fi)) = b.find(bt.face) else { panic!("a face") };
        let s = b.faces[fi as usize].surface;
        if s.kind() == SurfaceKind::Sphere {
            n += 6;
            worst = bt.nodes.iter().map(|&k| s.distance(g.mesh.nodes[k as usize])).fold(worst, f64::max);
        }
    }
    (n, worst)
}

#[test]
fn ball_ends_domes_and_bands_mesh_on_their_true_spheres() {
    // (name, (body, volume), h, pieces per quarter turn)
    let cases = [
        ("cap 65", cap(65.0, true), 3.0, 2),
        ("hemisphere", cap(90.0, true), 3.0, 4),
        ("cap 120", cap(120.0, true), 3.0, 4),
        ("cap 120, bottom", cap(120.0, false), 3.0, 4),
        ("cap 150, bottom", cap(150.0, false), 3.0, 4),
        ("ball on a rod r 3", knob(3.0), 3.0, 2),
        ("ball on a rod r 1 (174 degrees)", knob(1.0), 3.0, 2),
        ("ball-ended pin", pin(), 3.0, 4),
        ("band", band(), 4.0, 2),
        ("round-bottomed hole", hole(), 3.0, 4),
        ("thick sphere's octant", octant(), 3.0, 4),
        ("thick sphere's octant, h 4", octant(), 4.0, 4),
    ];
    let mut got = Vec::new();
    println!("| body | T10 | rounds | least dihedral | volume rel | curved area rel | worst node off its sphere |");
    for (name, (b, exact), h, q) in cases {
        let v = brep_core::properties(&b, T).unwrap().volume;
        assert!(((v - exact) / exact).abs() < 1e-9, "{name}: brep {v} against {exact}");
        let f = SizeField { per_quarter_turn: Some(q), faces: vec![], grade: 1.6 };
        let (_, g) = mended(name, &b, &MeshParams { h, max_elements: 400_000 }, &f);
        inside_the_range_said(name, &b, &MeshParams { h, max_elements: 400_000 }, &f, g.stats.elements);
        let r = verify(name, &b, &g);
        let (n, off) = sphere_nodes_off(&b, &g);
        let vr = ((g.stats.volume - exact) / exact).abs();
        println!("| {name} | {} | {} | {:.2} | {vr:.1e} | {:.1e} | {off:.1e} |", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, r.curved_area_worst);
        got.push(digest(&g.mesh));
        assert!(n > 0 && off < 1e-12, "{name}: {off:e}");
        assert!(vr < PIN_VOLUME && r.curved_area_worst < PIN_AREA, "{name}: {vr:e} {:e}", r.curved_area_worst);
        assert!(g.stats.rounds <= 2, "{name}: {} rounds", g.stats.rounds);
        assert!(g.stats.min_dihedral_deg >= BAND_DIHEDRAL_DEG, "{name}: {}", g.stats.min_dihedral_deg);
    }
    println!("digests {got:#018x?}");
    assert_eq!(got.as_slice(), DIGESTS.as_slice());
}

/// Each mesh above at 720616c48 (VOLMESH-OCTREE-BOX, SR1577, must not move them). MEND (SR1618, SR1619) moved five: the ball on a
/// rod r 3 0x06879bb79af28dc7 (5,014 T10 -> 5,012) and r 1 0xd0d2fe99549d9bc3 (7,031 -> 7,014), folded flaps peeled; the
/// round-bottomed hole 0x2ee7c0e3681f3cb8 and the octant 0x00d537e36ba526d0, both 5.0 degrees -> over 9; the octant at h 4
/// 0x971a490899effc1c, one folded element. SEAM-FLAP (SR1672) moved one: the ball on a rod r 1, 0xd4f70658df079538 (7,014 T10 ->
/// 7,017), a point under the folded flap on its seam. Their solves: fea_core tests/lifted.rs. CROSS-SHARP (SR1713) moved one: the 65 degree cap,
/// whose rim is a 65 degree edge and starts from a mirrored row now, 0x6d83eeccd808b413.
const DIGESTS: [u64; 12] = [
    0xfe4ec4c9e64ab24f,
    0x6997521195b203c3,
    0xfb9c37f5bd17a3e4,
    0xf7af1abebdf7555f,
    0x4dfa2c87be86eb75,
    0x7f0468e01f45476e,
    0x9a42167b26b31791,
    0x14b57c11d154d3d9,
    0x63991802e2dc96d1,
    0x3b12b3a3023e7ae2,
    0x3f730bc368ae9596,
    0xf594cafebda657a8,
];

/// The T10 surface's own error (measured: evidence sr1566.md), 2 pieces per quarter turn the coarsest here.
const PIN_VOLUME: f64 = 1e-3;
const PIN_AREA: f64 = 1e-3;

/// Past the limit it is refused by name, at once, with what to do: a ball on a rod so thin its cap runs 178 degrees.
#[test]
fn a_ball_reaching_its_far_pole_is_refused() {
    let (b, _) = knob(10.0 * (178.0f64).to_radians().sin());
    let e = mesh_general(&b, &MeshParams { h: 3.0, max_elements: 400_000 }, &SizeField { per_quarter_turn: Some(2), faces: vec![], grade: 1.6 }, T).unwrap_err();
    println!("{e}");
    assert!(matches!(e, Refusal::UnsupportedSurface { kind: SurfaceKind::Sphere, .. }), "{e}");
    assert!(MAX_CAP_DEG < 178.0 && e.to_string().contains("cut a whole ball in two with a plane"), "{e}");
}

/// BALL-CUT (LEDGER SR1718): a circle on a ball that is neither a parallel nor a meridian (a neck on a ball, cut across) has no straight line in the
/// ball's own angles; it was read as one. Refused by name until such a face is meshed. No body made here has one, so an edge is tilted by hand.
#[test]
fn a_tilted_circle_on_a_ball_is_refused_by_name() {
    let mesh = |b: &brep_core::Brep| mesh_general(b, &MeshParams { h: 3.0, max_elements: 400_000 }, &SizeField { per_quarter_turn: Some(2), faces: vec![], grade: 1.6 }, T);
    let (b, _) = band();
    assert!(mesh(&b).is_ok(), "a band between two parallels is meshed");
    let rim = b.edges.iter().position(|e| matches!(e.curve, brep_core::Curve::Circle { f, r } if f.o.z > 1.0 && r > 5.0)).unwrap();
    for deg in [3.0f64, 40.0, 70.0] {
        let mut cut = b.clone();
        let brep_core::Curve::Circle { f, r } = cut.edges[rim].curve.clone() else { unreachable!() };
        let (s, c) = deg.to_radians().sin_cos();
        let z = f.z * c + f.y * s;
        cut.edges[rim].curve = brep_core::Curve::Circle { f: brep_core::Frame { z, y: f.y * c - f.z * s, ..f }, r };
        let e = mesh(&cut).unwrap_err();
        println!("{deg} degrees: {e}");
        assert!(matches!(e, Refusal::UnsupportedSurface { kind: SurfaceKind::Sphere, .. }), "{deg}: {e}");
    }
}
