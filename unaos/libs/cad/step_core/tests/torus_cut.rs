// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-TORUS (LEDGER SR1721): a part with a cut across a rounded edge asked for as STEP.

use brep_core::primitives::{box_, cylinder};
use brep_core::{Curve, Tol, Transform, Vec3, difference, fillet};
use step_core::{Header, Refusal, write};

#[test]
fn a_cut_across_a_rounding_is_refused_in_words() {
    let t = Tol::DEFAULT;
    let rod = cylinder(10.0, 30.0, t).unwrap();
    let rim = rod.edges.iter().find(|e| matches!(&e.curve, Curve::Circle { f, .. } if f.o.z > 29.0)).unwrap().id;
    let cutter = box_(20.0, 40.0, 50.0, t).unwrap().transformed(&Transform::from_translation(Vec3::new(8.0, -20.0, -10.0))).unwrap();
    let b = difference(&fillet(&rod, &[rim], 3.0, t).unwrap(), &cutter, t).unwrap();
    let hdr = Header { name: "part", timestamp: "2026-12-22T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
    let what = match write(&[b], &hdr, t) {
        Err(Refusal::Unwritable { what }) => what,
        x => panic!("{x:?}"),
    };
    assert_eq!(what, "a cut across a rounded edge has an edge that cannot be written to STEP yet; send the shop an STL, or leave that rounding out");
}
