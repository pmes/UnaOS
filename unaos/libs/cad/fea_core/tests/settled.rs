// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SAFETY-OTHER-CORNER (SR1589): the places where the stress does not settle, found from the body's geometry and named
//! wherever the highest stress is; what is read away from them settles and is never said alone.
//! * WHAT IS A CORNER: the L bracket's inside corner; the same corner chamfered (two edges stay); a slot's floor and ends. NOT:
//!   the corner filleted, a round hole, the outside edges.
//! * The bracket's peak grows with the mesh while the one read away from the corner holds.
//! * A held face is named only when the stress left out at it passes the peak that is read.
//! * No verdict where the places carry most of the strain energy, or the peak that is read is itself not settled.

mod bench;
use bench::{T, lines, s235};
use fea_core::settled::{Kind, Silent, body_places, settle};
use fea_core::{Id, Load, Ref, Study, StudyResult, Support, VolMesh, run};
use geom_core::Vec3;
use sketch_core::Profile;
use volmesh_core::brep_core::{self, Brep};
use volmesh_core::{Frame, MeshParams, SizeField, mesh_general};

fn extrude(pts: &[(f64, f64)], z0: f64, z1: f64) -> Brep {
    brep_core::extrude(&Profile { outer: lines(pts), holes: vec![] }, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

/// The L bracket: arms 10 wide, 60 long, 10 thick, the inside corner at (10, 10).
fn bracket() -> Brep {
    extrude(&[(0.0, 0.0), (60.0, 0.0), (60.0, 10.0), (10.0, 10.0), (10.0, 60.0), (0.0, 60.0)], 0.0, 10.0)
}

fn inside_edge(b: &Brep) -> brep_core::Id {
    b.edges.iter().find(|e| [0.0, 1.0].iter().all(|k| (e.curve.point(e.t0 + (e.t1 - e.t0) * k) - Vec3::new(10.0, 10.0, 0.0)).cross(Vec3::Z).mag() < 1e-9)).unwrap().id
}

fn mesh(b: &Brep, h: f64, q: Option<u32>) -> VolMesh {
    mesh_general(b, &MeshParams { h, max_elements: 300_000 }, &SizeField { per_quarter_turn: q, faces: vec![], grade: 1.6 }, T).unwrap().mesh
}

fn face(m: &VolMesh, on: impl Fn(Vec3) -> bool) -> Ref {
    bench::name_where(m, on)
}

/// Its corners: how many edges between how many pairs of faces, the angles.
fn corners(b: &Brep, q: Option<u32>) -> Vec<f64> {
    body_places(&mesh(b, 5.0, q)).into_iter().filter(|x| x.1 > 200.0).map(|x| x.1).collect()
}

#[test]
fn a_sharp_inside_edge_is_read_from_the_bodys_geometry() {
    let sharp = bracket();
    let e = inside_edge(&sharp);
    let one = corners(&sharp, None);
    println!("bracket {one:?}");
    assert!(one.len() == 1 && (one[0] - 270.0).abs() < 1e-9, "{one:?}");
    assert!(corners(&brep_core::fillet(&sharp, &[e], 3.0, T).unwrap(), Some(4)).is_empty(), "a filleted corner is none");
    let two = corners(&brep_core::chamfer(&sharp, &[e], 3.0, 3.0, T).unwrap(), None);
    println!("chamfered {two:?}");
    assert!(two.len() == 2 && two.iter().all(|d| (d - 225.0).abs() < 1e-6), "a chamfer keeps two: {two:?}");
    let plate = extrude(&[(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)], 0.0, 10.0);
    let hole = {
        let arc = geom_core::Arc2 { centre: geom_core::Vec2::new(20.0, 10.0), radius: 4.0, start: 0.0, sweep: std::f64::consts::TAU };
        let p = Profile { outer: sketch_core::Loop { edges: vec![sketch_core::Edge::Arc { arc, src: sketch_core::EntityId(0) }], area: 16.0 * std::f64::consts::PI }, holes: vec![] };
        brep_core::extrude(&p, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, -1.0)), Vec3::Z, 12.0, T).unwrap()
    };
    assert!(corners(&brep_core::difference(&plate, &hole, T).unwrap(), Some(4)).is_empty(), "a round hole is none, coarse or fine");
    // A keyway's shape: a closed slot 20 x 4, 3 deep: its floor meets four walls, the walls meet at four uprights.
    let slot = brep_core::difference(&plate, &extrude(&[(10.0, 8.0), (30.0, 8.0), (30.0, 12.0), (10.0, 12.0)], 7.0, 11.0), T).unwrap();
    let eight = corners(&slot, None);
    assert!(eight.len() == 8 && eight.iter().all(|d| (d - 270.0).abs() < 1e-9), "{eight:?}");
}

