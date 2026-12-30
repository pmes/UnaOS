// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIARENDER: the sound road, moved from Stria's render (`Aud::fill/seat/drain/take/take_at`, `mix_run`, `mix_into`,
//! `to_i16`, `take_rated`, `take_reversed`, `take_kept`) and generic over the face's [`AudioRun`]: every audio track's
//! layer of a run on its own slot (a crossfade's under layer on the track's second slot, `AudioRun::under`), resampled to
//! the project rate by audio_core's ONE `resample::Sinc`, x gain x envelope x pan (audio_core's `ramp`), summed in i64
//! and clamped to PCM16 ONCE: one stream. A run is mixed in chunks, every term addressed by its frame in the run, so a
//! chunk's bytes are the whole run's. Every audio open starts at the keyframe at or before (target - the stream's
//! pre-roll), so a decoder's inexact first frames are never heard.

use alloc::vec::Vec;

use super::{not_yet, AudioRun, Error, Source};
use crate::schedule::{self, AudioRun as Run, Layer};
use crate::{Kind, SourceId, Timeline};
use audio_core::resample::{self, Sinc};
use audio_core::stretch::Wsola;

/// Frames mixed per chunk.
pub const CHUNK: usize = 1024;
/// A kept-pitch stream's read block (Stria's `KEPT_CHUNK`).
const KEPT_CHUNK: i64 = 4096;

