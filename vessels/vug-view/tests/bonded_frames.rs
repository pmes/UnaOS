// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-MULTIMATERIAL (LEDGER SR1588): THE FRAMES a person sees of bodies glued where they touch: a steel insert in an
//! aluminium plate pulled at its end, a bimetal strip heated and drawn bent, two bodies that overlap refused. Written with
//! their words files to docs/dev/evidence/wave36-seat/feamulti/frames/ in release only, by name:
//! `cargo test --release -p vug-view --test bonded_frames -- --ignored`; a plain `cargo test` writes nothing.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn dir() -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/feamulti/frames");
    std::fs::create_dir_all(&d).expect("the frames folder");
    d
}

/// Write the frame and its words (vugmesh_frames.rs's shape); its text as one line in capitals.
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

/// The plate 40 x 20 x 5 of 6061 with a hole r 4, a steel insert filling it.
fn insert(study: &str) -> String {
    format!(
        "{HEAD}{}point hp sketch=s1 x=20 y=10\ncircle hole sketch=s1 centre=hp r=4\nextrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=5\n\
         sketch s2 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint pp sketch=s2 x=20 y=10\ncircle rim sketch=s2 centre=pp r=4\nextrude insert sketch=s2 outer=rim dir=[0 0 1] length=5\n\
         material m1 of=plate lib=al-6061-t6\nmaterial m2 of=insert lib=steel-s235\n{study}",
        rect("s1", 40.0, 20.0)
    )
}

fn strip(z: &str, study: &str) -> String {
    let two = rect("s2", 24.0, 2.0).replace("o=[0 0 0]", &format!("o=[0 0 {z}]"));
    format!(
        "{HEAD}{}{two}extrude steel sketch=s1 outer=s1l1 dir=[0 0 1] length=1\nextrude alu sketch=s2 outer=s2l1 dir=[0 0 1] length=1\n\
         material m1 of=steel lib=steel-s235\nmaterial m2 of=alu lib=al-6061-t6\n{study}",
        rect("s1", 24.0, 2.0)
    )
}

const HEATED: &str = "study t1 of=[steel alu] h=0.5\nsupport root study=t1 kind=fixed face=[swept extrude s1l4]\nload hot study=t1 temperature=60\n";

#[test]
#[ignore = "writes the frames; release"]
fn the_frames_of_bodies_glued_where_they_touch() {
    let mut f = open(&insert(
        "study t1 of=plate h=2.5 quarter=4\nsupport root study=t1 kind=fixed face=[swept extrude s1l4]\nload pull study=t1 face=[swept extrude s1l2] force=[4000 0 0]\n",
    ));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "g"]);
    let w = shot(&f, "01-insert-glued-in", "x, g (the insert glued into the plate's study)");
    assert!(w.contains("GLUED TOGETHER"), "{w}");
    f.key("r");
    let seen = f.run_here();
    let all = seen.iter().map(|p| p.words.as_str()).collect::<Vec<_>>();
    println!("{:?}", all.iter().filter(|w| w.contains("elements")).collect::<Vec<_>>());
    println!("{:?}", f.status());
    let w = shot(&f, "02-insert-result", "x, g, r");
    assert!(w.contains("GLUED WHERE THEY TOUCH") && w.contains("FACTOR OF SAFETY"), "{w}");
    let s = f.v.study.shown.as_ref().expect("a result");
    study::result_lines(&f.v, s).iter().for_each(|l| println!("{l}"));

    let mut f = open(&strip("1", HEATED));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    f.key("v");
    let w = shot(&f, "03-bimetal-strip-bent", "x, r, v (the deformed shape)");
    assert!(w.contains("DEFORMED"), "{w}");
    let s = f.v.study.shown.as_ref().expect("a result");
    study::result_lines(&f.v, s).iter().for_each(|l| println!("{l}"));

    let mut f = open(&strip("0.5", HEATED));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    let w = shot(&f, "04-overlap-refused", "x, r");
    assert!(w.contains("TAKE THE SAME SPACE"), "{w}");
}