fn bent<'a>(m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: face(m, |x| x.y == 60.0) }];
    s.loads = vec![Load::Force { face: face(m, |x| x.x == 60.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    s
}

fn solved(s: &Study) -> StudyResult {
    println!("{} DOF, about {} MB", 3 * s.mesh.nodes.len(), 9 * s.mesh.nodes.len() / 1000);
    run(s).unwrap()
}

#[test]
fn the_brackets_corner_is_left_out_named_and_never_said_without() {
    let (b, mat) = (bracket(), s235());
    let m = mesh(&b, 5.0, None);
    let s = bent(&m, &mat);
    let r = solved(&s);
    let x = settle(&s, &r).unwrap().expect("the corner is a place");
    let name = |id: Id| m.face_ref(id).unwrap().to_word();
    println!("{}\n{}\n{}", x.away_words("6.9", &name), x.left_out_words("the part").unwrap(), x.after_words());
    assert!(matches!(x.places[..], [ref p] if matches!(p.kind, Kind::Corner { degrees } if (degrees - 270.0).abs() < 1e-9)), "the clamp's rim is under the peak read: {:?}", x.places);
    assert!((x.places[0].radius - 0.5 * 2.0 * 11_000.0 / 4600.0).abs() < 1e-9, "half the wall 2 V / S");
    assert!(r.worst.von_mises > 1.15 * x.worst.von_mises, "the whole's peak was the corner's: {} {}", r.worst.von_mises, x.worst.von_mises);
    assert!(x.away_words("6.9", &name).starts_with("6.9 away from the sharp inside corner between ") && x.after_words().contains("round the corner and study again"));
    // By hand, the arm above the corner: bending 100 x 55 N mm (to the arm's middle) and the pull's shear only.
    println!("read {} at {:?}", x.worst.von_mises, x.worst.point);
    assert!((x.worst.von_mises - 34.2).abs() < 0.5);
    assert_eq!(x.silent(), None);
    // The rounded bracket: no corner; its real figure is higher than the one away from the corner.
    let round = brep_core::fillet(&b, &[inside_edge(&b)], 3.0, T).unwrap();
    let m2 = mesh(&round, 6.0, Some(2));
    let s2 = bent(&m2, &mat);
    let r2 = solved(&s2);
    println!("rounded: {}", r2.worst.von_mises);
    assert!(settle(&s2, &r2).unwrap().is_none_or(|y| !y.has_corner()));
    assert!(r2.worst.von_mises > 1.3 * x.worst.von_mises, "away from a corner is not the rounded part's figure");
}

#[test]
fn a_slot_is_named_whole_though_the_highest_stress_is_elsewhere() {
    // The keyed shaft's case in small: a bar bent at its clamp, a keyway's shape near the free end where little is carried.
    let mat = s235();
    let bar = extrude(&[(0.0, 0.0), (60.0, 0.0), (60.0, 12.0), (0.0, 12.0)], 0.0, 10.0);
    let slot = brep_core::difference(&bar, &extrude(&[(38.0, 4.0), (52.0, 4.0), (52.0, 8.0), (38.0, 8.0)], 7.0, 11.0), T).unwrap();
    let m = mesh(&slot, 5.0, None);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: face(&m, |x| x.x.abs() < 1e-9) }];
    s.loads = vec![Load::Force { face: face(&m, |x| (x.x - 60.0).abs() < 1e-9), total: Vec3::new(0.0, 0.0, -200.0) }];
    let r = solved(&s);
    let x = settle(&s, &r).unwrap().expect("the slot is named wherever the peak is");
    let name = |id: Id| m.face_ref(id).unwrap().to_word();
    let said = x.places_words(&name).unwrap();
    println!("{:.2} at {:?}, read {:.2} at {:?}: {said}", r.worst.von_mises, r.worst.point, x.worst.von_mises, x.worst.point);
    assert!(r.worst.point.x < 20.0, "the highest stress is not at the slot");
    let slots: Vec<_> = x.places.iter().filter(|p| matches!(p.kind, Kind::Corner { .. })).collect();
    assert_eq!(slots.len(), 8);
    assert!(slots.iter().all(|p| p.highest < x.worst.von_mises), "none of its eight edges carries the peak");
    // A person finds every edge by a face that is named.
    assert!(said.starts_with("the sharp inside corners at ") && slots.iter().all(|p| p.faces.iter().any(|f| said.contains(&name(*f)))), "{said}");
}

