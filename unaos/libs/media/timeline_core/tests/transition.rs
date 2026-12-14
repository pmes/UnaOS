// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NLE3 (SR202): transitions — the model's invariant and ops, the CMX 3600 two-line D / W events (byte-exact round
//! trip, named refusals) and the schedule's two-source steps.

use timeline_core::edl::{self, EdlError};
use timeline_core::schedule::{Frac, Step, schedule};
use timeline_core::{Clip, EditError, Kind, SourceId, SourceIndex, Timeline, TransitionKind, WipeDir};

const NS: i64 = 40_000_000; // one tick at 25 fps
const WIPE: TransitionKind = TransitionKind::Wipe(WipeDir::LeftToRight);

/// Every source: `dur` ticks, a video keyframe every 10 frames.
struct Gop {
    dur: i64,
}
impl SourceIndex for Gop {
    fn duration(&self, _: SourceId) -> Option<i64> {
        Some(self.dur)
    }
    fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
        Some(t_ns / NS / 10 * 10 * NS)
    }
}

/// V1: A[0,20)@0, B[0,20)@20, C[5,25)@40 (sources 50 ticks), cut only.
fn cuts() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    let c = tl.add_source("C", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20), Clip::new(c, 5, 25, 40)];
    tl
}

/// `cuts` with a 9-tick dissolve into B and a 9-tick W001 wipe into C.
fn three() -> Timeline {
    cuts().add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap().add_transition(0, 40, WIPE, 9).unwrap()
}

const THREE: &str = "TITLE: NLE3
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE A 00:00:02:00
* UNA SOURCE B 00:00:02:00
* UNA SOURCE C 00:00:02:00

001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20
002  A        V     C        00:00:00:20 00:00:00:20 00:00:00:20 00:00:00:20
002  B        V     D    009 00:00:00:00 00:00:00:20 00:00:00:20 00:00:01:15
003  B        V     C        00:00:00:20 00:00:00:20 00:00:01:15 00:00:01:15
003  C        V     W001 009 00:00:00:05 00:00:01:00 00:00:01:15 00:00:02:10
";

#[test]
fn ops_add_and_remove() {
    let tl = three();
    assert_eq!(tl.tracks[0].transitions.len(), 2);
    assert_eq!((tl.tracks[0].transitions[0].at, tl.tracks[0].transitions[0].dur), (20, 9));
    assert_eq!(tl.tracks[0].transitions[1].kind, WIPE);
    // replacing on the same cut, then removing both, gives the cut-only timeline back
    let re = tl.add_transition(0, 20, WIPE, 3).unwrap();
    assert_eq!((re.tracks[0].transitions.len(), re.tracks[0].transitions[0].kind), (2, WIPE));
    assert_eq!(tl.remove_transition(0, 20).unwrap().remove_transition(0, 40).unwrap(), cuts());
    assert_eq!(cuts().remove_transition(0, 20), Err(EditError::Transition));
    assert_eq!(cuts().add_transition(5, 20, WIPE, 3), Err(EditError::NoTrack));
}

#[test]
fn the_invariant_refuses_by_name() {
    // the outgoing A[0,20) of 50 has a 30-tick handle; B[0,20) is 20 long
    assert_eq!(cuts().add_transition(0, 20, TransitionKind::Dissolve, 30), Err(EditError::Handle)); // fits A, not B
    assert_eq!(cuts().add_transition(0, 20, TransitionKind::Dissolve, 21), Err(EditError::Handle));
    let mut short = cuts();
    short.sources[0].duration = 25; // A's handle past 20 is 5
    assert_eq!(short.add_transition(0, 20, TransitionKind::Dissolve, 6), Err(EditError::Handle));
    assert!(short.add_transition(0, 20, TransitionKind::Dissolve, 5).is_ok());
    // not on a cut, zero length, an audio track
    assert_eq!(cuts().add_transition(0, 10, TransitionKind::Dissolve, 3), Err(EditError::Transition));
    assert_eq!(cuts().add_transition(0, 0, TransitionKind::Dissolve, 3), Err(EditError::Transition));
    assert_eq!(cuts().add_transition(0, 20, TransitionKind::Dissolve, 0), Err(EditError::Transition));
    let mut au = cuts();
    let a1 = au.add_track(Kind::Audio);
    au.tracks[a1].clips = au.tracks[0].clips.clone();
    assert_eq!(au.add_transition(a1, 20, TransitionKind::Dissolve, 3), Err(EditError::Transition));
    // NLE3E: a transition follows its cut; an edit that deletes the cut is refused until the transition is removed
    assert_eq!(three().ripple_delete(0, 0), Err(EditError::Transition));
    assert!(three().remove_transition(0, 20).unwrap().remove_transition(0, 40).unwrap().ripple_delete(0, 0).is_ok());
}

#[test]
fn the_edl_carries_d_and_w_events_byte_exact() {
    let tl = three();
    let text = edl::write(&tl, "NLE3").unwrap();
    assert_eq!(text, THREE);
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, tl);
    assert_eq!(edl::write(&back, "NLE3").unwrap(), text);
    // W002 and a dissolve read without UNA comments: the outgoing reel's length counts its handle
    let bare = "TITLE: X\nFCM: NON-DROP FRAME\n\n001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20\n002  A        V     C        00:00:00:20 00:00:00:20 00:00:00:20 00:00:00:20\n002  B        V     W002 005 00:00:00:00 00:00:00:10 00:00:00:20 00:00:01:05\n";
    let tl = edl::parse(bare, 25).unwrap();
    assert_eq!(tl.source_by_reel("A").unwrap().duration, 25);
    assert_eq!(tl.tracks[0].transitions[0].kind, TransitionKind::Wipe(WipeDir::TopToBottom));
    assert_eq!(tl.tracks[0].transitions[0].dur, 5);
}

#[test]
fn edl_refusals_are_named() {
    let head = "TITLE: X\nFCM: NON-DROP FRAME\n* UNA FPS 25\n* UNA SOURCE A 00:00:01:00\n* UNA SOURCE B 00:00:01:00\n";
    let one = "001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20\n";
    let from = "002  A        V     C        00:00:00:20 00:00:00:20 00:00:00:20 00:00:00:20\n";
    let ev = |s: &str| format!("{head}{one}{from}{s}\n");
    // a dissolve longer than the outgoing handle (A is 25 ticks: 5 past its out point)
    assert_eq!(
        edl::parse(&ev("002  B        V     D    006 00:00:00:00 00:00:00:10 00:00:00:20 00:00:01:05"), 25),
        Err(EdlError::Edit(EditError::Handle))
    );
    assert!(edl::parse(&ev("002  B        V     D    005 00:00:00:00 00:00:00:10 00:00:00:20 00:00:01:05"), 25).is_ok());
    // an unknown wipe code (NLE3cBLACK: W003 is a corner box now; NLEWIPES: W007 is four boxes, W008 is refused by name)
    assert_eq!(
        edl::parse(&ev("002  B        V     W008 005 00:00:00:00 00:00:00:10 00:00:00:20 00:00:01:05"), 25),
        Err(EdlError::Transition { line: 8 })
    );
    // the incoming line's event number differs from its outgoing line's
    assert_eq!(
        edl::parse(&ev("003  B        V     D    005 00:00:00:00 00:00:00:10 00:00:00:20 00:00:01:05"), 25),
        Err(EdlError::Transition { line: 8 })
    );
    // the outgoing line's source point is not the clip's out point
    let bad_from = "002  A        V     C        00:00:00:19 00:00:00:19 00:00:00:20 00:00:00:20\n";
    assert_eq!(
        edl::parse(&format!("{head}{one}{bad_from}002  B        V     D    005 00:00:00:00 00:00:00:10 00:00:00:20 00:00:01:05\n"), 25),
        Err(EdlError::Transition { line: 8 })
    );
    // an outgoing line with no D / W line after it is an empty clip, as before NLE3
    assert_eq!(edl::parse(&format!("{head}{one}{from}"), 25), Err(EdlError::Edit(EditError::Empty)));
    // the writer refuses a duration CMX's three digits cannot carry
    let mut long = Timeline::new(25);
    let a = long.add_source("A", 3000);
    let b = long.add_source("B", 3000);
    long.add_track(Kind::Video);
    long.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 1500, 10)];
    let long = long.add_transition(0, 10, TransitionKind::Dissolve, 1000).unwrap();
    assert_eq!(edl::write(&long, "X"), Err(EdlError::Transition { line: 0 }));
}

fn mixes(steps: &[Step]) -> Vec<(i64, i64, Option<i64>, Frac)> {
    steps.iter().filter_map(|s| s.vmix.map(|m| (s.out_t, m.src_t, m.seek, m.t))).collect()
}

#[test]
fn the_schedule_names_two_sources_inside_a_transition() {
    let tl = three();
    let s = schedule(&tl, 0..60, &Gop { dur: 50 }).unwrap();
    assert_eq!(s.len(), 60); // video only: one step per tick
    let m = mixes(&s);
    assert_eq!(m.len(), 18);
    let f = |num, den| Frac { num, den };
    // the dissolve into B: the outgoing A decodes on past its out point (no seek); the weight 1/10 .. 9/10
    assert_eq!(m[0], (20, 20, None, f(1, 10)));
    assert_eq!(m[4], (24, 24, None, f(5, 10)));
    assert_eq!(m[8], (28, 28, None, f(9, 10)));
    assert!(s[20..29].iter().all(|x| x.vmix.is_some_and(|v| v.src == Some(SourceId(0)) && v.kind == TransitionKind::Dissolve)));
    // the incoming B seeks at the cut like a plain cut, then continues
    assert_eq!((s[20].src, s[20].src_t, s[20].seek), (Some(SourceId(1)), 0, Some(0)));
    assert_eq!((s[24].src_t, s[24].seek), (4, None));
    assert_eq!(s[29].vmix, None);
    // the wipe into C: the outgoing B at 20.., the incoming C seeks to keyframe 0 for its tick 5
    assert_eq!(m[9], (40, 20, None, f(1, 10)));
    assert_eq!(m[13], (44, 24, None, f(5, 10)));
    assert_eq!(m[17], (48, 28, None, f(9, 10)));
    assert!(s[40..49].iter().all(|x| x.vmix.is_some_and(|v| v.src == Some(SourceId(1)) && v.kind == WIPE)));
    assert_eq!((s[40].src, s[40].src_t, s[40].seek), (Some(SourceId(2)), 5, Some(0)));
    assert_eq!(s[49].vmix, None);
    // a range starting mid-transition seeks the outgoing too (keyframe 20 for A's tick 24)
    let s = schedule(&tl, 24..26, &Gop { dur: 50 }).unwrap();
    assert_eq!(mixes(&s)[0], (24, 24, Some(20 * NS), f(5, 10)));
    assert_eq!(mixes(&s)[1], (25, 25, None, f(6, 10)));
    // the index says the outgoing's medium ends inside the handle
    assert_eq!(schedule(&tl, 0..60, &Gop { dur: 27 }).unwrap_err(), timeline_core::schedule::ScheduleError::OutOfSource(SourceId(0)));
}

// ---- NLE3c (SR209): a transition from black and the W041 / W101 / W201 wipe codes.

/// V1: a gap 0..10, then B[0,20)@10 faded in from black over 5 ticks.
fn from_black() -> Timeline {
    let mut tl = Timeline::new(25);
    tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(SourceId(0), 0, 20, 10)];
    tl.add_transition_from_black(0, 10, TransitionKind::Dissolve, 5).unwrap()
}

const FROM_BLACK: &str = "TITLE: BL
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE B 00:00:02:00

001  BL       V     C        00:00:00:00 00:00:00:00 00:00:00:10 00:00:00:10
001  B        V     D    005 00:00:00:00 00:00:00:20 00:00:00:10 00:00:01:05
";

#[test]
fn nle3c_from_black_op_and_refusals() {
    let tl = from_black();
    let x = tl.tracks[0].transitions[0];
    assert_eq!((x.at, x.dur, x.from_black, x.kind), (10, 5, true, TransitionKind::Dissolve));
    // a plain dissolve where nothing ends is still off a cut; a from-black one where a clip ends is refused too
    assert_eq!(tl.remove_transition(0, 10).unwrap().add_transition(0, 10, TransitionKind::Dissolve, 5), Err(EditError::Transition));
    assert_eq!(cuts().add_transition_from_black(0, 20, TransitionKind::Dissolve, 5), Err(EditError::Transition));
    // at tick 0 of a timeline (nothing before), and longer than the incoming clip
    let mut first = cuts();
    first.tracks[0].clips.truncate(1);
    assert!(first.add_transition_from_black(0, 0, WIPE, 20).is_ok());
    assert_eq!(first.add_transition_from_black(0, 0, WIPE, 21), Err(EditError::Handle));
}

#[test]
fn nle3c_the_edl_carries_bl_and_the_new_wipes_byte_exact() {
    let tl = from_black();
    let text = edl::write(&tl, "BL").unwrap();
    assert_eq!(text, FROM_BLACK);
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, tl);
    assert_eq!(edl::write(&back, "BL").unwrap(), text);
    // a zero-length BL line with no D / W line after it is a gap, not an empty clip
    let gap = "001  BL       V     C        00:00:00:00 00:00:00:00 00:00:00:10 00:00:00:10\n002  B        V     C        00:00:00:00 00:00:00:20 00:00:00:10 00:00:01:05\n";
    let g = edl::parse(gap, 25).unwrap();
    assert_eq!((g.tracks[0].clips.len(), g.tracks[0].transitions.len()), (1, 0));
    // NLE3cBLACK: BL as the incoming line is now read (a transition TO black); BL on BOTH lines is refused
    let both = "001  B        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20\n002  BL       V     C        00:00:00:00 00:00:00:00 00:00:00:20 00:00:00:20\n002  BL       V     D    005 00:00:00:00 00:00:00:05 00:00:00:20 00:00:01:00\n";
    assert_eq!(edl::parse(both, 25), Err(EdlError::Transition { line: 3 }));
    // W041 / W101 / W201 round trip
    for (d, code) in [(WipeDir::Diagonal, "W041"), (WipeDir::Box, "W101"), (WipeDir::Clock, "W201")] {
        assert_eq!(WipeDir::from_code(d.code()), Some(d));
        let tl = cuts().add_transition(0, 20, TransitionKind::Wipe(d), 7).unwrap();
        let text = edl::write(&tl, "W").unwrap();
        assert!(text.contains(&format!("{code} 007")), "{text}");
        assert_eq!(edl::parse(&text, 25).unwrap(), tl);
    }
    assert_eq!(WipeDir::from_code(8), None); // NLEWIPES: W007 is built; W008 cornersOut is refused by name
}

