// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-THREAD-CUT (LEDGER SR1968): the thread a drawing names, cut on a lathe pass by pass. The passes are read back from the program's text.

use doc_core::make::{MakeFault, check_make, limits};
use doc_core::{Replay, read, replay, write};
use make_core::gcode::{self, Dialect};
use make_core::{Checked, Move, Refusal, Spin, Vec3};

fn kept(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugmake2/parts/{name}.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document")
}

fn go(t: &str) -> (Replay, Result<Checked, MakeFault>) {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| (&f.id, f.fault.words())).collect::<Vec<_>>());
    let c = check_make(&d, &r, &limits(1 << 36));
    (r, c)
}

fn swap(t: &str, a: &str, b: &str) -> String {
    assert_eq!(t.matches(a).count(), 1, "{a}");
    t.replace(a, b)
}

fn refused(t: &str) -> String {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}"));
    let r = replay(&d, d.tol);
    r.failures.first().unwrap_or_else(|| panic!("not refused")).fault.words()
}

/// M12 by 1.75 for 20 on a stud, from the chamfered end: by the text a controller would read, pass by pass.
#[test]
fn the_passes_are_one_thread_s() {
    let t = kept("05-threaded-stud");
    let (r, c) = go(&t);
    let c = c.unwrap_or_else(|e| panic!("{}: {}", e.id, e.words()));
    let g = gcode::write(r.program.as_ref().unwrap(), Dialect::LinuxCnc).unwrap();
    // What the spindle must do is the first thing under the controller's own first line.
    let l: Vec<&str> = g.lines().collect();
    let first = l[1];
    assert!(l[0].starts_with("G21 G90 G18") && first.starts_with("(THREAD: the spindle must be synchronised with the Z axis"), "{:?}", &l[..3]);
    let l: Vec<&str> = l.into_iter().filter(|l| !l.starts_with('(')).collect();
    assert!(g.contains("(the spindle must turn at 500 a minute through every pass"));
    // The text's own figures: X, Z and K of every synchronised line, and the fast lines before them.
    let word = |l: &str, c: char| l.split_whitespace().find_map(|w| w.strip_prefix(c)).map(|w| w.parse::<f64>().unwrap());
    let (mut at, mut passes, mut speed, mut speeds) = ((0.0, 0.0), Vec::new(), 0.0, Vec::new());
    let mut k = 0;
    while k < l.len() {
        if let Some(s) = word(l[k], 'S') {
            speed = s;
        }
        if l[k].starts_with("G33") {
            // Along the thread, then out of it, still in step; the next is fast, and starts out of the metal.
            assert!(l[k + 1].starts_with("G33") && l[k + 2].starts_with("G0"), "{}", l[k + 1]);
            let q = |i: usize| (word(l[i], 'X').unwrap(), word(l[i], 'Z').unwrap());
            assert_eq!((word(l[k], 'K'), word(l[k + 1], 'K')), (Some(1.75), Some(1.75)));
            passes.push((at, q(k), q(k + 1), q(k + 2)));
            speeds.push(speed);
            k += 2;
        }
        if let (Some(x), Some(z)) = (word(l[k], 'X'), word(l[k], 'Z')) {
            at = (x, z);
        }
        k += 1;
    }
    // 0.6134 of 1.75 deep at 0.25 the deepest: 19 passes.
    assert_eq!(passes.len(), 19);
    assert!(speeds.iter().all(|s| *s == 500.0));
    let (mut was, mut sum) = (6.0, 0.0);
    for (from, on, up, out) in &passes {
        assert!(from.1 == 3.8 && from.0 == on.0, "every pass starts 5 ahead of the thread, which begins past the chamfer: {from:?}");
        assert!(on.1 == -21.2 && up.1 == -23.2 && up.0 > 6.0 && out.1 == up.1 && out.0 > 11.0, "{on:?} {up:?} {out:?}");
        let bite = was - on.0;
        assert!(bite > 0.0 && bite <= 0.2501, "{bite}");
        sum += bite;
        was = on.0;
    }
    println!("MEASURED {} passes, {sum:.4} deep in all, the first {:.4}, the last {:.4}", passes.len(), 6.0 - passes[0].1.0, passes[17].1.0 - passes[18].1.0);
    assert!((sum - 0.6134 * 1.75).abs() < 2e-4, "{sum}");
    // The text reads back as the program; another controller has no word for it.
    let back = gcode::read(&g, Dialect::LinuxCnc).unwrap();
    assert_eq!(back.moves.iter().filter(|m| matches!(m, Move::Thread { pitch, .. } if *pitch == 1.75)).count(), 38);
    assert_eq!(gcode::write(&back, Dialect::LinuxCnc).unwrap(), g);
    for d in [Dialect::Grbl { laser: false }, Dialect::Marlin] {
        assert!(matches!(gcode::write(r.program.as_ref().unwrap(), d), Err(Refusal::Unsayable { .. })));
    }
    // What is not known of it is said, the figure's source too; the operations' own moves are still theirs.
    assert!(c.unchecked()[0].starts_with("the thread itself is not cut here") && c.unchecked()[0].contains("0.6134") && c.unchecked()[1].contains("encoder"));
    assert!(r.notes.iter().any(|n| n.1 == "screw" && n.2.contains("1.0734 mm deep, 0.6134 of its pitch: a figure recalled")), "{:?}", r.notes);
    let p = r.program.as_ref().unwrap();
    let o = r.op_moves.iter().find(|o| o.id == "screw").unwrap();
    assert_eq!(p.moves[o.from..o.to].iter().filter(|m| matches!(m, Move::Thread { .. })).count(), 38);
    assert!(matches!(p.moves[o.to - 1], Move::Spindle(Spin::Off)));
    assert_eq!(write(&read(&t).unwrap()), t);
}

