//! VUGVOLGENERAL (SR1341): the general road on the brief's bodies, against closed forms.
//!
//! References, each derived where used:
//! - the bodies' exact volumes in closed form (boxes; pi r^2 L for a cylinder; the quarter-round fillet removes
//!   (r^2 - pi r^2 / 4) L), each also brep_core's `properties` to 1e-9 (brep_core's own tests hold mass to 1e-9);
//! - each brep face's exact area from brep_core (a copy of the body whose one shell is that face: mass.rs sums faces);
//! - the quadratic geometry's order: a T10 face whose mid nodes lie on a circle leaves a circular-minus-parabolic
//!   segment of order r^2 phi^5 per arc piece (SR1329, tests/common `deficit`), so with n pieces per quarter turn the
//!   volume error falls as n^-4 (observed rate printed, pinned >= PIN_RATE).
//! Every mesh also passes tests/bodies `verify`: conformity, positive corners, det J > 0 at the corners and fea_core's
//! TET4 / TET11 points, one Name per boundary triangle on its face's surface, every brep vertex a node, every brep edge
//! a chain of mesh edges, per-Name areas.

mod bodies;
mod common;
use bodies::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::time::Instant;
use volmesh_core::{
    BodyMesh, GeneralMesh, MIN_GENERAL_DIHEDRAL_DEG, MeshParams, Profile, Refusal, SizeField, SurfaceKind, Sweep, mesh_body,
    mesh_general, mesh_general_rounds, mesh_sweep,
};

fn q(n: u32) -> SizeField {
    SizeField { per_quarter_turn: Some(n), faces: vec![], grade: 1.3 }
}

fn run(name: &str, b: &brep_core::Brep, h: f64, f: &SizeField) -> (GeneralMesh, f64) {
    let t = Instant::now();
    let g = mesh_general(b, &MeshParams { h, max_elements: 2_000_000 }, f, T).unwrap_or_else(|e| panic!("{name}: {e}"));
    (g, t.elapsed().as_secs_f64() * 1e3)
}

fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}

/// The largest |r - radius| over the nodes of the boundary triangles on cylinder faces of that radius about the z axis
/// through (cx, cy).
fn off_circle(g: &GeneralMesh, b: &brep_core::Brep, cx: f64, cy: f64, radius: f64) -> f64 {
    let mut worst: f64 = 0.0;
    for bt in &g.mesh.boundary {
        let Some(brep_core::Entity::Face(fi)) = b.find(bt.face) else { continue };
        if !matches!(b.faces[fi as usize].surface, brep_core::Surface::Cylinder { r, .. } if (r - radius).abs() < 1e-12) {
            continue;
        }
        for &n in &bt.nodes {
            let p = g.mesh.nodes[n as usize];
            worst = worst.max(((p.x - cx).hypot(p.y - cy) - radius).abs());
        }
    }
    worst
}

