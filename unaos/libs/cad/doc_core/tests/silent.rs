// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! EDIT-SIDE-BRANCH (LEDGER SR1654): no statement does nothing in silence. An edit (fillet, chamfer, shell) whose `on=`
//! names its body as it was is refused with the statement to write, whatever changed the body since; a cut, join, common,
//! boolean or joined mirror that leaves its body exactly as it was is refused with the reason; each holds its body, so no
//! part is drawn or exported without it. References: the 40 x 30 x 10 plate, V = 12000; an r 3 round along L takes
//! (1 - pi / 4) 9 L, a 2 x 2 chamfer 2 L; a 5 mm bore pi 6.25 10; a 1 mm shell open on top leaves 12000 - 38 28 9.

use brep_core::volume;
use doc_core::{Cons, Doc, Fault, Replay, Stmt, read, replay};
use std::f64::consts::PI;

const PIN: f64 = 1e-13;

fn rect(s: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    let p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    let mut t = format!("sketch {s} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\n");
    (0..4).for_each(|i| t += &format!("point {s}p{i} sketch={s} x={} y={}\n", p[i].0, p[i].1));
    (0..4).for_each(|i| t += &format!("line {s}l{i} sketch={s} a={s}p{i} b={s}p{}\n", (i + 1) % 4));
    t
}

fn disc(s: &str, z: f64, x: f64, y: f64, r: f64) -> String {
    format!("sketch {s} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {s}c sketch={s} x={x} y={y}\ncircle {s}l0 sketch={s} centre={s}c r={r}\n")
}

fn ex(id: &str, s: &str, len: f64, tail: &str) -> String {
    format!("extrude {id} sketch={s} outer={s}l0 dir=[0 0 1] length={len}{tail}\n")
}

fn plate() -> String {
    format!("vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}", rect("a", 0.0, 0.0, 0.0, 40.0, 30.0), ex("pl", "a", 10.0, ""))
}

/// The upright edge between walls i and i + 1.
fn edge(i: usize) -> String {
    format!("[edge [swept extrude al{i}] [swept extrude al{}]]", (i + 1) % 4)
}

fn run(t: &str) -> (Doc, Replay) {
    let d = read(t).unwrap_or_else(|e| panic!("{e}\n{t}"));
    let r = replay(&d, d.tol);
    (d, r)
}

const TOP: &str = "[extrude cap_end 0 0]";

/// (what changed the body, the body's volume then, the id it stands at)
fn changes() -> Vec<(String, f64, &'static str)> {
    let hole = |x: f64| format!("hole h on=pl face={TOP} at=[{x} 15] d=5 depth=thru\n");
    let bore = PI * 62.5;
    vec![
        (format!("fillet f on=pl edges=[{}] r=3\n", edge(0)), 12000.0 - (4.0 - PI) * 22.5, "f"),
        (format!("chamfer c on=pl edges=[{}] d1=2 d2=2\n", edge(0)), 12000.0 - 20.0, "c"),
        (disc("b", 0.0, 20.0, 15.0, 2.5) + &ex("cu", "b", 10.0, " as=cut into=pl"), 12000.0 - bore, "cu"),
        (hole(20.0), 12000.0 - bore, "h"),
        (hole(10.0) + "pattern p of=h kind=linear dir=[1 0 0] spacing=10 count=3\n", 12000.0 - 3.0 * bore, "p"),
        ("mirror m of=pl plane_o=[0 0 0] plane_n=[1 0 0] as=join\n".into(), 24000.0, "m"),
        (rect("b", 0.0, -20.0, 10.0, 5.0, 20.0) + &ex("q", "b", 10.0, "") + "boolean u op=union a=pl b=q\n", 14000.0, "u"),
        (rect("b", 0.0, -20.0, 10.0, 5.0, 20.0) + &ex("q", "b", 10.0, "") + "boolean u op=union a=q b=pl\n", 14000.0, "u"),
    ]
}

