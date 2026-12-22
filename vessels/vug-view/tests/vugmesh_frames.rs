// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FORECAST-FACE-WORDS (LEDGER SR1564): THE FRAMES WHERE A WALL'S FACES ARE SAID, RE-MADE. The forecast and the thin-wall
//! refusal named a swept face by its sketch entity's number (`[operand 1 [swept extrude 58]]`); they name it by the
//! document's own words (`[operand 1 [swept extrude ma0]]`, the arc statement `ma0`), a word a person can type. Re-made
//! here, old -> new: vugthin/frames 01, 03, 04 and vugshell/frames 05, 07; each written with its words file to
//! docs/dev/evidence/wave36-seat/vugmesh/frames/. No study is solved: the forecast reads one surface (release:
//! `cargo test --release -p vug-view --test vugmesh_frames -- --ignored`).

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

const ENCLOSURE: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/encl-study.vug");
const FILLETED: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1524/encl-chain-study.vug");
const ENCL: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/encl-floor-arc.vug");

fn dir() -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugmesh/frames");
    std::fs::create_dir_all(&d).expect("the frames folder");
    d
}

/// Write the frame and its words (thin_frames.rs's shape): `keys` how the person got there, then every text run the screen
/// drew; returned as one line in capitals for the checks.
fn shot(f: &F, name: &str, keys: &str) -> String {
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
    std::fs::write(dir().join(format!("{name}.txt")), &words).expect("write words");
    words.replace("[panel] ", "").replace('\n', " ").to_uppercase()
}

fn host(mut f: F) -> F {
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f
}

/// The screen as the forecast reaches it: the study road's first words handed to the screen exactly as doc_core says
/// them, nothing meshed. Returns the forecast's words and the frame's.
fn forecast_frame(text: &str, name: &str, keys: &str) -> (String, String) {
    let mut f = host(open(text));
    f.key("x");
    f.key("r");
    let job = f.v.study.take_job().expect("the study's job");
    let fc = doc_core::forecast_study(&job.study, job.tol).expect("the general road").expect("a forecast");
    let words = doc_core::forecast_words(&fc);
    println!("{name}: {words}");
    f.v.study.progress(&doc_core::Progress { stage: doc_core::StudyStage::Meshing, fraction: 0.0, words: words.clone() });
    (words, shot(&f, name, keys))
}

/// Every `swept <op> <entity>` in `w` names its entity by a statement id `doc` declares, never a number.
fn entities_by_id(w: &str, doc: &str) -> bool {
    let ids: Vec<&str> = doc.lines().filter_map(|l| l.split_whitespace().nth(1)).collect();
    w.split("[swept ").skip(1).all(|t| {
        let e = t.split_whitespace().nth(1).unwrap_or("").trim_end_matches(']');
        !e.is_empty() && !e.chars().all(|c| c.is_ascii_digit()) && ids.contains(&e)
    })
}

/// SR1552's enclosure made by the shell (shell_frames.rs's text): SR1520's box, `shell t=2`, the lip joined, its study.
fn shelled_enclosure() -> String {
    let until: String = ENCL.lines().take_while(|l| !l.starts_with("sketch s2")).map(|l| format!("{l}\n")).collect();
    let lip: String = ENCL.lines().skip_while(|l| !l.starts_with("sketch s3")).take_while(|l| !l.starts_with("fillet ")).map(|l| format!("{l}\n")).collect();
    format!(
        "{until}shell sh1 on=box t=2 open=[extrude cap_end 0 0]\n{lip}material m1 of=box lib=al-6061-t6\nstudy t1 of=box h=2.3\nsupport base study=t1 kind=fixed face=[extrude cap_start 0 0]\nload lid study=t1 face=[operand 1 [swept extrude ml0]] force=[0 50 0]\n"
    )
}

#[test]
#[ignore = "release: the forecast reads the enclosures' surfaces (up to about 100,000 triangles)"]
fn frames_the_walls_in_the_documents_words() {
    let (w, said) = forecast_frame(ENCLOSURE, "01-enclosure-forecast", "x, r (vugthin/frames/01 re-made: the lip's faces by the document's words)");
    assert!(said.contains("THE THINNEST WALL 0.993 MM BETWEEN [OPERAND 1 [SWEPT EXTRUDE MA0]] AND [OPERAND 1 [SWEPT EXTRUDE NA0]]"), "{said}");
    assert!(entities_by_id(&w, ENCLOSURE), "{w}");
    let (w, _) = forecast_frame(FILLETED, "03-filleted-enclosure-forecast", "x, r (vugthin/frames/03 and vugshell/frames/07 re-made: the floor-filleted enclosure's cost, its wall in the document's words)");
    assert!(w.contains("the thinnest wall 0.435 mm between [") && entities_by_id(&w, FILLETED), "{w}");
    let shelled = shelled_enclosure();
    let (w, _) = forecast_frame(&shelled, "05-shelled-enclosure-forecast", "x, r (vugshell/frames/05 re-made: the enclosure made by the shell, its wall in the document's words)");
    assert!(w.contains("the thinnest wall 0.949 mm between [") && entities_by_id(&w, &shelled), "{w}");
    let capped = FILLETED.replace("study t1 of=box h=4 quarter=2", "study t1 of=box h=4 quarter=2 elements=400000");
    assert_ne!(capped, FILLETED);
    let mut f = host(open(&capped));
    f.key("x");
    f.key("r");
    f.run_here();
    let words = shot(&f, "04-filleted-enclosure-refused", "x, r (vugthin/frames/04 re-made: elements=400000 refused before any round, its wall in the document's words)");
    for s in f.status() {
        println!("{s}");
        if let Some(t) = s.split("ThinWall: the wall between ").nth(1) {
            assert!(entities_by_id(t.split(" is ").next().unwrap(), &capped), "{s}");
        }
    }
    assert!(words.contains("THINWALL"), "{words}");
}
