// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Fixtures for the study benchmarks (VUGFEASTATIC, LEDGER SR1333): the benchmark profiles at volmesh_core's own
//! dimensions (its tests/common holds the same bar, quarter plate and annulus; they are not exported, so they are rebuilt
//! here), the mesher call, a face Name finder by node predicate, the area-weighted face mean, the materials, and the
//! cost line every benchmark prints.

#![allow(dead_code)]

use std::f64::consts::{FRAC_PI_2, PI};
use std::time::Instant;

use fea_core::{Order, Ref, Road, Study, StudyResult, VolMesh, face_traction, run};
use geom_core::{Arc2, Tol, Vec2, Vec3};
use material_core::{Basis, Isotropic, Material, Model, Provenance, Sourced, Transverse, Unit};
use sketch_core::{Edge, EntityId, Loop, Profile};
use volmesh_core::{Frame, MeshParams, Sweep, mesh_sweep};

pub const T: Tol = Tol::DEFAULT;
/// Gravity, mm/s² (plan §3.1 units).
pub const G: f64 = 9810.0;

/// A closed polygon loop through `pts` (segment i from pts[i] to pts[i + 1], sketch entity i).
pub fn lines(pts: &[(f64, f64)]) -> Loop {
    let n = pts.len();
    let mut area = 0.0;
    let edges = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            area += (a.0 * b.1 - b.0 * a.1) / 2.0;
            Edge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(i as u32) }
        })
        .collect();
    Loop { edges, area }
}

/// A rectangular section w x d (the cantilever's 10 x 10).
pub fn rect(w: f64, d: f64) -> Profile {
    Profile { outer: lines(&[(0.0, 0.0), (w, 0.0), (w, d), (0.0, d)]), holes: vec![] }
}

/// volmesh_core's quarter plate: 100 x 100 with a quarter hole of radius 10 at the origin (the full plate W 200, d 20).
pub fn quarter_plate() -> Profile {
    let p = |x: f64, y: f64| Vec2::new(x, y);
    let mut edges = vec![
        Edge::Line { from: p(10.0, 0.0), to: p(100.0, 0.0), src: EntityId(0) },
        Edge::Line { from: p(100.0, 0.0), to: p(100.0, 100.0), src: EntityId(1) },
        Edge::Line { from: p(100.0, 100.0), to: p(0.0, 100.0), src: EntityId(2) },
        Edge::Line { from: p(0.0, 100.0), to: p(0.0, 10.0), src: EntityId(3) },
    ];
    edges.push(Edge::Arc { arc: Arc2 { centre: p(0.0, 0.0), radius: 10.0, start: FRAC_PI_2, sweep: -FRAC_PI_2 }, src: EntityId(4) });
    Profile { outer: Loop { edges, area: 1e4 - 25.0 * PI }, holes: vec![] }
}

/// The quarter annulus r_i .. r_o in the first quadrant (lines on the x and y axes, the two arcs).
pub fn quarter_annulus(ri: f64, ro: f64) -> Profile {
    let p = |x: f64, y: f64| Vec2::new(x, y);
    let edges = vec![
        Edge::Line { from: p(ri, 0.0), to: p(ro, 0.0), src: EntityId(0) },
        Edge::Arc { arc: Arc2 { centre: p(0.0, 0.0), radius: ro, start: 0.0, sweep: FRAC_PI_2 }, src: EntityId(1) },
        Edge::Line { from: p(0.0, ro), to: p(0.0, ri), src: EntityId(2) },
        Edge::Arc { arc: Arc2 { centre: p(0.0, 0.0), radius: ri, start: FRAC_PI_2, sweep: -FRAC_PI_2 }, src: EntityId(3) },
    ];
    Profile { outer: Loop { edges, area: PI * (ro * ro - ri * ri) / 4.0 }, holes: vec![] }
}

/// The profile extruded `length` along z, meshed at `h` by volmesh_core.
pub fn mesh(p: &Profile, length: f64, h: f64) -> VolMesh {
    let sw = Sweep::Extrude { profile: p, frame: Frame::WORLD, dir: Vec3::Z, length };
    mesh_sweep(&sw, &MeshParams { h, max_elements: 10_000_000 }, T).expect("mesh").mesh
}

