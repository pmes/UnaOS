// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYFACE (LEDGER SR1443): setting up a study on the model by hand.
//!
//! * Every statement the document can hold is made by keys and clicks alone: the first study asks the material first
//!   (picked from the library), then each of the seven support kinds and the six load kinds is made on a picked face
//!   or point with its numbers typed; the document's text is asserted line by line.
//! * A row is edited (its face kept with Enter, its value retyped) and removed (Delete; `u` brings it back).
//! * The screen yields to an open edit (no key of its own acts there), and the help shows its keys only while open.
//! * MEASURE C4: every key the open screen takes is checked against SHORTCUTS: the ones it shadows are exactly
//!   `study::SHADOWS`.

mod study_common;

use study_common::*;
use vugface_core::study::{self, Mode};

/// The face words of the lug, as the document writes them.
const END: &str = "[swept extrude s1l2]";
const HOLE: &str = "[swept extrude h1]";
const TOP: &str = "[extrude cap_end 0 0]";

#[test]
fn every_statement_is_made_by_keys_and_clicks_alone() {
    let mut f = open(&lug_body());
    assert!(f.key("x"), "x opens the screen");
    assert!(f.v.study.open);
    assert_eq!(f.rows(), vec!["no study of the body yet: Enter makes one (it asks for the material first)"]);
    f.key("Return");
    assert!(matches!(f.v.study.mode, Mode::Choose { .. }), "the material first");
    assert!(f.status()[0].starts_with("choose the material"), "{:?}", f.status());
    f.keys(&["Down", "Down", "Return"]); // al-6061-t6
    let t = f.text();
    assert!(t.contains("material m1 of=lug lib=al-6061-t6\n") && t.contains("study t1 of=lug h=1 quarter=4\n"), "{t}");
    let rows = f.rows();
    assert!(rows[0].starts_with("study t1 of lug: element size h 1 mm, 4 segments per quarter turn of a curve"), "{rows:?}");
    assert!(rows[1].starts_with("material m1: al-6061-t6 (E "), "{rows:?}");

    // The seven supports.
    let add_support = |f: &mut F, kind: usize| {
        f.row_to("+ support");
        f.key("Return");
        for _ in 0..kind {
            f.key("Down");
        }
        f.key("Return");
    };
    add_support(&mut f, 0); // fixed
    assert!(f.status()[0].starts_with("click a face for the fixed support"), "{:?}", f.status());
    f.click_face(END);
    add_support(&mut f, 1); // roller
    f.click_face(TOP);
    add_support(&mut f, 2); // cylinder: radial yes, axial toggled to yes, tangential no
    f.click_face(HOLE);
    f.keys(&["Down", "Right", "Return"]);
    add_support(&mut f, 3); // moved
    f.click_face(END);
    f.typed("0.1 0 0");
    f.key("Return");
    add_support(&mut f, 4); // cylinder-moved
    f.click_face(HOLE);
    f.key("Return");
    f.typed("0 0 0.05");
    f.key("Return");
    add_support(&mut f, 5); // point at the corner (60, 20, 2), holding x and z
    f.click_point([60.0, 20.0, 2.0]);
    f.keys(&["Down", "Right", "Return"]);
    add_support(&mut f, 6); // point-moved at (60, 0, 0)
    f.click_point([60.0, 0.0, 0.0]);
    f.key("Return");
    f.typed("0 0 -0.01");
    f.key("Return");
    let t = f.text();
    for want in [
        "support support1 study=t1 kind=fixed face=[swept extrude s1l2]\n",
        "support support2 study=t1 kind=roller face=[extrude cap_end 0 0]\n",
        "support support3 study=t1 kind=cylinder face=[swept extrude h1] radial=yes axial=yes tangential=no\n",
        "support support4 study=t1 kind=moved face=[swept extrude s1l2] by=[0.1 0 0]\n",
        "support support5 study=t1 kind=cylinder-moved face=[swept extrude h1] radial=yes tangential=no by=[0 0 0.05]\n",
        "support support6 study=t1 kind=point at=[60 20 2] axes=[x z]\n",
        "support support7 study=t1 kind=point-moved at=[60 0 0] axes=[x y z] by=[0 0 -0.01]\n",
    ] {
        assert!(t.contains(want), "{want}\n{t}");
    }

    // The six loads.
    let add_load = |f: &mut F, kind: usize| {
        f.row_to("+ load");
        f.key("Return");
        for _ in 0..kind {
            f.key("Down");
        }
        f.key("Return");
    };
    add_load(&mut f, 0); // force
    f.click_face(END);
    f.typed("0 -100 0");
    f.key("Return");
    add_load(&mut f, 1); // pressure
    f.click_face(TOP);
    f.typed("2.5");
    f.key("Return");
    add_load(&mut f, 2); // bearing
    f.click_face(HOLE);
    f.typed("-2000 0 0");
    f.key("Return");
    add_load(&mut f, 3); // remote: face, force, the point
    f.click_face(END);
    f.typed("0 0 -50");
    f.key("Return");
    f.click_point([0.0, 0.0, 0.0]);
    add_load(&mut f, 4); // moment
    f.click_face(END);
    f.typed("0 0 500");
    f.key("Return");
    add_load(&mut f, 5); // gravity: no face
    assert!(f.status()[0].starts_with("gravity (mm/s², three numbers)"), "{:?}", f.status());
    f.key("Return");
    let t = f.text();
    for want in [
        "load load1 study=t1 face=[swept extrude s1l2] force=[0 -100 0]\n",
        "load load2 study=t1 face=[extrude cap_end 0 0] pressure=2.5\n",
        "load load3 study=t1 face=[swept extrude h1] bearing=[-2000 0 0]\n",
        "load load4 study=t1 face=[swept extrude s1l2] remote=[0 0 -50] at=[0 0 0]\n",
        "load load5 study=t1 face=[swept extrude s1l2] moment=[0 0 500]\n",
        "load load6 study=t1 gravity=[0 0 -9810]\n",
    ] {
        assert!(t.contains(want), "{want}\n{t}");
    }
    let rows = f.rows();
    println!("{}", rows.join("\n"));
    assert!(rows.iter().any(|r| r == "load load1: force [0 -100 0] N on [swept extrude s1l2] (plane, 40.00 mm²)"), "{rows:?}");
    assert!(rows.iter().any(|r| r.starts_with("support support3: cylinder (radial yes, axial yes, tangential no) on [swept extrude h1] (cylinder, ")), "{rows:?}");
    assert!(rows.iter().any(|r| r == "load load6: gravity [0 0 -9810] mm/s²"), "{rows:?}");
    // Nothing that can be picked was typed: the face words above came from clicks, the points from clicks (snapped).
}

