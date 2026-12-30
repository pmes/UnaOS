// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SEAM-SPLIT-RIM (LEDGER SR1931): the rim of a neck on a ball, in pieces where the ball's own seam runs into it, is one edge by one name.

#[path = "common/ball.rs"]
mod ball;

use ball::*;
use brep_core::fillet::turn_of;
use brep_core::*;
use core::f64::consts::FRAC_PI_2;

/// The rim edges between a ball and a wall of radius a on the side `d` of the middle.
fn rim(b: &Brep, a: f64, d: Vec3) -> Vec<Id> {
    let d = d.normalize().unwrap();
    let on = |e: &Edge| matches!(&e.curve, Curve::Circle { f, r } if (r - a).abs() < 1e-9 && f.o.dist(d * (R * R - a * a).sqrt()) < 1e-9);
    b.edges.iter().filter(|e| on(e)).map(|e| e.id).collect()
}

/// What one name may stand for: the pieces of one closed edge, all of them, between the same two faces.
#[test]
fn a_rim_with_a_gap_is_not_one_edge() {
    let whole = union(&barrel(-H, H, FRAC_PI_2), &bar(Vec3::ZERO, Vec3::Y, 8.0, 40.0, 0.3), T).unwrap();
    let e = rim(&whole, 8.0, Vec3::Y);
    let slots: Vec<u32> = e.iter().map(|i| whole.edges.iter().position(|x| x.id == *i).unwrap() as u32).collect();
    let word = whole.turn_ref(slots[0], T).expect("one name");
    assert!(slots.len() > 1 && slots.iter().all(|&s| whole.turn_ref(s, T).as_ref() == Some(&word)), "from any piece");
    assert_eq!(whole.edges_of(&word), slots);
    assert_eq!(Ref::from_word(&word.to_word()).unwrap(), word);
    // A flat milled down the neck and into the ball takes a part of the rim away: pieces, and no whole turn.
    let cut = difference(&whole, &half(v(5.0, 0.0, 0.0), Vec3::X), T).unwrap();
    let e = rim(&cut, 8.0, Vec3::Y);
    assert!(e.len() > 1);
    for i in e {
        assert!(turn_of(&cut, i, T).is_empty());
        let at = cut.edges.iter().position(|x| x.id == i).unwrap() as u32;
        assert_eq!(cut.turn_ref(at, T), None);
        assert_eq!(fillet(&cut, &[i], 1.0, T), Err(Refusal::Unsupported(fillet::FILLET_CUT)));
    }
    // Two necks of one width, one each way: two rims, not one edge in pieces.
    let two = union(&whole, &bar(Vec3::ZERO, -Vec3::Y, 8.0, 40.0, 0.3), T).unwrap();
    assert_eq!(turn_of(&two, rim(&two, 8.0, Vec3::Y)[0], T).len(), slots.len());
    assert!(turn_of(&two, rim(&two, 8.0, -Vec3::Y)[0], T).is_empty(), "whole as it is");
    // A chamfer there is refused as it was.
    assert_eq!(chamfer(&whole, &rim(&whole, 8.0, Vec3::Y), 1.0, 1.0, T), Err(Refusal::Unsupported(fillet::FILLET_CUT)));
}
