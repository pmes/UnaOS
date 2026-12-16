// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor face's INPUT ORDER (FACECORE 4b-iii-a, STRIAFACEBIN, LEDGER SR1309): the order in which a face offers one input
//! to its pointer interceptors and then to the band roads, as data ([`ORDER`]) and ONE walk over it ([`dispatch`]),
//! transcribed from stria nle_face.rs `Face::on` (the host face's sequence at d1e73a210); and the first interceptors' bodies:
//! the pointer leaving for another Surface ([`leave`]) and the stale header hold a press drops ([`drop_stale_grab`]).
//!
//! CHARTER: Stria — shared-core. A child of [`super`] (the face core both Stria faces run). A second face cannot order the
//! roads differently: it answers each row [`dispatch`] offers it, in [`ORDER`]. A row whose road the core holds is answered
//! by calling the core's fn ([`leave`], [`drop_stale_grab`], [`super::source_scrub`], [`super::source_ruler`],
//! [`super::source_drag`], [`super::bin`], [`super::xform_split`], [`super::preview_meter`], [`super::crop`], [`super::xform`],
//! [`super::preview_history`], [`super::history`]); [`Road::Takes`] is answered by the core itself; after STRIAFACEBINC
//! (SR1311) only two rows are the face's own: [`Road::Rest`] (the note, watch, preview-resize, help, clipboard, help-typing and
//! entry roads: 4c HELP-ENTRY-NOTES and the platform's watch) and [`Road::Band`]'s non-pointer arms (its pointer arms are the
//! core's). A face that lacks a road answers its row `None`.

use super::{hover_moved, hovered_clip, track_drop, Input, State};
use crate::editor::EditorState;
use crate::view::Layout;

/// Which Surface an input came from, by the face's Surface numbers (the host's tetra numbers): `got` the input's, `face` the
/// face's own (the tracks Surface when split), `preview` / `tracks` the split's (both `None` unsplit), `bin` the source bin's
/// (STRIAFACEBINB SR1310; `None`: the face has no bin). `Default` (all `None`) is a face with one unnumbered surface, the
/// kernel Player's band: every input is its own, no input leaves it, and it has no bin.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Surfaces {
    pub got: Option<u32>,
    pub face: Option<u32>,
    pub preview: Option<u32>,
    pub tracks: Option<u32>,
    pub bin: Option<u32>,
}

impl Surfaces {
    /// SURFACEID (SR332): whether the face reads this input: every input when the face or the input has no number, else the
    /// face's own Surface's, and (NLE2-SURFACERESIZE SR339) a resize of the split preview's.
    pub fn takes(&self, input: Option<&Input>) -> bool {
        match (self.face, self.got) {
            (Some(want), Some(got)) => want == got || (self.preview == Some(got) && matches!(input, Some(Input::Resize { .. }))),
            _ => true,
        }
    }
}

/// One input as the order reads it: the core input (`None` for a message the core has no input for, e.g. a key, an aux button
/// or a pinch, which may still carry a Surface) and where it came from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event<'a> {
    pub input: Option<Input<'a>>,
    pub from: Surfaces,
}

/// A row of the input order ([`ORDER`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Road {
    /// STRIACLIPINFOHOVERLEAVE (SR9909): another Surface's pointer clears the face's pointer: the core's [`leave`].
    Leave,
    /// STRIATRACKORDERDRAGSTALE (SR10022): any press drops a stale header hold, whichever road takes it: the core's
    /// [`drop_stale_grab`]; never answers (the walk goes on).
    StaleGrab,
    /// STRIASOURCESCRUB (SR9114): the live source scrub's move / release: the core's [`super::source_scrub`].
    SourceScrub,
    /// STRIASOURCEPLAY: the source strip's press / click: the core's [`super::source_ruler`].
    SourceRuler,
    /// STRIASOURCEDRAG (SR9081): the split preview's source drag: the core's [`super::source_drag`].
    SourceDrag,
    /// STRIAXFORMALIGNED (SR9126): the split preview's pointer kept for the placement hover: the core's [`super::xform_split`]
    /// (STRIAFACEBINC 4b-iii-c, SR1311, as the five rows below).
    XformSplit,
    /// STRIAPROJECTBIN (SR885): the bin Surface's pointer and the bin carry: the core's [`super::bin`] (STRIAFACEBINB 4b-iii-b,
    /// SR1310); a face with no bin answers nothing there.
    Bin,
    /// The split preview's latched master meter: the core's [`super::preview_meter`] (the latch itself is the face's, 4e).
    PreviewMeter,
    /// STRIACROPMORE (SR960): the crop drag on the preview picture: the core's [`super::crop`].
    Crop,
    /// STRIAXFORMTHREE (SR9033): the placement drag on the preview picture: the core's [`super::xform`].
    Xform,
    /// STRIAHISTORYSPLIT (SR9056): the history line picked on the split preview: the core's [`super::preview_history`].
    PreviewHistory,
    /// SURFACEID (SR332): another Surface's pointer goes no further: answered by the core ([`Surfaces::takes`]), never offered.
    Takes,
    /// STRIAUNDOMORE (SR973): the noted history line: the core's [`super::history`] picks on a press / click-only click and,
    /// since STRIAFACEHISTORY (SR1318), answers the clear on the face's word, a key and select-all (`Picked::Clear`); the face
    /// performs it (its note cleared, the input re-offered from the top). The note's storage is the face's one note (4c-v).
    HistoryPick,
    /// The face's note, watch, preview-resize, help, clipboard and entry-line roads, in that order. The help is the core's
    /// [`super::help_input`] (its pointer and its typing, one fn since STRIAFACEHELP SR1316: the host's `help_type_input`
    /// folded in; `clipboard_key`, which sat between them, takes neither's inputs). Still the host's: the notes
    /// (`laid_clear`, `clear_note`: 4c-v NOTES), the watch (`watch_sources`: the platform's file stamps), the preview resize
    /// (`on_preview_resize`: the host canvas), the clipboard (`clipboard_key`: the platform's copy / paste messages). The entry
    /// line is the core's [`super::entry_input`] (STRIAFACEENTRY SR1317), after the help: the help shown takes the typing first.
    Rest,
    /// The band: the click, the resize, the press, release, move, wheel, zoom, select-all and keys (the host's message match;
    /// its pointer arms are the core's [`super::click`], [`super::press`], [`super::release`], [`super::drag_move`],
    /// [`super::scroll`]). Answers every input it is offered.
    Band,
}

