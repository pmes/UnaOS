// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYNAMES (LEDGER SR1364): a study selects every support and load face by its durable brep_core `Ref`, resolved
//! by `Brep::resolve_face` on the body the mesh carries (`VolMesh::face`), on every mesher road; a word that names no
//! face, or more than one, refuses by name; nothing falls back to the old index name.
//!
//! * General road, the L bracket (a UNION of two boxes, SR1341's general_bracket body WITHOUT its former `tagged`
//!   rename): the index word `[extrude side 0 1]` is carried by A's x = 40 end and B's x = 10 side; VUGSTUDYLIFT
//!   (SR1386) resolves it to the body's own lineage, operand 0's (A's end), where SR1364 refused it `AmbiguousFace` 2
//!   (B is the joined tool: its side is named `[operand 1 ..]`). With A's end split by a slot the word names two
//!   faces of the lineage and refuses `AmbiguousFace` with the count 2 (the pinned sentence, unchanged); the faces a
//!   person picks read back as the source words `[operand 0 [swept extrude 1]]` and `[operand 1 [swept extrude 2]]`,
//!   and the study holds.
//! * Two words of ONE face (a side's index word and its source word) are one face: a load on one and a support on the
//!   other refuse `LoadOnSupport` (the old Name comparison saw two different values only when the words differed).
//! * A source on no face (`SourceGone`), a word naming an edge (`WrongKind`), an index word naming nothing (`NoSuch`):
//!   `NoSuchFace` with brep_core's reason. Every new refusal's Display is pinned.
//! * The heap a mesh's body adds (`VolMesh::heap_bytes`) on the largest fixtures, printed: the mesh is the caller's,
//!   borrowed by the study, so `Cost.bytes` does not hold it (SR1349's rule is about the study's own heap); a caller
//!   with one byte budget for both takes `heap_bytes` off first (doc_core `solve_study`, SR1371).

mod bench;

use bench::{T, iso_fixture, mesh, name_where, quarter_annulus, quarter_plate, rect};
use fea_core::{FeaError, Load, NameRefusal, Ref, RefKind, Study, Support, free_modes, run};
use geom_core::Vec3;
use volmesh_core::brep_core::{self, EntityId, OpKind, Source};
use volmesh_core::{MeshParams, SizeField, mesh_general};

