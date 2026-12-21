// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYFACE (SR1443-SR1447): the study screen's fixtures — documents (the lug, the L-bracket, the round-hole bar,
//! a plain bar), the face over a document, and a person's hands: keys, a click on a named face or a point.

#![allow(dead_code)]

use doc_core::read;
use vugface_core::model::Model;
use vugface_core::raster::{self, Frame};
use vugface_core::study;
use vugface_core::view::{Button, Input, Preset, View};

pub const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

pub fn rect(sk: &str, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x=0 y=0\npoint {sk}b sketch={sk} x={x1} y=0\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x=0 y={y1}\nline {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

/// The SR1349 lug's plate: 60 x 20 x 2, a hole r 5 at (10, 10); no study.
pub fn lug_body() -> String {
    format!("{HEAD}{}point h1p sketch=s1 x=10 y=10\ncircle h1 sketch=s1 centre=h1p r=5\nextrude lug sketch=s1 outer=s1l1 dir=[0 0 1] length=2\n", rect("s1", 60.0, 20.0))
}

/// The lug studied: steel-s235, the end x = 60 fixed, 2000 N bearing on the hole toward -x, at `h` / `quarter`.
pub fn lug(h: f64, q: u32) -> String {
    format!(
        "{}material m1 of=lug lib=steel-s235\nstudy t1 of=lug h={h} quarter={q}\nsupport root study=t1 kind=fixed face=[swept extrude s1l2]\n\
         load pin study=t1 face=[swept extrude h1] bearing=[-2000 0 0]\n",
        lug_body()
    )
}

/// FEA-KINDS (SR1495): a 10 x 10 bar of `length` along z in steel-s235, h `h`, with `study` keys after h and `rest` (its
/// supports and loads); `[extrude cap_start 0 0]` is its z = 0 end, `[extrude cap_end 0 0]` its far end.
pub fn kind_bar(length: f64, h: f64, study: &str, rest: &str) -> String {
    format!(
        "{HEAD}{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length={length}\nmaterial m1 of=bar lib=steel-s235\nstudy t1 of=bar h={h}{study}\n{rest}",
        rect("s1", 10.0, 10.0)
    )
}

/// The cantilever's natural frequencies: 10 x 10 x 200, z = 0 fixed, six modes.
pub fn cantilever_modes(h: f64) -> String {
    kind_bar(200.0, h, " kind=modal modes=6", "support root study=t1 kind=fixed face=[extrude cap_start 0 0]\n")
}

/// The bar held by nothing: its six free motions said, its own frequencies.
pub fn free_bar_modes(h: f64) -> String {
    kind_bar(100.0, h, " kind=modal modes=4", "")
}

/// The column buckling: 10 x 10 x `length`, z = 0 fixed, 1 kN down on the top.
pub fn column_buckling(length: f64, h: f64) -> String {
    kind_bar(
        length,
        h,
        " kind=buckling",
        "support root study=t1 kind=fixed face=[extrude cap_start 0 0]\nload top study=t1 face=[extrude cap_end 0 0] force=[0 0 -1000]\n",
    )
}

/// A buckling study with no load.
pub fn buckling_no_load() -> String {
    kind_bar(200.0, 10.0, " kind=buckling", "support root study=t1 kind=fixed face=[extrude cap_start 0 0]\n")
}

/// FEA-SCALE SR1470 (C7): the bending plate 120 x 60 x 2 (thickness / span 1/60), the x = 0 end fixed, 50 N down on the
/// x = 120 end, steel-s235, h 6: it solves at the rounding floor (fea_core tests/bending_plate.rs).
pub fn bending_plate() -> String {
    format!(
        "{HEAD}{}extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=2\nmaterial m1 of=plate lib=steel-s235\nstudy t1 of=plate h=6\n\
         support root study=t1 kind=fixed face=[swept extrude s1l4]\nload tip study=t1 face=[swept extrude s1l2] force=[0 0 -50]\n",
        rect("s1", 120.0, 60.0)
    )
}

/// The L-bracket (arms 10 wide, 60 long, 10 thick; the sharp inside corner at (10, 10)): the vertical arm's end fixed,
/// 100 N down on the horizontal arm's end, h 5.
pub fn bracket() -> String {
    let pts = [(0, 0), (60, 0), (60, 10), (10, 10), (10, 60), (0, 60)];
    let mut t = String::from(HEAD);
    t.push_str("sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\n");
    for (i, (x, y)) in pts.iter().enumerate() {
        t.push_str(&format!("point p{i} sketch=s x={x} y={y}\n"));
    }
    for i in 0..6 {
        t.push_str(&format!("line l{i} sketch=s a=p{i} b=p{}\n", (i + 1) % 6));
    }
    t.push_str("extrude br sketch=s outer=l0 dir=[0 0 1] length=10\nmaterial m1 of=br lib=steel-s235\nstudy t1 of=br h=5\n");
    t.push_str("support top study=t1 kind=fixed face=[swept extrude l4]\nload end study=t1 face=[swept extrude l1] force=[0 -100 0]\n");
    t
}

/// The SR1410 cantilever with a round hole r 2 (the general road), at h 10 / quarter 2 (its h 5 level is 60 s dev).
pub fn round_hole() -> String {
    format!(
        "{HEAD}{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length=100\nsketch s2 o=[0 11 0] z=[0 -1 0] x=[1 0 0]\npoint s2p sketch=s2 x=5 y=50\n\
         circle s2o sketch=s2 centre=s2p r=2\nextrude hole sketch=s2 outer=s2o dir=[0 -1 0] length=12 as=cut into=bar\nmaterial m1 of=bar lib=steel-s235\n\
         study t1 of=bar h=10 quarter=2\nsupport root study=t1 kind=fixed face=[extrude cap_start 0 0]\nsupport side study=t1 kind=roller face=[swept extrude s1l4]\n\
         load tip study=t1 face=[extrude cap_end 0 0] force=[0 -100 0]\n",
        rect("s1", 10.0, 10.0)
    )
}

/// The face over a document.
pub struct F {
    pub m: Model,
    pub v: View,
}

pub fn ground() -> Model {
    let g = 50.0;
    Model::from_triangles(&[[-g, -g, 0.0], [g, -g, 0.0], [g, g, 0.0], [-g, g, 0.0]], &[[0, 1, 2], [0, 2, 3]]).expect("ground")
}

pub fn open_at(text: &str, size: (u32, u32)) -> F {
    let doc = read(text).unwrap_or_else(|r| panic!("read: {r}\n{text}"));
    let m = ground();
    let mut v: View = View::new(&m, size, Preset::Una);
    let r = v.design.journal.load(doc).expect("load");
    v.design.face = r.face;
    v.design.body = r.body;
    match v.design.shown() {
        Some(s) => v.home(&s),
        None => v.home(&m),
    }
    F { m, v }
}

pub fn open(text: &str) -> F {
    open_at(text, (960, 600))
}

impl F {
    pub fn key(&mut self, k: &str) -> bool {
        self.v.input(&self.m, Input::Key(k))
    }
    pub fn keys(&mut self, ks: &[&str]) {
        for k in ks {
            self.key(k);
        }
    }
    /// Clear the typed value and type `s`.
    pub fn typed(&mut self, s: &str) {
        for _ in 0..40 {
            self.key("BackSpace");
        }
        for c in s.chars() {
            self.key(&c.to_string());
        }
    }
    pub fn text(&self) -> String {
        doc_core::write(&self.v.design.journal.doc)
    }
    pub fn click(&mut self, x: f64, y: f64) -> bool {
        self.v.input(&self.m, Input::Press { button: Button::Left, mods: 0, x, y });
        self.v.input(&self.m, Input::Release { x, y })
    }
    pub fn hover(&mut self, x: f64, y: f64) -> bool {
        self.v.input(&self.m, Input::Move { x, y })
    }
    /// A pixel inside the free area where the body face `word` is the visible one.
    pub fn pixel_of(&self, word: &str) -> (f64, f64) {
        let body = self.v.design.body.as_ref().expect("a body");
        let (pos, idx) = (body.model.positions(), body.model.indices());
        let x0 = study::panel_x0(self.v.size.0) as f64;
        for (t, &(k, fid)) in body.face_of.iter().enumerate() {
            if study::face_word(&self.v, k, fid).as_deref() != Some(word) {
                continue;
            }
            let c: [f64; 3] = core::array::from_fn(|q| (0..3).map(|j| pos[idx[t * 3 + j] as usize * 3 + q] as f64).sum::<f64>() / 3.0);
            let Some((px, py)) = self.v.project_f64(c) else { continue };
            if px < 2.0 || px >= x0 - 2.0 || py < 2.0 || py >= self.v.size.1 as f64 - 2.0 {
                continue;
            }
            if let Some((_, hit)) = self.v.hit(&body.model, px, py) {
                if body.face_of[hit as usize] == (k, fid) {
                    return (px, py);
                }
            }
        }
        panic!("no visible pixel of {word}")
    }
    pub fn click_face(&mut self, word: &str) {
        let (x, y) = self.pixel_of(word);
        self.hover(x, y);
        self.click(x, y);
    }
    pub fn click_point(&mut self, p: [f64; 3]) {
        let (x, y) = self.v.project_f64(p).expect("the point is in view");
        self.click(x, y);
    }
    /// Run the screen's job here, every progress kept; the seconds from the wall clock.
    pub fn run_here(&mut self) -> Vec<doc_core::Progress> {
        let mut seen = Vec::new();
        let t = std::time::Instant::now();
        let mut secs = || t.elapsed().as_secs_f64();
        study::run_here(&mut self.v, &mut secs, &mut |p| {
            seen.push(p.clone());
            true
        });
        seen
    }
    pub fn frame(&self) -> Frame {
        raster::render(&self.m, &self.v)
    }
    pub fn rows(&self) -> Vec<String> {
        study::rows(&self.v).into_iter().map(|r| r.words).collect()
    }
    pub fn status(&self) -> Vec<String> {
        study::status_lines(&self.v).into_iter().map(|(s, _)| s).collect()
    }
    pub fn row_to(&mut self, starts: &str) {
        let rows = self.rows();
        let i = rows.iter().position(|r| r.starts_with(starts)).unwrap_or_else(|| panic!("no row {starts}: {rows:?}"));
        while self.v.study.row > i {
            self.key("Up");
        }
        while self.v.study.row < i {
            self.key("Down");
        }
    }
}

/// FEA-NO-BUCKLE (SR1502): the 10 x 10 x 100 rod, z = 0 fixed, z = 100 moved 0.05 mm (pulled): its search for a buckle
/// does not settle; the direct check answers (h 7: checked up to a million; h 10: a lower bound, no mode).
pub fn pulled_rod(h: f64) -> String {
    kind_bar(
        100.0,
        h,
        " kind=buckling",
        "support root study=t1 kind=fixed face=[extrude cap_start 0 0]\nsupport pull study=t1 kind=moved face=[extrude cap_end 0 0] by=[0 0 0.05]\n",
    )
}
