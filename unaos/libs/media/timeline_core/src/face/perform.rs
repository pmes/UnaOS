// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! What a face performs after the core answered (STRIAUNITEDK, LEDGER SR10259).
//!
//! CHARTER: Stria — shared-core. The core answers a press ([`super::Pressed`]), a move ([`super::Moved`]), a release
//! ([`super::ReleaseArm`]), a click ([`super::Clicked`]) and a word ([`crate::editor::EditorState::verb`]); this module
//! says, as data, what the face must then do ([`Plan`]): repaint, save the document, show the picture at a tick, sound an
//! effect. Both Stria faces read it: the host face (`stria::nle_face`: its picture is painted at the playhead and its save
//! is its dirty flag over the same change, so it reads `repaint` and `sound`) and the on-UnaOS face (the kernel Player's
//! EDL mode: its document is a file its job re-reads and its picture is a job restarted at a tick, so it performs all
//! four). A release's `Commit` arm is PERFORMED here ([`commit`]: the ONE `Drag::finish` and its notes, STRIAFACENOTES
//! SR1320). The kernel's tick <-> millisecond pair ([`out_ms`], [`ms_tick`]) and the drag's snap word ([`snap_word`]) live
//! here too, so no face carries a second copy.

use super::{Clicked, Effect, Moved, Pressed, ReleaseArm};
use crate::editor::EditorState;
use crate::view::Drag;
use crate::{EditError, Timebase};

/// What a face must do after an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Plan {
    /// The band / surface repaints.
    pub repaint: bool,
    /// The document changed: a face whose document is a file writes it.
    pub save: bool,
    /// The picture must show this tick (a face whose picture is a job restarts it there).
    pub seek: Option<i64>,
    /// The sound the face plays once.
    pub sound: Option<Effect>,
}

const REPAINT: Plan = Plan { repaint: true, save: false, seek: None, sound: None };

/// After a press. A press changes no document: `save` is always false.
pub fn pressed(p: &Pressed, ed: &EditorState) -> Plan {
    match p {
        Pressed::Taken(r) => Plan { repaint: *r, ..Plan::default() },
        Pressed::Verb(_) => REPAINT, // the word road runs the word and its own plan
        Pressed::Refused(_) => REPAINT,
        Pressed::Began(b) => Plan { repaint: b.repaint(ed), save: false, seek: b.scrub.then_some(ed.playhead), sound: b.effect() },
    }
}

/// After a move. A move changes no document: `save` is always false.
pub fn moved(m: &Moved, ed: &EditorState) -> Plan {
    match *m {
        Moved::Header { was, now } => Plan { repaint: was != now, ..Plan::default() },
        Moved::Grade(g) => Plan { repaint: g.is_some(), ..Plan::default() },
        Moved::Hover(h) => Plan { repaint: h, ..Plan::default() },
        Moved::Drag { changed, scrub } => Plan { repaint: changed, save: false, seek: scrub.map(|_| ed.playhead), sound: m.effect() },
    }
}

/// After a click (a click, or a release that was one).
pub fn clicked(c: &Option<Clicked>, ed: &EditorState) -> Plan {
    match c {
        Some(Clicked::Seeked) => Plan { repaint: true, save: false, seek: Some(ed.playhead), sound: Clicked::Seeked.effect() },
        Some(Clicked::Target(..)) | Some(Clicked::Picked(_)) | Some(Clicked::Meter(_)) => REPAINT,
        Some(Clicked::Missed) | None => Plan::default(),
    }
}

/// After a release's arm. `changed`: read only by `Commit`, whether the timeline after its ONE `Drag::finish` differs
/// from the timeline before it ([`commit`] runs the finish and hands it).
pub fn released(arm: &ReleaseArm, ed: &EditorState, changed: bool) -> Plan {
    let committed = |ok: bool| if ok { Plan { repaint: true, save: true, seek: Some(ed.playhead), sound: None } } else { REPAINT };
    match arm {
        ReleaseArm::Track { result, .. } | ReleaseArm::Graded { result, .. } | ReleaseArm::EnvDel { result, .. } | ReleaseArm::OpacityDel { result, .. } => committed(result.is_ok()),
        ReleaseArm::Badge | ReleaseArm::Toggled => REPAINT,
        ReleaseArm::Scrubbed => Plan { repaint: true, save: false, seek: Some(ed.playhead), sound: None },
        ReleaseArm::Click(c) => clicked(c, ed),
        ReleaseArm::Commit(_) => if changed { committed(true) } else { REPAINT },
    }
}

