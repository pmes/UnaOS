// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NLE4 (SR203): per-clip gain and fades (validated ops, the EDL comment lines) and the audio mix runs.

use timeline_core::edl;
use timeline_core::schedule::{ENV_ONE, audio_runs, schedule};
use timeline_core::{Clip, EditError, Kind, SourceId, SourceIndex, Timeline, TransitionKind};

const NS: i64 = 40_000_000; // one tick at 25 fps

struct Gop;
impl SourceIndex for Gop {
    fn duration(&self, _: SourceId) -> Option<i64> {
        Some(50)
    }
    fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
        Some(t_ns / NS * NS)
    }
}

/// A1: A[0,20)@0; A2: B[0,10)@5.
fn two_tracks() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Audio);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    tl.tracks[1].clips = vec![Clip::new(b, 0, 10, 5)];
    tl
}

#[test]
fn gain_and_fades_are_validated() {
    let tl = two_tracks();
    let g = tl.set_gain(0, 0, -602).unwrap();
    assert_eq!(g.tracks[0].clips[0].gain_cdb, -602);
    assert_eq!(tl.set_gain(0, 0, 2_401).map(|_| ()), Err(EditError::Gain));
    assert_eq!(tl.set_gain(0, 0, -14_401).map(|_| ()), Err(EditError::Gain));
    let f = tl.set_fades(0, 0, 5, 15).unwrap(); // exactly the clip's 20 ticks
    assert_eq!((f.tracks[0].clips[0].fade_in, f.tracks[0].clips[0].fade_out), (5, 15));
    assert_eq!(tl.set_fades(0, 0, 5, 16).map(|_| ()), Err(EditError::Fade));
    assert_eq!(tl.set_fades(0, 0, -1, 0).map(|_| ()), Err(EditError::Fade));
    assert_eq!(tl.set_gain(0, 3, 0).map(|_| ()), Err(EditError::NoClip));
    // a trim that would leave the fades longer than the clip is refused
    assert_eq!(f.trim_out(0, 0, 19).map(|_| ()), Err(EditError::Fade));
}

#[test]
fn a_split_keeps_the_gain_and_clamps_the_fades() {
    let tl = two_tracks().set_gain(0, 0, -300).unwrap().set_fades(0, 0, 8, 6).unwrap();
    let s = tl.split(0, 4).unwrap();
    let (h, t) = (s.tracks[0].clips[0], s.tracks[0].clips[1]);
    assert_eq!((h.at, h.len(), h.gain_cdb, h.fade_in, h.fade_out), (0, 4, -300, 4, 0));
    assert_eq!((t.at, t.len(), t.gain_cdb, t.fade_in, t.fade_out), (4, 16, -300, 0, 6));
}

#[test]
fn the_edl_carries_gain_and_fades_only_when_set() {
    let plain = two_tracks();
    let text = edl::write(&plain, "MIX").unwrap();
    assert!(!text.contains("UNA GAIN") && !text.contains("UNA FADE"));
    let tl = plain.set_gain(1, 0, -602).unwrap().set_fades(0, 0, 10, 0).unwrap().set_fades(1, 0, 0, 3).unwrap();
    let text = edl::write(&tl, "MIX").unwrap();
    assert_eq!(
        text,
        "TITLE: MIX
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE A 00:00:02:00
* UNA SOURCE B 00:00:02:00

001  A        A     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20
* UNA FADE 00:00:00:10 00:00:00:00
002  B        A2    C        00:00:00:00 00:00:00:10 00:00:00:05 00:00:00:15
* UNA GAIN -602
* UNA FADE 00:00:00:00 00:00:00:03
"
    );
}

#[test]
fn the_edl_round_trips_gain_and_fades() {
    let tl = two_tracks().set_gain(1, 0, -602).unwrap().set_fades(0, 0, 10, 0).unwrap().set_fades(1, 0, 0, 3).unwrap();
    let text = edl::write(&tl, "MIX").unwrap();
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, tl);
    assert_eq!(edl::write(&back, "MIX").unwrap(), text);
    // an orphan line (no event above, or under a BL event) is refused by name
    let orphan = "FCM: NON-DROP FRAME\n* UNA GAIN -100\n";
    assert_eq!(edl::parse(orphan, 25), Err(edl::EdlError::Syntax { line: 2 }));
    let under_black = "001  BL       A     C        00:00:00:00 00:00:00:10 00:00:00:00 00:00:00:10\n* UNA GAIN -100\n";
    assert_eq!(edl::parse(under_black, 25), Err(edl::EdlError::Syntax { line: 2 }));
    assert_eq!(edl::parse(&text.replace("GAIN -602", "GAIN x"), 25), Err(edl::EdlError::Syntax { line: 10 }));
}

#[test]
fn overlapping_tracks_mix_in_one_run() {
    let tl = two_tracks();
    let runs = audio_runs(&tl, 0..20, &Gop).unwrap();
    // 0..5 A alone, 5..15 A + B, 15..20 A alone again
    assert_eq!(runs.iter().map(|r| (r.out_t, r.len, r.layers.len())).collect::<Vec<_>>(), vec![(0, 5, 1), (5, 10, 2), (15, 5, 1)]);
    let both = &runs[1];
    assert_eq!((both.layers[0].track, both.layers[0].src, both.layers[0].src_t, both.layers[0].seek), (0, SourceId(0), 5, None));
    assert_eq!((both.layers[1].track, both.layers[1].src, both.layers[1].src_t, both.layers[1].seek), (1, SourceId(1), 0, Some(0)));
    assert!(both.layers.iter().all(|l| l.env == [ENV_ONE, ENV_ONE] && l.gain_cdb == 0));
    // A1 decodes on under A2: its third run continues without a seek
    assert_eq!((runs[2].layers[0].src_t, runs[2].layers[0].seek), (15, None));
    // the schedule's audio steps are the runs' top layers
    let steps: Vec<_> = schedule(&tl, 0..20, &Gop).unwrap().into_iter().filter(|s| s.kind == Kind::Audio).collect();
    assert_eq!(steps.iter().map(|s| (s.out_t, s.len, s.track)).collect::<Vec<_>>(), vec![(0, 5, Some(0)), (5, 10, Some(1)), (15, 5, Some(0))]);
}

#[test]
fn a_fade_breaks_the_run_at_its_knee() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0).faded(10, 4).gained(-602)];
    let runs = audio_runs(&tl, 0..20, &Gop).unwrap();
    let env: Vec<_> = runs.iter().map(|r| (r.out_t, r.len, r.layers[0].env)).collect();
    assert_eq!(env, vec![(0, 10, [0, ENV_ONE]), (10, 6, [ENV_ONE, ENV_ONE]), (16, 4, [ENV_ONE, 0])]);
    assert!(runs.iter().all(|r| r.layers[0].gain_cdb == -602));
    // a range starting mid-fade begins its envelope there
    let mid = audio_runs(&tl, 5..10, &Gop).unwrap();
    assert_eq!(mid[0].layers[0].env, [ENV_ONE / 2, ENV_ONE]);
}

#[test]
fn a_gap_is_a_run_with_no_layers() {
    let mut tl = two_tracks();
    tl.tracks[0].clips = vec![Clip::new(SourceId(0), 0, 3, 0)];
    let runs = audio_runs(&tl, 0..20, &Gop).unwrap();
    assert_eq!(runs.iter().map(|r| (r.out_t, r.len, r.layers.len())).collect::<Vec<_>>(), vec![(0, 3, 1), (3, 2, 0), (5, 10, 1), (15, 5, 0)]);
    let gap = schedule(&tl, 3..5, &Gop).unwrap();
    assert_eq!((gap[0].src, gap[0].len), (None, 2));
}

// ---- NLE3b (SR209): a video transition implies the audio crossfade on the paired audio cut.

/// V1 and A1: A[10,30)@0, B[0,40)@20, a 9-tick dissolve on V1's cut at 20.
fn xfade() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 10, 30, 0), Clip::new(b, 0, 40, 20)];
    }
    tl.add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap()
}

#[test]
fn nle3b_a_dissolve_crossfades_the_paired_audio() {
    let tl = xfade();
    assert_eq!(tl.audio_crossfade(1, 1).map(|x| (x.at, x.dur)), Some((20, 9)));
    assert_eq!(tl.audio_crossfade(0, 1), None); // a video track
    let runs = audio_runs(&tl, 0..60, &Gop).unwrap();
    assert_eq!(runs.iter().map(|r| (r.out_t, r.len, r.layers.len())).collect::<Vec<_>>(), vec![(0, 20, 1), (20, 9, 2), (29, 31, 1)]);
    let (under, inc) = (runs[1].layers[0], runs[1].layers[1]);
    // the outgoing A at its handle (30..), seeking on its own; the incoming B at its start, seeking at the cut
    assert_eq!((under.track, under.src, under.src_t, under.seek, under.env), (1, SourceId(0), 30, Some(30 * NS), [ENV_ONE, 0]));
    assert_eq!((inc.track, inc.src, inc.src_t, inc.seek, inc.env), (1, SourceId(1), 0, Some(0), [0, ENV_ONE]));
    // after the span B continues alone at full
    assert_eq!((runs[2].layers[0].src_t, runs[2].layers[0].seek, runs[2].layers[0].env), (9, None, [ENV_ONE, ENV_ONE]));
    // mid-span the two weights still sum to full scale at every edge
    let mid = audio_runs(&tl, 23..27, &Gop).unwrap();
    assert_eq!(mid[0].layers[0].env[0] + mid[0].layers[1].env[0], ENV_ONE);
    assert_eq!(mid[0].layers[0].env[1] + mid[0].layers[1].env[1], ENV_ONE);
    // the schedule's audio step is the incoming (the top layer)
    let steps: Vec<_> = schedule(&tl, 0..60, &Gop).unwrap().into_iter().filter(|s| s.kind == Kind::Audio).collect();
    assert_eq!(steps[1].src, Some(SourceId(1)));
}

#[test]
fn nle3b_the_pairing_rule_and_the_audio_handle() {
    // the audio's outgoing leaves 5 ticks of A past its out point: a 9-tick dissolve is refused by name
    let tl = xfade();
    let mut short = tl.remove_transition(0, 20).unwrap();
    short.tracks[1].clips[0] = Clip::new(SourceId(0), 25, 45, 0);
    assert_eq!(short.add_transition(0, 20, TransitionKind::Dissolve, 9), Err(EditError::Handle));
    assert!(short.add_transition(0, 20, TransitionKind::Dissolve, 5).is_ok());
    // an audio clip of another source at the cut: a plain audio cut
    let mut other = tl.clone();
    other.tracks[1].clips[1] = Clip::new(SourceId(0), 0, 40, 20);
    assert_eq!(other.audio_crossfade(1, 1), None);
    assert!(audio_runs(&other, 0..60, &Gop).unwrap().iter().all(|r| r.layers.len() == 1));
}

// ---- NLEXFADEPOWER (SR678): the equal-power curve, the explicit audio-only crossfade and the BL transitions' audio.

use timeline_core::schedule::xfade_weight;
use timeline_core::{Crossfade, Curve, Partner};

