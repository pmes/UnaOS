// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACECUT (LEDGER SR1343), commit 2 of 2: THE CUT / JOIN PULL. A person draws a circle ON a body's face and pulls it:
//! into the body it cuts (a pocket, or THROUGH when dragged past the far face), away from it it joins (a boss), on no
//! body it is a new body; `o` overrides; a refusal stays at the pull by name and Escape leaves everything as it was.
//! Driven only through `View::input` on `View<()>` (the UnaOS face). Every length is EXACT (SR1337's flush booleans:
//! the sketch ON the face, the depth as typed, THROUGH the far extent). References: the 40 x 30 x 10 plate (12000 mm^3),
//! a cylinder pi r^2 h, a circular segment r^2 acos(d / r) - d sqrt(r^2 - d^2); tolerances measured, then pinned.

use std::f64::consts::PI;
use std::time::Instant;

use doc_core::{Entry, Stmt, diff, read, write};
use vugface_core::model::Model;
use vugface_core::raster;
use vugface_core::view::{Button, Input, Preset, View};

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// MEASURED on the first run (each test prints its relative error), every closed form written with the radius the
/// sketch holds (`Face::r`: the dimension tool's solve, 5 to about 1e-10, itself checked to 1e-9); pinned below.
const PIN: f64 = 1e-14;

/// The plate on sketch frame (o, z, x): its 40 x 30 rectangle extruded 10 along z.
fn plate_doc(o: [f64; 3], z: [f64; 3], x: [f64; 3]) -> String {
    let v = |a: [f64; 3]| format!("[{} {} {}]", a[0], a[1], a[2]);
    format!(
        "{HEAD}sketch s1 o={} z={} x={}\n\
         point s1a sketch=s1 x=0 y=0\npoint s1b sketch=s1 x=40 y=0\npoint s1c sketch=s1 x=40 y=30\npoint s1d sketch=s1 x=0 y=30\n\
         line s1l1 sketch=s1 a=s1a b=s1b\nline s1l2 sketch=s1 a=s1b b=s1c\nline s1l3 sketch=s1 a=s1c b=s1d\nline s1l4 sketch=s1 a=s1d b=s1a\n\
         extrude plate sketch=s1 outer=s1l1 dir={} length=10\n",
        v(o),
        v(z),
        v(x),
        v(z)
    )
}

/// A rigid placement: world = o + x X + y Y + z Z.
#[derive(Clone, Copy)]
struct Place {
    o: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    z: [f64; 3],
}

const AXES: Place = Place { o: [0.0; 3], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0] };
/// Condition 2: an arbitrary rigid motion (z (2, -1, 2) / 3, x (2, 2, -1) / 3, y = z x x = (-1, 2, 2) / 3, moved by (7, -3, 11)).
const TURNED: Place = Place {
    o: [7.0, -3.0, 11.0],
    x: [2.0 / 3.0, 2.0 / 3.0, -1.0 / 3.0],
    y: [-1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0],
    z: [2.0 / 3.0, -1.0 / 3.0, 2.0 / 3.0],
};

impl Place {
    fn w(&self, p: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| self.o[k] + p[0] * self.x[k] + p[1] * self.y[k] + p[2] * self.z[k])
    }
    fn doc(&self) -> String {
        plate_doc(self.o, self.z, self.x)
    }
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
    at: Place,
    /// The last circle's radius as the sketch holds it (the dimension tool's solve: 5 to about 1e-10), the r every
    /// closed form below is written with.
    r: f64,
    /// The last circle's centre in world coordinates, as solved.
    c: [f64; 3],
}

fn ground() -> Model {
    let g = 50.0;
    Model::from_triangles(&[[-g, -g, 0.0], [g, -g, 0.0], [g, g, 0.0], [-g, g, 0.0]], &[[0, 1, 2], [0, 2, 3]]).expect("ground")
}

fn open_at(text: &str, at: Place) -> Face {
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
    Face { m, v, at, r: 0.0, c: [0.0; 3] }
}

