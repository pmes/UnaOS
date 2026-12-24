// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SHARP-40 (LEDGER SR1715): parts with a sharp OUTSIDE edge of 40 to 60 degrees, solved. A stress grows without end only at an inside
//! corner; at an outside one it settles, and that is checked here, not taken: the highest stress ON the edge at four refinements, on the usual
//! 90 degree countersink run over a plate's edge (45 degrees) and on holes 0.5 and 0.75 of their shaft (60 and 41.4). A uniform pressure reads
//! back as itself on each, and one load agrees on two meshes.

#[path = "../../volmesh_core/tests/cut/mod.rs"]
mod cut;
mod thin;

use brep_core::Brep;
use doc_core::{STUDY_GENERAL_GRADE, Tol};
use fea_core::{Load, Study, StudyResult, Support};
use volmesh_core::{GeneralMesh, MeshParams, SizeField, Vec3, VolMesh, mesh_general};

const T: Tol = Tol::DEFAULT;
/// How far the highest stress on the edge may move over 6, 8, 10 and 12 elements a quarter turn, least to greatest. Measured: 0.83, 0.89 and 1.64 %.
const BAND: f64 = 0.03;
/// How far 2 and 4 elements a quarter turn may be from the finest. Measured: at most 5.5 %.
const COARSE: f64 = 0.08;

type On = fn(Vec3) -> bool;

