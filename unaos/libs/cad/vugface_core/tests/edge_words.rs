// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! EDGE-TOOL-LETTERS (LEDGER SR1694): every letter the rounding tool says is drawn. The screen's font is capitals; the tool's words were
//! handed to it small, and most letters drew nothing. A frame with the tool's words is the frame without them and those words in capitals.

mod study_common;

use study_common::*;
use vugface_core::raster::{self, rgba};
use vugface_core::sketch::{ACTIVE, REFUSED};

fn block() -> F {
    open(&format!("{HEAD}{}extrude b sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n", rect("s1", 30.0, 20.0)))
}

/// Letters drawn by `raster::text`, all of them in the font.
fn say(fr: &mut raster::Frame, s: &str, x: f32, y: f32, col: [u8; 4]) {
    assert!(s.chars().all(raster::has_glyph), "{s}");
    raster::text(fr, s, x, y, col);
}

#[test]
fn every_letter_the_rounding_tool_says_is_drawn() {
    // Off the part: what to do.
    let mut f = block();
    f.hover(2.0, 2.0);
    let mut want = f.frame();
    assert!(f.key("f") && f.v.fillet.as_ref().is_some_and(|t| t.edge.is_none()));
    say(&mut want, "PICK AN EDGE", 6.0, 20.0, rgba(ACTIVE));
    assert!(f.frame().rgba == want.rgba, "PICK AN EDGE");
    // On the top's front edge: the letter before the figure, for a round and for a chamfer.
    let mid = [15.0, 0.0, 10.0];
    for (key, letter) in [("f", "R=12"), ("F", "D=12")] {
        let mut f = block();
        let (x, y) = f.v.project_f64(mid).expect("in view");
        f.hover(x, y + 1.0);
        assert!(f.key(key) && f.v.fillet.as_ref().is_some_and(|t| t.edge.is_some()), "{key}");
        let mut want = f.frame(); // "R=" is there already; drawn again it is the same dots
        f.typed("12");
        let (x, y) = (x as f32, y as f32);
        say(&mut want, letter, x + 6.0, y - 14.0, rgba(ACTIVE));
        assert!(f.frame().rgba == want.rgba, "{letter}");
        // Too large: the document's sentence, from the top left, and its place marked.
        let mut want = f.frame();
        f.key("Return");
        say(&mut want, "!", x + 6.0, y + 4.0, rgba(REFUSED));
        say(&mut want, "THE ROUNDING OR CHAMFER RUNS INTO ANOTHER EDGE THERE", 6.0, 36.0, rgba(REFUSED));
        say(&mut want, "KEEP IT UNDER 10 MM", 6.0, 50.0, rgba(REFUSED));
        assert!(f.frame().rgba == want.rgba, "{:?}", f.v.fillet.as_ref().and_then(|t| t.note.clone()));
    }
}

