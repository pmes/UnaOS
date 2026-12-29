// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-SIDES (LEDGER SR1964): one document, more than one side.

use doc_core::make::{MakeFault, check_sides, limits, source};
use doc_core::{Doc, Replay, What, read, replay, write};
use make_core::{Checked, Refusal};
use std::f64::consts::PI;

fn kept(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugmake2/parts/{name}.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document")
}

fn go(t: &str) -> (Doc, Replay, Result<Vec<Checked>, MakeFault>) {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| (f.line, f.fault.words())).collect::<Vec<_>>());
    let c = check_sides(&d, &r, &limits(1 << 36), &mut |_| true);
    (d, r, c)
}

fn near(got: f64, want: f64, by: f64, what: &str) {
    println!("MEASURED {what}: {got:.1} mm3, by the drawing {want:.1} ({:+.2} percent)", 100.0 * (got / want - 1.0));
    assert!((got / want - 1.0).abs() < by, "{what}: {got} of {want}");
}

/// Four holes drilled from one side, their seats cut from the other: what each side starts from and takes off, by the closed forms.
#[test]
fn a_flange_is_cut_from_two_sides() {
    let (d, r, c) = go(&kept("03-flange-two-sides"));
    let c = c.unwrap_or_else(|e| panic!("{}", e.words()));
    assert_eq!((c.len(), r.later.len(), r.later[0].id.as_str()), (2, 1, "back"));
    let block = 90.0 * 90.0 * 12.0;
    // The drill goes to where its point clears the bore, which ends at the seat's floor: 6 deep and the cone past it.
    let holes = 4.0 * PI * 3.3 * 3.3 * (6.0 + 3.3 / 59f64.to_radians().tan() / 3.0);
    let seats = 4.0 * PI * (5.5 * 5.5 + 3.3 * 3.3) * 6.0 - holes;
    let part = PI * 40.0 * 40.0 * 12.0 - holes - seats;
    near(c[0].removed(), holes, 0.01, "drilled");
    near(c[1].removed(), seats, 0.02, "the seats");
    // What the second side starts from is the block less what the first took: its own lattice's sum against the drawing's, and against the
    // first side's figure.
    let start = c[1].removed() + c[1].left() + part;
    near(start, block - holes, 0.001, "what the back starts from");
    near(start, block - c[0].removed(), 0.001, "the same by the first side's figure");
    // Every side is of this document, and a word changed in the first makes the second old.
    assert!(c.iter().all(|c| c.of() == Some(source(&d))));
    let other = read(&kept("03-flange-two-sides").replace("drill through on=bolts peck=4", "drill through on=bolts peck=3")).unwrap();
    assert_ne!(c[1].of(), Some(source(&other)));
    // What it takes for granted comes first among what was not checked, exact enough to set it down by.
    assert_eq!(c[1].unchecked()[0], "the first side is taken to have been run to its end, and the part to be set down for side back just so: the face [extrude cap_end 0 0] down, the machine's X running along the drawing's x and its Y against the drawing's y, zero at the drawing's 0 0 0; from there the part reaches X -40 to 40, Y -40 to 40, Z -12 to 0 mm");
    assert!(!c[0].unchecked().iter().any(|w| w.contains("set down")));
    // The first side's clamp is not on the second: with it there again the same step runs into it.
    assert!(r.later[0].machine.fixtures.is_empty());
    let clamped = kept("03-flange-two-sides").replace("pocket seats", "fixture name=\"bar\" keepout=[[[-40 -6 -12] [-20 6 5]]]\npocket seats");
    let d = read(&clamped).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.program.is_some() && r.later[0].program.is_none());
    assert!(r.failures[0].fault.words().contains("runs into the fixture bar"), "{}", r.failures[0].fault.words());
}

