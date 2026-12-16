// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The source bin Surface's pointer roads (FACECORE 4b-iii-b, STRIAFACEBINB, LEDGER SR1310): the press (the scroll thumb's
//! grab or a row's range), the move, the release (the drag's end, else the click; Shift loads the row into the source monitor,
//! Ctrl / Cmd selects its clips), the click (the row's lay, the header's sort), the wheel, the resize, and the carry of a row up
//! onto the tracks; transcribed from stria nle_face.rs `Face::bin_input` and its closure (the host face's roads at a6e5181f2).
//!
//! CHARTER: Stria — shared-core. A child of [`super`] (the face core both Stria faces run), offered in [`super::ORDER`]'s row
//! `Bin`. Every step is an existing core call (the `view::bin_*` geometry, [`EditorState::load_source`],
//! [`EditorState::place_tracks_at_playhead`], [`EditorState::select_many`], [`super::begin_source`], [`super::drag_move`],
//! [`super::release`]); the host's file facts enter through ONE trait, [`BinFacts`]; what the outside performs comes back as
//! data ([`Binned`]): the word road, the refusal TEXT (the face's note fns), the source play memory, the move / release
//! performers.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::route::Event;
use super::{begin_source, drag_move, release, At, Input, Mods, Moved, Released, State, WHEEL_STEP};
use crate::editor::EditorState;
use crate::keys;
use crate::view::{self, DragKind};
use crate::{EditError, Kind, Mode, SourceId, Timeline};

/// STRIABINTHREE (SR9025): the bin press's drag: the thumb (`off` px below the thumb's top) or a range along `row` from `x0`
/// to `x` (moved from stria nle_face.rs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinGrab {
    Thumb { off: i64 },
    Range { row: usize, x0: i64, x: i64 },
}

/// The bin Surface's pointer state (moved from stria nle_face.rs `BinSurface`; its number and canvas stay the face's): the
/// Surface sends button events, the first shown row (STRIABINSCROLL SR939), the wheel's notch remainder in thousandths of dy,
/// and the press's live drag (STRIABINTHREE SR9025).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BinState {
    pub buttons: bool,
    pub top: usize,
    pub wheel: i64,
    pub grab: Option<BinGrab>,
}

/// The face's file facts the bin reads (the host: `nle::Sources`, its file access). A face with no bin (the kernel Player's
/// band today) is never asked: [`bin`] answers `None` for every input there before reading a fact.
pub trait BinFacts {
    /// STRIASEQBIN (SR9187): source `id`'s facts line (an image sequence reel's range / size / rate, a lost reel's `lost:
    /// <why>`), else `None` (a face with no files: always `None`).
    fn facts(&self, tl: &Timeline, id: SourceId) -> Option<String>;
    /// STRIABINLOSTRANGE (SR10019): source row `row` is a lost sequence reel the bin refuses (a face with no files: never).
    fn lost(&self, tl: &Timeline, row: usize) -> bool;
    /// STRIABINMONITOR (SR9919): source `src`'s media feeds `kind` (a face with no files: nothing).
    fn feeds(&self, src: SourceId, kind: Kind) -> bool;
}

/// What the face answers for one bin input: the bin Surface's canvas, the bin's sort / filter view, the file facts, the face's
/// facts at the tracks point (`tracks`: the tracks layout, the meter under `(x, y + th)`; the carry's drag road reads them) and
/// `th`, the tracks canvas height (the bin sits directly below the tracks: bin `(x, y)` is tracks `(x, y + th)`).
pub struct BinAt<'a> {
    pub canvas: (u32, u32),
    pub view: &'a view::BinView,
    pub src: &'a dyn BinFacts,
    pub tracks: At<'a>,
    pub th: f64,
}

/// The Shift release's load (STRIASOURCEVIEWER SR9045 / STRIABINMONITOR SR9919): nothing under the point; a lost sequence
/// row, by its unscrolled hit (the face words it `source: <reel>: lost: <why>`); loaded (the face forgets its source play
/// memory, STRIASOURCEMARKS SR9145); refused (the face words it `source: <e>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Load {
    Missed,
    Lost(usize),
    Loaded,
    Refused(EditError),
}

/// What the face performs for a bin input ([`Binned::act`]).
#[derive(Debug, Clone, PartialEq)]
pub enum BinAct {
    /// Only the pointer state moved: repaint when true.
    Taken(bool),
    /// The bin Surface was resized to `w` x `h`: the face stores its canvas (repaint).
    Canvas { w: u32, h: u32 },
    /// The face's word road answers this word (a row's lay word, the header's `bin-sort`); its answer is the repaint.
    Verb(String),
    /// Source row `row` is a lost sequence reel: refused, the face's text for that row (repaint).
    Lost(usize),
    /// An unused reel's lay was refused: the face words it `<word>: <e>` (repaint).
    LayRefused { word: String, e: EditError },
    /// STRIASOURCESELECTBIN (SR9903): row `row`'s source's clips selected (`n` clips; `None`: the source is unused, the
    /// selection kept); the face's `source-select` note (repaint).
    Picked { row: usize, n: Option<usize> },
    /// STRIABINDRAG (SR9981): the carried source drag's move, the drag road's answer: the face's ONE move performer.
    Moved(Option<Moved>),
    /// The carried source drag's release, the drag road's answer: the face's ONE release performer, then
    /// [`bin_carry_kept_marks`].
    Released(Option<Released>),
}