#[test]
fn nlexfadepower_equal_power_weights_keep_the_power_and_linear_is_unchanged() {
    for p in [0, ENV_ONE / 4, ENV_ONE / 2, 3 * ENV_ONE / 4, ENV_ONE] {
        let (w_in, w_out) = (xfade_weight(Curve::EqualPower, p) as u64, xfade_weight(Curve::EqualPower, ENV_ONE - p) as u64);
        let sum = (w_in * w_in + w_out * w_out) as f64 / 65536.0;
        assert!((sum - 65536.0).abs() <= 1.0, "p {p}: {w_in}^2 + {w_out}^2 = {sum} x 65536");
    }
    // the table's own points: sin 0, sin pi/8, sin pi/4, sin pi/2
    let eq = |p| xfade_weight(Curve::EqualPower, p);
    assert_eq!((eq(0), eq(ENV_ONE / 4), eq(ENV_ONE / 2), eq(ENV_ONE)), (0, 25080, 46341, ENV_ONE));
    // linear is NLE3b's ramp itself
    for p in [0, 1, 12_345, ENV_ONE / 2, ENV_ONE - 1, ENV_ONE] {
        assert_eq!(xfade_weight(Curve::Linear, p), p);
    }
}

/// A1 only: A[10,30)@0, B[0,40)@20 and an explicit 8-tick crossfade on the cut at 20 (no video transition anywhere).
fn audio_only(curve: Curve) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 30, 0), Clip::new(b, 0, 40, 20)];
    tl.add_audio_xfade(0, 20, 8, curve).unwrap()
}

#[test]
fn nlexfadepower_an_audio_only_crossfade_mixes_like_the_paired_one() {
    // linear: NLE3b's three runs and edges exactly
    let lin = audio_only(Curve::Linear);
    assert_eq!(lin.audio_crossfade(0, 1), None); // nothing derived: no video
    assert_eq!(lin.crossfade_at(0, 1), Some(Crossfade { at: 20, dur: 8, curve: Curve::Linear, partner: Partner::Clip }));
    let runs = audio_runs(&lin, 0..60, &Gop).unwrap();
    assert_eq!(runs.iter().map(|r| (r.out_t, r.len, r.layers.len())).collect::<Vec<_>>(), vec![(0, 20, 1), (20, 8, 2), (28, 32, 1)]);
    let (under, inc) = (runs[1].layers[0], runs[1].layers[1]);
    assert_eq!((under.src, under.src_t, under.seek, under.env), (SourceId(0), 30, Some(30 * NS), [ENV_ONE, 0]));
    assert_eq!((inc.src, inc.src_t, inc.seek, inc.env), (SourceId(1), 0, Some(0), [0, ENV_ONE]));
    // equal power: one run per tick, every edge the sine / cosine weight, every run after the first CONTINUING (no seek)
    let eq = audio_only(Curve::EqualPower);
    let runs = audio_runs(&eq, 0..60, &Gop).unwrap();
    assert_eq!(runs.len(), 10);
    assert_eq!((runs[0].out_t, runs[0].len, runs[9].out_t, runs[9].len), (0, 20, 28, 32));
    let w = |k: i64| xfade_weight(Curve::EqualPower, (k * ENV_ONE as i64 / 8) as u32);
    let wf = |k: i64| xfade_weight(Curve::EqualPower, ENV_ONE - (k * ENV_ONE as i64 / 8) as u32);
    for k in 0..8i64 {
        let r = &runs[1 + k as usize];
        assert_eq!((r.out_t, r.len, r.layers.len(), r.under(0)), (20 + k, 1, 2, true), "tick {}", 20 + k);
        let (under, inc) = (r.layers[0], r.layers[1]);
        let seeks = if k == 0 { (Some(30 * NS), Some(0)) } else { (None, None) };
        assert_eq!((under.src_t, inc.src_t, under.seek, inc.seek), (30 + k, k, seeks.0, seeks.1), "tick {}", 20 + k);
        assert_eq!((under.env, inc.env), ([wf(k), wf(k + 1)], [w(k), w(k + 1)]), "tick {}", 20 + k);
    }
    // the midpoint edge: both at sin(pi/4), the power kept (vs the linear 32768 + 32768)
    assert_eq!((runs[5].layers[0].env[0], runs[5].layers[1].env[0]), (46341, 46341));
    assert_eq!((runs[9].layers[0].src_t, runs[9].layers[0].seek, runs[9].layers[0].env), (8, None, [ENV_ONE, ENV_ONE]));
}

#[test]
fn nlexfadepower_the_explicit_record_is_validated_and_follows_its_cut() {
    use timeline_core::Mode;
    let tl = audio_only(Curve::Linear);
    let base = tl.remove_audio_xfade(0, 20).unwrap();
    assert!(base.audio_xfades.is_empty());
    assert_eq!(base.remove_audio_xfade(0, 20), Err(EditError::Transition));
    // off a cut, zero length, no such track, longer than the outgoing's handle (50 - 30 = 20)
    assert_eq!(base.add_audio_xfade(0, 10, 4, Curve::Linear), Err(EditError::Transition));
    assert_eq!(base.add_audio_xfade(0, 20, 0, Curve::Linear), Err(EditError::Transition));
    assert_eq!(base.add_audio_xfade(3, 20, 4, Curve::Linear), Err(EditError::NoTrack));
    assert_eq!(base.add_audio_xfade(0, 20, 21, Curve::Linear), Err(EditError::Handle));
    assert!(base.add_audio_xfade(0, 20, 20, Curve::Linear).is_ok());
    // on a video track
    let mut v = base.clone();
    let v1 = v.add_track(Kind::Video);
    v.tracks[v1].clips = v.tracks[0].clips.clone();
    assert_eq!(v.add_audio_xfade(v1, 20, 4, Curve::Linear), Err(EditError::Transition));
    // an insert before the cut moves the record with it; deleting its outgoing clip is refused by name
    let ins = tl.place(0, Clip::new(SourceId(1), 40, 50, 0), Mode::Insert).unwrap();
    assert_eq!((ins.audio_xfades[0].at, ins.audio_xfades[0].dur), (30, 8));
    assert_eq!(tl.lift(0, 0), Err(EditError::Transition));
    assert_eq!(tl.ripple_delete(0, 1), Err(EditError::Transition));
}

