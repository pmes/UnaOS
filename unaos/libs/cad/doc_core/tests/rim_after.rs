// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! RIM-AFTER-CUT (LEDGER SR1691) in the document: the ten parts' round handle with its butt rounded last, after the lanyard hole.

use brep_core::volume;
use doc_core::{read, replay};

#[test]
fn a_handle_s_end_after_its_lanyard_hole() {
    let made = |t: &str| {
        let d = read(t).unwrap_or_else(|e| panic!("{e}\n{t}"));
        let r = replay(&d, d.tol);
        r.failures.first().map_or_else(|| Ok(volume(&r.bodies[0].brep).unwrap()), |f| Err(f.to_string()))
    };
    let first = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugten/parts/09-round-handle.vug");
    let pick = |keep: &dyn Fn(&str) -> bool| first.lines().filter(|l| keep(l)).map(|l| format!("{l}\n")).collect::<String>();
    let before = pick(&|l| !l.starts_with("hole "));
    let bare = pick(&|l| !l.starts_with("hole ") && !l.starts_with("fillet butt"));
    let after = |r: &str| format!("{bare}fillet butt on=ly edges=[[edge [operand 0 [swept revolve a0]] [operand 0 [swept revolve a1]]]] r={r}\n");
    let (a, b) = (made(&after("2")).unwrap(), made(&before).unwrap());
    assert!((a / b - 1.0).abs() <= 1e-12, "{a} {b}");

    // A shaft r 10 with a 6 mm hole across it, 12 mm from its end: 9 mm of wall is whole there, and a longer round says so.
    let shaft = |r: &str| {
        format!(
            "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint c sketch=s x=0 y=0\ncircle o sketch=s centre=c r=10\n\
             extrude sh sketch=s outer=o dir=[0 0 1] length=60\nhole h on=sh face=[swept extrude o] at=[12 90] d=6 depth=thru\n\
             fillet e on=h edges=[[edge [operand 0 [extrude cap_start 0 0]] [operand 0 [swept extrude o]]]] {r}\n"
        )
    };
    assert!(made(&shaft("r=8.9")).is_ok());
    assert_eq!(made(&shaft("r=9.5")).unwrap_err(), "line 7, e: RadiusTooLarge: the rounding or chamfer runs into another edge there; keep it under 9 mm");
}