/// One bin input's answer. THE PERFORMER CONTRACT (the order is the host face's, `bin_input` / `bin_carry_release` at
/// a6e5181f2): the face performs `load` first (when `Some`), then `act`; for [`BinAct::Released`] it performs the release (its
/// `Drag::finish` reads the carried marks, the loaded source's) and only THEN calls [`bin_carry_kept_marks`].
#[derive(Debug, Clone, PartialEq)]
pub struct Binned {
    pub load: Option<Load>,
    pub act: BinAct,
}

fn act(a: BinAct) -> Option<Binned> {
    Some(Binned { load: None, act: a })
}

/// A message from the bin Surface (`ev.from.bin`, the input from that Surface): the carried drag first ([`carry`]); then a
/// resize sizes the canvas; a press grabs the thumb or arms a row's range; a release ends the drag, else is the click (Shift:
/// the load, Ctrl / Cmd: the select); a click from a surface that sends no buttons; the wheel scrolls the rows; a move drives
/// the drag; anything else is taken and changes nothing. `None` for every other Surface (a face with no bin: every input).
///
/// THE ONE BEHAVIOUR (no kernel bin; the host's is the core's): a row's click lays its reel through the one lay (pinned by the
/// host tests `striabinscroll_unused_reel_lays_on_its_kind_track`, `striabinthree_row_drag_lays_the_range`); a lost sequence
/// row is refused by name (`striaseqbin_lost_reel_is_named_and_refused`, `striabinlostrange_used_lost_row_range_is_refused`).
pub fn bin(ev: &Event, st: &mut State, ed: &mut EditorState, at: &BinAt) -> Option<Binned> {
    let n = ev.from.bin?;
    if ev.from.got != Some(n) {
        return None;
    }
    if let Some(b) = carry(ev, st, ed, at) {
        return Some(b);
    }
    match ev.input {
        Some(Input::Resize { w, h }) if w > 0 && h > 0 && (w, h) != at.canvas => act(BinAct::Canvas { w, h }),
        Some(Input::Press { x, y, .. }) => {
            st.bin.buttons = true;
            act(BinAct::Taken(press(st, ed, at, x, y)))
        }
        Some(Input::Release { x, y, mods }) => {
            if mods.held(keys::SHIFT) {
                let l = load(st, ed, at, x, y);
                Some(Binned { load: Some(l), act: BinAct::Taken(l != Load::Missed) })
            } else if mods.held(keys::CTRL) || mods.held(keys::META) {
                Some(select(st, ed, at, x, y))
            } else {
                Some(release_at(st, ed, at, x, y))
            }
        }
        Some(Input::Click { x, y }) if !st.bin.buttons => Some(click(st, ed, at, x, y)),
        Some(Input::Scroll { dy }) => act(BinAct::Taken(scroll(st, ed, at, dy))),
        Some(Input::Move { x, y }) => act(BinAct::Taken(moved(st, ed, at, x, y))),
        _ => act(BinAct::Taken(false)),
    }
}

/// The row under bin point `(x, y)` (the first shown row `top`, the shown order).
fn hit_in(tl: &Timeline, at: &BinAt, top: usize, x: f64, y: f64) -> Option<usize> {
    let facts = |id: SourceId| at.src.facts(tl, id);
    view::bin_hit_from_in(tl, at.canvas.0, at.canvas.1, top, x, y, Some(at.view), Some(&facts as &dyn Fn(SourceId) -> Option<String>))
}

/// STRIASEQBIN (SR9187): the lost sequence row under `(x, y)` by the unscrolled hit (`Face::bin_lost_at`'s rule); `None` for
/// any other row.
fn lost_at(tl: &Timeline, at: &BinAt, x: f64, y: f64) -> Option<usize> {
    let facts = |id: SourceId| at.src.facts(tl, id);
    let row = view::bin_hit(tl, at.canvas.0, at.canvas.1, x, y, Some(at.view), Some(&facts as &dyn Fn(SourceId) -> Option<String>))?;
    at.src.lost(tl, row).then_some(row)
}

/// STRIABINSORT (SR9214): the slots the bin's header takes on a canvas `h` tall (0 or 1; `view::bin_top` over the shown rows).
pub fn bin_slots(tl: &Timeline, h: u32, bv: &view::BinView, src: &dyn BinFacts) -> usize {
    let facts = |id: SourceId| src.facts(tl, id);
    let n = view::bin_shown(tl, Some(bv), Some(&facts as &dyn Fn(SourceId) -> Option<String>)).len();
    view::bin_top(Some(bv), n, h)
}

/// STRIABINRANGEMINMOVE (SR10150): the range bar grab `g` paints on a bin `w` wide: (row, a, b), the drag's x span sorted and
/// clamped to `view::bin_strip`, for a row drag of at least `view::BIN_RANGE_MIN` px on a row the release would lay (not lost);
/// `None` otherwise, and `None` for a span the strip clamps to no width. The painter and the move read this ONE rule.
///
/// THE ONE BEHAVIOUR (no kernel bin): pinned by the host test `striabinrangeminmove_short_move_asks_no_repaint`.
pub fn bin_bar(tl: &Timeline, w: u32, g: Option<BinGrab>, src: &dyn BinFacts) -> Option<(usize, i64, i64)> {
    let (lx, rx) = view::bin_strip(w);
    let bar = match g {
        Some(BinGrab::Range { row, x0, x }) if (x - x0).abs() >= view::BIN_RANGE_MIN && !src.lost(tl, row) => Some((row, x0.min(x).max(lx).min(rx), x0.max(x).max(lx).min(rx))),
        _ => None,
    };
    bar.filter(|&(_, a, b)| b > a)
}