/// Every edit after every change: `on=pl` is refused at its own line, by the name of the statement the body stands at, the
/// body held; written as the sentence says, it builds to its closed form.
#[test]
fn an_edit_on_the_body_as_it_was_is_refused_and_its_sentence_cures_it() {
    for (change, v, now) in changes() {
        for (edit, takes) in [
            (format!("fillet e on=pl edges=[{}] r=3\n", edge(1)), (4.0 - PI) * 22.5),
            (format!("chamfer e on=pl edges=[{}] d1=2 d2=2\n", edge(1)), 20.0),
        ] {
            let t = plate() + &change + &edit;
            let (d, r) = run(&t);
            assert_eq!(r.failures.len(), 1, "{t}{:?}", r.failures);
            let f = &r.failures[0];
            assert_eq!((f.line, f.id.as_str()), (d.line(d.stmts.len() - 1), "e"));
            assert_eq!(f.fault, Fault::EditPast { on: "pl".into(), now: now.into() });
            assert!(f.to_string().ends_with(&format!("write on={now}")), "{f}");
            assert!(r.bodies.is_empty(), "a part is not drawn without its edit: {t}");
            // A word of a boolean's second body carries its operand (SR1631 peels only the first).
            let cured = t.replace(" e on=pl", &format!(" e on={now}"));
            let cured = if t.contains("b=pl") { cured.replace(&edge(1), "[edge [operand 1 [swept extrude al1]] [operand 1 [swept extrude al2]]]") } else { cured };
            let (_, r) = run(&cured);
            assert!(r.failures.is_empty(), "{t}{:?}", r.failures);
            assert_eq!((r.bodies.len(), r.bodies[0].at.as_str()), (1, "e"));
            let got = volume(&r.bodies[0].brep).unwrap();
            assert!(((got - (v - takes)) / v).abs() <= PIN, "{t}: {got} against {}", v - takes);
        }
    }
}

#[test]
fn a_shell_on_the_body_as_it_was_and_an_edit_on_that_are_refused() {
    let top = rect("b", 10.0, 0.0, 0.0, 40.0, 30.0) + &ex("j", "b", 2.0, " as=join into=pl");
    let t = plate() + &top + &format!("shell s on=pl t=1 open=[operand 1 {TOP}]\nfillet e on=s edges=[{}] r=0.5\n", edge(0));
    let (_, r) = run(&t);
    assert_eq!(r.failures.iter().map(|f| f.fault.clone()).collect::<Vec<_>>(), [Fault::EditPast { on: "pl".into(), now: "j".into() }, Fault::Upstream("s".into())]);
    let (_, r) = run(&(plate() + &top + &format!("shell s on=j t=1 open=[operand 1 {TOP}]\n")));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert!((volume(&r.bodies[0].brep).unwrap() - (14400.0 - 38.0 * 28.0 * 11.0)).abs() <= 1e-9);
}

/// An edit on a body a failed statement holds waits on that statement (it was made on the solid before it, unsaid).
#[test]
fn an_edit_on_a_held_body_waits_on_what_holds_it() {
    let (_, r) = run(&(plate() + &format!("hole h on=pl face={TOP} at=[200 15] d=5 depth=thru\nfillet e on=pl edges=[{}] r=3\n", edge(0))));
    assert!(matches!(r.failures[0].fault, Fault::Hole(_)));
    assert_eq!((r.failures.len(), &r.failures[1].fault), (2, &Fault::Upstream("h".into())));
}

/// A combine that changes nothing, of every kind, with the reason it says. A body it opens or eats is held.
#[test]
fn a_statement_that_changes_nothing_is_refused_with_the_reason() {
    let far = "the shape taken away does not reach into pl";
    let cases = [
        (disc("b", 0.0, 200.0, 15.0, 4.0) + &ex("x", "b", 10.0, " as=cut into=pl"), far),
        (rect("b", 0.0, 40.0, 0.0, 50.0, 30.0) + &ex("x", "b", 10.0, " as=cut into=pl"), far),
        (disc("b", 0.0, 20.0, 15.0, 4.0) + &ex("x", "b", 5.0, " as=join into=pl"), "all of the added shape is already inside pl"),
        (disc("b", 2.0, 20.0, 15.0, 4.0) + &ex("x", "b", 5.0, " as=join into=pl"), "all of the added shape is already inside pl"),
        (rect("b", -5.0, -10.0, -10.0, 60.0, 60.0) + &ex("x", "b", 50.0, " as=common into=pl"), "all of pl lies inside the other shape"),
        (rect("b", 0.0, 100.0, 0.0, 110.0, 30.0) + &ex("q", "b", 10.0, "") + "boolean x op=difference a=pl b=q\n", far),
        (rect("b", 2.0, 10.0, 10.0, 20.0, 20.0) + &ex("q", "b", 5.0, "") + "boolean x op=union a=pl b=q\n", "all of the added shape is already inside pl"),
        (rect("b", 2.0, 10.0, 10.0, 20.0, 20.0) + &ex("q", "b", 5.0, "") + "boolean x op=union a=q b=pl\n", "all of the added shape is already inside pl"),
        (rect("b", 2.0, 10.0, 10.0, 20.0, 20.0) + &ex("q", "b", 5.0, "") + "boolean x op=intersection a=pl b=q\n", "all of q lies inside the other shape"),
        ("mirror x of=pl plane_o=[20 0 0] plane_n=[1 0 0] as=join\n".into(), "all of the added shape is already inside pl"),
    ];
    for (t, why) in cases {
        let (d, r) = run(&(plate() + &t));
        assert_eq!(r.failures.len(), 1, "{t}{:?}", r.failures);
        assert_eq!((r.failures[0].line, r.failures[0].id.as_str()), (d.line(d.stmts.len() - 1), "x"));
        assert!(matches!(r.failures[0].fault, Fault::NoEffect(_)) && r.failures[0].to_string().ends_with(why), "{t}{}", r.failures[0]);
        assert!(r.bodies.is_empty(), "{t}");
    }
}

