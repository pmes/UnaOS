// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The photo face: where the cards of proposals stand on the sheet, how a long one pages, and the camera set by a typed
//! line. Moved whole out of tests/photo.rs, which keeps the proposals themselves.

mod photo_common;

use doc_core::{Proposal, Verdict};
use sketch_core::{Entity, EntityId, PointRef, Sketch, Vec2};
use vug_view::photo::{self, State};
use vug_view::raster;
use vug_view::sketch::{SketchFace, world_planes};
use vug_view::Viewer;

use photo_common::{H, W, datum, delete_row, drawn, face, key, opened, ph, proposal, rectangle, typed};

// ---- VUGINTENTSETFACESCROLL (SR583): a card taller than the sheet pages; a single extrude in the journal's names ----

/// The rectangle face on a sheet 148 px tall (the listed head at y = 42: eight 12 px rows under it): a chain of six
/// points along the bottom side, each with its distance to the one before (one why, one connected set: twelve lines),
/// is ONE card paged by B1119's rule: seven lines and `... 5 MORE`; PageDown shows the last seven and `... 5 BACK`, a
/// second PageDown does not move, PageUp returns to the top; the pages cover every line; Tab stays one stop; ONE Enter
/// enters all twelve.
#[test]
fn a_card_taller_than_the_sheet_pages_and_enters_whole() {
    let mut vw = rectangle();
    vw.view.resize(W, 148);
    let why = "a chain of datum points";
    let mut set = Vec::new();
    let mut prev = "e0".to_string();
    for k in 0..6u32 {
        let (pt, d) = (format!("v{}", 3 + 2 * k), format!("v{}", 4 + 2 * k));
        set.push(datum(&format!("point {pt} sketch=s x={} y=0", 5 * (k + 1)), why));
        set.push(datum(&format!("distance {d} sketch=s a={prev} b={pt} d=5"), why));
        prev = pt;
    }
    let ents = face(&vw).sketch.entities().len();
    assert!(photo::offer(&mut vw.view, set));
    assert!(ph(&vw).offers.iter().all(|o| o.set.is_some_and(|m| m.key == 0) && matches!(o.verdict, Verdict::Accept { .. })), "{:?}", ph(&vw).offers);
    let card = |vw: &Viewer| {
        let gs = photo::glyphs(&vw.view);
        assert_eq!(gs.len(), 1, "one card: {gs:?}");
        gs[0].card.clone().expect("a card")
    };
    let c = card(&vw);
    assert_eq!(c.lines.len(), 12);
    assert_eq!((c.first, c.fit), (0, 7), "eight rows: seven lines and the more line");
    let rows = c.rows();
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[..7], c.lines[..7]);
    assert_eq!(rows[7], "... 5 MORE");
    let _ = raster::render(&vw.model, &vw.view);
    let mut seen: Vec<String> = rows[..7].to_vec();
    // PageDown: the last page, full.
    assert!(key(&mut vw, "Page_Down"));
    let c = card(&vw);
    assert_eq!(c.first, 5);
    let rows = c.rows();
    assert_eq!(rows[..7], c.lines[5..]);
    assert_eq!(rows[7], "... 5 BACK");
    seen.extend(rows[..7].iter().cloned());
    assert!(c.lines.iter().all(|l| seen.contains(l)), "the pages cover every line");
    // A second PageDown does not move; PageUp is back at the top.
    key(&mut vw, "Page_Down");
    assert_eq!(card(&vw).first, 5);
    assert!(key(&mut vw, "Page_Up"));
    assert_eq!(card(&vw).first, 0);
    // Tab: still one stop.
    key(&mut vw, "Tab");
    assert_eq!(ph(&vw).focus, Some(0), "a card is one stop");
    // ONE Enter: all twelve.
    assert!(key(&mut vw, "Return"));
    assert!(ph(&vw).offers.iter().all(|o| o.state == State::Applied), "{:?}", ph(&vw).note);
    assert!(ph(&vw).note.as_deref().unwrap_or("").starts_with("applied set n=12"), "{:?}", ph(&vw).note);
    assert_eq!(face(&vw).sketch.entities().len(), ents + 6, "six points in the face");
}