/// STRIABINTHREE (SR9025): a press at `(x, y)`: in the thumb column of an overflowing bin, grab the thumb (off it: jump so it
/// centres on `y`); on a row, arm its range. True only when the first shown row moved.
fn press(st: &mut State, ed: &EditorState, at: &BinAt, x: f64, y: f64) -> bool {
    let (w, h) = at.canvas;
    let tl = &ed.timeline;
    let b = st.bin;
    let col = x >= (w as i64 - view::BIN_THUMB_W) as f64 && x < w as f64;
    let (grab, top) = match view::bin_thumb(tl, h, b.top).filter(|_| col) {
        Some((y0, y1)) => {
            let off = if (y as i64) >= y0 && (y as i64) < y1 { y as i64 - y0 } else { (y1 - y0) / 2 };
            (BinGrab::Thumb { off }, view::bin_thumb_top(tl, h, y - off as f64))
        }
        None => match hit_in(tl, at, b.top, x, y) {
            Some(row) => (BinGrab::Range { row, x0: x as i64, x: x as i64 }, b.top),
            None => return false,
        },
    };
    let moved = top != view::bin_clamp(tl, h, b.top);
    st.bin.grab = Some(grab);
    st.bin.top = top;
    moved
}

/// STRIABINTHREE (SR9025): a move: the thumb drag sets the first shown row, the range drag its end x. True when the first shown
/// row changed, or a range move changed the bar it paints ([`bin_bar`]; STRIABINLOSTRANGEMOVE SR10110, SR10150).
fn moved(st: &mut State, ed: &EditorState, at: &BinAt, x: f64, y: f64) -> bool {
    let Some(g) = st.bin.grab else { return false };
    let h = at.canvas.1;
    let tl = &ed.timeline;
    let (grab, top) = match g {
        BinGrab::Thumb { off } => (g, view::bin_thumb_top(tl, h, y - off as f64)),
        BinGrab::Range { row, x0, .. } => (BinGrab::Range { row, x0, x: x as i64 }, st.bin.top),
    };
    let changed = top != view::bin_clamp(tl, h, st.bin.top) || grab != g;
    let changed = changed && (matches!(grab, BinGrab::Thumb { .. }) || bin_bar(tl, at.canvas.0, Some(g), at.src) != bin_bar(tl, at.canvas.0, Some(grab), at.src));
    st.bin.grab = Some(grab);
    st.bin.top = top;
    changed
}

/// STRIABINTHREE (SR9025): the release: the drag ends. A thumb drag lays nothing (repaint: the grab's paint goes); a range drag
/// of at least `view::BIN_RANGE_MIN` px lays its row's range (a lost row refused first, STRIABINLOSTRANGE SR10019); anything
/// else is the click at `(x, y)`.
fn release_at(st: &mut State, ed: &mut EditorState, at: &BinAt, x: f64, y: f64) -> Binned {
    let g = st.bin.grab.take();
    match g {
        Some(BinGrab::Thumb { .. }) => Binned { load: None, act: BinAct::Taken(true) },
        Some(BinGrab::Range { row, x0, .. }) if (x as i64 - x0).abs() >= view::BIN_RANGE_MIN => match view::bin_range(&ed.timeline, at.canvas.0, row, x0 as f64, x) {
            Some(range) => lost_lay(ed, at, row, Some(range)),
            None => click(st, ed, at, x, y),
        },
        _ => click(st, ed, at, x, y),
    }
}

/// STRIABINLOSTRANGE (SR10019): row `i`'s range through [`lay`], a lost sequence row refused first.
fn lost_lay(ed: &mut EditorState, at: &BinAt, i: usize, range: Option<(i64, i64)>) -> Binned {
    if at.src.lost(&ed.timeline, i) {
        return Binned { load: None, act: BinAct::Lost(i) };
    }
    lay(ed, at, i, range)
}

/// THE bin lay: source row `i`'s range (`None`: the whole reel) — an unused reel on the first track of every kind its media
/// feeds ([`unused`]), else the word `view::bin_range_word` through the face's word road. One commit either way.
fn lay(ed: &mut EditorState, at: &BinAt, i: usize, range: Option<(i64, i64)>) -> Binned {
    let a = match unused(ed, at, i, range) {
        Some(a) => a,
        None => match view::bin_range_word(&ed.timeline, i, range) {
            Some(word) => BinAct::Verb(word),
            None => BinAct::Taken(false),
        },
    };
    Binned { load: None, act: a }
}

/// STRIABINSCROLL (SR939) / STRIABINMORE (SR976): bin row `i` whose reel sits on no track, laid at the playhead on the first
/// track of each kind its media feeds in ONE commit (`Taken(true)`; refused: `LayRefused`). `None` for a reel on a track or one
/// that feeds no kind (the word road decides).
fn unused(ed: &mut EditorState, at: &BinAt, i: usize, range: Option<(i64, i64)>) -> Option<BinAct> {
    let tl = &ed.timeline;
    let r = view::bin_rows(tl).into_iter().nth(i)?;
    if r.kind != view::BinKind::Unused {
        return None;
    }
    let held: Vec<Kind> = [Kind::Video, Kind::Audio].into_iter().filter(|k| at.src.feeds(r.src, *k)).collect();
    if held.is_empty() {
        return None;
    }
    let word = view::bin_range_word(tl, i, range)?;
    let tracks: Vec<usize> = held.iter().filter_map(|k| tl.tracks.iter().position(|t| t.kind == *k)).collect();
    let res = ed.place_tracks_at_playhead(&tracks, r.src, range.map_or(0, |p| p.0), range.map_or(r.duration, |p| p.1), Mode::Insert);
    Some(match res {
        Err(e) => BinAct::LayRefused { word, e },
        Ok(()) => BinAct::Taken(true),
    })
}