/// A shaft turned on a lathe and its keyway milled on another machine, lying on its side, still on its bar.
#[test]
fn a_shaft_is_turned_and_then_its_keyway_is_milled() {
    let (_, r, c) = go(&kept("03-shaft-and-keyway"));
    let c = c.unwrap_or_else(|e| panic!("{}", e.words()));
    assert_eq!(c.len(), 2);
    let bar = PI * 13.5 * 13.5 * 112.0;
    // r 8 for 30, r 12 for 50, and what the chuck holds and the lathe leaves behind it.
    let shaft = PI * (64.0 * 30.0 + 144.0 * 50.0);
    near(c[0].removed(), bar - shaft - PI * 13.5 * 13.5 * 30.0, 0.005, "turned off");
    // The keyway: 16 over all and 4 wide, 2.5 deep at the crown, under the round: the height over its floor summed over its plan.
    let mut key = 0.0;
    let n = 4000;
    for i in 0..n {
        let y = -2.0 + 4.0 * (i as f64 + 0.5) / n as f64;
        key += ((144.0 - y * y).sqrt() - 9.5) * (12.0 + 2.0 * (4.0 - y * y).sqrt()) * 4.0 / n as f64;
    }
    near(c[1].removed(), key, 0.02, "the keyway");
    let start = c[1].removed() + c[1].left() + (shaft - key);
    near(start, bar - c[0].removed(), 0.005, "what the mill starts from, against the lathe's figure");
    // The first side is the lathe's own program, unchanged by what follows.
    let alone = kept("03-shaft-and-keyway");
    let alone = read(&alone[..alone.find("side bench").unwrap()]).unwrap();
    assert_eq!(replay(&alone, alone.tol).program, r.program);
    assert!(c[1].unchecked()[0].contains("just so: lying with the drawing's z upwards, the machine's X running along the drawing's x"), "{}", c[1].unchecked()[0]);
}

/// A later side is held against the metal that is there and against the finished part, and the step at fault is named.
#[test]
fn a_later_side_that_spoils_the_part_is_refused() {
    let t = kept("03-flange-two-sides");
    let bad = |op: &str| {
        let t = t.replace("pocket seats on=bolts stepover=2 chord=0.01 climb=yes tool=2 feed=600 plunge=200 rpm=9000", op);
        go(&t).2.expect_err("refused")
    };
    let e = bad("drill wrong on=flange points=[[0 0]] top=0 depth=4 peck=4 tool=1 feed=300 plunge=120 rpm=3000");
    assert!(matches!(e.refusal, Refusal::Gouge { .. }) && e.id == "wrong", "{e:?}");
    // A flat end that does not cut at its centre goes straight down into a hole the first side drilled wider than it, and not beside it.
    let deep = t.replace("drill through on=bolts peck=4", "drill through on=bolts points=[[28 0]] top=12 depth=14 peck=4");
    let small = |x: f64| deep.replace("tool number=2 kind=flat_end dc=6 ", "tool number=2 kind=flat_end dc=5 ").replace("pocket seats on=bolts stepover=2 chord=0.01 climb=yes", &format!("drill down on=bolts points=[[{x} 0]] top=0 depth=6 peck=6"));
    assert!(go(&small(28.0)).2.is_ok(), "{:?}", go(&small(28.0)).2.err());
    let e = go(&small(30.0)).2.expect_err("metal under it");
    assert!(matches!(e.refusal, Refusal::PlungeInMetal { tool: 2, .. }) && e.id == "down", "{e:?}");
}

