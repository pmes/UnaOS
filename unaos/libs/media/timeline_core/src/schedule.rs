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

use alloc::vec::Vec;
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
    /// Its source tick (in its handle: `src_out + k`).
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
}

impl core::fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ScheduleError::Range => f.write_str("bad range"),
            ScheduleError::Invalid(e) => write!(f, "invalid timeline: {e}"),
            ScheduleError::OutOfSource(s) => write!(f, "clip past the end of source {}", s.0),
            ScheduleError::NoKeyframe(s) => write!(f, "source {} has no stream to seek", s.0),
            ScheduleError::Opacity(s) => write!(f, "source {} is not opaque over a transition, or tops a stack of more than four layers", s.0),
        }
    }
}

/// The winner at tick `t` for `kind`: (track index, clip index).
fn top(tl: &Timeline, kind: Kind, t: i64) -> Option<(usize, usize)> {
    tl.tracks.iter().enumerate().rev().filter(|(_, tr)| tr.kind == kind).find_map(|(i, _)| tl.clip_at(i, t).map(|c| (i, c)))
}

/// The schedule for output ticks `range` (see the module docs).
pub fn schedule(tl: &Timeline, range: Range<i64>, idx: &dyn SourceIndex) -> Result<Vec<Step>, ScheduleError> {
    check(tl, &range, idx)?;
    handles_fit(tl, idx)?;
    let has = |k: Kind| tl.tracks.iter().any(|t| t.kind == k);
    let (video, audio) = (has(Kind::Video), has(Kind::Audio));
    let mut out = Vec::new();
    let mut m_next: Option<(SourceId, i64)> = None; let mut s_next: [Option<(SourceId, i64)>; STACK_UNDER] = [None; STACK_UNDER]; // STRIASTACK (SR9066): each stack index's continuation. NLE3: the transition's outgoing run
    // The previous video step's (source, the source tick it would continue at).
    let mut v_next: Option<(SourceId, i64)> = None;
    // NLE4: the audio steps are the mix runs' headers, one per run.
    let runs = if audio { audio_runs(tl, range.clone(), idx)? } else { Vec::new() };
    let mut run = runs.iter().peekable();
    for t in range.clone() {
        if video {
            let win = top(tl, Kind::Video, t);
            let step = match (black_over(tl, t, win.map(|w| w.0)), win) {
                (Some((ti, x)), _) => hand_on_prev(out.iter().rev().find(|p| p.kind == Kind::Video), black_step(tl, idx, ti, &x, t, &mut v_next, &mut m_next)?), // STRIAKSTACKJOB (SR9207): a to-black step after a stack hands its outgoing on too (STRIASTACKINDEX's tail fn)
                (None, Some((ti, ci))) => {
                    let c = tl.tracks[ti].clips[ci];
                    let src_t = c.src_in + (t - c.at);
                    let m0 = m_next; let vmix = vmix_for(tl, idx, ti, ci, t, v_next, &mut m_next)?; let vmix = opacity_mix(tl, idx, ti, ci, t, vmix, (v_next, m0), &mut m_next)?; let stack = stack_under(tl, idx, ti, ci, t, &mut s_next)?; // STRIASTACK (SR9066): the layers under the mixed one (file tail). STRIAOPACITY (SR868): a non-opaque winner mixes the track below (file tail)
                    let seek = seek_for(tl, idx, Kind::Video, c.src, src_t, hand_back_prev(vmix.is_some(), m0, v_next, (c.src, src_t)))?; // STRIAOPACITYNEXT (SR993): the lower run positioned by the overlay continues without a seek (file tail)
                    v_next = Some((c.src, src_t + 1));
                    hand_on_prev(out.iter().rev().find(|p| p.kind == Kind::Video), Step { kind: Kind::Video, track: Some(ti), src: Some(c.src), src_t, out_t: t, len: 1, seek, vmix, stack }) // STRIASTACKINDEX (SR9173): a layer the previous step's slot continues carries no seek (file tail)
                }
                (None, None) => {
                    (v_next, m_next) = (None, None);
                    Step { kind: Kind::Video, track: None, src: None, src_t: 0, out_t: t, len: 1, seek: None, vmix: None, stack: NO_STACK }
                }
            };
            if step.stack == NO_STACK { s_next = [None; STACK_UNDER]; } out.push(step);
        }
        if let Some(r) = run.next_if(|r| r.out_t == t) {
            out.push(r.header());
        }
    }
    Ok(out)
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
    /// The clip's gain, centi-dB.
    pub gain_cdb: i32,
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

/// NLE4: the audio mix runs for output ticks `range` (see the module docs).
pub fn audio_runs(tl: &Timeline, range: Range<i64>, idx: &dyn SourceIndex) -> Result<Vec<AudioRun>, ScheduleError> {
    check(tl, &range, idx)?;
    let tracks: Vec<usize> = (0..tl.tracks.len()).filter(|&i| tl.tracks[i].kind == Kind::Audio).collect();
    if tracks.is_empty() {
        return Ok(Vec::new());
    }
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
                    (ci, seg, xpiece(xfade(ti, ci, t), t))
                }).or_else(|| black_key(tl, ti, t))
            })
            .collect()
    };
    // Per track: (source, the source tick its previous layer would continue at).
    let mut next: Vec<Option<(SourceId, i64)>> = alloc::vec![None; tl.tracks.len()];
    // NLE3b: the same for each track's UNDER layer (the outgoing's handle inside a crossfade).
    let mut xnext: Vec<Option<(SourceId, i64)>> = alloc::vec![None; tl.tracks.len()];
    let mut out = Vec::new();
    let mut t = range.start;
    while t < range.end {
        let here = key(t);
        let mut end = t + 1;
        while end < range.end && key(end) == here {
            end += 1;
        }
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
                    let src_t = c.src_in + (t - c.at);
                    let seek = seek_for(tl, idx, Kind::Audio, c.src, src_t, next[ti])?;
                    next[ti] = Some((c.src, src_t + (end - t)));
                    layers.push(Layer { track: ti, src: c.src, src_t, seek, gain_cdb: c.gain_cdb, env });
                }
                None => (next[ti], xnext[ti]) = (None, None),
            }
        }
        out.push(AudioRun { out_t: t, len: end - t, layers });
        t = end;
    }
    Ok(out)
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
    idx.keyframe_ns(src, kind, tl.tb.to_ns(src_t)).map(Some).ok_or(ScheduleError::NoKeyframe(src))
}