fn open(text: &str) -> Face {
    open_at(text, AXES)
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
    /// The screen point of plate-local point `p` (the placement's world).
    fn s(&self, p: [f64; 3]) -> (f64, f64) {
        self.v.project_f64(self.at.w(p)).expect("on screen")
    }
    fn move_to(&mut self, p: [f64; 3]) -> bool {
        let s = self.s(p);
        self.input(Input::Move { x: s.0, y: s.1 })
    }
    fn press(&mut self, p: [f64; 3]) -> bool {
        let s = self.s(p);
        self.input(Input::Press { button: Button::Left, mods: 0, x: s.0, y: s.1 })
    }
    fn release(&mut self, p: [f64; 3]) -> bool {
        let s = self.s(p);
        self.input(Input::Release { x: s.0, y: s.1 })
    }
    fn click(&mut self, p: [f64; 3]) {
        self.press(p);
        self.release(p);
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
    fn label(&self) -> Option<String> {
        vugface_core::sketch::pull_label(&self.v)
    }
    fn frame_hash(&mut self) -> u64 {
        fnv(&raster::render(&self.m, &self.v).rgba)
    }
    fn state(&mut self) -> (String, (usize, usize), u64) {
        (self.text(), self.v.design.journal.depth(), self.frame_hash())
    }
    /// A circle drawn ON the face under (cx, cy, top) (`c` with the cursor over it opens the sketch on the face), its
    /// radius made exactly `r` by the dimension tool (`d`, a click on the rim, the diameter typed, Enter).
    fn circle(&mut self, c: [f64; 3], r: f64) {
        self.move_to(c);
        assert!(self.key("c"), "c opens the circle tool");
        let rim = [c[0] + r * 1.02, c[1], c[2]];
        let mid = [c[0] + r * 0.5, c[1], c[2]];
        self.press(c);
        assert!(self.move_to(mid));
        assert!(self.move_to(rim));
        assert!(self.release(rim));
        assert!(self.key("d"));
        self.click(rim);
        assert!(self.typed(&format!("{}", 2.0 * r)));
        assert!(self.key("Return"));
        assert_eq!(self.v.design.refusal, None);
        let face = self.v.design.face.as_ref().expect("the sketch");
        let id = face.sketch.entities().iter().position(|e| matches!(e, sketch_core::Entity::Circle { .. })).expect("a circle");
        let got = face.sketch.radius(sketch_core::EntityId(id as u32)).unwrap();
        assert!((got - r).abs() <= 1e-9, "radius {got}");
        self.r = got;
        let q = face.sketch.point(sketch_core::PointRef::Centre(sketch_core::EntityId(id as u32))).unwrap();
        let w = face.plane.at(q.x, q.y, 0.0);
        self.c = [w.x, w.y, w.z];
        self.move_to(c);
    }
    /// A rectangle drawn ON the face (the line tool opened with the cursor over `on`), its corners as given.
    fn rect(&mut self, on: [f64; 3], q: [[f64; 3]; 4]) {
        self.move_to(on);
        assert!(self.key("l"));
        for i in 0..4 {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])];
            self.press(a);
            assert!(self.move_to(mid));
            assert!(self.move_to(b));
            assert!(self.release(b));
        }
        self.move_to(on);
    }
    /// The pick at plate-local `p` (the ray's first hit), as plate-local z.
    fn hit_z(&self, p: [f64; 3]) -> f64 {
        let shown = self.v.design.shown().expect("a body");
        let s = self.s(p);
        let (h, _) = self.v.hit(&shown, s.0, s.1).expect("a hit");
        let d = [h.x as f64 - self.at.o[0], h.y as f64 - self.at.o[1], h.z as f64 - self.at.o[2]];
        d[0] * self.at.z[0] + d[1] * self.at.z[1] + d[2] * self.at.z[2]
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
}

const TOP: f64 = 10.0;

