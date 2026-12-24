// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGPATTERN (LEDGER SR1351): a patterned or mirrored document DRAWS through the face core with no face change (the
//! draw test was run against the face core before its row arms were added: evidence draw-before-face.txt), and the
//! pattern row's count / spacing / angle are edited through the one row road (`commit_value` -> `edit_line` ->
//! doc_core's `apply`). Driven through the core's input vocabulary on `View<()>`, the UnaOS face, the document handed
//! in by `Journal::load` (tests/bodies.rs's shape). Volumes against the closed form: a 100 x 100 x 10 plate less n r 3
//! holes, 100000 - 9 pi 10 n; the L half bracket 300 x 30 less pi 9 5, joined with its mirror twice that. The relative
//! error met was MEASURED on the first run (printed) and pinned in PIN.

use std::f64::consts::PI;

use doc_core::{read, write};
use vugface_core::model::Model;
use vugface_core::raster;
use vugface_core::view::{Input, Preset, View};

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";
/// MEASURED on the first run: every volume within 2.4e-15 relative of its closed form; pinned at 1e-14.
const PIN: f64 = 1e-14;

fn plate_and_hole() -> &'static str {
    "sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=100 y=0
point c sketch=s1 x=100 y=100
point d sketch=s1 x=0 y=100
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=a
extrude plate sketch=s1 outer=l1 dir=[0 0 1] length=10
sketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]
point hp sketch=s2 x=65 y=50
circle hc sketch=s2 centre=hp r=3
extrude h1 sketch=s2 outer=hc dir=[0 0 1] length=12 as=cut into=plate
"
}

/// Six r 3 holes on a 30 mm bolt circle about (50, 50).
fn bolt() -> String {
    format!("{HEAD}{}pattern p1 of=h1 kind=circular axis_o=[50 50 0] axis_d=[0 0 1] angle=full count=6\n", plate_and_hole())
}