/// Nanoseconds to a sample index at `rate`, rounded half away from zero. RENDERGUARD-PTS (LEDGER SR1402): the product is
/// in i128 (|ns| < 2^63, rate < 2^32: no overflow) and the index saturates into i64 (a lying pts never wraps).
pub fn samples(ns: i64, rate: u32) -> i64 {
    let n = ns as i128 * rate as i128;
    let s = if n >= 0 { (n + 500_000_000) / 1_000_000_000 } else { (n - 500_000_000) / 1_000_000_000 };
    s.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

/// The source range a clip plays (a rated clip's span at its speed; a kept-pitch or 1x clip its own in / out).
pub fn played_src(c: &crate::Clip) -> core::ops::Range<i64> {
    let q = if c.rate_q16 == 0 { 0x1_0000 } else { c.rate_q16 };
    let len = c.len();
    if q == 0x1_0000 || len <= 0 || c.keep_pitch {
        return c.src_in..c.src_out;
    }
    let span = ((len as i128 * q as i128 + 0xFFFF) >> 16) as i64;
    let lo = if c.reverse { c.src_at(c.end() - 1) } else { c.src_in };
    lo..lo + span
}

/// An `f32` sample (full scale +-1) as a 16-bit value, rounded and clamped. THE rule (STRIAEXPORT SR1376, public as
/// `timeline_core::render::to_i16`): `x` x 32768 in f64 (exact), rounded half away from zero (`math_core::round`), clamped to
/// -32768..=32767; NaN gives 0 (the saturating cast), +-infinity the clamp's ends.
pub fn to_i16(x: f32) -> i64 {
    math_core::round(x as f64 * 32768.0).clamp(-32768.0, 32767.0) as i64
}

/// A kept-pitch slot's stretch stream.
struct Kept {
    w: Wsola,
    q: u32,
    oc: i64,
    s_in: i64,
    next: i64,
    out_next: i64,
    out: Vec<f32>,
}

/// One audio decode run and its buffer: `buf[0]` is source sample `buf_at`.
pub(crate) struct Aud<A: AudioRun> {
    pub(crate) src: SourceId,
    origin: i64,
    rate: u32,
    ch: usize,
    a: A,
    buf: Vec<f32>,
    buf_at: i64,
    started: bool,
    done: bool,
    rs: Option<Sinc>,
    kept: Option<Kept>,
    block: Vec<f32>,
    /// RENDERGUARD-PTS (SR1402): a block read whose first frame (`at`, source sample) lies past the sample asked for,
    /// waiting in `block` (`frames` of it): the hole before it is laid only as far as asked.
    pend: Option<(i64, usize)>,
    /// LIVEGROW (SR1431): its source grows this call (a read's `Ok(None)` is "not yet"); the run index that opened it (a
    /// first chunk retried after a wait does not reopen it).
    growing: bool,
    tag: usize,
}

impl<A: AudioRun> Aud<A> {
    pub(crate) fn stood_in(&self) -> bool {
        self.a.stood_in()
    }
    /// The source sample after the buffer's last.
    fn end(&self) -> i64 {
        self.buf_at.saturating_add((self.buf.len() / self.ch) as i64)
    }
    /// Silence from the buffer's end to source sample `to` (a hole); nothing when `to` is not past it.
    fn hole(&mut self, to: i64) {
        let end = self.end();
        if to > end {
            let n = usize::try_from(to.saturating_sub(end)).unwrap_or(usize::MAX).saturating_mul(self.ch);
            self.buf.resize(self.buf.len().saturating_add(n), 0.0);
        }
    }
    /// The pending block's `frames` laid at source sample `at`: after a hole, or its frames the buffer already covers
    /// dropped (a pts before the buffered end; a pts of i64::MIN drops the whole block).
    fn lay(&mut self, at: i64, frames: usize) {
        let ch = self.ch;
        self.hole(at);
        let end = self.end();
        let skip = if at < end { usize::try_from(end.saturating_sub(at)).unwrap_or(usize::MAX).saturating_mul(ch) } else { 0 };
        if skip < frames * ch {
            self.buf.extend_from_slice(&self.block[skip..frames * ch]);
        }
    }
    /// Decode until source sample `want` is buffered; at the stream's end `Short`, or (`soft`) whatever there is.
    /// RENDERGUARD-PTS (SR1402): every `want` is inside the run the schedule plays, so a block whose pts lies past it waits
    /// (`pend`) and only the silence up to `want` is laid: a pts of i64::MAX is the run's end, never a hole grown to it.
    fn fill(&mut self, want: i64, soft: bool) -> Result<(), Error> {
        let ch = self.ch;
        loop {
            if self.started && self.end() >= want {
                return Ok(());
            }
            if let Some((at, frames)) = self.pend {
                if at > want {
                    self.hole(want);
                    return Ok(());
                }
                self.pend = None;
                self.lay(at, frames);
                continue;
            }
            if self.done {
                return if soft { Ok(()) } else { Err(Error::Short(self.src)) };
            }
            // bounded: ch <= u16::MAX, so CHUNK * ch <= 1024 * 65535 < 2^26
            if self.block.len() < CHUNK * ch {
                self.block.resize(CHUNK * ch, 0.0);
            }
            match self.a.read(&mut self.block)? {
                None if self.growing => return Err(not_yet(self.src)), // LIVEGROW (SR1431): not the end, `soft` included
                None => self.done = true,
                Some((_, 0)) => {}
                // RENDERGUARD (SR1400): a read claiming more frames than `block` holds is refused, never sliced
                Some((_, frames)) if frames > self.block.len() / ch => {
                    return Err(Error::Count { src: self.src, what: "audio read", said: frames, room: self.block.len() / ch });
                }
                Some((pts, frames)) => {
                    let at = match pts {
                        Some(p) => samples(p.saturating_sub(self.origin), self.rate), // RENDERGUARD-PTS: never wraps
                        None => self.end(),
                    };
                    if !self.started {
                        // the first block seats the buffer: at its pts, or (a pts past what is asked) at `want`, the
                        // silence before it laid as it is asked for
                        self.started = true;
                        self.buf.clear();
                        self.buf_at = at.min(want);
                    }
                    self.pend = Some((at, frames));
                }
            }
        }
    }
    /// The buffer's head moved to source sample `start` (a hole before the buffer is silence).
    fn seat(&mut self, start: i64) {
        let ch = self.ch;
        // RENDERGUARD-PTS (SR1402): the distances saturate (a buffer seated at a lying pts); a pad is at most what the
        // caller then drains (`buf_at` never lies past the sample asked for: `fill`)
        let frames = |d: i64| usize::try_from(d).unwrap_or(usize::MAX).saturating_mul(ch);
        if start >= self.buf_at {
            let drop = frames(start.saturating_sub(self.buf_at)).min(self.buf.len());
            self.buf.drain(..drop);
        } else {
            let pad = frames(self.buf_at.saturating_sub(start));
            self.buf.splice(0..0, core::iter::repeat_n(0.0, pad));
        }
        self.buf_at = start;
    }
    /// Source samples `start..start + n`, drained.
    fn take(&mut self, start: i64, n: i64) -> Result<Vec<f32>, Error> {
        self.fill(start + n, false)?;
        let ch = self.ch;
        self.seat(start);
        let take = (n.max(0) as usize * ch).min(self.buf.len());
        let out: Vec<f32> = self.buf.drain(..take).collect();
        self.buf_at += n.max(0);
        Ok(out)
    }
    /// LIVEGROW (SR1431): the fills [`Aud::take_at`] of the same arguments makes, and nothing drained: the two-phase
    /// chunk's first phase (a wait here loses no sample; the take that follows cannot wait).
    fn prepare(&mut self, out_start: i64, n: i64, out_rate: u32) -> Result<(), Error> {
        if self.rate == out_rate {
            return self.fill(out_start + n, false);
        }
        if n <= 0 {
            return Ok(());
        }
        if self.rs.as_ref().map(|s| s.rates()) != Some((self.rate, out_rate)) {
            self.rs = Some(Sinc::new(self.rate, out_rate, self.ch));
        }
        let h = self.rs.as_ref().expect("built above").delay() as i64;
        let (i1, _, _) = resample::linear_pos(out_start + n - 1, self.rate, out_rate);
        self.fill(i1 + 1, false)?;
        self.fill(i1 + h + 1, true)
    }
    /// Output samples `out_start..out_start + n` at `out_rate`: the source's own when the rates agree, else the sinc.
    fn take_at(&mut self, out_start: i64, n: i64, out_rate: u32) -> Result<Vec<f32>, Error> {
        if self.rate == out_rate {
            return self.take(out_start, n);
        }
        if n <= 0 {
            return Ok(Vec::new());
        }
        if self.rs.as_ref().map(|s| s.rates()) != Some((self.rate, out_rate)) {
            self.rs = Some(Sinc::new(self.rate, out_rate, self.ch));
        }
        let h = self.rs.as_ref().expect("built above").delay() as i64;
        let (i0, _, _) = resample::linear_pos(out_start, self.rate, out_rate);
        let (i1, _, _) = resample::linear_pos(out_start + n - 1, self.rate, out_rate);
        self.fill(i1 + 1, false)?;
        self.fill(i1 + h + 1, true)?;
        self.seat(i0 - h + 1);
        Ok(self.rs.as_ref().expect("built above").at(&self.buf, self.buf_at, out_start, n as usize))
    }
}

/// The mix's context for one run.
pub(crate) struct Mix<'a> {
    pub tl: &'a Timeline,
    pub rate: u32,
    pub ch: u16,
    pub seeks: &'a mut u64,
    /// Frames a reversed layer reads per window (`usize::MAX`: the whole run, one read).
    pub rev_chunk: usize,
    /// LIVEGROW (SR1431): the sources growing this call; the run being mixed (its index).
    pub growing: &'a [SourceId],
    pub ri: usize,
    /// RENDER-PCM-FLOAT (LEDGER SR1466): mix this chunk into `out_f` (f64, full scale 1.0) instead of the i64 acc: the SAME
    /// layers, order and Q16 coefficients, the source sample never rounded, never clamped. Only when a sink takes float.
    pub float: bool,
    pub out_f: Vec<f64>,
}

