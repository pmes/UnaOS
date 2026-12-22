// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The modeller's new shapes out as STEP and back, the volume to the bit (vugmodel, LEDGER SR1625 on): a countersink deeper
//! than its sheet; a tapered extrude (SR1628), whose rounded corners are cones that narrow or widen.

use brep_core::sketch_core::{Edge, Loop};
use brep_core::{Brep, EntityId, Frame, Profile, Tol, Vec2, Vec3, difference, extrude, extrude_tapered, revolve, validate, volume};
use brep_core::Arc2;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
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

/// 30 x 20 with corners r 6 and, when `holed`, a hole r 3 in it.
fn rounded(holed: bool) -> Profile {
    let q = FRAC_PI_2;
    let p = [((6.0, 0.0), (24.0, 0.0), (24.0, 6.0)), ((30.0, 6.0), (30.0, 14.0), (24.0, 14.0)), ((24.0, 20.0), (6.0, 20.0), (6.0, 14.0)), ((0.0, 14.0), (0.0, 6.0), (6.0, 6.0))];
    let mut edges = Vec::new();
    for (i, (a, b, c)) in p.iter().enumerate() {
        edges.push(Edge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(2 * i as u32) });
        edges.push(Edge::Arc { arc: Arc2 { centre: Vec2::new(c.0, c.1), radius: 6.0, start: (i as f64 - 1.0) * q, sweep: q }, src: EntityId(2 * i as u32 + 1) });
    }
    let bore = Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(12.0, 10.0), radius: 3.0, start: 0.0, sweep: -TAU }, src: EntityId(9) }], area: -9.0 * PI };
    Profile { outer: Loop { edges, area: 600.0 - (4.0 - PI) * 36.0 }, holes: if holed { vec![bore] } else { vec![] } }
}

#[test]
fn a_tapered_extrude_comes_back() {
    for (deg, holed) in [(3.0f64, false), (-3.0, false), (5.0, true), (-5.0, true)] {
        round(&format!("taper {deg}, holed {holed}"), &extrude_tapered(&rounded(holed), &Frame::WORLD, Vec3::Z, 25.0, deg.to_radians(), T).unwrap());
    }
}

/// Every quarter degree to 30, either way: the cones' slopes come back to the bit (the angle a file holds is the one whose
/// tangent the slope is), and the volume within two places of the last (a leaning edge's end is computed again by the reader).
#[test]
fn a_taper_s_slope_comes_back_to_the_bit() {
    let slopes = |b: &Brep| b.faces.iter().filter_map(|f| if let brep_core::Surface::Cone { k, .. } = f.surface { Some(k.to_bits()) } else { None }).collect::<Vec<_>>();
    let h = Header { name: "model", timestamp: "2026-12-22T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "vugmodel" };
    let mut exact = 0;
    for i in (-120..=120).filter(|&i| i != 0) {
        let b = extrude_tapered(&rounded(false), &Frame::WORLD, Vec3::Z, 8.0, (i as f64 / 4.0).to_radians(), T).unwrap();
        let back = read(&write(core::slice::from_ref(&b), &h, T).unwrap(), T).unwrap().remove(0);
        assert_eq!(slopes(&b), slopes(&back), "{} degrees", i as f64 / 4.0);
        let (v, w) = (volume(&b).unwrap(), volume(&back).unwrap());
        assert!((v / w - 1.0).abs() <= 1e-15, "{} degrees: {v} back {w}", i as f64 / 4.0);
        exact += (v == w) as u32;
    }
    println!("{exact} of 240 volumes to the bit");
}