/// STRIAFACENOTES (LEDGER SR1320): THE performer of a release's `Commit` arm, both faces: the drag's notes read BEFORE the
/// commit (a transition edge's length, an envelope point's landing, `Drag::finish_note` through [`super::notes::note_tick`] in
/// the face's tc unit `tc`), the ONE `Drag::finish`, then on success the envelope note, the finish note, the drag's own note
/// ([`super::notes::drag_note_text`]: it clears the error line and spares its note from the trailing click,
/// [`super::State::drag_noted`]) and a pan drag's reading, each written through [`super::notes::NoteState::set`] in that order;
/// a refusal stands `editor::drag_refusal_note` on the error line. Returns [`released`]'s plan with `changed` = the timeline
/// after the finish differs from before it, and the finish's result. A face with no note row passes a `NoteState` it never
/// paints. The order is the host face's (`Face::released`'s Commit arm until SR1320), pinned by the host tests
/// `striadragnote_*`, `striagainenvdrag_*`, `striapanautoptnote_*`, `striakbanddragrefusal_*`.
pub fn commit(st: &mut super::State, ed: &mut EditorState, notes: &mut super::notes::NoteState, d: Drag, tc: Option<crate::view::TcUnit>) -> (Plan, Result<(), EditError>) {
    use super::notes;
    use crate::view::DragKind;
    let t0 = notes::drag_transition_len(ed, &d);
    let land = if d.kind == DragKind::GainEnv { d.gain_env_landing(ed).ok().map(|(_, s, v)| (s, v)) } else { None };
    let fin = d.finish_note(ed, &|t: i64| notes::note_tick(&ed.timeline, t, tc));
    let before = ed.timeline.clone();
    let r = d.finish(ed);
    match &r {
        Ok(()) => {
            if let (Some(l), Some(c)) = (land, ed.selected()) {
                notes.set(Some(notes::gain_env_drag_note(l, &c)));
            }
            if let Some(n) = fin {
                notes.set(Some(n));
            }
            if let Some(n) = notes::drag_note_text(ed, &d, t0) {
                notes.error = None;
                st.drag_noted = true;
                notes.set(Some(n));
            }
            if d.kind == DragKind::Pan {
                notes.set(Some(ed.pan_note()));
            }
        }
        Err(e) => notes.error = Some(crate::editor::drag_refusal_note(e)),
    }
    let changed = ed.timeline != before;
    (released(&ReleaseArm::Commit(d), ed, changed), r)
}

/// After a word through `EditorState::verb` (`r`), the playhead `at` before it, `changed` whether the timeline moved:
/// a change saves; a change or a moved playhead shows the playhead; a refusal repaints (its note); `None` is not a word.
pub fn verb(r: &Option<Result<(), EditError>>, ed: &EditorState, at: i64, changed: bool) -> Plan {
    match r {
        Some(Ok(())) => Plan { repaint: true, save: changed, seek: (changed || ed.playhead != at).then_some(ed.playhead), sound: None },
        Some(Err(_)) => REPAINT,
        None => Plan::default(),
    }
}

/// The millisecond a job showing tick `t` stamps its frame with: `floor(to_ns(t) / 1e6)` (`Timebase::to_ns` rounds to
/// the nearest ns); negative ticks are 0. A job seeked to `out_ms(t)` shows tick `t` first.
pub fn out_ms(tb: Timebase, t: i64) -> u64 {
    (tb.to_ns(t).max(0) as u64) / 1_000_000
}

/// The tick shown at millisecond `ms`: the LARGEST tick whose [`out_ms`] is `<= ms`. Exact inverse of [`out_ms`] whenever
/// a frame lasts at least 1 ms; never earlier than the frame whose stamp was read when frames are shorter.
pub fn ms_tick(tb: Timebase, ms: u64) -> i64 {
    let (num, den) = (tb.num.max(1) as i128, tb.den.max(1) as i128);
    let mut t = (ms as i128 * den / (num * 1000)) as i64;
    while out_ms(tb, t + 1) <= ms {
        t += 1;
    }
    while t > 0 && out_ms(tb, t) > ms {
        t -= 1;
    }
    t
}

