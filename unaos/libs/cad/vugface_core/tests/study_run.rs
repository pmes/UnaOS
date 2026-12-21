// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYFACE (LEDGER SR1444): running a study from the screen, on the caller's thread (`study::run_here`, the same
//! `execute` vug-view's worker calls).
//!
//! * `r` leaves ONE job; the panel says each progress in doc_core's words with the bar at its fraction; the result is
//!   shown when it comes back. A second `r` while one runs is refused in words (MEASURE C7).
//! * Escape stops it: the cores' "Stopped ... holds no result", nothing shown, the view still navigates. Closing the
//!   screen while running asks the same stop.
//! * Refusals in the cores' words with what to change: no support (fea_core's free modes), no load, too big for the
//!   machine's limits (doc_core's TooLarge, the h to change).
//!
//! Every solve here is the lug at h 5 / 4 (6,246 DOF) or smaller.

mod study_common;

use doc_core::{Limits, StudyStage};
use study_common::*;
use vugface_core::study;

#[test]
fn a_run_says_its_progress_and_shows_its_result() {
    let mut f = open(&lug(5.0, 4));
    f.key("x");
    assert!(f.key("r"));
    assert!(f.v.study.running.is_some());
    assert_eq!(f.status()[0], "solving: starting (Esc stops)");
    assert!(f.key("r"));
    assert!(f.status().iter().any(|s| s == "a study is already running: Esc stops it, then r runs again"), "{:?}", f.status());
    let job = f.v.study.take_job().expect("one job");
    assert!(f.v.study.take_job().is_none(), "one at a time");
    // Watch the job's progress as the panel says it.
    let mut said = Vec::new();
    let out = study::execute(&job, &mut |p| {
        f.v.study.progress(p);
        said.push(f.status()[0].clone());
        true
    });
    study::finish(&mut f.v, &job, out, 1.25);
    println!("{} progress lines, e.g. {:?}", said.len(), &said[..said.len().min(4)]);
    assert!(said.iter().any(|s| s.starts_with("solving: meshing")) && said.iter().any(|s| s.starts_with("solving: checking the peak on a coarser mesh")), "{said:?}");
    assert!(f.v.study.running.is_none() && study::is_current(&f.v), "the result is shown");
    let lines = study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap());
    assert!(lines.last().unwrap().ends_with("degrees of freedom, solved in 1.250 s"), "{lines:?}");
}

#[test]
fn escape_stops_a_run_and_closing_the_screen_asks_the_same_stop() {
    let mut f = open(&lug(5.0, 4));
    f.key("x");
    f.key("r");
    let job = f.v.study.take_job().unwrap();
    let mut asked = 0;
    let out = study::execute(&job, &mut |p| {
        f.v.study.progress(p);
        if p.stage == StudyStage::Assembling && asked == 0 {
            asked += 1;
            f.v.input(&f.m, vugface_core::view::Input::Key("Escape"));
        }
        !f.v.study.wants_stop()
    });
    study::finish(&mut f.v, &job, out, 0.1);
    let st = f.status();
    println!("{st:?}");
    assert!(st.iter().any(|s| s.starts_with("Stopped: study t1 (line ") && s.ends_with("; it holds no result")), "{st:?}");
    assert!(f.v.study.shown.is_none(), "nothing shown");
    assert!(f.key("h"), "the view still navigates");
    // The synchronous road forwards a stop asked before it runs: it stops at the first progress.
    f.key("r");
    f.key("Escape");
    f.run_here();
    assert!(f.status().iter().any(|s| s.starts_with("Stopped: study t1")) && f.v.study.shown.is_none(), "{:?}", f.status());
    // Closing the screen while running asks the stop too.
    f.key("x");
    f.key("x");
    f.key("r");
    assert!(f.v.study.running.is_some());
    f.key("x");
    assert!(f.v.study.wants_stop() && !f.v.study.open, "x closes and stops");
}

#[test]
fn a_refused_study_says_why_and_what_to_change() {
    // No support: fea_core's free modes, then the advice.
    let text = lug(5.0, 4).replace("support root study=t1 kind=fixed face=[swept extrude s1l2]\n", "");
    let mut f = open(&text);
    f.key("x");
    f.key("r");
    f.run_here();
    let st = f.status();
    println!("{st:?}");
    assert!(st.iter().any(|s| s.starts_with("cannot run: ") && s.contains("Unconstrained") && s.ends_with("; add a support (fixed holds a face completely)")), "{st:?}");
    // No load.
    let text = lug(5.0, 4).replace("load pin study=t1 face=[swept extrude h1] bearing=[-2000 0 0]\n", "");
    let mut f = open(&text);
    f.key("x");
    f.key("r");
    f.run_here();
    let st = f.status();
    assert!(st.iter().any(|s| s.starts_with("cannot run: ") && s.contains("NoLoad") && s.ends_with("; add a load")), "{st:?}");
    // Too big for the machine's limits (the face's values, said in the refusal).
    let mut f = open(&lug(5.0, 4));
    f.v.study.limits = Limits::new(100, 1 << 30);
    f.key("x");
    f.key("r");
    f.run_here();
    let st = f.status();
    println!("{st:?}");
    assert!(st.iter().any(|s| s.starts_with("cannot run: TooLarge: study t1 (line ") && s.contains("past this machine's limit of 100; a coarser h asks for less (Enter on the study row edits h)")), "{st:?}");
}
