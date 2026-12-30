// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUG-HOLE-FEATURE (LEDGER SR1560): the hole tool (`b`) by a person's hands: the cursor on a plate's top, a size typed,
//! ONE `hole` statement and the closed form; a thread's clearance hole says it is recalled; a refusal is the document's
//! sentence and changes nothing; `u` gives the plate back. And the plate with a through, a counterbored and a countersunk
//! hole written as STEP by the export road and read back: exact.

mod study_common;

use std::f64::consts::PI;
use study_common::*;
use vugface_core::hole::parse;

const TOP: &str = "[extrude cap_end 0 0]";

fn plate() -> String {
    format!("{HEAD}{}extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n", rect("s1", 100.0, 60.0))
}

fn volume(f: &F) -> f64 {
    brep_core::volume(&f.v.design.body.as_ref().expect("a body").breps[0]).unwrap()
}

fn over(f: &mut F, p: [f64; 3]) {
    let (x, y) = f.v.project_f64(p).expect("in view");
    f.hover(x, y);
}

#[test]
fn b_a_size_and_enter_bores_one_hole() {
    let mut f = open(&plate());
    over(&mut f, [30.02, 19.97, 10.0]);
    assert!(f.key("b"));
    let t = f.v.hole.clone().expect("the tool");
    assert_eq!(t.at, [30.0, 20.0], "the nearest half millimetre in the sketch's own x and y");
    f.typed("6.6");
    assert!(f.key("Return"));
    assert!(f.v.hole.is_none());
    assert!(f.text().ends_with(&format!("hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=thru\n")), "{}", f.text());
    let want = 60_000.0 - PI * 3.3 * 3.3 * 10.0;
    assert!((volume(&f) - want).abs() < 1e-7, "{}", volume(&f));
    // A thread, a depth after the comma, and the row that says where the figure is from.
    over(&mut f, [60.0, 30.0, 10.0]);
    f.key("b");
    f.typed("M6,7");
    f.key("Return");
    assert!(f.text().ends_with(&format!("hole h2 on=plate face=[operand 0 {TOP}] at=[60 30] std=M6 fit=medium depth=7\n")), "{}", f.text());
    assert!((volume(&f) - (want - PI * 3.3 * 3.3 * 7.0)).abs() < 1e-7);
    let row = f.v.design.journal.rows().last().cloned().unwrap();
    assert!(row.to_lowercase().ends_with("= 6.6 mm (iso 273 medium, m6; recalled, not checked against the standard)"), "{row}");
    f.key("u");
    assert!((volume(&f) - want).abs() < 1e-7);
    f.key("u");
    assert_eq!(volume(&f), 60_000.0, "one step each");
}

/// CUT-CROSS (SR1562): over a round face, `b`, a size, Enter: the hole points at the axis, `at=` the millimetres along it and
/// the nearest 5 degrees about it, and removes the closed form (r 2 in R 12, as doc_core tests/cross.rs).
#[test]
fn b_over_a_shaft_drills_across_it() {
    let mut f = open(&format!("{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint sp sketch=s1 x=0 y=0\ncircle sc sketch=s1 centre=sp r=12\nextrude rod sketch=s1 outer=sc dir=[0 0 1] length=40\n"));
    let before = volume(&f);
    // A point of the side in view, wherever the camera stands.
    let hit = (0..72).map(|i| 5.0 * i as f64).find(|d| {
        let a = d.to_radians();
        over(&mut f, [12.0 * a.cos(), 12.0 * a.sin(), 19.9]);
        f.key("b");
        let t = f.v.hole.clone().expect("the tool");
        let on = t.face.is_some() && t.at == [20.0, if *d > 180.0 { d - 360.0 } else { *d }];
        if !on {
            f.key("Escape");
        }
        on
    });
    let deg = hit.expect("the side of the rod is in view");
    f.typed("4");
    assert!(f.key("Return"));
    let at = f.v.hole.as_ref().map(|t| t.note.clone());
    assert_eq!(at, None, "at {deg} degrees");
    assert!(f.text().contains("hole h1 on=rod face=[swept extrude sc] at=[20 ") && f.text().ends_with("] d=4 depth=thru\n"), "{}", f.text());
    let gone = before - volume(&f);
    println!("at {deg} degrees: removes {gone}");
    // 2 pi r^2 R (1 - k^2 / 8 - k^4 / 64 - 5 k^6 / 1024 - ..), k = 1 / 6.
    let k = (1.0f64 / 6.0).powi(2);
    let want = 2.0 * PI * 4.0 * 12.0 * (1.0 - k / 8.0 - k * k / 64.0 - 5.0 * k * k * k / 1024.0 - 35.0 * k.powi(4) / 16384.0);
    assert!((gone - want).abs() < 1e-5, "{gone} vs {want}");
    f.key("u");
    assert_eq!(volume(&f), before);
}