/// What drag `d` snapped to, on a face's wire: `none` (no guide), `playhead` (the guide is the playhead's tick), else
/// `edge`.
pub fn snap_word(d: &Drag, playhead: i64) -> &'static str {
    match d.guide {
        None => "none",
        Some(t) if t == playhead => "playhead",
        Some(_) => "edge",
    }
}

#[cfg(test)]
mod perform_tests {
    use super::*;
    use crate::face::Began;
    use crate::view::{Layout, Role};
    use crate::{Clip, Grade, Kind, Timeline};
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    fn ed() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = vec![Clip::new(a, 0, 40, 0)];
        let mut st = EditorState::new(tl);
        st.seek(7);
        st
    }

    fn drag(st: &mut EditorState) -> Drag {
        let l = Layout::of_role(Role::Tracks, 400, 120, st);
        let (x, y) = l.point(0, 5);
        Drag::begin(st, l, x, y).expect("a clip drag")
    }

    /// Every ReleaseArm variant (a new variant fails to compile here until the test names its plan).
    fn every_arm(st: &mut EditorState) -> Vec<(ReleaseArm, bool, Plan)> {
        let c = st.timeline.tracks[0].clips[0];
        let d = drag(st);
        let ph = st.playhead;
        let save = Plan { repaint: true, save: true, seek: Some(ph), sound: None };
        let rep = Plan { repaint: true, ..Plan::default() };
        let all = vec![
            (ReleaseArm::Track { from: 0, to: 1, names: (String::new(), String::new()), mark: (0, 0), result: Ok(()) }, false, save),
            (ReleaseArm::Track { from: 0, to: 1, names: (String::new(), String::new()), mark: (0, 0), result: Err(EditError::NoTrack) }, false, rep),
            (ReleaseArm::Graded { grade: Grade::IDENTITY, result: Ok(()) }, false, save),
            (ReleaseArm::Graded { grade: Grade::IDENTITY, result: Err(EditError::NoClip) }, false, rep),
            (ReleaseArm::Badge, false, rep),
            (ReleaseArm::Click(Some(Clicked::Seeked)), false, Plan { repaint: true, save: false, seek: Some(ph), sound: Some(Effect::Scrub(i64::MIN)) }),
            (ReleaseArm::Click(Some(Clicked::Missed)), false, Plan::default()),
            (ReleaseArm::Click(None), false, Plan::default()),
            (ReleaseArm::Click(Some(Clicked::Picked(Ok(())))), false, rep),
            (ReleaseArm::Click(Some(Clicked::Target(String::from("target off"), Ok(())))), false, rep),
            (ReleaseArm::Click(Some(Clicked::Meter(None))), false, rep),
            (ReleaseArm::EnvDel { clip: c, s: 3, points: 1, result: Ok(()) }, false, save),
            (ReleaseArm::EnvDel { clip: c, s: 3, points: 1, result: Err(EditError::Gain) }, false, rep),
            (ReleaseArm::OpacityDel { clip: c, s: 3, result: Ok(()) }, false, save),
            (ReleaseArm::OpacityDel { clip: c, s: 3, result: Err(EditError::NoClip) }, false, rep),
            (ReleaseArm::Toggled, false, rep),
            (ReleaseArm::Scrubbed, false, Plan { repaint: true, save: false, seek: Some(ph), sound: None }),
            (ReleaseArm::Commit(d), true, save),
            (ReleaseArm::Commit(d), false, rep),
        ];
        for (a, _, _) in &all {
            match a {
                ReleaseArm::Track { .. } | ReleaseArm::Graded { .. } | ReleaseArm::Badge | ReleaseArm::Click(_) | ReleaseArm::EnvDel { .. } | ReleaseArm::OpacityDel { .. } | ReleaseArm::Toggled | ReleaseArm::Scrubbed | ReleaseArm::Commit(_) => {}
            }
        }
        all
    }

    /// The release plan, every arm: a document change (Track, Graded, EnvDel, OpacityDel Ok; a Commit that changed the
    /// timeline) saves and shows the playhead; a scrub and a seeking click show the playhead; nothing else saves or seeks.
    #[test]
    fn perform_release_every_arm() {
        let mut st = ed();
        for (arm, changed, want) in every_arm(&mut st) {
            assert_eq!(released(&arm, &st, changed), want, "{arm:?} changed={changed}");
        }
    }

    /// The press plan: a press never saves; a ruler scrub's press shows the playhead and sounds it.
    #[test]
    fn perform_press_every_answer() {
        let st = ed();
        let b = |scrub: bool, ph: i64| Began { dropped: false, sel: None, set: Vec::new(), ph, scrub };
        let cases = [
            (Pressed::Taken(true), Plan { repaint: true, ..Plan::default() }),
            (Pressed::Taken(false), Plan::default()),
            (Pressed::Verb("snap"), Plan { repaint: true, ..Plan::default() }),
            (Pressed::Refused(EditError::Transition), Plan { repaint: true, ..Plan::default() }),
            (Pressed::Began(b(true, 3)), Plan { repaint: true, save: false, seek: Some(7), sound: Some(Effect::Scrub(3)) }),
            (Pressed::Began(b(false, 7)), Plan::default()),
            (Pressed::Began(b(false, 3)), Plan { repaint: true, ..Plan::default() }),
        ];
        for (p, want) in cases {
            match &p {
                Pressed::Taken(_) | Pressed::Verb(_) | Pressed::Refused(_) | Pressed::Began(_) => {}
            }
            let got = pressed(&p, &st);
            assert!(!got.save, "{p:?}");
            assert_eq!(got, want, "{p:?}");
        }
    }

    /// The move plan: a move never saves; a tick-changing scrub step shows the playhead and sounds the step.
    #[test]
    fn perform_move_every_answer() {
        let st = ed();
        let cases = [
            (Moved::Header { was: None, now: Some((0, 1)) }, Plan { repaint: true, ..Plan::default() }),
            (Moved::Header { was: Some((0, 1)), now: Some((0, 1)) }, Plan::default()),
            (Moved::Grade(Some(Grade::IDENTITY)), Plan { repaint: true, ..Plan::default() }),
            (Moved::Grade(None), Plan::default()),
            (Moved::Hover(true), Plan { repaint: true, ..Plan::default() }),
            (Moved::Hover(false), Plan::default()),
            (Moved::Drag { changed: true, scrub: Some(2) }, Plan { repaint: true, save: false, seek: Some(7), sound: Some(Effect::Scrub(2)) }),
            (Moved::Drag { changed: true, scrub: None }, Plan { repaint: true, ..Plan::default() }),
            (Moved::Drag { changed: false, scrub: None }, Plan::default()),
        ];
        for (m, want) in cases {
            match m {
                Moved::Header { .. } | Moved::Grade(_) | Moved::Hover(_) | Moved::Drag { .. } => {}
            }
            let got = moved(&m, &st);
            assert!(!got.save, "{m:?}");
            assert_eq!(got, want, "{m:?}");
        }
    }

    /// The word plan: a change saves and shows the playhead; a moved playhead alone shows it; a refusal repaints.
    #[test]
    fn perform_verb_plan() {
        let st = ed();
        assert_eq!(verb(&Some(Ok(())), &st, 7, true), Plan { repaint: true, save: true, seek: Some(7), sound: None });
        assert_eq!(verb(&Some(Ok(())), &st, 3, false), Plan { repaint: true, save: false, seek: Some(7), sound: None });
        assert_eq!(verb(&Some(Ok(())), &st, 7, false), Plan { repaint: true, ..Plan::default() });
        assert_eq!(verb(&Some(Err(EditError::NoClip)), &st, 7, false), Plan { repaint: true, ..Plan::default() });
        assert_eq!(verb(&None, &st, 7, false), Plan::default());
    }

    /// The tick <-> ms pair: `ms_tick(out_ms(t)) == t` at every common rate (a frame of 1 ms or more), and every ms reads the
    /// frame stamped at or before it; below 1 ms a frame never reads back earlier.
    #[test]
    fn perform_ms_tick_is_out_ms_inverse() {
        let rates = [(1, 25), (1, 24), (1, 30), (1001, 30000), (1001, 24000), (1001, 60000), (1, 60), (1, 1000)];
        for (num, den) in rates {
            let tb = Timebase { num, den };
            for t in 0..200_000i64 {
                assert_eq!(ms_tick(tb, out_ms(tb, t)), t, "tb={num}/{den} t={t}");
            }
            for ms in 0..20_000u64 {
                let t = ms_tick(tb, ms);
                assert!(out_ms(tb, t) <= ms && out_ms(tb, t + 1) > ms, "tb={num}/{den} ms={ms} t={t}");
            }
        }
        let fine = Timebase { num: 1, den: 90_000 };
        for t in 0..20_000i64 {
            assert!(ms_tick(fine, out_ms(fine, t)) >= t, "1/90000 t={t}");
        }
        // the floor this pair replaces read tick 1 at 30000/1001 as tick 0
        let ntsc = Timebase { num: 1001, den: 30000 };
        assert_eq!(out_ms(ntsc, 1), 33);
        assert_eq!(33 * 30000 / 1_001_000, 0);
        assert_eq!(ms_tick(ntsc, 33), 1);
    }

    /// The snap word: no guide `none`, the playhead's tick `playhead`, any other tick `edge`.
    #[test]
    fn perform_snap_word() {
        let mut st = ed();
        let mut d = drag(&mut st);
        d.guide = None;
        assert_eq!(snap_word(&d, 7), "none");
        d.guide = Some(7);
        assert_eq!(snap_word(&d, 7), "playhead");
        d.guide = Some(40);
        assert_eq!(snap_word(&d, 7), "edge");
    }
}

