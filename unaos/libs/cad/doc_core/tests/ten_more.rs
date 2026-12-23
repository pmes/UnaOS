// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGPARTS (LEDGER SR1751 on): the parts of docs/dev/evidence/wave36-seat/vugparts/parts, as a person would first draw them, to figures got
//! without the program: hand sums where there is one, else a count of 40 million points against the drawing (run/counted.txt there), which
//! tells 3e-5.

use brep_core::{Tol, tessellate, validate, volume};
use doc_core::{read, replay};

/// The one body of a kept part, sound and watertight; its volume.
fn part(name: &str) -> f64 {
    let p = format!("{}/../../../../docs/dev/evidence/wave36-seat/vugparts/parts/{name}.vug", env!("CARGO_MANIFEST_DIR"));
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

#[test]
fn each_part_is_the_part_drawn() {
    let pi = std::f64::consts::PI;
    for (name, want) in [
        ("01-hex-nut", 1339.495), ("02-v-pulley", 80972.739), ("04-hinge-leaf-rolled", 4258.065), ("05-pillow-block", 155885.190), ("06-screw-cap", 14279.455),
        ("07-clevis-fork", 39855.031), ("08-gear-blank", 105387.323), ("09-sheet-bracket", 13156.590),
    ] {
        let got = part(name);
        assert!(((got - want) / want).abs() < 3e-5, "{name}: {got} and counted {want}");
    }
    // The leaf; three knuckles less what the leaf already holds of them; the pin's hole; three countersunk holes.
    let x = (4.5f64 * 4.5 - 2.5 * 2.5).sqrt();
    let shared = x * 2.0 - 4.5 * x + (x * 2.5 + 4.5 * 4.5 * (x / 4.5).asin()) / 2.0;
    let screw = pi * 2.25 * 2.25 * 0.25 + pi / 3.0 * (64.0 - 2.25f64.powi(3));
    let hinge = 3600.0 + 36.0 * (pi * 20.25 - shared) - 36.0 * pi * 6.25 - 3.0 * screw;
    let link = 9600.0 + 2.0 * (50.0 * pi * 12.0 + 50.0 * pi * 4.0) - 16.0 * pi * 12.0;
    // The elbow: its bend by Pappus, two flanges, eight bolt holes.
    let elbow = pi * (289.0 - 196.0) * 25.0 * pi + 16.0 * pi * (1024.0 - 196.0 - 4.0 * 3.3 * 3.3);
    // The hand wheel (CUT-WHOLE-TUBE, SR1756): its rim, its hub less the square bore, and three spokes, each from the hub's round to the rim's inner
    // side: at height h it is 2 w wide, and the rim stands 80 - sqrt(81 - h^2) from the middle.
    let strip = |r: f64, w: f64| w * (r * r - w * w).sqrt() + r * r * (w / r).asin();
    let n = 2000;
    let spoke = (0..n).map(|i| {
        let a = pi * (i as f64 + 0.5) / n as f64;
        let (h, w) = (6.0 * a.cos(), 6.0 * a.sin());
        (strip(80.0 - (81.0 - h * h).sqrt(), w) - strip(18.0, w)) * w * pi / n as f64
    }).sum::<f64>();
    let wheel = 2.0 * pi * pi * 80.0 * 81.0 + 30.0 * (pi * 324.0 - 144.0) + 3.0 * spoke;
    for (name, want) in [("03-pipe-elbow", elbow), ("04-hinge-leaf", hinge), ("11-link", link), ("10-hand-wheel", wheel)] {
        let got = part(name);
        assert!(((got - want) / want).abs() < 1e-12, "{name}: {got} and {want}");
    }
}

/// The flange drawn back over the bend, as the elbow was first drawn: it says which way to draw it.
#[test]
fn a_flange_over_a_bend_says_what_to_do() {
    let p = format!("{}/../../../../docs/dev/evidence/wave36-seat/vugparts/tried/03-pipe-elbow.vug.txt", env!("CARGO_MANIFEST_DIR"));
    let d = read(&std::fs::read_to_string(&p).unwrap()).unwrap();
    let said = replay(&d, d.tol).failures[0].to_string();
    assert!(said.starts_with("line 16, fa: Brep: a straight round wall runs along the bend of a pipe") && said.contains("draw the flange or the collar outward from the end of the bend"), "{said}");
}

/// A person reads what is wrong and what to do, not the program's own names for it.
#[test]
fn a_contact_is_said_in_words() {
    let text = "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=s x=0 y=-10\npoint b sketch=s x=60 y=-10\npoint c sketch=s x=60 y=10\npoint d sketch=s x=0 y=10\n\
line l0 sketch=s a=a b=b\nline l1 sketch=s a=b b=c\nline l2 sketch=s a=c b=d\nline l3 sketch=s a=d b=a\nextrude bar sketch=s outer=l0 dir=[0 0 1] length=8\nsketch t o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint m sketch=t x=30 y=0\ncircle k sketch=t centre=m r=10\n\
extrude boss sketch=t outer=k dir=[0 0 1] length=12 as=join into=bar\n";
    let d = read(text).unwrap();
    let r = replay(&d, d.tol);
    let said = r.failures[0].to_string();
    assert_eq!(said, "line 15, boss: Brep: an edge only touches a round edge there and runs on past it; move one of them a little, or make one narrower (tangent edges)");
}
