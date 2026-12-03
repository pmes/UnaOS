// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The source monitor's pointer roads (FACECORE 4b-iii-a, STRIAFACEBIN, LEDGER SR1309): the ruler press on the source strip,
//! the source scrub that follows it, and the split preview's source drag, transcribed from stria nle_face.rs
//! `Face::source_ruler_input` / `Face::source_scrub_input` / `Face::source_drag_input` (the host face's roads at d1e73a210,
//! with their snap helpers).
//!
//! CHARTER: Stria — shared-core. A child of [`super`] (the face core both Stria faces run), offered in [`super::ORDER`]'s
//! rows `SourceScrub`, `SourceRuler`, `SourceDrag`. Every step is an existing core call ([`EditorState::source_seek`],
//! [`view::snap_to`], [`super::begin_source`], [`super::drag_move`], [`super::release`]); the source's sound comes back as
//! [`Effect::SourceScrub`] and a refused seek as data (the face words it: 4c).

use alloc::vec::Vec;

use super::route::Event;
use super::{begin_source, drag_move, release, At, Effect, Input, Moved, Released, State};
use crate::editor::EditorState;
use crate::keys;
use crate::view::{self, DragKind, Layout, Role};
use crate::EditError;

/// STRIASOURCEPLAY: the source strip's height, at the foot of the preview band (moved from stria nle_face.rs).
pub const SRC_RULER_H: u32 = 6;

/// The source strip's rows `(y0, y1)` on layout `l`: the foot [`SRC_RULER_H`] px of the preview band; `None` when the band
/// is under two strips tall.
pub fn src_ruler_band(l: Layout) -> Option<(i64, i64)> {
    if l.preview_h < 2 * SRC_RULER_H {
        return None;
    }
    Some(((l.preview_h - SRC_RULER_H) as i64, l.preview_h as i64))
}

/// The source tick under pointer `x` on the strip of layout `l` (a reel of `dur` ticks), x clamped to the strip.
fn src_tick_at(l: Layout, dur: i64, x: f64) -> i64 {
    (x.max(0.0).min(l.w as f64 - 1.0) * dur as f64 / l.w as f64) as i64
}

/// STRIASOURCESCRUBSNAP (SR9184): the live source scrub's snap state: `off` under Alt at the press (or the `snap` default off),
/// and the source tick the last step snapped to (`None`: no snap holds) (moved from stria nle_face.rs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SrcSnap {
    pub off: bool,
    pub guide: Option<i64>,
}

/// STRIASOURCESCRUBSNAP (SR9184): Alt at the press inverts the snap default; a bare click snaps by the default (SR9990).
fn src_snap_press(st: &mut State, input: &Input) {
    let alt = matches!(*input, Input::Press { mods, .. } if mods.held(keys::ALT));
    st.src_snap = SrcSnap { off: view::press_nosnap(alt, st.snap_off), guide: None };
}

/// The tick a source scrub step at pointer `x` on layout `l` (a reel of `dur` ticks) seeks: the target [`view::snap_to`]
/// finds within `SNAP_PX` of `x` among the reel ends and the set marks (the guide set to it), else `raw` (no guide).
fn src_snap_tick(st: &mut State, ed: &EditorState, l: Layout, dur: i64, x: f64, raw: i64) -> i64 {
    st.src_snap.guide = None;
    if st.src_snap.off {
        return raw;
    }
    let Some(m) = ed.source.as_ref() else { return raw };
    let last = (dur - 1).max(0);
    let mut targets: Vec<i64> = [Some(0), Some(last), m.marks.0, m.marks.1, m.matched].into_iter().flatten().map(|t| t.clamp(0, last)).collect(); // STRIAMATCHFRAME (SR9201): the matched tick is a target too
    targets.sort_unstable();
    targets.dedup();
    let d = dur.max(1);
    let px: Vec<i64> = targets.iter().map(|&t| t.clamp(0, d) * l.w as i64 / d).collect();
    let Some(p) = view::snap_to(&Layout { zoom: 1, t0: 0, ..l }, &px, x) else { return raw };
    let Some(i) = px.iter().position(|&q| q == p) else { return raw };
    st.src_snap.guide = Some(targets[i]);
    targets[i]
}

/// What the source roads read that the core does not hold: the help overlay showing (4c's state), and the face's two
/// geometries with the message row: `face` its own Surface's (the host's `Face::layout()`: the whole face unsplit, the tracks
/// split) and `preview` the preview Surface's (the host's `layout_for(Role::Preview)`), each `.with_message(labels)`.
#[derive(Debug, Clone, Copy)]
pub struct SourceAt {
    pub help: bool,
    pub face: Layout,
    pub preview: Layout,
}