#[test]
fn what_would_spoil_a_thread_is_refused_with_its_figures() {
    let t = kept("05-threaded-stud");
    let no = |a: &str, b: &str| refused(&swap(&t, a, b));
    assert_eq!(no("in=5 ", "in=4 "), "in= gives the tool 4 mm ahead of the thread, and it needs 4.8 mm to come up to speed clear of the bar; make in= larger, or turn slower");
    // At 1700 turns the axis needs 49.6^2 / 1000 mm to come up to 49.6 mm a second, and as much again to be sure.
    assert!(no("in=5 out=2 tool=5 rpm=500", "in=4.9 out=2 tool=5 rpm=1700").contains("and it needs 4.92 mm"), "{}", no("in=5 out=2 tool=5 rpm=500", "in=4.9 out=2 tool=5 rpm=1700"));
    assert_eq!(no("tool=5 rpm=500", "tool=5 rpm=2000"), "at 2000 turns a minute this pitch is faster than the machine moves along the bar; turn at 1714 or slower");
    assert_eq!(no("out=2 ", "out=1 "), "out= gives the tool 1 mm past the thread to come out of the metal in, and it needs a pitch, 1.75 mm; make out= larger");
    // The shoulder is 30 from the end and the thread, longer, ends 28.2 from it.
    assert_eq!(no("length=20", "length=27"), "past the thread's end there are 1.8 mm before the part gets thicker or ends, and the tool needs 3.5 mm to come out in; draw a relief there, make the thread shorter, or use a smaller out= or a narrower tool");
    assert_eq!(no("angle=60", "angle=55"), "an ISO metric thread's sides stand at 60 degrees and tool 5's point is 55; use one within 0.05 degrees of 60");
    assert_eq!(no("width=3 ", "width=1 "), "tool 5 is 1 mm wide, and this thread's groove is 1.24 mm at its full depth; use a wider one");
    assert!(no("in=5 out=2 tool=5", "in=5 out=2 tool=1").starts_with("that tool cuts no thread"));
    assert!(no("in=5 out=2 tool=5", "in=5 out=2 flip=yes tool=5").starts_with("the part is thicker than m12 between"));
    // A thread in a hole.
    let nut = kept("05-bushing").replace("machine lathe", "thread bolt on=bush face=[swept revolve l6] std=M20 class=6H\nmachine lathe");
    let nut = nut.replace("x=8 ", "x=8.7 ").replace("dc=14 ", "dc=13 ").lines().filter(|l| !l.starts_with("bore ")).map(|l| format!("{l}\n")).collect::<String>();
    let nut = format!("{}cut_thread in on=bolt in=5 out=2 tool=5 rpm=500\n", nut.replace("stock shape", "tool number=5 kind=threading angle=60 width=3 apmx=0.25\nstock shape"));
    assert_eq!(refused(&nut), "bolt is in a hole, and only a thread on the outside is cut here; tap it, by hand or on its own machine");
    // Before the shaft is turned down the bar is in the thread's way.
    let early = t.lines().filter(|l| !l.starts_with("turn ")).map(|l| format!("{l}\n")).collect::<String>();
    assert!(matches!(go(&early).1.unwrap_err().refusal, Refusal::CutTooDeep { tool: 5, .. } | Refusal::RapidCuts { tool: 5, .. }));
}