/// SR570's face (a stray point e0 before the rectangle's corners e1..e4, sides e5..e8), the journal recorded. A lone
/// extrude of the profile (its `outer=` the profile's first edge slot) is offered; the panel deletes e0, so the face's
/// slots renumber while the journal keeps its names: Enter still enters it, judged in the journal's names and entered by
/// SR547's pull road, and the journal's extrude names the same outer it was offered on.
#[test]
fn a_single_extrude_offered_before_a_panel_delete_enters_in_the_journal_names() {
    let mut vw = rectangle();
    let mut sk = Sketch::new();
    let _stray = sk.add_point(20.0, 10.0);
    let c = [(0.0, 0.0), (49.7, 0.0), (49.7, 30.2), (0.0, 30.2)];
    let p: Vec<EntityId> = c.iter().map(|&(x, y)| sk.add_point(x, y)).collect();
    for i in 0..4 {
        sk.add_line(p[i], p[(i + 1) % 4]).expect("a line");
    }
    vw.view.design.face = Some(SketchFace::over(world_planes()[0].1, sk));
    {
        let d = &mut vw.view.design;
        d.journal.record(d.face.as_ref(), None);
    }
    let outer = format!("e{}", face(&vw).profiles[0].outer.edges[0].src().0);
    assert!(photo::offer(&mut vw.view, vec![proposal(format!("extrude x0 sketch=s outer={outer} dir=[0 0 1] length=6"))]));
    assert!(ph(&vw).offers[0].set.is_none(), "a single, not a card");
    assert!(matches!(ph(&vw).offers[0].verdict, Verdict::Accept { .. }), "{:?}", ph(&vw).offers[0].verdict);
    // The panel deletes the stray point: the journal keeps its names, the face's dense slots renumber.
    delete_row(&mut vw, "e0");
    assert!(photo::doc_of(face(&vw)).stmts.iter().any(|s| s.id() == Some("e0")), "the slots renumbered");
    assert_eq!(ph(&vw).focus, Some(0));
    assert!(key(&mut vw, "Return"));
    assert!(ph(&vw).note.as_deref().unwrap_or("").starts_with("applied extrude x0"), "{:?}", ph(&vw).note);
    assert_eq!(ph(&vw).offers[0].state, State::Applied);
    assert!(vw.view.design.face.is_none(), "the sketch closed with its extrude");
    assert!(vw.view.design.body.is_some(), "the extrude regenerated a body");
    let x = vw.view.design.journal.doc.stmts.iter().find(|s| matches!(s, doc_core::Stmt::Extrude { .. })).expect("the extrude entered");
    assert!(matches!(x, doc_core::Stmt::Extrude { outer: o, .. } if *o == outer), "the journal's outer is the one offered: {x:?}");
}

// ---- VUGINTENTSETFACELISTROWS (SR589): the listed column reserves the paged height; the more line and the wheel page ----

/// SR583's chain of six datum points (twelve lines, one why): one connected set, ONE card.
fn chain() -> Vec<Proposal> {
    let why = "a chain of datum points";
    let mut set = Vec::new();
    let mut prev = "e0".to_string();
    for k in 0..6u32 {
        let (pt, d) = (format!("v{}", 3 + 2 * k), format!("v{}", 4 + 2 * k));
        set.push(datum(&format!("point {pt} sketch=s x={} y=0", 5 * (k + 1)), why));
        set.push(datum(&format!("distance {d} sketch=s a={prev} b={pt} d=5"), why));
        prev = pt;
    }
    set
}

/// The rectangle face on a sheet 148 px tall: the twelve-line card listed at y = 42 shows seven lines and the more line
/// (eight rows), so the lone listed proposal after it sits at the PAGED height, 30 + 12 * (1 + 8 + 1) = 150, not at the
/// twelve lines' 198.
#[test]
fn a_glyph_after_a_paged_card_sits_at_the_paged_height() {
    let mut vw = rectangle();
    vw.view.resize(W, 148);
    let mut ps = chain();
    ps.push(datum("point v40 sketch=s x=20 y=10", "a lone datum point"));
    assert!(photo::offer(&mut vw.view, ps));
    let gs = photo::glyphs(&vw.view);
    assert_eq!(gs.len(), 2, "the card and the lone point: {gs:?}");
    let c = gs[0].card.as_ref().expect("a card");
    assert_eq!((c.lines.len(), c.fit, c.rows().len()), (12, 7, 8));
    assert_eq!(gs[0].at, (6.0, 42.0));
    assert_eq!(gs[1].at, (6.0, 150.0), "the list below moves by the shown rows");
}

/// The same card: a Left press on `... 5 MORE` (the eighth row, y 138..150 from x 14) turns the page as PageDown does
/// (`... 5 BACK`); a press on the BACK line returns to the top (B1119: 0 from the last page). The wheel over the card
/// turns one page per event and does not zoom; a press away from every more line is not photo's.
#[test]
fn a_click_on_the_more_line_turns_the_page() {
    use vug_view::view::Button;
    let mut vw = rectangle();
    vw.view.resize(W, 148);
    assert!(photo::offer(&mut vw.view, chain()));
    let card = |vw: &Viewer| photo::glyphs(&vw.view)[0].card.clone().expect("a card");
    assert_eq!(card(&vw).rows()[7], "... 5 MORE");
    assert!(vw.view.press(&vw.model, Button::Left, 0, 16.0, 140.0));
    let c = card(&vw);
    assert_eq!(c.first, 5);
    assert_eq!(c.rows()[7], "... 5 BACK");
    assert_eq!(ph(&vw).focus, Some(0), "the card is focused");
    assert!(vw.view.press(&vw.model, Button::Left, 0, 16.0, 140.0));
    assert_eq!(card(&vw).first, 0, "back to the top");
    // The wheel over the card: one page per notch, the camera untouched.
    let cam = vw.view.camera;
    vw.view.cursor = (16.0, 60.0);
    assert!(vw.view.wheel(&vw.model, 1.0));
    assert_eq!(card(&vw).first, 5);
    assert!(vw.view.wheel(&vw.model, -1.0));
    assert_eq!(card(&vw).first, 0);
    assert_eq!(vw.view.camera, cam, "the wheel over a card does not zoom");
    // Off the card the wheel zooms and a press is not photo's.
    vw.view.cursor = (400.0, 20.0);
    assert!(vw.view.wheel(&vw.model, 1.0));
    assert_ne!(vw.view.camera, cam, "the wheel off the card zooms");
    assert!(photo::press(&mut vw.view, Button::Left, 400.0, 20.0).is_none());
    assert_eq!(card(&vw).first, 0);
}

