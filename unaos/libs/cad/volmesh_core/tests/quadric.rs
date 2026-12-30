//! MESH-QUADRIC (LEDGER SR1522): the general road on cone and torus faces, and the plane / cylinder meshes it
//! must leave bit for bit as they were.
//!
//! The digests below were taken at fe42b7052 (before MESH-QUADRIC) by this file's `plane_and_cylinder_meshes_are_unchanged`
//! with its pins printed, not asserted; every fixture of tests/general.rs and the plate at two more curvature sizes.

mod bodies;
mod common;
use bodies::*;
use volmesh_core::{MeshParams, SizeField, mesh_general};

fn q(n: u32) -> SizeField {
    SizeField { per_quarter_turn: Some(n), faces: vec![], grade: 1.3 }
}

/// (label, body, far field, field) — tests/general.rs `fixtures()` and two more plate fields.
fn plane_cylinder() -> Vec<(&'static str, brep_core::Brep, f64, SizeField)> {
    vec![
        ("bar", bar(), 5.0, SizeField::new()),
        ("plate minus r5", plate_hole(), 5.0, q(4)),
        ("Kirsch quarter t5", kirsch_quarter(5.0), 10.0, q(4)),
        ("L bracket", bracket(), 5.0, SizeField::new()),
        ("boss r5", boss(), 5.0, q(4)),
        ("fillet r3", filleted(), 5.0, q(4)),
        ("round pocket r5", round_pocket(), 5.0, q(4)),
        ("square pocket", square_pocket(), 5.0, SizeField::new()),
        ("thin 20x10x1", thin(), 5.0, SizeField::new()),
        ("plate minus r5 q2", plate_hole(), 5.0, q(2)),
        ("plate minus r5 q8", plate_hole(), 5.0, q(8)),
    ]
}

/// Measured at fe42b7052 (the base): the digest of each mesh above. VOLMESH-THIN (LEDGER SR1539) moved three, each by a
/// protection restart between faces sharing no edge that a wall source now settles (old -> new, T10): the Kirsch quarter
/// 0x67705d2bf4fb7375 -> 0x38fb61623bae2fe6 (2,390 -> 3,280; Kt n 4 3.0741 -> 3.0550 against Heywood 3.0322), the L
/// bracket 0x96ddd196243d4842 -> 0x735b774cef5c5804 (5,978 -> 6,362; energy 62.1866 -> 62.3205 N mm), the thin plate
/// 0xd509a47f8fc02760 -> 0x2c37e15b20ff5a39 (1,133 -> 1,379; plane-strain tip -0.869 % -> -0.727 % of strip theory).
/// VOLMESH-PLATE-Q2 (LEDGER SR1567) moved one: the plate at 2 per quarter turn 0x3fed363995f32b79 -> 0x72aec751c06c19c1
/// (2,894 T10 both; least dihedral 5.07 -> 9.08; its peak pulled 337.866 -> 337.875 MPa, fea_core tests/lifted.rs). MEND
/// (LEDGER SR1619) moved one: the plate at 4 per quarter turn 0x222f2b44337b4b26 -> 0x7a1a3dbf69f485a0 (10,101 T10 both, one
/// vertex moved; least scaled Jacobian 0.0054 -> 0.147; its solve: fea_core tests/lifted.rs).
const BASE_DIGESTS: [u64; 11] = [
    0xce155c14d5292a6d,
    0x7a1a3dbf69f485a0,
    0x38fb61623bae2fe6,
    0x735b774cef5c5804,
    0x30c9960ffc5f3f89,
    0x3a031e3524b9c01d,
    0x25ae5ba36d63d153,
    0x201c151e4b9561e2,
    0x2c37e15b20ff5a39,
    0x72aec751c06c19c1,
    0x541f534169acf6ce,
];

