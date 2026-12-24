// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDY (LEDGER SR1370, plan arc D4): the study is part of the document. `material`, `study`, `support` and `load`
//! statements read, write back byte for byte and replay to a typed `StudyOut` (doc_core `Replay::studies`), every face
//! named by brep_core's durable word and resolved by `Brep::resolve_face` on the body's FINAL solid. What an edit does
//! to the faces a study names is a replay `Failure` at the statement's line in the fix card's shape (`NoSuchFace`,
//! `AmbiguousFace` with the count, `SourceGone` naming the source and its entity), never a silent drop:
//!
//! | edit | the face word | asserted |
//! |---|---|---|
//! | a cut keeps the face | `[operand 0 ..]` / `[operand 1 ..]` resolve; the index word a cutter side shares with a plate side is the plate's side (VUGSTUDYLIFT SR1386: the body's own lineage; SR1370 refused it `AmbiguousFace` 2) | both |
//! | a boolean added after the word was written | brep_core wraps a kept face's source in its operand; VUGSTUDYLIFT (SR1386) peels operand 0, so the plain body's word `[swept extrude s1l4]` resolves to the same face, as written (SR1370 refused it `SourceGone`) | it resolves |
//! | a groove splits the face | both pieces keep one source: `AmbiguousFace` 2; VUGSTUDYLIFT (SR1387) the card offers each piece by its own piece word with its area and the faces only it touches (SR1370's card offered neither) | the count, two distinct words |
//! | a cut removes the face | `SourceGone` naming the source and its entity | the fault |
//! | the sketch entity is deleted | the word reads the id as gone: `SourceGone` naming the id as written | the fault |
//! | a pattern's count drops below the instance | `SourceGone`; at a count that keeps it, it resolves | both |
//! | a flush join merges faces and edges (SR1337 / SR1348) | either operand's top word resolves to the ONE merged face (the lift rule); no face word changes with an edge merge | one slot, the study replays |
//!
//! The read refusals (`SecondMaterial`, `NoMaterial` naming the operand materials, `LoadKind`, a face key missing or
//! extra, a bad kind or axis) and every new refusal's Display are pinned.

use doc_core::{Doc, Fault, LoadKind, StudyOut, SupportKind, What, diff, face_word, read, replay, replay_with, write};
use std::fmt::Write as _;

mod thin;

