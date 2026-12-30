// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor face's DRAG road (FACECORE 4b-ii, STRIAFACEDRAG, LEDGER SR1308): the pointer move, the button release and the
//! wheel, transcribed from stria nle_face.rs `Face::hover` / `Face::release` / `Face::scroll` / `Face::zoom_at` (the host
//! face's order at f29e69c2a, with their region fns).
//!
//! CHARTER: Stria — shared-core. A child of [`super`] (the face core both Stria faces run): [`drag_move`], [`release`] and
//! [`scroll`] read and write the face's ONE [`State`] beside the editor's [`EditorState`]; every step is an existing
//! [`crate::view`] / [`crate::editor`] call; what the outside must perform comes back as data ([`Moved`], [`Released`],
//! [`Effect::Scrub`]). The message-row text, the sound and the meters stay the face's (4c, the engine, 4e).

use alloc::string::String;

use super::{click, At, Clicked, Effect, Input, State};
use crate::editor::EditorState;
use crate::view::{self, Drag, DragKind, Hit, Layout};
use crate::{Clip, EditError, Grade};

/// The wheel travel of one zoom step (a notch; up zooms in; moved from stria nle_face.rs).
pub const WHEEL_STEP: f64 = 3.0;

/// STRIAINFOREELHOVERDELAY (SR789): the face ticks a hover must stand before its line shows: one tick is one timeline
/// frame (the face's clock), so 8 is 320 ms at 25 fps, 333 ms at 24, 267 ms at 30 (moved from stria nle_face.rs).
pub const HOVER_DWELL: u16 = 8;

/// What a pointer move did ([`drag_move`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Moved {
    /// A track header is held: the drop target (held, target) before and after this move (the face words the live note
    /// and repaints when they differ).
    Header { was: Option<(usize, usize)>, now: Option<(usize, usize)> },
    /// A live grade slider drag followed the pointer's x: the grade reached when it changed (`None`: unchanged).
    Grade(Option<Grade>),
    /// No drag: the pointer moved; `true` when a dwelt hover ended (its line was showing).
    Hover(bool),
    /// The live drag followed the pointer: `changed` (repaint, and the face's live line), `scrub` the playhead before a
    /// scrub step that moved it (every scrub step seeks its tick; a step inside the same tick answers `None`).
    Drag { changed: bool, scrub: Option<i64> },
}

impl Moved {
    /// A tick-changing scrub step sounds its frame.
    pub fn effect(&self) -> Option<Effect> {
        match *self {
            Moved::Drag { scrub: Some(p), .. } => Some(Effect::Scrub(p)),
            _ => None,
        }
    }
}

/// A pointer move (the host face's `hover`'s order): a held track header, a live grade slider drag, no drag (the hovered
/// clip), the live drag. `None`: not a move.
///
/// THE ONE BEHAVIOUR (seat, SR1308): a scrub seeks and sounds on every move that changes the tick (`Moved::Drag`'s
/// `scrub`, [`Moved::effect`]; pinned by the host test `striaaudioscrub_step_is_one_render`). A face repaints the band
/// when this answers a change (`Header` targets that differ, `Grade(Some)`, `Hover(true)`, `Drag { changed: true }`), not
/// on every motion (the kernel Player's per-motion repaint is retired by the seat's ruling); the live drag line is the
/// face's text (4c).
pub fn drag_move(input: &Input, st: &mut State, ed: &mut EditorState, l: Layout) -> Option<Moved> {
    let Input::Move { x, y } = *input else { return None };
    if st.track_grab.is_some() { // STRIATRACKORDERDRAGPAINT (SR10021): a held header's move words the drop
        let was = track_drop(st, ed, &l);
        st.pointer = Some((x, y));
        return Some(Moved::Header { was, now: track_drop(st, ed, &l) });
    }
    if let Some(d) = st.grade_slider.drag.as_mut() { // STRIAGRADESLIDER (SR9986): the slider follows the pointer's x
        let before = d.grade();
        d.update(x);
        let g = d.grade();
        return Some(Moved::Grade((g != before).then_some(g)));
    }
    let was = hovered_clip(st, ed, &l); // STRIAINFOREELHOVER (SR762): no drag: the message follows the clip under the pointer
    st.pointer = Some((x, y));
    let Some(d) = st.drag.as_mut() else { return Some(Moved::Hover(hover_moved(st, ed, &l, was))) };
    let before = (d.delta, d.to_track, d.at, d.guide);
    d.update(ed, x, y);
    let changed = match d.kind {
        DragKind::Marquee | DragKind::GainEnv | DragKind::PanPoint | DragKind::OpacityKey => d.at != before.2, // STRIAGAINENVDRAG (SR9082) / STRIAPANDRAGPT (SR9112) / STRIAOPACITYDRAGPT (SR9113): a point drag repaints on the pointer
        _ => (d.delta, d.to_track, d.guide) != (before.0, before.1, before.3),
    };
    let scrub = d.scrub_tick().and_then(|t| { // STRIAKSCRUB (SR9060): the scrub step's tick is `Drag::scrub_tick`, seeked on every step
        let p = ed.playhead;
        ed.seek(t);
        (ed.playhead != p).then_some(p) // the host's `scrub_burst(p)` sounds nothing when the playhead stayed on `p`
    });
    Some(Moved::Drag { changed, scrub })
}

/// What a release did ([`release`]): `quiet` says the face's live note goes first (a header was held, a slider drag or a
/// drag ended), then the arm.
#[derive(Debug, Clone, PartialEq)]
pub struct Released {
    pub quiet: bool,
    pub arm: ReleaseArm,
}

