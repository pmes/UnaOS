// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! What tests/photo.rs, tests/photo_cards.rs and tests/photo_crop.rs share: the fixture photo opened, and small readers
//! of its face and its frame.

#![allow(dead_code)] // each test file takes what it needs

use bandy::SMessage;
use doc_core::Proposal;
use sketch_core::{EntityId, Sketch, Vec2};
use vug_view::model::Model;
use vug_view::photo::{self, Photo};
use vug_view::raster;
use vug_view::sketch::{SketchFace, world_planes};
use vug_view::view::Preset;
use vug_view::Viewer;

pub const W: u32 = 640;

pub const H: u32 = 480;

pub fn opened() -> Viewer {
    Viewer::open_photo(&photo_core::fixture::photo_png(), "fixture", (W, H), Preset::Una, photo::PITCH_MM).expect("the fixture measures")
}

pub fn face(vw: &Viewer) -> &SketchFace {
    vw.view.design.face.as_ref().expect("the measured sketch is open")
}

pub fn ph(vw: &Viewer) -> &Photo {
    vw.view.photo.as_ref().expect("a photo is open")
}

pub fn proposal(stmt: String) -> Proposal {
    Proposal { stmt, confidence: 0.9, why: "a round size".into(), shapes: Vec::new() }
}

pub fn key(vw: &mut Viewer, k: &str) -> bool {
    vw.input(&SMessage::BrowserKey(k.into()))
}

/// Some pixel of the glyph's first character cell carries its colour.
pub fn drawn(fr: &raster::Frame, g: &photo::ProposalGlyph) -> bool {
    let col = raster::rgba(g.colour);
    let (x0, y0) = (g.at.0.round().max(0.0) as u32, g.at.1.round().max(0.0) as u32);
    (y0..(y0 + 10).min(fr.height)).any(|y| (x0..(x0 + 6).min(fr.width)).any(|x| fr.pixel(x, y) == col))
}

/// The intent arc's rectangle as a photo face: four lines from 49.7 x 30.2, the outline at sigma 0.3, a 2 x 2 white
/// photo over the paper (the underlay is the fixture test's).
pub fn rectangle() -> Viewer {
    let mut sk = Sketch::new();
    let c = [(0.0, 0.0), (49.7, 0.0), (49.7, 30.2), (0.0, 30.2)];
    let p: Vec<EntityId> = c.iter().map(|&(x, y)| sk.add_point(x, y)).collect();
    for i in 0..4 {
        sk.add_line(p[i], p[(i + 1) % 4]).expect("a line");
    }
    let face = SketchFace::over(world_planes()[0].1, sk);
    let paper = Model::from_triangles(&[[-20.0, -20.0, 0.0], [70.0, -20.0, 0.0], [70.0, 50.0, 0.0], [-20.0, 50.0, 0.0]], &[[0, 1, 2], [0, 2, 3]]).expect("paper");
    let png = pixel_core::png::encode::encode_rgba(2, 2, &[255u8; 16]).expect("png");
    let image = pixel_core::decode(&png).expect("decodes");
    let mut vw = Viewer::new(paper, "rectangle", (W, H), Preset::Una);
    vw.view.top(&vw.model);
    vw.view.design.face = Some(face);
    vw.view.photo = Some(Photo {
        image,
        h: [[0.02, 0.0, 0.5], [0.0, 0.02, 0.5], [0.0, 0.0, 1.0]],
        outline: c.iter().map(|&(x, y)| Vec2::new(x, y)).collect(),
        loops: vec![c.iter().map(|&(x, y)| Vec2::new(x, y)).collect()],
        sigma_mm: 0.3,
        band_mm: 0.3,
        offers: Vec::new(),
        focus: None,
        note: None,
        outbox: Vec::new(), // VUGFACEINTENTSEND (SR514)
        request: 0,
        asked: None,
        ignored: 0,
        first: None, // VUGFACEPHOTOSIDE (SR547)
        thickness: None, // VUGINTENTTHICKNESS (SR557)
        prefs: Default::default(), // VUGFACEPHOTOCAMERAPREF (SR576)
        crop: Default::default(), // VUGFACEPHOTOCROPSAVE (SR640)
    });
    vw
}

// ---- VUGINTENTSETFACE (SR570): a statement set is ONE card; re-verified in the journal's names after a panel delete ----

pub fn datum(stmt: &str, why: &str) -> Proposal {
    Proposal { stmt: stmt.into(), confidence: 0.9, why: why.into(), shapes: Vec::new() }
}

/// The panel's delete of the row `id` (its dependants with it), the regenerated face and body swapped in (journal::key's road).
pub fn delete_row(vw: &mut Viewer, id: &str) {
    let d = &mut vw.view.design;
    let i = d.journal.doc.stmts.iter().position(|s| s.id() == Some(id)).expect("the row");
    let r = d.journal.delete(i).expect("the delete regenerates");
    d.face = r.face;
    d.body = r.body;
}

// ---- VUGFACEPHOTOPREFLINE (SR595): the typed `:` line on the photo's command road ----

/// Type `text` into the open `:` line one key at a time.
pub fn typed(vw: &mut Viewer, text: &str) {
    for c in text.chars() {
        key(vw, &c.to_string());
    }
}