impl SourceAt {
    /// The geometry of the Surface showing `role` (the host's `layout_for`: the preview's own, anything else the face's).
    fn layout(&self, role: Role) -> Layout {
        if role == Role::Preview { self.preview } else { self.face }
    }
}

/// A source strip press or scrub step: `repaint`, `from` the shown tick before the step (its sound, [`Sourced::effect`]),
/// and the press's refused seek (the face words it `source: <e>`).
#[derive(Debug, Clone, PartialEq)]
pub struct Sourced {
    pub repaint: bool,
    pub from: i64,
    pub refused: Option<EditError>,
}

impl Sourced {
    /// Every strip press and scrub step sounds the source frame it shows (STRIASOURCESCRUB SR9114, the one scrub burst).
    pub fn effect(&self) -> Effect {
        Effect::SourceScrub(self.from)
    }
}

/// While a source scrub lives: a move from the press's Surface seeks the source to the (snapped) tick under x; a release does
/// the same and ends the scrub. The help showing, nothing loaded or no strip ends the scrub (`None`). Anything else: `None`.
///
/// THE ONE BEHAVIOUR (seat, SR1309; the kernel Player has no source monitor): each scrub step sounds the source frame
/// ([`Sourced::effect`]; pinned by the host test `striasourcescrub_step_sounds_through_the_one_scrub_burst`).
pub fn source_scrub(ev: &Event, st: &mut State, ed: &mut EditorState, at: &SourceAt) -> Option<Sourced> {
    let role = st.src_scrub?;
    let (x, y, up) = match ev.input {
        Some(Input::Move { x, y }) => (x, y, false),
        Some(Input::Release { x, y, .. }) => (x, y, true),
        _ => return None,
    };
    let ours = match (ev.from.preview, role) {
        (Some(p), Role::Preview) => ev.from.got == Some(p),
        _ => ev.from.takes(ev.input.as_ref()),
    };
    if !ours {
        return None;
    }
    let l = at.layout(role);
    let dur = ed.source.as_ref().and_then(|m| ed.timeline.source(m.src)).map(|s| s.duration);
    let (Some(dur), false, Some(_)) = (dur, at.help, src_ruler_band(l)) else {
        st.src_scrub = None;
        return None;
    };
    st.pointer = Some((x, y));
    let prev = ed.shown_tick();
    let g0 = st.src_snap.guide;
    let t = src_snap_tick(st, ed, l, dur, x, src_tick_at(l, dur, x)); // STRIASOURCESCRUBSNAP (SR9184): each step's tick through the one snap rule
    let _ = ed.source_seek(t);
    if up {
        st.src_scrub = None;
    }
    let moved = ed.shown_tick() != prev || st.src_snap.guide != g0; // a guide on / off at one tick repaints
    Some(Sourced { repaint: moved || up, from: prev, refused: None })
}

/// STRIASOURCEPLAY's strip: a press (or a click on a surface that sends no buttons) inside the strip seeks the loaded source
/// to the (snapped) tick under x; a press starts a source scrub. `None` under the help, with nothing loaded, off the strip,
/// or from a Surface that is not the face's preview (split) or the face's own (unsplit).
///
/// THE ONE BEHAVIOUR (seat, SR1309; the kernel Player has no source monitor): a ruler press on the source strip seeks the
/// reel to the snapped tick and sounds it (pinned by the host test `striasourcescrub_drag_seeks_the_source_per_move`).
pub fn source_ruler(ev: &Event, st: &mut State, ed: &mut EditorState, at: &SourceAt) -> Option<Sourced> {
    if at.help {
        return None;
    }
    let src = ed.source.as_ref()?.src;
    let input = ev.input.as_ref()?;
    let (x, y, button) = match *input {
        Input::Press { x, y, .. } => (x, y, true),
        Input::Click { x, y } if !st.buttons => (x, y, false),
        _ => return None,
    };
    let role = match ev.from.preview {
        Some(p) if ev.from.got == Some(p) && Some(p) != ev.from.tracks => Role::Preview,
        Some(_) => return None,
        None if ev.from.takes(Some(input)) => Role::Whole,
        None => return None,
    };
    let l = at.layout(role);
    let (y0, y1) = src_ruler_band(l)?;
    if x < 0.0 || x >= l.w as f64 || y < y0 as f64 || y >= y1 as f64 {
        return None;
    }
    let dur = ed.timeline.source(src)?.duration;
    let prev = ed.shown_tick();
    if button {
        st.src_scrub = Some(role); // STRIASOURCESCRUB (SR9114): a button press starts a source scrub
    }
    src_snap_press(st, input);
    if button {
        st.buttons = true;
    }
    let t = src_snap_tick(st, ed, l, dur, x, (x * dur as f64 / l.w as f64) as i64); // STRIASOURCESCRUBSNAP (SR9184): the press's tick through the one snap rule
    let refused = ed.source_seek(t).err();
    Some(Sourced { repaint: true, from: prev, refused })
}