/// The arm a release took ([`release`]).
#[derive(Debug, Clone, PartialEq)]
pub enum ReleaseArm {
    /// STRIATRACKORDERDRAG (SR9988): a held header released on another header: `move_track_to(from, to)` ran (`result`);
    /// `names` are the two tracks' names before the move, `mark` the editor's (commits, undo depth) before it (the face's
    /// meters follow the move from there).
    Track { from: usize, to: usize, names: (String, String), mark: (usize, usize), result: Result<(), EditError> },
    /// STRIAGRADESLIDER (SR9986): a slider drag that moved committed once (`GradeDrag::finish`), at `grade`.
    Graded { grade: Grade, result: Result<(), EditError> },
    /// STRIAKSNAPSHOW (SR9104): the snap-off badge press's release (no drag): taken, no click.
    Badge,
    /// The release was a click ([`click`]'s outcome, performed as a click).
    Click(Option<Clicked>),
    /// STRIAGAINENVDEL (SR9110): a Shift still-release on an envelope point removed it from `clip` (the selected clip before
    /// the removal; `s` the point's source tick, `points` the envelope's count after).
    EnvDel { clip: Clip, s: i64, points: usize, result: Result<(), EditError> },
    /// STRIAOPACITYDRAGDEL (SR9138): a Shift still-release on an opacity point removed it from `clip` (as `EnvDel`).
    OpacityDel { clip: Clip, s: i64, result: Result<(), EditError> },
    /// STRIAMULTISELECTMORE (SR950): a Shift still-release on a set member took it out (`Drag::release_still`).
    Toggled,
    /// A ruler scrub released: the playhead seeked to the released tick.
    Scrubbed,
    /// A drag that moved: it commits ONCE. The performer is [`super::perform::commit`] (STRIAFACENOTES, LEDGER SR1320): it
    /// runs the ONE `Drag::finish` on this drag and writes its notes into the face's `NoteState`; a face calls it with
    /// nothing between this return and that call that changes the [`EditorState`]. A face with no note row passes a
    /// `NoteState` it never paints.
    Commit(Drag),
}

fn out(quiet: bool, arm: ReleaseArm) -> Option<Released> {
    Some(Released { quiet, arm })
}

/// A release (the host face's `release`'s order): a held header, a live grade slider drag, no drag (the snap badge, else
/// the click), a drag that did not move (a Shift removal of an envelope / opacity point, a set member's toggle, else the
/// click), a scrub, the commit. `None`: not a release.
///
/// THE ONE BEHAVIOUR (seat, SR1308): a release without movement is a click: the click tick seeked, the clip selected, the
/// frame sounded ([`ReleaseArm::Click`] with [`Clicked::Seeked`], its [`Clicked::effect`]; pinned by the host test
/// `nle2b_esc_cancels_and_click_stays_click`).
pub fn release(input: &Input, st: &mut State, ed: &mut EditorState, at: &At) -> Option<Released> {
    let Input::Release { x, y, .. } = *input else { return None };
    let l = at.layout;
    st.pointer = Some((x, y));
    let mut quiet = false;
    if let Some(from) = st.track_grab.take() { // STRIATRACKORDERDRAG (SR9988): a header released on another moves that track there
        quiet = true;
        if let Some(to) = l.header_at(x, y).filter(|&t| t != from) {
            let tl = &ed.timeline;
            let names = (tl.track_name(from).unwrap_or_default(), tl.track_name(to).unwrap_or_default());
            let mark = (ed.commits(), ed.undo_depth()); // STRIATRACKDUPMETERSDRAG (SR10181): before the move
            let result = ed.move_track_to(from, to);
            return out(quiet, ReleaseArm::Track { from, to, names, mark, result });
        }
    }
    if let Some(mut g) = st.grade_slider.drag.take() { // STRIAGRADESLIDER (SR9986): the slider drag commits once; unmoved, the click
        g.update(x);
        quiet = true;
        if !g.moved() {
            return out(quiet, ReleaseArm::Click(click(&Input::Click { x, y }, st, ed, at)));
        }
        let result = g.finish(ed);
        if result.is_ok() {
            st.drag_noted = true;
        }
        return out(quiet, ReleaseArm::Graded { grade: g.grade(), result });
    }
    let Some(mut d) = st.drag.take() else { // STRIAKSNAPSHOW (SR9104): the badge press's release is no ruler click
        return out(quiet, if view::snap_badge_hit(&l, x, y) { ReleaseArm::Badge } else { ReleaseArm::Click(click(&Input::Click { x, y }, st, ed, at)) });
    };
    d.update(ed, x, y); // STRIADRAGLIVE (SR9491): the live line goes
    quiet = true;
    if !d.moved() {
        if let (Some((env, s)), Some(clip)) = (d.gain_env_removal(ed), ed.selected()) { // STRIAGAINENVDEL (SR9110)
            let points = env.points().len();
            let result = ed.set_selected_gain_env(env);
            return out(quiet, ReleaseArm::EnvDel { clip, s, points, result });
        }
        if let (Some((keys, s)), Some(clip)) = (d.opacity_key_removal(ed), ed.selected()) { // STRIAOPACITYDRAGDEL (SR9138)
            let result = ed.set_selected_opacity_keys(keys);
            return out(quiet, ReleaseArm::OpacityDel { clip, s, result });
        }
        if d.additive { // STRIAMULTISELECTMORE (SR950): a shift-click on a set member takes it out
            d.release_still(ed);
            return out(quiet, ReleaseArm::Toggled);
        }
        return out(quiet, ReleaseArm::Click(click(&Input::Click { x, y }, st, ed, at)));
    }
    if d.kind == DragKind::Scrub {
        ed.seek(d.origin_tick + d.delta);
        return out(quiet, ReleaseArm::Scrubbed);
    }
    out(quiet, ReleaseArm::Commit(d))
}

/// The wheel (the host face's `scroll`): one step per [`WHEEL_STEP`] of travel (the remainder kept); over the header
/// column's rows a step moves the first shown row, else it zooms about the pointer's tick ([`zoom_at`], up zooms in).
/// `Some(repaint)`; `None`: not a wheel input.
pub fn scroll(input: &Input, st: &mut State, ed: &mut EditorState, l: &Layout) -> Option<bool> {
    let Input::Scroll { dy } = *input else { return None };
    st.wheel += dy;
    let steps = math_core::trunc(st.wheel / WHEEL_STEP);
    if steps == 0.0 {
        return Some(false);
    }
    st.wheel -= steps * WHEEL_STEP;
    if let Some(r) = rows_wheel(st, l, steps as i64) { // STRIATRACKHEIGHTWHEEL (SR9920): over the header column's rows
        return Some(r);
    }
    let x = st.pointer.map(|p| p.0).unwrap_or(0.0);
    Some(zoom_at(st, ed, l, -(steps as i32), x))
}

