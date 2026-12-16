// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! AUDIO-RUNS-BY-EDGE (LEDGER SR1449): `schedule::audio_runs` finds each run's end by edge, not by tick. This crate's tests
//! build with the `oracle` feature (a dev-dependency on itself), so every `audio_runs` call here and in every other test
//! is compared with the per-tick walk (ranges up to 2^20 ticks). Here: a randomized sweep over what breaks a run, and a
//! closed form on a 2-hour ns timeline, where the tick walk would take about 127 hours.

use std::time::Instant;

use timeline_core::schedule::{audio_runs, AudioRun};
use timeline_core::{Clip, Curve, GainEnv, Kind, PanKeys, SourceId, SourceIndex, Timebase, Timeline, TransitionKind};

struct Idx;
impl SourceIndex for Idx {
    fn duration(&self, _: SourceId) -> Option<i64> {
        None
    }
    fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
        Some(t_ns)
    }
}

/// A small LCG (deterministic).
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: u64) -> i64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1)) as i64
    }
}

/// A random clip run on one track: butted or gapped clips with fades, rates, reversal, gain and pan points.
fn clips(g: &mut Lcg, s: SourceId) -> Vec<Clip> {
    let mut out = Vec::new();
    let mut at = g.next(4);
    for _ in 0..1 + g.next(4) {
        let len = 4 + g.next(30);
        let src_in = 50 + g.next(100);
        let mut c = Clip::new(s, src_in, src_in + len, at);
        c.rate_q16 = [0x1_0000, 0x1_0000, 0x8000, 0x2_0000, 0x1_8000][g.next(5) as usize];
        c.src_out = c.src_in + (len * c.rate_q16 as i64 >> 16).max(1);
        c.reverse = g.next(5) == 0;
        let l = c.end() - c.at;
        if l > 2 && g.next(2) == 0 {
            c.fade_in = g.next((l / 2) as u64);
            c.fade_out = g.next((l / 2) as u64);
        }
        if g.next(3) == 0 {
            let mut e = GainEnv::EMPTY;
            for _ in 0..1 + g.next(4) {
                e = e.with(c.src_in.min(c.src_out) - 2 + g.next((c.src_out - c.src_in).unsigned_abs() + 4), -600 + g.next(700) as i32).unwrap_or(e);
            }
            c.gain_env = if g.next(2) == 0 { e } else { e.curved(Curve::EqualPower) };
        }
        if g.next(3) == 0 {
            let mut k = PanKeys::EMPTY;
            for _ in 0..1 + g.next(4) {
                k = k.with(c.src_in.min(c.src_out) - 2 + g.next((c.src_out - c.src_in).unsigned_abs() + 4), (g.next(200) - 100) as i8).unwrap_or(k);
            }
            c.pan_keys = k;
        }
        at = c.end() + if g.next(2) == 0 { 0 } else { g.next(6) };
        out.push(c);
    }
    out
}

/// Rule: on 600 random timelines (two audio tracks and a video track mirroring the first, explicit crossfades of both
/// curves on butted cuts, fades to and from black, fades, rates, reversal, gain and pan points), every range and sub-range
/// gives the per-tick walk's runs exactly (the compare is `audio_runs`' own, under the oracle feature).
#[test]
fn audiorunsbyedge_equals_the_tick_walk_on_random_timelines() {
    let mut g = Lcg(0x5EED_1449);
    let mut checked = 0;
    for _ in 0..600 {
        let mut tl = Timeline::new(25);
        let s = tl.add_source("A", 1_000);
        let v = tl.add_track(Kind::Video);
        let a = tl.add_track(Kind::Audio);
        let b = tl.add_track(Kind::Audio);
        let first = clips(&mut g, s);
        tl.tracks[v].clips = first.iter().map(|c| Clip { fade_in: 0, fade_out: 0, gain_env: GainEnv::EMPTY, pan_keys: PanKeys::EMPTY, ..*c }).collect();
        tl.tracks[a].clips = first;
        tl.tracks[b].clips = clips(&mut g, s);
        if tl.validate().is_err() {
            continue;
        }
        for _ in 0..3 {
            let t = &tl.tracks[a];
            if t.clips.len() > 1 {
                let k = 1 + g.next(t.clips.len() as u64 - 1) as usize;
                let cut = t.clips[k].at;
                let curve = if g.next(2) == 0 { Curve::Linear } else { Curve::EqualPower };
                if let Ok(x) = tl.add_audio_xfade(a, cut, 1 + g.next(4), curve) {
                    tl = x;
                }
            }
            let ends: Vec<i64> = tl.tracks[v].clips.iter().map(|c| c.end()).collect();
            let starts: Vec<i64> = tl.tracks[v].clips.iter().map(|c| c.at).collect();
            if let Ok(x) = tl.add_transition_to_black(v, ends[g.next(ends.len() as u64) as usize], TransitionKind::Dissolve, 1 + g.next(4)) {
                tl = x;
            }
            if let Ok(x) = tl.add_transition_from_black(v, starts[g.next(starts.len() as u64) as usize], TransitionKind::Dissolve, 1 + g.next(4)) {
                tl = x;
            }
        }
        let end = tl.end() + 6;
        audio_runs(&tl, 0..end, &Idx).unwrap();
        for _ in 0..4 {
            let lo = g.next(end as u64);
            let hi = lo + g.next((end - lo) as u64 + 1);
            audio_runs(&tl, lo..hi, &Idx).unwrap();
        }
        checked += 1;
    }
    assert!(checked > 300, "{checked} timelines valid");
}

