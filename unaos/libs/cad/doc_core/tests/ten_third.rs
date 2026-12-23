// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGEDGE (LEDGER SR1811 on): the parts of docs/dev/evidence/wave36-seat/vugedge/parts, as a person would first draw them, to figures got
//! without the program.

use brep_core::{Tol, tessellate, validate, volume};
use doc_core::{read, replay};
use std::f64::consts::{PI, TAU};

/// The one body of a kept part, sound and watertight; its volume.
fn part(name: &str) -> f64 {
    let p = format!("{}/../../../../docs/dev/evidence/wave36-seat/vugedge/parts/{name}.vug", env!("CARGO_MANIFEST_DIR"));
    let d = read(&std::fs::read_to_string(&p).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{name}: {}", r.failures[0]);
    assert_eq!(r.bodies.len(), 1, "{name}");
    let b = &r.bodies[0].brep;
    validate(b, Tol::DEFAULT).unwrap();
    assert_eq!(b.solids.len(), 1, "{name}");
    assert_eq!(tessellate(b, 0.1, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{name}");
    volume(b).unwrap()
}

/// SLANTED-EDGE (SR1811): an oil hole 5 mm wide drilled at 45 degrees across the end edge of a 24 mm neck; the hole line by line, from its flat start on
/// the axis to the round or the end, whichever comes first.
#[test]
fn a_shaft_with_an_oil_hole_across_its_end_edge() {
    let (n, q) = (600, 0.5f64.sqrt());
    let mut hole = 0.0;
    for i in 0..n {
        let r = 2.5 * (i as f64 + 0.5) / n as f64;
        for j in 0..n {
            let t = TAU * (j as f64 + 0.5) / n as f64;
            // Beside the axis h; up the slant k: from (h, k q, 58 + k q) along (0, -q, q).
            let (h, k) = (r * t.cos(), r * t.sin());
            let round = ((144.0 - h * h).sqrt() + k * q) / q;
            let end = (12.0 - k * q) / q;
            hole += round.min(end) * r * (2.5 / n as f64) * (TAU / n as f64);
        }
    }
    let want = PI * (400.0 * 30.0 + 144.0 * 40.0) - hole;
    let got = part("shaft-oil-hole");
    assert!((got - want).abs() < 1e-3, "{got} and {want}, the hole {hole}");
}

/// WIDE-BOSS (SR1757): a bar 24 mm wide with a boss 24 mm wide on its middle, bored right through, a bolt hole at each end.
#[test]
fn a_bar_with_a_boss_of_its_own_width() {
    let want = 90.0 * 24.0 * 10.0 + PI * (144.0 * 14.0 - 25.0 * 24.0 - 2.0 * 3.3 * 3.3 * 10.0);
    let got = part("wide-boss");
    assert!(((got - want) / want).abs() < 1e-12, "{got} and {want}");
}