#[test]
fn nle3c_the_schedule_mixes_from_black() {
    let tl = from_black();
    let s = schedule(&tl, 0..20, &Gop { dur: 50 }).unwrap();
    assert!(s[..10].iter().all(|x| x.src.is_none() && x.vmix.is_none()));
    let m = s[12].vmix.unwrap();
    assert_eq!((m.src, m.src_t, m.seek, m.t), (None, 0, None, Frac { num: 3, den: 6 }));
    assert_eq!((s[10].src, s[10].seek), (Some(SourceId(0)), Some(0)));
    assert!(s[10..15].iter().all(|x| x.vmix.is_some_and(|v| v.src.is_none())));
    assert_eq!(s[15].vmix, None);
}

// ---- NLE3E (SR225): a transition follows its cut through the ops; a cut that is gone is refused by name.

fn ats(tl: &Timeline) -> Vec<(i64, i64, TransitionKind)> {
    tl.tracks[0].transitions.iter().map(|x| (x.at, x.dur, x.kind)).collect()
}

#[test]
fn nle3e_an_insert_before_a_cut_moves_its_transition() {
    use timeline_core::Mode;
    let ins = |at| Clip::new(SourceId(2), 0, 10, at);
    let tl = three().place(0, ins(0), Mode::Insert).unwrap();
    assert_eq!(ats(&tl), vec![(30, 9, TransitionKind::Dissolve), (50, 9, WIPE)]);
    // at the cut: a clip now sits between the pair, the cut is gone
    assert_eq!(three().place(0, ins(20), Mode::Insert), Err(EditError::Transition));
    // inside the incoming's first 9 ticks: the cut stays at 20 but its incoming head is 5 ticks
    assert_eq!(three().place(0, ins(25), Mode::Insert), Err(EditError::Handle));
    // after every cut: nothing moves
    assert_eq!(ats(&three().place(0, ins(60), Mode::Insert).unwrap()), ats(&three()));
}

#[test]
fn nle3e_ripple_delete_and_move_clip() {
    // an unrelated clip: the B -> C wipe moves 20 earlier with its pair
    let bc = cuts().add_transition(0, 40, WIPE, 9).unwrap();
    assert_eq!(ats(&bc.ripple_delete(0, 0).unwrap()), vec![(20, 9, WIPE)]);
    // one of the pair: refused by name
    assert_eq!(three().ripple_delete(0, 1), Err(EditError::Transition));
    // move_clip moves one clip and never ripples: an unrelated clip keeps the transition, one of the pair is refused
    let ab = cuts().add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap();
    let moved = ab.move_clip(0, 2, 0, 70).unwrap();
    assert_eq!((ats(&moved), moved.tracks[0].clips[2].at), (vec![(20, 9, TransitionKind::Dissolve)], 70));
    assert_eq!(ab.move_clip(0, 1, 0, 70), Err(EditError::Transition));
}

#[test]
fn nle3e_trims_keep_or_refuse_by_name() {
    // the outgoing's out edge (the cut's near edge) shorter: a gap opens at the cut
    assert_eq!(three().trim_out(0, 0, 15), Err(EditError::Transition));
    // the outgoing's in edge (far edge): the cut stays at 20
    let tl = three().trim_in(0, 0, 5).unwrap();
    assert_eq!((ats(&tl), tl.tracks[0].clips[0].at), (ats(&three()), 5));
    // the incoming shorter than the dissolve: NLE3ETRIMSTRETCH (SR692) shrinks the dissolve to fit (was refused, Handle)
    let ab = cuts().add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap();
    assert_eq!(ats(&ab.trim_out(0, 1, 5).unwrap()), vec![(20, 5, TransitionKind::Dissolve)]);
}

#[test]
fn nle3e_the_audio_crossfade_follows_the_same_op() {
    use timeline_core::Mode;
    // V1 and A1: A[10,30)@0, B[0,40)@20, a 9-tick dissolve on V1's cut at 20 (mix.rs's xfade)
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 10, 30, 0), Clip::new(b, 0, 40, 20)];
    }
    let tl = tl.add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap();
    let ins = Clip::new(b, 40, 50, 0);
    // the insert on V1 alone: the video transition moves, the audio cut at 20 is plain
    let v = tl.place(0, ins, Mode::Insert).unwrap();
    assert_eq!(ats(&v), vec![(30, 9, TransitionKind::Dissolve)]);
    assert_eq!((v.audio_crossfade(1, 1), v.validate()), (None, Ok(())));
    // the same insert on A1: the crossfade is derived at the new cut
    let va = v.place(1, ins, Mode::Insert).unwrap();
    assert_eq!(va.audio_crossfade(1, 2).map(|x| (x.at, x.dur)), Some((30, 9)));
}

// ---- NLE3cBLACK (SR323): a transition TO black (CMX `BL` incoming line) and the new SMPTE wipe codes.

/// V1: A[0,20)@0 (source 50 ticks), then a 5-tick dissolve to black in the gap 20..25.
fn to_black() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    tl.add_transition_to_black(0, 20, TransitionKind::Dissolve, 5).unwrap()
}

const TO_BLACK: &str = "TITLE: TB
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE A 00:00:02:00

001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20
002  A        V     C        00:00:00:20 00:00:00:20 00:00:00:20 00:00:00:20
002  BL       V     D    005 00:00:00:00 00:00:00:05 00:00:00:20 00:00:01:00
";

#[test]
fn nle3cblack_to_black_op_and_refusals() {
    let tl = to_black();
    let x = tl.tracks[0].transitions[0];
    assert_eq!((x.at, x.dur, x.from_black, x.to_black, x.kind), (20, 5, false, true, TransitionKind::Dissolve));
    // an incoming clip at the cut is a plain cut, not a to-black one; nothing ends at 30
    assert_eq!(cuts().add_transition_to_black(0, 20, TransitionKind::Dissolve, 5), Err(EditError::Transition));
    assert_eq!(tl.add_transition_to_black(0, 30, TransitionKind::Dissolve, 5), Err(EditError::Transition));
    // never both from and to black
    let mut both = to_black();
    both.tracks[0].transitions[0].from_black = true;
    assert_eq!(both.validate(), Err(EditError::Transition));
    // a clip starting inside the black refuses; one starting where the black ends is fine
    let mut inside = to_black();
    inside.tracks[0].clips.push(Clip::new(SourceId(0), 30, 40, 22));
    assert_eq!(inside.validate(), Err(EditError::Handle));
    let mut after = to_black();
    after.tracks[0].clips.push(Clip::new(SourceId(0), 30, 40, 25));
    assert_eq!(after.validate(), Ok(()));
    // the outgoing's handle: source 22 ticks holds 2 past src_out 20
    let mut short = Timeline::new(25);
    let a = short.add_source("A", 22);
    short.add_track(Kind::Video);
    short.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    assert_eq!(short.add_transition_to_black(0, 20, WIPE, 5), Err(EditError::Handle));
    assert!(short.add_transition_to_black(0, 20, WIPE, 2).is_ok());
}

#[test]
fn nle3cblack_the_edl_carries_bl_incoming_byte_exact() {
    let tl = to_black();
    let text = edl::write(&tl, "TB").unwrap();
    assert_eq!(text, TO_BLACK);
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, tl);
    assert_eq!(edl::write(&back, "TB").unwrap(), text);
    // a BL incoming line whose record span is shorter than the transition is refused
    let short = "001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20\n002  A        V     C        00:00:00:20 00:00:00:20 00:00:00:20 00:00:00:20\n002  BL       V     D    005 00:00:00:00 00:00:00:04 00:00:00:20 00:00:00:24\n";
    assert_eq!(edl::parse(short, 25), Err(EdlError::Transition { line: 3 }));
    // the new SMPTE codes round trip
    let codes = [
        (WipeDir::CornerTopLeft, "W003"),
        (WipeDir::CornerTopRight, "W004"),
        (WipeDir::CornerBottomRight, "W005"),
        (WipeDir::CornerBottomLeft, "W006"),
        (WipeDir::BarnDoorVertical, "W021"),
        (WipeDir::BarnDoorHorizontal, "W022"),
        (WipeDir::DiagonalTopRight, "W042"),
        (WipeDir::ClockThree, "W202"),
        (WipeDir::ClockSix, "W203"),
        (WipeDir::ClockNine, "W204"),
    ];
    for (d, code) in codes {
        assert_eq!(WipeDir::from_code(d.code()), Some(d));
        let tl = cuts().add_transition(0, 20, TransitionKind::Wipe(d), 7).unwrap();
        let text = edl::write(&tl, "W").unwrap();
        assert!(text.contains(&format!("{code} 007")), "{text}");
        assert_eq!(edl::parse(&text, 25).unwrap(), tl);
    }
}

#[test]
fn nle3cblack_the_schedule_mixes_to_black() {
    let tl = to_black();
    let s = schedule(&tl, 0..30, &Gop { dur: 50 }).unwrap();
    assert!(s[..20].iter().all(|x| x.src == Some(SourceId(0)) && x.vmix.is_none()));
    for k in 0..5i64 {
        let x = s[20 + k as usize];
        assert_eq!((x.track, x.src, x.seek), (Some(0), None, None), "tick {}", 20 + k);
        let m = x.vmix.unwrap();
        // the outgoing decodes on past its out point: no seek at the cut or after it
        assert_eq!((m.src, m.src_t, m.seek, m.t), (Some(SourceId(0)), 20 + k, None, Frac { num: k + 1, den: 6 }));
    }
    assert!(s[25..].iter().all(|x| x.track.is_none() && x.src.is_none() && x.vmix.is_none()));
    // a range that starts inside the black seeks the outgoing there
    let mid = schedule(&tl, 22..23, &Gop { dur: 50 }).unwrap();
    assert_eq!(mid[0].vmix.map(|m| (m.src_t, m.seek)), Some((22, Some(20 * NS))));
    // the black owns its track's gap: a lower track's clip under it loses there, wins after
    let mut two = Timeline::new(25);
    let a = two.add_source("A", 50);
    let b = two.add_source("B", 50);
    two.add_track(Kind::Video);
    two.add_track(Kind::Video);
    two.tracks[0].clips = vec![Clip::new(b, 0, 30, 0)];
    two.tracks[1].clips = vec![Clip::new(a, 0, 20, 0)];
    let two = two.add_transition_to_black(1, 20, TransitionKind::Dissolve, 5).unwrap();
    let s = schedule(&two, 0..30, &Gop { dur: 50 }).unwrap();
    assert_eq!((s[22].track, s[22].src), (Some(1), None));
    assert_eq!((s[25].track, s[25].src, s[25].src_t), (Some(0), Some(b), 25));
}

#[test]
fn nle3cblack_a_to_black_follows_its_cut() {
    use timeline_core::Mode;
    // an Insert before the cut moves it with the outgoing clip's end
    let tl = to_black().place(0, Clip::new(SourceId(0), 30, 40, 0), Mode::Insert).unwrap();
    assert_eq!(ats(&tl), vec![(30, 5, TransitionKind::Dissolve)]);
    assert!(tl.tracks[0].transitions[0].to_black);
    // lifting the outgoing clip leaves no cut: refused by name
    assert_eq!(to_black().lift(0, 0), Err(EditError::Transition));
}

// ---- NLEWIPES (LEDGER SR679): the SMPTE families, the ease, the refused codes (named tail block) ----

/// The 64x48 mask of `d` at `t`: which pixels show the incoming (white over a black outgoing).
fn nlewipes_mask(d: WipeDir, t: Frac) -> Vec<bool> {
    let mut o = [0u8, 0, 0, 255].repeat(64 * 48);
    timeline_core::vmix::mix_step(TransitionKind::Wipe(d), t, &mut o, &[255u8, 255, 255, 255].repeat(64 * 48), 64, 48);
    o.chunks_exact(4).map(|p| p[0] == 255).collect()
}

const NLEWIPES_BUILT: [(WipeDir, u16); 19] = [
    (WipeDir::FourBoxCornersIn, 7),
    (WipeDir::EdgeBoxTop, 23),
    (WipeDir::EdgeBoxRight, 24),
    (WipeDir::EdgeBoxBottom, 25),
    (WipeDir::EdgeBoxLeft, 26),
    (WipeDir::BowTieVertical, 43),
    (WipeDir::BowTieHorizontal, 44),
    (WipeDir::BarnDoorDiagonalBottomLeft, 45),
    (WipeDir::BarnDoorDiagonalTopLeft, 46),
    (WipeDir::DoubleBarnDoor, 47),
    (WipeDir::Diamond, 102),
    (WipeDir::Circle, 119),
    (WipeDir::PinWheelTwoVertical, 205),
    (WipeDir::PinWheelTwoHorizontal, 206),
    (WipeDir::PinWheelFour, 207),
    (WipeDir::FanCenterTop, 211),
    (WipeDir::FanCenterRight, 212),
    (WipeDir::DoubleFanVertical, 213),
    (WipeDir::DoubleFanHorizontal, 214),
];

#[test]
fn nlewipes_every_new_code_is_none_at_zero_and_all_at_one_and_round_trips() {
    for (d, code) in NLEWIPES_BUILT {
        assert!(nlewipes_mask(d, Frac { num: 0, den: 1 }).iter().all(|p| !p), "{d:?} at 0");
        assert!(nlewipes_mask(d, Frac { num: 1, den: 1 }).iter().all(|p| *p), "{d:?} at 1");
        assert_eq!((d.code(), WipeDir::from_code(code), WipeDir::refused(code)), (code, Some(d), None));
        let tl = cuts().add_transition(0, 20, TransitionKind::Wipe(d), 7).unwrap();
        let text = edl::write(&tl, "W").unwrap();
        assert!(text.contains(&format!("W{code:03} 007")), "{text}");
        assert_eq!(edl::parse(&text, 25).unwrap(), tl);
    }
}