#[test]
fn a_clamp_is_named_only_when_it_passes_the_peak_read() {
    // A plain bar bent: the clamp governs, so it is named and the rest read; the same bar pulled and bent at its middle by a
    // corner far worse: see the bracket above, whose clamp is not named.
    let mat = s235();
    let m = bench::extrude_sized(&bench::rect(10.0, 10.0), 100.0, 5.0, None);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: face(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: face(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    let r = solved(&s);
    let x = settle(&s, &r).unwrap().expect("the clamp passes the rest");
    let name = |id: Id| m.face_ref(id).unwrap().to_word();
    println!("{} / {}: {}; {}", r.worst.von_mises, x.worst.von_mises, x.away_words("4", &name), x.left_out_words("the part").unwrap());
    assert!(matches!(x.places[..], [ref p] if p.kind == Kind::Held) || x.places.iter().all(|p| p.kind == Kind::Held));
    assert!(x.away_words("4", &name).contains("away from the held face ") && !x.after_words().contains("round"));
    // Held on rollers and symmetric: nothing to name, nothing changed.
    let mut p = Study::new(&m, &mat, T);
    p.supports = vec![Support::Roller { face: face(&m, |x| x.z == 0.0) }, Support::Roller { face: face(&m, |x| x.x == 0.0) }, Support::Roller { face: face(&m, |x| x.y == 0.0) }];
    p.loads = vec![Load::Force { face: face(&m, |x| x.z == 100.0), total: Vec3::Z * 1000.0 }];
    assert_eq!(settle(&p, &solved(&p)).unwrap(), None);
}

#[test]
fn a_rollers_singular_rim_is_a_held_place_and_not_its_whole_face() {
    // A block on a roller, its end leaning out at 135 degrees over the rim and pressed down there: it pivots on the rim.
    let mat = s235();
    let m = mesh(&extrude(&[(0.0, 0.0), (40.0, 0.0), (55.0, 15.0), (55.0, 20.0), (0.0, 20.0)], 0.0, 10.0), 5.0, None);
    let mut s = Study::new(&m, &mat, T);
    let on = |k: fn(Vec3) -> f64| Support::Roller { face: face(&m, move |x| k(x).abs() < 1e-9) };
    s.supports = vec![on(|x| x.x), on(|x| x.y), on(|x| x.z)];
    s.loads = vec![Load::Force { face: face(&m, |x| (x.x - 55.0).abs() < 1e-9), total: Vec3::new(0.0, -2000.0, 0.0) }];
    let r = solved(&s);
    let x = settle(&s, &r).unwrap().expect("the rim passes the rest");
    let name = |id: Id| m.face_ref(id).unwrap().to_word();
    println!("{} at {:?} / {} at {:?}: {}; {:.3} left out", r.worst.von_mises, r.worst.point, x.worst.von_mises, x.worst.point, x.places_words(&name).unwrap(), x.left_out);
    assert!(r.worst.on_support && !x.worst.on_support && x.worst.von_mises < r.worst.von_mises);
    assert!(x.places.len() == 1 && x.places[0].kind == Kind::Held);
    assert!(x.places[0].edges.iter().all(|e| [e.0, e.1].iter().all(|q| (q.x - 40.0).abs() < 1e-9 && q.y.abs() < 1e-9)), "the leaning edge alone");
    let foot = m.nodes.iter().position(|q| q.y == 0.0 && q.x < 10.0).unwrap();
    assert!(!x.skip[foot], "the rest of the roller's face is read");
}

#[test]
fn no_verdict_is_given_where_too_little_is_left() {
    let mat = s235();
    // A stub squeezed between its clamp and a load: the clamp's zone holds most of the energy, or every element.
    let m = bench::extrude_sized(&bench::rect(10.0, 10.0), 10.0, 5.0, None);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: face(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: face(&m, |x| x.z == 10.0), total: Vec3::new(500.0, 0.0, 0.0) }];
    let r = solved(&s);
    let x = settle(&s, &r).unwrap().unwrap();
    let name = |id: Id| m.face_ref(id).unwrap().to_word();
    println!("loaded out {:.3}, left out {:.3}: {:?} {:?}", x.loaded_out, x.left_out, x.silent(), x.silent_words(&name));
    assert!(matches!(x.silent(), Some(Silent::Loaded | Silent::Nothing)));
    assert!(x.silent_words(&name).unwrap().starts_with("not given: "));
}

#[test]
#[ignore = "release: the bracket at h 5, 2.5 and 1.25 (656,196 DOF, about 2 GB, 80 s)"]
fn the_corner_grows_and_the_figure_away_from_it_holds() {
    let (b, mat) = (bracket(), s235());
    let mut rows = Vec::new();
    for h in [5.0, 2.5, 1.25] {
        let m = mesh(&b, h, None);
        let s = bent(&m, &mat);
        let r = solved(&s);
        let x = settle(&s, &r).unwrap().unwrap();
        println!("h {h}: whole {:.2}, corner {:.2}, read {:.3} at {:?}, gap {:.3}, left out {:.3} (energy {:.3}), {} place(s)", r.worst.von_mises, x.places[0].highest, x.worst.von_mises, x.worst.point, x.gap, x.left_out, x.loaded_out, x.places.len());
        rows.push((r.worst.von_mises, x.worst.von_mises));
    }
    assert!(rows[1].0 > 1.2 * rows[0].0 && rows[2].0 > 1.1 * rows[1].0, "the corner grows");
    assert!((rows[2].1 / rows[1].1 - 1.0).abs() < 0.01 && (rows[1].1 / rows[0].1 - 1.0).abs() < 0.01, "the figure away from it holds");
}
