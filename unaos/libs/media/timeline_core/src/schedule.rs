// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The render schedule (NLE1 M2, LEDGER SR194): what each output tick shows, in output order, and where a decoder
//! must seek.
//!
//! Video is cut-only: at tick `t` the HIGHEST-numbered video track with a clip at `t` wins (V2 over V1); its transitions are
//! below. Audio is a MIX (NLE4, LEDGER SR203): [`audio_runs`] lists, per run, EVERY audio track's clip with its gain and
//! fade envelope; a run is the longest span over which every audio track shows the same clip in the same envelope
//! segment (fade-in, body, fade-out) or nothing. For each output tick the schedule holds one video [`Step`] (`len` 1),
//! then the audio step whose run starts at that tick, if any: one step per [`AudioRun`], in the same order, whose
//! `track` / `src` / `src_t` / `seek` are its TOP layer's (with one audio track, exactly NLE1's cut-only runs). A kind
//! with no track gets no steps. A step with `src: None` is a gap: black, or silence.
//!
//! Keyframe-aware: the first step of a run whose source position does not continue the previous step of its kind (a
//! cut to another source, or a jump inside the same one) carries `seek`: the keyframe at or before its source time,
//! from [`SourceIndex::keyframe_ns`]. The renderer seeks there and decodes up to `src_t` unseen (the run-up). A step
//! that continues the previous one (a split, or two clips butted end to start in source order) carries none.
//!
//! Transitions (NLE3, LEDGER SR202): the rule above still picks the winning track and clip. When the winning clip's
//! cut carries a [`crate::Transition`] and `t` lies in its first `dur` ticks, the video step also carries [`VideoMix`]:
//! the OUTGOING source at its handle tick (`src_out + k`, `k = t - at`), with its own seek (none when it continues the
//! previous step's source position: the outgoing run decodes on past its out point), and the incoming's weight
//! `t = (k + 1) / (dur + 1)` (never 0 or 1). The step's own `src` / `src_t` / `seek` stay the incoming clip's, which
//! seeks at the cut as a plain cut does. NLE3c (SR209): a transition from black names no outgoing source
//! (`VideoMix::src` `None`: opaque black, no seek). NLE3cBLACK (SR323): a transition TO black owns its track's gap
//! `at..at + dur` (that track wins those ticks): the step's own `src` is `None` (the incoming is black) and its
//! `VideoMix` names the outgoing at its handle, continuing the outgoing's run (no seek at the cut).
//!
//! Audio crossfades (NLE3b, LEDGER SR209): on an audio cut paired with a video transition
//! ([`crate::Timeline::audio_crossfade`]) a run breaks at `at` and `at + dur`, and inside that span the track gives TWO
//! layers in this order: the UNDER layer (the outgoing source at its handle `src_out + (t - at)`, its gain, the falling
//! ramp `ENV_ONE - r`, zero throughout if the outgoing clip faded out) and the incoming clip's own layer (its envelope
//! `min(fade, r)`), `r = (t - at) * ENV_ONE / dur` at each run edge: LINEAR, the two weights summing to `ENV_ONE`. The
//! under layer has its own continuity: it seeks at the span's first run and continues after. (Exact except where an
//! incoming fade-out reaches into the span: interpolated linearly between run edges.)
//!
//! NLEXFADEPOWER (LEDGER SR678): the fade on an audio cut is read through ONE accessor, [`crate::Timeline::crossfade_at`]
//! (an explicit [`crate::AudioXfade`] first, else the paired crossfade above, else a fade FROM silence under a transition
//! from black: the incoming's one layer, no under layer), and every weight through ONE fn, [`xfade_weight`]: the rising
//! weight is `xfade_weight(curve, r)` and the falling one `xfade_weight(curve, ENV_ONE - r)` (linear: exactly the ramp
//! above). An [`crate::Curve::EqualPower`] span breaks its runs at EVERY tick, so each edge carries the sine / cosine weight
//! (the renderers interpolate linearly between edges); those runs continue their sources (no seek, the same decoder). A
//! transition TO black fades the outgoing's handle out in the track's gap ([`crate::Timeline::fade_to_silence`]): the
//! clip's layer continues past its end under the falling weight, on its own slot.
//! STRIAOPACITY (LEDGER SR868): a winning clip below [`crate::OPAQUE`] carries a Dissolve [`VideoMix`] of the highest video track under it (its clip at its own tick, or black) at `t = opacity / 100`, the outgoing-run slot holding the track below; an opaque winner's step is unchanged, and a stack of more than four layers is refused by name ([`ScheduleError::Opacity`]); STRIASTACK (SR9066): the layers under the mixed one ride [`Step::stack`], bottom to top.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use alloc::{format, string::{String, ToString}};
use core::ops::Range;

use crate::{EditError, Kind, SourceId, SourceIndex, Timeline, TransitionKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub kind: Kind,
    /// The winning track's index in [`Timeline::tracks`] (`None` for a gap).
    pub track: Option<usize>,
    /// `None` = gap.
    pub src: Option<SourceId>,
    /// The first source tick shown (0 for a gap).
    pub src_t: i64,
    /// The first output tick.
    pub out_t: i64,
    /// Ticks covered (1 for video).
    pub len: i64,
    /// Seek here (ns from the source's start, a keyframe) before decoding this step.
    pub seek: Option<i64>,
    /// NLE3: inside a transition (video only), the outgoing source mixed under this step's.
    pub vmix: Option<VideoMix>,
    /// STRIASTACK (SR9066): the layers under `vmix`'s source, bottom to top from index 0 (each `t` the weight of the layer on it; index 0 may be black); [`NO_STACK`] for a two-layer step.
    pub stack: [Option<VideoMix>; STACK_UNDER],
}

/// A fraction `num / den` (`den > 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frac {
    pub num: i64,
    pub den: i64,
}

/// NLE3: the second source of a video step inside a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoMix {
    pub kind: TransitionKind,
    /// The OUTGOING clip's source (`None`: black, a transition from `BL`).
    pub src: Option<SourceId>,
    /// Its source tick (in its handle: the outgoing's `src_at(t)` past its end, 1x `src_out + k`; STRIACLIPSPEEDTHREE SR9031).
    pub src_t: i64,
    /// Seek here before decoding it (`None`: its run continues).
    pub seek: Option<i64>,
    /// The incoming's weight, in `(0, 1)`.
    pub t: Frac,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleError {
    /// A negative or reversed range.
    Range,
    /// The timeline breaks an invariant.
    Invalid(EditError),
    /// A clip runs past what the index says the source holds.
    OutOfSource(SourceId),
    /// The source has no stream of the kind its track needs.
    NoKeyframe(SourceId),
    /// STRIAOPACITY (SR868): a non-opaque clip of this source over a transition, or topping a stack of more than four layers (STRIASTACK SR9066).
    Opacity(SourceId),
    /// STRIAPOSITIONSCALE (SR879): a placed (picture-in-picture) clip of this source over a transition, or placed under another layer (two layers only).
    Xform(SourceId),
    /// SOURCECADENCE (SR1417): a timeline the source cadence does not cover, named ([`CadenceRefusal`]).
    Cadence(CadenceRefusal),
}

impl core::fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ScheduleError::Range => f.write_str("bad range"),
            ScheduleError::Invalid(e) => write!(f, "invalid timeline: {e}"),
            ScheduleError::OutOfSource(s) => write!(f, "clip past the end of source {}", s.0),
            ScheduleError::NoKeyframe(s) => write!(f, "source {} has no stream to seek", s.0),
            ScheduleError::Cadence(r) => write!(f, "source cadence: {r}"), // SOURCECADENCE (SR1417)
            ScheduleError::Opacity(s) => write!(f, "source {} is not opaque over a transition, or tops a stack of more than four layers", s.0),
            ScheduleError::Xform(s) => write!(f, "source {} is placed (pip / scale) over a transition or under another layer (two layers only)", s.0),
        }
    }
}

/// The winner at tick `t` for `kind`: (track index, clip index).
pub fn top(tl: &Timeline, kind: Kind, t: i64) -> Option<(usize, usize)> { // STRIAFREEZEFRAME (SR880): pub(crate), `Timeline::freeze` reads the same winner; STRIAKMUTE (SR9017): pub, the kernel Player's shown clip (vplay.rs `shown_clip`); STRIAKPANKEYS (SR9189): public, the kernel Player aims its pan keys at the heard audio clip through it
    top_in(tl, kind, t, |_| true) // STRIANOSEL (SR1338): THE predicate is `top_in`'s
}

/// STRIANOSEL (LEDGER SR1338): [`top`] over the tracks `on` keeps (the editor's target tracks): THE winner predicate.
pub fn top_in(tl: &Timeline, kind: Kind, t: i64, on: impl Fn(usize) -> bool) -> Option<(usize, usize)> {
    tl.active_tracks().rev().filter(|&i| tl.tracks[i].kind == kind && on(i)).find_map(|i| tl.clip_at(i, t).filter(|&c| !tl.tracks[i].clips[c].off).map(|c| (i, c))) // STRIATRACKMUTESOLO (SR837): a muted / unsoloed track never wins; STRIACLIPSATTOP (SR9830): an off clip is never the winner (file tail)
}

/// The schedule for output ticks `range` (see the module docs).
pub fn schedule(tl: &Timeline, range: Range<i64>, idx: &dyn SourceIndex) -> Result<Vec<Step>, ScheduleError> {
    let on = tl.playing(); let tl: &Timeline = &on; // STRIACLIPDISABLE (SR9199): an off clip is not there (lib.rs tail `Timeline::playing`)
    let mut w = Walk::new(tl, range.clone(), idx, Cadence::Grid, usize::MAX, None)?; // LONGPLAY (SR1448): the walk run to the end
    Ok(w.advance(tl, idx, range.end)?.0)
}

/// The range, invariant and media-length checks [`schedule`] and [`audio_runs`] share.
fn check(tl: &Timeline, range: &Range<i64>, idx: &dyn SourceIndex) -> Result<(), ScheduleError> {
    if range.start < 0 || range.end < range.start {
        return Err(ScheduleError::Range);
    }
    tl.validate().map_err(ScheduleError::Invalid)?;
    for c in tl.tracks.iter().flat_map(|t| t.clips.iter()) {
        if idx.duration(c.src).is_some_and(|d| c.src_out > d) {
            return Err(ScheduleError::OutOfSource(c.src));
        }
    }
    Ok(())
}

/// Full scale of a fade envelope (Q16).
pub const ENV_ONE: u32 = 1 << 16;

/// NLE4: one audio track's part of an [`AudioRun`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layer {
    /// The track's index in [`Timeline::tracks`].
    pub track: usize,
    pub src: SourceId,
    /// The first source tick heard.
    pub src_t: i64,
    /// Seek here (ns from the source's start, a sync point) before decoding this layer; `None` when it continues the
    /// same track's previous layer.
    pub seek: Option<i64>,
    /// The clip's gain plus its track's ([`Timeline::heard_cdb`], STRIATRACKGAIN SR864), centi-dB.
    pub gain_cdb: i32,
    pub pan_cq8: i8, // STRIAPAN (LEDGER SR861): the clip's pan (Stria's mix_into and the kernel Player's snd apply [`pan_mix_q16`], STRIAKPAN SR9015)
    pub pan_to: i8, // STRIAPANAUTOMATION (LEDGER SR9050): the pan at the run's END edge (`pan_cq8` is the pan at its first tick; equal without pan points)
    /// The fade envelope (Q16, [`ENV_ONE`] = full) at the run's first tick and at its end edge; linear between.
    pub env: [u32; 2],
}

/// NLE4: one mix run: output ticks `out_t..out_t + len`, every audio track's layer (track order; none = silence).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioRun {
    pub out_t: i64,
    pub len: i64,
    pub layers: Vec<Layer>,
}

impl AudioRun {
    /// The run's [`Step`]: its top (highest-track) layer, or a gap.
    pub fn header(&self) -> Step {
        let (track, src, src_t, seek) = match self.layers.last() {
            Some(l) => (Some(l.track), Some(l.src), l.src_t, l.seek),
            None => (None, None, 0, None),
        };
        Step { kind: Kind::Audio, track, src, src_t, out_t: self.out_t, len: self.len, seek, vmix: None, stack: NO_STACK }
    }
}

/// NLE4: the audio mix runs for output ticks `range` (see the module docs). AUDIO-RUNS-BY-EDGE (LEDGER SR1449): each run's
/// end is found by edge, not by tick (see the named tail block); the per-tick walk is the oracle under `test` / `oracle`.
pub fn audio_runs(tl: &Timeline, range: Range<i64>, idx: &dyn SourceIndex) -> Result<Vec<AudioRun>, ScheduleError> {
    let runs = runs_of(tl, range.clone(), idx, true)?;
    #[cfg(any(test, feature = "oracle"))]
    if range.end.saturating_sub(range.start) <= ORACLE_MAX_TICKS {
        assert_eq!(runs, audio_runs_ticked(tl, range, idx)?, "AUDIO-RUNS-BY-EDGE (SR1449): the edge walk differs from the tick walk");
    }
    Ok(runs)
}

/// NLE4's run walk; `by_edge` (SR1449) finds a run's end by edge, else tick by tick (the oracle). LONGPLAY (SR1448): the
/// walk is [`RunWalk`], resumable; this is it run to the end.
fn runs_of(tl: &Timeline, range: Range<i64>, idx: &dyn SourceIndex, by_edge: bool) -> Result<Vec<AudioRun>, ScheduleError> {
    let on = tl.playing(); let tl: &Timeline = &on; check(tl, &range, idx)?; // STRIACLIPDISABLE (SR9199): an off clip is not there (lib.rs tail `Timeline::playing`)
    let mut w = RunWalk::new(tl, range, by_edge);
    let mut out = Vec::new();
    while let Some(r) = w.next_run(tl, idx)? {
        out.push(r);
    }
    Ok(out)
}

/// LONGPLAY (LEDGER SR1448): NLE4's audio run walk as a value: the next run's first tick, the range's end, the active audio
/// tracks, each track's (and its under layer's) continuation, and SR1449's edges. [`RunWalk::next_run`] is one turn of the
/// old loop, so the runs of a walk resumed at any point are the runs of the walk run whole. `tl` is the playing timeline.
#[derive(Debug, Clone)]
pub(crate) struct RunWalk {
    t: i64,
    end: i64,
    tracks: Vec<usize>,
    audio: bool,
    next: Vec<Option<(SourceId, i64)>>,
    xnext: Vec<Option<(SourceId, i64)>>,
    edges: Edges,
    by_edge: bool,
}

impl RunWalk {
    pub(crate) fn new(tl: &Timeline, range: Range<i64>, by_edge: bool) -> RunWalk {
        let tracks: Vec<usize> = tl.active_tracks().filter(|&i| tl.tracks[i].kind == Kind::Audio).collect(); // STRIATRACKMUTESOLO (SR837): only the active audio tracks mix
        let audio = tl.tracks.iter().any(|t| t.kind == Kind::Audio); // STRIATRACKMUTESOLO (SR837): every audio track muted is silent runs, not none
        let edges = if by_edge && audio { Edges::of(tl, &tracks, &range) } else { Edges::default() }; // SR1449
        RunWalk { t: range.start, end: range.end, tracks, audio, next: alloc::vec![None; tl.tracks.len()], xnext: alloc::vec![None; tl.tracks.len()], edges, by_edge }
    }

    /// The first tick of the next run (the range's end when none is left).
    pub(crate) fn at(&self) -> i64 {
        if self.audio { self.t.min(self.end) } else { self.end }
    }

    /// LIVEGROW on the walk: the range now ends at `end` (`tl` the timeline whose live clip grew); the edges from here again.
    pub(crate) fn regrow(&mut self, tl: &Timeline, end: i64) {
        self.end = end;
        if self.by_edge && self.audio {
            self.edges = Edges::of(tl, &self.tracks, &(self.t..end));
        }
    }

    /// The next run, `None` at the range's end.
    pub(crate) fn next_run(&mut self, tl: &Timeline, idx: &dyn SourceIndex) -> Result<Option<AudioRun>, ScheduleError> {
        if !self.audio || self.t >= self.end {
            return Ok(None);
        }
        let range = self.t..self.end;
        let t = self.t;
        let q = curve_q(tl.tb); // AUDIO-RUNS-CURVE-FINE (SR1481): 1 at every real timebase
        let RunWalk { tracks, next, xnext, edges, by_edge, .. } = self;
        let tracks: &Vec<usize> = tracks;
        let by_edge = *by_edge;
        // NLE3b: the crossfade on clip `ci` of track `ti` covering tick `t`, if any.
        let xfade = |ti: usize, ci: usize, t: i64| tl.crossfade_at(ti, ci).filter(|x| t < x.at + x.dur);
        // What each audio track shows at `t`: (clip index, envelope segment 0 fade-in / 1 body / 2 fade-out, in a
        // crossfade).
        let key = |t: i64| -> Vec<Option<(usize, u8, i64)>> {
            tracks
                .iter()
                .map(|&ti| {
                    tl.clip_at(ti, t).map(|ci| {
                        let c = &tl.tracks[ti].clips[ci];
                        let seg = if t < c.at + c.fade_in { 0 } else if t >= c.end() - c.fade_out { 2 } else { 1 };
                        (ci, seg, under_piece(tl, ti, ci, t, env_piece(c, t, xpiece(xfade(ti, ci, t), t, q), q), q)) // STRIAGAINENVCURVE (SR9083): the outgoing's envelope breaks the run too (file tail)
                    }).or_else(|| black_key(tl, ti, t, q))
                })
                .collect()
        };
        let here = key(t); let phere = pan_piece(tl, &tracks, t); let uhere = under_pan_piece(tl, &tracks, t); // STRIAPANAUTOWRITE (SR9084): a keyed outgoing clip's pan splits the under layer's runs (file tail); STRIAPANAUTOMATION (SR9050): an automated clip's pan splits runs too (file tail)
        let same = |m: i64| key(m) == here && pan_piece(tl, &tracks, m) == phere && under_pan_piece(tl, &tracks, m) == uhere;
        let end = if by_edge {
            edges.run_end(t, range.end, &same) // SR1449: by edge
        } else {
            let mut end = t + 1;
            while end < range.end && same(end) {
                end += 1;
            }
            end
        };
        let mut layers = Vec::new();
        for (k, &ti) in tracks.iter().enumerate() {
            match here[k] {
                Some((ci, _, _)) => {
                    let c = tl.tracks[ti].clips[ci];
                    let mut env = [env_q16(&c, t), env_q16(&c, end)];
                    match xfade(ti, ci, t) {
                        Some(x) => {
                            if x.partner == crate::Partner::Clip {
                                let o = tl.tracks[ti].clips[ci - 1];
                                let under = under_layer(tl, idx, ti, &o, &x, t, end, &mut xnext[ti])?;
                                layers.push(under);
                            } else {
                                xnext[ti] = None; // NLEXFADEPOWER: from silence: no under layer
                            }
                            env = [env[0].min(rise(&x, t)), env[1].min(rise(&x, end))];
                        }
                        None => xnext[ti] = None,
                    }
                    env = tail_env(tl, ti, ci, t, end, env); // NLEXFADEPOWER: a fade to silence past the clip's end
                    let src_t = c.src_at(t); // STRIACLIPSPEED (SR829): the clip's rate (1x: src_in + (t - at))
                    let seek = seek_for(tl, idx, Kind::Audio, c.src, src_t, next[ti])?;
                    next[ti] = Some((c.src, c.src_at(end))); // STRIACLIPSPEED (SR829): where the run's source ends at the clip's rate (1x: src_t + (end - t))
                    layers.push(Layer { track: ti, src: c.src, src_t, seek, gain_cdb: tl.heard_cdb(ti, c.gain_cdb + c.gain_env.peak()), pan_cq8: c.pan_at(t), pan_to: c.pan_at(end), env: genv_scale(&c, t, end, env) }); // STRIATRACKGAIN (SR864): the clip's gain plus its track's; STRIAPANAUTOMATION (SR9050): the pan at both edges
                }
                None => (next[ti], xnext[ti]) = (None, None),
            }
        }
        self.t = end;
        Ok(Some(AudioRun { out_t: t, len: end - t, layers }))
    }
}

