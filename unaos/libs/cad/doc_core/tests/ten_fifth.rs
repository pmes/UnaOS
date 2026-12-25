// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFIFTH (LEDGER SR1986): a fifth ten parts, named before any was drawn and drawn before any was tried (docs/dev/evidence/wave36-seat/vugfifth/fifth-ten.md):
//! the ten as they stand, to figures got without the program, and where the drawings stop.

use brep_core::{Tol, tessellate, validate, volume};
use doc_core::{Replay, read, replay};
use std::f64::consts::PI;

fn open(sub: &str) -> Replay {
    let text = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugfifth/{sub}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let d = read(&text).unwrap_or_else(|e| panic!("{sub}: {e}"));
    replay(&d, d.tol)
}

/// The one body of a kept part, sound and watertight; its volume against `want`.
fn near(name: &str, want: f64, rel: f64) {
    let r = open(&format!("parts/{name}.vug"));
    assert!(r.failures.is_empty(), "{name}: {}", r.failures[0]);
    assert_eq!(r.bodies.len(), 1, "{name}");
    let b = &r.bodies[0].brep;
    validate(b, Tol::DEFAULT).unwrap();
    assert_eq!(b.solids.len(), 1, "{name}");
    assert_eq!(tessellate(b, 0.1, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{name}");
    let got = volume(b).unwrap();
    println!("{name}: {got:.6}, without the program {want:.6}, apart by {:.1e}", (got / want - 1.0).abs());
    assert!((got / want - 1.0).abs() < rel, "{name}: {got} and {want}");
}

/// Two strips by hand: the section's area times its middle's way (Pappus), less the holes and the round corners.
#[test]
fn two_sheet_parts_by_hand() {
    let run = 6.0 + 38.0 + 24.5 + 19.5 + 11.5 + 1.25 * PI + 3.0 * 2.75 * PI / 2.0;
    near("02-tray-clip", 45.0 * run - 1.5 * (2.0 * PI * 2.25 * 2.25 + 60.0 + 9.0 * PI + 2.0 * (16.0 - 4.0 * PI)), 1e-12);
    let run = 2.0 * (3.5 + 3.0 * 80f64.to_radians() + 10.5 * 120f64.to_radians()) + 8.0;
    near("04-spring-clip", 12.0 * run - 4.0 * (4.0 - PI) - PI * (1.6 * 1.6 * 0.1 + 0.9 * (1.6 * 1.6 + 1.6 * 2.5 + 2.5 * 2.5) / 3.0), 1e-12);
}

/// The other eight to points counted in the drawing (run/fifth-ten-count.rs.txt): 40 million, 400 million for the wye.
#[test]
fn eight_of_the_fifth_ten_to_a_count() {
    for (name, counted) in [
        ("01-threaded-adapter", 12_437.024),
        ("03-cast-lever-bracket", 71_448.849),
        ("05-stepped-cam", 20_572.663),
        ("06-motor-shaft", 63_423.983),
        ("07-dovetail-slide", 110_771.514),
        ("08-pump-impeller", 47_101.062),
        ("09-lateral-wye", 135_260.590),
        ("10-rod-end", 7_867.230),
    ] {
        near(name, counted, 2e-5);
    }
}

/// Where the drawings stop, each at its line with the sentence a person reads.
#[test]
fn what_stops_and_where() {
    for (sub, line, says) in [
        ("drawn/01-threaded-adapter.vug.txt", 40, "that cut leaves a round face in a shape that is not built"),
        ("drawn/03-cast-lever-bracket.vug.txt", 28, "a wall not perpendicular to the face"),
        ("drawn/06-motor-shaft.vug.txt", 34, "is 2 faces of the body"),
        ("tried/06-lips-by-their-names.vug.txt", 25, "fits 2 edges of the body"),
        ("tried/06-lips-straight-only.vug.txt", 25, "the edge runs along a round face that has been cut or joined to"),
        ("drawn/07-dovetail-slide.vug.txt", 31, "is 2 faces of the body"),
        ("drawn/08-pump-impeller.vug.txt", 24, "that edge cannot be rounded or chamfered yet"),
        ("tried/08-one-vane-foot.vug.txt", 24, "two edges run into each other there without an angle between them"),
        ("drawn/09-lateral-wye.vug.txt", 18, "a rounding or a chamfer runs along a straight edge or a round one, and this edge is neither"),
        ("drawn/10-rod-end.vug.txt", 9, "two edges run into each other there without an angle between them"),
    ] {
        let r = open(sub);
        let f = r.failures.first().unwrap_or_else(|| panic!("{sub} builds"));
        println!("{sub}: {f}");
        assert!(f.line == line && f.fault.words().contains(says), "{sub}: {f}");
    }
    // The three that build as first drawn.
    for sub in ["02-tray-clip", "04-spring-clip", "05-stepped-cam"] {
        assert!(open(&format!("drawn/{sub}.vug.txt")).failures.is_empty(), "{sub}");
    }
}