#[test]
fn nlexfadepower_a_bl_transition_fades_its_audio_from_and_to_silence() {
    // from black: V1 and A1 B[0,20)@10, a 5-tick dissolve from black: the audio rises from silence, one layer
    let mut fb = Timeline::new(25);
    let b = fb.add_source("B", 50);
    fb.add_track(Kind::Video);
    fb.add_track(Kind::Audio);
    for t in 0..2 {
        fb.tracks[t].clips = vec![Clip::new(b, 0, 20, 10)];
    }
    let fb = fb.add_transition_from_black(0, 10, TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(fb.crossfade_at(1, 0), Some(Crossfade { at: 10, dur: 5, curve: Curve::Linear, partner: Partner::Silence }));
    let runs = audio_runs(&fb, 0..30, &Gop).unwrap();
    assert_eq!(runs.iter().map(|r| (r.out_t, r.len, r.layers.len())).collect::<Vec<_>>(), vec![(0, 10, 0), (10, 5, 1), (15, 15, 1)]);
    assert_eq!((runs[1].layers[0].src_t, runs[1].layers[0].env, runs[2].layers[0].env), (0, [0, ENV_ONE], [ENV_ONE, ENV_ONE]));
    // the audio clip shorter than the fade is refused like NLE3b's short handle
    let mut short = fb.clone();
    short.tracks[1].clips = vec![Clip::new(b, 0, 3, 10)];
    assert_eq!(short.validate(), Err(EditError::Handle));
    // to black: V1 and A1 A[0,20)@0, a 5-tick dissolve to black: A's handle plays on in the gap, falling, continuing
    let mut tb = Timeline::new(25);
    let a = tb.add_source("A", 50);
    tb.add_track(Kind::Video);
    tb.add_track(Kind::Audio);
    for t in 0..2 {
        tb.tracks[t].clips = vec![Clip::new(a, 0, 20, 0)];
    }
    let tb = tb.add_transition_to_black(0, 20, TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(tb.fade_to_silence(1, 0), Some(Crossfade { at: 20, dur: 5, curve: Curve::Linear, partner: Partner::Silence }));
    let runs = audio_runs(&tb, 0..30, &Gop).unwrap();
    assert_eq!(runs.iter().map(|r| (r.out_t, r.len, r.layers.len())).collect::<Vec<_>>(), vec![(0, 20, 1), (20, 5, 1), (25, 5, 0)]);
    let g = runs[1].layers[0];
    assert_eq!((g.track, g.src, g.src_t, g.seek, g.env, runs[1].under(0)), (1, SourceId(0), 20, None, [ENV_ONE, 0], false));
    // the audio's own handle must hold the fade
    let mut nohandle = tb.clone();
    nohandle.tracks[1].clips = vec![Clip::new(a, 30, 50, 0)];
    assert_eq!(nohandle.validate(), Err(EditError::Handle));
    // a BL fade's audio is derived: the EDL writes as before and reads back the same timeline
    for tl in [&fb, &tb] {
        let text = edl::write(tl, "BL").unwrap();
        assert!(!text.contains("XFADE") && !text.contains(" A     D"), "{text}");
        assert_eq!(&edl::parse(&text, 25).unwrap(), tl);
    }
}

// ---- STRIATRACKGAIN (LEDGER SR864): every audio layer carries its clip's gain plus its track's (named tail block) ----

/// M3: the two Layer sites follow `Timeline::heard_cdb`: two_tracks' A1 at -300 / A2 at -602 put -300 / -602 on their
/// layers (A2's clip at -100 makes -702); the dissolve's UNDER layer (the outgoing) carries it too; the run boundaries,
/// sources, seeks and envelopes, and the video schedule, are what they were; a track at 0 dB gives byte-identical runs.
#[test]
fn striatrackgain_layers_carry_the_track_gain() {
    let tl = two_tracks();
    let base = audio_runs(&tl, 0..20, &Gop).unwrap();
    let mut g = tl.set_track_gain(0, -300).unwrap().set_track_gain(1, -602).unwrap();
    g = g.set_gain(1, 0, -100).unwrap();
    let runs = audio_runs(&g, 0..20, &Gop).unwrap();
    assert_eq!(runs.len(), base.len());
    for (r, b) in runs.iter().zip(&base) {
        assert_eq!((r.out_t, r.len, r.layers.len()), (b.out_t, b.len, b.layers.len()));
        for (l, m) in r.layers.iter().zip(&b.layers) {
            assert_eq!((l.track, l.src, l.src_t, l.seek, l.env), (m.track, m.src, m.src_t, m.seek, m.env));
            assert_eq!(l.gain_cdb, if l.track == 0 { -300 } else { -702 });
        }
    }
    assert_eq!(schedule(&g, 0..20, &Gop).unwrap(), schedule(&tl, 0..20, &Gop).unwrap());
    assert_eq!(audio_runs(&tl.set_track_gain(1, 0).unwrap(), 0..20, &Gop).unwrap(), base);
    let x = xfade().set_gain(1, 0, -200).unwrap().set_track_gain(1, -400).unwrap();
    let runs = audio_runs(&x, 0..60, &Gop).unwrap();
    let (under, inc) = (runs[1].layers[0], runs[1].layers[1]);
    assert!(runs[1].under(0) && !runs[1].under(1));
    assert_eq!((under.src, under.gain_cdb, inc.src, inc.gain_cdb), (SourceId(0), -600, SourceId(1), -400));
    assert_eq!(x.set_track_gain(1, 0).unwrap().set_gain(1, 0, 0).unwrap(), xfade());
}


// ---- STRIAPAN (LEDGER SR861): per-clip pan — the law, the layers, the edit road, the EDL line (named tail block) ----
use timeline_core::editor::EditorState;
use timeline_core::schedule::pan_q16;

/// THE law: hard left, centre (-3.01 dB each side), hard right, and the power kept at every pan.
#[test]
fn striapan_law_hard_left_centre_hard_right() {
    assert_eq!(pan_q16(-128), [ENV_ONE, 0]);
    assert_eq!(pan_q16(-127), [ENV_ONE, 0]);
    assert_eq!(pan_q16(0), [46341, 46341]);
    assert_eq!(pan_q16(127), [0, ENV_ONE]);
    let db = 20.0 * (46341.0f64 / 65536.0).log10();
    assert!((db + 3.0103).abs() < 0.001, "centre {db} dB");
    for p in -128i32..=127 {
        let [l, r] = pan_q16(p as i8).map(|w| w as u64);
        let sum = (l * l + r * r) as f64 / 65536.0;
        assert!((sum - 65536.0).abs() <= 4.0, "pan {p}: {l}^2 + {r}^2 = {sum} x 65536");
        if p > -127 {
            assert!(r >= pan_q16((p - 1) as i8)[1] as u64, "pan {p}: the right weight rises");
        }
    }
    println!("striapan law: -128 {:?} 0 {:?} 127 {:?} (centre {db:.4} dB)", pan_q16(-128), pan_q16(0), pan_q16(127));
}

/// `audio_runs` copies each clip's pan onto its layer, the crossfade's under layer the outgoing clip's.
#[test]
fn striapan_layers_carry_the_clip_pan() {
    let tl = two_tracks().set_pan(0, 0, -64).unwrap().set_pan(1, 0, 100).unwrap();
    let runs = audio_runs(&tl, 0..20, &Gop).unwrap();
    for r in &runs {
        for l in &r.layers {
            assert_eq!(l.pan_cq8, if l.track == 0 { -64 } else { 100 });
        }
    }
    assert_eq!(audio_runs(&two_tracks(), 0..20, &Gop).unwrap().iter().flat_map(|r| r.layers.iter()).filter(|l| l.pan_cq8 != 0).count(), 0);
    // pan does not break runs: the same runs as the centred timeline
    let shape = |tl: &Timeline| audio_runs(tl, 0..20, &Gop).unwrap().iter().map(|r| (r.out_t, r.len, r.layers.len())).collect::<Vec<_>>();
    assert_eq!(shape(&tl), shape(&two_tracks()));
    let x = audio_only(Curve::Linear).set_pan(0, 0, -127).unwrap().set_pan(0, 1, 127).unwrap();
    let runs = audio_runs(&x, 0..60, &Gop).unwrap();
    assert_eq!((runs[1].layers[0].src, runs[1].layers[0].pan_cq8), (SourceId(0), -127), "the under layer: the outgoing's pan");
    assert_eq!((runs[1].layers[1].src, runs[1].layers[1].pan_cq8), (SourceId(1), 127));
}

/// `set_pan` sets one clip; only the clip's address is refused; a split keeps the pan on both halves.
#[test]
fn striapan_set_pan_and_split() {
    let tl = two_tracks();
    let p = tl.set_pan(0, 0, -128).unwrap();
    assert_eq!(p.tracks[0].clips[0].pan_cq8, -128);
    assert_eq!(p.tracks[1].clips[0].pan_cq8, 0);
    assert_eq!(tl.set_pan(0, 3, 1).map(|_| ()), Err(EditError::NoClip));
    assert_eq!(tl.set_pan(9, 0, 1).map(|_| ()), Err(EditError::NoTrack));
    let s = tl.set_pan(0, 0, 40).unwrap().split(0, 4).unwrap();
    assert_eq!((s.tracks[0].clips[0].pan_cq8, s.tracks[0].clips[1].pan_cq8), (40, 40));
    assert_eq!(Clip::new(SourceId(0), 0, 1, 0).pan_cq8, 0);
}

/// The `pan <x>` word: one commit, one undo step, the same pan commits nothing, NoClip with nothing selected, a malformed
/// word is not the verb.
#[test]
fn striapan_verb_one_undo_step_and_refusals() {
    let mut st = EditorState::new(two_tracks());
    { let d = st.undo_depth(); assert_eq!(st.verb("pan 0.5"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    st.select(1, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("pan -0.5"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, -64); // round(-63.5) away from zero
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.verb("pan -0.5"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "the same pan commits nothing");
    assert_eq!(st.verb("pan 1"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, 127);
    assert_eq!(st.verb("pan -1"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, -127);
    assert_eq!(st.verb("pan 0"), Some(Ok(())));
    assert_eq!(st.timeline, two_tracks());
    assert!(st.undo());
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, -127, "one undo step per pan");
    for bad in ["pan 2", "pan -1.01", "pan x", "pan 0.5 0.5", "pan NaN", "pan inf", "pans 0.5"] {
        assert_eq!(st.verb(bad), None, "{bad}");
    }
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, -127);
}

/// The EDL: `* UNA PAN <cq8>` under a panned event only, read back exactly; refused as `Syntax` with no event above or a
/// value that is not one i8.
#[test]
fn striapan_edl_round_trip_and_refusals() {
    assert!(!edl::write(&two_tracks(), "MIX").unwrap().contains("UNA PAN"));
    let tl = two_tracks().set_gain(1, 0, -602).unwrap().set_fades(1, 0, 0, 3).unwrap().set_pan(1, 0, -64).unwrap().set_pan(0, 0, 127).unwrap();
    let text = edl::write(&tl, "MIX").unwrap();
    assert!(text.contains("00:00:00:20\n* UNA PAN 127\n002"), "{text}");
    assert!(text.contains("* UNA GAIN -602\n* UNA FADE 00:00:00:00 00:00:00:03\n* UNA PAN -64\n"), "{text}");
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!((back.tracks[0].clips[0].pan_cq8, back.tracks[1].clips[0].pan_cq8), (127, -64));
    assert_eq!(edl::write(&back, "MIX").unwrap(), text);
    let min = edl::write(&two_tracks().set_pan(0, 0, -128).unwrap(), "MIX").unwrap();
    assert_eq!(edl::parse(&min, 25).unwrap().tracks[0].clips[0].pan_cq8, -128);
    for (bad, with) in [("* UNA PAN 128", true), ("* UNA PAN x", true), ("* UNA PAN 1 2", true), ("* UNA PAN 5", false)] {
        let mut lines: Vec<&str> = text.lines().collect();
        let at = if with { lines.iter().position(|l| l.starts_with("001")).unwrap() + 1 } else { lines.iter().position(|l| l.starts_with("001")).unwrap() };
        lines.insert(at, bad);
        let t = lines.join("\n");
        assert_eq!(edl::parse(&t, 25).map(|_| ()), Err(edl::EdlError::Syntax { line: at + 1 }), "{bad}");
    }
}

// ---- STRIAPANFACE (LEDGER SR897): the face's pan words on the eighth grid, the pan tick on the body (named tail block) ----
use timeline_core::view::{self, HANDLE_W, Order, TICK, clip_colour};

/// `pan+` x8 walks the eighth grid to hard right (127), a 9th commits nothing; `pan-` steps back; bare `pan` centres; an
/// off-grid pan steps from its nearest grid point; each step is one undo step; nothing selected refuses `NoClip`.
#[test]
fn striapanface_step_words_on_the_eighth_grid() {
    let mut st = EditorState::new(two_tracks());
    for w in ["pan", "pan-", "pan+"] {
        { let d = st.undo_depth(); assert_eq!(st.verb(w), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    }
    st.select(1, 0).unwrap();
    let d0 = st.undo_depth();
    let grid = [16i8, 32, 48, 64, 79, 95, 111, 127];
    for (i, want) in grid.iter().enumerate() {
        assert_eq!(st.verb("pan+"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, *want, "step {}", i + 1);
        assert_eq!(st.undo_depth(), d0 + i + 1, "one undo step per pan word");
    }
    assert_eq!(st.verb("pan+"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[1].clips[0].pan_cq8, st.undo_depth()), (127, d0 + 8), "hard right: no commit");
    assert_eq!(st.verb("pan-"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, 111);
    assert_eq!(st.verb("pan"), Some(Ok(())));
    assert_eq!(st.timeline, two_tracks(), "bare pan centres");
    assert_eq!(st.verb("pan 0.3"), Some(Ok(()))); // 38: nearest grid point 32 (k = 2)
    assert_eq!(st.verb("pan+"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, 48);
    assert_eq!(st.verb("pan -1"), Some(Ok(())));
    assert_eq!(st.verb("pan-"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, -127, "hard left stays");
    assert_eq!(st.verb("pan+"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, -111);
    assert!(st.undo());
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, -127);
    println!("striapanface: pan+ grid {grid:?}");
}

/// The pan tick: a centred clip paints as before; a panned audio clip gains exactly the 2 x 4 px TICK mark at its pan
/// along the body's top edge; a panned VIDEO clip paints nothing new.
#[test]
fn striapanface_tick_paints_only_off_centre() {
    let (w, h) = (320u32, 160u32);
    let base = EditorState::new(two_tracks());
    let plain = view::paint(&base, w, h, Order::Rgba, None, None);
    let mut st = EditorState::new(two_tracks());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("pan"), Some(Ok(())));
    st.deselect();
    assert_eq!(view::paint(&st, w, h, Order::Rgba, None, None), plain, "pan 0 paints nothing");

    let panned = EditorState::new(two_tracks().set_pan(0, 0, 127).unwrap());
    let px = view::paint(&panned, w, h, Order::Rgba, None, None);
    let l = view::Layout::of(w, h, &panned);
    let (x0, x1, y0) = (l.x_of(0), l.x_of(20), l.row_y(0));
    let xm = (x0 + x1) / 2 + ((x1 - x0) / 2 - HANDLE_W - 1);
    let at = |x: i64, y: i64| &px[((y as usize) * w as usize + x as usize) * 4..][..4];
    assert_eq!(at(xm - 1, y0 + 2), TICK);
    assert_eq!(at(xm, y0 + 5), TICK);
    assert_eq!(at(xm + 1, y0 + 3), clip_colour(0, Kind::Audio));
    assert_eq!(at(xm, y0 + 6), clip_colour(0, Kind::Audio));
    let changed = px.chunks(4).zip(plain.chunks(4)).filter(|(a, b)| a != b).count();
    assert_eq!(changed, 8, "only the tick's 2 x 4 pixels");

    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    let v0 = view::paint(&EditorState::new(tl.clone()), w, h, Order::Rgba, None, None);
    let v1 = view::paint(&EditorState::new(tl.set_pan(0, 0, -100).unwrap()), w, h, Order::Rgba, None, None);
    assert_eq!(v0, v1, "no tick on a video clip");
    println!("striapanface: tick at x {xm}, y {}..{}", y0 + 2, y0 + 6);
}

// ---- STRIAPANMORE (LEDGER SR959): the pan on the whole selection set (named tail block) ----

/// A set of two audio clips takes `pan <x>` on both in ONE undo step; the same pan again commits nothing; `pan+` steps from
/// the primary's pan and the whole set takes it; undo restores both; a one-clip selection still pans one clip.
#[test]
fn striapanmore_set_pans_every_clip_in_one_step() {
    let mut st = EditorState::new(two_tracks());
    st.select(0, 0).unwrap();
    st.select_add(1, 0).unwrap();
    let d0 = st.undo_depth();
    let pans = |st: &EditorState| (st.timeline.tracks[0].clips[0].pan_cq8, st.timeline.tracks[1].clips[0].pan_cq8);
    assert_eq!(st.verb("pan 0.5"), Some(Ok(())));
    assert_eq!((pans(&st), st.undo_depth()), ((64, 64), d0 + 1));
    assert_eq!(st.verb("pan 0.5"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "the same pan on the whole set commits nothing");
    assert_eq!(st.verb("pan+"), Some(Ok(())));
    assert_eq!((pans(&st), st.undo_depth()), ((79, 79), d0 + 2));
    assert!(st.undo());
    assert_eq!(pans(&st), (64, 64), "one undo step for the whole set");
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("pan -1"), Some(Ok(())));
    assert_eq!(pans(&st), (64, -127), "a set of one: only the selected clip");
    println!("striapanmore: set pan 0.5 -> {:?}", pans(&st));
}

// ---- STRIAPANNEXT (LEDGER SR994): the pan drag on the pan tick's strip (named tail block) ----

/// A press on the selected audio clip's top `PAN_GRIP_H` px between its handles begins a `Pan` drag; half the swing right reads
/// 64 (previewed by `shown`, committed ONCE by `finish` through the one pan road); a far drag clamps at -127; the row's middle
/// still moves, shift / slip at the grip do not pan, and a video clip's top is no grip.
#[test]
fn striapannext_pan_drag_on_the_grip() {
    use timeline_core::view::{Drag, DragKind, Layout, PAN_GRIP_H, pan_half};
    let (w, h) = (320u32, 160u32);
    let mut st = EditorState::new(two_tracks());
    st.select(0, 0).unwrap();
    let l = Layout::of(w, h, &st);
    let (x0, x1, y0) = (l.x_of(0), l.x_of(20), l.row_y(0));
    let half = pan_half(x0, x1).max(1) as f64;
    let (x, y) = ((x0 + x1) as f64 / 2.0, y0 as f64 + 2.0);
    assert!(y < (y0 + PAN_GRIP_H) as f64);
    let d0 = st.undo_depth();
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    assert_eq!((d.kind, d.track, d.idx), (DragKind::Pan, 0, 0));
    d.update(&st, x + half / 2.0, y + 9.0);
    assert_eq!((d.delta, d.guide, d.to_track), (64, None, 0));
    assert!(d.moved());
    assert_eq!(d.shown(&st).map(|s| s.timeline.tracks[0].clips[0].pan_cq8), Some(64), "the preview pans");
    assert_eq!(st.timeline.tracks[0].clips[0].pan_cq8, 0, "the timeline is untouched until the release");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!((st.timeline.tracks[0].clips[0].pan_cq8, st.undo_depth()), (64, d0 + 1));

    let mut far = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    far.update(&st, x - 4.0 * half, y);
    assert_eq!(far.delta, -127 - 64, "clamped at hard left");
    assert_eq!(far.finish(&mut st), Ok(()));
    assert_eq!((st.timeline.tracks[0].clips[0].pan_cq8, st.undo_depth()), (-127, d0 + 2));

    let mid = y0 as f64 + 20.0;
    assert_eq!(Drag::begin_with(&mut st, l, x, mid, false, false, false).map(|d| d.kind), Some(DragKind::Move));
    st.select(0, 0).unwrap();
    assert_ne!(Drag::begin_with(&mut st, l, x, y, true, false, false).map(|d| d.kind), Some(DragKind::Pan), "shift adds, not pans");
    st.select(0, 0).unwrap();
    assert_eq!(Drag::begin_with(&mut st, l, x, y, false, false, true).map(|d| d.kind), Some(DragKind::Slip), "slip at the grip slips");

    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    let mut vs = EditorState::new(tl);
    vs.select(0, 0).unwrap();
    let vl = Layout::of(w, h, &vs);
    let vy = vl.row_y(0) as f64 + 2.0;
    assert_eq!(Drag::begin_with(&mut vs, vl, x, vy, false, false, false).map(|d| d.kind), Some(DragKind::Move), "no grip on a video clip");
    println!("striapannext: grip drag +{} px -> pan 64, far left -> -127", half / 2.0);
}
// ---- STRIAKPAN (LEDGER SR9015): the per-channel pan factor both faces apply (named tail block) ----

/// The lifted rule: on two channels the constant-power law over its centre (centre unity, hard side +3.01 dB, the other
/// silent); one channel or more than two: unity for every pan.
#[test]
fn striakpan_pan_mix_q16_is_the_compensated_law() {
    use timeline_core::schedule::pan_mix_q16;
    assert_eq!(pan_mix_q16(0, 2), [65536, 65536]);
    assert_eq!(pan_mix_q16(127, 2), [0, 92681]);
    assert_eq!(pan_mix_q16(-128, 2), [92681, 0]);
    assert_eq!(pan_mix_q16(-127, 2), [92681, 0]);
    let c = pan_q16(0)[0] as i64;
    assert_eq!(c, 46341);
    let w = pan_q16(-64);
    assert_eq!(pan_mix_q16(-64, 2), [w[0] as i64 * 65536 / c, w[1] as i64 * 65536 / c]);
    for p in [-128i8, -64, -1, 0, 1, 64, 127] {
        assert_eq!(pan_mix_q16(p, 1), [65536, 65536], "mono ignores pan");
        assert_eq!(pan_mix_q16(p, 6), [65536, 65536], "surround ignores pan");
    }
    println!("striakpan: hard right {:?}, -64 {:?}", pan_mix_q16(127, 2), pan_mix_q16(-64, 2));
}

// ---- STRIAPANAUTOMATION (LEDGER SR9050): pan points on source ticks, the run split, the words and the EDL line (named tail block) ----
use timeline_core::{PAN_KEYS_MAX, PanKeys};

/// `PanKeys`: points stay sorted, a point at the same tick is replaced, the ninth is refused, `without` clears one and zeroes
/// the freed slot; `at` holds flat outside the points and is linear and rounded half away from zero between them.
#[test]
fn striapanautomation_pan_keys_at_with_without() {
    assert_eq!(PanKeys::EMPTY.at(5), None);
    let k = PanKeys::EMPTY.with(3, 10).unwrap().with(0, 0).unwrap();
    assert_eq!(k.points().to_vec(), vec![(0i64, 0i8), (3, 10)]);
    assert_eq!([k.at(-4), k.at(0), k.at(1), k.at(2), k.at(3), k.at(99)], [Some(0), Some(0), Some(3), Some(7), Some(10), Some(10)]);
    let m = PanKeys::EMPTY.with(0, 0).unwrap().with(3, -10).unwrap();
    assert_eq!((m.at(1), m.at(2)), (Some(-3), Some(-7)));
    let h = PanKeys::EMPTY.with(0, 0).unwrap().with(2, 1).unwrap();
    assert_eq!(h.at(1), Some(1), "half rounds away from zero");
    let h = PanKeys::EMPTY.with(0, 0).unwrap().with(2, -1).unwrap();
    assert_eq!(h.at(1), Some(-1));
    assert_eq!(k.with(3, -5).unwrap().points().to_vec(), vec![(0i64, 0i8), (3, -5)], "the same tick is replaced");
    let mut full = PanKeys::EMPTY;
    for i in 0..PAN_KEYS_MAX as i64 {
        full = full.with(10 - i, i as i8).unwrap();
    }
    assert_eq!(full.n as usize, PAN_KEYS_MAX);
    assert!(full.points().windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(full.with(99, 1), None, "full");
    assert_eq!(full.with(10, 1).map(|f| f.n as usize), Some(PAN_KEYS_MAX), "a replace fits when full");
    assert_eq!(k.without(3).unwrap(), PanKeys::EMPTY.with(0, 0).unwrap(), "the freed slot is zero again");
    assert_eq!(k.without(1), None);
    println!("striapanautomation keys: {:?} at 1,2 = {:?},{:?}", k.points(), k.at(1), k.at(2));
}

/// `audio_runs`: a clip with points splits its runs wherever its pan changes and each layer carries the pan at both edges;
/// a flat stretch is one run; no points anywhere gives the unautomated runs with `pan_to == pan_cq8`; a split carries the
/// curve to both halves.
#[test]
fn striapanautomation_runs_split_at_the_pan_and_carry_both_edges() {
    let plain = audio_runs(&two_tracks(), 0..20, &Gop).unwrap();
    assert!(plain.iter().flat_map(|r| r.layers.iter()).all(|l| l.pan_to == l.pan_cq8));
    let tl = two_tracks().set_pan_key(0, 0, 0, -127).unwrap().set_pan_key(0, 0, 10, 127).unwrap();
    let c = tl.tracks[0].clips[0];
    assert_eq!([c.pan_at(0), c.pan_at(3), c.pan_at(5), c.pan_at(10), c.pan_at(19)], [-127, -51, 0, 127, 127]);
    let runs = audio_runs(&tl, 0..20, &Gop).unwrap();
    for r in &runs {
        let l = r.layers.iter().find(|l| l.track == 0).unwrap();
        assert_eq!((l.pan_cq8, l.pan_to), (c.pan_at(r.out_t), c.pan_at(r.out_t + r.len)), "run at {}", r.out_t);
        if r.out_t < 10 {
            assert_eq!(r.len, 1, "the ramp breaks every tick its pan changes");
        }
        let b = r.layers.iter().find(|l| l.track == 1);
        assert!(b.is_none_or(|b| (b.pan_cq8, b.pan_to) == (0, 0)), "a clip without points keeps its static pan");
    }
    assert_eq!(runs.iter().find(|r| r.out_t == 10).map(|r| r.len), Some(5), "flat 10..15 is one run");
    let s = tl.split(0, 4).unwrap();
    for t in 0..20 {
        let h = &s.tracks[0].clips[if t < 4 { 0 } else { 1 }];
        assert_eq!(h.pan_at(t), c.pan_at(t), "tick {t}");
    }
    assert_eq!(tl.set_pan_key(0, 3, 0, 1).map(|_| ()), Err(EditError::NoClip));
    assert_eq!(tl.clear_pan_key(0, 0, 4).map(|_| ()), Err(EditError::PanKey));
    println!("striapanautomation runs: {} (unautomated {})", runs.len(), plain.len());
}

/// `pan-key` / `pan-key <x>` / `pan-unkey`: a point at the playhead's source tick, one undo step each, the same value commits
/// nothing; refused `NoClip` with nothing selected or the playhead off the clip, `PanKey` full or nothing to clear; malformed
/// words are not the verb.
#[test]
fn striapanautomation_words_one_undo_step_and_refusals() {
    let mut st = EditorState::new(two_tracks());
    { let d = st.undo_depth(); assert_eq!(st.verb("pan-key"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    st.select(1, 0).unwrap();
    st.seek(2);
    assert_eq!(st.verb("pan-key"), Some(Err(EditError::NoClip)), "the playhead is off the clip");
    st.seek(7);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("pan-key"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(2i64, 0i8)], "src_in 0 + (7 - at 5)");
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.verb("pan-key"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "the same point commits nothing");
    assert_eq!(st.verb("pan-key -0.5"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(2i64, -64i8)]);
    assert_eq!(st.verb("pan-unkey"), Some(Ok(())));
    assert_eq!(st.timeline, two_tracks());
    assert_eq!(st.verb("pan-unkey"), Some(Err(EditError::PanKey)));
    assert!(st.undo());
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(2i64, -64i8)], "one undo step per word");
    for t in 5..5 + PAN_KEYS_MAX as i64 {
        st.seek(t);
        assert_eq!(st.verb("pan-key 1"), Some(Ok(())));
    }
    st.seek(14);
    assert_eq!(st.verb("pan-key 1"), Some(Err(EditError::PanKey)), "full");
    for bad in ["pan-key 2", "pan-key x", "pan-keyx", "pan-key 0.5 1", "pan-unkey 1", "pan-keys"] {
        assert_eq!(st.verb(bad), None, "{bad}");
    }
}

/// The EDL: `* UNA PANKEYS <tc>=<cq8> ...` under an automated event only, after `* UNA PAN`, read back exactly; refused as
/// `Syntax` with no event above, a token not `<tc>=<i8>`, ticks not rising, or more than eight points.
#[test]
fn striapanautomation_edl_round_trip_and_refusals() {
    assert!(!edl::write(&two_tracks(), "MIX").unwrap().contains("PANKEYS"));
    let tl = two_tracks().set_pan(1, 0, 20).unwrap().set_pan_key(1, 0, 0, -127).unwrap().set_pan_key(1, 0, 8, 127).unwrap();
    let text = edl::write(&tl, "MIX").unwrap();
    assert!(text.contains("* UNA PAN 20\n* UNA PANKEYS 00:00:00:00=-127 00:00:00:08=127\n"), "{text}");
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!(back.tracks[1].clips[0], tl.tracks[1].clips[0]);
    assert_eq!(edl::write(&back, "MIX").unwrap(), text);
    let nine: Vec<String> = (0..9).map(|i| format!("00:00:00:{i:02}=1")).collect();
    let nine = format!("* UNA PANKEYS {}", nine.join(" "));
    for (bad, with) in [
        ("* UNA PANKEYS 00:00:00:01", true),
        ("* UNA PANKEYS 00:00:00:02=1 00:00:00:01=2", true),
        ("* UNA PANKEYS 00:00:00:01=1 00:00:00:01=2", true),
        ("* UNA PANKEYS 00:00:00:01=128", true),
        (nine.as_str(), true),
        ("* UNA PANKEYS 00:00:00:01=5", false),
    ] {
        let mut lines: Vec<&str> = text.lines().collect();
        let at = if with { lines.iter().position(|l| l.starts_with("001")).unwrap() + 1 } else { lines.iter().position(|l| l.starts_with("001")).unwrap() };
        lines.insert(at, bad);
        let t = lines.join("\n");
        assert_eq!(edl::parse(&t, 25).map(|_| ()), Err(edl::EdlError::Syntax { line: at + 1 }), "{bad}");
    }
}

// ---- STRIAPANAUTOWRITE (LEDGER SR9084): a keyed clip's pan words / drag write the point, the curve, the under split (named tail block) ----
use timeline_core::view::{PAN_INK, pan_curve_y};

/// A1 / A2 of `two_tracks` with A2's clip keyed hard left at its source tick 0 and hard right at 8 (timeline ticks 5 / 13).
fn keyed() -> Timeline {
    two_tracks().set_pan_key(1, 0, 0, -127).unwrap().set_pan_key(1, 0, 8, 127).unwrap()
}

/// On a keyed clip every pan word writes the point at the playhead's source tick (one undo step each), stepping from the pan
/// shown there; the shown pan unchanged commits nothing; the static pan is untouched; off the clip `NoClip`; an unkeyed clip
/// keeps the static road.
#[test]
fn striapanautowrite_pan_words_write_the_point_at_the_playhead() {
    let mut st = EditorState::new(keyed());
    st.select(1, 0).unwrap();
    st.seek(9);
    let pts = |st: &EditorState| st.timeline.tracks[1].clips[0].pan_keys.points().to_vec();
    assert_eq!(st.timeline.tracks[1].clips[0].pan_at(9), 0);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("pan"), Some(Ok(())));
    assert_eq!((pts(&st).len(), st.undo_depth()), (2, d0), "shown centre already: no commit");
    assert_eq!(st.verb("pan 0.5"), Some(Ok(())));
    assert_eq!((pts(&st), st.undo_depth()), (vec![(0i64, -127i8), (4, 64), (8, 127)], d0 + 1));
    assert_eq!(st.verb("pan+"), Some(Ok(())));
    assert_eq!((pts(&st)[1], st.undo_depth()), ((4i64, 79i8), d0 + 2), "the step starts from the shown pan");
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, 0, "the static pan is untouched");
    assert!(st.undo());
    assert_eq!(pts(&st)[1], (4, 64));
    st.seek(2);
    assert_eq!(st.verb("pan 0.5"), Some(Err(EditError::NoClip)), "the playhead is off the keyed clip");
    st.select(0, 0).unwrap();
    st.seek(3);
    assert_eq!(st.verb("pan 0.5"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[0].pan_cq8, st.timeline.tracks[0].clips[0].pan_keys.n), (64, 0), "unkeyed: the static pan");
    println!("striapanautowrite words: {:?}", pts(&st));
}

/// The grip drag on a keyed clip starts at the pan shown at the playhead, previews the point and commits it once.
#[test]
fn striapanautowrite_pan_drag_writes_the_point() {
    use timeline_core::view::{Drag, DragKind, Layout, pan_half};
    let mut st = EditorState::new(keyed());
    st.select(1, 0).unwrap();
    st.seek(9);
    let l = Layout::of(320, 160, &st);
    let (x0, x1, y0) = (l.x_of(5), l.x_of(15), l.row_y(1));
    let half = pan_half(x0, x1).max(1) as f64;
    let (x, y) = ((x0 + x1) as f64 / 2.0, y0 as f64 + 2.0);
    let d0 = st.undo_depth();
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    assert_eq!(d.kind, DragKind::Pan);
    d.update(&st, x + half / 2.0, y);
    assert_eq!(d.delta, 64, "from the shown pan 0");
    let shown = d.shown(&st).expect("a preview");
    assert_eq!(shown.timeline.tracks[1].clips[0].pan_at(9), 64, "the preview writes the point");
    assert_eq!(d.finish(&mut st), Ok(()));
    let c = st.timeline.tracks[1].clips[0];
    assert_eq!((c.pan_keys.points().to_vec(), c.pan_cq8, st.undo_depth()), (vec![(0i64, -127i8), (4, 64), (8, 127)], 0, d0 + 1));
}

/// A linear crossfade out of a keyed clip: the under layer's runs break wherever the outgoing clip's pan changes and carry
/// its curve at both edges; without points the crossfade is one run as before.
#[test]
fn striapanautowrite_under_layer_splits_at_its_pan() {
    let plain = audio_runs(&audio_only(Curve::Linear), 0..60, &Gop).unwrap();
    assert_eq!(plain.iter().map(|r| (r.out_t, r.len)).collect::<Vec<_>>(), vec![(0, 20), (20, 8), (28, 32)]);
    let tl = audio_only(Curve::Linear).set_pan_key(0, 0, 30, -127).unwrap().set_pan_key(0, 0, 38, 127).unwrap();
    let o = tl.tracks[0].clips[0];
    let runs = audio_runs(&tl, 0..60, &Gop).unwrap();
    for r in runs.iter().filter(|r| (20..28).contains(&r.out_t)) {
        assert_eq!(r.len, 1, "run at {}", r.out_t);
        let u = r.layers[0];
        assert_eq!((u.src, u.pan_cq8, u.pan_to), (SourceId(0), o.pan_at(r.out_t), o.pan_at(r.out_t + 1)), "run at {}", r.out_t);
    }
    assert_eq!(runs.iter().filter(|r| (20..28).contains(&r.out_t)).count(), 8);
    assert_eq!(runs.first().map(|r| (r.out_t, r.len)), Some((0, 20)), "the held pan before the crossfade is one run");
    println!("striapanautowrite under: {} runs (unkeyed {})", runs.len(), plain.len());
}

/// The pan curve paints only on the SELECTED keyed audio clip: a keyed clip unselected paints exactly as unkeyed; selected,
/// the curve's ink sits at the shown pan's y and a point's plus mark at its tick.
#[test]
fn striapanautowrite_curve_paints_on_the_selected_keyed_clip() {
    let (w, h) = (320u32, 160u32);
    assert_eq!(view::paint(&EditorState::new(keyed()), w, h, Order::Rgba, None, None), view::paint(&EditorState::new(two_tracks()), w, h, Order::Rgba, None, None), "unselected: nothing new");
    let mut plain = EditorState::new(two_tracks());
    plain.select(1, 0).unwrap();
    let mut st = EditorState::new(keyed());
    st.select(1, 0).unwrap();
    let (a, px) = (view::paint(&plain, w, h, Order::Rgba, None, None), view::paint(&st, w, h, Order::Rgba, None, None));
    assert_ne!(a, px);
    let l = view::Layout::of(w, h, &st);
    let at = |x: i64, y: i64| &px[((y as usize) * w as usize + x as usize) * 4..][..4];
    let (x, y) = (l.x_of(9) + 3, pan_curve_y(&l, 1, 0));
    assert_eq!((at(x, y), at(x, y + 1)), (&PAN_INK[..], &PAN_INK[..]), "the curve at tick 9 (pan 0)");
    let (xp, yp) = (l.x_of(13), pan_curve_y(&l, 1, 127));
    assert_eq!((at(xp, yp + 2), at(xp + 2, yp)), (&PAN_INK[..], &PAN_INK[..]), "the plus at the hard-right point");
    assert!(pan_curve_y(&l, 1, -127) < pan_curve_y(&l, 1, 127), "hard left up");
}

// ---- STRIAPANDRAGPT (LEDGER SR9112): drag a pan point; the set road writes keyed points (named tail block) ----

/// A press on the hard-right point's plus mark of the selected keyed clip begins a `PanPoint` drag; two ticks left and 7 px
/// up move it to source tick 6 at pan 63 (previewed by `shown`, committed ONCE); the other point is untouched.
#[test]
fn striapandragpt_point_drag_moves_tick_and_pan() {
    use timeline_core::view::{Drag, DragKind, Layout, pan_curve_y};
    let mut st = EditorState::new(keyed());
    st.select(1, 0).unwrap();
    let l = Layout::of(320, 160, &st);
    let (x, y) = (l.x_of(13) as f64, pan_curve_y(&l, 1, 127) as f64);
    let d0 = st.undo_depth();
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    assert_eq!((d.kind, d.track, d.idx), (DragKind::PanPoint, 1, 0));
    d.update(&st, l.x_of(11) as f64, y - 7.0);
    assert_eq!(d.delta, -2);
    assert!(d.moved());
    let shown = d.shown(&st).expect("a preview");
    assert_eq!(shown.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(0i64, -127i8), (6, 63)]);
    assert_eq!(st.undo_depth(), d0, "the preview commits nothing");
    assert_eq!(d.finish(&mut st), Ok(()));
    let c = st.timeline.tracks[1].clips[0];
    assert_eq!((c.pan_keys.points().to_vec(), c.pan_cq8, st.undo_depth()), (vec![(0i64, -127i8), (6, 63)], 0, d0 + 1));
    assert!(st.undo());
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(0i64, -127i8), (8, 127)]);
    println!("striapandragpt drag: (8, 127) -> (6, 63)");
}

/// A point drag clamps: it never crosses or lands on its neighbour, stays inside the source window and the pan range; a
/// y-only move counts as moved; shift / slip at the point do not grab it; an unselected or unkeyed clip has no point grip.
#[test]
fn striapandragpt_point_drag_clamps_at_neighbours_and_source() {
    use timeline_core::view::{Drag, DragKind, Layout, pan_curve_y};
    let mut st = EditorState::new(keyed());
    st.select(1, 0).unwrap();
    let l = Layout::of(320, 160, &st);
    let (x, y) = (l.x_of(5) as f64, pan_curve_y(&l, 1, -127) as f64);
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    assert_eq!(d.kind, DragKind::PanPoint);
    d.update(&st, l.x_of(14) as f64, y - 40.0);
    assert_eq!(d.delta, 7, "stops one tick before the next point");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(7i64, -127i8), (8, 127)]);
    let (x, y) = (l.x_of(13) as f64, pan_curve_y(&l, 1, 127) as f64);
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    d.update(&st, x + 20.0 * l.zoom as f64, y + 40.0);
    assert_eq!(d.delta, 1, "stops at the source window's last tick");
    let mut e = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    e.update(&st, x, y - 2.0);
    assert!(e.moved() && e.delta == 0, "a y-only move is a move");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(7i64, -127i8), (9, 127)]);
    let (x, y) = (l.x_of(14) as f64, pan_curve_y(&l, 1, 127) as f64);
    assert_ne!(Drag::begin_with(&mut st, l, x, y, true, false, false).map(|d| d.kind), Some(DragKind::PanPoint));
    assert_ne!(Drag::begin_with(&mut st, l, x, y, false, false, true).map(|d| d.kind), Some(DragKind::PanPoint));
    let mut plain = EditorState::new(two_tracks());
    plain.select(1, 0).unwrap();
    assert_ne!(Drag::begin_with(&mut plain, l, x, y, false, false, false).map(|d| d.kind), Some(DragKind::PanPoint), "unkeyed");
}

/// `move_pan_key`: no point at `s0` and a point already at `s1` refuse `PanKey`; outside the source window `OutOfSource`;
/// the point unchanged commits nothing; nothing selected `NoClip`.
#[test]
fn striapandragpt_move_pan_key_refusals_and_no_commit() {
    let mut st = EditorState::new(keyed());
    assert_eq!(st.move_pan_key(0, 1, 0), Err(EditError::NoClip));
    st.select(1, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.move_pan_key(3, 4, 0), Err(EditError::PanKey));
    assert_eq!(st.move_pan_key(0, 8, 0), Err(EditError::PanKey));
    assert_eq!(st.move_pan_key(0, 10, 0), Err(EditError::OutOfSource));
    assert_eq!(st.move_pan_key(0, -1, 0), Err(EditError::OutOfSource));
    assert_eq!(st.move_pan_key(8, 8, 127), Ok(()));
    assert_eq!(st.undo_depth(), d0, "refusals and the unchanged point commit nothing");
    assert_eq!(st.move_pan_key(8, 8, 100), Ok(()));
    assert_eq!((st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), st.undo_depth()), (vec![(0i64, -127i8), (8, 100)], d0 + 1));
}

/// A set of a keyed and an unkeyed audio clip: `pan <x>` writes the point at the playhead on the keyed one and the static pan
/// on the other, in ONE undo step; a keyed clip off the playhead is left alone; a set of keyed clips all off the playhead
/// commits nothing and is Ok.
#[test]
fn striapandragpt_set_writes_points_at_the_playhead() {
    let mut st = EditorState::new(keyed());
    st.select(0, 0).unwrap();
    st.select_add(1, 0).unwrap();
    st.seek(9);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("pan 0.5"), Some(Ok(())));
    let (a, b) = (st.timeline.tracks[0].clips[0], st.timeline.tracks[1].clips[0]);
    assert_eq!((a.pan_cq8, a.pan_keys.n, b.pan_cq8, b.pan_keys.points().to_vec(), st.undo_depth()), (64, 0, 0, vec![(0i64, -127i8), (4, 64), (8, 127)], d0 + 1));
    st.seek(2);
    assert_eq!(st.verb("pan -1"), Some(Ok(())));
    let (a, b) = (st.timeline.tracks[0].clips[0], st.timeline.tracks[1].clips[0]);
    assert_eq!((a.pan_cq8, b.pan_keys.n, b.pan_cq8, st.undo_depth()), (-127, 3, 0, d0 + 2), "the keyed clip off the playhead is left alone");
    let mut both = EditorState::new(keyed().set_pan_key(0, 0, 0, 0).unwrap());
    both.select(0, 0).unwrap();
    both.select_add(1, 0).unwrap();
    both.seek(30);
    let tl = both.timeline.clone();
    assert_eq!(both.verb("pan 0.5"), Some(Ok(())));
    assert_eq!((both.timeline == tl, both.undo_depth()), (true, 0));
    println!("striapandragpt set: keyed {:?}", st.timeline.tracks[1].clips[0].pan_keys.points());
}

// ---- STRIAKPANPOINT (LEDGER SR9134): the pan factor at both edges of a run (named tail block) ----

/// `pan_edges_q16`: a keyed run's layer gives `pan_mix_q16` at its first tick and at its end edge, distinct while the pan
/// moves; an unkeyed layer's two edges are equal (the kernel's static `snd_pan` road); a mono bus is unity at both.
#[test]
fn striakpanpoint_pan_edges_q16_reads_both_edges() {
    use timeline_core::schedule::{pan_edges_q16, pan_mix_q16};
    let tl = two_tracks().set_pan_key(0, 0, 0, -127).unwrap().set_pan_key(0, 0, 10, 127).unwrap();
    let runs = audio_runs(&tl, 0..20, &Gop).unwrap();
    let mut moving = 0;
    for r in &runs {
        let l = r.layers.iter().find(|l| l.track == 0).unwrap();
        let e = pan_edges_q16(l, 2);
        assert_eq!(e, [pan_mix_q16(l.pan_cq8, 2), pan_mix_q16(l.pan_to, 2)], "run at {}", r.out_t);
        if r.out_t < 10 {
            assert_ne!(e[0], e[1], "the pan moves across run {}", r.out_t);
            moving += 1;
        }
        assert_eq!(pan_edges_q16(l, 1), [[65536; 2]; 2], "mono: unity at both edges");
        if let Some(b) = r.layers.iter().find(|l| l.track == 1) {
            let eb = pan_edges_q16(b, 2);
            assert_eq!((eb[0], eb[1]), ([65536; 2], [65536; 2]), "an unkeyed centred clip: equal unity edges");
        }
    }
    assert_eq!(moving, 10, "one moving run per tick of the ramp");
    let flat = two_tracks().set_pan(0, 0, 64).unwrap();
    for r in &audio_runs(&flat, 0..20, &Gop).unwrap() {
        let l = r.layers.iter().find(|l| l.track == 0).unwrap();
        assert_eq!(pan_edges_q16(l, 2), [pan_mix_q16(64, 2); 2], "a static pan: equal edges");
    }
    println!("striakpanpoint: run 0 edges {:?}", pan_edges_q16(runs[0].layers.iter().find(|l| l.track == 0).unwrap(), 2));
}

// ---- STRIAPANSET (LEDGER SR9158): the side words and a percent set a pan point; the pan's headroom (named tail block) ----

/// `pan-key C` / `L` / `R` / `L <p>` / `R <p>` / `<n>%` set the point at the playhead's source tick to the reading's value
/// (`round(p * 127 / 100)`), one undo step each, the same value commits nothing; malformed side words are not the verb, a
/// bare integer stays the decimal's; `pan L 50` takes the same rule for the static pan.
#[test]
fn striapanset_pan_key_side_words_set_the_point() {
    let mut st = EditorState::new(two_tracks());
    st.select(1, 0).unwrap();
    st.seek(7);
    let pts = |st: &EditorState| st.timeline.tracks[1].clips[0].pan_keys.points().to_vec();
    for (w, p) in [("pan-key L", -127i8), ("pan-key R", 127), ("pan-key C", 0), ("pan-key L 50", -64), ("pan-key R 25", 32), ("pan-key -50%", -64), ("pan-key 100%", 127), ("pan-key r 100", 127), ("pan-key l 0", 0), ("pan-key 0%", 0)] {
        let d0 = st.undo_depth();
        let had = pts(&st);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(pts(&st), vec![(2i64, p)], "{w}");
        assert_eq!(st.undo_depth(), d0 + usize::from(had != vec![(2i64, p)]), "{w}: one undo step, none for the same value");
    }
    let d0 = st.undo_depth();
    assert_eq!(st.verb("pan-key 0%"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0, "the same point commits nothing");
    for bad in ["pan-key L 101", "pan-key X", "pan-key 101%", "pan-key -101%", "pan-key L 50 1", "pan-key L -5", "pan-key C 5", "pan-key 50", "pan-key L 0.5", "pan-key %"] {
        assert_eq!(st.verb(bad), None, "{bad}");
    }
    let mut st = EditorState::new(two_tracks());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("pan L 50"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, -64);
    assert_eq!(st.verb("pan 25%"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_cq8, 32);
    println!("striapanset: pan-key L 50 -> -64, R 25 -> 32, -50% -> -64");
}

/// `pan_headroom_q16`: factors at most unity come back unchanged with 65536 (centre, mono, a quiet side); a pair above
/// unity is divided by its peak, which comes back as the gain, and factor x peak is the original to rounding.
#[test]
fn striapanset_pan_headroom_q16_keeps_the_product() {
    use timeline_core::schedule::{pan_headroom_q16, pan_mix_q16};
    assert_eq!(pan_headroom_q16([[65536; 2]; 2]), ([[65536; 2]; 2], 65536), "centre / mono: untouched");
    assert_eq!(pan_headroom_q16([[0, 40000], [30000, 65536]]), ([[0, 40000], [30000, 65536]], 65536));
    let hr = pan_mix_q16(127, 2);
    assert_eq!(pan_headroom_q16([hr, hr]), ([[0, 65536], [0, 65536]], 92681), "hard right");
    for a in [-128i8, -100, -64, -1, 0, 1, 32, 64, 100, 127] {
        for b in [-128i8, -64, 0, 64, 127] {
            let e = [pan_mix_q16(a, 2), pan_mix_q16(b, 2)];
            let (f, m) = pan_headroom_q16(e);
            assert!(m >= 65536);
            for k in 0..2 {
                for c in 0..2 {
                    assert!(f[k][c] <= 65536 && f[k][c] >= 0, "{a} {b}: {f:?}");
                    assert!((f[k][c] * m >> 16) - e[k][c] <= 0 && e[k][c] - (f[k][c] * m >> 16) <= 2, "{a} {b}: {f:?} x {m} vs {e:?}");
                }
            }
        }
    }
    println!("striapanset: hard right {:?}", pan_headroom_q16([hr, hr]));
}

// ---- STRIAPANKEYNOTE (LEDGER SR9177): the pan note read from the editor, typed back through the one value rule (named tail block) ----

/// `EditorState::pan_note` reads the selected clip's pan at the playhead with its point count (`pan: L 50 keys 1` after
/// `pan-key L 50`), `pan: centre` with nothing selected; every reading's value (the text after `pan: `, `centre`
/// included) typed back as `pan <value>` reads the same; `pan_note_word` names the five note words and nothing else.
#[test]
fn striapankeynote_pan_note_reads_and_types_back() {
    use timeline_core::editor::{pan_line, pan_note_word};
    let mut st = EditorState::new(two_tracks());
    assert_eq!(st.pan_note(), "pan: centre", "nothing selected");
    st.select(1, 0).unwrap();
    st.seek(7);
    assert_eq!(st.pan_note(), "pan: centre");
    assert_eq!(st.verb("pan-key L 50"), Some(Ok(())));
    assert_eq!(st.pan_note(), "pan: L 50 keys 1");
    for cq8 in -127i8..=127 {
        let mut st = EditorState::new(two_tracks());
        st.select(1, 0).unwrap();
        let line = pan_line(cq8);
        let value = line.strip_prefix("pan: ").unwrap();
        assert_eq!(st.verb(&format!("pan {value}")), Some(Ok(())), "{line}");
        assert_eq!(pan_line(st.timeline.tracks[1].clips[0].pan_cq8), line, "{cq8}");
        assert_eq!(st.pan_note(), line, "{cq8}");
    }
    for w in ["pan-", "pan", "pan+", "pan-key", "pan-key L 50", "pan-key -0.5", "pan-unkey"] {
        assert!(pan_note_word(w), "{w}");
    }
    for w in ["pan 0.5", "pan L 50", "pan-key x", "pan-keys", "pan-unkey 1", "split"] {
        assert!(!pan_note_word(w), "{w}");
    }
    println!("striapankeynote: pan-key L 50 -> {:?}; -127..=127 type back", st.pan_note());
}

// ---- STRIAKPANKEYS (LEDGER SR9189): the winner rule the kernel Player aims its pan keys through (named tail block) ----

/// `schedule::top` (public for the kernel Player's pan keys) with `Kind::Audio` is the clip on the highest-numbered audio
/// track at the tick (what the mix hears on top), never the video track's; `None` in a gap.
#[test]
fn striakpankeys_top_audio_is_the_heard_clip() {
    use timeline_core::schedule::top;
    let mut tl = two_tracks();
    let v = tl.add_track(Kind::Video);
    let s = tl.tracks[0].clips[0].src;
    tl.tracks[v].clips = vec![Clip::new(s, 0, 40, 0)];
    assert_eq!(top(&tl, Kind::Audio, 7), Some((1, 0)), "A2 over A1");
    assert_eq!(top(&tl, Kind::Audio, 2), Some((0, 0)), "only A1");
    assert_eq!(top(&tl, Kind::Audio, 30), None, "a gap on the audio tracks");
    assert_eq!(top(&tl, Kind::Video, 30), Some((v, 0)));
    println!("striakpankeys: top audio at 7 = (1, 0), at 30 = None");
}
// ---- STRIAPANRATE (LEDGER SR10008): pan points on the clip's own clock (named tail block) ----

/// A 0..20 at 0 on A1 (unkeyed); B = source B's 0..10 at tick 10 on A2 at `rate_q16`, reversed when `rev`, with pan points
/// (0, -90) and (8, 70): the curve is `-90 + 20 s` on source ticks 0..8, held 70 after.
fn striapanrate_b(rate_q16: u32, rev: bool) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Audio);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    tl.tracks[1].clips = vec![Clip::new(b, 0, 10, 10).at_rate(rate_q16).reversed(rev)];
    tl.set_pan_key(1, 0, 0, -90).unwrap().set_pan_key(1, 0, 8, 70).unwrap()
}

/// The pan is read on the source tick the clip plays (`key_tick`) and its points are shown at the first tick that plays
/// them (`key_at`, kept where the clip `covers` it): 2x, reversed 1x, reversed 2x and a 4x skipped last step; the mix runs
/// carry the rated pan at both edges (hand-worked numbers; written, not run).
#[test]
fn striapanrate_heard_and_shown() {
    let tl = striapanrate_b(0x2_0000, false);
    let c = tl.tracks[1].clips[0];
    assert_eq!((c.at, c.end()), (10, 15), "2x: five ticks");
    assert_eq!((c.pan_at(12), c.pan_at(14)), (-10, 70), "2x: ticks 12 / 14 play source 4 / 8");
    assert_eq!(c.pan_point_ticks().collect::<Vec<_>>(), vec![10, 14], "2x: the (8, 70) point shows at 14, not 18");
    let runs = audio_runs(&tl, 10..15, &Gop).unwrap();
    let r = runs.iter().find(|r| r.out_t == 12).expect("a run from 12");
    let l = r.layers.iter().find(|l| l.track == 1).expect("the B layer");
    assert_eq!((r.len, l.pan_cq8, l.pan_to), (1, -10, 30), "2x: the run from 12 pans by source 4 to source 6");

    let c = striapanrate_b(0x1_0000, true).tracks[1].clips[0];
    assert_eq!(c.pan_at(12), 50, "reversed 1x: tick 12 plays source 7");
    assert_eq!(c.pan_point_ticks().collect::<Vec<_>>(), vec![19, 11], "reversed 1x: in the points' order");

    let c = striapanrate_b(0x2_0000, true).tracks[1].clips[0];
    assert_eq!(c.pan_at(11), 50, "reversed 2x: tick 11 plays source 7");
    assert_eq!(c.pan_point_ticks().collect::<Vec<_>>(), vec![14, 11], "reversed 2x: source 0, skipped at the last step, shows on 14");

    let c = Clip::new(SourceId(0), 0, 10, 10).at_rate(0x4_0000);
    assert_eq!(c.shown_ticks([9]).collect::<Vec<_>>(), vec![12], "4x: source 9, skipped at the last step, shows on the last tick 12");
    assert_eq!(c.shown_ticks([8]).collect::<Vec<_>>(), vec![12]);
    println!("striapanrate: pan read and shown on the clip's own clock (hand-worked numbers)");
}

/// `pan-key` sets the point on the source tick the playhead plays (2x and reversed 1x), one undo step; `pan next` stops on
/// the tick that plays a point (written, not run).
#[test]
fn striapanrate_words_set_the_shown_tick() {
    let mut st = EditorState::new(striapanrate_b(0x2_0000, false));
    st.select(1, 0).unwrap();
    st.seek(13);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("pan-key"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(0i64, -90i8), (6, 30), (8, 70)], "2x: tick 13 plays source 6");
    assert_eq!(st.undo_depth(), d0 + 1, "ONE undo step");
    st.seek(10);
    assert_eq!(st.verb("pan next"), Some(Ok(())));
    assert_eq!(st.playhead, 13, "2x: the new point at source 6 shows at 13");
    assert_eq!(st.verb("pan next"), Some(Ok(())));
    assert_eq!(st.playhead, 14, "2x: the (8, 70) point shows at 14");

    let mut st = EditorState::new(striapanrate_b(0x1_0000, true));
    st.select(1, 0).unwrap();
    st.seek(12);
    assert_eq!(st.verb("pan-key R 50"), Some(Ok(())));
    assert!(st.timeline.tracks[1].clips[0].pan_keys.points().iter().any(|q| q.0 == 7), "reversed 1x: tick 12 plays source 7");
}

