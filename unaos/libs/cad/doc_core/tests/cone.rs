// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-CONE (LEDGER SR1627): the two ordinary parts a flat across a cone stopped, as whole documents against their closed forms: a
//! V-groove pulley, its bore chamfered at both ends before the keyway; a hex bolt blank with its 30 degree crown. The words of the cut
//! cone faces typed back, and what the mesher says of them. The countersink over an edge is tests/hole.rs's.

use brep_core::{Curve, Surface, properties, tessellate};
use doc_core::{Doc, Limits, read, replay, solve_study, write};
use std::f64::consts::PI;

const PULLEY: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcone/parts/03-pulley-full.vug");
const ROUNDED: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcone/parts/03-pulley-rounded.vug");
const CLIP: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcone/parts/10-snap-clip-full.vug");
const BOLT: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcone/parts/04-bolt-blank-full.vug");

fn frustum(r1: f64, r2: f64, h: f64) -> f64 {
    PI * h * (r1 * r1 + r1 * r2 + r2 * r2) / 3.0
}

fn build(text: &str, want: f64) -> Doc {
    let d = read(text).unwrap();
    assert_eq!(write(&d), text, "canonical");
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let b = &r.bodies[0].brep;
    let got = properties(b, d.tol).unwrap().volume;
    println!("{got} want {want}, apart by {:e}", (got / want - 1.0).abs());
    assert!((got / want - 1.0).abs() <= 1e-12);
    for chord in [0.4, 0.1, 0.03] {
        assert_eq!(tessellate(b, chord, d.tol).unwrap().mesh.boundary_loops().unwrap().len(), 0, "watertight at {chord}");
    }
    d
}

/// The pulley without its set screw, which has its own tests (tests/cross.rs) and no closed form through the bore.
fn pulley(text: &str) -> (String, f64) {
    let text: String = text.lines().filter(|l| !l.starts_with("hole ss")).map(|l| format!("{l}\n")).collect();
    let (g, f) = (8.639702342662, 11.360297657338);
    let solid = PI * 900.0 * 10.0 + frustum(30.0, 20.0, g - 5.0) + PI * 400.0 * (f - g) + frustum(20.0, 30.0, 15.0 - f) + PI * 144.0 * 12.0;
    let bore = PI * 25.0 * 31.0 + 2.0 * frustum(5.5, 5.0, 0.5);
    // The keyway, 3 wide to 6.4 from the axis, outside a bore of radius q: 2 w x - w sqrt(q^2 - w^2) - q^2 asin(w / q).
    let (w, x) = (1.5f64, 6.4f64);
    let a = |q: f64| w * (q * q - w * w).sqrt() + q * q * (w / q).asin();
    let ga = |q: f64| {
        let s = (q * q - w * w).sqrt();
        q.powi(3) / 3.0 * (w / q).asin() + 2.0 / 3.0 * w * q * s - w.powi(3) / 3.0 * (q + s).ln()
    };
    (text, solid - bore - (2.0 * w * x - a(5.0)) * 31.0 - 2.0 * (w * x - (ga(5.5) - ga(5.0))))
}

#[test]
fn the_pulley_with_a_chamfered_bore_and_its_keyway() {
    let (text, want) = pulley(PULLEY);
    build(&text, want);
    // With the set screw it is the whole part.
    let d = read(PULLEY).unwrap();
    assert!(replay(&d, d.tol).failures.is_empty());
}

/// LATHE-RIM (SR1650): the V groove's two lips rounded r 1, by the words of the faces they lie between.
#[test]
fn the_pulley_with_its_groove_s_lips_rounded() {
    let (text, sharp) = pulley(ROUNDED);
    // In the meridian the lip is at (30, 5), one side down the land, the other in along the flank. What goes is the kite between the
    // lip, the two contacts and the ball's centre, less the sector, each at its centroid's radius.
    let flank = (3.639702342662f64).atan2(-10.0);
    let half = (1.5 * PI - flank) / 2.0; // from the flank's direction round to the land's, 270 degrees
    let mid = flank + half;
    let (t, d) = (1.0 / half.tan(), 1.0 / half.sin());
    let (centre, inner) = (30.0 + d * mid.cos(), 30.0 + (t * flank.cos() + d * mid.cos()) / 3.0);
    let land = 30.0 + d * mid.cos() / 3.0;
    let turn = PI / 2.0 - half; // half the sector's angle
    let sector = turn * (centre - 2.0 * turn.sin() / (3.0 * turn) * mid.cos());
    let gone = 2.0 * PI * (t / 2.0 * (inner + land) - sector);
    let d = build(&text, sharp - 2.0 * gone);
    let r = replay(&d, d.tol);
    let tori = r.bodies[0].brep.faces.iter().filter(|f| matches!(f.surface, Surface::Torus { .. })).count();
    assert_eq!(tori, 2, "one round per lip");
    let d = read(ROUNDED).unwrap();
    assert!(replay(&d, d.tol).failures.is_empty());
}

