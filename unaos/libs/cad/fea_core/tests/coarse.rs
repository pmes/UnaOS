// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAESTIMATE (LEDGER SR1335): `MeshTooCoarse`, read from the mesh alone (fea_core `coarse`).
//!
//! References are the mesher's own counts: volmesh_core splits an arc of radius r into the fewest pieces of at most
//! 45 degrees with r phi / pieces near h, so the Kirsch hole (r 10, a quarter circle) gets 2 / 3 / 4 pieces at h 7.86 /
//! 5.24 / 3.93 (SR1333's kirsch.rs), the Lamé arcs r 10 and r 20 get 2 / 4 / 7 and 4 / 7 / 13 at h 10 / 5 / 2.5; a sweep
//! of length L gets ceil(L / h) layers, so the 2 mm Kirsch plate is one element thick at every level. A FLAG with have /
//! want (the decision and its numbers are in src/coarse.rs); the thresholds are the study's.

mod bench;

use bench::{T, iso_fixture, mesh, name_where, quarter_annulus, quarter_plate, rect, timed};
use fea_core::{Load, Measure, MeshTooCoarse, Study, Support, coarse};
use geom_core::Vec3;

fn show(label: &str, flags: &[MeshTooCoarse]) {
    let words: Vec<String> = flags.iter().map(|f| format!("{:?} {:?}: have {:.3} want {}", f.face, f.measure, f.have, f.want)).collect();
    println!("  {}: {} flag(s) {:?}", label, flags.len(), words);
}

#[test]
fn edges_per_quarter_turn_and_across_match_the_mesher() {
    let mat = iso_fixture();
    println!("| mesh | hole (or arc) per quarter turn | Across flags at the defaults |");
    for (h, pieces) in [(7.86, 2.0), (5.24, 3.0), (3.93, 4.0)] {
        let m = mesh(&quarter_plate(), 2.0, h);
        let hole = name_where(&m, |x| ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs() <= 1e-9);
        let mut s = Study::new(&m, &mat, T);
        s.min_per_quarter = 100; // every curved face reports its count
        let flags = coarse(&s).unwrap();
        let q: Vec<&MeshTooCoarse> = flags.iter().filter(|f| f.measure == Measure::PerQuarterTurn).collect();
        assert_eq!(q.len(), 1, "one curved face, the hole");
        assert_eq!(q[0].face, bench::id_of(&m, &hole));
        assert!((q[0].have - pieces).abs() <= 1e-12, "{} pieces per quarter circle at h {}: {}", pieces, h, q[0].have);
        let at_defaults = coarse(&Study::new(&m, &mat, T)).unwrap();
        show(&format!("kirsch h {} defaults", h), &at_defaults);
        let across: Vec<&MeshTooCoarse> = at_defaults.iter().filter(|f| f.measure == Measure::Across).collect();
        // The hole and the four plate sides are 2 mm wide (the thickness) with one element layer; the caps are 100 wide.
        assert_eq!(across.len(), 5);
        assert!(across.iter().all(|f| f.have == 1.0 && f.want == 2.0));
        let quarter = at_defaults.iter().filter(|f| f.measure == Measure::PerQuarterTurn).count();
        assert_eq!(quarter, if pieces < 4.0 { 1 } else { 0 }, "the hole flagged below MIN_PER_QUARTER 4 only");
        println!("| kirsch h {} | {:.3} | {} |", h, q[0].have, across.len());
        // The thresholds are the caller's: one more per quarter turn flags the finest hole; min_across 1 clears the thickness.
        let mut s5 = Study::new(&m, &mat, T);
        s5.min_per_quarter = 5;
        s5.min_across = 1;
        let f5 = coarse(&s5).unwrap();
        assert!(f5.iter().all(|f| f.measure == Measure::PerQuarterTurn) && f5.len() == 1);
    }
    for (h, inner, outer) in [(10.0, 2.0, 4.0), (5.0, 4.0, 7.0), (2.5, 7.0, 13.0)] {
        let m = mesh(&quarter_annulus(10.0, 20.0), 10.0, h);
        let mut s = Study::new(&m, &mat, T);
        s.min_per_quarter = 100;
        let flags = coarse(&s).unwrap();
        let ri = name_where(&m, |x| ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs() <= 1e-9);
        let ro = name_where(&m, |x| ((x.x * x.x + x.y * x.y).sqrt() - 20.0).abs() <= 1e-9);
        let have = |n: &fea_core::Ref| flags.iter().find(|f| f.face == bench::id_of(&m, n) && f.measure == Measure::PerQuarterTurn).unwrap().have;
        println!("| lame h {} | inner {:.3}, outer {:.3} | {} |", h, have(&ri), have(&ro), flags.iter().filter(|f| f.measure == Measure::Across).count());
        assert!((have(&ri) - inner).abs() <= 1e-12 && (have(&ro) - outer).abs() <= 1e-12);
        show(&format!("lame h {} defaults", h), &coarse(&Study::new(&m, &mat, T)).unwrap());
    }
    for (h, hops) in [(10.0, 1.0), (5.0, 2.0)] {
        let m = mesh(&rect(10.0, 10.0), 100.0, h);
        let flags = coarse(&Study::new(&m, &mat, T)).unwrap();
        show(&format!("bar h {} defaults", h), &flags);
        assert_eq!(flags.len(), if hops < 2.0 { 6 } else { 0 }, "a 10 mm section at h 10 is one element across on all six faces");
        assert!(flags.iter().all(|f| f.measure == Measure::Across && f.have == hops));
    }
    // The run carries the same list, and says its numbers are unbounded.
    let m = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    let (r, _) = timed("cantilever h 10", &s);
    assert_eq!(r.coarse, coarse(&s).unwrap());
    assert!(r.unbounded, "a flagged mesh with no Richardson pair is unbounded");
    let m5 = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let mut s5 = Study::new(&m5, &mat, T);
    s5.supports = vec![Support::Fixed { face: name_where(&m5, |x| x.z == 0.0) }];
    s5.loads = vec![Load::Force { face: name_where(&m5, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    let (r5, _) = timed("cantilever h 5", &s5);
    assert!(r5.coarse.is_empty() && !r5.unbounded);
}
