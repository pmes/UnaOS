// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MAKE-VERIFY (LEDGER SR1955): the make view: `q`, the check it leaves, what it says and what it draws.

mod study_common;

use study_common::*;
use vugface_core::make::{Said, execute, lines};

fn doc(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../doc_core/tests/typed/{name}.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document")
}

/// `q`, and the check run as a face runs it.
fn make(f: &mut F) {
    assert!(f.key("q"));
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
    // The path is on the glass in the active colour, and `q` takes it off again.
    let ink = |fr: &vugface_core::raster::Frame| fr.rgba.chunks(4).filter(|p| **p == vugface_core::raster::rgba(vugface_core::sketch::ACTIVE)).count();
    assert!(ink(&f.frame()) > ink(&bare) + 200, "{} {}", ink(&f.frame()), ink(&bare));
    assert!(f.key("q"));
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
    assert!(f.key("q"));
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
    assert_eq!(said(&f), "the document has changed since; q twice makes the program again");
}

/// A printed part (MAKE-PRINT, SR1961): one layer in ten is drawn, where the part stands and not where the bed is, and it says so.
#[test]
fn a_printed_part_is_drawn_one_layer_in_several() {
    let t = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugmake/parts/04-bracket-printed.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document");
    let mut f = open(&t);
    make(&mut f);
    let s = said(&f);
    assert!(s.starts_with("checked: 125684 moves, at most ") && s.contains(" mm3 of plastic\n") && s.ends_with("one layer in 10 is drawn, of 250"), "{s}");
    use doc_core::make::make_core::Move;
    let beads: Vec<_> = f.v.make.shown.as_ref().unwrap().moves.iter().filter_map(|m| if let Move::Extrude { to, .. } = m { Some(*to) } else { None }).collect();
    let mut z: Vec<i64> = beads.iter().map(|q| (q.z * 1000.0).round() as i64).collect();
    z.sort();
    z.dedup();
    assert_eq!((z.len(), z[0], z[24]), (25, 2000, 50000));
    assert!(beads.iter().all(|q| q.x > 0.0 && q.x < 60.0 && q.y > 0.0 && q.y < 40.0));
}

/// HELM-CHECKED (SR1962): a check of more than two seconds says so before any of it is done; a short one does not.
#[test]
fn a_long_check_says_so_before_it_is_begun() {
    let mut f = open(&doc("contour-metal"));
    assert!(f.key("q"));
    assert_eq!(lines(&f.v).len(), 2, "{}", said(&f)); // the line of the check, and the document's own note
    let wheel = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugmake2/parts/01-hand-wheel-boss.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document");
    let mut f = open(&wheel);
    assert!(f.key("q"));
    let t = said(&f);
    // Old -> new (BREP-MESH-STOP, SR1991): ", and that stretch cannot be stopped once begun: Esc closes this view at once, and the next check waits for it" -> "; Esc stops it".
    assert!(t.starts_with("making: checking the program against the stock and the part, 0 percent\nlaying this part out takes more than two seconds; Esc stops it"), "{t}");
    let job = f.v.make.take_job().expect("left, not begun");
    // And it does: told to stop at the third question, it is asked no fourth and there is no answer; nothing of the document or of the view is changed by it.
    let (doc, before) = (f.v.design.journal.doc.clone(), said(&f));
    let mut asked = 0;
    let r = vugface_core::make::execute(&job, &mut |_| { asked += 1; asked < 3 });
    assert!(matches!(&r, Err(e) if e.refusal == doc_core::make::make_core::Refusal::Stopped) && asked == 3, "{asked} {r:?}");
    assert!(f.v.design.journal.doc == doc && said(&f) == before);
    assert!(f.key("Escape") && f.v.make.shown.is_none(), "Esc closes the view, and with it goes the check");
}

/// MAKE-SIDES (SR1964): both sides' answers under their names, and the second's path where the part stands in the drawing.
#[test]
fn a_document_of_two_sides_says_both_and_draws_both() {
    let t = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugmake2/parts/03-flange-two-sides.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document");
    let mut f = open(&t);
    make(&mut f);
    let s = said(&f);
    assert!(s.starts_with("the first side:\nchecked: "), "{s}");
    let i = s.find("\nside back:\nchecked: ").expect("the second side");
    assert!(s[i..].contains("\nnot checked:\n- the first side is taken to have been run to its end, and the part to be set down for side back just so: "), "{s}");
    // The seats are cut from below the drawing's plate: their floors at 6, their ways in under 0.
    use doc_core::make::make_core::Move;
    let shown = f.v.make.shown.as_ref().unwrap();
    let cut: Vec<f64> = shown.moves.iter().filter_map(|m| if let Move::Linear { to, .. } = m { Some(to.z) } else { None }).collect();
    let at = shown.moves.iter().position(|m| *m == Move::Home).expect("between the two");
    assert!(shown.moves[at..].iter().all(|m| !matches!(m, Move::Arc { .. })) && cut.iter().any(|z| (z - 6.0).abs() < 1e-9));
    let fast: Vec<f64> = shown.moves[at..].iter().filter_map(|m| if let Move::Rapid { to } = m { Some(to.z) } else { None }).collect();
    assert!(fast.iter().all(|z| *z <= 0.0) && fast.contains(&-30.0), "{fast:?}");
    // A step of the second side that is not made is what is said.
    let mut f = open(&t.replace("tool number=2 kind=flat_end dc=6 ", "tool number=2 kind=flat_end dc=12 "));
    make(&mut f);
    assert!(said(&f).starts_with("no program: seats: "), "{}", said(&f));
}

/// MAKE-THREAD-CUT (SR1968): a lathe's program, its thread's passes among it, is drawn where the part stands in the drawing.
#[test]
fn a_thread_is_drawn_on_its_shaft() {
    let t = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugmake2/parts/05-threaded-stud.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document");
    let mut f = open(&t);
    make(&mut f);
    assert!(said(&f).starts_with("checked: 182 moves, "), "{}", said(&f));
    let shown = f.v.make.shown.as_ref().unwrap();
    let on: Vec<_> = shown.moves.iter().filter_map(|m| if let doc_core::make::make_core::Move::Thread { to, .. } = m { Some(*to) } else { None }).collect();
    // The shaft stands up along z, its free end at 42: the passes end at 20.8 on it and come out 2 lower.
    assert_eq!(on.len(), 38);
    for (k, q) in on.iter().enumerate() {
        let r = q.x.hypot(q.y);
        assert!((q.z - if k % 2 == 0 { 20.8 } else { 18.8 }).abs() < 1e-9 && r > 4.9 && r < 6.3, "{q:?}");
    }
}
