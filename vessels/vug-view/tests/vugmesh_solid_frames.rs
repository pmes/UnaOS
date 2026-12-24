// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! WHAT A PERSON SEES CHANGED BY VOLMESH-LIP AND VOLMESH-SPHERE (LEDGER SR1565, SR1566): parts the study refused before,
//! studied: a 320 mm wall with a lip; a ball-ended pin on a square foot, pressed on its ball; a round-bottomed hole; and
//! the one ball still refused, with the sentence that says what to do. Each frame is the study screen painted by the face
//! core's own `raster::render`, written with its words file to docs/dev/evidence/wave36-seat/vugmesh/frames/. Release:
//! `cargo test --release -p vug-view --test vugmesh_solid_frames -- --ignored`.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// A closed loop in sketch `s`: its points `<s>p0 ..` and entities `<s>l0 ..`, a line from each point to the next, or an
/// arc (centre x, y, r, start, end) where one is given.
fn outline(s: &str, plane: &str, p: &[(f64, f64, Option<(f64, f64, f64, f64, f64)>)]) -> String {
    let n = p.len();
    let mut t = format!("sketch {s} {plane}\n");
    for (i, (x, y, _)) in p.iter().enumerate() {
        t += &format!("point {s}p{i} sketch={s} x={x} y={y}\n");
    }
    for (i, (_, _, a)) in p.iter().enumerate() {
        t += &match a {
            None => format!("line {s}l{i} sketch={s} a={s}p{i} b={s}p{}\n", (i + 1) % n),
            Some((x, y, r, a0, a1)) => format!("point {s}c{i} sketch={s} x={x} y={y}\narc {s}l{i} sketch={s} centre={s}c{i} r={r} start={a0} end={a1}\n"),
        };
    }
    t
}

fn rect(s: &str, plane: &str, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    outline(s, plane, &[(x0, y0, None), (x1, y0, None), (x1, y1, None), (x0, y1, None)])
}

fn turned(id: &str, s: &str, rest: &str) -> String {
    format!("revolve {id} sketch={s} outer={s}l0 axis_o=[0 0] axis_d=[0 1] angle=6.283185307179586{rest}\n")
}

/// Sketch planes: the floor plane at height `z`, and the upright plane whose y is the part's z.
fn floor(z: f64) -> String {
    format!("o=[0 0 {z}] z=[0 0 1] x=[1 0 0]")
}
const UPRIGHT: &str = "o=[0 0 0] z=[0 -1 0] x=[1 0 0]";

const Q: f64 = std::f64::consts::FRAC_PI_2;

/// The wall 320 long, 2 thick and 10 tall on a 10 wide floor, a 1 mm lip 3 tall on it; one end held, 1 kN on the other.
fn lip_wall() -> String {
    format!(
        "{HEAD}{}extrude part sketch=a outer=al0 dir=[0 0 1] length=2\n{}extrude wall sketch=b outer=bl0 dir=[0 0 1] length=8 as=join into=part\n{}extrude lip sketch=c outer=cl0 dir=[0 0 1] length=3 as=join into=part\n\
         material m1 of=part lib=al-6061-t6\nstudy t1 of=part h=4\nsupport end study=t1 kind=fixed face=[operand 0 [operand 0 [swept extrude al3]]]\nload pull study=t1 face=[operand 0 [operand 0 [swept extrude al1]]] force=[1000 0 0]\n",
        rect("a", &floor(0.0), 0.0, 0.0, 320.0, 10.0),
        rect("b", &floor(2.0), 0.0, 0.0, 320.0, 2.0),
        rect("c", &floor(10.0), 0.0, 1.0, 320.0, 2.0),
    )
}

/// A pin r 5 with a ball end, 25 mm above its square foot, 100 MPa on the ball.
fn ball_pin() -> String {
    format!(
        "{HEAD}{}extrude part sketch=a outer=al0 dir=[0 0 1] length=10\n{}{}material m1 of=part lib=steel-s235\nstudy t1 of=part h=4 quarter=4\nsupport base study=t1 kind=fixed face=[operand 0 [extrude cap_start 0 0]]\nload tip study=t1 face=[operand 1 [swept revolve bl2]] pressure=100\n",
        rect("a", &floor(0.0), -12.0, -12.0, 12.0, 12.0),
        outline("b", UPRIGHT, &[(0.0, 5.0, None), (5.0, 5.0, None), (5.0, 30.0, Some((0.0, 30.0, 5.0, 0.0, Q))), (0.0, 35.0, None)]),
        turned("pin", "b", " as=join into=part"),
    )
}

