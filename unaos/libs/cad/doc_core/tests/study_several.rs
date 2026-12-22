// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-MULTIMATERIAL (SR1587): the document's words for a study over several bodies, each of its own material: what reads,
//! what it replays to, what is refused and in what words; and every .vug kept as evidence reads and writes as it did.

use doc_core::{Doc, Fault, Limits, Refusal, StudyFault, StudyOut, Tol, What, read, replay, solve_study, write};

/// Two square bars end to end from two sketches: the lower steel, the upper aluminium.
fn doc(rest: &str) -> String {
    let sq = |s: &str, z: f64| {
        format!(
            "sketch {s} o=[0 0 {z:?}] z=[0 0 1] x=[1 0 0]\npoint {s}a sketch={s} x=0.0 y=0.0\npoint {s}b sketch={s} x=10.0 y=0.0\npoint {s}c sketch={s} x=10.0 y=10.0\npoint {s}d sketch={s} x=0.0 y=10.0\nline {s}1 sketch={s} a={s}a b={s}b\nline {s}2 sketch={s} a={s}b b={s}c\nline {s}3 sketch={s} a={s}c b={s}d\nline {s}4 sketch={s} a={s}d b={s}a\n"
        )
    };
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}extrude low sketch=p outer=p1 dir=[0.0 0.0 1.0] length=20.0\nextrude high sketch=q outer=q1 dir=[0.0 0.0 1.0] length=20.0\nmaterial m1 of=low lib=steel-s235\n{rest}",
        sq("p", 0.0),
        sq("q", 20.0)
    )
}

const TWO: &str = "material m2 of=high lib=al-6061-t6\nstudy t1 of=[low high] h=5.0\nsupport s1 study=t1 kind=fixed face=[extrude cap_start 0 0] body=low\nload f1 study=t1 face=[swept extrude q2] pressure=1.0\nload f2 study=t1 temperature=40.0\n";

fn refused(rest: &str) -> Refusal {
    let e = read(&doc(rest)).unwrap_err();
    println!("{e}");
    e
}