/// NLE4: clip `c`'s fade envelope at timeline tick (edge) `t`, Q16: rising over `at..at + fade_in`, falling over
/// `end - fade_out..end`, full between.
fn env_q16(c: &crate::Clip, t: i64) -> u32 {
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
    let src_t = o.src_out + k;
    let seek = seek_for(tl, idx, Kind::Video, o.src, src_t, if k == 0 { v_next } else { *m_next })?;
    *m_next = Some((o.src, src_t + 1));
    Ok(Some(VideoMix { kind: x.kind, src: Some(o.src), src_t, seek, t: w }))
}

/// NLE3: every transition's outgoing handle lies inside what the index says the source holds.
fn handles_fit(tl: &Timeline, idx: &dyn SourceIndex) -> Result<(), ScheduleError> {
    for tr in &tl.tracks {
        for x in tr.transitions.iter().filter(|x| !x.from_black) {
            if let Some(o) = tr.clips.iter().find(|c| c.end() == x.at) {
                if idx.duration(o.src).is_some_and(|d| o.src_out + x.dur > d) {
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
    let src_t = o.src_out + (t - x.at);
    let seek = seek_for(tl, idx, Kind::Audio, o.src, src_t, *xnext)?;
    *xnext = Some((o.src, src_t + (end - t)));
    let tail = env_q16(o, o.end()) as i64;
    let fall = |e: i64| (xfade_weight(x.curve, ENV_ONE - ramp_q16(x, e)) as i64 * tail / ENV_ONE as i64) as u32;
    Ok(Layer { track: ti, src: o.src, src_t, seek, gain_cdb: o.gain_cdb, env: [fall(t), fall(end)] })
}

/// NLE3cBLACK (LEDGER SR323): the highest video track above the clip winner's (`above`; any when `None`) whose
/// transition TO black spans tick `t`, with that transition.
fn black_over(tl: &Timeline, t: i64, above: Option<usize>) -> Option<(usize, crate::Transition)> {
    tl.tracks
        .iter()
        .enumerate()
        .rev()
        .filter(|(i, tr)| tr.kind == Kind::Video && above.is_none_or(|a| *i > a))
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
    let src_t = o.src_out + k;
    let seek = seek_for(tl, idx, Kind::Video, o.src, src_t, if k == 0 { *v_next } else { *m_next })?;
    (*v_next, *m_next) = (None, Some((o.src, src_t + 1)));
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
fn xpiece(x: Option<crate::Crossfade>, t: i64) -> i64 {
    match x {
        None => -1,
        Some(x) if x.curve == crate::Curve::EqualPower => t + 1,
        Some(_) => 0,
    }
}

/// A gap tick `t` of audio track `ti` inside a fade to silence: keyed as the outgoing clip (segment 3, past its end).
fn black_key(tl: &Timeline, ti: usize, t: i64) -> Option<(usize, u8, i64)> {
    let tr = &tl.tracks[ti];
    let ci = tr.clips.iter().rposition(|c| c.end() <= t)?;
    let x = tl.fade_to_silence(ti, ci).filter(|x| x.at <= t && t < x.at + x.dur)?;
    Some((ci, 3, xpiece(Some(x), t)))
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
    if c.opacity == crate::OPAQUE {
        return Ok(vmix);
    }
    if vmix.is_some() {
        return Err(ScheduleError::Opacity(c.src));
    }
    let lower = below(tl, ti, t);
    if black_over(tl, t, lower.map(|l| l.0)).is_some_and(|(i, _)| i < ti) {
        return Err(ScheduleError::Opacity(c.src));
    }
    let w = Frac { num: c.opacity as i64, den: 100 };
    let Some((li, lci)) = lower else {
        *m_next = None;
        return Ok(Some(VideoMix { kind: TransitionKind::Dissolve, src: None, src_t: 0, seek: None, t: w }));
    };
    let lc = tl.tracks[li].clips[lci];
    if tl.tracks[li].transitions.iter().any(|x| x.at == lc.at && t < lc.at + x.dur) {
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
