// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NLE1 (SR194) M2: the keyframe-aware render schedule over a fixed-GOP index.

use timeline_core::schedule::{ScheduleError, Step, schedule};
use timeline_core::{Clip, EditError, Kind, Mode, SourceId, SourceIndex, Timeline};

const NS: i64 = 40_000_000; // one tick at 25 fps

/// Every source: `dur` ticks, a video keyframe every 10 frames, every audio packet a sync point (per tick).
struct Gop {
    dur: i64,
}
impl SourceIndex for Gop {
    fn duration(&self, _: SourceId) -> Option<i64> {
        Some(self.dur)
    }
    fn keyframe_ns(&self, _: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        let f = t_ns / NS;
        Some(match kind {
            Kind::Video => f / 10 * 10 * NS,
            Kind::Audio => f * NS,
        })
    }
}

fn v(steps: &[Step]) -> Vec<(i64, Option<u32>, i64, Option<i64>)> {
    steps.iter().filter(|s| s.kind == Kind::Video).map(|s| (s.out_t, s.src.map(|x| x.0), s.src_t, s.seek)).collect()
}

/// V1: A[13,23)@0, B[0,10)@10, gap 20..25, A[23,33)@25; A1 the same clips.
fn three_clips() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    }
    tl
}

#[test]
fn three_clip_cut() {
    let tl = three_clips();
    let s = schedule(&tl, 0..35, &Gop { dur: 50 }).unwrap();
    let vs = v(&s);
    assert_eq!(vs.len(), 35);
    assert_eq!(vs[0], (0, Some(0), 13, Some(10 * NS))); // mid-GOP in point: seek to frame 10, run up 3
    assert_eq!(vs[1], (1, Some(0), 14, None));
    assert_eq!(vs[9], (9, Some(0), 22, None));
    assert_eq!(vs[10], (10, Some(1), 0, Some(0))); // the cut to B
    assert_eq!(vs[19], (19, Some(1), 9, None));
    for g in 20..25 {
        assert_eq!(vs[g], (g as i64, None, 0, None)); // the gap: black
    }
    // A again: it continues A's source time (23) but not the previous step, so it seeks (to keyframe 20).
    assert_eq!(vs[25], (25, Some(0), 23, Some(20 * NS)));
    assert_eq!(vs[34], (34, Some(0), 32, None));
    // Audio: one step per run, after the video step of its first tick.
    let a: Vec<Step> = s.iter().copied().filter(|x| x.kind == Kind::Audio).collect();
    assert_eq!(a.len(), 4);
    assert_eq!((a[0].out_t, a[0].src, a[0].src_t, a[0].len, a[0].seek), (0, Some(SourceId(0)), 13, 10, Some(13 * NS)));
    assert_eq!((a[1].out_t, a[1].src, a[1].len, a[1].seek), (10, Some(SourceId(1)), 10, Some(0)));
    assert_eq!((a[2].out_t, a[2].src, a[2].len), (20, None, 5));
    assert_eq!((a[3].out_t, a[3].src_t, a[3].len, a[3].seek), (25, 23, 10, Some(23 * NS)));
    // order: tick 0's video step, then its audio step
    assert_eq!((s[0].kind, s[1].kind, s[2].kind), (Kind::Video, Kind::Audio, Kind::Video));
}

#[test]
fn a_split_needs_no_seek() {
    let tl = three_clips().split(0, 15).unwrap().split(1, 15).unwrap();
    let s = schedule(&tl, 0..35, &Gop { dur: 50 }).unwrap();
    let vs = v(&s);
    assert_eq!(vs[15], (15, Some(1), 5, None)); // B continues across its split
    assert_eq!(s.iter().filter(|x| x.seek.is_some()).count(), 6);
    // the audio run breaks at the split (two clips) but the second half continues: no seek
    let a: Vec<Step> = s.iter().copied().filter(|x| x.kind == Kind::Audio).collect();
    assert_eq!((a[2].out_t, a[2].src_t, a[2].len, a[2].seek), (15, 5, 5, None));
}

#[test]
fn ripple_delete_reschedules() {
    let tl = three_clips().ripple_delete(0, 1).unwrap();
    let vs = v(&schedule(&tl, 0..25, &Gop { dur: 50 }).unwrap());
    assert_eq!(vs[9], (9, Some(0), 22, None));
    assert_eq!(vs[10], (10, None, 0, None)); // the gap moved up by B's 10
    assert_eq!(vs[15], (15, Some(0), 23, Some(20 * NS)));
}

#[test]
fn back_to_back_in_source_order_continues() {
    let tl = three_clips().lift(0, 1).unwrap().move_clip(0, 1, 0, 10).unwrap();
    let vs = v(&schedule(&tl, 0..20, &Gop { dur: 50 }).unwrap());
    assert_eq!(vs[10], (10, Some(0), 23, None)); // A[13,23) then A[23,33): one decode run
}

#[test]
fn upper_track_wins() {
    let mut tl = three_clips();
    let v2 = tl.add_track(Kind::Video);
    let b = SourceId(1);
    let tl = tl.place(v2, Clip::new(b, 40, 43, 5), Mode::Overwrite).unwrap();
    let vs = v(&schedule(&tl, 0..10, &Gop { dur: 50 }).unwrap());
    assert_eq!(vs[4], (4, Some(0), 17, None));
    assert_eq!(vs[5], (5, Some(1), 40, Some(40 * NS)));
    assert_eq!(vs[7], (7, Some(1), 42, None));
    assert_eq!(vs[8], (8, Some(0), 21, Some(20 * NS))); // back to V1: A at 21 does not continue B
    assert_eq!(s_track(&tl, 5), Some(v2));
}

fn s_track(tl: &Timeline, t: i64) -> Option<usize> {
    schedule(tl, t..t + 1, &Gop { dur: 50 }).unwrap()[0].track
}

#[test]
fn overlap_and_bad_ranges_are_refused() {
    let mut tl = three_clips();
    tl.tracks[0].clips.push(Clip::new(SourceId(1), 0, 5, 30));
    assert_eq!(schedule(&tl, 0..10, &Gop { dur: 50 }), Err(ScheduleError::Invalid(EditError::Overlap)));
    let tl = three_clips();
    assert_eq!(three_clips().place(0, Clip::new(SourceId(1), 0, 5, 30), Mode::Insert).map(|_| ()), Ok(()));
    assert_eq!(three_clips().move_clip(0, 0, 0, 30), Err(EditError::Overlap));
    assert_eq!(schedule(&tl, 5..2, &Gop { dur: 50 }), Err(ScheduleError::Range));
    // the index knows the media is shorter than the timeline claims
    assert_eq!(schedule(&tl, 0..10, &Gop { dur: 30 }), Err(ScheduleError::OutOfSource(SourceId(0))));
}

// ---- NLEXFADEPOWER (SR678): the ONE crossfade weight against the curve it tabulates.

#[test]
fn nlexfadepower_xfade_weight_tracks_sine_and_cosine() {
    use timeline_core::Curve;
    use timeline_core::schedule::{ENV_ONE, xfade_weight};
    let mut prev = 0;
    for p in (0..=ENV_ONE).step_by(97).chain([ENV_ONE]) {
        let w = xfade_weight(Curve::EqualPower, p);
        let want = (core::f64::consts::FRAC_PI_2 * p as f64 / ENV_ONE as f64).sin() * ENV_ONE as f64;
        assert!((w as f64 - want).abs() <= 2.0, "p {p}: {w} vs {want}");
        assert!(w >= prev, "p {p}: not rising");
        prev = w;
    }
    // clamped past the end; linear the identity
    assert_eq!((xfade_weight(Curve::EqualPower, ENV_ONE + 9), xfade_weight(Curve::Linear, ENV_ONE + 9)), (ENV_ONE, ENV_ONE));
}

// ---- STRIAOPACITY (LEDGER SR868): a non-opaque winner mixes the video track below (named tail block) ----

/// V1 A[0,30)@0; V2 B[0,10)@10 at `pct` percent (sources 50 ticks, a keyframe every 10).
fn striaopacity_stack(pct: u8) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 30, 0)];
    tl.tracks[1].clips = vec![Clip::new(b, 0, 10, 10).with_opacity(pct)];
    tl
}

/// An opaque clip over a lower one schedules byte-identically to the same timeline with the lower track's clips under
/// it gone: the lower clip is NOT scheduled at all (no hidden decode), and no step carries a mix.
#[test]
fn striaopacity_opaque_top_schedules_as_today() {
    let tl = striaopacity_stack(timeline_core::OPAQUE);
    assert_eq!(Clip::new(SourceId(0), 0, 1, 0).opacity, timeline_core::OPAQUE);
    let steps = schedule(&tl, 0..30, &Gop { dur: 50 }).unwrap();
    let mut alone = tl.clone();
    alone.tracks[0].clips = vec![Clip::new(SourceId(0), 0, 10, 0), Clip::new(SourceId(0), 20, 30, 20)];
    let ref_steps = schedule(&alone, 0..30, &Gop { dur: 50 }).unwrap();
    assert_eq!(steps[10..20], ref_steps[10..20], "the overlay span is V2's own steps, step for step");
    assert!(steps.iter().all(|s| s.vmix.is_none()));
    assert!(steps[10..20].iter().all(|s| s.src == Some(SourceId(1)) && s.track == Some(1)));
}