/// 2x: a press on the (8, 70) plus mark at tick 14 grabs it, one tick left lands it on source `key_tick(13)` = 6, committed
/// ONCE (written, not run).
#[test]
fn striapanrate_drag_at_2x() {
    use timeline_core::view::{Drag, DragKind, Layout, pan_curve_y};
    let mut st = EditorState::new(striapanrate_b(0x2_0000, false));
    st.select(1, 0).unwrap();
    let l = Layout::of(320, 160, &st);
    let (x, y) = (l.x_of(14) as f64, pan_curve_y(&l, 1, 70) as f64);
    let d0 = st.undo_depth();
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    assert_eq!(d.kind, DragKind::PanPoint);
    d.update(&st, l.x_of(13) as f64, y);
    assert_eq!(d.delta, -2, "one timeline tick at 2x is two source ticks");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(0i64, -90i8), (6, 70)]);
    assert_eq!(st.undo_depth(), d0 + 1, "ONE undo step");
}
// ---- STRIAPANRATEEDGE (LEDGER SR10024): a point skipped at the last step (named tail block) ----

/// 2x B (source 0..10 at 10, end 15): source 9 is skipped at the last step (`key_at` 15 = `end()`) and shows on the last
/// tick 14; ticks outside the source window show nothing (2x `key_at(-1)` is 10); at 1x `shown_at` is `key_at`
/// (hand-worked numbers; written, not run).
#[test]
fn striapanrateedge_shown_rule() {
    let c = striapanrate_b(0x2_0000, false).tracks[1].clips[0];
    assert_eq!((c.key_at(9), c.key_shown(9), c.shown_at(9)), (15, 14, Some(14)), "2x: the last-step skip on the last tick");
    assert_eq!((c.shown_at(10), c.shown_at(-1)), (None, None), "outside the source window");
    assert_eq!(c.key_at(-1), 10, "the handle tick the window test drops");
    assert_eq!(c.shown_ticks([9, 8]).collect::<Vec<_>>(), vec![14, 14]);
    let c = striapanrate_b(0x1_0000, false).tracks[1].clips[0];
    for k in 0..10 {
        assert_eq!(c.shown_at(k), Some(c.key_at(k)), "1x: source {k}");
    }
}

