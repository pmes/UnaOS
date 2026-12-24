// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The photo face: a photo cropped, saved and opened again with its document. Moved whole out of tests/photo.rs, which
//! keeps the proposals themselves.

mod photo_common;

use bandy::SMessage;
use sketch_core::Vec2;
use vug_view::photo::{self, Photo};
use vug_view::raster;
use vug_view::sketch::{SketchFace, world_planes};
use vug_view::view::Preset;
use vug_view::Viewer;

use photo_common::{H, W, face, key, ph, typed};

// ---- VUGFACEPHOTOCROPSAVE (SR640): the face's crop and its save beside the photo (named tail block) ----

/// A fresh folder under the test target for one crop test.
fn crop_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("vug-photo-crop-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test folder is made");
    dir
}

/// The fixture photo written as `fixture.png` in `dir` and opened by its path (the open road that knows the file).
fn crop_opened(dir: &std::path::Path) -> (Viewer, std::path::PathBuf) {
    let path = dir.join("fixture.png");
    std::fs::write(&path, photo_core::fixture::photo_png()).expect("the fixture is written");
    let vw = Viewer::open(path.to_str().expect("a UTF-8 path"), (W, H), Preset::Una).expect("the fixture opens by its path");
    (vw, path)
}

/// `:crop` Return on the photo's line.
fn crop_armed(vw: &mut Viewer) {
    assert!(key(vw, ":"), "`:` opens over a photo");
    typed(vw, "crop");
    assert!(key(vw, "Return"));
    assert!(!vw.view.entry.open, "a run line closes");
    assert!(ph(vw).crop.armed, "`:crop` arms the drag");
}

/// A Left drag from `a` to `b` (surface pixels): press, one motion, release.
fn crop_drag(vw: &mut Viewer, a: (f64, f64), b: (f64, f64)) {
    vw.input(&SMessage::BrowserButton { down: true, x: a.0, y: a.1, mods: 0, surface: 0 });
    vw.input(&SMessage::BrowserMouseMove(b.0, b.1, 0));
    vw.input(&SMessage::BrowserButton { down: false, x: b.0, y: b.1, mods: 0, surface: 0 });
}

