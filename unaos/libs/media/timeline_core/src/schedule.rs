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
//! STRIAOPACITY (LEDGER SR868): a winning clip below [`crate::OPAQUE`] carries a Dissolve [`VideoMix`] of the highest video track under it (its clip at its own tick, or black) at `t = opacity / 100`, the outgoing-run slot holding the track below; an opaque winner's step is unchanged, and a stack of more than two layers is refused by name ([`ScheduleError::Opacity`]).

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
    /// STRIAOPACITY (SR868): a non-opaque clip of this source over a transition or a second non-opaque layer (two layers only).
    Opacity(SourceId),
}

impl core::fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ScheduleError::Range => f.write_str("bad range"),
            ScheduleError::Invalid(e) => write!(f, "invalid timeline: {e}"),
            ScheduleError::OutOfSource(s) => write!(f, "clip past the end of source {}", s.0),
            ScheduleError::NoKeyframe(s) => write!(f, "source {} has no stream to seek", s.0),
            ScheduleError::Opacity(s) => write!(f, "source {} is not opaque over a transition or a second non-opaque layer (two layers only)", s.0),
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
    let mut m_next: Option<(SourceId, i64)> = None; // NLE3: the transition's outgoing run
    // The previous video step's (source, the source tick it would continue at).
    let mut v_next: Option<(SourceId, i64)> = None;
    // NLE4: the audio steps are the mix runs' headers, one per run.
    let runs = if audio { audio_runs(tl, range.clone(), idx)? } else { Vec::new() };
    let mut run = runs.iter().peekable();
    for t in range.clone() {
        if video {
            let win = top(tl, Kind::Video, t);
            let step = match (black_over(tl, t, win.map(|w| w.0)), win) {
                (Some((ti, x)), _) => black_step(tl, idx, ti, &x, t, &mut v_next, &mut m_next)?,
                (None, Some((ti, ci))) => {
                    let c = tl.tracks[ti].clips[ci];
                    let src_t = c.src_in + (t - c.at);
                    let m0 = m_next; let vmix = vmix_for(tl, idx, ti, ci, t, v_next, &mut m_next)?; let vmix = opacity_mix(tl, idx, ti, ci, t, vmix, (v_next, m0), &mut m_next)?; // STRIAOPACITY (SR868): a non-opaque winner mixes the track below (file tail)
                    let seek = seek_for(tl, idx, Kind::Video, c.src, src_t, hand_back_prev(vmix.is_some(), m0, v_next, (c.src, src_t)))?; // STRIAOPACITYNEXT (SR993): the lower run positioned by the overlay continues without a seek (file tail)
                    v_next = Some((c.src, src_t + 1));
                    Step { kind: Kind::Video, track: Some(ti), src: Some(c.src), src_t, out_t: t, len: 1, seek, vmix }
                }
                (None, None) => {
                    (v_next, m_next) = (None, None);
                    Step { kind: Kind::Video, track: None, src: None, src_t: 0, out_t: t, len: 1, seek: None, vmix: None }
                }
            };
            out.push(step);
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
        Step { kind: Kind::Audio, track, src, src_t, out_t: self.out_t, len: self.len, seek, vmix: None }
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
    Ok(Step { kind: Kind::Video, track: Some(ti), src: None, src_t: 0, out_t: t, len: 1, seek: None, vmix: Some(vmix) })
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
    if c.opacity_at(t) == crate::OPAQUE && !keep_lower(tl, ti, ci, t, vmix.is_some()) { // STRIAOPACITYRUN (SR9135): an opaque tick between two dips keeps the lower run (file tail). STRIAOPACITYKEYS (SR9048): the percent at this tick (`Clip::opacity_at`, lib.rs tail)
        return Ok(vmix);
    }
    if vmix.is_some() {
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
    if lc.opacity_at(t) != crate::OPAQUE || tl.tracks[li].transitions.iter().any(|x| x.at == lc.at && t < lc.at + x.dur) {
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
fn below(tl: &Timeline, ti: usize, t: i64) -> Option<(usize, usize)> {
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

// ---- STRIAMARKSELECTION (LEDGER SR9272): the shown clip for the mark words (named tail block) ----
// The editor's `mark-clip` word marks the clip the picture shows at the playhead: THE one pick ([`top`]), read through this
// crate-visible door (sibling branches make `top` itself pub: the fold may call it directly and drop this wrapper).

/// The `(track, clip index)` [`top`] picks for `kind` at tick `t`: the highest track of that kind with a clip covering `t`.
pub(crate) fn top_at(tl: &Timeline, kind: Kind, t: i64) -> Option<(usize, usize)> {
    top(tl, kind, t)
}