/// 2x B with points (0, -90) and (9, 70): the (9, 70) point shows on 14, `pan next` from 12 stops there (no undo step),
/// a press on its plus mark grabs it and two ticks left lands it on `key_tick(13)` = 6, ONE undo step (hand-worked
/// numbers; written, not run).
#[test]
fn striapanrateedge_point_nav_and_grab() {
    use timeline_core::view::{Drag, DragKind, Layout, pan_curve_y};
    let mut tl = striapanrate_b(0x2_0000, false);
    tl = tl.clear_pan_key(1, 0, 8).unwrap().set_pan_key(1, 0, 9, 70).unwrap();
    assert_eq!(tl.tracks[1].clips[0].pan_point_ticks().collect::<Vec<_>>(), vec![10, 14]);
    let mut st = EditorState::new(tl);
    st.select(1, 0).unwrap();
    st.seek(12);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("pan next"), Some(Ok(())));
    assert_eq!((st.playhead, st.undo_depth()), (14, d0), "2x: the skipped point shows on the last tick");
    let l = Layout::of(320, 160, &st);
    let (x, y) = (l.x_of(14) as f64, pan_curve_y(&l, 1, 70) as f64);
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    assert_eq!(d.kind, DragKind::PanPoint);
    d.update(&st, l.x_of(12) as f64, y);
    assert_eq!(d.delta, -3, "key_tick(15 - 2) = 6, from 9");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(0i64, -90i8), (6, 70)]);
    assert_eq!(st.undo_depth(), d0 + 1, "ONE undo step");
}
// ---- STRIARATELANDINGZERO (LEDGER SR10037): a point dragged with no travel stays put (named tail block) ----