/// THE input order (first answer wins), the host face's `Face::on` sequence.
pub const ORDER: [Road; 15] = [Road::Leave, Road::StaleGrab, Road::SourceScrub, Road::SourceRuler, Road::SourceDrag, Road::XformSplit, Road::Bin, Road::PreviewMeter, Road::Crop, Road::Xform, Road::PreviewHistory, Road::Takes, Road::HistoryPick, Road::Rest, Road::Band];

/// One input through the face: [`ORDER`] walked, each row but [`Road::Takes`] offered to `offer` (the face answers it: `Some`
/// the input's answer, `None` go on), the first answer returned; [`Road::Takes`] is the core's (an input the face does not
/// read is `false` there). `false` when no row answers.
pub fn dispatch(ev: &Event, mut offer: impl FnMut(Road) -> Option<bool>) -> bool {
    for road in ORDER {
        if road == Road::Takes {
            if !ev.from.takes(ev.input.as_ref()) {
                return false;
            }
            continue;
        }
        if let Some(r) = offer(road) {
            return r;
        }
    }
    false
}

/// STRIACLIPINFOHOVERLEAVE (SR9909): a numbered input from another Surface (not a resize) while the face knows a pointer, no
/// drag and no source scrub live: the pointer goes (`l` the face's layout). `true` when that ended a dwelt hover with labels
/// on: the face then offers the input again from the top and takes it (its hover line goes).
///
/// On a face with one surface ([`Surfaces::default`]: the kernel Player's band) no input comes from another Surface, so this
/// never fires there: the platform's fact, not a second behaviour (seat, SR1309).
pub fn leave(ev: &Event, st: &mut State, ed: &EditorState, l: &Layout, labels: bool) -> bool {
    let (Some(want), Some(got)) = (ev.from.face, ev.from.got) else { return false };
    if got == want || st.pointer.is_none() || st.drag.is_some() || st.src_scrub.is_some() || matches!(ev.input, Some(Input::Resize { .. })) {
        return false;
    }
    let was = hovered_clip(st, ed, l);
    st.pointer = None;
    hover_moved(st, ed, l, was) && labels
}

/// What dropping the header hold did: `noted` a live drop note stood (the face clears it), `held` a hold was dropped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Dropped {
    pub noted: bool,
    pub held: bool,
}

/// STRIATRACKORDERDRAGSTALE (SR10022): drop the held header (`l` the face's layout, the drop note's target read first).
pub fn drop_track_grab(st: &mut State, ed: &EditorState, l: &Layout) -> Dropped {
    let noted = track_drop(st, ed, l).is_some();
    Dropped { noted, held: st.track_grab.take().is_some() }
}

/// STRIATRACKORDERDRAGSTALE (SR10022): a press, whichever road takes it, drops a stale header hold; any other input nothing.
pub fn drop_stale_grab(ev: &Event, st: &mut State, ed: &EditorState, l: &Layout) -> Dropped {
    match ev.input {
        Some(Input::Press { .. }) => drop_track_grab(st, ed, l),
        _ => Dropped::default(),
    }
}

// ---- STRIAFACEBIN (LEDGER SR1309): the input order's tests (named tail block) ----
// `ORDER` is the order's ONE written form; `HOST_ON` below is the host face's `Face::on` sequence written a second time, and
// the sweep holds `dispatch` to a reference walking any order over the core rows' own fns (the host-held rows are stub claims:
// a declared band on Surface 7; their bodies are the host's until cuts b / c).
#[cfg(test)]
mod faceroute_tests {
    use super::super::facepress_tests::fixture;
    use super::super::{bin, bin_carry_kept_marks, crop, history, preview_history, preview_meter, release, source_drag, source_ruler, source_scrub, xform, xform_split, At, BinAct, BinAt, BinFacts, BinGrab, KeyIn, Mods, Note, Picked, Pictured, PreviewAt, ReleaseArm, SourceAt, SourceDragged, SplitPointer, HOVER_DWELL};
    use super::*;
    use crate::keys;
    use crate::view::{self, DragKind, Role, ROW_LADDER};
    use crate::{Kind, SourceId, Timeline};
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    /// The host face's `Face::on` (nle_face.rs :241-266 at d1e73a210), read a second time.
    const HOST_ON: [Road; 15] = [Road::Leave, Road::StaleGrab, Road::SourceScrub, Road::SourceRuler, Road::SourceDrag, Road::XformSplit, Road::Bin, Road::PreviewMeter, Road::Crop, Road::Xform, Road::PreviewHistory, Road::Takes, Road::HistoryPick, Road::Rest, Road::Band];

    #[test]
    fn faceroute_order_is_the_host_on() {
        assert_eq!(ORDER, HOST_ON);
    }

