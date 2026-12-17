// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SHELL (LEDGER SR1553): THE SHELL COMMAND ON THE SCREEN. SR1520's rounded box (80 x 50 x 30, R 5 corners): the cursor on
//! its top, `w` opens the shell tool there, `2` Enter hollows it to a 2 mm wall with the top open and the document gains
//! ONE `shell` statement; a 5 mm wall is refused with the sentence a person acts on, the body unchanged; `u` gives the
//! box back bit for bit. Then the enclosure made by the shell (its box, `shell t=2`, the lip joined): what the study
//! screen says before its mesh starts, and the study end to end (release only).
//!
//! Each frame is painted by the face core's own `raster::render`, written with its words file to
//! docs/dev/evidence/wave36-seat/vugshell/frames/.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

const ENCL: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/encl-floor-arc.vug");

/// The enclosure's statements up to (not including) the line starting with `stop`.
fn encl_until(stop: &str) -> String {
    ENCL.lines().take_while(|l| !l.starts_with(stop)).map(|l| format!("{l}\n")).collect()
}

fn lip() -> String {
    ENCL.lines().skip_while(|l| !l.starts_with("sketch s3")).take_while(|l| !l.starts_with("fillet ")).map(|l| format!("{l}\n")).collect()
}

fn dir() -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugshell/frames");
    std::fs::create_dir_all(&d).expect("the frames folder");
    d
}

/// Write the frame and its words (`keys` how the person got there, the journal's note, the shell tool's note).
fn shot(f: &F, name: &str, keys: &str) {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(dir().join(format!("{name}.png")), png).expect("write png");
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    if let Some(t) = &f.v.shell {
        words.push_str(&format!("shell tool: wall={}\n", t.buffer));
        if let Some(n) = &t.note {
            words.push_str(&format!("refusal: {n}\n"));
        }
    }
    for s in f.status() {
        words.push_str(&format!("screen: {s}\n"));
    }
    words.push_str(&format!("document:\n{}", f.text()));
    std::fs::write(dir().join(format!("{name}.txt")), &words).expect("write words");
}

fn volume(f: &F) -> f64 {
    brep_core::volume(&f.v.design.body.as_ref().expect("a body").breps[0]).unwrap()
}

/// The R 5 box open, the cursor on its top.
fn boxed() -> F {
    let mut f = open(&encl_until("sketch s2"));
    let (x, y) = f.pixel_of("[extrude cap_end 0 0]");
    f.hover(x, y);
    f
}

#[test]
fn w_two_enter_hollows_the_box_and_records_one_shell() {
    let mut f = boxed();
    shot(&f, "01-box", "the R 5 box, the cursor on its top");
    assert!(f.key("w"));
    f.typed("2");
    shot(&f, "02-shell-typed", "w on the top, 2 typed");
    assert!(f.key("Return"));
    let want = (80.0 * 50.0 - (4.0 - std::f64::consts::PI) * 25.0) * 30.0 - (76.0 * 46.0 - (4.0 - std::f64::consts::PI) * 9.0) * 28.0;
    let v = volume(&f);
    println!("shelled: {v} mm3 (closed form {want})");
    assert!(((v - want) / want).abs() < 1e-12);
    let text = f.text();
    assert_eq!(text.matches("\nshell ").count(), 1, "{text}");
    assert!(text.contains("shell sh0 on=box t=2 open=[extrude cap_end 0 0]"), "{text}");
    assert!(f.v.shell.is_none(), "the tool closes");
    shot(&f, "03-shelled", "w on the top, 2, Enter: a 2 mm wall, the top open");
}

#[test]
fn a_wall_too_thick_for_the_corners_is_refused_in_words_and_the_body_kept() {
    let mut f = boxed();
    let before = f.v.design.body.as_ref().unwrap().breps[0].clone();
    assert!(f.key("w"));
    f.typed("5");
    assert!(f.key("Return"));
    let note = f.v.shell.as_ref().and_then(|t| t.note.clone()).expect("the refusal's sentence");
    println!("{note}");
    assert!(note.starts_with("the rounded face [swept extrude o"), "{note}");
    assert!(note.ends_with("has radius 5.000 mm; a 5.000 mm wall leaves nothing inside it: use a wall under 5.000 mm"), "{note}");
    assert_eq!(f.v.design.body.as_ref().unwrap().breps[0], before, "the body unchanged");
    assert!(!f.text().contains("\nshell "), "nothing recorded");
    shot(&f, "04-shell-refused", "w on the top, 5, Enter: refused, said in words; the body unchanged");
}

