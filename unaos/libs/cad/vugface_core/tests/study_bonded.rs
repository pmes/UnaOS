// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-MULTIMATERIAL (SR1588): the study screen over bodies glued where they touch: a person's keys glue a body in and
//! take it out; a picked face carries its body; the result says one body at a time, each against its own strength, the
//! lowest named with its body and never one figure for the assembly; what is left out near a bond's edge is said.

mod study_common;
use study_common::*;
use vugface_core::study;

/// The bimetal strip: 24 x 2, 1 mm of steel under 1 mm of 6061; `rest` its study.
pub fn strip(rest: &str) -> String {
    let sq = |s: &str, z: f64| rect(s, 24.0, 2.0).replace("o=[0 0 0]", &format!("o=[0 0 {z}]"));
    format!(
        "{HEAD}{}{}extrude steel sketch=s1 outer=s1l1 dir=[0 0 1] length=1\nextrude alu sketch=s2 outer=s2l1 dir=[0 0 1] length=1\n\
         material m1 of=steel lib=steel-s235\nmaterial m2 of=alu lib=al-6061-t6\n{rest}",
        sq("s1", 0.0),
        sq("s2", 1.0)
    )
}

const HEATED: &str = "study t1 of=[steel alu] h=1\nsupport root study=t1 kind=fixed face=[swept extrude s1l4]\nload hot study=t1 temperature=60\n";

#[test]
fn a_person_glues_a_body_in_and_out() {
    let mut v = open_at(&strip("study t1 of=steel h=1 quarter=4\nsupport root study=t1 kind=fixed face=[swept extrude s1l4]\n"), (900, 600));
    v.key("x");
    v.key("g");
    assert!(v.text().contains("study t1 of=[steel alu] h=1 quarter=4\n"), "{}", v.text());
    let rows: Vec<String> = v.rows();
    println!("{}\n{}", rows[0], rows[1]);
    assert!(rows[0].contains("study t1 of steel, alu glued together:"));
    assert!(rows[1].contains("steel-s235") && rows[1].contains("; alu has m2: al-6061-t6"));
    // The study's own numbers edited: its bodies stay.
    v.row_to("study t1");
    for k in ["Return", "Return", "Return", "Return", "Return"] {
        v.key(k);
    }
    assert!(v.text().contains("of=[steel alu]"), "{}", v.text());
    // A face picked on the other body carries it: its word alone is on both.
    v.row_to("+ load");
    v.key("Return");
    v.key("Down");
    v.key("Return");
    v.click_face("[extrude cap_end 0 0]");
    v.typed("2");
    v.key("Return");
    println!("{}", v.text().lines().last().unwrap());
    assert!(v.text().contains("face=[extrude cap_end 0 0] body=alu pressure=2") || v.text().contains("face=[extrude cap_end 0 0] pressure=2 body=alu"), "{} {:?}", v.text(), v.status());
    assert!(v.rows().iter().any(|r| r.starts_with("load ") && r.contains("48.00 mm²") && r.contains(" of alu ") && !r.contains('!')), "{:?}", v.rows());
    v.key("u");
    // Nothing further to glue: back to the first body alone.
    v.key("g");
    assert!(v.text().contains("study t1 of=steel h=1"), "{}", v.text());
}

#[test]
fn the_result_says_each_body_by_its_own_strength_and_names_the_lowest() {
    let mut v = open_at(&strip(HEATED), (900, 700));
    v.key("x");
    v.key("r");
    let seen = v.run_here();
    println!("{:?}", seen.iter().map(|p| p.words.clone()).filter(|w| w.contains("about") && w.contains("elements") || w.contains("glued")).collect::<Vec<_>>());
    let s = v.v.study.shown.as_ref().expect("a shown result");
    let lines = study::result_lines(&v.v, s);
    lines.iter().for_each(|l| println!("{l}"));
    // One figure is said as the lowest, with its body; none for the assembly.
    let low = s.solved.bodies.iter().filter(|b| b.peak.singular.is_none()).filter_map(|b| b.answer.factor().map(|f| (b.of.clone(), f))).min_by(|a, b| a.1.total_cmp(&b.1));
    match &low {
        Some((of, _)) => assert!(lines[0].starts_with("the lowest factor of safety is ") && lines[0].contains(&format!(" in {of}"))),
        None => assert_eq!(lines[0], "no body has a factor of safety that can be given (below)"),
    }
    assert_eq!(lines[1], fea_core::bonded::GLUED);
    for l in lines.iter().filter(|l| l.contains("factor of safety") && !l.contains("lowest") && !l.contains("no body")) {
        assert!(l.starts_with("steel: ") || l.starts_with("alu: ") || l.starts_with("a uniform temperature"), "{l}");
    }
    assert!(lines.iter().any(|l| l.starts_with("steel: left out: ")));
    assert!(lines.iter().any(|l| l.contains("against yield 235 MPa (steel-s235")) || lines.iter().any(|l| l.starts_with("steel: factor of safety: not given")));
    // SR1589: a verdict or none, every line of either names every place; here the bond's edge, and the clamp of the steel.
    for (of, places) in [("steel", &["the edge of the bond on [extrude cap_end 0 0]", "the held face [swept extrude s1l4]"][..]), ("alu", &["the edge of the bond on [extrude cap_start 0 0]"][..])] {
        let l = lines.iter().find(|l| l.starts_with(&format!("{of}: factor of safety"))).unwrap();
        assert!(places.iter().all(|p| l.contains(p)), "{l}");
    }
    assert!(!lines.iter().any(|l| l.contains("the part")), "a body is said by its name");
    assert!(lines.iter().any(|l| l.contains("steel expanding 0.000012 per K") && l.contains("alu expanding 0.0000236 per K")), "each body's own expansion");
    // The drawn field is the bodies side by side: a glued face is not drawn.
    let m = s.solved.mesh.mesh();
    assert_eq!(m.nodes.len(), s.zone.len());
    assert!(m.boundary.iter().all(|t| !t.nodes.iter().all(|&n| (m.nodes[n as usize].z - 1.0).abs() < 1e-9)));
    // The forces: the root holds what the heat makes, in balance.
    v.key("n");
    let s = v.v.study.shown.as_ref().unwrap();
    assert!(study::result_lines(&v.v, s).iter().any(|l| l.contains("reaction at root")));
}