/// STRIAPROJECTBIN (SR885): a click at `(x, y)`: the row's lay ([`lay`]), a lost sequence row refused (STRIASEQBIN SR9187);
/// under the rows the header's slot sorts (`bin-sort`, STRIABINSORTMORE SR9240); anywhere else nothing.
fn click(st: &mut State, ed: &mut EditorState, at: &BinAt, x: f64, y: f64) -> Binned {
    let tl = &ed.timeline;
    let Some(i) = hit_in(tl, at, st.bin.top, x, y) else {
        let header = view::bin_header_hit(at.canvas.0, at.canvas.1, x, y, bin_slots(tl, at.canvas.1, at.view, at.src));
        return Binned { load: None, act: if header { BinAct::Verb("bin-sort".to_string()) } else { BinAct::Taken(false) } };
    };
    if let Some(r) = lost_at(tl, at, x, y) {
        return Binned { load: None, act: BinAct::Lost(r) };
    }
    lay(ed, at, i, None)
}

/// STRIASOURCEVIEWER (SR9045) / STRIABINMONITOR (SR9919): the Shift release at `(x, y)`: that row's reel loaded into the source
/// monitor (the kinds its media feeds); a lost sequence row refused, nothing loaded.
///
/// THE ONE BEHAVIOUR (no kernel bin): pinned by the host tests `striabinmonitor_shift_release`,
/// `striabinmonitor_shift_load_refuses_a_lost_row`.
fn load(st: &State, ed: &mut EditorState, at: &BinAt, x: f64, y: f64) -> Load {
    let tl = &ed.timeline;
    let Some(i) = hit_in(tl, at, st.bin.top, x, y) else { return Load::Missed };
    if let Some(r) = lost_at(tl, at, x, y) {
        return Load::Lost(r);
    }
    let Some(src) = tl.sources.get(i).map(|s| s.id) else { return Load::Missed };
    let kinds: Vec<Kind> = [Kind::Video, Kind::Audio].into_iter().filter(|k| at.src.feeds(src, *k)).collect();
    match ed.load_source(src, &kinds) {
        Ok(()) => Load::Loaded,
        Err(e) => Load::Refused(e),
    }
}

/// STRIASOURCESELECTBIN (SR9903): the Ctrl / Cmd release at `(x, y)`: the drag dropped, every clip of that row's source
/// selected ([`select_source`], by the row's own id, the stored source order); nothing under the last row.
fn select(st: &mut State, ed: &mut EditorState, at: &BinAt, x: f64, y: f64) -> Binned {
    st.bin.grab = None;
    let tl = &ed.timeline;
    let Some(i) = view::bin_hit_from(tl, at.canvas.0, at.canvas.1, st.bin.top, x, y) else { return Binned { load: None, act: BinAct::Taken(false) } };
    let Some(id) = tl.sources.get(i).map(|s| s.id) else { return Binned { load: None, act: BinAct::Taken(false) } };
    Binned { load: None, act: BinAct::Picked { row: i, n: select_source(ed, id) } }
}

/// STRIASOURCESELECTBINID (SR10137): THE pick by id: every clip of source `id` selected (not additive), their count; `None`
/// when no clip plays it (the selection kept). The `source-select` word and the bin's Ctrl / Cmd release both pick here.
///
/// THE ONE BEHAVIOUR (no kernel bin): pinned by the host test `striasourceselectbin_ctrl_release_selects_the_rows_source`.
pub fn select_source(ed: &mut EditorState, id: SourceId) -> Option<usize> {
    let tl = &ed.timeline;
    let (t, i) = tl.tracks.iter().enumerate().find_map(|(t, tr)| tr.clips.iter().position(|c| c.src == id).map(|i| (t, i)))?;
    let picks = tl.uses_of(t, i, true);
    let n = picks.len();
    ed.select_many(&picks, false);
    Some(n)
}

/// STRIABINSCROLL (SR939): the wheel: `dy` accumulates (thousandths, the remainder kept) and each whole [`WHEEL_STEP`] moves
/// the first shown row by one, clamped to the list; true only when the row moved.
fn scroll(st: &mut State, ed: &EditorState, at: &BinAt, dy: f64) -> bool {
    let tl = &ed.timeline;
    let h = at.canvas.1;
    let step = (WHEEL_STEP * 1000.0) as i64;
    let acc = st.bin.wheel + (dy * 1000.0) as i64;
    let notches = acc / step;
    let top = view::bin_clamp(tl, h, (st.bin.top as i64 + notches).max(0) as usize);
    let moved = top != view::bin_clamp(tl, h, st.bin.top);
    st.bin.top = top;
    st.bin.wheel = acc - notches * step;
    moved
}

