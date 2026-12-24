// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CONIC-MESH (LEDGER SR1673): parts with a flat cut across a round face, solved. A UNIFORM PRESSURE p on every face makes the stress
//! -p everywhere in any solid of any shape, so it checks every curved face and edge at once against an exact answer: the bodies of
//! volmesh_core tests/cut, and as whole documents SR1627's bolt blank and pulley and SR1626's bearing housing. Then one real load each
//! on two meshes. What stays refused is refused by name.

#[path = "../../volmesh_core/tests/cut/mod.rs"]
mod cut;
mod thin;

use brep_core::{Brep, Curve};
use doc_core::{Doc, STUDY_GENERAL_GRADE, Tol, read, replay};
use fea_core::{Load, Study, Support};
use volmesh_core::{GeneralMesh, MeshParams, SizeField, Vec3, VolMesh, mesh_general};

const T: Tol = Tol::DEFAULT;
const BOLT: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcone/parts/04-bolt-blank-full.vug");
const PULLEY: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcone/parts/03-pulley-full.vug");
const HOUSING: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugmodel/parts/01-bearing-housing.vug");
const CLIP: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcone/parts/10-snap-clip-full.vug");
const COVER: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugmodel/parts/07-gearbox-cover.vug");
const ELBOW: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcone/parts/06-mitred-elbow.vug");

fn body(text: &str) -> Brep {
    let d: Doc = read(text).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    r.bodies[0].brep.clone()
}

fn meshed(what: &str, b: &Brep, h: f64, q: u32) -> GeneralMesh {
    let f = SizeField { per_quarter_turn: Some(q), faces: vec![], grade: STUDY_GENERAL_GRADE };
    let g = mesh_general(b, &MeshParams { h, max_elements: 400_000 }, &f, T).unwrap_or_else(|e| panic!("{what}: {e}"));
    let exact = brep_core::properties(b, T).unwrap().volume;
    println!(
        "{what}, h {h}, {q} a quarter: {} T10, {} DOF, {} rounds, least angle {:.2}, volume off {:.1e}, folded {:?}",
        g.stats.elements, 3 * g.mesh.nodes.len(), g.stats.rounds, g.stats.min_dihedral_deg, (g.stats.volume / exact - 1.0).abs(), g.mesh.folded().map(|f| (f.count, f.least, f.at))
    );
    assert!((g.stats.volume / exact - 1.0).abs() < if what.starts_with("a ") { 4e-3 } else { 1e-4 }, "{what}");
    g
}

