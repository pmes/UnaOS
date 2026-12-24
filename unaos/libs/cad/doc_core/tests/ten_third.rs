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

/// The third ten parts, the four that build as first drawn, to counts of 40 million points in the drawing (run/counted.rs.txt, run/counted.txt); the
/// wide-boss and the oil-hole shaft above have hand sums of their own.
#[test]
fn four_of_the_third_ten() {
    for (name, counted) in [("05-bearing-cap", 50_038.854), ("07-cam", 19_324.981), ("09-crank-throw", 83_772.091), ("10-spur-gear", 17_579.833)] {
        let got = part(name);
        println!("{name}: {got:.3}, counted {counted:.3}");
        assert!(((got - counted) / counted).abs() < 1e-5, "{name}: {got} and {counted}");
    }
}

fn tried(name: &str) -> doc_core::Replay {
    let p = format!("{}/../../../../docs/dev/evidence/wave36-seat/vugedge/tried/{name}.vug.txt", env!("CARGO_MANIFEST_DIR"));
    let d = read(&std::fs::read_to_string(&p).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
    replay(&d, d.tol)
}

/// CORNER-HOLE (SR1871): the bracket's relief hole at 5 and 5.8 mm, clear of both bends, was said only to touch a face (SR1820). Its axis stands on the
/// inside corner of the folded sheet, so it takes three quarters of its own circle out of 2 mm of it.
#[test]
fn a_relief_hole_round_an_inside_corner() {
    for (name, r) in [("06-false-touch-5", 2.5), ("06-false-touch-5.8", 2.9)] {
        let got = tried(name);
        assert!(got.failures.is_empty(), "{name}: {}", got.failures[0]);
        let text = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugedge/tried/{name}.vug.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let bare: String = text.lines().filter(|l| !l.starts_with("hole relief")).map(|l| format!("{}\n", l.replace("on=relief", "on=br"))).collect();
        let bare = replay(&read(&bare).unwrap(), Tol::DEFAULT);
        assert!(bare.failures.is_empty(), "{}", bare.failures[0]);
        let (with, without) = (volume(&got.bodies[0].brep).unwrap(), volume(&bare.bodies[0].brep).unwrap());
        assert!((without - with - 0.75 * PI * r * r * 2.0).abs() < 1e-9, "{name}: {}", without - with);
        assert_eq!(tessellate(&got.bodies[0].brep, 0.1, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{name}");
    }
}

/// The four that do not: the line that refuses and the shape's own refusal under it. The other way named in its ledger row builds.
#[test]
fn four_of_the_third_ten_stop_and_the_other_way() {
    use doc_core::Fault;
    fn under(f: &Fault) -> String {
        match f {
            Fault::Hole(doc_core::hole::HoleFault::Cut { fault, .. }) => under(fault),
            Fault::Brep(r) => format!("{r:?}").split(", a: Id").next().unwrap().into(),
            f => format!("{f:?}"),
        }
    }
    for (name, id, step, other) in [
        // Old -> new (EQUAL-ROUNDS, SR1816): 01-pipe-tee and 03-manifold-block stopped here, `NotClosedForm`; both build as drawn (tests/crossed.rs).
        ("02-reducing-tee", "saddle", "Unsupported(\"a rounding or a chamfer runs", "02-other-no-rounding"),
        ("04-knob-blank", "scallop", "NotClosedForm { a: Cylinder, b: Sphere }", "04-other-flat-top"),
        ("06-corner-bracket", "relief", "NotClosedForm { a: Cylinder, b: Cylinder }", "06-other-relief-beside"),
        // Old -> new: stopped at `neck`, "section on a cone, sphere or torus face" (CUT-BALL-FACE, SR1930); then at its last line by the name, which fitted two
        // edges (SEAM-SPLIT-RIM, SR1931); now there by the rounding.
        ("08-valve-body", "root", "Unsupported(\"the edge runs along a round face", "08-other-no-neck"),
    ] {
        let r = tried(name);
        assert_eq!(r.failures[0].id, id, "{name}");
        let got = under(&r.failures[0].fault);
        assert!(got.starts_with(step), "{name}: {got}");
        let o = tried(other);
        assert!(o.failures.is_empty() && o.bodies.len() == 1, "{other}");
        validate(&o.bodies[0].brep, Tol::DEFAULT).unwrap();
        println!("{other}: {:.3}", volume(&o.bodies[0].brep).unwrap());
    }
}