fn seek_for(
    tl: &Timeline,
    idx: &dyn SourceIndex,
    kind: Kind,
    src: SourceId,
    src_t: i64,
    next: Option<(SourceId, i64)>,
) -> Result<Option<i64>, ScheduleError> {
    if next == Some((src, src_t)) {
        return Ok(None);
    }
    if kind == Kind::Video && tl.source(src).is_some_and(|s| s.title.is_some()) { return Ok(Some(tl.tb.to_ns(src_t))); } idx.keyframe_ns(src, kind, tl.tb.to_ns(src_t)).map(Some).ok_or(ScheduleError::NoKeyframe(src)) // STRIATITLECLIP (SR828): a title on a video track is generated: every frame is its own key, no SourceIndex asked
}

/// NLE4: clip `c`'s fade envelope at timeline tick (edge) `t`, Q16: rising over `at..at + fade_in`, falling over
/// `end - fade_out..end`, full between.
pub(crate) fn env_q16(c: &crate::Clip, t: i64) -> u32 {
    let mut e = ENV_ONE as i64;
    if c.fade_in > 0 && t < c.at + c.fade_in {
        e = e.min((t - c.at).max(0) * ENV_ONE as i64 / c.fade_in);
    }
    if c.fade_out > 0 && t > c.end() - c.fade_out {
        e = e.min((c.end() - t).max(0) * ENV_ONE as i64 / c.fade_out);
    }
    e as u32
}

/// NLE3: the outgoing source under video tick `t` of clip `ci` on track `ti`, if `t` lies in the transition on that
/// clip's cut. Its run continues the previous video step at the transition's first tick (`v_next`), then itself
/// (`m_next`); `m_next` is reset outside a transition.
fn vmix_for(
    tl: &Timeline,
    idx: &dyn SourceIndex,
    ti: usize,
    ci: usize,
    t: i64,
    v_next: Option<(SourceId, i64)>,
    m_next: &mut Option<(SourceId, i64)>,
) -> Result<Option<VideoMix>, ScheduleError> {
    let tr = &tl.tracks[ti];
    let c = tr.clips[ci];
    let Some(x) = tr.transitions.iter().find(|x| x.at == c.at && t < c.at + x.dur) else {
        *m_next = None;
        return Ok(None);
    };
    let k = t - c.at;
    let w = x.ease.apply(Frac { num: k + 1, den: x.dur + 1 }); // NLEWIPES (SR679): the ease, once, where t is born
    if x.from_black {
        *m_next = None;
        return Ok(Some(VideoMix { kind: x.kind, src: None, src_t: 0, seek: None, t: w }));
    }
    // validate: the outgoing clip ends at the cut, so it is the clip before (clips are ordered and never overlap).
    let o = tr.clips[ci - 1];
    let src_t = o.src_at(t); // STRIACLIPSPEEDTHREE (SR9031): the outgoing's handle at its rate, src_at past its end (1x: src_out + k); STRIAREVERSEHANDLE (SR9130): the one handle tick, both directions (lib.rs tail)
    let seek = seek_for(tl, idx, Kind::Video, o.src, src_t, if k == 0 { v_next } else { *m_next })?;
    *m_next = Some((o.src, o.src_at(t + 1))); // STRIACLIPSPEEDTHREE (SR9031): the outgoing's handle at its rate, src_at past its end (1x: src_t + 1); STRIAREVERSEHANDLE (SR9130): the one handle tick, both directions (lib.rs tail)
    Ok(Some(VideoMix { kind: x.kind, src: Some(o.src), src_t, seek, t: w }))
}

/// NLE3: every transition's outgoing handle lies inside what the index says the source holds.
fn handles_fit(tl: &Timeline, idx: &dyn SourceIndex) -> Result<(), ScheduleError> {
    for tr in &tl.tracks {
        for x in tr.transitions.iter().filter(|x| !x.from_black) {
            if let Some(o) = tr.clips.iter().find(|c| c.end() == x.at) {
                if idx.duration(o.src).is_some_and(|d| o.handle_room(d) < x.dur) { // STRIACLIPSPEEDTHREE (SR9031): the room at the outgoing's rate (1x: src_out + dur > d); STRIAREVERSEHANDLE (SR9130): the one room, both directions (lib.rs tail)
                    return Err(ScheduleError::OutOfSource(o.src));
                }
            }
        }
    }
    Ok(())
}

/// NLE3b: a crossfade's rising weight at timeline edge `t`, Q16: 0 at the cut, [`ENV_ONE`] at `at + dur`.
fn ramp_q16(x: &crate::Crossfade, t: i64) -> u32 {
    ((t - x.at).clamp(0, x.dur) * ENV_ONE as i64 / x.dur.max(1)) as u32
}

/// NLE3b: the UNDER layer of run `t..end` on track `ti`: the outgoing clip `o`'s source at its handle, its gain, the
/// falling ramp (scaled by the outgoing's own envelope at its end: 0 when it faded out). Its continuity is `xnext`.
#[allow(clippy::too_many_arguments)]
fn under_layer(
    tl: &Timeline,
    idx: &dyn SourceIndex,
    ti: usize,
    o: &crate::Clip,
    x: &crate::Crossfade,
    t: i64,
    end: i64,
    xnext: &mut Option<(SourceId, i64)>,
) -> Result<Layer, ScheduleError> {
    let src_t = o.src_at(t); // STRIACLIPSPEEDTHREE (SR9031): the outgoing's handle at its rate, src_at past its end (1x: src_out + (t - at)); STRIAREVERSEHANDLE (SR9130): the one handle tick, both directions (lib.rs tail)
    let seek = seek_for(tl, idx, Kind::Audio, o.src, src_t, *xnext)?;
    *xnext = Some((o.src, o.src_at(end))); // STRIACLIPSPEEDTHREE (SR9031): the outgoing's handle at its rate, src_at past its end (1x: src_t + (end - t)); STRIAREVERSEHANDLE (SR9130): the one handle tick, both directions (lib.rs tail)
    let tail = env_q16(o, o.end()) as i64;
    let fall = |e: i64| (xfade_weight(x.curve, ENV_ONE - ramp_q16(x, e)) as i64 * tail / ENV_ONE as i64) as u32;
    Ok(Layer { track: ti, src: o.src, src_t, seek, gain_cdb: tl.heard_cdb(ti, o.gain_cdb + o.gain_env.peak()), pan_cq8: o.pan_at(t), pan_to: o.pan_at(end), env: genv_scale(o, t, end, [fall(t), fall(end)]) }) // STRIATRACKGAIN (SR864): the outgoing's gain plus its track's; STRIAPANAUTOMATION (SR9050): the pan at both edges
}

/// NLE3cBLACK (LEDGER SR323): the highest video track above the clip winner's (`above`; any when `None`) whose
/// transition TO black spans tick `t`, with that transition.
pub(crate) fn black_over(tl: &Timeline, t: i64, above: Option<usize>) -> Option<(usize, crate::Transition)> { // STRIAKDUR (SR9089): pub(crate), the editor's gap pick reads the one rule
    tl.tracks
        .iter()
        .enumerate()
        .rev()
        .filter(|(i, tr)| tr.kind == Kind::Video && above.is_none_or(|a| *i > a) && tl.active_tracks().any(|a| a == *i)) // STRIATRACKMUTESOLO (SR837): a muted track's to-black does not show
        .find_map(|(i, tr)| tr.transitions.iter().find(|x| x.to_black && x.at <= t && t < x.at + x.dur).map(|x| (i, *x)))
}

/// NLE3cBLACK: the video step at tick `t` of the transition to black `x` on track `ti`: black as its own picture
/// (`src` `None`) under a [`VideoMix`] of the outgoing at its handle `src_out + k`, the incoming (black) weighted
/// `(k + 1) / (dur + 1)`. The outgoing's run continues the previous video step at the cut (`v_next`), then itself.
fn black_step(
    tl: &Timeline,
    idx: &dyn SourceIndex,
    ti: usize,
    x: &crate::Transition,
    t: i64,
    v_next: &mut Option<(SourceId, i64)>,
    m_next: &mut Option<(SourceId, i64)>,
) -> Result<Step, ScheduleError> {
    // validate: the outgoing clip ends at the cut.
    let o = *tl.tracks[ti].clips.iter().find(|c| c.end() == x.at).ok_or(ScheduleError::Invalid(EditError::Transition))?;
    let k = t - x.at;
    let src_t = o.src_at(t); // STRIACLIPSPEEDTHREE (SR9031): the outgoing's handle at its rate, src_at past its end (1x: src_out + k); STRIAREVERSEHANDLE (SR9130): the one handle tick, both directions (lib.rs tail)
    let seek = seek_for(tl, idx, Kind::Video, o.src, src_t, if k == 0 { *v_next } else { *m_next })?;
    (*v_next, *m_next) = (None, Some((o.src, o.src_at(t + 1)))); // STRIACLIPSPEEDTHREE (SR9031): the outgoing's handle at its rate, src_at past its end (1x: src_t + 1); STRIAREVERSEHANDLE (SR9130): the one handle tick, both directions (lib.rs tail)
    let vmix = VideoMix { kind: x.kind, src: Some(o.src), src_t, seek, t: x.ease.apply(Frac { num: k + 1, den: x.dur + 1 }) }; // NLEWIPES (SR679): the ease
    Ok(Step { kind: Kind::Video, track: Some(ti), src: None, src_t: 0, out_t: t, len: 1, seek: None, vmix: Some(vmix), stack: NO_STACK })
}

// ── NLE6MIXAUDIO (rmbp-ledger B953): the ONE audio slot rule (Stria's render and the kernel Player's EDL feed) ──────

impl AudioRun {
    /// Layer `li` is a crossfade's UNDER layer (the outgoing at its handle): the next layer is of the same track (NLE3b's
    /// order, under before incoming). It plays from its own decoder slot and, in the kernel, its own mixer source.
    pub fn under(&self, li: usize) -> bool {
        self.layers.get(li + 1).is_some_and(|m| self.layers.get(li).is_some_and(|l| m.track == l.track))
    }
}

// ---- NLEXFADEPOWER (LEDGER SR678): the ONE crossfade weight and its quarter-wave table (named tail block) ----

/// Q16 `sin(pi/2 * i / 256)`, `i` in `0..=256` (`QSIN[256] == ENV_ONE`): ONE quarter-wave table, built at compile time.
const QSIN: [u32; 257] = qsin_table();

/// The quarter-wave table by an integer Taylor series in Q60 (`i128`, no float): `sin x = x - x^3/3! + x^5/5! - ...` to
/// the x^23 term (the remainder is under 2^-60 for `x <= pi/2`), rounded to Q16. Each entry is `round(sin * 65536)`.
const fn qsin_table() -> [u32; 257] {
    const ONE: i128 = 1 << 60;
    const HALF_PI: i128 = 1_811_004_864_519_280_711; // round(pi / 2 * 2^60)
    let mut t = [0u32; 257];
    let mut i = 0;
    while i < 257 {
        let x = HALF_PI * i as i128 / 256;
        let x2 = x * x / ONE;
        let (mut term, mut sum, mut n) = (x, x, 1i128);
        while n < 12 {
            term = -term * x2 / ONE / ((2 * n) * (2 * n + 1));
            sum += term;
            n += 1;
        }
        t[i] = ((sum + (1 << 43)) >> 44) as u32;
        i += 1;
    }
    t
}

/// Q16 `sin(pi/2 * p / ENV_ONE)` for a phase `p` in `0..=ENV_ONE` (clamped), linear between the table's entries.
fn qsin(p: u32) -> u32 {
    let p = p.min(ENV_ONE);
    let (i, f) = ((p >> 8) as usize, p & 255);
    if i == 256 {
        return QSIN[256];
    }
    QSIN[i] + (((QSIN[i + 1] - QSIN[i]) * f + 128) >> 8)
}

/// NLEXFADEPOWER: THE crossfade weight (Q16) at the linear phase `p` (Q16, 0 at the cut, [`ENV_ONE`] at its end, clamped):
/// [`crate::Curve::Linear`] is `p` itself (NLE3b's ramp, unchanged), [`crate::Curve::EqualPower`] is `sin(pi p / 2)` from the
/// quarter-wave table. The rising weight is `xfade_weight(c, p)`, the falling one `xfade_weight(c, ENV_ONE - p)` (cos).
pub fn xfade_weight(curve: crate::Curve, p: u32) -> u32 {
    match curve {
        crate::Curve::Linear => p.min(ENV_ONE),
        crate::Curve::EqualPower => qsin(p),
    }
}

/// The rising weight of fade `x` at timeline edge `e`.
fn rise(x: &crate::Crossfade, e: i64) -> u32 {
    xfade_weight(x.curve, ramp_q16(x, e))
}

/// The run key's fade word for a tick inside fade `x` (or none): -1 outside, 0 a linear fade (one run per span), and
/// `t + 1` an equal-power one (one run per tick, so every edge carries its own weight).
fn xpiece(x: Option<crate::Crossfade>, t: i64, q: i64) -> i64 {
    match x {
        None => -1,
        Some(x) if x.curve == crate::Curve::EqualPower => word(t, q), // AUDIO-RUNS-CURVE-FINE (SR1481): `t + 1` at q = 1
        Some(_) => 0,
    }
}

/// A gap tick `t` of audio track `ti` inside a fade to silence: keyed as the outgoing clip (segment 3, past its end).
fn black_key(tl: &Timeline, ti: usize, t: i64, q: i64) -> Option<(usize, u8, i64)> {
    let tr = &tl.tracks[ti];
    let ci = tr.clips.iter().rposition(|c| c.end() <= t)?;
    let x = tl.fade_to_silence(ti, ci).filter(|x| x.at <= t && t < x.at + x.dur)?;
    Some((ci, 3, env_piece(&tr.clips[ci], t, xpiece(Some(x), t, q), q))) // STRIAGAINENVCURVE (SR9083): the tail breaks per tick in a ramp
}

/// A run `t..end` of clip `ci` on track `ti` lying past the clip's end (a fade to silence): its envelope `env` scaled down
/// by the falling weight at both edges. Any other run's `env` comes back as it was.
fn tail_env(tl: &Timeline, ti: usize, ci: usize, t: i64, end: i64, env: [u32; 2]) -> [u32; 2] {
    match tl.fade_to_silence(ti, ci).filter(|x| t >= x.at) {
        Some(x) => {
            let fall = |e: i64| xfade_weight(x.curve, ENV_ONE - ramp_q16(&x, e));
            [env[0].min(fall(t)), env[1].min(fall(end))]
        }
        None => env,
    }
}

// ---- STRIAOPACITY (LEDGER SR868): a non-opaque winner mixes the video track below (named tail block) ----

/// STRIAOPACITY: the video step's mix at tick `t` for the winner, clip `ci` of track `ti`, given `vmix` (its transition's,
/// from [`vmix_for`]). An opaque clip returns `vmix` untouched, before any run state moves (an opaque timeline schedules
/// as it did). A non-opaque one is a Dissolve [`VideoMix`] at `opacity / 100` whose outgoing is the highest video track
/// below with a clip at `t` (its own source tick; black when none): that run continues the mix run when it is the same
/// source (`prev.1`, the mix run's continuation BEFORE [`vmix_for`] reset it), else the live run (`prev.0`, so the first overlay tick hands the lower track's live run to the mix
/// slot through [`crate::vmix::take_outgoing`]). Refused by name ([`ScheduleError::Opacity`]): a transition on the
/// non-opaque clip's own cut, a lower clip that is not opaque or lies in its own transition, and a transition TO black
/// between the two.
#[allow(clippy::too_many_arguments)]
fn opacity_mix(
    tl: &Timeline,
    idx: &dyn SourceIndex,
    ti: usize,
    ci: usize,
    t: i64,
    vmix: Option<VideoMix>,
    prev: (Option<(SourceId, i64)>, Option<(SourceId, i64)>),
    m_next: &mut Option<(SourceId, i64)>,
) -> Result<Option<VideoMix>, ScheduleError> {
    let c = tl.tracks[ti].clips[ci];
    if c.opacity_at(t) == crate::OPAQUE && !c.placed() && !keep_lower(tl, ti, ci, t, vmix.is_some()) { // STRIAPOSITIONSCALE (SR879): a placed clip is the two-layer case too; STRIAOPACITYKEYS (SR9048): the percent at this tick (`Clip::opacity_at`, lib.rs tail); STRIAOPACITYRUN (SR9135): an opaque tick between two dips keeps the lower run (file tail).
        return Ok(vmix);
    }
    if vmix.is_some() && c.placed() { return Err(ScheduleError::Xform(c.src)); } if vmix.is_some() { // STRIAPOSITIONSCALE (SR879): a placed clip over a transition, named
        return Err(ScheduleError::Opacity(c.src));
    }
    let lower = below(tl, ti, t);
    if black_over(tl, t, lower.map(|l| l.0)).is_some_and(|(i, _)| i < ti) {
        return Err(ScheduleError::Opacity(c.src));
    }
    let w = Frac { num: c.opacity_at(t) as i64, den: 100 }; // STRIAOPACITYKEYS (SR9048): the weight follows the points
    let Some((li, lci)) = lower else {
        *m_next = None;
        return Ok(Some(VideoMix { kind: TransitionKind::Dissolve, src: None, src_t: 0, seek: None, t: w }));
    };
    let lc = tl.tracks[li].clips[lci];
    if lc.placed() { return Err(ScheduleError::Xform(c.src)); } if tl.tracks[li].transitions.iter().any(|x| x.at == lc.at && t < lc.at + x.dur) { // SR9837: SR9066 STRIASTACK dropped the lower-opacity refusal (stack_under carries a non-opaque lower); the fold had re-laid it with SR9048's opacity_at
        return Err(ScheduleError::Opacity(c.src));
    }
    let src_t = lc.src_in + (t - lc.at);
    let prev = match prev.1 {
        Some(m) if m.0 == lc.src => Some(m),
        _ => prev.0,
    };
    let seek = seek_for(tl, idx, Kind::Video, lc.src, src_t, prev)?;
    *m_next = Some((lc.src, src_t + 1));
    Ok(Some(VideoMix { kind: TransitionKind::Dissolve, src: Some(lc.src), src_t, seek, t: w }))
}