/// Zoom by `step` (`EditorState::zoom_by`) keeping the tick under `x` under `x` (the view anchored there); `l` is the
/// face's layout before the step (its `left`, the header column, does not move with the zoom). `true`: the scale moved.
pub fn zoom_at(st: &mut State, ed: &mut EditorState, l: &Layout, step: i32, x: f64) -> bool {
    let t = l.tick_at(x);
    let z0 = ed.scale(); // STRIAZOOMFITTHREE (SR9040): the scale, so a squeeze step counts
    ed.zoom_by(step);
    if ed.scale() == z0 {
        return false;
    }
    let t0 = (t - (x - l.left as f64).max(0.0) as i64 * ed.squeeze.max(1) as i64 / ed.zoom as i64).max(0); // STRIAZOOMFITTHREE (SR9040): the squeezed px -> ticks
    st.view = Some((t0, ed.playhead));
    true
}

/// STRIATRACKHEIGHTWHEEL (SR9920): `notches` (positive = down) over a track header step the first shown row (`Some(it
/// moved)`); `None` when the pointer is not over a header, so the wheel zooms.
fn rows_wheel(st: &mut State, l: &Layout, notches: i64) -> Option<bool> {
    let (x, y) = st.pointer?;
    l.header_at(x, y)?;
    let word = if notches > 0 { "rows-down" } else { "rows-up" };
    let r0 = l.with_row0(st.row0).row0;
    for _ in 0..notches.unsigned_abs() {
        match view::row0_step(&l.with_row0(st.row0), word) {
            Some(Ok(r)) => st.row0 = r,
            _ => break,
        }
    }
    Some(l.with_row0(st.row0).row0 != r0)
}

/// STRIAINFOREELHOVER (SR762): the clip under the pointer when it is not the selected one; `None` while a drag is live,
/// with no pointer, or over the ruler, an empty track spot, nothing, or the selected clip itself.
pub fn hovered_clip(st: &State, ed: &EditorState, l: &Layout) -> Option<(usize, usize)> {
    if st.drag.is_some() {
        return None;
    }
    let (x, y) = st.pointer?;
    match l.hit(&ed.timeline, x, y) {
        Hit::Clip(t, i, _) if ed.selection != Some((t, i)) => Some((t, i)),
        _ => None,
    }
}

/// STRIAINFOREELHOVERDELAY (SR789): the pointer moved off `was`: when the hovered clip changed the dwell count resets, and
/// the answer is whether `was` had dwelt (its line was showing); false when the hovered clip is unchanged.
pub fn hover_moved(st: &mut State, ed: &EditorState, l: &Layout, was: Option<(usize, usize)>) -> bool {
    if hovered_clip(st, ed, l) == was {
        return false;
    }
    let dwelt = was.is_some() && st.hover_ticks.is_some_and(|(c, n)| Some(c) == was && n >= HOVER_DWELL);
    st.hover_ticks = None;
    dwelt
}

/// STRIATRACKORDERDRAG (SR9988): the held header and the same-kind header under the pointer the release would move it to;
/// `None` with no hold, the pointer off the column, on the held header itself, or on a header of the other kind.
pub fn track_drop(st: &State, ed: &EditorState, l: &Layout) -> Option<(usize, usize)> {
    let from = st.track_grab?;
    let (x, y) = st.pointer?;
    let tracks = &ed.timeline.tracks;
    let kind = tracks.get(from)?.kind;
    let to = l.header_at(x, y).filter(|&t| t != from && tracks.get(t).is_some_and(|tr| tr.kind == kind))?;
    Some((from, to))
}

// ---- STRIAFACEDRAG (LEDGER SR1308): the drag road's tests (named tail block) ----
// `RELEASE_ORDER`, `MOVE_ORDER` and `WHEEL_ORDER` are the ONE written form of each road's order (the host face's `release`,
// `hover` and `scroll` at f29e69c2a): a reference walks each in order, region by region, and the core fn must answer as it
// does at every swept pixel of 4b-i's scenes (with the crossfade scene); an adjacent pair the scenes can overlap is pinned
// (swapping it in the reference changes an answer somewhere).
#[cfg(test)]
mod facedrag_tests {
    use super::*;
    use super::super::facepress_tests::{at_of, fixture, layout, scenes, sweep, NoPeaks, Scene};
    use super::super::{press, Mods, Pressed};
    use crate::keys;
    use crate::view::ROW_DEFAULT;
    use crate::Kind;
    use alloc::vec;
    use alloc::vec::Vec;

    fn pressed(sc: &Scene, x: f64, y: f64, m: Mods) -> (State, EditorState) {
        let (mut st, mut ed) = (sc.st, sc.ed.clone());
        let p = NoPeaks;
        let at = at_of(sc, &p, layout(&ed, &st), x, y);
        let _ = press(&Input::Press { x, y, mods: m }, &mut st, &mut ed, &at);
        (st, ed)
    }

    /// Each adjacent pair of `order` swapped in turn (the pin check's orders).
    fn swaps<T: Copy, const N: usize>(order: [T; N]) -> Vec<(usize, [T; N])> {
        (0..N - 1).map(|i| {
            let mut o = order;
            o.swap(i, i + 1);
            (i, o)
        }).collect()
    }

    // ---- the release ----

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Rel { Header, Grade, Badge, Idle, EnvDel, OpacityDel, Toggle, StillClick, Scrub, Commit }

    /// THE release order (first wins), derived from the host face's `release` and its region fns.
    const RELEASE_ORDER: [Rel; 10] = [Rel::Header, Rel::Grade, Rel::Badge, Rel::Idle, Rel::EnvDel, Rel::OpacityDel, Rel::Toggle, Rel::StillClick, Rel::Scrub, Rel::Commit];

    /// The regions that read the drag the release took and followed to the release point.
    fn still_or_after(r: Rel) -> bool {
        matches!(r, Rel::EnvDel | Rel::OpacityDel | Rel::Toggle | Rel::StillClick | Rel::Scrub | Rel::Commit)
    }

