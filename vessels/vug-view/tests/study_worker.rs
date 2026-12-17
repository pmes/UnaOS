// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYFACE (LEDGER SR1444): the host's worker for the study screen (src/study.rs).
//!
//! * The pump starts ONE thread for the screen's job, hands each progress to the screen and the outcome back: the
//!   result is shown while the controller stayed free (it pumps between sleeps here).
//! * `x` while running stops the job through the same flag; the thread returns and is joined.
//! * STOP-THEN-DROP (MEASURE C7): a worker dropped mid-solve stops and is joined before the drop returns: nothing runs
//!   detached. Measured on the lug at h 2.5 / 8 (18,270 DOF, about 22 s of solve in the dev profile): the drop returns
//!   within a few seconds of the stop.

use std::time::{Duration, Instant};

use vug_view::Viewer;
use vug_view::view::Preset;

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

fn lug(h: f64, q: u32) -> String {
    let r = "sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint s1a sketch=s1 x=0 y=0\npoint s1b sketch=s1 x=60 y=0\npoint s1c sketch=s1 x=60 y=20\n\
             point s1d sketch=s1 x=0 y=20\nline s1l1 sketch=s1 a=s1a b=s1b\nline s1l2 sketch=s1 a=s1b b=s1c\nline s1l3 sketch=s1 a=s1c b=s1d\nline s1l4 sketch=s1 a=s1d b=s1a\n";
    format!(
        "{HEAD}{r}point h1p sketch=s1 x=10 y=10\ncircle h1 sketch=s1 centre=h1p r=5\nextrude lug sketch=s1 outer=s1l1 dir=[0 0 1] length=2\n\
         material m1 of=lug lib=steel-s235\nstudy t1 of=lug h={h} quarter={q}\nsupport root study=t1 kind=fixed face=[swept extrude s1l2]\n\
         load pin study=t1 face=[swept extrude h1] bearing=[-2000 0 0]\n"
    )
}

fn viewer(text: &str) -> Viewer {
    Viewer::open_doc(doc_core::read(text).unwrap(), "lug", (960, 600), Preset::Una).unwrap()
}

#[test]
fn the_pump_runs_the_job_off_the_controller_and_shows_the_result() {
    let mut v = viewer(&lug(5.0, 4));
    assert_eq!(v.view.study.limits, vug_view::study::STUDY_LIMITS);
    v.key("x");
    v.key("r");
    assert!(v.worker.is_some(), "the job runs on its own thread");
    let t = Instant::now();
    let mut words = Vec::new();
    while v.worker.is_some() {
        assert!(t.elapsed() < Duration::from_secs(120), "a 6,246 DOF study within two minutes");
        std::thread::sleep(Duration::from_millis(20));
        v.pump();
        if let Some(r) = &v.view.study.running {
            words.push(r.words.clone());
        }
    }
    println!("{} progress words seen; the result in {:.1} s", words.len(), t.elapsed().as_secs_f64());
    assert!(!words.is_empty() && vugface_core::study::is_current(&v.view), "{:?}", v.view.study.status);
}

#[test]
fn x_while_running_stops_the_job_and_the_thread_is_joined() {
    let mut v = viewer(&lug(2.5, 8));
    v.key("x");
    v.key("r");
    assert!(v.worker.is_some());
    std::thread::sleep(Duration::from_millis(200));
    v.key("x");
    let t = Instant::now();
    while v.worker.is_some() {
        assert!(t.elapsed() < Duration::from_secs(30), "the stop is honoured");
        std::thread::sleep(Duration::from_millis(10));
        v.pump();
    }
    let st: Vec<String> = vugface_core::study::status_lines(&v.view).into_iter().map(|(s, _)| s).collect();
    println!("stopped after {:.2} s: {st:?}", t.elapsed().as_secs_f64());
    assert!(st.iter().any(|s| s.starts_with("Stopped: study t1")), "{st:?}");
}

#[test]
fn stop_then_drop_joins_the_thread() {
    let mut v = viewer(&lug(2.5, 8));
    v.view.input(&v.model, vugface_core::view::Input::Key("x"));
    v.view.input(&v.model, vugface_core::view::Input::Key("r"));
    let job = v.view.study.take_job().expect("a job");
    let w = vug_view::study::Worker::start(job, None);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!w.ended(), "still solving");
    let t = Instant::now();
    w.stop();
    drop(w);
    let dt = t.elapsed().as_secs_f64();
    println!("stop then drop: joined in {dt:.3} s");
    assert!(dt < 10.0, "joined within seconds of the stop: {dt}");
    // A worker dropped without an explicit stop is stopped by the drop itself (the window closed mid-solve).
    v.view.study.running = None;
    v.view.input(&v.model, vugface_core::view::Input::Key("r"));
    let job = v.view.study.take_job().expect("a second job");
    let w = vug_view::study::Worker::start(job, None);
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    drop(w);
    println!("drop alone: joined in {:.3} s", t.elapsed().as_secs_f64());
    assert!(t.elapsed().as_secs_f64() < 10.0);
}
