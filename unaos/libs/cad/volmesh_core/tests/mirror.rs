// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CROSS-SHARP (LEDGER SR1713): along an edge under 70 degrees both faces start from one mirrored row of points (src/mirror.rs), and a part
//! with such an edge settles, whatever its sizes. Before it whether one did was by the size: of 288 meshes of plain edges from 60 to
//! 69 degrees 58 did not settle in 32 rounds, of 32 with a hole 0.425 to 0.495 of its shaft 13 did not.

mod bodies;
mod common;
mod cut;
use bodies::*;
use volmesh_core::brep_core::Brep;
use volmesh_core::{BAND_DIHEDRAL_DEG, MeshParams, SizeField, mesh_general};

fn field(q: u32, grade: f64) -> SizeField {
    SizeField { per_quarter_turn: Some(q), faces: vec![], grade }
}

/// What a set of meshes took: how many, their rounds in all, the most of one, those that keep a folded element (none, since EASE, SR1714).
#[derive(Default, Debug)]
struct Took {
    meshes: u32,
    rounds: u32,
    most: u32,
    folded: u32,
}

/// Each body at each size, 2 and 4 pieces a quarter turn, grades 1.6 and 1.3: every one settles; how good each is.
fn survey(bodies: &[(String, Brep)], sizes: &[f64], took: &mut Took) {
    for (name, b) in bodies {
        for &h in sizes {
            for q in [2, 4] {
                for g in [1.6, 1.3] {
                    let what = format!("{name}, h {h}, {q} a quarter, grade {g}");
                    let m = mesh_general(b, &MeshParams { h, max_elements: 400_000 }, &field(q, g), T).unwrap_or_else(|e| panic!("{what}: {e}"));
                    if m.stats.min_dihedral_deg < BAND_DIHEDRAL_DEG || m.mesh.folded().is_some() {
                        println!("{what}: {} T10, least angle {:.2}, folded {:?}", m.stats.elements, m.stats.min_dihedral_deg, m.mesh.folded().map(|f| (f.count, f.least)));
                    }
                    assert!(m.stats.min_dihedral_deg >= volmesh_core::MIN_GENERAL_DIHEDRAL_DEG, "{what}: {}", m.stats);
                    took.folded += m.mesh.folded().is_some() as u32;
                    took.meshes += 1;
                    took.rounds += m.stats.rounds;
                    took.most = took.most.max(m.stats.rounds);
                }
            }
        }
    }
}

/// A tapered plug r 10 at its foot, 8 high, its side `deg` degrees up from the foot.
fn plug(deg: f64) -> Brep {
    cut::turned(&[(0.0, 0.0), (10.0, 0.0), (10.0 - 8.0 / deg.to_radians().tan(), 8.0), (0.0, 8.0)])
}

fn cone(deg: f64) -> Brep {
    cut::turned(&[(0.0, 0.0), (5.0, 0.0), (0.0, 5.0 * deg.to_radians().tan())])
}

/// THE TAPERED PLUG at 60.6 degrees: 11 of its 12 meshes did not settle before; each takes 1 or 2 rounds.
#[test]
fn a_tapered_plug_settles_at_every_size() {
    let mut took = Took::default();
    survey(&[("plug 60.6".into(), plug(60.6)), ("plug 64".into(), plug(64.0))], &[4.0, 3.0], &mut took);
    println!("{took:?}");
    assert!(took.meshes == 16 && took.most <= 3 && took.folded == 0, "{took:?}");
    let b = plug(60.6);
    let g = mesh_general(&b, &MeshParams { h: 3.0, max_elements: 400_000 }, &field(4, 1.6), T).unwrap();
    verify("plug 60.6", &b, &g);
}

