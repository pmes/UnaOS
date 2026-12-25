// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-BALL-FACE (LEDGER SR1930): a ball with a neck, a cross hole or a flat on its side, from the document: the valve body of the fourth ten as
//! drawn, and what a person reads where a ball is still not cut or not studied.

use brep_core::{Tol, tessellate, validate, volume};
use doc_core::{Limits, Replay, forecast_study, read, replay, solve_study};
use std::f64::consts::PI;

fn doc(text: &str) -> Replay {
    let d = read(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    replay(&d, d.tol)
}
/// A ball of radius 20 turned about z, flat at -12, its top flat at `top` (a dome where that is None), and a cross hole of diameter 10 at `y` beside its middle.
fn knob(top: Option<f64>, y: f64) -> String {
    let rho = |z: f64| (400.0 - z * z).sqrt();
    let (z, r) = top.map_or((20.0, 0.0), |z| (z, rho(z)));
    let flat = if top.is_some() { format!("point p5 sketch=s x=0 y={z}\nline top sketch=s a=p4 b=p5\nline mid sketch=s a=p5 b=p1\n") } else { String::from("line mid sketch=s a=p4 b=p1\n") };
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s o=[0 0 0] z=[0 -1 0] x=[1 0 0]\npoint o sketch=s x=0 y=0\npoint p1 sketch=s x=0 y=-12\npoint p2 sketch=s x={} y=-12\npoint p4 sketch=s x={r} y={z}\n\
         line foot sketch=s a=p1 b=p2\narc skin sketch=s centre=o r=20 start={} end={}\n{flat}revolve ball sketch=s outer=foot axis_o=[0 0] axis_d=[0 1] angle=6.283185307179586\n\
         sketch h o=[-30 {y} 0] z=[1 0 0] x=[0 1 0]\npoint c sketch=h x=0 y=0\ncircle w sketch=h centre=c r=5\nextrude way sketch=h outer=w dir=[1 0 0] length=60 as=cut into=ball\n",
        rho(-12.0),
        (-12.0f64).atan2(rho(-12.0)),
        z.atan2(r),
    )
}

/// The valve body as drawn before any of the ten was tried, its neck's root rounded (ROOT-ON-BALL, SR1932); to a hand sum and to 40 million points
/// (docs/dev/evidence/wave36-seat/vugball/run/sr1930-valve-count.rs.txt).
#[test]
fn a_valve_body_as_drawn() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../docs/dev/evidence/wave36-seat");
    let (kept, drawn) = [format!("{root}/vugball/parts/10-valve-body.vug"), format!("{root}/vugcross/drawn/10-valve-body.vug.txt")].map(|p| std::fs::read_to_string(p).unwrap()).into();
    assert_eq!(kept, drawn, "the drawing, to the letter");
    let figure = |text: &str| {
        let r = doc(text);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let b = &r.bodies[0].brep;
        validate(b, Tol::DEFAULT).unwrap();
        assert!(tessellate(b, 0.1, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().is_empty());
        volume(b).unwrap()
    };
    let bare: String = drawn.lines().filter(|l| !l.starts_with("fillet root ")).map(|l| format!("{l}\n")).collect();
    for (text, hand, counted) in [(&drawn, 126_240.751_929_700, 126_239.869), (&bare, 126_207.666_711_587, 126_206.646)] {
        let got = figure(text);
        println!("valve body {got:.9}");
        assert!((got / hand - 1.0).abs() < 1e-12, "{got} by hand {hand}");
        assert!((got / counted - 1.0).abs() < 2e-5, "{got} against the count {counted}");
    }
}

fn drawn_knob() -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../docs/dev/evidence/wave36-seat");
    let [kept, drawn] = [format!("{root}/vugball/parts/04-knob-blank.vug"), format!("{root}/vugedge/tried/04-knob-blank.vug.txt")].map(|p| std::fs::read_to_string(p).unwrap());
    assert_eq!(kept, drawn, "the drawing, to the letter");
    kept
}