/// THE press's onset magnet fill (STRIASNAPMAGNETAUDIO SR9989's `view::magnets_of`, STRIAUNITEDK SR10259's cache): a no-snap
/// press clears them; a snapping press refills `ed.magnets` only when `(ed.commits(), peaks.generation())` is not the key
/// they were filled under. A source with no generation (`None`) refills on every press, as before.
pub fn magnets(st: &mut super::State, ed: &mut EditorState, peaks: &dyn crate::view::PeakSource, nosnap: bool) {
    if nosnap {
        ed.magnets = alloc::vec::Vec::new();
        st.magnets_at = None;
        return;
    }
    let key = peaks.generation().map(|g| (ed.commits(), g));
    if key.is_some() && st.magnets_at == key {
        return;
    }
    ed.magnets = crate::view::magnets_of(ed, peaks);
    st.magnets_at = key;
}

#[cfg(test)]
mod perform_magnets_tests {
    use super::*;
    use crate::view::{PeakSource, Peaks};
    use crate::{Clip, Kind, SourceId, Timeline};
    use core::cell::Cell;

    struct Counting { p: Peaks, src: SourceId, generation_: Option<u64>, asked: Cell<u32> }
    impl PeakSource for Counting {
        fn peaks(&self, s: SourceId) -> Option<&Peaks> {
            self.asked.set(self.asked.get() + 1);
            (s == self.src).then_some(&self.p)
        }
        fn gain_q16(&self, _: i32) -> i64 { 65536 }
        fn generation(&self) -> Option<u64> { self.generation_ }
    }

