// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTATIC (LEDGER SR1333): every refusal of a study by name, never a wrong number and never a panic, and the
//! outside-linear flag (a result, not a refusal). Each case prints the refusal's Display line, the words a face shows.

mod bench;

use bench::{T, iso_fixture, mesh, name_where, rect};
use fea_core::{FeaError, Load, Road, SolveRefusal, Study, Support, T10_EDGES, T10_FACES, VolMesh, free_modes, run};
use geom_core::Vec3;
use material_core::{Field, Library, MaterialError};
use volmesh_core::{BoundaryTri, Id};

fn bar() -> VolMesh {
    mesh(&rect(10.0, 10.0), 100.0, 10.0)
}

fn show(what: &str, e: &FeaError) {
    println!("{}: {}", what, e);
}

#[test]
fn faces_supports_and_loads_refuse_by_name() {
    let mat = iso_fixture();
    let m = bar();
    let start = name_where(&m, |x| x.z == 0.0);
    let end = name_where(&m, |x| x.z == 100.0);
    let ghost = bench::ghost_of(&start);
    let base = |sup: Vec<Support>, loads: Vec<Load>| {
        let mut s = Study::new(&m, &mat, T);
        s.supports = sup;
        s.loads = loads;
        s
    };
    let force = |f: fea_core::Ref| vec![Load::Force { face: f, total: Vec3::new(0.0, -100.0, 0.0) }];
    let e = run(&base(vec![Support::Fixed { face: ghost.clone() }], force(end.clone()))).unwrap_err();
    show("support on a missing face", &e);
    assert_eq!(e, FeaError::NoSuchFace { face: ghost.clone(), item: "support", index: 0, why: fea_core::NameRefusal::NoSuch { kind: fea_core::RefKind::Face } });
    let e = run(&base(vec![Support::Fixed { face: start.clone() }], force(ghost.clone()))).unwrap_err();
    show("load on a missing face", &e);
    assert_eq!(e, FeaError::NoSuchFace { face: ghost.clone(), item: "load", index: 0, why: fea_core::NameRefusal::NoSuch { kind: fea_core::RefKind::Face } });
    let e = run(&base(vec![Support::Fixed { face: start.clone() }], force(start.clone()))).unwrap_err();
    show("load on a held face", &e);
    assert_eq!(e, FeaError::LoadOnSupport { load: 0, support: 0, face: start.clone() });
    let e = run(&base(vec![Support::Point { at: Vec3::new(3.3, 3.3, 3.3), axes: [true; 3] }], force(end.clone()))).unwrap_err();
    show("point on no node", &e);
    assert_eq!(e, FeaError::NoSuchNode { support: 0, at: Vec3::new(3.3, 3.3, 3.3) });
    let e = run(&base(vec![Support::Fixed { face: start.clone() }], vec![])).unwrap_err();
    show("no load", &e);
    assert_eq!(e, FeaError::NoLoad);
    let e = run(&base(vec![Support::Fixed { face: start.clone() }], vec![Load::Force { face: end.clone(), total: Vec3::ZERO }])).unwrap_err();
    assert_eq!(e, FeaError::NoLoad);
}

#[test]
fn a_roller_on_a_curved_face_refuses() {
    // VUGFEASUPPORTS (SR1349, PIN EDIT 1 approved by the seat's MEASURE): a roller on a CYLINDER is now a legal radial
    // support (lame_bore.rs), so the curved face that refuses is one that is neither plane nor cylinder: the cone.
    let mat = iso_fixture();
    let m = bench::cone_ring(5.0);
    let inner = bench::cone_face(&m);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Roller { face: inner.clone() }];
    let e = free_modes(&s).unwrap_err();
    show("roller on the cylinder", &e);
    match e {
        FeaError::RollerNotPlanar { support: 0, face: name, deviation } => {
            assert_eq!(name, inner);
            assert!(deviation > T.lin);
        }
        other => panic!("{:?}", other),
    }
}