/// What does change the body is not refused, however little of the second shape shows: a hole plugged flush, a closed void
/// filled exactly (no face of the filling is left), a boss cut off flush.
#[test]
fn a_change_that_leaves_no_new_wall_is_still_a_change() {
    let ball = |z: f64, r: f64, l: f64| disc("b", z, 20.0, 15.0, r) + &ex("x", "b", l, " as=cut into=pl");
    let void = rect("b", 2.0, 10.0, 10.0, 20.0, 20.0) + &ex("x", "b", 5.0, " as=cut into=pl");
    for (t, v) in [
        (ball(0.0, 4.0, 10.0) + &ex("y", "b", 10.0, " as=join into=pl"), 12000.0),
        (void.clone(), 11500.0),
        (void + &ex("y", "b", 5.0, " as=join into=pl"), 12000.0),
        (disc("b", 10.0, 20.0, 15.0, 4.0) + &ex("x", "b", 5.0, " as=join into=pl") + &ex("y", "b", 5.0, " as=cut into=pl"), 12000.0),
        ("mirror x of=pl plane_o=[30 0 0] plane_n=[1 0 0] as=join\n".into(), 18000.0),
    ] {
        let (_, r) = run(&(plate() + &t));
        assert!(r.failures.is_empty(), "{t}{:?}", r.failures);
        assert!((volume(&r.bodies[0].brep).unwrap() - v).abs() <= 1e-9, "{t}{:?}", volume(&r.bodies[0].brep));
    }
}

/// A Doc built in code can name a sketch that is not there (the reader refuses it): each kind says so at its line.
#[test]
fn a_statement_of_a_sketch_that_is_not_there_is_said() {
    let (d, _) = run(&plate());
    let s = |x: &str| x.to_string();
    for st in [
        Stmt::Point { id: s("x"), sketch: s("no"), at: [0.0, 0.0] },
        Stmt::Line { id: s("x"), sketch: s("no"), a: s("ap0"), b: s("ap1") },
        Stmt::Circle { id: s("x"), sketch: s("no"), centre: s("ap0"), r: 1.0 },
        Stmt::Constraint { id: s("x"), sketch: s("no"), c: Cons::Horizontal(s("al0")) },
        Stmt::Extrude { id: s("x"), sketch: s("no"), outer: s("al0"), dir: [0.0, 0.0, 1.0], length: 1.0, taper: None },
        Stmt::Sweep { id: s("x"), sketch: s("a"), outer: s("al0"), path: s("no") },
        Stmt::Combined { feature: Box::new(Stmt::Extrude { id: s("x"), sketch: s("no"), outer: s("al0"), dir: [0.0, 0.0, 1.0], length: 1.0, taper: None }), op: brep_core::Op::Union, into: s("pl") },
    ] {
        let mut d = d.clone();
        d.stmts.push(st);
        let r = replay(&d, d.tol);
        assert_eq!(r.failures.iter().map(|f| (f.id.as_str(), f.fault.clone())).collect::<Vec<_>>(), [("x", Fault::Upstream(s("no")))]);
    }
}
