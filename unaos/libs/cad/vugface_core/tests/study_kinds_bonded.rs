// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-BONDED-KINDS (SR1706): the study screen on a frequency of bodies glued together: a person glues the second body into a frequency
//! study with `g`, runs it and reads the bodies by name; the shape is drawn over both; `j` cannot part them there, and says why.

mod study_common;
use study_common::*;
use vugface_core::study;

/// 24 x 6, 3 mm of steel under 3 mm of 6061; `rest` its study.
fn strip(rest: &str) -> String {
    let sq = |s: &str, z: f64| rect(s, 24.0, 6.0).replace("o=[0 0 0]", &format!("o=[0 0 {z}]"));
    format!(
        "{HEAD}{}{}extrude steel sketch=s1 outer=s1l1 dir=[0 0 1] length=3\nextrude alu sketch=s2 outer=s2l1 dir=[0 0 1] length=3\n\
         material m1 of=steel lib=steel-s235\nmaterial m2 of=alu lib=al-6061-t6\n{rest}",
        sq("s1", 0.0),
        sq("s2", 3.0)
    )
}

#[test]
fn a_person_reads_a_frequency_of_two_glued_bodies() {
    let mut f = open_at(&strip("study t1 of=steel h=3 kind=modal modes=2\nsupport root study=t1 kind=fixed face=[swept extrude s1l4]\n"), (960, 600));
    f.keys(&["x", "g"]);
    assert!(f.text().contains("study t1 of=[steel alu] h=3 kind=modal modes=2\n"), "{}", f.text());
    assert!(f.rows()[0].contains("study t1 of steel, alu glued together: natural frequencies, 2 modes;"), "{}", f.rows()[0]);
    f.key("r");
    f.run_here();
    let k = f.v.study.kind.as_ref().unwrap_or_else(|| panic!("{:?}", f.status()));
    assert_eq!(k.solved.bodies.iter().map(|b| b[0].as_str()).collect::<Vec<_>>(), ["steel", "alu"]);
    let lines = study::kind_lines(&f.v, k);
    lines.iter().for_each(|l| println!("{l}"));
    assert!(lines[0].starts_with("mode 1: ") && lines.iter().any(|l| l.starts_with("the masses: steel 3.391 g (steel-s235, density recalled), alu 1.166 g (al-6061-t6")), "{lines:?}");
    assert!(lines.iter().any(|l| l == fea_core::bonded::GLUED));
    // The shape is drawn on both bodies: the free end of each moves most.
    let (m, c) = (k.solved.mesh.mesh(), &k.colours);
    let end = |z: fn(f64) -> bool| (0..m.nodes.len()).find(|&i| m.nodes[i].x > 23.9 && z(m.nodes[i].z)).unwrap();
    let root = (0..m.nodes.len()).find(|&i| m.nodes[i].x < 0.1).unwrap();
    assert!(c[end(|z| z < 0.1)] != c[root] && c[end(|z| z > 5.9)] != c[root]);
    let one = k.at;
    f.key("]");
    assert_ne!(f.v.study.kind.as_ref().unwrap().at, one);
    // Two bodies that only touch have no one stiffness: the reader's words, and the document as it was.
    let was = f.text();
    f.keys(&["j", "Return"]);
    let said = format!("{:?}", f.v.study.status);
    println!("{said}");
    assert_eq!(f.text(), was);
    assert!(said.contains("so there is no one stiffness for a frequency or a buckling"), "{said}");
}
