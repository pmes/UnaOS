// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACEBODIES (LEDGER SR1340, plan lane F: VUG-FACE-BODIES + VUG-FACE-PARAMS): THE FACE DRAWS WHAT THE DOCUMENT SAYS.
//! Driven only through the core's input vocabulary (`View::input` over `Input`) on `View<()>`, the UnaOS face; the
//! document is handed in by `Journal::load`, as tests/heap.rs and the host's `Viewer::open_doc` hand it. Fixtures:
//! SR1332's through-hole plate (doc_core tests/bool.rs `through_hole`) and SR1334's `PLATE` (doc_core tests/param.rs),
//! copied as text. Every volume is against its closed form (prism V = l w h, cylinder V = pi r^2 h, a revolved
//! rectangle V = theta / 2 (R2^2 - R1^2) h by Pappus); the tolerances are the ones the code MEETS, measured on the first
//! run (the number in each comment), then pinned.

use std::f64::consts::PI;

use doc_core::{Stmt, diff, read, write};
use vugface_core::model::Model;
use vugface_core::raster;
use vugface_core::view::{Button, Input, Preset, View};

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// MEASURED on the first run: the relative error of brep_core's divergence-theorem mass against each closed form below
/// is at most 4.8e-16 (through hole 1.6e-16, PLATE 4.7e-16 at w 40 and 80, blind bore 3.1e-16, revolve 3.9e-16, pull
/// 1.6e-16 measured); pinned at SR1332's 1e-14.
const PIN: f64 = 1e-14;

