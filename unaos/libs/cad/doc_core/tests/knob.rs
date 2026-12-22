// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-TORUS (LEDGER SR1670, measured and refused): finger grooves cut across a knob's rounded rim are refused in a sentence that says the
//! way that builds, and that way builds.

use brep_core::{tessellate, validate};
use doc_core::{read, replay};

const CUT: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugmodel/tried/05-knob-scallop-round.vug.txt");
const LOBED: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugmodel/tried/05-lobed.vug.txt");

#[test]
fn a_groove_across_a_rounded_rim_says_the_way_that_builds() {
    let d = read(CUT).unwrap();
    let f = replay(&d, d.tol).failures[0].to_string();
    assert!(f.ends_with("Brep: a round cut or boss crosses a rounded rim or a bend, which is not built yet; for a grip, draw the outline with its finger grooves, extrude it, and round its edge last; for a hole, keep it clear of the rounding"), "{f}");
    let d = read(LOBED).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    validate(&r.bodies[0].brep, d.tol).unwrap();
    assert_eq!(tessellate(&r.bodies[0].brep, 0.1, d.tol).unwrap().mesh.boundary_loops().unwrap().len(), 0);
}