/// STRIABINDRAG (SR9981): the carried drag: while a source drag lives, a move is the drag road's move and the release its
/// release, in tracks pixels; a move above the bin with a row armed begins the carry ([`carry_begin`]). `None` otherwise.
fn carry(ev: &Event, st: &mut State, ed: &mut EditorState, at: &BinAt) -> Option<Binned> {
    let th = at.th;
    let live = st.drag.is_some_and(|d| d.kind == DragKind::Source);
    match ev.input? {
        Input::Move { x, y } if live => act(BinAct::Moved(drag_move(&Input::Move { x, y: y + th }, st, ed, at.tracks.layout))),
        Input::Release { x, y, mods } if live => act(BinAct::Released(release(&Input::Release { x, y: y + th, mods }, st, ed, &at.tracks))),
        Input::Move { x, y } if y < 0.0 => carry_begin(st, ed, at, x, y),
        _ => None,
    }
}

/// STRIABINDRAG (SR9981): the carry at bin point `(x, y)` (above the bin): the armed row's reel loaded through [`load`] and
/// marked with the bin's range when ranged, else its kept marks (STRIABINDRAGKEPTMARKS SR10006), then the source drag begun at
/// the tracks point (Insert, as the bin click's) and moved there. `None` with no row armed; a load that did not load the row's
/// reel ends the row's drag (`Taken(true)`, the load's refusal performed); a refused begin falls to the move arm as the host's
/// did (`Taken(false)`: the grab is gone).
///
/// THE ONE BEHAVIOUR (no kernel bin): pinned by the host test `striabindrag_row_carried_onto_v1_inserts_the_reel`.
fn carry_begin(st: &mut State, ed: &mut EditorState, at: &BinAt, x: f64, y: f64) -> Option<Binned> {
    let Some(BinGrab::Range { row, x0, .. }) = st.bin.grab else { return None };
    let tl = &ed.timeline;
    let src = tl.sources.get(row).map(|r| r.id)?;
    let ranged = (x as i64 - x0).abs() >= view::BIN_RANGE_MIN;
    let range = if ranged { view::bin_range(tl, at.canvas.0, row, x0 as f64, x) } else { None };
    let y_row = view::bin_point(row).1 - view::bin_offset(view::bin_clamp(tl, at.canvas.1, st.bin.top)) as f64;
    st.bin.grab = None;
    let l = load(st, ed, at, x0 as f64, y_row);
    if ed.source.as_ref().map(|m| m.src) != Some(src) {
        return Some(Binned { load: Some(l), act: BinAct::Taken(true) });
    }
    if let Some(m) = ed.source.as_mut() {
        m.marks = range.map_or(m.marks, |(a, z)| (Some(a), Some(z)));
    }
    if !begin_source(st, ed, at.tracks.layout, x, y + at.th, Mods::Known(keys::SHIFT)) {
        return Some(Binned { load: Some(l), act: BinAct::Taken(moved(st, ed, at, x, y)) });
    }
    st.bin_carried = true;
    let m = drag_move(&Input::Move { x, y: y + at.th }, st, ed, at.tracks.layout);
    Some(Binned { load: Some(l), act: BinAct::Moved(m) })
}

/// STRIABINDRAGRANGEMARKS (SR10020): the loaded monitor's marks set to its reel's kept marks (none kept: none); the carry is
/// over. Writes nothing on the document. The face calls it after performing a carried [`BinAct::Released`].
pub fn bin_carry_kept_marks(st: &mut State, ed: &mut EditorState) {
    let src = ed.source.as_ref().map(|m| m.src);
    let kept = src.map(|s| ed.timeline.source(s).map_or((None, None), |t| t.marks));
    if let (Some(m), Some(k)) = (ed.source.as_mut(), kept) {
        m.marks = k;
    }
    st.bin_carried = false;
}

/// STRIABINDRAGCANCELMARKS (SR10039): Escape's share for a live bin carry: the monitor back to the reel's kept marks
/// ([`bin_carry_kept_marks`]); true when a bin carry was live. Takes no drag and writes nothing on the document.
pub fn bin_carry_cancel(st: &mut State, ed: &mut EditorState) -> bool {
    let carry = st.bin_carried && st.drag.is_some_and(|d| d.kind == DragKind::Source);
    if carry {
        bin_carry_kept_marks(st, ed);
    }
    carry
}

// ---- STRIAFACEBINB (LEDGER SR1310): the bin roads' tests, the host face's own tests mirrored with their numbers (named tail
// block) ----
#[cfg(test)]
mod facebin_tests {
    use super::super::facepress_tests::fixture;
    use super::super::route::{dispatch, Road, Surfaces};
    use super::super::ReleaseArm;
    use super::*;
    use crate::view::{Layout, Role};
    use crate::Clip;
    use alloc::vec;

    struct NoPeaks;
    impl view::PeakSource for NoPeaks {
        fn peaks(&self, _src: SourceId) -> Option<&view::Peaks> {
            None
        }
        fn gain_q16(&self, _cdb: i32) -> i64 {
            1 << 16
        }
    }

    /// The host's synth sources: no facts, nothing lost, each reel feeds video and audio; `lost` marks one row lost and
    /// `feeds_none` feeds nothing.
    struct Files {
        lost: Option<usize>,
        feeds: bool,
    }
    impl BinFacts for Files {
        fn facts(&self, _tl: &Timeline, _id: SourceId) -> Option<String> {
            None
        }
        fn lost(&self, _tl: &Timeline, row: usize) -> bool {
            self.lost == Some(row)
        }
        fn feeds(&self, _src: SourceId, _kind: Kind) -> bool {
            self.feeds
        }
    }
    const SYNTH: Files = Files { lost: None, feeds: true };