/// The durable word (VUGSTUDYNAMES, SR1364: `VolMesh::face_ref`) of the one body face whose boundary triangles'
/// corners all satisfy `on` (asserting exactly one face does).
pub fn name_where(m: &VolMesh, on: impl Fn(Vec3) -> bool) -> Ref {
    let mut ids: Vec<fea_core::Id> = Vec::new();
    for b in &m.boundary {
        if b.nodes[..3].iter().all(|&i| on(m.nodes[i as usize])) && !ids.contains(&b.face) {
            ids.push(b.face);
        }
    }
    let whole: Vec<fea_core::Id> = ids
        .into_iter()
        .filter(|n| m.boundary.iter().filter(|b| b.face == *n).all(|b| b.nodes[..3].iter().all(|&i| on(m.nodes[i as usize]))))
        .collect();
    assert_eq!(whole.len(), 1, "expected one face, got {:?}", whole);
    m.face_ref(whole[0]).expect("the face's durable word mints")
}

/// The body face Id the durable word names on the mesh.
pub fn id_of(m: &VolMesh, r: &Ref) -> fea_core::Id {
    m.body.faces[m.face(r).expect("the word resolves") as usize].id
}

/// A word naming no face: the index word `r` with its segment index set to 99 (a cap's or a side's).
pub fn ghost_of(r: &Ref) -> Ref {
    match r {
        Ref::Name(n) => Ref::Name(fea_core::Name { b: 99, ..*n }),
        other => panic!("ghost_of takes an index word, got {:?}", other),
    }
}

/// Every node index on the face `name` (corners and mids for T10, corners for T4).
pub fn face_nodes(m: &VolMesh, name: &Ref, order: Order) -> Vec<usize> {
    let k = if order == Order::T10 { 6 } else { 3 };
    let id = id_of(m, name);
    let mut v: Vec<usize> = m.boundary.iter().filter(|b| b.face == id).flat_map(|b| b.nodes[..k].iter().map(|&i| i as usize)).collect();
    v.sort();
    v.dedup();
    v
}

/// The area-weighted mean displacement over the face (consistent weights ∫ N_k dA from `face_traction` with a unit
/// traction: the displacement work-conjugate to a uniform traction).
pub fn face_mean(m: &VolMesh, name: &Ref, r: &StudyResult) -> Vec3 {
    let k = if r.order == Order::T10 { 6 } else { 3 };
    let (mut s, mut w) = (Vec3::ZERO, 0.0);
    let id = id_of(m, name);
    for b in m.boundary.iter().filter(|b| b.face == id) {
        let coords: Vec<Vec3> = b.nodes[..k].iter().map(|&i| m.nodes[i as usize]).collect();
        let fe = face_traction(&coords, Vec3::X).unwrap();
        for j in 0..k {
            s += r.displacement[b.nodes[j] as usize] * fe[3 * j];
            w += fe[3 * j];
        }
    }
    s * (1.0 / w)
}

fn src(v: f64, u: Unit, what: &'static str) -> Option<Sourced> {
    Sourced::new(v, u, Basis::Typical, what, Provenance::Recalled).ok()
}

/// The isotropic benchmark fixture: E 200 GPa, nu 0.3 (plan §3.3's cantilever figures), S_y 235 MPa (the S235 yield,
/// so a factor of safety exists).
pub fn iso_fixture() -> Material {
    let s = "test fixture (plan §3.3 benchmark figures)";
    Material {
        id: "iso-benchmark".into(),
        model: Model::Isotropic(Isotropic {
            young: src(200000.0, Unit::MPa, s),
            poisson: src(0.3, Unit::One, s),
            yield_strength: src(235.0, Unit::MPa, s),
            ..Isotropic::default()
        }),
    }
}

