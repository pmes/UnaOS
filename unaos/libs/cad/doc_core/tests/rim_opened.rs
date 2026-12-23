// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! RIM-OPENED (LEDGER SR1752) in the document: an edge eased last, after a keyway, a flat or grooves have cut it into pieces, against the
//! same document with the easing first; what one word names of it; what is said.

use brep_core::{Tol, validate, volume};
use doc_core::{Replay, edge_word, read, replay};
use std::f64::consts::PI;

const SHAFT: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p sketch=s1 x=0 y=0\ncircle c sketch=s1 centre=p r=10\nextrude b sketch=s1 outer=c dir=[0 0 1] length=50\n";
const RIM: &str = "[edge [extrude cap_end 0 0] [swept extrude c]]";

/// A box x0..x1 by y -w..w, from z up 30, as `as=<op> into=b`.
fn block(id: &str, x: (f64, f64), w: f64, z: f64, op: &str) -> String {
    format!("sketch {id} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {id}0 sketch={id} x={0} y=-{w}\npoint {id}1 sketch={id} x={1} y=-{w}\npoint {id}2 sketch={id} x={1} y={w}\npoint {id}3 sketch={id} x={0} y={w}\nline {id}a sketch={id} a={id}0 b={id}1\nline {id}b sketch={id} a={id}1 b={id}2\nline {id}c sketch={id} a={id}2 b={id}3\nline {id}d sketch={id} a={id}3 b={id}0\nextrude {id}x sketch={id} outer={id}a dir=[0 0 1] length=30 as={op} into=b\n", x.0, x.1)
}
fn run(text: &str) -> Replay {
    let d = read(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    replay(&d, d.tol)
}
fn vol(text: &str) -> f64 {
    let r = run(text);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    validate(&r.bodies[0].brep, Tol::DEFAULT).unwrap();
    volume(&r.bodies[0].brep).unwrap()
}

#[test]
fn eased_last_is_eased_first() {
    let (one, two) = (block("k", (6.0, 12.0), 3.0, 30.0, "cut"), block("m", (-12.0, -7.0), 2.0, 30.0, "cut"));
    for cuts in [one.clone(), format!("{one}{two}")] {
        let on = if cuts == one { "kx" } else { "mx" };
        for (verb, size) in [("fillet", "r=2"), ("chamfer", "d1=2 d2=3")] {
            let last = vol(&format!("{SHAFT}{cuts}{verb} e on={on} edges=[{RIM}] {size}\n"));
            let first = vol(&format!("{SHAFT}{verb} e on=b edges=[{RIM}] {size}\n{cuts}"));
            assert!(((last - first) / first).abs() < 1e-13, "{verb}: {last} {first}");
        }
    }
}

/// One arc's word, or the word of them all: the rim, and a sentence that says so.
#[test]
fn the_word_of_a_rim_is_all_of_it_and_it_is_said() {
    let cuts = format!("{}{}", block("k", (6.0, 12.0), 3.0, 30.0, "cut"), block("m", (-12.0, -7.0), 2.0, 30.0, "cut"));
    let whole = format!("{SHAFT}{cuts}fillet e on=mx edges=[{RIM}] r=2\n");
    let d = read(&whole).unwrap();
    let r = replay(&d, d.tol);
    let line = d.line(d.stmts.len() - 1);
    assert_eq!(r.notes, [(line, "e".to_string(), "that round edge is in 2 pieces, cut by what crosses it; all 2 are rounded".to_string())]);
    // One arc by a word of its own, with its ends: the rim all the same, and the same sentence.
    let cut = &r.solids.iter().rev().find(|s| s.id == "mx").unwrap().brep;
    let mut asked = 0;
    for e in 0..cut.edges.len() as u32 {
        if brep_core::rim_of(cut, cut.edges[e as usize].id, d.tol).len() < 2 {
            assert_eq!(cut.rim_ref(e, d.tol), None);
            continue;
        }
        // The shaft's end; a keyway's own end, whose arc the shaft's seam parts, is a rim too.
        if cut.vertices[cut.edges[e as usize].v[0] as usize].p.z != 50.0 {
            continue;
        }
        let word = edge_word(&d, &cut.rim_ref(e, d.tol).unwrap()).unwrap();
        assert_eq!(word, RIM.replace("[extrude cap_end 0 0]", "[operand 0 [operand 0 [extrude cap_end 0 0]]]").replace("[swept extrude c]", "[operand 0 [operand 0 [swept extrude c]]]"), "the screen writes the rim's word");
        for w in [Some(word), cut.edge_ref(e).ok().and_then(|r| edge_word(&d, &r))].into_iter().flatten() {
            asked += 1;
            let one = run(&whole.replace(RIM, &w));
            assert!(one.failures.is_empty(), "{w}: {}", one.failures[0]);
            assert_eq!(one.notes, r.notes, "{w}");
            assert_eq!(volume(&one.bodies[0].brep).unwrap(), volume(&r.bodies[0].brep).unwrap());
        }
    }
    assert_eq!(asked, 4, "two arcs, by the rim's word and by their own");
    // A whole rim has nothing to say.
    assert!(run(&format!("{SHAFT}fillet e on=b edges=[{RIM}] r=2\n")).notes.is_empty());
}

#[test]
fn what_stands_in_the_way_is_said_by_its_word() {
    let fin = format!("{SHAFT}{}fillet e on=nx edges=[{RIM}] r=2\n", block("n", (5.0, 14.0), 1.5, 25.0, "join"));
    let r = run(&fin);
    let said = r.failures[0].to_string();
    assert!(said.contains(": InTheWay: something stands in the way of that rounding or chamfer: metal that stands proud across the rim"), "{said}");
    assert!(said.ends_with("; it is there: [operand 1 [swept extrude na]]") || said.ends_with("; it is there: [operand 1 [swept extrude nc]]"), "{said}");
    assert!((volume(&run(SHAFT).bodies[0].brep).unwrap() - 5000.0 * PI).abs() < 1e-9);
}
