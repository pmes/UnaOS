// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACECUT (LEDGER SR1343), commit 1 of 2: VUG-FACE-EDGE-REF (the edge tool records the source word, the row editor
//! sees through `Stmt::Referenced`, a gone source is held and said in words, the save writes the upgraded document),
//! VUG-FACE-ANGLE-ROWS (arc rows in degrees, R1), the combining row read operation first (D2) and its row edit of the
//! operation and the target (D3). Driven only through `View::input` on `View<()>` (the UnaOS face); documents handed in
//! by `Journal::load`. Every volume against its closed form (prism l w h, cylinder pi r^2 h, a straight-edge fillet of
//! radius r along length L removes (1 - pi / 4) r^2 L, a rim fillet of radius r on a bore of radius R removes, by Pappus,
//! 2 pi (R + r (10 - 3 pi) / (12 - 3 pi)) (1 - pi / 4) r^2); tolerances measured on the first run, then pinned.

use std::f64::consts::PI;

use doc_core::{Stmt, diff, read, write};
use vugface_core::journal::{FixRoad, bare};
use vugface_core::model::Model;
use vugface_core::raster;
use vugface_core::view::{Button, Input, Preset, View};

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// MEASURED on the first run (each test prints its relative error): at most 4.9e-16 (PLATE corner fillet 1.6e-16 at
/// w 40, 2.0e-16 at w 50, 4.0e-16 at r 3; the bore's rim fillet by Pappus 4.9e-16); pinned at SR1332's 1e-14.
const PIN: f64 = 1e-14;

fn rect(sk: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\n\
         point {sk}a sketch={sk} x={x0} y={y0}\npoint {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x={x0} y={y1}\n\
         line {sk}l1 sketch={sk} a={sk}a b={sk}b\nline {sk}l2 sketch={sk} a={sk}b b={sk}c\n\
         line {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

fn disc(sk: &str, z: f64, x: f64, y: f64, r: f64) -> String {
    format!("sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {sk}p sketch={sk} x={x} y={y}\ncircle {sk}o sketch={sk} centre={sk}p r={r}\n")
}

fn ex(id: &str, sk: &str, outer: &str, len: f64, tail: &str) -> String {
    format!("extrude {id} sketch={sk} outer={outer} dir=[0 0 1] length={len}{tail}\n")
}

/// SR1332's through-hole plate (bodies.rs's fixture).
fn through_hole() -> String {
    format!("{HEAD}{}{}{}{}", rect("s1", 0.0, 0.0, 0.0, 40.0, 30.0), ex("plate", "s1", "s1l1", 10.0, ""), disc("s2", -1.0, 20.0, 15.0, 5.0), ex("hole", "s2", "s2o", 12.0, " as=cut into=plate"))
}

/// SR1334's PLATE (bodies.rs's fixture, byte for byte).
const PLATE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
param w value=40
param h value=(w*0.75)
param t value=10
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s1a sketch=s1 x=0 y=0
point s1b sketch=s1 x=(w) y=0
point s1c sketch=s1 x=(w) y=(h)
point s1d sketch=s1 x=0 y=(h)
line s1l1 sketch=s1 a=s1a b=s1b
line s1l2 sketch=s1 a=s1b b=s1c
line s1l3 sketch=s1 a=s1c b=s1d
line s1l4 sketch=s1 a=s1d b=s1a
extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=(t)
sketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]
point s2p sketch=s2 x=(w/2) y=(h/2)
circle s2o sketch=s2 centre=s2p r=(min(w,h)/8)
extrude hole sketch=s2 outer=s2o dir=[0 0 1] length=(t+2) as=cut into=plate
";

fn plate_volume(w: f64, t: f64, bore: f64) -> f64 {
    let h = 0.75 * w;
    let r = w.min(h) / 8.0;
    w * h * t - PI * r * r * bore
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0100_0000_01b3))
}