/// 50%: each overlay tick is V2's own step with a Dissolve mix of V1 at its own tick, weight 50/100; the lower run
/// continues V1's live run at the first tick (no seek: the mix slot takes it) and itself after; V1 reseeks after.
#[test]
fn striaopacity_half_top_mixes_the_track_below() {
    use timeline_core::TransitionKind;
    use timeline_core::schedule::Frac;
    let tl = striaopacity_stack(50);
    let steps = schedule(&tl, 0..30, &Gop { dur: 50 }).unwrap();
    for (t, s) in steps.iter().enumerate().take(20).skip(10) {
        let m = s.vmix.expect("an overlay tick mixes");
        assert_eq!((s.src, s.src_t, s.track), (Some(SourceId(1)), t as i64 - 10, Some(1)));
        assert_eq!((m.kind, m.src, m.src_t, m.t), (TransitionKind::Dissolve, Some(SourceId(0)), t as i64, Frac { num: 50, den: 100 }));
        assert_eq!(m.seek, None, "tick {t}: the lower run continues");
        assert_eq!(s.seek.is_some(), t == 10, "tick {t}: the top opens once");
    }
    assert!(steps[..10].iter().chain(&steps[20..]).all(|s| s.vmix.is_none()));
    assert_eq!(steps[20].seek, None, "V1 continues its run after the overlay"); // STRIAOPACITYNEXT (SR993): NLE-OPACITY-HANDBACK built
    assert_eq!(steps[21].seek, None);
}

/// 0% schedules the lower clip with fraction 0; nothing below mixes over black.
#[test]
fn striaopacity_zero_and_over_black() {
    use timeline_core::schedule::Frac;
    let steps = schedule(&striaopacity_stack(0), 10..12, &Gop { dur: 50 }).unwrap();
    let m = steps[0].vmix.unwrap();
    assert_eq!((m.src, m.src_t, m.t), (Some(SourceId(0)), 10, Frac { num: 0, den: 100 }));
    assert_eq!(m.seek, Some(10 * NS), "a first tick with no run before it seeks the lower source");
    let mut tl = striaopacity_stack(25);
    tl.tracks[0].clips.clear();
    let steps = schedule(&tl, 10..11, &Gop { dur: 50 }).unwrap();
    let m = steps[0].vmix.unwrap();
    assert_eq!((m.src, m.seek, m.t), (None, None, Frac { num: 25, den: 100 }));
}