#[test]
fn a_refusal_is_a_sentence_and_changes_nothing() {
    let mut f = open(&plate());
    let before = f.text();
    over(&mut f, [30.0, 20.0, 10.0]);
    f.key("b");
    f.key("Return");
    assert!(f.v.hole.as_ref().unwrap().note.as_deref().unwrap().starts_with("type the diameter in mm (6.6) or a thread from M1.6 to M30 (M6)"));
    f.typed("70");
    f.key("Return");
    let t = f.v.hole.clone().expect("the tool stays open");
    assert_eq!(t.note.as_deref(), Some("the hole cuts the body into 2 pieces, and a body is one piece; move it or make it smaller"));
    assert_eq!((f.text(), volume(&f)), (before, 60_000.0));
    assert!(!f.key("f") && f.v.fillet.is_none(), "another tool stays shut");
    f.key("Escape");
    assert!(f.v.hole.is_none());
    // The hole's own wall is a round face seen from inside: said at once.
    f.key("b");
    f.typed("20");
    f.key("Return");
    let (x, y) = f.pixel_of("[operand 1 [swept revolve h1.bore]]");
    f.hover(x, y);
    f.key("b");
    assert_eq!(f.v.hole.clone().unwrap().note.as_deref(), Some("that face takes no hole; pick a flat face or the outside of a round one"));
}

#[test]
fn what_is_typed_reads_as_a_size() {
    use doc_core::Class::Medium;
    use doc_core::hole::Size;
    assert_eq!(parse("6.6"), Some((Size::Mm(6.6), None)));
    assert_eq!(parse("m2.5,4"), Some((Size::Iso { thread: "M2.5", fit: Medium }, Some(4.0))));
    assert_eq!((parse(""), parse("M7"), parse("6,"), parse("M")), (None, None, None, None));
}

/// Condition 7: STEP out by the export road and back in: the volume to the bit, the faces kind for kind.
#[test]
fn a_plate_with_three_kinds_of_hole_leaves_as_step_and_comes_back() {
    let text = format!(
        "{}hole h1 on=plate face={TOP} at=[20 30] d=6.6 depth=thru\nhole h2 on=plate face={TOP} at=[50 30] d=6.6 depth=thru cbore=[11 6.5]\nhole h3 on=plate face={TOP} at=[80 30] d=6.6 depth=thru csink=[12 90]\n",
        plate()
    );
    let f = open(&text);
    let b = &f.v.design.body.as_ref().unwrap().breps[0];
    let r = 3.3f64;
    let hc = 6.0 - r;
    let want = 60_000.0 - PI * (r * r * 10.0 + (r * r * 3.5 + 5.5 * 5.5 * 6.5) + (hc * (36.0 + 6.0 * r + r * r) / 3.0 + r * r * (10.0 - hc)));
    assert!(((volume(&f) - want) / want).abs() < 1e-12);
    let hdr = step_core::Header { name: "holes", timestamp: "2026-12-22T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "vugface_core tests", description: "hole round trip" };
    let tol = brep_core::Tol::DEFAULT;
    let back = step_core::read(&step_core::write(core::slice::from_ref(b), &hdr, tol).unwrap(), tol, &step_core::Budget::for_host()).unwrap().remove(0);
    brep_core::validate(&back, tol).unwrap();
    assert_eq!(brep_core::volume(&back).unwrap().to_bits(), brep_core::volume(b).unwrap().to_bits(), "to the bit");
    let kinds = |b: &brep_core::Brep| b.faces.iter().map(|f| f.surface.kind()).collect::<Vec<_>>();
    assert_eq!(kinds(&back), kinds(b));
    assert_eq!(kinds(b).iter().filter(|k| **k == brep_core::SurfaceKind::Cone).count(), 1);
}

/// HOLE-DRILL-POINT (SR1603): a pointed hole leaves as STEP and comes back, its cone to the apex.
#[test]
fn a_pointed_hole_leaves_as_step_and_comes_back() {
    let f = open(&format!("{}hole h1 on=plate face={TOP} at=[20 30] d=6.6 depth=7 tip=118\n", plate()));
    let b = &f.v.design.body.as_ref().unwrap().breps[0];
    let hdr = step_core::Header { name: "point", timestamp: "2026-12-22T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "vugface_core tests", description: "drill point round trip" };
    let tol = brep_core::Tol::DEFAULT;
    let back = step_core::read(&step_core::write(core::slice::from_ref(b), &hdr, tol).unwrap(), tol, &step_core::Budget::for_host()).unwrap().remove(0);
    brep_core::validate(&back, tol).unwrap();
    println!("{} -> STEP -> {}", brep_core::volume(b).unwrap(), brep_core::volume(&back).unwrap());
    assert_eq!(brep_core::volume(&back).unwrap().to_bits(), brep_core::volume(b).unwrap().to_bits(), "to the bit");
}