/// The three parts, each: name, body, held at, pulled at, the pull (N).
fn parts() -> [(&'static str, Brep, On, On, Vec3); 3] {
    let (foot, top): (On, On) = (|p| p.z.abs() < 1e-9, |p| (p.z - 40.0).abs() < 1e-9);
    [
        ("a 90 degree countersink over an edge", cut::sunk(90.0), |p| p.y.abs() < 1e-9, |p| (p.y - 24.0).abs() < 1e-9, Vec3::new(0.0, 1000.0, 0.0)),
        ("a hole 0.5 of its shaft", cut::cross_drilled(5.0), foot, top, Vec3::new(0.0, 0.0, 1000.0)),
        ("a hole 0.75 of its shaft", cut::cross_drilled(7.5), foot, top, Vec3::new(0.0, 0.0, 1000.0)),
    ]
}

fn meshed(name: &str, b: &Brep, q: u32) -> GeneralMesh {
    let g = mesh_general(b, &MeshParams { h: 4.0, max_elements: 400_000 }, &SizeField { per_quarter_turn: Some(q), faces: vec![], grade: STUDY_GENERAL_GRADE }, T).unwrap_or_else(|e| panic!("{name}: {e}"));
    println!("{name}, {q} a quarter: {} T10, {} rounds, least angle {:.2}, folded {:?}", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, g.mesh.folded());
    assert!(g.mesh.folded().is_none());
    g
}

fn word(b: &Brep, i: usize) -> brep_core::Ref {
    b.face_ref(i as u32).or_else(|_| b.piece_ref(i as u32)).unwrap()
}

/// The part's study on `g`: held on one flat face, pulled on another.
fn pulled(b: &Brep, g: &GeneralMesh, held: On, on: On, force: Vec3) -> (StudyResult, Vec<String>) {
    let find = |f: On| {
        let of = |i: usize| g.mesh.boundary.iter().filter(|t| t.face == b.faces[i].id).flat_map(|t| t.nodes).all(|n| f(g.mesh.nodes[n as usize]));
        word(b, (0..b.faces.len()).find(|&i| of(i)).unwrap())
    };
    let lib = material_core::Library::builtin();
    let mut s = Study::new(&g.mesh, lib.get("steel-s235").unwrap(), T);
    s.supports = vec![Support::Fixed { face: find(held) }];
    s.loads = vec![Load::Force { face: find(on), total: force }];
    let r = fea_core::run(&s).unwrap();
    let said = fea_core::peak_trust(fea_core::Level { study: &s, result: &r }, fea_core::Companion::Unchecked(fea_core::Unchecked::Off)).sentences();
    (r, said)
}

fn series(which: usize) {
    let (name, b, held, on, force) = parts().into_iter().nth(which).unwrap();
    let read: Vec<f64> = [2, 4, 6, 8, 10, 12].into_iter().map(|q| {
        let g = meshed(name, &b, q);
        let (r, _) = pulled(&b, &g, held, on, force);
        let (most, degrees) = thin::on_the_edge(&g.mesh, &r.nodal_von_mises);
        println!("  energy {:.6} N mm, highest {:.3} MPa, on the cut's edge {most:.3} MPa, its least angle {degrees:.1}", r.energy, r.worst.von_mises);
        most
    }).collect();
    let (coarse, fine) = read.split_at(2);
    let (l, m) = fine.iter().fold((f64::INFINITY, 0.0f64), |(l, m), &x| (l.min(x), m.max(x)));
    println!("{name}: {read:.3?} MPa, {:.2} % from least to greatest of the last four", 100.0 * (m / l - 1.0));
    assert!(m / l - 1.0 < BAND, "{name}: {read:?}");
    assert!(coarse.iter().all(|x| (x / fine[3] - 1.0).abs() < COARSE), "{name}: {read:?}");
}

#[test]
#[ignore = "release: four solves, the largest 15,000 T10"]
fn the_stress_on_a_countersink_s_knife_edge_settles() {
    series(0);
}

#[test]
#[ignore = "release: four solves, the largest 42,000 T10"]
fn the_stress_on_the_edge_of_a_hole_half_its_shaft_settles() {
    series(1);
}

#[test]
#[ignore = "release: four solves, the largest 24,000 T10"]
fn the_stress_on_the_edge_of_a_hole_three_quarters_of_its_shaft_settles() {
    series(2);
}

/// The energy two meshes hold of one load, and their highest stresses, against each other.
#[test]
fn one_load_agrees_on_two_meshes() {
    for (name, b, held, on, force) in parts() {
        let [a, c] = [2, 4].map(|q| pulled(&b, &meshed(name, &b, q), held, on, force).0);
        let (de, dp) = ((a.energy / c.energy - 1.0).abs(), (a.worst.von_mises / c.worst.von_mises - 1.0).abs());
        println!("  {name}: the energy {de:.2e} apart, the highest stress {:.2} %", 100.0 * dp);
        // Measured: 4.1e-4, 3.5e-3, 1.3e-3; 0.0, 8.4 (the hole 0.5's coarser mesh says 26 % itself), 0.5 %.
        assert!(de < 4e-3 && dp < 0.09, "{name}: {de} {dp}");
    }
}

/// Held at three points against moving and turning only: whatever the body does with itself, those carry nothing.
fn pinned(m: &VolMesh) -> Vec<Support> {
    let far = |f: &dyn Fn(Vec3) -> f64| m.nodes[..m.corners as usize].iter().copied().max_by(|x, y| f(*x).total_cmp(&f(*y))).unwrap();
    let a = far(&|p| p.mag());
    let c = far(&|p| (p - a).mag());
    let along = (c - a).normalize().unwrap();
    let e = far(&|p| (p - a).cross(along).mag());
    let n = along.cross((e - a).normalize().unwrap());
    let size = |v: Vec3| [v.x.abs(), v.y.abs(), v.z.abs()];
    let most = |v: [f64; 3]| (0..3).max_by(|&i, &j| v[i].total_cmp(&v[j])).unwrap();
    let (k, l) = (most(size(along)), most(size(n)));
    vec![
        Support::Point { at: a, axes: [true; 3] },
        Support::Point { at: c, axes: std::array::from_fn(|i| i != k) },
        Support::Point { at: e, axes: std::array::from_fn(|i| i == l) },
    ]
}

/// A pressure of 100 MPa on every face is -100 MPa everywhere in any solid, its knife edge too.
#[test]
fn a_uniform_pressure_reads_back_on_a_part_with_a_thin_edge() {
    const P: f64 = 100.0;
    for (name, b, ..) in parts() {
        let g = meshed(name, &b, 2);
        let m = &g.mesh;
        let lib = material_core::Library::builtin();
        let mut s = Study::new(m, lib.get("steel-s235").unwrap(), T);
        s.supports = pinned(m);
        s.loads = (0..b.faces.len()).map(|i| Load::Pressure { face: word(&b, i), p: P }).collect();
        let r = fea_core::run(&s).unwrap_or_else(|e| panic!("{name}: {e}"));
        let off = r.nodal_stress.iter().flat_map(|x| (0..6).map(|i| (x[i] + if i < 3 { P } else { 0.0 }).abs())).fold(0.0, f64::max) / P;
        println!("  {name}: off by {off:.1e} of it at most");
        assert!(off < 1e-5, "{name}: {off}");
    }
}