/// Two layers only: each stack the shape cannot serve is refused by name.
#[test]
fn striaopacity_refusals_are_named() {
    use timeline_core::TransitionKind;
    let g = Gop { dur: 50 };
    let refused = Err(ScheduleError::Opacity(SourceId(1)));
    // a non-opaque clip over a second non-opaque one: STRIASTACK (SR9066) schedules it, black under the lower at 40/100
    let mut tl = striaopacity_stack(50);
    tl.tracks[0].clips[0].opacity = 40;
    assert_eq!(schedule(&tl, 0..30, &g).map(|s| s[10].stack[0].map(|m| (m.src, m.t.num))), Ok(Some((None, 40))));
    // a transition on the non-opaque clip's own cut: V2 B[0,10)@10 then B[10,20)@20 at 50%, a dissolve at 20
    let mut tl = striaopacity_stack(timeline_core::OPAQUE);
    tl.tracks[1].clips.push(Clip::new(SourceId(1), 20, 25, 20).with_opacity(50));
    let tl = tl.add_transition(1, 20, TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(schedule(&tl, 0..30, &g), refused);
    // the lower clip inside its own transition: V1 A[0,15)@0, A[20,35)@15 with a dissolve at 15
    let mut tl = striaopacity_stack(50);
    tl.tracks[0].clips = vec![Clip::new(SourceId(0), 0, 15, 0), Clip::new(SourceId(0), 20, 35, 15)];
    let tl = tl.add_transition(0, 15, TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(schedule(&tl, 0..30, &g), refused);
    assert_eq!(ScheduleError::Opacity(SourceId(1)).to_string(), "source 1 is not opaque over a transition, or tops a stack of more than four layers");
}

/// validate: above 100 percent, or a non-opaque audio clip, is `EditError::Opacity`.
#[test]
fn striaopacity_validate_refuses_by_name() {
    let mut tl = striaopacity_stack(101);
    assert_eq!(tl.validate(), Err(EditError::Opacity));
    tl.tracks[1].clips[0].opacity = 100;
    let a = tl.add_track(Kind::Audio);
    tl.tracks[a].clips = vec![Clip::new(SourceId(0), 0, 5, 0).with_opacity(50)];
    assert_eq!(tl.validate(), Err(EditError::Opacity));
    assert_eq!(tl.set_opacity(&[(a, 0)], 100).map(|t| t.tracks[a].clips[0].opacity), Ok(100));
    assert_eq!(EditError::Opacity.to_string(), "opacity is a percent 0..=100, and video only");
}

// ---- STRIAPOSITIONSCALE (LEDGER SR879): a placed (picture-in-picture) winner schedules the video track below (named tail block) ----

/// An opaque placed V2 clip rides STRIAOPACITY's two-layer step: each overlay tick is V2's own step with a Dissolve mix of
/// V1 at its own tick at weight 100/100 (the renderer places the top over it); unplaced, the same stack schedules as today.
#[test]
fn striapositionscale_placed_top_schedules_the_track_below() {
    use timeline_core::schedule::Frac;
    use timeline_core::{TransitionKind, Xform};
    let g = Gop { dur: 50 };
    let plain = striaopacity_stack(timeline_core::OPAQUE);
    let tl = plain.set_xform(1, 0, Xform::PIP).unwrap();
    let steps = schedule(&tl, 0..30, &g).unwrap();
    for (t, s) in steps.iter().enumerate().take(20).skip(10) {
        let m = s.vmix.expect("a placed tick carries the track below");
        assert_eq!((s.src, s.src_t, s.track), (Some(SourceId(1)), t as i64 - 10, Some(1)));
        assert_eq!((m.kind, m.src, m.src_t, m.t), (TransitionKind::Dissolve, Some(SourceId(0)), t as i64, Frac { num: 100, den: 100 }));
        assert_eq!(m.seek, None, "tick {t}: the lower run continues");
    }
    assert!(steps[..10].iter().chain(&steps[20..]).all(|s| s.vmix.is_none()));
    assert!(schedule(&plain, 0..30, &g).unwrap().iter().all(|s| s.vmix.is_none()), "unplaced: no mix, as today");
    let mut alone = tl.clone();
    alone.tracks[0].clips.clear();
    let m = schedule(&alone, 10..11, &g).unwrap()[0].vmix.unwrap();
    assert_eq!((m.src, m.seek, m.t), (None, None, Frac { num: 100, den: 100 }), "nothing below: over black");
}

/// Two layers only: a placed clip over a transition, or a placed clip under another layer, is refused as `Xform`.
#[test]
fn striapositionscale_refusals_are_named() {
    use timeline_core::{TransitionKind, Xform};
    let g = Gop { dur: 50 };
    // a placed clip on a transition's cut: V2 B[0,10)@10 then B[10,15)@20 placed, a dissolve at 20
    let mut tl = striaopacity_stack(timeline_core::OPAQUE);
    tl.tracks[1].clips.push(Clip::new(SourceId(1), 20, 25, 20));
    let tl = tl.add_transition(1, 20, TransitionKind::Dissolve, 3).unwrap().set_xform(1, 1, Xform::PIP).unwrap();
    assert_eq!(schedule(&tl, 0..30, &g), Err(ScheduleError::Xform(SourceId(1))));
    // a placed lower clip under a 50% top
    let tl = striaopacity_stack(50).set_xform(0, 0, Xform::PIP).unwrap();
    assert_eq!(schedule(&tl, 0..30, &g), Err(ScheduleError::Xform(SourceId(1))));
    // a placed clip with nothing above it over a lower placed clip: V2 placed over V1 placed
    let tl = striaopacity_stack(timeline_core::OPAQUE).set_xform(0, 0, Xform::PIP).unwrap().set_xform(1, 0, Xform::PIP).unwrap();
    assert_eq!(schedule(&tl, 0..30, &g), Err(ScheduleError::Xform(SourceId(1))));
    assert_eq!(ScheduleError::Xform(SourceId(1)).to_string(), "source 1 is placed (pip / scale) over a transition or under another layer (two layers only)");
}
// ---- STRIAOPACITYNEXT (LEDGER SR993): the lower run hands back after an opacity overlay (named tail block) ----

/// 50 % B over A: the first tick after the overlay is A's own step at its own tick with NO seek (the run the overlay
/// positioned continues), and the tick after it too; the same stack of ONE reel on both tracks still seeks there (the
/// live run is that reel's too); an opaque stack schedules as before (A reopens at 20).
#[test]
fn striaopacitynext_lower_run_hands_back() {
    let g = Gop { dur: 50 };
    let steps = schedule(&striaopacity_stack(50), 0..30, &g).unwrap();
    assert_eq!((steps[20].src, steps[20].src_t, steps[20].track), (Some(SourceId(0)), 20, Some(0)));
    assert_eq!((steps[20].seek, steps[20].vmix), (None, None));
    assert_eq!(steps[21].seek, None);
    let mut one = striaopacity_stack(50);
    one.tracks[1].clips = vec![Clip::new(SourceId(0), 0, 10, 10).with_opacity(50)];
    let steps = schedule(&one, 0..30, &g).unwrap();
    assert_eq!(steps[20].seek, Some(20 * NS), "one reel on both tracks: the live run is not the lower one");
    let steps = schedule(&striaopacity_stack(timeline_core::OPAQUE), 0..30, &g).unwrap();
    assert_eq!(steps[20].seek, Some(20 * NS), "opaque: no overlay ran the lower clip");
}

/// `vmix::take_outgoing` outside a mix: a step with no seek on the mix run's source (the live run another's) takes the
/// mix run as its live run; with a seek, or the live run already its source's, the mix run is dropped as before.
#[test]
fn striaopacitynext_take_outgoing_hands_back() {
    use timeline_core::vmix::take_outgoing;
    let (a, b) = (SourceId(0), SourceId(1));
    let step = |seek: Option<i64>| Step { kind: Kind::Video, track: Some(0), src: Some(a), src_t: 20, out_t: 20, len: 1, seek, vmix: None, stack: timeline_core::schedule::NO_STACK };
    let (mut live, mut mix) = (Some(b), Some(a));
    assert!(!take_outgoing(&step(None), &mut live, &mut mix, |r| *r));
    assert_eq!((live, mix), (Some(a), None));
    let (mut live, mut mix) = (Some(b), Some(a));
    assert!(!take_outgoing(&step(Some(0)), &mut live, &mut mix, |r| *r));
    assert_eq!((live, mix), (Some(b), None));
    let (mut live, mut mix) = (Some(a), Some(a));
    assert!(!take_outgoing(&step(None), &mut live, &mut mix, |r| *r));
    assert_eq!((live, mix), (Some(a), None));
    println!("striaopacitynext: the mix run hands back to the live slot");
}
// ---- STRIAKMUTE (LEDGER SR9017): the schedule's winner, now pub, is the kernel Player's shown clip (named tail block) ----

/// M3: `schedule::top` follows `Timeline::active_tracks`: unflagged -> the top video track; V2 muted -> V1; V1 solo -> V1;
/// both video tracks muted -> none; the audio winner is A1; a gap tick -> none.
#[test]
fn striakmute_top_follows_active_tracks() {
    use timeline_core::schedule::top;
    let mut tl = Timeline::new(25);
    let (a, b) = (tl.add_source("A", 50), tl.add_source("B", 50));
    let (v1, v2, a1) = (tl.add_track(Kind::Video), tl.add_track(Kind::Video), tl.add_track(Kind::Audio));
    tl.tracks[v1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.tracks[v2].clips = vec![Clip::new(b, 0, 10, 0)];
    tl.tracks[a1].clips = vec![Clip::new(a, 0, 10, 0)];
    assert_eq!(top(&tl, Kind::Video, 3), Some((v2, 0)), "unflagged: the top track");
    let m = tl.set_track_flags(v2, true, false).unwrap();
    assert_eq!(top(&m, Kind::Video, 3), Some((v1, 0)), "V2 muted: V1 is shown");
    let s = tl.set_track_flags(v1, false, true).unwrap();
    assert_eq!(top(&s, Kind::Video, 3), Some((v1, 0)), "V1 solo: V1 is shown");
    let none = m.set_track_flags(v1, true, false).unwrap();
    assert_eq!(top(&none, Kind::Video, 3), None, "every video track muted: nothing shown");
    assert_eq!(top(&tl, Kind::Audio, 3), Some((a1, 0)));
    assert_eq!(top(&tl, Kind::Video, 12), None, "a gap");
    println!("striakmute: top follows active_tracks");
}
// ---- STRIAKSPEED (SR9012): the speed a layer plays at and its effective rate, lifted from Stria's render for the kernel Player.

#[test]
fn striakspeed_layer_rate_rated_under_and_handle() {
    use timeline_core::schedule::{AudioRun, ENV_ONE, Layer, audio_runs};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0).at_rate(0x2_0000), Clip::new(a, 30, 40, 10)];
    let runs = audio_runs(&tl, 0..20, &Gop { dur: 50 }).unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!((runs[0].out_t, runs[0].len, runs[0].layer_rate(&tl, 0)), (0, 10, 0x2_0000), "the 2x clip's layer plays at 2x");
    assert_eq!((runs[1].out_t, runs[1].layer_rate(&tl, 0)), (10, 0x1_0000), "a 1x clip's layer plays at 1x");
    assert_eq!(runs[0].layer_rate(&tl, 7), 0x1_0000, "no such layer: 1x");
    // a crossfade's under layer (the next layer is of the same track) plays its handle at 1x
    let l = Layer { track: 0, src: a, src_t: 0, seek: None, gain_cdb: 0, pan_cq8: 0, pan_to: 0, env: [ENV_ONE, ENV_ONE] };
    let run = AudioRun { out_t: 0, len: 4, layers: vec![l, l] };
    assert_eq!((run.layer_rate(&tl, 0), run.layer_rate(&tl, 1)), (0x1_0000, 0x2_0000));
    // a layer no clip of its source covers at the run's first tick (a handle past the clip's end) plays 1x
    let past = AudioRun { out_t: 25, len: 2, layers: vec![l] };
    assert_eq!(past.layer_rate(&tl, 0), 0x1_0000);
}

#[test]
fn striakspeed_rated_hz_rounds_and_1x_is_identity() {
    use timeline_core::schedule::rated_hz;
    assert_eq!((rated_hz(48_000, 0x1_0000), rated_hz(48_000, 0)), (48_000, 48_000), "1x and the unset rate are the rate");
    assert_eq!((rated_hz(48_000, 0x2_0000), rated_hz(48_000, 0x8000), rated_hz(44_100, 0x3_0000)), (24_000, 96_000, 14_700));
    assert_eq!(rated_hz(3, 0x2_0000), 2, "1.5 rounds half up");
    assert_eq!(rated_hz(1, 0x10_0000), 1, "never below 1 Hz");
}

// ---- STRIAOPACITYKEYS (LEDGER SR9048): the opacity points drive the mix per tick (named tail block) ----

/// STRIAOPACITYKEYS: `striaopacity_stack(OPAQUE)` with the top clip's opacity points `pts` (source tick, percent).
fn striaopacitykeys_stack(pts: &[(i64, u8)]) -> Timeline {
    let mut tl = striaopacity_stack(timeline_core::OPAQUE);
    let keys = pts.iter().fold(timeline_core::OpacityKeys::NONE, |k, &(t, p)| k.with(t, p).unwrap());
    tl.tracks[1].clips[0] = tl.tracks[1].clips[0].with_opacity_keys(keys);
    tl.validate().unwrap();
    tl
}

/// A ramp 0 -> 90 over the top clip's ticks mixes at 10 % per tick; a ramp that reaches 100 stops mixing there; one
/// point at 50 schedules exactly as SR868's static 50 %.
#[test]
fn striaopacitykeys_ramp_mixes_per_tick() {
    use timeline_core::schedule::Frac;
    let g = Gop { dur: 50 };
    let steps = schedule(&striaopacitykeys_stack(&[(0, 0), (9, 90)]), 0..30, &g).unwrap();
    for (t, s) in steps.iter().enumerate().take(20).skip(10) {
        let m = s.vmix.expect("a ramp tick below opaque mixes");
        assert_eq!(m.t, Frac { num: 10 * (t as i64 - 10), den: 100 }, "tick {t}");
        assert_eq!(m.src, Some(SourceId(0)));
    }
    let steps = schedule(&striaopacitykeys_stack(&[(0, 50), (5, 100)]), 0..30, &g).unwrap();
    for (t, s) in steps.iter().enumerate().take(20).skip(10) {
        match t {
            10..=14 => assert_eq!(s.vmix.map(|m| m.t), Some(Frac { num: 50 + 10 * (t as i64 - 10), den: 100 }), "tick {t}"),
            _ => assert_eq!(s.vmix, None, "tick {t}: opaque, no mix"),
        }
    }
    assert_eq!(
        schedule(&striaopacitykeys_stack(&[(3, 50)]), 0..30, &g).unwrap(),
        schedule(&striaopacity_stack(50), 0..30, &g).unwrap(),
        "one point is a constant"
    );
    assert_eq!(striaopacitykeys_stack(&[(0, 0), (9, 90)]).tracks[1].clips[0].opacity_at(14), 40);
    assert_eq!(striaopacitykeys_stack(&[(0, 0), (3, 10)]).tracks[1].clips[0].opacity_at(11), 3, "3.33 rounds to 3");
    assert_eq!(striaopacitykeys_stack(&[(0, 0), (3, 10)]).tracks[1].clips[0].opacity_at(12), 7, "6.67 rounds to 7");
    println!("striaopacitykeys: ramp weights per tick");
}

/// A split mid-ramp keeps the curve: both halves carry the points on their source ticks, the weights are unchanged.
#[test]
fn striaopacitykeys_split_keeps_the_curve() {
    let g = Gop { dur: 50 };
    let tl = striaopacitykeys_stack(&[(0, 0), (9, 90)]);
    let cut = tl.split(1, 15).unwrap();
    assert_eq!(cut.tracks[1].clips.len(), 2);
    let w = |tl: &Timeline| schedule(tl, 0..30, &g).unwrap().iter().map(|s| s.vmix.map(|m| m.t)).collect::<Vec<_>>();
    assert_eq!(w(&cut), w(&tl));
}

/// `validate` refuses points on an audio clip and a percent above opaque by name; a ninth point does not fit.
#[test]
fn striaopacitykeys_validate_refuses() {
    use timeline_core::OpacityKeys;
    let mut tl = striaopacity_stack(timeline_core::OPAQUE);
    tl.tracks[1].clips[0] = tl.tracks[1].clips[0].with_opacity_keys(OpacityKeys::NONE.with(0, 101).unwrap());
    assert_eq!(tl.validate(), Err(EditError::Opacity));
    let mut tl = striaopacity_stack(timeline_core::OPAQUE);
    tl.add_track(Kind::Audio);
    tl.tracks[2].clips = vec![Clip::new(SourceId(0), 0, 10, 0).with_opacity_keys(OpacityKeys::NONE.with(0, 50).unwrap())];
    assert_eq!(tl.validate(), Err(EditError::Opacity));
    let full = (0..timeline_core::OPACITY_KEYS_MAX as i64).fold(OpacityKeys::NONE, |k, t| k.with(t, 50).unwrap());
    assert_eq!(full.len(), timeline_core::OPACITY_KEYS_MAX);
    assert_eq!(full.with(99, 50), None);
    assert_eq!(full.with(3, 20).map(|k| k.len()), Some(timeline_core::OPACITY_KEYS_MAX), "a point at a held tick replaces");
    assert_eq!(full.without(99), None);
    assert_eq!(full.without(3).map(|k| k.iter().any(|(t, _)| t == 3)), Some(false));
}
// ---- STRIAKOPACITY (LEDGER SR9013): a step's layer opacity, the read the kernel Player names its mix by (named tail block) ----

/// 50%: `step_opacity` is `Some(50)` on the overlay ticks 10..20 and `None` outside; an opaque top is `None` everywhere;
/// 0% is `Some(0)`; a transition's mixed steps (V1 alone, a dissolve at 15) are `None`.
#[test]
fn striakopacity_step_opacity_names_the_layer() {
    use timeline_core::TransitionKind;
    use timeline_core::schedule::step_opacity;
    let g = Gop { dur: 50 };
    let tl = striaopacity_stack(50);
    for s in schedule(&tl, 0..30, &g).unwrap() {
        assert_eq!(step_opacity(&tl, &s), (10..20).contains(&s.out_t).then_some(50), "tick {}", s.out_t);
    }
    let op = striaopacity_stack(timeline_core::OPAQUE);
    assert!(schedule(&op, 0..30, &g).unwrap().iter().all(|s| step_opacity(&op, s).is_none()));
    let zero = striaopacity_stack(0);
    assert_eq!(schedule(&zero, 10..11, &g).unwrap().iter().map(|s| step_opacity(&zero, s)).collect::<Vec<_>>(), [Some(0)]);
    let mut tl = striaopacity_stack(timeline_core::OPAQUE);
    tl.tracks[1].clips.clear();
    tl.tracks[0].clips = vec![Clip::new(SourceId(0), 0, 15, 0), Clip::new(SourceId(0), 20, 35, 15)];
    let tl = tl.add_transition(0, 15, TransitionKind::Dissolve, 3).unwrap();
    let steps = schedule(&tl, 0..30, &g).unwrap();
    assert!(steps.iter().any(|s| s.vmix.is_some()), "the dissolve mixes");
    assert!(steps.iter().all(|s| step_opacity(&tl, s).is_none()), "a transition is not an opacity layer");
    println!("striakopacity: 50% overlay ticks 10..20 Some(50); opaque, transition None; 0% Some(0)");
}

// ---- STRIASTACK (LEDGER SR9066): the full visible stack, bottom to top (named tail block) ----

/// V1 A[0,30)@0 opaque, V2 B[0,30)@0 at 40 %, V3 C[0,10)@10 at 50 %.
fn striastack_three() -> Timeline {
    let mut tl = Timeline::new(25);
    let (a, b, c) = (tl.add_source("A", 50), tl.add_source("B", 50), tl.add_source("C", 50));
    for _ in 0..3 {
        tl.add_track(Kind::Video);
    }
    tl.tracks[0].clips = vec![Clip::new(a, 0, 30, 0)];
    tl.tracks[1].clips = vec![Clip::new(b, 0, 30, 0).with_opacity(40)];
    tl.tracks[2].clips = vec![Clip::new(c, 0, 10, 10).with_opacity(50)];
    tl
}

/// Ticks 10..20: C's own step, vmix B at C's 50/100 continuing B's run, stack[0] A at its own tick at B's 40/100 (its
/// run handedhanded on from the mix slot at tick 10, STRIASTACKINDEX SR9173 overno fromon anymix slot: no seekSTRIASTACKKERNELSR9092), stack[1] empty; outside the overlay no stack; the SR868 two-layer
/// stack carries NO_STACK on every step.
#[test]
fn striastack_three_layers_bottom_to_top() {
    use timeline_core::schedule::{Frac, NO_STACK};
    use timeline_core::TransitionKind;
    let g = Gop { dur: 50 };
    let steps = schedule(&striastack_three(), 0..30, &g).unwrap();
    for (t, s) in steps.iter().enumerate().take(20).skip(10) {
        let m = s.vmix.expect("the overlay mixes");
        assert_eq!((s.src, s.track), (Some(SourceId(2)), Some(2)));
        assert_eq!((m.src, m.src_t, m.seek, m.t), (Some(SourceId(1)), t as i64, None, Frac { num: 50, den: 100 }), "tick {t}");
        let u = s.stack[0].expect("A under B");
        assert_eq!((u.kind, u.src, u.src_t, u.t), (TransitionKind::Dissolve, Some(SourceId(0)), t as i64, Frac { num: 40, den: 100 }));
        assert_eq!(u.seek, None, "tick {t}"); // STRIASTACKKERNEL (SR9092): A continues the mix run it left (was: Some(10 * NS) at tick 10)
        assert_eq!(u.seek, None, "tick {t}"); // STRIASTACKINDEX (SR9173): A at tick 10 continues the mix run it held at tick 9
        assert_eq!(s.stack[1], None);
    }
    assert!(steps[..10].iter().chain(&steps[20..]).all(|s| s.stack == NO_STACK));
    let two = schedule(&striaopacity_stack(50), 0..30, &g).unwrap();
    assert!(two.iter().all(|s| s.stack == NO_STACK), "two layers: byte-identical");
    println!("striastack: three layers, the bottom run seeks once");
}

/// Five layers (four non-opaque over A) are refused by name, as the top clip's source.
#[test]
fn striastack_five_layers_refused() {
    let mut tl = striastack_three();
    let (d, e) = (tl.add_source("D", 50), tl.add_source("E", 50));
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.tracks[2].clips = vec![Clip::new(SourceId(2), 0, 30, 0).with_opacity(50)];
    tl.tracks[3].clips = vec![Clip::new(d, 0, 30, 0).with_opacity(60)];
    tl.tracks[4].clips = vec![Clip::new(e, 0, 10, 10).with_opacity(70)];
    assert_eq!(schedule(&tl, 0..30, &Gop { dur: 50 }), Err(ScheduleError::Opacity(e)));
    tl.tracks[4].clips.clear();
    assert!(schedule(&tl, 0..30, &Gop { dur: 50 }).is_ok(), "four layers schedule");
}

/// `vmix::take_stack`: a run whose stack index names no source is dropped; a used index keeps its run.
#[test]
fn striastack_take_stack_drops_unused() {
    use timeline_core::schedule::{Frac, NO_STACK, VideoMix};
    let a = SourceId(0);
    let m = VideoMix { kind: timeline_core::TransitionKind::Dissolve, src: Some(a), src_t: 3, seek: None, t: Frac { num: 40, den: 100 } };
    let mut step = Step { kind: Kind::Video, track: Some(2), src: Some(SourceId(2)), src_t: 0, out_t: 3, len: 1, seek: None, vmix: None, stack: NO_STACK };
    step.stack[0] = Some(m);
    let mut runs = [Some(a), Some(SourceId(1))];
    timeline_core::vmix::take_stack(&step, &mut runs);
    assert_eq!(runs, [Some(a), None]);
    step.stack[0] = Some(VideoMix { src: None, ..m });
    timeline_core::vmix::take_stack(&step, &mut runs);
    assert_eq!(runs, [None, None]);
}

// ---- STRIASTACKTOOL (LEDGER SR9093): the layer count and the stack text of a step (named tail block) ----

/// On `striastack_three`: tick 10 shows three layers and names A under B at B's 40/100; tick 5 (B 40 % over A) shows two
/// and has no stack text; with V1 emptied the bottom of the stack at tick 12 is black.
#[test]
fn striastacktool_stack_line_names_the_layers() {
    use timeline_core::schedule::stack_line;
    let g = Gop { dur: 50 };
    let tl = striastack_three();
    let steps = schedule(&tl, 0..30, &g).unwrap();
    assert_eq!(steps[10].layers(), 3);
    assert_eq!(stack_line(&tl, &steps[10]).as_deref(), Some("layers=3 stack=A:10@40/100 vmix=B:10@50/100")); // STRIAKSTACKPAINT (SR9143): a stack step names its vmix layer
    assert_eq!(steps[5].layers(), 2);
    assert_eq!(stack_line(&tl, &steps[5]).as_deref(), Some("layers=2 vmix=A:5@40/100")); // STRIASTACKPAINT (SR9119): a two-layer step names its vmix layer
    let mut bl = striastack_three();
    bl.tracks[0].clips.clear();
    let steps = schedule(&bl, 0..30, &g).unwrap();
    assert_eq!(steps[12].layers(), 3);
    assert_eq!(stack_line(&bl, &steps[12]).as_deref(), Some("layers=3 stack=BL:0@40/100 vmix=B:12@50/100")); // STRIAKSTACKPAINT (SR9143): a stack step names its vmix layer
    println!("striastacktool: {}", stack_line(&bl, &steps[12]).unwrap_or_default());
}
// ---- STRIASTACKKERNEL (LEDGER SR9092): a layer that changes slot continues its run; the ONE composite (named tail block) ----

/// The runs a consumer holds (0 live, 1 mix, 2.. stack) walked through `vmix::hand_stack` then `vmix::take_outgoing`;
/// every slot whose layer continues (seek none) must find its run; returns the opens (a seek, or a run on another source).
fn striastackkernel_walk(steps: &[Step]) -> usize {
    use timeline_core::schedule::{slots, STACK_UNDER};
    let (mut live, mut mix, mut runs): (Option<SourceId>, Option<SourceId>, [Option<SourceId>; STACK_UNDER]) = (None, None, [None; STACK_UNDER]);
    let mut opens = 0;
    for s in steps.iter().filter(|s| s.kind == Kind::Video) {
        timeline_core::vmix::hand_stack(s, &mut live, &mut mix, &mut runs, |x| *x);
        timeline_core::vmix::take_outgoing(s, &mut live, &mut mix, |x| *x);
        for (i, l) in slots(s).iter().enumerate() {
            let Some((src, _, seek)) = *l else { continue };
            let run = match i {
                0 => &mut live,
                1 => &mut mix,
                k => &mut runs[k - 2],
            };
            if seek.is_none() {
                assert_eq!(*run, Some(src), "tick {} slot {i}: a continuing layer finds its run", s.out_t);
            } else {
                *run = Some(src);
                opens += 1;
            }
        }
    }
    opens
}

/// NLE-STACK-HANDOFF: as C forms the stack at tick 10, B (live -> mix) and A (mix -> stack[0]) continue; as it shrinks at
/// tick 20, B (mix -> live) and A (stack[0] -> mix) continue; the whole run opens three times (B, A at 0; C at 10).
#[test]
fn striastackkernel_handoff_continues_runs() {
    let steps = schedule(&striastack_three(), 0..30, &Gop { dur: 50 }).unwrap();
    let (s10, s20) = (&steps[10], &steps[20]);
    assert_eq!((s10.vmix.unwrap().seek, s10.stack[0].unwrap().seek), (None, None));
    assert_eq!(s10.seek, Some(0), "C opens at its keyframe");
    assert_eq!((s20.src, s20.seek), (Some(SourceId(1)), None), "B continues the mix run");
    assert_eq!((s20.vmix.unwrap().src, s20.vmix.unwrap().seek), (Some(SourceId(0)), None), "A continues the stack run");
    assert_eq!(striastackkernel_walk(&steps), 3);
    println!("striastackkernel: three layers, three opens");
}

/// One reel on two layers (V3 is A again): the A slots keep their seeks (the consumers could not tell the runs apart).
#[test]
fn striastackkernel_same_reel_keeps_seeks() {
    let mut tl = striastack_three();
    tl.tracks[2].clips = vec![Clip::new(SourceId(0), 0, 10, 10).with_opacity(50)];
    let steps = schedule(&tl, 0..30, &Gop { dur: 50 }).unwrap();
    assert!(steps[10].stack[0].unwrap().seek.is_some(), "A under B, A on top: seeks");
    assert!(steps[20].vmix.unwrap().seek.is_some(), "A held by two runs before: seeks");
    striastackkernel_walk(&steps);
}

/// `vmix::stack_composite`: bottom black, layer 1 on at 40/100, `top` on at 50/100, each through `mix_step`;
/// NO_STACK and an `Err` leave `top` untouched.
#[test]
fn striastackkernel_composite_one_order() {
    use timeline_core::schedule::{Frac, NO_STACK, VideoMix};
    use timeline_core::TransitionKind::Dissolve;
    let m = |src: Option<SourceId>, num: i64| VideoMix { kind: Dissolve, src, src_t: 0, seek: None, t: Frac { num, den: 100 } };
    let mut step = Step { kind: Kind::Video, track: Some(2), src: Some(SourceId(2)), src_t: 0, out_t: 0, len: 1, seek: None, vmix: Some(m(Some(SourceId(1)), 50)), stack: NO_STACK };
    let (top, f1) = (vec![200u8, 10, 10, 255, 10, 200, 10, 255], vec![10u8, 10, 200, 255, 90, 90, 90, 255]);
    let mut out = top.clone();
    timeline_core::vmix::stack_composite(&step, &mut out, 2, 1, |_, _| -> Result<Vec<u8>, ()> { panic!("no layer") }).unwrap();
    assert_eq!(out, top);
    step.stack = [Some(m(None, 40)), Some(m(Some(SourceId(0)), 50))];
    timeline_core::vmix::stack_composite(&step, &mut out, 2, 1, |j, _| -> Result<Vec<u8>, ()> {
        assert_eq!(j, 1, "black asks for no frame");
        Err(())
    }).unwrap_err();
    assert_eq!(out, top, "an Err leaves top");
    timeline_core::vmix::stack_composite(&step, &mut out, 2, 1, |_, _| -> Result<Vec<u8>, ()> { Ok(f1.clone()) }).unwrap();
    let mut model = [0u8, 0, 0, 255].repeat(2);
    timeline_core::vmix::mix_step(Dissolve, Frac { num: 40, den: 100 }, &mut model, &f1, 2, 1);
    timeline_core::vmix::mix_step(Dissolve, Frac { num: 50, den: 100 }, &mut model, &top, 2, 1);
    assert_eq!(out, model);
}
// ---- STRIASTACKPAINT (LEDGER SR9119): the lower layers' badges and a two-layer step's vmix text (named tail block) ----

/// On `striastack_three`: tick 12's lower layers are B (row 1, layer 2) and A (row 0, layer 1); tick 5 (two layers) has
/// none, and its line names B's vmix layer A at 40/100; with V1 emptied the black bottom carries no badge; no step paints
/// nothing.
#[test]
fn striastackpaint_badges_and_vmix_line() {
    use timeline_core::editor::EditorState;
    use timeline_core::schedule::stack_line;
    use timeline_core::view::{Layout, Order, paint_in, paint_stack, stack_badges};
    let g = Gop { dur: 50 };
    let tl = striastack_three();
    let steps = schedule(&tl, 0..30, &g).unwrap();
    assert_eq!(stack_badges(&tl, &steps[12]), vec![(1, 0, 2), (0, 0, 1)]);
    assert_eq!(stack_badges(&tl, &steps[5]), vec![]);
    assert_eq!(stack_line(&tl, &steps[5]).as_deref(), Some("layers=2 vmix=A:5@40/100"));
    assert_eq!(stack_line(&tl, &steps[12]).as_deref(), Some("layers=3 stack=A:12@40/100 vmix=B:12@50/100"), "a stack step names its vmix layer"); // STRIAKSTACKPAINT (SR9143): the vmix suffix
    let mut bl = striastack_three();
    bl.tracks[0].clips.clear();
    let bsteps = schedule(&bl, 0..30, &g).unwrap();
    assert_eq!(stack_badges(&bl, &bsteps[12]), vec![(1, 0, 2)]);
    let st = EditorState::new(tl.clone());
    let l = Layout::of(320, 240, &st);
    let px = paint_in(&st, l, Order::Rgba, None, None, None);
    assert_eq!(paint_stack(px.clone(), l, Order::Rgba, &tl, None), px, "no step: unchanged");
    assert_eq!(paint_stack(px.clone(), l, Order::Rgba, &tl, Some(&steps[5])), px, "two layers: unchanged");
    assert_ne!(paint_stack(px.clone(), l, Order::Rgba, &tl, Some(&steps[12])), px, "three layers: badged");
    println!("striastackpaint: badges {:?}; {}", stack_badges(&tl, &steps[12]), stack_line(&tl, &steps[5]).unwrap_or_default());
}
// ---- STRIAOPACITYRUN (LEDGER SR9135): a keyed opaque stretch keeps the lower run (named tail block) ----

/// 50 -> 100 -> 100 -> 50 over A: the opaque ticks 13..=16 lie between two dips, so they mix A at 100/100 and the lower
/// run continues through them: no A seek anywhere in the overlay, and the dip after the stretch continues it too.
#[test]
fn striaopacityrun_opaque_stretch_keeps_the_lower_run() {
    use timeline_core::TransitionKind;
    use timeline_core::schedule::Frac;
    let g = Gop { dur: 50 };
    let steps = schedule(&striaopacitykeys_stack(&[(0, 50), (3, 100), (6, 100), (9, 50)]), 0..30, &g).unwrap();
    for (t, s) in steps.iter().enumerate().take(20).skip(10) {
        let m = s.vmix.expect("every overlay tick mixes, the opaque stretch too");
        assert_eq!((m.kind, m.src, m.src_t), (TransitionKind::Dissolve, Some(SourceId(0)), t as i64), "tick {t}");
        assert_eq!(m.seek, None, "tick {t}: the lower run continues");
        if (13..=16).contains(&t) {
            assert_eq!(m.t, Frac { num: 100, den: 100 }, "tick {t}: opaque mixes at full weight");
        }
        assert_eq!(s.seek.is_some(), t == 10, "tick {t}: the top opens once");
    }
    assert_eq!(steps[20].seek, None, "A continues after the overlay");
    println!("striaopacityrun: the lower run stays open through the opaque stretch");
}

/// The fallback: with no lower clip the opaque stretch schedules plain steps (nothing to keep); a curve that ends at 100
/// with no later dip stops mixing where it reaches 100, as before.
#[test]
fn striaopacityrun_falls_back_without_a_lower_run() {
    let g = Gop { dur: 50 };
    let mut tl = striaopacitykeys_stack(&[(0, 50), (3, 100), (6, 100), (9, 50)]);
    tl.tracks[0].clips.clear();
    let steps = schedule(&tl, 0..30, &g).unwrap();
    assert!(steps[13..=16].iter().all(|s| s.vmix.is_none()), "no lower clip: plain opaque steps");
    assert!(steps[10..13].iter().chain(&steps[17..20]).all(|s| s.vmix.is_some_and(|m| m.src.is_none())), "the dips mix over black");
    let steps = schedule(&striaopacitykeys_stack(&[(0, 50), (5, 100)]), 0..30, &g).unwrap();
    assert!(steps[15..20].iter().all(|s| s.vmix.is_none()), "no later dip: no kept run");
    println!("striaopacityrun: no lower run, no later dip: as before");
}
// ---- STRIAKSTACKPAINT (LEDGER SR9143): a stack step's vmix text and the one one-tick video step (named tail block) ----

/// On `striastack_three`: tick 12's line ends with B's vmix layer; `video_step` over `Gop` is the schedule's own tick-12
/// step, over `AnyFrame` the same layers, vmix and stack (only the seeks may differ); a negative tick has none.
#[test]
fn striakstackpaint_vmix_on_stack_and_video_step() {
    use timeline_core::schedule::{AnyFrame, stack_line, video_step};
    use timeline_core::view::stack_badges;
    let g = Gop { dur: 50 };
    let tl = striastack_three();
    let steps = schedule(&tl, 0..30, &g).unwrap();
    assert_eq!(stack_line(&tl, &steps[12]).as_deref(), Some("layers=3 stack=A:12@40/100 vmix=B:12@50/100"));
    assert_eq!(stack_line(&tl, &steps[5]).as_deref(), Some("layers=2 vmix=A:5@40/100"), "a two-layer step unchanged");
    let s = video_step(&tl, 12, &g).expect("tick 12 schedules");
    assert_eq!((s.src, s.track, s.layers()), (steps[12].src, steps[12].track, 3));
    let any = video_step(&tl, 12, &AnyFrame).expect("the shape schedules");
    assert_eq!((any.src, any.track, any.layers()), (s.src, s.track, 3));
    assert_eq!((any.vmix.map(|m| (m.src, m.src_t, m.t)), any.stack.map(|m| m.map(|m| (m.src, m.src_t, m.t)))), (s.vmix.map(|m| (m.src, m.src_t, m.t)), s.stack.map(|m| m.map(|m| (m.src, m.src_t, m.t)))));
    assert_eq!(stack_badges(&tl, &any), stack_badges(&tl, &steps[12]));
    assert_eq!(video_step(&tl, -1, &AnyFrame), None);
    assert_eq!(video_step(&tl, 5, &AnyFrame).map(|s| s.layers()), Some(2));
    println!("striakstackpaint: {}", stack_line(&tl, &steps[12]).unwrap_or_default());
}
// ---- STRIAKOPACITYRUNLINE (LEDGER SR9155): what a VideoMix is for (named tail block) ----

/// `schedule::mix_for` over SR9135's 50 -> 100 -> 100 -> 50 stack: the dips are Opacity, the kept opaque stretch
/// 13..=16 OpacityRun, plain ticks None; a dissolve between two clips is a Transition, never at full weight.
#[test]
fn striakopacityrunline_mix_for_names_each_mix() {
    use timeline_core::TransitionKind;
    use timeline_core::schedule::{MixFor, mix_for};
    let g = Gop { dur: 50 };
    let tl = striaopacitykeys_stack(&[(0, 50), (3, 100), (6, 100), (9, 50)]);
    let steps = schedule(&tl, 0..30, &g).unwrap();
    for (t, s) in steps.iter().enumerate() {
        let want = match t {
            13..=16 => Some(MixFor::OpacityRun),
            10..=19 => Some(MixFor::Opacity),
            _ => None,
        };
        assert_eq!(mix_for(&tl, s), want, "tick {t}");
    }
    assert!(MixFor::OpacityRun.is_opacity() && MixFor::Opacity.is_opacity() && !MixFor::Transition.is_opacity());
    let x = three_clips().add_transition(0, 10, TransitionKind::Dissolve, 5).unwrap();
    let steps = schedule(&x, 0..35, &g).unwrap();
    let mixed: Vec<_> = steps.iter().filter(|s| s.kind == Kind::Video && s.vmix.is_some()).map(|s| mix_for(&x, s)).collect();
    assert!(!mixed.is_empty() && mixed.iter().all(|m| *m == Some(MixFor::Transition)), "{mixed:?}");
    println!("striakopacityrunline: opacity {{10..13, 17..20}}, run 13..=16, transition x{}", mixed.len());
}

// ---- STRIAOPACITYRATE (LEDGER SR9175): a point's dip read on the ticks that show it (named tail block) ----

/// 100 -> 40 -> 100 -> 100 -> 40 -> 100 over the top clip (source ticks 0, 2, 4, 6, 8, 9): ticks 15's spans 10..15 and
/// 16..20 are opaque at both ends and dip only at a point (ticks 12 and 18), so `dips` finds them through `dip_at`; the
/// opaque stretch 14..=16 keeps the lower run, the ramps mix as opacity, the opaque ends 10 and 19 mix nothing.
#[test]
fn striaopacityrate_dips_reads_shown_ticks() {
    use timeline_core::schedule::{Frac, MixFor, mix_for};
    let g = Gop { dur: 50 };
    let tl = striaopacitykeys_stack(&[(0, 100), (2, 40), (4, 100), (6, 100), (8, 40), (9, 100)]);
    let c = tl.tracks[1].clips[0];
    let pct: Vec<u8> = (10..20).map(|t| c.opacity_at(t)).collect();
    assert_eq!(pct, vec![100, 70, 40, 70, 100, 100, 100, 70, 40, 100]);
    assert_eq!((c.key_at(2), c.key_at(8)), (12, 18));
    let steps = schedule(&tl, 0..30, &g).unwrap();
    for (t, s) in steps.iter().enumerate() {
        let want = match t {
            14..=16 => Some(MixFor::OpacityRun),
            11..=13 | 17..=18 => Some(MixFor::Opacity),
            _ => None,
        };
        assert_eq!(mix_for(&tl, s), want, "tick {t}");
    }
    assert_eq!(steps[15].vmix.map(|m| m.t), Some(Frac { num: 100, den: 100 }), "tick 15 dips only at the points");
    println!("striaopacityrate: the point-only dips at 12 and 18 keep 14..=16");
}
// ---- STRIAKRATED (SR9179): a rated outgoing's handle plays at its rate on the sound (`AudioRun::layer_rate`) and names its
// clip for the Player's picture (`schedule::handle_owner`).

#[test]
fn striakrated_handle_layers_play_at_the_outgoing_rate() {
    use timeline_core::schedule::audio_runs;
    use timeline_core::{Curve, TransitionKind};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Audio);
    let out = Clip::new(a, 0, 20, 0).at_rate(0x2_0000);
    tl.tracks[0].clips = vec![out, Clip::new(a, 40, 50, 10)];
    let x = tl.add_audio_xfade(0, 10, 3, Curve::Linear).unwrap();
    let runs = audio_runs(&x, 0..13, &Gop { dur: 50 }).unwrap();
    let r = runs.iter().find(|r| r.out_t == 10).unwrap();
    assert!(r.under(0), "layer 0 is the crossfade's under layer");
    assert_eq!((r.layer_rate(&x, 0), r.layer_rate(&x, 1)), (0x2_0000, 0x1_0000), "the 2x outgoing's under layer at 2x, the incoming 1x");
    // a fade to silence past a 2x clip's end (a video transition to black over the same clip)
    let mut b = Timeline::new(25);
    let a = b.add_source("A", 50);
    let (v, au) = (b.add_track(Kind::Video), b.add_track(Kind::Audio));
    let out = Clip::new(a, 0, 20, 0).at_rate(0x2_0000);
    b.tracks[v].clips = vec![out];
    b.tracks[au].clips = vec![out];
    let b = b.add_transition_to_black(v, 10, TransitionKind::Dissolve, 3).unwrap();
    let gap = audio_runs(&b, 0..13, &Gop { dur: 50 }).unwrap().into_iter().find(|r| r.out_t == 10).unwrap();
    assert_eq!((gap.layers[0].src_t, gap.layer_rate(&b, 0)), (out.handle_at(0), 0x2_0000), "the fade to silence at 2x");
}