/// Source `src`'s audio opened at the keyframe at or before `t_ns - pre-roll` (`seek` when there is no pre-roll).
fn open<S: Source>(m: &mut Mix, src: &mut S, id: SourceId, t_ns: i64, seek: Option<i64>) -> Result<Aud<S::A>, Error> {
    let f = src.facts(m.tl, id).and_then(|f| f.audio).ok_or(Error::NoStream(id, Kind::Audio))?;
    let key = match seek.filter(|&k| k != super::PENDING_KEY) {
        Some(k) if f.preroll == 0 => k,
        _ => {
            let pre = f.preroll as i64 * 1_000_000_000 / f.rate.max(1) as i64; // < 2^32 x 10^9 < 2^63
            match src.keyframe_ns(id, Kind::Audio, t_ns.saturating_sub(pre)) {
                Some(k) => k,
                None if m.growing.contains(&id) => return Err(not_yet(id)), // LIVEGROW (SR1431): not buffered yet
                None => return Err(Error::NoStream(id, Kind::Audio)),
            }
        }
    };
    let a = src.open_audio(id, key, m.ch)?;
    *m.seeks += 1;
    Ok(Aud { src: id, origin: a.origin_ns(), rate: a.rate(), ch: a.channels().max(1) as usize, a, buf: Vec::new(), buf_at: 0, started: false, done: false, rs: None, kept: None, block: Vec::new(), pend: None, growing: m.growing.contains(&id), tag: m.ri })
}

/// The per-layer state a run carries across its chunks: a reversed layer's window.
#[derive(Default)]
pub(crate) struct RevWin {
    /// Output frames `at..at + len` of the run, already reversed.
    at: usize,
    pcm: Vec<f32>,
    /// STRIA-CHANNEL-MAP (SR1393): the window's channel count (its reel's own).
    ch: usize,
}