fn rect(sk: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\n\
         point {sk}a sketch={sk} x={x0} y={y0}\n\
         point {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\n\
         point {sk}d sketch={sk} x={x0} y={y1}\n\
         line {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\n\
         line {sk}l3 sketch={sk} a={sk}c b={sk}d\n\
         line {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

fn disc(sk: &str, z: f64, x: f64, y: f64, r: f64) -> String {
    format!("sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {sk}p sketch={sk} x={x} y={y}\ncircle {sk}o sketch={sk} centre={sk}p r={r}\n")
}

fn ex(id: &str, sk: &str, outer: &str, len: f64, tail: &str) -> String {
    format!("extrude {id} sketch={sk} outer={outer} dir=[0 0 1] length={len}{tail}\n")
}

/// SR1332's through-hole plate: 40 x 30 x 10, a cutter r 5 about (20, 15) from z = -1 by 12, `as=cut into=plate`.
fn through_hole() -> String {
    format!("{HEAD}{}{}{}{}", rect("s1", 0.0, 0.0, 0.0, 40.0, 30.0), ex("plate", "s1", "s1l1", 10.0, ""), disc("s2", -1.0, 20.0, 15.0, 5.0), ex("hole", "s2", "s2o", 12.0, " as=cut into=plate"))
}

/// The plate with a box cutter `[x0, x1] x [y0, y1]` from z = -1 by 12.
fn plate_cut_by(x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!("{HEAD}{}{}{}{}", rect("s1", 0.0, 0.0, 0.0, 40.0, 30.0), ex("plate", "s1", "s1l1", 10.0, ""), rect("s2", -1.0, x0, y0, x1, y1), ex("cut", "s2", "s2l1", 12.0, " as=cut into=plate"))
}

/// SR1334's plate (doc_core tests/param.rs `PLATE`), byte for byte.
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

/// The PLATE's closed form: w h t minus the bore pi r^2 times the depth it cuts (r = min(w, h) / 8, h = 0.75 w; the
/// cutter runs z -1 to t + 1 on the plate's t, so a plate taller than t + 1 holds a blind bore of depth t0 + 1).
fn plate_volume(w: f64, t: f64, bore: f64) -> f64 {
    let h = 0.75 * w;
    let r = w.min(h) / 8.0;
    w * h * t - PI * r * r * bore
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

/// 64-bit FNV-1a over a frame's RGBA (tests/face.rs's hash).
fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The face over a document: the ground quad a document opens over (the host's `GROUND_MM`), the core's View, the
/// journal's load, the body shown and homed on.
struct Face {
    m: Model,
    v: View,
}

fn ground() -> Model {
    let g = 50.0;
    Model::from_triangles(&[[-g, -g, 0.0], [g, -g, 0.0], [g, g, 0.0], [-g, g, 0.0]], &[[0, 1, 2], [0, 2, 3]]).expect("ground")
}

fn try_open(text: &str) -> Result<Face, String> {
    let doc = read(text).unwrap_or_else(|r| panic!("read: {r:?}\n{text}"));
    let m = ground();
    let mut v: View = View::new(&m, (400, 300), Preset::Una);
    let r = v.design.journal.load(doc)?;
    v.design.face = r.face;
    v.design.body = r.body;
    match v.design.shown() {
        Some(s) => v.home(&s),
        None => v.home(&m),
    }
    Ok(Face { m, v })
}

fn open(text: &str) -> Face {
    try_open(text).unwrap_or_else(|e| panic!("open: {e}"))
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
    fn press(&mut self, p: (f64, f64)) -> bool {
        self.input(Input::Press { button: Button::Left, mods: 0, x: p.0, y: p.1 })
    }
    fn release(&mut self, p: (f64, f64)) -> bool {
        self.input(Input::Release { x: p.0, y: p.1 })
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
    fn bodies(&self) -> usize {
        self.v.design.body.as_ref().map_or(0, |b| b.breps.len())
    }
    fn rows(&self) -> Vec<String> {
        self.v.design.journal.rows()
    }
    /// Up / Down (the panel's keys) until the cursor row starts with `prefix` (upper-cased, the panel's case).
    fn row(&mut self, prefix: &str) {
        let want = prefix.to_uppercase();
        let n = self.rows().len();
        let at = self.rows().iter().position(|r| r.starts_with(&want)).unwrap_or_else(|| panic!("no row {want}: {:?}", self.rows()));
        while self.v.design.journal.cursor > at {
            assert!(self.key("Up"));
        }
        while self.v.design.journal.cursor < at {
            assert!(self.key("Down"));
        }
        assert!(at < n);
    }
    /// The tree panel shown, the cursor on `prefix`'s row, Enter (the row edit opens), `typed`.
    fn edit(&mut self, prefix: &str, typed: &str) {
        if !self.v.design.journal.panel {
            assert!(self.key("t"));
        }
        self.row(prefix);
        assert!(self.key("Return"));
        assert_eq!(self.v.design.journal.edit.as_deref(), Some(""), "Enter opens the row edit");
        assert!(typed.is_empty() || self.typed(typed));
    }
    /// The frame with the panel hidden: what the body looks like.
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
    /// A world point on the screen (f64 camera).
    fn screen(&self, p: [f64; 3]) -> (f64, f64) {
        self.v.project_f64(p).expect("on screen")
    }
    fn sketch_screen(&self, q: (f64, f64)) -> (f64, f64) {
        self.v.design.face.as_ref().expect("a sketch").to_screen(&self.v, sketch_core::Vec2::new(q.0, q.1)).expect("on screen")
    }
    fn stroke(&mut self, a: (f64, f64), b: (f64, f64)) {
        let (sa, sb) = (self.sketch_screen(a), self.sketch_screen(b));
        let mid = self.sketch_screen((0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1)));
        self.press(sa);
        assert!(self.move_to(mid));
        assert!(self.move_to(sb));
        assert!(self.release(sb));
    }
}

// ---- DRAW: the body list is doc_core's Replay::bodies ----

/// MEASURED on the first run and pinned: the 400 x 300 top view of the through-hole plate.
const HOLE_TOP_FNV: u64 = 0x6f99_dd2d_d677_3889;

#[test]
fn the_plate_with_a_hole_draws_the_cut() {
    let mut f = open(&through_hole());
    assert!(f.v.design.face.is_none(), "the cutter's sketch is closed by its cut: no open sketch");
    assert_eq!(f.bodies(), 1, "one body: the plate, cut");
    let want = 40.0 * 30.0 * 10.0 - PI * 25.0 * 10.0;
    println!("through hole: volume {} want {want} rel {:e}", f.volume(), rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
    assert!(f.key("7"));
    let fr = raster::render(&f.m, &f.v);
    // Inside the bore (1.5 mm off its axis, between the grid's millimetre lines): nothing is drawn there, the background.
    let (hx, hy) = f.screen([21.5, 15.5, 10.0]);
    let (hx, hy) = (hx as u32, hy as u32);
    assert_eq!(fr.pixel(hx, hy), raster::rgba(raster::BACKGROUND), "the hole shows the background through it");
    let shown = f.v.design.shown().expect("the body");
    let (px, py) = f.screen([5.0, 5.0, 10.0]);
    let (_, tri) = f.v.hit(&shown, px, py).expect("the plate's top under (5, 5)");
    let lit = raster::tri_colour(&shown, &f.v, tri).expect("lit");
    assert_eq!(fr.pixel(px as u32, py as u32), lit, "the plate is drawn at (5, 5)");
    assert_ne!(fr.pixel(hx, hy), lit, "the hole is not the plate");
    let h = fnv(&fr.rgba);
    println!("hole top FNV {h:#018x}");
    assert_eq!(h, HOLE_TOP_FNV, "the top frame's FNV-1a is {h:#018x}");
}

/// MEASURED on the first run and pinned: the PLATE's tree rows (param rows `id = expr = value`, driven rows with each
/// slot's evaluated value, the cut row's `as=cut into=plate`).
const PLATE_ROWS: &[&str] = &[
    "PARAM W = 40",
    "PARAM H = W*0.75 = 30",
    "PARAM T = 10",
    "SKETCH S1 O=[0 0 0] Z=[0 0 1] X=[1 0 0]",
    "POINT S1A SKETCH=S1 X=0 Y=0",
    "POINT S1B SKETCH=S1 X=(W) Y=0 = X=40",
    "POINT S1C SKETCH=S1 X=(W) Y=(H) = X=40 Y=30",
    "POINT S1D SKETCH=S1 X=0 Y=(H) = Y=30",
    "LINE S1L1 SKETCH=S1 A=S1A B=S1B",
    "LINE S1L2 SKETCH=S1 A=S1B B=S1C",
    "LINE S1L3 SKETCH=S1 A=S1C B=S1D",
    "LINE S1L4 SKETCH=S1 A=S1D B=S1A",
    "EXTRUDE PLATE SKETCH=S1 OUTER=S1L1 DIR=[0 0 1] LENGTH=(T) = LENGTH=10",
    "SKETCH S2 O=[0 0 -1] Z=[0 0 1] X=[1 0 0]",
    "POINT S2P SKETCH=S2 X=(W/2) Y=(H/2) = X=20 Y=15",
    "CIRCLE S2O SKETCH=S2 CENTRE=S2P R=(MIN(W,H)/8) = R=3.75",
    "EXTRUDE HOLE = CUT INTO PLATE, LENGTH (T+2) = LENGTH=12", // VUGFACECUT (SR1343, D2): operation first (was the writer's line `EXTRUDE HOLE SKETCH=S2 OUTER=S2O DIR=[0 0 1] LENGTH=(T+2) AS=CUT INTO=PLATE = LENGTH=12`)
];

#[test]
fn the_param_plate_draws_and_its_rows_name_params_and_values() {
    let f = open(PLATE);
    assert!(f.v.design.face.is_none());
    assert_eq!(f.bodies(), 1);
    let want = plate_volume(40.0, 10.0, 10.0);
    println!("PLATE: volume {} want {want} rel {:e}", f.volume(), rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN);
    let rows = f.rows();
    println!("{rows:#?}");
    assert_eq!(rows, PLATE_ROWS);
}

/// SR598's hold through the body table: a fillet whose edge name resolves on no edge is held, its dependant chamfer
/// waits on it (`Upstream`), both rows are painted by the one way (`Journal::faulted`), and the other body and the
/// held fillet's own `on` box still draw (2 x 10^3 mm^3).
#[test]
fn a_held_root_keeps_the_other_bodies_and_names_its_dependants() {
    let text = format!(
        "{HEAD}{}{}{}{}fillet f1 on=x edges=[[extrude side 0 9]] r=1\nchamfer c1 on=f1 edges=[[extrude side 0 9]] d1=1 d2=1\n",
        rect("s1", 0.0, 0.0, 0.0, 10.0, 10.0),
        ex("x", "s1", "s1l1", 10.0, ""),
        rect("s2", 0.0, 20.0, 0.0, 30.0, 10.0),
        ex("y", "s2", "s2l1", 10.0, "")
    );
    let f = open(&text);
    let j = &f.v.design.journal;
    let words: Vec<String> = j.faults.iter().map(|x| x.to_string()).collect();
    println!("{words:?}");
    assert!(words.iter().any(|w| w.contains(", f1: the edge [extrude side 0 9] is not on the body; pick the edge again")), "{words:?}");
    assert!(words.iter().any(|w| w.ends_with(", c1: it waits on f1, which could not be made; mend f1 first")), "{words:?}");
    let at = |id: &str| j.doc.stmts.iter().position(|s| s.id() == Some(id)).unwrap();
    assert!(j.faulted(at("f1")) && j.faulted(at("c1")), "the held root and its dependant are painted");
    assert!(!j.faulted(at("x")) && !j.faulted(at("y")));
    assert_eq!(f.bodies(), 2, "the untouched body and the held fillet's on box draw");
    assert!(rel(f.volume(), 2000.0) <= PIN, "volume {}", f.volume());
}

// ---- EDIT: one road (apply then adopt), one snapshot, nothing changed by a refusal ----

#[test]
fn editing_param_w_previews_then_commits_one_line_and_undo_restores() {
    let mut f = open(PLATE);
    let before = f.v.design.journal.depth();
    f.edit("param w ", "80");
    // The preview: the body at w = 80; the document (what a save writes) is still PLATE.
    assert!(rel(f.volume(), plate_volume(80.0, 10.0, 10.0)) <= PIN, "preview volume {}", f.volume());
    assert_eq!(f.text(), PLATE, "a preview never reaches the document");
    assert_eq!(f.v.design.journal.depth(), before);
    assert!(f.key("Return"));
    assert_eq!(f.v.design.journal.note, None);
    let v80 = f.volume();
    println!("w=80: volume {v80} rel {:e}", rel(v80, plate_volume(80.0, 10.0, 10.0)));
    assert!(rel(v80, plate_volume(80.0, 10.0, 10.0)) <= PIN);
    assert_eq!(diff(&read(PLATE).unwrap(), &f.v.design.journal.doc).text(), "~ param w value: 40 -> 80\n");
    assert_eq!(f.text(), PLATE.replace("param w value=40\n", "param w value=80\n"));
    assert_eq!(f.v.design.journal.depth(), (before.0 + 1, 0), "one snapshot");
    assert!(f.key("u"));
    assert_eq!(f.text(), PLATE, "one u restores the bytes");
    assert!(rel(f.volume(), plate_volume(40.0, 10.0, 10.0)) <= PIN);
    assert!(f.key("U"));
    assert_eq!(f.text(), PLATE.replace("param w value=40\n", "param w value=80\n"));
    assert!(f.key("u"));
    // Escape drops a preview, and so does a click elsewhere.
    let committed = f.volume();
    f.edit("param w ", "60");
    assert!(rel(f.volume(), plate_volume(60.0, 10.0, 10.0)) <= PIN);
    assert!(f.key("Escape"));
    assert_eq!(f.v.design.journal.edit, None);
    assert_eq!(f.volume(), committed, "Escape: the committed body");
    f.edit("param w ", "70");
    assert!(rel(f.volume(), plate_volume(70.0, 10.0, 10.0)) <= PIN);
    f.press((3.0, 3.0));
    f.release((3.0, 3.0));
    assert_eq!(f.v.design.journal.edit, None, "a click closes the edit");
    assert_eq!(f.volume(), committed, "a click: the committed body");
    assert_eq!(f.text(), PLATE);
}

#[test]
fn an_expression_typed_into_a_driven_row_is_kept_and_a_number_makes_it_literal() {
    let mut f = open(PLATE);
    f.edit("extrude plate ", "t*2");
    assert!(f.key("Return"));
    assert_eq!(f.v.design.journal.note, None);
    let line = "extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=(t*2)";
    assert!(f.text().lines().any(|l| l == line), "{}", f.text());
    // The plate 20 tall, the cutter z -1 to 11: a blind bore 11 deep.
    let want = plate_volume(40.0, 20.0, 11.0);
    println!("t*2: volume {} want {want} rel {:e}", f.volume(), rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN);
    assert!(f.rows().iter().any(|r| r == &format!("{} = LENGTH=20", line.to_uppercase())), "{:?}", f.rows());
    assert!(f.key("u"));
    assert_eq!(f.text(), PLATE);
    f.edit("extrude plate ", "20");
    assert!(f.key("Return"));
    assert!(f.text().lines().any(|l| l == "extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=20"), "a number is a literal");
    assert!(rel(f.volume(), want) <= PIN);
    // `(t)` and `t` are one tree: typing `(t)` writes the canonical `(t)`.
    assert!(f.key("u"));
    f.edit("extrude plate ", "(t)");
    assert!(f.key("Return"));
    assert_eq!(f.text(), PLATE, "`(t)` re-enters the same expression: no change, no snapshot");
}

/// Each refusal: named at the row, and the document bytes, the undo depth and the drawn frame exactly as before.
fn refused(text: &str, row: &str, typed: &str, name: &str, at: &str) {
    let mut f = open(text);
    let (doc0, depth0, frame0) = (f.text(), f.v.design.journal.depth(), f.frame_hash());
    f.edit(row, typed);
    assert!(f.key("Return"));
    let j = &f.v.design.journal;
    let note = j.note.clone().expect("a refusal");
    println!("{typed}: {note}");
    assert!(note.contains(name), "{note}");
    let k = j.doc.stmts.iter().position(|s| s.id() == Some(at)).unwrap();
    assert_eq!(j.refused.as_ref().map(|(i, w)| (*i, w.contains(name))), Some((k, true)), "the refused row is {at}'s");
    assert!(note.starts_with(&format!("line {}:", k + 2)), "{note}");
    assert_eq!((f.text(), f.v.design.journal.depth(), f.frame_hash()), (doc0, depth0, frame0), "nothing changed");
}

#[test]
fn a_bad_expression_or_a_refusing_dependant_changes_nothing() {
    refused(PLATE, "extrude plate ", "t*", "the sum does not read from here; check its signs, its names and its parentheses", "plate");
    refused(PLATE, "extrude plate ", "q+1", "there is no q on an earlier line; check the name, or move its line above this one", "plate");
    refused(&format!("{PLATE}param g value=(t/(w-50))\n"), "param w ", "50", "this divides by zero; change what stands after the /", "g");
}

/// A revolve of the rectangle [5, 10] x [0, 20] about the sketch's y axis by `angle` (the writer's token).
fn revolved(angle: &str, pre: &str) -> String {
    format!("{HEAD}{pre}{}revolve r sketch=s1 outer=s1l1 axis_o=[0 0] axis_d=[0 1] angle={angle}\n", rect("s1", 0.0, 5.0, 0.0, 10.0, 20.0))
}

/// R1: in an angle row what the person types is degrees: `90` and `45*2` give the same body (theta = pi / 2:
/// V = theta / 2 (10^2 - 5^2) 20 = 375 pi), the expression stored `(deg(45*2))` and shown back `(45*2)°`; a
/// hand-written `(pi()/2)` shows with `rad` and its value in degrees, and survives an unrelated edit byte for byte.
#[test]
fn an_angle_row_takes_degrees_literal_or_expression() {
    let want = 375.0 * PI;
    let mut f = open(&revolved("3.141592653589793", ""));
    f.edit("revolve r ", "90");
    assert!(f.key("Return"));
    let lit = f.volume();
    println!("revolve 90: volume {lit} want {want} rel {:e}", rel(lit, want));
    assert!(rel(lit, want) <= PIN);
    assert!(f.key("u"));
    f.edit("revolve r ", "45*2");
    assert!(f.key("Return"));
    assert_eq!(f.v.design.journal.note, None);
    assert_eq!(f.volume(), lit, "45*2 degrees is the 90 degrees body");
    assert!(f.text().contains("angle=(deg(45*2))"), "{}", f.text());
    let row = f.rows().into_iter().find(|r| r.starts_with("REVOLVE R ")).unwrap();
    assert!(row.contains("ANGLE=(45*2)°") && row.ends_with(" = ANGLE=90°"), "{row}");
    let mut g = open(&revolved("(pi()/2)", "param q value=1\n"));
    assert!(rel(g.volume(), want) <= PIN);
    let row = g.rows().into_iter().find(|r| r.starts_with("REVOLVE R ")).unwrap();
    assert!(row.contains("ANGLE=(PI()/2)RAD") && row.ends_with(" = ANGLE=90°"), "{row}");
    let line = g.text().lines().find(|l| l.starts_with("revolve r ")).unwrap().to_string();
    g.edit("param q ", "2");
    assert!(g.key("Return"));
    assert!(g.text().contains("param q value=2\n"));
    assert!(g.text().lines().any(|l| l == line), "the hand-written angle is byte-identical after an unrelated edit");
}

/// Condition 3: every single-key shortcut of THE key table types into an open row edit (it is a field): no tool opens,
/// no help, the panel stays, the document is unchanged; Escape closes it.
#[test]
fn every_tool_key_types_into_an_open_row_edit() {
    let mut keys: Vec<String> = Vec::new();
    for (k, _) in vugface_core::help::SHORTCUTS {
        for part in k.split(" / ") {
            let part = part.trim();
            let one = if part == "Shift+f" { "F" } else { part };
            if one.chars().count() == 1 && !keys.iter().any(|x| x == one) {
                keys.push(one.to_string());
            }
        }
    }
    println!("single keys: {keys:?}");
    assert!(keys.len() >= 15 && keys.iter().any(|k| k == "f") && keys.iter().any(|k| k == "F"), "{keys:?}");
    let mut f = open(PLATE);
    f.edit("param t ", "");
    for k in &keys {
        assert!(f.key(k), "{k} is typed");
    }
    let j = &f.v.design.journal;
    assert_eq!(j.edit.as_deref(), Some(keys.concat().as_str()), "every key went into the row");
    assert!(f.v.fillet.is_none() && f.v.help.is_none() && f.v.design.face.is_none() && j.panel);
    assert_eq!(f.text(), PLATE);
    assert!(f.key("Escape"));
    assert_eq!(f.v.design.journal.edit, None);
    assert_eq!(f.text(), PLATE);
}

// ---- INTENT: a face writer leaves every statement it was not asked to change byte-identical ----

#[test]
fn a_new_sketch_line_on_the_param_plate_keeps_every_param_driven_and_cut_line() {
    let mut f = open(PLATE);
    assert!(f.key("7"));
    let off = f.screen([-6.0, -6.0, 0.0]);
    f.move_to(off);
    assert!(f.key("l"), "the line tool opens a sketch beside the plate");
    f.stroke((-6.0, -6.0), (-2.0, -6.0));
    let text = f.text();
    println!("{text}");
    assert!(text.starts_with(PLATE), "every PLATE line byte-identical, in order, the new sketch after them");
    assert!(text.len() > PLATE.len());
    assert!(text[PLATE.len()..].lines().all(|l| l.starts_with("sketch s ") || l.contains(" sketch=s ")), "{}", &text[PLATE.len()..]);
    assert_eq!(f.bodies(), 1);
    assert!(rel(f.volume(), plate_volume(40.0, 10.0, 10.0)) <= PIN);
}

/// A sketch whose second point is driven by `a`, no feature: it is the open sketch.
fn open_driven() -> String {
    format!("{HEAD}param a value=10\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint s1a sketch=s1 x=0 y=0\npoint s1b sketch=s1 x=(a) y=0\nline s1l1 sketch=s1 a=s1a b=s1b\n")
}

#[test]
fn an_open_driven_sketch_keeps_its_driven_line_when_a_line_is_drawn_in_it() {
    let mut f = open(&open_driven());
    assert!(f.v.design.face.is_some(), "s1 is open");
    assert!(f.key("7"));
    assert!(f.key("l"));
    f.stroke((20.0, 20.0), (30.0, 20.0));
    let text = f.text();
    println!("{text}");
    for l in open_driven().lines() {
        assert!(text.lines().any(|t| t == l), "kept byte-identical: {l}\n{text}");
    }
    assert!(text.lines().count() > open_driven().lines().count());
}

/// R2: a driven point is not dragged: the press is refused naming the expression, the point does not move through the
/// drag, the document and the snapshots are unchanged.
#[test]
fn a_driven_point_is_refused_by_the_drag_and_does_not_move() {
    let mut f = open(&open_driven());
    assert!(f.key("7"));
    let (doc0, depth0) = (f.text(), f.v.design.journal.depth());
    let at = |f: &Face| f.v.design.face.as_ref().unwrap().sketch.point(sketch_core::PointRef::Point(sketch_core::EntityId(1))).unwrap();
    let p0 = at(&f);
    assert_eq!((p0.x, p0.y), (10.0, 0.0));
    let s = f.sketch_screen((10.0, 0.0));
    f.press(s);
    assert_eq!(f.v.design.refusal.as_deref(), Some("driven by (a): edit the row"));
    let to = f.sketch_screen((14.0, 6.0));
    f.move_to(to);
    let p1 = at(&f);
    assert_eq!((p1.x, p1.y), (10.0, 0.0), "the driven point stays through the drag");
    f.release(to);
    assert_eq!(at(&f).x, 10.0);
    assert_eq!((f.text(), f.v.design.journal.depth()), (doc0, depth0));
}

/// A pull on the cut plate: a rectangle beside it pulled 5 (typed) adds a NEW body (its sketch and its extrude only:
/// every diff entry an Added), the cut plate untouched: the summed volume 40 30 10 - 250 pi + 8 8 5.
#[test]
fn a_pull_on_the_cut_plate_adds_a_new_body_only() {
    let base = through_hole();
    let mut f = open(&base);
    assert!(f.key("7"));
    let off = f.screen([-10.0, -10.0, 0.0]);
    f.move_to(off);
    assert!(f.key("l"));
    let sq = [(-10.0, -10.0), (-2.0, -10.0), (-2.0, -2.0), (-10.0, -2.0)];
    for i in 0..4 {
        f.stroke(sq[i], sq[(i + 1) % 4]);
    }
    let c = f.sketch_screen((-6.0, -6.0));
    f.move_to(c);
    assert!(f.key("e"));
    assert!(f.typed("5"));
    assert!(f.key("Return"));
    let text = f.text();
    assert!(text.starts_with(&base), "every line of the cut plate byte-identical\n{text}");
    let d = diff(&read(&base).unwrap(), &f.v.design.journal.doc);
    assert!(d.entries.iter().all(|e| matches!(e, doc_core::Entry::Added { .. })), "{}", d.text());
    assert!(f.v.design.journal.doc.stmts.iter().any(|s| matches!(s, Stmt::Extrude { .. }) && s.id().is_some_and(|i| i.starts_with('x'))), "a new extrude");
    assert_eq!(f.bodies(), 2);
    let want = 40.0 * 30.0 * 10.0 - PI * 25.0 * 10.0 + 8.0 * 8.0 * 5.0;
    println!("pull: volume {} want {want} rel {:e}", f.volume(), rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {}", f.volume());
}

// ---- FAIL: a statement that fails replay is shown the one way: `line N: <fault> <id>`, nothing changed ----

/// VUGFLUSHFOLD (SR1344): the hole's cutter shortened to end flush with the plate's top (z -1 .. 10) was refused with
/// doc_core's retired `FLUSH_HINT` until SR1337 settled coincident faces; it now commits ONE line and draws the same
/// through hole (MEASURED: V rel 4.7e-16, the frame's FNV unchanged), and Undo restores the document.
#[test]
fn a_flush_cut_commits_one_line_and_draws_the_same_through_hole() {
    let mut f = open(PLATE);
    let (doc0, depth0, frame0) = (f.text(), f.v.design.journal.depth(), f.frame_hash());
    f.edit("extrude hole ", "11");
    assert!(f.key("Return"));
    assert_eq!(f.v.design.journal.note, None, "committed, not refused");
    assert_eq!(f.text(), PLATE.replace("length=(t+2) as=cut", "length=11 as=cut"), "one line changed");
    assert_eq!(f.v.design.journal.depth(), (depth0.0 + 1, 0), "one snapshot");
    assert_eq!(f.bodies(), 1);
    let want = plate_volume(40.0, 10.0, 10.0);
    println!("flush cut: volume {} want {want} rel {:e}", f.volume(), rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {}", f.volume());
    assert_eq!(f.frame_hash(), frame0, "the same through hole, drawn the same");
    assert!(f.key("u"));
    assert_eq!(f.text(), doc0, "Undo restores the document");
}

#[test]
fn an_empty_or_split_cut_refuses_its_open_by_line_and_name() {
    let empty = try_open(&plate_cut_by(-5.0, -5.0, 45.0, 35.0)).err().expect("refused");
    println!("{empty}");
    assert_eq!(empty, "line 21, cut: nothing is left of the body; make the cut smaller, or move it");
    let split = try_open(&plate_cut_by(15.0, -5.0, 25.0, 35.0)).err().expect("refused");
    println!("{split}");
    assert_eq!(split, "line 21, cut: the body would be in 2 pieces, and a body is one piece; change it so that it holds together");
}

// ---- VUGFLUSHFOLD (SR1344): the through hole a person writes ----

/// doc_core tests/flush.rs `THROUGH_FLUSH`, byte for byte: the hole's circle drawn ON the plate's top face (z = 10) and
/// cut down exactly the plate's thickness, which SR1337's booleans now take.
const THROUGH_FLUSH: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s1a sketch=s1 x=0 y=0
point s1b sketch=s1 x=40 y=0
point s1c sketch=s1 x=40 y=30
point s1d sketch=s1 x=0 y=30
line s1l1 sketch=s1 a=s1a b=s1b
line s1l2 sketch=s1 a=s1b b=s1c
line s1l3 sketch=s1 a=s1c b=s1d
line s1l4 sketch=s1 a=s1d b=s1a
extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10
sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]
point s2p sketch=s2 x=20 y=15
circle s2o sketch=s2 centre=s2p r=5
extrude hole sketch=s2 outer=s2o dir=[0 0 -1] length=10 as=cut into=plate
";

#[test]
fn the_flush_through_hole_a_person_writes_draws_the_hole() {
    let mut f = open(THROUGH_FLUSH);
    assert!(f.v.design.face.is_none(), "the cutter's sketch is closed by its cut: no open sketch");
    assert_eq!(f.bodies(), 1, "one body: the plate, cut");
    let want = 40.0 * 30.0 * 10.0 - PI * 25.0 * 10.0;
    println!("flush through hole: volume {} want {want} rel {:e}", f.volume(), rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
    assert!(f.key("7"));
    let fr = raster::render(&f.m, &f.v);
    // Inside the bore (1.5 mm off its axis): the background shows through.
    let (hx, hy) = f.screen([21.5, 15.5, 10.0]);
    let (hx, hy) = (hx as u32, hy as u32);
    assert_eq!(fr.pixel(hx, hy), raster::rgba(raster::BACKGROUND), "the hole shows the background through it");
    let shown = f.v.design.shown().expect("the body");
    let (px, py) = f.screen([5.0, 5.0, 10.0]);
    let (_, tri) = f.v.hit(&shown, px, py).expect("the plate's top under (5, 5)");
    let lit = raster::tri_colour(&shown, &f.v, tri).expect("lit");
    assert_eq!(fr.pixel(px as u32, py as u32), lit, "the plate is drawn at (5, 5)");
    assert_ne!(fr.pixel(hx, hy), lit, "the hole is not the plate");
    // MEASURED: the same body as SR1340's -1 / 12 cutter, drawn the same: its pinned top frame.
    let h = fnv(&fr.rgba);
    println!("flush through hole top FNV {h:#018x}");
    assert_eq!(h, HOLE_TOP_FNV, "the top frame's FNV-1a is {h:#018x}");
}

/// DEBUG-NAMES (LEDGER SR1758): a refusal in the design panel is shown whole. A note of one row is drawn as it always was, to the pixel: the same
/// text at the same place on the same frame; a longer one takes rows upward from the foot, and nothing of the frame outside them moves.
#[test]
fn a_long_note_is_shown_whole_and_a_short_one_as_before() {
    use vugface_core::journal::{ROW_PX, panel_x0};
    let mut f = open(PLATE);
    assert!(f.key("t"));
    let bare = raster::render(&f.m, &f.v);
    let (x0, h, w) = (panel_x0(bare.width), bare.height as f32, bare.width as usize);
    for short in ["line 9: no", "saved"] {
        f.v.design.journal.note = Some(short.into());
        let mut want = raster::render(&f.m, &{ f.v.design.journal.note = None; f.v.clone() });
        let col = raster::rgba(if short.starts_with("line ") { vugface_core::sketch::REFUSED } else { vugface_core::sketch::INK });
        raster::text(&mut want, &short.to_uppercase(), x0 + 4.0, h - ROW_PX, col);
        f.v.design.journal.note = Some(short.into());
        assert!(raster::render(&f.m, &f.v).rgba == want.rgba, "{short}: one row is as before");
    }
    let long = "line 9: there is no q on an earlier line; check the name, or move its line above this one";
    f.v.design.journal.note = Some(long.into());
    let got = raster::render(&f.m, &f.v);
    let cols = ((w as f32 - x0 - 8.0) / 8.0).floor() as usize;
    let rows = long.len().div_ceil(cols);
    assert!(rows > 1);
    let moved: Vec<usize> = (0..got.rgba.len() / 4).filter(|i| got.rgba[i * 4..i * 4 + 4] != bare.rgba[i * 4..i * 4 + 4]).collect();
    let (top, left) = (moved.iter().map(|i| i / w).min().unwrap() as f32, moved.iter().map(|i| i % w).min().unwrap() as f32);
    assert!(left >= x0 && top <= h - rows as f32 * ROW_PX + 2.0, "{rows} rows of {cols}, from {top} of {h}");
}