#[test]
fn u_gives_the_box_back_bit_for_bit() {
    let mut f = boxed();
    let before = f.v.design.body.as_ref().unwrap().breps.clone();
    f.key("w");
    f.typed("2");
    f.key("Return");
    assert!(f.text().contains("\nshell "));
    assert!(f.key("u"));
    assert_eq!(f.v.design.body.as_ref().unwrap().breps, before, "undo restores the body bit for bit");
    assert!(!f.text().contains("\nshell "));
}

/// The enclosure made by the shell: SR1520's box, `shell t=2`, the lip joined, SR1520's study.
fn shelled_enclosure() -> String {
    format!(
        "{}shell sh1 on=box t=2 open=[extrude cap_end 0 0]\n{}material m1 of=box lib=al-6061-t6\nstudy t1 of=box h=2.3\nsupport base study=t1 kind=fixed face=[extrude cap_start 0 0]\nload lid study=t1 face=[operand 1 [swept extrude ml0]] force=[0 50 0]\n",
        encl_until("sketch s2"),
        lip()
    )
}

#[test]
#[ignore = "release: the shelled enclosure's study is about 70,000 T10"]
fn frames_the_shelled_enclosure_said_and_studied() {
    let text = shelled_enclosure();
    let mut f = open(&text);
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.key("x");
    f.key("r");
    let job = f.v.study.take_job().expect("the study's job");
    let fc = doc_core::forecast_study(&job.study, job.tol).expect("the general road").expect("a forecast");
    let words = doc_core::forecast_words(&fc);
    println!("{words}");
    assert!(words.starts_with("meshing: about ") && words.contains(" MB, minutes; the thinnest wall "), "{words}");
    f.v.study.progress(&doc_core::Progress { stage: doc_core::StudyStage::Meshing, fraction: 0.0, words });
    shot(&f, "05-shelled-enclosure-forecast", "x, r (the enclosure made by the shell: what its mesh will cost, said first)");
    let mut f = open(&text);
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    shot(&f, "06-shelled-enclosure-studied", "x, r (the enclosure made by the shell, studied end to end)");
    for s in f.status() {
        println!("{s}");
    }
}

const FILLETED: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1524/encl-chain-study.vug");

/// The screen's own text runs, as thin_frames.rs writes them (the screen paints in capitals).
fn screen_words(f: &F, name: &str, keys: &str) -> String {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(dir().join(format!("{name}.png")), png).expect("write png");
    let l = study::layout(&f.v);
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    for r in &l.runs {
        words.push_str(&format!("{}\n", r.text));
    }
    std::fs::write(dir().join(format!("{name}.txt")), &words).expect("write words");
    words.replace('\n', " ").to_uppercase()
}

/// VOLMESH-THIN-FILLET (SR1555), THE CLOSING FRAME: SR1524's floor-filleted enclosure, refused ElementInverted after
/// 307 s before the cure, studied end to end at its own h 4 quarter 2: the forecast first, then the result with the
/// moved mid nodes said and the peak's trust.
#[test]
#[ignore = "release: the floor-filleted enclosure's study is about 130,000 T10"]
fn frames_the_floor_filleted_enclosure_studied() {
    let mut f = open(FILLETED);
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.key("x");
    f.key("r");
    let job = f.v.study.take_job().expect("the study's job");
    let fc = doc_core::forecast_study(&job.study, job.tol).expect("the general road").expect("a forecast");
    let words = doc_core::forecast_words(&fc);
    f.v.study.progress(&doc_core::Progress { stage: doc_core::StudyStage::Meshing, fraction: 0.0, words });
    screen_words(&f, "07-filleted-enclosure-forecast", "x, r (the floor-filleted enclosure: its cost said first)");
    let mut f = open(FILLETED);
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.key("x");
    f.key("r");
    let seen = f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    let w = screen_words(&f, "08-filleted-enclosure-studied", "x, r (the floor-filleted enclosure studied end to end: the moved mid nodes said)");
    println!("{w}");
    for p in seen.iter().filter(|p| p.words.starts_with("meshed")) {
        println!("{}", p.words);
    }
    assert!(w.contains("MID NODES WERE MOVED OFF A CURVED FACE"), "{w}");
}
