// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THREAD-CALLOUT (LEDGER SR1671): the thread tool (`m`) by a person's hands: the cursor on a shaft or a hole, the size it takes offered,
//! ONE `thread` statement, no change of the solid nor of the STEP file it leaves as; the refusals' sentences; the lines drawn at the basic
//! minor diameter where the eye has them and nowhere else; and a study's words that the thread is not modelled.

mod study_common;

use study_common::*;
use vugface_core::export::{Format, export};
use vugface_core::raster::{Frame, rgba};
use vugface_core::sketch::INK;
use vugface_core::study;
use vugface_core::thread::parse;

fn bolt(r: f64) -> String {
    format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p1 sketch=s1 x=0 y=0\ncircle c1 sketch=s1 centre=p1 r=7\nextrude bolt sketch=s1 outer=c1 dir=[0 0 1] length=6\n\
         sketch s2 o=[0 0 6] z=[0 0 1] x=[1 0 0]\npoint p2 sketch=s2 x=0 y=0\ncircle c2 sketch=s2 centre=p2 r={r}\nextrude shank sketch=s2 outer=c2 dir=[0 0 1] length=34 as=join into=bolt\n"
    )
}
const SHANK: &str = "[operand 1 [swept extrude c2]]";
const BORE: &str = "[operand 1 [swept revolve h1.bore]]";

fn nut(d: f64) -> String {
    format!("{HEAD}{}extrude nut sketch=s1 outer=s1l1 dir=[0 0 1] length=8\nhole h1 on=nut face=[extrude cap_end 0 0] at=[15 15] d={d} depth=thru\n", rect("s1", 30.0, 30.0))
}

fn on(f: &mut F, word: &str) {
    let (x, y) = f.pixel_of(word);
    f.hover(x, y);
}

/// The pixels two frames differ at, and how many of them the second draws in the ink.
fn new_ink(a: &Frame, b: &Frame) -> (usize, usize) {
    let ink = rgba(INK);
    a.rgba.chunks(4).zip(b.rgba.chunks(4)).filter(|(p, q)| p != q).fold((0, 0), |n, (_, q)| (n.0 + 1, n.1 + (q == ink) as usize))
}

#[test]
fn m_notes_the_thread_a_shaft_takes() {
    let mut f = open(&bolt(4.0));
    let (before, solid) = (f.text(), f.v.design.body.as_ref().unwrap().breps[0].clone());
    on(&mut f, SHANK);
    assert!(f.key("m"));
    let t = f.v.thread.clone().expect("the tool");
    assert_eq!((t.offer, t.inside, t.wide), (Some("M8"), false, 8.0));
    assert!(!f.key("b") && f.v.hole.is_none() && !f.key("g") && f.v.grid.is_none(), "another tool stays shut");
    assert!(f.key("Return"));
    assert!(f.v.thread.is_none());
    assert_eq!(f.text(), format!("{before}thread th1 on=bolt face={SHANK} std=M8\n"));
    let row = f.v.design.journal.rows().last().cloned().unwrap().to_lowercase();
    assert!(row.ends_with("std=m8 = m8 x 1.25, minor diameter 6.647 mm (iso 262; recalled, not checked against the standard)"), "{row}");
    // The solid is the one it was, and so is the file it leaves as.
    let now = &f.v.design.body.as_ref().unwrap().breps[0];
    assert_eq!(*now, solid);
    let step = |b| export(b, Format::Step, "bolt", "2026-12-22T00:00:00", brep_core::Tol::DEFAULT).unwrap().bytes;
    assert_eq!(step(now), step(&solid));
    assert_eq!(f.v.design.journal.threads.len(), 1);
    f.key("u");
    assert_eq!((f.text(), f.v.design.journal.threads.len()), (before.clone(), 0));
    f.key("U");
    assert_eq!(f.v.design.journal.threads.len(), 1);
    f.key("u");
    // A fine pitch on the size offered, 20 long from the end by the click.
    let (x, y) = f.v.project_f64([0.0, 0.0, 38.0]).unwrap();
    f.hover(x, y);
    f.key("m");
    f.typed("x1,20");
    f.key("Return");
    assert_eq!(f.text(), format!("{before}thread th1 on=bolt face={SHANK} std=M8 pitch=1 length=20 at=[0 0 40]\n"));
    let mut classed = f.v.design.journal.threads[0].clone();
    classed.text = "M8 x 1 - 6g".into();
    // Old -> new (THREADS-FINE, SR1692): the class was left out, for the screen had capitals only; it is drawn as written.
    assert_eq!(vugface_core::thread::drawn(&classed), ("M8 X 1".to_string(), Some("6g")));
    classed.text = "M8 x 1 - 6q".into();
    assert_eq!(vugface_core::thread::drawn(&classed), ("M8 X 1".to_string(), None), "no glyph: left out, never drawn wrong");
    // Written, read and opened again, it draws again.
    assert_eq!(open(&f.text()).v.design.journal.threads, f.v.design.journal.threads);
}