/// Run `run`'s output frames `j0..j0 + k` (of `n`) on `auds`: the master acc and, with `taps`, each track's own sum.
#[allow(clippy::too_many_arguments)]
pub(crate) fn mix_chunk<S: Source>(
    m: &mut Mix,
    src: &mut S,
    run: &Run,
    auds: &mut [Option<Aud<S::A>>],
    rev: &mut Vec<RevWin>,
    s0: i64,
    n: i64,
    j0: i64,
    k: i64,
    mut taps: Option<&mut Vec<Vec<i64>>>,
) -> Result<Vec<i64>, Error> {
    let chn = m.ch.max(1) as usize;
    let mut acc = alloc::vec![0i64; if m.float { 0 } else { k.max(0) as usize * chn }];
    if m.float {
        m.out_f = alloc::vec![0f64; k.max(0) as usize * chn]; // RENDER-PCM-FLOAT (SR1466): the only accumulator this chunk
    }
    let tracks = auds.len() / 2;
    if let Some(t) = taps.as_mut() {
        **t = alloc::vec![alloc::vec![0i64; acc.len()]; tracks];
    }
    if j0 == 0 {
        for t in 0..tracks {
            if !(0..run.layers.len()).any(|li| run.under(li) && run.layers[li].track == t) {
                auds[tracks + t] = None;
            }
        }
        rev.clear();
        rev.resize_with(run.layers.len(), RevWin::default);
    }
    // LIVEGROW (SR1431): this call's answer on every slot; a first chunk retried after a wait does not reopen a slot
    // this run opened
    for a in auds.iter_mut().flatten() {
        a.growing = m.growing.contains(&a.src);
    }
    let opens = |j0: i64, l: &Layer, lo: Option<i64>, a: &Option<Aud<S::A>>, ri: usize| {
        j0 == 0 && lo.is_none() && (l.seek.is_some() || a.as_ref().map(|a| a.src) != Some(l.src)) && !a.as_ref().is_some_and(|a| a.src == l.src && a.tag == ri)
    };
    // LIVEGROW (SR1431): THE TWO-PHASE CHUNK. When a layer's source grows, every layer is first opened and FILLED to
    // what its take will read (`prepare`; nothing drained), so a wait loses no sample of any layer; the takes below
    // then cannot wait. A reversed or kept-pitch layer on a growing source is refused by name (it cannot pause).
    if run.layers.iter().any(|l| m.growing.contains(&l.src)) {
        for (li, l) in run.layers.iter().enumerate() {
            let si = if run.under(li) { tracks + l.track } else { l.track };
            let lo = run.reverse_lo(m.tl, li);
            let growing = m.growing.contains(&l.src);
            let q = run.layer_rate(m.tl, li);
            let kept_layer = run.layer_clip(m.tl, li).is_some_and(|c| c.keep_pitch && q != 0x1_0000 && q != 0);
            if growing && lo.is_some() {
                return Err(Error::Growing { src: l.src, what: "reverse" });
            }
            if growing && kept_layer {
                return Err(Error::Growing { src: l.src, what: "kept pitch" });
            }
            if lo.is_some() || kept_layer {
                continue; // a fixed source's reversed / kept layer: it cannot wait
            }
            if opens(j0, l, lo, &auds[si], m.ri) {
                auds[si] = Some(open(m, src, l.src, m.tl.tb.to_ns(l.src_t), l.seek)?);
            }
            let a = auds[si].as_mut().expect("opened above");
            if q == 0x1_0000 || q == 0 {
                a.prepare(samples(m.tl.tb.to_ns(l.src_t), m.rate) + j0, k, m.rate)?;
            } else {
                let eff = schedule::rated_hz(m.rate, q);
                a.prepare(samples(m.tl.tb.to_ns(l.src_t), eff) + j0, k, eff)?;
            }
        }
    }
    for (li, l) in run.layers.iter().enumerate() {
        let si = if run.under(li) { tracks + l.track } else { l.track };
        let lo = run.reverse_lo(m.tl, li);
        if opens(j0, l, lo, &auds[si], m.ri) {
            auds[si] = Some(open(m, src, l.src, m.tl.tb.to_ns(l.src_t), l.seek)?);
        }
        let pcm = match kept(m, src, run, li, &mut auds[si], s0 + j0, k)? {
            Some(p) => p,
            None => match lo {
                Some(lo) => reversed(m, src, run, li, lo, &mut auds[si], &mut rev[li], n, j0, k)?,
                None => rated(m, run, li, auds[si].as_mut().expect("opened above"), j0, k)?,
            },
        };
        // STRIA-CHANNEL-MAP (SR1393): the layer is at its reel's own count; a count the map has no layout for is refused by name
        let (from, rate) = auds[si].as_ref().map_or((chn, m.rate), |a| (a.ch, a.rate));
        if !maps(from, chn) {
            return Err(Error::Format { src: l.src, rate, channels: from as u16 });
        }
        if m.float {
            mix_into_f(&mut m.out_f, &pcm, l, n, j0, from, chn); // RENDER-PCM-FLOAT (SR1466): no taps on the float road
            continue;
        }
        mix_into(&mut acc, &pcm, l, n, j0, from, chn);
        if let Some(t) = taps.as_mut() {
            mix_into(&mut t[l.track], &pcm, l, n, j0, from, chn);
        }
    }
    Ok(acc)
}

