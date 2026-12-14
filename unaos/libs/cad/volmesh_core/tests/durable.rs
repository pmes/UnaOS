// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYNAMES (LEDGER SR1364): a volume mesh is tagged against the body it was asked to mesh, and a face is named by
//! its durable brep_core `Ref`, on every road.
//!
//! * Swept road through `mesh_body`: the triangles carry the CALLER's face Ids (the caller's body here has every face
//!   Id moved by 1000, so a mesh tagged on volmesh's own replay carries none of them) and `VolMesh::body` is the caller's.
//! * General road: `VolMesh::body` is the meshed body, every triangle's face one of its faces, every node on it.
//! * A size field names its face by a durable word: the source word `[swept extrude 4]` and the index word of the same
//!   face give the same mesh bit for bit; after a union the index word two operands share is operand 0's face
//!   (VUGSTUDYLIFT SR1386: the body's own lineage) and sizes the mesh bit for bit as that face's source word does; with
//!   that face split by a slot it refuses `AmbiguousFace` with the count, the source word `[operand 1 ..]` resolves; a word whose source is on no face refuses `NoSuchFace` with
//!   brep_core's `SourceGone`. Every refusal's Display is pinned (the sentence a face shows).

mod common;
use brep_core::{Brep, EntityId, OpKind, Source};
use common::*;
use volmesh_core::{BodyMesh, FaceSize, MeshParams, NameRefusal, Ref, Refusal, SizeField, mesh_body, mesh_body_sized, mesh_general};

fn params(h: f64) -> MeshParams {
    MeshParams { h, max_elements: 2_000_000 }
}

