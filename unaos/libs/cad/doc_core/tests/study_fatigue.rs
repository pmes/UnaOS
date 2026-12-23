// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-FATIGUE (SR1732): the document's word for loads that swing, `cycle=reversed` and `cycle=zero-to-max` on a stress study: read,
//! written only when set, replayed, and refused in words with a frequency, a buckling or a contact.

use doc_core::{Doc, What, read, replay, write};
use fea_core::Cycle;

fn two(study: &str, rest: &str) -> String {
    let sq = |s: &str, z: f64| {
        format!(
            "sketch {s} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {s}a sketch={s} x=0 y=0\npoint {s}b sketch={s} x=10 y=0\npoint {s}c sketch={s} x=10 y=10\n\
             point {s}d sketch={s} x=0 y=10\nline {s}1 sketch={s} a={s}a b={s}b\nline {s}2 sketch={s} a={s}b b={s}c\nline {s}3 sketch={s} a={s}c b={s}d\n\
             line {s}4 sketch={s} a={s}d b={s}a\n"
        )
    };
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}extrude low sketch=p outer=p1 dir=[0 0 1] length=10\nextrude high sketch=q outer=q1 dir=[0 0 1] length=10\n\
         material m1 of=low lib=steel-s235\nmaterial m2 of=high lib=al-6061-t6\nstudy t1 {study}\n{rest}",
        sq("p", 0.0),
        sq("q", 10.0)
    )
}

fn swing(d: &Doc) -> Option<Cycle> {
    let r = replay(d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].cycle
}

#[test]
fn a_swing_reads_writes_and_replays() {
    for (keys, want) in [("", None), (" cycle=reversed", Some(Cycle::Reversed)), (" cycle=zero-to-max", Some(Cycle::ZeroToMax))] {
        for of in ["of=low", "of=[low high]"] {
            let text = two(&format!("{of} h=5{keys}"), "");
            let d = read(&text).unwrap();
            assert_eq!(write(&d), text);
            assert_eq!(swing(&d), want);
        }
    }
    // Beside an expression it stays.
    let d = read(&two("of=low h=(s) cycle=reversed", "").replace("material m1", "param s value=5\nmaterial m1")).unwrap();
    assert!(write(&d).contains("study t1 of=low h=(s) cycle=reversed\n"), "{}", write(&d));
    assert_eq!(swing(&d), Some(Cycle::Reversed));
}

#[test]
fn what_a_swing_does_not_go_with_is_said() {
    let refused = |study: &str, rest: &str| {
        let e = read(&two(study, rest)).unwrap_err();
        println!("{e}");
        (e.what.clone(), e.to_string())
    };
    assert_eq!(refused("of=low h=5 cycle=often", "").0, What::BadValue { key: "cycle".into() });
    for kind in ["modal", "buckling"] {
        let (what, said) = refused(&format!("of=low h=5 kind={kind} cycle=reversed"), "");
        assert_eq!(what, What::CycleOnKind { study: "t1".into(), kind: kind.into() });
        assert!(said.contains("how long a part lasts is read from a stress study"), "{said}");
    }
    let (what, said) = refused("of=[low high] h=5 cycle=zero-to-max", "contact c1 study=t1 of=[low high]\n");
    assert_eq!(what, What::ContactOnCycle { study: "t1".into(), contact: "c1".into() });
    assert!(said.contains("how much of a contact is pressed changes as the load swings"), "{said}");
}