/// STRIA-CHANNEL-MAP (LEDGER SR1393): a reel of `from` channels plays in a project of `to`: the same count, or one the
/// map has a layout for: mono -> stereo, stereo -> mono, and (RENDER-CHANNEL-MAP-ALL, LEDGER SR1463) 3 to 8 channels ->
/// stereo or mono by ITU-R BS.775. More than 8 has no layout (refused by name, `Error::Format`).
pub(crate) fn maps(from: usize, to: usize) -> bool {
    from == to || matches!((from, to), (1, 2) | (2, 1)) || ((3..=8).contains(&from) && (to == 1 || to == 2))
}

/// RENDER-CHANNEL-MAP-ALL (LEDGER SR1463): the ONE downmix of a 3-8-channel frame `w` (WAVE order, 16-bit values) to its
/// left and right sides in Q16, c = [`DOWNMIX_Q16`] (1/sqrt 2), LFE dropped, unnormalised (a full-scale frame on every
/// channel exceeds full scale, as 5.1's always did: the export clamps once; the float road does not clamp). A count is
/// AMBIGUOUS (4 = quad or 3.1, 5 = 5.0 or 4.1, 6 = 5.1 or hexagonal, 7 = 6.1 or 7.0): the rule is the DEFAULT layout for
/// the count below; a container's channel mask is not honoured (owed: CHANNEL-LAYOUT-MASK):
/// - 3 FL FR FC:                    L = FL + c FC;              R = FR + c FC
/// - 4 FL FR BL BR (quad):          L = FL + c BL;              R = FR + c BR
/// - 5 FL FR FC BL BR (5.0):        L = FL + c (FC + BL);       R = FR + c (FC + BR)
/// - 6 FL FR FC LFE BL BR (5.1):    L = FL + c (FC + BL);       R = FR + c (FC + BR)   (STRIA-CHANNEL-MAP's, byte-identical)
/// - 7 FL FR FC LFE BC SL SR (6.1): L = FL + c (FC + SL) + BC/2; R = FR + c (FC + SR) + BC/2   (c c = 1/2)
/// - 8 FL FR FC LFE BL BR SL SR (7.1): L = FL + c (FC + BL + SL); R = FR + c (FC + BR + SR)
pub(crate) fn sides_q16(from: usize, w: &dyn Fn(usize) -> i128) -> (i128, i128) {
    let c = DOWNMIX_Q16;
    match from {
        3 => ((w(0) << 16) + c * w(2), (w(1) << 16) + c * w(2)),
        4 => ((w(0) << 16) + c * w(2), (w(1) << 16) + c * w(3)),
        5 => ((w(0) << 16) + c * (w(2) + w(3)), (w(1) << 16) + c * (w(2) + w(4))),
        6 => ((w(0) << 16) + c * (w(2) + w(4)), (w(1) << 16) + c * (w(2) + w(5))),
        7 => ((w(0) << 16) + c * (w(2) + w(5)) + (w(4) << 15), (w(1) << 16) + c * (w(2) + w(6)) + (w(4) << 15)),
        _ => ((w(0) << 16) + c * (w(2) + w(4) + w(6)), (w(1) << 16) + c * (w(2) + w(5) + w(7))),
    }
}

/// ITU-R BS.775's 1 / sqrt 2 in Q16: round(65536 / 1.41421356) (the centre and the surrounds into each front side).
pub(crate) const DOWNMIX_Q16: i128 = 46341;