    fn setup(gen_: Option<u64>) -> (super::super::State, EditorState, Counting) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        let b: alloc::vec::Vec<u8> = (0..400).map(|i| if i % 50 == 10 { 250 } else { 5 }).collect();
        let src = Counting { p: Peaks { per_sec: 100, buckets: b, chans: alloc::vec::Vec::new(), lod: alloc::vec::Vec::new() }, src: a, generation_: gen_, asked: Cell::new(0) };
        (super::super::State::default(), EditorState::new(tl), src)
    }

    /// A source with a generation: the second press reads no table; a commit or a new generation refills; a no-snap press
    /// clears and the next snapping press refills.
    #[test]
    fn perform_magnets_cached_per_generation() {
        let (mut st, mut ed, mut src) = setup(Some(1));
        magnets(&mut st, &mut ed, &src, false);
        let first = ed.magnets.clone();
        assert!(!first.is_empty());
        assert_eq!(first, crate::view::magnets_of(&ed, &src));
        src.asked.set(0);
        magnets(&mut st, &mut ed, &src, false);
        assert_eq!(src.asked.get(), 0, "cached");
        assert_eq!(ed.magnets, first);
        ed.select(0, 0).unwrap();
        assert_eq!(ed.verb("gain+"), Some(Ok(())));
        let c = ed.commits();
        assert!(c > 0);
        magnets(&mut st, &mut ed, &src, false);
        assert!(src.asked.get() > 0, "a commit refills");
        src.asked.set(0);
        src.generation_ = Some(2);
        magnets(&mut st, &mut ed, &src, false);
        assert!(src.asked.get() > 0, "a new generation refills");
        magnets(&mut st, &mut ed, &src, true);
        assert!(ed.magnets.is_empty());
        src.asked.set(0);
        magnets(&mut st, &mut ed, &src, false);
        assert!(src.asked.get() > 0 && !ed.magnets.is_empty(), "after a no-snap press");
    }

    /// A source with no generation refills on every press (the host face's tables, every test source).
    #[test]
    fn perform_magnets_uncached_without_generation() {
        let (mut st, mut ed, src) = setup(None);
        magnets(&mut st, &mut ed, &src, false);
        src.asked.set(0);
        magnets(&mut st, &mut ed, &src, false);
        assert!(src.asked.get() > 0);
        assert_eq!(st.magnets_at, None);
    }
}

