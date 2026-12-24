// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SHARP-40 (LEDGER SR1715): a peak ON an outside edge under 60 degrees is said with what such an edge is on a real part, and its figure is
//! given; an inside corner keeps its own words and gives none. The two are told apart by the side the solid is on, not by the angle
//! between the faces, which is the same 45 degrees here. That the stress on such an edge settles: doc_core tests/sharp.rs.

mod bench;

use bench::{T, lines, name_where, s235};
use fea_core::{Companion, Level, Load, Study, StudyResult, Support, Unchecked, VolMesh, outside_edges, peak_trust, run, thin_edge};
use geom_core::Vec3;
use sketch_core::Profile;
use volmesh_core::{Frame, MeshParams, SizeField, brep_core, mesh_general};

const OUTSIDE: &str = "the highest stress is on a sharp outside edge of 45.0 degrees; the figure holds as the mesh is refined, but so thin an edge chips or wears on a real part: round or chamfer it and study again";
const INSIDE: &str = "the highest stress is at a sharp inside corner, where the stress grows as the mesh is refined; it is not a reliable number: round the corner or read the stress a little away from it";

/// The section `p` drawn `length` along z, by the general road (the swept one has its own limit on a section's corners).
fn bar(p: &[(f64, f64)], length: f64) -> VolMesh {
    let b = brep_core::extrude(&Profile { outer: lines(p), holes: vec![] }, &Frame::WORLD, Vec3::Z, length, T).unwrap();
    mesh_general(&b, &MeshParams { h: 4.0, max_elements: 100_000 }, &SizeField { per_quarter_turn: None, faces: vec![], grade: 1.6 }, T).unwrap().mesh
}

fn said(s: &Study, r: &StudyResult) -> Vec<String> {
    peak_trust(Level { study: s, result: r }, Companion::Unchecked(Unchecked::Off)).sentences()
}

/// `r` as if its highest stress were read at the node nearest `at`.
fn read_at(m: &VolMesh, r: &StudyResult, at: Vec3) -> StudyResult {
    let mut x = r.clone();
    x.worst.node = (0..m.nodes.len()).min_by(|&a, &b| m.nodes[a].dist(at).total_cmp(&m.nodes[b].dist(at))).unwrap();
    x.worst.point = m.nodes[x.worst.node];
    x.worst.on_support = false; // none of the places read here is near one
    assert!(x.worst.point.dist(at) < 3.0);
    x
}

/// A bar whose section is half a 10 mm square, bent about the section's own line of symmetry: its two 45 degree edges are the outermost fibres, and
/// the stress on them is M c / I by hand, c = 10 / sqrt 2, I = 10^4 / 24.
#[test]
fn a_bar_bent_on_its_thin_edges_reads_the_hand_figure_and_says_the_edge() {
    let m = bar(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], 40.0);
    let (mat, moment) = (s235(), 5000.0);
    let mut s = Study::new(&m, &mat, T);
    let axis = Vec3::new(-1.0, 1.0, 0.0) / 2f64.sqrt();
    let end = |z: f64| name_where(&m, move |x| (x.z - z).abs() < 1e-9);
    s.loads = vec![Load::Moment { face: end(40.0), moment: axis * moment }, Load::Moment { face: end(0.0), moment: axis * -moment }];
    // Three points against moving and turning only: they carry nothing.
    s.supports = vec![
        Support::Point { at: Vec3::new(0.0, 0.0, 0.0), axes: [true; 3] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, true] },
        Support::Point { at: Vec3::new(10.0, 10.0, 0.0), axes: [false, false, true] },
    ];
    let r = run(&s).unwrap();
    let hand = moment * (10.0 / 2f64.sqrt()) / (1e4 / 24.0);
    println!("{:.4} MPa at {:?} against {hand:.4} by hand; {:#?}", r.worst.von_mises, r.worst.point, said(&s, &r));
    assert!((r.worst.von_mises / hand - 1.0).abs() < 1e-3, "{} {hand}", r.worst.von_mises);
    let r = read_at(&m, &r, Vec3::new(r.worst.point.x, r.worst.point.y, 20.0));
    assert!((r.nodal_von_mises[r.worst.node] / hand - 1.0).abs() < 1e-3);
    let words = said(&s, &r);
    assert!(words[0] == OUTSIDE && words[1].starts_with("the recovered and reported peaks agree within"), "{words:?}");
}

/// A bar with a 45 degree outside edge at one end and a notch of about 44 degrees in its top: the same faces' angle, the solid on the other side.
#[test]
fn an_inside_corner_of_the_same_angle_keeps_its_own_words() {
    let p = [(0.0, 0.0), (40.0, 0.0), (30.0, 10.0), (22.0, 10.0), (20.0, 5.0), (18.0, 10.0), (0.0, 10.0)];
    let m = bar(&p, 10.0);
    let mat = s235();
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.x.abs() < 1e-9) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| (x.x + x.y - 40.0).abs() < 1e-9), total: Vec3::new(0.0, 100.0, 0.0) }];
    let r = run(&s).unwrap();
    println!("its own highest: {:.3} MPa at {:?}", r.worst.von_mises, r.worst.point);
    let (edge, notch) = (read_at(&m, &r, Vec3::new(40.0, 0.0, 5.0)), read_at(&m, &r, Vec3::new(20.0, 5.0, 5.0)));
    assert!((thin_edge(&m, edge.worst.node).unwrap() - 45.0).abs() < 1e-6 && thin_edge(&m, notch.worst.node).is_none());
    assert!(outside_edges(&m, 60.0).iter().all(|e| (e.at.x - 40.0).abs() < 1e-9), "only the wedge");
    let (e, n) = (said(&s, &edge), said(&s, &notch));
    assert!(e[0] == OUTSIDE && e.len() > 1, "{e:?}");
    assert_eq!(n, [INSIDE], "today's words, and nothing beside them");
}