/// STRIAOPACITY: the highest video track below track `ti` with a clip at tick `t`: (track index, clip index).
pub(crate) fn below(tl: &Timeline, ti: usize, t: i64) -> Option<(usize, usize)> {
    tl.tracks[..ti].iter().enumerate().rev().filter(|(_, tr)| tr.kind == Kind::Video).find_map(|(i, _)| tl.clip_at(i, t).map(|c| (i, c)))
}

// ---- STRIAPAN (LEDGER SR861): the ONE constant-power pan law over the quarter-wave table (named tail block) ----

/// STRIAPAN: THE pan law: the (left, right) weights (Q16, [`ENV_ONE`] = unity) of a clip at pan `pan_cq8`, constant power
/// over the same quarter-wave sine as [`xfade_weight`]: the phase `p = (pan + 127) * ENV_ONE / 254` (-128 is -127), and
/// `[sin(pi/2 (1 - p)), sin(pi/2 p)]`. Hard left `[ENV_ONE, 0]`, centre `[46341, 46341]` (-3.01 dB each side), hard right
/// `[0, ENV_ONE]`; `L^2 + R^2 = ENV_ONE^2` within the table's interpolation. Stria's `mix_into` divides by the centre (the
/// "-3 dB compensated" form: centre unity, the hard side +3.01 dB on its own channel).
pub fn pan_q16(pan_cq8: i8) -> [u32; 2] {
    let p = ((pan_cq8.max(-127) as i64 + 127) * ENV_ONE as i64 / 254) as u32;
    [qsin(ENV_ONE - p), qsin(p)]
}
// ---- STRIAOPACITYNEXT (LEDGER SR993): the lower run hands back after an opacity overlay (named tail block) ----
// NLE-OPACITY-HANDBACK. While a non-opaque clip overlays the track below, `opacity_mix` keeps the lower clip's run in the
// mix slot (`m_next`). At the first plain tick after the overlay the lower clip wins again at exactly the tick that run
// would continue at: the step's continuing reference is then that run (no seek), and `vmix::take_outgoing` moves it back
// to the live slot for both consumers (Stria's render, the kernel Player). Only when the live run (`v_next`) is of ANOTHER
// source: a stack of one reel on both tracks keeps its seek (the consumers could not tell the two runs apart).

/// STRIAOPACITYNEXT: the reference [`seek_for`] compares a video step against: `m0` (the mix run before this tick) when the
/// step mixes nothing, `m0` continues at `at` exactly and `v_next` is of another source; else `v_next`.
fn hand_back_prev(mixing: bool, m0: Option<(SourceId, i64)>, v_next: Option<(SourceId, i64)>, at: (SourceId, i64)) -> Option<(SourceId, i64)> {
    if !mixing && m0 == Some(at) && v_next.map(|v| v.0) != Some(at.0) {
        return m0;
    }
    v_next
}

// ---- STRIAKPAN (LEDGER SR9015): the per-channel pan factor both faces apply (named tail block) ----

/// STRIAKPAN: THE per-channel factor (Q16, 65536 = unity) a layer's samples are multiplied by, lifted from Stria's
/// `nle::pan_mix` so the kernel Player's sound road applies the same rule: on two channels [`pan_q16`] divided by its
/// centre (the "-3 dB compensated" form: centre exactly unity, so a centred clip mixes byte-identically; hard to one side
/// +3.01 dB on that channel and silence on the other, still constant power). One channel (no sides) or more than two
/// (NLE-PAN-SURROUND): unity, pan does nothing.
pub fn pan_mix_q16(pan_cq8: i8, ch: usize) -> [i64; 2] {
    if ch != 2 {
        return [65536; 2];
    }
    let (w, c) = (pan_q16(pan_cq8), pan_q16(0)[0] as i64);
    [w[0] as i64 * 65536 / c, w[1] as i64 * 65536 / c]
}
// ---- STRIAKSPEED (LEDGER SR9012): the speed a layer plays at, and its effective rate (named tail block) ----
// Lifted from Stria's render (nle.rs, STRIACLIPSPEED SR829) so the kernel Player's EDL feed calls the SAME rule: a layer of a
// clip at `rate_q16` plays at that speed, pitch following it as a tape does (its `n` output samples are asked at the
// EFFECTIVE rate `round(out_rate * 0x1_0000 / q)`); a crossfade's under layer and a handle past the clip's end play 1x.

impl AudioRun {
    /// The speed layer `li` plays at (Q16.16): the outgoing's (`handle_rate`, SR9031) for an under layer or one no clip of its source covers at the run's first
    /// tick (a handle past the clip's end), else that clip's `rate_q16`.
    pub fn layer_rate(&self, tl: &Timeline, li: usize) -> u32 {
        let Some(l) = self.layers.get(li) else { return 0x1_0000 }; if let Some(o) = self.handle_clip(tl, li) { return o.rate_q16; } // STRIAKRATED (SR9179) / STRIAREVERSERATE (SR9152): a handle layer at its outgoing's rate (the merge 5d89e05d5 hand line)
        if self.under(li) {
            return handle_rate(tl, l.track, l.src, self.out_t); // STRIACLIPSPEEDTHREE (SR9031): the outgoing's rate, not 1x
        }
        tl.clip_at(l.track, self.out_t).map(|ci| tl.tracks[l.track].clips[ci]).filter(|c| c.src == l.src).map_or_else(|| handle_rate(tl, l.track, l.src, self.out_t), |c| c.rate_q16) // STRIACLIPSPEEDTHREE (SR9031): a handle past the clip's end plays at its rate
    }
}

/// The effective sample rate a layer at speed `q` (Q16.16) is asked at so its samples, played at `rate`, cover `q` times the
/// 1x source span: `round(rate * 0x1_0000 / q)`, at least 1; `q` 0 or 1x is `rate` itself.
pub fn rated_hz(rate: u32, q: u32) -> u32 {
    if q == 0x1_0000 || q == 0 {
        return rate;
    }
    ((rate as u64 * 0x1_0000 + q as u64 / 2) / q as u64).clamp(1, u32::MAX as u64) as u32
}
// ---- STRIACLIPSPEEDTHREE (LEDGER SR9031): the speed a handle plays at (named tail block) ----
// A transition's outgoing handle, a crossfade's UNDER layer and a fade-to-silence tail are the outgoing clip's source read
// through THE `Clip::src_at` past its `end()`, so they play at that clip's rate: the clip of the layer's source on its track
// that ends at or before the run's first tick (the last such one) names it.

/// STRIACLIPSPEEDTHREE: the rate (Q16.16) a handle of source `src` on track `track` plays at in a run starting at tick `t`:
/// that of the last clip of `src` there ending at or before `t`; 1x when none does.
pub fn handle_rate(tl: &Timeline, track: usize, src: SourceId, t: i64) -> u32 {
    tl.tracks.get(track).and_then(|tr| tr.clips.iter().rev().find(|c| c.src == src && c.end() <= t)).map_or(0x1_0000, |c| c.rate_q16)
}

// ---- STRIAPANAUTOMATION (LEDGER SR9050): the run split at an automated clip's pan (named tail block) ----

/// STRIAPANAUTOMATION: per audio track (`tracks`), the pan at tick `t` of the clip there when it carries pan points, else
/// `None`. `audio_runs` breaks a run where this changes (beside its fade key), so between two edges an automated pan is
/// linear and each [`Layer`] carries its true value at both edges; with no points anywhere every entry is `None` and the
/// runs are exactly the unautomated ones. A crossfade's under layer reads its own curve at its edges without a split of
/// its own (NLE-PAN-AUTO-UNDER).
fn pan_piece(tl: &Timeline, tracks: &[usize], t: i64) -> Vec<Option<i8>> {
    tracks
        .iter()
        .map(|&ti| {
            let c = tl.clip_at(ti, t).map(|ci| &tl.tracks[ti].clips[ci])?;
            (c.pan_keys.n > 0).then(|| c.pan_at(t))
        })
        .collect()
}
// ---- STRIAGAINENVELOPE (LEDGER SR9047): a clip's gain envelope through the layer's one gain and edge envelope (named tail block) ----
// No second ramp: a layer keeps ONE gain and the linear envelope at its two edges that every renderer interpolates. A clip
// with gain points is heard at `gain_cdb + peak` (the envelope's largest offset) and each edge of its envelope is scaled
// down by `cdb_q16(at(edge) - peak)` (<= ENV_ONE). Inside a RAMPING segment (two neighbouring points of different value)
// the run key breaks at every tick, as an equal-power span does, so every edge carries the exact dB value; a flat stretch
// stays one run. An empty envelope keys and scales nothing: the runs are byte-identical. The under layer of a crossfade
// and a fade-to-silence tail follow the envelope per tick through the same piece rule and scaling (SR9083).

/// The run key's fade word with clip `c`'s envelope: `t + 1` (one run per tick) inside a ramping segment, else `xp`.
fn env_piece(c: &crate::Clip, t: i64, xp: i64, q: i64) -> i64 {
    if c.gain_env.ramps_over(c.key_tick(t), c.key_tick(t + 1)) { word(t, q) } else { xp } // SR1481: `t + 1` at q = 1 // STRIAGAINENVRATE (SR10009): a ramp met anywhere in the source span the tick plays (lib.rs tail)
}

/// Run `t..end` of clip `c`: its edge envelope `env` scaled by the gain points relative to their peak.
fn genv_scale(c: &crate::Clip, t: i64, end: i64, env: [u32; 2]) -> [u32; 2] {
    if c.gain_env.is_empty() {
        return env;
    }
    let peak = c.gain_env.peak();
    let k = |e: i64, v: u32| (v as u64 * cdb_q16(c.gain_env.at(c.key_tick(e)) - peak) as u64 / ENV_ONE as u64) as u32;
    [k(t, env[0]), k(end, env[1])]
}

/// A gain in centi-dB as a Q16 factor, rounded: `round(10^(cdb / 2000) * 65536)` (0 cdB = [`ENV_ONE`] exactly), through
/// math_core (timeline_core's math dependency). audio_core's `ramp::gain_q16` is the same formula (NLE-GAIN-ENV-ONE-DB owed:
/// one dB-to-linear for both crates).
pub fn cdb_q16(cdb: i32) -> u32 {
    if cdb == 0 {
        return ENV_ONE;
    }
    let v = math_core::pow(10.0, cdb as f64 / 2000.0) * ENV_ONE as f64;
    math_core::round(v).clamp(0.0, u32::MAX as f64) as u32
}

#[cfg(test)]
mod striagainenvelope_tests {
    use super::*;
    use crate::{Clip, GainEnv, Timeline};

    struct Idx;
    impl SourceIndex for Idx {
        fn duration(&self, _: SourceId) -> Option<i64> {
            Some(100)
        }
        fn keyframe_ns(&self, _: SourceId, _: Kind, ns: i64) -> Option<i64> {
            Some(ns)
        }
    }

    fn one(c: Clip) -> Timeline {
        let mut tl = Timeline::new(25);
        let s = tl.add_source("A", 100);
        let a = tl.add_track(Kind::Audio);
        tl.tracks[a].clips.push(Clip { src: s, ..c });
        tl
    }

    /// M3: no points: one run at the flat gain; a ramp -6 dB at source tick 10 to 0 dB at 14 breaks per tick there,
    /// each edge the exact dB value under a gain of the peak (0); a flat -6 dB pair is one run at gain -600, env full.
    #[test]
    fn striagainenvelope_runs() {
        let c = Clip::new(SourceId(0), 0, 20, 0);
        let plain = audio_runs(&one(c), 0..20, &Idx).unwrap();
        assert_eq!(plain.len(), 1);
        assert_eq!((plain[0].layers[0].gain_cdb, plain[0].layers[0].env), (0, [ENV_ONE, ENV_ONE]));
        let ramp = GainEnv::EMPTY.with(10, -600).unwrap().with(14, 0).unwrap();
        let r = audio_runs(&one(Clip { gain_env: ramp, ..c }), 0..20, &Idx).unwrap();
        let spans: Vec<(i64, i64)> = r.iter().map(|x| (x.out_t, x.len)).collect();
        assert_eq!(spans, [(0, 10), (10, 1), (11, 1), (12, 1), (13, 1), (14, 6)]);
        assert!(r.iter().all(|x| x.layers[0].gain_cdb == 0));
        assert_eq!(r[0].layers[0].env, [cdb_q16(-600), cdb_q16(-600)]);
        assert_eq!(r[1].layers[0].env, [cdb_q16(-600), cdb_q16(-450)]);
        assert_eq!(r[4].layers[0].env, [cdb_q16(-150), ENV_ONE]);
        assert_eq!(r[5].layers[0].env, [ENV_ONE, ENV_ONE]);
        assert_eq!(r[1].layers[0].seek, None, "the per-tick runs continue the source");
        let flat = GainEnv::EMPTY.with(2, -600).unwrap().with(8, -600).unwrap();
        let f = audio_runs(&one(Clip { gain_env: flat, ..c }), 0..20, &Idx).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].layers[0].gain_cdb, f[0].layers[0].env), (-600, [ENV_ONE, ENV_ONE]));
        assert_eq!(cdb_q16(0), ENV_ONE);
        assert!((32_700..=32_900).contains(&cdb_q16(-602)), "{}", cdb_q16(-602));
    }
}
// ---- STRIAKOPACITY (LEDGER SR9013): a step's layer opacity (named tail block) ----

/// STRIAKOPACITY: the percent of step `s`'s winning clip when the step mixes the track below by opacity: `s` carries a
/// [`VideoMix`] and its winner (clip at `s.out_t` on `s.track`) is below [`crate::OPAQUE`]. [`opacity_mix`] refuses a
/// transition on a non-opaque cut, so such a mix is always the opacity one. `None` for a transition, a gap, an opaque
/// winner, an audio step. The kernel Player names an opacity tick's mix on its wire by it.
pub fn step_opacity(tl: &Timeline, s: &Step) -> Option<u8> {
    s.vmix?;
    let ti = s.track?;
    let c = tl.tracks.get(ti)?.clips.get(tl.clip_at(ti, s.out_t)?)?;
    (c.opacity < crate::OPAQUE).then_some(c.opacity)
}
// ---- STRIASTACK (LEDGER SR9066): the full visible stack under a non-opaque winner (named tail block) ----
// NLE-OPACITY-STACK. `opacity_mix` mixes the layer right below the winner (`Step::vmix`, at the winner's opacity). When
// that layer is itself below [`crate::OPAQUE`], the layers under it ride [`Step::stack`], BOTTOM TO TOP from index 0: each
// a Dissolve [`VideoMix`] whose `t` is the opacity of the layer sitting on it (vmix's own meaning), index 0 black
// (`src: None`) when the lowest non-opaque layer has nothing under it. Each index keeps its own run ([`seek_for`] against
// that index's previous continuation); a step without index `j` drops run `j` ([`crate::vmix::take_stack`]). A two-layer
// step carries [`NO_STACK`], so every two-layer schedule is byte-identical.

/// STRIASTACK: how many layers a step carries under `vmix`'s source (four layers in all with the winner and `vmix`).
pub const STACK_UNDER: usize = 2;

/// STRIASTACK: the empty stack (every step of a timeline with at most two visible layers).
pub const NO_STACK: [Option<VideoMix>; STACK_UNDER] = [None; STACK_UNDER];

/// STRIASTACK: a layer clip's opacity at tick `t`: the ONE opacity read of [`stack_under`].
fn layer_opacity(c: &crate::Clip, _t: i64) -> u8 {
    c.opacity
}

/// STRIASTACK: the stack under the winner (clip `ci` of track `ti`) at tick `t`, bottom to top; `s_next` holds each
/// index's continuation and is rewritten for the next tick. Refused by name ([`ScheduleError::Opacity`] of the winner's
/// source): a transition TO black between a non-opaque layer and the one under it, a layer clip inside its own transition,
/// and a stack deeper than [`STACK_UNDER`] under `vmix`.
fn stack_under(
    tl: &Timeline,
    idx: &dyn SourceIndex,
    ti: usize,
    ci: usize,
    t: i64,
    s_next: &mut [Option<(SourceId, i64)>; STACK_UNDER],
) -> Result<[Option<VideoMix>; STACK_UNDER], ScheduleError> {
    let top = tl.tracks[ti].clips[ci];
    let mut down = NO_STACK; // top to bottom
    let mut n = 0;
    let mut at = if layer_opacity(&top, t) == crate::OPAQUE { None } else { below(tl, ti, t) };
    while let Some((li, lci)) = at {
        let lc = tl.tracks[li].clips[lci];
        let pct = layer_opacity(&lc, t);
        if pct == crate::OPAQUE {
            break;
        }
        let lower = below(tl, li, t);
        if n == STACK_UNDER || black_over(tl, t, lower.map(|l| l.0)).is_some_and(|(i, _)| i < li) {
            return Err(ScheduleError::Opacity(top.src));
        }
        let w = Frac { num: pct as i64, den: 100 };
        down[n] = Some(match lower {
            None => VideoMix { kind: TransitionKind::Dissolve, src: None, src_t: 0, seek: None, t: w },
            Some((l2, c2)) => {
                let c = tl.tracks[l2].clips[c2];
                if tl.tracks[l2].transitions.iter().any(|x| x.at == c.at && t < c.at + x.dur) {
                    return Err(ScheduleError::Opacity(top.src));
                }
                VideoMix { kind: TransitionKind::Dissolve, src: Some(c.src), src_t: c.src_in + (t - c.at), seek: None, t: w }
            }
        });
        n += 1;
        at = lower;
    }
    let mut stack = NO_STACK;
    for k in 0..n {
        let mut m = down[n - 1 - k].expect("filled above");
        if let Some(src) = m.src {
            m.seek = seek_for(tl, idx, Kind::Video, src, m.src_t, s_next[k])?;
        }
        stack[k] = Some(m);
    }
    for (k, next) in s_next.iter_mut().enumerate() {
        *next = stack[k].and_then(|m| m.src.map(|src| (src, m.src_t + 1)));
    }
    Ok(stack)
}
// ---- STRIASPEEDREVERSE (LEDGER SR9067): the clip a mix layer plays (named tail block) ----
impl AudioRun {
    /// STRIASPEEDREVERSE: the clip layer `li` plays: `None` for an under layer (a crossfade's outgoing handle) or one no clip
    /// of its source covers at the run's first tick (a handle past the clip's end), else that covering clip. The host's
    /// reversed take reads its `reverse` / `rate_q16` here.
    pub fn layer_clip(&self, tl: &Timeline, li: usize) -> Option<crate::Clip> {
        let l = self.layers.get(li)?;
        if self.under(li) {
            return None;
        }
        tl.clip_at(l.track, self.out_t).map(|ci| tl.tracks[l.track].clips[ci]).filter(|c| c.src == l.src)
    }
}