    /// Condition (b): a recording offer sees the rows in ORDER, Takes never offered, and the walk stops at the first answer.
    #[test]
    fn faceroute_dispatch_offers_in_order_and_stops() {
        let offered: Vec<Road> = ORDER.into_iter().filter(|&r| r != Road::Takes).collect();
        let ev = Event { input: Some(Input::Move { x: 1.0, y: 1.0 }), from: Surfaces::default() };
        for (k, &stop) in offered.iter().enumerate() {
            for answer in [false, true] {
                let mut seen = Vec::new();
                let r = dispatch(&ev, |road| {
                    seen.push(road);
                    (road == stop).then_some(answer)
                });
                assert_eq!((r, &seen[..]), (answer, &offered[..=k]), "stop at {stop:?}");
            }
        }
        let mut seen = Vec::new();
        assert!(!dispatch(&ev, |road| {
            seen.push(road);
            None
        }));
        assert_eq!(seen, offered, "no answer: every row offered once");
        // Takes drops a numbered input from another Surface: nothing after it is offered.
        let foreign = Event { input: Some(Input::Move { x: 1.0, y: 1.0 }), from: Surfaces { got: Some(9), face: Some(1), preview: None, tracks: None, bin: None } };
        let mut seen = Vec::new();
        assert!(!dispatch(&foreign, |road| {
            seen.push(road);
            None
        }));
        let before_takes: Vec<Road> = ORDER.into_iter().take_while(|&r| r != Road::Takes).collect();
        assert_eq!(seen, before_takes);
    }

    /// `Surfaces::takes` against the host's `Face::takes` cases.
    #[test]
    fn faceroute_takes_as_host() {
        let mv = Input::Move { x: 0.0, y: 0.0 };
        let rs = Input::Resize { w: 320, h: 90 };
        let s = |got, face, preview| Surfaces { got, face, preview, tracks: preview.map(|_| 1), bin: None };
        assert!(s(None, None, None).takes(Some(&mv)), "no numbers");
        assert!(s(Some(3), None, None).takes(Some(&mv)), "the face has no number");
        assert!(s(None, Some(1), None).takes(Some(&mv)), "the input has no number");
        assert!(s(Some(1), Some(1), Some(0)).takes(Some(&mv)), "own");
        assert!(!s(Some(0), Some(1), Some(0)).takes(Some(&mv)), "the preview's pointer");
        assert!(s(Some(0), Some(1), Some(0)).takes(Some(&rs)), "the preview's resize");
        assert!(!s(Some(9), Some(1), Some(0)).takes(Some(&rs)), "another Surface's resize");
        assert!(!s(Some(9), Some(1), None).takes(None), "another Surface's input-less message");
    }

    // ---- the sweep ----

    /// A Surface configuration of the face: unsplit unnumbered, unsplit numbered 4, split preview 0 / tracks 1, split preview ==
    /// tracks 0 / 0, and (STRIAFACEBINB SR1310) split 0 / 1 with the bin on Surface 2.
    #[derive(Clone, Copy, Debug)]
    struct Conf {
        face: Option<u32>,
        split: Option<(u32, u32)>,
        bin: Option<u32>,
    }

    const CONFS: [Conf; 5] = [Conf { face: None, split: None, bin: None }, Conf { face: Some(4), split: None, bin: None }, Conf { face: Some(1), split: Some((0, 1)), bin: None }, Conf { face: Some(0), split: Some((0, 0)), bin: None }, Conf { face: Some(1), split: Some((0, 1)), bin: Some(2) }];

    /// The bin Surface's canvas in the bin configuration: three rows of the four sources (the thumb shows).
    const BIN_CANVAS: (u32, u32) = (320, 54);

    /// The sweep's file facts: no facts line, nothing lost, every source feeds video and audio.
    struct Files;
    impl BinFacts for Files {
        fn facts(&self, _tl: &Timeline, _id: SourceId) -> Option<String> {
            None
        }
        fn lost(&self, _tl: &Timeline, _row: usize) -> bool {
            false
        }
        fn feeds(&self, _src: SourceId, _kind: Kind) -> bool {
            true
        }
    }

    /// The Surface numbers an input is swept from: none, each of the face's, and two foreign ones (7: the stub rows' Surface).
    fn gots(c: Conf) -> Vec<Option<u32>> {
        let mut v = vec![None, Some(7), Some(9)];
        v.extend(c.face.map(Some));
        v.extend(c.bin.map(Some));
        if let Some((p, t)) = c.split {
            v.extend([Some(p), Some(t)]);
        }
        v.sort();
        v.dedup();
        v
    }

    /// The face's canvases: the face's own `(role, w, h)` and the preview Surface's height (`dy`).
    fn canvases(ed: &EditorState, c: Conf) -> ((Role, u32, u32), u32) {
        let ph = Layout::of(320, 160, ed).preview_h.max(1);
        match c.split {
            None => ((Role::Whole, 320, 160), ph),
            Some(_) => ((Role::Tracks, 320, (160 - ph).max(1)), ph),
        }
    }

    /// The host face's `Face::layout` on configuration `c`.
    fn face_layout(ed: &EditorState, st: &State, c: Conf) -> Layout {
        let ((role, w, h), _) = canvases(ed, c);
        Layout::of_role(role, w, h, ed).anchor(st.view, ed.playhead).with_headers(st.headers, ed).with_rows(role, ROW_LADDER[st.row_step.min(ROW_LADDER.len() - 1)]).with_row0(st.row0)
    }