// ---- VUGPHOTOPREFFACEWIRE (SR588): the flags' lines on the command road, and clearing a pref ----

/// VUGPHOTOPREFFACEWIRE (SR588): `camera 400` (the line main.rs's `--camera 400` hands photo::command) stores the height
/// and the square-camera side reads `camera=400 mm set`; `camera clear` unsets `vug.photo.camera_mm` in Principia's store
/// and the open photo (corner `pref camera cleared`), so the tilted raised side then reads `... mm lattice` and the square
/// side refuses NoCamera by name; a second clear is `Ok(false)` (`(was unset)`); `pp 250 320` then `pp clear` leaves no
/// principal point in the store or the photo.
#[test]
fn a_camera_flag_line_sets_the_side_and_clear_returns_it_to_the_lattice() {
    use photo_core::fixture::{PART_H, PART_T, PART_W, Spec, side_raised_png};
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("vug-photo-clear-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let square = side_raised_png(&Spec::side_square(), PART_W, PART_T, PART_H);
    let raised = side_raised_png(&Spec::side_raised(), PART_W, PART_T, PART_H);
    let mut vw = opened();
    assert_eq!(photo::command_in(&mut vw.view, &dir, "camera 400"), Ok(true));
    let stored = ph(&vw).note.clone().unwrap_or_default();
    assert_eq!(stored, "pref camera=400 mm stored");
    photo::side(&mut vw.view, &square, "square.png").expect("the square photo measures with the stored camera height");
    let set = ph(&vw).note.clone().unwrap_or_default();
    assert!(set.contains("camera=400 mm set"), "{set}");

    assert_eq!(photo::command_in(&mut vw.view, &dir, "camera clear"), Ok(true));
    let cleared = ph(&vw).note.clone().unwrap_or_default();
    assert_eq!(cleared, "pref camera cleared");
    assert_eq!(ph(&vw).prefs.camera_mm, None, "the open photo dropped it");
    assert_eq!(photo::PhotoPrefs::load_from(&dir).camera_mm, None, "the store dropped it");

    photo::side(&mut vw.view, &raised, "raised.png").expect("the raised side photo measures with the lattice's camera");
    let lattice = ph(&vw).note.clone().unwrap_or_default();
    eprintln!("photo: pref-clear {stored} | {set} | {cleared} | {lattice}");
    assert!(lattice.contains("camera=") && lattice.ends_with("mm lattice"), "{lattice}");
    let e = photo::side(&mut vw.view, &square, "square.png").expect_err("a square camera with the height cleared");
    assert!(e.contains("refused side: how high the camera was cannot be told from this picture; give its height in mm"), "{e}");

    assert_eq!(photo::command_in(&mut vw.view, &dir, "camera clear"), Ok(false));
    assert_eq!(ph(&vw).note.as_deref(), Some("pref camera cleared (was unset)"));

    assert_eq!(photo::command_in(&mut vw.view, &dir, "pp 250 320"), Ok(true));
    assert_eq!(ph(&vw).prefs.principal_px, Some(Vec2::new(250.0, 320.0)));
    assert_eq!(photo::command_in(&mut vw.view, &dir, "pp clear"), Ok(true));
    assert_eq!(ph(&vw).note.as_deref(), Some("pref pp cleared"));
    let prefs = photo::PhotoPrefs::load_from(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(prefs, photo::PhotoPrefs::default());
    assert_eq!(ph(&vw).prefs, prefs);
}

// ---- VUGINTENTSETFACEANCHOREDOVERLAP (SR596): anchored cards stack; the more line's hover cue ----

/// The rectangle face: two statement sets (two whys), each head naming the corner e0 first, so both cards are drawn at
/// e0's anchor. The second is pushed down to the first's foot (head + two member rows = 36 px), x unmoved; the two
/// painted rects are disjoint and both cards are drawn.
#[test]
fn two_anchored_cards_at_one_anchor_stack_without_overlap() {
    let mut vw = rectangle();
    let ps = vec![
        datum("line v10 sketch=s a=e0 b=e1", "the bottom side"),
        datum("horizontal v11 sketch=s line=v10", "the bottom side"),
        datum("line v12 sketch=s a=e0 b=e3", "the left side"),
        datum("vertical v13 sketch=s line=v12", "the left side"),
    ];
    assert!(photo::offer(&mut vw.view, ps));
    let gs = photo::glyphs(&vw.view);
    assert_eq!(gs.len(), 2, "two cards: {gs:?}");
    let (a, b) = (gs[0].card.as_ref().expect("a card"), gs[1].card.as_ref().expect("a card"));
    assert_eq!((a.rows().len(), b.rows().len()), (2, 2), "{a:?} {b:?}");
    assert_ne!(gs[0].at.0, 6.0, "anchored, not listed: {:?}", gs[0].at);
    assert_eq!(gs[1].at, (gs[0].at.0, gs[0].at.1 + 36.0), "the second card sits at the first's foot");
    let (ra, rb) = (photo::glyph_rect(&gs[0]), photo::glyph_rect(&gs[1]));
    let overlap = ra.0 < rb.0 + rb.2 && rb.0 < ra.0 + ra.2 && ra.1 < rb.1 + rb.3 && rb.1 < ra.1 + ra.3;
    assert!(!overlap, "disjoint: {ra:?} {rb:?}");
    let fr = raster::render(&vw.model, &vw.view);
    assert!(drawn(&fr, &gs[0]) && drawn(&fr, &gs[1]));
}

/// SR589's chain on a 148 px sheet (the card focused, its `... 5 MORE` at x 14.., y 138..150): the pointer moving onto
/// the more line asks for a frame and the line paints ACTIVE; moving within it asks none; moving off it asks for one
/// frame and the line paints INK (not the focused card's ACTIVE), no ACTIVE pixel left in it.
#[test]
fn the_more_line_paints_active_under_the_cursor_and_ink_off_it() {
    use vug_view::sketch::{ACTIVE, INK};
    let mut vw = rectangle();
    vw.view.resize(W, 148);
    assert!(photo::offer(&mut vw.view, chain()));
    assert_eq!(ph(&vw).focus, Some(0));
    assert_eq!(photo::glyphs(&vw.view)[0].card.as_ref().expect("a card").rows()[7], "... 5 MORE");
    let any = |fr: &raster::Frame, col: u32| (138..148u32).any(|y| (14..94u32).any(|x| fr.pixel(x, y) == raster::rgba(col)));
    vw.view.motion(400.0, 20.0);
    assert!(vw.view.motion(16.0, 140.0), "entering the more line asks for a frame");
    let fr = raster::render(&vw.model, &vw.view);
    assert!(any(&fr, ACTIVE), "the more line paints ACTIVE under the cursor");
    assert!(!photo::hover(&mut vw.view, (16.0, 140.0), 18.0, 141.0), "moving within it asks no frame of photo");
    assert!(photo::hover(&mut vw.view, (16.0, 140.0), 400.0, 20.0), "photo's hover sees the leave");
    assert!(vw.view.motion(400.0, 20.0), "leaving the more line asks for a frame");
    let fr = raster::render(&vw.model, &vw.view);
    assert!(any(&fr, INK), "off the cursor the more line paints INK");
    assert!(!any(&fr, ACTIVE), "and no ACTIVE pixel is left in it");
}

/// VUGFACEPHOTOPREFLINE (SR595): over a photo with no map `:` opens (the photo's sketch face no longer shuts it);
/// `:camera x` Return refuses PREF_USAGE and the line stays open; `:camera 400` Return runs photo::command_in in the
/// line's store folder: the line closes as the last, the corner reads `pref camera=400 mm stored`, the open photo and
/// Principia's store hold 400; `:camera clear` Return unsets it from both (corner `pref camera cleared`).
#[test]
fn a_typed_camera_line_sets_the_pref_and_the_corner_reads_it() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("vug-photo-line-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut vw = opened();
    vw.view.entry.store = Some(dir.clone());
    assert!(vw.view.deviation.is_none() && vw.view.design.face.is_some(), "a photo with its sketch face, no map");
    assert!(key(&mut vw, ":"), "`:` opens over a photo");
    assert!(vw.view.entry.open);
    typed(&mut vw, "camera x");
    assert!(key(&mut vw, "Return"));
    assert_eq!(vw.view.entry.refused.as_deref(), Some(photo::PREF_USAGE));
    assert!(vw.view.entry.open, "a refused line stays open");
    assert_eq!(photo::PhotoPrefs::load_from(&dir).camera_mm, None, "nothing stored");

    assert!(key(&mut vw, "Escape"));
    assert!(key(&mut vw, ":"));
    typed(&mut vw, "camera 400");
    assert!(key(&mut vw, "Return"));
    assert!(!vw.view.entry.open, "a run line closes");
    assert_eq!(vw.view.entry.last.as_deref(), Some("camera 400"));
    let corner = ph(&vw).note.clone().unwrap_or_default();
    eprintln!("photo: pref-line {corner}");
    assert_eq!(corner, "pref camera=400 mm stored");
    assert_eq!(ph(&vw).prefs.camera_mm, Some(400.0));
    assert_eq!(photo::PhotoPrefs::load_from(&dir).camera_mm, Some(400.0));

    assert!(key(&mut vw, ":"));
    typed(&mut vw, "camera clear");
    assert!(key(&mut vw, "Return"));
    assert_eq!(ph(&vw).note.as_deref(), Some("pref camera cleared"));
    assert_eq!(ph(&vw).prefs.camera_mm, None);
    let prefs = photo::PhotoPrefs::load_from(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(prefs.camera_mm, None);
}

// ---- VUGINTENTSETFACELISTEDOVERLAP (SR601): an anchored glyph over the listed column moves right; its leader ----

/// The rectangle's side drawn leftmost on screen: its line entity and its midpoint's screen point (photo's anchor of a
/// statement naming that line). Its leader runs right through the listed text, clear of every sketch edge.
fn left_side(vw: &Viewer) -> (u32, (f32, f32)) {
    let f = face(vw);
    let sk = &f.sketch;
    (4..8u32)
        .filter_map(|e| {
            let Entity::Line { a, b } = sk.entity(EntityId(e))? else { return None };
            let (p, q) = (sk.point(PointRef::Point(*a))?, sk.point(PointRef::Point(*b))?);
            let (x, y) = f.to_screen(&vw.view, Vec2::new(0.5 * (p.x + q.x), 0.5 * (p.y + q.y)))?;
            Some((e, (x as f32, y as f32)))
        })
        .min_by(|l, r| (l.1).0.partial_cmp(&(r.1).0).unwrap_or(core::cmp::Ordering::Equal))
        .expect("the rectangle's sides are on screen")
}

/// `n` listed singles (no `e<n>` named, one why each).
fn listed(n: usize) -> Vec<Proposal> {
    (0..n).map(|j| datum(&format!("point v{} sketch=s x={} y=10", 40 + j, 10 + j), &format!("a lone datum point {j}"))).collect()
}

/// The rectangle face: enough listed singles that the column's rows pass the left side's midpoint, then one single
/// anchored there. Its natural place overlaps the column, so it sits at the column's right edge + 6 px at its own
/// height, and its leader runs from its cross back to the anchor, painted INK (the midpoint pixel, over the listed text
/// it crosses); a listed glyph has no leader.
#[test]
fn an_anchored_glyph_over_the_listed_column_moves_right_with_a_leader() {
    use vug_view::sketch::INK;
    let mut vw = rectangle();
    vw.view.resize(W + 96, H); // VUGINTENTSETFACEPUSHEDGE (SR606): a sheet wide enough that the right push fits (at W the push passes the edge, SR606's down case); x shifts by half the growth, so the left side stays over the column
    let (e, (sx, sy)) = left_side(&vw);
    let natural = (sx + 6.0, sy - 14.0);
    let n = ((natural.1 - 30.0) / 12.0).ceil().max(0.0) as usize + 1;
    let mut ps = listed(n);
    ps.push(datum(&format!("horizontal v12 sketch=s line=e{e}"), "the left side"));
    assert!(photo::offer(&mut vw.view, ps));
    let gs = photo::glyphs(&vw.view);
    assert_eq!(gs.len(), n + 1, "{n} listed singles and the anchored one: {gs:?}");
    let (list, g) = (&gs[..n], &gs[n]);
    assert!(list.iter().all(|l| l.at.0 == 6.0), "listed: {list:?}");
    let col = list.iter().map(photo::glyph_rect).fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |c, r| (c.0.min(r.0), c.1.min(r.1), c.2.max(r.0 + r.2), c.3.max(r.1 + r.3)));
    let r = photo::glyph_rect(g);
    let before = (natural.0, natural.1, r.2, r.3);
    assert!(before.0 < col.2 && col.0 < before.0 + before.2 && before.1 < col.3 && col.1 < before.1 + before.3, "the natural place overlaps the column: {before:?} column {col:?}");
    assert!((g.at.0 - (col.2 + 6.0)).abs() < 1e-3 && (g.at.1 - natural.1).abs() < 1e-3, "right to the column's edge + 6, y kept: {:?} column {col:?}", g.at);
    let (a, b) = photo::leader(&vw.view, g).expect("a pushed glyph has a leader");
    assert_eq!((a, b), ((g.at.0 - 6.0, g.at.1 + 14.0), (sx, sy)), "from its cross to its anchor");
    assert!(list.iter().all(|l| photo::leader(&vw.view, l).is_none()), "a listed glyph has no leader");
    let fr = raster::render(&vw.model, &vw.view);
    let (mx, my) = ((0.5 * (a.0 + b.0)) as u32, (0.5 * (a.1 + b.1)) as u32);
    let ink = raster::rgba(INK);
    let ys = my.saturating_sub(1)..=my + 1;
    assert!(ys.clone().any(|y| fr.pixel(mx, y) == ink), "the leader's midpoint ({mx}, {ys:?}) paints INK");
}

/// The same anchored single offered alone: nothing to push, so it keeps its anchor's place and has no leader.
#[test]
fn a_glyph_not_moved_has_no_leader() {
    let mut vw = rectangle();
    let (e, (sx, sy)) = left_side(&vw);
    assert!(photo::offer(&mut vw.view, vec![datum(&format!("horizontal v12 sketch=s line=e{e}"), "the left side")]));
    let gs = photo::glyphs(&vw.view);
    assert_eq!(gs.len(), 1, "{gs:?}");
    assert_eq!(gs[0].at, (sx + 6.0, sy - 14.0), "nothing to push: its anchor's place");
    assert_eq!(photo::leader(&vw.view, &gs[0]), None, "an unmoved glyph has no leader");
}

// ---- VUGINTENTSETFACEPUSHEDGE (SR606): a right push past the sheet's edge goes down to the column's foot; the corner names a glyph wider than the sheet ----

/// SR601's rectangle face on a sheet `grow` px wider than W, with `n` listed singles and one single anchored at the left
/// side's midpoint whose id is `id`: the anchored glyph (last) and the listed column's bounding rect (x0, y0, x1, y1).
fn anchored_over_column(id: &str, n: usize, grow: u32) -> (Viewer, vug_view::photo::ProposalGlyph, (f32, f32, f32, f32)) {
    let mut vw = rectangle();
    vw.view.resize(W + grow, H);
    let (e, _) = left_side(&vw);
    let mut ps = listed(n);
    ps.push(datum(&format!("horizontal {id} sketch=s line=e{e}"), "the left side"));
    assert!(photo::offer(&mut vw.view, ps));
    let gs = photo::glyphs(&vw.view);
    assert_eq!(gs.len(), n + 1, "{n} listed singles and the anchored one: {gs:?}");
    let col = gs[..n].iter().map(photo::glyph_rect).fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |c, r| (c.0.min(r.0), c.1.min(r.1), c.2.max(r.0 + r.2), c.3.max(r.1 + r.3)));
    let g = gs[n].clone();
    (vw, g, col)
}

/// The listed count that puts the column's rows past the left side's midpoint (SR601's), and the width of the anchored
/// glyph with the short id `v12` (its text grows 8 px per id character).
fn column_and_base() -> (usize, (f32, f32), f32) {
    let vw = rectangle();
    let (_, (sx, sy)) = left_side(&vw);
    let natural = (sx + 6.0, sy - 14.0);
    let n = ((natural.1 - 30.0) / 12.0).ceil().max(0.0) as usize + 1;
    let (_, g, _) = anchored_over_column("v12", n, 0);
    (n, natural, photo::glyph_rect(&g).2)
}

/// A wide anchored single over the listed column: a right push to the column's edge + 6 would carry its right edge past
/// the sheet, so it goes DOWN to the column's foot with its anchor's x; its rect stays inside the sheet, its leader runs
/// from its cross to the anchor in INK, and the corner names nothing.
#[test]
fn a_wide_anchored_glyph_over_the_column_is_pushed_down_to_its_foot() {
    use vug_view::sketch::INK;
    // Twelve letters more than v12, 8 px each.
    let id = "v12aaaaaaaaaaaa";
    let (n, natural, w) = column_and_base();
    let w = w + 96.0;
    let (_, _, col) = anchored_over_column(id, n, 0);
    // The glyph is 408 px at W: it fits at its anchor's x and not after a right
    // push only on a sheet W + g with 2 (natural.0 + w - W) <= g < column edge + 6 + w - W (x shifts by g / 2).
    let (lo, hi) = ((2.0 * (natural.0 + w - W as f32)).max(0.0), col.2 + 6.0 + w - W as f32);
    assert!(lo + 2.0 < hi, "a sheet width holds case (a): growth {lo}..{hi} (w {w}, natural {natural:?}, column {col:?})");
    let grow = (0.5 * (lo + hi)).round() as u32;
    let sheet = (W + grow) as f32;
    let (vw, g, col) = anchored_over_column(id, n, grow);
    let (_, (sx, sy)) = left_side(&vw);
    let natural = (sx + 6.0, sy - 14.0);
    let r = photo::glyph_rect(&g);
    assert!(natural.0 + r.2 <= sheet, "it fits at its anchor's x: {natural:?} w {} sheet {sheet}", r.2);
    assert!(col.2 + 6.0 + r.2 > sheet, "a right push would pass the sheet's edge: column {col:?} w {} sheet {sheet}", r.2);
    assert!((g.at.0 - natural.0).abs() < 1e-3 && (g.at.1 - col.3).abs() < 1e-3, "down to the column's foot, x unmoved: {:?} column {col:?}", g.at);
    assert!(r.0 >= 0.0 && r.0 + r.2 <= sheet, "the rect inside the sheet: {r:?} sheet {sheet}");
    let (a, b) = photo::leader(&vw.view, &g).expect("a pushed glyph has a leader");
    assert_eq!(a, (g.at.0 - 6.0, g.at.1 + 14.0), "the leader starts at its cross");
    let fr = raster::render(&vw.model, &vw.view);
    let (mx, my) = ((0.5 * (a.0 + b.0)) as u32, (0.5 * (a.1 + b.1)) as u32);
    let ink = raster::rgba(INK);
    let xs = mx.saturating_sub(1)..=mx + 1;
    assert!(xs.clone().any(|x| fr.pixel(x, my) == ink), "the leader's midpoint ({xs:?}, {my}) paints INK");
    assert_eq!(photo::wide_note(&vw.view), None, "a glyph the sheet holds is not named");
}

/// An anchored single wider than the sheet itself: no push can hold it, so it keeps its anchor's x (down to the
/// column's foot), is clipped, and the corner's second row says `glyph wider than the sheet: <id>` once, in INK.
#[test]
fn a_glyph_wider_than_the_sheet_keeps_its_anchor_x_and_the_corner_says_so() {
    use vug_view::sketch::INK;
    let (n, natural, w0) = column_and_base();
    let extra = ((W as f32 - w0) / 8.0).ceil() as usize + 2;
    let id = format!("v12{}", "a".repeat(extra));
    let (vw, g, col) = anchored_over_column(&id, n, 0);
    assert!(photo::glyph_rect(&g).2 > W as f32, "wider than the sheet: {:?}", photo::glyph_rect(&g));
    assert!((g.at.0 - natural.0).abs() < 1e-3, "its anchor's x: {:?} natural {natural:?}", g.at);
    assert!((g.at.1 - col.3).abs() < 1e-3, "down to the column's foot: {:?} column {col:?}", g.at);
    assert_eq!(photo::wide_note(&vw.view).as_deref(), Some(format!("glyph wider than the sheet: {id}").as_str()));
    let fr = raster::render(&vw.model, &vw.view);
    let ink = raster::rgba(INK);
    assert!((30..40u32).any(|y| (6..46u32).any(|x| fr.pixel(x, y) == ink)), "the corner's second row paints INK");
}

// ---- VUGINTENTSETFACEPUSHFOOT (SR617): a down push past the sheet's bottom lifts above its obstacle; a glyph taller than the free band is clipped and the corner says so ----

/// The rectangle's side drawn lowest on screen (left_side's shape, the largest screen y): its line entity and its
/// midpoint's screen point. A leader rising from it runs inside the rectangle, clear of every sketch edge.
fn low_side(vw: &Viewer) -> (u32, (f32, f32)) {
    let f = face(vw);
    let sk = &f.sketch;
    (4..8u32)
        .filter_map(|e| {
            let Entity::Line { a, b } = sk.entity(EntityId(e))? else { return None };
            let (p, q) = (sk.point(PointRef::Point(*a))?, sk.point(PointRef::Point(*b))?);
            let (x, y) = f.to_screen(&vw.view, Vec2::new(0.5 * (p.x + q.x), 0.5 * (p.y + q.y)))?;
            Some((e, (x as f32, y as f32)))
        })
        .max_by(|l, r| (l.1).1.partial_cmp(&(r.1).1).unwrap_or(core::cmp::Ordering::Equal))
        .expect("the rectangle's sides are on screen")
}

/// SR601's rectangle face on a (W + `grow`, `h`) sheet with `n` listed singles (SR601's [`listed`]) then `k` singles
/// anchored at the low side's midpoint (one why each, so no set forms; ids v20..), offered: the viewer, the anchored
/// glyph's natural place (sx + 6, sy - 14) and the glyphs (the listed first). SR596 stacks the anchored ones down from
/// the first: the j-th fits at y0 + 12 j while its 10 px glyph ends on the sheet.
fn stacked(h: u32, grow: u32, n: usize, k: usize) -> (Viewer, (f32, f32), Vec<vug_view::photo::ProposalGlyph>) {
    let mut vw = rectangle();
    vw.view.resize(W + grow, h);
    let (e, (sx, sy)) = low_side(&vw);
    let mut ps = listed(n);
    ps.extend((0..k).map(|j| datum(&format!("horizontal v{} sketch=s line=e{e}", 20 + j), &format!("the low side {j}"))));
    assert!(photo::offer(&mut vw.view, ps));
    let gs = photo::glyphs(&vw.view);
    assert_eq!(gs.len(), n + k, "{n} listed and {k} anchored singles: {gs:?}");
    (vw, (sx + 6.0, sy - 14.0), gs)
}

/// The singles that fit stacked from y0 on a sheet `h` tall (the j-th at y0 + 12 j, its glyph 10 px).
fn fitting(h: u32, y0: f32) -> usize {
    let f = ((h as f32 - 10.0 - y0) / 12.0).floor();
    if f < 0.0 { 0 } else { f as usize + 1 }
}

/// On a half-height sheet: as many singles at the low side as fit stacked, plus one. The last one's SR596 push would
/// carry it past the sheet's bottom, so it lifts over the stack to the first's top less its own height, x unmoved: its
/// rect inside the sheet and clear of every other, its leader from its cross to the anchor painted INK, no corner word.
#[test]
fn a_glyph_pushed_past_the_bottom_lifts_above_its_obstacle() {
    use vug_view::sketch::INK;
    let h = H / 2;
    let (_, (_, y0), _) = stacked(h, 200, 0, 1);
    let m = fitting(h, y0);
    assert!(m >= 1 && y0 - 12.0 >= 42.0, "the case exists on this sheet: y0 {y0}, {m} fit, the foot 42");
    let (vw, natural, gs) = stacked(h, 200, 0, m + 1);
    assert!(y0 + 12.0 * m as f32 + 10.0 > h as f32, "a drop under the stack passes the bottom: y0 {y0}, {m} fit, h {h}");
    let g = &gs[m];
    assert!((g.at.0 - natural.0).abs() < 1e-3 && (g.at.1 - (natural.1 - 12.0)).abs() < 1e-3, "above the stack, x unmoved: {:?} natural {natural:?}", g.at);
    let r = photo::glyph_rect(g);
    assert!(r.0 >= 0.0 && r.1 >= 0.0 && r.0 + r.2 <= (W + 200) as f32 && r.1 + r.3 <= h as f32, "the rect inside the sheet: {r:?}");
    for o in &gs[..m] {
        let q = photo::glyph_rect(o);
        assert!(!(r.0 < q.0 + q.2 && q.0 < r.0 + r.2 && r.1 < q.1 + q.3 && q.1 < r.1 + r.3), "clear of {q:?}: {r:?}");
    }
    let (a, b) = photo::leader(&vw.view, g).expect("a lifted glyph has a leader");
    assert_eq!(a, (g.at.0 - 6.0, g.at.1 + 14.0), "the leader starts at its cross");
    let fr = raster::render(&vw.model, &vw.view);
    let (mx, my) = ((0.5 * (a.0 + b.0)) as u32, (0.5 * (a.1 + b.1)) as u32);
    let ink = raster::rgba(INK);
    let xs = mx.saturating_sub(1)..=mx + 1;
    assert!(xs.clone().any(|x| fr.pixel(x, my) == ink), "the leader's midpoint ({xs:?}, {my}) paints INK");
    assert!(drawn(&fr, g));
    assert_eq!(photo::wide_note(&vw.view), None, "a glyph the sheet holds is not named");
}

/// A listed column of `n` singles (its foot, the running row's, at 42 + 12 n) on a sheet 9 px taller than the foot, so
/// the free band is shorter than a single's 10 px glyph; the low side's stack sits clear right of the column (the sheet
/// grown until it does: x shifts by half the growth). The stack's last single, pushed past the bottom, lifts over the
/// stack onto the column's foot, x unmoved, is clipped there, and the corner's second row says `glyph taller than the
/// free band: <id>` in INK. (With nothing listed no case exists: on this face y0 = 0.616 h - 14, so for every sheet
/// 43..51 px tall the drop lands at 36.5..41.4, above the corner foot 42, and the glyph stays at its drop y.)
#[test]
fn a_glyph_taller_than_the_free_band_is_clipped_and_the_corner_says_so() {
    use vug_view::sketch::INK;
    let mut tried = Vec::new();
    let case = (1..=12usize).find_map(|n| {
        let (foot, h) = (42.0 + 12.0 * n as f32, 51 + 12 * n as u32);
        let mut grow = 200;
        for _ in 0..4 {
            let (_, natural, gs) = stacked(h, grow, n, 1);
            let right = gs[..n].iter().map(|l| { let r = photo::glyph_rect(l); r.0 + r.2 }).fold(0.0f32, f32::max);
            if right + 6.0 < natural.0 {
                let m = fitting(h, natural.1);
                tried.push((n, h, grow, natural.1, m));
                return (natural.1 >= 0.0 && m >= 1 && natural.1 + 12.0 * m as f32 > foot).then_some((n, foot, h, grow, m));
            }
            grow += 2 * (right + 6.0 - natural.0).ceil() as u32 + 16;
        }
        None
    });
    let (n, foot, h, grow, m) = case.unwrap_or_else(|| panic!("a listed column holds the case: (n, h, grow, y0, fit) {tried:?}"));
    let (vw, natural, gs) = stacked(h, grow, n, m + 1);
    let col = gs[..n].iter().map(photo::glyph_rect).fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |c, r| (c.0.min(r.0), c.1.min(r.1), c.2.max(r.0 + r.2), c.3.max(r.1 + r.3)));
    assert!((col.3 - foot).abs() < 1e-3, "the column's foot: {col:?} foot {foot}");
    let g = &gs[n + m];
    assert!((g.at.0 - natural.0).abs() < 1e-3 && (g.at.1 - foot).abs() < 1e-3, "lifted onto the column's foot, x unmoved: {:?} natural {natural:?} foot {foot}", g.at);
    let r = photo::glyph_rect(g);
    assert!(r.1 + r.3 - 2.0 > h as f32, "clipped at the bottom: {r:?} h {h}");
    assert_eq!(photo::wide_note(&vw.view).as_deref(), Some(format!("glyph taller than the free band: v{}", 20 + m).as_str()));
    let fr = raster::render(&vw.model, &vw.view);
    let ink = raster::rgba(INK);
    assert!((30..40u32).any(|y| (6..46u32).any(|x| fr.pixel(x, y) == ink)), "the corner's second row paints INK");
}