/// Rule (closed form, an ns timeline, 2 hours): A1 = A[0, T) fading in over F, then B[T, 2T) crossfading in linearly over
/// D and fading out over F; A2 = one clip over 2T panned linearly from -100 to +100. The runs tile 0..2T; inside each run
/// A1's segment and A2's pan are constant; every boundary is one of A1's edges or a tick where A2's rounded pan changes
/// (so the runs are exactly the maximal constant stretches); found in milliseconds (the tick walk: about 127 hours).
#[test]
fn audiorunsbyedge_two_hours_on_an_ns_timeline_in_closed_form() {
    const S: i64 = 1_000_000_000;
    let (t, f, d) = (3600 * S, 2 * S, S / 2);
    let mut tl = Timeline::new(25);
    tl.tb = Timebase::NANOS;
    let s = tl.add_source("A", 3 * t);
    let a = tl.add_track(Kind::Audio);
    let p = tl.add_track(Kind::Audio);
    tl.tracks[a].clips = vec![Clip::new(s, 0, t, 0).faded(f, 0), Clip::new(s, t, 2 * t, t).faded(0, f)];
    let pan = PanKeys::EMPTY.with(0, -100).unwrap().with(2 * t, 100).unwrap();
    tl.tracks[p].clips = vec![Clip { pan_keys: pan, ..Clip::new(s, 0, 2 * t, 0) }];
    let tl = tl.add_audio_xfade(a, t, d, Curve::Linear).unwrap();
    let t0 = Instant::now();
    let runs: Vec<AudioRun> = audio_runs(&tl, 0..2 * t, &Idx).unwrap();
    let ms = t0.elapsed().as_secs_f64() * 1e3;
    let edges = [f, t, t + d, 2 * t - f];
    let c = tl.tracks[p].clips[0];
    let seg = |x: i64| edges.iter().filter(|&&e| e <= x).count();
    let mut at = 0;
    for r in &runs {
        assert_eq!(r.out_t, at, "the runs tile the range");
        let last = r.out_t + r.len - 1;
        assert_eq!(seg(r.out_t), seg(last), "A1 constant inside {r:?}");
        assert_eq!(c.pan_at(r.out_t), c.pan_at(last), "A2's pan constant inside the run at {}", r.out_t);
        at += r.len;
        if at < 2 * t {
            assert!(edges.contains(&at) || c.pan_at(at - 1) != c.pan_at(at), "the boundary at {at} changes something");
        }
    }
    assert_eq!(at, 2 * t);
    let pans = (0..=200).filter(|&k| k == 0 || c.pan_at(0) as i64 + k <= 100).count() as i64; // -100..=100: 201 values
    assert_eq!(runs.len() as i64, pans + edges.len() as i64 - edges.iter().filter(|&&e| c.pan_at(e - 1) != c.pan_at(e)).count() as i64);
    println!("[sr1449] 2 h on an ns timeline: {} runs in {ms:.2} ms", runs.len());
    assert!(ms < 2_000.0, "{ms} ms");
}