    /// The host face's facts for the source roads (`layout_for(role).with_message(labels)`; labels off).
    fn source_at(ed: &EditorState, st: &State, c: Conf) -> SourceAt {
        let (_, ph) = canvases(ed, c);
        let preview = match c.split {
            Some(_) => Layout::of_role(Role::Preview, 320, ph, ed),
            None => Layout::of_role(Role::Preview, 320, 160, ed),
        };
        SourceAt { help: false, face: face_layout(ed, st, c).with_message(false), preview: preview.with_message(false) }
    }

    struct NoPeaks;
    impl view::PeakSource for NoPeaks {
        fn peaks(&self, _src: SourceId) -> Option<&view::Peaks> {
            None
        }
        fn gain_q16(&self, _cdb: i32) -> i64 {
            1 << 16
        }
    }

    /// One swept scene: the states, the configuration and whether labels are on.
    #[derive(Clone)]
    struct Scene {
        ed: EditorState,
        st: State,
        conf: Conf,
        labels: bool,
        /// STRIAFACEBINC (SR1311): the rendered still's size, the master meter latched, the face's note.
        still: Option<(u32, u32)>,
        master: bool,
        note: Option<&'static str>,
    }

    /// The picture the sweep's face renders (its `PreviewAt::picture` answer): wide, so its right edge's crop grab reaches the
    /// master meter's bar at the band's right edge.
    const PIC: (u32, u32) = (640, 80);
    /// The history line's redo separator (the host's history text).
    const SEP: &str = " || redo: ";
    /// The sweep's history note: one undo entry, one redo entry.
    const HISTORY: &str = "history: 1 track+ video || redo: r1 track+ audio";

