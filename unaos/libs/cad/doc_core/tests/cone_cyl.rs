// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CONE-CYL (LEDGER SR1665) in the document: the round tapered handle with its lanyard hole, as a person types it
//! (docs/dev/evidence/wave36-seat/vugmodel/tried/09-round-lanyard-round.vug.txt, refused until then), its two mouths' words, a row of
//! countersinks that run into each other, and the study's sentence.

use brep_core::{Curve, validate, volume};
use doc_core::{Replay, read, replay};

const HANDLE: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 -1.0 0] x=[1.0 0 0]
point s1p1 sketch=s1 x=0 y=0
point s1p2 sketch=s1 x=12.0 y=0
line a0 sketch=s1 a=s1p1 b=s1p2
point s1p4 sketch=s1 x=9.0 y=100.0
line a1 sketch=s1 a=s1p2 b=s1p4
point s1p6 sketch=s1 x=0 y=100.0
arc a2 sketch=s1 centre=s1p6 r=9.0 start=0 end=1.570796326795
point s1p7 sketch=s1 x=0 y=109.0
line a3 sketch=s1 a=s1p7 b=s1p1
revolve hd sketch=s1 outer=a0 axis_o=[0 0] axis_d=[0 1.0] angle=6.283185307179586
sketch s2 o=[0 -20.0 90.0] z=[0 1.0 0] x=[1.0 0 0]
point s2p1 sketch=s2 x=0 y=0
circle lc sketch=s2 centre=s2p1 r=2.5
extrude ly sketch=s2 outer=lc dir=[0 1.0 0] length=40.0 as=cut into=hd
"#;

const PLATE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=s x=0 y=0\npoint b sketch=s x=60 y=0\n\
     point c sketch=s x=60 y=30\npoint d sketch=s x=0 y=30\nline l1 sketch=s a=a b=b\nline l2 sketch=s a=b b=c\nline l3 sketch=s a=c b=d\n\
     line l4 sketch=s a=d b=a\nextrude p sketch=s outer=l1 dir=[0 0 1] length=10\n";

fn run(t: &str) -> (doc_core::Doc, Replay) {
    let d = read(t).unwrap_or_else(|e| panic!("{e}\n{t}"));
    let r = replay(&d, d.tol);
    (d, r)
}

#[test]
fn a_handle_with_a_lanyard_hole() {
    let (d, r) = run(HANDLE);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let b = &r.bodies[0].brep;
    validate(b, d.tol).unwrap();
    // Each mouth has a word of its own (MOUTH, SR1633), and each word names its own edge.
    let mouths: Vec<u32> = (0..b.edges.len() as u32).filter(|&e| matches!(b.edges[e as usize].curve, Curve::ConeCyl(_))).collect();
    assert_eq!(mouths.len(), 2);
    for &e in &mouths {
        let rf = b.edge_ref(e).unwrap();
        assert!(doc_core::edge_word(&d, &rf).unwrap().starts_with("[mouth "), "{rf:?}");
        assert_eq!(b.resolve_edge(&rf), Ok(e));
    }
    // The hole moved along the taper keeps its words and builds again.
    assert!(volume(b).unwrap() > 0.0);
}

/// Four countersunk holes 9 mm apart, 12 mm wide each: every one runs into the next.
#[test]
fn a_row_of_countersinks_into_each_other() {
    let hole = |x: f64, id: &str| format!("hole {id} on=p face=[extrude cap_end 0 0] at=[{x} 15] d=5 depth=thru csink=[12 90]\n");
    let took = |t: String| {
        let (d, r) = run(&(PLATE.to_string() + &t));
        assert!(r.failures.is_empty(), "{:?}", r.failures);
        validate(&r.bodies[0].brep, d.tol).unwrap();
        (18000.0 - volume(&r.bodies[0].brep).unwrap(), r.studies.len())
    };
    let one = took(hole(15.0, "h")).0;
    let two = took(hole(15.0, "h") + &hole(24.0, "k")).0;
    let four = took(hole(15.0, "h") + "pattern n of=h kind=linear dir=[1 0 0] spacing=9 count=4\n").0;
    // Only neighbours overlap (18 > 12): four holes less three overlaps.
    assert!((four - (4.0 * one - 3.0 * (2.0 * one - two))).abs() <= 1e-9, "{four}");
}

/// What such a part cannot do yet: a strength study, said in words (owed with CONIC-MESH, SR1653).
#[test]
fn a_study_of_it_says_it_cannot_be_studied_yet() {
    let t = format!("{PLATE}hole k on=p face=[extrude cap_end 0 0] at=[23 15] d=6 depth=thru\nhole h on=p face=[extrude cap_end 0 0] at=[30 15] d=6 depth=thru csink=[10 90]\n\
                     material m of=p lib=steel-s235\nstudy st of=p h=6\nsupport f study=st kind=fixed face=[swept extrude l4]\nload w study=st face=[swept extrude l2] force=[0 0 -10]\n");
    let (d, r) = run(&t);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let said = match doc_core::solve_study(&r.studies[0], doc_core::Limits::new(100_000, 1 << 30), d.tol) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("solved"),
    };
    // The mesher's words, then the modeller's (the join of the two lines).
    let words = "where a round hole and a cone cross; the mesher takes lines, circles and the edge a cut leaves on a cylinder or a cone; a round hole meets a cone there \
                 (a countersink into another hole, a hole across a taper): this part can be modelled and exported but not yet studied";
    assert!(said.contains("UnsupportedCurve: ") && said.ends_with(words), "{said}");
}
