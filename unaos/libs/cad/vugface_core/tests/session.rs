// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGF2 C1: the face decisions moved into the core (`vugface_core::session`), on the unit face `View<()>` the UnaOS
//! face runs: the file rules, the document over the ground, the click that picks what is drawn, the save sequence
//! behind a fake `DiskIo`, the dirty-close sheet's answers, the save key and the wheel detent's direction.

use vugface_core::fixtures::POCKET;
use vugface_core::journal::Journal;
use vugface_core::model::Model;
use vugface_core::session::{self, DiskIo, Kind, Session, Then};
use vugface_core::view::{Button, Input, Preset, View, WHEEL_DETENT_DY};

const POCKET_VOLUME: f64 = 12000.0 - 100.0 * std::f64::consts::PI;

fn pocket(size: (u32, u32)) -> (View<()>, Model) {
    session::open_doc::<()>(doc_core::read(POCKET).expect("POCKET reads"), size, Preset::Una).expect("POCKET opens")
}

#[test]
fn file_rules_by_name() {
    assert_eq!(session::kind_of("/home/u/part.VUG"), Kind::Doc);
    assert_eq!(session::kind_of("a.stl"), Kind::Mesh);
    assert_eq!(session::kind_of("dir.v/a.Obj"), Kind::Mesh);
    assert_eq!(session::kind_of("x.jpeg"), Kind::Photo);
    assert_eq!(session::kind_of("dir.vug/README"), Kind::Other, "the extension is the leaf's");
    assert_eq!(session::kind_of(".vug"), Kind::Other, "a leading dot is a name, not an extension");
    for (opened, want) in [("/m/scan.stl", "/m/scan.vug"), ("a.b.ply", "a.b.vug"), ("/m.d/noext", "/m.d/noext.vug"), (".hidden", ".hidden.vug")] {
        assert_eq!(session::save_target(opened), want, "{opened}");
        assert_eq!(session::save_target(opened), std::path::Path::new(opened).with_extension("vug").to_str().unwrap(), "the host's with_extension: {opened}");
    }
}

#[test]
fn a_document_opens_clean_over_the_ground_homed_on_its_body() {
    let (v, ground) = pocket((288, 288));
    assert_eq!(ground.triangle_count(), 2);
    let shown = v.design.shown().expect("the body");
    let vol = v.design.body.as_ref().unwrap().volume().unwrap();
    assert!((vol - POCKET_VOLUME).abs() <= 1e-9 * POCKET_VOLUME, "volume {vol}");
    assert!(!v.design.journal.dirty());
    assert_eq!(session::title("pocket.vug", &v.design.journal), "pocket.vug");
    assert!(shown.triangle_count() > 2);
}

#[test]
fn the_click_picks_what_is_drawn_not_the_ground() {
    let (mut v, ground) = pocket((288, 288));
    let (cx, cy) = (144.0, 144.0);
    let shown = v.design.shown().expect("the body");
    let (p, t) = v.hit(&shown, cx, cy).expect("the centre ray meets the plate");
    assert!((p.z - 10.0).abs() < 1e-3, "the top face, z = {}", p.z);
    v.input(&ground, Input::Press { button: Button::Left, mods: 0, x: cx, y: cy });
    assert!(v.input(&ground, Input::Release { x: cx, y: cy }), "a click picks");
    assert_eq!(v.picked, Some(t), "the body's triangle, not the ground's");
    let g = v.hit(&ground, cx, cy).map(|(q, _)| q.z);
    assert!(g.is_none_or(|z| z.abs() < 1e-3), "the ground (were it picked) is at z = 0");
}

#[test]
fn the_wheel_detent_away_zooms_in_and_toward_zooms_out() {
    let (mut v, ground) = pocket((288, 288));
    let dist = |v: &View<()>| (v.camera.eye - vugface_core::math::Vec3::new(20.0, 15.0, 5.0)).magnitude() as f64;
    let d0 = dist(&v);
    v.input(&ground, Input::Move { x: 144.0, y: 144.0 });
    assert!(v.input(&ground, Input::Wheel { dy: -WHEEL_DETENT_DY }));
    let d1 = dist(&v);
    assert!(v.input(&ground, Input::Wheel { dy: WHEEL_DETENT_DY }));
    let d2 = dist(&v);
    assert!(d1 < d0 && d2 > d1, "{d0} {d1} {d2}");
}