/// What the split preview's source drag did ([`source_drag`]). `Moved` / `Released` carry the drag road's own answers,
/// performed by the face exactly as a band move / release is.
#[derive(Debug, Clone, PartialEq)]
pub enum SourceDragged {
    Began,
    Moved(Option<Moved>),
    Released(Option<Released>),
}

/// Split: the preview Surface's press (a source loaded) begins the source drag, and while one lives its moves and release
/// follow it in tracks pixels (`y - dy`, `dy` the preview Surface's canvas height; `at` the face's facts at the tracks point)
/// through the drag road ([`drag_move`], [`release`]); the pointer keeps the raw Surface pixels. `None` for every other input.
///
/// THE ONE BEHAVIOUR (seat, SR1309; the kernel Player has no source monitor): the split preview's press drops the loaded
/// source onto the tracks (pinned by the host test `striasourcedrag_split_preview_surface_drop`).
pub fn source_drag(ev: &Event, st: &mut State, ed: &mut EditorState, at: &At, dy: f64) -> Option<SourceDragged> {
    let p = ev.from.preview?;
    if ev.from.got != Some(p) || Some(p) == ev.from.tracks {
        return None;
    }
    let live = st.drag.is_some_and(|d| d.kind == DragKind::Source);
    let r = match ev.input? {
        Input::Press { x, y, mods } => {
            ed.source.as_ref()?;
            st.buttons = true;
            if !begin_source(st, ed, at.layout, x, y - dy, mods) {
                return None;
            }
            st.pointer = Some((x, y));
            SourceDragged::Began
        }
        Input::Move { x, y } if live => {
            let m = drag_move(&Input::Move { x, y: y - dy }, st, ed, at.layout);
            st.pointer = Some((x, y));
            SourceDragged::Moved(m)
        }
        Input::Release { x, y, mods } if live => {
            let r = release(&Input::Release { x, y: y - dy, mods }, st, ed, at);
            st.pointer = Some((x, y));
            SourceDragged::Released(r)
        }
        _ => return None,
    };
    Some(r)
}

// ---- STRIAFACEBIN (LEDGER SR1309): the source roads' tests, the host face's own tests mirrored with their numbers (named
// tail block) ----
#[cfg(test)]
mod facesource_tests {
    use super::super::facepress_tests::fixture;
    use super::super::route::{dispatch, Road, Surfaces};
    use super::super::{Mods, ReleaseArm};
    use super::*;
    use crate::{Clip, Kind, Mode, SourceId, Timeline};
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

    /// A face of the host tests' shape at 320 x 160: unsplit (no Surface number) or split preview 0 / tracks 1.
    struct Face {
        st: State,
        ed: EditorState,
        split: bool,
        sounds: Vec<Effect>,
    }