#[test]
fn the_side_line_reads_and_what_it_cannot_mean_is_said() {
    let t = kept("03-flange-two-sides");
    let d = read(&t).unwrap();
    assert_eq!(read(&write(&d)).unwrap(), d);
    let full = t.replace("side back down=[extrude cap_end 0 0] zero=[0 0 0]", "side back up=[0 0 -1] zero=[0 0 0] x=[0 1 0] under=2");
    let d = read(&full).unwrap();
    assert!(write(&d).contains("side back up=[0 0 -1] zero=[0 0 0] x=[0 1 0] under=2"));
    assert_eq!(replay(&d, d.tol).later[0].setup.under, 2.0);
    let line = |to: &str| t.replace("side back down=[extrude cap_end 0 0] zero=[0 0 0]", to);
    let read_no = |to: &str| read(&line(to)).expect_err("refused").what;
    assert!(matches!(read_no("side back zero=[0 0 0]"), What::SideKeys(_)));
    assert!(matches!(read_no("side back down=[extrude cap_end 0 0] up=[0 0 1] zero=[0 0 0]"), What::SideKeys(_)));
    assert_eq!(read_no("side back up=[0 0 -1]"), What::MissingKey("zero"));
    assert!(matches!(read_no("side back up=[0 0 -1] zero=[0 0 0]\nsetup under=2"), What::SideKeys(_)));
    let said = |t: &str| {
        let d = read(t).unwrap_or_else(|e| panic!("{e:?}"));
        let r = replay(&d, d.tol);
        assert!(r.program.is_some(), "the first side stands");
        r.failures.first().expect("refused").fault.words()
    };
    assert!(said(&line("side back down=[swept extrude rim] zero=[0 0 0]")).contains("is not flat, and a part is set down or set against a flat face"));
    assert!(said(&line("side back up=[0 0 -1] zero=[0 0 0] x=[0 0 1]")).starts_with("x= is the way of the design that lies along the machine's X"));
    assert!(said(&line("side back up=[0 0 0] zero=[0 0 0]")).starts_with("up= is the way of the design that points up on this side"));
    assert!(said(&line("side back up=[0 0 -1] zero=[0 0 0] stop=[extrude cap_end 0 0]")).contains("does not stand square to the machine's X or Y"));
    // Set down the same way up as before, the seats still open downwards.
    assert!(said(&line("side back up=[0 0 1] zero=[0 0 0]")).contains("does not open upwards"));
    let i = t.find("pocket seats").unwrap();
    assert!(said(&t[..i]).starts_with("nothing is cut on this side"));
    // A part that would hang: the face is flat, and some of it reaches lower.
    let s = kept("03-shaft-and-keyway").replace("side bench up=[0 0 1] zero=[0 0 12]", "side bench down=[swept revolve l4] zero=[0 0 12]");
    assert!(said(&s).starts_with("the part cannot stand on [swept revolve l4]: some of it reaches 30 mm lower"), "{}", said(&s));
    // The face against the stop, and which side of the machine that is on.
    let d = read(&kept("03-shaft-and-keyway").replace("zero=[0 0 12]", "zero=[0 0 12] x=[-1 0 0] stop=[swept revolve l2]")).unwrap();
    assert!(write(&d).contains("zero=[0 0 12] x=[-1 0 0] stop=[swept revolve l2]"));
    let r = replay(&d, d.tol);
    assert_eq!(r.later[0].said, "lying with the drawing's z upwards, the machine's X running against the drawing's x and its Y against the drawing's y, the face [swept revolve l2] against the stop on the low side of X, zero at the drawing's 0 0 12; from there the part reaches X -80 to 0, Y -12 to 12, Z -24 to 0 mm");
    // A lathe as the later side.
    let lathe = &kept("03-shaft-and-keyway");
    let (a, b) = (lathe.find("machine lathe").unwrap(), lathe.find("side bench").unwrap());
    let lathe = format!("{}side again up=[0 0 1] zero=[0 0 12]\n{}", &lathe[..b], lathe[a..b].replace("machine lathe", "machine other").replace("turn steps", "turn more").lines().filter(|l| !l.starts_with("stock") && !l.starts_with("setup")).map(|l| format!("{l}\n")).collect::<String>());
    assert!(said(&lathe).starts_with("only a mill cuts a part again from another side here"), "{}", said(&lathe));
    // Two machines on one side.
    let two = kept("03-shaft-and-keyway").replace("machine mill name", "machine m1 name=\"m\" kind=mill3 kinematics=cartesian units=mm envelope=[[0 0 0] [1 1 1]] safe_z=1 power=spindle power_max=1 ask_above=1\nmachine mill name");
    assert_eq!(read(&two).expect_err("two").what, What::SecondMachine);
}
