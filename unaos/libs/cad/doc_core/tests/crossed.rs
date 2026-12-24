// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGCROSS (LEDGER SR1816 on): parts of docs/dev/evidence/wave36-seat/vugcross/parts, drawn as a person would first draw them, to sums made without the
//! program and to counts of 40 million points (../vugedge/run/counted.txt).

use brep_core::{Tol, tessellate, validate, volume};
use doc_core::{read, replay};
use std::f64::consts::{FRAC_PI_2, PI};

/// The one body of a kept part, sound and watertight; its volume.
fn part(name: &str) -> f64 {
    let p = format!("{}/../../../../docs/dev/evidence/wave36-seat/vugcross/parts/{name}.vug", env!("CARGO_MANIFEST_DIR"));
    let d = read(&std::fs::read_to_string(&p).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{name}: {}", r.failures[0]);
    assert_eq!(r.bodies.len(), 1, "{name}");
    let b = &r.bodies[0].brep;
    validate(b, Tol::DEFAULT).unwrap();
    assert_eq!(b.solids.len(), 1, "{name}");
    for chord in [0.3, 0.05] {
        assert_eq!(tessellate(b, chord, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{name}");
    }
    volume(b).unwrap()
}

/// EQUAL-ROUNDS (SR1816): a pipe tee, its branch as wide as its run, bored through: 34 mm outside, 28 mm inside.
#[test]
fn a_pipe_tee() {
    let want = 180.0 * PI * (17.0f64.powi(2) - 14.0f64.powi(2)) - 8.0 * (17.0f64.powi(3) - 14.0f64.powi(3)) / 3.0;
    let got = part("01-pipe-tee");
    println!("tee {got:.3}, by hand {want:.3}, counted 46804.633");
    assert!(((got - want) / want).abs() < 1e-12, "{got} and {want}");
    assert!((got / 46_804.633 - 1.0).abs() < 5e-5, "the count");
}

/// EQUAL-ROUNDS (SR1816): a manifold block: a 10 mm gallery with a drill's point, two 10 mm drillings down to its axis, a 6 mm one from the side to it, and
/// four bolt holes.
#[test]
fn a_manifold_block() {
    let gallery = PI * 25.0 * 80.0 + PI * 125.0 / 3.0 / (59f64.to_radians()).tan();
    // Each drilling shares half of what two crossed rounds of 5 mm share; the 6 mm one's half against the gallery, over its own disc, x = 3 sin t.
    let ports = 2.0 * (PI * 25.0 * 20.0 - 8.0 * 125.0 / 3.0 + PI * 75.0 * 1.5);
    let n = 2000;
    let half: f64 = (0..n).map(|i| PI * ((i as f64 + 0.5) / n as f64) - FRAC_PI_2).map(|t| 2.0 * (3.0 * t.cos()).powi(2) * (25.0 - (3.0 * t.sin()).powi(2)).sqrt()).sum::<f64>() * PI / n as f64;
    let side = PI * 9.0 * 25.0 - half;
    let bolts = 4.0 * PI * (3.3f64.powi(2) * 40.0 + (5.5f64.powi(2) - 3.3f64.powi(2)) * 6.4);
    let want = 90.0 * 50.0 * 40.0 - gallery - ports - side - bolts;
    let got = part("03-manifold-block");
    println!("manifold {got:.3}, by hand {want:.3}, counted 162853.191");
    assert!(((got - want) / want).abs() < 1e-12, "{got} and {want}");
    assert!((got / 162_853.191 - 1.0).abs() < 1e-5, "the count");
}

/// HALF-ROUND-FOOT (SR1815): a 24 mm shaft end rounded 6 mm, with a flat milled 3 mm beside its middle, down to the height where the rounding begins. What
/// comes off, height by height: past the line x = 3 of a disc as wide as the shaft is there.
#[test]
fn a_flat_down_to_the_foot_of_half_a_round() {
    let n = 200_000;
    let off: f64 = (0..n).map(|i| FRAC_PI_2 * (i as f64 + 0.5) / n as f64).map(|t| {
        let r = 6.0 + 6.0 * t.cos();
        (r * r * (3.0 / r).acos() - 3.0 * (r * r - 9.0).sqrt()) * 6.0 * t.cos()
    }).sum::<f64>() * FRAC_PI_2 / n as f64;
    let whole = PI * 144.0 * 44.0 + PI * 36.0 * 6.0 + 2.0 * PI * (6.0 + 8.0 / PI) * PI * 9.0;
    let got = part("half-round-flat");
    println!("half-round-flat {got:.3}, by hand {:.3}", whole - off);
    assert!((got - (whole - off)).abs() < 1e-7, "{got} and {}", whole - off);
}

/// SLANTED-ROUND (SR1813): a 24 mm shaft end rounded 2 mm, an oil hole 5 mm wide drilled out at 45 degrees from the axis across the rounding. The hole ruling
/// by ruling, from its flat start to where it leaves the drawing.
#[test]
fn an_oil_hole_across_a_rounded_edge() {
    let inside = |x: f64, y: f64, z: f64| {
        let rho = x.hypot(y);
        z < 50.0 && rho < 12.0 && !(rho > 10.0 && z > 48.0 && (rho - 10.0).hypot(z - 48.0) > 2.0)
    };
    let (n, q, mut hole) = (400, 0.5f64.sqrt(), 0.0);
    for i in 0..n {
        let r = 2.5 * (i as f64 + 0.5) / n as f64;
        for j in 0..n {
            let t = 2.0 * PI * (j as f64 + 0.5) / n as f64;
            let (h, k) = (r * t.cos(), r * t.sin());
            let (mut a, mut b) = (0.0, 30.0);
            for _ in 0..50 {
                let m = (a + b) * 0.5;
                if inside(h, -k * q - m * q, 38.0 - k * q + m * q) { a = m } else { b = m }
            }
            hole += a * r * (2.5 / n as f64) * (2.0 * PI / n as f64);
        }
    }
    let whole = PI * 144.0 * 48.0 + PI * 100.0 * 2.0 + 2.0 * PI * (10.0 + 8.0 / (3.0 * PI)) * PI;
    let got = part("oil-hole-rounded");
    println!("oil-hole-rounded {got:.4}, rulings {:.4}", whole - hole);
    assert!((got - (whole - hole)).abs() < 1e-3, "{got} and {}", whole - hole);
}
