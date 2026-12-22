// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-BONDED-KINDS (SR1706), FACE-HELP-CLIPPED (SR1659): THE FRAMES: a layered bar's first frequency and its buckling; the key help. Painted by the face core's own `raster::render`, written with their words to
//! docs/dev/evidence/wave36-seat/feabond/frames/ (the shape of tests/contact_frames.rs); release and `#[ignore]`. The documents are
//! kept beside them in parts/.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::help::Help;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/feabond")
}

fn shot(f: &F, name: &str, keys: &str) -> String {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    if let Some(h) = f.v.help {
        // The help lies over the frame: its page is what is read.
        Help::pages(fr.width, fr.height, f.v.study.open)[h.page].iter().for_each(|l| words.push_str(&format!("{l}\n")));
    } else {
        let l = study::layout(&f.v);
        let x0 = study::panel_x0(fr.width);
        let mut runs = l.runs.clone();
        runs.sort_by(|a, b| (a.x >= x0).cmp(&(b.x >= x0)).then(a.y.total_cmp(&b.y)));
        for r in &runs {
            words.push_str(&format!("{}{}\n", if r.x >= x0 { "[panel] " } else { "" }, r.text));
        }
        if let Some(k) = &f.v.study.kind {
            words.push_str("\nevery line of the result:\n");
            study::kind_lines(&f.v, k).iter().for_each(|x| words.push_str(&format!("{x}\n")));
        }
    }
    std::fs::write(evidence().join(format!("frames/{name}.txt")), &words).expect("write words");
    words
}

fn studied(part: &str) -> F {
    let text = std::fs::read_to_string(evidence().join("parts").join(part)).expect("the part");
    let mut f = open_at(&text, (960, 600));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    f.key("k");
    f.run_here();
    f
}

#[test]
#[ignore = "release: two studies of a layered bar and their coarser meshes"]
fn frames_a_layered_bar_rings_and_buckles() {
    let f = studied("layered-bar-frequency.vug");
    let w = shot(&f, "01-layered-bar-frequency", "x, r, k on parts/layered-bar-frequency.vug (steel between aluminium, glued, one end held)");
    println!("{w}");
    assert!(w.contains("the masses: left ") && w.contains("the bodies are glued"));
    let f = studied("layered-column-buckling.vug");
    let w = shot(&f, "02-layered-column-buckling", "x, r, k on parts/layered-column-buckling.vug (the same bar pressed end on with 1 kN)");
    println!("{w}");
    assert!(w.contains("trust: on the coarser mesh") && w.contains("times the loads") && w.contains("the bodies are glued"));
}

/// FACE-HELP-CLIPPED (SR1659): the key help, every row whole.
#[test]
#[ignore = "writes the committed frames"]
fn frames_the_key_help_whole() {
    let mut f = open_at(&lug(5.0, 4), (960, 600));
    f.key("?");
    shot(&f, "03-keys-modeller", "? (the modeller's keys, its first page)");
    f.key("?");
    shot(&f, "04-keys-modeller-2", "?, ? (its second page)");
    f.keys(&["Escape", "x", "?"]);
    let w = shot(&f, "05-keys-study", "x, ? (the study screen's keys)");
    assert!(w.split_whitespace().collect::<Vec<_>>().join(" ").contains("ENTER SETS IT"), "{w}");
}