/// `Clip::key_moved`: no travel keeps the point; any other travel is `key_tick(key_at(k) + dt)`. 2x B (source 0..10 at 10):
/// source 5 is skipped (`key_at(5)` = 13 plays 6); reversed 2x source 4 (`key_at(4)` = 13 plays 3); at 1x the old landing
/// is the identity (hand-worked numbers; written, not run).
#[test]
fn striaratelandingzero_key_moved() {
    let c = striapanrate_b(0x2_0000, false).tracks[1].clips[0];
    assert_eq!((c.key_at(5), c.key_tick(c.key_at(5)), c.key_moved(5, 0)), (13, 6, 5), "2x: the old landing moved 5 to 6");
    assert_eq!((c.key_moved(5, 1), c.key_moved(5, -1)), (8, 4), "2x: travel is unchanged");
    let c = striapanrate_b(0x2_0000, true).tracks[1].clips[0];
    assert_eq!((c.key_at(4), c.key_tick(c.key_at(4)), c.key_moved(4, 0)), (13, 3, 4), "reversed 2x: the old landing moved 4 to 3");
    let c = striapanrate_b(0x1_0000, false).tracks[1].clips[0];
    for k in 0..10 {
        assert_eq!((c.key_moved(k, 0), c.key_tick(c.key_at(k))), (k, k), "1x: source {k}");
    }
}