#[test]
fn a_row_is_edited_and_removed_and_undo_brings_it_back() {
    let mut f = open(&lug(5.0, 4));
    f.key("x");
    f.row_to("load pin");
    f.key("Return");
    assert!(f.status()[0].starts_with("click a face for the bearing load (Enter keeps it)"), "{:?}", f.status());
    f.key("Return"); // keeps the hole
    f.typed("-3000 0 0");
    f.key("Return");
    assert!(f.text().contains("load pin study=t1 face=[swept extrude h1] bearing=[-3000 0 0]\n"), "{}", f.text());
    f.row_to("study t1");
    f.key("Return");
    f.typed("2.5");
    f.key("Return");
    f.key("Return"); // the quarter kept at 4
    f.keys(&["Return", "Return"]); // FEA-KINDS (SR1495): the kind kept (a stress study), the modes kept (none)
    assert!(f.text().contains("study t1 of=lug h=2.5 quarter=4\n"), "{}", f.text());
    f.row_to("support root");
    f.key("Delete");
    assert!(!f.text().contains("support root"), "removed");
    f.key("u");
    assert!(f.text().contains("support root study=t1 kind=fixed face=[swept extrude s1l2]\n"), "u brings it back");
    // A typed value that is not three numbers is refused in words and nothing changes.
    f.row_to("load pin");
    f.key("Return");
    f.key("Return");
    f.typed("1 2");
    f.key("Return");
    assert!(f.status().iter().any(|s| s == "bearing force: type three numbers (N), e.g. 0 -100 0"), "{:?}", f.status());
    f.key("Escape");
    assert_eq!(f.v.study.mode, Mode::Rows);
}