/// Holes 0.45 and 0.5 of the shaft, which settled at some sizes and not at others.
#[test]
fn a_hole_up_to_half_the_shaft_settles_at_every_size() {
    let mut took = Took::default();
    survey(&[("d / D 0.45".into(), cut::cross_drilled(4.5)), ("d / D 0.4999".into(), cut::cross_drilled(4.999))], &[4.0], &mut took);
    println!("{took:?}");
    assert!(took.meshes == 8 && took.most <= 7 && took.folded == 0, "{took:?}");
    let b = cut::cross_drilled(4.5);
    let g = mesh_general(&b, &MeshParams { h: 4.0, max_elements: 400_000 }, &field(4, 1.3), T).unwrap();
    let r = verify("d / D 0.45", &b, &g);
    assert!(r.volume_rel < 2e-5, "{r:?}");
}

/// Release: every plain edge of the survey from 60 to 69 degrees, and holes 0.405 to 0.4999 of the shaft, off centre and tilted.
#[test]
#[ignore = "release: 324 meshes, about two minutes"]
fn the_survey_of_edges_from_60_to_70_degrees() {
    let mut plain = Vec::new();
    for deg in [60.0f64, 60.6, 62.0, 64.0, 67.0, 69.0] {
        let (s, c) = deg.to_radians().sin_cos();
        plain.push((format!("cone {deg}"), cone(deg)));
        plain.push((format!("plug {deg}"), plug(deg)));
        plain.push((format!("sloped end {deg}"), cut::sloped(90.0 - deg)));
        plain.push((format!("prism {deg}"), extrude(&poly(&[(0.0, 0.0), (20.0, 0.0), (22.0, 12.0), (20.0 * c, 20.0 * s)]), 0.0, 40.0)));
    }
    let mut took = Took::default();
    survey(&plain, &[4.0, 3.0, 2.0], &mut took);
    println!("plain edges: {took:?}");
    assert!(took.meshes == 288 && took.folded == 0, "{took:?}");
    let holes: Vec<(String, Brep)> = [4.05, 4.2, 4.35, 4.5, 4.65, 4.8, 4.999].into_iter().map(|r| (format!("r {r} across r 10"), cut::cross_drilled(r))).collect();
    let mut took = Took::default();
    survey(&holes, &[4.0, 3.0], &mut took);
    println!("holes: {took:?}");
    assert!(took.meshes == 56 && took.most <= 8 && took.folded == 0, "{took:?}");
}

/// A POINTED CONE. Its rim is such an edge, and near its tip a restart asked for sizes the size field held already, so the next round was the same
/// round to the last: 5 of these 288 meshes with the mirrored row alone, about one in seven without. Now such a restart asks for half. (r 5,
/// 67 degrees at h 3, 2 a quarter turn, grade 1.6: 28 rounds alike, then refused.)
#[test]
fn a_restart_that_would_repeat_its_round_asks_for_less() {
    let b = cone(67.0);
    let g = mesh_general(&b, &MeshParams { h: 3.0, max_elements: 400_000 }, &field(2, 1.6), T).unwrap_or_else(|e| panic!("{e}"));
    println!("{} T10, {} rounds, {:?}", g.stats.elements, g.stats.rounds, g.log);
    assert!(g.stats.rounds <= 12, "{}", g.stats);
    verify("cone 67", &b, &g);
}

/// Release: the pointed cones, r 5 and 7, eight angles from 60 to 69 degrees, three sizes, 2 to 4 a quarter turn, two grades.
#[test]
#[ignore = "release: 288 small meshes"]
fn every_pointed_cone_settles() {
    let (mut meshes, mut most) = (0, 0);
    for r in [5.0, 7.0] {
        for deg in [60.0f64, 60.94, 62.0, 63.5, 65.0, 67.0, 68.0, 69.0] {
            let b = cut::turned(&[(0.0, 0.0), (r, 0.0), (0.0, r * deg.to_radians().tan())]);
            for h in [4.0, 3.0, 2.0] {
                for q in [2, 3, 4] {
                    for g in [1.6, 1.3] {
                        let m = mesh_general(&b, &MeshParams { h, max_elements: 400_000 }, &field(q, g), T).unwrap_or_else(|e| panic!("r {r}, {deg} degrees, h {h}, {q} a quarter, grade {g}: {e}"));
                        assert!(m.mesh.folded().is_none(), "r {r}, {deg} degrees, h {h}, {q} a quarter, grade {g}: folded");
                        meshes += 1;
                        most = most.max(m.stats.rounds);
                    }
                }
            }
        }
    }
    println!("{meshes} meshes, at most {most} rounds");
    assert_eq!(meshes, 288);
}