fn rect(sk: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x={x0} y={y0}\npoint {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x={x0} y={y1}\nline {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// The plate 100 x 20 x 10: `[swept extrude s1l4]` its x = 0 end, `[swept extrude s1l2]` its x = 100 end.
fn plate() -> String {
    format!("{HEAD}{}extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n", rect("s1", 0.0, 0.0, 0.0, 100.0, 20.0))
}

/// The plate with a through hole r 4 at (30, 10), cut down from the top.
fn holed() -> String {
    format!(
        "{}sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]\npoint s2p sketch=s2 x=30 y=10\ncircle s2o sketch=s2 centre=s2p r=4\n\
         extrude hole sketch=s2 outer=s2o dir=[0 0 -1] length=10 as=cut into=plate\n",
        plate()
    )
}

fn canonical(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r}\n{text}"));
    assert_eq!(write(&d), text, "write(read(text)) == text");
    assert_eq!(read(&write(&d)).expect("re-read"), d);
    d
}

fn study_of(d: &Doc) -> StudyOut {
    let r = replay(d, d.tol);
    assert!(r.failures.is_empty(), "failures: {:?}", r.failures);
    assert_eq!(r.studies.len(), 1, "one study");
    r.studies[0].clone()
}

/// The one failure of a document's replay (asserting there is exactly one).
/// VUGSTUDYLIFT (SR1386): whether every vertex of the face the study's first support names satisfies `at`.
fn lies(s: &StudyOut, at: impl Fn(brep_core::Vec3) -> bool) -> bool {
    let b = &s.body;
    let f = b.resolve_face(s.supports[0].1.face().unwrap()).unwrap();
    let l = &b.loops[b.faces[f as usize].outer as usize];
    l.coedges.iter().all(|&c| at(b.vertices[b.edges[b.coedges[c as usize].edge as usize].v[0] as usize].p))
}

fn the_failure(d: &Doc) -> doc_core::Failure {
    let r = replay(d, d.tol);
    assert_eq!(r.failures.len(), 1, "failures: {:?}", r.failures);
    assert!(r.studies.is_empty(), "a study with a failing statement is not a StudyOut");
    r.failures[0].clone()
}

const WORKED: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
param len value=100
param p value=100
sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s x=0 y=0
point b sketch=s x=10 y=0
point c sketch=s x=10 y=10
point d sketch=s x=0 y=10
line l0 sketch=s a=a b=b
line l1 sketch=s a=b b=c
line l2 sketch=s a=c b=d
line l3 sketch=s a=d b=a
extrude bar sketch=s outer=l0 dir=[0 0 1] length=(len)
material m1 of=bar lib=steel-s235
study t1 of=bar h=(10/3)
support root study=t1 kind=fixed face=[extrude cap_start 0 0]
load tip study=t1 face=[extrude cap_end 0 0] force=[0 (-p) 0]
";

#[test]
fn the_worked_document_round_trips_and_replays_to_a_typed_study() {
    let d = canonical(WORKED);
    let s = study_of(&d);
    assert_eq!((s.id.as_str(), s.of.as_str(), s.material_id.as_str(), s.lib.as_str()), ("t1", "bar", "m1", "steel-s235"));
    assert_eq!((s.h, s.elements, s.budget, s.quarter), (10.0 / 3.0, None, None, None));
    assert!(s.sweep.is_some(), "the bar is still its one extrude: the swept road");
    assert_eq!(s.supports.len(), 1);
    assert_eq!(s.loads.len(), 1);
    assert_eq!(s.supports[0].0.face.as_deref(), Some("[extrude cap_start 0 0]"));
    assert_eq!(s.loads[0].1, fea_core::Load::Force { face: brep_core::Ref::from_word("[extrude cap_end 0 0]").unwrap(), total: brep_core::Vec3::new(0.0, -100.0, 0.0) });
    // The params drive the study: p 250 scales the load, len 50 the body.
    let r = replay_with(&d, d.tol, &[("p", 250.0), ("len", 50.0)]).unwrap();
    assert_eq!(r.studies[0].loads[0].1, fea_core::Load::Force { face: brep_core::Ref::from_word("[extrude cap_end 0 0]").unwrap(), total: brep_core::Vec3::new(0.0, -250.0, 0.0) });
    let v = brep_core::properties(&r.studies[0].body, d.tol).unwrap().volume;
    assert!((v - 5000.0).abs() <= 1e-9, "the 10 x 10 x 50 bar: {v}");
    // Adding the study leaves every other written line byte-identical.
    let without: Doc = Doc { stmts: d.stmts[..d.stmts.len() - 4].to_vec(), ..d.clone() };
    let a = write(&without);
    let b = write(&d);
    assert!(b.starts_with(&a), "the study lines are appended; every earlier line is unchanged");
    assert_eq!(b[a.len()..].lines().count(), 4);
    // Diff names a changed load value by field.
    let changed = read(&WORKED.replace("force=[0 (-p) 0]", "force=[0 -40 0]")).unwrap();
    let text = diff(&d, &changed).text();
    println!("diff: {text}");
    assert!(text.contains("tip") && text.contains("force"), "{text}");
}

#[test]
fn every_support_and_load_kind_reads_writes_and_replays() {
    let text = format!(
        "{}material m1 of=plate lib=al-6061-t6\nstudy t1 of=plate h=5 elements=200000 budget=67108864 quarter=4\n\
         support a study=t1 kind=fixed face=[operand 0 [swept extrude s1l4]]\n\
         support b study=t1 kind=roller face=[operand 0 [swept extrude s1l1]]\n\
         support c study=t1 kind=cylinder face=[operand 1 [swept extrude s2o]] radial=yes axial=no tangential=no\n\
         support d study=t1 kind=moved face=[operand 0 [swept extrude s1l2]] by=[0.1 0 0]\n\
         support e study=t1 kind=cylinder-moved face=[operand 1 [swept extrude s2o]] radial=yes tangential=no by=[0 0 0.01]\n\
         support f study=t1 kind=point at=[0 0 0] axes=[x z]\n\
         support g study=t1 kind=point-moved at=[100 0 0] axes=[y] by=[0 0.1 0]\n\
         load h study=t1 face=[operand 0 [extrude cap_end 0 0]] force=[0 0 -10]\n\
         load i study=t1 face=[operand 0 [extrude cap_start 0 0]] pressure=0.5\n\
         load j study=t1 face=[operand 1 [swept extrude s2o]] bearing=[100 0 0]\n\
         load k study=t1 face=[operand 0 [swept extrude s1l2]] remote=[0 5 0] at=[120 10 5]\n\
         load l study=t1 face=[operand 0 [swept extrude s1l3]] moment=[0 0 30]\n\
         load m study=t1 gravity=[0 0 -9810]\n",
        holed()
    );
    let d = canonical(&text);
    let s = study_of(&d);
    assert!(s.sweep.is_none(), "a cut plate is no single sweep: the general road");
    assert_eq!((s.elements, s.budget, s.quarter), (Some(200000), Some(67108864), Some(4)));
    let kinds: Vec<&str> = d.stmts.iter().filter_map(|x| match x { doc_core::Stmt::Support { kind, .. } => Some(kind.word()), _ => None }).collect();
    assert_eq!(kinds, ["fixed", "roller", "cylinder", "moved", "cylinder-moved", "point", "point-moved"]);
    let keys: Vec<&str> = d.stmts.iter().filter_map(|x| match x { doc_core::Stmt::Load { kind, .. } => Some(kind.key()), _ => None }).collect();
    assert_eq!(keys, ["force", "pressure", "bearing", "remote", "moment", "gravity"]);
    // Every face resolves on the body, each to its own face (the two cylinder statements share the hole).
    let mut slots = Vec::new();
    for x in s.supports.iter().map(|(_, x)| x.face().cloned()).chain(s.loads.iter().map(|(_, x)| x.face().cloned())).flatten() {
        slots.push(s.body.resolve_face(&x).unwrap_or_else(|e| panic!("{} does not resolve: {e:?}", x.to_word())));
    }
    assert_eq!(slots.len(), 10);
    use fea_core::{Load, Support};
    let v = brep_core::Vec3::new;
    assert!(matches!(s.supports[2].1, Support::Cylinder { radial: true, axial: false, tangential: false, .. }));
    assert!(matches!(s.supports[4].1, Support::CylinderMoved { radial: true, tangential: false, by, .. } if by == v(0.0, 0.0, 0.01)));
    assert_eq!(s.supports[5].1, Support::Point { at: v(0.0, 0.0, 0.0), axes: [true, false, true] });
    assert_eq!(s.supports[6].1, Support::PointMoved { at: v(100.0, 0.0, 0.0), axes: [false, true, false], by: v(0.0, 0.1, 0.0) });
    assert!(matches!(s.loads[1].1, Load::Pressure { p, .. } if p == 0.5));
    assert!(matches!(s.loads[3].1, Load::Remote { force, at, .. } if force == v(0.0, 5.0, 0.0) && at == v(120.0, 10.0, 5.0)));
    assert_eq!(s.loads[5].1, Load::Gravity { g: v(0.0, 0.0, -9810.0) });
    assert_eq!(s.loads[5].0.face, None);
    assert!(matches!(&d.stmts[d.stmts.len() - 1], doc_core::Stmt::Load { kind: LoadKind::Gravity(_), .. }));
    assert!(d.stmts.iter().any(|x| matches!(x, doc_core::Stmt::Support { kind: SupportKind::Point { .. }, face: None, .. })));
}

#[test]
fn read_refusals_name_the_statement() {
    let m = "material m1 of=plate lib=steel-s235\n";
    let st = "study t1 of=plate h=5\n";
    let cases: Vec<(String, What)> = vec![
        (format!("{}{m}material m2 of=plate lib=al-6061-t6\n", plate()), What::SecondMaterial { body: "plate".into(), first: "m1".into() }),
        (format!("{}{m}{st}load l study=t1 face=[extrude cap_end 0 0]\n", plate()), What::LoadKind { load: "l".into(), found: vec![] }),
        (format!("{}{m}{st}load l study=t1 face=[extrude cap_end 0 0] force=[0 0 1] pressure=1\n", plate()), What::LoadKind { load: "l".into(), found: vec!["force".into(), "pressure".into()] }),
        (format!("{}{m}{st}support s study=t1 kind=fixed\n", plate()), What::MissingKey("face")),
        (format!("{}{m}{st}support s study=t1 kind=point at=[0 0 0] axes=[x] face=[extrude cap_end 0 0]\n", plate()), What::UnknownKey("face".into())),
        (format!("{}{m}{st}support s study=t1 kind=glued face=[extrude cap_end 0 0]\n", plate()), What::BadValue { key: "kind".into() }),
        (format!("{}{m}{st}support s study=t1 kind=point at=[0 0 0] axes=[x x]\n", plate()), What::BadValue { key: "axes".into() }),
        (format!("{}{m}{st}support s study=m1 kind=fixed face=[extrude cap_end 0 0]\n", plate()), What::WrongTarget("m1".into())),
        (format!("{}study t1 of=plate h=5\n", plate()), What::NoMaterial { study: "t1".into(), body: "plate".into(), near: vec![] }),
    ];
    let mut shown = String::new();
    for (text, want) in cases {
        let e = read(&text).unwrap_err();
        assert_eq!(e.what, want, "{text}");
        writeln!(shown, "{e}").unwrap();
    }
    // A union of two bodies with materials of their own: the study on the union names them.
    let two = format!(
        "{HEAD}{}extrude a sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n{}extrude b sketch=s2 outer=s2l1 dir=[0 0 1] length=10\n\
         material ma of=a lib=steel-s235\nmaterial mb of=b lib=al-6061-t6\nboolean u op=union a=a b=b\nstudy t1 of=u h=5\n",
        rect("s1", 0.0, 0.0, 0.0, 40.0, 10.0),
        rect("s2", 0.0, 30.0, 0.0, 60.0, 10.0)
    );
    let e = read(&two).unwrap_err();
    assert_eq!(e.what, What::NoMaterial { study: "t1".into(), body: "u".into(), near: vec![("a".into(), "steel-s235".into()), ("b".into(), "al-6061-t6".into())] });
    writeln!(shown, "{e}").unwrap();
    print!("{shown}");
    assert_eq!(shown, PIN_READ);
}

#[test]
fn what_an_edit_does_to_a_study_face_is_a_fix_card() {
    let tail = |face: &str| format!("material m1 of=plate lib=steel-s235\nstudy t1 of=plate h=5\nsupport hold study=t1 kind=fixed face={face}\n");
    let mut shown = String::new();
    // A cut keeps the faces: the operand words resolve; the index word a cutter side shares with a plate side is the
    // plate's side (VUGSTUDYLIFT SR1386, the body's own lineage; SR1370 pinned `AmbiguousFace` 2 here).
    let ok = canonical(&format!("{}{}", holed(), tail("[operand 1 [swept extrude s2o]]")));
    study_of(&ok);
    let side = study_of(&canonical(&format!("{}{}", holed(), tail("[extrude side 0 0]"))));
    assert!(lies(&side, |p| p.y == 0.0), "the plate's y = 0 side (s1l1), never the hole's wall");
    // A word written for the plain plate, after the cut was added: brep_core wraps the kept face's source in its operand,
    // and the resolver peels operand 0 (SR1386; SR1370 pinned `SourceGone` here): the x = 0 end, the word as written.
    let text = format!("{}{}", holed(), tail("[swept extrude s1l4]"));
    let end = study_of(&canonical(&text));
    assert_eq!(write(&canonical(&text)), text);
    assert!(lies(&end, |p| p.x == 0.0), "the plate's x = 0 end (s1l4)");
    // A groove across the top splits the top face: two pieces, one source.
    let groove = format!(
        "{}{}extrude groove sketch=s3 outer=s3l1 dir=[0 0 1] length=6 as=cut into=plate\n",
        plate(),
        rect("s3", 5.0, 40.0, -1.0, 60.0, 21.0)
    );
    let f = the_failure(&canonical(&format!("{groove}{}", tail("[operand 0 [extrude cap_end 0 0]]"))));
    let Fault::AmbiguousFace { count: 2, choices, .. } = &f.fault else { panic!("{f:?}") };
    assert_eq!(choices.len(), 2);
    assert!(choices[0].word.is_some() && choices[0].word != choices[1].word, "two distinct piece words: {choices:?}");
    writeln!(shown, "{f}").unwrap();
    // A cut that removes the x = 100 end.
    let trim = format!(
        "{}{}extrude trim sketch=s3 outer=s3l1 dir=[0 0 1] length=12 as=cut into=plate\n",
        plate(),
        rect("s3", -1.0, 90.0, -1.0, 110.0, 21.0)
    );
    let f = the_failure(&canonical(&format!("{trim}{}", tail("[operand 0 [swept extrude s1l2]]"))));
    assert!(matches!(&f.fault, Fault::SourceGone { entity: Some(e), .. } if e == "s1l2"), "{f:?}");
    writeln!(shown, "{f}").unwrap();
    // The sketch entity a word names is gone (never declared): read as gone, replayed SourceGone naming it as written.
    let f = the_failure(&canonical(&format!("{}{}", plate(), tail("[swept extrude s1l9]"))));
    assert!(matches!(&f.fault, Fault::SourceGone { entity: Some(e), .. } if e == "s1l9"), "{f:?}");
    writeln!(shown, "{f}").unwrap();
    // A pattern: the word of instance 2's bore, minted on the body and spelled by the document, survives n 4 -> 3 and
    // goes at n 2.
    let pat = format!("{}param n value=4\npattern p1 of=hole kind=linear dir=[1 0 0] spacing=20 count=(n)\n", holed());
    let d = canonical(&pat);
    let r = replay(&d, d.tol);
    let body = &r.bodies[0].brep;
    let words: Vec<String> = (0..body.faces.len() as u32).filter_map(|i| body.face_ref(i).ok()).filter_map(|x| face_word(&d, &x)).collect();
    let w = words.iter().find(|w| w.contains("instance 2")).expect("instance 2's bore word").clone();
    println!("instance 2's bore: {w}");
    let d = canonical(&format!("{pat}{}", tail(&w)));
    study_of(&d);
    let three = replay_with(&d, d.tol, &[("n", 3.0)]).unwrap();
    assert!(three.failures.is_empty() && three.studies.len() == 1, "n 3 keeps instance 2");
    let two = replay_with(&d, d.tol, &[("n", 2.0)]).unwrap();
    assert_eq!(two.failures.len(), 1);
    assert!(matches!(&two.failures[0].fault, Fault::SourceGone { .. }), "{:?}", two.failures);
    writeln!(shown, "{}", two.failures[0]).unwrap();
    // A flush join: both boxes' tops merge into one face (and their collinear edges merge): either word is that face.
    let join = format!(
        "{HEAD}{}extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n{}extrude more sketch=s2 outer=s2l1 dir=[0 0 1] length=10 as=join into=plate\n",
        rect("s1", 0.0, 0.0, 0.0, 40.0, 10.0),
        rect("s2", 0.0, 40.0, 0.0, 80.0, 10.0)
    );
    let d = canonical(&format!(
        "{join}material m1 of=plate lib=steel-s235\nstudy t1 of=plate h=5\nsupport hold study=t1 kind=fixed face=[operand 0 [swept extrude s1l4]]\n\
         load l1 study=t1 face=[operand 1 [extrude cap_end 0 0]] pressure=1\n"
    ));
    let s = study_of(&d);
    let a = s.body.resolve_face(&brep_core::Ref::from_word("[operand 0 [extrude cap_end 0 0]]").unwrap()).unwrap();
    let b = s.body.resolve_face(s.loads[0].1.face().unwrap()).unwrap();
    assert_eq!(a, b, "the two tops are one merged face");
    assert!(!s.body.faces[a as usize].also.is_empty(), "the merged face lists the other part");
    print!("{shown}");
    assert_eq!(shown, PIN_FIX);
}

/// VUGSTUDYLIFT (SR1387, seat condition 6a): a mesh refusal that names an entity of the body by its brep Id names it by
/// its durable word, as the document writes it: a triangular prism notched at its right-angle corner (the cut takes it
/// to the general road; its 26.57 degree corners are under the mesher's limit), and a box extruded 25 degrees off
/// the vertical (its 65 degree cap-to-side edges are under the mesher's 90). `UnsupportedSurface` and
/// `UnsupportedCurve` are mapped the same way and no document reaches them: the general road's bodies are booleans,
/// and brep_core refuses a boolean that meets a sphere or torus face, before any mesh (measured: "classification against a
/// cone, sphere or torus face", "section on a cone, sphere or torus face"). Since SR1626 a sloped cut across a cylinder does
/// reach `UnsupportedCurve` by an ellipse edge: tests/slope.rs reads its word.
#[test]
fn a_mesh_refusal_names_the_bodys_entity_by_its_word() {
    let study = "material m1 of=part lib=steel-s235\nstudy t1 of=part h=5\n";
    let notch = |z: f64, x0: f64, y0: f64, x1: f64, y1: f64, len: f64| {
        format!("{}extrude notch sketch=s6 outer=s6l1 dir=[0 0 1] length={len} as=cut into=part\n", rect("s6", z, x0, y0, x1, y1))
    };
    let tri = |sk: &str, a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        format!(
            "sketch {sk} o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x={} y={}\npoint {sk}b sketch={sk} x={} y={}\npoint {sk}c sketch={sk} x={} y={}\n\
             line {sk}l1 sketch={sk} a={sk}a b={sk}b\nline {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}a\n",
            a.0, a.1, b.0, b.1, c.0, c.1
        )
    };
    let prism = format!(
        "{HEAD}{}extrude part sketch=s5 outer=s5l1 dir=[0 0 1] length=10\n{}{study}",
        tri("s5", (0.0, 0.0), (20.0, 0.0), (0.0, 10.0)),
        notch(-1.0, -1.0, -1.0, 3.0, 3.0, 12.0)
    );
    let lim = doc_core::Limits::new(50_000_000, 1 << 34);
    let mut shown = String::new();
    // A 20 x 10 box extruded 35 degrees off the vertical: every face corner 55 degrees or more (over the 36 limit),
    // its cap-to-side edges 55 degrees. SHARP-40 (LEDGER SR1715), old -> new: refused under 60 -> studied (`a_leaning_block_is_studied`), and
    // the block that leans 51 degrees, its edges at 39, is refused under 40. VOLMESH-SHARP-KEYWAY (SR1570): was 25 degrees (65, under 90), which
    // the general road now takes.
    let leaning = format!(
        "{HEAD}{}extrude part sketch=s5 outer=s5l1 dir=[{} 0 1] length=10\n{}{study}",
        rect("s5", 0.0, 0.0, 0.0, 20.0, 10.0),
        (51.0f64).to_radians().tan(),
        notch(5.0, 8.0, -1.0, 12.0, 3.0, 3.0)
    );
    for text in [prism, leaning] {
        let d = canonical(&text);
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{:?}", r.failures);
        let e = doc_core::solve_study(&r.studies[0], lim, d.tol).unwrap_err();
        let doc_core::StudyFault::Mesh { said, .. } = &e else { panic!("{e}") };
        assert!(!said.contains("Id("), "no brep Id in the sentence: {said}");
        writeln!(shown, "{said}").unwrap();
    }
    print!("{shown}");
    assert_eq!(shown, PIN_MESH);
}

/// SHARP-40 (LEDGER SR1715): the notched block that leans 35 degrees, edges of 55 where a cap meets a side, held at its foot and pulled up at its top by 1 kN: the
/// mean of the pull's stress over its volume is F L / V whatever its shape (the work of the pull on a stretch along z).
#[test]
fn a_leaning_block_is_studied() {
    let text = |h: u32| {
        format!(
            "{HEAD}{}extrude part sketch=s5 outer=s5l1 dir=[{} 0 1] length=10\n{}extrude notch sketch=s6 outer=s6l1 dir=[0 0 1] length=3 as=cut into=part\nmaterial m1 of=part lib=steel-s235\nstudy t1 of=part h={h}\n\
             support foot study=t1 kind=fixed face=[operand 0 [extrude cap_start 0 0]]\nload pull study=t1 face=[operand 0 [extrude cap_end 0 0]] force=[0 0 1000]\n",
            rect("s5", 0.0, 0.0, 0.0, 20.0, 10.0),
            (35.0f64).to_radians().tan(),
            rect("s6", 5.0, 8.0, -1.0, 12.0, 3.0)
        )
    };
    for h in [3, 2] {
        let s = thin::studied(&format!("a block leaning 35 degrees, h {h}"), &text(h));
        let m = s.mesh.mesh();
        let size: Vec<f64> = (0..m.tets.len()).map(|e| volmesh_core::t10_volume(&m.element(e))).collect();
        let points = s.result.gauss.len() / m.tets.len();
        let mean = s.result.gauss.iter().map(|(e, g)| g.stress[2] * size[*e as usize]).sum::<f64>() / points as f64 / size.iter().sum::<f64>();
        // Its length is taken along the lean: L = 10 cos 35 up, and V = 200 L less the notch.
        let up = 10.0 * 35f64.to_radians().cos();
        let want = 1000.0 * up / (200.0 * up - 36.0);
        println!("  its mean stress along z {mean:.6} against {want:.6} MPa");
        assert!((mean / want - 1.0).abs() < 1e-6, "{mean} {want}");
    }
}

const PIN_MESH: &str = r#"study t1 (line 21) did not mesh: SharpFaceCorner: the face [operand 0 [extrude cap_start 0 0]] has a 26.57 degree corner at the vertex [vertex [operand 0 [extrude cap_start 0 0]] [operand 0 [swept extrude s5l1]] [operand 0 [swept extrude s5l2]]]; the general mesher takes face corners of at least 36 degrees
study t1 (line 23) did not mesh: SharpEdge: the faces at the edge [edge [operand 0 [extrude cap_start 0 0]] [operand 0 [swept extrude s5l4]]] meet at 39.00 degrees; the general mesher takes edges of at least 40 degrees
"#;

const PIN_READ: &str = r#"line 13, column 16: body plate already has its material from m1; a body has one material (edit m1 instead)
line 14, column 1: load l carries 0 of the load keys; a load carries exactly one of force, pressure, bearing, remote, moment, gravity
line 14, column 1: load l carries 2 of the load keys (force, pressure); a load carries exactly one of force, pressure, bearing, remote, moment, gravity
line 14, column 1: face= is missing; add it
line 14, column 51: this statement takes no face=; check its spelling, or take it away
line 14, column 25: kind= takes one word: a pattern linear or circular; a study modal or buckling; a contact slide; a support fixed, roller, cylinder, moved or point
line 14, column 50: axes= takes one to three of x, y and z in brackets, each once, as [x z]
line 14, column 17: m1 is a material, and a study goes here; name one
line 12, column 13: study t1 is of body plate, which has no material, and no body it was made from has one; write `material <id> of=plate lib=<library id>` before the study
line 25, column 13: study t1 is of body u, which has no material (a has steel-s235, b has al-6061-t6; a joined, cut or mirrored body takes none of theirs); write `material <id> of=u lib=<library id>` before the study
"#;
const PIN_FIX: &str = r#"line 24, hold: the face [operand 0 [extrude cap_end 0 0]] is 2 faces of the body; choose one: [piece [operand 0 [extrude cap_end 0 0]] [touch [operand 0 [swept extrude s1l1]] [operand 0 [swept extrude s1l3]] [operand 0 [swept extrude s1l4]] [operand 1 [swept extrude s3l4]]]] (800.0 mm^2, touches [operand 0 [swept extrude s1l4]], [operand 1 [swept extrude s3l4]]) or [piece [operand 0 [extrude cap_end 0 0]] [touch [operand 0 [swept extrude s1l1]] [operand 0 [swept extrude s1l2]] [operand 0 [swept extrude s1l3]] [operand 1 [swept extrude s3l2]]]] (800.0 mm^2, touches [operand 0 [swept extrude s1l2]], [operand 1 [swept extrude s3l2]]); the body's other faces are [operand 0 [extrude cap_start 0 0]], [operand 0 [swept extrude s1l1]], [operand 0 [swept extrude s1l2]], [operand 0 [swept extrude s1l3]], [operand 0 [swept extrude s1l4]], [operand 1 [extrude cap_start 0 0]], [operand 1 [swept extrude s3l2]], [operand 1 [swept extrude s3l4]]
line 24, hold: the word [operand 0 [swept extrude s1l2]] (entity s1l2) is on no face of the body (a later edit removed it, or its entity is gone); pick it again
line 14, hold: the word [swept extrude s1l9] (entity s1l9) is on no face of the body (a later edit removed it, or its entity is gone); pick it again
line 20, hold: the word [operand 1 [instance 2 [swept extrude s2o]]] (entity s2o) is on no face of the body (a later edit removed it, or its entity is gone); pick it again
"#;