// ---- STRIAGAINENVCURVE (LEDGER SR9083): the crossfade's under layer follows the outgoing's envelope (named tail block) ----
// Inside a crossfade with a clip partner the run key breaks at every tick where the OUTGOING clip's envelope ramps at its
// handle tick (`key_tick`, the clip's own clock past its end: the outgoing ends at the cut; STRIAGAINENVRATE SR10009: over the span the tick plays), the same piece rule as [`env_piece`]; `under_layer` hears it at
// `gain_cdb + peak` with each edge through [`genv_scale`]. An empty envelope never breaks a run.

/// The run key's fade word `xp` at tick `t` of clip `ci` on track `ti`: `t + 1` inside a crossfade whose outgoing clip's
/// envelope ramps at that tick, else `xp`.
fn under_piece(tl: &Timeline, ti: usize, ci: usize, t: i64, xp: i64, q: i64) -> i64 {
    let x = tl.crossfade_at(ti, ci).filter(|x| x.partner == crate::Partner::Clip && t < x.at + x.dur);
    match x {
        Some(_) if tl.tracks[ti].clips[ci - 1].gain_env.ramps_over(tl.tracks[ti].clips[ci - 1].key_tick(t), tl.tracks[ti].clips[ci - 1].key_tick(t + 1)) => word(t, q), // SR1481: `t + 1` at q = 1. STRIAGAINENVRATE (SR10009): the outgoing's span (lib.rs tail)
        _ => xp,
    }
}

#[cfg(test)]
mod striagainenvcurve_tests {
    use super::*;
    use crate::{AudioXfade, Clip, Curve, GainEnv, Timeline};

    struct Idx;
    impl SourceIndex for Idx {
        fn duration(&self, _: SourceId) -> Option<i64> {
            Some(100)
        }
        fn keyframe_ns(&self, _: SourceId, _: Kind, ns: i64) -> Option<i64> {
            Some(ns)
        }
    }

    /// A1: `o` at 0..10 (source 0..10), `i` at 10..20 (source 50..60), a linear explicit crossfade of 4 on the cut.
    fn xf(env: GainEnv) -> Timeline {
        let mut tl = Timeline::new(25);
        let s = tl.add_source("A", 100);
        let a = tl.add_track(Kind::Audio);
        tl.tracks[a].clips = alloc::vec![Clip { gain_env: env, ..Clip::new(s, 0, 10, 0) }, Clip::new(s, 50, 60, 10)];
        tl.audio_xfades.push(AudioXfade { track: a, at: 10, dur: 4, curve: Curve::Linear });
        tl
    }

    /// M3: an equal-power ramp keys per tick with each edge the curve's dB value; the outgoing's ramp on its handle
    /// (source ticks 10..14) breaks the crossfade per tick and the under layer carries the exact value at both edges under
    /// a gain of the peak; with no point the runs are the plain ones.
    #[test]
    fn striagainenvcurve_runs() {
        let mut tl = Timeline::new(25);
        let s = tl.add_source("A", 100);
        let a = tl.add_track(Kind::Audio);
        let q = GainEnv::EMPTY.with(10, -600).unwrap().with(14, 0).unwrap().curved(Curve::EqualPower);
        tl.tracks[a].clips.push(Clip { gain_env: q, ..Clip::new(s, 0, 20, 0) });
        let r = audio_runs(&tl, 0..20, &Idx).unwrap();
        let spans: Vec<(i64, i64)> = r.iter().map(|x| (x.out_t, x.len)).collect();
        assert_eq!(spans, [(0, 10), (10, 1), (11, 1), (12, 1), (13, 1), (14, 6)]);
        assert_eq!(r[2].layers[0].env, [cdb_q16(q.at(11)), cdb_q16(q.at(12))]);
        assert!(q.at(11) > -450, "equal-power rises faster than linear");

        let plain = audio_runs(&xf(GainEnv::EMPTY), 0..20, &Idx).unwrap();
        assert_eq!(plain.iter().map(|x| (x.out_t, x.len)).collect::<Vec<_>>(), [(0, 10), (10, 4), (14, 6)]);
        let ramp = GainEnv::EMPTY.with(10, -600).unwrap().with(14, 0).unwrap();
        let h = audio_runs(&xf(ramp), 0..20, &Idx).unwrap();
        assert_eq!(h.iter().map(|x| (x.out_t, x.len)).collect::<Vec<_>>(), [(0, 10), (10, 1), (11, 1), (12, 1), (13, 1), (14, 6)]);
        let under = h[2].layers[0];
        assert!(h[2].under(0));
        let fall = |e: i64| ENV_ONE - ((e - 10) * ENV_ONE as i64 / 4) as u32;
        let k = |v: u32, cdb: i32| (v as u64 * cdb_q16(cdb) as u64 / ENV_ONE as u64) as u32;
        assert_eq!((under.gain_cdb, under.env), (0, [k(fall(11), -450), k(fall(12), -300)]));
        assert_eq!(h[0].layers[0].env, [cdb_q16(-600), cdb_q16(-600)], "the body before the handle: held");
        let inc = h[2].layers[1];
        assert_eq!((inc.gain_cdb, inc.env), (0, [ENV_ONE / 4, ENV_ONE / 2]), "the incoming: its linear rise, untouched");
    }
}

// ---- STRIAPANAUTOWRITE (LEDGER SR9084): the under layer's run split at a keyed outgoing clip's pan (named tail block) ----

/// STRIAPANAUTOWRITE: per audio track (`tracks`), the pan at tick `t` of the OUTGOING clip under a clip-to-clip crossfade
/// there when that outgoing clip carries pan points, else `None`. `audio_runs` breaks a run where this changes (beside
/// SR9050's [`pan_piece`] for the winner), so the under layer's pan is linear between its two edges; with no keyed outgoing
/// clip every entry is `None` and the runs are exactly as before.
fn under_pan_piece(tl: &Timeline, tracks: &[usize], t: i64) -> Vec<Option<i8>> {
    tracks
        .iter()
        .map(|&ti| {
            let ci = tl.clip_at(ti, t)?;
            tl.crossfade_at(ti, ci).filter(|x| t < x.at + x.dur && x.partner == crate::Partner::Clip)?;
            let o = tl.tracks[ti].clips.get(ci.checked_sub(1)?)?;
            (o.pan_keys.n > 0).then(|| o.pan_at(t))
        })
        .collect()
}

// ---- STRIASTACKTOOL (LEDGER SR9093): the visible layer count of a step and its stack text (named tail block) ----
// NLE-STACK-TOOL / NLE-STACK-FACE. ONE pure reader of [`Step::stack`] for its two view-only consumers: tools/nle `schedule`
// appends [`stack_line`] to a stack step's line, and Stria's face names [`Step::layers`] on its message row. A step with
// [`NO_STACK`] prints and shows what it always did.

impl Step {
    /// STRIASTACKTOOL: the visible layers of this step: the winner, `vmix`'s layer, and each filled [`Step::stack`] entry.
    pub fn layers(&self) -> usize {
        1 + self.vmix.is_some() as usize + self.stack.iter().flatten().count()
    }
}

/// STRIASTACKTOOL: `layers=<n> stack=<e>,..` bottom to top, each `<e>` = `<reel>:<src_t>@<num>/<den>` (`BL:0` for black,
/// the EDL's own word); `None` for a step with [`NO_STACK`] and no `vmix` (STRIASTACKPAINT SR9119: `layers=2 vmix=<e>` with one).
pub fn stack_line(tl: &Timeline, s: &Step) -> Option<alloc::string::String> {
    if s.stack == NO_STACK {
        return s.vmix.map(|m| alloc::format!("layers={} vmix={}", s.layers(), mix_entry(tl, &m))); // STRIASTACKPAINT (SR9119): a two-layer step's vmix layer (file tail)
    }
    let es: Vec<alloc::string::String> = s
        .stack
        .iter()
        .flatten()
        .map(|m| mix_entry(tl, m)) // STRIASTACKPAINT (SR9119): the ONE entry text (file tail)
        .collect();
    Some(alloc::format!("layers={} stack={}{}", s.layers(), es.join(","), s.vmix.map_or_else(alloc::string::String::new, |m| alloc::format!(" vmix={}", mix_entry(tl, &m))))) // STRIAKSTACKPAINT (SR9143): a stack step names its vmix layer last (file tail)
}

// ---- STRIASTACKPAINT (LEDGER SR9119): the one entry text of a mixed layer (named tail block) ----
// NLE-STACK-VMIX-PRINT. [`stack_line`] writes every layer it names through [`mix_entry`]: each [`Step::stack`] entry of a
// stack step, and `vmix`'s layer of a two-layer step (a transition or a non-opaque winner): `layers=2 vmix=<e>`. A stack
// step's line is unchanged; a step with neither prints nothing.

/// STRIASTACKPAINT: `<reel>:<src_t>@<num>/<den>`, or `BL:0@<num>/<den>` for black (the EDL's own word).
pub fn mix_entry(tl: &Timeline, m: &VideoMix) -> alloc::string::String {
    match m.src {
        Some(id) => alloc::format!("{}:{}@{}/{}", tl.source(id).map_or_else(|| alloc::format!("{}", id.0), |x| x.reel.clone()), m.src_t, m.t.num, m.t.den),
        None => alloc::format!("BL:0@{}/{}", m.t.num, m.t.den),
    }
}

// ---- STRIASTACKKERNEL (LEDGER SR9092): a layer that changes slot as a stack forms or shrinks continues its run (named tail block) ----
// NLE-STACK-HANDOFF. A step's video layers sit in SLOTS: 0 the step's own source, 1 `vmix`, 2.. `stack` bottom to top
// ([`slots`], the ONE order the schedule and `vmix::hand_stack` share). When a stack forms (a third layer arrives) or
// shrinks, a layer moves between slots; the per-slot rules above would reopen it at its keyframe. [`stack_handoff`]
// clears that seek when the layer continues the ONE previous slot that held its source at exactly its tick, and only on
// a step that carries a stack or follows one, so every two-layer schedule is byte-identical. A source named by two
// slots (one reel on two layers) keeps its seeks: the consumers could not tell the two runs apart (SR993's caution).

/// STRIASTACKKERNEL: a video step's slot count: its own source, `vmix`, and [`STACK_UNDER`] stack layers.
pub const SLOTS: usize = 2 + STACK_UNDER;

/// STRIASTACKKERNEL: `(source, source tick, seek)` of each of `s`'s slots (0 own, 1 `vmix`, 2.. `stack` bottom to top);
/// `None` for a slot that names no source (black, unused).
pub fn slots(s: &Step) -> [Option<(SourceId, i64, Option<i64>)>; SLOTS] {
    let mut out = [None; SLOTS];
    out[0] = s.src.map(|src| (src, s.src_t, s.seek));
    for (o, m) in out[1..].iter_mut().zip(core::iter::once(s.vmix).chain(s.stack.iter().copied())) {
        *o = m.and_then(|m| m.src.map(|src| (src, m.src_t, m.seek)));
    }
    out
}

/// STRIASTACKKERNEL: `step` with the seek of each slot that continues the previous tick's ONE slot on its source cleared;
/// `prev` is `(v_next, m_next, s_next)` as they stood before the tick.
fn stack_handoff(mut step: Step, prev: (Option<(SourceId, i64)>, Option<(SourceId, i64)>, [Option<(SourceId, i64)>; STACK_UNDER])) -> Step {
    let (v, m, s) = prev;
    if step.stack == NO_STACK && s.iter().all(|c| c.is_none()) {
        return step;
    }
    let conts: [Option<(SourceId, i64)>; SLOTS] = core::array::from_fn(|i| match i {
        0 => v,
        1 => m,
        k => s[k - 2],
    });
    let named = slots(&step);
    for (i, l) in named.iter().enumerate() {
        let Some((src, src_t, Some(_))) = *l else { continue };
        let once = named.iter().filter(|n| n.is_some_and(|n| n.0 == src)).count() == 1;
        let mut held = conts.iter().filter(|c| c.is_some_and(|c| c.0 == src));
        if once && held.clone().count() == 1 && held.next() == Some(&Some((src, src_t))) {
            clear_seek(&mut step, i);
        }
    }
    step
}

/// STRIASTACKKERNEL: slot `i`'s seek (in [`slots`] order) set to `None`.
fn clear_seek(step: &mut Step, i: usize) {
    match i {
        0 => step.seek = None,
        1 => {
            if let Some(m) = step.vmix.as_mut() {
                m.seek = None;
            }
        }
        k => {
            if let Some(m) = step.stack[k - 2].as_mut() {
                m.seek = None;
            }
        }
    }
}
// ---- STRIAKREVERSE (LEDGER SR9095): the back-cache rule and the reversed layer, both faces (named tail block) ----
// A reversed clip's source ticks DESCEND (THE `Clip::src_at`); a decoder runs forward only. The host's render (nle.rs
// `vid_back` / `take_reversed`) and the kernel Player (vplay.rs `edl_back` / `snd::seat_rev`) serve it by ONE rule:
// VIDEO: a continuing run (same source, no seek) steps by [`back_step`]: on or past the frame it last showed with no cache
// is the forward road; with a cache, the same frame holds and a later one drops the run (the forward road re-opens it);
// behind it, the newest cached frame at or before the target ([`back_pick`]) is served, else the run is refilled from the
// keyframe at or before the target, keeping the last [`BACK_CACHE`] frames ([`back_keep`]). AUDIO: a reversed layer's run
// hears source ticks `reversed_lo ..= src_at(out_t)`; it is read FORWARD from [`AudioRun::reversed_lo`] and its frames
// turned round by [`reverse_frames`].

/// STRIAKREVERSE: how many decoded frames a backward run keeps (both faces).
pub const BACK_CACHE: usize = 16;

/// STRIAKREVERSE: what a continuing video run does for its next target ([`back_step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackStep {
    /// Not behind the shown frame and no cache: the forward road (every forward run).
    Forward,
    /// Within `tol` of the shown frame, a cache held: the shown frame again.
    Hold,
    /// Past the shown frame with a cache: drop the run, the forward road re-opens it.
    Drop,
    /// Behind the shown frame and the cache reaches the target: serve [`back_pick`].
    Cached,
    /// Behind the shown frame and the cache does not reach it: re-open at the keyframe and decode up to the target.
    Refill,
}

/// STRIAKREVERSE: the step for `target` (ns) when the run last showed `shown` (ns); `front`: the oldest cached frame's ns
/// (`None`: no cache); `tol` the faces' half tick.
pub fn back_step(target: i64, shown: i64, tol: i64, front: Option<i64>) -> BackStep {
    if target >= shown - tol {
        return match front {
            None => BackStep::Forward,
            Some(_) if target <= shown + tol => BackStep::Hold,
            Some(_) => BackStep::Drop,
        };
    }
    if front.is_some_and(|f| f <= target + tol) { BackStep::Cached } else { BackStep::Refill }
}

/// STRIAKREVERSE: keep `f` as the newest cached frame, the oldest dropped past [`BACK_CACHE`].
pub fn back_keep<T>(q: &mut VecDeque<T>, f: T) {
    q.push_back(f);
    while q.len() > BACK_CACHE {
        q.pop_front();
    }
}

/// STRIAKREVERSE: the newest cached frame at or before `target + tol` (`ns` reads a frame's time).
pub fn back_pick<T>(q: &VecDeque<T>, target: i64, tol: i64, ns: impl Fn(&T) -> i64) -> Option<&T> {
    q.iter().rev().find(|f| ns(f) <= target + tol)
}

/// STRIAKREVERSE: interleaved frames of `ch` channels turned round in place (the channel order inside a frame kept).
pub fn reverse_frames<T>(pcm: &mut [T], ch: usize) {
    let ch = ch.max(1);
    let n = pcm.len() / ch * ch;
    pcm[..n].reverse();
    for f in pcm[..n].chunks_mut(ch) {
        f.reverse();
    }
}

impl AudioRun {
    /// STRIAKREVERSE: the lowest source tick layer `li` hears when it plays a reversed clip ([`AudioRun::layer_clip`]):
    /// `src_at` of the run's last tick; `None` for a forward layer, an under layer or a handle.
    pub fn reversed_lo(&self, tl: &Timeline, li: usize) -> Option<i64> {
        let c = self.layer_clip(tl, li).filter(|c| c.reverse)?;
        Some(c.src_at(self.out_t + self.len - 1))
    }
}

#[cfg(test)]
mod striakreverse_tests {
    extern crate std;
    use super::*;
    use crate::Clip;

    #[test]
    fn striakreverse_back_step_names_each_arm() {
        assert_eq!(back_step(40, 40, 20, None), BackStep::Forward);
        assert_eq!(back_step(80, 40, 20, None), BackStep::Forward);
        assert_eq!(back_step(40, 40, 20, Some(0)), BackStep::Hold);
        assert_eq!(back_step(80, 40, 20, Some(0)), BackStep::Drop);
        assert_eq!(back_step(0, 40, 10, Some(0)), BackStep::Cached);
        assert_eq!(back_step(0, 40, 10, Some(20)), BackStep::Refill);
        assert_eq!(back_step(0, 40, 10, None), BackStep::Refill);
    }

    #[test]
    fn striakreverse_back_keep_caps_and_back_pick_takes_the_newest_at_or_before() {
        let mut q = VecDeque::new();
        for i in 0..(BACK_CACHE as i64 + 4) {
            back_keep(&mut q, i * 10);
        }
        assert_eq!(q.len(), BACK_CACHE);
        assert_eq!(q.front().copied(), Some(40), "the oldest four dropped");
        assert_eq!(back_pick(&q, 95, 4, |f| *f).copied(), Some(90));
        assert_eq!(back_pick(&q, 96, 4, |f| *f).copied(), Some(100));
        assert_eq!(back_pick(&q, 30, 4, |f| *f), None);
    }