    struct RelCtx {
        quiet: bool,
        drag: Option<Drag>,
        taken: bool,
    }

    /// Region `r`'s own claim on a release (its view / editor calls and its writes), `None` when it declines.
    fn rel_claim(r: Rel, c: &mut RelCtx, st: &mut State, ed: &mut EditorState, at: &At, x: f64, y: f64) -> Option<ReleaseArm> {
        let l = at.layout;
        let tap = Input::Click { x, y };
        match r {
            Rel::Header => {
                let from = st.track_grab.take()?;
                c.quiet = true;
                let to = l.header_at(x, y).filter(|&t| t != from)?;
                let names = (ed.timeline.track_name(from).unwrap_or_default(), ed.timeline.track_name(to).unwrap_or_default());
                let mark = (ed.commits(), ed.undo_depth());
                let result = ed.move_track_to(from, to);
                Some(ReleaseArm::Track { from, to, names, mark, result })
            }
            Rel::Grade => {
                let mut g = st.grade_slider.drag.take()?;
                g.update(x);
                c.quiet = true;
                if !g.moved() {
                    return Some(ReleaseArm::Click(click(&tap, st, ed, at)));
                }
                let result = g.finish(ed);
                if result.is_ok() {
                    st.drag_noted = true;
                }
                Some(ReleaseArm::Graded { grade: g.grade(), result })
            }
            Rel::Badge => (st.drag.is_none() && !c.taken && view::snap_badge_hit(&l, x, y)).then_some(ReleaseArm::Badge),
            Rel::Idle => {
                if st.drag.is_some() || c.taken {
                    return None;
                }
                Some(ReleaseArm::Click(click(&tap, st, ed, at)))
            }
            Rel::EnvDel => {
                let d = c.drag.filter(|d| !d.moved())?;
                let (env, s) = d.gain_env_removal(ed)?;
                let clip = ed.selected()?;
                let points = env.points().len();
                Some(ReleaseArm::EnvDel { clip, s, points, result: ed.set_selected_gain_env(env) })
            }
            Rel::OpacityDel => {
                let d = c.drag.filter(|d| !d.moved())?;
                let (keys, s) = d.opacity_key_removal(ed)?;
                let clip = ed.selected()?;
                Some(ReleaseArm::OpacityDel { clip, s, result: ed.set_selected_opacity_keys(keys) })
            }
            Rel::Toggle => {
                let d = c.drag.filter(|d| !d.moved() && d.additive)?;
                d.release_still(ed);
                Some(ReleaseArm::Toggled)
            }
            Rel::StillClick => {
                c.drag.filter(|d| !d.moved())?;
                Some(ReleaseArm::Click(click(&tap, st, ed, at)))
            }
            Rel::Scrub => {
                let d = c.drag.filter(|d| d.kind == DragKind::Scrub)?;
                ed.seek(d.origin_tick + d.delta);
                Some(ReleaseArm::Scrubbed)
            }
            Rel::Commit => Some(ReleaseArm::Commit(c.drag?)),
        }
    }

    /// The reference: the pointer, then `order` walked; before the first region that reads the drag, the drag (if any) is
    /// taken and followed to the release point. The answering region too; `None` when no region answers (a swapped order).
    fn rel_reference(order: &[Rel], st: &mut State, ed: &mut EditorState, at: &At, x: f64, y: f64) -> Option<(Rel, Released)> {
        st.pointer = Some((x, y));
        let mut c = RelCtx { quiet: false, drag: None, taken: false };
        for &r in order {
            if still_or_after(r) && !c.taken {
                if let Some(mut d) = st.drag.take() {
                    d.update(ed, x, y);
                    c.quiet = true;
                    c.drag = Some(d);
                    c.taken = true;
                }
            }
            if let Some(arm) = rel_claim(r, &mut c, st, ed, at, x, y) {
                return Some((r, Released { quiet: c.quiet, arm }));
            }
        }
        None
    }

    fn release_on(sc: &Scene, st: &State, ed: &EditorState, x: f64, y: f64, order: Option<&[Rel]>) -> (Option<(Rel, Released)>, State, EditorState) {
        let (mut st, mut ed) = (*st, ed.clone());
        let p = NoPeaks;
        let at = at_of(sc, &p, layout(&ed, &st), x, y);
        let got = match order {
            Some(o) => rel_reference(o, &mut st, &mut ed, &at, x, y),
            None => release(&Input::Release { x, y, mods: Mods::Known(0) }, &mut st, &mut ed, &at).map(|r| (Rel::Commit, r)),
        };
        (got, st, ed)
    }

    /// The release order: for a press (unmodified and with Shift) at every swept pixel of every scene, released where it
    /// went down and 24 px down-right, `release` answers as the reference walking `RELEASE_ORDER` (outcome, face state,
    /// editor state); every region answers somewhere; and each adjacent pair the scenes overlap is pinned.
    #[test]
    fn facedrag_release_table() {
        let mut won: Vec<Rel> = vec![];
        let mut pinned: Vec<usize> = vec![];
        let sw = swaps(RELEASE_ORDER);
        let mut n = 0u32;
        sweep(|sc, x, y| {
            n += 1;
            for m in [Mods::Known(0), Mods::Known(keys::SHIFT)] {
                let (st0, ed0) = pressed(sc, x, y, m);
                for (tx, ty) in [(x, y), (x + 24.0, y + 24.0)] {
                    let (got, gst, ged) = release_on(sc, &st0, &ed0, tx, ty, None);
                    let (want, wst, wed) = release_on(sc, &st0, &ed0, tx, ty, Some(&RELEASE_ORDER));
                    let (r, want) = want.expect("the release order always answers");
                    assert_eq!(got.map(|g| g.1), Some(want.clone()), "({x}, {y}) -> ({tx}, {ty}) {m:?} {r:?}");
                    assert_eq!((gst, ged), (wst, wed), "({x}, {y}) -> ({tx}, {ty}) {m:?} {r:?}");
                    if !won.contains(&r) {
                        won.push(r);
                    }
                    if n % 4 == 0 {
                        for (i, o) in &sw {
                            if !pinned.contains(i) && release_on(sc, &st0, &ed0, tx, ty, Some(o)).0.map(|g| g.1) != Some(want.clone()) {
                                pinned.push(*i);
                            }
                        }
                    }
                }
            }
        });
        for r in RELEASE_ORDER {
            assert!(won.contains(&r), "{r:?} answers nowhere: {won:?}");
        }
        pinned.sort();
        let names: Vec<(Rel, Rel)> = pinned.iter().map(|&i| (RELEASE_ORDER[i], RELEASE_ORDER[i + 1])).collect();
        assert_eq!(names, vec![(Rel::Badge, Rel::Idle), (Rel::OpacityDel, Rel::Toggle), (Rel::Toggle, Rel::StillClick), (Rel::StillClick, Rel::Scrub), (Rel::Scrub, Rel::Commit)], "the overlapping adjacent pairs");
    }

