// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 17123-18172,
//! the blocks STRIABINDRAG to STRIASEQFACEDIALOG, moved whole.

use super::*;

// ---- STRIABINDRAG (LEDGER SR9981): a bin row dragged onto the tracks becomes the source drag (named tail block) ----
// SR885 / SR9025 owed NLE-BIN-DRAG. A press on a bin row arms SR9025's `BinGrab::Range`; the first move that leaves the
// bin upward (y < 0: the witness tree is `VStack[preview, transport, tracks, bin]`, so the bin sits directly below the
// tracks at the same x and bin (x, y) is tracks (x, y + canvas.1)) CARRIES it: SR9045's ONE load `Face::bin_load` puts
// the row's reel in the source monitor (replacing a loaded source and its marks), its marks set to the range the bin
// would lay (`view::bin_range` from the press x to the crossing x when at least `view::BIN_RANGE_MIN` px, else the reel's
// kept marks as `bin_load` read them, unset edges 0 / duration: NLE-BIN-DRAG-KEPT-MARKS, SR10006), and SR9081's `Face::begin_source_drag` begins THE
// drag model's `DragKind::Source` (Insert, as the bin click's `insert`). The platform's implicit grab keeps the moves and
// the release on the bin Surface: while that drag lives they are the existing `hover` / `release` in tracks pixels, so the
// tracks paint the reel laid at the drop and the release is ONE `EditorState::drop_source` (one commit, one undo step);
// released back over the bin, nothing is laid and the reel stays loaded; either way the monitor's marks return to the reel's kept marks after the release (SR10020). A thumb grab or a move inside the bin is as before.

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.

#[cfg(test)]
mod striabindrag_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn button(down: bool, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 2 }
    }

    fn mv((x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserMouseMove(x, y, 2)
    }

    /// The split fixture (A, B on V1 / A1) with the bin on Surface 2.
    fn binned() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2)
    }

    /// `tl` with B `a..z` inserted at tick `at` on V1 and A1.
    fn laid(tl: &Timeline, a: i64, z: i64, at: i64) -> Timeline {
        let c = Clip::new(SourceId(1), a, z, at);
        tl.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c) // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
    }

    /// Row B pressed and moved straight up onto V1 at tick 10 (B's start: the snap keeps it): the source drag lives with
    /// B loaded and marked 0..50 and V1 under the pointer, nothing committed; the release inserts B 0..50 at 10 on V1 and
    /// A1 in ONE undo step.
    #[test]
    fn striabindrag_row_carried_onto_v1_inserts_the_reel() {
        let mut f = binned();
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (x, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (x, yb)));
        assert!(f.on(&mv((x, yt - th))));
        assert_eq!(f.dragging().map(|d| (d.kind, d.to_track)), Some((DragKind::Source, 0)));
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.marks)), Some((SourceId(1), (None, None)))); // STRIABINDRAGKEPTMARKS (SR10006): B keeps no marks, so the carry sets none (0..50 at the drop)
        assert_eq!(f.core.bin.grab, None, "the range bar goes");
        assert_eq!((&f.state.timeline, f.state.undo_depth()), (&tl0, 0));
        assert!(f.on(&button(false, (x, yt - th))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.timeline, laid(&tl0, 0, 50, 10));
        assert_eq!((f.state.undo_depth(), f.dragging().is_none()), (1, true));
        assert!(f.verb("undo"));
        assert_eq!(f.state.timeline, tl0);
    }

    /// A drag along row B from the strip's start to its middle (SR9025's 0..25), then up onto V1 at tick 10: the carried
    /// range is the one the bin would lay.
    #[test]
    fn striabindrag_ranged_row_carries_its_range() {
        let mut f = binned();
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (_, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        let w = f.bin().unwrap().canvas.0;
        assert_eq!(view::bin_range(&f.state.timeline, w, 1, 20.0, 168.0), Some((0, 25)));
        f.on(&button(true, (20.0, yb)));
        f.on(&mv((168.0, yb)));
        assert!(f.on(&mv((168.0, yt - th))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(0), Some(25))));
        let (x, _) = f.layout().point(0, 10);
        f.on(&mv((x, yt - th)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 0, 25, 10));
        assert_eq!(f.state.undo_depth(), 1);
    }

    /// Carried onto V1, then moved back over the bin and released there: nothing laid, no undo step, B left loaded.
    #[test]
    fn striabindrag_released_over_the_bin_lays_nothing() {
        let mut f = binned();
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (x, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (x, yb)));
        f.on(&mv((x, yt - th)));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
        f.on(&mv((x + 30.0, yb)));
        f.on(&button(false, (x + 30.0, yb)));
        assert_eq!((&f.state.timeline, f.state.undo_depth(), f.dragging().is_none()), (&tl0, 0, true));
        assert_eq!(f.state.source.as_ref().map(|m| m.src), Some(SourceId(1)));
    }

    /// A thumb grab moved above the bin carries nothing: no drag, nothing loaded.
    #[test]
    fn striabindrag_thumb_grab_does_not_carry() {
        let mut f = binned();
        assert!(f.on(&SMessage::BrowserResize(320, view::BIN_ROW_H, 2)));
        let (y0, _) = view::bin_thumb(&f.state.timeline, view::BIN_ROW_H, 0).unwrap();
        f.on(&button(true, (319.0, y0 as f64 + 1.0)));
        f.on(&mv((319.0, -5.0)));
        assert!(f.dragging().is_none());
        assert!(f.state.source.is_none());
    }
}

// ---- STRIABINDRAGKEPTMARKS (LEDGER SR10006): a whole-reel bin carry lays the reel's kept marks (named tail block) ----
// SR9981 owed NLE-BIN-DRAG-KEPT-MARKS. `Face::bin_carry_begin` (STRIABINDRAG tail) no longer overwrites the marks SR9045's
// `bin_load` read (SR9180's kept marks, through `load_source_at`) when the carry is not ranged: the monitor keeps mirroring
// the document and SR9081's `drop_source` lays `source_marked` (in or 0 .. out or duration). A ranged carry still sets the
// monitor's marks to its range for the drag (monitor only; after the release they return to the kept marks: SR10020). The bin click is unchanged: it still lays the
// whole reel, so on a reel with kept marks the click and the carry now differ (NLE-BIN-CLICK-KEPT-MARKS owed).