/// (label, body, far field, field, the closed-form volume, planar?).
fn fixtures() -> Vec<(&'static str, brep_core::Brep, f64, SizeField, f64, bool)> {
    vec![
        ("(a) bar 10x10x100", bar(), 5.0, SizeField::new(), 1e4, true),
        ("(b) plate 40x30x10 minus r5", plate_hole(), 5.0, q(4), 12000.0 - 250.0 * PI, false),
        ("(b) Kirsch quarter t5", kirsch_quarter(5.0), 10.0, q(4), 5.0 * (1e4 - 25.0 * PI), false),
        ("(c) L bracket", bracket(), 5.0, SizeField::new(), 15600.0, true),
        ("(d) boss r5", boss(), 5.0, q(4), 12000.0 + 250.0 * PI, false),
        ("(e) fillet r3", filleted(), 5.0, q(4), 12000.0 - (9.0 - 9.0 * PI / 4.0) * 10.0, false),
        ("(f) round pocket r5", round_pocket(), 5.0, q(4), 12000.0 - 150.0 * PI, false),
        ("(f) square pocket", square_pocket(), 5.0, SizeField::new(), 11000.0, true),
        ("(h) thin 20x10x1 at h5", thin(), 5.0, SizeField::new(), 200.0, true),
        // VOLMESH-PLATE-Q2 (SR1567): three meshes an untangled vertex left at 5 degrees, lifted to the band.
        ("(m) plate minus r5, q 2", plate_hole(), 5.0, q(2), 12000.0 - 250.0 * PI, false),
        ("(m) round pocket r5, q 2", round_pocket(), 5.0, q(2), 12000.0 - 150.0 * PI, false),
        ("(m) bar 10x10x30 minus r2, q 4", bar_hole(), 5.0, q(4), 3000.0 - 120.0 * PI, false),
        // VOLMESH-SHARP-KEYWAY (SR1570): the band held between the new limits and the old (edges 90 -> 60, face corners
        // 60 -> 36 on this road): sweep edges at 80, 70, 60 degrees, a part-way flat's end-wall corner at 40 and 36.
        ("(k) wedge edge 80", wedge(80.0), 5.0, SizeField::new(), wedge_volume(80.0), true),
        ("(k) wedge edge 70", wedge(70.0), 5.0, SizeField::new(), wedge_volume(70.0), true),
        ("(k) wedge edge 60", wedge(60.0), 5.0, SizeField::new(), wedge_volume(60.0), true),
        ("(k) flat corner 40", part_flat(40.0), 5.0, SizeField::new(), 16000.0 - 1000.0 * (40.0f64).to_radians().tan(), true),
        ("(k) flat corner 36", part_flat(36.0), 5.0, SizeField::new(), 16000.0 - 1000.0 * (36.0f64).to_radians().tan(), true),
    ]
}

/// SR1570: the wedge prism's closed-form volume.
fn wedge_volume(deg: f64) -> f64 {
    20.0 * 20.0 * (80.0 - 20.0 / deg.to_radians().tan()) / 2.0
}