/// 2x B with points (0, -90), (5, 40) and (8, 70): the (5, 40) point shows at 13; a press there with no travel is no drag
/// (delta 0, not moved) and its release leaves the points and the undo depth; a drag one tick right lands on
/// `key_moved(5, 1)` = 8, clamped below the (8, 70) neighbour to 7, ONE undo step (hand-worked numbers; written, not run).
#[test]
fn striaratelandingzero_pan_press_no_travel() {
    use timeline_core::view::{Drag, DragKind, Layout, pan_curve_y};
    let tl = striapanrate_b(0x2_0000, false).set_pan_key(1, 0, 5, 40).unwrap();
    let pts = vec![(0i64, -90i8), (5, 40), (8, 70)];
    assert_eq!(tl.tracks[1].clips[0].pan_keys.points().to_vec(), pts);
    let mut st = EditorState::new(tl);
    st.select(1, 0).unwrap();
    let l = Layout::of(320, 160, &st);
    let (x, y) = (l.x_of(13) as f64, pan_curve_y(&l, 1, 40) as f64);
    let d0 = st.undo_depth();
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    assert_eq!(d.kind, DragKind::PanPoint);
    d.update(&st, x, y);
    assert_eq!((d.delta, d.moved()), (0, false), "2x: no travel, no move (before: delta 1, 5 to 6)");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!((st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), st.undo_depth()), (pts, d0));
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    d.update(&st, l.x_of(14) as f64, y);
    assert_eq!(d.delta, 2, "key_moved(5, 1) = 8, clamped to 7 by the (8, 70) point");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!(st.timeline.tracks[1].clips[0].pan_keys.points().to_vec(), vec![(0i64, -90i8), (7, 40), (8, 70)]);
    assert_eq!(st.undo_depth(), d0 + 1, "ONE undo step");
}