    impl Face {
        fn new(split: bool) -> Face {
            Face { st: State::default(), ed: EditorState::new(fixture()), split, sounds: vec![] }
        }
        /// The preview Surface's height (the host's `on_surfaces` cut at `Layout::of`'s preview band).
        fn ph(&self) -> u32 {
            Layout::of(320, 160, &self.ed).preview_h.max(1)
        }
        /// The host's `Face::layout()`.
        fn layout(&self) -> Layout {
            match self.split {
                false => Layout::of_role(Role::Whole, 320, 160, &self.ed),
                true => Layout::of_role(Role::Tracks, 320, 160 - self.ph(), &self.ed),
            }
        }
        fn source_at(&self) -> SourceAt {
            let preview = if self.split { Layout::of_role(Role::Preview, 320, self.ph(), &self.ed) } else { Layout::of_role(Role::Preview, 320, 160, &self.ed) };
            SourceAt { help: false, face: self.layout().with_message(false), preview: preview.with_message(false) }
        }
        fn from(&self, got: u32) -> Surfaces {
            match self.split {
                false => Surfaces { got: Some(got), ..Surfaces::default() },
                true => Surfaces { got: Some(got), face: Some(1), preview: Some(0), tracks: Some(1), bin: None },
            }
        }
        /// One input through the order: the source rows answered by their core fns (the sounds recorded), every other row
        /// declining but the band, which takes nothing (`false`).
        fn on(&mut self, input: Input, got: u32) -> bool {
            let ev = Event { input: Some(input), from: self.from(got) };
            let (at, l, dy) = (self.source_at(), self.layout(), self.ph() as f64);
            let p = NoPeaks;
            let split = self.split;
            let (st, ed, sounds) = (&mut self.st, &mut self.ed, &mut self.sounds);
            dispatch(&ev, |road| match road {
                Road::SourceScrub => source_scrub(&ev, st, ed, &at).map(|s| {
                    sounds.push(s.effect());
                    s.repaint
                }),
                Road::SourceRuler => source_ruler(&ev, st, ed, &at).map(|s| {
                    sounds.push(s.effect());
                    s.repaint
                }),
                Road::SourceDrag => source_drag(&ev, st, ed, &At { layout: l, peaks: &p, split, meter: None }, dy).map(|d| match d {
                    SourceDragged::Released(Some(r)) => {
                        if let ReleaseArm::Commit(d) = r.arm {
                            d.finish(ed).unwrap(); // the host's ONE `finish_drag`
                        }
                        true
                    }
                    _ => true,
                }),
                Road::Band => Some(false),
                _ => None,
            })
        }
        fn at(&self) -> Option<i64> {
            self.ed.source.as_ref().map(|m| m.at)
        }
        fn y0(&self, role: Role) -> f64 {
            let l = if role == Role::Preview { self.source_at().preview } else { self.source_at().face };
            src_ruler_band(l).unwrap().0 as f64
        }
    }