/// The pinned pixels at t = 1/2, hand-derived on 64x48 with X = 2x - 63, Y = 2y - 47 (doubled centred coordinates):
/// * W007: in iff min(x, 63-x) < 16 and min(y, 47-y) < 12 (2 * dist * 2 < 64 / 48).
/// * W023 top: x in 16..=47 (|2x-63| < 32) and y < 24; W024 right: y in 12..=35 and x >= 32; W025 bottom: x in 16..=47
///   and y >= 24; W026 left: y in 12..=35 and x < 32.
/// * W043: 64|Y| > 48|X| (the hourglass): (32,0) X=1 Y=-47 -> 3008 > 48 in; (20,5) 2368 > 1104 in; (5,20) X=-53 Y=-7 ->
///   448 > 2544 out; (0,24) out. W044 the swap.
/// * W045: |48X + 64Y| < 3072: (0,47) -3024+3008 = -16 in, (63,0) 16 in, (32,24) 112 in, (0,0) -6032 out, (63,47) out.
///   W046: |48X - 64Y| < 3072: (0,0) -16 in, (63,47) in, (32,24) -16 in, (0,47) / (63,0) out.
/// * W102: 48|X| + 64|Y| < 3072: (32,24) 112 in, (16,12) 2960 in, (32,0) 3056 in, (15,11) 3184 out, (0,24) 3088 out.
/// * W119: X^2 + Y^2 < 1600: (51,24) 1522 in, (32,43) 1522 in, (52,24) 1682 out, (32,44) 1682 out.
/// * W205 (hands from 12 and 6): the top-right and bottom-left quadrants; W206 (3 and 9): bottom-right and top-left.
/// * W207 (four hands, each half its quadrant): (36,5) at 12 deg, (60,28) at 99, (28,44) at 190, (4,20) at 277 in;
///   (60,20) at 83, (4,28) at 261 out.
/// * W211 (fan from 12): the top half; W212 (from 3): the right half.
/// * W213 (fans from 12 and 6, within 45 deg of the vertical): (36,2) at 12, (34,46) at 174 in; (60,26) at 95, (4,22)
///   at 273 out. W214 the swap.
#[test]
fn nlewipes_each_new_mask_at_one_half() {
    let half = Frac { num: 1, den: 2 };
    type Pins = (WipeDir, &'static [(usize, usize)], &'static [(usize, usize)]);
    let cases: [Pins; 18] = [
        (WipeDir::FourBoxCornersIn, &[(0, 0), (15, 11), (63, 47), (48, 36), (0, 47)], &[(16, 0), (0, 12), (32, 24), (47, 35)]),
        (WipeDir::EdgeBoxTop, &[(16, 0), (47, 23), (32, 10)], &[(15, 0), (48, 0), (32, 24)]),
        (WipeDir::EdgeBoxRight, &[(63, 12), (32, 35)], &[(31, 24), (63, 11), (63, 36)]),
        (WipeDir::EdgeBoxBottom, &[(16, 47), (47, 24)], &[(15, 47), (32, 23)]),
        (WipeDir::EdgeBoxLeft, &[(0, 12), (31, 35)], &[(32, 24), (0, 11)]),
        (WipeDir::BowTieVertical, &[(32, 0), (32, 47), (20, 5)], &[(0, 24), (63, 24), (5, 20)]),
        (WipeDir::BowTieHorizontal, &[(0, 24), (63, 24), (5, 20)], &[(32, 0), (32, 47), (20, 5)]),
        (WipeDir::BarnDoorDiagonalBottomLeft, &[(0, 47), (63, 0), (32, 24)], &[(0, 0), (63, 47)]),
        (WipeDir::BarnDoorDiagonalTopLeft, &[(0, 0), (63, 47), (32, 24)], &[(0, 47), (63, 0)]),
        (WipeDir::Diamond, &[(32, 24), (16, 12), (32, 0)], &[(0, 0), (0, 24), (15, 11), (63, 47)]),
        (WipeDir::Circle, &[(32, 24), (51, 24), (32, 43)], &[(52, 24), (32, 44), (0, 0)]),
        (WipeDir::PinWheelTwoVertical, &[(40, 10), (20, 40)], &[(20, 10), (40, 40)]),
        (WipeDir::PinWheelTwoHorizontal, &[(40, 40), (20, 10)], &[(40, 10), (20, 40)]),
        (WipeDir::PinWheelFour, &[(36, 5), (60, 28), (28, 44), (4, 20)], &[(60, 20), (4, 28)]),
        (WipeDir::FanCenterTop, &[(10, 10), (50, 10)], &[(10, 40), (50, 40)]),
        (WipeDir::FanCenterRight, &[(50, 10), (50, 40)], &[(10, 10), (10, 40)]),
        (WipeDir::DoubleFanVertical, &[(36, 2), (34, 46)], &[(60, 26), (4, 22)]),
        (WipeDir::DoubleFanHorizontal, &[(60, 26), (4, 22)], &[(36, 2), (34, 46)]),
    ];
    for (d, ins, outs) in cases {
        let m = nlewipes_mask(d, half);
        for &(x, y) in ins {
            assert!(m[y * 64 + x], "{d:?} ({x},{y}) in");
        }
        for &(x, y) in outs {
            assert!(!m[y * 64 + x], "{d:?} ({x},{y}) out");
        }
    }
    // W047 (both diagonal bands) covers the frame at 1/2, so its pins are at t = 1/4: |48X +- 64Y| < 1536 for either
    // sign: (0,0) / (0,47) / (32,24) in; (32,0) BL -2960 TL 3056 out; (0,24) BL -2960 TL -3088 out.
    let m = nlewipes_mask(WipeDir::DoubleBarnDoor, Frac { num: 1, den: 4 });
    assert!(m[0] && m[47 * 64] && m[24 * 64 + 32] && !m[32] && !m[24 * 64]);
}

#[test]
fn nlewipes_the_ease_curves_and_where_they_apply() {
    use timeline_core::Ease;
    let q = |n: i64, d: i64| Frac { num: n, den: d };
    let curve = |e: Ease| [q(1, 4), q(2, 4), q(3, 4)].map(|t| e.apply(t));
    assert_eq!(curve(Ease::Linear), [q(1, 4), q(2, 4), q(3, 4)]);
    assert_eq!(curve(Ease::In), [q(1, 16), q(4, 16), q(9, 16)]);
    assert_eq!(curve(Ease::Out), [q(7, 16), q(12, 16), q(15, 16)]);
    assert_eq!(curve(Ease::InOut), [q(10, 64), q(32, 64), q(54, 64)]);
    assert_eq!((Ease::default(), Ease::from_name("InOut"), Ease::from_name("smooth")), (Ease::Linear, Some(Ease::InOut), None));
    // the dissolve under InOut at t = 1/2 is Linear's (smoothstep(1/2) = 4/8 -> alpha round(255 * 4/8) = 128)
    let mix = |t: Frac| {
        let mut o = [10u8, 10, 10, 255].repeat(64 * 48);
        timeline_core::vmix::mix_step(TransitionKind::Dissolve, t, &mut o, &[210u8, 210, 210, 255].repeat(64 * 48), 64, 48);
        o
    };
    assert_eq!(mix(Ease::InOut.apply(q(1, 2))), mix(q(1, 2)));
    assert_ne!(mix(Ease::In.apply(q(1, 2))), mix(q(1, 2)));
    // the schedule eases the step's weight once: the dissolve into B (dur 9) at k = 4 is InOut(5/10) = 500/1000
    let mut tl = three();
    tl.tracks[0].transitions[0].ease = Ease::InOut;
    let s = schedule(&tl, 0..60, &Gop { dur: 50 }).unwrap();
    assert_eq!(s[24].vmix.map(|m| m.t), Some(q(500, 1000)));
    assert_eq!(s[44].vmix.map(|m| m.t), Some(q(5, 10))); // the W001 wipe stays linear
    // a re-put at the same cut (the editor's length change) keeps the ease
    let longer = tl.add_transition(0, 20, TransitionKind::Dissolve, 8).unwrap();
    assert_eq!((longer.tracks[0].transitions[0].dur, longer.tracks[0].transitions[0].ease), (8, Ease::InOut));
}

#[test]
fn nlewipes_the_rest_of_the_table_is_refused_by_name() {
    for &(code, name) in WipeDir::REFUSED {
        assert_eq!((WipeDir::from_code(code), WipeDir::refused(code)), (None, Some(name)), "W{code:03}");
    }
    assert_eq!(WipeDir::refused(8), Some("fourBoxWipe cornersOut"));
    assert_eq!(WipeDir::refused(1), None); // built
    assert_eq!(WipeDir::refused(9), None); // not in the table
}

// ---- NLE3ETRIMSTRETCH (LEDGER SR692): the stretching trim, the ripple trims and the transitioned pair's move (named tail block) ----

/// V1 and A1: A[10,30)@0 -> B[0,5)@20, a 5-tick dissolve on V1's cut (the incoming exactly fills it).
fn nle3etrimstretch_tight() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 10, 30, 0), Clip::new(b, 0, 5, 20)];
    }
    tl.add_transition(0, 20, TransitionKind::Dissolve, 5).unwrap()
}

/// V1: A[0,20)@0 -> B[0,20)@20 under a 9-tick dissolve, C[5,25)@60 after a gap.
fn nle3etrimstretch_pair() -> Timeline {
    let mut tl = cuts();
    tl.tracks[0].clips[2].at = 60;
    tl.add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap()
}

#[test]
fn nle3etrimstretch_a_ripple_trim_in_shrinks_the_dissolve_and_its_crossfade() {
    let tl = nle3etrimstretch_tight();
    // eating 2 of the incoming's 5 ticks keeps the cut at 20 and leaves the dissolve 3, the derived crossfade with it
    let r = tl.ripple_trim_in(0, 1, 2).unwrap();
    assert_eq!((ats(&r), r.tracks[0].clips[1]), (vec![(20, 3, TransitionKind::Dissolve)], Clip::new(SourceId(1), 2, 5, 20)));
    assert_eq!(r.audio_crossfade(1, 1).map(|x| (x.at, x.dur)), Some((20, 3)));
    assert_eq!(r.crossfade_at(1, 1).map(|x| (x.at, x.dur)), Some((20, 3)));
    // the plain trim_in at the cut opens a gap there: the cut is gone, refused by name as before
    assert_eq!(tl.trim_in(0, 1, 2), Err(EditError::Transition));
}

#[test]
fn nle3etrimstretch_an_explicit_audio_crossfade_fits_the_trim() {
    use timeline_core::Curve;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
    let tl = tl.add_audio_xfade(0, 20, 5, Curve::EqualPower).unwrap();
    let t = tl.trim_out(0, 1, 3).unwrap();
    assert_eq!((t.audio_xfades[0].at, t.audio_xfades[0].dur, t.audio_xfades[0].curve), (20, 3, Curve::EqualPower));
}

#[test]
fn nle3etrimstretch_a_ripple_trim_out_moves_the_rest_and_refuses_past_the_handle() {
    // the outgoing A[0,20) of a 50-tick source: out to 45 leaves a 5-tick handle, the dissolve shrinks to 5 at the moved cut
    let r = three().ripple_trim_out(0, 0, 45).unwrap();
    assert_eq!(ats(&r), vec![(45, 5, TransitionKind::Dissolve), (65, 9, WIPE)]);
    // out to the source's end: no handle at all, refused by name (never below 1)
    assert_eq!(three().ripple_trim_out(0, 0, 50), Err(EditError::Handle));
    // the middle B shortened by 5: C and the wipe move 5 earlier, the dissolve stays
    let r = three().ripple_trim_out(0, 1, 15).unwrap();
    assert_eq!((ats(&r), r.tracks[0].clips[2].at), (vec![(20, 9, TransitionKind::Dissolve), (35, 9, WIPE)], 35));
    let text = edl::write(&r, "NLE3").unwrap();
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!((ats(&back), edl::write(&back, "NLE3").unwrap()), (ats(&r), text));
}

#[test]
fn nle3etrimstretch_move_pair_carries_the_transition() {
    let tl = nle3etrimstretch_pair();
    let m = tl.move_pair(0, 0, 10).unwrap();
    assert_eq!(ats(&m), vec![(30, 9, TransitionKind::Dissolve)]);
    assert_eq!(m.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![10, 30, 60]);
    // from either clip of the pair
    assert_eq!(tl.move_pair(0, 1, 10), Ok(m));
    // onto C's span, before zero, a clip with no transition: refused by name
    assert_eq!(tl.move_pair(0, 0, 25), Err(EditError::Overlap));
    assert_eq!(tl.move_pair(0, 0, -1), Err(EditError::Negative));
    assert_eq!(tl.move_pair(0, 2, 1), Err(EditError::Transition));
    // move_many does not carry a transition (measured at the cut, unchanged)
    assert_eq!(tl.move_many(&[(0, 0), (0, 1)], 10), Err(EditError::Transition));
}

#[test]
fn nle3etrimstretch_the_editor_moves_a_pair_and_ripple_trims() {
    use timeline_core::editor::EditorState;
    let tl = nle3etrimstretch_pair();
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.verb("nudge+"), Some(Ok(())));
    assert_eq!(st.timeline, tl.move_pair(0, 0, 1).unwrap());
    assert_eq!(st.set, vec![(0, 0), (0, 1)]);
    let mut st = EditorState::new(three());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("rtrim out -5"), Some(Ok(())));
    assert_eq!(st.timeline, three().ripple_trim_out(0, 1, 15).unwrap());
    assert_eq!(st.verb("rtrim sideways 1"), None);
    st.deselect();
    assert_eq!(st.verb("rtrim in 1"), Some(Err(EditError::NoClip)));
}

// ---- NLE3ESLIP (LEDGER SR704): slip and slide around transitions (named tail block) ----

/// V1: A[0,20)@0 of a 30-tick source (a 10-tick handle) -> B[0,20)@20 under a 9-tick dissolve.
fn nle3eslip_short() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 30);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
    tl.add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap()
}

#[test]
fn nle3eslip_slip_keeps_the_transitions() {
    // B slipped 3: both of its cuts stay where they are, the dissolve and the wipe unchanged
    let s = three().slip(0, 1, 3).unwrap();
    assert_eq!(s.tracks[0].clips[1], Clip::new(SourceId(1), 3, 23, 20));
    assert_eq!(s.tracks[0].transitions, three().tracks[0].transitions);
    // A slipped 25 leaves a 5-tick handle under the 9-tick dissolve: refused by name (no fit on a slip)
    assert_eq!(three().slip(0, 0, 25), Err(EditError::Handle));
}