/// One layer into the acc: each sample as i16, x its gain (Q16) x its pan (Q16, ramped between the run's edges) x its
/// envelope (Q16, linear from `env[0]` at the run's first frame toward `env[1]` at its end edge); `j0` the chunk's frame.
/// STRIA-CHANNEL-MAP (LEDGER SR1393): `pcm` is at the reel's `from` channels, the acc at the project's `to`. The same count
/// is today's term, byte for byte; otherwise [`mix_mapped`] maps it inside the one product.
pub(crate) fn mix_into(acc: &mut [i64], pcm: &[f32], l: &Layer, n: i64, j0: i64, from: usize, to: usize) {
    if from != to {
        return mix_mapped(acc, pcm, l, n, j0, from, to);
    }
    let ch = to;
    let g = audio_core::ramp::gain_q16(l.gain_cdb);
    let pw = schedule::pan_edges_q16(l, ch);
    let (e0, e1) = (l.env[0] as i64, l.env[1] as i64);
    for (j, frame) in pcm.chunks(ch).enumerate() {
        let jj = j0 + j as i64;
        let e = audio_core::ramp::at(e0, e1, jj, n);
        for (c, &x) in frame.iter().enumerate() {
            let p = audio_core::ramp::at(pw[0][c.min(1)], pw[1][c.min(1)], jj, n);
            acc[j * ch + c] += (to_i16(x) * (g * p >> 16) * e) >> 32;
        }
    }
}

/// STRIA-CHANNEL-MAP (LEDGER SR1393): one layer of a `from`-channel reel into a `to`-channel acc, the map inside the one
/// product, per output channel `c` with `k` = gain x pan(c) (Q16) and `e` the envelope (Q16), floored like every term:
/// - 1 -> 2: `x16 * k * e >> 32` on each side (unity: the pan's centre is unity, so a centred mono reel is as loud as alone);
/// - 2 -> 1: `(L16 + R16) * k * e >> 33` (exact (L + R) / 2, one floor);
/// - 6 -> 2 (WAVE order FL FR FC LFE BL BR): `L = FL<<16 + c (FC + BL)`, `R = FR<<16 + c (FC + BR)`, c = [`DOWNMIX_Q16`],
///   LFE dropped, `(side * k * e) >> 48` in i128; 6 -> 1: `((L + R) * k * e) >> 49`.
/// A mono or stereo reel never takes the i128 arm.
fn mix_mapped(acc: &mut [i64], pcm: &[f32], l: &Layer, n: i64, j0: i64, from: usize, to: usize) {
    let g = audio_core::ramp::gain_q16(l.gain_cdb);
    let pw = schedule::pan_edges_q16(l, to);
    let (e0, e1) = (l.env[0] as i64, l.env[1] as i64);
    for (j, f) in pcm.chunks(from).enumerate() {
        if f.len() < from {
            break;
        }
        let jj = j0 + j as i64;
        let e = audio_core::ramp::at(e0, e1, jj, n);
        let x = |i: usize| to_i16(f[i]);
        for c in 0..to {
            let k = g * audio_core::ramp::at(pw[0][c.min(1)], pw[1][c.min(1)], jj, n) >> 16;
            acc[j * to + c] += match from {
                1 => (x(0) * k * e) >> 32,
                2 => ((x(0) + x(1)) * k * e) >> 33,
                _ => {
                    // RENDER-CHANNEL-MAP-ALL (SR1463): the one 3-8-channel downmix ([`sides_q16`]); 5.1 as before
                    let w = |i: usize| x(i) as i128;
                    let (l, r) = sides_q16(from, &w);
                    let (num, sh) = if to == 1 { (l + r, 49) } else if c == 0 { (l, 48) } else { (r, 48) };
                    ((num * k as i128 * e as i128) >> sh) as i64
                }
            };
        }
    }
}

/// RENDER-PCM-FLOAT (LEDGER SR1466): [`mix_into`]'s term in f64, full scale 1.0: `x * k * e / 2^32` with THE SAME Q16
/// gain x pan (`k`) and envelope (`e`) and the same map ([`sides_q16`]'s layout, its c and 1/2 as `/ 65536`), where `x` is
/// the source sample itself, not `to_i16(x)`. At unity (k e = 2^32: 0 dB, centred, no fade) the term is `x` exactly, so
/// `to_i16` of the float mix is the i16 road's byte for byte; elsewhere the i16 road's per-term floor and its input
/// rounding differ from it by at most one LSB per layer (+1 for a mapped downmix), measured in the tests. Never clamped.
pub(crate) fn mix_into_f(acc: &mut [f64], pcm: &[f32], l: &Layer, n: i64, j0: i64, from: usize, to: usize) {
    let g = audio_core::ramp::gain_q16(l.gain_cdb);
    let pw = schedule::pan_edges_q16(l, to);
    let (e0, e1) = (l.env[0] as i64, l.env[1] as i64);
    const S32: f64 = 4_294_967_296.0;
    for (j, f) in pcm.chunks(from).enumerate() {
        if f.len() < from {
            break;
        }
        let jj = j0 + j as i64;
        let e = audio_core::ramp::at(e0, e1, jj, n);
        for c in 0..to {
            let k = g * audio_core::ramp::at(pw[0][c.min(1)], pw[1][c.min(1)], jj, n) >> 16;
            let ke = (k * e) as f64 / S32;
            let x = |i: usize| f[i] as f64;
            acc[j * to + c] += match (from, to) {
                (a, b) if a == b => x(c) * ke,
                (1, _) => x(0) * ke,
                (2, 1) => (x(0) + x(1)) * ke / 2.0,
                _ => {
                    let w = |i: usize| x(i);
                    let (l, r) = sides_f(from, &w);
                    (if to == 1 { (l + r) / 2.0 } else if c == 0 { l } else { r }) * ke
                }
            };
        }
    }
}