    // ---- the move ----

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Mov { Header, Grade, Hover, Drag }

    /// THE move order (first wins), derived from the host face's `hover`.
    const MOVE_ORDER: [Mov; 4] = [Mov::Header, Mov::Grade, Mov::Hover, Mov::Drag];

    fn mov_claim(r: Mov, was: Option<(usize, usize)>, st: &mut State, ed: &mut EditorState, l: &Layout, x: f64, y: f64) -> Option<Moved> {
        match r {
            Mov::Header => {
                st.track_grab?;
                let was = track_drop(st, ed, l);
                st.pointer = Some((x, y));
                Some(Moved::Header { was, now: track_drop(st, ed, l) })
            }
            Mov::Grade => {
                let d = st.grade_slider.drag.as_mut()?;
                let before = d.grade();
                d.update(x);
                Some(Moved::Grade((d.grade() != before).then_some(d.grade())))
            }
            Mov::Hover => {
                if st.drag.is_some() {
                    return None;
                }
                Some(Moved::Hover(hover_moved(st, ed, l, was)))
            }
            Mov::Drag => {
                let d = st.drag.as_mut()?;
                let before = (d.delta, d.to_track, d.at, d.guide);
                d.update(ed, x, y);
                let point = matches!(d.kind, DragKind::Marquee | DragKind::GainEnv | DragKind::PanPoint | DragKind::OpacityKey);
                let changed = if point { d.at != before.2 } else { (d.delta, d.to_track, d.guide) != (before.0, before.1, before.3) };
                let scrub = d.scrub_tick().and_then(|t| {
                    let p = ed.playhead;
                    ed.seek(t);
                    (ed.playhead != p).then_some(p)
                });
                Some(Moved::Drag { changed, scrub })
            }
        }
    }

    /// The reference: `order` walked; before the first of the hover / drag regions the hovered clip is read and the pointer
    /// moves (the header region moves it itself; the slider region never does).
    fn mov_reference(order: &[Mov], st: &mut State, ed: &mut EditorState, l: &Layout, x: f64, y: f64) -> Option<(Mov, Moved)> {
        let mut was = None;
        let mut read = false;
        for &r in order {
            if matches!(r, Mov::Hover | Mov::Drag) && !read {
                read = true;
                was = hovered_clip(st, ed, l);
                st.pointer = Some((x, y));
            }
            if let Some(m) = mov_claim(r, was, st, ed, l, x, y) {
                return Some((r, m));
            }
        }
        None
    }

    fn move_on(st: &State, ed: &EditorState, x: f64, y: f64, order: Option<&[Mov]>) -> (Option<Moved>, Option<Mov>, State, EditorState) {
        let (mut st, mut ed) = (*st, ed.clone());
        let l = layout(&ed, &st);
        let (got, r) = match order {
            Some(o) => match mov_reference(o, &mut st, &mut ed, &l, x, y) {
                Some((r, m)) => (Some(m), Some(r)),
                None => (None, None),
            },
            None => (drag_move(&Input::Move { x, y }, &mut st, &mut ed, l), None),
        };
        (got, r, st, ed)
    }

    /// The move order: a bare move at every swept pixel (from 24 px left, a dwelt hover there when a clip is hovered) and a
    /// press at every swept pixel followed by a move 24 px down-right answer as the reference walking `MOVE_ORDER`;
    /// every region answers somewhere, a dwelt hover ends somewhere and a scrub step seeks somewhere; the slider / hover pair
    /// is pinned.
    #[test]
    fn facedrag_move_table() {
        let mut won: Vec<Mov> = vec![];
        let mut pinned: Vec<usize> = vec![];
        let (mut dwelt_ended, mut scrubbed) = (false, false);
        let sw = swaps(MOVE_ORDER);
        sweep(|sc, x, y| {
            let mut bare = (sc.st, sc.ed.clone());
            bare.0.pointer = Some((x - 24.0, y));
            let h = hovered_clip(&bare.0, &bare.1, &layout(&bare.1, &bare.0));
            bare.0.hover_ticks = h.map(|c| (c, HOVER_DWELL));
            let pr = pressed(sc, x, y, Mods::Known(0));
            for ((st0, ed0), (tx, ty)) in [(bare, (x, y)), (pr, (x + 24.0, y + 24.0))] {
                let (got, _, gst, ged) = move_on(&st0, &ed0, tx, ty, None);
                let (want, r, wst, wed) = move_on(&st0, &ed0, tx, ty, Some(&MOVE_ORDER));
                let r = r.expect("the move order always answers");
                assert_eq!(got, want, "({x}, {y}) -> ({tx}, {ty}) {r:?}");
                assert_eq!((gst, ged), (wst, wed), "({x}, {y}) -> ({tx}, {ty}) {r:?}");
                if !won.contains(&r) {
                    won.push(r);
                }
                dwelt_ended |= got == Some(Moved::Hover(true));
                scrubbed |= got.and_then(|m| m.effect()).is_some();
                for (i, o) in &sw {
                    if !pinned.contains(i) && move_on(&st0, &ed0, tx, ty, Some(o)).0 != want {
                        pinned.push(*i);
                    }
                }
            }
        });
        for r in MOVE_ORDER {
            assert!(won.contains(&r), "{r:?} answers nowhere: {won:?}");
        }
        assert!(dwelt_ended && scrubbed);
        pinned.sort();
        let names: Vec<(Mov, Mov)> = pinned.iter().map(|&i| (MOVE_ORDER[i], MOVE_ORDER[i + 1])).collect();
        assert_eq!(names, vec![(Mov::Grade, Mov::Hover)], "the overlapping adjacent pairs");
    }