    #[test]
    fn striakreverse_reverse_frames_keeps_the_channel_order() {
        let mut st = [1, 2, 3, 4, 5, 6];
        reverse_frames(&mut st, 2);
        assert_eq!(st, [5, 6, 3, 4, 1, 2]);
        let mut mono = [1.0f32, 2.0, 3.0];
        reverse_frames(&mut mono, 1);
        assert_eq!(mono, [3.0, 2.0, 1.0]);
    }

    #[test]
    fn striakreverse_reversed_lo_is_the_runs_lowest_source_tick() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 10, 15, 0).reversed(true)];
        let layer = Layer { track: 0, src: a, src_t: 14, seek: None, gain_cdb: 0, pan_cq8: 0, pan_to: 0, env: [ENV_ONE, ENV_ONE] };
        let whole = AudioRun { out_t: 0, len: 5, layers: alloc::vec![layer] };
        assert_eq!(whole.reversed_lo(&tl, 0), Some(10));
        let head = AudioRun { out_t: 0, len: 2, layers: alloc::vec![layer] };
        assert_eq!(head.reversed_lo(&tl, 0), Some(13));
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 10, 15, 0)];
        assert_eq!(whole.reversed_lo(&tl, 0), None, "a forward clip");
    }
}

// ---- STRIAKREVERSEWITNESS (LEDGER SR9133): which reads a refill decodes (named tail block) ----
// NLE-REVERSE-BFRAME. The kernel Player's refill (vplay.rs `edl_back`) re-seats a backward run at the keyframe and decodes
// up to the target. Its decoders (vp8 / av1 / utp1 / the stand-in) never reorder: each packet shows its OWN picture or
// none (a VP8 altref), so each picture takes the pts of the read that produced it, and the refill stops at the LAST
// eligible read ([`back_span`]), never past the target. The host decodes with its own pts and peeks (nle.rs `vid_back`).

/// STRIAKREVERSEWITNESS: over a refill's reads in decode order as `(skip, ns)`, the index from which a picture is kept
/// (the [`BACK_CACHE`]-th eligible read from the end) and the last eligible read (non-skip, `ns <= target + tol`);
/// `None` when no read qualifies.
pub fn back_span(reads: &[(bool, i64)], target: i64, tol: i64) -> Option<(usize, usize)> {
    let eligible: Vec<usize> = reads.iter().enumerate().filter(|(_, r)| !r.0 && r.1 <= target + tol).map(|(i, _)| i).collect();
    let last = *eligible.last()?;
    let first = eligible[eligible.len().saturating_sub(BACK_CACHE)];
    Some((first, last))
}

#[cfg(test)]
mod striakreversewitness_tests {
    extern crate std;
    use super::*;

    #[test]
    fn striakreversewitness_back_span_keeps_the_last_cache_of_a_visible_gop() {
        let reads: Vec<(bool, i64)> = (0..40i64).map(|i| (false, i * 40)).collect();
        assert_eq!(back_span(&reads, 30 * 40, 20), Some((30 - (BACK_CACHE - 1), 30)));
        assert_eq!(back_span(&reads, 3 * 40, 20), Some((0, 3)), "fewer eligible reads than the cache");
    }

    #[test]
    fn striakreversewitness_back_span_ignores_skips_and_reads_past_the_target() {
        let reads = [(false, 0), (true, 40), (false, 80), (false, 200), (true, 120), (false, 120)];
        assert_eq!(back_span(&reads, 120, 20), Some((0, 5)));
        assert_eq!(back_span(&reads, 90, 20), Some((0, 2)));
    }

    #[test]
    fn striakreversewitness_back_span_none_when_no_read_qualifies() {
        assert_eq!(back_span(&[(false, 400), (true, 0)], 100, 20), None);
        assert_eq!(back_span(&[], 100, 20), None);
    }
}
// ---- STRIAREVERSEHANDLE (LEDGER SR9130): the lowest source tick a backwards layer hears (named tail block) ----
// A reversed clip's layer, a crossfade's UNDER layer of a reversed outgoing, and a fade-to-silence run past a reversed
// clip's end all hear their source DESCENDING (`Clip::src_at` / `Clip::handle_at`). The host's reversed take reads the run
// forward from the lowest tick and reverses it; this is that tick. (Sibling SR9095's `reversed_lo` is the same idea for the
// clip's own layer only: the fold keeps ONE, this one.)
impl AudioRun {
    /// STRIAREVERSEHANDLE: the lowest source tick layer `li` hears when it runs backwards: a reversed clip's own layer
    /// (`src_at` of the run's last tick), or the handle of a reversed outgoing (an under layer, a fade to silence: the
    /// track's last clip of the layer's source ending at or before `out_t` whose `handle_at` names the layer's `src_t`);
    /// `None` for a layer that runs forwards.
    pub fn reverse_lo(&self, tl: &Timeline, li: usize) -> Option<i64> {
        let l = self.layers.get(li)?;
        let last = self.out_t + self.len - 1;
        if let Some(c) = self.layer_clip(tl, li) {
            return c.reverse.then(|| c.src_at(last));
        }
        let o = self.handle_clip(tl, li)?; // STRIAREVERSERATE (SR9152): the one handle owner (file tail)
        (o.reverse && o.handle_at(self.out_t - o.end()) == l.src_t).then(|| o.handle_at(last - o.end()))
    }
}
// ---- STRIAOPACITYRUN (LEDGER SR9135): a keyed opaque stretch keeps the lower run (named tail block) ----
// NLE-OPACITY-KEYS-RUN. A keyed curve that dips, touches 100 and dips again used to schedule its opaque ticks as plain
// steps: `vmix_for` dropped the mix run and both consumers dropped the mix slot, so the next dip sought the lower clip
// again. An opaque tick BETWEEN two dips of the same clip now runs `opacity_mix`'s own mix path at 100/100 (the lower
// run continues; `vmix::mix_step`'s full-weight dissolve is the step's own picture). When the lower clip cannot be kept
// there (none, not opaque, in its own transition, a transition to black between, or the tick already mixes a transition)
// the tick schedules as before: a fallback, never a new refusal.

/// STRIAOPACITYRUN: any timeline tick in `a..b` of clip `c` below [`crate::OPAQUE`]. The curve holds outside its points and
/// is linear between them, so its minimum over the span is at either end or at a point inside it.
fn dips(c: &crate::Clip, a: i64, b: i64) -> bool {
    if a >= b {
        return false;
    }
    c.opacity_at(a) < crate::OPAQUE
        || c.opacity_at(b - 1) < crate::OPAQUE
        || c.opacity_keys.iter().any(|(k, _)| dip_at(c, k, a, b)) // STRIAOPACITYRATE (SR9175): the shown ticks beside the point's first tick (file tail)
}

/// STRIAOPACITYRUN: the opaque tick `t` of clip `ci` on track `ti` keeps the lower run: the clip is keyed, dips before
/// and after `t` inside its own span, the tick mixes no transition (`mixing`), and the lower clip passes the three checks
/// [`opacity_mix`] refuses on.
fn keep_lower(tl: &Timeline, ti: usize, ci: usize, t: i64, mixing: bool) -> bool {
    let c = tl.tracks[ti].clips[ci];
    if mixing || c.opacity_keys.is_empty() || !dips(&c, c.at, t) || !dips(&c, t + 1, c.end()) {
        return false;
    }
    let Some((li, lci)) = below(tl, ti, t) else {
        return false;
    };
    let lc = tl.tracks[li].clips[lci];
    lc.opacity_at(t) == crate::OPAQUE
        && !tl.tracks[li].transitions.iter().any(|x| x.at == lc.at && t < lc.at + x.dur)
        && !black_over(tl, t, Some(li)).is_some_and(|(i, _)| i < ti)
}

// ---- STRIAKPANPOINT (LEDGER SR9134): the pan factor at both edges of a run (named tail block) ----

/// STRIAKPANPOINT: a layer's per-channel pan factor ([`pan_mix_q16`]) at the run's first tick (`pan_cq8`) and at its end
/// edge (`pan_to`): THE edge pair Stria's `mix_into` and the kernel Player's `snd` both ramp between with audio_core's one
/// curve. Equal without pan points.
pub fn pan_edges_q16(l: &Layer, ch: usize) -> [[i64; 2]; 2] {
    [pan_mix_q16(l.pan_cq8, ch), pan_mix_q16(l.pan_to, ch)]
}
// ---- STRIAKSTACKPAINT (LEDGER SR9143): the one one-tick video step both faces read, and an index of shape only (named tail block) ----
// NLE-STACK-VMIX-ON-STACK: [`stack_line`] closes a stack step's line with ` vmix=<e>` (bottom to top: the stack, then
// `vmix`'s layer right under the winner). NLE-STACK-FACE-CACHE / NLE-STACK-PAINT-KERNEL: [`video_step`] is the ONE
// one-tick video step a face reads for the stack note and the badges ([`crate::view::paint_stack`]); Stria passes its
// own `Sources`, the kernel Player's view band, which holds no demuxer, passes [`AnyFrame`].

/// STRIAKSTACKPAINT: the video step at tick `t` of `tl` (one tick scheduled); `None` for `t < 0` or a refused schedule.
pub fn video_step(tl: &Timeline, t: i64, idx: &dyn SourceIndex) -> Option<Step> {
    if t < 0 {
        return None;
    }
    schedule(tl, t..t + 1, idx).ok()?.into_iter().find(|s| s.kind == Kind::Video)
}

/// STRIAKSTACKPAINT: a [`SourceIndex`] that gives only the schedule's SHAPE (which clips, which layers, `vmix`, `stack`):
/// every length unknown (no length refusal) and every frame a keyframe. Its seeks are meaningless: never decode by it.
pub struct AnyFrame;

impl SourceIndex for AnyFrame {
    fn duration(&self, _src: SourceId) -> Option<i64> {
        None
    }
    fn keyframe_ns(&self, _src: SourceId, _kind: Kind, t_ns: i64) -> Option<i64> {
        Some(t_ns)
    }
}
// ---- STRIAKOPACITYRUNLINE (LEDGER SR9155): what a VideoMix is for (named tail block) ----
// NLE-OPACITY-RUN-KERNEL-LINE and NLE-OPACITY-RUN-FIT. A `VideoMix` carries a transition, an opacity dip, or (SR9135) a
// kept opaque tick that mixes the lower run at full weight. No transition reaches full weight (`Ease::apply` stays below
// 1 for k + 1 < dur + 1) and `opacity_mix` reaches 100/100 only on a kept tick, so the weight names it. Both faces read
// it: the kernel Player's refusal line (vplay.rs `mix_what`) and Stria's render fit (nle.rs `shows_alone`).

/// STRIAKOPACITYRUNLINE: what a step's [`VideoMix`] is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixFor {
    /// A transition (or a transition from / to black).
    Transition,
    /// The step's own clip is below [`crate::OPAQUE`]: it mixes the track below.
    Opacity,
    /// SR9135: an opaque tick between two dips keeps the lower run at full weight; the picture is the step's own.
    OpacityRun,
}

impl MixFor {
    /// STRIAKOPACITYRUNLINE: an opacity mix, dipped or kept.
    pub fn is_opacity(self) -> bool {
        self != MixFor::Transition
    }
}

/// STRIAKOPACITYRUNLINE: what step `s`'s mix is for on `tl`; `None` when it mixes nothing.
pub fn mix_for(tl: &Timeline, s: &Step) -> Option<MixFor> {
    let m = s.vmix?;
    let pct = s.track.and_then(|ti| tl.clip_at(ti, s.out_t).map(|ci| tl.tracks[ti].clips[ci].opacity_at(s.out_t)));
    Some(match pct {
        Some(p) if p < crate::OPAQUE => MixFor::Opacity,
        Some(_) if m.t.num >= m.t.den.max(1) => MixFor::OpacityRun,
        _ => MixFor::Transition,
    })
}
// ---- STRIAPANSET (LEDGER SR9158): the pan's headroom — a run's pan peak moved into the gain (named tail block) ----

/// STRIAPANSET (NLE-PAN-KERNEL-HEADROOM): a run's pan edge pair ([`pan_edges_q16`]) split into factors at most unity and
/// the peak `m` (Q16) they were divided by, for a road that clamps the panned samples BEFORE its gain (the kernel Player
/// cuts to PCM16 before the mixer's gain): it scales the samples by the returned factors and its gain by `m`, so factor x
/// gain is the host's product (Stria's `mix_into` folds gain into the factor in i64 and clamps once at its output) to
/// rounding, and the one clamp is after the gain. No factor above unity (centre, mono, every pan's quiet side): the pair
/// unchanged and `m` = 65536, so those bytes are untouched. One `m` for both edges keeps the run's gain ramp's shape.
pub fn pan_headroom_q16(e: [[i64; 2]; 2]) -> ([[i64; 2]; 2], i64) {
    let m = e[0][0].max(e[0][1]).max(e[1][0]).max(e[1][1]);
    if m <= 65536 {
        return (e, 65536);
    }
    let s = |w: i64| w * 65536 / m;
    ([[s(e[0][0]), s(e[0][1])], [s(e[1][0]), s(e[1][1])]], m)
}
// ---- STRIAREVERSERATE (LEDGER SR9152): the outgoing clip a handle layer plays (named tail block) ----
// A crossfade's UNDER layer and a fade-to-silence layer play the OUTGOING clip's handle (`Clip::handle_at`, its `src_at`
// continued at its rate). This names that clip by position (not by `src_t`, so a clone of the run whose layer starts
// elsewhere, the host's reversed take, still finds it): the host takes the layer at its rate, and `reverse_lo` reads it.
impl AudioRun {
    /// STRIAREVERSERATE: the outgoing clip whose handle layer `li` plays: `None` for a clip's own layer (`layer_clip`),
    /// else the track's last clip of the layer's source ending at or before the run's first tick.
    pub fn handle_clip(&self, tl: &Timeline, li: usize) -> Option<crate::Clip> {
        let l = self.layers.get(li)?;
        if self.layer_clip(tl, li).is_some() {
            return None;
        }
        handle_owner(tl, l.track, self.out_t, l.src) // STRIAKRATED (SR9179): the one position rule, the Player's transition picture reads it too (file tail)
    }
}

// ---- STRIAOPACITYRATE (LEDGER SR9175): a point's dip read on the ticks that show it (named tail block) ----
// `dips` took a point's own percent as a shown value, true only when every source tick is shown (1x). The curve over the
// timeline is monotone between two points' first showing ticks, so its minimum over a span is at an end or beside a
// point's first tick ([`crate::Clip::key_at`]): the tick before it and the tick itself. A point no tick shows (a fast
// clip skips its source tick) is no dip. At 1x `opacity_at(key_at(k))` is the point's percent and the tick before is a
// shown tick, so the result is the one SR9135 computed.

/// STRIAOPACITYRATE: a tick of `a..b` beside point `k`'s first showing tick of clip `c` is below [`crate::OPAQUE`].
fn dip_at(c: &crate::Clip, k: i64, a: i64, b: i64) -> bool {
    let t = c.key_at(k);
    [t - 1, t].into_iter().any(|u| (a..b).contains(&u) && c.opacity_at(u) < crate::OPAQUE)
}

// ---- STRIAKRATED (LEDGER SR9179): the clip a handle belongs to (named tail block) ----
// A transition's outgoing handle (a video mix's `src_t`, a crossfade's under layer, a fade to silence) continues the
// OUTGOING clip's `src_at` at its rate (`Clip::handle_at`). This names that clip by position, ONE rule for the sound
// (`AudioRun::handle_clip`, so `AudioRun::layer_rate`) and the kernel Player's transition picture (vplay.rs `edl_out_slow`):
// the outgoing ends at the cut and nothing of the track ends between the cut and a tick of its transition.

/// STRIAKRATED: the track `track`'s last clip of source `src` ending at or before tick `t` (the clip whose handle plays at
/// `t`); `None` when there is none or no such track.
pub fn handle_owner(tl: &Timeline, track: usize, t: i64, src: SourceId) -> Option<crate::Clip> {
    tl.tracks.get(track)?.clips.iter().rfind(|c| c.end() <= t && c.src == src).copied()
}
// ---- STRIASTACKINDEX (LEDGER SR9173): a layer's run handed on between slots, and the stack a real index refuses (named tail block) ----
// NLE-STACK-HANDOFF: when a stack forms, grows or shrinks, a layer's run moves between the winner, `vmix` and the top
// stack slot ([`Step::stack`] is bottom-anchored, so only the top moves). [`hand_on_prev`] clears the seek of a layer whose
// source the previous video step held in exactly ONE slot, continuing at exactly its tick, and which this step names in
// exactly one slot; the renderers move that run into its new slot ([`crate::vmix::hand_on`]) before the outgoing is taken.
// Only across a stack step (this one or the previous): every two-layer schedule is byte-identical. The continuations
// (`v_next` / `m_next` / `s_next`) already hold the source positions and are untouched.
// NLE-STACK-KERNEL-INDEX: [`stack_step`] is THE read of "would this playhead stack play" under a real index: a refusal is
// named when the schedule's shape ([`AnyFrame`]) is a stack, so a face says it instead of badging a step that will not play.

/// STRIASTACKINDEX: the layer slots of a video step, `(source, source tick)`: the winner, `vmix`, then `stack[0..]`.
fn layer_slots(s: &Step) -> [Option<(SourceId, i64)>; 2 + STACK_UNDER] {
    let mut out = [None; 2 + STACK_UNDER];
    out[0] = s.src.map(|x| (x, s.src_t));
    out[1] = s.vmix.and_then(|m| m.src.map(|x| (x, m.src_t)));
    for (k, m) in s.stack.iter().enumerate() {
        out[2 + k] = m.and_then(|m| m.src.map(|x| (x, m.src_t)));
    }
    out
}

/// STRIASTACKINDEX: slot `i`'s seek in [`layer_slots`]' order (`None` for an empty slot).
fn slot_seek(s: &mut Step, i: usize) -> Option<&mut Option<i64>> {
    match i {
        0 => Some(&mut s.seek),
        1 => s.vmix.as_mut().map(|m| &mut m.seek),
        k => s.stack.get_mut(k - 2).and_then(|m| m.as_mut()).map(|m| &mut m.seek),
    }
}