/// Every fixture: the generic checks, the volume against its closed form (planar bodies to 1e-12 relative, curved ones
/// to the T10 geometry's measured bound), the dihedral band, the figures a reader sizes a study from.
#[test]
fn every_fixture_meshes_and_holds_its_closed_forms() {
    println!("| fixture | nodes | T10 | dihedral min .. max | worst det J / 6V | flat area rel | curved area rel | volume rel | rounds (why) | quality ins / relocated / bad before -> after | ms |");
    let (mut dmin, mut dmax, mut flat, mut curved, mut vcurved) = (180.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (name, b, h, f, exact, planar) in fixtures() {
        let m = brep_core::properties(&b, T).unwrap();
        assert!(rel(m.volume, exact) < 1e-9, "{name}: brep volume {} vs {exact}", m.volume);
        let (g, ms) = run(name, &b, h, &f);
        let r = verify(name, &b, &g);
        let st = g.stats;
        let why: Vec<&str> = g.log.iter().map(|l| l.0).collect();
        println!(
            "| {name} | {} | {} | {:.2} .. {:.2} | {:.4} | {:.1e} | {:.1e} | {:.1e} | {} {:?} | {} / {} / {} -> {} | {ms:.0} |",
            st.nodes, st.elements, st.min_dihedral_deg, st.max_dihedral_deg, r.jac_min, r.flat_area_worst, r.curved_area_worst,
            rel(st.volume, exact), st.rounds, why, st.quality_inserted, st.relocated, st.bad_before, st.bad_after
        );
        assert!(st.min_dihedral_deg >= MIN_GENERAL_DIHEDRAL_DEG);
        dmin = dmin.min(st.min_dihedral_deg);
        dmax = dmax.max(st.max_dihedral_deg);
        flat = flat.max(r.flat_area_worst);
        if planar {
            assert!(rel(st.volume, exact) < 1e-12, "{name}: volume rel {:e}", rel(st.volume, exact));
            assert!(r.flat_area_worst < 1e-12, "{name}: flat face area rel {:e}", r.flat_area_worst);
        } else {
            // The T10 arc's error goes as the piece to the fourth: 2 per quarter turn is held to 16 times the pins at 4.
            let k = if f.per_quarter_turn == Some(2) { 16.0 } else { 1.0 };
            curved = curved.max(r.curved_area_worst / k);
            vcurved = vcurved.max(rel(st.volume, exact) / k);
        }
    }
    println!("band over the fixtures: dihedral {dmin:.3} .. {dmax:.3}; flat area worst {flat:e}; curved area worst {curved:e}; curved volume worst {vcurved:e}");
    // Pinned from the measured run (results.md), with margin.
    assert!(dmin >= PIN_DIHEDRAL.0 && dmax <= PIN_DIHEDRAL.1, "dihedral band {dmin} .. {dmax}");
    assert!(curved < PIN_CURVED_AREA && vcurved < PIN_CURVED_VOLUME && flat < PIN_FLAT_AREA, "{curved} {vcurved} {flat}");
}

const PIN_DIHEDRAL: (f64, f64) = (9.0, 176.0);
const PIN_CURVED_AREA: f64 = 1e-5;
const PIN_CURVED_VOLUME: f64 = 2e-6;
const PIN_FLAT_AREA: f64 = 3e-5;

/// Sharp curved features: every node of a hole wall lies ON its circle (corners and mid-edge nodes: the chain on the rim
/// circles, the unrolled midpoint on the wall), r 5 through the plate and r 10 in the Kirsch quarter; the same body twice
/// gives the same bytes.
#[test]
fn hole_walls_are_on_their_circles_and_meshes_are_deterministic() {
    let b = plate_hole();
    let (g, _) = run("plate", &b, 5.0, &q(4));
    let w = off_circle(&g, &b, 20.0, 15.0, 5.0);
    println!("plate minus r5: hole-wall nodes largest |r - 5| = {w:e} mm");
    assert!(w <= 1e-12);
    let k = kirsch_quarter(5.0);
    let (gk, _) = run("kirsch", &k, 10.0, &q(4));
    let wk = off_circle(&gk, &k, 0.0, 0.0, 10.0);
    println!("Kirsch quarter: hole-wall nodes largest |r - 10| = {wk:e} mm");
    assert!(wk <= 1e-12);
    for (name, body, h, f) in [("plate", b.clone(), 5.0, q(4)), ("bracket", bracket(), 5.0, SizeField::new())] {
        let (a, _) = run(name, &body, h, &f);
        let (c, _) = run(name, &body, h, &f);
        assert_eq!(digest(&a.mesh), digest(&c.mesh), "{name}: not deterministic");
        println!("{name}: digest 0x{:016x} twice", digest(&a.mesh));
    }
}

/// The curved geometry converges at the quadratic edges' order: the plate minus r 5 at 2, 4, 8 pieces per quarter turn;
/// the volume error against 12000 - 250 pi and the hole wall's area error against brep's 100 pi, with the observed rates.
#[test]
fn curved_volume_converges_at_the_quadratic_rate() {
    let b = plate_hole();
    let wall = (0..b.faces.len()).find(|&i| matches!(b.faces[i].surface, brep_core::Surface::Cylinder { .. })).unwrap();
    let exact = 12000.0 - 250.0 * PI;
    let mut errs = Vec::new();
    for n in [2u32, 4, 8] {
        let (g, ms) = run("plate", &b, 5.0, &q(n));
        let mut a = 0.0;
        for bt in g.mesh.boundary.iter().filter(|bt| bt.face == b.faces[wall].id) {
            let x: [volmesh_core::Vec3; 6] = std::array::from_fn(|k| g.mesh.nodes[bt.nodes[k] as usize]);
            a += volmesh_core::t6_area(&x);
        }
        let (ev, ea) = (rel(g.stats.volume, exact), rel(a, 100.0 * PI));
        println!("n {n}: {} T10, volume rel {ev:e}, wall area rel {ea:e}, {ms:.0} ms", g.stats.elements);
        errs.push((ev, ea));
    }
    for (k, w) in errs.windows(2).enumerate() {
        let (rv, ra) = ((w[0].0 / w[1].0).log2(), (w[0].1 / w[1].1).log2());
        println!("  n {} -> {}: observed rate: volume {rv:.3}, wall area {ra:.3} (theory 4)", 2 << k, 4 << k);
        // At n 2 the rim's pieces are set by the protection's sizes, not the curvature count (n 2 and n 4 give nearly
        // the same mesh, measured), so the rate's premise holds from n 4 on, where it is asserted.
        if k >= 1 {
            assert!(rv >= PIN_RATE && ra >= PIN_RATE, "rate {rv} / {ra}");
        }
    }
}

/// Measured (results.md); theory 4.
const PIN_RATE: f64 = 3.0;

fn swept_body(s: &Sweep) -> brep_core::Brep {
    match *s {
        Sweep::Extrude { profile, frame, dir, length } => brep_core::extrude(profile, &frame, dir, length, T).unwrap(),
        Sweep::Revolve { profile, frame, axis_o, axis_d, angle } => brep_core::revolve(profile, &frame, axis_o, axis_d, angle, T).unwrap(),
    }
}

/// (i) Every SR1329 swept fixture by BOTH roads at the same h: volume against the body, element count, quality; the
/// hemisphere (a sphere face) refuses UnsupportedSurface and the cone frustum SharpEdge (MESH-QUADRIC SR1522: was
/// UnsupportedSurface Cone) on the general road by name; the kite's body
/// is refused by brep_core's validate.
#[test]
fn every_swept_fixture_on_both_roads() {
    let (bar, qp, an, wa, sh) = (common::bar(), common::quarter_plate(), common::annulus(), common::wall(), common::shaft());
    let cases: Vec<(&str, Sweep, f64)> = vec![
        ("bar x100", common::extrude_z(&bar, 100.0), 5.0),
        ("quarter plate x2", common::extrude_z(&qp, 2.0), 5.0),
        ("annulus x10", common::extrude_z(&an, 10.0), 5.0),
        ("wall revolved", common::revolve_y(&wa, TAU), 5.0),
        ("shaft revolved", common::revolve_y(&sh, TAU), 4.5),
    ];
    println!("| fixture | h | swept T10 | general T10 | swept volume rel | general volume rel | swept dihedral | general dihedral |");
    for (name, s, h) in cases {
        let body = swept_body(&s);
        let sw = mesh_sweep(&s, &MeshParams { h, max_elements: 2_000_000 }, T).unwrap();
        let (g, _) = run(name, &body, h, &SizeField::new());
        verify(name, &body, &g);
        let bv = sw.stats().body_volume;
        println!(
            "| {name} | {h} | {} | {} | {:.1e} | {:.1e} | {:.2} .. {:.2} | {:.2} .. {:.2} |",
            sw.stats().elements, g.stats.elements, rel(sw.stats().volume, bv), rel(g.stats.volume, bv),
            sw.stats().min_dihedral_deg, sw.stats().max_dihedral_deg, g.stats.min_dihedral_deg, g.stats.max_dihedral_deg
        );
        assert!(rel(g.stats.volume, bv) < PIN_SWEPT_VOLUME, "{name}: general volume rel {:e}", rel(g.stats.volume, bv));
    }
    // The hemisphere and the kite: a sphere face and cone faces, refused by name.
    let pt = |x: f64, y: f64| volmesh_core::Vec2::new(x, y);
    use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
    let arc = geom_core::Arc2 { centre: pt(0.0, 0.0), radius: 10.0, start: 0.0, sweep: FRAC_PI_2 };
    let hemi = Profile {
        outer: PLoop {
            edges: vec![
                PEdge::Line { from: pt(0.0, 0.0), to: pt(10.0, 0.0), src: volmesh_core::EntityId(0) },
                PEdge::Arc { arc, src: volmesh_core::EntityId(1) },
                PEdge::Line { from: pt(0.0, 10.0), to: pt(0.0, 0.0), src: volmesh_core::EntityId(2) },
            ],
            area: 25.0 * PI,
        },
        holes: vec![],
    };
    // The kite (a vertex ON the revolve axis): brep_core's own validate refuses its body (Euler, chi 1) at this base, so
    // the general road names brep's refusal; the swept road, which never validates, meshes it (SR1329's refuse.rs).
    let kite = Profile { outer: common::lines(&[(0.0, 0.0), (8.0, -6.0), (12.0, 0.0), (8.0, 6.0)]), holes: vec![] };
    let r = mesh_general(&swept_body(&common::revolve_y(&kite, TAU)), &MeshParams { h: 2.0, max_elements: 2_000_000 }, &SizeField::new(), T);
    println!("kite: {r:?}");
    assert!(matches!(r, Err(Refusal::Brep(brep_core::Refusal::Euler { .. }))));
    // VOLMESH-SHARP-KEYWAY (SR1570): the frustum r 5 to 3 over 10 (rims 78.69 / 101.31) is taken now; a frustum r 5 to 3
    // over 1 has its rim at 26.57 degrees, under 60.
    let cone = brep_core::primitives::cone(5.0, 3.0, 1.0, T).unwrap();
    let r = mesh_general(&swept_body(&common::revolve_y(&hemi, TAU)), &MeshParams { h: 2.0, max_elements: 2_000_000 }, &SizeField::new(), T);
    let Err(e @ Refusal::UnsupportedSurface { kind: SurfaceKind::Sphere, .. }) = r else { panic!("hemisphere: {r:?}") };
    println!("hemisphere: {e}");
    // MESH-QUADRIC (SR1522): the frustum's cone face is taken now; the body is refused by the edge rule every body has
    // (its rim at 26.57 degrees, under 60): was UnsupportedSurface Cone.
    let r = mesh_general(&cone, &MeshParams { h: 2.0, max_elements: 2_000_000 }, &SizeField::new(), T);
    let Err(e @ Refusal::SharpEdge { .. }) = r else { panic!("cone frustum: {r:?}") };
    println!("cone frustum: {e}");
}

/// Measured (results.md); the general road's curved volume at 45 degree pieces.
const PIN_SWEPT_VOLUME: f64 = 1e-4;

/// `mesh_body` chooses: the plain extruded bar takes the swept road, bit for bit `mesh_sweep`'s mesh; the bar with a
/// filleted edge takes the general road.
#[test]
fn mesh_body_chooses_the_road() {
    let p = common::bar();
    let s = common::extrude_z(&p, 30.0);
    let b = swept_body(&s);
    let params = MeshParams { h: 5.0, max_elements: 1_000_000 };
    let BodyMesh::Swept(sw) = mesh_body(&b, &s, &params, T).unwrap() else { panic!("the plain bar is one sweep") };
    assert_eq!(digest(&sw.mesh), digest(&mesh_sweep(&s, &params, T).unwrap().mesh));
    let e = b.edges.iter().find(|e| e.name.role == brep_core::Role::Sweep).unwrap().id;
    let f = brep_core::fillet(&b, &[e], 2.0, T).unwrap();
    let BodyMesh::General(g) = volmesh_core::mesh_body_sized(&f, &s, &MeshParams { h: 5.0, max_elements: 1_000_000 }, &q(4), T).unwrap() else {
        panic!("the filleted bar is not one sweep")
    };
    verify("filleted bar", &f, &g);
    println!("plain bar: swept, {}; filleted bar: general, {}", sw.stats(), g.stats);
}

/// UNTANGLING (module doc step 7, general.rs `untangle`): the bar 10 x 10 x 30 minus a through hole r 2 at h 5 under 4
/// per quarter turn, whose curved T10 behind the concave wall the sagitta inverts, meshes within THREE rounds because
/// the inverted elements' interior vertices are moved (measured without the step: 30 rounds of "inverted" restarts,
/// 737 s); every closed form of `verify` holds and the moves are counted.
#[test]
fn a_curved_element_its_wall_inverts_is_untangled() {
    let cut = bar_hole();
    let g = mesh_general_rounds(&cut, &MeshParams { h: 5.0, max_elements: 2_000_000 }, &q(4), 3, T).unwrap_or_else(|e| panic!("bar minus r 2: {e}"));
    println!("bar minus r 2: {}; log {:?}", g.stats, g.log);
    let r = verify("bar minus r 2", &cut, &g);
    println!("{r:?}");
    assert!(g.stats.untangled > 0, "the step moved vertices: {}", g.stats.untangled);
    assert!(g.stats.min_dihedral_deg >= MIN_GENERAL_DIHEDRAL_DEG);
    assert!(off_circle(&g, &cut, 5.0, 5.0, 2.0) <= 1e-9);
}