#[test]
fn nle3eslip_slide_retargets_and_fits_the_dissolve() {
    // a 9-tick dissolve into C; B slid 12 leaves C 8 ticks: the dissolve moves with the cut and fits its room
    let tl = cuts().add_transition(0, 40, TransitionKind::Dissolve, 9).unwrap();
    let s = tl.slide(0, 1, 12).unwrap();
    let (a, b, c) = (SourceId(0), SourceId(1), SourceId(2));
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 0, 32, 0), Clip::new(b, 0, 20, 32), Clip::new(c, 17, 25, 52)]);
    assert_eq!((ats(&s), s.end()), (vec![(52, 8, TransitionKind::Dissolve)], tl.end()));
    let text = edl::write(&s, "NLE3").unwrap();
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!((ats(&back), edl::write(&back, "NLE3").unwrap()), (ats(&s), text));
    // the previous clip's handle under the slid cut: 5 left fits the dissolve to 5, none left is Handle, past it OutOfSource
    assert_eq!(ats(&nle3eslip_short().slide(0, 1, 5).unwrap()), vec![(25, 5, TransitionKind::Dissolve)]);
    assert_eq!(nle3eslip_short().slide(0, 1, 10), Err(EditError::Handle));
    assert_eq!(nle3eslip_short().slide(0, 1, 11), Err(EditError::OutOfSource));
    // the next clip's in point before its source's start; the neighbour-less side onto C's span
    assert_eq!(three().slide(0, 1, -6), Err(EditError::OutOfSource));
    assert_eq!(nle3etrimstretch_pair().slide(0, 1, 21), Err(EditError::Overlap));
}

#[test]
fn nle3eslip_the_editor_slips_and_slides_once() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::new(three());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("slide 5"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (three().slide(0, 1, 5).unwrap(), 1));
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline, three());
    assert_eq!(st.verb("slip 3"), Some(Ok(())));
    let slipped = three().slip(0, 1, 3).unwrap();
    assert_eq!((st.timeline.clone(), st.undo_depth()), (slipped.clone(), 1));
    // refused: the state and the undo stack unchanged
    assert_eq!(st.verb("slip -4"), Some(Err(EditError::OutOfSource)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (slipped, 1));
    assert_eq!(st.verb("slide sideways"), None);
    st.deselect();
    assert_eq!(st.verb("slip 1"), Some(Err(EditError::NoClip)));
}

// ---- NLE3ETRIMGROW (LEDGER SR712): a fitted transition grows back to its asked length (named tail block) ----

/// `nle3etrimstretch_pair` with B trimmed to 5 ticks: the 9-tick dissolve fitted to 5, its ask kept.
fn nle3etrimgrow_shrunk() -> Timeline {
    nle3etrimstretch_pair().trim_out(0, 1, 5).unwrap()
}

/// `(dur, want)` of the transition on V1's cut at 20.
fn nle3etrimgrow_dw(tl: &Timeline) -> (i64, Option<i64>) {
    let x = tl.tracks[0].transitions.iter().find(|x| x.at == 20).unwrap();
    (x.dur, x.want)
}

#[test]
fn nle3etrimgrow_a_freed_room_grows_the_dissolve_back_to_its_ask() {
    let s = nle3etrimgrow_shrunk();
    assert_eq!(nle3etrimgrow_dw(&s), (5, Some(9)));
    // a little room back: the dissolve grows with it, the ask kept
    assert_eq!(nle3etrimgrow_dw(&s.trim_out(0, 1, 7).unwrap()), (7, Some(9)));
    // more room than the ask: back to 9, never past it, the ask cleared
    assert_eq!(nle3etrimgrow_dw(&s.trim_out(0, 1, 30).unwrap()), (9, None));
    // the trim-back is the original timeline
    assert_eq!(s.trim_out(0, 1, 20), Ok(nle3etrimstretch_pair()));
}

#[test]
fn nle3etrimgrow_a_length_set_is_a_fresh_ask() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::new(nle3etrimgrow_shrunk());
    st.select_transition(0, 0).unwrap();
    st.set_transition_dur(4).unwrap();
    assert_eq!(nle3etrimgrow_dw(&st.timeline), (4, None));
    assert_eq!(nle3etrimgrow_dw(&st.timeline.trim_out(0, 1, 20).unwrap()), (4, None));
    // the add op on the cut is the same fresh ask
    let a = nle3etrimgrow_shrunk().add_transition(0, 20, TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(nle3etrimgrow_dw(&a), (3, None));
    assert_eq!(nle3etrimgrow_dw(&a.trim_out(0, 1, 20).unwrap()), (3, None));
}

#[test]
fn nle3etrimgrow_the_derived_crossfade_and_the_slide_follow() {
    // the ripple trim-in that fitted the dissolve to 3, undone by its inverse: the dissolve and A1's crossfade back at 5
    let tl = nle3etrimstretch_tight();
    let r = tl.ripple_trim_in(0, 1, 2).unwrap();
    assert_eq!(nle3etrimgrow_dw(&r), (3, Some(5)));
    let back = r.ripple_trim_in(0, 1, 0).unwrap();
    assert_eq!(nle3etrimgrow_dw(&back), (5, None));
    assert_eq!(back.audio_crossfade(1, 1).map(|x| (x.at, x.dur)), Some((20, 5)));
    assert_eq!(back, tl);
    // SR704's slide that fitted the dissolve to the 5-tick handle, slid back: the original
    let s = nle3eslip_short().slide(0, 1, 5).unwrap();
    assert_eq!((s.tracks[0].transitions[0].dur, s.tracks[0].transitions[0].want), (5, Some(9)));
    assert_eq!(s.slide(0, 1, -5), Ok(nle3eslip_short()));
}

const NLE3ETRIMGROW_EDL: &str = "TITLE: GROW
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE A 00:00:02:00
* UNA SOURCE B 00:00:02:00
* UNA SOURCE C 00:00:02:00

001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20
002  A        V     C        00:00:00:20 00:00:00:20 00:00:00:20 00:00:00:20
002  B        V     D    005 00:00:00:00 00:00:00:05 00:00:00:20 00:00:01:00
* UNA WANT 9
003  C        V     C        00:00:00:05 00:00:01:00 00:00:02:10 00:00:03:05
";

#[test]
fn nle3etrimgrow_the_want_line_round_trips_byte_exact_and_refuses_by_name() {
    let s = nle3etrimgrow_shrunk();
    let text = edl::write(&s, "GROW").unwrap();
    assert_eq!(text, NLE3ETRIMGROW_EDL);
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!((back.tracks[0].transitions.clone(), edl::write(&back, "GROW").unwrap()), (s.tracks[0].transitions.clone(), text));
    // at its ask: no WANT line, the trim-back writes the original's bytes
    let plain = edl::write(&nle3etrimstretch_pair(), "GROW").unwrap();
    assert!(!plain.contains("UNA WANT"), "{plain}");
    assert_eq!(edl::write(&s.trim_out(0, 1, 20).unwrap(), "GROW").unwrap(), plain);
    // refused by name at the WANT line: not above the dissolve's 5, not a number, twice, under a plain cut
    let swap = |to: &str| NLE3ETRIMGROW_EDL.replace("* UNA WANT 9\n", to);
    assert_eq!(edl::parse(&swap("* UNA WANT 5\n"), 25), Err(EdlError::Syntax { line: 11 }));
    assert_eq!(edl::parse(&swap("* UNA WANT 4\n"), 25), Err(EdlError::Syntax { line: 11 }));
    assert_eq!(edl::parse(&swap("* UNA WANT nine\n"), 25), Err(EdlError::Syntax { line: 11 }));
    assert_eq!(edl::parse(&swap("* UNA WANT 9\n* UNA WANT 9\n"), 25), Err(EdlError::Syntax { line: 12 }));
    let first = "001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20\n";
    let orphan = NLE3ETRIMGROW_EDL.replace(first, &format!("{first}* UNA WANT 9\n"));
    assert_eq!(edl::parse(&orphan, 25), Err(EdlError::Syntax { line: 9 }));
}

// ---- STRIATRANSITIONLENGTH (LEDGER SR870): the `dur <n>` word (named tail block) ----

/// `cuts` with a 4-tick dissolve into B at 20, eased In, selected.
fn striatransitionlength_state() -> timeline_core::editor::EditorState {
    let tl = cuts().add_transition(0, 20, TransitionKind::Dissolve, 4).unwrap();
    let mut st = timeline_core::editor::EditorState::new(tl);
    st.select_transition(0, 0).unwrap();
    st.set_transition_ease(timeline_core::Ease::In).unwrap();
    st
}

#[test]
fn striatransitionlength_dur_word_sets_the_length() {
    let mut st = striatransitionlength_state();
    let (tl0, depth) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("dur 7"), Some(Ok(())));
    let want = tl0.add_transition(0, 20, TransitionKind::Dissolve, 7).unwrap();
    assert_eq!(st.timeline, want, "the add op at the same cut, the ease kept");
    assert_eq!(st.timeline.tracks[0].transitions[0].ease, timeline_core::Ease::In);
    assert_eq!((st.transition, st.undo_depth()), (Some((0, 0)), depth + 1), "one undo step, the selection kept");
    assert_eq!(st.verb("dur 7"), Some(Ok(())));
    assert_eq!(st.undo_depth(), depth + 1, "the same length commits nothing");
    let text = edl::write(&st.timeline, "SR870").unwrap();
    assert!(text.contains(" D    007 "), "{text}");
    assert_eq!(edl::parse(&text, 25).unwrap().tracks[0].transitions, st.timeline.tracks[0].transitions);
    assert!(st.undo());
    assert_eq!(st.timeline, tl0);
    // from black: the length change keeps `from_black`
    let fb = cuts().add_transition_from_black(0, 0, TransitionKind::Dissolve, 4).unwrap();
    let mut st = timeline_core::editor::EditorState::new(fb.clone());
    st.select_transition(0, 0).unwrap();
    assert_eq!(st.verb("dur 6"), Some(Ok(())));
    assert_eq!(st.timeline, fb.add_transition_from_black(0, 0, TransitionKind::Dissolve, 6).unwrap());
    assert!(st.timeline.tracks[0].transitions[0].from_black);
}

#[test]
fn striatransitionlength_dur_refusals_by_name() {
    let mut none = timeline_core::editor::EditorState::new(cuts().add_transition(0, 20, TransitionKind::Dissolve, 4).unwrap());
    let before = none.clone();
    assert_eq!(none.verb("dur 7"), Some(Err(EditError::Transition)), "no transition selected");
    assert_eq!(none, before);
    let mut st = striatransitionlength_state();
    for (v, e) in [
        ("dur", EditError::Transition),
        ("dur x", EditError::Transition),
        ("dur 7 8", EditError::Transition),
        ("dur 0", EditError::Transition),
        ("dur -3", EditError::Transition),
        ("dur 21", EditError::Handle),
    ] {
        let before = st.clone();
        assert_eq!(st.verb(v), Some(Err(e)), "{v}");
        assert_eq!(st, before, "{v}");
    }
    assert_eq!(st.verb("durx 3"), None);
    assert_eq!(st.verb("play"), None);
}

// ---- STRIATRANSITIONMORE (LEDGER SR956): `dur` reads a timecode count (named tail block) ----

#[test]
fn striatransitionmore_dur_timecode() {
    let mut st = striatransitionlength_state();
    let (tl0, depth) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("dur 00:00:00:07"), Some(Ok(())));
    let mut by_ticks = striatransitionlength_state();
    assert_eq!(by_ticks.verb("dur 7"), Some(Ok(())));
    assert_eq!(st.timeline, by_ticks.timeline, "a timecode count is the same length as the ticks");
    assert_eq!(st.undo_depth(), depth + 1, "one undo step");
    assert_eq!(st.verb("dur 00:00:00:07"), Some(Ok(())));
    assert_eq!(st.undo_depth(), depth + 1, "the same length by timecode commits nothing");
    for (v, e) in [
        ("dur 00:00:00:25", EditError::Transition),
        ("dur 00;00;00;07", EditError::Transition),
        ("dur 0:7", EditError::Transition),
        ("dur 00:00:00:00", EditError::Transition),
        ("dur 00:00:01:00", EditError::Handle),
    ] {
        let before = st.clone();
        assert_eq!(st.verb(v), Some(Err(e)), "{v}");
        assert_eq!(st, before, "{v}");
    }
    assert!(st.undo());
    assert_eq!(st.timeline, tl0);
    // a time base that is not 1/fps: ticks only
    let mut tl = cuts().add_transition(0, 20, TransitionKind::Dissolve, 4).unwrap();
    tl.tb.num = 1001;
    let mut st = timeline_core::editor::EditorState::new(tl);
    st.select_transition(0, 0).unwrap();
    assert_eq!(st.verb("dur 00:00:00:07"), Some(Err(EditError::Transition)));
    assert_eq!(st.verb("dur 7"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].transitions[0].dur, 7);
}

// ---- STRIATRANSITIONNEXT (LEDGER SR991): `dur` short timecode forms (named tail block) ----