fn boxb(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Brep {
    let p = volmesh_core::Profile { outer: lines(&rect(0.0, 0.0, x1 - x0, y1 - y0)), holes: vec![] };
    brep_core::extrude(&p, &volmesh_core::Frame::WORLD.moved(volmesh_core::Vec3::new(x0, y0, z0)), volmesh_core::Vec3::Z, z1 - z0, T).unwrap()
}

/// Every triangle's face is a face of `m.body` and every node lies on that face's surface (1e-9 mm).
fn tagged_on_body(label: &str, m: &volmesh_core::VolMesh) {
    for (t, b) in m.boundary.iter().enumerate() {
        let f = m.body.faces.iter().find(|f| f.id == b.face).unwrap_or_else(|| panic!("{label}: triangle {t} names no face of the body"));
        for &n in &b.nodes {
            assert!(f.surface.distance(m.nodes[n as usize]) <= 1e-9, "{label}: triangle {t} node {n} off its face");
        }
    }
}

#[test]
fn every_road_tags_against_the_body_it_was_asked_to_mesh() {
    // Swept road: the caller's body is the sweep with every face Id moved by 1000.
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    let mut caller = brep_core::extrude(&p, &volmesh_core::Frame::WORLD, volmesh_core::Vec3::Z, 2.0, T).unwrap();
    for f in &mut caller.faces {
        f.id = brep_core::Id(f.id.0 + 1000);
    }
    let Ok(BodyMesh::Swept(m)) = mesh_body(&caller, &s, &params(10.0), T) else { panic!("the swept road") };
    assert_eq!(m.mesh.body, caller, "the mesh carries the caller's body");
    assert!(m.mesh.boundary.iter().all(|b| b.face.0 > 1000), "every triangle carries a caller face Id");
    tagged_on_body("swept", &m.mesh);
    // Every caller face carries triangles.
    for f in &caller.faces {
        assert!(m.mesh.boundary.iter().any(|b| b.face == f.id), "face {:?} carries no triangle", f.name);
    }
    println!("swept: {} triangles on {} caller faces, heap {} bytes", m.mesh.boundary.len(), caller.faces.len(), m.mesh.heap_bytes());
    // General road: a box from the bar profile.
    let b = boxb(0.0, 0.0, 0.0, 10.0, 10.0, 10.0);
    let g = mesh_general(&b, &params(5.0), &SizeField::new(), T).unwrap();
    assert_eq!(g.mesh.body, b);
    tagged_on_body("general", &g.mesh);
    println!("general: {} triangles, heap {} bytes", g.mesh.boundary.len(), g.mesh.heap_bytes());
}

#[test]
fn a_size_field_names_its_face_by_the_durable_word() {
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    let body = brep_core::extrude(&p, &volmesh_core::Frame::WORLD, volmesh_core::Vec3::Z, 2.0, T).unwrap();
    let hole = body.faces.iter().find(|f| matches!(f.surface, brep_core::Surface::Cylinder { .. })).unwrap();
    let source = Ref::Face(Source::Swept { op: OpKind::Extrude, entity: EntityId(4) });
    let index = Ref::Name(hole.name);
    assert_eq!(hole.src, Source::Swept { op: OpKind::Extrude, entity: EntityId(4) });
    let sized = |r: &Ref| SizeField { per_quarter_turn: Some(4), faces: vec![FaceSize { face: r.clone(), h: 1.0 }], grade: 1.3 };
    let a = mesh_body_sized(&body, &s, &params(10.0), &sized(&source), T).unwrap();
    let b = mesh_body_sized(&body, &s, &params(10.0), &sized(&index), T).unwrap();
    assert_eq!(a.mesh().nodes, b.mesh().nodes, "the two words of one face give one mesh");
    assert_eq!(a.mesh().tets, b.mesh().tets);
    let plain = mesh_body_sized(&body, &s, &params(10.0), &SizeField { faces: vec![], ..sized(&source) }, T).unwrap();
    assert!(a.mesh().nodes.len() > plain.mesh().nodes.len(), "the face size took effect");
    println!("hole sized by {}: {} nodes (unsized {})", source.to_word(), a.mesh().nodes.len(), plain.mesh().nodes.len());

    // After a union: VUGSTUDYLIFT (SR1386) the index word two operands share is the body's own (operand 0's) face, so
    // it sizes the mesh exactly as that face's source word does; with that face split by a slot it names two faces of
    // the body's lineage and refuses by name (SR1364 refused it on the union itself).
    let u = brep_core::union(&boxb(0.0, 0.0, 0.0, 40.0, 10.0, 20.0), &boxb(-5.0, 5.0, 2.0, 10.0, 40.0, 18.0), T).unwrap();
    let shared = Ref::Name(brep_core::Name { op: OpKind::Extrude, role: brep_core::Role::Side, a: 0, b: 1 });
    let a_end = Ref::Face(Source::Operand { k: 0, of: Box::new(Source::Swept { op: OpKind::Extrude, entity: EntityId(1) }) });
    let sized_on = |r: &Ref| SizeField { per_quarter_turn: None, faces: vec![FaceSize { face: r.clone(), h: 2.0 }], grade: 1.3 };
    let by_index = mesh_general(&u, &params(4.0), &sized_on(&shared), T).unwrap();
    let by_source = mesh_general(&u, &params(4.0), &sized_on(&a_end), T).unwrap();
    assert_eq!(by_index.mesh.nodes, by_source.mesh.nodes, "the index word sizes A's end");
    assert_eq!(by_index.mesh.tets, by_source.mesh.tets);
    let slotted = brep_core::difference(&u, &boxb(35.0, -1.0, 6.0, 45.0, 11.0, 14.0), T).unwrap();
    let f = sized_on(&shared);
    let e = mesh_general(&slotted, &params(4.0), &f, T).unwrap_err();
    assert_eq!(e, Refusal::AmbiguousFace { face: shared.clone(), count: 2 });
    let text = e.to_string();
    println!("{text}");
    assert_eq!(text, PIN_AMBIGUOUS);
    let one = Ref::Face(Source::Operand { k: 1, of: Box::new(Source::Swept { op: OpKind::Extrude, entity: EntityId(1) }) });
    assert!(u.resolve_face(&one).is_ok(), "the source word names one face of the union");
}

#[test]
fn an_unresolved_size_word_refuses_by_name() {
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    let body = brep_core::extrude(&p, &volmesh_core::Frame::WORLD, volmesh_core::Vec3::Z, 2.0, T).unwrap();
    let gone = Ref::Face(Source::Swept { op: OpKind::Extrude, entity: EntityId(77) });
    let f = SizeField { per_quarter_turn: Some(4), faces: vec![FaceSize { face: gone.clone(), h: 1.0 }], grade: 1.3 };
    let e = mesh_body_sized(&body, &s, &params(10.0), &f, T).unwrap_err();
    let src = Source::Swept { op: OpKind::Extrude, entity: EntityId(77) };
    assert_eq!(e, Refusal::NoSuchFace { face: gone.clone(), why: NameRefusal::SourceGone { src } });
    let text = e.to_string();
    println!("{text}");
    assert_eq!(text, PIN_GONE);
}

const PIN_AMBIGUOUS: &str =
    "AmbiguousFace: the size field names the face [extrude side 0 1], which is 2 faces of the body; name one of them by its source word";
const PIN_GONE: &str = "NoSuchFace: the size field names the face [swept extrude 77], which the body does not carry as a side or cap face ([swept extrude 77] is on no face of the body)";