#[test]
fn striakrated_video_handle_owner_names_the_rated_outgoing() {
    use timeline_core::TransitionKind;
    use timeline_core::schedule::handle_owner;
    let mix = |out: Clip| -> (Timeline, Vec<(i64, i64, Option<i64>)>) {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = vec![out, Clip::new(SourceId(0), 40, 50, 10)];
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
        let m = schedule(&tl, 0..13, &Gop { dur: 50 }).unwrap().iter().filter(|s| s.kind == Kind::Video && s.out_t >= 10).map(|s| (s.out_t, s.vmix.unwrap().src_t, s.vmix.unwrap().seek)).collect();
        (tl, m)
    };
    let fast = Clip::new(SourceId(0), 0, 20, 0).at_rate(0x2_0000);
    let (tl, m) = mix(fast);
    assert_eq!(m, vec![(10, 20, None), (11, 22, None), (12, 24, None)], "2x: two source ticks a step, no seek");
    for &(t, _, _) in &m {
        assert_eq!(handle_owner(&tl, 0, t, SourceId(0)), Some(fast), "tick {t}: the 2x outgoing owns the handle");
    }
    assert_eq!(handle_owner(&tl, 0, 9, SourceId(0)), None, "inside the outgoing nothing has ended yet");
    let slow = Clip::new(SourceId(0), 0, 5, 0).at_rate(0x8000);
    let (tl, m) = mix(slow);
    assert_eq!(m[0].1, m[1].1, "0.5x: the handle repeats its source tick (the Player's picture holds)");
    assert!(handle_owner(&tl, 0, 10, SourceId(0)).is_some_and(|c| c.rate_q16 < 0x1_0000), "the Player's edl_out_slow reads a slow outgoing");
}
// ---- STRIASTACKINDEX (LEDGER SR9173): runs handed on between slots; the stack a real index refuses (named tail block) ----