#[test]
fn striatransitionnext_dur_short_timecode() {
    let mut st = striatransitionlength_state();
    let (tl0, depth) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("dur 00:07"), Some(Ok(())));
    let mut by_ticks = striatransitionlength_state();
    assert_eq!(by_ticks.verb("dur 7"), Some(Ok(())));
    assert_eq!(st.timeline, by_ticks.timeline, "`SS:FF` is the same length as the ticks");
    assert_eq!(st.undo_depth(), depth + 1, "one undo step");
    assert_eq!(st.verb("dur 00:00:07"), Some(Ok(())));
    assert_eq!(st.undo_depth(), depth + 1, "the same length by `MM:SS:FF` commits nothing");
    assert_eq!(st.verb("dur 00:09"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].transitions[0].dur, 9);
    for (v, e) in [
        ("dur 0:7", EditError::Transition),
        ("dur 1:00:07", EditError::Transition),
        ("dur 00:25", EditError::Transition),
        ("dur 60:00", EditError::Transition),
        ("dur 00;07", EditError::Transition),
        ("dur 00:00", EditError::Transition),
        ("dur 007:01", EditError::Transition),
        ("dur 01:00", EditError::Handle),
    ] {
        let before = st.clone();
        assert_eq!(st.verb(v), Some(Err(e)), "{v}");
        assert_eq!(st, before, "{v}");
    }
    assert!(st.undo() && st.undo());
    assert_eq!(st.timeline, tl0);
    // a time base that is not 1/fps: ticks only
    let mut tl = cuts().add_transition(0, 20, TransitionKind::Dissolve, 4).unwrap();
    tl.tb.num = 1001;
    let mut st = timeline_core::editor::EditorState::new(tl);
    st.select_transition(0, 0).unwrap();
    assert_eq!(st.verb("dur 00:07"), Some(Err(EditError::Transition)));
}
// ---- STRIAKSLIP (LEDGER SR9002): THE dispatch takes the faces' slip / slide step words (named tail block) ----
// The kernel Player's `,` / `.` keys name `slip-` / `slip+` and hand them to `EditorState::verb` as the host face does:
// each word is its `slip <d>` / `slide <d>` twin (same result, same timeline, same undo depth); any other count is not a
// word. The Player side itself is unexercised here (NLE3E-SLIP-KERNEL-WITNESS).

#[test]
fn striakslip_the_dispatch_takes_the_face_step_words() {
    use timeline_core::editor::EditorState;
    let fresh = || {
        let mut st = EditorState::new(three());
        st.select(0, 1).unwrap();
        st
    };
    for (word, twin) in [("slip+", "slip 1"), ("slip-", "slip -1"), ("slide+", "slide 1"), ("slide-", "slide -1"), ("slip+10", "slip 10"), ("slip-10", "slip -10"), ("slide+10", "slide 10"), ("slide-10", "slide -10")] {
        let (mut a, mut b) = (fresh(), fresh());
        let r = a.verb(word);
        assert!(r.is_some(), "{word} is a word of THE dispatch");
        assert_eq!(r, b.verb(twin), "{word} answers as {twin}");
        assert_eq!((a.timeline.clone(), a.undo_depth()), (b.timeline.clone(), b.undo_depth()), "{word} edits as {twin}");
        assert!(a.undo_depth() <= 1, "{word}: at most one undo step");
    }
    let mut st = fresh();
    for v in ["slip+7", "slip+10x", "slide-010x", "slip10", "slip", "slide*"] {
        assert_eq!(st.verb(v), None, "{v} is not a word");
    }
    assert_eq!((st.timeline.clone(), st.undo_depth()), (three(), 0));
    st.deselect();
    assert_eq!(st.verb("slip+"), Some(Err(EditError::NoClip)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (three(), 0));
}

#[test]
fn striakslip_slipslide_word_maps_the_words() {
    use timeline_core::editor::{SLIP_STEP, slipslide_word};
    assert_eq!(SLIP_STEP, 10);
    for (w, want) in [("slip-", "slip -1"), ("slip+", "slip 1"), ("slide-", "slide -1"), ("slide+", "slide 1"), ("slip-10", "slip -10"), ("slide+10", "slide 10"), ("nudge+", "nudge 1")] {
        assert_eq!(slipslide_word(w).as_deref(), Some(want), "{w}");
    }
    // STRIAHOSTROADS E (SR1354): the host face's `nudge±` / `roll±10` rewrite moved into slipslide_word, so `nudge+` maps
    // (above; was in this refused list) and a non-word on the nudge prefix stays refused.
    for w in ["slip", "slip 1", "slip+7", "slide-010x", "slipx", "nudgex"] {
        assert_eq!(slipslide_word(w), None, "{w}");
    }
}

// ---- STRIATRANSITIONKERNEL (LEDGER SR9057): `dur-` / `dur+` the head cut's transition one tick (named tail block) ----

/// `dur+` with B selected (its head cut at 20 carries the dissolve) selects the transition and lengthens it, one undo step;
/// `dur-` on the selected transition shortens it; A / C (no head transition), a length below 1 and a length past the
/// handle are refused with the state exactly as it was.
#[test]
fn striatransitionkernel_head_step() {
    let tl0 = cuts().add_transition(0, 20, TransitionKind::Dissolve, 4).unwrap();
    let mut st = timeline_core::editor::EditorState::new(tl0.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.head_transition(), Some((0, 0)));
    assert_eq!(st.verb("dur+"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].transitions[0].dur, 5);
    assert_eq!((st.transition, st.selection, st.undo_depth()), (Some((0, 0)), None, 1));
    assert_eq!(st.verb("dur-"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].transitions[0].dur, 4);
    assert_eq!(st.undo_depth(), 2);
    for clip in [0, 2] {
        st.select(0, clip).unwrap();
        let before = st.clone();
        assert_eq!(st.verb("dur+"), Some(Err(EditError::Transition)), "clip {clip}");
        assert_eq!(st, before, "clip {clip}");
    }
    st.select_transition(0, 0).unwrap();
    assert_eq!(st.verb("dur 1"), Some(Ok(())));
    let before = st.clone();
    assert_eq!(st.verb("dur-"), Some(Err(EditError::Transition)));
    assert_eq!(st, before);
    assert_eq!(st.verb("dur 20"), Some(Ok(())));
    st.select(0, 1).unwrap();
    let before = st.clone();
    assert_eq!(st.verb("dur+"), Some(Err(EditError::Handle)));
    assert_eq!(st, before, "a refusal keeps the clip selection");
    while st.undo() {}
    assert_eq!(st.timeline, tl0);
}

// ---- STRIAKDUR (LEDGER SR9089): a selected clip's fade to black is a dur- / dur+ target (named tail block) ----

/// `to_black`: A selected (no head transition) names its fade to black; `dur+` lengthens it, one undo step; a clip with
/// both a head dissolve and a tail fade picks the head; past the handle is refused with the state as it was; with no clip
/// at the playhead `gap_select` gives `dur-` / `dur+` the fade whose span covers it, and other words only deselect.
#[test]
fn striakdur_tail_black_step() {
    let tl0 = to_black();
    let mut st = timeline_core::editor::EditorState::new(tl0.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.head_transition(), Some((0, 0)));
    assert_eq!(st.verb("dur+"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].transitions[0].dur, 6);
    assert!(st.timeline.tracks[0].transitions[0].to_black);
    assert_eq!((st.transition, st.selection, st.undo_depth()), (Some((0, 0)), None, 1));
    assert_eq!(st.verb("dur 30"), Some(Ok(())));
    st.select(0, 0).unwrap();
    let before = st.clone();
    assert_eq!(st.verb("dur+"), Some(Err(EditError::Handle)));
    assert_eq!(st, before);
    while st.undo() {}
    assert_eq!(st.timeline, tl0);

    let both = cuts().add_transition(0, 40, TransitionKind::Dissolve, 4).unwrap().add_transition_to_black(0, 60, TransitionKind::Dissolve, 3).unwrap();
    let mut st = timeline_core::editor::EditorState::new(both);
    st.select(0, 2).unwrap();
    assert_eq!(st.head_transition(), Some((0, 0)), "the head wins over the tail fade");
    st.select(0, 1).unwrap();
    assert_eq!(st.head_transition(), None, "B: no head transition, its tail is a dissolve");

    let mut st = timeline_core::editor::EditorState::new(tl0.clone());
    assert_eq!((st.black_at(19), st.black_at(20), st.black_at(24), st.black_at(25)), (None, Some((0, 0)), Some((0, 0)), None));
    st.select(0, 0).unwrap();
    st.gap_select("dur+", 20);
    assert_eq!((st.selection, st.transition), (None, Some((0, 0))));
    assert_eq!(st.verb("dur-"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].transitions[0].dur, 4);
    st.transition = None;
    st.gap_select("split", 20);
    assert_eq!((st.selection, st.transition), (None, None), "another word only deselects");
    st.gap_select("dur+", 25);
    assert_eq!(st.transition, None);
}
// ---- STRIATRANSITIONALL (LEDGER SR9217): `transition-all` / `transition-none` over the selected cuts (named tail block) ----

/// V1 A[0,10)@0 B[0,10)@10 A[20,30)@20 butted, a gap, B[20,30)@40; A1 the same cut list (sources 60 ticks, 25 fps).
fn striatransitionall_state() -> timeline_core::editor::EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 60);
    let b = tl.add_source("B", 60);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 20, 30, 20), Clip::new(b, 20, 30, 40)];
    }
    timeline_core::editor::EditorState::new(tl)
}

/// The word is the add op chained per selected video cut (audio pairs skipped), ONE undo step; an existing transition
/// is skipped (its kind kept); a kind / tick count is taken; an unbutted or unselected cut gets nothing.
#[test]
fn striatransitionall_adds_every_selected_cut_as_one_commit() {
    let mut st = striatransitionall_state();
    let tl0 = st.timeline.clone();
    st.select_all();
    assert_eq!(st.selected_cuts(), vec![(0, 10), (0, 20)]);
    assert_eq!(st.verb("transition-all W001 4"), Some(Ok(())));
    let want = tl0.add_transition(0, 10, WIPE, 4).unwrap().add_transition(0, 20, WIPE, 4).unwrap();
    assert_eq!(st.timeline, want);
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl0);
    let one = tl0.add_transition(0, 10, WIPE, 3).unwrap();
    st.timeline = one.clone();
    assert_eq!(st.verb("transition-all 5"), Some(Ok(())));
    assert_eq!(st.timeline, one.add_transition(0, 20, TransitionKind::Dissolve, 5).unwrap(), "the existing cut is skipped");
    let d = st.undo_depth();
    assert_eq!(st.verb("transition-all 5"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d, "every cut carries one: nothing commits");
    st.select(0, 1).unwrap();
    st.select_add(0, 2).unwrap();
    assert_eq!(st.selected_cuts(), vec![(0, 20)]);
    println!("striatransitionall: cuts {:?}", st.selected_cuts());
}

/// A cut the add op refuses (one second = 25 ticks, past the incoming's 10) refuses the whole word with nothing changed,
/// and the fold names the FIRST refused cut; no butted pair / no selection / a bad word refuse by name.
#[test]
fn striatransitionall_refuses_whole_and_names_the_cut() {
    let mut st = striatransitionall_state();
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("transition-all"), Some(Err(EditError::NoClip)));
    st.select_all();
    assert_eq!(st.transition_all_dur(), 25);
    assert_eq!(st.verb("transition-all"), Some(Err(EditError::Handle)));
    assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    assert_eq!(st.transition_all_fold(TransitionKind::Dissolve, 25), Err((0, 10, EditError::Handle)));
    for bad in ["transition-all C", "transition-all X99", "transition-all 0", "transition-all D 4 9", "transition-none x"] {
        assert_eq!(st.verb(bad), Some(Err(EditError::Transition)), "{bad}");
    }
    st.select(0, 3).unwrap();
    assert_eq!(st.verb("transition-all 4"), Some(Err(EditError::Transition)));
    assert_eq!(st.verb("transition-none"), Some(Err(EditError::Transition)));
    st.select(1, 0).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!(st.verb("transition-all 4"), Some(Err(EditError::Transition)), "an audio pair is no video cut");
    assert_eq!(st.undo_depth(), 0);
}