/// A brittle isotropic fixture with an ultimate strength only (the MaxPrincipal criterion).
pub fn brittle_fixture() -> Material {
    let s = "test fixture (brittle, ultimate only)";
    Material {
        id: "brittle-fixture".into(),
        model: Model::Isotropic(Isotropic {
            young: src(3000.0, Unit::MPa, s),
            poisson: src(0.35, Unit::One, s),
            ultimate: src(50.0, Unit::MPa, s),
            ..Isotropic::default()
        }),
    }
}

/// The transversely isotropic fixture of fea_core's tests/orthotropic.rs (E_xy 3000, E_z 2000, nu_xy 0.35, nu_xz 0.3,
/// G_xz 900 MPa).
pub fn ti_fixture() -> Material {
    let s = |v: f64, u: Unit| Sourced::new(v, u, Basis::Measured, "test fixture", Provenance::Recalled).ok();
    Material {
        id: "ti-fixture".into(),
        model: Model::Transverse(Transverse {
            young_xy: s(3000.0, Unit::MPa),
            young_z: s(2000.0, Unit::MPa),
            poisson_xy: s(0.35, Unit::One),
            poisson_xz: s(0.3, Unit::One),
            shear_xz: s(900.0, Unit::MPa),
            ..Transverse::default()
        }),
    }
}

pub fn s235() -> Material {
    material_core::Library::builtin().get("steel-s235").unwrap().clone()
}

/// Run a study, timing it, and print the cost line every benchmark prints.
pub fn timed(label: &str, s: &Study) -> (StudyResult, f64) {
    let t = Instant::now();
    let r = run(s).unwrap_or_else(|e| panic!("{}: {}", label, e));
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let c = r.cost;
    println!(
        "  cost {}: nodes {} elements {} DOF {} held {} bytes {} road {:?} iterations {} residual {:.2e} balance force {:.2e} moment {:.2e} time {:.0} ms",
        label, c.nodes, c.elements, c.dofs, c.constrained, c.bytes, c.road, c.iterations, c.residual, r.balance.force_rel, r.balance.moment_rel, ms
    );
    (r, ms)
}

/// The same study on the other road: max |u_a − u_b| / max |u_a|.
pub fn cross(a: &StudyResult, b: &StudyResult) -> f64 {
    let um = a.displacement.iter().fold(0.0f64, |m, v| m.max(v.x.abs()).max(v.y.abs()).max(v.z.abs()));
    let d = a.displacement.iter().zip(&b.displacement).fold(0.0f64, |m, (x, y)| {
        let e = *x - *y;
        m.max(e.x.abs()).max(e.y.abs()).max(e.z.abs())
    });
    d / um
}

/// The bits of a result's displacement and nodal stress (determinism).
pub fn bits(r: &StudyResult) -> Vec<u64> {
    let mut v: Vec<u64> = r.displacement.iter().flat_map(|u| [u.x.to_bits(), u.y.to_bits(), u.z.to_bits()]).collect();
    v.extend(r.nodal_stress.iter().flat_map(|s| s.iter().map(|x| x.to_bits())));
    v
}

/// Run `s` on the envelope and on PCG; print both cost lines and the agreement; return (envelope, pcg, agreement).
pub fn both_roads(label: &str, s: &Study) -> (StudyResult, StudyResult, f64) {
    let mut e = s.clone();
    e.road = Road::Envelope;
    let mut p = s.clone();
    p.road = Road::Pcg;
    let (re, _) = timed(&format!("{} envelope", label), &e);
    let (rp, _) = timed(&format!("{} pcg", label), &p);
    let x = cross(&re, &rp);
    println!("  roads {}: max |u_pcg - u_env| / max |u_env| = {:.2e}", label, x);
    (re, rp, x)
}

pub fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}

/// The mean over `ids` of `f(node)`.
pub fn mean(ids: &[usize], f: impl Fn(usize) -> f64) -> f64 {
    ids.iter().map(|&i| f(i)).sum::<f64>() / ids.len() as f64
}

// VUGFEASUPPORTS (LEDGER SR1349): the fixtures of the pin, prescribed and bearing benchmarks (append-only).