#[cfg(test)]
mod striabindragkeptmarks_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn button(down: bool, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 2 }
    }

    fn mv((x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserMouseMove(x, y, 2)
    }

    /// The split fixture (A, B on V1 / A1) with B keeping marks `m` on the document and the bin on Surface 2.
    fn kept(m: (Option<i64>, Option<i64>)) -> Face {
        let (tl, src) = synth_fixture();
        let tl = tl.set_source_marks(SourceId(1), m).unwrap();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2)
    }

    /// `tl` with B `a..z` inserted at tick `at` on V1 and A1.
    fn laid(tl: &Timeline, a: i64, z: i64, at: i64) -> Timeline {
        let c = Clip::new(SourceId(1), a, z, at);
        tl.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c) // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
    }

    /// B keeps 5..20; row B carried straight up onto V1 at tick 10: the monitor shows B's kept marks, the release inserts
    /// B 5..20 at 10 on V1 and A1 in ONE undo step, and undo restores the timeline with B's marks kept.
    #[test]
    fn striabindragkeptmarks_whole_reel_carry_lays_the_kept_marks() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (x, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (x, yb)));
        assert!(f.on(&mv((x, yt - th))));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.marks)), Some((SourceId(1), (Some(5), Some(20)))));
        assert!(f.on(&button(false, (x, yt - th))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.timeline, laid(&tl0, 5, 20, 10));
        assert_eq!(f.state.undo_depth(), 1);
        assert!(f.verb("undo"));
        assert_eq!(f.state.timeline, tl0);
    }

    /// B keeps an in mark only (30): the carry lays B 30..50 (the unset out is the reel's end) and the monitor's marks
    /// stay the document's, the out unset.
    #[test]
    fn striabindragkeptmarks_in_only_lays_to_the_reel_end() {
        let mut f = kept((Some(30), None));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (x, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (x, yb)));
        f.on(&mv((x, yt - th)));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(30), None)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 30, 50, 10));
        assert_eq!(f.state.undo_depth(), 1);
    }

    /// B keeps 5..20 but the row is dragged along (SR9025's 0..25) before it leaves the bin: the range wins and B 0..25
    /// is laid at 10; B's kept marks on the document are untouched.
    #[test]
    fn striabindragkeptmarks_ranged_carry_lays_its_range() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (_, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (20.0, yb)));
        f.on(&mv((168.0, yb)));
        assert!(f.on(&mv((168.0, yt - th))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(0), Some(25))));
        let (x, _) = f.layout().point(0, 10);
        f.on(&mv((x, yt - th)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 0, 25, 10));
        assert_eq!(f.state.timeline.source(SourceId(1)).map(|s| s.marks), Some((Some(5), Some(20))));
    }
}

// ---- STRIABINDRAGRANGEMARKS (LEDGER SR10020): after a bin carry's release the monitor shows the reel's kept marks again (named tail block) ----
// SR10006 owed NLE-BIN-DRAG-RANGE-MARKS. A ranged carry sets the monitor's marks to its range for the drag (SR9081's
// `drop_source` and `Drag::shown` read only the monitor), and the parent left them there after the release, so the monitor
// stopped mirroring the reel's kept marks on the document. `Face::bin_carry_release` runs the existing `release`, then puts
// the monitor's marks back to the reel's kept marks (its document `Source.marks`, read as `load_source_at` reads them),
// laid or not. The seat's direction: a drag never overwrites marks the person kept, so the document's marks are written
// only by the mark words and a ranged lay keeps no marks by design; the drop stays ONE commit (one undo step). Keeping the
// carried range as the reel's marks is the other direction, Peter's to ask for. Escape mid-carry returns the monitor to
// the reel's kept marks too (NLE-BIN-DRAG-CANCEL-MARKS, SR10039: the shared "cancel" line's first link).

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.

#[cfg(test)]
mod striabindragrangemarks_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn button(down: bool, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 2 }
    }

    fn mv((x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserMouseMove(x, y, 2)
    }

    /// The split fixture (A, B on V1 / A1) with B keeping marks `m` on the document and the bin on Surface 2.
    fn kept(m: (Option<i64>, Option<i64>)) -> Face {
        let (tl, src) = synth_fixture();
        let tl = tl.set_source_marks(SourceId(1), m).unwrap();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2)
    }

    /// `tl` with B `a..z` inserted at tick `at` on V1 and A1.
    fn laid(tl: &Timeline, a: i64, z: i64, at: i64) -> Timeline {
        let c = Clip::new(SourceId(1), a, z, at);
        tl.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c) // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
    }

    /// Row B dragged along (SR9025's 0..25), then up onto the tracks: the monitor holds the range for the drag.
    fn carry_ranged(f: &mut Face) {
        let th = f.canvas.1 as f64;
        let (_, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (20.0, yb)));
        f.on(&mv((168.0, yb)));
        assert!(f.on(&mv((168.0, yt - th))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(0), Some(25))));
    }

    /// B keeps 5..20; a ranged carry lays B 0..25 at 10 in ONE undo step, B's document marks stay 5..20 and the monitor
    /// shows them again after the release.
    #[test]
    fn striabindragrangemarks_laid_carry_returns_the_monitor_to_the_kept_marks() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        carry_ranged(&mut f);
        assert_eq!(f.state.timeline, tl0, "the drag writes nothing on the document");
        let (x, yt) = f.layout().point(0, 10);
        f.on(&mv((x, yt - th)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 0, 25, 10));
        assert_eq!(f.state.timeline.source(SourceId(1)).map(|s| s.marks), Some((Some(5), Some(20))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(5), Some(20))));
        assert_eq!(f.state.undo_depth(), 1);
    }

    /// B keeps 5..20; a ranged carry released back over the bin lays nothing, takes no undo step and leaves the monitor
    /// on B's kept marks.
    #[test]
    fn striabindragrangemarks_unlaid_carry_returns_the_monitor_to_the_kept_marks() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        let yb = view::bin_point(1).1;
        carry_ranged(&mut f);
        f.on(&mv((198.0, yb)));
        f.on(&button(false, (198.0, yb)));
        assert_eq!((&f.state.timeline, f.state.undo_depth(), f.dragging().is_none()), (&tl0, 0, true));
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.marks)), Some((SourceId(1), (Some(5), Some(20)))));
    }

    /// B keeps no marks; a ranged carry laid at 10 lays B 0..25 and the monitor shows no marks after the release.
    #[test]
    fn striabindragrangemarks_no_kept_marks_clears_the_monitor() {
        let mut f = kept((None, None));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        carry_ranged(&mut f);
        let (x, yt) = f.layout().point(0, 10);
        f.on(&mv((x, yt - th)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 0, 25, 10));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)));
    }
}

// ---- STRIABINDRAGCANCELMARKS (LEDGER SR10039): Escape mid-carry returns the monitor to the reel's kept marks (named tail block) ----
// SR10020 owed NLE-BIN-DRAG-CANCEL-MARKS. Escape's cancel arm (`Face::key`'s "cancel", KEYS `Escape`) took a live bin
// carry's drag and left the carried range on the monitor until the next load. A source drag is also begun from the preview,
// where the monitor's marks may differ from the document by design (`EditorState::match_frame` writes the monitor only), so
// the face marks a bin carry (`bin_carried`: cleared by `begin_source_drag`, set by `bin_carry_begin` after it, cleared
// again when a carry ends). The cancel arm's FIRST link, `bin_carry_cancel` (a `|`: every existing link runs as before),
// restores the reel's kept marks for a live bin carry only, through the ONE restore `bin_carry_kept_marks` that
// `bin_carry_release` also calls. Nothing is written on the document: no commit, no undo step, no dirty. Owed
// NLE-BIN-DRAG-CANCEL-CLICK: after Escape mid-carry the button-up still reaches the bin Surface, and over a bin row it is the
// bin click (`bin_release` with no grab -> `bin_click`) and lays that row's whole reel; over the tracks it does nothing.

#[cfg(test)]
mod striabindragcancelmarks_tests {
    use super::*;
    use timeline_core::SourceId;

