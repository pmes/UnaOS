// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SWEEP-PATH (LEDGER SR1629) and EXTRUDE-TAPER (SR1628) on the screen: a document with either opens with its body drawn, the path
//! is a sketch the sweep uses and not one left open, and a bend too tight names its line and leaves what was there.

#[path = "study_common/mod.rs"]
mod study_common;
use study_common::*;

const ELBOW: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugmodel/parts/06-pipe-elbow.vug");
const HANDLE: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugmodel/parts/09-tapered-handle.vug");

#[test]
fn a_swept_and_a_tapered_part_open_with_their_bodies() {
    for t in [ELBOW, HANDLE] {
        let f = open(t);
        assert!(f.v.design.face.is_none(), "no sketch is left open: a sweep uses its path's sketch");
        assert_eq!(f.v.design.body.as_ref().expect("the body").breps.len(), 1);
        assert_eq!(f.text(), t, "the screen writes it back as it was");
        let fr = f.frame();
        assert!(fr.rgba.chunks(4).any(|p| p != &fr.rgba[..4]), "drawn");
    }
}

#[test]
fn a_path_feeds_the_solid_and_a_tight_bend_is_refused_by_its_line() {
    let d = doc_core::read(ELBOW).unwrap();
    let fed = vugface_core::journal::solid_stmts(&d);
    assert!(fed.iter().any(|s| s.id() == Some("turn")) && fed.iter().any(|s| s.id() == Some("pipe")));
    let tight = ELBOW.replace("x=50 y=30", "x=16 y=30").replace("x=50 y=80", "x=16 y=46").replace("x=80 y=80", "x=46 y=46").replace("r=50 ", "r=16 ");
    let mut f = open(ELBOW);
    let said = f.v.design.journal.load(doc_core::read(&tight).unwrap()).err();
    let said = said.expect("refused");
    println!("{said}");
    assert!(said.starts_with("line 16, pipe:") && said.contains("a bend of radius 16 mm in the path is tighter than the profile"), "{said}");
}