/// A full circle as ONE arc (sweep +TAU counter-clockwise for an outer loop, -TAU clockwise for a hole), sketch entity
/// `src` (volmesh_core's tests/common `circle`).
pub fn circle(cx: f64, cy: f64, r: f64, sweep: f64, src: u32) -> Loop {
    let arc = Arc2 { centre: Vec2::new(cx, cy), radius: r, start: 0.0, sweep };
    Loop { edges: vec![Edge::Arc { arc, src: EntityId(src) }], area: sweep.signum() * PI * r * r }
}

/// The profile extruded `length` along z, meshed at the far field `h` with `per_quarter_turn` element edges per quarter
/// circle on every arc (volmesh_core's SizeField, SR1336; None: the uniform mesh).
pub fn extrude_sized(p: &Profile, length: f64, h: f64, per_quarter_turn: Option<u32>) -> VolMesh {
    let sw = Sweep::Extrude { profile: p, frame: Frame::WORLD, dir: Vec3::Z, length };
    let f = volmesh_core::SizeField { per_quarter_turn, faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
    volmesh_core::mesh_sweep_sized(&sw, &MeshParams { h, max_elements: 10_000_000 }, &f, T).expect("mesh").mesh
}

/// The ring (5, 0) (10, 0) (8, 10) (5, 10) revolved a full turn about the y axis: an inner CYLINDER r 5, two annular
/// planes and an outer CONE (r = 10 - y / 5), the face that is neither plane nor cylinder.
pub fn cone_ring(h: f64) -> VolMesh {
    let p = Profile { outer: lines(&[(5.0, 0.0), (10.0, 0.0), (8.0, 10.0), (5.0, 10.0)]), holes: vec![] };
    let sw = Sweep::Revolve { profile: &p, frame: Frame::WORLD, axis_o: Vec2::ZERO, axis_d: Vec2::Y, angle: 2.0 * PI };
    let f = volmesh_core::SizeField { per_quarter_turn: Some(4), faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
    volmesh_core::mesh_sweep_sized(&sw, &MeshParams { h, max_elements: 10_000_000 }, &f, T).expect("mesh").mesh
}

/// The cone face of [`cone_ring`].
pub fn cone_face(m: &VolMesh) -> Ref {
    name_where(m, |x| ((x.x * x.x + x.z * x.z).sqrt() - (10.0 - x.y / 5.0)).abs() <= 1e-9)
}

/// The plate 80 x 30 x 5 with two holes r 5 at (15, 15) and (45, 15) (a bracket held by two pins).
pub fn two_hole_plate() -> Profile {
    Profile {
        outer: lines(&[(0.0, 0.0), (80.0, 0.0), (80.0, 30.0), (0.0, 30.0)]),
        holes: vec![circle(15.0, 15.0, 5.0, -2.0 * PI, 4), circle(45.0, 15.0, 5.0, -2.0 * PI, 5)],
    }
}

/// The face of the cylinder of radius `r` about the axis through (cx, cy) along z.
pub fn hole_at(m: &VolMesh, cx: f64, cy: f64, r: f64) -> Ref {
    name_where(m, |x| (((x.x - cx).powi(2) + (x.y - cy).powi(2)).sqrt() - r).abs() <= 1e-9)
}

/// An isotropic fixture E (MPa), nu, no strength (the prescribed-displacement bar takes nu 0).
pub fn iso_nu(e: f64, nu: f64) -> Material {
    let s = "test fixture (VUGFEASUPPORTS)";
    Material {
        id: "iso-nu-fixture".into(),
        model: Model::Isotropic(Isotropic { young: src(e, Unit::MPa, s), poisson: src(nu, Unit::One, s), ..Isotropic::default() }),
    }
}

/// The mesh moved rigidly by the rotation `rot` (the rotated-study fixtures: nothing may depend on the axes).
pub fn rotated(m: &VolMesh, rot: geom_core::Mat3) -> VolMesh {
    let mut r = m.clone();
    for x in &mut r.nodes {
        *x = rot.mul_vec3(*x);
    }
    r
}