#[cfg(test)]
mod perform_commit_tests {
    use super::*;
    use crate::face::facepress_tests::{fixture, layout, NoPeaks};
    use crate::face::notes::NoteState;
    use crate::face::{drag_move, press, release, At, Input, Mods, Moved, State};
    use crate::view::DragKind;
    use crate::{Clip, TransitionKind};
    use alloc::vec;

    /// Press at `a`, move to `b`, release at `b` (the host face's three messages, `mods` at the press), then the ONE
    /// performer: answers the drag's kind, the plan and the finish's result.
    fn drive(st: &mut State, ed: &mut EditorState, ns: &mut NoteState, a: (f64, f64), b: (f64, f64), mods: Mods) -> (DragKind, Plan, Result<(), EditError>) {
        let p = NoPeaks;
        let at = At { layout: layout(ed, st), peaks: &p, split: true, meter: None };
        let pr = press(&Input::Press { x: a.0, y: a.1, mods }, st, ed, &at);
        assert!(st.drag.is_some(), "press at {a:?}: {pr:?} began no drag");
        let l = layout(ed, st);
        assert!(matches!(drag_move(&Input::Move { x: b.0, y: b.1 }, st, ed, l), Some(Moved::Drag { changed: true, .. })));
        let at = At { layout: layout(ed, st), peaks: &p, split: true, meter: None };
        let r = release(&Input::Release { x: b.0, y: b.1, mods: Mods::Known(0) }, st, ed, &at).expect("a release");
        let ReleaseArm::Commit(d) = r.arm else { panic!("{r:?}") };
        let (plan, res) = commit(st, ed, ns, d, None);
        (d.kind, plan, res)
    }