#[test]
fn plane_and_cylinder_meshes_are_unchanged() {
    let mut got = Vec::new();
    for (name, b, h, f) in plane_cylinder() {
        let g = mesh_general(&b, &MeshParams { h, max_elements: 2_000_000 }, &f, T).unwrap_or_else(|e| panic!("{name}: {e}"));
        let d = digest(&g.mesh);
        println!("{name}: digest 0x{d:016x} ({} tetrahedra)", g.mesh.tets.len());
        got.push(d);
    }
    println!("pins: {got:#018x?}");
    assert_eq!(got.as_slice(), BASE_DIGESTS.as_slice());
}

// ---- The curved faces (cone, sphere, torus) ----

use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use volmesh_core::{EntityId, GeneralMesh, Refusal, SurfaceKind, Vec2, Vec3};

fn xz() -> brep_core::Frame {
    brep_core::Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap()
}

/// A piece of a revolve profile from its start point (radius, height): a line to the next, or an arc (centre, r, start
/// angle, sweep) to the next.
enum P {
    L,
    A(f64, f64, f64, f64, f64),
}

fn lp(pieces: &[(f64, f64, P)]) -> PLoop {
    let n = pieces.len();
    let mut area = 0.0;
    let mut edges = Vec::new();
    for i in 0..n {
        let (x0, y0, ref p) = pieces[i];
        let (x1, y1, _) = pieces[(i + 1) % n];
        match *p {
            P::L => {
                area += (x0 * y1 - x1 * y0) / 2.0;
                edges.push(PEdge::Line { from: Vec2::new(x0, y0), to: Vec2::new(x1, y1), src: EntityId(i as u32) });
            }
            P::A(cx, cy, r, start, sweep) => {
                let end = start + sweep;
                area += 0.5 * (r * r * sweep + cx * r * (end.sin() - start.sin()) - cy * r * (end.cos() - start.cos()));
                let arc = geom_core::Arc2 { centre: Vec2::new(cx, cy), radius: r, start, sweep };
                edges.push(PEdge::Arc { arc, src: EntityId(i as u32) });
            }
        }
    }
    PLoop { edges, area }
}