/// FOOT-ROUND (SR1650): the snap clip's foot rounded r 1 inside and out, on a lid wider than the clip, then mirrored.
#[test]
fn the_snap_clips_with_their_feet_rounded() {
    let q = [(5.0, 3.0), (8.0, 3.0), (8.0, 24.0), (10.0, 26.0), (6.0, 34.0), (5.0, 34.0)];
    let outline = (0..6).map(|i| q[i].0 * q[(i + 1) % 6].1 - q[(i + 1) % 6].0 * q[i].1).sum::<f64>() / 2.0;
    build(CLIP, 2.0 * (40.0 * 30.0 * 3.0 + 10.0 * (outline + 2.0 * (1.0 - PI / 4.0))));
}

#[test]
fn the_bolt_blank_with_its_crown() {
    let (c, r1, m) = (8.0f64, 7.6f64, 2.540341184434 / 4.4);
    let corner = 4.618802153517f64.hypot(8.0);
    let drop = (corner - r1) * m;
    let f = |r: f64| r.powi(3) / 3.0 * (c / r).acos() - 2.0 / 3.0 * c * r * (r * r - c * c).sqrt() + c.powi(3) / 3.0 * ((r + (r * r - c * c).sqrt()) / c).ln();
    let hex = 6.0 * c * 4.618802153517;
    let neck = |r: f64| 2.0 * PI * (5.0 * r * r * (1.0 - PI / 4.0) + r.powi(3) * (5.0 / 6.0 - PI / 4.0));
    let want = hex * (6.4 - drop) + frustum(corner, r1, drop) - 6.0 * f(corner) * m + PI * 25.0 * 39.0 + frustum(5.0, 4.0, 1.0) + neck(0.4);
    build(BOLT, want);
}

/// The crown's own cone and the pulley's cut chamfer keep the words a person can type, and a study says what is missing.
#[test]
fn the_cut_cones_keep_their_words_and_the_mesher_says_so() {
    for (text, on, word) in [(BOLT, "head", "[operand 1 [swept revolve q1]]"), (PULLEY, "pul", "[operand 0 [operand 0 [blend chamfer [edge [swept revolve p0] [swept revolve p9]]]]]")] {
        let d = read(text).unwrap();
        let r = replay(&d, d.tol);
        let b = &r.bodies[0].brep;
        let cone = (0..b.faces.len() as u32)
            .find(|&i| matches!(b.faces[i as usize].surface, Surface::Cone { .. }) && brep_core::trim::is_cut(b, i))
            .expect("a cut cone face");
        let w = doc_core::face_word(&d, &b.face_ref(cone).or_else(|_| b.piece_ref(cone)).unwrap()).unwrap();
        assert_eq!(w, word);
        let t = format!("{text}material m1 of={on} lib=steel-s235\nstudy t1 of={on} h=3\nload w1 study=t1 face={w} force=[0 0 -10]\n");
        let d = read(&t).unwrap_or_else(|e| panic!("{e}"));
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let s = &r.studies[0];
        let fea_core::Load::Force { face, .. } = &s.loads[0].1 else { panic!() };
        assert_eq!(s.body.resolve_face(face).unwrap(), cone, "typed back it is that face");
        let said = match solve_study(s, Limits::new(400_000, 1 << 30), d.tol) {
            Err(e) => e.to_string(),
            Ok(_) => String::from("meshes and solves"),
        };
        println!("the mesher: {said}");
        assert!(said.contains("can be modelled and exported but not yet studied"), "{said}");
        assert!(s.body.edges.iter().any(|e| matches!(e.curve, Curve::Conic(_))));
    }
}