struct Face {
    m: Model,
    v: View,
}

fn ground() -> Model {
    let g = 50.0;
    Model::from_triangles(&[[-g, -g, 0.0], [g, -g, 0.0], [g, g, 0.0], [-g, g, 0.0]], &[[0, 1, 2], [0, 2, 3]]).expect("ground")
}

fn open(text: &str) -> Face {
    let doc = read(text).unwrap_or_else(|r| panic!("read: {r:?}\n{text}"));
    let m = ground();
    let mut v: View = View::new(&m, (400, 300), Preset::Una);
    let r = v.design.journal.load(doc).unwrap_or_else(|e| panic!("open: {e}"));
    v.design.face = r.face;
    v.design.body = r.body;
    match v.design.shown() {
        Some(s) => v.home(&s),
        None => v.home(&m),
    }
    Face { m, v }
}

impl Face {
    fn input(&mut self, i: Input) -> bool {
        self.v.input(&self.m, i)
    }
    fn key(&mut self, k: &str) -> bool {
        self.input(Input::Key(k))
    }
    fn typed(&mut self, t: &str) -> bool {
        t.chars().fold(false, |acc, c| self.input(Input::Key(&c.to_string())) | acc)
    }
    fn move_to(&mut self, p: (f64, f64)) -> bool {
        self.input(Input::Move { x: p.0, y: p.1 })
    }
    fn text(&self) -> String {
        write(&self.v.design.journal.doc)
    }
    fn volume(&self) -> f64 {
        self.v.design.body.as_ref().expect("a body").volume().expect("volume")
    }
    fn rows(&self) -> Vec<String> {
        self.v.design.journal.rows()
    }
    fn row(&mut self, prefix: &str) {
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
    }
    fn edit(&mut self, prefix: &str, typed: &str) {
        self.row(prefix);
        assert!(self.key("Return"));
        assert_eq!(self.v.design.journal.edit.as_deref(), Some(""), "Enter opens the row edit");
        assert!(typed.is_empty() || self.typed(typed));
    }
    fn frame_hash(&mut self) -> u64 {
        let shown = self.v.design.journal.panel;
        if shown {
            assert!(self.key("t"));
        }
        let h = fnv(&raster::render(&self.m, &self.v).rgba);
        if shown {
            assert!(self.key("t"));
        }
        h
    }
    /// The edge tool opened (`k`) with the cursor at world point `p` on a face beside the edge.
    fn pick(&mut self, k: &str, p: [f64; 3]) {
        let s = self.v.project_f64(p).expect("on screen");
        self.move_to(s);
        assert!(self.key(k), "{k} opens the edge tool");
        assert!(self.v.fillet.as_ref().and_then(|t| t.edge.as_ref()).is_some(), "an edge under the cursor");
    }
    fn stmt(&self, id: &str) -> Stmt {
        self.v.design.journal.doc.stmts.iter().find(|s| s.id() == Some(id)).cloned().unwrap_or_else(|| panic!("no {id}"))
    }
    fn inside(&self, p: [f64; 3]) -> brep_core::Where {
        let b = &self.v.design.body.as_ref().expect("a body").breps[0];
        brep_core::point_in_solid(b, brep_core::Vec3::new(p[0], p[1], p[2]), geom_core::Tol::DEFAULT).expect("classified")
    }
}

// ---- EDGE-REF: the edge tool records the source word, and the fillet stays on its edge ----