    fn button(down: bool, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 2 }
    }

    fn mv((x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserMouseMove(x, y, 2)
    }

    fn escape(f: &mut Face) -> bool {
        f.on(&SMessage::BrowserKey("Escape".into()))
    }

    /// The split fixture (A, B on V1 / A1) with B keeping marks `m` on the document and the bin on Surface 2.
    fn kept(m: (Option<i64>, Option<i64>)) -> Face {
        let (tl, src) = synth_fixture();
        let tl = tl.set_source_marks(SourceId(1), m).unwrap();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2)
    }

    /// Row B dragged along (SR9025's 0..25), then up onto the tracks: the monitor holds the range for the drag.
    fn carry_ranged(f: &mut Face) {
        let th = f.canvas.1 as f64;
        let (_, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (20.0, yb)));
        f.on(&mv((168.0, yb)));
        assert!(f.on(&mv((168.0, yt - th))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(0), Some(25))));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
    }

    /// B keeps 5..20; Escape mid-carry drops the drag uncommitted and the monitor shows B's kept marks again; the document
    /// is untouched, no undo step, not dirty.
    #[test]
    fn striabindragcancelmarks_escape_returns_the_monitor_to_the_kept_marks() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        carry_ranged(&mut f);
        assert!(escape(&mut f));
        assert!(f.dragging().is_none());
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.marks)), Some((SourceId(1), (Some(5), Some(20)))));
        assert_eq!((&f.state.timeline, f.state.undo_depth(), f.dirty()), (&tl0, 0, false));
    }

    /// B keeps no marks; Escape mid-carry leaves the monitor with no marks.
    #[test]
    fn striabindragcancelmarks_no_kept_marks_clears_the_monitor() {
        let mut f = kept((None, None));
        let tl0 = f.state.timeline.clone();
        carry_ranged(&mut f);
        assert!(escape(&mut f));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)));
        assert_eq!(f.state.timeline, tl0);
    }

    /// After a carry released over the bin, the monitor's marks set by hand to 1..3 (monitor only, as `match_frame` leaves
    /// them); a preview Surface source drag cancelled by Escape keeps them: only a bin carry is restored.
    #[test]
    fn striabindragcancelmarks_preview_drag_escape_keeps_the_monitor_marks() {
        let mut f = kept((Some(5), Some(20)));
        let yb = view::bin_point(1).1;
        carry_ranged(&mut f);
        f.on(&mv((198.0, yb)));
        f.on(&button(false, (198.0, yb)));
        assert!(f.dragging().is_none());
        f.state.source.as_mut().unwrap().marks = (Some(1), Some(3));
        assert!(f.on(&SMessage::BrowserButton { down: true, x: 20.0, y: 10.0, mods: bandy::MOD_ALT, surface: 0 }));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
        assert!(escape(&mut f));
        assert!(f.dragging().is_none());
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(1), Some(3))));
    }
}

// ---- STRIABINMONITORUNUSEDLAY (LEDGER SR10012): the bin's plain click lays an unused sequence reel (named tail block) ----
// No fn of its own: `Face::bin_unused` takes its kinds from SR9919's `nle::Sources::feeds`, so an unused open image sequence
// reel's plain click (or row range) lays it on the first video track in ONE commit instead of falling to the word road.
// ---- STRIABINLOSTRANGE (LEDGER SR10019): a row range on a lost sequence row is refused by the click's text (named tail block) ----
// SR9187's lost rule, read by row: `Face::bin_lost_at` (the click, the Shift-load) hits its point then asks `bin_lost_row`;
// the release of a row range drag (`Face::bin_release`) asks `bin_lost_row` for the pressed row before `bin_lay`, so a lost
// sequence row's range is refused as `<reel>: lost: <why>` and lays nothing (no edit, no undo step, not dirty).

impl Face {
    /// STRIABINLOSTRANGE: the refusal for source row `i` when it is a lost sequence reel (`<reel>: lost: <why>`); `None`
    /// for any other row (SR9187's rule, moved from `bin_lost_at`). STRIAFACEBINB (LEDGER SR1310): the text note fn; its
    /// predicate reaches the core through [`BinSrc`]'s `BinFacts::lost`.
    pub(super) fn bin_lost_row(&self, i: usize) -> Option<String> {
        lost_text(&self.sources, &self.state.timeline, i)
    }
}
// ---- STRIABINLOSTRANGEPAINT (LEDGER SR10030): no range bar on a lost sequence row (named tail block) ----
// No fn of its own: SR9025's `Face::bin_range_paint` guard asks SR10019's `Face::bin_lost_row` for the armed row, so a row
// the release will refuse (`<reel>: lost: <why>`) paints no bar during its drag; every other row paints as before.
// ---- STRIATRACKORDERDRAG (LEDGER SR9988): drag a track header onto another (named tail block) ----
// NLE-TRACK-ORDER-DRAG: while the header column shows (SR9038), a press on a row's header (`Layout::header_at`) holds that
// track (`track_grab`) instead of beginning a marquee; the release on ANOTHER header moves the held track to that slot
// through timeline_core's `EditorState::move_track_to` (SR877's same-kind swaps, ONE commit, one undo step). A release on
// the same header or off the column is the click it always was (`pick_header`: THE `target` word). The message row names
// the move as SR922's line does, the tracks named as they were before it: `track drag: A1 below A2`; a refusal is
// `track drag: <why>` (kinds differ, a locked track, an implied crossfade). The drop line and live note while held are
// NLE-TRACK-ORDER-DRAG-PAINT (SR10021's block below); Escape drops the hold (NLE-TRACK-ORDER-DRAG-ESC, SR10005's block below).



impl Face {
    /// The release of a held header on another header (`face::release`'s `Track`, STRIAFACEDRAG SR1308): the move (or its
    /// refusal) on the message row, the tracks named as they were before it; the meters follow the move.
    pub(super) fn track_moved_say(&mut self, from: usize, to: usize, names: &(String, String), mark: (usize, usize), r: Result<(), EditError>) -> bool {
        self.notes.error = Some(timeline_core::face::notes::track_moved_note(from, to, names, &r)); // STRIAFACENOTES (SR1320): timeline_core::face's text; STRIATRACKORDERDRAGPAINT (SR10021): named as the tracks were before the move, on the error line as before
        self.meters_follow(mark); // STRIATRACKDUPMETERSDRAG (SR10181): the move's TrackMap::Move takes the meters, holds and latches with their tracks; a refusal commits nothing and moves nothing (file tail)
        true
    }
}
// ---- STRIATRACKORDERDRAGESC (LEDGER SR10005): Escape drops a held header (named tail block) ----
// NLE-TRACK-ORDER-DRAG-ESC: the one cancel arm (`Face::key`'s "cancel", KEYS `Escape`) drops a held header right after a
// live drag and before the export / measure / proxy cancels, so an Escape with a header held drops the hold and does not
// cancel a running export; a second Escape does. Nothing is committed and no message is written; the release that follows
// is the click it always was. `Face::press` clears a stale hold on its first lines, before any early return. Owed:
// NLE-TRACK-ORDER-DRAG-STALE (a press taken by an `on` interceptor before `press` does not clear the hold, and Escape
// dismissing help does not drop it): BUILT by SR10022's block below.

