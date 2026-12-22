// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The modeller's new shapes out as STEP and back, the volume to the bit (vugmodel, LEDGER SR1625 on): a countersink deeper
//! than its sheet.

use brep_core::sketch_core::{Edge, Loop};
use brep_core::{Brep, EntityId, Frame, Profile, Tol, Vec2, Vec3, difference, extrude, revolve, validate, volume};
use std::f64::consts::TAU;
use step_core::{Header, read, write};

const T: Tol = Tol::DEFAULT;

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// Written, read and written again: one body, valid, as many faces, the same volume to the bit.
fn round(what: &str, b: &Brep) {
    let h = Header { name: "model", timestamp: "2026-12-22T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "vugmodel" };
    let text = write(core::slice::from_ref(b), &h, T).unwrap();
    let back = read(&text, T).unwrap();
    assert_eq!(back.len(), 1, "{what}");
    validate(&back[0], T).unwrap();
    assert_eq!(back[0].faces.len(), b.faces.len(), "{what}");
    let (v, w) = (volume(b).unwrap(), volume(&back[0]).unwrap());
    println!("{what}: {v} back {w}");
    assert_eq!(v.to_bits(), w.to_bits(), "{what}: {v} back {w}");
}

#[test]
fn a_countersink_in_a_thin_sheet_comes_back() {
    for thick in [3.0f64, 1.0] {
        let f = Frame::new(Vec3::new(0.0, 0.0, 10.0 - thick), Vec3::Z, Vec3::X).unwrap();
        let sheet = extrude(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)]), &f, Vec3::Z, thick, T).unwrap();
        let g = Frame::new(Vec3::new(20.0, 15.0, 10.0), Vec3::X.cross(-Vec3::Z), Vec3::X).unwrap();
        let c = revolve(&poly(&[(0.0, 0.0), (3.0, 0.0), (1.7, 1.3), (1.7, 12.0), (0.0, 12.0)]), &g, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap();
        round(&format!("sheet {thick}"), &difference(&sheet, &c, T).unwrap());
    }
}