fn revolved(pieces: &[(f64, f64, P)]) -> brep_core::Brep {
    let p = volmesh_core::Profile { outer: lp(pieces), holes: vec![] };
    brep_core::revolve(&p, &xz(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// The stepped shaft about z: a 1 x 1 chamfer (cone) from rho 7 at z 0 to rho 8 at z 1, r 8 to z 10, a concave r 1
/// shoulder fillet (torus, its tube centred at rho 9, z 10) to rho 9 at z 11, the shoulder out to r 12, r 12 to z 15.
fn shaft() -> brep_core::Brep {
    revolved(&[
        (0.0, 0.0, P::L),
        (7.0, 0.0, P::L),
        (8.0, 1.0, P::L),
        (8.0, 10.0, P::A(9.0, 10.0, 1.0, PI, -FRAC_PI_2)),
        (9.0, 11.0, P::L),
        (12.0, 11.0, P::L),
        (12.0, 15.0, P::L),
        (0.0, 15.0, P::L),
    ])
}

/// Pappus, piece by piece: the frustum pi/3 (49 + 56 + 64); r 8 over 9; the fillet zone pi int_0^1 (9 - sqrt(1 - t^2))^2
/// dt = pi (82 - 1/3 - 4.5 pi); r 12 over 4.
fn shaft_volume() -> f64 {
    PI * 169.0 / 3.0 + PI * 64.0 * 9.0 + PI * (82.0 - 1.0 / 3.0 - 4.5 * PI) + PI * 144.0 * 4.0
}

/// The ring torus: the disc r 2 at rho 10 revolved a full turn (2 pi^2 R r^2).
fn ring() -> brep_core::Brep {
    let arc = geom_core::Arc2 { centre: Vec2::new(10.0, 0.0), radius: 2.0, start: 0.0, sweep: TAU };
    let p = volmesh_core::Profile { outer: PLoop { edges: vec![PEdge::Arc { arc, src: EntityId(0) }], area: 4.0 * PI }, holes: vec![] };
    brep_core::revolve(&p, &xz(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// SR1341's boss (plate 40 x 30 x 10, r 5 boss to z 20) with its top rim chamfered 1 x 1: a ring of area 1/2 at radius
/// 5 - 1/3 removed (pi 14 / 3). tests/general_refuse.rs refused it UnsupportedSurface Cone before MESH-QUADRIC.
fn chamfered_boss() -> brep_core::Brep {
    let b = boss();
    let rim = b.edges.iter().position(|e| matches!(e.curve, brep_core::Curve::Circle { .. }) && e.curve.point(e.t0).z > 19.0).unwrap();
    brep_core::chamfer(&b, &[b.edges[rim].id], 1.0, 1.0, T).unwrap()
}

/// FILLET-CHAIN (SR1524): a block 60 x 40 x 20 less a rounded pocket 40 x 20 (R 5) 10 deep, its floor's tangent chain of
/// four lines and four quarter arcs filleted r 2 (four cylinder blends, four torus patches): brep_core tests/fillet_chain.rs
/// holds its volume, 40214.601836602546 + A (80 + 2 pi (R - d)), A = r^2 (1 - pi/4), d = r (10 - 3 pi) / (3 (4 - pi)).
fn filleted_pocket() -> (brep_core::Brep, f64) {
    let rounded = |x0: f64, y0: f64, x1: f64, y1: f64, r: f64| {
        let c = [(x1 - r, y0 + r), (x1 - r, y1 - r), (x0 + r, y1 - r), (x0 + r, y0 + r)];
        let s = [(x0 + r, y0), (x1, y0 + r), (x1 - r, y1), (x0, y1 - r)];
        let e = [(x1 - r, y0), (x1, y1 - r), (x0 + r, y1), (x0, y0 + r)];
        let mut edges = Vec::new();
        for k in 0..4 {
            edges.push(PEdge::Line { from: Vec2::new(s[k].0, s[k].1), to: Vec2::new(e[k].0, e[k].1), src: EntityId(2 * k as u32) });
            let arc = geom_core::Arc2 { centre: Vec2::new(c[k].0, c[k].1), radius: r, start: -FRAC_PI_2 + FRAC_PI_2 * k as f64, sweep: FRAC_PI_2 };
            edges.push(PEdge::Arc { arc, src: EntityId(2 * k as u32 + 1) });
        }
        PLoop { edges, area: (x1 - x0) * (y1 - y0) - (4.0 - PI) * r * r }
    };
    let prism = |l: PLoop, z0: f64, z1: f64| {
        let f = brep_core::Frame::new(Vec3::new(0.0, 0.0, z0), Vec3::Z, Vec3::X).unwrap();
        brep_core::extrude(&volmesh_core::Profile { outer: l, holes: vec![] }, &f, Vec3::Z, z1 - z0, T).unwrap()
    };
    let b = brep_core::difference(&boxb(0.0, 0.0, 0.0, 60.0, 40.0, 20.0), &prism(rounded(10.0, 10.0, 50.0, 30.0, 5.0), 10.0, 21.0), T).unwrap();
    let floor = b.faces.iter().position(|f| matches!(f.surface, brep_core::Surface::Plane { f: pf } if (pf.o.z - 10.0).abs() < 1e-9 && pf.z.z.abs() > 0.5)).unwrap();
    let lp = b.face_loops(floor as u32).next().unwrap();
    let ids: Vec<brep_core::Id> = b.loops[lp as usize].coedges.iter().map(|&c| b.edges[b.coedges[c as usize].edge as usize].id).collect();
    let f = brep_core::fillet(&b, &ids, 2.0, T).unwrap();
    let (a, d) = (4.0 * (1.0 - PI / 4.0), 2.0 * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI)));
    (f, 40214.601836602546 + a * (80.0 + 2.0 * PI * (5.0 - d)))
}

/// The largest distance from its face's TRUE surface over every node (corners and mid nodes) of every boundary
/// triangle on a cone, sphere or torus face.
fn off_surface(g: &GeneralMesh, b: &brep_core::Brep) -> (f64, usize) {
    let (mut worst, mut n) = (0.0f64, 0usize);
    for bt in &g.mesh.boundary {
        let Some(brep_core::Entity::Face(fi)) = b.find(bt.face) else { continue };
        let s = b.faces[fi as usize].surface;
        if !matches!(s.kind(), SurfaceKind::Cone | SurfaceKind::Sphere | SurfaceKind::Torus) {
            continue;
        }
        for &k in &bt.nodes {
            worst = worst.max(s.distance(g.mesh.nodes[k as usize]));
            n += 1;
        }
    }
    (worst, n)
}

fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}

/// Measured (sr1522 evidence): the worst node off its true curved surface, and each body's volume at its field.
const PIN_OFF_SURFACE: f64 = 1e-12;

fn curved(bodies: Vec<(&str, brep_core::Brep, f64, SizeField, f64)>, rounds: u32) {
    println!("| body | nodes | T10 | dihedral min | curved nodes | worst off surface | brep volume rel | mesh volume rel | rounds | ms |");
    for (name, b, h, f, exact) in bodies {
        let m = brep_core::properties(&b, T).unwrap();
        assert!(rel(m.volume, exact) < 1e-9, "{name}: brep {} vs {exact}", m.volume);
        let t = std::time::Instant::now();
        let g = mesh_general(&b, &MeshParams { h, max_elements: 2_000_000 }, &f, T).unwrap_or_else(|e| panic!("{name}: {e}"));
        let ms = t.elapsed().as_secs_f64() * 1e3;
        println!("DIGEST {name}: 0x{:016x}", digest(&g.mesh));
        let r = verify(name, &b, &g);
        let (off, n) = off_surface(&g, &b);
        println!(
            "| {name} | {} | {} | {:.2} | {n} | {off:.1e} | {:.1e} | {:.1e} | {} | {ms:.0} | curved area rel {:.1e}",
            g.stats.nodes, g.stats.elements, g.stats.min_dihedral_deg, rel(m.volume, exact), rel(g.stats.volume, exact), g.stats.rounds, r.curved_area_worst
        );
        assert!(n > 0 && off <= PIN_OFF_SURFACE, "{name}: {off:e}");
        assert!(rel(g.stats.volume, exact) < PIN_VOLUME, "{name}: mesh volume rel {:e}", rel(g.stats.volume, exact));
        assert!(g.stats.rounds <= rounds, "{name}: {} rounds", g.stats.rounds);
    }
}

/// The stepped shaft: its cone chamfer and its torus shoulder fillet (the closing case's body).
#[test]
fn the_stepped_shaft_meshes_on_its_true_surfaces() {
    curved(vec![("stepped shaft (cone chamfer, torus fillet)", shaft(), 4.0, q(2), shaft_volume())], PIN_SHAFT_ROUNDS);
}

/// The ring torus at two curvature sizes (both seams, the whole tube) and SR1341's boss with its rim chamfered.
#[test]
fn the_ring_torus_and_a_chamfered_rim_mesh_on_their_true_surfaces() {
    curved(
        vec![
            ("ring torus R 10 r 2", ring(), 4.0, q(2), 2.0 * PI * PI * 10.0 * 4.0),
            ("ring torus R 10 r 2 at 4 per quarter", ring(), 4.0, q(4), 2.0 * PI * PI * 10.0 * 4.0),
            ("boss r 5, its rim chamfered 1 x 1 (was refused)", chamfered_boss(), 3.0, SizeField::new(), 12000.0 + 250.0 * PI - PI * 14.0 / 3.0),
        ],
        1,
    );
}

/// FILLET-CHAIN (SR1524): the filleted pocket floor meshes on its torus patches and cylinder blends.
#[test]
fn a_filleted_pocket_floor_meshes_on_its_true_surfaces() {
    let (b, v) = filleted_pocket();
    curved(vec![("rounded pocket, floor filleted r 2 (FILLET-CHAIN)", b, 6.0, q(2), v)], PIN_POCKET_ROUNDS);
}

/// Measured 1 round (sr1524 evidence).
const PIN_POCKET_ROUNDS: u32 = 2;

/// Measured (sr1522 evidence): the shaft at 2 pieces per quarter turn takes 6 rounds with the conformal coordinate,
/// each restart a curved element inverted at one of the solver's points or a tiling failure; the length along the
/// meridian took it 8 (the conformal coordinate's go-red, sr1522 evidence).
const PIN_SHAFT_ROUNDS: u32 = 6;

/// Measured (sr1522 evidence): the shaft 1.3e-5 and the ring 7.0e-4 at 2 pieces per quarter turn.
const PIN_VOLUME: f64 = 1e-3;

/// The shaft's curved faces converge at the quadratic geometry's order (2, 4 pieces per quarter turn): the worst curved
/// face area error against brep_core's (the cone, the torus, the two cylinders) falls with an observed rate printed and
/// pinned; the volume is held under PIN_VOLUME at both (its signed errors cancel: the concave fillet's adds, the convex
/// walls' remove, so it is no rate: measured 1.1e-7 at 2 and 1.1e-6 at 4); every node on its surface at both.
#[test]
#[ignore = "release: two shaft meshes, 2 and 4 pieces per quarter turn (sr1522 evidence pins the figures)"]
fn the_shafts_curved_faces_converge() {
    let exact = shaft_volume();
    let mut prev: Option<f64> = None;
    for n in [2u32, 4] {
        let g = mesh_general(&shaft(), &MeshParams { h: 4.0, max_elements: 2_000_000 }, &q(n), T).unwrap();
        let e = rel(g.stats.volume, exact);
        let r = verify("shaft", &shaft(), &g);
        let (off, _) = off_surface(&g, &shaft());
        print!("q {n}: {} T10, volume rel {e:.3e}, curved area rel {:.3e}, off surface {off:.1e}", g.stats.elements, r.curved_area_worst);
        assert!(e < PIN_VOLUME && off <= PIN_OFF_SURFACE);
        if let Some(p) = prev {
            let rate = (p / r.curved_area_worst).log2();
            println!(", area rate {rate:.2}");
            assert!(rate >= PIN_AREA_RATE, "area rate {rate}");
        } else {
            println!();
        }
        prev = Some(r.curved_area_worst);
    }
}

/// Measured 3.58 in release (sr1522 evidence: 8.05e-5 at 2 per quarter, 6.71e-6 at 4); the quadratic geometry's order
/// is 4.
const PIN_AREA_RATE: f64 = 3.0;

/// Still refused by name: the cone frustum, a cone face the road now takes, by the edge rule every body has. (The
/// hemisphere and the sphere band refused here before VOLMESH-SPHERE, SR1566, mesh now: tests/sphere.rs.)
#[test]
fn sharp_rims_are_refused_by_name() {
    // VOLMESH-SHARP-KEYWAY (SR1570): r 5 to 3 over 10 (rim 78.69) is taken now; over 1 its rim is 26.57, under 40 (60 until SR1715).
    let cone = brep_core::primitives::cone(5.0, 3.0, 1.0, T).unwrap();
    let r = mesh_general(&cone, &MeshParams { h: 2.0, max_elements: 2_000_000 }, &q(2), T);
    println!("cone frustum: {r:?}");
    assert!(matches!(r, Err(Refusal::SharpEdge { .. })));
}

/// KEY-SEAT, BALL-CUT (LEDGER SR1679, SR1718): what brep_core cuts since SR1930 and SR1935 and the mesher does not take is refused by name before a round: a
/// half-round key's seat in a shaft and in a taper (a crossing that is no whole turn) and a cross hole through a ball.
#[test]
fn a_part_crossing_and_a_cut_ball_are_refused_by_name() {
    use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
    let turn = |p: &[(f64, f64)]| {
        let xz = brep_core::Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap();
        brep_core::revolve(&poly(p), &xz, geom_core::Vec2::ZERO, geom_core::Vec2::new(0.0, 1.0), std::f64::consts::TAU, T).unwrap()
    };
    // The cutter: a disc r 6, 4 thick, its axis along y, set 4 deep into the side at z 20.
    let side = brep_core::Frame::new(Vec3::new(12.0, -2.0, 20.0), Vec3::Y, Vec3::X).unwrap();
    let disc = brep_core::extrude(&disc(0.0, 0.0, 6.0, 0.3), &side, side.z, 4.0, T).unwrap();
    let shaft = brep_core::difference(&turn(&[(0.0, 0.0), (10.0, 0.0), (10.0, 40.0), (0.0, 40.0)]), &disc, T).unwrap();
    let taper = brep_core::difference(&turn(&[(0.0, 0.0), (11.0, 0.0), (9.0, 40.0), (0.0, 40.0)]), &disc, T).unwrap();
    let a = 0.8f64;
    let arc = PEdge::Arc { arc: geom_core::Arc2 { centre: geom_core::Vec2::ZERO, radius: 10.0, start: -a, sweep: 2.0 * a }, src: volmesh_core::EntityId(1) };
    let (c, s) = (10.0 * a.cos(), 10.0 * a.sin());
    let v = |x: f64, y: f64| geom_core::Vec2::new(x, y);
    let line = |p: (f64, f64), q: (f64, f64), k: u32| PEdge::Line { from: v(p.0, p.1), to: v(q.0, q.1), src: volmesh_core::EntityId(k) };
    let edges = vec![line((0.0, -s), (c, -s), 0), arc, line((c, s), (0.0, s), 2), line((0.0, s), (0.0, -s), 3)];
    let area = 100.0 * (a - a.sin() * a.cos()) + 2.0 * c * s;
    let xz = brep_core::Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap();
    let ball = brep_core::revolve(&volmesh_core::Profile { outer: PLoop { edges, area }, holes: vec![] }, &xz, v(0.0, 0.0), v(0.0, 1.0), std::f64::consts::TAU, T).unwrap();
    let across = brep_core::Frame::new(Vec3::new(-20.0, 0.0, 0.0), Vec3::X, Vec3::Y).unwrap();
    // An eighth of it cut away by three planes through its middle: every edge a parallel or a meridian, and the face still no plain patch.
    let eighth = brep_core::extrude(&poly(&[(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]), &brep_core::Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 20.0, T).unwrap();
    let eighth = brep_core::difference(&ball, &eighth, T).unwrap();
    let ball = brep_core::difference(&ball, &brep_core::extrude(&disc_of(3.0), &across, across.z, 40.0, T).unwrap(), T).unwrap();
    for (name, b, curve) in [("a key seat in a shaft", shaft, true), ("a key seat in a taper", taper, true), ("a hole through a ball", ball, false), ("a ball less an eighth", eighth, false)] {
        let field = SizeField { per_quarter_turn: Some(2), faces: vec![], grade: 1.6 };
        let e = volmesh_core::mesh_general_watched(&b, &MeshParams { h: 4.0, max_elements: 100_000 }, &field, Default::default(), T, &mut |_| panic!("a round began")).unwrap_err();
        println!("{name}: {e}");
        assert!(if curve { matches!(e, Refusal::UnsupportedCurve { .. }) } else { matches!(e, Refusal::UnsupportedSurface { kind: brep_core::SurfaceKind::Sphere, .. }) }, "{name}: {e}");
    }
}

fn disc_of(r: f64) -> volmesh_core::Profile {
    disc(0.0, 0.0, r, 0.3)
}