fn holes(n: f64) -> f64 {
    100000.0 - n * PI * 9.0 * 10.0
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

struct Face {
    m: Model,
    v: View,
}

fn open(text: &str) -> Face {
    let doc = read(text).unwrap_or_else(|r| panic!("read: {r:?}\n{text}"));
    let g = 50.0;
    let m = Model::from_triangles(&[[-g, -g, 0.0], [g, -g, 0.0], [g, g, 0.0], [-g, g, 0.0]], &[[0, 1, 2], [0, 2, 3]]).expect("ground");
    let mut v: View = View::new(&m, (400, 300), Preset::Una);
    let r = v.design.journal.load(doc).unwrap_or_else(|e| panic!("load: {e}"));
    v.design.face = r.face;
    v.design.body = r.body;
    match v.design.shown() {
        Some(s) => v.home(&s),
        None => v.home(&m),
    }
    Face { m, v }
}

impl Face {
    fn key(&mut self, k: &str) -> bool {
        self.v.input(&self.m, Input::Key(k))
    }
    fn typed(&mut self, t: &str) {
        for c in t.chars() {
            self.key(&c.to_string());
        }
    }
    fn volume(&self) -> f64 {
        self.v.design.body.as_ref().expect("a body").volume().expect("volume")
    }
    fn bodies(&self) -> usize {
        self.v.design.body.as_ref().map_or(0, |b| b.breps.len())
    }
    fn text(&self) -> String {
        write(&self.v.design.journal.doc)
    }
    fn rows(&self) -> Vec<String> {
        self.v.design.journal.rows()
    }
    /// The panel shown, the cursor on `prefix`'s row, Enter, `typed`, Enter.
    fn edit(&mut self, prefix: &str, typed: &str) {
        self.enter(prefix);
        assert_eq!(self.v.design.journal.edit.as_deref(), Some(""), "Enter opens the row edit");
        self.typed(typed);
        assert!(self.key("Return"));
    }
    /// The panel shown, the cursor on `prefix`'s row, Enter.
    fn enter(&mut self, prefix: &str) {
        if !self.v.design.journal.panel {
            assert!(self.key("t"));
        }
        let want = prefix.to_uppercase();
        let at = self.rows().iter().position(|r| r.starts_with(&want)).unwrap_or_else(|| panic!("no row {want}: {:?}", self.rows()));
        while self.v.design.journal.cursor > at {
            assert!(self.key("Up"));
        }
        while self.v.design.journal.cursor < at {
            assert!(self.key("Down"));
        }
        assert!(self.key("Return"));
    }
    fn check(&self, what: &str, want: f64) {
        let v = self.volume();
        println!("{what}: V {v} want {want} rel {:e}", rel(v, want));
        assert!(rel(v, want) <= PIN, "{what}: {v} vs {want}");
    }
}

/// The background pixels of the 7 x 7 block about the projection of `p`.
fn bg_count(fr: &raster::Frame, f: &Face, p: [f64; 3]) -> usize {
    let (px, py) = f.v.project_f64(p).expect("on screen");
    let bg = raster::rgba(raster::BACKGROUND);
    (-3i32..=3).flat_map(|dy| (-3i32..=3).map(move |dx| (dx, dy))).filter(|(dx, dy)| fr.pixel((px as i32 + dx) as u32, (py as i32 + dy) as u32) == bg).count()
}

/// The top view: the background shows through every hole and not on the plate. Each hole is sampled at its floor plane
/// (z = 0) at the point half a millimetre off the millimetre grid nearest its axis (within 0.71 mm of it; the
/// perspective camera's ray through it stays inside the r 3 bore over the 10 mm depth) by the 7 x 7 pixel block about it:
/// at least half background (MEASURED on the first run: 34 to 47 of 49; a grid line crosses the two holes on y = 50);
/// the plate's block at (5, 5) has none.
fn holes_drawn(f: &mut Face, n: u32) {
    if f.v.design.journal.panel {
        assert!(f.key("t"));
    }
    assert!(f.key("7"));
    let fr = raster::render(&f.m, &f.v);
    for k in 0..n {
        let a = 2.0 * PI * k as f64 / n as f64;
        let (x, y) = ((50.0 + 15.0 * a.cos()).floor() + 0.5, (50.0 + 15.0 * a.sin()).floor() + 0.5);
        let c = bg_count(&fr, f, [x, y, 0.0]);
        println!("hole {k} of {n} at ({x}, {y}): {c} of 49 background");
        assert!(c >= 25, "hole {k} of {n} shows the background ({c} of 49)");
    }
    assert_eq!(bg_count(&fr, f, [5.0, 5.0, 10.0]), 0, "the plate is drawn at (5, 5)");
}

#[test]
fn a_patterned_plate_draws_its_six_holes() {
    let mut f = open(&bolt());
    assert_eq!(f.bodies(), 1, "one body: the plate, patterned");
    f.check("six holes", holes(6.0));
    holes_drawn(&mut f, 6);
}

/// MEASURED on the first run and pinned: the bolt circle's pattern row (the writer's line, the panel's case).
const PATTERN_ROW: &str = "PATTERN P1 OF=H1 KIND=CIRCULAR AXIS_O=[50 50 0] AXIS_D=[0 0 1] ANGLE=FULL COUNT=6";

#[test]
fn the_count_row_edits_six_to_eight_and_the_body_regenerates() {
    let mut f = open(&bolt());
    assert_eq!(f.rows().last().map(String::as_str), Some(PATTERN_ROW));
    let before = f.text();
    f.edit("PATTERN P1", "8");
    assert_eq!(f.v.design.journal.note, None, "{:?}", f.v.design.journal.note);
    assert_eq!(f.text(), before.replace("count=6", "count=8"), "only the count changed");
    f.check("eight holes by the row", holes(8.0));
    holes_drawn(&mut f, 8);
}

#[test]
fn a_pair_sets_the_count_and_the_step_and_an_expression_goes_into_the_count() {
    // `8,45` on a circular row: count 8, the step 45 degrees (radians in the document, degrees on the glass).
    let mut f = open(&bolt());
    f.edit("PATTERN P1", "8,45");
    assert_eq!(f.v.design.journal.note, None);
    assert!(f.text().ends_with("angle=0.7853981633974483 count=8\n"), "{}", f.text());
    assert_eq!(f.rows().last().unwrap(), "PATTERN P1 OF=H1 KIND=CIRCULAR AXIS_O=[50 50 0] AXIS_D=[0 0 1] ANGLE=45° COUNT=8");
    f.check("eight holes 45 degrees apart", holes(8.0));
    // An expression on the row goes into `count` alone.
    let mut g = open(&format!("{HEAD}param n value=6\n{}pattern p1 of=h1 kind=linear dir=[0 1 0] spacing=12 count=3\n", plate_and_hole()));
    g.edit("PATTERN P1", "(n-2)");
    assert_eq!(g.v.design.journal.note, None);
    assert!(g.text().ends_with("spacing=12 count=(n-2)\n"), "{}", g.text());
    g.check("four holes in a row", holes(4.0));
}

#[test]
fn a_count_or_spacing_that_fails_refuses_by_line_and_keeps_the_body() {
    // A row of three holes 12 apart; `3,6` would make them touch (6 = the diameter): refused by name, the body kept.
    // MEASURED on the first run: along y the pair refuses Contact "edge tangent to face" (along x, doc_core's test,
    // "tangent faces"): the screen's own sentence for a pattern (the program's names before SR1753).
    let mut f = open(&format!("{HEAD}{}pattern p1 of=h1 kind=linear dir=[0 1 0] spacing=12 count=3\n", plate_and_hole()));
    let before = f.text();
    f.edit("PATTERN P1", "3,6");
    let note = f.v.design.journal.note.clone().unwrap_or_default();
    println!("note: {note}");
    assert!(note.starts_with("line 16, p1: Pattern: number 2 only just touches another or an edge of the body; change the spacing a little"), "{note}");
    assert_eq!(f.text(), before, "the document is unchanged");
    assert_eq!(f.bodies(), 1, "the body stays drawn");
    f.check("the last good body", holes(3.0));
}

#[test]
fn a_mirror_joined_half_bracket_draws_one_body_and_its_row_has_no_value() {
    let text = format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=40 y=0
point c sketch=s1 x=40 y=25
point d sketch=s1 x=35 y=25
point e sketch=s1 x=35 y=5
point f sketch=s1 x=0 y=5
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=e
line l5 sketch=s1 a=e b=f
line l6 sketch=s1 a=f b=a
extrude half sketch=s1 outer=l1 dir=[0 1 0] length=30
sketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]
point hp sketch=s2 x=20 y=15
circle hc sketch=s2 centre=hp r=3
extrude h1 sketch=s2 outer=hc dir=[0 0 1] length=7 as=cut into=half
mirror m1 of=half plane_o=[0 0 0] plane_n=[1 0 0] as=join
"
    );
    let mut f = open(&text);
    assert_eq!(f.bodies(), 1);
    f.check("the whole bracket", 2.0 * (9000.0 - PI * 9.0 * 5.0));
    assert_eq!(f.rows().last().unwrap(), "MIRROR M1 OF=HALF PLANE_O=[0 0 0] PLANE_N=[1 0 0] AS=JOIN");
    f.enter("MIRROR M1");
    assert_eq!(f.v.design.journal.edit, None, "no row edit opens");
    assert_eq!(f.v.design.journal.note.as_deref(), Some("line 20: no value"));
}