    // ---- the wheel ----

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Whl { Rows, Zoom }

    /// THE wheel order (first wins), derived from the host face's `scroll`.
    const WHEEL_ORDER: [Whl; 2] = [Whl::Rows, Whl::Zoom];

    fn whl_reference(order: &[Whl], st: &mut State, ed: &mut EditorState, l: &Layout, dy: f64) -> (Option<Whl>, bool) {
        st.wheel += dy;
        let steps = libm::trunc(st.wheel / WHEEL_STEP);
        if steps == 0.0 {
            return (None, false);
        }
        st.wheel -= steps * WHEEL_STEP;
        for &r in order {
            match r {
                Whl::Rows => {
                    let Some((x, y)) = st.pointer else { continue };
                    if l.header_at(x, y).is_none() {
                        continue;
                    }
                    let word = if steps > 0.0 { "rows-down" } else { "rows-up" };
                    let r0 = l.with_row0(st.row0).row0;
                    for _ in 0..(steps as i64).unsigned_abs() {
                        match view::row0_step(&l.with_row0(st.row0), word) {
                            Some(Ok(r)) => st.row0 = r,
                            _ => break,
                        }
                    }
                    return (Some(r), l.with_row0(st.row0).row0 != r0);
                }
                Whl::Zoom => return (Some(r), zoom_at(st, ed, l, -(steps as i32), st.pointer.map_or(0.0, |p| p.0))),
            }
        }
        (None, false)
    }

    /// Five tracks with the header column on: more rows than the 320x160 band shows, so the first row can step.
    fn tall() -> Scene {
        let mut tl = fixture();
        for k in [Kind::Video, Kind::Audio, Kind::Audio] {
            tl.add_track(k);
        }
        let mut st = State::default();
        st.headers = true;
        Scene { ed: EditorState::new(tl), st, meter: None, split: true }
    }

    /// The wheel order: with the pointer at every swept pixel of the header scenes, a notch down (from row 0) and a notch up
    /// (from row 1) answer as the reference walking `WHEEL_ORDER`; both regions answer, and the pair is pinned.
    #[test]
    fn facedrag_wheel_table() {
        let tall = tall();
        assert!(layout(&tall.ed, &tall.st).row0_max() > 0, "the tall scene's rows overflow");
        let mut heads: Vec<Scene> = scenes().into_iter().filter(|s| s.st.headers).collect();
        heads.push(tall);
        let (mut won, mut pinned, mut stepped) = (vec![], false, false);
        for sc in &heads {
            for yi in 0..80 {
                for xi in 0..320 {
                    let (x, y) = (xi as f64 + 0.5, (yi * 2) as f64 + 0.5);
                    for (dy, row0) in [(WHEEL_STEP, 0), (-WHEEL_STEP, 1)] {
                        let (mut st, mut ed) = (sc.st, sc.ed.clone());
                        st.pointer = Some((x, y));
                        st.row0 = row0;
                        let l = layout(&ed, &st);
                        let (mut rst, mut red) = (st, ed.clone());
                        let got = scroll(&Input::Scroll { dy }, &mut st, &mut ed, &l);
                        let (r, want) = whl_reference(&WHEEL_ORDER, &mut rst, &mut red, &l, dy);
                        assert_eq!(got, Some(want), "({x}, {y}) {dy}");
                        assert_eq!((&st, &ed), (&rst, &red), "({x}, {y}) {dy}");
                        let r = r.unwrap();
                        if !won.contains(&r) {
                            won.push(r);
                        }
                        stepped |= r == Whl::Rows && want;
                        let (mut sst, mut sed) = (sc.st, sc.ed.clone());
                        sst.pointer = Some((x, y));
                        sst.row0 = row0;
                        let swapped = whl_reference(&[Whl::Zoom, Whl::Rows], &mut sst, &mut sed, &l, dy);
                        pinned |= swapped.0 != Some(r) || (&sst, &sed) != (&rst, &red);
                    }
                }
            }
        }
        assert_eq!(won.len(), 2, "{won:?}");
        assert!(stepped && pinned);
    }

    // ---- the ring, the defaults, the seam ----

    /// A press whose modifiers are unknown (the UnaOS ring) then the release / the move answers as an unmodified one at
    /// every swept pixel; a Shift press's release differs somewhere (the removal / toggle roads the ring cannot take).
    #[test]
    fn facedrag_unknown_mods() {
        let mut differs = false;
        sweep(|sc, x, y| {
            let plain = pressed(sc, x, y, Mods::Known(0));
            let ring = pressed(sc, x, y, Mods::Unknown);
            assert_eq!(ring, plain, "({x}, {y})");
            for (tx, ty) in [(x, y), (x + 24.0, y + 24.0)] {
                let a = release_on(sc, &ring.0, &ring.1, tx, ty, None);
                assert_eq!(a, release_on(sc, &plain.0, &plain.1, tx, ty, None), "({x}, {y}) -> ({tx}, {ty})");
                assert_eq!(move_on(&ring.0, &ring.1, tx, ty, None), move_on(&plain.0, &plain.1, tx, ty, None));
                if !differs {
                    let s = pressed(sc, x, y, Mods::Known(keys::SHIFT));
                    differs = release_on(sc, &s.0, &s.1, tx, ty, None).0 != a.0;
                }
            }
        });
        assert!(differs);
    }