fn word(b: &Brep, i: usize) -> brep_core::Ref {
    let i = i as u32;
    b.face_ref(i).or_else(|_| b.piece_ref(i)).unwrap()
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

/// The largest |stress + p I| at a node, over p.
fn squeezed(what: &str, b: &Brep, h: f64, q: u32) -> f64 {
    const P: f64 = 100.0;
    let g = meshed(what, b, h, q);
    let lib = material_core::Library::builtin();
    let mut s = Study::new(&g.mesh, lib.get("steel-s235").unwrap(), T);
    s.supports = pinned(&g.mesh);
    s.loads = (0..b.faces.len()).map(|i| Load::Pressure { face: word(b, i), p: P }).collect();
    let r = fea_core::run(&s).unwrap_or_else(|e| panic!("{what}: {e}"));
    let off = r.nodal_stress.iter().flat_map(|x| (0..6).map(|i| (x[i] + if i < 3 { P } else { 0.0 }).abs())).fold(0.0, f64::max) / P;
    println!("  uniform pressure: the stress is off -p by {off:.1e} of it at most");
    off
}

#[test]
fn a_uniform_pressure_is_the_stress_everywhere() {
    for (name, b, _) in cut::all() {
        assert!(squeezed(name, &b, 4.0, 2) < 1e-7, "{name}"); // measured: 2.1e-9 to 2.2e-8
    }
}

/// ELLIPSE-MESH (LEDGER SR1712): the same, where two rounds meet at a corner and where a round hole and a cone cross.
#[test]
fn a_uniform_pressure_where_rounds_meet() {
    for (name, b, _) in cut::met().into_iter().chain([("a hole r 3 across a taper", cut::taper_hole(3.0), 0)]) {
        assert!(squeezed(name, &b, 5.0, 2) < 1e-7, "{name}"); // measured: 2.9e-9 to 1.6e-8
    }
}

/// DRILL-POINT (LEDGER SR1675): the same, on cones that come to their tip.
#[test]
fn a_uniform_pressure_round_a_drill_s_point() {
    for (name, b) in cut::pointed() {
        assert!(squeezed(name, &b, 4.0, 2) < 1e-7, "{name}"); // measured: 3.0e-13 to 8.3e-9
    }
}

#[test]
#[ignore = "release: three documents, the largest 458,000 DOF (1.1 GB), one at a time"]
fn a_uniform_pressure_on_the_whole_parts() {
    for (name, text, h) in [("bolt blank", BOLT, 3.0), ("pulley", PULLEY, 4.0), ("bearing housing", HOUSING, 6.0)] {
        let b = body(text);
        assert!(b.edges.iter().any(|e| matches!(e.curve, Curve::Ellipse { .. } | Curve::Conic(_))));
        for q in [2, 4] {
            assert!(squeezed(name, &b, h, q) < 5e-6, "{name}"); // measured: 8.2e-9 to 1.1e-6
        }
    }
}

/// PINCH (LEDGER SR1677): the pipe tee of vugcross as drawn, its branch as wide as its run, and the shaft with a slanted oil hole.
#[test]
fn a_uniform_pressure_on_a_tee_and_a_slanted_hole() {
    const TEE: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcross/parts/01-pipe-tee.vug");
    const OIL: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugedge/parts/shaft-oil-hole.vug");
    for (name, text) in [("pipe tee", TEE), ("shaft with a slanted hole", OIL)] {
        assert!(squeezed(name, &body(text), 6.0, 2) < 1e-6, "{name}");
    }
}

/// The study of `b` held on the faces `held` finds and pulled by `force` on those `on` finds: (energy, peak, patch gap, where).
fn pulled(what: &str, b: &Brep, h: f64, q: u32, held: fn(Vec3) -> bool, on: fn(Vec3) -> bool, force: Vec3) -> (f64, f64, f64, Vec3) {
    let g = meshed(what, b, h, q);
    let find = |f: fn(Vec3) -> bool| {
        let of = |i: usize| g.mesh.boundary.iter().filter(|t| t.face == b.faces[i].id).flat_map(|t| t.nodes).all(|n| f(g.mesh.nodes[n as usize]));
        word(b, (0..b.faces.len()).find(|&i| of(i)).unwrap_or_else(|| panic!("{what}: no such face")))
    };
    let lib = material_core::Library::builtin();
    let mut s = Study::new(&g.mesh, lib.get("steel-s235").unwrap(), T);
    s.supports = vec![Support::Fixed { face: find(held) }];
    s.loads = vec![Load::Force { face: find(on), total: force }];
    let r = fea_core::run(&s).unwrap_or_else(|e| panic!("{what}: {e}"));
    let gap = fea_core::peak::patch_gap(&s, &r);
    println!("  energy {:.6} N mm, peak {:.4} MPa at {:?}, patch gap {:.2} %", r.energy, r.worst.von_mises, r.worst.point, 100.0 * gap);
    (r.energy, r.worst.von_mises, gap, r.worst.point)
}

#[test]
#[ignore = "release: ten solves, the largest 458,000 DOF, one at a time"]
fn one_load_each_on_two_meshes() {
    // Measured: the energies 2.1e-4 to 8.8e-4 apart, the taper's 2.2e-3 (1.8e-3 in SR1712; SR1713 made its coarse mesh in 1 round of 6, 3,834 T10 of 4,299); the peaks 0.13 to 1.3 % where the part has no sharp corner at its held end
    // (the hub's is there: it grows as the mesh is refined, its patch gap 41 % says so, and it is not held).
    for (name, b, h, held, on, force) in [
        ("bolt blank pulled", body(BOLT), 3.0, (|p| p.z.abs() < 1e-9) as fn(Vec3) -> bool, (|p| (p.z - 46.4).abs() < 1e-6) as fn(Vec3) -> bool, Vec3::new(0.0, 0.0, 1000.0)),
        ("hub with its keyway pulled", cut::hub(), 3.0, |p| p.z.abs() < 1e-9, |p| (p.z - 14.0).abs() < 1e-9, Vec3::new(0.0, 0.0, 1000.0)),
        ("housing, its boss pushed sideways", body(HOUSING), 6.0, |p| p.z.abs() < 1e-9, |p| (p.z - 35.0).abs() < 1e-9, Vec3::new(1000.0, 0.0, 0.0)),
        ("block with a 118 degree drilled hole", cut::pointed().remove(0).1, 4.0, |p| (p.x + 12.0).abs() < 1e-9, |p| (p.x - 12.0).abs() < 1e-9, Vec3::new(1000.0, 0.0, 0.0)),
        ("taper with a hole across it", cut::taper_hole(3.0), 4.0, |p| p.z.abs() < 1e-9, |p| (p.z - 30.0).abs() < 1e-9, Vec3::new(0.0, 0.0, 1000.0)),
        ("plate with a countersink over its edge", cut::sunk(120.0), 4.0, |p| p.y.abs() < 1e-9, |p| (p.y - 24.0).abs() < 1e-9, Vec3::new(0.0, 1000.0, 0.0)),
    ] {
        let [a, c] = [2, 4].map(|q| pulled(name, &b, h, q, held, on, force));
        assert!((a.0 / c.0 - 1.0).abs() < if name.starts_with("taper") { 2.5e-3 } else { 1e-3 }, "{name}");
        assert!(name.starts_with("hub") || (a.1 / c.1 - 1.0).abs() < a.2.max(c.2), "{name}: past the meshes' own patch gaps");
        println!("  {name}: the energy {:.2e} apart, the peak {:.2} %", (a.0 / c.0 - 1.0).abs(), 100.0 * (a.1 / c.1 - 1.0).abs());
    }
}

/// What the study of `text`'s body `of` says when it is refused.
fn refused(text: &str, of: &str, h: f64) -> String {
    let d = read(&format!("{text}material zm of={of} lib=steel-s235\nstudy zt of={of} h={h} quarter=2\n")).unwrap_or_else(|e| panic!("{e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let said = match doc_core::solve_study(&r.studies[0], doc_core::Limits::new(400_000, 1 << 30), d.tol) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("it is studied"),
    };
    println!("{said}");
    said
}

/// The other parts of SR1624 with a curved cut or beside one, each refused by a limit that is not the cut's.
#[test]
fn what_stays_refused_is_said() {
    let plate = |deg: u32| format!("vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=s1 x=0 y=0\npoint b sketch=s1 x=30 y=0\npoint c sketch=s1 x=30 y=24\npoint d sketch=s1 x=0 y=24\nline l1 sketch=s1 a=a b=b\nline l2 sketch=s1 a=b b=c\nline l3 sketch=s1 a=c b=d\nline l4 sketch=s1 a=d b=a\nextrude plate sketch=s1 outer=l1 dir=[0 0 1] length=8\nhole h1 on=plate face=[extrude cap_end 0 0] at=[4 12] d=6.6 depth=thru csink=[12 {deg}]\n");
    // SHARP-40 (LEDGER SR1715), old -> new: the usual 90 degree one, a 45 degree edge, refused -> studied; 76 degrees is refused in the same words.
    let pulled = |q: u32| format!("{}material zm of=plate lib=steel-s235\nstudy zt of=plate h=4 quarter={q}\nsupport f study=zt kind=fixed face=[operand 0 [swept extrude l1]]\nload p study=zt face=[operand 0 [swept extrude l3]] force=[0 1000 0]\n", plate(90));
    thin::agrees("the plate with a 90 degree countersink over its edge", [2, 4], &pulled, 0.05);
    let said = refused(&plate(76), "plate", 4.0);
    assert!(said.contains("meet at 38.00 degrees") && said.contains("at least 40 degrees") && said.ends_with("half its own angle, so 80 degrees or wider is studied): this part can be modelled and exported but not yet studied"), "{said}");
    assert!(refused(CLIP, "lid", 4.0).contains("a 0.00 degree corner"));
    assert!(refused(COVER, "cov", 4.0).contains("a 19.80 degree corner"));
}

/// ELLIPSE-MESH (LEDGER SR1712): the stress ON the ellipse two rounds meet in, on two meshes: a block with its top rounded r 3, held at its foot
/// and pressed by 100 MPa on the four rounds, read at the middle of each of the four corners' ellipses, between the two nodes beside it.
#[test]
#[ignore = "release: two solves, about 160,000 DOF the larger"]
fn the_stress_where_two_rounds_meet_agrees_on_two_meshes() {
    let b = cut::round_top(3.0);
    let on: Vec<_> = b.edges.iter().filter(|e| matches!(e.curve, Curve::Ellipse { .. })).collect();
    assert_eq!(on.len(), 4);
    let read = [4, 6].map(|q| {
        let g = meshed("block with its top rounded", &b, 5.0, q);
        let foot = b.faces.iter().position(|f| matches!(f.surface, brep_core::Surface::Plane { f } if f.z.z.abs() > 0.5 && f.o.z.abs() < 1e-9)).unwrap();
        let lib = material_core::Library::builtin();
        let mut s = Study::new(&g.mesh, lib.get("steel-s235").unwrap(), T);
        s.supports = vec![Support::Fixed { face: word(&b, foot) }];
        let rounds = (0..b.faces.len()).filter(|&i| matches!(b.faces[i].surface, brep_core::Surface::Cylinder { .. }));
        s.loads = rounds.map(|i| Load::Pressure { face: word(&b, i), p: 100.0 }).collect();
        let r = fea_core::run(&s).unwrap();
        let at = |e: &&brep_core::Edge| {
            let c = brep_core::section::Section::of(&e.curve).unwrap();
            let mut l: Vec<(f64, f64)> = (0..g.mesh.nodes.len()).filter(|&i| c.arc_dist(e.t0, e.t1, g.mesh.nodes[i]) < 1e-9).map(|i| (e.t0 - 1e-6 + (c.param(g.mesh.nodes[i]) - e.t0 + 1e-6).rem_euclid(std::f64::consts::TAU), r.nodal_von_mises[i])).collect();
            l.sort_by(|a, b| a.0.total_cmp(&b.0));
            let m = 0.5 * (e.t0 + e.t1);
            let k = l.partition_point(|x| x.0 < m).max(1);
            let ((ta, a), (tb, b)) = (l[k - 1], l[k]);
            a + (b - a) * (m - ta) / (tb - ta)
        };
        on.iter().map(at).collect::<Vec<f64>>()
    });
    println!("  on the ellipses: {:.4?} and {:.4?} MPa", read[0], read[1]);
    for (a, c) in read[0].iter().zip(&read[1]) {
        // Measured: 13.8 to 14.7 MPa, at most 0.78 apart: under 1 % of the pressure.
        assert!((a - c).abs() < 1.0, "{read:?}");
    }
}

/// The mitred elbow: a flange drilled with four holes 4.2 mm from the pipe and from the rim settles slowly by itself (sr1673.md: up to 21
/// rounds). ELLIPSE-MESH (SR1712), old -> new: at h 4 refused after 32 rounds -> meshed; h 3, 22 rounds and 56,032 T10 -> the figures held here.
#[test]
#[ignore = "release: two meshes"]
fn the_mitred_elbow_meshes_at_both_sizes() {
    for h in [4.0, 3.0] {
        let g = meshed("mitred elbow", &body(ELBOW), h, 2);
        assert!(g.stats.rounds <= 20 && g.mesh.folded().is_none(), "{}", g.stats);
    }
}
