// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-SINK-BEVEL (LEDGER SR1965): countersinks, counterbores and chamfers cut from their features, each with its own tool.

use doc_core::make::{MakeFault, check_make, limits};
use doc_core::{Replay, read, replay, write};
use make_core::{Checked, Move, Refusal};
use std::f64::consts::PI;

fn kept(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugmake2/parts/{name}.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document")
}

fn go(t: &str) -> (Replay, Result<Checked, MakeFault>) {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| (f.line, f.fault.words())).collect::<Vec<_>>());
    let c = check_make(&d, &r, &limits(1 << 36));
    (r, c)
}

fn removed(t: &str) -> f64 {
    go(t).1.unwrap_or_else(|e| panic!("{}", e.words())).removed()
}

/// The document without the operation lines that begin with any of `drop`.
fn without(t: &str, drop: &[&str]) -> String {
    t.lines().filter(|l| !drop.iter().any(|d| l.starts_with(d))).map(|l| format!("{l}\n")).collect()
}

fn near(got: f64, want: f64, by: f64, what: &str) {
    println!("MEASURED {what}: {got:.2} mm3, by the drawing {want:.2} ({:+.2} percent)", 100.0 * (got / want - 1.0));
    assert!((got / want - 1.0).abs() < by, "{what}: {got} of {want}");
}

/// What each step takes, by what the check loses when it is left out, against the drawing's closed forms; and the tips' own depths.
#[test]
fn a_plate_s_heads_and_edges_are_cut_from_their_features() {
    let t = kept("04-plate-rims");
    let whole = removed(&t);
    let step = |s: &str| whole - removed(&without(&t, &[s]));
    // Each cone from 6.3 to 3.3 in radius, 3 high, less the bore through it.
    near(step("countersink "), 3.0 * PI * (3.0 / 3.0 * (6.3 * 6.3 + 6.3 * 3.3 + 3.3 * 3.3) - 3.3 * 3.3 * 3.0), 0.03, "three countersinks");
    near(step("counterbore "), PI * (5.5 * 5.5 - 3.3 * 3.3) * 6.0, 0.03, "a counterbore");
    near(step("bevel "), 2.0 * 80.0 * 1.5 * 1.5 / 2.0, 0.05, "two long edges");
    let (r, _) = go(&t);
    // A head is said to be still to cut only where no step cuts it.
    assert_eq!(r.notes, []);
    let short = go(&without(&t, &["countersink "])).0.notes;
    assert!(matches!(&short[..], [n] if n.1 == "bores" && n.2.ends_with("its countersink is still to cut, with countersink on=row and a tool of kind=chamfer")), "{short:?}");
    let p = r.program.unwrap();
    let of = |id: &str| { let o = r.op_moves.iter().find(|o| o.id == id).unwrap(); p.moves[o.from..o.to].to_vec() };
    let low = |id: &str| of(id).iter().filter_map(|m| if let Move::Linear { to, .. } = m { Some(to.z) } else { None }).fold(f64::INFINITY, f64::min);
    // A point 2 wide under a mouth 12.6 wide at 90 degrees; the counterbore's floor.
    assert!((low("heads") - (12.0 - 5.3)).abs() < 1e-9 && (low("well") - 6.0).abs() < 1e-9, "{} {}", low("heads"), low("well"));
    // The cone lies on the chamfer: beside the edge at y = 0, as far out as the cone is wide where the chamfer begins, 10.5 up.
    let run: Vec<_> = of("edges").iter().filter_map(|m| if let Move::Linear { to, feed } = m { Some((*to, *feed)) } else { None }).filter(|q| q.1 == 500.0 && q.0.y < 0.0).map(|q| q.0).collect();
    let [q] = run[..] else { panic!("one run along y = 0: {run:?}") };
    assert!((-q.y - (1.0 + (10.5 - q.z))).abs() < 1e-9 && q.z < 10.5, "{q:?}");
}

/// Round a boss and round a hole's mouth: whole circles, one gone round outside and one inside.
#[test]
fn a_ring_s_two_rims_are_cut() {
    let t = kept("04-ring-rims");
    let whole = removed(&t);
    let step = |s: &str| whole - removed(&without(&t, &[s]));
    near(step("bevel big"), 2.0 * PI * (20.0 - 2.0 / 3.0) * 2.0, 0.03, "the outside rim");
    near(step("bevel small"), 2.0 * PI * (7.0 + 1.0 / 3.0) * 0.5, 0.05, "the hole's rim");
    let (r, _) = go(&t);
    let turns: Vec<bool> = r.program.unwrap().moves[r.op_moves[2].from..].iter().filter_map(|m| if let Move::Arc { cw, .. } = m { Some(*cw) } else { None }).collect();
    assert_eq!(turns, [true, false]);
}