/// RENDER-PCM-FLOAT (SR1466): [`sides_q16`]'s layout in f64 (its c = DOWNMIX_Q16 / 65536, 6.1's back centre 1/2).
fn sides_f(from: usize, w: &dyn Fn(usize) -> f64) -> (f64, f64) {
    let c = DOWNMIX_Q16 as f64 / 65536.0;
    match from {
        3 => (w(0) + c * w(2), w(1) + c * w(2)),
        4 => (w(0) + c * w(2), w(1) + c * w(3)),
        5 => (w(0) + c * (w(2) + w(3)), w(1) + c * (w(2) + w(4))),
        6 => (w(0) + c * (w(2) + w(4)), w(1) + c * (w(2) + w(5))),
        7 => (w(0) + c * (w(2) + w(5)) + w(4) / 2.0, w(1) + c * (w(2) + w(6)) + w(4) / 2.0),
        _ => (w(0) + c * (w(2) + w(4) + w(6)), w(1) + c * (w(2) + w(5) + w(7))),
    }
}

/// The acc clamped to PCM16 once.
pub(crate) fn out_i16(acc: &[i64]) -> Vec<i16> {
    acc.iter().map(|a| (*a).clamp(-32768, 32767) as i16).collect()
}

/// Layer `li`'s output frames `j..j + k` at the project rate: its own samples (1x), or a rated clip's through the sinc
/// at the effective rate.
fn rated<A: AudioRun>(m: &Mix, run: &Run, li: usize, a: &mut Aud<A>, j: i64, k: i64) -> Result<Vec<f32>, Error> {
    let l = &run.layers[li];
    let q = run.layer_rate(m.tl, li);
    if q == 0x1_0000 || q == 0 {
        let start = samples(m.tl.tb.to_ns(l.src_t), m.rate);
        return a.take_at(start + j, k, m.rate);
    }
    let eff = schedule::rated_hz(m.rate, q);
    a.take_at(samples(m.tl.tb.to_ns(l.src_t), eff) + j, k, eff)
}

/// A reversed layer's output frames `j0..j0 + k`: served from its window, refilled from the run's high end down — the
/// run's forward frames read from a slot reopened before the window (pre-roll and the sinc's reach included), reversed.
#[allow(clippy::too_many_arguments)]
fn reversed<S: Source>(m: &mut Mix, src: &mut S, run: &Run, li: usize, lo: i64, slot: &mut Option<Aud<S::A>>, w: &mut RevWin, n: i64, j0: i64, k: i64) -> Result<Vec<f32>, Error> {
    let chn = m.ch.max(1) as usize;
    let l = run.layers[li];
    let mut fwd = run.clone();
    fwd.layers[li].src_t = lo;
    let mut out = Vec::with_capacity(k.max(0) as usize * chn);
    let mut j = j0 as usize;
    let end = (j0 + k) as usize;
    while j < end {
        if !(w.at..w.at + w.pcm.len() / w.ch.max(1)).contains(&j) {
            let len = m.rev_chunk.min(n as usize - j).max(1);
            let a = n as usize - j - len; // forward frames a..a + len are output frames j..j + len reversed
            let t_ns = if a == 0 {
                m.tl.tb.to_ns(lo)
            } else {
                let q = run.layer_rate(m.tl, li);
                let (rate, srate) = (m.rate, src.facts(m.tl, l.src).and_then(|f| f.audio).map_or(m.rate, |f| f.rate));
                let out = if q == 0x1_0000 || q == 0 { rate } else { schedule::rated_hz(rate, q) };
                let pos = resample::linear_pos(samples(m.tl.tb.to_ns(lo), out) + a as i64, srate, out).0;
                let h = if srate == out { 0 } else { Sinc::new(srate, out, 1).delay() as i64 };
                let reach = pos - h - 1; // the sinc's taps before the window; the pre-roll is added by `open`
                reach * 1_000_000_000 / srate.max(1) as i64
            };
            *slot = Some(open(m, src, l.src, t_ns, None)?);
            let rc = slot.as_ref().map_or(chn, |a| a.ch); // STRIA-CHANNEL-MAP (SR1393): the reel's own count
            let mut pcm = rated(m, &fwd, li, slot.as_mut().expect("opened above"), a as i64, len as i64)?;
            schedule::reverse_frames(&mut pcm, rc);
            w.at = j;
            w.pcm = pcm;
            w.ch = rc;
        }
        let wc = w.ch.max(1);
        let from = (j - w.at) * wc;
        let take = (end - j).min(w.pcm.len() / wc - (j - w.at));
        out.extend_from_slice(&w.pcm[from..from + take * wc]);
        j += take;
    }
    Ok(out)
}