    fn btn(down: bool, x: f64, y: f64) -> Input<'static> {
        if down { Input::Press { x, y, mods: Mods::Known(0) } } else { Input::Release { x, y, mods: Mods::Known(0) } }
    }

    /// `striasourcescrub_drag_seeks_the_source_per_move` (stria nle_face.rs): the press on the strip then moves scrub the source
    /// per tick (any y, x clamped); the release does the last seek and is taken; a later strip move is not the scrub's; the
    /// timeline playhead, undo and the document stay. Each step sounds through the one burst.
    #[test]
    fn facesource_scrub_as_host() {
        let mut f = Face::new(false);
        let tl0 = f.ed.timeline.clone();
        let y0 = f.y0(Role::Whole);
        f.ed.load_source(SourceId(1), &[]).unwrap();
        assert!(f.on(btn(true, 32.0, y0 + 1.0), 0));
        assert_eq!((f.at(), f.st.src_scrub, &f.sounds[..]), (Some(5), Some(Role::Whole), &[Effect::SourceScrub(0)][..]));
        assert!(f.on(Input::Move { x: 160.0, y: 2.0 }, 0), "any y");
        assert_eq!((f.at(), f.sounds.last()), (Some(25), Some(&Effect::SourceScrub(5))));
        assert!(!f.on(Input::Move { x: 161.0, y: 2.0 }, 0), "the same tick: no repaint");
        assert!(f.on(btn(false, 400.0, 2.0), 0), "the release is taken");
        assert_eq!((f.at(), f.st.src_scrub), (Some(49), None), "x clamped to the strip's width");
        let n = f.sounds.len();
        f.on(Input::Move { x: 32.0, y: y0 + 1.0 }, 0);
        assert_eq!((f.at(), f.sounds.len()), (Some(49), n), "the scrub ended");
        assert_eq!((f.ed.playhead, &f.ed.timeline, f.ed.undo_depth()), (0, &tl0, 0));
    }

    /// `striasourcescrub_drag_on_the_split_preview`: on the split preview Surface the press, its moves and its release scrub the
    /// source; a move from the tracks Surface is not the strip's.
    #[test]
    fn facesource_scrub_split_as_host() {
        let mut f = Face::new(true);
        f.ed.load_source(SourceId(1), &[]).unwrap();
        let p0 = f.y0(Role::Preview);
        assert!(f.on(btn(true, 80.0, p0 + 1.0), 0));
        assert_eq!((f.at(), f.st.src_scrub), (Some(12), Some(Role::Preview)));
        assert!(f.on(Input::Move { x: 160.0, y: 5.0 }, 0));
        assert_eq!(f.at(), Some(25));
        f.on(Input::Move { x: 0.0, y: 5.0 }, 1);
        assert_eq!(f.at(), Some(25), "the tracks Surface's move is not the strip's");
        assert!(f.on(btn(false, 0.0, 5.0), 0));
        assert_eq!((f.at(), f.st.src_scrub, f.ed.playhead), (Some(0), None, 0));
    }

    /// The host's `striasourcescrubsnap_*` fixture: B marked 10..40, the source at 0.
    fn marked() -> (Face, f64) {
        let mut f = Face::new(false);
        f.ed.load_source(SourceId(1), &[]).unwrap();
        f.ed.source.as_mut().unwrap().marks = (Some(10), Some(40));
        let y = f.y0(Role::Whole) + 1.0;
        (f, y)
    }

    /// `striasourcescrubsnap_snaps_to_marks_and_ends`, `_alt_at_the_press_turns_it_off`, `_bare_click_seeks_snapped`.
    #[test]
    fn facesource_snap_as_host() {
        let (mut f, y) = marked();
        assert!(f.on(btn(true, 60.0, y), 0));
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(10), Some(10)), "raw 9, 4 px from the in mark");
        f.on(Input::Move { x: 70.0, y: 2.0 }, 0);
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(10), Some(10)));
        assert!(f.on(Input::Move { x: 70.2, y: 2.0 }, 0), "the guide went off at the same tick: repaint");
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(10), None));
        assert!(f.on(Input::Move { x: 75.0, y: 2.0 }, 0));
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(11), None));
        assert!(f.on(Input::Move { x: 252.0, y: 2.0 }, 0));
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(40), Some(40)), "raw 39, 4 px from the out mark");
        assert!(f.on(Input::Move { x: 3.0, y: 2.0 }, 0));
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(0), Some(0)), "the reel's start");
        assert!(f.on(Input::Move { x: 316.0, y: 2.0 }, 0));
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(49), Some(49)), "the reel's last tick");
        f.on(Input::Move { x: 400.0, y: 2.0 }, 0);
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(49), None), "past the strip: clamped, no snap");
        assert!(f.on(btn(false, 400.0, 2.0), 0));
        assert_eq!((f.st.src_scrub, f.ed.playhead, f.ed.undo_depth()), (None, 0, 0));

        let (mut f, y) = marked();
        assert!(f.on(Input::Press { x: 60.0, y, mods: Mods::Known(crate::keys::ALT) }, 0));
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(9), None));
        assert!(f.on(Input::Move { x: 252.0, y: 2.0 }, 0));
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(39), None));
        assert!(f.on(btn(false, 252.0, 2.0), 0));
        assert!(f.on(btn(true, 60.0, y), 0));
        assert_eq!((f.at(), f.st.src_snap.guide), (Some(10), Some(10)));

        let (mut f, y) = marked();
        assert!(f.on(Input::Click { x: 60.0, y }, 0));
        assert_eq!((f.at(), f.st.src_snap.guide, f.st.src_scrub), (Some(10), Some(10), None));
    }

    /// `striasourcedrag_split_preview_surface_drop`: the preview Surface's press, move and release drop B 1..3 onto V1 and A1
    /// at 15 (Overwrite) in one undo step, the pointer keeping the raw Surface pixels; unloaded, the preview press is no road.
    #[test]
    fn facesource_drag_split_as_host() {
        let mut f = Face::new(true);
        f.ed.load_source(SourceId(1), &[Kind::Video, Kind::Audio]).unwrap();
        f.ed.source.as_mut().unwrap().marks = (Some(1), Some(3));
        let tl0 = f.ed.timeline.clone();
        let ph = f.ph() as f64;
        let (x, yt) = f.layout().point(0, 15);
        assert!(f.on(Input::Press { x: 20.0, y: 10.0, mods: Mods::Known(crate::keys::ALT) }, 0));
        assert_eq!(f.st.drag.map(|d| d.kind), Some(DragKind::Source));
        assert!(f.on(Input::Move { x, y: yt + ph }, 0));
        assert_eq!(f.st.pointer, Some((x, yt + ph)), "the raw Surface pixels");
        assert!(f.on(btn(false, x, yt + ph), 0));
        let c = Clip::new(SourceId(1), 1, 3, 15);
        let laid: Timeline = tl0.place(0, c, Mode::Overwrite).unwrap().place(1, c, Mode::Overwrite).unwrap().link_laid(&[0, 1], c);
        assert_eq!(f.ed.timeline, laid);
        assert_eq!((f.ed.undo_depth(), f.st.drag.is_none()), (1, true));
        f.ed.source = None;
        assert!(!f.on(btn(true, 20.0, 10.0), 0));
        assert!(f.st.drag.is_none());
    }
}