impl Face {
    /// Escape's share after a live drag: drop the held header; true when one was held (nothing committed, no message).
    pub(super) fn drop_track_grab(&mut self) -> bool {
        let l = self.layout();
        let d = timeline_core::face::drop_track_grab(&mut self.core, &self.state, &l); // STRIAFACEBIN (LEDGER SR1309): timeline_core::face's
        if d.noted { self.notes.set(None); } // FOLD famorder (SR10021's fold note x the SR10022 / SR10040 clears): a dropped hold takes its live note with it
        d.held
    }
}
// ---- STRIATRACKORDERDRAGSTALE (LEDGER SR10022): every press and a help-dismissing Escape drop a stale header hold (named tail block) ----
// NLE-TRACK-ORDER-DRAG-STALE: `Face::on`'s first line drops a held header on every button press, on any Surface (the
// button went down again, so the held header's release is lost), before the nine interceptors, `help_input` and the rest
// can take the press; a press on a header then reaches `press_track_header`, which sets the fresh hold after this clear.
// `Face::key` drops a held header when the bound action is "cancel" and the help shows, right before the help dismiss
// returns; any other key that dismisses the help keeps the hold. Nothing is committed and no message is written. FOLD:
// the parent's clear in `Face::press` (SR10005) is redundant after this block. Owed: NLE-TRACK-ORDER-DRAG-ESCMORE (an
// Escape taken earlier, by `entry_input` closing the entry line or `crop_drag_on` / `xform_drag_on` dropping their drags,
// keeps a held header): BUILT by SR10040's block below.

impl Face {
    /// Every button press, on any Surface, drops a stale header hold (nothing committed, no message).
    pub(super) fn drop_stale_grab(&mut self, msg: &SMessage) {
        let (ev, l) = (self.event(msg), self.layout());
        if timeline_core::face::drop_stale_grab(&ev, &mut self.core, &self.state, &l).noted { // STRIAFACEBIN (LEDGER SR1309): timeline_core::face's
            self.notes.set(None);
        }
    }
    /// With the help shown, the bound "cancel" action (KEYS `Escape`) drops a held header before the help dismiss.
    pub(super) fn help_cancel_grab(&mut self, act: &str) {
        if self.help.shown && act == "cancel" {
            self.drop_track_grab();
        }
    }
}
// ---- STRIATRACKORDERDRAGESCMORE (LEDGER SR10040): an Escape taken by the entry line, the crop drag or the placement drag drops a held header (named tail block) ----
// NLE-TRACK-ORDER-DRAG-ESCMORE: three roads take the raw key "Escape" before `Face::key` can see it: `entry_input`
// closing the entry line, `crop_drag_on` dropping a live crop drag and `xform_drag_on` dropping a live placement drag.
// Each of those Escape arms calls SR10005's one `drop_track_grab` on its own line, so the Escape the road takes drops a
// held header too, the same shape as SR10022's help drop (which reads the bound "cancel" action; these three read the raw
// key, as the roads themselves do). The drop sits in the arms, not at `on`'s top: dropping on every Escape there would
// empty the hold before `key`'s cancel arm and cancel a running export on the same Escape. Return values unchanged,
// nothing committed, no message. No new fn. Owed: NLE-TRACK-ORDER-DRAG-ESCMORE-XFORM-TEST (no test drives the
// placement-drag Escape with a held header: it needs a PiP placement fixture): BUILT by SR10047's test (nle.rs tail).
// ---- STRIATRACKORDERDRAGPAINT (LEDGER SR10021): the held header's drop line and live note (named tail block) ----
// NLE-TRACK-ORDER-DRAG-PAINT: while a header is held (`track_grab`) and the pointer is over ANOTHER header of the same kind
// (`Layout::header_at` through `Face::layout`, the query the release reads; a kind mismatch is `move_track_to`'s first
// refusal, the one known without a trial), the face paints a drop line and the message row reads the release's own words
// with ` ..` after them (STRIADRAGLIVE SR9491's live-line form): `track drag: A1 below A2 ..`. The line is the drag snap
// guide's ink (`view::GUIDE`) as a 1 px horizontal rule (`Canvas::rect`, the shape of the placement drag's horizontal guide)
// across the canvas width: at the top edge of the target row for a move up (`above`), on its bottom pixel row for a move
// down (`below`). The target is derived from the hold and the pointer, no field of its own: with no header held nothing
// paints and nothing is written, so every golden is byte-identical with no header held. The release clears the note and
// words the move or its refusal on `last_error`; a press or Escape clears it through `clear_note` (acting inputs). Fold
// note: a branch that adds a clear of `track_grab` (exec-rmbp-striatrackorderdragstale, SR10022) must clear `note` with
// it when the live note shows. Owed: NLE-TRACK-ORDER-DRAG-PAINT-REFUSE (over a locked track or a target the implied
// crossfade rule refuses, the line and the note still show and only the release says no), NLE-TRACK-ORDER-DRAG-PAINT-HELD
// (the held header itself is not marked).

impl Face {
    /// The held header and the same-kind header under the pointer the release would move it to; `None` with no hold, the
    /// pointer off the column, on the held header itself, or on a header of the other kind.
    fn track_drop(&self) -> Option<(usize, usize)> {
        timeline_core::face::track_drop(&self.core, &self.state, &self.layout()) // STRIAFACEDRAG (LEDGER SR1308): timeline_core::face's
    }
    /// A pointer move with a header held: the pointer follows and the live note is the drop target's words with ` ..`
    /// (none off a target). Written on EVERY held move: `Face::on` clears `note` before each input (STRIATITLESTYLEFACE
    /// SR9077), so a move that keeps its target keeps its note. The repaint: the target changed (`face::drag_move`'s `Header`).
    pub(super) fn track_drop_note(&mut self, was: Option<(usize, usize)>, now: Option<(usize, usize)>) -> bool {
        self.notes.set(timeline_core::face::notes::track_drop_live(&self.state.timeline, now)); // STRIAFACENOTES (SR1320): timeline_core::face's live line
        now != was
    }
    /// The drop line over the painted canvas; `px` untouched with no drop target (see the block comment).
    pub(super) fn paint_track_drop(&self, px: Vec<u8>, l: Layout) -> Vec<u8> {
        let Some((from, to)) = self.track_drop() else { return px };
        let y = if to < from { l.row_y(to) } else { l.row_y(to) + l.row_h as i64 - 1 };
        let mut c = Canvas { w: l.w, h: l.h, order: vo(self.order), px };
        c.rect(0, y, l.w as i64, y + 1, view::GUIDE);
        c.px
    }
}

// ---- STRIAFACENOTEUSERS (LEDGER SR9938): synchronous word successes on the face note (named tail block) ----
// SR980 owed NLE-FACE-NOTE-USERS: success lines that rode `last_error` (the road `serve` warns on and the witness lists under
// errors). `track-up` / `track-down` (SR922), the marker words (SR835 / SR895) and `frame` (SR830) now write their success
// line, its text unchanged, through SR9243's one writer `set_note` with `last_error` cleared; a refusal stays on `last_error`.
// FOLD NOTE: this block carried SR9880 / SR9893's `track_gain_note`, same name, signature and body, written here because those
// branches were not ancestors of its cut; the fold keeps ONE copy: fold3 round three (SR10077) kept SR9880's own, in the
// STRIATRACKGAINMSG block, and took this one out.