/// `transition-none` removes every transition on a selected cut (one undo step) and leaves an unselected cut's.
#[test]
fn striatransitionall_none_removes_the_selected_cuts() {
    let mut st = striatransitionall_state();
    let tl0 = st.timeline.clone();
    let both = tl0.add_transition(0, 10, WIPE, 4).unwrap().add_transition(0, 20, TransitionKind::Dissolve, 4).unwrap();
    st.timeline = both.clone();
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    assert_eq!(st.verb("transition-none"), Some(Ok(())));
    assert_eq!(st.timeline, both.remove_transition(0, 10).unwrap());
    assert_eq!(st.undo_depth(), 1);
    st.select_all();
    assert_eq!(st.verb("transition-none"), Some(Ok(())));
    assert_eq!(st.timeline, tl0);
    assert_eq!(st.undo_depth(), 2);
    assert_eq!(st.verb("transition-none"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 2, "no transition left: nothing commits");
}

// ---- STRIATRANSITIONALLMORE (LEDGER SR9236): the count note and the track label (named tail block) ----

/// A track's label is its kind letter plus its number within the kind (audio first: index 1 is `V1`, not `V2`).
#[test]
fn striatransitionallmore_track_label_by_kind_and_number() {
    let mut tl = Timeline::new(25);
    tl.add_track(Kind::Audio);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    let labels: Vec<String> = (0..5).map(|t| tl.track_label(t)).collect();
    assert_eq!(labels, vec!["A1", "V1", "V2", "A2", "-"]);
    println!("striatransitionallmore: labels {labels:?}");
}

/// Over SR9217's state (two butted video cuts selected): `transition-all 4` gains 2, a second one 0, `transition-none`
/// loses 2; the selection survives each commit, so the before / after count is what changed.
#[test]
fn striatransitionallmore_note_counts_what_changed() {
    let mut st = striatransitionall_state();
    st.select_all();
    let before = st.selected_transitions();
    assert_eq!(before, 0);
    assert_eq!(st.verb("transition-all 4"), Some(Ok(())));
    assert_eq!(st.transition_all_note("transition-all", before), "transition-all: 2 cuts gained a transition");
    let before = st.selected_transitions();
    assert_eq!(st.verb("transition-all 4"), Some(Ok(())));
    assert_eq!(st.transition_all_note("transition-all", before), "transition-all: 0 cuts gained a transition");
    st.timeline = st.timeline.remove_transition(0, 20).unwrap();
    let before = st.selected_transitions();
    assert_eq!(before, 1);
    assert_eq!(st.verb("transition-none"), Some(Ok(())));
    assert_eq!(st.transition_all_note("transition-none", before), "transition-none: 1 cut lost a transition");
    println!("striatransitionallmore: notes 2 / 0 / 1");
}
// ---- STRIASPLITEVERY (LEDGER SR9259): a cut inside a transition refuses the whole word (named tail block) ----

/// `three()`: B[0,20)@20 is the incoming of a 9-tick dissolve. `split-every 5` on it would cut at 25, inside the
/// dissolve: the model's `split` refuses (`Handle`) and nothing changes (no undo step); `split-every 10` cuts only at
/// 30, past the dissolve, and commits.
#[test]
fn striasplitevery_cut_inside_a_transition_refuses_the_word() {
    use timeline_core::editor::EditorState;
    let tl = three();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("split-every 5"), Some(Err(EditError::Handle)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    assert_eq!(st.verb("split-every 10"), Some(Ok(())));
    assert_eq!(st.timeline, tl.split(0, 30).unwrap());
    assert_eq!(st.undo_depth(), 1);
    println!("striasplitevery: inside the dissolve -> Handle; past it -> {} clips", st.timeline.tracks[0].clips.len());
}

// ---- STRIASPLITCOUNT (LEDGER SR9277): a cut inside a transition refuses the whole word (named tail block) ----

/// `three()`: B[0,20)@20 is the incoming of a 9-tick dissolve. `split-count 4` would cut at 25, inside the dissolve:
/// the model's `split` refuses (`Handle`) and nothing changes; `split-count 2` cuts only at 30 and commits.
#[test]
fn striasplitcount_cut_inside_a_transition_refuses_the_word() {
    use timeline_core::editor::EditorState;
    let tl = three();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("split-count 4"), Some(Err(EditError::Handle)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    assert_eq!(st.verb("split-count 2"), Some(Ok(())));
    assert_eq!(st.timeline, tl.split(0, 30).unwrap());
    assert_eq!(st.undo_depth(), 1);
    println!("striasplitcount: inside the dissolve -> Handle; halves -> {} clips", st.timeline.tracks[0].clips.len());
}
// ---- STRIASELECTTRANSITIONS (LEDGER SR9291): transition-next / transition-prev step the one selection (named tail block) ----

/// `three()` (V1: D 9 at 20, W001 9 at 40) plus a second video track with a dissolve at 20: the steps run in (tick, track)
/// order from the playhead, then from the selected one, wrap at both ends, put the playhead on the cut, clear the clip
/// selection, and push no undo step nor change the timeline.
#[test]
fn striaselecttransitions_steps_in_tick_track_order() {
    use timeline_core::editor::EditorState;
    let mut tl = three();
    tl.add_track(Kind::Video);
    tl.tracks[1].clips = vec![Clip::new(SourceId(0), 0, 20, 0), Clip::new(SourceId(1), 0, 20, 20)];
    let tl = tl.add_transition(1, 20, TransitionKind::Dissolve, 5).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    let mut seen = Vec::new();
    for _ in 0..4 {
        assert_eq!(st.verb("transition-next"), Some(Ok(())));
        seen.push((st.transition, st.playhead));
    }
    assert_eq!(seen, vec![(Some((0, 0)), 20), (Some((1, 0)), 20), (Some((0, 1)), 40), (Some((0, 0)), 20)], "the last wraps");
    assert_eq!((st.selection, st.set.len()), (None, 0), "the clips are deselected");
    assert_eq!(st.verb("transition-prev"), Some(Ok(())));
    assert_eq!((st.transition, st.playhead), (Some((0, 1)), 40), "prev from the first wraps to the last");
    assert_eq!(st.verb("transition-prev"), Some(Ok(())));
    assert_eq!((st.transition, st.playhead), (Some((1, 0)), 20));
    st.transition = None;
    st.seek(30);
    assert_eq!(st.verb("transition-prev"), Some(Ok(())));
    assert_eq!((st.transition, st.playhead), (Some((1, 0)), 20), "from the playhead: the last cut before it, the higher track");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
}

/// A timeline with no transition refuses both words by name; nothing is selected and the playhead stays.
#[test]
fn striaselecttransitions_none_is_refused_by_name() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::new(cuts());
    st.seek(7);
    for w in ["transition-next", "transition-prev"] {
        assert_eq!(st.verb(w), Some(Err(EditError::NoTransition)), "{w}");
    }
    assert_eq!((st.transition, st.playhead, st.undo_depth()), (None, 7, 0));
    assert_eq!(EditError::NoTransition.to_string(), "no transition on the timeline");
}

// ---- STRIAMOVESETCARRY (LEDGER SR9301): a moved set rides the joins between its own clips (named tail block) ----

/// `three()` plus an audio track A1: A[0,20)@60 -> B[0,20)@80 under a 5-tick explicit linear crossfade.
fn striamovesetcarry_av() -> Timeline {
    use timeline_core::Curve;
    let mut tl = three();
    let a1 = tl.add_track(Kind::Audio);
    tl.tracks[a1].clips = vec![Clip::new(SourceId(0), 0, 20, 60), Clip::new(SourceId(1), 0, 20, 80)];
    tl.add_audio_xfade(a1, 80, 5, Curve::Linear).unwrap()
}

/// A set of five (V1's three clips, A1's two) moved +5 carries the dissolve, the wipe and the explicit crossfade as ONE
/// step; a join with one clip moved and one left (V1 {B, C}: A stays at the dissolve; A1's B alone) is refused
/// `Transition` and changes nothing; `move_many` alone still pins them (unchanged).
#[test]
fn striamovesetcarry_a_set_carries_its_joins() {
    use timeline_core::editor::EditorState;
    let tl = striamovesetcarry_av();
    let all = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)];
    let mut st = EditorState::new(tl.clone());
    st.select_many(&all, false);
    assert_eq!(st.move_set(5), Ok(()));
    assert_eq!(ats(&st.timeline), vec![(25, 9, TransitionKind::Dissolve), (45, 9, WIPE)]);
    assert_eq!(st.timeline.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![5, 25, 45]);
    assert_eq!(st.timeline.tracks[1].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![65, 85]);
    assert_eq!(st.timeline.audio_xfades.iter().map(|x| (x.track, x.at, x.dur)).collect::<Vec<_>>(), vec![(1, 85, 5)]);
    assert_eq!((st.undo_depth(), st.set.clone()), (1, all.to_vec()));
    let mut half = EditorState::new(tl.clone());
    half.select_many(&[(0, 1), (0, 2)], false);
    assert_eq!(half.move_set(10), Err(EditError::Transition), "B and C moved, A left at the dissolve");
    assert_eq!((&half.timeline, half.undo_depth()), (&tl, 0));
    half.select_many(&[(1, 1)], false);
    assert_eq!(half.move_set(1), Err(EditError::Transition), "A1's B moved, A1's A left at the crossfade");
    assert_eq!((&half.timeline, half.undo_depth()), (&tl, 0));
    assert_eq!(three().move_many(&[(0, 0), (0, 1), (0, 2)], 5), Err(EditError::Transition));
    println!("striamovesetcarry: set +5 carries 25/45 + xfade 85; half-moved join Transition");
}

/// The words ride it with no change of their own: `nudge+` on V1's three clips is one step with both transitions; on
/// {B, C} it is refused `Transition`; `move-here` at playhead 10 lands the three-clip set (and its transitions) at 10.
#[test]
fn striamovesetcarry_the_editor_moves_a_transitioned_set() {
    use timeline_core::editor::EditorState;
    let three_clips = [(0, 0), (0, 1), (0, 2)];
    let mut st = EditorState::new(three());
    st.select_many(&three_clips, false);
    assert_eq!(st.verb("nudge+"), Some(Ok(())));
    assert_eq!(ats(&st.timeline), vec![(21, 9, TransitionKind::Dissolve), (41, 9, WIPE)]);
    assert_eq!((st.undo_depth(), st.set.clone()), (1, three_clips.to_vec()));
    let mut bc = EditorState::new(three());
    bc.select_many(&[(0, 1), (0, 2)], false);
    assert_eq!(bc.verb("nudge+"), Some(Err(EditError::Transition)));
    assert_eq!((&bc.timeline, bc.undo_depth()), (&three(), 0));
    let mut here = EditorState::new(three());
    here.select_many(&three_clips, false);
    here.seek(10);
    assert_eq!(here.verb("move-here"), Some(Ok(())));
    assert_eq!(ats(&here.timeline), vec![(30, 9, TransitionKind::Dissolve), (50, 9, WIPE)]);
    assert_eq!(here.timeline.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![10, 30, 50]);
    assert_eq!(here.undo_depth(), 1);
    println!("striamovesetcarry: nudge+ on three clips one step; {{B,C}} refused Transition; move-here lands at 10");
}
// ---- STRIATRANSITIONSTEPMORE (LEDGER SR9310): transition-first / transition-last select the edges of the order (named tail block) ----

/// `three()` plus a second video track with a dissolve at 20 (the parent's timeline): `transition-first` selects the
/// (tick, track)-first one and `transition-last` the last, each with the playhead on its cut and the clips deselected; no
/// undo step, the timeline unchanged; a timeline with none refuses both by name.
#[test]
fn striatransitionstepmore_first_last_select_the_edges() {
    use timeline_core::editor::EditorState;
    let mut tl = three();
    tl.add_track(Kind::Video);
    tl.tracks[1].clips = vec![Clip::new(SourceId(0), 0, 20, 0), Clip::new(SourceId(1), 0, 20, 20)];
    let tl = tl.add_transition(1, 20, TransitionKind::Dissolve, 5).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("transition-last"), Some(Ok(())));
    assert_eq!((st.transition, st.playhead), (Some((0, 1)), 40));
    assert_eq!((st.selection, st.set.len()), (None, 0), "the clips are deselected");
    assert_eq!(st.verb("transition-first"), Some(Ok(())));
    assert_eq!((st.transition, st.playhead), (Some((0, 0)), 20));
    assert_eq!(st.verb("transition-first"), Some(Ok(())), "again: the same pick");
    assert_eq!((st.transition, st.playhead), (Some((0, 0)), 20));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    let mut bare = EditorState::new(cuts());
    bare.seek(7);
    for w in ["transition-first", "transition-last"] {
        assert_eq!(bare.verb(w), Some(Err(EditError::NoTransition)), "{w}");
    }
    assert_eq!((bare.transition, bare.playhead, bare.undo_depth()), (None, 7, 0));
}

// ---- STRIAMOVETRACKS (LEDGER SR9317): the selection one track of its kind up / down (named tail block) ----

/// `striamovesetcarry_av()` (V1 0: A, B, C under the dissolve at 20 and the wipe at 40; A1 1: A, B under the explicit
/// crossfade at 80) plus V2 2 and A2 3, interleaved so "the next track of its kind" skips the other kind.
fn striamovetracks_av() -> Timeline {
    let mut tl = striamovesetcarry_av();
    assert_eq!((tl.add_track(Kind::Video), tl.add_track(Kind::Audio)), (2, 3));
    tl
}

/// `clips-up` on all five clips moves V1's three to V2 and A1's two to A2 at the same ticks with the dissolve, the wipe
/// and the explicit crossfade, as ONE step, the set following; again it is `NoTrack` and changes nothing; `clips-down`
/// brings back the very timeline it started from.
#[test]
fn striamovetracks_a_set_changes_tracks() {
    use timeline_core::editor::EditorState;
    let tl = striamovetracks_av();
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)], false);
    assert_eq!(st.verb("clips-up"), Some(Ok(())));
    let t = &st.timeline;
    assert!(t.tracks[0].clips.is_empty() && t.tracks[0].transitions.is_empty() && t.tracks[1].clips.is_empty());
    assert_eq!(t.tracks[2].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0, 20, 40]);
    assert_eq!(t.tracks[2].transitions.iter().map(|x| (x.at, x.dur, x.kind)).collect::<Vec<_>>(), vec![(20, 9, TransitionKind::Dissolve), (40, 9, WIPE)]);
    assert_eq!(t.tracks[3].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![60, 80]);
    assert_eq!(t.audio_xfades.iter().map(|x| (x.track, x.at, x.dur)).collect::<Vec<_>>(), vec![(3, 80, 5)]);
    assert_eq!(t.crossfade_at(3, 1), tl.crossfade_at(1, 1));
    assert_eq!((st.undo_depth(), st.set.clone()), (1, vec![(2, 0), (2, 1), (2, 2), (3, 0), (3, 1)]));
    let up = st.timeline.clone();
    assert_eq!(st.verb("clips-up"), Some(Err(EditError::NoTrack)));
    assert_eq!((&st.timeline, st.undo_depth()), (&up, 1));
    assert_eq!(st.verb("clips-down"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 2));
    println!("striamovetracks: clips-up moves 5 clips V1->V2 / A1->A2 with 20/40 + xfade 80, one step; again NoTrack");
}

/// Refused whole by the op's name, nothing changed and no undo step: a join split by the move (V1's B alone: A and C
/// stay at its two transitions; A1's B alone: A stays at the crossfade) `Transition`; a landing spot taken `Overlap`; no
/// video track below V1 `NoTrack`; nothing selected `NoClip`.
#[test]
fn striamovetracks_refusals_by_name() {
    use timeline_core::editor::EditorState;
    let tl = striamovetracks_av();
    let mut st = EditorState::new(tl.clone());
    for pick in [(0, 1), (1, 1)] {
        st.select(pick.0, pick.1).unwrap();
        assert_eq!(st.verb("clips-up"), Some(Err(EditError::Transition)), "{pick:?}");
        assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    }
    let mut taken = cuts();
    let v2 = taken.add_track(Kind::Video);
    taken.tracks[v2].clips = vec![Clip::new(SourceId(2), 0, 10, 30)];
    let mut st = EditorState::new(taken.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("clips-up"), Some(Err(EditError::Overlap)));
    assert_eq!(st.verb("clips-down"), Some(Err(EditError::NoTrack)));
    st.deselect();
    assert_eq!(st.verb("clips-up"), Some(Err(EditError::NoClip)));
    assert_eq!((&st.timeline, st.undo_depth()), (&taken, 0));
    println!("striamovetracks: {{B}} Transition, taken Overlap, V1 down NoTrack, none NoClip");
}

// ---- STRIAMOVETRACKSDRAG (LEDGER SR9339): a set drag across tracks (named tail block) ----