    /// The picture state one event carries across the rows (the host's still): its size, and how often the picture was asked.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Pic {
        still: Option<(u32, u32)>,
        calls: usize,
    }

    /// The face's preview layout on configuration `c` (`Face::layout_for(Role::Preview)`).
    fn preview_layout(ed: &EditorState, c: Conf) -> Layout {
        match c.split {
            Some(_) => Layout::of_role(Role::Preview, 320, canvases(ed, c).1, ed),
            None => Layout::of_role(Role::Preview, 320, 160, ed),
        }
    }

    /// The picture's rect on the layout a picture press reads (labels as the scene's).
    fn picture_rect(ed: &EditorState, st: &State, sc_conf: Conf, labels: bool) -> (Layout, crate::Place) {
        let l = match sc_conf.split {
            Some(_) => preview_layout(ed, sc_conf),
            None => face_layout(ed, st, sc_conf),
        }
        .with_message(labels);
        (l, crate::SizePolicy::Letterbox.place(PIC.0 as usize, PIC.1 as usize, l.w as usize, l.preview_h as usize))
    }

    fn loaded(ed: &mut EditorState) {
        ed.load_source(SourceId(1), &[Kind::Video, Kind::Audio]).unwrap();
        ed.source.as_mut().unwrap().marks = (Some(1), Some(3));
    }

    /// The scenes per configuration: nothing loaded, B loaded (marks 1..3), a live source scrub (by the configuration's role),
    /// a live Source drag, a held header, a pointer dwelt over A@25 (labels on and off), buttons sent.
    fn scenes() -> Vec<Scene> {
        let mut out = vec![];
        for conf in CONFS {
            let base = |f: &dyn Fn(&mut EditorState, &mut State), labels: bool| {
                let mut tl = fixture();
                if conf.bin.is_some() {
                    tl.add_source("C", 50); // two reels on no track: four bin rows, the unused lay
                    tl.add_source("D", 40);
                }
                let mut ed = EditorState::new(tl);
                let mut st = State::default();
                f(&mut ed, &mut st);
                Scene { ed, st, conf, labels, still: None, master: false, note: None }
            };
            out.push(base(&|_, _| {}, false));
            out.push(base(&|ed, _| loaded(ed), false));
            out.push(base(&|ed, st| {
                loaded(ed);
                st.src_scrub = Some(if conf.split.is_some() { Role::Preview } else { Role::Whole });
            }, false));
            out.push(base(&|ed, st| {
                loaded(ed);
                st.buttons = true;
            }, false));
            let mut d = base(&|ed, _| loaded(ed), false);
            let l = face_layout(&d.ed, &d.st, conf);
            let y = if conf.split.is_some() { 10.0 - canvases(&d.ed, conf).1 as f64 } else { 10.0 }; // the preview press, in the face's pixels
            d.st.drag = view::Drag::begin_source(&d.ed, l, 20.0, y, false, false);
            assert_eq!(d.st.drag.map(|d| d.kind), Some(DragKind::Source), "{conf:?}");
            out.push(d);
            out.push(base(&|ed, st| {
                st.headers = true;
                st.track_grab = Some(0);
                ed.select(0, 0).unwrap();
            }, false));
            if conf.bin.is_some() {
                // STRIAFACEBINB (SR1310): a row range armed on B, the thumb grabbed, a live bin carry.
                out.push(base(&|_, st| {
                    st.bin = super::super::BinState { buttons: true, top: 0, wheel: 0, grab: Some(BinGrab::Range { row: 1, x0: 20, x: 20 }) };
                }, false));
                out.push(base(&|_, st| {
                    st.bin = super::super::BinState { buttons: true, top: 1, wheel: 0, grab: Some(BinGrab::Thumb { off: 3 }) };
                }, false));
                let mut c = base(&|ed, _| loaded(ed), false);
                let l = face_layout(&c.ed, &c.st, conf);
                c.st.drag = view::Drag::begin_source(&c.ed, l, 20.0, 10.0 - canvases(&c.ed, conf).1 as f64, false, false);
                assert_eq!(c.st.drag.map(|d| d.kind), Some(DragKind::Source), "{conf:?}");
                c.st.bin_carried = true;
                out.push(c);
            }
            // STRIAFACEBINC (SR1311): the preview picture: a still and A@0 selected (crop handles), the same with no still yet
            // (the picture asked), A placed at half scale (the placement rect), a live crop drag, a live placement drag, the
            // master latched, the history note shown with labels on.
            let pictured = |placed: bool, still: bool| {
                let mut sc = base(&|ed, _| {
                    ed.select(0, 0).unwrap();
                    if placed {
                        ed.timeline.tracks[0].clips[0].xform = crate::Xform { x: 0, y: 0, s: 600 }; // from the picture's corner: its edges' crop grab overlaps the rect
                    }
                }, false);
                sc.still = still.then_some(PIC);
                sc.master = true;
                sc
            };
            out.push(pictured(false, true));
            out.push(pictured(false, false));
            out.push(pictured(true, true));
            let mut c = pictured(false, true);
            let (l, q) = picture_rect(&c.ed, &c.st, conf, false);
            c.st.crop_drag = view::CropDrag::begin(&c.ed, l, PIC.0, PIC.1, q.dst.x as f64 + 0.5, (q.dst.y + q.dst.h / 2) as f64);
            assert!(c.st.crop_drag.is_some(), "{conf:?}: a crop drag on the picture's left edge");
            out.push(c);
            let mut c = pictured(true, true);
            let (l, q) = picture_rect(&c.ed, &c.st, conf, false);
            let (cx, cy) = (q.dst.x as f64 + q.dst.w as f64 * 0.5, q.dst.y as f64 + q.dst.h as f64 * 0.5);
            c.st.xform_drag = view::XformDrag::begin_nosnap(&c.ed, l, PIC.0, PIC.1, cx, cy, false);
            assert!(c.st.xform_drag.is_some(), "{conf:?}: a placement drag inside the placed rect");
            out.push(c);
            let mut c = base(&|_, _| {}, false);
            c.master = true;
            out.push(c);
            let mut c = base(&|ed, _| {
                assert!(matches!(ed.verb("track+ video"), Some(Ok(()))));
                assert!(matches!(ed.verb("track+ audio"), Some(Ok(()))));
                assert!(matches!(ed.verb("undo"), Some(Ok(()))));
            }, true);
            c.note = Some(HISTORY);
            out.push(c);
            for labels in [false, true] {
                let mut h = base(&|_, _| {}, labels);
                let l = face_layout(&h.ed, &h.st, conf);
                h.st.pointer = Some((l.x_of(27) as f64 + 0.5, l.tracks_y as f64 + 4.0));
                let c = hovered_clip(&h.st, &h.ed, &l).expect("over A@25");
                h.st.hover_ticks = Some((c, HOVER_DWELL));
                out.push(h);
            }
        }
        out
    }

    /// The host-held row's stub claim (after STRIAFACEBINC SR1311 only `Rest`): it answers `Some(true)` on Surface 7 inside its
    /// own 40 px column; the band answers every input it is offered (`Some(false)`), as the host's match does.
    fn stub(road: Road, ev: &Event) -> Option<bool> {
        let host = [Road::Rest];
        if road == Road::Band {
            return Some(false);
        }
        let i = host.iter().position(|&r| r == road)?;
        let x = match ev.input? {
            Input::Press { x, .. } | Input::Click { x, .. } | Input::Move { x, .. } | Input::Release { x, .. } => x,
            _ => return None,
        };
        (ev.from.got == Some(7) && (x / 40.0) as usize == i).then_some(true)
    }

    /// Row `road`'s answer on `ev` (the core rows' own fns, the stub for the host's), writing the states as the face would.
    fn answer(road: Road, ev: &Event, sc: &Scene, st: &mut State, ed: &mut EditorState, pic: &mut Pic) -> Option<bool> {
        let l = face_layout(ed, st, sc.conf);
        let split = sc.conf.split.is_some();
        let pl = preview_layout(ed, sc.conf);
        let calls = core::cell::Cell::new(0);
        let mut picture = |_: &EditorState| {
            calls.set(calls.get() + 1);
            Some(PIC)
        };
        let mut at = PreviewAt { help: false, labels: sc.labels, split, face: l, preview: pl, role: if split { Role::Tracks } else { Role::Whole }, master: sc.master, still: pic.still, picture: &mut picture };
        let hit = |t: &str, x: f32| ((x.max(0.0) / 6.0) as usize).min(t.len()); // a 6 px fixed-width face
        let note = Note { text: sc.note, shown: sc.note.is_some(), sep: SEP, hit: sc.labels.then_some(&hit as &dyn Fn(&str, f32) -> usize) };
        let picked = |p: Picked| !matches!(p, Picked::Off);
        let pictured = |p: Pictured| match p {
            Pictured::Moved(r) => r,
            _ => true,
        };
        let r = match road {
            Road::XformSplit => xform_split(ev, st, ed, &at).map(|s| match s {
                SplitPointer::Repaint(r) => r,
                SplitPointer::Reoffer => true,
            }),
            Road::PreviewMeter => preview_meter(ev, &at).map(|m| m != super::super::Meter::Pressed),
            Road::Crop => crop(ev, st, ed, &mut at).map(pictured),
            Road::Xform => xform(ev, st, ed, &mut at).map(pictured),
            Road::PreviewHistory => preview_history(ev, st, ed, &at, &note).map(picked),
            Road::HistoryPick => history(ev, st, ed, &at, &note).map(picked),
            _ => {
                let still = at.still;
                drop(at);
                pic.still = still;
                return answer_rest(road, ev, sc, st, ed, l);
            }
        };
        let still = at.still;
        drop(at);
        pic.still = still;
        pic.calls += calls.get();
        r
    }

    /// The rows before STRIAFACEBINC's (the source, bin, leave, stale-grab, takes rows and the stubs).
    fn answer_rest(road: Road, ev: &Event, sc: &Scene, st: &mut State, ed: &mut EditorState, l: Layout) -> Option<bool> {
        match road {
            Road::Leave => leave(ev, st, ed, &l, sc.labels).then_some(true),
            Road::StaleGrab => {
                let _ = drop_stale_grab(ev, st, ed, &l);
                None
            }
            Road::SourceScrub => source_scrub(ev, st, ed, &source_at(ed, st, sc.conf)).map(|s| s.repaint),
            Road::SourceRuler => source_ruler(ev, st, ed, &source_at(ed, st, sc.conf)).map(|s| s.repaint),
            Road::SourceDrag => {
                let p = NoPeaks;
                let at = At { layout: l, peaks: &p, split: sc.conf.split.is_some(), meter: None };
                let dy = canvases(ed, sc.conf).1 as f64;
                source_drag(ev, st, ed, &at, dy).map(|d| !matches!(d, SourceDragged::Moved(None) | SourceDragged::Released(None)))
            }
            Road::Bin => {
                let p = NoPeaks;
                let ((_, _, th), _) = canvases(ed, sc.conf);
                let at = BinAt { canvas: BIN_CANVAS, view: &view::BinView::default(), src: &Files, tracks: At { layout: l, peaks: &p, split: true, meter: None }, th: th as f64 };
                let b = bin(ev, st, ed, &at)?;
                Some(match b.act {
                    BinAct::Taken(r) => r,
                    BinAct::Moved(m) => m.is_some(),
                    BinAct::Released(r) => {
                        bin_carry_kept_marks(st, ed); // the performer's contract: the release performed, then the kept marks
                        r.is_some()
                    }
                    BinAct::Canvas { .. } | BinAct::Verb(_) | BinAct::Lost(_) | BinAct::LayRefused { .. } | BinAct::Picked { .. } => true,
                })
            }
            Road::Takes => (!ev.from.takes(ev.input.as_ref())).then_some(false),
            _ => stub(road, ev),
        }
    }

    /// The reference: `order` walked, the first row that answers wins (Takes answers `false` for an input the face does not read).
    fn reference(order: &[Road], ev: &Event, sc: &Scene, st: &mut State, ed: &mut EditorState, pic: &mut Pic) -> (Road, bool) {
        for &road in order {
            if let Some(r) = answer(road, ev, sc, st, ed, pic) {
                return (road, r);
            }
        }
        unreachable!("the band answers")
    }

    fn inputs(x: f64, y: f64) -> [Option<Input<'static>>; 14] {
        [
            Some(Input::Press { x, y, mods: Mods::Known(0) }),
            Some(Input::Press { x, y, mods: Mods::Known(keys::ALT) }),
            Some(Input::Click { x, y }),
            Some(Input::Move { x, y }),
            Some(Input::Release { x, y, mods: Mods::Known(0) }),
            Some(Input::Release { x, y, mods: Mods::Known(keys::SHIFT) }), // STRIAFACEBINB (SR1310): the bin's load
            Some(Input::Release { x, y, mods: Mods::Known(keys::CTRL) }), // and its select
            Some(Input::Scroll { dy: 3.0 }),
            Some(Input::Resize { w: 320, h: 160 }),
            Some(Input::Key(KeyIn::Host { name: "Escape", text: false })), // STRIAFACEBINC (SR1311): the picture drags' Escape
            Some(Input::Key(KeyIn::Host { name: "j", text: true })),
            Some(Input::Word("split")), // STRIAFACEHISTORY (SR1318): the word and select-all reach the order as inputs (no row but the history note's takes them)
            Some(Input::SelectAll),
            None,
        ]
    }

    /// The first input of `inputs` that carries no position: swept once per scene and Surface, not per pixel.
    const UNPLACED: usize = 7;

    /// Every swept event: the scene, the event (every second pixel centre of 320 x 160 and the 20 px above it (a bin carry
    /// leaves the bin upward), each input, from each Surface).
    fn sweep(mut f: impl FnMut(&Scene, &Event)) {
        for sc in scenes() {
            let surf = |got| Surfaces { got, face: sc.conf.face, preview: sc.conf.split.map(|s| s.0), tracks: sc.conf.split.map(|s| s.1), bin: sc.conf.bin };
            for got in gots(sc.conf) {
                for yi in -10..80 {
                    for xi in 0..160 {
                        let (x, y) = ((xi * 2) as f64 + 0.5, (yi * 2) as f64 + 0.5);
                        for (k, input) in inputs(x, y).into_iter().enumerate() {
                            if k >= UNPLACED && (xi, yi) != (0, -10) {
                                continue;
                            }
                            f(&sc, &Event { input, from: surf(got) });
                        }
                    }
                }
            }
        }
    }

    /// `dispatch` (over ORDER) equals the reference walking the host's sequence `HOST_ON` in (row, answer, State, EditorState) at every swept event; every core row
    /// answers somewhere; each pinned pair (a core row and a later row it overlaps) beats it somewhere: swapping the pair in the
    /// reference changes an answer.
    #[test]
    fn faceroute_order_table() {
        let swap = |a: Road, b: Road| {
            let mut o = ORDER;
            let (i, j) = (o.iter().position(|&r| r == a).unwrap(), o.iter().position(|&r| r == b).unwrap());
            o.swap(i, j);
            o
        };
        let pins = [(Road::SourceRuler, Road::SourceDrag), (Road::SourceDrag, Road::Takes), (Road::SourceScrub, Road::Takes), (Road::Leave, Road::Band), (Road::Bin, Road::Takes), (Road::Crop, Road::Xform), (Road::Xform, Road::Takes), (Road::PreviewMeter, Road::Crop), (Road::PreviewHistory, Road::Takes), (Road::HistoryPick, Road::Band)];
        let swapped: Vec<[Road; 15]> = pins.iter().map(|&(a, b)| swap(a, b)).collect();
        let mut won: Vec<Road> = Vec::new();
        let mut pinned = [false; 10];
        let mut stale = false;
        sweep(|sc, ev| {
            let (mut st, mut ed) = (sc.st, sc.ed.clone());
            let pic0 = Pic { still: sc.still, calls: 0 };
            let mut pic = pic0;
            let mut row = None;
            let got = dispatch(ev, |road| {
                let r = answer(road, ev, sc, &mut st, &mut ed, &mut pic);
                if r.is_some() {
                    row = Some(road);
                }
                r
            });
            let row = row.unwrap_or(Road::Takes);
            let (mut rst, mut red, mut rpic) = (sc.st, sc.ed.clone(), pic0);
            let want = reference(&HOST_ON, ev, sc, &mut rst, &mut red, &mut rpic); // the host's sequence, so a reorder of ORDER reds here
            assert_eq!((row, got), want, "{ev:?} {:?}", sc.conf);
            assert_eq!((st, &ed, pic), (rst, &red, rpic), "{ev:?} {:?}", sc.conf);
            if !won.contains(&row) {
                won.push(row);
            }
            stale |= sc.st.track_grab.is_some() && st.track_grab.is_none() && matches!(ev.input, Some(Input::Press { .. }));
            for (k, o) in swapped.iter().enumerate() {
                if !pinned[k] {
                    let (mut s2, mut e2, mut p2) = (sc.st, sc.ed.clone(), pic0);
                    pinned[k] = reference(o, ev, sc, &mut s2, &mut e2, &mut p2) != want;
                }
            }
        });
        for r in ORDER {
            assert!(won.contains(&r) || r == Road::StaleGrab, "{r:?} never answers");
        }
        assert!(stale, "the stale grab dropped a hold somewhere");
        assert_eq!(pinned, [true; 10], "{pins:?}");
    }

    /// `Mods::Unknown` at every press AND every release answers as `Known(0)` (row, answer, states); `Known(ALT)` at a press
    /// differs somewhere (the source snap's `off`: the ring cannot take it, A1), and so do `Known(SHIFT)` / `Known(CTRL)` at a
    /// release (the bin's load and select, STRIAFACEBINB SR1310: adding the release's modifiers changed no other road).
    #[test]
    fn faceroute_unknown_mods() {
        let (mut alt_differs, mut shift_differs, mut ctrl_differs) = (false, false, false);
        sweep(|sc, ev| {
            let (x, y, press) = match ev.input {
                Some(Input::Press { x, y, mods: Mods::Known(0) }) => (x, y, true),
                Some(Input::Release { x, y, mods: Mods::Known(0) }) => (x, y, false),
                _ => return,
            };
            let run = |m: Mods| {
                let input = if press { Input::Press { x, y, mods: m } } else { Input::Release { x, y, mods: m } };
                let e = Event { input: Some(input), from: ev.from };
                let (mut st, mut ed, mut pic) = (sc.st, sc.ed.clone(), Pic { still: sc.still, calls: 0 });
                let r = reference(&ORDER, &e, sc, &mut st, &mut ed, &mut pic);
                (r, st, ed, pic)
            };
            let k0 = run(Mods::Known(0));
            assert_eq!(run(Mods::Unknown), k0, "{ev:?}");
            if press {
                alt_differs |= run(Mods::Known(keys::ALT)) != k0;
            } else {
                shift_differs |= run(Mods::Known(keys::SHIFT)) != k0;
                ctrl_differs |= run(Mods::Known(keys::CTRL)) != k0;
            }
        });
        assert!(alt_differs && shift_differs && ctrl_differs, "{alt_differs} {shift_differs} {ctrl_differs}");
    }

    /// Condition (g), SR1311's MEASURE: across the sweep the picture callback (`PreviewAt::picture`, the host's still render) is
    /// called ZERO times on every input that is not a press on the picture's Surface (not under help) with no still rendered,
    /// and at most once on one that is (the crop road's ask is kept for the placement road, as the host keeps its still); it is
    /// asked somewhere. The host's render is not asked more often than before the move.
    #[test]
    fn faceroute_picture_asked_only_on_a_picture_press() {
        let mut asked = false;
        sweep(|sc, ev| {
            let (mut st, mut ed, mut pic) = (sc.st, sc.ed.clone(), Pic { still: sc.still, calls: 0 });
            dispatch(ev, |road| answer(road, ev, sc, &mut st, &mut ed, &mut pic));
            if pic.calls == 0 {
                return;
            }
            asked = true;
            let on_picture = match (ev.from.preview, ev.from.tracks) {
                (Some(p), Some(t)) => ev.from.got == Some(p) && p != t,
                _ => ev.from.takes(ev.input.as_ref()),
            };
            assert!(matches!(ev.input, Some(Input::Press { .. })) && sc.still.is_none() && on_picture, "{ev:?} {:?}", sc.conf);
            assert_eq!(pic.calls, 1, "{ev:?}");
        });
        assert!(asked, "a picture press with no still asks once");
    }

    /// The host test `striaclipinfohoverleave_another_surface_clears_the_pointer` (stria tests/nle.rs), its numbers: split 0 / 1,
    /// a tracks move over B at tick 15; the preview's resize keeps the pointer; the preview's move clears it (no dwell: no
    /// re-offer); a dwelt hover with labels on is re-offered.
    #[test]
    fn faceroute_leave_as_host() {
        let c = CONFS[2];
        let ed = EditorState::new(fixture());
        let mut st = State::default();
        let l = face_layout(&ed, &st, c);
        let (x, y) = (l.x_of(15) as f64 + 0.5, l.tracks_y as f64 + 10.0);
        st.pointer = Some((x, y));
        assert_eq!(hovered_clip(&st, &ed, &l), Some((0, 1)), "the tracks Surface's pointer over B");
        let from = Surfaces { got: Some(0), face: Some(1), preview: Some(0), tracks: Some(1), bin: None };
        assert!(!leave(&Event { input: Some(Input::Resize { w: 320, h: 60 }), from }, &mut st, &ed, &l, false));
        assert_eq!(st.pointer, Some((x, y)), "a resize is not a pointer message");
        assert!(!leave(&Event { input: Some(Input::Move { x: 5.0, y: 5.0 }), from }, &mut st, &ed, &l, false));
        assert_eq!((st.pointer, hovered_clip(&st, &ed, &l)), (None, None), "the pointer went to the preview Surface");
        st.pointer = Some((x, y));
        st.hover_ticks = Some(((0, 1), HOVER_DWELL));
        assert!(leave(&Event { input: Some(Input::Move { x: 5.0, y: 5.0 }), from }, &mut st, &ed, &l, true), "a dwelt hover's line goes: re-offered");
        assert_eq!((st.pointer, st.hover_ticks), (None, None));
    }

    /// The host test `striatrackorderdragstale_intercepted_press_clears_the_hold` (stria tests/nle.rs): headers on, `track+
    /// audio`, A1's header pressed and its release never sent; a press another road takes drops the hold; the release over
    /// A2's header then moves nothing (the click it always was).
    #[test]
    fn faceroute_stale_grab_as_host() {
        let c = CONFS[0];
        let mut ed = EditorState::new(fixture());
        let mut st = State { headers: true, ..State::default() };
        assert!(matches!(ed.verb("track+ audio"), Some(Ok(()))));
        let l = face_layout(&ed, &st, c);
        let mid = |row: usize| l.row_y(row) as f64 + 1.0;
        let p = NoPeaks;
        let at = At { layout: l, peaks: &p, split: false, meter: None };
        let _ = super::super::press(&Input::Press { x: 5.0, y: mid(1), mods: Mods::Known(0) }, &mut st, &mut ed, &at);
        assert_eq!(st.track_grab, Some(1), "A1's header held");
        let (tl1, undo1) = (ed.timeline.clone(), ed.undo_depth());
        let ev = Event { input: Some(Input::Press { x: 5.0, y: mid(2), mods: Mods::Known(0) }), from: Surfaces::default() };
        assert_eq!(drop_stale_grab(&ev, &mut st, &ed, &l), Dropped { noted: false, held: true });
        assert_eq!(st.track_grab, None);
        let r = release(&Input::Release { x: 5.0, y: mid(2), mods: Mods::Known(0) }, &mut st, &mut ed, &at).unwrap();
        assert!(matches!(r.arm, ReleaseArm::Click(_)), "{r:?}");
        assert_eq!((&ed.timeline, ed.undo_depth()), (&tl1, undo1), "nothing moved");
        let mv = Event { input: Some(Input::Move { x: 5.0, y: mid(2) }), from: Surfaces::default() };
        st.track_grab = Some(1);
        assert_eq!(drop_stale_grab(&mv, &mut st, &ed, &l), Dropped::default(), "only a press drops it");
        assert_eq!(st.track_grab, Some(1));
    }

    /// The seam: `word` takes no resize; each core road answers nothing to the inputs it does not take and leaves State as it was.
    #[test]
    fn faceroute_input_seam() {
        let ed0 = {
            let mut ed = EditorState::new(fixture());
            loaded(&mut ed);
            ed
        };
        assert_eq!(super::super::word(&Input::Resize { w: 1, h: 1 }, &super::super::Keymap::default(), &super::super::KEYS), None);
        let c = CONFS[0];
        let st0 = State::default();
        for input in [Some(Input::Scroll { dy: 3.0 }), Some(Input::Resize { w: 320, h: 160 }), None] {
            let ev = Event { input, from: Surfaces::default() };
            let (mut st, mut ed) = (st0, ed0.clone());
            let l = face_layout(&ed, &st, c);
            assert!(!leave(&ev, &mut st, &ed, &l, true));
            assert_eq!(drop_stale_grab(&ev, &mut st, &ed, &l), Dropped::default());
            assert_eq!(source_scrub(&ev, &mut st, &mut ed, &source_at(&ed0, &st0, c)), None);
            assert_eq!(source_ruler(&ev, &mut st, &mut ed, &source_at(&ed0, &st0, c)), None);
            let p = NoPeaks;
            assert_eq!(source_drag(&ev, &mut st, &mut ed, &At { layout: l, peaks: &p, split: false, meter: None }, 0.0), None);
            assert_eq!((st, &ed), (st0, &ed0), "{input:?}");
        }
    }
}