#[derive(Default)]
struct Fake {
    files: Vec<String>,
    written: Vec<(String, Vec<u8>)>,
    refuse: Option<String>,
}

impl DiskIo for Fake {
    fn exists(&self, path: &str) -> bool {
        self.files.iter().any(|f| f == path)
    }
    fn replace(&mut self, path: &str, bytes: &[u8]) -> Result<String, String> {
        if let Some(e) = self.refuse.clone() {
            return Err(e);
        }
        self.written.push((path.to_string(), bytes.to_vec()));
        Ok(format!("Saved {path}."))
    }
}

fn dirty_journal() -> Journal {
    let (mut v, _) = pocket((64, 64));
    assert!(v.design.journal.doc.stmts.pop().is_some(), "an edit: the document differs from the saved text");
    assert!(v.design.journal.dirty());
    v.design.journal
}

#[test]
fn the_save_sequence_and_its_claimed_rule() {
    let mut j = dirty_journal();
    let mut io = Fake { files: vec!["/h/p.vug".into()], ..Default::default() };
    let mut s = Session { target: None, claimed: false, name: "p.vug".into() };
    assert_eq!(s.save(&mut j, &mut io), Err("no file: Cmd+Shift+S saves as".into()));
    s.target = Some("/h/p.vug".into());
    assert_eq!(s.save(&mut j, &mut io), Err("/h/p.vug exists: open it to change it".into()));
    assert!(io.written.is_empty() && j.dirty());
    assert_eq!(s.title(&j), "p.vug*");
    io.refuse = Some("This system cannot save yet. p.vug is unchanged.".into());
    s.claimed = true;
    assert!(s.save(&mut j, &mut io).is_err());
    assert_eq!(j.disk, Some(Err("This system cannot save yet. p.vug is unchanged.".into())));
    assert!(j.dirty(), "a refused save leaves the document dirty");
    io.refuse = None;
    assert_eq!(s.save(&mut j, &mut io), Ok(()));
    assert_eq!(j.disk, Some(Ok("Saved /h/p.vug.".into())));
    assert!(!j.dirty() && s.claimed);
    assert_eq!(io.written.len(), 1);
    assert_eq!(doc_core::read(core::str::from_utf8(&io.written[0].1).unwrap()).map(|d| doc_core::write(&d)), Ok(doc_core::write(&j.doc)));
    assert_eq!(s.title(&j), "p.vug");
}

#[test]
fn the_sheet_answers() {
    assert_eq!(session::SHEET_BUTTONS, ["Don't Save", "Cancel", "Save"]);
    assert_eq!(session::sheet_text("p.vug"), "Save changes to p.vug?");
    let mut io = Fake::default();
    let mut s = Session { target: Some("/h/p.vug".into()), claimed: true, name: "p.vug".into() };
    let mut j = dirty_journal();
    assert!(Session::must_ask(&j));
    assert_eq!(s.answer(&mut j, 0, &mut io), Then::Proceed, "Don't Save");
    assert_eq!(s.answer(&mut j, 1, &mut io), Then::Stay, "Cancel");
    assert!(io.written.is_empty() && j.dirty());
    io.refuse = Some("no".into());
    assert_eq!(s.answer(&mut j, 2, &mut io), Then::Stay, "a failed save is Cancel");
    io.refuse = None;
    assert_eq!(s.answer(&mut j, 2, &mut io), Then::Proceed, "Save, landed");
    assert!(!Session::must_ask(&j));
    assert_eq!(s.answer(&mut j, 7, &mut io), Then::Stay);
}

#[test]
fn the_save_key() {
    let (v, _) = pocket((64, 64));
    assert!(session::save_key(&v, "Meta+s"));
    assert!(session::save_key(&v, "s"));
    assert!(!session::save_key(&v, "S"));
}