    /// `State::default()` is the host face's opening state (`Face::new`'s initialisers at f29e69c2a, nle_face.rs:238): no
    /// drag, no pointer, no button surface, the columns and tools off, no wheel travel, no anchored view, row 0, the row
    /// ladder's default step, no drag note, no hover count.
    #[test]
    fn facedrag_state_default_is_the_face_opening() {
        let opening = State {
            drag: None,
            pointer: None,
            buttons: false,
            headers: false,
            snap_off: false,
            roll_tool: false,
            ripple_all: false,
            track_grab: None,
            grade_slider: super::super::GradeSlider { ch: None, drag: None },
            bin_carried: false,
            wheel: 0.0,
            view: None,
            row0: 0,
            row_step: ROW_DEFAULT,
            drag_noted: false,
            hover_ticks: None,
            src_scrub: None, // STRIAFACEBIN (SR1309): `Face::new`'s `src_scrub: None` at d1e73a210
            src_snap: super::super::SrcSnap { off: false, guide: None }, // and its `src_snap: SrcSnap::default()`
            bin: super::super::BinState { buttons: false, top: 0, wheel: 0, grab: None }, // STRIAFACEBINB (SR1310): `with_bin`'s `buttons: false, top: 0, wheel: 0, grab: None` at a6e5181f2
            crop_drag: None, // STRIAFACEBINC (SR1311): `Face::new`'s `crop_drag: None` at 8f337e86a
            xform_drag: None, // its `xform_drag: None`
            xform_at: None, // its `xform_at: None`
            xform_cursor: "default", // and its `xform_cursor: "default"`
            magnets_at: None, // STRIAUNITEDK (SR10259): no magnets filled yet
            fit: None, // STRIAWORDROAD (SR1345): the host's `zoom_fit: None` at 6c5b1b124
            tc: None, // STRIAHOSTROADS P (SR1355): the host face's `tc: None` initialiser, moved into State
        };
        assert_eq!(State::default(), opening);
    }

    /// The input seam: no pointer road is a key word; each road answers `None` to the others' inputs and leaves the state.
    #[test]
    fn facedrag_input_seam() {
        let none = super::super::Keymap::default();
        let (mv, up, wh) = (Input::Move { x: 1.0, y: 2.0 }, Input::Release { x: 1.0, y: 2.0, mods: Mods::Known(0) }, Input::Scroll { dy: 3.0 });
        for i in [mv, up, wh] {
            assert_eq!(super::super::word(&i, &none, super::super::KEYS), None);
        }
        let (mut st, mut ed) = (State::default(), EditorState::new(fixture()));
        let p = NoPeaks;
        let l = layout(&ed, &st);
        let at = At { layout: l, peaks: &p, split: true, meter: None };
        assert_eq!(drag_move(&up, &mut st, &mut ed, l), None);
        assert_eq!(drag_move(&wh, &mut st, &mut ed, l), None);
        assert_eq!(release(&mv, &mut st, &mut ed, &at), None);
        assert_eq!(release(&wh, &mut st, &mut ed, &at), None);
        assert_eq!(scroll(&mv, &mut st, &mut ed, &l), None);
        assert_eq!(scroll(&up, &mut st, &mut ed, &l), None);
        assert_eq!(press(&mv, &mut st, &mut ed, &at), None);
        assert_eq!((st, ed.playhead), (State::default(), 0));
    }

    // ---- the host tests' drags, their numbers ----