#[test]
fn the_pointer_names_the_face_and_its_statement() {
    let mut f = open(&lug(5.0, 4));
    f.key("x");
    let (x, y) = f.pixel_of(END);
    f.hover(x, y);
    let h = f.v.study.hover.clone().expect("a reading");
    assert_eq!(h.words, "[swept extrude s1l2]: plane, 40.00 mm²; support root: fixed");
    let (x, y) = f.pixel_of(TOP);
    f.hover(x, y);
    assert!(f.v.study.hover.as_ref().unwrap().words.starts_with("[extrude cap_end 0 0]: plane, "), "{:?}", f.v.study.hover);
}

#[test]
fn the_screen_yields_to_an_open_edit_and_the_help_follows_it() {
    // An open sketch: x is not the screen's, and an open screen paints nothing over the sketch.
    let mut s = open(&lug(5.0, 4));
    s.key("x");
    s.key("Escape");
    assert!(!s.v.study.open);
    s.hover(300.0, 300.0);
    s.key("l");
    assert!(s.v.design.face.is_some(), "a sketch is open");
    s.key("x");
    assert!(!s.v.study.open, "x does not open the screen over a sketch");
    s.v.study.open = true;
    assert!(vugface_core::study::layout(&s.v).runs.is_empty(), "an open screen yields to the sketch");
    let mut f = open(&lug(5.0, 4));
    // An open tree row edit takes every key, x included.
    f.key("t");
    let i = f.v.design.journal.doc.stmts.iter().position(|s| s.id() == Some("lug")).unwrap();
    f.v.design.journal.cursor = i;
    f.key("Return");
    assert!(f.v.design.journal.edit.is_some());
    f.key("x");
    assert!(!f.v.study.open, "x typed into the edit");
    f.key("Escape");
    f.key("t");
    // The help: the base table closed, the study's keys open.
    f.key("?");
    let help = |study: bool| vugface_core::help::Help::pages(960, 600, study).concat();
    let base = help(false);
    assert!(base.iter().any(|r| r.starts_with("X ")), "SHORTCUTS names x");
    f.key("Escape");
    f.key("x");
    let open_rows = help(true);
    assert!(open_rows[0].starts_with("X ") && open_rows[0].contains("CLOSE THE STUDY SCREEN"));
}