/// The program changed by hand after it was made: every change is refused by the check, not by the maker of the program.
#[test]
fn a_pass_that_is_not_the_thread_s_is_refused_by_the_check() {
    let t = kept("05-threaded-stud");
    let d = read(&t).unwrap();
    let good = replay(&d, d.tol);
    let spoilt = |f: &dyn Fn(&mut Vec<Move>, &[usize])| {
        let mut r = replay(&d, d.tol);
        let p = r.program.as_mut().unwrap();
        let on: Vec<usize> = (0..p.moves.len()).filter(|&i| matches!(p.moves[i], Move::Thread { .. })).collect();
        f(&mut p.moves, &on);
        check_make(&d, &r, &limits(1 << 36)).expect_err("spoilt").refusal
    };
    assert!(check_make(&d, &good, &limits(1 << 36)).is_ok());
    let set = |m: &mut Move, f: &dyn Fn(&mut Vec3)| match m { Move::Rapid { to } | Move::Linear { to, .. } | Move::Thread { to, .. } => f(to), _ => panic!("no place") };
    // The third pass from another place, at another pitch, at another speed.
    assert!(matches!(spoilt(&|m, on| set(&mut m[on[4] - 1], &|q| q.z += 0.5)), Refusal::ThreadOffIndex { .. }));
    assert!(matches!(spoilt(&|m, on| if let Move::Thread { pitch, .. } = &mut m[on[4]] { *pitch = 1.5 }), Refusal::ThreadOffIndex { .. }));
    assert!(matches!(spoilt(&|m, on| m.insert(on[4] - 1, Move::Spindle(Spin::Cw(450.0)))), Refusal::ThreadOffIndex { .. }));
    // Two passes left out: the next takes three at once.
    assert!(matches!(spoilt(&|m, on| { m.drain(on[0] - 1..on[4] - 1); }), Refusal::CutTooDeep { tool: 5, deep, .. } if deep > 0.4), "{:?}", spoilt(&|m, on| { m.drain(on[0] - 1..on[4] - 1); }));
    // The last deeper than the thread by a tenth.
    assert!(matches!(spoilt(&|m, on| for i in [on[36] - 1, on[36]] { set(&mut m[i], &|q| q.x -= 0.1) }), Refusal::Gouge { .. }));
    // Out fast with the tool still in the metal.
    assert!(matches!(spoilt(&|m, on| { m.remove(on[37]); }), Refusal::RapidIntoStock { .. }));
    assert!(matches!(spoilt(&|m, on| { m.remove(on[37]); set(&mut m[on[37]], &|q| q.z = -21.2); }), Refusal::RapidCuts { tool: 5, .. }));
    // On into the shoulder.
    assert!(matches!(spoilt(&|m, on| for i in [on[36], on[37], on[37] + 1] { set(&mut m[i], &|q| q.z -= 8.0) }), Refusal::Gouge { .. } | Refusal::CutTooDeep { .. }));
}
