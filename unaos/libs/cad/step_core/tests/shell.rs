// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SHELL (LEDGER SR1552): a shelled body (the 80 x 50 x 30 R 5 box hollowed to a 2 mm wall, its top open: planes facing
//! in, concave and convex cylinders, the rim with its hole) is written as STEP and read back with its volume to the bit.

use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{Arc2, EntityId, Frame, Profile, Surface, Tol, Vec2, Vec3};
use std::f64::consts::{FRAC_PI_2, PI};
use step_core::{Header, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

fn rounded(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> PLoop {
    let c = [(x1 - r, y0 + r), (x1 - r, y1 - r), (x0 + r, y1 - r), (x0 + r, y0 + r)];
    let s = [(x0 + r, y0), (x1, y0 + r), (x1 - r, y1), (x0, y1 - r)];
    let e = [(x1 - r, y0), (x1, y1 - r), (x0 + r, y1), (x0, y0 + r)];
    let mut edges = Vec::new();
    for k in 0..4 {
        edges.push(PEdge::Line { from: Vec2::new(s[k].0, s[k].1), to: Vec2::new(e[k].0, e[k].1), src: EntityId(2 * k as u32) });
        edges.push(PEdge::Arc { arc: Arc2 { centre: Vec2::new(c[k].0, c[k].1), radius: r, start: -FRAC_PI_2 + FRAC_PI_2 * k as f64, sweep: FRAC_PI_2 }, src: EntityId(2 * k as u32 + 1) });
    }
    PLoop { edges, area: (x1 - x0) * (y1 - y0) - (4.0 - PI) * r * r }
}

#[test]
fn a_shelled_box_goes_through_step_to_the_bit() {
    let b = brep_core::extrude(&Profile { outer: rounded(0.0, 0.0, 80.0, 50.0, 5.0), holes: vec![] }, &Frame::WORLD, Vec3::Z, 30.0, T).unwrap();
    let top = b.faces.iter().find(|f| matches!(f.surface, Surface::Plane { f: pf } if pf.o.z == 30.0)).unwrap().id;
    let s = brep_core::shell(&b, top, 2.0, T).unwrap();
    let hdr = Header { name: "shell", timestamp: "2026-12-17T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "SHELL round trip" };
    let text = write(&[s.clone()], &hdr, T).unwrap();
    let back = read(&text, T).unwrap();
    assert_eq!(back.len(), 1);
    brep_core::validate(&back[0], T).unwrap();
    let (v0, v1) = (brep_core::volume(&s).unwrap(), brep_core::volume(&back[0]).unwrap());
    println!("shelled R 5 box: {v0:.12} ({:#018x}) -> STEP -> {v1:.12} ({:#018x}), {} faces", v0.to_bits(), v1.to_bits(), back[0].faces.len());
    assert_eq!(v0.to_bits(), v1.to_bits(), "the volume to the bit");
    assert_eq!(back[0].faces.len(), s.faces.len());
}