/// On the PLATE (params), `f` at the (w, 0) vertical corner, `2`, Enter: the recorded statement is a `Referenced`
/// fillet whose one word is the corner's source word (`edge_word` of `edge_ref`, naming the two sketch lines s1l1 and
/// s1l2 that bound the corner); the upstream edit `param w` 40 -> 50 through its row keeps the fillet on the (w, 0)
/// corner (closed form, and the corner at x 49.9 is empty while x 39.9 and the origin corner are material); the fillet
/// row's radius is editable (2 -> 3): the row editor reads through `Referenced`.
#[test]
fn the_edge_tool_records_the_source_word_and_the_fillet_follows_an_upstream_edit() {
    let mut f = open(PLATE);
    let edge_at = [39.9, 0.0, 5.0];
    f.pick("f", edge_at);
    let want_word = {
        let tool = f.v.fillet.as_ref().unwrap();
        let e = tool.edge.as_ref().unwrap();
        let b = &f.v.design.body.as_ref().unwrap().breps[e.brep as usize];
        vugface_core::fillet::source_word(&f.v.design.journal.doc, b, e.edge).expect("the corner mints a source word")
    };
    println!("word {want_word}");
    assert!(want_word.contains("s1l1") && want_word.contains("s1l2"), "{want_word}");
    let depth0 = f.v.design.journal.depth().0;
    assert!(f.typed("2"));
    assert!(f.key("Return"));
    assert!(f.v.fillet.is_none(), "Enter commits and closes the tool");
    assert_eq!(f.v.design.journal.depth().0, depth0 + 1, "one snapshot");
    match f.stmt("f0") {
        Stmt::Referenced { edit, edges } => {
            assert_eq!(edges, vec![want_word.clone()]);
            assert!(matches!(*edit, Stmt::Fillet { ref on, r, .. } if on == "hole" && r == 2.0), "{edit:?}");
        }
        other => panic!("not a source-word fillet: {other:?}"),
    }
    assert!(f.text().contains(&format!("fillet f0 on=hole edges=[{want_word}] r=2\n")), "{}", f.text());
    assert_eq!(f.v.design.journal.note, None, "no index-word note: the word minted");
    let fil = |r: f64| (1.0 - PI / 4.0) * r * r * 10.0;
    let want = plate_volume(40.0, 10.0, 10.0) - fil(2.0);
    println!("w 40 r 2: rel {:e}", rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
    // The upstream edit: w 40 -> 50 (the corner points s1b and s1c are driven by w).
    f.edit("param w ", "50");
    assert!(f.key("Return"));
    assert_eq!(f.v.design.journal.note, None, "{:?}", f.v.design.journal.note);
    let want = plate_volume(50.0, 10.0, 10.0) - fil(2.0);
    println!("w 50 r 2: rel {:e}", rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
    assert_eq!(f.inside([49.9, 0.1, 5.0]), brep_core::Where::Outside, "the fillet is on the (w, 0) corner, now at x 50");
    assert_eq!(f.inside([39.9, 0.1, 5.0]), brep_core::Where::Inside, "the old corner is material");
    assert_eq!(f.inside([0.1, 0.1, 5.0]), brep_core::Where::Inside, "the origin corner is not filleted");
    // The row editor sees through Referenced: the fillet row's radius.
    f.edit("fillet f0 ", "3");
    assert!(f.key("Return"));
    assert_eq!(f.v.design.journal.note, None, "{:?}", f.v.design.journal.note);
    assert!(matches!(bare(&f.stmt("f0")), Stmt::Fillet { r, .. } if *r == 3.0));
    assert!(matches!(f.stmt("f0"), Stmt::Referenced { ref edges, .. } if *edges == vec![want_word.clone()]), "the word is kept");
    let want = plate_volume(50.0, 10.0, 10.0) - fil(3.0);
    println!("w 50 r 3: rel {:e}", rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
}

/// A plate whose own profile holds a bore (circle s1o, r 5 at (20, 15)).
fn bored() -> String {
    format!(
        "{HEAD}{}point s1p sketch=s1 x=20 y=15\ncircle s1o sketch=s1 centre=s1p r=5\n{}",
        rect("s1", 0.0, 0.0, 0.0, 40.0, 30.0),
        ex("plate", "s1", "s1l1", 10.0, "")
    )
}

/// Pappus: the rim fillet of radius r on a bore of radius 5 removes 2 pi (5 + r (10 - 3 pi) / (12 - 3 pi)) (1 - pi / 4) r^2.
fn rim(r: f64) -> f64 {
    2.0 * PI * (5.0 + r * (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI)) * (1.0 - PI / 4.0) * r * r
}

/// The bore's top rim filleted r 1 by the edge tool (a source word naming s1o), then the circle row deleted: the fillet
/// is HELD (the plate draws, 12000; it vanished before this arc, see the reopen below), its card says what went in
/// words and offers removing it; Enter removes it in one snapshot.
#[test]
fn a_gone_source_is_held_named_in_words_and_its_fix_removes_the_fillet() {
    let mut f = open(&bored());
    let want = 12000.0 - 250.0 * PI;
    assert!(rel(f.volume(), want) <= PIN);
    f.pick("f", [25.3, 15.0, 10.0]);
    assert!(f.typed("1"));
    assert!(f.key("Return"));
    assert!(f.v.fillet.is_none(), "{:?}", f.v.fillet.as_ref().and_then(|t| t.note.clone()));
    let Stmt::Referenced { edges, .. } = f.stmt("f0") else { panic!("not a source-word fillet: {:?}", f.stmt("f0")) };
    println!("rim word {edges:?}");
    assert!(edges[0].contains("s1o"), "{edges:?}");
    let want = 12000.0 - 250.0 * PI - rim(1.0);
    println!("rim r 1: rel {:e}", rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
    // Delete the source: the circle's row.
    f.row("circle s1o ");
    assert!(f.key("Delete"));
    assert_eq!(f.v.design.journal.note.as_deref(), Some("deleted s1o"));
    let j = &f.v.design.journal;
    let faults: Vec<String> = j.faults.iter().map(|x| format!("{:?} {}", x.fault, x.id)).collect();
    println!("{faults:?}");
    assert!(faults.iter().any(|w| w.starts_with("SourceGone(") && w.ends_with(" f0")), "{faults:?}");
    assert!(rel(f.volume(), 12000.0) <= PIN, "the plate draws (held fillet dropped): {}", f.volume());
    // Reopened from its text: the defect this arc fixes (before it, a source-word fillet's SourceGone held the plate's
    // body in doc_core's table and the face drew no body at all).
    let reopened = open(&f.text());
    assert!(rel(reopened.volume(), 12000.0) <= PIN, "reopened: the plate draws");
    // The card, in words, with the one fix: remove the fillet.
    f.row("fillet f0 ");
    let fix = f.v.design.journal.offered().expect("a fix on the held fillet");
    assert_eq!(fix.text, "remove f0: the sketch circle s1o this fillet's edge came from was deleted");
    assert!(matches!(fix.road, FixRoad::Remove(_)));
    let depth = f.v.design.journal.depth().0;
    assert!(f.key("Return"));
    assert!(f.v.design.journal.faults.is_empty(), "{:?}", f.v.design.journal.faults);
    assert!(f.v.design.journal.doc.stmts.iter().all(|s| s.id() != Some("f0")));
    assert_eq!(f.v.design.journal.depth().0, depth + 1, "one snapshot");
    assert!(rel(f.volume(), 12000.0) <= PIN);
}

// ---- EDIT-SIDE-BRANCH (SR1654): an edit typed on the body as it was, and a cut that misses ----

/// A document typed by hand with a second fillet on `plate` after the hole opens with that fillet held, its card offers
/// the statement to name instead, and Enter builds it: the r 2 corner round, (4 - pi) 10 less.
#[test]
fn an_edit_past_its_body_is_held_and_its_card_names_the_statement_to_use() {
    let mut f = open(&format!("{}fillet late on=plate edges=[[edge [swept extrude s1l1] [swept extrude s1l2]]] r=2\n", through_hole()));
    assert!(rel(f.volume(), 12000.0 - 250.0 * PI) <= PIN, "the bored plate draws");
    let faults: Vec<String> = f.v.design.journal.faults.iter().map(|x| format!("{:?} {}", x.fault, x.id)).collect();
    assert_eq!(faults, ["EditPast: on=plate is the body as it was before hole, so this edit would be left out; write on=hole late"]);
    f.row("fillet late ");
    let fix = f.v.design.journal.offered().expect("a fix on the held fillet");
    assert!(fix.text.starts_with("fillet late on=hole edges=[[edge [swept extrude s1l1] [swept extrude s1l2]]] r=2"), "{}", fix.text);
    let depth = f.v.design.journal.depth().0;
    assert!(f.key("Return"));
    assert!(f.v.design.journal.faults.is_empty(), "{:?}", f.v.design.journal.faults);
    assert_eq!(f.v.design.journal.depth().0, depth + 1, "one snapshot");
    assert!(rel(f.volume(), 12000.0 - 250.0 * PI - (4.0 - PI) * 10.0) <= PIN);
}

/// A row edit that moves a hole's circle off the plate leaves a cut that takes nothing: it is held, said in words, and its
/// card takes it out.
#[test]
fn a_cut_that_misses_is_held_and_its_card_removes_it() {
    let mut f = open(&through_hole().replace("point s2p sketch=s2 x=20 y=15", "point s2p sketch=s2 x=200 y=15"));
    assert!(rel(f.volume(), 12000.0) <= PIN);
    f.row("extrude hole ");
    let fix = f.v.design.journal.offered().expect("a fix on the held cut");
    assert_eq!(fix.text, "remove hole: it takes nothing off plate: the shape taken away does not reach into plate");
    assert!(f.key("Return"));
    assert!(f.v.design.journal.faults.is_empty(), "{:?}", f.v.design.journal.faults);
    assert!(rel(f.volume(), 12000.0) <= PIN);
}

// ---- SAVE: the save writes the upgraded document ----

/// A box with an INDEX-form fillet (today's documents) on its sweep edge `[extrude sweep 0 1]`.
fn indexed() -> String {
    format!("{HEAD}{}{}fillet f1 on=x edges=[[extrude sweep 0 1]] r=1\n", rect("s1", 0.0, 0.0, 0.0, 10.0, 10.0), ex("x", "s1", "s1l1", 10.0, ""))
}

/// `save_text` writes doc_core's upgrade: the index word becomes its source word, the text re-opens to the same body
/// (`diff` empty, volume equal), the journal holds the upgraded document so `dirty` is false once marked saved, and a
/// save of an already-upgraded document is byte-identical, twice.
#[test]
fn the_save_writes_the_upgraded_document_and_twice_is_byte_identical() {
    let mut f = open(&indexed());
    assert!(f.v.design.journal.faults.is_empty(), "{:?}", f.v.design.journal.faults);
    let v0 = f.volume();
    let want = 1000.0 - (1.0 - PI / 4.0) * 10.0;
    assert!(rel(v0, want) <= PIN, "volume {v0} vs {want}");
    let t1 = f.v.design.journal.save_text();
    println!("{t1}");
    assert!(t1.contains("fillet f1 on=x edges=[[edge "), "the source word: {t1}");
    assert!(!t1.contains("[extrude sweep 0 1]"));
    assert!(diff(&read(&indexed()).unwrap(), &read(&t1).unwrap()).is_empty(), "an upgrade is no change");
    f.v.design.journal.mark_saved(t1.clone());
    assert!(!f.v.design.journal.dirty(), "saved: not dirty");
    let t2 = f.v.design.journal.save_text();
    assert_eq!(t1, t2, "an upgraded document saves byte-identical");
    let mut g = open(&t1);
    assert_eq!(g.v.design.journal.save_text(), t1, "re-opened and saved: byte-identical");
    assert!(rel(g.volume(), v0) <= PIN);
}

/// Condition 5: a save between two edits changes no undo state: with and without a save in between, the undo depth and
/// each state's volume, stepping back and forward, are equal.
#[test]
fn undo_after_a_save_walks_the_same_states() {
    let walk = |save: bool| -> Vec<(usize, u64)> {
        let mut f = open(&indexed());
        f.edit("fillet f1 ", "2");
        assert!(f.key("Return"));
        if save {
            let t = f.v.design.journal.save_text();
            f.v.design.journal.mark_saved(t);
        }
        f.edit("fillet f1 ", "3");
        assert!(f.key("Return"));
        let mut out = vec![(f.v.design.journal.depth().0, f.volume().to_bits())];
        for k in ["u", "u", "U", "U"] {
            assert!(f.key(k), "{k}");
            out.push((f.v.design.journal.depth().0, f.volume().to_bits()));
        }
        out
    };
    let (plain, saved) = (walk(false), walk(true));
    println!("{plain:?}");
    assert_eq!(plain, saved);
    assert_eq!(plain.iter().map(|s| s.0).collect::<Vec<_>>(), [2, 1, 0, 1, 2]);
}

// ---- ANGLE ROWS (R1): an arc's start / end in degrees ----

#[test]
fn arc_rows_show_degrees() {
    let text = format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint s1p sketch=s1 x=0 y=0\n\
         arc s1r sketch=s1 centre=s1p r=5 start=0 end=1.5707963267948966\n\
         arc s1q sketch=s1 centre=s1p r=6 start=(deg(30)) end=(pi()/2)\n"
    );
    let f = open(&text);
    let rows = f.rows();
    println!("{rows:?}");
    assert_eq!(rows[2], ARC_LITERAL);
    assert_eq!(rows[3], ARC_DRIVEN);
}
/// MEASURED on the first run and pinned: a literal arc's angles as `<deg>°`, a stored `deg(X)` as `(X)°`, another
/// stored expression `(<e>)RAD`, the driven values after ` = ` in degrees.
const ARC_LITERAL: &str = "ARC S1R SKETCH=S1 CENTRE=S1P R=5 START=0° END=90°";
/// (The driven values in Slot order, `end` before `start`; deg(30) evaluates to 0.5235987755982988 rad, whose degrees
/// are 29.999999999999996: the evaluated value as SR1340's driven rows show every value, f64_text.)
const ARC_DRIVEN: &str = "ARC S1Q SKETCH=S1 CENTRE=S1P R=6 START=(30)° END=(PI()/2)RAD = END=90° START=29.999999999999996°";

// ---- D2 / D3: the combining row, operation first, and its row edit of the operation and the target ----

#[test]
fn a_combining_row_reads_operation_first() {
    let f = open(&through_hole());
    let rows = f.rows();
    assert!(rows.iter().any(|r| r == "EXTRUDE HOLE = CUT INTO PLATE, LENGTH 12"), "{rows:?}");
    assert!(rows.iter().any(|r| r == "EXTRUDE PLATE SKETCH=S1 OUTER=S1L1 DIR=[0 0 1] LENGTH=10"), "a new body's row is the writer's line");
}

/// The cut row's edit takes `join` (the cutter joined: the plate plus the 1 mm of cylinder above and below it, 12000 +
/// 50 pi) and `new` (two bodies: 12000 and the cutter's 300 pi), each ONE line through `apply`, one snapshot.
#[test]
fn the_row_edit_takes_the_operation_and_the_target() {
    let mut f = open(&through_hole());
    let d0 = f.v.design.journal.depth().0;
    f.edit("extrude hole ", "join");
    assert!(f.key("Return"));
    assert_eq!(f.v.design.journal.note, None, "{:?}", f.v.design.journal.note);
    assert!(f.text().contains("\nextrude hole sketch=s2 outer=s2o dir=[0 0 1] length=12 as=join into=plate\n"), "{}", f.text());
    assert!(rel(f.volume(), 12000.0 + 50.0 * PI) <= PIN, "{}", f.volume());
    assert_eq!(f.v.design.journal.depth().0, d0 + 1);
    f.edit("extrude hole ", "new");
    assert!(f.key("Return"));
    assert!(f.text().contains("\nextrude hole sketch=s2 outer=s2o dir=[0 0 1] length=12\n"), "{}", f.text());
    assert_eq!(f.v.design.body.as_ref().unwrap().breps.len(), 2);
    assert!(rel(f.volume(), 12000.0 + 300.0 * PI) <= PIN, "{}", f.volume());
    f.edit("extrude hole ", "cut into=plate");
    assert!(f.key("Return"));
    assert!(rel(f.volume(), 12000.0 - 250.0 * PI) <= PIN, "{}", f.volume());
    assert_eq!(f.v.design.journal.depth().0, d0 + 3);
}

/// A plate and a block joined by a boolean `b` (the block consumed by it), and a cut into `b`.
fn consumed() -> String {
    format!(
        "{HEAD}{}{}{}{}boolean b op=union a=plate b=block\n{}{}",
        rect("s1", 0.0, 0.0, 0.0, 40.0, 30.0),
        ex("plate", "s1", "s1l1", 10.0, ""),
        rect("s3", 5.0, 35.0, 10.0, 45.0, 20.0),
        ex("block", "s3", "s3l1", 10.0, ""),
        disc("s2", -1.0, 10.0, 15.0, 3.0),
        ex("x", "s2", "s2o", 12.0, " as=cut into=b")
    )
}

/// Every refusal of an operation / target edit is the reader's, by name at the row; bytes, undo depth and the frame
/// are unchanged: a target an earlier boolean consumed (`Consumed`), an id that is no statement (`UnknownRef`), a
/// sketch (`WrongTarget`), an operation with no target on a new body's row (`MissingKey("into")`), `new` with a target
/// (`IntoOnNew`).
#[test]
fn an_operation_or_target_the_reader_refuses_changes_nothing() {
    let cases: [(String, &str, &str, &str); 5] = [
        (consumed(), "extrude x ", "into=block", "the body block was used up by b on an earlier line; name b instead"),
        (through_hole(), "extrude hole ", "into=nobody", "there is no nobody on an earlier line; check the name, or move its line above this one"),
        (through_hole(), "extrude hole ", "into=s1", "s1 is a sketch, and a body goes here; name one"),
        (through_hole(), "extrude plate ", "cut", "into= is missing; add it"),
        (through_hole(), "extrude hole ", "new into=plate", "a new body goes into nothing; take into= away, or write as=join, as=cut or as=common"),
    ];
    for (text, row, typed, name) in cases {
        let mut f = open(&text);
        let before = (f.text(), f.v.design.journal.depth(), f.frame_hash());
        f.edit(row, typed);
        assert!(f.key("Return"));
        let note = f.v.design.journal.note.clone().unwrap_or_default();
        println!("{typed}: {note}");
        assert!(note.contains(name), "{typed}: {note}");
        assert!(f.v.design.journal.refused.as_ref().is_some_and(|(_, w)| w.contains(name)), "named at the row");
        assert_eq!((f.text(), f.v.design.journal.depth(), f.frame_hash()), before, "{typed}: nothing changed");
    }
}

/// The press that started SR1340's row edit test still closes an edit: a click elsewhere (no regression of the field).
#[test]
fn a_click_closes_an_open_operation_edit_uncommitted() {
    let mut f = open(&through_hole());
    let before = f.text();
    f.edit("extrude hole ", "join");
    let s = f.v.project_f64([5.0, 5.0, 10.0]).unwrap();
    f.input(Input::Press { button: Button::Left, mods: 0, x: s.0, y: s.1 });
    assert_eq!(f.v.design.journal.edit, None);
    assert_eq!(f.text(), before);
}
