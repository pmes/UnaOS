// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! HALF-ROUND-KEY (LEDGER SR1935): the seat of a half-round key from the document, on a straight shaft: the fourth ten's shaft with its taper left out, to its
//! last line. And the relief hole at two bends (SR1820), which the same curve makes.

use brep_core::{Curve, Tol, tessellate, validate, volume};
use doc_core::{Limits, Replay, forecast_study, read, replay, solve_study};
use std::f64::consts::PI;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../docs/dev/evidence/wave36-seat");

fn doc(text: &str) -> Replay {
    let d = read(text).unwrap_or_else(|e| panic!("{e}"));
    replay(&d, d.tol)
}
fn file(name: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{name}")).unwrap()
}
fn figure(text: &str) -> f64 {
    let r = doc(text);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let b = &r.bodies[0].brep;
    validate(b, Tol::DEFAULT).unwrap();
    assert_eq!(b.solids.len(), 1);
    assert!(tessellate(b, 0.1, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().is_empty());
    volume(b).unwrap()
}
/// A disc of radius 9.5 whose middle is `h` over the line of a shaft of 10, from x0 to x1: strips, by Simpson over x.
fn seat(h: f64, x0: f64, x1: f64) -> f64 {
    let f = |x: f64| {
        let k = h - (100.0 - x * x).sqrt();
        90.25 * (k / 9.5).acos() - k * (90.25 - k * k).sqrt()
    };
    let n = 2000;
    (0..=n).map(|i| f(x0 + (x1 - x0) * i as f64 / n as f64) * if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }).sum::<f64>() * (x1 - x0) / (3 * n) as f64
}

#[test]
fn a_seat_on_a_straight_shaft() {
    let text = file("vugball/parts/04-seat-on-straight.vug");
    assert_eq!(text, file("vugcross/tried/04-seat-on-straight.vug.txt"), "as tried, to the letter");
    // Each end's chamfer of 1 takes pi c^2 (R - c / 3).
    let want = PI * (144.0 * 20.0 + 100.0 * 40.0 + 25.0 * 3.0 + 36.0 * 17.0) - PI * (12.0 - 1.0 / 3.0) - PI * (6.0 - 1.0 / 3.0) - seat(14.0, -2.5, 2.5);
    let got = figure(&text);
    println!("{got:.9} by hand {want:.9}");
    assert!((got / want - 1.0).abs() < 1e-12, "{got} by hand {want}");
    // A disc too wide says by how much, and does what it says.
    let wide = text.replace("o=[-2.5 14 40]", "o=[-9.4 14 40]").replace("extrude seat sketch=s2 outer=ck dir=[1 0 0] length=5", "extrude seat sketch=s2 outer=ck dir=[1 0 0] length=11.9");
    let said = doc(&wide).failures[0].to_string();
    println!("{said}");
    assert!(said.contains("line 27, seat: ") && said.contains("end the cut 0.475 mm sooner on that side"), "{said}");
    figure(&wide.replace("o=[-9.4 14 40]", "o=[-8.925 14 40]").replace("length=11.9", "length=11.425"));
}

/// SR1936: the shaft as drawn, its seat on the taper, to a hand sum and to 40 million points (vugball/run/sr1936-key-count.rs.txt).
#[test]
fn a_seat_on_a_taper_as_drawn() {
    let text = file("vugball/parts/04-half-round-key.vug");
    assert_eq!(text, file("vugcross/drawn/04-half-round-key.vug.txt"), "the drawing, to the letter");
    let got = figure(&text);
    println!("{got:.9}");
    assert!((got / 20_507.446_364_734 - 1.0).abs() < 1e-12, "{got}");
    assert!((got / 20_507.539 - 1.0).abs() < 1e-5, "{got}");
}

/// SR1820: 6 mm, the hole reaches the very line where each bend begins. Its axis stands on the sheet's inside corner, so it takes three quarters of its circle.
#[test]
fn a_relief_hole_just_at_two_bends() {
    let text = file("vugedge/tried/06-corner-bracket.vug.txt");
    let line = text.lines().find(|l| l.starts_with("hole relief")).unwrap();
    let bare: String = text.lines().filter(|l| *l != line).map(|l| format!("{}\n", l.replace("on=relief", "on=br"))).collect();
    let bare = figure(&bare);
    let with = |d: &str| text.replace(line, &line.replace(" d=6 ", &format!(" d={d} ")));
    for (d, of) in [("6", 1e-10), ("5.9", 1e-10), ("6.1", 1e-9), ("6.5", 1e-9), ("5.9999985", 1e-3), ("6.0000015", 1e-3)] {
        // Within the tolerance of the line a flat's edge may stand off by it along its whole length: 2.1e-4 mm3 here at the most, a fiftieth of Tol.lin times the
        // part's area.
        let r: f64 = d.parse::<f64>().unwrap() / 2.0;
        let took = bare - figure(&with(d));
        println!("{d}: {took:.9}");
        // Past the bends' line the drill, set on the flat's height, goes down to the outer round of 5 alone.
        let n = 20_000;
        let less: f64 = (0..n).map(|i| PI / 2.0 * (i as f64 + 0.5) / n as f64).map(|t| {
            let a = (r - 3.0).max(0.0) * t.sin();
            (5.0 - (25.0 - a * a).sqrt()) * (r * r - (3.0 + a) * (3.0 + a)).max(0.0).sqrt() * (r - 3.0).max(0.0) * t.cos()
        }).sum::<f64>() * PI / n as f64;
        assert!((took - (1.5 * PI * r * r - less)).abs() < of, "{d}: {took}");
    }
    // Between, a sliver of the bend thinner than can be told: refused at both edges of it.
    for d in ["6.000004", "6.01"] {
        let said = doc(&with(d)).failures[0].to_string();
        assert!(said.contains("only just touches another face") && said.contains("move it or change its size a little"), "{d}: {said}");
    }
}

/// The mesher reads the crossing of two rounds as a whole turn, and of a round and a cone not at all: a study of a part with a seat stops before it, and so does the forecast.
#[test]
fn a_shaft_with_a_seat_is_not_studied() {
    for part in ["04-seat-on-straight", "04-half-round-key"] {
    let text = format!("{}material m1 of=shaft lib=steel-s235\nstudy t1 of=shaft h=5\nsupport root study=t1 kind=fixed face=[swept revolve p0]\nload tip study=t1 face=[swept revolve p8] force=[0 0 -100]\n", file(&format!("vugball/parts/{part}.vug")));
    let r = doc(&text);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    assert!(r.bodies[0].brep.edges.iter().any(|e| matches!(&e.curve, Curve::CylCyl(c) if c.open().is_some()) || matches!(&e.curve, Curve::ConeCyl(c) if c.span.is_some())));
    assert!(matches!(forecast_study(&r.studies[0], Tol::DEFAULT), Some(Err(_))), "the forecast too");
    let said = solve_study(&r.studies[0], Limits::new(100_000, 1 << 30), Tol::DEFAULT).err().expect("refused").to_string();
    println!("{said}");
    assert!(said.contains("this part can be modelled and exported but not yet studied") && said.contains("half-round key"), "{said}");
    }
}