/// VUGFACEPHOTOCROPSAVE (SR640): `:crop`, a drag on the photo and Return save the CROPPED pixels beside the photo as
/// `fixture.crop.png`, byte for byte photo_core's `fixture::crop_png` of the same rectangle (its tEXt `vug:crop` pair the
/// frame `x,y,900,720`, read back by `crop_principal` as the uncropped centre less the offset); the original is untouched;
/// the face re-opens the saved file through the open road (title and corner `saved fixture.crop.png`) and shows the
/// cropped measurement (the outline `photo::open` measures on the saved bytes); a second keep onto an existing name is
/// refused by name and writes nothing.
#[test]
fn a_dragged_crop_saves_beside_the_photo_and_reopens_measured() {
    let dir = crop_dir("save");
    let (mut vw, path) = crop_opened(&dir);
    crop_armed(&mut vw);
    crop_drag(&mut vw, (40.0, 40.0), (600.0, 440.0));
    let [x, y, w, h] = photo::crop_rect(ph(&vw)).expect("the drag spans a rectangle");
    assert_eq!(ph(&vw).note.clone().unwrap_or_default(), format!("crop {x},{y} {w}x{h} px: Return keeps it, Esc cancels"));
    let full = pixel_core::decode(&photo_core::fixture::photo_png()).expect("the fixture decodes");
    assert!((w, h) != (full.width, full.height), "the drag cuts the photo: {x},{y} {w}x{h}");

    assert!(key(&mut vw, "Return"));
    let out = dir.join("fixture.crop.png");
    let saved = std::fs::read(&out).expect("the crop is saved beside the photo");
    assert_eq!(saved, photo_core::fixture::crop_png(&full, x, y, w, h), "the cropped pixels with their crop pair, as PNG");
    let img = pixel_core::decode(&saved).expect("the saved crop decodes");
    assert_eq!((img.width, img.height), (w, h));
    let pair = img.text.iter().find(|(k, _)| k == photo_core::CROP_KEY).map(|(_, v)| v.clone());
    assert_eq!(pair, Some(format!("{x},{y},{},{}", full.width, full.height)));
    let pp = photo_core::crop_principal(&img).expect("the saved crop states its principal point");
    assert_eq!((pp.x, pp.y), (full.width as f64 * 0.5 - x as f64, full.height as f64 * 0.5 - y as f64));
    assert_eq!(std::fs::read(&path).expect("the original reads"), photo_core::fixture::photo_png(), "the original is untouched");

    assert_eq!(vw.title, "fixture.crop.png", "the face re-opened the saved crop");
    assert_eq!(ph(&vw).note.as_deref(), Some("saved fixture.crop.png"));
    assert!(!ph(&vw).crop.armed);
    assert_eq!(ph(&vw).crop.source.as_deref(), Some(out.as_path()));
    assert_eq!((ph(&vw).image.width, ph(&vw).image.height), (w, h));
    let (_, _, direct) = photo::open(&saved, photo::PITCH_MM).expect("the saved crop measures");
    assert_eq!(ph(&vw).outline, direct.outline, "the face shows the cropped measurement");
    eprintln!("photo: crop-save rect={x},{y},{w}x{h} saved=fixture.crop.png principal=({},{}) outline={}", pp.x, pp.y, direct.outline.len());

    // The next crop of the saved photo would be fixture.crop.crop.png: an existing file there is refused by name.
    let taken = dir.join("fixture.crop.crop.png");
    std::fs::write(&taken, b"not ours").expect("the blocker is written");
    crop_armed(&mut vw);
    crop_drag(&mut vw, (40.0, 40.0), (600.0, 440.0));
    assert!(photo::crop_rect(ph(&vw)).is_some());
    assert!(key(&mut vw, "Return"));
    assert_eq!(ph(&vw).note.as_deref(), Some("refused crop: fixture.crop.crop.png exists"));
    assert_eq!(std::fs::read(&taken).expect("the blocker reads"), b"not ours", "never written over");
    assert!(ph(&vw).crop.armed, "a refusal keeps the crop armed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// VUGFACEPHOTOCROPSAVE (SR640): while armed the dragged rectangle dims the sheet outside it (the house tint) and not its
/// centre; Escape cancels: disarmed, no rectangle, the corner `crop cancelled`, the frame below the corner rows back to
/// the pre-drag frame, and nothing written beside the photo (a later Return saves nothing).
#[test]
fn escape_cancels_the_crop_and_writes_nothing() {
    let dir = crop_dir("cancel");
    let (mut vw, _) = crop_opened(&dir);
    crop_armed(&mut vw);
    let (a, b) = ((40.0, 40.0), (600.0, 440.0));
    vw.input(&SMessage::BrowserMouseMove(a.0, a.1, 0));
    let before = raster::render(&vw.model, &vw.view);
    crop_drag(&mut vw, a, b);
    vw.input(&SMessage::BrowserMouseMove(a.0, a.1, 0));
    assert!(photo::crop_rect(ph(&vw)).is_some(), "the drag spans a rectangle");
    let changed = |f: &raster::Frame| (48..H).flat_map(|y| (0..W).map(move |x| (x, y))).filter(|&(x, y)| f.pixel(x, y) != before.pixel(x, y)).count();
    let masked = raster::render(&vw.model, &vw.view);
    assert!(changed(&masked) > 0, "the sheet outside the crop dims");
    assert_eq!(masked.pixel(W / 2, H / 2), before.pixel(W / 2, H / 2), "the crop's centre is not masked");

    assert!(key(&mut vw, "Escape"));
    assert!(!ph(&vw).crop.armed && photo::crop_rect(ph(&vw)).is_none(), "Escape disarms and drops the rectangle");
    assert_eq!(ph(&vw).note.as_deref(), Some("crop cancelled"));
    let after = raster::render(&vw.model, &vw.view);
    assert_eq!(changed(&after), 0, "the mask is gone");
    key(&mut vw, "Return");
    let names: Vec<_> = std::fs::read_dir(&dir).expect("the folder reads").filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
    assert_eq!(names, vec![std::ffi::OsString::from("fixture.png")], "nothing saved beside the photo");
    assert_eq!(vw.title, "fixture.png");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- VUGFACEPHOTOCROPKEYPREF (SR645): the crop key beside `:crop`, and the saved crop's frame over a stale pref (named tail block) ----

/// VUGFACEPHOTOCROPKEYPREF (SR645): `r` arms the crop through the ONE arm fn `:crop` takes: two viewers on one photo, one
/// `:crop` Return, the other `r`, read the same corner word and the same crop state; `R` arms too; the key's drag spans
/// the rectangle and Escape cancels it by name; SHORTCUTS (the `--help` table) carries the `r` row naming `:crop`; with the
/// `:` line open `r` is the line's text, never the crop (the key sits under the line's own gate).
#[test]
fn the_r_key_arms_the_crop_as_the_crop_line_does() {
    let dir = crop_dir("key");
    let (mut line, _) = crop_opened(&dir);
    let (mut vw, path) = crop_opened(&dir);
    crop_armed(&mut line);
    assert!(!ph(&vw).crop.armed);
    assert!(key(&mut vw, "r"), "`r` arms the crop");
    let (a, b) = (&ph(&line).crop, &ph(&vw).crop);
    assert!(b.armed, "`r` arms the drag");
    assert_eq!((a.armed, a.from, a.to, a.dragging, a.reopen.clone()), (b.armed, b.from, b.to, b.dragging, b.reopen.clone()), "the same crop state as `:crop`");
    assert_eq!(b.source.as_deref(), Some(path.as_path()), "the photo's file is kept");
    assert_eq!(ph(&vw).note, ph(&line).note, "the same corner word as `:crop`");
    let corner = ph(&vw).note.clone().unwrap_or_default();
    eprintln!("photo: crop-key armed={} corner={corner}", b.armed);

    assert!(key(&mut vw, "Escape"));
    assert_eq!(ph(&vw).note.as_deref(), Some("crop cancelled"));
    assert!(key(&mut vw, "R"), "`R` arms the crop too");
    assert!(ph(&vw).crop.armed);
    assert_eq!(ph(&vw).note.as_deref(), Some(corner.as_str()));
    crop_drag(&mut vw, (40.0, 40.0), (600.0, 440.0));
    assert!(photo::crop_rect(ph(&vw)).is_some(), "the key's drag spans a rectangle");
    assert!(key(&mut vw, "Escape"));
    assert!(!ph(&vw).crop.armed && photo::crop_rect(ph(&vw)).is_none());
    assert_eq!(ph(&vw).note.as_deref(), Some("crop cancelled"));

    assert!(vug_view::SHORTCUTS.iter().any(|(k, what)| *k == "r" && what.contains(":crop")), "SHORTCUTS carries the crop key's row");

    assert!(key(&mut vw, ":"), "`:` opens over the photo");
    key(&mut vw, "r");
    assert_eq!(vw.view.entry.text, "r", "the open line takes `r` as text");
    assert!(!ph(&vw).crop.armed, "the key does not arm under the open line");
    assert!(key(&mut vw, "Escape"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// One open photo's measurement for the comparisons: its lens term and its outline.
fn measured(p: &Photo) -> (Option<f64>, Vec<Vec2>) {
    (p.first.as_ref().map(|m| m.k1), p.outline.clone())
}

/// VUGFACEPHOTOCROPKEYPREF (SR645): VUG-FACE-PHOTO-CROP-PREF closes by measurement: photo_core `principal_of` ranks the
/// photo's own `vug:crop` frame over the pref, and the face's save always writes one. The lens photo (k1 -0.08: the
/// principal point moves its measurement) opens under the pref `principal_px` 450,360 (the full frame's point, stale for
/// any crop); `r`, the rectangle 200,40 700x560, Return: `follow` re-opens `lens.crop.png` with the stale pref still
/// held, and it measures exactly as the saved bytes do with NO pref (the frame 200,40,900,720 states 250,320), while the
/// meta-free crop under the same pref measures otherwise (the pref is live without the frame). A crop of the crop
/// (`lens.crop.crop.png`, frame 210,50,900,720: SR640's composed offset) keeps the rank on its re-open.
#[test]
fn a_saved_crop_outranks_a_stale_principal_pref_on_reopen() {
    let dir = crop_dir("pref");
    let path = dir.join("lens.png");
    let spec = photo_core::fixture::Spec::lens();
    std::fs::write(&path, photo_core::fixture::png(&spec)).expect("the lens photo is written");
    let full = photo_core::fixture::render(&spec);
    let stale = Vec2::new(full.width as f64 * 0.5, full.height as f64 * 0.5);
    let prefs = photo::PhotoPrefs { camera_mm: None, principal_px: Some(stale) };
    let mut vw = Viewer::open_with(path.to_str().expect("a UTF-8 path"), (W, H), Preset::Una, prefs).expect("the lens photo opens by its path");

    let keep = |vw: &mut Viewer, from: (f64, f64), to: (f64, f64)| {
        assert!(key(vw, "r"), "`r` arms the crop");
        let crop = &mut vw.view.photo.as_mut().expect("a photo is open").crop;
        crop.from = Some(from);
        crop.to = Some(to);
        assert!(key(vw, "Return"));
    };
    keep(&mut vw, (200.0, 40.0), (900.0, 600.0));
    let out = dir.join("lens.crop.png");
    assert_eq!(vw.title, "lens.crop.png", "the face re-opened the saved crop");
    assert_eq!(ph(&vw).prefs.principal_px, Some(stale), "the stale pref is still held");
    let saved = std::fs::read(&out).expect("the crop is saved beside the photo");
    let img = pixel_core::decode(&saved).expect("the saved crop decodes");
    assert_eq!(photo_core::crop_frame(&img), Some([200, 40, full.width, full.height]));
    let meta = photo_core::crop_principal(&img).expect("the saved crop states its principal point");
    assert_eq!((meta.x, meta.y), (250.0, 320.0));
    let (_, _, bare) = photo::open(&saved, photo::PITCH_MM).expect("the saved crop measures with no pref");
    let reopened = measured(ph(&vw));
    assert_eq!(reopened, measured(&bare), "the written frame outranks the stale pref");

    let c = photo_core::fixture::crop(&full, 200, 40, 700, 560);
    let free = pixel_core::png::encode::encode_rgba(c.width, c.height, &c.rgba).expect("the meta-free crop encodes");
    let free_stale = photo::open_with(&free, photo::PITCH_MM, prefs).ok().map(|(_, _, p)| measured(&p));
    assert_ne!(free_stale, Some(reopened.clone()), "with no frame the stale pref moves the measurement");
    eprintln!(
        "photo: crop-pref stale={},{} meta={},{} k1={:?} reopened_k1={:?} free_stale_k1={:?}",
        stale.x, stale.y, meta.x, meta.y, measured(&bare).0, reopened.0, free_stale.as_ref().map(|m| m.0)
    );

    keep(&mut vw, (10.0, 10.0), (690.0, 550.0));
    let out2 = dir.join("lens.crop.crop.png");
    assert_eq!(vw.title, "lens.crop.crop.png", "the face re-opened the crop of the crop");
    assert_eq!(ph(&vw).prefs.principal_px, Some(stale));
    let saved2 = std::fs::read(&out2).expect("the crop of the crop is saved");
    let img2 = pixel_core::decode(&saved2).expect("it decodes");
    assert_eq!(photo_core::crop_frame(&img2), Some([210, 50, full.width, full.height]), "SR640's composed frame");
    let (_, _, bare2) = photo::open(&saved2, photo::PITCH_MM).expect("the crop of the crop measures with no pref");
    assert_eq!(measured(ph(&vw)), measured(&bare2), "the composed frame keeps the rank");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- VUGFACEPHOTOCROPPREFFRAC (SR648): a meta-free photo's principal pref carried into its crop (named tail block) ----

/// VUGFACEPHOTOCROPPREFFRAC (SR648): SR645's control case with the pref OFF the centre: the lens photo (no crop meta)
/// opens under the pref `principal_px` (446.5, 357.25), the full frame's centre less (3.5, 2.75); `r`, the rectangle 200,40
/// 700x560, Return: the saved pair carries the pref's point, `200,40,900,720,446.5,357.25`, read back as the pref less the
/// offset (246.5, 317.25), and the face's re-open measures exactly as the meta-free crop under that point, not as it
/// under the centre-derived (250, 320) a 4-field frame stated.
#[test]
fn a_meta_free_crop_carries_the_principal_pref_on_reopen() {
    let dir = crop_dir("preffrac");
    let path = dir.join("lens.png");
    let spec = photo_core::fixture::Spec::lens();
    std::fs::write(&path, photo_core::fixture::png(&spec)).expect("the lens photo is written");
    let full = photo_core::fixture::render(&spec);
    let pref = Vec2::new(full.width as f64 * 0.5 - 3.5, full.height as f64 * 0.5 - 2.75);
    let prefs = photo::PhotoPrefs { camera_mm: None, principal_px: Some(pref) };
    let mut vw = Viewer::open_with(path.to_str().expect("a UTF-8 path"), (W, H), Preset::Una, prefs).expect("the lens photo opens by its path");

    assert!(key(&mut vw, "r"), "`r` arms the crop");
    let crop = &mut vw.view.photo.as_mut().expect("a photo is open").crop;
    crop.from = Some((200.0, 40.0));
    crop.to = Some((900.0, 600.0));
    assert!(key(&mut vw, "Return"));
    let out = dir.join("lens.crop.png");
    assert_eq!(vw.title, "lens.crop.png", "the face re-opened the saved crop");
    let saved = std::fs::read(&out).expect("the crop is saved beside the photo");
    let img = pixel_core::decode(&saved).expect("the saved crop decodes");
    let pair = img.text.iter().find(|(k, _)| k == photo_core::CROP_KEY).map(|(_, v)| v.clone());
    assert_eq!(pair, Some(format!("200,40,{},{},{},{}", full.width, full.height, pref.x, pref.y)), "the pref's point carried");
    assert_eq!(photo_core::crop_frame(&img), Some([200, 40, full.width, full.height]));
    let meta = photo_core::crop_principal(&img).expect("the saved crop states its principal point");
    assert_eq!((meta.x, meta.y), (pref.x - 200.0, pref.y - 40.0));

    let c = photo_core::fixture::crop(&full, 200, 40, 700, 560);
    let free = pixel_core::png::encode::encode_rgba(c.width, c.height, &c.rgba).expect("the meta-free crop encodes");
    let at = |pp: Vec2| photo::open_with(&free, photo::PITCH_MM, photo::PhotoPrefs { camera_mm: None, principal_px: Some(pp) }).ok().map(|(_, _, p)| measured(&p));
    let reopened = measured(ph(&vw));
    let carried = at(meta);
    let centre = at(Vec2::new(full.width as f64 * 0.5 - 200.0, full.height as f64 * 0.5 - 40.0));
    assert_eq!(Some(reopened.clone()), carried, "the re-open measures about the pref's point less the offset");
    assert_ne!(Some(reopened.clone()), centre, "a 4-field frame's centre would measure otherwise");
    eprintln!(
        "photo: crop-pref-frac pref={},{} meta={},{} k1={:?} centre_k1={:?}",
        pref.x, pref.y, meta.x, meta.y, reopened.0, centre.as_ref().map(|m| m.0)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- VUGFACEPHOTOCROPDOC (SR649): the open document carried onto the cropped photo (named tail block) ----

/// The fixture opened by its path, `:crop` dragged (40, 40) -> (600, 440), a 5 mm line sketched at the paper point under
/// the crop's centre (H⁻¹ of its centre pixel) and recorded (the journal dirty), then Return: the viewer, the folder,
/// the rectangle, the document and the photo as they were before the keep.
fn crop_sketched(tag: &str) -> (Viewer, std::path::PathBuf, [u32; 4], doc_core::Doc, Photo, [Vec2; 2]) {
    let dir = crop_dir(tag);
    let (mut vw, _) = crop_opened(&dir);
    crop_armed(&mut vw);
    crop_drag(&mut vw, (40.0, 40.0), (600.0, 440.0));
    let r = photo::crop_rect(ph(&vw)).expect("the drag spans a rectangle");
    let Ok(inv) = photo_core::homography::invert(&ph(&vw).h) else { panic!("the photo's H inverts") };
    let q0 = photo_core::homography::apply(&inv, Vec2::new(r[0] as f64 + r[2] as f64 * 0.5, r[1] as f64 + r[3] as f64 * 0.5)).expect("the crop's centre on the paper");
    let q1 = Vec2::new(q0.x + 5.0, q0.y);
    let mut sk = face(&vw).sketch.clone();
    let (a, b) = (sk.add_point(q0.x, q0.y), sk.add_point(q1.x, q1.y));
    sk.add_line(a, b).expect("a line");
    {
        let d = &mut vw.view.design;
        d.face = Some(SketchFace::over(world_planes()[0].1, sk));
        d.journal.record(d.face.as_ref(), None);
    }
    assert!(vw.view.design.journal.dirty(), "the sketched line is unsaved");
    let doc = vw.view.design.journal.doc.clone();
    let before = ph(&vw).clone();
    assert!(key(&mut vw, "Return"));
    (vw, dir, r, doc, before, [q0, q1])
}

/// VUGFACEPHOTOCROPDOC (SR649): a line sketched over the photo survives the crop at the same paper mm. The keep no longer
/// refuses the unsaved document: the crop is saved (SR640's bytes), and the controller slides it under the KEPT face
/// instead of re-opening: the document is the same (the line's statements included) and still dirty, `save_to` is still
/// `fixture.vug`, the title names the crop with the unsaved mark, the outline is kept, and `Photo.h` is T(-x, -y) · H:
/// the line's paper points land on the old pixel less the offset and the photo's colour under them is the same.
#[test]
fn a_sketched_line_survives_the_crop_at_the_same_paper_mm() {
    let (vw, dir, [x, y, w, h], doc, before, line) = crop_sketched("doc");
    let out = dir.join("fixture.crop.png");
    let full = pixel_core::decode(&photo_core::fixture::photo_png()).expect("the fixture decodes");
    assert_eq!(std::fs::read(&out).expect("the crop is saved beside the photo"), photo_core::fixture::crop_png(&full, x, y, w, h));
    assert_eq!(vw.view.design.journal.doc, doc, "the document is carried, the line at the same paper mm");
    assert!(vw.view.design.journal.dirty(), "the journal stays dirty");
    assert_eq!(vw.title, "fixture.crop.png*", "the title names the crop, unsaved");
    assert_eq!(vw.save_to.as_deref(), Some(dir.join("fixture.vug").as_path()), "the document's own file is kept");
    assert_eq!(ph(&vw).note.as_deref(), Some("saved fixture.crop.png"));
    assert_eq!(ph(&vw).crop.source.as_deref(), Some(out.as_path()));
    assert_eq!((ph(&vw).image.width, ph(&vw).image.height), (w, h));
    assert_eq!(ph(&vw).outline, before.outline, "the measurement is kept in the document's paper frame");
    let mid = Vec2::new((line[0].x + line[1].x) * 0.5, (line[0].y + line[1].y) * 0.5);
    for q in [line[0], line[1], mid] {
        let p0 = photo_core::homography::apply(&before.h, q).expect("the old pixel");
        let p1 = photo_core::homography::apply(&ph(&vw).h, q).expect("the new pixel");
        assert!((p1.x - (p0.x - x as f64)).abs() < 1e-9 && (p1.y - (p0.y - y as f64)).abs() < 1e-9, "H moved by the offset: {p0:?} -> {p1:?}");
        let (c0, c1) = (before.sample([q.x, q.y]).expect("on the old photo"), ph(&vw).sample([q.x, q.y]).expect("on the crop"));
        assert!((0..3).all(|k| (c0[k] - c1[k]).abs() < 1e-3), "the same colour under the line: {c0:?} {c1:?}");
    }
    eprintln!("photo: crop-doc rect={x},{y},{w}x{h} carried stmts={} dirty=true saved=fixture.crop.png doc=fixture.vug", doc.stmts.len());
    let _ = std::fs::remove_dir_all(&dir);
}

/// VUGFACEPHOTOCROPDOC (SR649): the carried document then saves to its own file beside the ORIGINAL photo (`s` writes
/// doc_core's text to the kept `fixture.vug`; VUGDOCPHOTOREFCROP (SR660): its `photo` line names the crop
/// `fixture.crop.png` with the slid frame `h` the document is drawn in), clean, the title the crop's name; no `fixture.crop.vug` is
/// written and the original photo is untouched.
#[test]
fn the_carried_document_saves_beside_the_original_photo() {
    let (mut vw, dir, _, doc, _, _) = crop_sketched("docsave");
    assert!(key(&mut vw, "s"));
    let saved = std::fs::read_to_string(dir.join("fixture.vug")).expect("the document is saved beside the original photo");
    assert_eq!(saved, with_framed(&doc, "fixture.crop.png", &ph(&vw).h), "the carried document, the line's statements included, over the crop in its slid frame"); // VUGDOCPHOTOREFCROP (SR660)
    assert!(!vw.view.design.journal.dirty(), "saved");
    assert_eq!(vw.title, "fixture.crop.png");
    assert!(!dir.join("fixture.crop.vug").exists(), "the crop's name never becomes the document's");
    assert_eq!(std::fs::read(dir.join("fixture.png")).expect("the original reads"), photo_core::fixture::photo_png(), "the original is untouched");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- VUGDOCPHOTOREF (SR652): the document names its photo; a re-open lays the underlay (named tail block) ----

/// The text `s` writes for `doc` drawn over the photo `path` (relative): doc_core's writer with the `photo` statement
/// first, at the fixture's pitch.
fn with_photo(doc: &doc_core::Doc, path: &str) -> String {
    let mut stmts = vec![doc_core::Stmt::Photo { path: path.into(), pitch_mm: photo::PITCH_MM, h: None }]; // VUGDOCPHOTOREFCROP (SR660): no frame
    stmts.extend(doc.stmts.iter().cloned());
    doc_core::write(&doc_core::Doc { tol: doc.tol, stmts, lines: Vec::new() })
}

/// The fixture opened by its path in a fresh folder, a 5 mm line sketched at the paper point under the photo's centre
/// and recorded, then `s`: the viewer, the folder, the photo's path, the document and the photo as saved.
fn ref_saved(tag: &str) -> (Viewer, std::path::PathBuf, std::path::PathBuf, doc_core::Doc, Photo, [Vec2; 2]) {
    let dir = crop_dir(tag);
    let (mut vw, path) = crop_opened(&dir);
    let (iw, ih) = (ph(&vw).image.width as f64, ph(&vw).image.height as f64);
    let Ok(inv) = photo_core::homography::invert(&ph(&vw).h) else { panic!("the photo's H inverts") };
    let q0 = photo_core::homography::apply(&inv, Vec2::new(iw * 0.5, ih * 0.5)).expect("the photo's centre on the paper");
    let q1 = Vec2::new(q0.x + 5.0, q0.y);
    let mut sk = face(&vw).sketch.clone();
    let (a, b) = (sk.add_point(q0.x, q0.y), sk.add_point(q1.x, q1.y));
    sk.add_line(a, b).expect("a line");
    {
        let d = &mut vw.view.design;
        d.face = Some(SketchFace::over(world_planes()[0].1, sk));
        d.journal.record(d.face.as_ref(), None);
    }
    assert!(key(&mut vw, "s"), "`s` saves");
    assert!(!vw.view.design.journal.dirty(), "saved: {:?}", vw.view.design.journal.disk);
    let doc = vw.view.design.journal.doc.clone();
    let before = ph(&vw).clone();
    (vw, dir, path, doc, before, [q0, q1])
}

/// VUGDOCPHOTOREF (SR652): a line sketched over a photo opened by its path saves as doc_core's text with `photo
/// path="fixture.png" pitch=5` after the header (relative to the .vug's folder); `Viewer::open` of the .vug lays the
/// photo again (THE photo road, the same bytes measured to the same H) under the SAME document (the line at the same
/// paper mm, clean, the face the document's), the title the document's, the crop road on the photo's file, and the photo's
/// colour under the line is the one it was drawn over; a re-save writes the same bytes.
#[test]
fn a_sketched_line_saved_over_a_photo_reopens_with_the_underlay_at_the_same_paper_mm() {
    let (vw, dir, path, doc, before, line) = ref_saved("ref");
    let vug = dir.join("fixture.vug");
    let saved = std::fs::read_to_string(&vug).expect("the document is saved beside the photo");
    assert_eq!(saved, with_photo(&doc, "fixture.png"), "the photo line after the header, the line's statements after it");
    assert_eq!(saved.lines().nth(1), Some(format!("photo path=\"fixture.png\" pitch={}", doc_core::f64_text(photo::PITCH_MM)).as_str()));

    let mut back = Viewer::open(vug.to_str().expect("a UTF-8 path"), (W, H), Preset::Una).unwrap_or_else(|e| panic!("the document opens: {e}"));
    assert!(back.view.photo.is_some(), "the photo is laid under the document");
    assert_eq!(back.view.design.journal.doc, doc, "the same document: the line at the same paper mm");
    assert!(!back.view.design.journal.doc.stmts.iter().any(|s| matches!(s, doc_core::Stmt::Photo { .. })), "the photo line never enters the journal");
    assert!(!back.view.design.journal.dirty(), "opened clean");
    assert_eq!(back.title, "fixture.vug");
    assert_eq!(back.save_to.as_deref(), Some(vug.as_path()));
    assert_eq!(ph(&back).h, before.h, "the same bytes measure to the same paper frame");
    assert_eq!(ph(&back).crop.source.as_deref(), Some(path.as_path()), "the crop road on the photo's file");
    let mid = Vec2::new((line[0].x + line[1].x) * 0.5, (line[0].y + line[1].y) * 0.5);
    for q in [line[0], line[1], mid] {
        let (c0, c1) = (before.sample([q.x, q.y]).expect("on the photo"), ph(&back).sample([q.x, q.y]).expect("on the re-laid photo"));
        assert_eq!(c0, c1, "the same colour under the line at {q:?}");
    }
    assert_eq!(face(&back).sketch.entities().len(), face(&vw).sketch.entities().len(), "the face is the document's sketch (the line included), not a fresh measurement");

    back.save().expect("the re-save");
    assert_eq!(std::fs::read_to_string(&vug).expect("re-saved"), saved, "a re-save writes the same bytes: the photo line relative again");
    eprintln!("photo: doc-ref saved=fixture.vug photo=fixture.png pitch={} stmts={} h-equal=true", photo::PITCH_MM, doc.stmts.len());
    let _ = std::fs::remove_dir_all(&dir);
}

/// VUGDOCPHOTOREF (SR652): the photo gone from its path, the document still opens — bare (no photo), the same
/// statements, clean — with one word in the corner, `photo: missing <path>`; never a refusal. The reference is kept:
/// a save still writes the photo line.
#[test]
fn a_document_whose_photo_is_missing_opens_bare_and_names_it() {
    let (_, dir, path, doc, _, _) = ref_saved("refmissing");
    let vug = dir.join("fixture.vug");
    let saved = std::fs::read_to_string(&vug).expect("saved");
    std::fs::remove_file(&path).expect("the photo is removed");

    let mut back = Viewer::open(vug.to_str().expect("a UTF-8 path"), (W, H), Preset::Una).unwrap_or_else(|e| panic!("a missing photo never refuses the document: {e}"));
    assert!(back.view.photo.is_none(), "bare: no underlay");
    assert_eq!(back.view.design.journal.doc, doc, "the same document");
    assert!(!back.view.design.journal.dirty());
    assert_eq!(back.view.design.journal.disk, Some(Ok(format!("photo: missing {}", path.display()))), "the one word in the corner");
    assert_eq!(back.photo_doc.as_ref().map(|(p, _)| p.as_path()), Some(path.as_path()), "the reference is kept");

    back.save().expect("the save");
    assert_eq!(std::fs::read_to_string(&vug).expect("re-saved"), saved, "the photo line survives a save without the photo");
    eprintln!("photo: doc-ref missing=fixture.png bare=true kept-on-save=true");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- VUGDOCPHOTOREFCROP (SR660): the document names the crop with its frame; a re-open from the crop alone (named tail block) ----

/// The text `s` writes for `doc` drawn over the photo `path` in the frame `h` (row-major `h=[..]` after the pitch).
fn with_framed(doc: &doc_core::Doc, path: &str, h: &[[f64; 3]; 3]) -> String {
    let flat = [h[0][0], h[0][1], h[0][2], h[1][0], h[1][1], h[1][2], h[2][0], h[2][1], h[2][2]];
    let mut stmts = vec![doc_core::Stmt::Photo { path: path.into(), pitch_mm: photo::PITCH_MM, h: Some(flat) }];
    stmts.extend(doc.stmts.iter().cloned());
    doc_core::write(&doc_core::Doc { tol: doc.tol, stmts, lines: Vec::new() })
}

/// The bounds of a closed outline: (min x, min y, max x, max y).
fn bounds(o: &[Vec2]) -> (f64, f64, f64, f64) {
    o.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y)))
}

/// VUGDOCPHOTOREFCROP (SR660): a line sketched over the photo survives crop -> save -> re-open from the CROP file alone at
/// the same paper mm. After SR649's carry `s` writes `photo path="fixture.crop.png" pitch=5 h=[..]` (the slid H' bit for
/// bit) and `photo_doc` names the crop; the ORIGINAL is then removed; `Viewer::open` of the .vug measures the crop
/// through THE photo road and lays it on the stated frame: the same document, clean, `Photo.h` == H', the colour under
/// the line the one it was drawn over, the outline within the band of the carried one, the crop road on the crop's file,
/// and a re-save writes the same bytes. The crop measured by itself numbers its lattice from its own first line: the
/// paper map from its frame to the document's at the crop's centre is printed in pitches.
#[test]
fn a_sketched_line_survives_the_crop_and_reopens_from_the_crop_alone_at_the_same_paper_mm() {
    let (mut vw, dir, [_, _, w, h], doc, _, line) = crop_sketched("refcrop");
    let crop = dir.join("fixture.crop.png");
    let carried = ph(&vw).clone();
    assert!(key(&mut vw, "s"), "`s` saves");
    assert!(!vw.view.design.journal.dirty(), "saved: {:?}", vw.view.design.journal.disk);
    let vug = dir.join("fixture.vug");
    let saved = std::fs::read_to_string(&vug).expect("the document is saved");
    assert_eq!(saved, with_framed(&doc, "fixture.crop.png", &carried.h), "the photo line names the crop in its slid frame");
    assert_eq!(vw.photo_doc.as_ref().map(|(p, _)| p.as_path()), Some(crop.as_path()), "the reference is the crop");
    assert_eq!(vw.photo_frame, Some(carried.h));
    std::fs::remove_file(dir.join("fixture.png")).expect("the original is removed");

    let alone = Viewer::open(crop.to_str().expect("a UTF-8 path"), (W, H), Preset::Una).unwrap_or_else(|e| panic!("the crop measures alone: {e}"));
    let own = ph(&alone).h;
    let c = Vec2::new(w as f64 * 0.5, h as f64 * 0.5);
    let (Ok(inv_own), Ok(inv_doc)) = (photo_core::homography::invert(&own), photo_core::homography::invert(&carried.h)) else { panic!("both frames invert") };
    let (q_own, q_doc) = (photo_core::homography::apply(&inv_own, c).expect("own"), photo_core::homography::apply(&inv_doc, c).expect("doc"));

    let mut back = Viewer::open(vug.to_str().expect("a UTF-8 path"), (W, H), Preset::Una).unwrap_or_else(|e| panic!("the document opens: {e}"));
    assert!(back.view.photo.is_some(), "the crop is laid under the document: {:?}", back.view.design.journal.disk);
    assert_eq!(back.view.design.journal.doc, doc, "the same document: the line at the same paper mm");
    assert!(!back.view.design.journal.dirty(), "opened clean");
    assert_eq!(back.title, "fixture.vug");
    assert_eq!(ph(&back).h, carried.h, "the stated frame, bit for bit, not the crop's own");
    assert_eq!(ph(&back).crop.source.as_deref(), Some(crop.as_path()), "the crop road on the crop's file");
    let mid = Vec2::new((line[0].x + line[1].x) * 0.5, (line[0].y + line[1].y) * 0.5);
    for q in [line[0], line[1], mid] {
        let (c0, c1) = (carried.sample([q.x, q.y]).expect("on the carried crop"), ph(&back).sample([q.x, q.y]).expect("on the re-laid crop"));
        assert_eq!(c0, c1, "the same colour under the line at {q:?}");
    }
    let (b0, b1) = (bounds(&carried.outline), bounds(&ph(&back).outline));
    let band = 2.0 * carried.band_mm.max(ph(&back).band_mm);
    assert!((b0.0 - b1.0).abs() <= band && (b0.1 - b1.1).abs() <= band && (b0.2 - b1.2).abs() <= band && (b0.3 - b1.3).abs() <= band, "the outline on the document's frame: {b0:?} vs {b1:?} (band {band})");

    back.save().expect("the re-save");
    assert_eq!(std::fs::read_to_string(&vug).expect("re-saved"), saved, "a re-save writes the same bytes: the crop and its frame");
    eprintln!(
        "photo: doc-ref-crop saved=fixture.vug photo=fixture.crop.png h-equal=true original=removed shift={},{} pitches own-h-equal={} outline={:?}/{:?}",
        (q_doc.x - q_own.x) / photo::PITCH_MM,
        (q_doc.y - q_own.y) / photo::PITCH_MM,
        own == carried.h,
        b0,
        b1
    );
    let _ = std::fs::remove_dir_all(&dir);
}