/// `striamovetracks_av()` plus V3 4 and A3 5, all five clips selected; a press on V1's B (no snap) dragged +5 ticks onto
/// row V3 is two `clips-up` then `move_set(5)` by hand, in the preview and on release, as ONE undo step; the set and the
/// primary land on V3 / A3; one undo restores the timeline.
#[test]
fn striamovetracksdrag_a_set_drag_changes_tracks() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{Drag, DragKind, Layout};
    let mut tl = striamovetracks_av();
    assert_eq!((tl.add_track(Kind::Video), tl.add_track(Kind::Audio)), (4, 5));
    let all = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)];
    let mut hand = EditorState::new(tl.clone());
    hand.select_many(&all, false);
    assert_eq!(hand.verb("clips-up"), Some(Ok(())));
    assert_eq!(hand.verb("clips-up"), Some(Ok(())));
    assert_eq!(hand.move_set(5), Ok(()));
    let want = hand.timeline.clone();
    let mut st = EditorState::new(tl.clone());
    st.select_many(&all, false);
    let l = Layout::of(1024, 400, &st);
    let (x, y) = l.point(0, 25);
    let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
    assert_eq!((d.kind, d.track, d.idx), (DragKind::Move, 0, 1));
    d.update(&st, x + 5.0 * l.zoom as f64, l.point(4, 25).1);
    assert_eq!((d.delta, d.to_track), (5, 4));
    assert_eq!(d.shown(&st).map(|s| s.timeline), Some(want.clone()), "the preview is the cross-track move");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!((&st.timeline, st.undo_depth()), (&want, 1));
    assert!(st.timeline.tracks[0].clips.is_empty() && st.timeline.tracks[1].clips.is_empty());
    assert_eq!(st.timeline.tracks[4].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![5, 25, 45]);
    assert_eq!((st.selection, st.set.clone()), (Some((4, 1)), vec![(4, 0), (4, 1), (4, 2), (5, 0), (5, 1)]));
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striamovetracksdrag: 5 clips dragged V1 -> V3 / A1 -> A3 +5, one step, preview == release");
}

/// A set drag onto a row whose landing spot is taken is refused `Overlap` and changes nothing (timeline, undo, set,
/// primary), with no preview; a pointer on a row of the OTHER kind keeps the press track, the release is `move_set`.
#[test]
fn striamovetracksdrag_refusals_and_own_row() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{Drag, Layout};
    let mut taken = striamovetracks_av();
    taken.tracks[2].clips = vec![Clip::new(SourceId(0), 0, 10, 30)];
    taken.validate().unwrap();
    let three = [(0, 0), (0, 1), (0, 2)];
    let mut st = EditorState::new(taken.clone());
    st.select_many(&three, false);
    let l = Layout::of(1024, 400, &st);
    let (x, y) = l.point(0, 25);
    let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
    d.update(&st, x, l.point(2, 25).1);
    assert_eq!((d.delta, d.to_track), (0, 2));
    assert!(d.shown(&st).is_none());
    assert_eq!(d.finish(&mut st), Err(EditError::Overlap));
    assert_eq!((&st.timeline, st.undo_depth()), (&taken, 0));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), three.to_vec()));
    let mut hand = EditorState::new(taken.clone());
    hand.select_many(&three, false);
    assert_eq!(hand.move_set(5), Ok(()));
    let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
    d.update(&st, x + 5.0 * l.zoom as f64, l.point(1, 25).1);
    assert_eq!((d.delta, d.to_track), (5, 0), "an audio row is not a landing row for V1");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!((&st.timeline, st.undo_depth()), (&hand.timeline, 1));
    println!("striamovetracksdrag: taken V2 spot Overlap, nothing changed; an audio row keeps V1 (move_set)");
}

// ---- STRIAMOVETRACKSHOP (LEDGER SR9400): a move N tracks away is ONE transaction (named tail block) ----

/// `striamovetracks_av()` plus V3 4 and A3 5, with V2 taken at 0..50 under all of V1's clips: `clips-up` still lands on
/// the taken V2 (`Overlap`, nothing changed), but `clips-to V3` hops over it as ONE transaction and ONE undo step, the
/// dissolve, the wipe and the explicit crossfade riding along, V2 untouched, the set and the primary on V3 / A3.
#[test]
fn striamovetrackshop_hops_a_taken_row() {
    use timeline_core::editor::EditorState;
    let mut tl = striamovetracks_av();
    assert_eq!((tl.add_track(Kind::Video), tl.add_track(Kind::Audio)), (4, 5));
    tl.tracks[2].clips = vec![Clip::new(SourceId(0), 0, 50, 0)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)], false);
    assert_eq!(st.verb("clips-up"), Some(Err(EditError::Overlap)), "one step still lands on the taken V2");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    assert_eq!(st.verb("clips-to V3"), Some(Ok(())));
    let t = &st.timeline;
    assert!(t.tracks[0].clips.is_empty() && t.tracks[0].transitions.is_empty() && t.tracks[1].clips.is_empty());
    assert_eq!(t.tracks[2].clips, tl.tracks[2].clips);
    assert_eq!(t.tracks[4].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0, 20, 40]);
    assert_eq!(t.tracks[4].transitions.iter().map(|x| (x.at, x.dur, x.kind)).collect::<Vec<_>>(), vec![(20, 9, TransitionKind::Dissolve), (40, 9, WIPE)]);
    assert_eq!(t.tracks[5].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![60, 80]);
    assert_eq!(t.audio_xfades.iter().map(|x| (x.track, x.at, x.dur)).collect::<Vec<_>>(), vec![(5, 80, 5)]);
    assert_eq!((st.undo_depth(), st.selection, st.set.clone()), (1, Some((4, 0)), vec![(4, 0), (4, 1), (4, 2), (5, 0), (5, 1)]));
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striamovetrackshop: clips-up onto taken V2 Overlap; clips-to V3 hops it, joins carried, one step");
}

/// V2 taken at 0..50: a set dragged one row up and +60 ticks lands where the delta freed the spot (the hop alone would
/// overlap), joins carried to their new ticks, ONE undo step. Refused whole, nothing changed (timeline, undo, set,
/// primary): a final spot still taken (+10) `Overlap`, a join split by the move (V1's B alone) `Transition`, a landing
/// before tick 0 (-70) `Negative`.
#[test]
fn striamovetrackshop_delta_frees_the_spot() {
    use timeline_core::editor::EditorState;
    let mut tl = striamovetracks_av();
    tl.tracks[2].clips = vec![Clip::new(SourceId(0), 0, 50, 0)];
    tl.validate().unwrap();
    let all = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)];
    let mut st = EditorState::new(tl.clone());
    st.select_many(&all, false);
    assert_eq!(st.move_set_rows(0, 2, 60), Ok(()));
    let t = &st.timeline;
    assert!(t.tracks[0].clips.is_empty() && t.tracks[1].clips.is_empty());
    assert_eq!(t.tracks[2].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0, 60, 80, 100]);
    assert_eq!(t.tracks[2].transitions.iter().map(|x| (x.at, x.dur, x.kind)).collect::<Vec<_>>(), vec![(80, 9, TransitionKind::Dissolve), (100, 9, WIPE)]);
    assert_eq!(t.tracks[3].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![120, 140]);
    assert_eq!(t.audio_xfades.iter().map(|x| (x.track, x.at, x.dur)).collect::<Vec<_>>(), vec![(3, 140, 5)]);
    assert_eq!((st.undo_depth(), st.selection, st.set.clone()), (1, Some((2, 1)), vec![(2, 1), (2, 2), (2, 3), (3, 0), (3, 1)]));
    for (picks, delta, e) in [(&all[..], 10i64, EditError::Overlap), (&[(0usize, 1usize)][..], 60, EditError::Transition), (&all[..], -70, EditError::Negative)] {
        let mut st = EditorState::new(tl.clone());
        st.select_many(picks, false);
        let (sel, set) = (st.selection, st.set.clone());
        assert_eq!(st.move_set_rows(0, 2, delta), Err(e), "{delta}");
        assert_eq!((&st.timeline, st.undo_depth(), st.selection, st.set.clone()), (&tl, 0, sel, set), "{delta}");
    }
    println!("striamovetrackshop: V1 -> V2 +60 past the taken 0..50, one step; +10 Overlap, B alone Transition, -70 Negative");
}

// ---- STRIAMOVERESELECTONE (LEDGER SR9819): `move_set` rebuilds the set through the one `commit_moved` (named tail block) ----

/// `nudge+` on V1's three clips and A1's two (`move_set` through `commit_moved`) keeps all five picks on their moved
/// clips and the primary on its own clip, ONE undo step; the clips sit one tick later.
#[test]
fn striamovereselectone_nudge_keeps_every_pick() {
    use timeline_core::editor::EditorState;
    let all = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)];
    let mut st = EditorState::new(striamovesetcarry_av());
    st.select_many(&all, false);
    let primary = st.selection;
    assert!(primary.is_some());
    assert_eq!(st.verb("nudge+"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![1, 21, 41]);
    assert_eq!(st.timeline.tracks[1].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![61, 81]);
    assert_eq!((st.undo_depth(), st.set.clone(), st.selection), (1, all.to_vec(), primary));
    println!("striamovereselectone: nudge+ keeps 5 picks and the primary, one step");
}

/// A locked track refuses all three roads through `commit_moved` by `Locked` (a behaviour change: `clips-up` and the
/// cross-row set drag were a silent `Ok` no-op): `nudge+` with V1 locked, `clips-up` and `move_set_rows(0, 2, 0)` with
/// V2 locked; each leaves the timeline, the undo depth, the primary and the set unchanged.
#[test]
fn striamovereselectone_locked_track_refuses_by_name() {
    use timeline_core::editor::EditorState;
    let three = [(0, 0), (0, 1), (0, 2)];
    for lock in [0usize, 2] {
        let mut tl = striamovetracks_av();
        tl.tracks[lock].locked = true;
        let mut st = EditorState::new(tl.clone());
        st.select_many(&three, false);
        let (sel, set) = (st.selection, st.set.clone());
        let got = if lock == 0 { vec![st.verb("nudge+")] } else { vec![st.verb("clips-up"), Some(st.move_set_rows(0, 2, 0))] };
        for r in got {
            assert_eq!(r, Some(Err(EditError::Locked)), "lock {lock}");
            assert_eq!((&st.timeline, st.undo_depth(), st.selection, st.set.clone()), (&tl, 0, sel, set.clone()), "lock {lock}");
        }
    }
    println!("striamovereselectone: nudge+ (V1 locked), clips-up and move_set_rows (V2 locked) refused Locked, nothing changed");
}

// ---- STRIACOMMITRESULT (LEDGER SR9825): every fixed commit site returns the lock refusal (named tail block) ----

/// V1 0 and A1 1 alike at 25 fps: A[10,30)@0 and A[30,50)@20 (a through edit at 20), a gap 40..60, B[20,40)@60.
fn striacommitresult_tl() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 100);
    assert_eq!((tl.add_track(Kind::Video), tl.add_track(Kind::Audio)), (0, 1));
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 10, 30, 0), Clip::new(a, 30, 50, 20), Clip::new(b, 20, 40, 60)];
    }
    tl.validate().unwrap();
    tl
}

/// One word per editor.rs fn whose dropped `commit` Result SR9825 returns (28 rows, each with its setup; `track-dup` passes the lock since SR9835). Every row runs
/// twice from the same setup: unlocked the word is `Ok` and changes the timeline (so a row that never reaches `commit`
/// fails here); with EVERY track locked it is `Locked`, and the timeline, the undo depth, the primary and the set are
/// unchanged (a behaviour change: each was a silent `Ok` that changed nothing).
#[test]
fn striacommitresult_locked_track_refuses_every_word() {
    use timeline_core::editor::EditorState;
    fn ok(s: &mut EditorState, w: &str) {
        assert_eq!(s.verb(w), Some(Ok(())), "setup {w}");
    }
    fn marks(s: &mut EditorState, a: i64, b: i64) {
        s.set_marks((Some(a), Some(b))).unwrap();
    }
    fn look(s: &mut EditorState) {
        s.timeline.tracks[0].clips[0] = s.timeline.tracks[0].clips[0].with_opacity(60);
    }
    fn src_b(s: &mut EditorState) {
        s.select(0, 0).unwrap();
        ok(s, "source B");
        s.source_seek(20).unwrap();
    }
    let rows: [(&str, fn(&mut EditorState)); 28] = [
        ("transition-all 4", |s| { s.select(0, 0).unwrap(); s.select_add(0, 1).unwrap(); }),
        ("transition-none", |s| { s.select(0, 0).unwrap(); s.select_add(0, 1).unwrap(); ok(s, "transition-all 4"); }),
        ("extend-in", |s| { s.select(0, 2).unwrap(); s.seek(50); }),
        ("clip-name Intro", |s| s.select(0, 0).unwrap()),
        ("snapshot-restore keep", |s| { ok(s, "snapshot keep"); s.select(0, 2).unwrap(); ok(s, "delete"); }),
        ("trim-marks", |s| { marks(s, 5, 70); s.select(0, 0).unwrap(); }),
        ("reverse-order", |s| { s.select(0, 0).unwrap(); s.select_add(0, 1).unwrap(); }),
        ("lift-marks", |s| marks(s, 5, 15)),
        ("heal", |s| { s.select(0, 0).unwrap(); s.select_add(0, 1).unwrap(); }),
        ("replace", src_b),
        ("split-every 5", |s| s.select(0, 0).unwrap()),
        ("crop-marks", |s| marks(s, 5, 70)),
        ("heal", |s| s.deselect()),
        ("duration 10", |s| s.select(0, 2).unwrap()),
        ("gap-close", |s| { s.select(0, 0).unwrap(); s.seek(50); }),
        ("replace all", src_b),
        ("match-attrs", |s| { look(s); s.select(0, 1).unwrap(); s.select_add(0, 0).unwrap(); }),
        ("duration+", |s| s.select(0, 2).unwrap()),
        ("align-here", |s| { s.select(0, 2).unwrap(); s.seek(45); }),
        ("reset-attrs", |s| { look(s); s.select(0, 0).unwrap(); }),
        ("gap-close-all", |s| s.select(0, 0).unwrap()),
        ("track-clear", |s| s.select(0, 0).unwrap()),
        ("gap-close-tracks", |s| s.deselect()),
        ("fill-gap", |s| s.select(0, 1).unwrap()),
        ("attrs-paste", |s| { look(s); s.select(0, 0).unwrap(); ok(s, "attrs-copy"); s.select(0, 1).unwrap(); }),
        ("gap-close-sync", |s| s.deselect()),
        ("track-cut-marks", |s| { marks(s, 20, 40); s.select(0, 0).unwrap(); }),
        ("fill-gaps", |s| s.select(0, 1).unwrap()),
    ];
    for (word, setup) in rows {
        let mut st = EditorState::new(striacommitresult_tl());
        setup(&mut st);
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb(word), Some(Ok(())), "unlocked {word}");
        assert_ne!(st.timeline, tl0, "unlocked {word} changes the timeline");
        let mut st = EditorState::new(striacommitresult_tl());
        setup(&mut st);
        for tr in st.timeline.tracks.iter_mut() {
            tr.locked = true;
        }
        let before = (st.timeline.clone(), st.undo_depth(), st.selection, st.set.clone());
        assert_eq!(st.verb(word), Some(Err(EditError::Locked)), "locked {word}");
        assert_eq!((st.timeline.clone(), st.undo_depth(), st.selection, st.set.clone()), before, "locked {word} changes nothing");
    }
    println!("striacommitresult: 28 words Ok unlocked, Locked with every track locked, nothing changed");
}
// ---- STRIALOCKGUARDINDEX (LEDGER SR9835): the track-list words over a locked track (named tail block) ----

