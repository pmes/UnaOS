// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-FORECAST (LEDGER SR1542): a study of a thin part says what its mesh will cost before meshing starts, and a part
//! whose thin wall would take more than the machine's limit is refused before any round, naming the wall.

use doc_core::{Limits, Progress, Tol, read, replay, solve_study_watched};

const TEE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=20 y=0
point c sketch=s1 x=20 y=20
point d sketch=s1 x=0 y=20
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=a
extrude pl sketch=s1 outer=l1 dir=[0 0 1] length=1
sketch s2 o=[0 0 1] z=[0 0 1] x=[1 0 0]
point e sketch=s2 x=0 y=9.5
point f sketch=s2 x=20 y=9.5
point g sketch=s2 x=20 y=10.5
point k sketch=s2 x=0 y=10.5
line m1 sketch=s2 a=e b=f
line m2 sketch=s2 a=f b=g
line m3 sketch=s2 a=g b=k
line m4 sketch=s2 a=k b=e
extrude rb sketch=s2 outer=m1 dir=[0 0 1] length=8 as=join into=pl
material mat of=pl lib=steel-s235
study t1 of=pl h=2.3
support base study=t1 kind=fixed face=[operand 0 [extrude cap_start 0 0]]
load top study=t1 face=[operand 1 [extrude cap_end 0 0]] force=[0 10 0]
";

fn study() -> doc_core::StudyOut {
    let doc = read(TEE).unwrap();
    let r = replay(&doc, Tol::default());
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    r.studies[0].clone()
}

#[test]
fn a_thin_part_says_its_cost_before_meshing() {
    let st = study();
    let mut words: Vec<String> = Vec::new();
    let mut w = |p: &Progress| {
        words.push(p.words.clone());
        true
    };
    let solved = solve_study_watched(&st, Limits::new(400_000, 1 << 30), Tol::default(), &mut w);
    let first = words.iter().find(|x| x.starts_with("meshing: about ")).expect("the forecast is said");
    let at_first = words.iter().position(|x| x == first).unwrap();
    let round = words.iter().position(|x| x.starts_with("meshing (round 1")).expect("the rounds are said");
    println!("{first}");
    assert!(at_first < round, "said before the first round");
    assert!(first.contains(" elements, about ") && first.contains(" MB, seconds"), "{first}");
    assert!(first.contains("; the thinnest wall 1.000 mm between [operand 0 [extrude cap_start 0 0]] and ["), "{first}");
    let s = solved.unwrap();
    println!("{} T10, peak {:.3} MPa", s.mesh.mesh().tets.len(), s.peak.peak);
}

#[test]
fn a_thin_wall_past_the_limit_is_refused_before_meshing() {
    let st = study();
    let mut rounds = 0;
    let mut w = |p: &Progress| {
        if p.words.starts_with("meshing (round") {
            rounds += 1;
        }
        true
    };
    let e = solve_study_watched(&st, Limits::new(500, 1 << 30), Tol::default(), &mut w).map(|_| ()).unwrap_err().to_string();
    println!("{e}");
    assert_eq!(rounds, 0, "refused before any round");
    assert!(e.contains("ThinWall: the wall between [operand 0 [extrude cap_start 0 0]] and [") && e.contains("is 1.000 mm thick at (") && e.contains("past the limit of 500"), "{e}");
}

/// FORECAST-FACE-WORDS (LEDGER SR1564): the SR1520 enclosure (2 mm walls, its 1 mm lip). The forecast named the lip's faces
/// by sketch entity number (`[operand 1 [swept extrude 58]]`); it names them in the document's own words, and each word is
/// one a person can type: a load on it replays onto exactly that face.
const ENCLOSURE: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/encl-study.vug");

/// Every `swept <op> <entity>` in `w` names its entity by a statement id the document declares, never a number.
fn entities_by_id(w: &str, doc: &str) -> bool {
    let ids: Vec<&str> = doc.lines().filter_map(|l| l.split_whitespace().nth(1)).collect();
    w.split("[swept ").skip(1).all(|t| {
        let e = t.split_whitespace().nth(1).unwrap_or("").trim_end_matches(']');
        !e.is_empty() && !e.chars().all(|c| c.is_ascii_digit()) && ids.contains(&e)
    })
}