fn study(d: &Doc) -> StudyOut {
    let r = replay(d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

#[test]
fn a_study_of_two_bodies_reads_writes_and_replays_with_each_material() {
    let d = read(&doc(TWO)).unwrap();
    let text = write(&d);
    assert!(text.contains("\nstudy t1 of=[low high] h=5\n"), "{text}");
    assert!(text.contains("face=[extrude cap_start 0 0] body=low\n"), "{text}");
    assert_eq!(read(&text).unwrap(), d);
    assert_eq!(write(&read(&text).unwrap()), text);
    let s = study(&d);
    assert_eq!(s.bodies(), ["low", "high"]);
    assert_eq!((s.lib.as_str(), s.others[0].lib.as_str()), ("steel-s235", "al-6061-t6"));
    // The side face of q is on the upper bar alone: found without body=.
    assert_eq!((s.support_on.as_slice(), &s.load_on[..1]), (&[0][..], &[1][..]));
    // An `of=` driven by nothing and a value driven by a param keep both wrappers.
    let driven = doc(&format!("param n value=5.0\n{}", TWO.replace("h=5.0", "h=(n)")));
    let d = read(&driven).unwrap();
    assert!(write(&d).contains("study t1 of=[low high] h=(n)"), "{}", write(&d));
    assert_eq!(study(&d).others.len(), 1);
    // One body in a list is one body.
    let one = read(&doc("study t1 of=[low] h=5.0\n")).unwrap();
    assert!(write(&one).contains("study t1 of=low h=5\n"));
    // What changed, said by field.
    let was = read(&doc(&TWO.replace("[low high]", "low").replace("load f1 study=t1 face=[swept extrude q2] pressure=1.0\n", ""))).unwrap();
    let said = doc_core::diff(&was, &read(&doc(TWO)).unwrap()).text();
    println!("{said}");
    assert!(said.contains("[low high]"));
}

#[test]
fn the_words_refuse_by_name() {
    assert!(matches!(refused("study t1 of=[low high] h=5.0\n").what, What::NoMaterial { ref body, .. } if body == "high"));
    assert!(matches!(refused("material m2 of=high lib=al-6061-t6\nstudy t1 of=[low low] h=5.0\n").what, What::SameBody(ref b) if b == "low"));
    // FEA-BONDED-KINDS (SR1706), old -> new: `kind=` over several bodies was refused KindOfSeveral -> read; the word is now a contact's
    // in such a study (tests/study_kinds_bonded.rs).
    for kind in ["modal", "buckling"] {
        let t = format!("material m2 of=high lib=al-6061-t6\nstudy t1 of=[low high] h=5.0 kind={kind}\n");
        read(&doc(&t)).unwrap();
        assert!(matches!(refused(&format!("{t}contact c1 study=t1 of=[low high]\n")).what, What::KindOfSeveral { .. }));
    }
    assert!(matches!(refused("study t1 of=[] h=5.0\n").what, What::BadValue { .. }));
    assert!(matches!(refused("study t1 of=[low nobody] h=5.0\n").what, What::UnknownRef(_)));
    // body= says nothing about a load with no face.
    assert!(matches!(refused("study t1 of=low h=5.0\nload f study=t1 temperature=4.0 body=low\n").what, What::UnknownKey(_)));
}

#[test]
fn a_face_word_on_several_bodies_asks_which() {
    let fault = |rest: &str| {
        let d = read(&doc(rest)).unwrap();
        let r = replay(&d, d.tol);
        println!("{}", r.failures[0]);
        assert!(r.studies.is_empty(), "a study missing a support is not the design's test");
        r.failures[0].clone()
    };
    let f = fault(&TWO.replace(" body=low", ""));
    assert!(matches!(&f.fault, Fault::FaceOnSeveral { bodies, .. } if *bodies == ["low", "high"]));
    assert!(format!("{f}").contains("add body=<id> to say which"));
    let gone = TWO.replace("[swept extrude q2]", "[swept extrude nosuch]");
    assert!(matches!(fault(&gone).fault, Fault::FaceOnNone { .. }));
    let other = TWO.replace("study t1 of=[low high]", "study t1 of=low").replace("load f1 study=t1 face=[swept extrude q2]", "load f1 study=t1 face=[extrude cap_end 0 0] body=high");
    assert!(matches!(fault(&other).fault, Fault::NotInStudy { ref body, .. } if body == "high"));
}

#[test]
fn the_one_body_road_never_answers_an_assembly() {
    // The stress road refuses a frequency of several bodies, never answering its first; the kinds' own road takes it (SR1706).
    let mut s = study(&read(&doc(TWO)).unwrap());
    s.kind = fea_core::Kind::Modal { modes: 2 };
    let e = solve_study(&s, Limits::new(100_000, 1 << 30), Tol::DEFAULT).unwrap_err();
    println!("{e}");
    assert!(matches!(e, StudyFault::Several { ref bodies, .. } if bodies.len() == 2));
    // Its temperature is said as what stands in the way.
    let e = doc_core::solve_kind_watched(&s, Limits::new(100_000, 1 << 30), Tol::DEFAULT, &mut |_| true).unwrap_err();
    assert!(e.to_string().contains("TemperatureInKind"), "{e}");
}

const LIMITS: Limits = Limits::new(60_000, 1 << 30);

#[test]
fn the_document_solves_and_answers_each_body_by_its_own_yield() {
    // Steel under aluminium, pushed down on the top: the same force through both.
    let d = read(&doc("material m2 of=high lib=al-6061-t6\nstudy t1 of=[low high] h=5\nsupport s1 study=t1 kind=fixed face=[extrude cap_start 0 0] body=low\nload f1 study=t1 face=[extrude cap_end 0 0] body=high pressure=50\n")).unwrap();
    let s = study(&d);
    let mut words = Vec::new();
    let r = doc_core::solve_study_watched(&s, LIMITS, Tol::DEFAULT, &mut |p| {
        words.push(p.words.clone());
        true
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let say = |w: &str| words.iter().find(|x| x.contains(w)).unwrap_or_else(|| panic!("no {w:?} in {words:?}")).clone();
    println!("{}\n{}", say(" elements, about "), say("bodies glued"));
    println!("{}", say("checking the peak on a coarser mesh"));
    assert_eq!(r.bodies.len(), 2);
    for (b, y) in r.bodies.iter().zip([235.0, 276.0]) {
        let sf = b.answer.result.safety.as_ref().unwrap();
        let f = b.answer.factor().unwrap();
        println!("{} ({}): peak {:.2} MPa, safety {f:.3} against {}; {:?}", b.of, b.lib, b.answer.result.worst.von_mises, sf.strength.value, b.peak.sentences());
        assert_eq!(sf.strength.value, y);
        assert!((f - y / b.answer.result.worst.von_mises).abs() < 1e-12);
    }
    // The whole carries the body nearest its own yield, on the drawn numbering.
    let low = r.bodies.iter().map(|b| b.answer.factor().unwrap()).fold(f64::INFINITY, f64::min);
    let sf = r.result.safety.as_ref().unwrap();
    assert_eq!(sf.factor, Some(low));
    assert_eq!(r.mesh.mesh().nodes[r.result.worst.node], r.result.worst.point);
    assert_eq!(r.result.nodal_von_mises[r.result.worst.node], r.result.worst.von_mises);
    assert_eq!(r.mesh.mesh().nodes.len(), r.bodies.iter().map(|b| b.mesh.nodes.len()).sum::<usize>());
    // The base carries the push: 5,000 N.
    let x = r.reactions.as_ref().unwrap();
    assert!((x.supports[0].force.z - 5000.0).abs() < 1e-4, "{:?}", x.supports[0]);
    // The check on request, with a third level, says one trust per body.
    let t = doc_core::check_bodies(&s, &r, LIMITS, Tol::DEFAULT, false, &mut |_| true).peaks;
    assert_eq!(t.len(), 2);
    assert_eq!(t[0], r.bodies[0].peak);
    // Stopped, nothing is held.
    assert!(matches!(doc_core::solve_study_watched(&s, LIMITS, Tol::DEFAULT, &mut |p| p.fraction < 0.15), Err(StudyFault::Stopped { .. })));
}

#[test]
fn bodies_that_are_not_glued_are_refused_in_the_documents_words() {
    let base = "material m2 of=high lib=al-6061-t6\nstudy t1 of=[low high] h=5\nsupport s1 study=t1 kind=fixed face=[extrude cap_start 0 0] body=low\nload f1 study=t1 face=[extrude cap_end 0 0] body=high pressure=50\n";
    let said = |text: String| {
        let s = study(&read(&text).unwrap());
        let e = solve_study(&s, LIMITS, Tol::DEFAULT).unwrap_err();
        println!("{e}");
        e
    };
    let at = |z: &str| doc(base).replace("o=[0 0 20.0]", &format!("o=[0 0 {z}]"));
    let e = said(at("15"));
    assert!(matches!(e, StudyFault::Glue { ref refusal, .. } if matches!(refusal, volmesh_core::BondRefusal::Overlap { .. })));
    assert!(e.to_string().contains("low and high take the same space over 500.0000 mm3"));
    assert!(said(at("25")).to_string().contains("high touches none of the other bodies"));
    let small = doc(base).replace("point qb sketch=q x=10.0", "point qb sketch=q x=8.0").replace("point qc sketch=q x=10.0", "point qc sketch=q x=8.0");
    let e = said(small).to_string();
    assert!(e.contains("low and high touch on only part of a face ([extrude cap_end 0 0] of low and [extrude cap_start 0 0] of high)"));
    // A load on the glued face names the body it is glued to.
    let e = said(doc(base).replace("face=[extrude cap_end 0 0] body=high", "face=[extrude cap_start 0 0] body=high"));
    assert!(matches!(e, StudyFault::Fea { error: fea_core::FeaError::GluedFace { .. }, .. }));
    assert!(e.to_string().contains("load f1 (line 26) is on the face [extrude cap_start 0 0], which is glued to low"), "{e}");
}

/// Condition 7: every .vug kept under docs/dev/evidence reads as it did and writes the same bytes twice, none of them
/// touched by the new words; the lines a study had are written as they stood.
#[test]
fn every_evidence_document_writes_as_before() {
    fn walk(p: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(p).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "vug") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence"), &mut files);
    files.sort();
    let (mut same, mut n) = (0, 0);
    // FNV-1a 64 over every written document, in path order.
    let mut digest = 0xcbf29ce484222325u64;
    for p in &files {
        let text = std::fs::read_to_string(p).unwrap();
        // A part drawn in the new words themselves (this arc's own) is not the corpus.
        if text.contains(" of=[") {
            continue;
        }
        let d = match read(&text) {
            Ok(d) => d,
            Err(e) => {
                println!("{}: {e}", p.display());
                continue;
            }
        };
        n += 1;
        let w = write(&d);
        w.bytes().for_each(|b| digest = (digest ^ b as u64).wrapping_mul(0x100000001b3));
        assert_eq!(write(&read(&w).unwrap()), w, "{}", p.display());
        assert!(!w.contains("of=[") && !w.contains(" body="), "{}", p.display());
        same += (w == text) as usize;
        for l in w.lines().filter(|l| ["study ", "support ", "load "].iter().any(|v| l.starts_with(v))) {
            println!("{}: {l}", p.file_name().unwrap().to_string_lossy());
        }
    }
    println!("{} documents, {n} read, {same} already in the writer's own bytes, digest {digest:016x}", files.len());
    assert!(n >= 15, "the corpus is there");
}