/// A kept-pitch layer's `n` output frames from output sample `o` (the stretch stream continues across chunks and runs
/// of one clip); `None` otherwise, after reopening a slot that last served a kept stream so the plain read starts clean.
#[allow(clippy::too_many_arguments)]
fn kept<S: Source>(m: &mut Mix, src: &mut S, run: &Run, li: usize, slot: &mut Option<Aud<S::A>>, o: i64, n: i64) -> Result<Option<Vec<f32>>, Error> {
    let l = run.layers[li];
    let q = run.layer_rate(m.tl, li);
    let rate = m.rate;
    let Some(c) = run.layer_clip(m.tl, li).filter(|c| c.keep_pitch && q != 0x1_0000 && q != 0) else {
        if slot.as_ref().is_some_and(|a| a.kept.is_some()) {
            *slot = Some(open(m, src, l.src, m.tl.tb.to_ns(l.src_t), None)?);
        }
        return Ok(None);
    };
    let n = n.max(0);
    let oc = samples(m.tl.tb.to_ns(c.at), rate);
    let p = played_src(&c);
    let s_in = samples(m.tl.tb.to_ns(p.start), rate);
    let s_out = samples(m.tl.tb.to_ns(p.end), rate);
    let live = slot.as_mut().and_then(|a| a.kept.take()).filter(|k| k.q == q && k.oc == oc && k.s_in == s_in && k.out_next == o);
    let (mut k, skip) = match live {
        Some(k) => (k, 0usize),
        None => {
            let g = rate.max(1) as i64;
            let anchor = oc + (o - oc).max(0) / g * g;
            let s_anchor = kept_map(anchor, oc, s_in, q);
            let pre = kept_q16((rate / 25) as i128 * q as i128);
            let in_start = (s_anchor - pre).max(s_in);
            let back = (((s_anchor - in_start) as i128 * 0x1_0000 + q as i128 / 2) / q as i128) as i64;
            let at_ns = (in_start as i128 * 1_000_000_000 / rate.max(1) as i128) as i64;
            *slot = Some(open(m, src, l.src, at_ns, None)?);
            let mut w = Wsola::new(rate, slot.as_ref().map_or(1, |a| a.ch) as u16); // STRIA-CHANNEL-MAP (SR1393): the reel's own count
            w.set_rate(q as f64 / 65536.0);
            (Kept { w, q, oc, s_in, next: in_start, out_next: o, out: Vec::new() }, ((o - anchor) + back).max(0) as usize)
        }
    };
    let a = slot.as_mut().expect("opened above or by the run");
    let chn = a.ch; // STRIA-CHANNEL-MAP (SR1393): the stretch runs at the reel's own count
    let want = (skip + n as usize) * chn;
    while k.out.len() < want {
        let real = (s_out - k.next).clamp(0, KEPT_CHUNK);
        let mut pcm = if real > 0 { a.take_at(k.next, real, rate)? } else { Vec::new() };
        pcm.resize(KEPT_CHUNK as usize * chn, 0.0);
        k.w.push(&pcm);
        k.next += KEPT_CHUNK;
        k.w.pull(&mut k.out);
    }
    k.out.drain(..skip * chn);
    let pcm: Vec<f32> = k.out.drain(..n as usize * chn).collect();
    k.out_next = o + n;
    a.kept = Some(k);
    Ok(Some(pcm))
}

/// `v / 0x1_0000`, rounded half away from zero.
fn kept_q16(v: i128) -> i64 {
    (if v >= 0 { (v + 0x8000) >> 16 } else { -((-v + 0x8000) >> 16) }) as i64
}

/// The source sample output sample `x` of the clip at `oc` / `s_in` hears at speed `q`.
fn kept_map(x: i64, oc: i64, s_in: i64, q: u32) -> i64 {
    s_in + kept_q16((x - oc) as i128 * q as i128)
}
