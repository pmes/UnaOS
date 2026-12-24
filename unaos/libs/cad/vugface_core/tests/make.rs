// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MAKE-VERIFY (LEDGER SR1955): the make view: `k`, the check it leaves, what it says and what it draws.

mod study_common;

use study_common::*;
use vugface_core::make::{Said, execute, lines};

fn doc(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../doc_core/tests/typed/{name}.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document")
}

/// `k`, and the check run as a face runs it.
fn make(f: &mut F) {
    assert!(f.key("k"));
    if let Some(job) = f.v.make.take_job() {
        assert!(f.v.make.wants(&job));
        let out = execute(&job, &mut |_| true);
        f.v.make.finish(&job, out);
    }
}

fn said(f: &F) -> String {
    lines(&f.v).into_iter().map(|l| l.0).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_checked_program_is_drawn_with_what_was_not_checked() {
    let mut f = open(&doc("contour-metal"));
    let bare = f.frame();
    make(&mut f);
    let t = said(&f);
    assert!(t.starts_with("checked: 37 moves, at most "), "{t}");
    for w in ["\nnot checked:\n", "nick at an edge under 0.45 mm, is not seen", "holder and the spindle's nose are not checked", "\no: tool 1 goes down along the outline at a slope here"] {
        assert!(t.contains(w), "{w}\n{t}");
    }
    // The path is on the glass in the active colour, and `k` takes it off again.
    let ink = |fr: &vugface_core::raster::Frame| fr.rgba.chunks(4).filter(|p| **p == vugface_core::raster::rgba(vugface_core::sketch::ACTIVE)).count();
    assert!(ink(&f.frame()) > ink(&bare) + 200, "{} {}", ink(&f.frame()), ink(&bare));
    assert!(f.key("k"));
    assert_eq!(f.frame().rgba, bare.rgba);
}

#[test]
fn a_program_that_spoils_the_part_is_refused_by_the_operation() {
    let mut f = open(&doc("pocket"));
    make(&mut f);
    let t = said(&f);
    assert!(t.starts_with("no program: o: move ") && t.contains("into the finished part"), "{t}");
    // No operation at all.
    let mut f = open(&lug_body());
    make(&mut f);
    assert!(said(&f).starts_with("no program: there is no program to check"), "{}", said(&f));
}

#[test]
fn a_check_nobody_waits_for_is_stopped_and_an_old_answer_is_not_shown() {
    let mut f = open(&doc("contour-metal"));
    assert!(f.key("k"));
    let job = f.v.make.take_job().expect("left");
    assert!(f.key("Escape"));
    assert!(!f.v.make.wants(&job));
    // It stops at the next move it is asked about, and its answer is dropped.
    let mut asked = 0;
    let out = execute(&job, &mut |_| {
        asked += 1;
        f.v.make.wants(&job)
    });
    assert_eq!(asked, 1);
    f.v.make.finish(&job, out);
    assert!(f.v.make.shown.is_none());
    // A document that changed under the view says so.
    make(&mut f);
    assert!(matches!(f.v.make.shown.as_ref().unwrap().said, Said::Checked(_)));
    f.v.design.journal.doc.stmts.pop();
    assert_eq!(said(&f), "the document has changed since; k twice makes the program again");
}