#[test]
fn m_in_a_hole_and_what_it_says_no_to() {
    let mut f = open(&nut(6.75));
    on(&mut f, BORE);
    f.key("m");
    assert_eq!((f.v.thread.as_ref().unwrap().offer, f.v.thread.as_ref().unwrap().inside), (Some("M8"), true));
    f.key("Return");
    assert!(f.text().ends_with(&format!("thread th1 on=nut face={BORE} std=M8\n")), "{}", f.text());
    // Nine wide: nothing offered, and each refusal its sentence, the document unchanged and the tool open.
    let mut f = open(&nut(9.0));
    let before = f.text();
    on(&mut f, "[operand 0 [extrude cap_end 0 0]]");
    f.key("m");
    assert_eq!(f.v.thread.as_ref().unwrap().note.as_deref(), Some("point at the side of a round shaft or the wall of a round hole"));
    let (x, y) = f.pixel_of(BORE);
    f.click(x, y);
    assert_eq!(f.v.thread.as_ref().unwrap().offer, None);
    for (t, says) in [
        ("", "type a size from M1.6 to M30 (M8), a fine pitch behind an x (M8x1), and a length behind a comma if only part is threaded (M8,20)"),
        ("M7", "type a size from M1.6 to M30 (M8), a fine pitch behind an x (M8x1), and a length behind a comma if only part is threaded (M8,20)"),
        ("M8", "M8 x 1.25 is tapped in a hole 6.647 to 6.8 mm wide (8 - 1.25 is 6.75, and the drill charts give 6.8), and this one is 9 mm; bore it 6.8 mm"),
        ("M10x1,9", "the thread is 9 mm long and the face 8 mm; give a length above 0 and no longer than the face"),
    ] {
        f.typed(t);
        f.key("Return");
        assert_eq!(f.v.thread.as_ref().expect("the tool stays open").note.as_deref(), Some(says), "{t}");
        assert_eq!(f.text(), before, "{t}");
    }
    f.typed("M10x1");
    f.key("Return");
    assert!(f.text().ends_with(&format!("thread th1 on=nut face={BORE} std=M10 pitch=1\n")));
    f.key("m");
    assert!(f.key("Escape") && f.v.thread.is_none());
}

#[test]
fn what_is_typed_reads_as_a_thread() {
    assert_eq!(parse("M8", None), Some(("M8", None, None)));
    assert_eq!(parse("m2.5X0.35,4", None), Some(("M2.5", Some(0.35), Some(4.0))));
    assert_eq!(parse("x1", Some("M8")), Some(("M8", Some(1.0), None)));
    assert_eq!(parse(",20", Some("M8")), Some(("M8", None, Some(20.0))));
    for t in ["", "x1", "M7", "8", "M8x", "M8,", "M8x1x1"] {
        assert_eq!(parse(t, None), None, "{t}");
    }
}

/// The lines: on the end seen from above, a circle at the minor diameter; from the side, none through the metal; in a hole seen from
/// the side of its plate, none at all.
#[test]
fn the_lines_stand_at_the_minor_diameter_where_the_eye_has_them() {
    let line = format!("thread th1 on=bolt face={SHANK} std=M8\n");
    let (plain, mut f) = (open(&bolt(4.0)), open(&format!("{}{line}", bolt(4.0))));
    let mut plain = plain;
    for k in ["7", "1", "h"] {
        plain.key(k);
        f.key(k);
        let (a, b) = (plain.frame(), f.frame());
        let (all, ink) = new_ink(&a, &b);
        assert!(all > 100 && all == ink, "{k}: {all} pixels, {ink} in the ink");
    }
    // Seen from above: the ink stands on the circle 6.647 wide about the axis (to a pixel and a half), and all round it.
    plain.key("7");
    f.key("7");
    let (a, b) = (plain.frame(), f.frame());
    let r = 6.646835306586815 / 2.0;
    let mut on = 0;
    for k in 0..90 {
        let (s, c) = (4.0 * k as f64).to_radians().sin_cos();
        let (x, y) = f.v.project_f64([r * c, r * s, 40.0]).unwrap();
        let near = (-1..=1).any(|dx| (-1..=1).any(|dy| {
            let (px, py) = ((x as i32 + dx) as u32, (y as i32 + dy) as u32);
            b.pixel(px, py) == rgba(INK) && a.pixel(px, py) != rgba(INK)
        }));
        on += near as usize;
    }
    assert_eq!(on, 90, "all round the end");
    let hidden = format!("{}thread th1 on=nut face={BORE} std=M8\n", nut(6.75));
    let (mut plain, mut f) = (open(&nut(6.75)), open(&hidden));
    for (k, seen) in [("1", false), ("3", false), ("7", true)] {
        plain.key(k);
        f.key(k);
        assert_eq!(new_ink(&plain.frame(), &f.frame()).0 > 0, seen, "{k}");
    }
}