/// A block 24 x 24 x 20 with a round-bottomed hole r 5, 15 deep, 50 MPa on its round bottom.
fn round_hole() -> String {
    format!(
        "{HEAD}{}extrude part sketch=a outer=al0 dir=[0 0 1] length=20\n{}{}material m1 of=part lib=steel-s235\nstudy t1 of=part h=4 quarter=4\nsupport base study=t1 kind=fixed face=[operand 0 [extrude cap_start 0 0]]\nload seat study=t1 face=[operand 1 [swept revolve bl0]] pressure=50\n",
        rect("a", &floor(0.0), -12.0, -12.0, 12.0, 12.0),
        outline("b", UPRIGHT, &[(0.0, 5.0, Some((0.0, 10.0, 5.0, -Q, 0.0))), (5.0, 10.0, None), (5.0, 22.0, None), (0.0, 22.0, None)]),
        turned("drill", "b", " as=cut into=part"),
    )
}

/// The same block with a whole ball r 5 hollowed out of its middle.
fn hollow_ball() -> String {
    format!(
        "{HEAD}{}extrude part sketch=a outer=al0 dir=[0 0 1] length=20\n{}{}material m1 of=part lib=steel-s235\nstudy t1 of=part h=4 quarter=4\nsupport base study=t1 kind=fixed face=[operand 0 [extrude cap_start 0 0]]\nload top study=t1 face=[operand 0 [extrude cap_end 0 0]] force=[0 0 -1000]\n",
        rect("a", &floor(0.0), -12.0, -12.0, 12.0, 12.0),
        outline("b", UPRIGHT, &[(0.0, 5.0, Some((0.0, 10.0, 5.0, -Q, Q))), (0.0, 15.0, None)]),
        turned("ball", "b", " as=cut into=part"),
    )
}