    fn at_none<'a>(ed: &EditorState, st: &State, p: &'a NoPeaks) -> At<'a> {
        At { layout: layout(ed, st), peaks: p, split: true, meter: None }
    }

    fn down(st: &mut State, ed: &mut EditorState, x: f64, y: f64, m: Mods) -> Option<Pressed> {
        let p = NoPeaks;
        let at = at_none(ed, st, &p);
        press(&Input::Press { x, y, mods: m }, st, ed, &at)
    }

    fn up(st: &mut State, ed: &mut EditorState, x: f64, y: f64) -> Released {
        let p = NoPeaks;
        let at = at_none(ed, st, &p);
        release(&Input::Release { x, y, mods: Mods::Known(0) }, st, ed, &at).expect("a release")
    }

    fn mv(st: &mut State, ed: &mut EditorState, x: f64, y: f64) -> Moved {
        let l = layout(ed, st);
        drag_move(&Input::Move { x, y }, st, ed, l).expect("a move")
    }

    /// Host `striaaudioscrub_step_is_one_render` (stria nle_face.rs:3688), its numbers: a ruler press at (44, 70) is a
    /// Scrub at playhead 5; the move to 124 seeks 15 and sounds from 5; the move to 126 stays on 15 and sounds nothing;
    /// the release there is the scrub's, 15. And `striarulerpresssnap_move_after_press` (:20889): a snapped press at 20,
    /// moved 4 px short of 25, seeks 25; released, 25, no undo step.
    #[test]
    fn facedrag_scrub_per_tick_as_host() {
        let (mut st, mut ed) = (State::default(), EditorState::new(fixture()));
        assert!(matches!(down(&mut st, &mut ed, 44.0, 70.0, Mods::Known(0)), Some(Pressed::Began(_))));
        assert_eq!((st.drag.map(|d| d.kind), ed.playhead), (Some(DragKind::Scrub), 5));
        let m = mv(&mut st, &mut ed, 124.0, 70.0);
        assert_eq!((m, ed.playhead, m.effect()), (Moved::Drag { changed: true, scrub: Some(5) }, 15, Some(Effect::Scrub(5))));
        let m = mv(&mut st, &mut ed, 126.0, 70.0);
        assert_eq!((m.effect(), ed.playhead), (None, 15), "the same tick sounds nothing");
        let r = up(&mut st, &mut ed, 126.0, 70.0);
        assert_eq!((r.arm, ed.playhead, st.drag), (ReleaseArm::Scrubbed, 15, None));
        let (mut st, mut ed) = (State::default(), EditorState::new(fixture()));
        let l = layout(&ed, &st);
        let y = l.ruler_y as f64 + 1.0;
        down(&mut st, &mut ed, l.x_of(20) as f64 - 5.0, y, Mods::Known(0));
        assert_eq!(ed.playhead, 20);
        let x2 = l.x_of(25) as f64 - 4.0;
        assert_eq!(mv(&mut st, &mut ed, x2, y).effect(), Some(Effect::Scrub(20)));
        assert_eq!(ed.playhead, 25);
        assert_eq!(up(&mut st, &mut ed, x2, y).arm, ReleaseArm::Scrubbed);
        assert_eq!((ed.playhead, ed.undo_depth()), (25, 0));
    }

    /// Host `nle2b_esc_cancels_and_click_stays_click` (stria nle_face.rs:882), its numbers: a press and a release at V1's
    /// tick 5 is the click: the clip selected, the playhead 5, no undo step, its frame sounded.
    #[test]
    fn facedrag_still_release_is_click_as_host() {
        let (mut st, mut ed) = (State::default(), EditorState::new(fixture()));
        let (x, y) = layout(&ed, &st).point(0, 5);
        down(&mut st, &mut ed, x, y, Mods::Known(0));
        let r = up(&mut st, &mut ed, x, y);
        assert_eq!(r, Released { quiet: true, arm: ReleaseArm::Click(Some(Clicked::Seeked)) });
        assert_eq!((ed.selection, ed.playhead, ed.undo_depth()), (Some((0, 0)), 5, 0));
        assert!(matches!(r.arm, ReleaseArm::Click(Some(c)) if c.effect() == Some(Effect::Scrub(i64::MIN))));
    }

    /// Host `nle2b_drag_trim_is_one_trim` (stria nle_face.rs:833) through the whole road: a press at (81, 100) on the
    /// selected B's in handle, a move to 105, the release there answers `Commit` with the TrimIn drag and nothing committed
    /// yet; the performer's ONE `Drag::finish` is `trim_in(0, 1, 3)`, undo 1, playhead 0, selection (0, 1).
    #[test]
    fn facedrag_commit_as_host() {
        let tl0 = fixture();
        let (mut st, mut ed) = (State::default(), EditorState::new(tl0.clone()));
        ed.select(0, 1).unwrap();
        down(&mut st, &mut ed, 81.0, 100.0, Mods::Known(0));
        assert_eq!(mv(&mut st, &mut ed, 105.0, 100.0), Moved::Drag { changed: true, scrub: None });
        let r = up(&mut st, &mut ed, 105.0, 100.0);
        let ReleaseArm::Commit(d) = r.arm else { panic!("{r:?}") };
        assert!(r.quiet);
        assert_eq!((d.kind, &ed.timeline, st.drag), (DragKind::TrimIn, &tl0, None), "the core commits nothing itself");
        d.finish(&mut ed).unwrap();
        assert_eq!(ed.timeline, tl0.trim_in(0, 1, 3).unwrap());
        assert_eq!((ed.undo_depth(), ed.playhead, ed.selection), (1, 0, Some((0, 1))));
    }

    /// Host `striaxfadethree_face_drags_the_xfade_bracket` (stria tests/nle.rs:12646), its numbers: a 4-tick crossfade on
    /// A1's cut at 10 (bracket x 80..112); an Alt press at its right edge (110) is XfadeOut; moved and released at 126 it
    /// commits once to 6 ticks, the curve kept, the incoming clip (1, 1) selected, one undo step; a press at 96 is no edge drag.
    #[test]
    fn facedrag_xfade_edge_as_host() {
        let (mut st, mut ed) = (State::default(), EditorState::new(fixture()));
        ed.select(1, 1).unwrap();
        assert!(matches!(ed.verb("xfade 4"), Some(Ok(()))));
        let (tl0, depth) = (ed.timeline.clone(), ed.undo_depth());
        let x = tl0.audio_xfades[0];
        assert_eq!((x.track, x.at, x.dur), (1, 10, 4));
        let (x0, y0, x1, y1) = layout(&ed, &st).xfade_rect(&x);
        assert_eq!((x0, x1), (80, 112));
        let y = (y0 + y1) as f64 / 2.0;
        ed.deselect();
        assert_eq!(down(&mut st, &mut ed, 110.0, y, Mods::Known(keys::ALT)), Some(Pressed::Taken(true)));
        assert_eq!(st.drag.map(|d| d.kind), Some(DragKind::XfadeOut));
        mv(&mut st, &mut ed, 126.0, y);
        let ReleaseArm::Commit(d) = up(&mut st, &mut ed, 126.0, y).arm else { panic!("not a commit") };
        d.finish(&mut ed).unwrap();
        let after = ed.timeline.audio_xfades[0];
        assert_eq!((after.track, after.at, after.dur, after.curve), (1, 10, 6, x.curve));
        assert_eq!((ed.selection, ed.undo_depth()), (Some((1, 1)), depth + 1));
        assert!(ed.undo());
        assert_eq!(ed.timeline, tl0);
        down(&mut st, &mut ed, 96.0, y, Mods::Known(keys::ALT));
        assert_ne!(st.drag.map(|d| d.kind), Some(DragKind::XfadeOut));
    }

    /// Host `nle2b_wheel_zoom_anchors_the_pointer_tick` (stria nle_face.rs:968), its numbers: a bare move to (160, 100)
    /// repaints nothing; half a notch is no step; the second half zooms in to 16 about tick 20 (t0 10); a notch down zooms
    /// back to 8 with tick 20 still under x 160.
    #[test]
    fn facedrag_wheel_zoom_as_host() {
        let (mut st, mut ed) = (State::default(), EditorState::new(fixture()));
        assert_eq!(layout(&ed, &st).tick_at(160.0), 20);
        assert_eq!(mv(&mut st, &mut ed, 160.0, 100.0), Moved::Hover(false));
        let wheel = |st: &mut State, ed: &mut EditorState, dy: f64| {
            let l = layout(ed, st);
            scroll(&Input::Scroll { dy }, st, ed, &l)
        };
        assert_eq!(wheel(&mut st, &mut ed, -1.5), Some(false), "half a notch is no step");
        assert_eq!(wheel(&mut st, &mut ed, -1.5), Some(true));
        assert_eq!(ed.zoom, 16);
        let l = layout(&ed, &st);
        assert_eq!((l.t0, l.tick_at(160.0)), (10, 20));
        assert_eq!(wheel(&mut st, &mut ed, 3.0), Some(true));
        assert_eq!(ed.zoom, 8);
        assert_eq!(layout(&ed, &st).tick_at(160.0), 20);
    }
}