/// STRIASTACKINDEX: `s` with the seek cleared of every layer `prev` (the previous video step) hands on: its source in one
/// slot of each step and `prev`'s slot continuing at exactly its tick. Unchanged unless one of the two is a stack step.
fn hand_on_prev(prev: Option<&Step>, mut s: Step) -> Step {
    let Some(p) = prev else { return s };
    if s.stack == NO_STACK && p.stack == NO_STACK {
        return s;
    }
    let (was, now) = (layer_slots(p), layer_slots(&s));
    for (i, slot) in now.iter().enumerate() {
        let Some((x, t)) = *slot else { continue };
        let once = |v: &[Option<(SourceId, i64)>]| v.iter().filter(|e| matches!(e, Some((y, _)) if *y == x)).count() == 1;
        if once(&was[..]) && once(&now[..]) && was.contains(&Some((x, t - 1))) {
            if let Some(seek) = slot_seek(&mut s, i) {
                *seek = None;
            }
        }
    }
    s
}

/// STRIASTACKINDEX: the video step at tick `t` under the real index `idx`: `Ok` of [`video_step`] when `idx` schedules;
/// `Err` of its refusal when the schedule's shape ([`video_step`] over [`AnyFrame`]) is a stack of more than two layers;
/// else `Ok(None)` (a negative tick, or a refusal of no stack).
pub fn stack_step(tl: &Timeline, t: i64, idx: &dyn SourceIndex) -> Result<Option<Step>, ScheduleError> {
    if t < 0 {
        return Ok(None);
    }
    match schedule(tl, t..t + 1, idx) {
        Ok(v) => Ok(v.into_iter().find(|s| s.kind == Kind::Video)),
        Err(e) if video_step(tl, t, &AnyFrame).is_some_and(|s| s.layers() > 2) => Err(e),
        Err(_) => Ok(None),
    }
}
// ---- STRIAMARKSELECTION (LEDGER SR9272): the shown clip for the mark words (named tail block) ----
// The editor's `mark-clip` word marks the clip the picture shows at the playhead: THE one pick ([`top`]), read through this
// crate-visible door (sibling branches make `top` itself pub: the fold may call it directly and drop this wrapper).

/// The `(track, clip index)` [`top`] picks for `kind` at tick `t`: the highest track of that kind with a clip covering `t`.
pub(crate) fn top_at(tl: &Timeline, kind: Kind, t: i64) -> Option<(usize, usize)> {
    top(tl, kind, t)
}
// ---- STRIAOPACITYRATEFOLD (LEDGER SR9972): a point's dip on a fast clip (named tail block) ----

#[cfg(test)]
mod striaopacityratefold_tests {
    use super::*;

    /// 4x B = source 0..10 at 10 with points (0, 100 %), (1, 50 %), (2, 100 %): ticks 10..13 show source 0, 4 and 8, the
    /// 50 % point's first showing tick is 11 (`key_at`), and no shown tick is below 100, so `dips(10, 13)` is false
    /// (hand-worked, SR9175's row; written, not run).
    #[test]
    fn striaopacityratefold_fast_clip_skips_the_dip() {
        let k = crate::OpacityKeys::NONE.with(0, 100).unwrap().with(1, 50).unwrap().with(2, 100).unwrap();
        let c = crate::Clip::new(crate::SourceId(0), 0, 10, 10).with_opacity_keys(k).at_rate(0x4_0000);
        assert_eq!((c.end(), c.src_at(10), c.src_at(11), c.src_at(12)), (13, 0, 4, 8));
        assert_eq!(c.key_at(1), 11);
        assert!((10..13).all(|t| c.opacity_at(t) == crate::OPAQUE));
        assert!(!dips(&c, 10, 13), "no shown tick is below 100");
    }
}
// ---- STRIAGAINENVRATE (LEDGER SR10009): the heard envelope at the source tick played (named tail block) ----
// `env_piece` / `under_piece` break the run where a ramp meets the source span a tick plays (`GainEnv::ramps_over` over
// `key_tick(t)..key_tick(t + 1)`) and `genv_scale` reads each edge at `key_tick`, so a re-rated or reversed clip is heard
// on its own clock; at 1x forward every run is the same as before.

#[cfg(test)]
mod striagainenvrate_tests {
    use super::*;
    use crate::{Clip, GainEnv, Timeline};

    struct Idx;
    impl SourceIndex for Idx {
        fn duration(&self, _: SourceId) -> Option<i64> {
            Some(100)
        }
        fn keyframe_ns(&self, _: SourceId, _: Kind, ns: i64) -> Option<i64> {
            Some(ns)
        }
    }

    fn one(c: Clip) -> Timeline {
        let mut tl = Timeline::new(25);
        let s = tl.add_source("A", 100);
        let a = tl.add_track(Kind::Audio);
        tl.tracks[a].clips.push(Clip { src: s, ..c });
        tl
    }

    fn env_at(r: &[AudioRun], out_t: i64) -> ([u32; 2], i64) {
        let x = r.iter().find(|x| x.out_t == out_t).unwrap_or_else(|| panic!("no run starts at {out_t}"));
        (x.layers[0].env, x.len)
    }

    /// Hand-worked: source 0..20 at tick 0. At 2x (ticks 0..10, tick t plays 2t..2t+2) the ramp -6 dB at 10 to 0 dB at 14
    /// breaks the run at ticks 5 and 6 with edges at the source ticks played; a 1-tick ramp 11..12 inside tick 5's span
    /// still breaks it; reversed 1x (tick t plays 19 - t) breaks at ticks 5..=8 with the ramp heard downward (written,
    /// not run).
    #[test]
    fn striagainenvrate_runs_follow_the_clock() {
        let c = Clip::new(SourceId(0), 0, 20, 0);
        let ramp = GainEnv::EMPTY.with(10, -600).unwrap().with(14, 0).unwrap();
        let r = audio_runs(&one(Clip { gain_env: ramp, ..c }.at_rate(0x2_0000)), 0..10, &Idx).unwrap();
        assert!(r.iter().all(|x| x.layers[0].gain_cdb == 0), "heard at the peak");
        assert_eq!(env_at(&r, 0).0[0], cdb_q16(-600), "2x: tick 0 plays source 0");
        assert_eq!(env_at(&r, 5), ([cdb_q16(-600), cdb_q16(-300)], 1), "2x: tick 5 plays 10..12");
        assert_eq!(env_at(&r, 6), ([cdb_q16(-300), ENV_ONE], 1), "2x: tick 6 plays 12..14");
        assert_eq!(env_at(&r, 7).0[0], ENV_ONE, "2x: tick 7 plays 14");

        let short = GainEnv::EMPTY.with(11, -600).unwrap().with(12, 0).unwrap();
        let r = audio_runs(&one(Clip { gain_env: short, ..c }.at_rate(0x2_0000)), 0..10, &Idx).unwrap();
        assert_eq!(env_at(&r, 5), ([cdb_q16(-600), ENV_ONE], 1), "2x: the short ramp inside tick 5");

        let r = audio_runs(&one(Clip { gain_env: ramp, ..c }.reversed(true)), 0..20, &Idx).unwrap();
        assert_eq!(env_at(&r, 0).0[0], ENV_ONE, "reversed: tick 0 plays source 19");
        assert_eq!(env_at(&r, 5), ([ENV_ONE, cdb_q16(-150)], 1), "reversed: tick 5 plays 14 down to 13");
        assert_eq!(env_at(&r, 6).1, 1);
        assert_eq!(env_at(&r, 7).1, 1);
        assert_eq!(env_at(&r, 8), ([cdb_q16(-450), cdb_q16(-600)], 1), "reversed: tick 8 plays 11 down to 10");
        assert_eq!(env_at(&r, 9).0[0], cdb_q16(-600), "reversed: tick 9 plays source 10");
    }
}

// ---- STRIACLIPSATTOP (LEDGER SR9830): the winner is the clip the picture shows (named tail block) ----
// NLE-CLIPS-AT-TOP. [`top`] is THE one top-clip fn: `schedule` itself, `Timeline::freeze`, the editor's `match_clip` and
// `mark_clip`, view.rs's crop / xform drag gates and the kernel Player's `shown_clip` / pan target all call it. Inside
// `schedule` it reads `Timeline::playing` (no off clips); every other caller passes the raw timeline, so an off clip on a
// higher track used to win although the picture shows the clip below it. [`top`] now skips an off clip on its own line;
// in `schedule` nothing changes (the view has none). The audio winner keeps [`top`]'s order: the HIGHEST active audio
// track whose clip at `t` is on. `Timeline::clips_at` stays a listing (video from the top, audio from A1, nothing
// filtered) for the words that name every clip under the playhead. The kernel's own copies (vplay.rs `shown_clip`'s
// second line L2778, `top_clip`) are owed NLE-CLIPS-AT-TOP-KERNEL.

// ---- SOURCECADENCE (LEDGER SR1417): the video steps at the source's own picture times (named tail block) ----
// THE RULE. GRID cadence (the default, [`schedule`]): one video step per output tick. SOURCE cadence ([`schedule_cadence`]):
// for a video clip whose source states its picture times ([`SourceIndex::picture_times`], ns from the source's start), ONE
// video step per source picture inside the clip's played source range, at `out_t` = the clip's `at` plus the picture's source
// tick less `src_in` (the clip's 1x map), `len` = until the next step (the clip's or the range's end for the last); the clip's
// first tick (and the range's first tick) always opens a step, which shows the picture covering it, as the grid's would. A
// source that states none is stepped on the grid (so a constant-rate source gives the grid's steps either way). A gap is ONE
// step of its length. The audio run headers are the grid's, each after the video step that covers its first tick. The list
// the source hands is sorted and deduped, what lies outside the clip's range dropped, the arithmetic saturating (RENDERGUARD).
// SCOPE: one video track, no video transition, and clips the 1x map covers: a second video track, a transition, a speed, a
// reverse, an opacity below opaque or its keys, a placement or its keys are REFUSED BY NAME ([`CadenceRefusal`]), never
// silently gridded (each needs a mix or a rate rule of its own: a later arc, on a measurement). More steps than the caller's
// cap is refused naming both figures. Owed SOURCECADENCE-WINDOWED: the list built by window as the clock advances (the
// signature already asks by range); AUDIO-RUNS-BY-EDGE: [`audio_runs`] still walks every output tick.

/// SR1417: how a render's video steps fall (see the rule above).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cadence {
    /// One video step per output tick (the editor's and the export's; byte-identical to before SR1417).
    #[default]
    Grid,
    /// One video step per source picture (a file player's one-clip timeline).
    Source,
}

/// SR1417: the default cap on the steps one source-cadence render range may hold (a caller sets its own,
/// `render::Options::max_source_steps`): about 4 hours at 60 pictures a second, 64 MiB of steps at 64 bytes each.
pub const MAX_SOURCE_STEPS: usize = 1 << 20;

/// SR1417: why a timeline was refused source cadence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadenceRefusal {
    /// More than one video track (the count).
    Tracks(usize),
    /// A transition on video track `track` at tick `at`.
    Transition { track: usize, at: i64 },
    /// A clip of this source plays at a speed other than 1x.
    Speed(SourceId),
    /// A clip of this source plays reversed.
    Reverse(SourceId),
    /// A clip of this source is below opaque or has opacity keys (a mix with what is under it).
    Opacity(SourceId),
    /// A clip of this source is placed (picture-in-picture) or has placement keys.
    Placed(SourceId),
    /// The range would hold at least `steps` steps (those made and the rest of the clip being stepped), more than the
    /// caller's `max`.
    Steps { steps: u64, max: usize },
}

impl core::fmt::Display for CadenceRefusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CadenceRefusal::Tracks(n) => write!(f, "{n} video tracks (one is covered)"),
            CadenceRefusal::Transition { track, at } => write!(f, "a transition on video track {track} at tick {at}"),
            CadenceRefusal::Speed(s) => write!(f, "source {} plays at a speed other than 1x", s.0),
            CadenceRefusal::Reverse(s) => write!(f, "source {} plays reversed", s.0),
            CadenceRefusal::Opacity(s) => write!(f, "source {} is below opaque or keyed", s.0),
            CadenceRefusal::Placed(s) => write!(f, "source {} is placed", s.0),
            CadenceRefusal::Steps { steps, max } => write!(f, "at least {steps} steps, more than the cap of {max}"),
        }
    }
}

/// SR1417: [`schedule`] under `cadence`; `max_steps` caps a source-cadence range ([`MAX_SOURCE_STEPS`] by default).
pub fn schedule_cadence(tl: &Timeline, range: Range<i64>, idx: &dyn SourceIndex, cadence: Cadence, max_steps: usize) -> Result<Vec<Step>, ScheduleError> {
    if cadence == Cadence::Grid {
        return schedule(tl, range, idx);
    }
    let on = tl.playing();
    let tl: &Timeline = &on;
    let mut w = Walk::new(tl, range.clone(), idx, Cadence::Source, max_steps, None)?; // LONGPLAY (SR1448): the walk run to the end
    Ok(w.advance(tl, idx, range.end)?.0)
}

/// SR1417's scope (one video track, no transition, 1x forward opaque unplaced clips): the video tracks, or the refusal.
fn cadence_scope(tl: &Timeline) -> Result<Vec<usize>, ScheduleError> {
    let refuse = |r: CadenceRefusal| Err(ScheduleError::Cadence(r));
    let vt: Vec<usize> = (0..tl.tracks.len()).filter(|&i| tl.tracks[i].kind == Kind::Video).collect();
    if vt.len() > 1 {
        return refuse(CadenceRefusal::Tracks(vt.len()));
    }
    for &ti in &vt {
        if let Some(x) = tl.tracks[ti].transitions.first() {
            return refuse(CadenceRefusal::Transition { track: ti, at: x.at });
        }
        for c in &tl.tracks[ti].clips {
            if c.rate_q16 != 0x1_0000 {
                return refuse(CadenceRefusal::Speed(c.src));
            }
            if c.reverse {
                return refuse(CadenceRefusal::Reverse(c.src));
            }
            if c.opacity != crate::OPAQUE || c.opacity_keys.len() > 0 {
                return refuse(CadenceRefusal::Opacity(c.src));
            }
            if c.xform != crate::Xform::NONE || !c.xkeys.is_empty() {
                return refuse(CadenceRefusal::Placed(c.src));
            }
        }
    }
    Ok(vt)
}

/// SR1417: the source ticks of `src`'s pictures the source states inside ns `from..to` (a window of the clip's source ticks
/// `first..last`; LONGPLAY SR1448: the whole clip is the window `to_ns(first)..to_ns(last)`, today's one call): mapped by
/// the timeline's time base and clamped to the clip, sorted, deduped, what lies outside the window dropped (saturating:
/// RENDERGUARD). `None`: the source states none.
fn picture_ticks(tl: &Timeline, idx: &dyn SourceIndex, src: SourceId, first: i64, last: i64, from: i64, to: i64) -> Option<Vec<i64>> {
    let mut ticks: Vec<i64> = idx.picture_times(src, from, to)?.into_iter().filter(|&p| p >= from && p < to).map(|p| tl.tb.from_ns(p).clamp(first, last.saturating_sub(1))).collect();
    ticks.sort_unstable();
    ticks.dedup();
    Some(ticks)
}

// ---- AUDIO-RUNS-BY-EDGE (LEDGER SR1449): a run's end found by edge, not by tick (named tail block) ----
// THE RULE. A run is the longest stretch from `t` over which the run key (each audio track's clip, fade segment and fade
// word), the pan pieces and the under pan pieces equal their value at `t`. Bisection finds the first change of a stretch
// exactly when NO COMPONENT RETURNS to an earlier value inside it. [`Edges`] holds the STRUCTURAL edges that cut the range
// into such stretches: each audio clip's start and end (between them the clip index is fixed; "no clip" can return, so
// those edges are needed), and, for every gain-envelope and pan point (source ticks), EVERY timeline tick whose span
// `src_at(t)..src_at(t + 1)` touches the point (and one either side), mapped through the clip's monotone clock by binary
// search (a ramp test and a pan can flip back across a point; between points a ramp test is fixed and a pan is one
// segment's rounded line through a monotone clock). What needs no edge, because it never returns: the fade segment (0, 1,
// 2 in order), a linear fade's word (0 then -1, once), an equal-power or ramping word (`t + 1`, never repeated), a fade to
// silence (after its clip's end, then none). So "equal at both ends" means "equal throughout", and the first change in a
// stretch is found by bisection. A structural edge where nothing changes continues the run. A
// run costs O(edges + log ticks) evaluations of the key, whatever the tick: a 2-hour flat clip is one run on an ns
// timeline. The per-tick walk ([`audio_runs_ticked`], private unless `test` or the `oracle` feature) is the oracle:
// [`audio_runs`] is compared with it under that cfg when the range is at most [`ORACLE_MAX_TICKS`]; a kernel or face build
// carries neither the walk nor the compare.

/// SR1449: the longest range the oracle re-walks tick by tick (2^20 ticks).
#[cfg(any(test, feature = "oracle"))]
pub const ORACLE_MAX_TICKS: i64 = 1 << 20;

/// SR1449: the per-tick run walk (the oracle).
#[cfg(any(test, feature = "oracle"))]
pub fn audio_runs_ticked(tl: &Timeline, range: Range<i64>, idx: &dyn SourceIndex) -> Result<Vec<AudioRun>, ScheduleError> {
    runs_of(tl, range, idx, false)
}

/// SR1449: the structural edges of a range: single ticks (`at`, sorted) and stretches where every tick is one (`dense`,
/// inclusive, sorted and merged).
#[derive(Debug, Default, Clone)]
struct Edges {
    at: Vec<i64>,
    dense: Vec<(i64, i64)>,
}