/// The document with one load on each word, replayed: the brep `Id` of the face each load's word resolves to.
fn typed(words: &[String]) -> Vec<u64> {
    let mut text = String::from(ENCLOSURE);
    for (k, w) in words.iter().enumerate() {
        text.push_str(&format!("load find{k} study=t1 face={w} force=[0 1 0]\n"));
    }
    let r = replay(&read(&text).unwrap(), Tol::default());
    assert!(r.failures.is_empty(), "every word the forecast says is one the document reads: {:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    let s = &r.studies[0];
    s.loads.iter().skip(1).map(|(_, l)| s.body.faces[s.body.resolve_face(l.face().unwrap()).unwrap() as usize].id.0).collect()
}

#[test]
fn the_enclosure_names_its_thinnest_wall_in_its_own_words() {
    let doc = read(ENCLOSURE).unwrap();
    let st = replay(&doc, Tol::default()).studies[0].clone();
    let fc = doc_core::forecast_study(&st, Tol::default()).expect("the general road").expect("a forecast");
    let said = doc_core::forecast_words(&fc);
    println!("{said}");
    let w = &fc.walls[0];
    assert!((w.gap - 0.993).abs() < 5e-4, "the lip's wall: {}", w.gap);
    assert!(said.contains(&format!("between {} and {}", w.faces[0], w.faces[1])), "{said}");
    for f in &w.faces {
        assert!(entities_by_id(f, ENCLOSURE), "a face named by an entity number: {f}");
    }
    assert_eq!(typed(&w.faces.to_vec()), w.ids.iter().map(|i| i.0).collect::<Vec<_>>(), "each word replays onto its own face");
}

/// Past a cap of 100,000 (its forecast is about 127,000) the enclosure is refused before any round, the wall's faces in
/// the document's words.
#[test]
fn the_enclosures_thin_wall_refusal_names_its_faces_in_its_own_words() {
    let doc = read(ENCLOSURE).unwrap();
    let st = replay(&doc, Tol::default()).studies[0].clone();
    let mut rounds = 0;
    let mut w = |p: &Progress| {
        if p.words.starts_with("meshing (round") {
            rounds += 1;
        }
        true
    };
    let e = solve_study_watched(&st, Limits::new(100_000, 1 << 30), Tol::default(), &mut w).map(|_| ()).unwrap_err().to_string();
    println!("{e}");
    assert_eq!(rounds, 0, "refused before any round");
    let between = e.split("ThinWall: the wall between ").nth(1).expect("the ThinWall sentence");
    let (a, rest) = between.split_once(" and ").unwrap();
    let b = rest.split(" is ").next().unwrap();
    for f in [a, b] {
        assert!(f.starts_with('[') && entities_by_id(f, ENCLOSURE), "a face named by an entity number: {f}");
    }
}

/// VOLMESH-LIP (LEDGER SR1565): a finished mesh whose surface settled only by withholding boundary splits says so with
/// the count; one that settled by itself says "meshed" as it always did. The tee, its chains frozen after 1.
#[test]
fn a_frozen_mesh_is_said() {
    use doc_core::{STUDY_GENERAL_GRADE, meshed_words};
    use volmesh_core::{BodyMesh, GeneralOptions, MAX_RECONCILE, MeshParams, SizeField, mesh_general_watched};
    let st = replay(&read(TEE).unwrap(), Tol::default()).studies[0].clone();
    let field = SizeField { per_quarter_turn: None, faces: vec![], grade: STUDY_GENERAL_GRADE };
    let mesh = |cap| {
        let opts = GeneralOptions { max_reconcile: cap, ..GeneralOptions::default() };
        mesh_general_watched(&st.body, &MeshParams { h: 2.3, max_elements: 400_000 }, &field, opts, Tol::default(), &mut |_| true).unwrap()
    };
    let (frozen, settled) = (mesh(1), mesh(MAX_RECONCILE));
    println!("{} / {}", meshed_words(&BodyMesh::General(frozen.clone())), meshed_words(&BodyMesh::General(settled.clone())));
    assert!(frozen.stats.frozen > 0 && settled.stats.frozen == 0);
    assert_eq!(meshed_words(&BodyMesh::General(frozen.clone())), format!("meshed; {} boundary splits withheld to settle the surface", frozen.stats.frozen));
    assert_eq!(meshed_words(&BodyMesh::General(settled)), "meshed");
}

/// FORECAST-LOW-BOUND (LEDGER SR1617), release: every document of the evidence that is studied by the general road, and the
/// keyed shaft at the size where 386,254 was said and 90,287 made: the count made is inside the range said.
#[test]
#[ignore = "release: nine studied documents meshed, the largest about 130,000 T10"]
fn every_studied_document_is_inside_its_forecast() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat");
    let doc = |f: &str| std::fs::read_to_string(root.join(f)).unwrap();
    let keyed = doc("vugcut/parts/keyed-shaft-study.vug");
    let finer: String = keyed.lines().map(|l| if l.starts_with("study ") { "study t1 of=sh h=2 quarter=4\n".into() } else { format!("{l}\n") }).collect();
    let mut docs = vec![(String::from("keyed shaft, h 2, 4 a quarter"), finer), (String::from("keyed shaft"), keyed)];
    for f in ["vugcut/parts/radial-slot-study", "vugcut/parts/plate-hole-tension", "vugthin/measure/shaft-study-q2", "vugnext/sr1522/shaft-study-q4", "vugnext/sr1520-measure/bracket-full", "vugnext/sr1520-measure/encl-study", "vugnext/sr1524/encl-chain-study"] {
        docs.push((f.into(), doc(&format!("{f}.vug"))));
    }
    for (name, text) in docs {
        let r = replay(&read(&text).unwrap(), Tol::default());
        assert!(r.failures.is_empty(), "{name}: {}", r.failures[0]);
        let s = &r.studies[0];
        let n = doc_core::forecast_study(s, Tol::default()).expect("the general road").expect("a forecast").elements;
        let field = volmesh_core::SizeField { per_quarter_turn: s.quarter, faces: vec![], grade: doc_core::STUDY_GENERAL_GRADE };
        let g = volmesh_core::mesh_general(&s.body, &volmesh_core::MeshParams { h: s.h, max_elements: 2_000_000 }, &field, Tol::default()).unwrap();
        let made = g.stats.elements as u64;
        println!("{name}: made {made} / forecast {n} = {:.3}", made as f64 / n as f64);
        assert!((n / doc_core::FORECAST_SPREAD..=n * doc_core::FORECAST_SPREAD).contains(&made), "{name}: {made} made, forecast {n}");
    }
}