// ---- VUGINTENTSETFACEPUSHFULL (SR629): a band full of placed rects: the glyph goes back to the walk's last free y and the corner says so ----

/// No listed column (the foot, the corner's second row's, at 42) on a sheet short enough that the low side's stack
/// starts within one row under the foot (30 < y0 < 54): every y from the foot down to the stack overlaps a placed
/// single, and the sheet has no overflow road (it never pages or grows). The last single, pushed past the bottom, has
/// no free band: it goes back to the walk's last free y (under the stack, where SR596's push turned it), x unmoved,
/// clear of every placed rect, clipped, and the corner's second row says `glyph has no free band: <id>` in INK.
#[test]
fn a_glyph_in_a_full_band_stays_at_its_last_free_y_and_the_corner_says_so() {
    use vug_view::sketch::INK;
    let mut tried = Vec::new();
    let case = (52..=200u32).find_map(|h| {
        let (_, (_, y0), _) = stacked(h, 200, 0, 1);
        let m = fitting(h, y0);
        tried.push((h, y0, m));
        (y0 > 30.0 && y0 < 54.0 && m >= 1).then_some((h, y0, m))
    });
    let (h, y0, m) = case.unwrap_or_else(|| panic!("a sheet holds the full band: (h, y0, fit) {tried:?}"));
    let (vw, natural, gs) = stacked(h, 200, 0, m + 1);
    let g = &gs[m];
    let turn = y0 + 12.0 * m as f32;
    assert!((g.at.0 - natural.0).abs() < 1e-3 && (g.at.1 - turn).abs() < 1e-3, "back under the stack, x unmoved: {:?} natural {natural:?} turn {turn}", g.at);
    let r = photo::glyph_rect(g);
    assert!(r.1 + r.3 - 2.0 > h as f32, "clipped at the bottom: {r:?} h {h}");
    for o in &gs[..m] {
        let q = photo::glyph_rect(o);
        assert!(!(r.0 < q.0 + q.2 && q.0 < r.0 + r.2 && r.1 < q.1 + q.3 && q.1 < r.1 + r.3), "clear of {q:?}: {r:?}");
    }
    assert_eq!(photo::wide_note(&vw.view).as_deref(), Some(format!("glyph has no free band: v{}", 20 + m).as_str()));
    let fr = raster::render(&vw.model, &vw.view);
    let ink = raster::rgba(INK);
    assert!((30..40u32).any(|y| (6..46u32).any(|x| fr.pixel(x, y) == ink)), "the corner's second row paints INK");
}