impl Edges {
    fn of(tl: &Timeline, tracks: &[usize], range: &Range<i64>) -> Edges {
        let mut e = Edges::default();
        let (lo, hi) = (range.start, range.end);
        for &ti in tracks {
            for c in &tl.tracks[ti].clips {
                e.at.extend([c.at, c.end()]);
                let pts = c.gain_env.points().iter().map(|p| p.0).chain(c.pan_keys.points().iter().map(|p| p.0));
                for p in pts {
                    if let Some(d) = touching(c, p, lo, hi) {
                        e.dense.push(d);
                    }
                }
            }
        }
        e.at.retain(|&x| x > lo && x < hi);
        e.at.sort_unstable();
        e.at.dedup();
        e.dense.sort_unstable();
        let mut merged: Vec<(i64, i64)> = Vec::new();
        for (a, b) in e.dense.drain(..) {
            match merged.last_mut() {
                Some(m) if a <= m.1.saturating_add(1) => m.1 = m.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        e.dense = merged;
        e
    }

    /// The first structural edge after `lo` (`i64::MAX`: none).
    fn next(&self, lo: i64) -> i64 {
        let p = self.at.get(self.at.partition_point(|&x| x <= lo)).copied().unwrap_or(i64::MAX);
        let k = self.dense.partition_point(|d| d.1 < lo.saturating_add(1));
        let d = match self.dense.get(k) {
            Some(&(a, _)) if a <= lo.saturating_add(1) => lo.saturating_add(1),
            Some(&(a, _)) => a,
            None => i64::MAX,
        };
        p.min(d)
    }

    /// The end of the run starting at `t` (`same(t)` holds): the first tick in `t + 1..end` where `same` fails, else `end`.
    fn run_end(&self, t: i64, end: i64, same: &dyn Fn(i64) -> bool) -> i64 {
        let mut lo = t;
        loop {
            let e = self.next(lo).min(end).max(lo + 1);
            if !same(e - 1) {
                // monotone over lo..e: bisect for the first change (same(a), !same(b))
                let (mut a, mut b) = (lo, e - 1);
                while b - a > 1 {
                    let m = a + (b - a) / 2;
                    if same(m) {
                        a = m;
                    } else {
                        b = m;
                    }
                }
                return b;
            }
            if e >= end || !same(e) {
                return e;
            }
            lo = e;
        }
    }
}

/// SR1449: the timeline ticks of `lo - 1..=hi` whose source span touches point `p` of clip `c` (its clock `src_at` is
/// monotone: rising, or falling when reversed), widened by one tick each side; `None` when no tick does.
fn touching(c: &crate::Clip, p: i64, lo: i64, hi: i64) -> Option<(i64, i64)> {
    let kt = |t: i64| c.src_at(t);
    let span = |t: i64| {
        let (a, b) = (kt(t), kt(t.saturating_add(1)));
        let (l, h) = (a.min(b), a.max(b));
        (l, h.max(l.saturating_add(1)))
    };
    // the first tick in lo-1..=hi where a monotone predicate turns true (hi + 1: never)
    let first = |pred: &dyn Fn(i64) -> bool| {
        let (mut a, mut b) = (lo.saturating_sub(1), hi.saturating_add(1));
        while a < b {
            let m = a + (b - a) / 2;
            if pred(m) {
                b = m;
            } else {
                a = m + 1;
            }
        }
        a
    };
    // touching: span.0 <= p <= span.1. Forward: span rises, so "span.1 >= p" turns true and "span.0 > p" turns true later.
    let (a, b) = if c.reverse {
        (first(&|t| span(t).0 <= p), first(&|t| span(t).1 < p).saturating_sub(1))
    } else {
        (first(&|t| span(t).1 >= p), first(&|t| span(t).0 > p).saturating_sub(1))
    };
    let (a, b) = (a.max(lo.saturating_sub(1)), b.min(hi));
    (a <= b).then(|| (a.saturating_sub(1), b.saturating_add(1)))
}

// ---- LONGPLAY (LEDGER SR1448): the schedule as a resumable walk (named tail block) ----
// THE RULE. [`schedule`] and [`schedule_cadence`] are [`Walk`] run to the range's end; a render that windows its schedule
// (`render::Options::window`) runs the SAME walk to a horizon and resumes it, so its steps and runs, concatenated, ARE the
// whole build's: the state each step carries to the next (the video continuation, a transition's outgoing run, each stack
// index's run, the shown picture, the previous video step, each audio track's and under layer's continuation) lives in
// the walk, not in a list. GRID: the per-tick loop, its body unchanged; a timeline with no video track jumps from run to
// run (one turn a run, not a tick). SOURCE CADENCE: a picture's step needs the NEXT picture (its length), so the walk
// fetches its clip's picture times ahead by window (`fetch`, ns; `None`: the whole clip at once, today's one call) and
// emits a step only once its successor (or the clip's end) is known: a window edge never forces a step. Each fetch keeps
// what lies inside its own window (an answer outside it, a picture repeated at a seam, an earlier time: dropped), and the
// windows are disjoint and rising, so the concatenation is the whole answer sorted and deduped. A window answering nothing
// holds the picture and DOUBLES the next fetch's span (ceiling: the clip's end in the range), so an empty stretch costs
// O(log) asks. A source that answered `None` to a clip's first fetch is stepped on the grid there (SR1417) and not asked
// again; `None` after a list is an empty window. The cap (`max_steps`) is the caller's: in the whole build, more steps
// than it are refused naming the clip's whole count (today's figure); a fetched window holding more than it is refused at
// once (a count that explodes). The audio run headers follow the grid's order: each after the video step covering its
// first tick. A WHOLE build (`advance` to the range's end at once) walks every audio run first, as before, so the first
// refusal is the same refusal.

/// LONGPLAY (SR1448): the clip a source-cadence walk is stepping.
#[derive(Debug, Clone)]
struct Cur {
    src: SourceId,
    /// LIVEGROW-CADENCE (SR1480): the clip's index on the video track (grow lengthens it in place).
    ci: usize,
    /// SR1480: the fetch stopped at a growing source's frontier this turn; the front was emitted PROVISIONALLY (its length
    /// to the frontier, its successor unknown).
    parked: bool,
    prov: bool,
    /// SR1480: the clip is LIVE (the last on its track, ending at its source's end): only its end grows.
    live: bool,
    /// The clip's `at` and `src_in` (the 1x map), its end in the range, its source ticks `first..last`.
    at: i64,
    src_in: i64,
    end: i64,
    first: i64,
    last: i64,
    /// Source ticks of the steps not yet emitted (the front is the next).
    pend: VecDeque<i64>,
    /// `None` before the first fetch; `Some(true)` stepped on the grid (no stated times); `Some(false)` stated times.
    grid: Option<bool>,
    /// The next fetch's start (ns), the clip's end (ns), the span of the next fetch, the base span.
    from: i64,
    end_ns: i64,
    span: i64,
    base: i64,
    /// The last source tick queued (the global dedup across windows).
    last_q: i64,
    /// Nothing more to fetch.
    spent: bool,
}

/// LONGPLAY (LEDGER SR1448): the schedule of a range as a value, advanced to a horizon and resumed (see the rule above).
#[derive(Debug, Clone)]
pub(crate) struct Walk {
    range: Range<i64>,
    cadence: Cadence,
    max_steps: usize,
    fetch: Option<i64>,
    video: bool,
    vt: Option<usize>,
    t: i64,
    m_next: Option<(SourceId, i64)>,
    s_next: [Option<(SourceId, i64)>; STACK_UNDER],
    v_next: Option<(SourceId, i64)>,
    v_shown: Option<(SourceId, i64)>,
    prev_video: Option<Step>,
    audio: RunWalk,
    runq: VecDeque<AudioRun>,
    cur: Option<Cur>,
    made: u64,
    started: bool,
    /// LIVEGROW-CADENCE (SR1480): the sources growing this turn (the renderer's snapshot), a provisional step's fix
    /// waiting to be handed back (its out_t, its length), and the park point (an output tick) while parked.
    growing: Vec<SourceId>,
    fix: Option<(i64, i64)>,
    park: Option<i64>,
}

impl Walk {
    /// The walk of `range` of the playing timeline `tl`: today's checks (the range, the invariants, the media lengths, the
    /// handles; under source cadence its scope) are made here. `fetch`: a source-cadence fetch's span in ns (`None`: whole).
    pub(crate) fn new(tl: &Timeline, range: Range<i64>, idx: &dyn SourceIndex, cadence: Cadence, max_steps: usize, fetch: Option<i64>) -> Result<Walk, ScheduleError> {
        check(tl, &range, idx)?;
        handles_fit(tl, idx)?;
        let vt = if cadence == Cadence::Source { cadence_scope(tl)?.first().copied() } else { None };
        let video = tl.tracks.iter().any(|t| t.kind == Kind::Video);
        let audio = RunWalk::new(tl, range.clone(), true);
        Ok(Walk { t: range.start, range, cadence, max_steps, fetch, video, vt, m_next: None, s_next: [None; STACK_UNDER], v_next: None, v_shown: None, prev_video: None, audio, runq: VecDeque::new(), cur: None, made: 0, started: false, growing: Vec::new(), fix: None, park: None })
    }

    /// The first tick not yet walked (the range's end when done).
    pub(crate) fn at(&self) -> i64 {
        self.t.min(self.range.end)
    }

    /// Every step and run of the range has been emitted.
    pub(crate) fn done(&self) -> bool {
        self.t >= self.range.end && self.cur.is_none() && self.runq.is_empty() && self.audio.at() >= self.range.end
    }

    /// The range's end.
    pub(crate) fn end(&self) -> i64 {
        self.range.end
    }

    /// LIVEGROW on the walk: the range now ends at `end` (`tl`: the timeline whose live clip grew).
    pub(crate) fn regrow(&mut self, tl: &Timeline, end: i64) {
        self.range.end = end;
        self.audio.regrow(tl, end);
        // SR1480: the clip being stepped (a growing source's live clip, never spent) runs to its new end
        if let (Some(cur), Some(ti)) = (self.cur.as_mut(), self.vt) {
            if let Some(c) = tl.tracks[ti].clips.get(cur.ci) {
                cur.end = c.end().min(end);
                cur.last = c.src_at(cur.end);
                cur.end_ns = tl.tb.to_ns(cur.last);
            }
        }
    }

    /// LIVEGROW-CADENCE (SR1480): the sources growing this turn (read by the next `advance`).
    pub(crate) fn set_growing(&mut self, g: &[SourceId]) {
        self.growing.clear();
        self.growing.extend_from_slice(g);
    }

    /// SR1480: the provisional step's fix, once its successor is known: (its out_t, its length).
    pub(crate) fn take_fix(&mut self) -> Option<(i64, i64)> {
        self.fix.take()
    }

    /// SR1480: the output tick the walk is parked at (a growing source's frontier), if parked.
    pub(crate) fn park(&self) -> Option<i64> {
        self.park
    }

    /// SR1480: the out_t of the provisional step held (emitted, its length not final).
    pub(crate) fn provisional(&self) -> Option<i64> {
        self.cur.as_ref().filter(|c| c.prov).and_then(|c| c.pend.front().map(|&x| c.at.saturating_add(x.saturating_sub(c.src_in))))
    }

    /// The output tick of the next step to emit (a source-cadence clip's next queued picture, else the next tick).
    pub(crate) fn next_at(&self) -> i64 {
        match &self.cur {
            Some(c) => c.pend.front().map_or(self.t, |&x| c.at.saturating_add(x.saturating_sub(c.src_in))),
            None => self.t.min(self.range.end),
        }
    }

    /// The cadence walked.
    pub(crate) fn cadence(&self) -> Cadence {
        self.cadence
    }

    /// The video steps the cap counts from here (LIVEGROW-TRIM: the held ones).
    pub(crate) fn set_made(&mut self, n: u64) {
        self.made = n;
    }

    /// LIVEGROW-TRIM (SR1450): `n` video steps were dropped: the cap counts the held ones.
    pub(crate) fn forget(&mut self, n: u64) {
        self.made = self.made.saturating_sub(n);
    }

    /// The next audio run, from the queue a whole build filled first, else from the walk.
    fn next_run(&mut self, tl: &Timeline, idx: &dyn SourceIndex) -> Result<Option<AudioRun>, ScheduleError> {
        match self.runq.pop_front() {
            Some(r) => Ok(Some(r)),
            None => self.audio.next_run(tl, idx),
        }
    }

    /// The first tick of the next audio run (the range's end when none is left).
    fn run_at(&self) -> i64 {
        self.runq.front().map_or(self.audio.at(), |r| r.out_t)
    }

    /// Walk on to `to` (at most the range's end): the steps (video and the run headers, in the schedule's order) and the
    /// runs emitted. A source-cadence step is emitted when its `out_t` is before `to`, its successor fetched first.
    pub(crate) fn advance(&mut self, tl: &Timeline, idx: &dyn SourceIndex, to: i64) -> Result<(Vec<Step>, Vec<AudioRun>), ScheduleError> {
        let to = to.min(self.range.end);
        if !self.started {
            self.started = true;
            if to >= self.range.end {
                // a whole build: every run first (as `audio_runs` was), so the first refusal is today's
                while let Some(r) = self.audio.next_run(tl, idx)? {
                    self.runq.push_back(r);
                }
            }
        }
        let mut out: Vec<Step> = Vec::new();
        let mut runs: Vec<AudioRun> = Vec::new();
        match self.cadence {
            Cadence::Grid => self.grid(tl, idx, to, &mut out, &mut runs)?,
            Cadence::Source => self.source(tl, idx, to, &mut out, &mut runs)?,
        }
        Ok((out, runs))
    }

    /// The headers (and runs) of every run starting before `until`.
    fn headers(&mut self, tl: &Timeline, idx: &dyn SourceIndex, until: i64, out: &mut Vec<Step>, runs: &mut Vec<AudioRun>) -> Result<(), ScheduleError> {
        while self.run_at() < until && self.run_at() < self.range.end {
            let Some(r) = self.next_run(tl, idx)? else { break };
            out.push(r.header());
            runs.push(r);
        }
        Ok(())
    }

    fn grid(&mut self, tl: &Timeline, idx: &dyn SourceIndex, to: i64, out: &mut Vec<Step>, runs: &mut Vec<AudioRun>) -> Result<(), ScheduleError> {
        let video = self.video;
        let (mut m_next, mut s_next, mut v_next, mut v_shown, mut prev_video) = (self.m_next, self.s_next, self.v_next, self.v_shown, self.prev_video);
        while self.t < to {
            let t = self.t;
            if video {
                let hp = (v_next, m_next, s_next); let win = top(tl, Kind::Video, t); // STRIASTACKKERNEL (SR9092): the previous tick's continuations, every slot (file tail)
                let step = match (black_over(tl, t, win.map(|w| w.0)), win) {
                    (Some((ti, x)), _) => {
                        v_shown = None; // STRIAREPAIRTIMELINE: black breaks the shown picture
                        hand_on_prev(prev_video.as_ref(), black_step(tl, idx, ti, &x, t, &mut v_next, &mut m_next)?) // STRIAKSTACKJOB (SR9207): a to-black step after a stack hands its outgoing on too (STRIASTACKINDEX's tail fn)
                    }
                    (None, Some((ti, ci))) => {
                        let c = tl.tracks[ti].clips[ci];
                        let src_t = c.src_at(t); // STRIACLIPSPEED (SR829): the clip's rate (1x: src_in + (t - at))
                        let m0 = m_next; let vmix = vmix_for(tl, idx, ti, ci, t, v_next, &mut m_next)?; let vmix = opacity_mix(tl, idx, ti, ci, t, vmix, (v_next, m0), &mut m_next)?; let stack = stack_under(tl, idx, ti, ci, t, &mut s_next)?; // STRIASTACK (SR9066): the layers under the mixed one (file tail). STRIAOPACITY (SR868): a non-opaque winner mixes the track below (file tail)
                        let next = hand_back_prev(vmix.is_some(), m0, v_next, (c.src, src_t));
                        let next = if v_shown == Some((c.src, src_t)) { v_shown } else { next }; // STRIAREPAIRTIMELINE (seat rule B): a step repeating the previous top-layer picture is seek-free (a hold's tail, whose first tick shows the held frame again); v_next unchanged
                        v_shown = Some((c.src, src_t));
                        let seek = seek_for(tl, idx, Kind::Video, c.src, src_t, next)?; // STRIAOPACITYNEXT (SR993): the lower run positioned by the overlay continues without a seek (file tail)
                        v_next = Some((c.src, c.src_at(t + 1))); // STRIACLIPSPEED (SR829): a rated clip continues its run (1x: src_t + 1)
                        hand_on_prev(prev_video.as_ref(), Step { kind: Kind::Video, track: Some(ti), src: Some(c.src), src_t, out_t: t, len: 1, seek, vmix, stack }) // STRIASTACKINDEX (SR9173): a layer the previous step's slot continues carries no seek (file tail)
                    }
                    (None, None) => {
                        (v_next, m_next) = (None, None);
                        v_shown = None; // STRIAREPAIRTIMELINE: an empty tick breaks the shown picture
                        Step { kind: Kind::Video, track: None, src: None, src_t: 0, out_t: t, len: 1, seek: None, vmix: None, stack: NO_STACK }
                    }
                };
                let step = stack_handoff(step, hp); if step.stack == NO_STACK { s_next = [None; STACK_UNDER]; } out.push(step); prev_video = Some(step); // LONGPLAY: the previous video step (was `out`'s last). STRIASTACKKERNEL (SR9092): a layer that changes slot continues its run (file tail)
            }
            if self.run_at() == t {
                if let Some(r) = self.next_run(tl, idx)? {
                    out.push(r.header());
                    runs.push(r);
                }
            }
            self.t = if video { t + 1 } else { self.run_at().max(t + 1) }; // no video track: from run to run
        }
        (self.m_next, self.s_next, self.v_next, self.v_shown, self.prev_video) = (m_next, s_next, v_next, v_shown, prev_video);
        Ok(())
    }

    fn source(&mut self, tl: &Timeline, idx: &dyn SourceIndex, to: i64, out: &mut Vec<Step>, runs: &mut Vec<AudioRun>) -> Result<(), ScheduleError> {
        let Some(ti) = self.vt else {
            // no video track: the run headers only
            self.headers(tl, idx, to, out, runs)?;
            self.t = self.run_at();
            return Ok(());
        };
        let range_end = self.range.end;
        let clips = &tl.tracks[ti].clips;
        loop {
            if self.cur.is_none() {
                let t = self.t;
                if t >= range_end || t >= to {
                    break;
                }
                match clips.iter().find(|c| c.end() > t).filter(|c| c.at <= t) {
                    None => {
                        // a gap: one step to the next clip's start (or the range's end)
                        let end = clips.iter().find(|c| c.end() > t).map_or(range_end, |c| c.at.min(range_end));
                        out.push(Step { kind: Kind::Video, track: None, src: None, src_t: 0, out_t: t, len: end - t, seek: None, vmix: None, stack: NO_STACK });
                        self.v_next = None;
                        self.headers(tl, idx, if end < range_end { end } else { i64::MAX }, out, runs)?;
                        self.t = end;
                        continue;
                    }
                    Some(c) => {
                        let end = c.end().min(range_end);
                        let (first, last) = (c.src_at(t), c.src_at(end));
                        let (from, end_ns) = (tl.tb.to_ns(first), tl.tb.to_ns(last));
                        let base = self.fetch.map_or(i64::MAX, |f| f.max(1));
                        let mut pend = VecDeque::new();
                        pend.push_back(first); // the clip's (or the range's) first tick always opens a step
                        let ci = clips.iter().position(|x| x.end() > t).expect("the clip");
                        let live = ci + 1 == clips.len() && idx.duration(c.src) == Some(c.src_out);
                        self.cur = Some(Cur { src: c.src, ci, parked: false, prov: false, live, at: c.at, src_in: c.src_in, end, first, last, pend, grid: None, from, end_ns, span: base, base, last_q: first, spent: false });
                    }
                }
            }
            let mut cur = self.cur.take().expect("a clip");
            cur.parked = false;
            self.fill(tl, idx, &mut cur, 2)?;
            let s = *cur.pend.front().expect("the next step");
            let out_t = cur.at.saturating_add(s.saturating_sub(cur.src_in));
            if out_t >= to && !cur.prov {
                self.cur = Some(cur);
                break;
            }
            if cur.pend.len() < 2 && !cur.spent {
                // LIVEGROW-CADENCE (SR1480): parked at a growing source's frontier, the successor unknown. The front is
                // emitted ONCE, provisionally (its length to the frontier: the picture shows, as HTML's does), then the walk
                // waits; its fix comes when the successor does.
                let ft = tl.tb.from_ns(cur.from).clamp(s.saturating_add(1), cur.last.max(s.saturating_add(1)));
                if !cur.prov {
                    let seek = seek_for(tl, idx, Kind::Video, cur.src, s, self.v_next)?;
                    out.push(Step { kind: Kind::Video, track: Some(ti), src: Some(cur.src), src_t: s, out_t, len: ft - s, seek, vmix: None, stack: NO_STACK });
                    self.v_next = Some((cur.src, ft));
                    self.made += 1;
                    if self.made > self.max_steps as u64 {
                        return Err(ScheduleError::Cadence(CadenceRefusal::Steps { steps: self.made, max: self.max_steps }));
                    }
                    cur.prov = true;
                    self.headers(tl, idx, cur.at.saturating_add(ft.saturating_sub(cur.src_in)), out, runs)?;
                }
                self.park = Some(cur.at.saturating_add(ft.saturating_sub(cur.src_in)));
                self.cur = Some(cur);
                break;
            }
            let next_s = cur.pend.get(1).copied().unwrap_or(cur.last);
            if cur.prov {
                // SR1480: resumed: the provisional step's length is now known; nothing is emitted again
                self.fix = Some((out_t, next_s.saturating_sub(s)));
                self.v_next = Some((cur.src, next_s));
                self.park = None;
                cur.prov = false;
                cur.pend.pop_front();
                let more = !cur.pend.is_empty();
                let until = if more { cur.at.saturating_add(next_s.saturating_sub(cur.src_in)) } else if cur.end < range_end { cur.end } else { i64::MAX };
                self.headers(tl, idx, until, out, runs)?;
                if more {
                    self.cur = Some(cur);
                } else {
                    self.t = cur.end;
                }
                continue;
            }
            let seek = seek_for(tl, idx, Kind::Video, cur.src, s, self.v_next)?;
            out.push(Step { kind: Kind::Video, track: Some(ti), src: Some(cur.src), src_t: s, out_t, len: next_s.saturating_sub(s), seek, vmix: None, stack: NO_STACK });
            self.v_next = Some((cur.src, next_s));
            self.made += 1;
            if self.made > self.max_steps as u64 {
                // today's figure: those made and the rest of the clip being stepped
                let rest = (cur.pend.len() as u64 - 1).saturating_add(if cur.grid == Some(true) { (cur.last - 1 - cur.last_q).max(0) as u64 } else { 0 });
                return Err(ScheduleError::Cadence(CadenceRefusal::Steps { steps: self.made.saturating_add(rest), max: self.max_steps }));
            }
            cur.pend.pop_front();
            let more = !cur.pend.is_empty();
            let until = if more { cur.at.saturating_add(next_s.saturating_sub(cur.src_in)) } else if cur.end < range_end { cur.end } else { i64::MAX };
            self.headers(tl, idx, until, out, runs)?;
            if more {
                self.cur = Some(cur);
            } else {
                self.t = cur.end;
            }
        }
        if self.t >= range_end && self.cur.is_none() {
            self.headers(tl, idx, i64::MAX, out, runs)?; // what is left (no video step after them)
        }
        Ok(())
    }

    /// Queue `cur`'s steps until `need` are queued or nothing is left to fetch (see the rule above).
    fn fill(&mut self, tl: &Timeline, idx: &dyn SourceIndex, cur: &mut Cur, need: usize) -> Result<(), ScheduleError> {
        let growing = self.growing.contains(&cur.src); // SR1480: a growing source's frontier bounds the fetch
        while cur.pend.len() < need && !cur.spent && !cur.parked {
            if cur.grid == Some(true) {
                let nx = cur.last_q.saturating_add(1);
                if growing && (nx >= cur.last && cur.live || nx < cur.last && idx.buffered(cur.src, tl.tb.to_ns(nx)).is_none()) {
                    cur.parked = true; // SR1480: not buffered yet, or the LIVE clip at its end (it grows)
                    continue;
                }
                if nx < cur.last {
                    cur.pend.push_back(nx);
                    cur.last_q = nx;
                } else {
                    cur.spent = true;
                }
                continue;
            }
            let from = cur.from;
            let mut to = from.saturating_add(cur.span).min(cur.end_ns);
            let mut clamped = false;
            if growing {
                // SR1480: never past the frontier (the SOURCE's buffered end from here; none: a gap or the end); a fetch the
                // frontier cuts short reaches what is buffered: the walk parks for this turn (one ask a turn, whatever the
                // source answers: a frontier that creeps cannot make a turn long)
                let f = idx.buffered(cur.src, from).unwrap_or(from).min(cur.end_ns);
                if f <= from {
                    cur.parked = true;
                    continue;
                }
                clamped = f < to;
                to = to.min(f);
            }
            match (cur.grid, picture_ticks(tl, idx, cur.src, cur.first, cur.last, from, to)) {
                (None, None) => {
                    cur.grid = Some(true); // states none: the grid (SR1417)
                    continue;
                }
                (_, got) => {
                    cur.grid = Some(false);
                    let ticks: Vec<i64> = got.unwrap_or_default().into_iter().filter(|&x| x > cur.last_q && x > cur.first && x < cur.last).collect();
                    if self.fetch.is_some() && ticks.len() > self.max_steps {
                        return Err(ScheduleError::Cadence(CadenceRefusal::Steps { steps: self.made.saturating_add((cur.pend.len() + ticks.len()) as u64), max: self.max_steps }));
                    }
                    cur.span = if ticks.is_empty() { cur.span.saturating_mul(2) } else { cur.base };
                    if let Some(&l) = ticks.last() {
                        cur.last_q = l;
                    }
                    cur.pend.extend(ticks);
                }
            }
            cur.from = to;
            if clamped {
                cur.parked = true;
            }
            if to >= cur.end_ns {
                if growing && cur.live {
                    cur.parked = true; // SR1480: a growing source's LIVE clip grows past its end: park, never spent
                } else {
                    cur.spent = true;
                }
            }
        }
        Ok(())
    }
}

/// LONGPLAY (SR1448): what the raster, the sound format, RENDERGUARD's admit and the title rule read of a WHOLE range, for a
/// render that builds it by window: the first step (video, or a run's header) of every distinct reel combination (its
/// source, its mix's, its stack's), in the schedule's order, and the first run of every distinct set of layer reels. Each
/// of those readers decides on a step's kind and reels alone, at the first step that decides, so the summary decides
/// exactly as the whole list would. GRID: the walk streamed a window at a time (nothing held but the summary). SOURCE
/// CADENCE: one step per clip or gap of its one video track (its steps carry nothing else, SR1417's scope), with no picture
/// time fetched, and the runs streamed.
pub(crate) fn summary(tl: &Timeline, range: Range<i64>, idx: &dyn SourceIndex, cadence: Cadence) -> Result<(Vec<Step>, Vec<AudioRun>), ScheduleError> {
    let mut seen: Vec<(Kind, Option<SourceId>, Option<SourceId>, Vec<Option<SourceId>>)> = Vec::new();
    let mut steps: Vec<Step> = Vec::new();
    let mut layers_seen: Vec<Vec<SourceId>> = Vec::new();
    let mut runs: Vec<AudioRun> = Vec::new();
    let mut keep = |s: &Step, steps: &mut Vec<Step>| {
        let k = (s.kind, s.src, s.vmix.and_then(|m| m.src), s.stack.iter().map(|m| m.and_then(|x| x.src)).collect::<Vec<_>>());
        if !seen.contains(&k) {
            seen.push(k);
            steps.push(*s);
        }
    };
    let mut keep_run = |r: AudioRun, runs: &mut Vec<AudioRun>| {
        let k: Vec<SourceId> = r.layers.iter().map(|l| l.src).collect();
        if !layers_seen.contains(&k) {
            layers_seen.push(k);
            runs.push(r);
        }
    };
    match cadence {
        Cadence::Grid => {
            let mut w = Walk::new(tl, range.clone(), idx, Cadence::Grid, usize::MAX, Some(1))?;
            w.started = true; // a stream, not a whole build
            while !w.done() {
                let to = w.at().saturating_add(4096);
                let (s, r) = w.advance(tl, idx, to)?;
                for x in &s {
                    keep(x, &mut steps);
                }
                for x in r {
                    keep_run(x, &mut runs);
                }
            }
        }
        Cadence::Source => {
            check(tl, &range, idx)?;
            if let Some(ti) = cadence_scope(tl)?.first().copied() {
                let mut t = range.start;
                for c in tl.tracks[ti].clips.iter().filter(|c| c.end() > range.start && c.at < range.end) {
                    if c.at > t {
                        keep(&Step { kind: Kind::Video, track: None, src: None, src_t: 0, out_t: t, len: c.at - t, seek: None, vmix: None, stack: NO_STACK }, &mut steps);
                    }
                    keep(&Step { kind: Kind::Video, track: Some(ti), src: Some(c.src), src_t: c.src_at(t.max(c.at)), out_t: t.max(c.at), len: 1, seek: None, vmix: None, stack: NO_STACK }, &mut steps);
                    t = c.end();
                }
                if t < range.end {
                    keep(&Step { kind: Kind::Video, track: None, src: None, src_t: 0, out_t: t, len: range.end - t, seek: None, vmix: None, stack: NO_STACK }, &mut steps);
                }
            }
            let mut a = RunWalk::new(tl, range, true);
            while let Some(r) = a.next_run(tl, idx)? {
                keep(&r.header(), &mut steps);
                keep_run(r, &mut runs);
            }
        }
    }
    Ok((steps, runs))
}

// ---- AUDIO-RUNS-CURVE-FINE (LEDGER SR1481): a curved stretch cut at a bounded step on a fine tick (named tail block) ----
// THE RULE, two tiers. A run inside an equal-power crossfade or a RAMPING gain-envelope segment (on the clip, on a
// crossfade's outgoing handle, or on a fade to silence) carries the curve's exact value at its two edges and is linear
// between them (the mixer's own interpolation, sound.rs untouched). Today such a stretch is one run a TICK (the key's word
// `t + 1`). EXACT TIER: where the tick is [`CURVE_EXACT_TICK_NS`] or coarser (every timebase a project uses: 1/90000 is
// 11.1 us, 1/96000 10.4 us) the word stays `t + 1`, byte for byte, so no existing project's runs or PCM move. FINE TIER:
// where the tick is finer (the nanosecond timelines, which exist only since SOURCECADENCE and have no project behind them)
// the stretch is cut every [`CURVE_FINE_STEP_NS`]: the word is the step's index. One run a tick there was one run a
// nanosecond (a 1 s equal-power crossfade: 1e9 runs, 152 GB). The fine step is the longest whose linear segments ADD at
// most half a 16-bit LSB at full scale to the gap between today's values and the continuous curve, for every measured
// shape (the table in the tests and the evidence). That gap, today's floor, is the envelope's own precision at every
// timebase: a gain point's value is truncated to 0.01 dB (up to about 37.7 LSB at full scale) and the equal-power sine is
// Q16 (about 1 LSB); no step can go under it, so the step is chosen against it. The word only rises inside a stretch, so SR1449's edge walk needs no new edge; the per-tick oracle uses the
// same key.

/// SR1481: a tick of this length (ns) or longer keeps one run a tick in a curved stretch (today's runs, byte for byte).
pub const CURVE_EXACT_TICK_NS: i64 = 10_000;

/// SR1481: on a finer tick, a curved stretch is cut every this many ns: 100 us, the longest step whose linear segments add
/// at most half a 16-bit LSB at full scale beyond today's own precision (a centi-dB envelope, a Q16 sine) for every measured
/// shape (an equal-power crossfade and dB ramps of 6 / 24 / 60 dB, over 10 ms, 1 s and 2 h): 0.318 LSB at worst; 1 ms
/// added 1,370 (the 60 dB ramp over 10 ms). On an ns timeline: a 1 s crossfade is 10,000 runs, a 2-hour ramp 7.2e7.
pub const CURVE_FINE_STEP_NS: i64 = 100_000;

/// SR1481: the curved stretch's step in ticks of `tb`: 1 at the exact tier, else the fine step in ticks.
pub(crate) fn curve_q(tb: crate::Timebase) -> i64 {
    let tick = tb.to_ns(1);
    if tick >= CURVE_EXACT_TICK_NS {
        return 1;
    }
    let tick = tick.max(1); // a sub-nanosecond tick counts as 1 ns (its step is then shorter in time, never longer)
    ((CURVE_FINE_STEP_NS + tick - 1) / tick).max(1)
}

/// SR1481: the curved word of tick `t` at step `q` (`t + 1` at q = 1).
fn word(t: i64, q: i64) -> i64 {
    if q == 1 { t + 1 } else { t.div_euclid(q) + 1 }
}


#[cfg(test)]
mod audiorunscurvefine_tests {
    extern crate std;
    use super::*;
    use crate::{Crossfade, Curve, GainEnv, Partner};

    /// The largest gap between the linear segments of `step` ns over `0..dur` (ns) whose edges are `f` (the run's edge
    /// values, Q16, as the schedule computes them) and the CONTINUOUS curve `r` (Q16 as f64): the first and last 2,000
    /// segments and 2,000 spread between (the curvature is largest at the ends), 64 points a segment. Returns the gap in
    /// Q16 and in dB (where the curve is at least -60 dBFS; below that a ratio says nothing), and the FLOOR: the schedule's
    /// own value at the same points against the curve (today's precision: a centi-dB envelope, a Q16 sine), in Q16.
    fn worst(f: &dyn Fn(i64) -> u32, r: &dyn Fn(i64) -> f64, dur: i64, step: i64) -> (f64, f64, f64) {
        let n = (dur + step - 1) / step;
        let mut ks: Vec<i64> = (0..n.min(2000)).chain((n - 2000).max(0)..n).collect();
        ks.extend((0..2000).map(|i| i * n / 2000));
        let floor = ENV_ONE as f64 * 1e-3;
        let (mut q16, mut db, mut fl) = (0f64, 0f64, 0f64);
        for k in ks {
            let (a, b) = (k * step, ((k + 1) * step).min(dur));
            let (e0, e1) = (f(a) as f64, f(b) as f64);
            for m in 0..=64 {
                let t = a + (b - a) * m / 64;
                let lin = e0 + (e1 - e0) * (t - a) as f64 / (b - a).max(1) as f64;
                let ex = r(t);
                q16 = q16.max((lin - ex).abs());
                fl = fl.max((f(t) as f64 - ex).abs());
                if ex >= floor && lin > 0.0 {
                    db = db.max((20.0 * libm::log10(lin / ex)).abs());
                }
            }
        }
        (q16, db, fl)
    }

    /// The shapes of the ruling: an equal-power crossfade and dB ramps of 6, 24 and 60 dB, each over 10 ms, 1 s and 2 h:
    /// (name, length, the schedule's edge value, the continuous curve).
    #[allow(clippy::type_complexity)]
    fn shapes() -> Vec<(std::string::String, i64, std::boxed::Box<dyn Fn(i64) -> u32>, std::boxed::Box<dyn Fn(i64) -> f64>)> {
        let one = ENV_ONE as f64;
        let mut v: Vec<(std::string::String, i64, std::boxed::Box<dyn Fn(i64) -> u32>, std::boxed::Box<dyn Fn(i64) -> f64>)> = Vec::new();
        for (dn, d) in [("10 ms", 10_000_000i64), ("1 s", 1_000_000_000), ("2 h", 7_200 * 1_000_000_000)] {
            let x = Crossfade { at: 0, dur: d, curve: Curve::EqualPower, partner: Partner::Clip };
            v.push((std::format!("equal-power crossfade over {dn}"), d, std::boxed::Box::new(move |t| rise(&x, t)), std::boxed::Box::new(move |t| one * libm::sin(core::f64::consts::FRAC_PI_2 * t as f64 / d as f64))));
            for db in [6i32, 24, 60] {
                let g = GainEnv::EMPTY.with(0, -100 * db).unwrap().with(d, 0).unwrap();
                v.push((std::format!("{db} dB ramp over {dn}"), d, std::boxed::Box::new(move |t| cdb_q16(g.at(t) - g.peak())), std::boxed::Box::new(move |t| one * libm::pow(10.0, -(db as f64) * (1.0 - t as f64 / d as f64) / 20.0))));
            }
        }
        v
    }

    /// SR1481, the ruling's measurement: the gain error of linear segments against the exact curve, in dB and in 16-bit
    /// LSB at full scale (Q16 / 2), for each shape at a series of steps; the fine step must keep every shape within half
    /// an LSB. Printed (the evidence's table) and asserted at [`CURVE_FINE_STEP_NS`].
    #[test]
    fn audiorunscurvefine_gain_error_of_the_fine_step() {
        let steps = [1_000_000i64, 500_000, 200_000, 100_000, 50_000, 20_000, 10_000];
        let mut fits = Vec::new();
        for &step in &steps {
            let mut over = 0f64;
            for (name, d, f, r) in shapes() {
                let (q16, db, fl) = worst(&*f, &*r, d, step);
                std::println!("[sr1481] step {:>7} ns  {name:<34} {:>9.3} LSB16  {:>9.5} dB  (today's floor {:>7.3} LSB16; added {:>8.3})", step, q16 / 2.0, db, fl / 2.0, (q16 - fl).max(0.0) / 2.0);
                over = over.max((q16 - fl).max(0.0) / 2.0);
            }
            std::println!("[sr1481] step {step} ns: the most any shape adds beyond today's precision: {over:.3} LSB16");
            if over <= 0.5 {
                fits.push(step);
            }
        }
        std::println!("[sr1481] the longest step adding at most half an LSB to every shape: {:?}", fits.first());
        let at = shapes().into_iter().map(|(_, d, f, r)| { let (q, _, fl) = worst(&*f, &*r, d, CURVE_FINE_STEP_NS); (q - fl).max(0.0) / 2.0 }).fold(0f64, f64::max);
        assert!(at <= 0.5, "CURVE_FINE_STEP_NS {CURVE_FINE_STEP_NS}: {at} LSB16");
    }
}