// ---- STRIAPANAUTOPTSHARE (LEDGER SR9973): a pan point beats the envelope line in the one press order (named tail block) ----

/// On A2 keyed with a centred point at source 4 and a 0 dB gain envelope, a plain press on the point's mark (within
/// `ENV_GRAB` of the envelope line) is not `begin_grab`'s: `begin_with` begins the pan point drag and its release is one
/// undo step that adds no gain point; the same press with no pan point there is the envelope's; the two radii are one.
/// Written, not run.
#[test]
fn striapanautoptshare_pan_point_beats_the_envelope_line() {
    use timeline_core::GainEnv;
    use timeline_core::view::{Drag, DragKind, ENV_GRAB, Grab, Layout, PAN_PT_HIT, gain_env_rows, gain_y, pan_curve_y};
    assert_eq!(PAN_PT_HIT as f64, ENV_GRAB);
    let env = GainEnv::EMPTY.with(2, 0).unwrap().with(6, 0).unwrap();
    let mut st = EditorState::new(keyed().set_pan_key(1, 0, 4, 0).unwrap().set_gain_env(1, 0, env).unwrap());
    st.select(1, 0).unwrap();
    let l = Layout::of(320, 160, &st);
    let (x, y) = (l.x_of(9) as f64, pan_curve_y(&l, 1, 0) as f64);
    let (top, bottom) = gain_env_rows(&l, 1);
    let line = gain_y(st.timeline.tracks[1].clips[0].gain_cdb, top, bottom) as f64;
    assert!((line - y).abs() <= ENV_GRAB, "the 0 dB line lies on the centred pan mark");
    assert_eq!(Drag::begin_grab(&mut st, l, x, y, false, false, false), None, "the pan point is begin_with's");
    let d0 = st.undo_depth();
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    assert_eq!((d.kind, d.track, d.idx), (DragKind::PanPoint, 1, 0));
    d.update(&st, x, y - 7.0);
    assert_eq!(d.finish(&mut st), Ok(()));
    let c = st.timeline.tracks[1].clips[0];
    assert_eq!((c.gain_env, st.undo_depth()), (env, d0 + 1), "no gain point added; one undo step");
    assert_eq!(c.pan_keys.points().len(), 3);
    let mut bare = EditorState::new(keyed().set_gain_env(1, 0, env).unwrap());
    bare.select(1, 0).unwrap();
    match Drag::begin_grab(&mut bare, l, x, y, false, false, false) {
        Some(Grab::Drag(g)) => assert_eq!(g.kind, DragKind::GainEnv),
        g => panic!("the envelope: {g:?}"),
    }
    println!("striapanautoptshare: pan point at the line -> PanPoint; no point -> GainEnv");
}

// ---- STRIAPANAUTOPTNOTE (LEDGER SR9955): a pan point drag's note reads the landed point (named tail block) ----

/// The hard-right point (8, 127) dragged two ticks left and 7 px up lands (6, 63): the note, read BEFORE the commit, names
/// it `pan: R 50 keys 2 at 11` (timeline tick 5 + 6), not the pan at the playhead (tick 0); the value before ` keys` is
/// SR9177's `pan_note` read at the landed tick; a y-only move on the hard-left point (-127 -> -63) names tick 5; another kind says nothing.
#[test]
fn striapanautoptnote_note_reads_the_landed_point() {
    use timeline_core::view::{Drag, DragKind, Layout, note_ticks, pan_curve_y};
    let mut st = EditorState::new(keyed());
    st.select(1, 0).unwrap();
    let l = Layout::of(320, 160, &st);
    let (x, y) = (l.x_of(13) as f64, pan_curve_y(&l, 1, 127) as f64);
    let mut d = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    assert_eq!(d.kind, DragKind::PanPoint);
    d.update(&st, l.x_of(11) as f64, y - 7.0);
    let note = d.finish_note(&st, &note_ticks);
    assert_eq!(note.as_deref(), Some("pan: R 50 keys 2 at 11"));
    assert_ne!(note.as_deref().map(|n| n.split(" at ").next().unwrap_or("").to_string()), Some(st.pan_note()), "not the playhead's reading");
    assert_eq!(d.pan_point_note(&st, &note_ticks), note);
    assert_eq!(d.finish(&mut st), Ok(()));
    st.seek(11);
    assert_eq!(note.as_deref().and_then(|n| n.split(" at ").next()), Some(st.pan_note().as_str()), "SR9177's reader at the landed tick");
    let (x, y) = (l.x_of(5) as f64, pan_curve_y(&l, 1, -127) as f64);
    let mut e = Drag::begin_with(&mut st, l, x, y, false, false, false).expect("a drag");
    e.update(&st, x, y + 7.0);
    assert!(e.moved() && e.delta == 0);
    assert_eq!(e.finish_note(&st, &note_ticks).as_deref(), Some("pan: L 50 keys 2 at 5"), "a y-only move: -127 -> -63");
    let mut m = e;
    m.kind = DragKind::Move;
    assert_eq!(m.pan_point_note(&st, &note_ticks), None, "another kind");
    println!("striapanautoptnote: (8, 127) -> {}", note.unwrap_or_default());
}

// ---- STRIAPANAUTOPTSHARECURSOR (LEDGER SR10093): the hover names what the press grabs (named tail block) ----

/// On A2 with a gain envelope (A1 at -6 dB, so its badge is painted) the hover at the 0 dB envelope line names the
/// envelope drag, where `hit_with` alone named a move; with a centred pan point there it names the pan point; the badge
/// names the track gain drag; over the whole canvas `press_at` is the face's road (`begin_grab`, else `begin_with`) and
/// touches nothing. Written, not run.
#[test]
fn striapanautoptsharecursor_hover_names_what_the_press_grabs() {
    use timeline_core::GainEnv;
    use timeline_core::view::{Drag, DragKind, Grab, Layout, pan_curve_y, track_gain_badge_rect};
    let env = GainEnv::EMPTY.with(2, 0).unwrap().with(6, 0).unwrap();
    let mut tl = keyed().set_gain_env(1, 0, env).unwrap();
    tl.tracks[0].gain_cdb = -600;
    let mut bare = EditorState::new(tl);
    bare.select(1, 0).unwrap();
    let l = Layout::of(320, 160, &bare);
    let (x, y) = (l.x_of(9) as f64, pan_curve_y(&l, 1, 0) as f64);
    assert_eq!(Drag::hit_with(&bare, l, x, y, false, false, false).map(|d| d.kind), Some(DragKind::Move), "the old read: a move");
    assert_eq!(Drag::press_at(&bare, l, x, y).map(|d| d.kind), Some(DragKind::GainEnv), "the envelope the press grabs");
    assert_eq!(Drag::cursor_at(&bare, l, x, y), "default");
    let mut pan = EditorState::new(bare.timeline.set_pan_key(1, 0, 4, 0).unwrap());
    pan.select(1, 0).unwrap();
    assert_eq!(Drag::press_at(&pan, l, x, y).map(|d| d.kind), Some(DragKind::PanPoint), "the pan point beats the line");
    let (bx0, by0, bx1, by1) = track_gain_badge_rect(&l, &bare.timeline, 0).expect("a -6 dB badge");
    let (bx, by) = ((bx0 + bx1) as f64 / 2.0, (by0 + by1) as f64 / 2.0);
    assert_eq!(Drag::press_at(&bare, l, bx, by).map(|d| (d.kind, d.track)), Some((DragKind::TrackGain, 0)));
    for st in [&bare, &pan] {
        let before = st.clone();
        let mut py = 0.0;
        while py < 160.0 {
            let mut px = 0.0;
            while px < 320.0 {
                let mut s = st.clone();
                let road = match Drag::begin_grab(&mut s, l, px, py, false, false, false) {
                    Some(Grab::Drag(d)) => Some(d),
                    Some(Grab::Pick(_)) => None,
                    None => Drag::begin_with(&mut s, l, px, py, false, false, false),
                };
                assert_eq!(Drag::press_at(st, l, px, py), road, "({px}, {py})");
                px += 3.0;
            }
            py += 3.0;
        }
        assert_eq!(st, &before, "the hover touched nothing");
    }
    println!("striapanautoptsharecursor: the line -> GainEnv (was Move), the pan point -> PanPoint, the badge -> TrackGain");
}