/// SHARP-40 (LEDGER SR1715): under 60 degrees, refused before: a prism at 45, the usual 90 degree countersink run over a plate's edge (45), and a hole
/// 0.6 of its shaft (53.1).
#[test]
fn edges_from_60_down_to_40_degrees_settle() {
    let mut took = Took::default();
    let prism = |deg: f64| {
        let (s, c) = deg.to_radians().sin_cos();
        extrude(&poly(&[(0.0, 0.0), (20.0, 0.0), (22.0, 12.0), (20.0 * c, 20.0 * s)]), 0.0, 40.0)
    };
    survey(&[("prism 45".into(), prism(45.0)), ("prism 40".into(), prism(40.0)), ("90 degree countersink".into(), cut::sunk(90.0)), ("d / D 0.6".into(), cut::cross_drilled(6.0))], &[5.0], &mut took);
    println!("{took:?}");
    assert!(took.meshes == 16 && took.folded == 0 && took.most <= 5, "{took:?}");
    let b = cut::sunk(90.0);
    let g = mesh_general(&b, &MeshParams { h: 4.0, max_elements: 400_000 }, &field(4, 1.6), T).unwrap();
    verify("a 90 degree countersink over an edge", &b, &g);
}

/// THE SEAM: a hole 0.69 of its shaft at grade 1.3. The hole's own seam ends on the sharp edge and its first nodes had no answer in the shaft's face:
/// the check failed there in every round, at sizes going down to nothing. Of 78 meshes of holes 0.63 to 0.73 of the shaft about half never settled.
#[test]
fn a_seam_that_ends_on_a_sharp_edge_settles_too() {
    let b = cut::cross_drilled(6.9);
    let g = mesh_general(&b, &MeshParams { h: 4.0, max_elements: 400_000 }, &field(3, 1.3), T).unwrap_or_else(|e| panic!("{e}"));
    println!("{}, {:?}", g.stats, g.log);
    assert!(g.stats.rounds <= 5 && g.mesh.folded().is_none(), "{}", g.stats);
    verify("d / D 0.69", &b, &g);
}

/// Release: the survey under 60 degrees: prisms, pointed cones, sloped ends, countersinks over an edge, and holes 0.51 to 0.765 of the shaft.
#[test]
#[ignore = "release: 528 meshes, about four minutes"]
fn the_survey_of_edges_from_40_to_60_degrees() {
    let mut l: Vec<(String, Brep)> = Vec::new();
    for deg in [57.5f64, 55.0, 50.0, 45.0, 42.0, 40.0] {
        let (s, c) = deg.to_radians().sin_cos();
        l.push((format!("prism {deg}"), extrude(&poly(&[(0.0, 0.0), (20.0, 0.0), (22.0, 12.0), (20.0 * c, 20.0 * s)]), 0.0, 40.0)));
        l.push((format!("cone {deg}"), cone(deg)));
        l.push((format!("sloped end {deg}"), cut::sloped(90.0 - deg)));
        l.push((format!("countersink {}", 2.0 * deg), cut::sunk(2.0 * deg)));
    }
    let straight = l.len();
    l.extend((0..13).map(|k| 5.1 + 0.2 * k as f64).chain([7.0, 7.65, 7.2, 6.0, 5.5, 6.6, 6.4]).map(|r| (format!("r {r:.2} across r 10"), cut::cross_drilled(r))));
    let mut took = Took::default();
    survey(&l, &[5.0, 4.0, 3.0], &mut took);
    println!("{} parts, {straight} without a hole: {took:?}", l.len());
    assert!(took.meshes as usize == 12 * l.len() && took.folded == 0 && took.most <= 13, "{took:?}");
}