// ---- STRIAFACENOTEJOBS (LEDGER SR10033): job success and progress lines on the face note (named tail block) ----
// SR9938 owed NLE-FACE-NOTE-JOBS: the loudness, normalize and proxy jobs put their start, progress and success lines in
// `last_error`, the road `serve` warns on and the witness lists under errors. Those lines, text unchanged, now go through
// SR9880 / SR9893's `track_gain_note`; a failure, refusal, `busy` or cancel stays on `last_error` (the code's own Result
// decides). A `proxy all` chain moves only when its head was a success on the note and every start in it succeeded; the
// watch reload's rebuild (no head) keeps `last_error`, so its watch note stands (owed NLE-FACE-NOTE-PROXYWATCH).
impl Face {
    /// A job's line already on `last_error` moves to the face note when `ok` (a success or progress line).
    pub(super) fn job_say(&mut self, ok: bool) {
        if ok && self.notes.error.is_some() {
            let l = self.notes.error.take();
            self.track_gain_note(l);
        }
    }
    /// `proxy_next`'s head (and `proxy_purge`'s, SR10045): a standing `last_error` (`false`: it stays there), else a `proxy: ` note taken (`true`), else
    /// none (`false`: the watch path keeps today's road).
    pub(super) fn proxy_line_take(&mut self) -> (Option<String>, bool) {
        if let Some(l) = self.notes.error.take() {
            return (Some(l), false);
        }
        if self.notes.note.as_deref().is_some_and(|n| n.starts_with("proxy: ")) {
            return (self.notes.note.take(), true);
        }
        (None, false)
    }
}

// ---- STRIAFACENOTEPROXYWORDS (LEDGER SR10045): the proxy words' lines on the face note (named tail block) ----
// SR10033 owed NLE-FACE-NOTE-PROXYWORDS: `proxy off`, `proxy purge`, `proxy purge all` and the open-time auto-attach wrote
// their lines in `last_error`. A line written on the word's completion path now moves, text unchanged, through SR10033's
// `job_say` (`proxy_purge` takes `proxy_off`'s line as its head through `proxy_line_take`): `no proxy attached`, `no proxy
// files` and `no source path` move as completed outcomes. Every early-return refusal (no clip, the source's own busy job,
// no reels, the usage) and every composed line with a busy part or a refused reel stays on `last_error`. No new fn.

// ---- STRIAFACENOTEUNDO (LEDGER SR10044): the count jump's landing line on the face note (named tail block) ----
// SR9938 owed NLE-FACE-NOTE-UNDO: timeline_core `EditorState::undo_jump_word` returns ONE String for a landing and a
// refusal. A landing steps n in 1..=depth entries, so the stacks always move; a refusal returns before any step. The face
// reads the two depths around the one core call (never the line's wording): moved, the landing line goes to the note
// through `track_gain_note` (`last_error` cleared); unmoved, the refusal stays on `last_error`. Text unchanged.
impl Face {
    /// STRIAFACENOTEUNDO: `undo <n>` / `redo <n>` through the one core rule, its line on the note or the error line;
    /// `None` for any other word.
    pub(super) fn undo_jump_say(&mut self, v: &str) -> Option<()> {
        let was = (self.state.undo_depth(), self.state.redo_depth());
        let line = self.undo_jump_status(v)?; // fold line (SR10044 x SR9934 STRIAUNDOSTATUSJUMP): the core call through SR9934's status, so a landing carries both depths
        if (self.state.undo_depth(), self.state.redo_depth()) == was {
            self.notes.error = Some(line);
        } else {
            self.track_gain_note(Some(line));
        }
        Some(())
    }
}

// ---- STRIAFACENOTEHISTORY (LEDGER SR10051): the history line on the face note alone (named tail block) ----
// SR9938 owed NLE-FACE-NOTE-HISTORY: `history` and `history <n>` wrote both fields, `last_error` the bare line and the note
// SR9027's `with_redo` line, and `message_text` reads `last_error` first, so the row showed the bare line until `serve` / the
// witness took it and a pick worked only after that. A success (the word's road, `history: nothing to undo` included) now
// writes the note alone through `track_gain_note` (`last_error` cleared); the count refusal stays on `last_error`. Text unchanged.
impl Face {
}

// ---- STRIASOURCESCRUBSNAPCLICK (LEDGER SR9990): a bare strip click snaps (named tail block) ----
// SR9184 owed NLE-SOURCE-SCRUB-SNAP-CLICK: a strip click on a surface sending no buttons ran the one snap road
// (`Face::source_ruler_input` -> timeline_core::face's `src_snap_tick`) but timeline_core::face's `src_snap_press` turned the snap off for anything that
// was not a `BrowserButton`. The press now reads the face's ONE snap default through timeline_core's `view::press_nosnap`
// (Alt != `snap_off`), as the timeline press does: a click (no Alt) snaps unless the `snap` word turned the default off;
// with `snap` off a plain source press no longer snaps and Alt snaps. A click is no live scrub, so no guide paints.

#[cfg(test)]
mod striasourcescrubsnapclick_tests {
    use super::*;

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    fn at(f: &Face) -> Option<i64> {
        f.state.source.as_ref().map(|m| m.at)
    }

    /// B (50 ticks) loaded with in 10 / out 40, the strip 320 px wide (6.4 px a tick: the targets at px 0, 64, 256, 313).
    fn marked() -> (Face, f64) {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("source B"));
        assert_eq!(f.state.source_seek(10), Ok(()));
        assert!(f.verb("src-in"));
        assert_eq!(f.state.source_seek(40), Ok(()));
        assert!(f.verb("src-out"));
        assert_eq!(f.state.source_seek(0), Ok(()));
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        (f, y0 as f64 + 1.0)
    }

    /// A bare click snaps to the marks and the reel's start within `SNAP_PX`, starts no scrub and paints no guide.
    #[test]
    fn striasourcescrubsnapclick_click_snaps_without_a_guide() {
        let (mut f, y) = marked();
        let l = f.layout_for(Role::Whole).with_message(false);
        let blank = vec![0u8; 320 * 160 * 4];
        assert!(f.on(&SMessage::BrowserClick(60.0, y, 0)));
        assert_eq!((at(&f), f.core.src_scrub), (Some(10), None), "raw 9, 4 px from the in mark");
        assert_eq!(f.paint_source_snap(blank.clone(), l, &f.state), blank, "a click is no live scrub: no guide");
        assert!(f.on(&SMessage::BrowserClick(252.0, y, 0)));
        assert_eq!(at(&f), Some(40), "raw 39, 4 px from the out mark");
        assert!(f.on(&SMessage::BrowserClick(3.0, y, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(0), Some(0)), "the reel's start");
    }

    /// With the `snap` word's default off a click seeks the raw tick; a plain press seeks raw and an Alt press snaps.
    #[test]
    fn striasourcescrubsnapclick_snap_off_clicks_raw() {
        let (mut f, y) = marked();
        assert!(f.verb("snap"));
        assert!(f.on(&SMessage::BrowserClick(60.0, y, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(9), None));
        assert!(f.on(&btn(true, 60.0, y, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(9), None), "snap off: a plain press is raw");
        assert!(f.on(&btn(false, 60.0, y, 0)));
        assert!(f.on(&btn(true, 60.0, y, bandy::MOD_ALT)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(10), Some(10)), "snap off: Alt snaps");
    }

    /// A snapped click is a view act: no undo step, not dirty, the timeline playhead unmoved.
    #[test]
    fn striasourcescrubsnapclick_click_is_no_undo_step() {
        let (mut f, y) = marked();
        f.clean = f.state.timeline.clone(); // the fixture's src-in / src-out keep the reel's marks in the document (SR9180): start clean
        assert!(f.on(&SMessage::BrowserClick(60.0, y, 0)));
        assert_eq!(at(&f), Some(10));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, false));
    }
}