    /// The host's split face (preview 0, tracks 1) with the bin on Surface 2 (`on_surfaces(0, 1).with_bin(2)`), its canvas
    /// `canvas` (the host's `with_bin`: the tracks' width, one row per source).
    struct Face {
        st: State,
        ed: EditorState,
        canvas: (u32, u32),
    }

    impl Face {
        fn new(tl: Timeline) -> Face {
            let rows = tl.sources.len().max(1) as u32;
            Face { st: State::default(), ed: EditorState::new(tl), canvas: (320, view::BIN_ROW_H * rows) }
        }
        /// The tracks canvas height (`Face::canvas.1` once split: 160 less the preview band).
        fn th(&self) -> u32 {
            160 - Layout::of(320, 160, &self.ed).preview_h.max(1)
        }
        /// The host's `Face::layout()` (the tracks Surface).
        fn layout(&self) -> Layout {
            Layout::of_role(Role::Tracks, 320, self.th(), &self.ed)
        }
        fn from(&self, got: u32) -> Surfaces {
            Surfaces { got: Some(got), face: Some(1), preview: Some(0), tracks: Some(1), bin: Some(2) }
        }
        /// One input from Surface `got` through the core's `bin` with the facts `files`.
        fn bin_with(&mut self, input: Input, got: u32, files: &Files) -> Option<Binned> {
            let ev = Event { input: Some(input), from: self.from(got) };
            let p = NoPeaks;
            let bv = view::BinView::default();
            let at = BinAt { canvas: self.canvas, view: &bv, src: files, tracks: At { layout: self.layout(), peaks: &p, split: true, meter: None }, th: self.th() as f64 };
            bin(&ev, &mut self.st, &mut self.ed, &at)
        }
        fn on(&mut self, input: Input) -> Option<Binned> {
            self.bin_with(input, 2, &SYNTH)
        }
        /// THE PERFORMER CONTRACT, as the host's `bin_input` performs it: the load first, then the act; a carried release's
        /// `Drag::finish` (the host's ONE `finish_drag`), and only THEN the kept marks. Returns the act.
        fn perform(&mut self, b: Binned) -> BinAct {
            if let Some(Load::Loaded) = b.load {
                // the host forgets its source play memory here (HOST-ENGINE): nothing in the core
            }
            if let BinAct::Released(Some(r)) = &b.act {
                if let ReleaseArm::Commit(d) = r.arm {
                    d.finish(&mut self.ed).unwrap();
                }
                bin_carry_kept_marks(&mut self.st, &mut self.ed);
            }
            b.act
        }
    }

