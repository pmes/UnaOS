// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ROOT-ON-ROUND (LEDGER SR1938) from the document: the connecting rod of the fourth ten with its web drawn before its small eye, its roots of 6 rounded, to its last
//! line; and a keyway with its lips and its floor rounded.

use brep_core::{Tol, tessellate, validate, volume};
use doc_core::{read, replay};
use std::f64::consts::PI;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../docs/dev/evidence/wave36-seat");

fn figure(text: &str) -> Result<f64, String> {
    let d = read(text).unwrap_or_else(|e| panic!("{e}"));
    let r = replay(&d, d.tol);
    if let Some(f) = r.failures.first() {
        return Err(f.to_string());
    }
    let b = &r.bodies[0].brep;
    validate(b, Tol::DEFAULT).unwrap();
    assert_eq!(b.solids.len(), 1);
    assert!(tessellate(b, 0.1, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().is_empty());
    Ok(volume(b).unwrap())
}

/// Without its roots 34,374.035 mm3, which 200 million points said before (vugcross/fourth-ten.md); the two roots by hand; and with them 200 million points
/// (vugball/run/sr1938-rod-count.rs.txt).
#[test]
fn the_rod_with_its_roots() {
    let text = std::fs::read_to_string(format!("{ROOT}/vugball/parts/06-connecting-rod.vug")).unwrap();
    // It is the drawing tried before but for two names written whole, one of each pair the sentence offered.
    let tried = std::fs::read_to_string(format!("{ROOT}/vugcross/tried/06-web-first-with-roots.vug.txt")).unwrap();
    let apart: Vec<_> = text.lines().zip(tried.lines()).filter(|(a, b)| a != b).collect();
    assert!(text.lines().count() == tried.lines().count() && apart.len() == 1 && apart[0].0.starts_with("fillet rims "));
    let bare: String = text.lines().filter(|l| !l.starts_with("fillet roots ")).map(|l| format!("{}\n", l.replace("on=roots", "on=corners"))).collect();
    let (with, without) = (figure(&text).unwrap(), figure(&bare).unwrap());
    println!("the rod {with:.9}, its roots {:.9}", with - without);
    assert!((with - without - 20.387_920_473).abs() < 1e-8, "{}", with - without);
    assert!((without / 34_373.996 - 1.0).abs() < 2e-6 && (with / 34_394.391 - 1.0).abs() < 2e-6, "{with} {without}");
}

/// A keyway down a shaft of 20, 6 wide and 3.5 deep, square to both ends: lips of 0.4 and a floor of 1 in one document; and lips too large say how large.
#[test]
fn a_keyway_with_its_lips_and_floor() {
    let doc = |lip: &str| format!("vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint c sketch=s1 x=0 y=0\ncircle ck sketch=s1 centre=c r=10\nextrude shaft sketch=s1 outer=ck dir=[0 0 1] length=30\n\
        sketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]\npoint p1 sketch=s2 x=6.5 y=-3\npoint p2 sketch=s2 x=15 y=-3\npoint p3 sketch=s2 x=15 y=3\npoint p4 sketch=s2 x=6.5 y=3\n\
        line k0 sketch=s2 a=p1 b=p2\nline k1 sketch=s2 a=p2 b=p3\nline k2 sketch=s2 a=p3 b=p4\nline k3 sketch=s2 a=p4 b=p1\nextrude way sketch=s2 outer=k0 dir=[0 0 1] length=32 as=cut into=shaft\n\
        fillet floor on=way edges=[[edge [operand 1 [swept extrude k3]] [operand 1 [swept extrude k0]]] [edge [operand 1 [swept extrude k3]] [operand 1 [swept extrude k2]]]] r=1\n\
        fillet lips on=floor edges=[[edge [swept extrude ck] [operand 1 [swept extrude k0]]] [edge [swept extrude ck] [operand 1 [swept extrude k2]]]] r={lip}\n");
    // The keyway's outline in the shaft: over its width, from the floor to the round.
    let slot = 30.0 * (2.0 * (0.5 * 3.0 * 91f64.sqrt() + 50.0 * 0.3f64.asin()) - 6.0 * 6.5);
    // A lip: the ball inside the metal, 0.4 off the wall and from the round.
    let r = 0.4;
    let c = ((10.0f64 - r).powi(2) - (3.0 + r).powi(2)).sqrt();
    let q = [(91f64.sqrt(), 3.0), (c, 3.0), (c, 3.0 + r), (c * 10.0 / 9.6, (3.0 + r) * 10.0 / 9.6)];
    let poly = (0..4).map(|i| q[i].0 * q[(i + 1) % 4].1 - q[i].1 * q[(i + 1) % 4].0).sum::<f64>().abs() / 2.0;
    let u = (3.4f64).atan2(c) - (0.3f64).asin();
    // The ball's sector runs from straight down, by the outside, to the way out from the shaft's line.
    let lip = poly - 0.5 * r * r * (PI / 2.0 + (3.4f64).atan2(c)) + 50.0 * (u - u.sin());
    let want = PI * 3000.0 - slot + 60.0 * (1.0 - PI / 4.0) - 60.0 * lip;
    let got = figure(&doc("0.4")).unwrap();
    assert!((got - want).abs() < 1e-8, "{got} by hand {want}");
    let said = figure(&doc("4")).unwrap_err();
    println!("{said}");
    let most = said.split("keep it under ").nth(1).and_then(|s| s.split(' ').next()).unwrap_or_else(|| panic!("{said}"));
    assert!(said.contains("line 17, lips: ") && figure(&doc(most)).is_ok(), "{said}");
}