/// A rod 8 wide pulled: with the thread noted, the result says it is not modelled; without, the same figures and no such line.
#[test]
fn a_study_says_the_thread_is_not_modelled() {
    let rod = |thread: &str| {
        format!(
            "{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p1 sketch=s1 x=0 y=0\ncircle c1 sketch=s1 centre=p1 r=4\nextrude rod sketch=s1 outer=c1 dir=[0 0 1] length=30\n{thread}\
             material m1 of=rod lib=steel-s235\nstudy t1 of=rod h=4 quarter=2\nsupport root study=t1 kind=fixed face=[extrude cap_start 0 0]\nload pull study=t1 face=[extrude cap_end 0 0] force=[0 0 1000]\n"
        )
    };
    let lines = |thread: &str| {
        let mut f = open(&rod(thread));
        f.key("x");
        f.key("r");
        f.run_here();
        let s = f.v.study.shown.as_ref().expect("a shown result");
        let mut l = study::result_lines(&f.v, s);
        l.pop(); // the last line carries the seconds
        l
    };
    let (with, plain) = (lines("thread th1 on=rod face=[swept extrude c1] std=M8 length=20 at=[0 0 30]\n"), lines(""));
    let says = "the M8 x 1.25 thread is not modelled: the figures are for the plain cylinder, without the thread's notches, where a threaded part is weaker";
    let at = with.iter().position(|l| l == says).expect("the line");
    // The safety's sentences: the factor, and with places named (SR1589) that they have none and what was left out.
    let sf = with.iter().position(|l| l.contains("factor of safety")).expect("a safety line");
    assert!(sf < at && with[sf + 1..at].iter().all(|l| l.starts_with("no figure is given at the places") || l.starts_with("left out: ")), "after the safety's sentences: {with:?}");
    assert_eq!(with.iter().filter(|l| *l != says).cloned().collect::<Vec<_>>(), plain);
    assert!(says.to_uppercase().chars().all(vugface_core::raster::has_glyph), "every character of it has a glyph");
}

/// THREADS-FINE (SR1692): a class is drawn small beside the size, a shaft's 6g not a hole's 6G; without one the frame is as it was; and a
/// pitch the size does not have is refused in the tool with the ones it has.
#[test]
fn a_class_is_drawn_as_written_and_a_wrong_pitch_refused() {
    let shaft = |c: &str| open(&format!("{}thread th1 on=bolt face={SHANK} std=M8{c}\n", bolt(4.0))).frame();
    let (plain, small) = (shaft(""), shaft(" class=6g"));
    let (all, ink) = new_ink(&plain, &small);
    // " - 6g" adds its own dots and nothing else: 3 for the dash, 12 for the 6, 9 for the g, each 2 by 2.
    assert_eq!((all, ink), (4 * (3 + 12 + 9), 4 * (3 + 12 + 9)));
    // The g hangs two dots below the line; on the line it is a 9 in three dots by five.
    let low = |b: &Frame| plain.rgba.chunks(4).zip(b.rgba.chunks(4)).rposition(|(p, q)| p != q).expect("ink") / plain.width as usize;
    assert_eq!(low(&small), low(&shaft(" class=6h")) + 4);
    let hole = |c: &str| open(&format!("{}thread th1 on=nut face={BORE} std=M8{c}\n", nut(6.75))).frame();
    assert_eq!(new_ink(&hole(""), &hole(" class=6H")), (4 * (3 + 12 + 11), 4 * (3 + 12 + 11)));
    for c in ["6g", "6h", "6e", "7H", "5g6g"] {
        assert!(vugface_core::raster::class_drawn(c), "{c}");
    }
    // The shared font has no more small letters than it had: other words keep their dots.
    assert!("gheabcr".chars().all(|c| !vugface_core::raster::has_glyph(c)) && "dfo".chars().all(vugface_core::raster::has_glyph));
    let mut f = open(&bolt(4.0));
    on(&mut f, SHANK);
    f.key("m");
    f.typed("M8x1.1");
    f.key("Return");
    let says = "M8 has no pitch of 1.1 mm; it has 1.25 mm (coarse) and 1, 0.75 mm (fine, recalled from ISO 261, not checked against the standard)";
    assert_eq!(f.v.thread.as_ref().expect("still open").note.as_deref(), Some(says));
    assert!(says.to_uppercase().chars().all(vugface_core::raster::has_glyph));
}