/// Write the frame and its words (thin_frames.rs's shape); the words as one line in capitals for the checks.
fn shot(f: &F, folder: &str, name: &str, keys: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
    std::fs::create_dir_all(&dir).expect("the frames folder");
    let fr = f.frame();
    std::fs::write(dir.join(format!("{name}.png")), pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png")).expect("write png");
    let mut runs = study::layout(&f.v).runs;
    let panel = |x: f32| x >= study::panel_x0(fr.width);
    runs.sort_by(|a, b| panel(a.x).cmp(&panel(b.x)).then(a.y.total_cmp(&b.y)));
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    for r in &runs {
        words += &format!("{}{}\n", if panel(r.x) { "[panel] " } else { "" }, r.text);
    }
    std::fs::write(dir.join(format!("{name}.txt")), &words).expect("write words");
    words.replace("[panel] ", "").replace('\n', " ").to_uppercase()
}

fn studied(text: &str, name: &str, keys: &str) -> (F, String) {
    studied_to("../../docs/dev/evidence/wave36-seat/vugmesh/frames", text, name, keys)
}

fn studied_to(folder: &str, text: &str, name: &str, keys: &str) -> (F, String) {
    let mut f = open(text);
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.key("x");
    f.key("r");
    let t = std::time::Instant::now();
    f.run_here();
    let words = shot(&f, folder, name, keys);
    println!("{name}: {:.1} s\n{words}", t.elapsed().as_secs_f64());
    (f, words)
}

#[test]
#[ignore = "release: four parts, the lip wall about 300,000 degrees of freedom"]
fn frames_the_parts_the_mesher_now_takes() {
    let cases = [
        (ball_pin(), "07-ball-ended-pin-studied", "x, r (a pin with a ball end on a square foot, 100 MPa on the ball: refused before SR1566)"),
        (round_hole(), "08-round-bottomed-hole-studied", "x, r (a round-bottomed hole, 50 MPa on its bottom: refused before SR1566)"),
        (lip_wall(), "06-lip-wall-studied", "x, r (a 320 mm wall with a 1 mm lip, pulled by 1 kN: refused before SR1565)"),
    ];
    for (text, name, keys) in &cases {
        let (f, words) = studied(text, name, keys);
        assert!(study::is_current(&f.v), "{name}: {:?} {:?}", f.v.study.status, f.status());
        assert!(words.contains("PEAK") && words.contains("MPA"), "{words}");
    }
    let (_, words) = studied(&hollow_ball(), "09-whole-ball-refused", "x, r (a whole ball hollowed out: still refused, with what to do)");
    assert!(words.contains("CUT A WHOLE BALL IN TWO WITH A PLANE AND STUDY ONE HALF"), "{words}");
}

/// CROSS-MESH (LEDGER SR1604): SR1520's shaft (r 12 x 30, then r 8 x 30) as it stands in the evidence, held at its thick end
/// and pulled by 1 kN: with `cut` added, or a document that has its cut already.
fn shaft(doc: &str, cut: &str) -> String {
    format!("{doc}{cut}material m1 of=sh lib=steel-s235\nstudy t1 of=sh h=4 quarter=4\nsupport root study=t1 kind=fixed face=[swept revolve l6]\nload tip study=t1 face=[swept revolve l2] force=[1000 0 0]\n")
}

#[test]
#[ignore = "release: two shafts, about 150,000 degrees of freedom the larger"]
fn frames_the_shafts_cut_across() {
    const PLAIN: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/shaft.vug");
    const KEYWAY: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/shaft-keyway-round.vug");
    let hole = |d: f64| shaft(PLAIN, &format!("hole h1 on=sh face=[swept revolve l5] at=[15 0] d={d} depth=thru\n"));
    for (text, name, keys) in [
        (hole(6.0), "10-cross-drilled-shaft-studied", "x, r (a 6 mm hole across a 24 mm shaft, pulled by 1 kN: could be drawn, not studied, before SR1604)"),
        (hole(13.0), "12-wide-cross-hole-studied", "x, r (a 13 mm hole across the 24 mm shaft, an edge of 57.2 degrees, pulled by 1 kN: refused before SR1715)"),
        (shaft(KEYWAY, ""), "11-round-ended-keyway-studied", "x, r (a keyway with round ends, pulled by 1 kN: could be drawn, not studied, before SR1604)"),
    ] {
        let (f, words) = studied(&text, name, keys);
        assert!(study::is_current(&f.v), "{name}: {:?} {:?}", f.v.study.status, f.status());
        assert!(words.contains("PEAK") && words.contains("MPA"), "{words}");
    }
    // SHARP-40 (LEDGER SR1715), old -> new: a 13 mm hole, 57.20 degrees, refused -> studied (12); a 19 mm one is refused at once by its angle,
    // 90 - asin(19 / 24) = 37.66 degrees.
    let (_, words) = studied(&hole(19.0), "18-cross-hole-too-wide-refused", "x, r (a 19 mm hole across the 24 mm shaft: refused, with its angle and the limit)");
    assert!(words.contains("37.66 DEGREES") && words.contains("40") && words.contains("CANNOT RUN"), "{words}");
}

/// CONIC-MESH (LEDGER SR1673): parts with a flat cut across a cone or a slope across a round face, each held at one end and loaded.
#[test]
#[ignore = "release: four parts, the largest about 250,000 degrees of freedom"]
fn frames_the_parts_cut_across_a_cone() {
    const BOLT: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugcone/parts/04-bolt-blank-full.vug");
    const HOUSING: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugmodel/parts/01-bearing-housing.vug");
    let study = |of: &str, h: f64, held: &str, on: &str, force: &str| {
        format!("material m1 of={of} lib=steel-s235\nstudy t1 of={of} h={h} quarter=2\nsupport root study=t1 kind=fixed face={held}\nload pull study=t1 face={on} force={force}\n")
    };
    let deep = |w: &str, n: usize| format!("{}{w}{}", "[operand 0 ".repeat(n), "]".repeat(n));
    let plate = |angle: u32| {
        format!(
            "{HEAD}{}extrude plate sketch=a outer=al0 dir=[0 0 1] length=8\nhole h1 on=plate face=[extrude cap_end 0 0] at=[4 12] d=6.6 depth=thru csink=[12 {angle}]\n{}",
            rect("a", &floor(0.0), 0.0, 0.0, 30.0, 24.0),
            study("plate", 4.0, "[operand 0 [swept extrude al0]]", "[operand 0 [swept extrude al2]]", "[0 1000 0]")
        )
    };
    for (text, name, keys) in [
        (format!("{BOLT}{}", study("head", 3.0, &deep("[extrude cap_start 0 0]", 2), "[operand 0 [operand 1 [extrude cap_end 0 0]]]", "[0 0 1000]")), "13-bolt-blank-studied", "x, r (a bolt blank with its 30 degree crown, pulled by 1 kN: could be drawn, not studied, before SR1673)"),
        (format!("{HOUSING}{}", study("flange", 6.0, &deep("[extrude cap_start 0 0]", 5), &deep("[operand 1 [extrude cap_end 0 0]]", 4), "[1000 0 0]")), "14-ribbed-housing-studied", "x, r (a bearing housing with four sloped ribs, its boss pushed sideways by 1 kN: could be drawn, not studied, before SR1673)"),
        (plate(90), "16-countersink-knife-edge-studied", "x, r (the usual 90 degree countersink running over a plate's edge, a 45 degree knife edge, pulled by 1 kN: refused before SR1715)"),
        (plate(120), "15-countersink-over-an-edge-studied", "x, r (a 120 degree countersink running over a plate's edge, pulled by 1 kN)"),
    ] {
        let (f, words) = studied(&text, name, keys);
        assert!(study::is_current(&f.v), "{name}: {:?} {:?}", f.v.study.status, f.status());
        assert!(words.contains("PEAK") && words.contains("MPA"), "{words}");
        assert!(!words.contains("FOLDED"), "{words}"); // EASE (SR1714): the bolt's neck kept one element so before
    }
    // DRILL-POINT (LEDGER SR1675).
    let drilled = format!(
        "{HEAD}{}extrude part sketch=a outer=al0 dir=[0 0 1] length=20\nhole h1 on=part face=[extrude cap_end 0 0] at=[0 0] d=10 depth=10 tip=118\n{}",
        rect("a", &floor(0.0), -12.0, -12.0, 12.0, 12.0),
        study("part", 4.0, "[operand 0 [swept extrude al3]]", "[operand 0 [swept extrude al1]]", "[1000 0 0]")
    );
    let (f, words) = studied(&drilled, "17-drilled-hole-with-its-point-studied", "x, r (a 10 mm hole 10 deep with a drill's 118 degree point, pulled by 1 kN: could be drawn, not studied, before SR1675)");
    assert!(study::is_current(&f.v) && words.contains("PEAK"), "{words}");
}

/// Where the frames of the last arc go (SR1712 on).
const FIFTH: &str = "../../docs/dev/evidence/wave36-seat/vugmesh5/frames";

/// ELLIPSE-MESH (LEDGER SR1712): a block whose top is rounded all round, held at its foot and pushed down on its flat top: its rounds meet at the
/// corners, and a study of it was refused.
#[test]
#[ignore = "release: about 120,000 degrees of freedom"]
fn frames_a_block_with_its_top_rounded() {
    const BLOCK: &str = include_str!("../../../docs/dev/evidence/wave36-seat/cadjoin/parts/block-top.vug");
    let text = format!("{BLOCK}material m1 of=b lib=steel-s235\nstudy t1 of=b h=6 quarter=4\nsupport root study=t1 kind=fixed face=[extrude cap_start 0 0]\nload push study=t1 face=[extrude cap_end 0 0] force=[0 5000 0]\n");
    let (f, words) = studied_to(FIFTH, &text, "01-block-top-studied", "x, r (a block, its top rounded 6 mm all round, its top pushed sideways by 5 kN: could be drawn, not studied, before SR1712)");
    assert!(study::is_current(&f.v) && words.contains("PEAK"), "{words}");
}