/// DEBUG-NAMES (LEDGER SR1758): the screen's letters are capitals and a few signs, drawn dot by dot: every one that a refusal's sentence holds (the
/// string literals of the sayer's own file) is among them, or a person reads a gap.
#[test]
fn every_letter_a_refusal_holds_is_drawn() {
    let src = include_str!("../../doc_core/src/words.rs");
    let mut missing: Vec<char> = Vec::new();
    for l in src.lines().filter(|l| !l.trim_start().starts_with("//")) {
        let (mut inside, mut hole, mut it) = (false, false, l.chars().peekable());
        while let Some(c) = it.next() {
            match c {
                '"' => inside = !inside,
                '{' if inside && it.peek() != Some(&'.') => hole = true,
                '}' if inside && hole => hole = false,
                _ if inside && !hole => {
                    let c = if c == '\\' { it.next().unwrap() } else { c };
                    let up = c.to_ascii_uppercase();
                    if up != ' ' && !raster::has_glyph(up) && !missing.contains(&up) {
                        missing.push(up);
                    }
                }
                _ => {}
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}

/// SEAM-SPLIT-RIM (LEDGER SR1931), ROOT-ON-BALL (SR1932): the rim of a neck on a ball, parted by the ball's own seam, one piece pointed at: the statement names
/// the whole edge, all of it is rounded, nothing is said of a number, and the document read back is the body on the screen.
#[test]
fn one_piece_of_a_seam_split_rim_is_the_rim() {
    let ball = "sketch s o=[0 0 0] z=[0 -1 0] x=[1 0 0]\npoint o sketch=s x=0 y=0\npoint a sketch=s x=-12 y=0\npoint b sketch=s x=-12 y=16\npoint c sketch=s x=12 y=16\npoint d sketch=s x=12 y=0\nline l0 sketch=s a=d b=c\n\
                arc l1 sketch=s centre=o r=20 start=0.9272952180016122 end=2.214297435588181\nline l2 sketch=s a=b b=a\nline l3 sketch=s a=a b=d\nrevolve ball sketch=s outer=l0 axis_o=[0 0] axis_d=[1 0] angle=6.283185307179586\n\
                sketch n o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint m sketch=n x=0 y=0\ncircle k sketch=n centre=m r=6\nextrude neck sketch=n outer=k dir=[0 0 1] length=30 as=join into=ball\n";
    let mut f = open(&format!("{HEAD}{ball}"));
    let rim = |b: &brep_core::Brep| b.edges.iter().filter(|e| matches!(&e.curve, brep_core::Curve::Circle { f, r } if (r - 6.0).abs() < 1e-9 && (f.o.z - 364f64.sqrt()).abs() < 1e-6)).count();
    assert!(rim(&f.v.design.body.as_ref().unwrap().breps[0]) > 1, "in pieces");
    // On the rim at 45 degrees round, 364^(1/2) up.
    let p = 6.0 * core::f64::consts::FRAC_1_SQRT_2;
    let (x, y) = [[p, -p], [-p, -p], [p, p], [-p, p]].iter().find_map(|q| {
        let at = f.v.project_f64([q[0], q[1], 364f64.sqrt()])?;
        f.hover(at.0, at.1);
        let hit = f.key("f") && f.v.fillet.as_ref().is_some_and(|t| t.edge.is_some());
        f.key("Escape");
        hit.then_some(at)
    }).expect("a place of the rim in view");
    f.hover(x, y);
    f.key("f");
    f.typed("2");
    f.key("Return");
    assert!(f.v.fillet.is_none(), "{:?}", f.v.fillet.as_ref().and_then(|t| t.note.clone()));
    assert_eq!(f.v.design.journal.note.as_deref(), None);
    let text = doc_core::write(&f.v.design.journal.doc);
    let last = text.lines().last().unwrap();
    println!("{last}");
    assert!(last.starts_with("fillet f0 on=neck edges=[[edge [") && last.ends_with("] r=2") && !last.contains("vertex"), "{last}");
    let b = &f.v.design.body.as_ref().unwrap().breps[0];
    assert_eq!(rim(b), 0, "no piece of the old edge is left");
    let d = doc_core::read(&text).unwrap();
    let r = doc_core::replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    assert_eq!(brep_core::volume(&r.bodies[0].brep), brep_core::volume(b));
}

/// RIM-OPENED (LEDGER SR1752): a round edge two keyways have cut into pieces, one piece pointed at: the statement names the whole edge, all of it
/// is rounded, and the tree's note says so.
#[test]
fn one_piece_of_a_cut_rim_is_the_rim() {
    let slot = |id: &str, y0: f64, y1: f64| {
        format!("sketch {id} o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint {id}0 sketch={id} x=-2 y={y0}\npoint {id}1 sketch={id} x=2 y={y0}\npoint {id}2 sketch={id} x=2 y={y1}\npoint {id}3 sketch={id} x=-2 y={y1}\nline {id}a sketch={id} a={id}0 b={id}1\nline {id}b sketch={id} a={id}1 b={id}2\nline {id}c sketch={id} a={id}2 b={id}3\nline {id}d sketch={id} a={id}3 b={id}0\nextrude {id}x sketch={id} outer={id}a dir=[0 0 1] length=20 as=cut into=b\n")
    };
    let mut f = open(&format!("{HEAD}sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p sketch=s x=0 y=0\ncircle c sketch=s centre=p r=10\nextrude b sketch=s outer=c dir=[0 0 1] length=20\n{}{}", slot("k", 7.0, 12.0), slot("m", -12.0, -7.0)));
    let (x, y) = f.v.project_f64([7.0710678, -7.0710678, 20.0]).expect("in view");
    f.hover(x, y);
    assert!(f.key("f") && f.v.fillet.as_ref().is_some_and(|t| t.edge.is_some()));
    f.typed("1.5");
    f.key("Return");
    assert!(f.v.fillet.is_none(), "{:?}", f.v.fillet.as_ref().and_then(|t| t.note.clone()));
    assert_eq!(f.v.design.journal.note.as_deref(), Some("that round edge is in 2 pieces, cut by what crosses it; all 2 are rounded"));
    let text = doc_core::write(&f.v.design.journal.doc);
    let last = text.lines().last().unwrap();
    assert!(last.starts_with("fillet f0 on=mx edges=[[edge [") && last.ends_with("] r=1.5") && !last.contains("vertex"), "{last}");
    // The body drawn is the document's; no piece of the old edge is left on it.
    let b = &f.v.design.body.as_ref().unwrap().breps[0];
    assert!(!b.edges.iter().any(|e| matches!(&e.curve, brep_core::Curve::Circle { f, r } if (r - 10.0).abs() < 1e-9 && (f.o.z - 20.0).abs() < 1e-9)));
}
