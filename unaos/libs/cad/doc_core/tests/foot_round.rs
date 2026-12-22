// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FOOT-ALL-ROUND (LEDGER SR1667) in the document: the snap clip on its lid, all four sides of its foot rounded in one statement
//! (docs/dev/evidence/wave36-seat/vugmodel/tried/10-clip-root-all.vug.txt, refused until then).

use brep_core::{validate, volume};
use doc_core::{read, replay};
use std::f64::consts::PI;

const DOC: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1.0] x=[1.0 0 0]
point s1p1 sketch=s1 x=0 y=0
point s1p2 sketch=s1 x=40.0 y=0
point s1p3 sketch=s1 x=40.0 y=30.0
point s1p4 sketch=s1 x=0 y=30.0
line x0 sketch=s1 a=s1p1 b=s1p2
line x1 sketch=s1 a=s1p2 b=s1p3
line x2 sketch=s1 a=s1p3 b=s1p4
line x3 sketch=s1 a=s1p4 b=s1p1
extrude lid sketch=s1 outer=x0 dir=[0 0 1.0] length=3.0
sketch s2 o=[0 10.0 0] z=[0 -1.0 0] x=[1.0 0 0]
point s2p1 sketch=s2 x=5.0 y=3.0
point s2p2 sketch=s2 x=8.0 y=3.0
point s2p3 sketch=s2 x=8.0 y=24.0
point s2p4 sketch=s2 x=10.0 y=26.0
point s2p5 sketch=s2 x=6.0 y=34.0
point s2p6 sketch=s2 x=5.0 y=34.0
line n0 sketch=s2 a=s2p1 b=s2p2
line n1 sketch=s2 a=s2p2 b=s2p3
line n2 sketch=s2 a=s2p3 b=s2p4
line n3 sketch=s2 a=s2p4 b=s2p5
line n4 sketch=s2 a=s2p5 b=s2p6
line n5 sketch=s2 a=s2p6 b=s2p1
extrude clip sketch=s2 outer=n0 dir=[0 1.0 0] length=10.0 as=join into=lid
fillet rt on=clip edges=[[edge [operand 0 [extrude cap_end 0 0]] [operand 1 [swept extrude n5]]] [edge [operand 0 [extrude cap_end 0 0]] [operand 1 [swept extrude n1]]] [edge [operand 0 [extrude cap_end 0 0]] [operand 1 [extrude cap_start 0 0]]] [edge [operand 0 [extrude cap_end 0 0]] [operand 1 [extrude cap_end 0 0]]]] r=1
"#;

#[test]
fn a_clip_rounded_on_all_four_sides() {
    let d = read(DOC).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let b = &r.bodies[0].brep;
    validate(b, d.tol).unwrap();
    let before = volume(&r.solids.iter().find(|s| s.id == "clip").unwrap().brep).unwrap();
    let foot: f64 = {
        // The clip's foot: its thickness in the sketch by its 10 mm width.
        let x = |id: &str| d.stmts.iter().find_map(|s| if let doc_core::Stmt::Point { id: p, at, .. } = s.plain() { (p == id).then_some(at[0]) } else { None }).unwrap();
        2.0 * ((x("s2p2") - x("s2p1")).abs() + 10.0)
    };
    let c = (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI));
    let want = before + (1.0 - PI / 4.0) * (foot + 2.0 * PI * c);
    let got = volume(b).unwrap();
    assert!(((got - want) / want).abs() <= 1e-12, "{got} against {want}");
    // A hole drilled after it, and a face of the corner named by the document's word.
    let words: Vec<String> = (0..b.faces.len() as u32).filter_map(|f| doc_core::face_word(&d, &b.face_ref(f).ok()?)).collect();
    assert_eq!(words.len(), b.faces.len(), "every face has a word: {words:?}");
    assert_eq!(words.iter().filter(|w| w.contains("corner")).count(), 4, "{words:?}");
}
