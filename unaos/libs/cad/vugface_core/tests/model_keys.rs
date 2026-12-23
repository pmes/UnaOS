// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MODEL-KEYS (LEDGER SR1649): the taper, the grid and the sweep by a person's hands. Each writes exactly the statement a person could
//! have typed (the text is read back to the same document and the same solid), to its closed form; one `u` takes each back; a refusal is
//! the statement's sentence, nothing changed and the tool still open.

mod study_common;

use std::f64::consts::PI;
use study_common::*;
use vugface_core::grid::parse;
use vugface_core::view::{Button, Input};

const TOP: &str = "[extrude cap_end 0 0]";

fn volume(f: &F) -> f64 {
    f.v.design.body.as_ref().expect("a body").breps.iter().map(|b| brep_core::volume(b).unwrap()).sum()
}

fn over(f: &mut F, p: [f64; 3]) {
    let (x, y) = f.v.project_f64(p).expect("in view");
    f.hover(x, y);
}

fn near(got: f64, want: f64, what: &str) {
    println!("{what}: {got} want {want}");
    assert!((got / want - 1.0).abs() < 1e-10, "{what}: {got} vs {want}");
}

/// The document as text is one a person could type: read back it is the same document, and it replays to the solid drawn.
fn typed_the_same(f: &F) {
    let text = f.text();
    let d = doc_core::read(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(doc_core::write(&d), text);
    let r = doc_core::replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let v: f64 = r.bodies.iter().map(|b| brep_core::volume(&b.brep).unwrap()).sum();
    assert_eq!(v.to_bits(), volume(f).to_bits());
}

fn plate(tail: &str) -> String {
    format!("{HEAD}{}extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n{tail}", rect("s1", 100.0, 60.0))
}

#[test]
fn a_comma_in_a_pull_leans_the_walls() {
    // A 40 x 30 rectangle still open, pulled 10 with 5 degrees: the prismoid.
    let mut f = open(&format!("{HEAD}{}", rect("s1", 40.0, 30.0)));
    over(&mut f, [20.0, 15.0, 0.0]);
    assert!(f.key("e"));
    f.typed("10,5");
    assert_eq!(f.v.design.pull.as_ref().unwrap().taper, Some(5.0));
    assert!(f.key("Return"));
    assert!(f.text().ends_with("extrude x0 sketch=s1 outer=s1l1 dir=[0 0 1] length=10 taper=5\n"), "{}", f.text());
    let t = 10.0 * 5f64.to_radians().tan();
    let prismoid = |a: f64, b: f64, t: f64| 10.0 / 6.0 * (a * b + 4.0 * (a - t) * (b - t) + (a - 2.0 * t) * (b - 2.0 * t));
    near(volume(&f), prismoid(40.0, 30.0, t), "leaning in");
    typed_the_same(&f);
    f.key("u");
    assert!(f.v.design.body.is_none() && f.v.design.face.is_some(), "one step back to the sketch");
    // A minus sign leans them out; Backspace over the comma gives the plain pull again.
    f.key("e");
    f.typed("10,-5");
    f.key("Return");
    near(volume(&f), prismoid(40.0, 30.0, -t), "leaning out");
    f.key("u");
    f.key("e");
    f.typed("10,");
    f.key("BackSpace");
    assert_eq!((f.v.design.pull_text.as_str(), f.v.design.pull.as_ref().unwrap().taper), ("10", None));
    f.key("Return");
    assert!(f.text().ends_with("length=10\n"));
    f.key("u");
    // Too much closes it: said at the pull, which stays open.
    f.key("e");
    f.typed("50,20");
    f.key("Return");
    let said = vugface_core::sketch::pull_label(&f.v).unwrap();
    assert!(said.contains("THE TAPER CLOSES 41.212 MM ALONG") && said.contains("OR THE TAPER LESS THAN 16.699 DEGREES"), "{said}");
    assert!(f.v.design.pull.is_some() && f.v.design.body.is_none());
}

#[test]
fn a_leaning_pocket_cut_into_a_plate() {
    // A rectangle on the plate's top, pulled 6 in with 3 degrees of draft: `as=cut` and `taper=` in one statement.
    let top = "sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]\npoint a sketch=s2 x=20 y=20\npoint b sketch=s2 x=50 y=20\npoint c sketch=s2 x=50 y=40\npoint d sketch=s2 x=20 y=40\nline q1 sketch=s2 a=a b=b\nline q2 sketch=s2 a=b b=c\nline q3 sketch=s2 a=c b=d\nline q4 sketch=s2 a=d b=a\n";
    let mut f = open(&plate(top));
    over(&mut f, [35.0, 30.0, 10.0]);
    f.key("e");
    f.typed("-6,3");
    assert!(f.key("Return"));
    assert!(f.text().ends_with("extrude x0 sketch=s2 outer=q1 dir=[-0 -0 -1] length=6 taper=3 as=cut into=plate\n"), "{}", f.text());
    let t = 6.0 * 3f64.to_radians().tan();
    near(volume(&f), 60_000.0 - (600.0 + 4.0 * (30.0 - t) * (20.0 - t) + (30.0 - 2.0 * t) * (20.0 - 2.0 * t)), "drafted pocket");
    typed_the_same(&f);
}

#[test]
fn g_repeats_a_hole_in_rows() {
    let mut f = open(&plate(&format!("hole h1 on=plate face={TOP} at=[15 12] d=6 depth=thru\n")));
    let one = PI * 9.0 * 10.0;
    let before = f.text();
    let (x, y) = f.pixel_of("[operand 1 [swept revolve h1.bore]]");
    f.hover(x, y);
    assert!(f.key("g"));
    let of = f.v.grid.clone().unwrap().of.expect("the hole");
    assert_eq!((of.id.as_str(), of.round), ("h1", false));
    f.typed("4,20,3,15");
    assert!(f.key("Return"));
    assert!(f.v.grid.is_none());
    assert!(f.text().ends_with("pattern p1 of=h1 kind=linear dir=[1 0 0] spacing=20 count=4 dir2=[0 1 0] spacing2=15 count2=3\n"), "{}", f.text());
    near(volume(&f), 60_000.0 - 12.0 * one, "twelve holes");
    typed_the_same(&f);
    f.key("u");
    assert_eq!((f.text().as_str(), f.v.grid.is_none()), (before.as_str(), true));
    // One row, the other way: a minus sign turns the direction, the spacing stays a length.
    let mut f = open(&plate(&format!("hole h1 on=plate face={TOP} at=[85 12] d=6 depth=thru\n")));
    let (x, y) = f.pixel_of("[operand 1 [swept revolve h1.bore]]");
    f.hover(x, y);
    f.key("g");
    f.typed("4,-20");
    f.key("Return");
    assert!(f.text().ends_with("pattern p1 of=h1 kind=linear dir=[-1 0 0] spacing=20 count=4\n"), "{}", f.text());
    near(volume(&f), 60_000.0 - 4.0 * one, "a row to the left");
    typed_the_same(&f);
}

#[test]
fn g_repeats_a_cut_and_says_what_it_cannot() {
    let cut = "sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]\npoint cp sketch=s2 x=15 y=12\ncircle cc sketch=s2 centre=cp r=4\nextrude pk sketch=s2 outer=cc dir=[0 0 -1] length=5 as=cut into=plate\n";
    let mut f = open(&plate(cut));
    let (x, y) = f.pixel_of("[operand 1 [swept extrude cc]]");
    f.hover(x, y);
    f.key("g");
    f.typed("3,25");
    f.key("Return");
    assert!(f.text().ends_with("pattern p1 of=pk kind=linear dir=[1 0 0] spacing=25 count=3\n"), "{}", f.text());
    near(volume(&f), 60_000.0 - 3.0 * PI * 16.0 * 5.0, "three pockets");
    typed_the_same(&f);
    // The plate's own side is no feature to repeat; a click on the pocket's wall is.
    let mut f = open(&plate(cut));
    let before = f.text();
    over(&mut f, [70.0, 40.0, 10.0]);
    f.key("g");
    assert!(f.v.grid.as_ref().unwrap().note.as_deref().unwrap().starts_with("that face is not a feature a grid repeats; point at the wall of a hole"));
    assert!(!f.key("b") && f.v.hole.is_none(), "another tool stays shut");
    let (x, y) = f.pixel_of("[operand 1 [swept extrude cc]]");
    f.click(x, y);
    assert_eq!(f.v.grid.as_ref().unwrap().of.as_ref().unwrap().id, "pk");
    for (t, says) in [
        ("", "type how many and the spacing in mm (4,20), and for rows how many and theirs (4,20,3,15)"),
        ("1,20", "one is the feature itself; type how many there are to be, this one counted"),
        ("20,1,10,1", "200 of them; a pattern takes at most 100"),
        ("3,60", "number 3 misses the body; have fewer of them, or bring them closer"),
        ("3,20,3,40", "number 1 in row 3 misses the body; have fewer of them, or bring them closer"),
        ("2,8", "number 2 only just touches another or an edge of the body; change the spacing a little"),
    ] {
        f.typed(t);
        f.key("Return");
        let note = f.v.grid.as_ref().expect("the tool stays open").note.clone().expect("a sentence");
        println!("{t}: {note}");
        assert_eq!(note, says, "{t}");
        assert_eq!(f.text(), before, "{t}");
    }
    f.key("Escape");
    assert!(f.v.grid.is_none());
    assert_eq!((parse("4,20"), parse("4,-2.5,3,15")), (Some(((4, 20.0), None)), Some(((4, -2.5), Some((3, 15.0))))));
    assert_eq!((parse("4"), parse("4,"), parse("0,5"), parse("4,20,3"), parse("4,0")), (None, None, None, None, None));
}

#[test]
fn a_hole_across_a_shaft_repeats_along_it_only() {
    let rod = format!("{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint sp sketch=s1 x=0 y=0\ncircle sc sketch=s1 centre=sp r=12\nextrude rod sketch=s1 outer=sc dir=[0 0 1] length=60\n");
    // Point at the mouth, wherever the camera stands: the first angle whose bore is what the cursor meets there.
    let mut f = (0..24)
        .find_map(|i| {
            let deg = 15.0 * i as f64;
            let mut f = open(&format!("{rod}hole h1 on=rod face=[swept extrude sc] at=[15 {deg}] d=6 depth=thru\n"));
            over(&mut f, [12.0 * deg.to_radians().cos(), 12.0 * deg.to_radians().sin(), 15.0]);
            f.key("g");
            f.v.grid.as_ref().unwrap().of.as_ref().is_some_and(|o| o.id == "h1").then_some(f)
        })
        .expect("a mouth in view");
    let one = PI * 144.0 * 60.0 - volume(&f);
    assert!(f.v.grid.as_ref().unwrap().of.as_ref().unwrap().round);
    f.typed("3,15,2,10");
    f.key("Return");
    assert_eq!(f.v.grid.as_ref().unwrap().note.as_deref(), Some("a hole in a round face repeats along the shaft only; type how many and the spacing (4,20)"));
    f.typed("3,15");
    f.key("Return");
    assert!(f.text().ends_with("pattern p1 of=h1 kind=linear dir=[0 0 1] spacing=15 count=3\n"), "{}", f.text());
    near(volume(&f), PI * 144.0 * 60.0 - 3.0 * one, "three across the shaft");
    typed_the_same(&f);
}

/// A line drawn by the line tool from `a` to `b`.
fn stroke(f: &mut F, a: [f64; 3], b: [f64; 3]) {
    let s = |f: &F, p: [f64; 3]| f.v.project_f64(p).expect("in view");
    let (p, q) = (s(f, a), s(f, b));
    f.hover(p.0, p.1);
    f.v.input(&f.m, Input::Press { button: Button::Left, mods: 0, x: p.0, y: p.1 });
    f.hover(0.5 * (p.0 + q.0), 0.5 * (p.1 + q.1));
    f.hover(q.0, q.1);
    f.v.input(&f.m, Input::Release { x: q.0, y: q.1 });
}

#[test]
fn v_keeps_an_outline_and_sweeps_it_along_the_next_sketch() {
    let ring = format!("{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint sp sketch=s1 x=0 y=0\ncircle sc sketch=s1 centre=sp r=5\n");
    let mut f = open(&ring);
    over(&mut f, [2.0, 1.0, 0.0]);
    assert!(f.key("v"));
    let o = f.v.design.outline.clone().expect("the outline");
    assert_eq!((o.sketch.as_str(), o.outer.as_str(), f.text().as_str()), ("s1", "sc", ring.as_str()), "the text does not change");
    assert!(f.v.design.face.is_none());
    // Esc before the path: the outline's sketch again.
    f.key("Escape");
    assert!(f.v.design.outline.is_none() && f.v.design.face.is_some());
    over(&mut f, [2.0, 1.0, 0.0]);
    f.key("v");
    // The path: from the front, a line up from the outline's centre.
    f.key("1");
    f.key("l");
    stroke(&mut f, [0.0, 0.0, 0.0], [0.0, 0.0, 30.0]);
    let path = f.v.design.face.as_ref().expect("the path's sketch").plane;
    assert!(path.z.y.abs() == 1.0, "{path:?}");
    let len = {
        let s = &f.v.design.face.as_ref().unwrap().sketch;
        let e = s.entities().iter().find_map(|e| if let sketch_core::Entity::Line { a, b } = e { Some((*a, *b)) } else { None }).unwrap();
        let p = |i| s.point(sketch_core::PointRef::Point(i)).unwrap();
        (p(e.0) - p(e.1)).mag()
    };
    assert!((len - 30.0).abs() < 0.5, "{len}");
    assert!(f.key("v"));
    assert_eq!(f.v.design.outline, None, "swept");
    let last = f.text().lines().last().unwrap().to_string();
    let open_id = f.text().lines().filter(|l| l.starts_with("sketch ")).last().unwrap().split(' ').nth(1).unwrap().to_string();
    assert_eq!(last, format!("sweep w1 sketch=s1 outer=sc path={open_id}"));
    near(volume(&f), PI * 25.0 * len, "a round bar");
    typed_the_same(&f);
    f.key("u");
    assert!(f.v.design.body.is_none() && f.v.design.face.is_some(), "one step back to the path");
}

/// The study screen's `v` (the deformed shape) and the sweep's: an open sketch takes the key, else the open screen does.
#[test]
fn v_is_the_sketch_s_while_one_is_open() {
    let mut f = open(&format!("{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint sp sketch=s1 x=0 y=0\ncircle sc sketch=s1 centre=sp r=5\n"));
    f.v.study.open = true;
    over(&mut f, [2.0, 1.0, 0.0]);
    f.key("v");
    assert!(f.v.design.outline.is_some() && f.v.study.status.is_none(), "the sweep's");
    assert!(f.v.design.face.is_none(), "the outline's sketch is put by");
    f.key("v");
    let said = f.v.study.status.clone().expect("the screen's").0;
    assert!(f.v.design.outline.is_some() && said.contains("no current result to deform"), "{said}");
}

#[test]
fn a_path_that_cannot_be_swept_is_said_and_stays_open() {
    let ring = format!("{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint sp sketch=s1 x=0 y=0\ncircle sc sketch=s1 centre=sp r=5\n");
    let mut f = open(&ring);
    over(&mut f, [2.0, 1.0, 0.0]);
    f.key("v");
    f.key("1");
    f.key("l");
    // Beside the outline, not on it.
    stroke(&mut f, [20.0, 0.0, 5.0], [20.0, 0.0, 25.0]);
    let before = f.text();
    f.key("v");
    let o = f.v.design.outline.clone().expect("the outline is kept");
    let note = o.note.expect("a sentence");
    println!("{note}");
    assert!(note.contains("path") && f.v.design.face.is_some() && f.text() == before, "{note}");
    // With nothing closed to keep, `v` does nothing.
    let mut f = open(&format!("{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=s1 x=0 y=0\npoint b sketch=s1 x=9 y=0\nline l sketch=s1 a=a b=b\n"));
    assert!(!f.key("v") && f.v.design.outline.is_none() && f.v.design.face.is_some());
}

/// SLOT (LEDGER SR1754): a width, an x and a length draw a slot; another x turns it; on a shaft it is a keyway.
#[test]
fn an_x_draws_a_hole_out_into_a_slot() {
    let flat = |w: f64, l: f64| (l - w) * w + PI * w * w / 4.0;
    for (typed, tail, cut) in [
        ("6.6x20", "d=6.6 depth=thru slot=[20 0]", flat(6.6, 20.0) * 10.0),
        ("6.6x20x90", "d=6.6 depth=thru slot=[20 90]", flat(6.6, 20.0) * 10.0),
        ("M6X24x30,4", "std=M6 fit=medium depth=4 slot=[24 30]", flat(6.6, 24.0) * 4.0),
    ] {
        let mut f = open(&plate(""));
        over(&mut f, [40.0, 30.0, 10.0]);
        assert!(f.key("b"));
        f.typed(typed);
        assert!(f.key("Return"));
        assert!(f.v.hole.is_none(), "{typed}: {:?}", f.v.hole.as_ref().and_then(|t| t.note.clone()));
        assert!(f.text().ends_with(&format!("hole h1 on=plate face={TOP} at=[40 30] {tail}\n")), "{}", f.text());
        near(volume(&f), 60_000.0 - cut, typed);
        typed_the_same(&f);
        f.key("u");
        near(volume(&f), 60_000.0, "taken back");
    }
    // What does not read, and what is no slot.
    let mut f = open(&plate(""));
    over(&mut f, [40.0, 30.0, 10.0]);
    f.key("b");
    for (typed, says) in [("6.6x", "type the diameter in mm (6.6)"), ("6.6x20x9x9", "type the diameter in mm (6.6)"), ("6.6x5", "the slot is 5 mm long over all and 6.6 mm wide; it must be longer than it is wide")] {
        f.typed(typed);
        f.key("Return");
        let note = f.v.hole.as_ref().expect("open").note.clone().expect("a sentence");
        assert!(note.starts_with(says), "{typed}: {note}");
        for _ in 0..typed.len() {
            f.key("BackSpace");
        }
    }
    // Repeated from its flat side or its round end, in the plate's own x.
    for wall in ["side1", "end1"] {
        let mut f = open(&plate(&format!("hole h1 on=plate face={TOP} at=[20 30] d=6 depth=4 slot=[16 90]\n")));
        let (x, y) = f.pixel_of(&format!("[operand 1 [swept extrude h1.{wall}]]"));
        f.hover(x, y);
        f.key("g");
        assert_eq!(f.v.grid.as_ref().unwrap().of.as_ref().map(|o| o.id.as_str()), Some("h1"), "{wall}");
        f.typed("4,15");
        f.key("Return");
        assert!(f.text().ends_with("pattern p1 of=h1 kind=linear dir=[1 0 0] spacing=15 count=4\n"), "{}", f.text());
        near(volume(&f), 60_000.0 - 4.0 * flat(6.0, 16.0) * 4.0, "four slots");
    }
}

/// SLOT (SR1754): a count alone is a ring: round the disc's own edge, round a boss on it, round a shaft; on a plate there is none to go round.
#[test]
fn a_count_alone_is_a_ring() {
    let disc = format!("{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint sp sketch=s1 x=12.5 y=20\ncircle sc sketch=s1 centre=sp r=40\nextrude disc sketch=s1 outer=sc dir=[0 0 1] length=8\n");
    let whole = PI * 1600.0 * 8.0;
    let ring = "kind=circular axis_o=[12.5 20 ";
    for (hole, word, one) in [("d=6 depth=thru", "[operand 1 [swept revolve h1.bore]]", PI * 9.0 * 8.0), ("d=6 depth=4 slot=[12 0]", "[operand 1 [swept extrude h1.end1]]", (36.0 + PI * 9.0) * 4.0)] {
        let mut f = open(&format!("{disc}hole h1 on=disc face={TOP} at=[40 20] {hole}\n"));
        let (x, y) = f.pixel_of(word);
        f.hover(x, y);
        f.key("g");
        f.typed("6");
        assert!(f.key("Return"));
        assert!(f.v.grid.is_none(), "{:?}", f.v.grid.as_ref().and_then(|g| g.note.clone()));
        assert!(f.text().contains(&format!("pattern p1 of=h1 {ring}")) && f.text().ends_with("angle=full count=6\n"), "{}", f.text());
        near(volume(&f), whole - 6.0 * one, hole);
        typed_the_same(&f);
    }
    // A plate has no round edge; nothing changes.
    let mut f = open(&plate(&format!("hole h1 on=plate face={TOP} at=[15 12] d=6 depth=thru\n")));
    let before = f.text();
    let (x, y) = f.pixel_of("[operand 1 [swept revolve h1.bore]]");
    f.hover(x, y);
    f.key("g");
    f.typed("6");
    f.key("Return");
    assert!(f.v.grid.as_ref().unwrap().note.as_deref().unwrap().starts_with("a ring goes round a round edge of the flat it is on, and that flat has none but its own"));
    assert_eq!(f.text(), before);
    // Round a shaft.
    let rod = format!("{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint sp sketch=s1 x=0 y=0\ncircle sc sketch=s1 centre=sp r=12\nextrude rod sketch=s1 outer=sc dir=[0 0 1] length=60\n");
    let mut f = (0..24)
        .find_map(|i| {
            let deg = 15.0 * i as f64;
            let mut f = open(&format!("{rod}hole h1 on=rod face=[swept extrude sc] at=[15 {deg}] d=6 depth=5\n"));
            over(&mut f, [12.0 * deg.to_radians().cos(), 12.0 * deg.to_radians().sin(), 15.0]);
            f.key("g");
            f.v.grid.as_ref().unwrap().of.as_ref().is_some_and(|o| o.id == "h1").then_some(f)
        })
        .expect("a mouth in view");
    let one = PI * 144.0 * 60.0 - volume(&f);
    f.typed("4");
    f.key("Return");
    assert!(f.text().contains("pattern p1 of=h1 kind=circular axis_o=[0 0 ") && f.text().ends_with("angle=full count=4\n"), "{}", f.text());
    near(volume(&f), PI * 144.0 * 60.0 - 4.0 * one, "four round a shaft");
}