/// V1 A[0,30)@0 opaque, V2 B[0,30)@0 at 40 %, V3 C[0,30)@0 at 50 %, V4 D[0,10)@10 at 60 %.
fn striastackindex_four() -> Timeline {
    let mut tl = Timeline::new(25);
    let (a, b, c, d) = (tl.add_source("A", 50), tl.add_source("B", 50), tl.add_source("C", 50), tl.add_source("D", 50));
    for _ in 0..4 {
        tl.add_track(Kind::Video);
    }
    tl.tracks[0].clips = vec![Clip::new(a, 0, 30, 0)];
    tl.tracks[1].clips = vec![Clip::new(b, 0, 30, 0).with_opacity(40)];
    tl.tracks[2].clips = vec![Clip::new(c, 0, 30, 0).with_opacity(50)];
    tl.tracks[3].clips = vec![Clip::new(d, 0, 10, 10).with_opacity(60)];
    tl
}

/// A stack growing at tick 10 (B mix -> stack[1], C live -> mix) and shrinking at tick 20 (C mix -> live, B stack[1] ->
/// mix) moves every run without a seek; only D opens at 10; A never reseeks. On `striastack_three` the stack forming
/// (A mix -> stack[0]) and ending (B mix -> live, A stack[0] -> mix) seeks nothing. One reel on two layers keeps its seek.
#[test]
fn striastackindex_stack_runs_hand_on() {
    let g = Gop { dur: 50 };
    let steps = schedule(&striastackindex_four(), 0..30, &g).unwrap();
    let s10 = steps[10];
    assert_eq!((s10.src, s10.seek), (Some(SourceId(3)), Some(0)), "D opens"); // SR9837 round seven (d1): was Some(10 * NS), the timeline tick; D[0,10)@10 shows source tick 0 at tick 10 and Gop's keyframe for 0 is 0
    assert_eq!(s10.vmix.map(|m| (m.src, m.seek)), Some((Some(SourceId(2)), None)));
    assert_eq!(s10.stack.map(|m| m.map(|m| (m.src, m.src_t, m.seek))), [Some((Some(SourceId(0)), 10, None)), Some((Some(SourceId(1)), 10, None))]);
    let s20 = steps[20];
    assert_eq!((s20.src, s20.src_t, s20.seek), (Some(SourceId(2)), 20, None), "C from the mix slot");
    assert_eq!(s20.vmix.map(|m| (m.src, m.seek)), Some((Some(SourceId(1)), None)), "B from stack[1]");
    assert_eq!(s20.stack[0].map(|m| (m.src, m.seek)), Some((Some(SourceId(0)), None)));
    let seeks = |s: &Step| [s.seek, s.vmix.and_then(|m| m.seek), s.stack[0].and_then(|m| m.seek), s.stack[1].and_then(|m| m.seek)].iter().flatten().count();
    assert_eq!(steps.iter().map(seeks).sum::<usize>(), 4, "A B C at 0, D at 10");
    let three = schedule(&striastack_three(), 0..30, &g).unwrap();
    assert_eq!(three[10].stack[0].and_then(|m| m.seek), None);
    assert_eq!((three[20].seek, three[20].vmix.and_then(|m| m.seek)), (None, None));
    let mut one = striastack_three();
    one.tracks[2].clips = vec![Clip::new(SourceId(1), 0, 10, 10).with_opacity(50)];
    let steps = schedule(&one, 0..30, &g).unwrap();
    assert_eq!(steps[20].seek, Some(20 * NS), "B on two layers: which run is which is unknown, so it seeks");
    println!("striastackindex: four layers, {} seeks", 4);
}