/// `e` with the cursor on the circle, the depth typed (signed along the face's outward normal), Enter.
fn pull_typed(f: &mut Face, d: &str) {
    assert!(f.key("e"));
    assert!(f.typed(d));
    assert!(f.key("Return"));
}

// ---- PULL ----

fn pocket(at: Place) {
    let mut f = open_at(&at.doc(), at);
    f.circle([20.0, 15.0, TOP], 5.0);
    let before = f.text();
    let depth = f.v.design.journal.depth().0;
    assert!(f.key("e"));
    assert!(f.typed("-4"));
    assert_eq!(f.label().as_deref(), Some("CUT INTO PLATE 4"));
    assert!(f.key("Return"));
    assert!(f.v.design.pull.is_none() && f.v.design.face.is_none(), "committed, the sketch closed");
    let text = f.text();
    assert!(text.starts_with(&before), "every earlier line byte-identical\n{text}");
    let added = &text[before.len()..];
    println!("{added}");
    assert_eq!(added.lines().count(), 1, "ONE statement appended: {added}");
    assert!(added.starts_with("extrude x0 sketch=s outer=") && added.ends_with(" length=4 as=cut into=plate\n"), "{added}");
    let d = diff(&read(&before).unwrap(), &f.v.design.journal.doc);
    assert!(d.entries.iter().all(|e| matches!(e, Entry::Added { .. })), "{}", d.text());
    assert_eq!(f.v.design.journal.depth().0, depth + 1, "one snapshot");
    assert_eq!(f.bodies(), 1);
    let want = 12000.0 - PI * f.r * f.r * 4.0;
    println!("pocket: rel {:e}", rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
    assert!(f.rows().iter().any(|r| r == "EXTRUDE X0 = CUT INTO PLATE, LENGTH 4"), "{:?}", f.rows());
    // The pick from the top view (the axis-aligned plate): the pocket's floor at z 6 under its centre, the plate's top
    // at z 10 beside it; the pixel there the picked triangle's lit colour.
    if at.o == AXES.o && at.z == AXES.z {
        assert!(f.key("7"));
        assert!((f.hit_z([20.5, 15.5, TOP]) - 6.0).abs() <= 1e-3, "{}", f.hit_z([20.5, 15.5, TOP]));
        assert!((f.hit_z([5.0, 5.0, TOP]) - 10.0).abs() <= 1e-3);
        let fr = raster::render(&f.m, &f.v);
        let shown = f.v.design.shown().unwrap();
        let (px, py) = f.s([5.0, 5.0, TOP]);
        let (_, tri) = f.v.hit(&shown, px, py).unwrap();
        assert_eq!(fr.pixel(px as u32, py as u32), raster::tri_colour(&shown, &f.v, tri).unwrap());
    }
}

#[test]
fn a_circle_on_the_top_face_pulled_in_4_cuts_a_pocket() {
    pocket(AXES);
}

fn through(at: Place) -> Face {
    let mut f = open_at(&at.doc(), at);
    f.circle([20.0, 15.0, TOP], 5.0);
    assert!(f.key("e"));
    f.move_to([20.0, 15.0, -5.0]);
    assert_eq!(f.label().as_deref(), Some("CUT THROUGH INTO PLATE"), "dragged past the far face");
    let far = f.v.design.combine.as_ref().and_then(|c| c.target()).expect("on the plate").far;
    assert_eq!(f.v.design.pull.as_ref().unwrap().distance, -far, "snapped to the far extent");
    assert!((far - 10.0).abs() <= 1e-12, "far {far}");
    f.click([20.0, 15.0, -5.0]);
    assert!(f.v.design.pull.is_none());
    assert!(f.text().ends_with(&format!(" length={} as=cut into=plate\n", doc_core::f64_text(far))), "{}", f.text());
    let want = 12000.0 - PI * f.r * f.r * 10.0;
    println!("through: rel {:e}", rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
    f
}

#[test]
fn dragged_past_the_far_face_it_snaps_through() {
    let mut f = through(AXES);
    assert!(f.key("7"));
    let fr = raster::render(&f.m, &f.v);
    let (hx, hy) = f.s([21.5, 15.5, TOP]);
    assert_eq!(fr.pixel(hx as u32, hy as u32), raster::rgba(raster::BACKGROUND), "the hole shows the background");
}

fn boss(at: Place) {
    let mut f = open_at(&at.doc(), at);
    f.circle([20.0, 15.0, TOP], 5.0);
    assert!(f.key("e"));
    assert!(f.typed("6"));
    assert_eq!(f.label().as_deref(), Some("JOIN INTO PLATE 6"));
    assert!(f.key("Return"));
    assert!(f.text().ends_with(" length=6 as=join into=plate\n"), "{}", f.text());
    assert_eq!(f.bodies(), 1);
    let want = 12000.0 + PI * f.r * f.r * 6.0;
    println!("boss: rel {:e}", rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
}

#[test]
fn pulled_out_6_it_joins_a_boss() {
    boss(AXES);
}

/// Condition 2: the pocket, the through hole and the boss on the plate placed by an arbitrary rigid motion: the same
/// closed forms (nothing in the rule or the pull reads an axis).
#[test]
fn the_pocket_through_and_boss_in_a_turned_frame() {
    pocket(TURNED);
    through(TURNED);
    boss(TURNED);
}

/// Rule 5: a circle hanging 3 mm past the plate's edge (centre x 38, r 5) pulled through cuts the overlap:
/// 12000 - 10 (pi 25 - the segment past x 40), the segment 25 acos(2 / 5) - 2 sqrt(21).
#[test]
fn a_profile_partly_on_the_face_cuts_the_overlap() {
    let mut f = open(&AXES.doc());
    f.circle([38.0, 15.0, TOP], 5.0);
    assert!(f.key("e"));
    f.move_to([38.0, 15.0, -5.0]);
    assert_eq!(f.label().as_deref(), Some("CUT THROUGH INTO PLATE"));
    f.click([38.0, 15.0, -5.0]);
    let (r, d) = (f.r, 40.0 - f.c[0]);
    let seg = r * r * (d / r).acos() - d * (r * r - d * d).sqrt();
    let want = 12000.0 - 10.0 * (r * r * PI - seg);
    println!("partly on: rel {:e}", rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "volume {} vs {want}", f.volume());
}

/// Rule 6: a second body under the plate is not touched by a pull drawn on the plate: the through cut writes the plate's
/// thickness and `into=plate`; the body below keeps its volume.
#[test]
fn a_body_behind_the_face_is_not_cut() {
    let under = "sketch s9 o=[0 0 -20] z=[0 0 1] x=[1 0 0]\npoint s9a sketch=s9 x=0 y=0\npoint s9b sketch=s9 x=40 y=0\npoint s9c sketch=s9 x=40 y=30\npoint s9d sketch=s9 x=0 y=30\nline s9l1 sketch=s9 a=s9a b=s9b\nline s9l2 sketch=s9 a=s9b b=s9c\nline s9l3 sketch=s9 a=s9c b=s9d\nline s9l4 sketch=s9 a=s9d b=s9a\nextrude under sketch=s9 outer=s9l1 dir=[0 0 1] length=5\n";
    let mut f = open(&format!("{}{under}", AXES.doc()));
    f.circle([20.0, 15.0, TOP], 5.0);
    assert!(f.key("e"));
    assert!(f.typed("-30"));
    assert_eq!(f.label().as_deref(), Some("CUT THROUGH INTO PLATE"));
    assert!(f.key("Return"));
    assert!(f.text().ends_with(" length=10 as=cut into=plate\n"), "{}", f.text());
    let want = 12000.0 - PI * f.r * f.r * 10.0 + 6000.0;
    println!("behind: rel {:e}", rel(f.volume(), want));
    assert!(rel(f.volume(), want) <= PIN, "the body below is whole: {}", f.volume());
}

/// Condition 3 at the pull: a typed depth past the far extent, and one within tol.lin of it, are THROUGH, written as
/// exactly the far extent; never refused, never longer than the body.
#[test]
fn a_typed_depth_past_or_at_the_far_face_is_through() {
    for typed in ["-25", "-9.9999995"] {
        let mut f = open(&AXES.doc());
        f.circle([20.0, 15.0, TOP], 5.0);
        assert!(f.key("e"));
        assert!(f.typed(typed));
        assert_eq!(f.label().as_deref(), Some("CUT THROUGH INTO PLATE"), "{typed}");
        assert!(f.key("Return"));
        assert!(f.text().ends_with(" length=10 as=cut into=plate\n"), "{typed}: {}", f.text());
        assert!(rel(f.volume(), 12000.0 - PI * f.r * f.r * 10.0) <= PIN);
    }
}

// ---- OVERRIDE ----

/// `o` cycles the operation the row of SHORTCUTS names, in its order (new -> join -> cut -> common), and the record
/// follows: at -4 (CUT) one `o` is COMMON (as=common: the cylinder the plate and the tool share, 100 pi), two more are
/// NEW then JOIN; NEW commits today's new body beside the plate.
#[test]
fn o_cycles_the_operation_and_the_record_follows() {
    let row = vugface_core::help::SHORTCUTS.iter().find(|(k, _)| *k == "o").expect("the o row").1;
    let words: Vec<&str> = row[row.find('(').unwrap() + 1..row.find(')').unwrap()].split(" / ").collect();
    assert_eq!(words, ["new", "join", "cut", "common"], "{row}");
    let mut f = open(&AXES.doc());
    f.circle([20.0, 15.0, TOP], 5.0);
    assert!(f.key("e"));
    assert!(f.typed("-4"));
    let mut seen = vec![f.label().unwrap()];
    for _ in 0..4 {
        assert!(f.key("o"));
        seen.push(f.label().unwrap());
    }
    println!("{seen:?}");
    assert_eq!(seen, ["CUT INTO PLATE 4", "COMMON INTO PLATE 4", "NEW 4", "JOIN INTO PLATE 4", "CUT INTO PLATE 4"]);
    assert!(f.key("o"));
    assert!(f.key("Return"));
    assert!(f.text().ends_with(" length=4 as=common into=plate\n"), "{}", f.text());
    println!("common: rel {:e}", rel(f.volume(), PI * f.r * f.r * 4.0));
    assert!(rel(f.volume(), PI * f.r * f.r * 4.0) <= PIN);
    // NEW: the bare extrude, two bodies (the plate and the tool overlapping it).
    let mut g = open(&AXES.doc());
    g.circle([20.0, 15.0, TOP], 5.0);
    assert!(g.key("e"));
    assert!(g.typed("-4"));
    assert!(g.key("o") && g.key("o"));
    assert_eq!(g.label().as_deref(), Some("NEW 4"));
    assert!(g.key("Return"));
    assert!(g.text().ends_with(" length=4\n"), "{}", g.text());
    assert_eq!(g.bodies(), 2);
    assert!(rel(g.volume(), 12000.0 + PI * g.r * g.r * 4.0) <= PIN);
}

/// Rule 3 and the help row's last clause: a profile on no body is a new body and `o` says why it cannot choose.
#[test]
fn on_no_body_o_names_why_and_the_pull_is_a_new_body() {
    let mut f = open(&AXES.doc());
    f.circle([-20.0, -20.0, 0.0], 5.0);
    assert!(f.key("e"));
    assert!(f.typed("5"));
    assert_eq!(f.label(), None, "a new body's pull is unlabelled, as today");
    assert!(f.key("o"));
    assert_eq!(f.label().as_deref(), Some("NEW 5 ! NO BODY UNDER THE PROFILE"));
    assert!(f.key("Return"));
    assert_eq!(f.bodies(), 2);
    assert!(f.text().ends_with(" length=5\n"), "{}", f.text());
}

// ---- REFUSE (condition 4): the refusal stays at the pull by name; Escape restores bytes, undo depth and frame ----

fn refused_at_the_pull(mut f: Face, to: [f64; 3], name: &str) {
    let before = f.state();
    assert!(f.key("e"));
    f.move_to(to);
    f.click(to);
    let label = f.label().unwrap_or_default();
    println!("{name}: {label}");
    assert!(f.v.design.pull.is_some(), "the pull stays open");
    assert!(label.contains(" ! LINE ") && label.contains(&name.to_uppercase()), "{label}");
    assert_eq!((f.text(), f.v.design.journal.depth()), (before.0.clone(), before.1), "nothing recorded");
    assert!(f.key("Escape"));
    assert!(f.v.design.pull.is_none() && f.v.design.combine.is_none());
    assert_eq!(f.state(), before, "bytes, undo depth and frame as before `e`");
}

#[test]
fn cutting_everything_is_refused_at_the_pull() {
    let mut f = open(&AXES.doc());
    f.rect([20.0, 15.0, TOP], [[-5.0, -5.0, TOP], [45.0, -5.0, TOP], [45.0, 35.0, TOP], [-5.0, 35.0, TOP]]);
    refused_at_the_pull(f, [20.0, 15.0, -5.0], "nothing is left of the body; make the cut smaller, or move it");
}

#[test]
fn a_cut_that_splits_the_plate_is_refused_at_the_pull() {
    let mut f = open(&AXES.doc());
    f.rect([20.0, 15.0, TOP], [[18.0, -5.0, TOP], [22.0, -5.0, TOP], [22.0, 35.0, TOP], [18.0, 35.0, TOP]]);
    refused_at_the_pull(f, [20.0, 15.0, -5.0], "the body would be in 2 pieces, and a body is one piece; change it so that it holds together");
}

/// brep_core's own refusal, in its own sentence: a box as wide as a rod and running on past the lines it touches it along.
#[test]
fn a_brep_core_refusal_is_shown_at_the_pull_in_its_own_words() {
    let mut f = open(&rod_r5());
    let z = 20.0;
    f.rect([20.0, 15.0, z], [[10.0, 10.0, z], [25.0, 10.0, z], [25.0, 20.0, z], [10.0, 20.0, z]]);
    refused_at_the_pull(f, [20.0, 15.0, 15.0], "an edge only touches a round");
}

fn rod_r5() -> String {
    format!("{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint s1p sketch=s1 x=20 y=15\ncircle s1o sketch=s1 centre=s1p r=5\nextrude rod sketch=s1 outer=s1o dir=[0 0 1] length=20\n")
}

/// Old -> new (FLAT-INTO-ROUND, SR1751): refused, "tangent faces"; a box exactly as wide as the rod, from its middle out, takes half of it.
#[test]
fn a_box_as_wide_as_the_rod_takes_half_its_end() {
    let mut f = open(&rod_r5());
    let z = 20.0;
    f.rect([20.0, 15.0, z], [[20.0, 10.0, z], [30.0, 10.0, z], [30.0, 20.0, z], [20.0, 20.0, z]]);
    pull_typed(&mut f, "-5");
    assert!(rel(f.volume(), PI * 25.0 * 20.0 - PI * 25.0 / 2.0 * 5.0) <= PIN, "{}", f.volume());
}

// ---- TREE ----

#[test]
fn one_pull_is_one_undo_step_and_its_row_edits_delete_and_redo() {
    let mut f = open(&AXES.doc());
    f.circle([20.0, 15.0, TOP], 5.0);
    let before = f.text();
    let depth = f.v.design.journal.depth().0;
    pull_typed(&mut f, "-4");
    assert_eq!(f.v.design.journal.depth().0, depth + 1, "one pull, one snapshot");
    let after = f.text();
    assert!(f.key("u"));
    assert_eq!(f.text(), before, "one u: the bytes before the pull");
    assert!(rel(f.volume(), 12000.0) <= PIN);
    assert!(f.key("U"));
    assert_eq!(f.text(), after, "one U: the pull again");
    // The depth row 4 -> 6.
    f.row("extrude x0 ");
    assert!(f.key("Return"));
    assert!(f.typed("6"));
    assert!(f.key("Return"));
    assert!(f.rows().iter().any(|r| r == "EXTRUDE X0 = CUT INTO PLATE, LENGTH 6"), "{:?}", f.rows());
    assert!(rel(f.volume(), 12000.0 - PI * f.r * f.r * 6.0) <= PIN, "{}", f.volume());
    // Delete the cut: the plate whole.
    f.row("extrude x0 ");
    assert!(f.key("Delete"));
    assert!(f.v.design.journal.doc.stmts.iter().all(|s| s.id() != Some("x0")));
    assert!(rel(f.volume(), 12000.0) <= PIN);
}

// ---- PREVIEW ----

/// The preview IS the candidate document's replay: while `-4` is typed the drawn body is the pocket (closed form) and
/// the document's text is untouched; the timing of one preview and of one 800 x 600 frame is printed.
#[test]
fn the_cut_preview_is_the_candidate_replay() {
    let mut f = open(&AXES.doc());
    assert!(f.input(Input::Resize { w: 800, h: 600 }));
    f.circle([20.0, 15.0, TOP], 5.0);
    let before = f.text();
    assert!(f.key("e"));
    assert!(f.typed("-"));
    let t0 = Instant::now();
    assert!(f.typed("4"));
    let preview_ms = t0.elapsed().as_secs_f64() * 1e3;
    let p = f.v.design.pull.as_ref().unwrap().preview.as_ref().expect("a preview").volume().unwrap();
    assert!(rel(p, 12000.0 - PI * f.r * f.r * 4.0) <= PIN, "preview {p}");
    assert_eq!(f.text(), before, "the document untouched until Enter");
    let t1 = Instant::now();
    let fr = raster::render(&f.m, &f.v);
    let frame_ms = t1.elapsed().as_secs_f64() * 1e3;
    println!("PREVIEW (this profile): one candidate replay + tessellation {preview_ms:.2} ms; one 800x600 frame {frame_ms:.2} ms");
    assert_eq!(fr.rgba.len(), 800 * 600 * 4);
}

// ---- (a) THE DRAWN BODIES ARE THE DOCUMENT'S ----

fn replayed(f: &Face) -> Vec<brep_core::Brep> {
    vugface_core::journal::regenerate(&f.v.design.journal.doc).expect("regenerates").body.map(|b| b.breps).unwrap_or_default()
}

/// After any commit through the face the bodies drawn are `Replay::bodies` of the document (its slot ids the
/// document's): after the pocket's pull, and after a fillet placed on that just-pulled body by the edge tool (its word
/// then replays with no failure).
#[test]
fn after_a_commit_the_drawn_bodies_are_the_documents_replay() {
    let mut f = open(&AXES.doc());
    f.circle([20.0, 15.0, TOP], 5.0);
    pull_typed(&mut f, "-4");
    assert_eq!(f.v.design.body.as_ref().unwrap().breps, replayed(&f), "after the pull");
    let s = f.s([39.9, 0.0, 5.0]);
    f.input(Input::Move { x: s.0, y: s.1 });
    assert!(f.key("f"));
    assert!(f.typed("2"));
    assert!(f.key("Return"));
    assert!(f.v.fillet.is_none());
    assert!(f.v.design.journal.doc.stmts.iter().any(|s| matches!(s, Stmt::Referenced { .. })));
    let d = &f.v.design.journal.doc;
    assert!(doc_core::replay(d, d.tol).failures.is_empty(), "the word replays");
    assert_eq!(f.v.design.body.as_ref().unwrap().breps, replayed(&f), "after the fillet");
    assert!(rel(f.volume(), 12000.0 - PI * f.r * f.r * 4.0 - (4.0 - PI) * 10.0) <= PIN);
    // A NEW body's pull (a circle on no body): its preview is the swept solid built from the face's own slots; the
    // committed body drawn is the document's replay all the same.
    let mut g = open(&AXES.doc());
    g.circle([-20.0, -20.0, 0.0], 5.0);
    pull_typed(&mut g, "5");
    assert_eq!(g.bodies(), 2);
    assert_eq!(g.v.design.body.as_ref().unwrap().breps, replayed(&g), "after a new body's pull");
}

// ---- (b) THE SPLIT EDGE: the edge tool on a pad joined from its own sketch ----

/// SR1344's body (docs/dev/evidence/wave36-seat/vugflushfold/): the plate's sketch extruded 10, and again 5 `as=join
/// into=` it. The union keeps the pad's corner vertex (40, 0, 5), so the vertical edge at (40, 0) is two halves carrying
/// one face pair: so SR1343 pinned it, with the half's own word and its fillet refused. brep_core's VUGMERGEEDGE (SR1348)
/// re-merges the edge (no vertex at (40, 0, 5): the joined pad is the plain pad), and the seat flipped this test at the
/// fold: the edge under the cursor is the WHOLE edge, its source word is the face pair with no end rings, and its r 2
/// fillet is recorded and rounds the edge to the closed form 18000 - (4 - pi) 15 (a quarter-round removed along 15).
/// EDIT-SIDE-BRANCH (SR1654): the join was 5 long, which adds nothing and is refused now; it is 15, split at the pad's top.
#[test]
fn the_edge_of_a_self_joined_pad_is_one_edge_and_its_fillet_rounds_to_the_closed_form() {
    let text = format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=s1 x=0 y=0\npoint b sketch=s1 x=40 y=0\npoint c sketch=s1 x=40 y=30\npoint d sketch=s1 x=0 y=30\n\
         line l1 sketch=s1 a=a b=b\nline l2 sketch=s1 a=b b=c\nline l3 sketch=s1 a=c b=d\nline l4 sketch=s1 a=d b=a\n\
         extrude e1 sketch=s1 outer=l1 dir=[0 0 1] length=10\nextrude e2 sketch=s1 outer=l1 dir=[0 0 1] length=15 as=join into=e1\n"
    );
    let mut f = open(&text);
    assert!(rel(f.volume(), 18000.0) <= PIN);
    let before = (f.text(), f.v.design.journal.depth());
    let s = f.s([39.9, 0.0, 2.5]);
    f.input(Input::Move { x: s.0, y: s.1 });
    assert!(f.key("f"));
    let word = {
        let t = f.v.fillet.as_ref().unwrap();
        let e = t.edge.as_ref().expect("an edge");
        let b = &f.v.design.body.as_ref().unwrap().breps[e.brep as usize];
        vugface_core::fillet::source_word(&f.v.design.journal.doc, b, e.edge)
    };
    println!("edge: {word:?}");
    assert_eq!(
        word.as_deref(),
        Ok("[edge [operand 0 [swept extrude l1]] [operand 0 [swept extrude l2]]]")
    );
    assert!(f.typed("2"));
    assert!(f.key("Return"));
    println!("{:?}", f.v.fillet.as_ref().and_then(|t| t.note.as_ref()).map(|n| n.text.clone()));
    assert_eq!(f.v.design.journal.depth(), ((before.1).0 + 1, 0), "one fillet recorded, one undo step");
    assert!(f.text().contains("edges=[[edge [operand 0 [swept extrude l1]] [operand 0 [swept extrude l2]]]] r=2"), "{}", f.text());
    let closed = 18000.0 - (4.0 - core::f64::consts::PI) * 15.0;
    println!("joined-pad fillet rel {:e}", rel(f.volume(), closed));
    assert!(rel(f.volume(), closed) <= PIN);
}