    fn press(x: f64, y: f64) -> Input<'static> {
        Input::Press { x, y, mods: Mods::Known(0) }
    }
    fn up(x: f64, y: f64, m: u8) -> Input<'static> {
        Input::Release { x, y, mods: Mods::Known(m) }
    }

    /// `tl` with B `a..z` inserted at tick `at` on V1 and A1, linked (the host test's `laid`).
    fn laid(tl: &Timeline, a: i64, z: i64, at: i64) -> Timeline {
        let c = Clip::new(SourceId(1), a, z, at);
        tl.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c)
    }

    /// The host test `striabindrag_row_carried_onto_v1_inserts_the_reel`, its numbers, through the performer contract: row B
    /// pressed and moved straight up onto V1 at tick 10: a live source drag on V1, B loaded with no marks, the grab gone,
    /// nothing committed; the release inserts B 0..50 at 10 on V1 and A1 in ONE undo step; the kept marks come back after.
    #[test]
    fn facebin_carry_as_host() {
        let mut f = Face::new(fixture());
        let tl0 = f.ed.timeline.clone();
        let th = f.th() as f64;
        let (x, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        assert_eq!(f.on(press(x, yb)).map(|b| b.act), Some(BinAct::Taken(false)));
        let b = f.on(Input::Move { x, y: yt - th }).unwrap();
        assert_eq!(b.load, Some(Load::Loaded));
        assert!(matches!(b.act, BinAct::Moved(Some(_))), "{b:?}");
        assert_eq!(f.st.drag.map(|d| (d.kind, d.to_track)), Some((DragKind::Source, 0)));
        assert_eq!(f.ed.source.as_ref().map(|m| (m.src, m.marks)), Some((SourceId(1), (None, None))));
        assert_eq!((f.st.bin.grab, f.st.bin_carried), (None, true), "the range bar goes; a carry");
        assert_eq!((&f.ed.timeline, f.ed.undo_depth()), (&tl0, 0));
        let b = f.on(up(x, yt - th, 0)).unwrap();
        assert!(matches!(&b.act, BinAct::Released(Some(r)) if matches!(r.arm, ReleaseArm::Commit(_))), "{b:?}");
        f.perform(b);
        assert_eq!(f.ed.timeline, laid(&tl0, 0, 50, 10));
        assert_eq!((f.ed.undo_depth(), f.st.drag.is_none(), f.st.bin_carried), (1, true, false));
    }

    /// The host test `striabindrag_ranged_row_carries_its_range`: a drag along row B from 20 to 168 (0..25), then up onto V1
    /// at tick 10: the carried marks are the range; the release lays B 0..25 at 10.
    #[test]
    fn facebin_ranged_carry_as_host() {
        let mut f = Face::new(fixture());
        let tl0 = f.ed.timeline.clone();
        let th = f.th() as f64;
        let (_, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        assert_eq!(view::bin_range(&f.ed.timeline, f.canvas.0, 1, 20.0, 168.0), Some((0, 25)));
        f.on(press(20.0, yb));
        f.on(Input::Move { x: 168.0, y: yb });
        assert!(matches!(f.on(Input::Move { x: 168.0, y: yt - th }).map(|b| b.act), Some(BinAct::Moved(Some(_)))));
        assert_eq!(f.ed.source.as_ref().map(|m| m.marks), Some((Some(0), Some(25))));
        let (x, _) = f.layout().point(0, 10);
        f.on(Input::Move { x, y: yt - th });
        let b = f.on(up(x, yt - th, 0)).unwrap();
        f.perform(b);
        assert_eq!(f.ed.timeline, laid(&tl0, 0, 25, 10));
        assert_eq!(f.ed.undo_depth(), 1);
        assert_eq!(f.ed.source.as_ref().map(|m| m.marks), Some((None, None)), "the reel's kept marks (none) back after the release");
    }

    /// The host tests `striabinscroll_wheel_scrolls_rows_and_clamps` and `striabinthree_thumb_drag_scrolls_and_lays_nothing`:
    /// every row fits: the wheel moves nothing; a one-row canvas: half a notch is no step, the second half moves to row 1, the
    /// list clamps; a press on the thumb keeps the row, a move down scrolls by `bin_thumb_top`, the release lays nothing.
    #[test]
    fn facebin_thumb_and_wheel_as_host() {
        let mut f = Face::new(fixture());
        assert_eq!(f.on(Input::Scroll { dy: WHEEL_STEP }).map(|b| b.act), Some(BinAct::Taken(false)), "every row fits");
        assert_eq!(f.on(Input::Resize { w: 320, h: view::BIN_ROW_H }).map(|b| b.act), Some(BinAct::Canvas { w: 320, h: view::BIN_ROW_H }));
        f.canvas = (320, view::BIN_ROW_H); // the face stores it
        assert_eq!(f.on(Input::Scroll { dy: WHEEL_STEP / 2.0 }).map(|b| b.act), Some(BinAct::Taken(false)), "half a notch");
        assert_eq!(f.on(Input::Scroll { dy: WHEEL_STEP / 2.0 }).map(|b| b.act), Some(BinAct::Taken(true)));
        assert_eq!(f.st.bin.top, 1);
        assert_eq!(f.on(Input::Scroll { dy: WHEEL_STEP }).map(|b| b.act), Some(BinAct::Taken(false)), "clamped to the list");
        assert_eq!(f.on(Input::Scroll { dy: -WHEEL_STEP }).map(|b| b.act), Some(BinAct::Taken(true)));
        assert_eq!(f.st.bin.top, 0);
        let tl0 = f.ed.timeline.clone();
        let h = view::BIN_ROW_H;
        let (y0, _) = view::bin_thumb(&f.ed.timeline, h, 0).unwrap();
        f.on(press(319.0, y0 as f64 + 1.0));
        assert_eq!(f.st.bin.top, 0, "a press on the thumb itself does not move it");
        assert_eq!(f.on(Input::Move { x: 319.0, y: y0 as f64 + 13.0 }).map(|b| b.act), Some(BinAct::Taken(true)));
        let want = view::bin_thumb_top(&f.ed.timeline, h, y0 as f64 + 12.0);
        assert_eq!(f.st.bin.top, want);
        assert!(want > 0);
        assert_eq!(f.on(up(319.0, y0 as f64 + 13.0, 0)).map(|b| b.act), Some(BinAct::Taken(true)));
        assert_eq!((&f.ed.timeline, f.ed.undo_depth()), (&tl0, 0), "the thumb lays nothing");
        assert_eq!(f.on(Input::Move { x: 319.0, y: 2.0 }).map(|b| b.act), Some(BinAct::Taken(false)), "no grab after the release");
    }

    /// The release's modifiers (STRIASOURCEVIEWER SR9045, STRIASOURCESELECTBIN SR9903; the host tests
    /// `striabinmonitor_shift_release`, `striasourceselectbin_ctrl_release_selects_the_rows_source`): Shift loads row B into the
    /// monitor; Ctrl and Meta select B's clips (2); none is the click's lay (B's word); `Unknown` is the click (A1).
    #[test]
    fn facebin_release_mods() {
        let (x, y) = view::bin_point(1);
        let run = |m: Option<u8>| {
            let mut f = Face::new(fixture());
            let input = match m {
                Some(m) => up(x, y, m),
                None => Input::Release { x, y, mods: Mods::Unknown },
            };
            let b = f.on(input).unwrap();
            (b, f.st, f.ed)
        };
        let (b, _, ed) = run(Some(keys::SHIFT));
        assert_eq!(b, Binned { load: Some(Load::Loaded), act: BinAct::Taken(true) });
        assert_eq!(ed.source.as_ref().map(|m| m.src), Some(SourceId(1)));
        for m in [keys::CTRL, keys::META] {
            let (b, _, ed) = run(Some(m));
            assert_eq!(b.act, BinAct::Picked { row: 1, n: Some(2) });
            assert_eq!(ed.selection.map(|s| ed.timeline.tracks[s.0].clips[s.1].src), Some(SourceId(1)));
        }
        let plain = run(Some(0));
        assert!(matches!(&plain.0.act, BinAct::Verb(w) if w.contains('B')), "{:?}", plain.0);
        assert_eq!(run(None), plain, "Unknown holds neither modifier: the click");
    }

    /// The lost row (STRIASEQBIN SR9187, STRIABINLOSTRANGE SR10019) and the unused reel (STRIABINSCROLL SR939): a click, a Shift
    /// load and a row range on a lost row are refused by row, the bar paints nothing there; a reel on no track is laid at the
    /// playhead on V1 and A1 in one commit; one that feeds nothing goes to the word road; a refused unused lay is data.
    #[test]
    fn facebin_lost_and_unused() {
        let lost = Files { lost: Some(1), feeds: true };
        let (x, y) = view::bin_point(1);
        let mut f = Face::new(fixture());
        assert_eq!(f.bin_with(Input::Click { x, y }, 2, &lost).map(|b| b.act), Some(BinAct::Lost(1)));
        assert_eq!(f.bin_with(up(x, y, keys::SHIFT), 2, &lost).map(|b| b.load), Some(Some(Load::Lost(1))));
        assert!(f.ed.source.is_none(), "nothing loaded");
        f.bin_with(press(20.0, y), 2, &lost);
        assert_eq!(bin_bar(&f.ed.timeline, f.canvas.0, f.st.bin.grab.map(|g| match g { BinGrab::Range { row, x0, .. } => BinGrab::Range { row, x0, x: 168 }, g => g }), &lost), None);
        f.bin_with(Input::Move { x: 168.0, y }, 2, &lost);
        assert_eq!(f.bin_with(up(168.0, y, 0), 2, &lost).map(|b| b.act), Some(BinAct::Lost(1)));
        assert_eq!(f.ed.undo_depth(), 0);
        let mut tl = fixture();
        tl.add_source("C", 30);
        let mut f = Face::new(tl.clone());
        f.ed.seek(15);
        let (x, y) = view::bin_point(2);
        assert_eq!(f.on(Input::Click { x, y }).map(|b| b.act), Some(BinAct::Taken(true)));
        assert_eq!(f.ed.undo_depth(), 1, "one commit");
        assert!(f.ed.timeline.tracks.iter().all(|t| t.clips.iter().any(|c| c.src == SourceId(2))), "on V1 and A1");
        let mut g = Face::new(tl);
        let none = Files { lost: None, feeds: false };
        assert!(matches!(g.bin_with(Input::Click { x, y }, 2, &none).map(|b| b.act), Some(BinAct::Verb(_))), "feeds nothing: the word road");
    }

    /// The seam: only the bin Surface's inputs are taken; a resize to the same canvas, an input-less message and a click while
    /// buttons are sent are taken and change nothing.
    #[test]
    fn facebin_input_seam() {
        let mut f = Face::new(fixture());
        for got in [0, 1, 7] {
            assert_eq!(f.bin_with(press(5.0, 5.0), got, &SYNTH), None, "Surface {got}");
        }
        let c = f.canvas;
        assert_eq!(f.on(Input::Resize { w: c.0, h: c.1 }).map(|b| b.act), Some(BinAct::Taken(false)));
        let ev = Event { input: None, from: f.from(2) };
        let p = NoPeaks;
        let bv = view::BinView::default();
        let at = BinAt { canvas: f.canvas, view: &bv, src: &SYNTH, tracks: At { layout: f.layout(), peaks: &p, split: true, meter: None }, th: f.th() as f64 };
        assert_eq!(bin(&ev, &mut f.st, &mut f.ed, &at).map(|b| b.act), Some(BinAct::Taken(false)));
        f.st.bin.buttons = true;
        let st0 = f.st;
        assert_eq!(f.on(Input::Click { x: 20.0, y: 5.0 }).map(|b| b.act), Some(BinAct::Taken(false)));
        assert_eq!(f.st, st0);
        assert!(!bin_carry_cancel(&mut f.st, &mut f.ed), "no carry live");
    }

    /// Condition (c), SR1310's MEASURE: a face with no bin (the kernel Player's band: `Surfaces::default()`, no files) answers
    /// `None` at the Bin row for every input, leaves the states as they were, and `dispatch` over its answers reaches the same
    /// rows as a face that declines the row outright: the band's roads are unchanged.
    #[test]
    fn facebin_absent_face_answers_none() {
        let empty = Files { lost: None, feeds: false };
        let ed0 = EditorState::new(fixture());
        for got in [None, Some(0), Some(2)] {
            for input in [Some(press(20.0, 5.0)), Some(up(20.0, 5.0, keys::SHIFT)), Some(Input::Move { x: 20.0, y: -5.0 }), Some(Input::Click { x: 20.0, y: 5.0 }), Some(Input::Scroll { dy: 3.0 }), Some(Input::Resize { w: 9, h: 9 }), None] {
                let ev = Event { input, from: Surfaces { got, ..Surfaces::default() } };
                let (mut st, mut ed) = (State::default(), ed0.clone());
                let p = NoPeaks;
                let bv = view::BinView::default();
                let at = BinAt { canvas: (0, 0), view: &bv, src: &empty, tracks: At { layout: Layout::of(320, 160, &ed0), peaks: &p, split: false, meter: None }, th: 0.0 };
                let mut rows = vec![];
                let r = dispatch(&ev, |road| {
                    rows.push(road);
                    match road {
                        Road::Bin => bin(&ev, &mut st, &mut ed, &at).map(|_| true),
                        Road::Band => Some(false),
                        _ => None,
                    }
                });
                let mut declined = vec![];
                let r2 = dispatch(&ev, |road| {
                    declined.push(road);
                    (road == Road::Band).then_some(false)
                });
                assert_eq!((r, &rows), (r2, &declined), "{ev:?}");
                assert_eq!((st, &ed), (State::default(), &ed0), "{ev:?}");
            }
        }
    }
}