fn boxb(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> brep_core::Brep {
    let p = rect(x1 - x0, y1 - y0);
    brep_core::extrude(&p, &volmesh_core::Frame::WORLD.moved(Vec3::new(x0, y0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

fn swept(k: u8, e: u32) -> Ref {
    Ref::Face(Source::Operand { k, of: Box::new(Source::Swept { op: OpKind::Extrude, entity: EntityId(e) }) })
}

#[test]
fn the_general_road_selects_by_durable_words_and_refuses_the_shared_index_word() {
    let body = brep_core::union(&boxb(0.0, 0.0, 0.0, 40.0, 10.0, 20.0), &boxb(-5.0, 5.0, 2.0, 10.0, 40.0, 18.0), T).unwrap();
    let mg = mesh_general(&body, &MeshParams { h: 5.0, max_elements: 2_000_000 }, &SizeField::new(), T).unwrap();
    let m = &mg.mesh;
    let mat = iso_fixture();
    let shared = Ref::Name(brep_core::Name { op: OpKind::Extrude, role: brep_core::Role::Side, a: 0, b: 1 });
    let mut s = Study::new(m, &mat, T);
    s.supports = vec![Support::Fixed { face: shared.clone() }];
    s.loads = vec![Load::Force { face: swept(1, 2), total: Vec3::new(0.0, 0.0, -1000.0) }];
    // VUGSTUDYLIFT (SR1386): the shared index word is the body's own (operand 0's) face, A's x = 40 end.
    assert_eq!(m.face(&shared), m.face(&swept(0, 1)), "the index word is A's end");
    assert!(free_modes(&s).unwrap().is_empty(), "the index word holds the bracket");
    // A slot splits A's end in two: the word names two faces of the body's own lineage and refuses by name.
    let slotted = brep_core::difference(&body, &boxb(35.0, -1.0, 6.0, 45.0, 11.0, 14.0), T).unwrap();
    let ms = mesh_general(&slotted, &MeshParams { h: 5.0, max_elements: 2_000_000 }, &SizeField::new(), T).unwrap();
    let mut s2 = Study::new(&ms.mesh, &mat, T);
    s2.supports = vec![Support::Fixed { face: shared.clone() }];
    s2.loads = vec![Load::Force { face: swept(1, 2), total: Vec3::new(0.0, 0.0, -1000.0) }];
    let e = free_modes(&s2).unwrap_err();
    assert_eq!(e, FeaError::AmbiguousFace { face: shared.clone(), item: "support", index: 0, count: 2 });
    let text = e.to_string();
    println!("{text}");
    assert_eq!(text, PIN_AMBIGUOUS);
    // The faces a person picks (by where they are) read back as the source words, and the study holds.
    let end = name_where(m, |x| (x.x - 40.0).abs() <= 1e-9);
    let arm = name_where(m, |x| (x.y - 40.0).abs() <= 1e-9);
    assert_eq!(end, swept(0, 1), "A's x = 40 end: {}", end.to_word());
    assert_eq!(arm, swept(1, 2), "B's y = 40 end: {}", arm.to_word());
    s.supports = vec![Support::Fixed { face: end }];
    assert!(free_modes(&s).unwrap().is_empty(), "the source words hold the bracket");
}

#[test]
fn two_words_of_one_face_are_one_face() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let side = name_where(&m, |x| x.y == 0.0);
    assert_eq!(side, Ref::Face(Source::Swept { op: OpKind::Extrude, entity: EntityId(0) }), "{}", side.to_word());
    let slot = m.face(&side).unwrap();
    let index = Ref::Name(m.body.faces[slot as usize].name);
    assert_eq!(m.face(&index), Ok(slot), "the index word resolves to the same face");
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }, Support::Roller { face: index.clone() }];
    s.loads = vec![Load::Pressure { face: side.clone(), p: 1.0 }];
    let e = run(&s).unwrap_err();
    assert_eq!(e, FeaError::LoadOnSupport { load: 0, support: 1, face: side.clone() });
    println!("{e}");
}

#[test]
fn a_word_that_names_no_face_refuses_with_brep_cores_reason() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let root = name_where(&m, |x| x.z == 0.0);
    let study = |face: Ref| {
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![Support::Fixed { face: root.clone() }];
        s.loads = vec![Load::Force { face, total: Vec3::new(0.0, -1.0, 0.0) }];
        s
    };
    // A source on no face: the sketch entity 77 was never swept.
    let src = Source::Swept { op: OpKind::Extrude, entity: EntityId(77) };
    let gone = Ref::Face(src.clone());
    let e = run(&study(gone.clone())).unwrap_err();
    assert_eq!(e, FeaError::NoSuchFace { face: gone.clone(), item: "load", index: 0, why: NameRefusal::SourceGone { src } });
    println!("{e}");
    assert_eq!(e.to_string(), PIN_GONE);
    // A word naming an edge.
    let edge = m.body.edge_ref(0).unwrap();
    let e = run(&study(edge.clone())).unwrap_err();
    assert_eq!(e, FeaError::NoSuchFace { face: edge.clone(), item: "load", index: 0, why: NameRefusal::WrongKind { want: RefKind::Face, got: RefKind::Edge } });
    println!("{e}");
    assert!(e.to_string().ends_with("the word names an edge, not a face"));
    // An index word naming nothing.
    let ghost = bench::ghost_of(&root);
    let e = run(&study(ghost.clone())).unwrap_err();
    assert_eq!(e, FeaError::NoSuchFace { face: ghost.clone(), item: "load", index: 0, why: NameRefusal::NoSuch { kind: RefKind::Face } });
    println!("{e}");
    assert_eq!(e.to_string(), PIN_NOSUCH);
}

#[test]
fn the_heap_a_mesh_body_adds_on_the_largest_fixtures() {
    let graded = |n: u32| {
        let p = quarter_plate();
        let sw = volmesh_core::Sweep::Extrude { profile: &p, frame: volmesh_core::Frame::WORLD, dir: Vec3::Z, length: 2.0 };
        let f = SizeField { per_quarter_turn: Some(n), faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
        volmesh_core::mesh_sweep_sized(&sw, &MeshParams { h: 10.0, max_elements: 10_000_000 }, &f, T).unwrap().mesh
    };
    let cases = vec![
        ("Kirsch graded 16 per quarter turn (stream_peak's graded16)", graded(16)),
        ("Kirsch uniform h 3.93", mesh(&quarter_plate(), 2.0, 3.93)),
        ("Lame uniform h 2.5", mesh(&quarter_annulus(10.0, 20.0), 10.0, 2.5)),
        ("cantilever h 3.333", mesh(&rect(10.0, 10.0), 100.0, 10.0 / 3.0)),
    ];
    println!("| mesh | elements | heap bytes | of which the body | body share |");
    for (label, m) in &cases {
        use std::mem::size_of;
        let own = m.nodes.capacity() * size_of::<Vec3>() + m.tets.capacity() * size_of::<[u32; 10]>() + m.boundary.capacity() * size_of::<volmesh_core::BoundaryTri>();
        let all = m.heap_bytes();
        let body = all - own;
        println!("| {label} | {} | {all} | {body} | {:.4} % |", m.tets.len(), 100.0 * body as f64 / all as f64);
        assert!(body > 0 && body < all / 20, "{label}: the body is {body} of {all} bytes");
    }
}

const PIN_AMBIGUOUS: &str =
    "AmbiguousFace: support 0 names the face [extrude side 0 1], which is 2 faces of the body; name one of them by its source word";
const PIN_GONE: &str = "NoSuchFace: load 0 names the face [swept extrude 77], which the body does not resolve: [swept extrude 77] is on no face of the body";
const PIN_NOSUCH: &str =
    "NoSuchFace: load 0 names the face [extrude cap_start 0 99], which the body does not resolve: no face of the body is where the word says";