/// FACE-HELP-CLIPPED (SR1659): every row of both tables is whole at every width a window has, no line is longer than the panel holds,
/// a row is never parted between two pages, and `?` walks them all and closes.
#[test]
fn the_key_help_says_every_row_whole() {
    use vugface_core::help::{Help, SHORTCUTS};
    let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase();
    for (w, h) in [(640, 480), (960, 600), (1920, 1080), (480, 200)] {
        for (study, table) in [(false, SHORTCUTS), (true, study::KEYS)] {
            let pages = Help::pages(w, h, study);
            let cols = ((w as f32 - Help::x0(w) - 8.0) / 8.0) as usize;
            let mut at = 0;
            for p in &pages {
                assert!(p.len() <= vugface_core::journal::panel_fit(h), "{w}x{h}: {} lines", p.len());
                assert!(p.iter().all(|l| l.trim_end().chars().count() <= cols), "{w}: past {cols}");
                // The page is whole rows of the table: their keys down one column, their words down the other.
                let kw = table.iter().map(|(k, _)| k.chars().count()).max().unwrap().min(cols / 2);
                let col = |f: &dyn Fn(&str) -> String| flat(&p.iter().map(|l| f(l)).collect::<Vec<_>>().join(" "));
                let (keys, words) = (col(&|l| l.chars().take(kw).collect()), col(&|l| l.chars().skip(kw).collect()));
                let from = at;
                while at < table.len() && words.contains(&flat(table[at].1)) {
                    at += 1;
                }
                let rows = &table[from..at];
                assert_eq!(keys, flat(&rows.iter().map(|r| r.0).collect::<Vec<_>>().join(" ")), "{w}x{h}");
                assert_eq!(words, flat(&rows.iter().map(|r| r.1).collect::<Vec<_>>().join(" ")), "{w}x{h}");
            }
            assert_eq!(at, table.len(), "{w}x{h}: every row is said");
            let mut open = None;
            for p in 0..pages.len() {
                open = Help::next(open, (w, h), study);
                assert_eq!(open, Some(Help { page: p }));
            }
            assert_eq!(Help::next(open, (w, h), study), None);
            println!("{w}x{h} study {study}: {} rows, {} lines, {} pages", table.len(), pages.iter().map(Vec::len).sum::<usize>(), pages.len());
        }
    }
}

/// MEASURE C4: the open screen's keys against SHORTCUTS. A study key a base row names is shadowed while the screen is
/// open: the list must be exactly `study::SHADOWS` (x is free in the base table: it is the screen's own row).
#[test]
fn every_key_the_screen_takes_is_checked_against_shortcuts() {
    let split = |k: &str| -> Vec<String> { k.split(" / ").flat_map(|p| p.split(' ')).map(|p| p.trim().trim_end_matches(',').to_string()).filter(|p| !p.is_empty()).collect() };
    let mut base: Vec<String> = Vec::new();
    for (k, _) in vugface_core::help::SHORTCUTS {
        if *k == "x" {
            continue;
        }
        base.extend(split(k));
    }
    let named = |k: &str| base.iter().any(|b| b == k || (k == "Esc" && b == "Escape") || (k == "BackSpace" && b == "Backspace"));
    let mut shadowed: Vec<String> = Vec::new();
    for (k, _) in study::KEYS {
        if k.starts_with("h 1 3 7") || *k == "click" || *k == "pointer" || *k == "x" {
            continue;
        }
        let parts = split(k);
        if parts.iter().any(|p| named(p)) {
            shadowed.push(k.to_string());
        }
    }
    // Tab is taken inside a list only (the Up / Down row says so); it is declared, and SHORTCUTS names it.
    assert!(named("Tab") && study::SHADOWS.iter().any(|(k, _)| *k == "Tab"));
    let declared: Vec<String> = study::SHADOWS.iter().map(|(k, _)| k.to_string()).filter(|k| *k != "Tab").collect();
    println!("| key (screen open) | shadows | base meaning |");
    for (k, _) in study::KEYS {
        let s = study::SHADOWS.iter().find(|(x, _)| x == k).map(|(_, m)| *m).unwrap_or("nothing");
        println!("| {k} | {} | {s} |", if s == "nothing" { "no" } else { "yes" });
    }
    for k in &shadowed {
        assert!(study::SHADOWS.iter().any(|(x, _)| x == k), "{k} shadows a base key and is not declared");
    }
    for k in &declared {
        assert!(shadowed.contains(k), "{k} is declared shadowing but SHORTCUTS names no such base key: {shadowed:?}");
    }
    // MODEL-KEYS (SR1649): v was free and is the sweep's in a sketch now, so it is declared; the two never meet
    // (tests/model_keys.rs `v_is_the_sketch_s_while_one_is_open`).
    assert!(shadowed.iter().any(|s| s == "v"));
    assert!(!shadowed.iter().any(|s| s == "k / Shift+k"), "k / Shift+k is free in the base table");
}