// ---- STRIARULERCLICKSNAP (LEDGER SR9965): a bare ruler click snaps by the face's snap default (named tail block) ----
// SR9990 owed NLE-RULER-CLICK-SNAP: a timeline ruler click on a surface sending no buttons (`BrowserClick` while
// `!self.buttons`) reached `Face::click`'s `Hit::Ruler` arm and seeked the raw tick, while the button road's ruler press is
// a Scrub drag whose release snaps (`Drag::update` -> `snap_delta`'s Scrub arm). The click now seeks the tick that same
// scrub snap gives: timeline_core's `Drag::hit_with` (pure) + `Drag::update` + `Drag::scrub_tick`, with the face's ONE
// snap default through `view::press_nosnap(false, snap_off)` (a click carries no Alt). The targets are the scrub's: clip
// edges, tick 0 and the in / out marks (no playhead, no audio onsets: SR9989's onset list fills only on a press that snaps).
// A click is no live drag, so no guide paints. Hazard for the witness: on a face zoomed under 7 px a tick a stria-view
// `ruler:<t>` token can land on a target beside t (owed NLE-RULER-CLICK-SNAP-TOKEN).

// STRIAFACEPRESS (LEDGER SR1306): this block's press fn moved into timeline_core::face (`face::press` / `face::click`, the press and click order).

#[cfg(test)]
mod striarulerclicksnap_tests {
    use super::*;

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    /// synth_fixture at 320x160 (zoom 8, no headers): the ruler targets are ticks 0, 10, 20, 25 and 35; `y` is a ruler row.
    fn ruled() -> (Face, Layout, f64) {
        let (tl, src) = synth_fixture();
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let l = f.layout();
        (f, l, l.ruler_y as f64 + 1.0)
    }

    /// A bare ruler click snaps to a target within `SNAP_PX` (hand-worked: x 155 is raw 19, 5 px from 20; x 196 is raw 24,
    /// 4 px from 25) and seeks raw with none in range (x 180 is raw 22, 20 px from 20 and 25).
    #[test]
    fn striarulerclicksnap_bare_click_snaps() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        assert_eq!(l.hit(&f.state.timeline, x, y), Hit::Ruler(19));
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!(f.state.playhead, 20, "raw 19, 5 px from 20");
        assert!(f.on(&SMessage::BrowserClick(l.x_of(25) as f64 - 4.0, y, 0)));
        assert_eq!(f.state.playhead, 25, "raw 24, 4 px from 25");
        assert!(f.on(&SMessage::BrowserClick(l.x_of(22) as f64 + 4.0, y, 0)));
        assert_eq!(f.state.playhead, 22, "no target in range");
    }

    /// With the `snap` word's default off a bare ruler click seeks the raw tick.
    #[test]
    fn striarulerclicksnap_snap_off_clicks_raw() {
        let (mut f, l, y) = ruled();
        assert!(f.verb("snap"));
        assert!(f.on(&SMessage::BrowserClick(l.x_of(20) as f64 - 5.0, y, 0)));
        assert_eq!(f.state.playhead, 19);
    }

    /// The button road is unchanged: a still press / release snaps through the Scrub drag's release; an Alt still press /
    /// release stays raw (the `buttons` gate keeps `click` raw there).
    #[test]
    fn striarulerclicksnap_buttons_unchanged() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        f.on(&btn(true, x, y, 0));
        assert!(f.on(&btn(false, x, y, 0)));
        assert_eq!(f.state.playhead, 20, "the drag's snap, as before");
        f.on(&btn(true, x, y, bandy::MOD_ALT));
        assert!(f.on(&btn(false, x, y, bandy::MOD_ALT)));
        assert_eq!(f.state.playhead, 19, "Alt: raw");
    }

    /// A snapped click is a view act: no undo step, not dirty, no drag left.
    #[test]
    fn striarulerclicksnap_click_is_no_undo_step() {
        let (mut f, l, y) = ruled();
        assert!(f.on(&SMessage::BrowserClick(l.x_of(20) as f64 - 5.0, y, 0)));
        assert_eq!(f.state.playhead, 20);
        assert_eq!((f.state.undo_depth(), f.dirty(), f.dragging().is_none()), (0, false, true));
    }
}

// ---- STRIARULERPRESSSNAP (LEDGER SR10028): a ruler press seeks the Scrub drag's snapped tick (named tail block) ----
// SR9965 owed NLE-RULER-PRESS-SNAP: a button press on the timeline ruler begins a Scrub drag and `Face::press` seeked its
// raw `origin_tick`, while the first move (`Face::hover`) and the release (`Face::release`) seek the tick the drag's own
// snap gives (`Drag::update` -> `snap_delta`'s Scrub arm, read by `Drag::scrub_tick`), so the playhead jumped on the first
// move. The press now updates its own stored drag at the press point and seeks that same tick: the playhead, the drag's
// delta and its guide agree from the press on, and the guide paints from the press as it does on the first move. Alt or
// the `snap` word off leave the drag unsnapped (delta 0): the raw origin, as before. The release re-updates at the release
// point (unchanged). Fold fact: the still-click head guard in `snap_delta` (SR9999 / its edge child) names trim, slide and
// edge kinds only; Scrub is not in it, so a still ruler press snaps, which is wanted here (a ruler press is a seek, not an
// edit). The kernel Player's `edit_press` stores its begun drag unupdated (owed NLE-RULER-PRESS-SNAP-KERNEL).

// STRIAFACEPRESS (LEDGER SR1306): this block's press fn moved into timeline_core::face (`face::press` / `face::click`, the press and click order).

#[cfg(test)]
mod striarulerpresssnap_tests {
    use super::*;

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    /// synth_fixture at 320x160 (zoom 8, no headers): the ruler targets are ticks 0, 10, 20, 25 and 35; `y` is a ruler row.
    fn ruled() -> (Face, Layout, f64) {
        let (tl, src) = synth_fixture();
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let l = f.layout();
        (f, l, l.ruler_y as f64 + 1.0)
    }

    /// A ruler press within `SNAP_PX` of a target seeks it at the press (hand-worked: x 155 is raw 19, 5 px from 20), the
    /// drag's delta and guide agree; the release keeps it; no undo step.
    #[test]
    fn striarulerpresssnap_press_seeks_snapped() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        assert_eq!(l.hit(&f.state.timeline, x, y), Hit::Ruler(19));
        assert!(f.on(&btn(true, x, y, 0)));
        assert_eq!(f.state.playhead, 20, "snapped at the press");
        assert_eq!(f.dragging().map(|d| (d.kind, d.delta, d.guide)), Some((DragKind::Scrub, 1, Some(20))));
        assert!(f.on(&btn(false, x, y, 0)));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (20, 0, false));
    }

    /// With no target in range the press seeks the raw tick (hand-worked: x 180 is raw 22, 20 px from 20 and 25).
    #[test]
    fn striarulerpresssnap_press_raw_out_of_range() {
        let (mut f, l, y) = ruled();
        assert!(f.on(&btn(true, l.x_of(22) as f64 + 4.0, y, 0)));
        assert_eq!(f.state.playhead, 22);
        assert_eq!(f.dragging().map(|d| (d.delta, d.guide)), Some((0, None)));
    }

    /// Alt, or the `snap` word off, leaves the press raw.
    #[test]
    fn striarulerpresssnap_alt_and_snap_off_raw() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        assert!(f.on(&btn(true, x, y, bandy::MOD_ALT)));
        assert_eq!(f.state.playhead, 19, "Alt: raw");
        assert_eq!(f.dragging().map(|d| d.guide), Some(None));
        f.on(&btn(false, x, y, bandy::MOD_ALT));
        assert!(f.verb("snap"));
        f.state.seek(0);
        assert!(f.on(&btn(true, x, y, 0)));
        assert_eq!(f.state.playhead, 19, "snap off: raw");
    }

    /// After a snapped press a move scrubs on to the next target and the release keeps it (hand-worked: x 196 is raw 24,
    /// 4 px from 25).
    #[test]
    fn striarulerpresssnap_move_after_press() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        f.on(&btn(true, x, y, 0));
        assert_eq!(f.state.playhead, 20);
        let x2 = l.x_of(25) as f64 - 4.0;
        assert!(f.on(&SMessage::BrowserMouseMove(x2, y, 0)));
        assert_eq!(f.state.playhead, 25);
        assert!(f.on(&btn(false, x2, y, 0)));
        assert_eq!((f.state.playhead, f.state.undo_depth()), (25, 0));
    }
}
// ---- STRIASNAPMAGNETAUDIO (LEDGER SR9989): a snapping press finds the audio onsets (named tail block) ----
// `press` (one line, in place) fills `state.magnets` through timeline_core's `view::magnets_of` over the face's peak
// tables when the press snaps (its own `view::press_nosnap` answer is off) and clears it when it does not, so a
// no-snap press scans nothing and a stale list never serves a later drag. The snap itself is timeline_core's
// (`view::snap_targets`); no word, key, button or witness field changes.