    /// Condition (c) of the seat's MEASURE: press -> move -> release -> commit through the core for one trim, one move and
    /// one transition-edge drag, with the host tests' numbers, asserting the EditorState and the note text:
    /// - TRIM (the scene of drag.rs `facedrag_commit_as_host` = host `nle2b_drag_trim_is_one_trim`; the note of host
    ///   `striadragnote_trim_slip_slide_notes`): B's in handle (81, 100) -> 105 is `trim_in(0, 1, 3)`, one undo step,
    ///   `trim: B in by +00:00:00:03, duration 00:00:00:07`;
    /// - MOVE (host `striadragnote_move_along_row_notes`' first drag, Alt held: no snap): a lone V1 clip at 0 dragged from
    ///   tick 5 to tick 10 lands at 5, `move: 1 clip by +00:00:00:05, at 00:00:00:05`;
    /// - TRANSITION EDGE (host `striadragnote_transition_edge_notes_length`): the 4-tick dissolve on V1's cut at 10, its
    ///   right edge (110, 113) -> 134 lands 7 ticks, `transition: out by +00:00:00:03, duration 00:00:00:07`.
    /// Each: the error line clear, the drag note's spare set, the plan saves and shows the playhead (`released`'s).
    #[test]
    fn perform_commit_trim_move_edge_as_host() {
        let tl0 = fixture();
        let (mut st, mut ed, mut ns) = (State::default(), EditorState::new(tl0.clone()), NoteState { error: Some("stale".into()), ..NoteState::default() });
        ed.select(0, 1).unwrap();
        let (kind, plan, res) = drive(&mut st, &mut ed, &mut ns, (81.0, 100.0), (105.0, 100.0), Mods::Known(0));
        assert_eq!((kind, res, &ed.timeline, ed.undo_depth()), (DragKind::TrimIn, Ok(()), &tl0.trim_in(0, 1, 3).unwrap(), 1));
        assert_eq!((ns.error.as_deref(), ns.note.as_deref(), st.drag_noted), (None, Some("trim: B in by +00:00:00:03, duration 00:00:00:07"), true));
        assert_eq!(plan, Plan { repaint: true, save: true, seek: Some(ed.playhead), sound: None });

        let mut tl = fixture();
        let a = tl.sources[0].id;
        tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0)];
        let (mut st, mut ed, mut ns) = (State::default(), EditorState::new(tl), NoteState::default());
        let l = layout(&ed, &st);
        let (kind, plan, res) = drive(&mut st, &mut ed, &mut ns, l.point(0, 5), l.point(0, 10), Mods::Known(crate::keys::ALT));
        assert_eq!((kind, res, ed.timeline.tracks[0].clips[0].at, ed.undo_depth()), (DragKind::Move, Ok(()), 5, 1));
        assert_eq!((ns.error.as_deref(), ns.note.as_deref()), (None, Some("move: 1 clip by +00:00:00:05, at 00:00:00:05")));
        assert!(plan.save);

        let tl = fixture().add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let (mut st, mut ed, mut ns) = (State::default(), EditorState::new(tl), NoteState::default());
        let (kind, plan, res) = drive(&mut st, &mut ed, &mut ns, (110.0, 113.0), (134.0, 113.0), Mods::Known(0));
        assert_eq!((kind, res, ed.selected_transition().map(|x| x.dur)), (DragKind::TransitionOut, Ok(()), Some(7)));
        assert_eq!((ns.error.as_deref(), ns.note.as_deref()), (None, Some("transition: out by +00:00:00:03, duration 00:00:00:07")));
        assert!(plan.save && st.drag_noted);
        // the trailing click keeps it (the host test's last line): the press noted the surface's buttons, so the click
        // is the release's twin under the one clear rule
        assert!(st.buttons);
        ns.clear_on(Some(&Input::Click { x: 134.0, y: 113.0 }), &mut st);
        assert_eq!(ns.note.as_deref(), Some("transition: out by +00:00:00:03, duration 00:00:00:07"));
    }

    /// A refused commit stands the drag refusal on the error line and writes no note; the plan only repaints.
    #[test]
    fn perform_commit_refusal() {
        let tl0 = fixture();
        let (mut st, mut ed, mut ns) = (State::default(), EditorState::new(tl0), NoteState::default());
        ed.select(0, 1).unwrap();
        let p = NoPeaks;
        let at = At { layout: layout(&ed, &st), peaks: &p, split: true, meter: None };
        press(&Input::Press { x: 81.0, y: 100.0, mods: Mods::Known(0) }, &mut st, &mut ed, &at);
        let l = layout(&ed, &st);
        drag_move(&Input::Move { x: 105.0, y: 100.0 }, &mut st, &mut ed, l);
        let at = At { layout: layout(&ed, &st), peaks: &p, split: true, meter: None };
        let ReleaseArm::Commit(d) = release(&Input::Release { x: 105.0, y: 100.0, mods: Mods::Known(0) }, &mut st, &mut ed, &at).unwrap().arm else { panic!() };
        ed.timeline.tracks[0].locked = true; // the track locks between the release and the commit
        let (plan, res) = commit(&mut st, &mut ed, &mut ns, d, None);
        let e = res.expect_err("a locked track refuses");
        assert_eq!((ns.error, ns.note, st.drag_noted), (Some(crate::editor::drag_refusal_note(&e)), None, false));
        assert_eq!(plan, Plan { repaint: true, ..Plan::default() });
    }
}