#[test]
fn a_tool_that_is_not_the_feature_s_shape_is_refused_with_both_figures() {
    let t = kept("04-plate-rims");
    let said = |a: &str, b: &str| {
        assert_eq!(t.matches(a).count(), 1, "{a}");
        let d = read(&t.replace(a, b)).unwrap_or_else(|e| panic!("{e:?}"));
        let r = replay(&d, d.tol);
        r.failures.first().unwrap_or_else(|| panic!("not refused: {b}")).fault.words()
    };
    let tool = "kind=chamfer dc=16 tip=2 angle=90 ";
    // Within the stated 0.05 degrees it goes, past it it does not.
    let d = read(&t.replace(tool, "kind=chamfer dc=16 tip=2 angle=90.04 ")).unwrap();
    assert!(replay(&d, d.tol).failures.is_empty());
    assert_eq!(said(tool, "kind=chamfer dc=16 tip=2 angle=90.06 "), "the countersink of sunk is 90 degrees and tool 2 is 90.06; use a tool within 0.05 degrees of it, or change the drawing");
    assert_eq!(said(tool, "kind=chamfer dc=12 tip=2 angle=90 "), "the countersink of sunk is 12.6 mm wide and tool 2 is 12; use one as wide or wider");
    assert_eq!(said(tool, "kind=chamfer dc=16 tip=7 angle=90 "), "tool 2 is 7 mm wide at its flat point, and the hole of sunk is 6.6 mm: the point would cut a step into it; use a tool with a smaller tip=");
    assert_eq!(said("countersink heads on=row tool=2", "countersink heads on=row tool=3"), "tool 3 has no cone at its end; name one with kind=chamfer, its dc=, tip= and angle=");
    assert_eq!(said("countersink heads on=row", "countersink heads on=seat"), "seat has no countersink; give the hole csink=[width angle], or take this step out");
    assert_eq!(said("counterbore well on=seat", "counterbore well on=row"), "sunk has no counterbore; give the hole cbore=[width depth], or take this step out");
    assert!(said("dc=11 lf=40", "dc=10 lf=40").starts_with("the counterbore of seat is 11 mm wide with a flat floor, and tool 3 is not a flat end of 11 mm"));
    assert!(said(" sig=0 cc=yes", " sig=0").starts_with("a counterbore is fed straight down, and tool 3 is not said to cut at its centre"));
    assert_eq!(said("d1=1.5 d2=1.5", "d1=1.5 d2=2"), "the chamfer ease, leaning 36.8699 from upright, wants a tool that is 73.7398 degrees and tool 2 is 90; use a tool within 0.05 degrees of it, or change the drawing");
    assert_eq!(said("bevel edges on=ease", "bevel edges on=plate"), "plate is not a chamfer; bevel names the chamfer whose edges it runs along");
    // As high as the tool's cone.
    let wide = t.replace("d1=1.5 d2=1.5", "d1=7 d2=7").replace("at=[20 15]", "at=[20 25]").replace("at=[40 35]", "at=[70 25]");
    let d = read(&wide).unwrap();
    assert_eq!(replay(&d, d.tol).failures[0].fault.words(), "the chamfer is as high as the tool's cone or higher; use a wider tool");
    // An end mill's work.
    assert!(said("bevel edges on=ease tool=2 ", "contour edges on=plate chord=0.01 tool=2 ").starts_with("a tool with a cone at its end cuts no upright wall"));
}

/// By the check: a cone fed down where no hole is drilled has metal under its point; and one that eases more than the drawing is a gouge.
#[test]
fn what_would_spoil_the_part_is_refused() {
    let t = kept("04-plate-rims");
    let e = go(&without(&t, &["drill bores"])).1.expect_err("no bore");
    assert!(matches!(e.refusal, Refusal::PlungeInMetal { tool: 2, .. }) && e.id == "heads", "{e:?}");
    // Said to cut at its centre, it may.
    assert!(go(&without(&t, &["drill bores"]).replace("angle=90 lf=30 apmx=4 nof=3", "angle=90 lf=30 apmx=4 nof=3 cc=yes")).1.is_ok());
    // The ring's boss where the stock still stands round it: the tool comes down into it.
    let r = kept("04-ring-rims");
    let e = go(&without(&r, &["contour round"])).1.expect_err("nothing cleared");
    assert!(matches!(e.refusal, Refusal::PlungeInMetal { tool: 2, .. }) && e.id == "big", "{e:?}");
}

#[test]
fn the_lines_read_and_write_back() {
    for n in ["04-plate-rims", "04-ring-rims"] {
        let d = read(&kept(n)).unwrap();
        assert_eq!(write(&d), write(&read(&write(&d)).unwrap()));
        assert!(write(&d).contains("kind=chamfer dc=") && write(&d).contains(" angle=90 "));
    }
    // An edge that faces down is another side's.
    let d = read(&kept("04-ring-rims").replace("[[edge [extrude cap_end 0 0] [swept extrude rim]]]", "[[edge [extrude cap_start 0 0] [swept extrude rim]]]")).unwrap();
    assert!(replay(&d, d.tol).failures[0].fault.words().starts_with("no edge outer eases faces up on this side"));
}
