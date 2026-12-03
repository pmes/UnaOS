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
//! four). The kernel's tick <-> millisecond pair ([`out_ms`], [`ms_tick`]) and the drag's snap word ([`snap_word`]) live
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
/// from the timeline before it (the face calls `finish` first: the release's contract).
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
