// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DRILL-POINT (LEDGER SR1987): a drilled hole with a narrower one through its pointed bottom, out as STEP and back, the seams alike and not.

use brep_core::{Brep, Frame, Tol, Vec2, Vec3, area, difference, revolve, validate, volume};
use brep_core::sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::TAU;
use step_core::{Header, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

fn turned(q: &[(f64, f64)], seam: f64) -> Brep {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    let e = Vec3::new(seam.cos(), seam.sin(), 0.0);
    revolve(&Profile { outer: Loop { edges, area }, holes: vec![] }, &Frame::new(Vec3::ZERO, e.cross(Vec3::Z), e).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

#[test]
fn out_and_back() {
    let bar = turned(&[(0.0, 0.0), (10.0, 0.0), (10.0, 30.0), (0.0, 30.0)], 0.7);
    let drill = turned(&[(0.0, -1.0), (4.0, -1.0), (4.0, 16.0), (0.0, 16.0 + 4.0 / 59f64.to_radians().tan())], 0.4);
    for seam in [0.4, 2.0] {
        let g = difference(&difference(&bar, &drill, T).unwrap(), &turned(&[(0.0, -1.0), (3.0, -1.0), (3.0, 31.0), (0.0, 31.0)], seam), T).unwrap();
        let hdr = Header { name: "part", timestamp: "2026-12-25T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
        let back = read(&write(core::slice::from_ref(&g), &hdr, T).unwrap(), T).unwrap().remove(0);
        validate(&back, T).unwrap();
        assert_eq!((back.edges.len(), back.faces.len()), (g.edges.len(), g.faces.len()));
        for (x, y) in [(volume(&back).unwrap(), volume(&g).unwrap()), (area(&back).unwrap(), area(&g).unwrap())] {
            assert!((x / y - 1.0).abs() < 1e-12, "{seam}: {x} {y}");
        }
    }
}
