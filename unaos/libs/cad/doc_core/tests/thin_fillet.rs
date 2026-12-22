// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-THIN-FILLET (LEDGER SR1555), the seat's closed cases for the cure (peel then relax), on SR1522's stepped
//! shaft (vug-view tests/sr1522_frames.rs: a 60 mm shaft r 8 / r 12, its shoulder filleted r 1, its end chamfered 1 x 1,
//! fixed at one end, 500 N at the other), each meshed by volmesh_core at the study's own grade with the cure on and off:
//! 1. at SR1522's study fields (h 3, quarter 2 and quarter 4, where its peaks 70.72 and 72.90 MPa were measured) the cure
//!    takes no action: the two meshes are the same, node for node (quarter 4: SR1522's mesh; quarter 2: SR1522's
//!    elements and rounds, some untangled nodes lifted by VOLMESH-PLATE-Q2, SR1567, its peak 70.723 -> 70.724);
//! 2. at h 4 quarter 2, where its rounds invert again and again and the cure moves mid nodes, both are solved and the peak
//!    difference stated.
//! Release only (`cargo test --release -p doc_core --test thin_fillet -- --ignored`).

use doc_core::{STUDY_GENERAL_GRADE, Tol, read, replay};
use volmesh_core::{GeneralOptions, MeshParams, SizeField, mesh_general_watched};
// SR1555: the seat's comparison below reads fea_core's peak module.

fn shaft(study: &str) -> String {
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s1 o=[0 0 0] z=[0 -1 0] x=[1 0 0]\npoint a sketch=s1 x=0 y=0\npoint b sketch=s1 x=60 y=0\n\
         point c sketch=s1 x=60 y=8\npoint d sketch=s1 x=30 y=8\npoint e sketch=s1 x=30 y=12\npoint f sketch=s1 x=0 y=12\n\
         line l1 sketch=s1 a=a b=b\nline l2 sketch=s1 a=b b=c\nline l3 sketch=s1 a=c b=d\nline l4 sketch=s1 a=d b=e\n\
         line l5 sketch=s1 a=e b=f\nline l6 sketch=s1 a=f b=a\n\
         revolve sh sketch=s1 outer=l1 axis_o=[0 0] axis_d=[1 0] angle=6.283185307179586\n\
         chamfer ch on=sh edges=[[edge [swept revolve l2] [swept revolve l3]]] d1=1 d2=1\n\
         fillet fs on=ch edges=[[edge [swept revolve l3] [swept revolve l4]]] r=1\n\
         material m1 of=sh lib=steel-s235\nstudy t1 of=sh {study}\nsupport root study=t1 kind=fixed face=[swept revolve l6]\n\
         load tip study=t1 face=[swept revolve l2] force=[0 0 -500]\n"
    )
}

fn study(text: &str) -> doc_core::StudyOut {
    let r = replay(&read(text).unwrap(), Tol::default());
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    r.studies[0].clone()
}

fn mesh(st: &doc_core::StudyOut, cure: bool) -> volmesh_core::GeneralMesh {
    let field = SizeField { per_quarter_turn: st.quarter, faces: vec![], grade: STUDY_GENERAL_GRADE };
    let opts = GeneralOptions { curved_cure: cure, ..GeneralOptions::default() };
    mesh_general_watched(&st.body, &MeshParams { h: st.h, max_elements: 2_000_000 }, &field, opts, Tol::default(), &mut |_| true).unwrap()
}

#[test]
#[ignore = "release: the shaft at quarter 4 is about 170,000 nodes, meshed twice"]
fn at_the_sr1522_study_fields_the_cure_takes_no_action() {
    for q in ["h=3 quarter=2", "h=3 quarter=4"] {
        let st = study(&shaft(q));
        let (on, off) = (mesh(&st, true), mesh(&st, false));
        println!("{q}: {} T10, {} rounds; peeled for inversion {}, relaxed {}; log {:?}", on.stats.elements, on.stats.rounds, on.stats.peeled_inverted, on.stats.relaxed, on.log);
        assert_eq!((on.stats.peeled_inverted, on.stats.relaxed), (0, 0), "{q}");
        assert_eq!(on.mesh, off.mesh, "{q}: the same mesh, so the same peak");
    }
}

