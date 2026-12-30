// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGCROSS (LEDGER SR1872): a fourth ten parts, drawn before any was tried (docs/dev/evidence/wave36-seat/vugcross/fourth-ten.md): the eight that stand,
//! to figures got without the program, and where the others stop.

use brep_core::{Tol, tessellate, validate, volume};
use doc_core::{Replay, read, replay};
use std::f64::consts::{PI, TAU};

fn text(sub: &str) -> String {
    std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugcross/{sub}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn open(sub: &str) -> Replay {
    let d = read(&text(sub)).unwrap_or_else(|e| panic!("{sub}: {e}"));
    replay(&d, d.tol)
}

/// The one body of a kept part, sound and watertight; its volume.
fn part(name: &str) -> f64 {
    let r = open(&format!("parts/{name}.vug"));
    assert!(r.failures.is_empty(), "{name}: {}", r.failures[0]);
    assert_eq!(r.bodies.len(), 1, "{name}");
    let b = &r.bodies[0].brep;
    validate(b, Tol::DEFAULT).unwrap();
    assert_eq!(b.solids.len(), 1, "{name}");
    assert_eq!(tessellate(b, 0.1, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{name}");
    volume(b).unwrap()
}

/// Of a cone's piece h high between the radii a and b.
fn cone(a: f64, b: f64, h: f64) -> f64 {
    PI * h * (a * a + a * b + b * b) / 3.0
}

fn near(name: &str, want: f64, rel: f64) {
    let got = part(name);
    println!("{name}: {got:.4}, without the program {want:.4}");
    assert!(((got - want) / want).abs() < rel, "{name}: {got} and {want}");
}

/// Two crossing rounds of one radius r share 16/3 r^3, the pins and the bores alike; a ring comes off each of the four ends.
#[test]
fn a_joint_cross_by_hand() {
    let two = |r: f64| 2.0 * PI * r * r * 60.0 - 16.0 / 3.0 * r * r * r;
    near("11-joint-cross", two(8.0) - two(2.5) - 4.0 * (PI * 64.0 - cone(8.0, 7.0, 1.0)), 1e-12);
}

/// Rounds and cones on one line, a hexagon 14 mm across its flats round 6 mm of it, bored through.
#[test]
fn a_hose_barb_by_hand() {
    let hex = 2.0 * 3f64.sqrt() * 49.0;
    let want = cone(4.0, 5.0, 1.0) + PI * (25.0 * 9.0 + 16.0 * 9.0) + 3.0 * cone(5.0, 4.0, 6.0) + 6.0 * (hex - PI * 16.0) - PI * 2.75 * 2.75 * 37.0;
    near("13-hose-barb", want, 1e-12);
}

/// Sixteen grooves, each the part of a 3.8 mm round inside the 40 mm one it is centred on; the set screw's hole line by line from the bore to the hub's side.
#[test]
fn a_belt_pulley_by_hand() {
    let (r, s) = (20.0f64, 1.9f64);
    let groove = s * s * (s / (2.0 * r)).acos() + r * r * (1.0 - s * s / (2.0 * r * r)).acos() - 0.5 * s * (4.0 * r * r - s * s).sqrt();
    let (n, m) = (4000, 400);
    let mut screw = 0.0;
    for i in 0..n {
        let a = 2.0 * (i as f64 + 0.5) / n as f64;
        for j in 0..m {
            let y = a * (TAU * (j as f64 + 0.5) / m as f64).cos();
            screw += ((144.0 - y * y).sqrt() - (16.0 - y * y).sqrt()) * a * (2.0 / n as f64) * (TAU / m as f64);
        }
    }
    let want = (PI * r * r - 16.0 * groove) * 11.0 + PI * (529.0 * 3.0 + 144.0 * 10.0 - 16.0 * 24.0) - (PI * 144.0 - cone(12.0, 11.0, 1.0)) - screw;
    near("18-belt-pulley", want, 1e-9);
}

/// The five others to points counted in the drawing (run/fourth-ten-count.rs.txt): 40 million for the piston, 200 million for the eye and the rod, a thousand
/// million for the nose and the bolt.
#[test]
fn five_of_the_fourth_ten_to_a_count() {
    for (name, counted) in [("12-lifting-eye", 31_065.625), ("15-piston", 104_077.237), ("16-connecting-rod", 34_373.996), ("17-spindle-nose", 148_425.706), ("19-banjo-bolt", 3_755.116)] {
        near(name, counted, 1e-5);
    }
}

/// Where the drawings stop, each at its line with the sentence a person reads.
#[test]
fn what_stops_and_where() {
    for (sub, line, says) in [
        ("drawn/02-lifting-eye.vug.txt", 9, "must keep inside the rounding's full height"),
        // Old -> new (SEAM-SPLIT-RIM, SR1931): "fits 2 edges of the body, and no name tells them apart"; the name is the whole edge's now.
        ("tried/02-neck-6-with-root.vug.txt", 19, "a rounding or a chamfer runs along a straight edge or a round one, and this edge is neither"),
        // Old -> new: tried/04-seat-on-straight stopped at line 27, "a round face and a round face cut into each other there along an edge that is not built";
        // it builds (HALF-ROUND-KEY, SR1935; tests/half_round.rs). drawn/04-half-round-key stopped there too, "must pass wholly inside it"; it builds as drawn (SR1936).
        ("drawn/06-connecting-rod.vug.txt", 9, "the body would be in 2 pieces"),
        // Old -> new (ROOT-ON-ROUND, SR1938): line 41, "the edge runs along a round face that has been cut or joined to"; the roots build, and a short name of mine fits the
        // small eye's rim and the web's foot on that eye. By its whole name it builds to its end: tests/root_on_round.rs.
        ("tried/06-web-first-with-roots.vug.txt", 50, "fits 2 edges of the body"),
        ("tried/06-roots-in-outline.vug.txt", 26, "only touch along a line there"),
        // Old -> new: drawn/10-valve-body stopped at line 36, "that cut leaves a round face in a shape that is not built" (CUT-BALL-FACE, SR1930), then at
        // line 41; it builds as drawn (ROOT-ON-BALL, SR1932; tests/ball.rs).
    ] {
        let r = open(sub);
        let f = r.failures.first().unwrap_or_else(|| panic!("{sub} builds"));
        println!("{sub}: {f}");
        assert!(f.line == line && f.fault.words().contains(says), "{sub}: {f}");
    }
    // The shaft without its key's seat is sound to the end.
    assert!(open("tried/04-no-seat.vug.txt").failures.is_empty());
}

/// The names a sentence offers: its outermost brackets after `asks`, but for what a face touches, which stands in round ones.
fn offered(said: &str, asks: &str) -> Vec<String> {
    let (mut names, mut deep, mut cur, mut round) = (Vec::new(), 0, String::new(), 0);
    for c in said.split_once(asks).unwrap().1.chars() {
        match c {
            '(' if deep == 0 => round += 1,
            ')' if deep == 0 => round -= 1,
            '[' => deep += 1,
            _ => {}
        }
        if deep > 0 {
            cur.push(c);
        }
        if c == ']' {
            deep -= 1;
            if deep == 0 {
                let w = std::mem::take(&mut cur);
                if round == 0 {
                    names.push(w);
                }
            }
        }
    }
    names
}

/// A short name that fits two is answered with the whole name of each, and writing one of them is what mends it: the pulley's hub end and the bolt's threaded
/// end build so, the names taken from the sentence itself.
#[test]
fn a_name_that_fits_two_is_answered_with_both() {
    for (sub, line, short, asks) in [
        ("drawn/08-belt-pulley.vug.txt", 31, "[edge [operand 1 [extrude cap_end 0 0]] [operand 1 [swept extrude hb]]]", "fits 2 edges of the body: "),
        ("drawn/09-banjo-bolt.vug.txt", 41, "[operand 1 [swept extrude sh]]", "is 2 faces of the body: "),
    ] {
        let (text, r) = (text(sub), open(sub));
        assert_eq!(r.failures.len(), 1, "{sub}");
        let said = r.failures[0].to_string();
        println!("{said}");
        assert!(r.failures[0].line == line && said.contains(asks) && said.ends_with("; write the whole name of the one you mean"), "{said}");
        let names = offered(&said, asks);
        assert_eq!(names.len(), 2, "{names:?}");
        let last = text.lines().last().unwrap();
        let built = names.iter().filter(|n| replay(&read(&text.replace(last, &last.replace(short, n))).unwrap(), Tol::DEFAULT).failures.is_empty()).count();
        println!("{sub}: {built} of the two build");
        assert!(built >= 1, "{sub}: {names:?}");
    }
}
