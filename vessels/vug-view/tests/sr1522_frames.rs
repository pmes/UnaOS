// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MESH-QUADRIC (LEDGER SR1522): THE CLOSING CASE'S FRAMES. The stepped shaft of the SR1520 measure (vugnext
//! design.md): revolved r 12 x 30 then r 8 x 30 about x, steel-s235, its x = 0 end fixed, 500 N across its x = 60 end.
//! Plain, its peak sits on the sharp shoulder and the screen gives no number there; with the shoulder fillet r 1 (a
//! torus face) and the end chamfer 1 x 1 (a cone face), which the general mesher refused by name before this arc, the
//! study runs end to end and its peak is a number in the fillet with its trust in words.
//!
//! Each frame is the study screen after the keys in its words file, painted by the face core's own `raster::render`,
//! written with its words file to docs/dev/evidence/wave36-seat/vugnext/frames/. The filleted study is about 166,000
//! degrees of freedom: release only (`cargo test --release -p vug-view --test sr1522_frames -- --ignored`).

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn dir() -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugnext/frames");
    std::fs::create_dir_all(&d).expect("the frames folder");
    d
}

/// Write the frame and its words: `keys` how the person got there, then every text run the screen drew.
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

/// The shaft: its profile in the xz plane revolved a full turn about x; `features` after the revolve; then its study.
fn shaft(features: &str, study: &str) -> String {
    format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 -1 0] x=[1 0 0]\npoint a sketch=s1 x=0 y=0\npoint b sketch=s1 x=60 y=0\n\
         point c sketch=s1 x=60 y=8\npoint d sketch=s1 x=30 y=8\npoint e sketch=s1 x=30 y=12\npoint f sketch=s1 x=0 y=12\n\
         line l1 sketch=s1 a=a b=b\nline l2 sketch=s1 a=b b=c\nline l3 sketch=s1 a=c b=d\nline l4 sketch=s1 a=d b=e\n\
         line l5 sketch=s1 a=e b=f\nline l6 sketch=s1 a=f b=a\n\
         revolve sh sketch=s1 outer=l1 axis_o=[0 0] axis_d=[1 0] angle=6.283185307179586\n{features}\
         material m1 of=sh lib=steel-s235\nstudy t1 of=sh {study}\nsupport root study=t1 kind=fixed face=[swept revolve l6]\n\
         load tip study=t1 face=[swept revolve l2] force=[0 0 -500]\n"
    )
}

#[test]
#[ignore = "release: the filleted shaft's study is about 166,000 degrees of freedom"]
fn frames_the_stepped_shaft_plain_and_filleted() {
    let mut p = host(open(&shaft("", "h=3")));
    p.key("x");
    p.key("r");
    p.run_here();
    assert!(study::is_current(&p.v), "{:?}", p.v.study.status);
    shot(&p, "01-shaft-sharp-shoulder", "x, r (the plain stepped shaft: its peak on the sharp shoulder, no number there)");
    let filleted = "chamfer ch on=sh edges=[[edge [swept revolve l2] [swept revolve l3]]] d1=1 d2=1\n\
                    fillet fs on=ch edges=[[edge [swept revolve l3] [swept revolve l4]]] r=1\n";
    let mut f = host(open(&shaft(filleted, "h=3 quarter=2")));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    shot(&f, "02-shaft-filleted-shoulder", "x, r (the same shaft, its shoulder filleted r 1 and its end chamfered 1 x 1: meshed through the torus and the cone)");
}