#[test]
fn a_material_lacking_poisson_and_a_small_budget_refuse() {
    let m = bar();
    let start = name_where(&m, |x| x.z == 0.0);
    let end = name_where(&m, |x| x.z == 100.0);
    let mut a36 = Library::builtin().get("steel-a36").unwrap().clone();
    // Every metal of the library has its ratio now (SR1738): this one without.
    if let material_core::Model::Isotropic(i) = &mut a36.model {
        i.poisson = None;
    }
    let mut s = Study::new(&m, &a36, T);
    s.supports = vec![Support::Fixed { face: start.clone() }];
    s.loads = vec![Load::Force { face: end.clone(), total: Vec3::new(0.0, -100.0, 0.0) }];
    let e = run(&s).unwrap_err();
    show("steel-a36", &e);
    assert_eq!(e, FeaError::Material(MaterialError::MaterialField { id: "steel-a36".into(), field: Field::Poisson }));
    let mat = iso_fixture();
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: start.clone() }];
    s.loads = vec![Load::Force { face: end.clone(), total: Vec3::new(0.0, -100.0, 0.0) }];
    s.budget = 100_000;
    let e = run(&s).unwrap_err();
    show("budget 100000", &e);
    match e {
        FeaError::TooLarge { elements, dofs, bytes, budget } => {
            assert_eq!((elements, dofs, budget), (m.tets.len(), 3 * m.nodes.len(), 100_000));
            assert!(bytes > budget);
        }
        other => panic!("{:?}", other),
    }
    // PCG asked for a residual below its attainable floor: before FEA-SCALE SR1470 it refused NotConverged after
    // pcg_max_iter. Ruling (a) (a moved pin): it answers AT THE ROUNDING FLOOR and says so (the true residual reached,
    // above the stop; the backward error within geom_core's bound). A stall ABOVE the floor is still NotConverged
    // (geom_core tests/sa.rs, fea_core tests/sa_road.rs).
    s.budget = usize::MAX;
    s.road = Road::Pcg;
    s.pcg_rel_tol = 1e-15;
    let r = run(&s).expect("a stop below the floor answers at the floor");
    let f = r.cost.floor.expect("and says so");
    println!("pcg stop 1e-15: {} at {} iterations, residual {:.2e}, backward error {:.2e}", r.cost.floor_sentence().unwrap(), r.cost.iterations, f.residual, f.backward);
    assert!(f.residual > 1e-15 && f.backward <= f.bound);
    let _ = SolveRefusal::Parameter { name: "unused" };
}

#[test]
fn a_load_past_yield_is_flagged_outside_linear_with_the_numbers() {
    let mat = iso_fixture();
    let m = bar();
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -10000.0, 0.0) }];
    let r = run(&s).unwrap();
    let o = r.outside_linear.expect("flagged");
    let sf = r.safety.as_ref().unwrap();
    println!("outside linear: peak {:.1} MPa past yield {:.1}; factor of safety {:.3}", o.peak, o.yield_strength, sf.factor.unwrap());
    assert_eq!(o.yield_strength, 235.0);
    assert!(o.peak > 235.0 && sf.factor.unwrap() < 1.0 && r.displacement.iter().any(|u| u.mag() > 0.0));
    // 100 N is inside the linear range: no flag.
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    assert!(run(&s).unwrap().outside_linear.is_none());
}

/// Two T10 islands that share no node, one Fixed: the support-only rigid check would say held; the study refuses
/// Disconnected first, never a zero pivot or a field.
#[test]
fn a_disconnected_mesh_refuses() {
    let named = bar();
    let (na, nb) = (name_where(&named, |x| x.z == 0.0), name_where(&named, |x| x.z == 100.0));
    let corner = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z];
    let mut nodes = Vec::new();
    for shift in [0.0, 5.0] {
        nodes.extend(corner.iter().map(|&c| c + Vec3::new(shift, 0.0, 0.0)));
    }
    for i in 0..2 {
        for &(a, b) in T10_EDGES.iter() {
            nodes.push((nodes[4 * i + a] + nodes[4 * i + b]) * 0.5);
        }
    }
    let tet = |i: u32| -> [u32; 10] { core::array::from_fn(|k| if k < 4 { 4 * i + k as u32 } else { 8 + 6 * i + (k as u32 - 4) }) };
    let tets = vec![tet(0), tet(1)];
    // VUGSTUDYNAMES (SR1364): the two islands carry the bar's two end faces by their Ids on the bar's body.
    let (ia, ib) = (bench::id_of(&named, &na), bench::id_of(&named, &nb));
    let face = |e: usize, id: Id| {
        let f = T10_FACES[0];
        BoundaryTri { nodes: core::array::from_fn(|k| tets[e][f[k]]), element: e as u32, face: id, src: None }
    };
    let m = VolMesh { nodes, corners: 8, tets: tets.clone(), boundary: vec![face(0, ia), face(1, ib)], body: named.body.clone(), moved: vec![] };
    let mat = iso_fixture();
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: na.clone() }];
    s.loads = vec![Load::Force { face: nb.clone(), total: Vec3::new(1.0, 0.0, 0.0) }];
    let e = run(&s).unwrap_err();
    show("two islands", &e);
    assert_eq!(e, FeaError::Disconnected { pieces: 2 });
    assert_eq!(free_modes(&s).unwrap_err(), FeaError::Disconnected { pieces: 2 });
}