/// `vmix::hand_on` over plain runs: the grow and the shrink of `striastackindex_four` move each run to its new slot; a
/// slot with a seek takes nothing; a two-layer transition tick moves the live run to the mix slot as take_outgoing does.
#[test]
fn striastackindex_hand_on_moves_runs() {
    use timeline_core::vmix::hand_on;
    let (a, b, c, d) = (SourceId(0), SourceId(1), SourceId(2), SourceId(3));
    let steps = schedule(&striastackindex_four(), 0..30, &Gop { dur: 50 }).unwrap();
    let (mut live, mut mix, mut stack) = (Some(c), Some(b), [Some(a), None]);
    hand_on(&steps[10], &mut live, &mut mix, &mut stack, |r| *r);
    assert_eq!((live, mix, stack), (None, Some(c), [Some(a), Some(b)]));
    let (mut live, mut mix, mut stack) = (Some(d), Some(c), [Some(a), Some(b)]);
    hand_on(&steps[20], &mut live, &mut mix, &mut stack, |r| *r);
    assert_eq!((live, mix, stack), (Some(c), Some(b), [Some(a), None]));
    let mut seeking = steps[20];
    seeking.seek = Some(0);
    let (mut live, mut mix, mut stack) = (Some(d), Some(c), [Some(a), Some(b)]);
    hand_on(&seeking, &mut live, &mut mix, &mut stack, |r| *r);
    assert_eq!((live, mix, stack), (Some(d), Some(b), [Some(a), None]), "a seeking winner takes no run");
    let tr = schedule(&striaopacity_stack(50), 0..30, &Gop { dur: 50 }).unwrap();
    let (mut live, mut mix) = (Some(a), None::<SourceId>);
    hand_on(&tr[10], &mut live, &mut mix, &mut [], |r| *r);
    assert_eq!((live, mix), (None, Some(a)), "the overlay's first tick: the lower run to the mix slot");
    println!("striastackindex: hand_on moved the runs");
}