/// With A1 locked on V1 + A1, `track-dup` on a V1 clip, `track+ video` and `track- V` each commit one undo step and A1's
/// clips arrive intact at its new index; with EVERY track locked `track-dup` passes too (SR9825's row, moved here); a
/// locked V2 moves with `track-up`.
#[test]
fn strialockguardindex_track_words_pass_a_locked_track() {
    use timeline_core::editor::EditorState;
    let a1 = striacommitresult_tl().tracks[1].clips.clone();
    let locked = || {
        let mut st = EditorState::new(striacommitresult_tl());
        assert_eq!(st.verb("track-lock A"), Some(Ok(())));
        st
    };
    let mut st = locked();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("track-dup"), Some(Ok(())), "the copy goes after V1, A1 untouched");
    assert_eq!((st.timeline.tracks.len(), st.timeline.tracks[2].locked, &st.timeline.tracks[2].clips), (3, true, &a1));
    let mut st = locked();
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.timeline.tracks[2].locked, &st.timeline.tracks[2].clips), (2, true, &a1));
    let mut st = locked();
    assert_eq!(st.verb("track- V"), Some(Ok(())), "removing V1 leaves A1 at index 0");
    assert_eq!((st.timeline.tracks.len(), st.timeline.tracks[0].locked, &st.timeline.tracks[0].clips), (1, true, &a1));
    let mut st = EditorState::new(striacommitresult_tl());
    st.select(0, 0).unwrap();
    for tr in st.timeline.tracks.iter_mut() {
        tr.locked = true;
    }
    assert_eq!(st.verb("track-dup"), Some(Ok(())), "every track locked: the copy changes none of them");
    let mut st = EditorState::new(striacommitresult_tl());
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    st.timeline.tracks[1].clips = st.timeline.tracks[0].clips.clone();
    st.timeline.tracks[0].clips.clear();
    assert_eq!(st.verb("track-lock V2"), Some(Ok(())));
    let v2 = st.timeline.tracks[1].clips.clone();
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("track-up"), Some(Ok(())), "a locked V2 swapped intact");
    assert_eq!((st.timeline.tracks[0].locked, &st.timeline.tracks[0].clips), (true, &v2));
    println!("strialockguardindex: track-dup / track+ / track- / track-up pass a locked track that only moves");
}

/// A1 locked and an identical unlocked A2 (`track-dup` before the lock): `track- A` removes A1 and is refused `Locked`,
/// timeline and undo depth unchanged (before SR9835 the index walk read A2 in A1's slot and the delete passed); `track- A2`
/// passes.
#[test]
fn strialockguardindex_removing_a_locked_track_refuses() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::new(striacommitresult_tl());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("track-dup"), Some(Ok(())));
    assert_eq!(st.verb("track-lock A"), Some(Ok(())));
    assert!(st.timeline.tracks[1].locked && !st.timeline.tracks[2].locked);
    let before = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("track- A"), Some(Err(EditError::Locked)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), before, "refused: nothing moved");
    assert_eq!(st.verb("track- A2"), Some(Ok(())), "the unlocked twin goes");
    assert!(st.timeline.tracks[1].locked && st.timeline.tracks.len() == 2);
    println!("strialockguardindex: removing a locked track refuses even with an identical neighbour");
}
// ---- STRIATRACKOPLOCKPICKS (LEDGER SR9847): a refused track removal keeps the picks (named tail block) ----

/// V1 + A1 + A2 (A2 a `track-dup` of A1 taken before the lock), A1 locked, a clip of A2 selected and the target on A2:
/// `track- A` is refused `Locked` and the timeline, the undo depth, the selection, the set, the transition and the target
/// are all as before (before SR9847 the selection had moved down onto A1's clip and the target was gone); bare `track-` on
/// an A1 clip is refused the same; `track- A2` then passes with today's result (its picks dropped with it).
#[test]
fn striatrackoplockpicks_track_remove_refusal_keeps_the_picks() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::new(striacommitresult_tl());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("track-dup"), Some(Ok(())));
    assert_eq!(st.verb("track-lock A"), Some(Ok(())));
    st.select(2, 1).unwrap();
    st.target = Some(2);
    let picks = |st: &EditorState| (st.timeline.clone(), st.undo_depth(), st.selection, st.set.clone(), st.transition, st.target);
    let before = picks(&st);
    assert_eq!(st.verb("track- A"), Some(Err(EditError::Locked)));
    assert_eq!(picks(&st), before, "refused: the picks stay on A2");
    st.select(1, 0).unwrap();
    let before = picks(&st);
    assert_eq!(st.verb("track-"), Some(Err(EditError::Locked)));
    assert_eq!(picks(&st), before, "bare track- on the locked A1: nothing moved");
    st.select(2, 1).unwrap();
    assert_eq!(st.verb("track- A2"), Some(Ok(())), "the unlocked twin goes");
    assert_eq!((st.selection, st.target, st.timeline.tracks.len()), (None, None, 2));
    println!("striatrackoplockpicks: a refused track- keeps the selection, the set and the target");
}
// ---- STRIALOCKGUARDREPLACE (LEDGER SR9855): a whole replace pairs each locked track by its channel (named tail block) ----

/// V1 + A1 with A1 locked, a snapshot, then `track+ video` (A1 now at index 2): `snapshot-restore` of the two-track value
/// passes in one undo step (refused `Locked` by the index walk), A1 locked at index 1 with its clips. A snapshot of V1 +
/// A1 + A2 whose A2 holds A1's clips and whose A1 lost its first clip, restored over V1 + V2 + A1 with A1 locked, is
/// refused `Locked` with nothing changed (the index walk read the snapshot's A2 and passed it).
#[test]
fn strialockguardreplace_snapshot_restore_pairs_by_channel() {
    use timeline_core::editor::EditorState;
    let a1 = striacommitresult_tl().tracks[1].clips.clone();
    let mut st = EditorState::new(striacommitresult_tl());
    for w in ["track-lock A", "snapshot s", "track+ video"] {
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
    }
    assert_eq!((st.timeline.tracks.len(), st.timeline.tracks[2].locked), (3, true), "A1 at index 2");
    let depth = st.undo_depth();
    assert_eq!(st.verb("snapshot-restore s"), Some(Ok(())), "A1 unchanged in the snapshot");
    assert_eq!((st.timeline.tracks.len(), st.timeline.tracks[1].locked, &st.timeline.tracks[1].clips), (2, true, &a1));
    assert_eq!(st.undo_depth(), depth + 1, "one undo step");

    let mut kept = striacommitresult_tl();
    let twin = kept.tracks[1].clone();
    kept.tracks.push(twin);
    kept.tracks[1].clips.remove(0);
    assert_eq!(&kept.tracks[2].clips, &a1, "the snapshot's A2 holds A1's clips");
    let mut st = EditorState::new(kept);
    assert_eq!(st.verb("snapshot s"), Some(Ok(())));
    st.timeline = striacommitresult_tl();
    for w in ["track+ video", "track-lock A"] {
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
    }
    assert!(st.timeline.tracks[2].locked && st.timeline.tracks[2].clips == a1);
    let before = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("snapshot-restore s"), Some(Err(EditError::Locked)), "A1's clips would be replaced");
    assert_eq!((st.timeline.clone(), st.undo_depth()), before, "refused: nothing changed");
    println!("strialockguardreplace: snapshot-restore pairs locked A1 by channel (passes after track+, refuses a replaced A1)");
}

/// `restore` (the face's `recover` road) of the two-track value after `track+ video` with A1 locked: true, the value is
/// the timeline, A1 still locked at index 1.
#[test]
fn strialockguardreplace_restore_pairs_by_channel() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::new(striacommitresult_tl());
    assert_eq!(st.verb("track-lock A"), Some(Ok(())));
    let two = st.timeline.clone();
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    let depth = st.undo_depth();
    assert!(st.restore(two.clone()));
    assert_eq!((&st.timeline, st.timeline.tracks[1].locked, st.undo_depth()), (&two, true, depth + 1));
    println!("strialockguardreplace: restore after track+ video passes the unchanged locked A1");
}
// ---- STRIARESTORELOCK (LEDGER SR9836): restore returns commit's lock refusal (named tail block) ----

/// `restore_result` is `Ok(false)` for the same timeline, `Err(Locked)` (nothing changed, nothing pushed) when the new
/// timeline changes a locked track, `Ok(true)` (one undo step) when it changes only unlocked tracks; the bool `restore`
/// is false on the refusal too.
#[test]
fn striarestorelock_restore_result_refuses_a_locked_track() {
    use timeline_core::editor::EditorState;
    let tl0 = striacommitresult_tl();
    let mut st = EditorState::new(tl0.clone());
    assert_eq!(st.restore_result(tl0.clone()), Ok(false), "the same timeline");
    assert!(!st.restore(tl0.clone()));
    st.timeline.tracks[1].locked = true;
    let locked = st.timeline.clone();
    let a1 = tl0.split(1, 15).unwrap();
    assert_eq!(st.restore_result(a1.clone()), Err(EditError::Locked), "A1 is locked and the restore changes it");
    assert!(!st.restore(a1.clone()), "the bool delegate is false on the refusal (was true)");
    assert_eq!((st.timeline.clone(), st.undo_depth()), (locked.clone(), 0), "a refusal changes nothing and pushes nothing");
    let v1 = locked.split(0, 15).unwrap();
    assert_eq!(st.restore_result(v1.clone()), Ok(true), "only V1 changes: the lock does not refuse it");
    assert_eq!((st.timeline.clone(), st.undo_depth()), (v1, 1), "one undo step");
    st.timeline.tracks[1].locked = false;
    assert_eq!(st.restore_result(a1.clone()), Ok(true), "unlocked, the same restore runs");
    assert_eq!(st.timeline, a1);
    println!("striarestorelock: same Ok(false), locked A1 Err(Locked), V1-only Ok(true), unlocked Ok(true)");
}
// ---- STRIARESELECTMORE (LEDGER SR9839): paste, dup, heal and move_set_track rebuild through the one commit_landed (named tail block) ----

/// `paste-insert` of two clipboard items given on ONE tick (the longer one first): the second laid pushes the first, so
/// both landings find the clip at index 0; the set keeps that pick twice (no dedup, as before), the primary is the first
/// item's landing, ONE undo step.
#[test]
fn striareselectmore_paste_two_on_one_clip_stays_twice() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    let mut st = EditorState::new(tl);
    st.clipboard = vec![(0, Kind::Video, Clip::new(a, 0, 10, 0)), (0, Kind::Video, Clip::new(a, 20, 25, 0))];
    assert_eq!(st.verb("paste-insert"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips.len(), 2);
    assert_eq!((st.undo_depth(), st.set.clone(), st.selection), (1, vec![(0, 0), (0, 0)], Some((0, 0))));
    println!("striareselectmore: paste-insert of 2 items on one tick keeps the pick twice, primary (0, 0), one step");
}

/// `dup` of V1's two clips with the primary the SECOND (B): the copies land at 20 and 30, the set is the two copies and
/// the primary is B's copy, not the set's first; ONE undo step.
#[test]
fn striareselectmore_dup_primary_not_first_follows_its_copy() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0), (0, 1)], Some((0, 1))));
    assert_eq!(st.verb("dup"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0, 10, 20, 30]);
    assert_eq!((st.undo_depth(), st.set.clone(), st.selection), (1, vec![(0, 2), (0, 3)], Some((0, 3))));
    println!("striareselectmore: dup with the primary second keeps its copy primary (0, 3), set of 2, one step");
}

/// `heal` of a selected three-clip through-edit chain with the primary on the RIGHT half: one clip remains, the three
/// old ticks all fall in it, so the set is that one clip (deduped) and the primary moves onto it; ONE undo step.
#[test]
fn striareselectmore_heal_primary_on_the_right_half() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 20)];
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    st.select_add(0, 2).unwrap();
    assert_eq!(st.selection, Some((0, 2)));
    assert_eq!(st.verb("heal"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips, vec![Clip::new(a, 0, 30, 0)]);
    assert_eq!((st.undo_depth(), st.set.clone(), st.selection), (1, vec![(0, 0)], Some((0, 0))));
    println!("striareselectmore: heal of 3 with the primary right leaves 1 clip, set [(0, 0)], primary on it, one step");
}

/// `move_set_track(2, 5)` of V1's linked clip with its A1 mate taken out of the set: V1's clip lands on V2 at 5, the
/// mate stays on A1, and the set grows by that unmoved mate (the link mates `select_many` added, as before); the primary
/// is the moved clip; ONE undo step.
#[test]
fn striareselectmore_move_set_track_adds_the_unmoved_mate() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip { group: 1, ..Clip::new(a, 0, 10, 0) }];
    tl.tracks[1].clips = vec![Clip { group: 1, ..Clip::new(a, 0, 10, 0) }];
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    assert!(st.select_remove(1, 0));
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0)], Some((0, 0))));
    assert_eq!(st.move_set_track(2, 5), Ok(()));
    assert!(st.timeline.tracks[0].clips.is_empty());
    assert_eq!((st.timeline.tracks[1].clips[0].at, st.timeline.tracks[2].clips[0].at), (0, 5));
    assert_eq!((st.undo_depth(), st.set.clone(), st.selection), (1, vec![(1, 0), (2, 0)], Some((2, 0))));
    println!("striareselectmore: move_set_track V1 -> V2 +5 adds the unmoved A1 mate, primary (2, 0), one step");
}