#[cfg(test)]
mod striasnapmagnetaudio_tests {
    use super::*;

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    /// NLE1's fixture; with `hit`, source A's table holds one onset at source tick 16 (bucket 64), on A1's first clip
    /// (A[13,23)@0) at tick 3.
    fn face(hit: bool) -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        if hit {
            let mut b = vec![0u8; 200];
            b[64] = 200;
            let a = f.state.timeline.tracks[1].clips[0].src;
            f.peaks.map.insert(a, Some(view::Peaks { per_sec: view::PEAKS_PER_SEC, buckets: b, chans: Vec::new(), lod: Vec::new() }));
        }
        f
    }

    /// M3: a snapping press on V1's B[0,10)@10 fills the onsets; moved 59 px left (raw 8 ticks) its in edge lands 3 px
    /// from the onset at 3 and snaps to it (delta -7, the guide at 3). An Alt press clears the field and does not snap;
    /// with no table the raw delta stands.
    #[test]
    fn striasnapmagnetaudio_face_press_fills_and_drag_snaps() {
        let mut f = face(true);
        let l = f.layout();
        let (x, y) = (l.x_of(15) as f64 + 1.0, l.row_y(0) as f64 + l.row_h as f64 / 2.0);
        let to = x - 59.0;
        f.on(&btn(true, x, y, 0));
        assert_eq!(f.state.magnets, vec![(1, 0, 3)]);
        f.on(&SMessage::BrowserMouseMove(to, y, 0));
        assert_eq!(f.dragging().map(|d| (d.kind, d.idx, d.delta, d.guide)), Some((DragKind::Move, 1, -7, Some(3))));
        f.on(&btn(false, to, y, 0));
        let mut f = face(true);
        f.state.magnets = vec![(1, 0, 3)];
        f.on(&btn(true, x, y, bandy::MOD_ALT));
        assert!(f.state.magnets.is_empty(), "a no-snap press clears the onsets");
        f.on(&SMessage::BrowserMouseMove(to, y, 0));
        assert_eq!(f.dragging().map(|d| (d.delta, d.guide)), Some((-8, None)));
        let mut f = face(false);
        f.on(&btn(true, x, y, 0));
        assert!(f.state.magnets.is_empty(), "no table: no onsets");
        f.on(&SMessage::BrowserMouseMove(to, y, 0));
        assert_eq!(f.dragging().map(|d| (d.delta, d.guide)), Some((-8, None)));
    }
}
// ---- STRIATITLEINKFIELD (LEDGER SR9976): the Ink Field button opens the entry line on the selected title's ink (named tail block) ----
// NLE-TITLE-INK-FIELD: SR9077's `title-ink` only cycles four inks; SR9029's `title-style ink=RRGGBB` already takes any ink
// through the ONE `EditorState::title_style` commit but had no field on the face. The word `title-ink-edit` (VERBS before
// `help`, stria-view's Ink Field button) opens SR9097's entry line through `Face::entry_open` holding `title-style ink=<RRGGBB> `,
// the selected title's current ink read by SR9077's `selected_title_style` and written by SR9029's `TitleStyle::words` (its
// third word, so there is one hex writer). The person edits the six digits; Return fires the unchanged `title-style` word
// through `Face::verb`, so the edit is one undo step (an unchanged ink no step; a bad hex the existing style refusal). No title
// selected: `TITLE_INK_EDIT_REFUSAL` on the message row, the entry line untouched. A view word: no commit, the document not
// dirtied. No key opens the field. NLE-TITLE-SIZE-FIELD (the same field for `size=` / `align=`) is BUILT by SR9940 below. NLE-TITLE-INK-FIELD-NOTE
// (a typed `title-style` wrote no `title style:` note; only the step words did) is BUILT by SR10000 at the file tail.



impl Face {
}

#[cfg(test)]
mod striatitleinkfield_tests {
    use super::*;

    /// The line names the ink as six upper-case hex digits after `ink=`, and `with_words` reads it back to the same ink.
    #[test]
    fn striatitleinkfield_title_ink_line() {
        let d = timeline_core::TitleStyle::DEFAULT;
        assert_eq!(title_ink_line(d), "title-style ink=FFFFFF");
        let s = timeline_core::TitleStyle { ink: [0x12, 0xAB, 0x00], ..d };
        assert_eq!(title_ink_line(s), "title-style ink=12AB00");
        let back = d.with_words(title_ink_line(s).strip_prefix("title-style ").unwrap_or(""));
        assert_eq!(back, Some(s), "the line reads back to the same style over the default");
    }

    /// The word sits before `help` (help last); on a fresh face (nothing selected) it is the refusal, the entry closed,
    /// no undo step, the document not dirtied.
    #[test]
    fn striatitleinkfield_word_before_help_refuses_without_a_title() {
        let at = VERBS.iter().position(|v| *v == "title-ink-edit").expect("a VERBS word");
        assert!(at < VERBS.len() - 1 && VERBS.last() == Some(&"help"));
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("title-ink-edit"));
        assert_eq!(face.notes.error.as_deref(), Some(TITLE_INK_EDIT_REFUSAL));
        assert_eq!((face.entry(), face.state.undo_depth(), face.dirty()), (None, 0, false));
    }
}

// ---- STRIATITLESIZEFIELD (LEDGER SR9940): the Size Field button opens the entry line on the selected title's size and alignment (named tail block) ----
// NLE-TITLE-SIZE-FIELD: SR9976's `title-ink-edit` opened the entry line on the selected title's ink only; SR9029's
// `title-style size=N align=A` already restyles a title's size and alignment through the ONE `EditorState::title_style`
// commit. The word `title-size-edit` (VERBS before `help`, stria-view's Size Field button) rides SR9976's
// `Face::title_ink_edit_word` and its one dispatch call: it opens the same entry line holding `title-style size=<n> align=<a> `,
// the values as `TitleStyle::words` writes them (its first two words, so there is one writer). Return fires the unchanged
// `title-style` word through `Face::verb`: one undo step, an unchanged style no step, a bad size or alignment the existing
// style refusal. No title selected: `TITLE_SIZE_EDIT_REFUSAL` on the message row, the entry line untouched. A view word: no
// commit, the document not dirtied. No key opens the field. NLE-TITLE-INK-FIELD-NOTE (a typed `title-style` wrote no
// `title style:` note; only the step words did) is BUILT by SR10000 at the file tail.