#[test]
#[ignore = "release: the shaft at h 4 meshed twice and solved twice"]
fn where_the_cure_moves_nodes_the_peak_with_and_without_it() {
    let st = study(&shaft("h=4 quarter=2"));
    let mut peaks = Vec::new();
    for cure in [false, true] {
        let g = mesh(&st, cure);
        let s = st.study(&g.mesh, 6 << 30, Tol::default());
        let r = fea_core::run(&s).unwrap();
        let w = r.worst;
        println!(
            "cure {cure}: {} T10, {} rounds, moved {} (at most {:.5} mm, {:.3} %); peak {:.3} MPa at ({:.3}, {:.3}, {:.3})",
            g.stats.elements, g.stats.rounds, g.stats.relaxed, g.stats.relax_max, 100.0 * g.stats.relax_share, w.von_mises, w.point.x, w.point.y, w.point.z
        );
        peaks.push(w.von_mises);
    }
    println!("peak with the cure against without: {:+.3} MPa ({:+.3} %)", peaks[1] - peaks[0], 100.0 * (peaks[1] - peaks[0]) / peaks[0]);
}

const FILLETED: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugnext/sr1524/encl-chain-study.vug");

/// The seat's question "do the moved nodes matter": SR1524's floor-filleted enclosure (its own study, h 4 quarter 2)
/// meshed with the cure (mid nodes relaxed) and solved, against the same body meshed finer at its fillet (its concave
/// fillet faces at 0.5 r, a mesh that needs no relax) and solved: the peak, where, the patch gap, the largest stress on
/// the fillet, and whether a moved node is in the peak's patch, side by side.
#[test]
#[ignore = "release: two enclosure meshes of about 130,000 and 176,000 T10, each solved"]
fn the_relaxed_enclosure_against_a_finer_one_that_needs_no_relax() {
    let tol = Tol::default();
    let st = study(FILLETED);
    let b = &st.body;
    let fillet: Vec<u32> = (0..b.faces.len() as u32)
        .filter(|&i| {
            let f = &b.faces[i as usize];
            f.reversed && matches!(f.surface, brep_core::Surface::Cylinder { r, .. } | brep_core::Surface::Torus { minor: r, .. } if (r - 1.0).abs() < 1e-9)
        })
        .collect();
    let fine_faces = fillet.iter().map(|&i| volmesh_core::FaceSize { face: b.face_ref(i).unwrap(), h: 0.5 }).collect();
    for (label, faces) in [("relaxed (h 4 quarter 2)", vec![]), ("fillet at 0.5 r (h 4 quarter 2)", fine_faces)] {
        let field = SizeField { per_quarter_turn: st.quarter, faces, grade: STUDY_GENERAL_GRADE };
        let t = std::time::Instant::now();
        let g = mesh_general_watched(b, &MeshParams { h: st.h, max_elements: 2_000_000 }, &field, GeneralOptions::default(), tol, &mut |_| true).unwrap();
        let s = st.study(&g.mesh, 12 << 30, tol);
        let r = fea_core::run(&s).unwrap();
        let ids: Vec<brep_core::Id> = fillet.iter().map(|&i| b.faces[i as usize].id).collect();
        let (mut root, mut at) = (0.0f64, brep_core::Vec3::ZERO);
        for bt in g.mesh.boundary.iter().filter(|bt| ids.contains(&bt.face)) {
            for &n in &bt.nodes {
                if r.nodal_von_mises[n as usize] > root {
                    root = r.nodal_von_mises[n as usize];
                    at = g.mesh.nodes[n as usize];
                }
            }
        }
        let mv = fea_core::peak::moved_nodes(&s, &r);
        println!(
            "{label}: {} T10, {} rounds, {:.1} s; moved {} (at most {:.5} mm, {:.3} %); peak {:.3} MPa at ({:.3}, {:.3}, {:.3}), patch gap {:.2} %; on the fillet {:.3} MPa at ({:.3}, {:.3}, {:.3}); moved nodes in the peak's patch {}",
            g.stats.elements, g.stats.rounds, t.elapsed().as_secs_f64(), g.stats.relaxed, g.stats.relax_max, 100.0 * g.stats.relax_share,
            r.worst.von_mises, r.worst.point.x, r.worst.point.y, r.worst.point.z, 100.0 * fea_core::peak::patch_gap(&s, &r),
            root, at.x, at.y, at.z, mv.map(|m| m.at_peak).unwrap_or(0)
        );
    }
}