/// BALL-FACE-POLE (LEDGER SR1933): the knob of the third ten as drawn, a domed top with eight scallops down its side; to a hand sum and to 40 million points
/// (docs/dev/evidence/wave36-seat/vugball/run/sr1933-knob-count.rs.txt). And without its scallops, to its closed sum.
#[test]
fn a_knob_as_drawn() {
    let text = drawn_knob();
    let bare: String = text.lines().filter(|l| !l.starts_with("extrude scallop") && !l.starts_with("pattern grip")).map(|l| format!("{l}\n")).collect();
    for (text, hand, counted) in [(&text, 18_848.527_952_983, Some(18_848.557)), (&bare, 21_822.864_779_822, None)] {
        let r = doc(text);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let b = &r.bodies[0].brep;
        validate(b, Tol::DEFAULT).unwrap();
        assert!(tessellate(b, 0.1, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().is_empty());
        let got = volume(b).unwrap();
        println!("knob {got:.9}");
        assert!((got / hand - 1.0).abs() < 1e-12, "{got} by hand {hand}");
        assert!(counted.is_none_or(|c: f64| (got / c - 1.0).abs() < 1e-5), "{got} against the count");
    }
}

/// SEAM-SPLIT-RIM (LEDGER SR1931): the neck's rim is in two pieces no name tells apart, and the drawing's one word, its two faces, is the whole of it. Written
/// again and read again the word stays, and it still finds the rim when the sizes under it change.
#[test]
fn one_name_for_a_rim_the_seam_parts() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../docs/dev/evidence/wave36-seat");
    let drawn = std::fs::read_to_string(format!("{root}/vugcross/drawn/10-valve-body.vug.txt")).unwrap();
    let d = read(&drawn).unwrap();
    let again = doc_core::write(&d);
    assert_eq!(doc_core::write(&read(&again).unwrap()), again);
    let vol = |t: &str| {
        let r = doc(t);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        volume(&r.bodies[0].brep).unwrap()
    };
    assert_eq!(vol(&again), vol(&drawn));
    let wider = drawn.replace("circle nk sketch=s2 centre=s2p20 r=14", "circle nk sketch=s2 centre=s2p20 r=15");
    assert!(wider != drawn && vol(&wider) > vol(&drawn));
    // A chamfer there stays refused, by the chamfer and not by the name.
    let cham = drawn.replace("fillet root on=bolts", "chamfer root on=bolts").replace("] r=3\n", "] d1=2 d2=2\n");
    let said = doc(&cham).failures[0].to_string();
    println!("{said}");
    assert!(said.contains("line 41, root: the edge runs along a round face that has been cut or joined to"), "{said}");
}

/// What the sentences tell a person to do is done, and builds.
#[test]
fn what_is_refused_says_what_to_do() {
    let segment = |lo: f64, hi: f64| PI * (400.0 * (hi - lo) - (hi * hi * hi - lo * lo * lo) / 3.0);
    let through = 4.0 * PI / 3.0 * (8000.0 - 375f64.powf(1.5));
    // Old -> new (BALL-FACE-POLE, SR1933): the dome that keeps its top was refused, "a cut across a ball face that holds the point it was turned about"; it builds, as with a small flat there.
    for (top, z) in [(None, 20.0), (Some(19.99), 19.99)] {
        let r = doc(&knob(top, 0.0));
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let got = volume(&r.bodies[0].brep).unwrap();
        assert!((got / (segment(-12.0, z) - through) - 1.0).abs() < 1e-12, "{got}");
    }
    // A hole beside the middle, across the line the ball was turned about; through the middle, above; along that line, `a_knob_as_drawn`.
    let said = doc(&knob(Some(19.0), 4.0)).failures[0].to_string();
    println!("{said}");
    assert!(said.contains("passes beside the middle of a ball face at a slant to the line the ball was turned about") && said.contains("let its line run through the ball's middle, or along the line the ball was turned about"), "{said}");
}

/// A study of a cut ball stops before the mesher, which would read its slanted edges as others; an uncut one goes on as it did.
#[test]
fn a_cut_ball_is_not_studied() {
    let study = "material m1 of=ball lib=steel-s235\nstudy t1 of=ball h=5\nsupport root study=t1 kind=fixed face=[swept revolve foot]\nload tip study=t1 face=[swept revolve top] force=[0 0 -100]\n";
    let cut = doc(&format!("{}{study}", knob(Some(16.0), 0.0)));
    assert!(cut.failures.is_empty(), "{}", cut.failures[0]);
    assert!(matches!(forecast_study(&cut.studies[0], Tol::DEFAULT), Some(Err(_))), "the forecast too");
    let said = solve_study(&cut.studies[0], Limits::new(100_000, 1 << 30), Tol::DEFAULT).err().expect("refused").to_string();
    println!("{said}");
    assert!(said.contains("is a ball face with a cut in it (a neck on a ball, a cross hole through it, a flat on its side): this part can be modelled and exported but not yet studied"), "{said}");
    // The same of a dome that keeps its top, and of a knob with scallops (BALL-FACE-POLE, SR1933).
    let tops = [doc(&format!("{}{}", knob(None, 0.0), study.replace("face=[swept revolve top]", "face=[swept revolve foot]"))), doc(&format!("{}material m1 of=knob lib=steel-s235\nstudy t1 of=knob h=5\nsupport root study=t1 kind=fixed face=[swept revolve g0]\nload tip study=t1 face=[swept revolve g0] force=[0 0 -100]\n", drawn_knob()))];
    for r in tops {
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        assert!(matches!(forecast_study(&r.studies[0], Tol::DEFAULT), Some(Err(_))), "the forecast too");
        let said = solve_study(&r.studies[0], Limits::new(100_000, 1 << 30), Tol::DEFAULT).err().expect("refused").to_string();
        assert!(said.contains("is a ball face with a cut in it"), "{said}");
    }
    let whole: String = knob(Some(16.0), 0.0).lines().filter(|l| !["sketch h", "point c ", "circle w", "extrude "].iter().any(|p| l.starts_with(p))).map(|l| format!("{l}\n")).collect();
    let whole = doc(&format!("{whole}{study}"));
    assert!(whole.failures.is_empty(), "{}", whole.failures[0]);
    if let Some(f) = forecast_study(&whole.studies[0], Tol::DEFAULT) {
        assert!(f.is_ok(), "{:?}", f.err());
    }
}