/// `stack_step`: with C's source 5 ticks long the real index refuses the whole timeline; tick 12 (a stack in shape) names
/// the refusal, tick 5 (two layers in shape) says nothing; with long sources it is tick 12's three-layer step.
#[test]
fn striastackindex_stack_step_names_a_refusal() {
    use timeline_core::schedule::stack_step;
    let tl = striastack_three();
    assert_eq!(stack_step(&tl, 12, &Gop { dur: 5 }), Err(ScheduleError::OutOfSource(SourceId(0))));
    assert_eq!(stack_step(&tl, 5, &Gop { dur: 5 }), Ok(None));
    assert_eq!(stack_step(&tl, 12, &Gop { dur: 50 }).map(|s| s.map(|s| s.layers())), Ok(Some(3)));
    assert_eq!(stack_step(&tl, -1, &Gop { dur: 50 }), Ok(None));
    println!("striastackindex: {}", ScheduleError::OutOfSource(SourceId(0)));
}
// ---- STRIACLIPDISABLE (LEDGER SR9199): an off clip schedules as if it were not there (named tail block) ----

/// V1 / A1's middle clip B@10 switched off schedules (picture and the audio runs) exactly as the same timeline with it
/// lifted; an off incoming of a dissolve plays as the timeline without it and without the transition on its cut.
#[test]
fn striaclipdisable_off_schedules_as_absent() {
    use timeline_core::schedule::audio_runs;
    let g = Gop { dur: 50 };
    let tl = three_clips();
    let off = tl.set_off(&[(0, 1), (1, 1)], true).unwrap();
    let gone = tl.lift_many(&[(0, 1), (1, 1)]).unwrap();
    assert!(off.tracks[0].clips[1].off && !tl.tracks[0].clips[1].off);
    assert_eq!(schedule(&off, 0..35, &g).unwrap(), schedule(&gone, 0..35, &g).unwrap());
    assert_eq!(audio_runs(&off, 0..35, &g).unwrap(), audio_runs(&gone, 0..35, &g).unwrap());
    assert_eq!(schedule(&off.set_off(&[(0, 1), (1, 1)], false).unwrap(), 0..35, &g).unwrap(), schedule(&tl, 0..35, &g).unwrap(), "back on: as before");
    // V1 A[0,10)@0, A[20,30)@10 with a dissolve at 10; the incoming off
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 20, 30, 10)];
    let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let off = tl.set_off(&[(0, 1)], true).unwrap();
    let gone = tl.remove_transition(0, 10).unwrap().lift(0, 1).unwrap();
    assert_eq!(off.playing().into_owned(), gone);
    assert_eq!(schedule(&off, 0..20, &g).unwrap(), schedule(&gone, 0..20, &g).unwrap());
    println!("striaclipdisable: an off clip schedules as lifted; a dissolve onto it plays as a plain end");
}