#[cfg(test)]
mod striatitlesizefield_tests {
    use super::*;

    /// The line names the size and the alignment after `size=` / `align=`, and `with_words` reads it back to the same style.
    #[test]
    fn striatitlesizefield_title_size_line() {
        let d = timeline_core::TitleStyle::DEFAULT;
        assert_eq!(title_size_line(d), "title-style size=10 align=centre");
        let s = timeline_core::TitleStyle { size: 25, align: timeline_core::TitleAlign::Right, ..d };
        assert_eq!(title_size_line(s), "title-style size=25 align=right");
        let back = d.with_words(title_size_line(s).strip_prefix("title-style ").unwrap_or(""));
        assert_eq!(back, Some(s), "the line reads back to the same style over the default");
    }

    /// The word sits before `help` (help last); on a fresh face (nothing selected) it is its own refusal, the entry closed,
    /// no undo step, the document not dirtied.
    #[test]
    fn striatitlesizefield_word_before_help_refuses_without_a_title() {
        let at = VERBS.iter().position(|v| *v == "title-size-edit").expect("a VERBS word");
        assert!(at < VERBS.len() - 1 && VERBS.last() == Some(&"help"));
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("title-size-edit"));
        assert_eq!(face.notes.error.as_deref(), Some(TITLE_SIZE_EDIT_REFUSAL));
        assert_eq!((face.entry(), face.state.undo_depth(), face.dirty()), (None, 0, false));
    }
}

// ---- STRIATITLEINKFIELDNOTE (LEDGER SR10000): a typed title-style writes the title style note (named tail block) ----
// NLE-TITLE-INK-FIELD-NOTE: SR9077's `Face::title_style_note` wrote `title style: <size> <align> <RRGGBB>` after an Ok title
// step word only, so a typed `title-style [<pairs>]` (and the Ink / Size Field entry line's Return, which fires that word)
// left the message row bare. Its guard line now also lets [`title_style_typed`] through; the note's one writer and its
// wording are unchanged. An unchanged style still writes the note and makes no undo step; a refusal writes none.

/// STRIATITLEINKFIELDNOTE (SR10000): `v` is the typed `title-style` word: bare, or `title-style <pairs>` (the two forms
/// timeline_core's `title_style_verb` reads).
pub fn title_style_typed(v: &str) -> bool {
    v == "title-style" || v.starts_with("title-style ")
}

#[cfg(test)]
mod striatitleinkfieldnote_tests {
    use super::*;

    /// Bare and paired `title-style` are the typed word; a longer word, a step word and `title` are not.
    #[test]
    fn striatitleinkfieldnote_title_style_typed() {
        assert!(title_style_typed("title-style"));
        assert!(title_style_typed("title-style size=20"));
        for v in ["title-styles", "title-size+", "title", "title-style-x", "title Hello"] {
            assert!(!title_style_typed(v), "{v}");
        }
    }
}

// ---- STRIASEQFACEDIALOG (LEDGER SR9961): the Seq File button opens the entry line on a seq import (named tail block) ----
// SR9122's row owed a picker behind the Seq button (NLE-SEQ-FACE-DIALOG, BUILT here). R108 allows a pane nothing
// widget-shaped, so the picker is SR9097's ONE entry line: the face word `seq-edit` (VERBS, stria-view's Seq File button)
// opens it through `entry_open` holding `seq <reel> <folder>/`. The reel is the first of `SEQ1`, `SEQ2`, ... no source
// holds (`seq_free_reel`), and the user can type over it; the folder is the document's (`doc_path`'s parent, when it has
// one), so only the file pattern is typed. No document: the line holds `seq <reel> ` and the pattern is typed whole.
// Return fires SR9122's unchanged `seq` word (its ONE commit, its refusals by name); Escape closes. A view word: the press
// commits nothing and leaves the document clean. A new word and button rather than the Seq button itself: the stria-view
// pins hold one button per VERBS word, and bare `seq` keeps printing its usage. No lock: face-thread fields.
// Owed: NLE-SEQ-FACE-DIALOG-SCAN (BUILT by STRIASEQFACEDIALOGSCAN SR10014: the press offers the folder's numbered runs),
// NLE-SEQ-FACE-DIALOG-DOCREL (with no document the typed pattern is read against the working directory).

/// STRIASEQFACEDIALOG (SR9961): the first of `SEQ1`, `SEQ2`, ... that no source of `tl` holds as its reel.
fn seq_free_reel(tl: &Timeline) -> String {
    (1u32..).map(|n| format!("SEQ{n}")).find(|r| tl.source_by_reel(r).is_none()).unwrap_or_default()
}

impl Face {
    /// STRIASEQFACEDIALOG (SR9961): the `seq-edit` word (always taken, as `Some(true)`); `None` for any other word.
    pub(super) fn seq_edit_word(&mut self, v: &str) -> Option<bool> {
        if v != "seq-edit" {
            return None;
        }
        let reel = seq_free_reel(&self.state.timeline);
        let folder = self.doc_path().and_then(std::path::Path::parent).filter(|p| !p.as_os_str().is_empty()).map(std::path::Path::to_path_buf);
        let offer = folder.as_deref().and_then(|d| self.seq_scan_offer(d, &reel)); // STRIASEQFACEDIALOGSCAN (SR10014): the folder's run to offer, read before the line is replaced (file tail)
        self.entry_open(&format!("enter seq {reel}"));
        self.entry.caret = None;
        if let Some(d) = folder {
            self.entry.insert(&format!("{}/{}", d.display(), offer.as_ref().map_or("", |o| o.0.as_str()))); // STRIASEQFACEDIALOGSCAN (SR10014): the offered run (file tail)
        }
        self.seq_offer_keep(offer.map(|o| (o.1, o.2, o.3))); // STRIASEQFACEDIALOGSCANCOUNT (SR10032): the offered run's index and counts for the entry hint, None with no offer (file tail)
        self.notes.error = None;
        Some(true)
    }
}

#[cfg(test)]
mod striaseqfacedialog_tests {
    use super::*;

    /// `seq-edit` sits immediately before `help`; over the synth fixture (reels A and B, no document) it opens the entry
    /// line holding `seq SEQ1 `, commits nothing and leaves the document clean.
    #[test]
    fn striaseqfacedialog_word_before_help_and_free_reel() {
        let n = VERBS.len();
        assert_eq!(&VERBS[n - 3..], &["seq-edit", "grade-slider", "help"]); // famtitle fold: SR9986's grade-slider composed after seq-edit
        let (tl, src) = synth_fixture();
        assert_eq!(seq_free_reel(&tl), "SEQ1");
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let depth = f.state.undo_depth();
        assert!(f.verb("seq-edit"));
        assert_eq!(f.notes.error, None);
        assert_eq!(f.entry(), Some("seq SEQ1 "));
        assert_eq!(f.state.undo_depth(), depth, "the press commits nothing");
        assert!(!f.dirty());
    }
}

