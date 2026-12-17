// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYFACE (LEDGER SR1446): THE FRAMES. Each frame is the study screen's state after the keys and clicks named
//! in its words file, painted by the face core's own `raster::render` (the pixels every face draws), encoded here with
//! pixel_core and written to docs/dev/evidence/wave36-seat/vugstudyface/frames/ with a words file beside it: the keys
//! that got there, then every text run the screen drew (as drawn: upper-cased), top to bottom.
//!
//! Every solve is at the safe sizes (the lug at h 2.5 / 8, 18,270 DOF, is the largest) and each test is under 60 s
//! in the dev profile.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn dir() -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugstudyface/frames");
    std::fs::create_dir_all(&d).expect("the frames folder");
    d
}

/// Write the frame and its words: `keys` how the person got there.
fn shot(f: &F, name: &str, keys: &str) {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(dir().join(format!("{name}.png")), png).expect("write png");
    let l = study::layout(&f.v);
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    let mut runs = l.runs.clone();
    runs.sort_by(|a, b| (a.x >= study::panel_x0(fr.width)).cmp(&(b.x >= study::panel_x0(fr.width))).then(a.y.total_cmp(&b.y)));
    for r in &runs {
        words.push_str(&format!("{}{}\n", if r.x >= study::panel_x0(fr.width) { "[panel] " } else { "" }, r.text));
    }
    std::fs::write(dir().join(format!("{name}.txt")), words).expect("write words");
}

fn host(mut f: F) -> F {
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f
}

#[test]
fn frames_setting_up_a_study() {
    let mut f = host(open(&lug_body()));
    f.key("x");
    shot(&f, "01-no-study-yet", "x (the study screen opens on a body with no study)");
    f.key("Return");
    shot(&f, "02-material-chooser", "x, Enter (the first study asks for the material: the library's list)");
    f.key("Return");
    f.row_to("+ support");
    f.keys(&["Return", "Return"]);
    let (x, y) = f.pixel_of("[swept extrude s1l2]");
    f.hover(x, y);
    shot(&f, "03-picking-a-face", "x, Enter, Enter (steel-s235), Down Down, Enter (+ support), Enter (fixed), the pointer over the end face (tinted, named)");
    f.click(x, y);
    f.row_to("+ load");
    f.keys(&["Return", "Down", "Down", "Return"]);
    f.click_face("[swept extrude h1]");
    f.typed("-2000 0 0");
    f.key("Return");
    shot(&f, "04-a-study-set-up", "... a click on the end face; + load, bearing, a click on the hole, -2000 0 0, Enter");
}

#[test]
fn frames_the_lug_runs_and_reads() {
    let mut f = host(open(&lug(2.5, 8)));
    f.key("x");
    f.key("r");
    let job = f.v.study.take_job().unwrap();
    let mut mid = false;
    let t = std::time::Instant::now();
    let out = study::execute(&job, &mut |p| {
        f.v.study.progress(p);
        if !mid && p.fraction > 0.45 && p.fraction < 0.9 {
            mid = true;
            shot(&f, "05-mid-solve", "x, r (a real progress of the solve, as the watch said it)");
        }
        true
    });
    study::finish(&mut f.v, &job, out, t.elapsed().as_secs_f64());
    assert!(mid, "a mid-solve frame was taken");
    assert!(study::is_current(&f.v));
    // Pin a reading at a node on the top face near the hole's bearing side.
    let s = f.v.study.shown.as_ref().unwrap();
    let m = s.solved.mesh.mesh();
    let node = (0..m.nodes.len()).filter(|&i| m.nodes[i].z == 2.0 && (m.nodes[i].x - 3.0).abs() < 1.5 && (m.nodes[i].y - 10.0).abs() < 2.0).next().unwrap();
    let p = m.nodes[node];
    f.click_point([p.x, p.y, p.z]);
    shot(&f, "06-lug-result", "x, r (solved), a click near the hole pins the reading");
    f.key("v");
    shot(&f, "12-lug-deformed", "... v (the deformed shape, its scale said)");
    f.key("v");
    let mut n = host(open_at(&lug(2.5, 8), (640, 480)));
    n.key("x");
    n.key("r");
    n.run_here();
    shot(&n, "13-lug-result-640x480", "x, r at 640x480");
    // The stale state: h edited after the run.
    f.row_to("study t1");
    f.key("Return");
    f.typed("5");
    // FEA-KINDS (SR1495): the study row's draft has two more steps (the kind, its modes), each kept with Enter.
    f.keys(&["Return", "Return", "Return", "Return"]);
    shot(&f, "09-lug-stale", "... Enter on the study row, 5, Enter, Enter, Enter, Enter (h edited; the kind and modes kept: the result is out of date)");
}

#[test]
fn frames_the_round_hole_bar() {
    let mut f = host(open(&round_hole()));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    shot(&f, "07-round-hole-result", "x, r");
}

#[test]
fn frames_the_singular_bracket() {
    let mut f = host(open(&bracket()));
    f.key("x");
    f.key("r");
    f.run_here();
    shot(&f, "08-bracket-singular", "x, r (the peak is at the sharp inside corner: no number anywhere)");
    let mut n = host(open_at(&bracket(), (640, 480)));
    n.key("x");
    n.key("r");
    n.run_here();
    shot(&n, "14-bracket-singular-640x480", "x, r at 640x480");
}