// ---- STRIAKSTACKJOB (LEDGER SR9207): a to-black step after a stack, and the two-slot hand-on (named tail block) ----

/// V1 A[0,20)@0 opaque with a 5-tick dissolve to black at 20, V2 B[0,20)@0 at 40 %, V3 C[0,10)@10 at 50 %.
fn striakstackjob_black() -> Timeline {
    let mut tl = Timeline::new(25);
    let (a, b, c) = (tl.add_source("A", 50), tl.add_source("B", 50), tl.add_source("C", 50));
    for _ in 0..3 {
        tl.add_track(Kind::Video);
    }
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    tl.tracks[1].clips = vec![Clip::new(b, 0, 20, 0).with_opacity(40)];
    tl.tracks[2].clips = vec![Clip::new(c, 0, 10, 10).with_opacity(50)];
    tl.add_transition_to_black(0, 20, timeline_core::TransitionKind::Dissolve, 5).unwrap()
}

/// Tick 19 is a stack (C over B over A); tick 20 is V1's to-black, its outgoing A at its handle continuing A's stack[0]
/// run of tick 19: no seek (it was `Some(20 * NS)` before the black step was handed on); tick 21 continues; the renderers'
/// `hand_on` moves A's run from stack[0] to the mix slot.
#[test]
fn striakstackjob_black_after_stack_hands_on() {
    let (a, b, c) = (SourceId(0), SourceId(1), SourceId(2));
    let steps = schedule(&striakstackjob_black(), 0..25, &Gop { dur: 50 }).unwrap();
    assert_eq!(steps[19].stack[0].map(|m| (m.src, m.src_t)), Some((Some(a), 19)), "tick 19 is a stack");
    let s20 = steps[20];
    assert_eq!((s20.src, s20.track), (None, Some(0)));
    assert_eq!(s20.vmix.map(|m| (m.src, m.src_t, m.seek)), Some((Some(a), 20, None)), "A's stack run hands on");
    assert_eq!(steps[21].vmix.map(|m| (m.src, m.src_t, m.seek)), Some((Some(a), 21, None)));
    let (mut live, mut mix, mut stack) = (Some(c), Some(b), [Some(a), None]);
    timeline_core::vmix::hand_on(&s20, &mut live, &mut mix, &mut stack, |r| *r);
    assert_eq!((live, mix, stack), (Some(c), Some(a), [None, None]));
    println!("striakstackjob: the to-black after a stack seeks nothing");
}

/// `vmix::hand_on` with NO stack slots (the kernel Player's two runs): `striastackindex_four`'s shrink at tick 20 moves
/// the mix run to the live slot (C continues; B, from the undecoded stack, has no run); its growth at tick 10 moves the
/// live run to the mix slot as `take_outgoing` does; a two-layer overlay's first tick likewise.
#[test]
fn striakstackjob_two_slot_hand_on() {
    use timeline_core::vmix::hand_on;
    let (a, b, c, d) = (SourceId(0), SourceId(1), SourceId(2), SourceId(3));
    let steps = schedule(&striastackindex_four(), 0..30, &Gop { dur: 50 }).unwrap();
    let mut none: [Option<SourceId>; 0] = [];
    let (mut live, mut mix) = (Some(d), Some(c));
    hand_on(&steps[20], &mut live, &mut mix, &mut none, |r| *r);
    assert_eq!((live, mix), (Some(c), None), "the shrink: the winner continues the mix run");
    let (mut live, mut mix) = (Some(c), Some(b));
    hand_on(&steps[10], &mut live, &mut mix, &mut none, |r| *r);
    assert_eq!((live, mix), (None, Some(c)), "the growth: the live run to the mix slot");
    let tr = schedule(&striaopacity_stack(50), 0..30, &Gop { dur: 50 }).unwrap();
    let (mut live, mut mix) = (Some(a), None::<SourceId>);
    hand_on(&tr[10], &mut live, &mut mix, &mut none, |r| *r);
    assert_eq!((live, mix), (None, Some(a)));
    println!("striakstackjob: two-slot hand_on");
}
// ---- STRIACLIPSATTOP (LEDGER SR9830): the winner skips off clips, as the picture does (named tail block) ----

/// M3: `schedule::top` never picks an off clip: V2's off clip over V1's -> V1; V2 on -> V2; a gap on V1 under V2's off
/// clip -> none; A2 off over A1 -> A1; at every tick the winner on the raw timeline is the winner on its playing view.
#[test]
fn striaclipsattop_top_skips_off_clips() {
    use timeline_core::schedule::top;
    let mut tl = Timeline::new(25);
    let (a, b) = (tl.add_source("A", 50), tl.add_source("B", 50));
    let (v1, v2) = (tl.add_track(Kind::Video), tl.add_track(Kind::Video));
    let (a1, a2) = (tl.add_track(Kind::Audio), tl.add_track(Kind::Audio));
    tl.tracks[v1].clips = vec![Clip::new(a, 0, 6, 0)];
    tl.tracks[v2].clips = vec![Clip { off: true, ..Clip::new(b, 0, 10, 0) }];
    tl.tracks[a1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.tracks[a2].clips = vec![Clip { off: true, ..Clip::new(b, 0, 10, 0) }];
    assert_eq!(top(&tl, Kind::Video, 3), Some((v1, 0)), "V2 off: V1 is shown");
    assert_eq!(top(&tl, Kind::Video, 8), None, "a gap on V1 under V2's off clip");
    assert_eq!(top(&tl, Kind::Audio, 3), Some((a1, 0)), "A2 off: A1 wins");
    let on = tl.playing();
    for t in 0..12 {
        for k in [Kind::Video, Kind::Audio] {
            let raw = top(&tl, k, t).map(|(i, c)| (i, tl.tracks[i].clips[c]));
            let played = top(&on, k, t).map(|(i, c)| (i, on.tracks[i].clips[c]));
            assert_eq!(raw, played, "tick {t}: the winner is the clip the playing view shows");
        }
    }
    let mut lit = tl.clone();
    lit.tracks[v2].clips[0].off = false;
    assert_eq!(top(&lit, Kind::Video, 3), Some((v2, 0)), "V2 on: V2 is shown");
    println!("striaclipsattop: top skips off clips");
}
