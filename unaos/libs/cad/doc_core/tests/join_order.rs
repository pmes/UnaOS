// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! JOIN-ORDER (LEDGER SR1992): a join refused because it hangs in the air says which line to move where a later one would have held it, and the move does build.

use doc_core::order::said;
use doc_core::{Replay, read, replay, write};

fn drawn(sub: &str) -> String {
    std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/{sub}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn go(t: &str) -> Replay {
    let d = read(t).unwrap_or_else(|e| panic!("{e}"));
    replay(&d, d.tol)
}
/// What a person reads of the first failure, how often it asked, and the document as it was after.
fn read_of(t: &str, watch: &mut dyn FnMut(f64) -> bool) -> (String, usize) {
    let d = read(t).unwrap_or_else(|e| panic!("{e}"));
    let (r, was, mut asked) = (replay(&d, d.tol), write(&d), 0);
    let s = said(&d, r.failures.first().expect("it builds"), &mut |f| { asked += 1; watch(f) });
    assert_eq!(write(&d), was, "the document is byte for byte what it was");
    let after = replay(&d, d.tol);
    assert_eq!(after.failures, r.failures);
    assert_eq!(after.bodies.len(), r.bodies.len());
    (s, asked)
}
/// Line `a` of the text put below its line `b`; as far as there, if `cut`.
fn moved(t: &str, a: usize, b: usize, cut: bool) -> String {
    let mut l: Vec<&str> = t.lines().collect();
    let x = l.remove(a - 1);
    l.insert(b - 1, x);
    l.truncate(if cut { b } else { l.len() });
    l.join("\n") + "\n"
}

/// The connecting rod as drawn: its small eye on line 9, the web that reaches it on line 19.
#[test]
fn the_connecting_rod_as_drawn() {
    let t = drawn("vugcross/drawn/06-connecting-rod.vug.txt");
    let clock = std::time::Instant::now();
    let (s, asked) = read_of(&t, &mut |_| true);
    println!("{s}\n{asked} tried, {:.3} s with three replays of the whole", clock.elapsed().as_secs_f64());
    assert_eq!(s, "line 9, small: it does not touch rod yet, so the body would be in 2 pieces; line 19, web, reaches both: move line 9 to below line 19");
    // The move in the text builds that far, in one piece.
    let r = go(&moved(&t, 9, 19, true));
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    assert_eq!((r.bodies.len(), r.bodies[0].brep.solids.len()), (1, 1));
    // Told to stop, it says what it said before.
    assert_eq!(read_of(&t, &mut |_| false), ("line 9, small: the body would be in 2 pieces, and a body is one piece; change it so that it holds together".to_string(), 1));
}

fn block(id: &str, x: [f64; 2], how: &str) -> String {
    let mut t = format!("sketch s{id} o=[0 0 0] z=[0 0 1] x=[1 0 0]\n");
    let q = [(x[0], 0.0), (x[1], 0.0), (x[1], 10.0), (x[0], 10.0)];
    for (i, (a, b)) in q.iter().enumerate() {
        t += &format!("point {id}p{i} sketch=s{id} x={a} y={b}\n");
    }
    for i in 0..4 {
        t += &format!("line {id}l{i} sketch=s{id} a={id}p{i} b={id}p{}\n", (i + 1) % 4);
    }
    t + &format!("extrude {id} sketch=s{id} outer={id}l0 dir=[0 0 1] length=10{how}\n")
}
const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// The nearest of two that would do is named; one that does not reach is passed over; where what lies between reads the part, or none reaches, it is said as before.
#[test]
fn which_line_is_named() {
    let far = format!("{HEAD}{}{}", block("a", [0.0, 20.0], ""), block("far", [50.0, 60.0], " as=join into=a"));
    let j = |id: &str, x: [f64; 2]| block(id, x, " as=join into=a");
    // Lines: 1 the head, 2 to 11 a, 12 to 21 far, then ten a block.
    let (s, n) = read_of(&format!("{far}{}{}{}", j("short", [15.0, 30.0]), j("bridge", [15.0, 55.0]), j("other", [-5.0, 52.0])), &mut |_| true);
    assert_eq!((s.as_str(), n), ("line 21, far: it does not touch a yet, so the body would be in 2 pieces; line 41, bridge, reaches both: move line 21 to below line 41", 2));
    let plain = "line 21, far: the body would be in 2 pieces, and a body is one piece; change it so that it holds together";
    assert_eq!(read_of(&format!("{far}{}", j("short", [15.0, 30.0])), &mut |_| true), (plain.to_string(), 1));
    assert_eq!(read_of(&far, &mut |_| true), (plain.to_string(), 0));
    // Two steps of one way: neither alone reaches, both are there by the second.
    let (s, _) = read_of(&format!("{far}{}{}", j("one", [15.0, 35.0]), j("two", [30.0, 55.0])), &mut |_| true);
    assert!(s.ends_with("line 41, two, reaches both: move line 21 to below line 41"), "{s}");
    // Something between is made on the far part's own word.
    let used = format!("{far}chamfer ease on=far edges=[[edge [swept extrude farl1] [swept extrude farl2]]] d1=1 d2=1\n{}", j("bridge", [15.0, 55.0]));
    assert_eq!(read_of(&used, &mut |_| true), (plain.to_string(), 0));
    // A cut that parts the body is not a join: said as before.
    let cut = format!("{HEAD}{}{}{}", block("a", [0.0, 20.0], ""), block("slot", [8.0, 12.0], " as=cut into=a").replace("y=10", "y=11").replace("y=0", "y=-1"), j("bridge", [5.0, 15.0]));
    let (s, n) = read_of(&cut, &mut |_| true);
    assert!(n == 0 && s.ends_with("a body is one piece; change it so that it holds together"), "{s}");
}

/// No more than eight are tried, the nearest eight.
#[test]
fn eight_at_most() {
    let mut t = format!("{HEAD}{}{}", block("a", [0.0, 20.0], ""), block("far", [50.0, 60.0], " as=join into=a"));
    for k in 0..8 {
        t += &block(&format!("b{k}"), [19.0 - k as f64, 21.0 + k as f64], " as=join into=a");
    }
    t += &block("bridge", [15.0, 55.0], " as=join into=a");
    let clock = std::time::Instant::now();
    let (s, n) = read_of(&t, &mut |_| true);
    println!("{n} tried, {:.3} s", clock.elapsed().as_secs_f64());
    assert!(n == 8 && s.ends_with("change it so that it holds together"), "{n} {s}");
}

/// What the rod says after the move: its later lines were written for the order drawn, and stop further down for a reason of their own.
#[test]
fn past_the_move() {
    let t = drawn("vugcross/drawn/06-connecting-rod.vug.txt");
    let r = go(&moved(&t, 9, 19, false));
    let f = r.failures.first().map(|f| f.to_string());
    println!("{f:?}");
    assert!(r.failures.iter().all(|f| f.line > 19));
}