#[test]
fn frames_refused() {
    let text = lug(5.0, 4).replace("support root study=t1 kind=fixed face=[swept extrude s1l2]\n", "");
    let mut f = host(open(&text));
    f.key("x");
    f.key("r");
    f.run_here();
    shot(&f, "10-refused-no-support", "x, r on a study with no support");
    let mut f = host(open(&lug(5.0, 4)));
    f.v.study.limits = doc_core::Limits::new(100, 1 << 30);
    f.key("x");
    f.key("r");
    f.run_here();
    shot(&f, "11-refused-too-big", "x, r under limits of 100 elements (a small machine, for the frame)");
}

/// FEA-SCALE SR1470 (C7, F2): the bending plate (120 x 60 x 2, the near end fixed, 50 N down at the far end) solves at
/// the rounding floor, and the screen says so in one line, right under fea_core's peak sentences.
#[test]
fn frames_the_bending_plate() {
    let mut f = host(open(&bending_plate()));
    f.key("x");
    f.key("r");
    f.run_here();
    let s = f.v.study.shown.clone().expect("the plate solves");
    let lines = study::result_lines(&f.v, &s);
    let floor = s.solved.result.cost.floor.expect("at the rounding floor");
    println!("plate: {} ({} iterations); {:?}", s.solved.result.cost.road_words(), s.solved.result.cost.iterations, lines);
    assert!(lines.iter().any(|l| l.starts_with("solved as far as the arithmetic allows: the forces balance to")), "{lines:?}");
    assert!(floor.backward <= floor.bound);
    shot(&f, "15-plate-at-the-floor", "x, r on the bending plate (120 x 60 x 2, h 6): solved as far as the arithmetic allows");
}

/// FEA-KINDS (SR1495): THE OTHER TESTS. A cantilever's first three bending modes, stepped with `]` (each a pair: the
/// frames show modes 1, 3 and 5), the shape drawn at a stated size, the colours relative motion.
#[test]
fn frames_the_cantilever_modes() {
    let mut f = host(open(&cantilever_modes(6.0)));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::kind_current(&f.v), "{:?}", f.v.study.status);
    shot(&f, "16a-cantilever-mode-1", "x, r on the 10 x 10 x 200 cantilever, kind=modal modes=6 (the first bending pair: mode 1 drawn)");
    f.keys(&["]", "]"]);
    shot(&f, "16b-cantilever-mode-3", "... ] ] (the second bending pair: mode 3)");
    f.keys(&["]", "]"]);
    shot(&f, "16c-cantilever-mode-5", "... ] ] (the third bending pair: mode 5)");
}

/// A column buckling (its yield figure withheld: the clamp carries the static peak), and a stocky half column on rollers
/// that yields first.
#[test]
fn frames_the_column_buckles() {
    let mut f = host(open(&column_buckling(200.0, 6.0)));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::kind_current(&f.v), "{:?}", f.v.study.status);
    shot(&f, "17a-column-buckles", "x, r on the 10 x 10 x 200 column, z = 0 fixed, 1 kN down on the top, kind=buckling");
    let stocky = format!(
        "{HEAD}{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length=40\nmaterial m1 of=bar lib=steel-s235\nstudy t1 of=bar h=5 kind=buckling\n\
         support base study=t1 kind=roller face=[extrude cap_start 0 0]\nsupport sym study=t1 kind=roller face=[swept extrude s1l1]\n\
         support mid study=t1 kind=point at=[5 0 40] axes=[x]\nload top study=t1 face=[extrude cap_end 0 0] force=[0 0 -500]\n",
        rect("s1", 10.0, 5.0)
    );
    let mut g = host(open(&stocky));
    g.key("x");
    g.key("r");
    g.run_here();
    assert!(study::kind_current(&g.v), "{:?}", g.v.study.status);
    shot(&g, "17b-stocky-column-yields-first", "x, r on half a 10 x 10 x 40 column on rollers (the y = 0 symmetry plane, the base), 500 N on the half top: it yields first");
}

/// A bar held by nothing: its six free motions said in words, not as frequencies.
#[test]
fn frames_the_unheld_bar() {
    let mut f = host(open(&free_bar_modes(5.0)));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::kind_current(&f.v), "{:?}", f.v.study.status);
    shot(&f, "18-unheld-bar-free-motions", "x, r on a 10 x 10 x 100 bar with no support, kind=modal modes=4");
}

/// A buckling study with no load: refused in its own words.
#[test]
fn frames_buckling_refused() {
    let mut f = host(open(&buckling_no_load()));
    f.key("x");
    f.key("r");
    f.run_here();
    shot(&f, "19-buckling-refused-no-load", "x, r on a buckling study with no load");
}

/// FEA-NO-BUCKLE (SR1502): a rod pulled 0.05 mm between held ends, whose search for a buckle does not settle, answered
/// by the direct check: at h 7 checked up to a million times the loads (then the reversed loads, as before); at h 10 a
/// lower bound only (something at its held edges stops the check near 351,800 times the loads).
#[test]
fn frames_the_pulled_rod() {
    let pulled = |h: f64| {
        kind_bar(
            100.0,
            h,
            " kind=buckling",
            "support root study=t1 kind=fixed face=[extrude cap_start 0 0]\nsupport pull study=t1 kind=moved face=[extrude cap_end 0 0] by=[0 0 0.05]\n",
        )
    };
    for (h, name, keys) in [
        (7.0, "20a-pulled-rod-checked", "x, r on a 10 x 10 x 100 rod, z = 0 fixed, z = 100 moved 0.05 mm (pulled), kind=buckling, h 7"),
        (10.0, "20b-pulled-rod-lower-bound", "x, r on the same rod at h 10"),
    ] {
        let mut f = host(open(&pulled(h)));
        f.key("x");
        f.key("r");
        f.run_here();
        assert!(study::kind_current(&f.v), "{:?}", f.v.study.status);
        shot(&f, name, keys);
    }
}
