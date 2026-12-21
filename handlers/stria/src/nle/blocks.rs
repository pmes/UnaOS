// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stria's editor render: the named tail blocks SR879 to SR10171 (position, proxies, sequences, loudness, peaks, relink, the wave cache) (STRIA-FILE-CAP SR1530: moved whole from nle.rs).

use super::*;

// ---- STRIAPOSITIONSCALE (LEDGER SR879): a placed clip's frame over the track below (named tail block) ----

// ---- STRIAPROXYOFF (LEDGER SR915): detach a source's proxy (named tail block) ----
impl Sources {
    /// Detach source `id`'s proxy (the preview reads the original again); false when none was attached. One retain under
    /// the slot's lock; a render already running keeps its own `Arc` of the proxy until its run ends.
    pub fn clear_proxy(&self, id: SourceId) -> bool {
        let Ok(mut v) = self.proxy.lock() else { return false };
        let before = v.len();
        v.retain(|(s, _)| *s != id);
        v.len() != before
    }
}

// ---- STRIABINSCROLL (LEDGER SR939): what a reel's media holds, for the bin's unused-reel lay (named tail block) ----
impl Sources {
    /// Whether source `id`'s opened media holds a stream of `kind` (its demux tracks at open); false for an id with no
    /// media. The bin (`nle_face`) reads it to lay a reel that sits on no track yet on a track of a kind it can feed.
    pub fn holds(&self, id: SourceId, kind: Kind) -> bool {
        self.get(id).is_ok_and(|m| m.stream(kind).is_some())
    }
}

// ---- STRIASEQREPORT (LEDGER SR943): a sequence reel's open line and its own rate (named tail block) ----
/// STRIASEQREPORT (LEDGER SR943): a sequence reel's own rate `(frames a second R, tick num, tick den)` (the timeline's tick is
/// `num / den` seconds, taken from `Sources.tb` at the add); `None` = one file per timeline tick (the default). Set once at the
/// add, immutable: no lock.
pub(super) type SeqRate = timeline_core::seq::Rate; // STRIAKSEQRATE (SR9125): timeline_core's shape; STRIASEQMORE (SR978): (n, tick num, tick den * d, d) for a rate n/d

/// STRIASEQREPORT: split a trailing `@<rate>` off a sequence pattern's suffix (the part after its `%d` / `%0Nd`, so a `@` in a
/// directory name is untouched): `(suffix, Some(rate))`, `(suffix, None)` with no `@`. A rate that is not N, N/D or N.F frames
/// a second above 0 (`@0`, `@`, `@x`, `@-3`, `@1/0`; STRIASEQMORE SR978) is refused by name.
pub(super) fn seq_rate(suffix: &str) -> Result<(&str, Option<(u64, u64)>), String> { // STRIASEQMORE (SR978): the rate as (n, d)
    let Some((head, r)) = suffix.rsplit_once('@') else { return Ok((suffix, None)) };
    match seq_rate_q(r) { // STRIASEQMORE (SR978): N, N/D or N.F (file tail)
        Some(q) => Ok((head, Some(q))),
        _ => Err(format!("rate \"{r}\" is not a frame rate above 0 (N, N/D or N.F)")),
    }
}

impl Seq {
    /// STRIASEQREPORT: the reel's [`OpenReport`] for [`Sources::open_report`]: `seq` set, so it prints `open=seq` alone (no
    /// demuxer: no index, no decode-time derivation, no edit list, no colour, no stand-in).
    pub(super) fn report(&self) -> OpenReport {
        OpenReport { indexed: false, decode_time: DecodeTime::Presentation, edits: 0, applied: None, colour: None, stand_in: false, seq: true }
    }
    /// STRIASEQREPORT: the ticks `count` files last: `count` at one file per tick, else ceil(count * den / (R * num)), exact.
    pub(super) fn ticks(&self, count: u64, rate: SeqRate) -> i64 { // STRIASEQFACE (SR9088): the rate a parameter (file tail)
        timeline_core::seq::ticks(count, rate) // STRIAKSEQRATE (SR9125): timeline_core's rule, the Player's too
    }
    /// STRIASEQREPORT: the file number shown at source tick `k`: `first + k` at one file per tick, else
    /// `first + floor(k * R * num / den)`, exact (`None` on overflow).
    fn file_at(&self, k: u64, rate: SeqRate) -> Option<u64> { // STRIASEQFACE (SR9088): the rate a parameter (file tail)
        timeline_core::seq::file_at(self.first, k, rate) // STRIAKSEQRATE (SR9125): timeline_core's rule, the Player's too
    }
}

// ---- STRIAGRADEMORE (LEDGER SR957): the grade on the source frame, before the fit (named tail block) ----
// NLE-GRADE-BARS: [`reel_rgba`] takes the step's clip grade and passes the source frame through SR869's [`graded`] BEFORE
// the size policy fits it, so a size switch's Letterbox bars (the FIELD fill painted after) are never graded; Fill / Stretch /
// Adopt get the graded source. Its two callers (the step's own frame and a transition's outgoing frame) pass
// `Timeline::grade_at`; an IDENTITY grade is no pass, so every ungraded render is byte-identical.

// ---- STRIALOUDNESSMORE (LEDGER SR961): the measure decodes no video (named tail block) ----
// STRIALOUDNESSMORE (SR961): `LoudnessSink` answers [`RenderSink::frame_wanted`] false for every video step (raising
// SR903's ticks-done count first), so [`render`] decodes, converts and letterboxes no frame for a loudness measure; its
// audio path (`mix_run` over its own `auds` slots) never reads the video state, so the PCM, and the LUFS, are unchanged.
// Every other sink keeps the default `true`. Owed: NLE-LOUDNESS-AUDIOONLY-NOSIZE (render's `NoSize` check, before the step
// loop, still refuses a measure whose video steps have no sized reel).
// ---- STRIAPROXYMORE (LEDGER SR979): an Adopt reel's proxy up-fits (named tail block) ----
// ---- STRIASEQMORE (LEDGER SR978): sequence formats, fractional rates, the title size (named tail block) ----
/// STRIASEQMORE (LEDGER SR978): the bytes [`Sources::add_sequence`] reads of a sequence's first file for its header: long enough
/// for a JPEG whose EXIF APP1 (up to 64 KiB) and ICC APP2 segments sit before the SOF that [`gneiss_pal::dsp::image::facts_of`]
/// walks to. One bounded read.
pub(super) const SEQ_HEAD: u64 = 256 * 1024;

/// STRIASEQMORE: the ONE table of sequence frame formats: the pattern's suffix (case-insensitive) names the pixel_core format
/// its files must sniff as, and that format's name for the refusal (`<p>: not a <NAME> header`). `None`: not a sequence format
/// (TIFF / raw, SVG and everything else are refused at the suffix).
pub(super) fn seq_format(suffix: &str) -> Option<(gneiss_pal::dsp::image::Format, &'static str)> {
    timeline_core::seq::format(suffix) // STRIAKSEQ (SR9065): the table is timeline_core's, the Player's too
}

/// STRIASEQMORE: a sequence rate's text as `(n, d)` frames a second, reduced: `N` (d 1), `N/D` (D above 0) or `N.F` (F one to
/// nine digits: N*10^k+F over 10^k). Digits only (no sign, no space); `None` for anything else or a rate of 0.
fn seq_rate_q(r: &str) -> Option<(u64, u64)> {
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let (n, d) = if let Some((a, b)) = r.split_once('/') {
        if !digits(a) || !digits(b) {
            return None;
        }
        (a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)
    } else if let Some((a, b)) = r.split_once('.') {
        if !digits(a) || !digits(b) || b.len() > 9 {
            return None;
        }
        let scale = 10u64.pow(b.len() as u32);
        (a.parse::<u64>().ok()?.checked_mul(scale)?.checked_add(b.parse::<u64>().ok()?)?, scale)
    } else {
        if !digits(r) {
            return None;
        }
        (r.parse::<u64>().ok()?, 1)
    };
    if n == 0 || d == 0 {
        return None;
    }
    let (mut x, mut y) = (n, d);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    Some((n / x, d / x))
}

/// STRIASEQMORE: the rate `(n, d)` against the timeline's tick `tb` as [`SeqRate`] `(n, num, den * d, d)`: the tick formulas of
/// `Seq::ticks` / `Seq::file_at` (R = n over a tick of num / (den * d)) stay SR943's. Refused by name when `den * d` overflows.
pub(super) fn seq_rate_tick(rate: Option<(u64, u64)>, tb: Timebase) -> Result<SeqRate, String> {
    timeline_core::seq::rate_tick(rate, tb).map_err(|()| rate.map(|(n, d)| format!("rate {n}/{d} is too fine for the timeline's tick")).unwrap_or_default()) // STRIAKSEQRATE (SR9125): timeline_core's fold, the Player's too
}

/// STRIASEQMORE: the summary's rate text: ` @n` for a whole rate (SR943's text), ` @n/d` for a fractional one.
pub(super) fn seq_rate_text(r: (u64, u64, u64, u64)) -> String {
    if r.3 == 1 { format!(" @{}", r.0) } else { format!(" @{}/{}", r.0, r.3) }

}
// ---- STRIALOUDNESSNEXT (LEDGER SR995): an audio-only measure under an empty video track; loudness range and true peak (named tail block) ----
// STRIALOUDNESSNEXT (SR995): `render`'s `NoSize` refusal (before the step loop) now asks the sink's `frame_wanted` for
// the first video step, so a sink that declines it (the loudness sink declines every frame, SR961) renders its audio
// under a video track holding only gaps; a sink that declined the first and wants a later frame with nothing sized is
// refused at that step (never a 0x0 frame). Every frame-taking sink (export, preview, the meters) is refused as before.
// The measure reads, off the one `Loudness` the sink fed, the integrated loudness, the EBU 3342 loudness range and the
// BS.1770 true peak (audio_core meter.rs); `loudness` / `loudness_watched` keep their LUFS-only answer.

/// STRIALOUDNESSNEXT (SR995): one measure's three readings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoudnessReading {
    /// BS.1770 integrated loudness, LUFS.
    pub lufs: f64,
    /// EBU Tech 3342 loudness range, LU.
    pub range_lu: f64,
    /// BS.1770 true peak, dBTP.
    pub true_peak_db: f64,
}

/// STRIALOUDNESSNEXT (SR995): THE measure body: [`loudness_watched`]'s render through the PCM-only sink, read as all
/// three values; `None` when the range sent no PCM.
pub fn loudness_reading(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources, watch: Option<LoudnessWatch>) -> Result<Option<LoudnessReading>, RenderError> {
    let mut sink = LoudnessSink { l: None, watch };
    render(tl, range, sources, &mut sink)?;
    Ok(sink.l.map(|l| LoudnessReading { lufs: l.integrated(), range_lu: l.range_lu(), true_peak_db: l.true_peak_db() }))
}

// ---- STRIASEQTHREE (LEDGER SR9022): sequence cache span and staleness, upright frames (named tail block) ----
/// STRIASEQTHREE (LEDGER SR9022): a sequence file's stamp `(length, modified)` from one `std::fs::metadata` (no read); `None`
/// when the file is gone or its filesystem keeps no modified time (such a frame is never served from the cache).
pub(super) type SeqStamp = Option<(u64, std::time::SystemTime)>;

/// STRIASEQTHREE: the stamp of the file at `path`, taken before its read and again before a kept frame is served.
pub(super) fn seq_stamp(path: &str) -> SeqStamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// STRIASEQTHREE: at most this many kept frames per sequence reel (a short scrub back and forth reads no file).
#[cfg_attr(not(test), allow(dead_code))] const SEQ_KEPT: usize = timeline_core::seq::KEPT; // STRIAKSEQSOUND (SR9103): timeline_core's number
/// STRIASEQTHREE: at most this many bytes of kept RGBA per sequence reel (the newest frame is kept whatever its size).
#[cfg_attr(not(test), allow(dead_code))] const SEQ_KEPT_BYTES: usize = timeline_core::seq::KEPT_BYTES; // STRIAKSEQSOUND (SR9103): timeline_core's number, a `Kept`'s default cap

/// STRIASEQTHREE: a sequence reel's kept frames `(file number, w, h, RGBA, stamp)`, least recently used first; owned by its
/// [`Seq`] behind SR940's one Mutex (`SeqHeld`), locked for one `get` or one `put`, never across a stat, read or decode.
pub(super) type SeqKept = timeline_core::seq::Kept<Vec<u8>, (u64, std::time::SystemTime)>; // STRIAKSEQSOUND (SR9103): the kept set and its count / byte / stamp rule are timeline_core's, the Player's too

impl Seq {
    /// STRIASEQTHREE: the reel with its size upright: a `.jpg` / `.jpeg` reel decodes its first file `p` whole (pixel_core's
    /// `decode` reads the EXIF orientation; its header reader does not) and an orientation 5..=8 swaps `w` and `h`. Any other
    /// format, or a first file that does not decode (its tick refuses it by name), keeps the header size.
    pub(super) fn upright(self, p: &str) -> Seq {
        if seq_format(&self.suffix).map(|q| q.0) != Some(gneiss_pal::dsp::image::Format::Jpeg) {
            return self;
        }
        let o = std::fs::read(p).ok().and_then(|b| gneiss_pal::dsp::image::decode(&b).ok()).map_or(1, |i| i.orientation);
        if (5..=8).contains(&o) { Seq { w: self.h, h: self.w, orient: o, ..self } } else { Seq { orient: o, ..self } } // STRIASEQFACE (SR9088): the orientation kept for the summary
    }
}

#[cfg(test)]
mod striaseqthree_kept {
    use super::{Arc, SEQ_KEPT, SEQ_KEPT_BYTES, SeqKept, SeqStamp};

    fn st(len: u64) -> SeqStamp {
        Some((len, std::time::SystemTime::UNIX_EPOCH))
    }

    #[test]
    fn striaseqthree_kept_evicts_least_recent_by_count() {
        let mut k = SeqKept::default();
        for n in 0..SEQ_KEPT as u64 {
            k.put(n, 1, 1, Arc::new(vec![n as u8; 4]), st(n));
        }
        assert!(k.get(0, st(0)).is_some(), "file 0 is touched, so file 1 is now the least recent");
        k.put(99, 1, 1, Arc::new(vec![9; 4]), st(99));
        assert_eq!(k.0.len(), SEQ_KEPT);
        assert!(k.get(1, st(1)).is_none(), "the least recent went first");
        assert!(k.get(0, st(0)).is_some() && k.get(99, st(99)).is_some());
    }

    #[test]
    fn striaseqthree_kept_evicts_by_bytes_keeps_newest() {
        let mut k = SeqKept::default();
        let half = SEQ_KEPT_BYTES / 2 + 1;
        k.put(1, 1, 1, Arc::new(vec![0; half]), st(1));
        k.put(2, 1, 1, Arc::new(vec![0; half]), st(2));
        assert_eq!(k.0.iter().map(|e| e.0).collect::<Vec<_>>(), vec![2], "two halves overflow the budget: the older goes");
        k.put(3, 1, 1, Arc::new(vec![0; SEQ_KEPT_BYTES + 1]), st(3));
        assert_eq!(k.0.iter().map(|e| e.0).collect::<Vec<_>>(), vec![3], "the newest stays whatever its size");
    }

    #[test]
    fn striaseqthree_kept_stale_stamp_misses_and_drops() {
        let mut k = SeqKept::default();
        k.put(5, 2, 2, Arc::new(vec![7; 16]), st(10));
        assert!(k.get(5, st(11)).is_none(), "a rewritten file (other stamp) is not served");
        assert!(k.get(5, st(10)).is_none(), "and its stale frame was dropped");
        k.put(5, 2, 2, Arc::new(vec![7; 16]), st(10));
        assert!(k.get(5, None).is_none(), "a removed file (no stamp) is not served");
        k.put(6, 2, 2, Arc::new(vec![7; 16]), None);
        assert!(k.get(6, None).is_none(), "a frame kept without a stamp is never served");
    }
}

// ---- STRIANORMALIZETHREE (LEDGER SR9035): the peak at the rate the mix plays, through the one peak body (named tail block) ----

/// STRIANORMALIZETHREE (SR9035): SR963's [`peak_over`] body (moved here, not copied) with the converter's rate
/// `to * os`, `to` = `out_rate` (0: the source's own rate). The one `resample::Sinc` (the mix's own, as `Aud::take_at`
/// builds it) runs only when that rate differs from the source's, so `out_rate` 0 is SR963's `peak_over` exactly and
/// `out_rate` 0 with `os` 1 is SR878's sample peak exactly. The sample peak is always folded too and the larger kept, so
/// a normalize never lands above its target (a downsample can only lower the peak: conservative).
pub fn peak_at(sources: &Sources, id: SourceId, ns: std::ops::Range<i64>, os: u32, out_rate: u32, watch: Option<(&LoudnessWatch, u64)>) -> Result<Option<f32>, RenderError> { // STRIANORMALIZEPEAKCANCEL (SR9120): the optional watch and the ticks its range spans (file tail)
    let m = sources.get(id)?;
    let Some(i) = m.audio else { return Ok(None) };
    let ch = m.demux.tracks()[i].channels.max(1);
    let key = sources.keyframe_ns(id, Kind::Audio, ns.start.max(0)).ok_or(RenderError::NoStream(id, Kind::Audio))?;
    let mut a = Aud::open(m, id, key, ch)?;
    let rate = a.rate.max(1);
    let to = (if out_rate == 0 { rate } else { out_rate }).saturating_mul(os.max(1));
    let mut up = (to != rate).then(|| resample::Sinc::new(rate, to, ch as usize));
    let (s0, s1) = (samples(ns.start.max(0), rate), samples(ns.end.max(0), rate));
    let mut peak = 0.0f32;
    let mut at = s0;
    while at < s1 { if peak_watch(watch, at - s0, s1 - s0) { return Ok(Some(peak)); } // STRIANORMALIZEPEAKCANCEL (SR9120): the count, and a stop before the next chunk (file tail)
        let n = (rate as i64).min(s1 - at);
        a.fill(at + n, true)?;
        let pcm = a.drain(at, n);
        if pcm.is_empty() {
            break;
        }
        peak = pcm.iter().fold(peak, |m, &x| {
            let v = if x < 0.0 { -x } else { x };
            if v > m { v } else { m }
        });
        if let Some(s) = up.as_mut() {
            peak = peak.max(up_peak(s, ch as usize, &pcm, false));
        }
        at += n; peak_watch(watch, at - s0, s1 - s0); // STRIANORMALIZEPEAKCANCEL (SR9120): the count after the chunk (file tail)
    }
    if let Some(s) = up.as_mut() {
        peak = peak.max(up_peak(s, ch as usize, &[], true));
    }
    Ok(Some(peak))
}

/// STRIANORMALIZETHREE (SR9035): source `id`'s peak over `ns` at the rate the mix plays it ([`Sources::set_audio_rate`]'s
/// project rate, 0 = the source's own), `os` times oversampled: an overshoot the mix's resample builds is seen.
pub fn peak_mix(sources: &Sources, id: SourceId, ns: std::ops::Range<i64>, os: u32) -> Result<Option<f32>, RenderError> {
    peak_at(sources, id, ns, os, sources.audio_rate, None) // STRIANORMALIZEPEAKCANCEL (SR9120): no watch (file tail)
}
// ---- STRIAFREEZETHREE (LEDGER SR9029): the one title raster — lines and a style (named tail block) ----
// THE title raster (`title_still` and `title_still_cached` are its default-style calls). The text's LF-separated lines (a
// trailing CR dropped) are shaped at `h / 10 * (size / 10)` px (8 at least; the default size 10 is a factor of exactly 1.0,
// so the float is STRIATITLECLIP's), shrunk once so the widest line fits 90% of the width (STRIATITLECLIP's expression)
// and again so the block fits 90% of the height, stacked one line box apart around the frame's middle (one line: the
// baseline STRIATITLECLIP drew, by the same expression), each placed left (5% in), centred, or right (5% in), in the
// style's ink. So a one-line title at `TitleStyle::DEFAULT` is byte-identical to the still SR828 drew.

/// STRIAFREEZETHREE: `text` as a `w` x `h` RGBA still in `style` (see the block comment).
pub fn title_card(text: &str, style: &timeline_core::TitleStyle, w: u32, h: u32) -> timeline_core::view::Still {
    use text_host::line::{PixelOrder, TextStyle};
    let mut rgba = [0u8, 0, 0, 255].repeat(w as usize * h as usize);
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut ts = TextStyle::new(&["sans"], (h as f32 / 10.0 * (style.size as f32 / 10.0)).max(8.0));
    let mut shaped: Vec<text_host::line::Line> = lines.iter().map(|l| ts.shape(l)).collect();
    let widest = |v: &[text_host::line::Line]| v.iter().map(|l| l.width).fold(0.0f32, f32::max);
    let room = w as f32 * 0.9;
    let wide = widest(&shaped);
    if wide > room {
        ts.size = (ts.size * room / wide).max(1.0);
        shaped = lines.iter().map(|l| ts.shape(l)).collect();
    }
    let block = |v: &[text_host::line::Line]| v.first().map_or(0.0, |l| l.height()) * v.len() as f32;
    let tall = block(&shaped);
    if tall > h as f32 * 0.9 {
        ts.size = (ts.size * h as f32 * 0.9 / tall).max(1.0);
        shaped = lines.iter().map(|l| ts.shape(l)).collect();
    }
    let Some(first) = shaped.first() else { return timeline_core::view::Still { width: w, height: h, rgba } };
    let (mid, step, n) = ((h as f32 + first.ascent - first.descent) / 2.0, first.height(), shaped.len());
    let ink = [style.ink[0], style.ink[1], style.ink[2], TITLE_INK[3]];
    for (i, line) in shaped.iter().enumerate() {
        let x = match style.align {
            timeline_core::TitleAlign::Left => (w as f32 * 0.05).round(),
            timeline_core::TitleAlign::Centre => ((w as f32 - line.width) / 2.0).round(),
            timeline_core::TitleAlign::Right => (w as f32 * 0.95 - line.width).round(),
        };
        let baseline = (mid - (n - 1) as f32 * step / 2.0 + i as f32 * step).round();
        line.paint(&mut rgba, w, h, w as usize * 4, PixelOrder::Rgba, x, baseline, ink, (0, w as i32));
    }
    timeline_core::view::Still { width: w, height: h, rgba }
}

impl Sources {
    /// STRIAFREEZETHREE: [`title_card`] once per `(text, w, h, style)`; a second ask returns the same `Arc`.
    pub fn title_card_cached(&self, text: &str, style: &timeline_core::TitleStyle, w: u32, h: u32) -> Arc<timeline_core::view::Still> {
        let hit = self.titles.lock().ok().and_then(|c| c.iter().find(|e| e.0 == text && e.1 == w && e.2 == h && e.4 == *style).map(|e| e.3.clone()));
        if let Some(s) = hit {
            return s;
        }
        let s = Arc::new(title_card(text, style, w, h));
        if let Ok(mut c) = self.titles.lock() {
            if c.len() >= TITLE_CACHE_MAX {
                c.remove(0);
            }
            c.push((String::from(text), w, h, s.clone(), *style));
        }
        s
    }
}
// ---- STRIAPANAUTOMATION (LEDGER SR9050): the pan factor ramped between a run's two edges (named tail block) ----



// ---- STRIANORMALIZELUFS (LEDGER SR9054): one clip's loudness through the one measure (named tail block) ----
// `normalize lufs` reads the selected clip ALONE at unity: a clone of the timeline with every other clip, every
// transition and every audio crossfade taken out, the export marks cleared, and the one clip put back on its own track
// at gain 0 (its fades kept: the clip as it plays at unity), measured over the clip's own ticks by SR995's
// `loudness_reading`, the one measure body. No timeline literal is built: the clone keeps every field.

/// STRIANORMALIZELUFS (SR9054): clip `idx` of track `track` alone at unity gain, and the ticks it covers; `None` when
/// there is no such clip.
pub fn clip_alone(tl: &Timeline, track: usize, idx: usize) -> Option<(Timeline, std::ops::Range<i64>)> {
    let c = *tl.tracks.get(track)?.clips.get(idx)?;
    let mut alone = tl.clone(); alone.tracks.clear(); for t in &tl.tracks { alone.add_track(t.kind); } // STRIANORMALIZELUFSMORE (SR9086): every track rebuilt through the one Track literal, so mute / solo / track gain are at their defaults (file tail)
    for t in alone.tracks.iter_mut() {
        t.clips.clear();
        t.transitions.clear();
    }
    alone.audio_xfades.clear();
    alone.marks = (None, None);
    alone.tracks[track].clips.push(timeline_core::Clip { gain_cdb: 0, ..c });
    Some((alone, c.at..c.end()))
}

/// STRIANORMALIZELUFS (SR9054): the integrated loudness, range and true peak of clip `idx` of track `track` alone at
/// unity ([`clip_alone`]) through [`loudness_reading`]; `Ok(None)` when there is no such clip or it sent no PCM.
pub fn loudness_clip(tl: &Timeline, track: usize, idx: usize, sources: &Sources, watch: Option<LoudnessWatch>) -> Result<Option<LoudnessReading>, RenderError> {
    let Some((alone, range)) = clip_alone(tl, track, idx) else { return Ok(None) };
    loudness_reading(&alone, range, sources, watch)
}
// ---- STRIASEQRATEEDL (LEDGER SR9053): the sequence rate in the document, animated files inside a sequence (named tail block) ----
/// STRIASEQRATEEDL (LEDGER SR9053): the document's sequence rates `(source, (n, d))`, from each source's `seq_rate`
/// (`* UNA SEQRATE`), recorded once by [`Sources::new`]; immutable after: no lock.
pub(super) fn seq_doc_rates(tl: &Timeline) -> Vec<(SourceId, (u64, u64))> {
    tl.sources.iter().filter_map(|s| s.seq_rate.map(|r| (s.id, r))).collect()
}

impl Sources {
    /// STRIASEQRATEEDL: the rate the document gave source `id` (`None`: none), the one [`Sources::add_sequence`] takes when its
    /// pattern carries no `@R`.
    pub(super) fn seq_doc_rate(&self, id: SourceId) -> Option<(u64, u64)> {
        self.seq_doc.iter().find(|q| q.0 == id).map(|q| q.1)
    }
    /// STRIASEQRATEEDL: `tl` with every SEQUENCE reel's `seq_rate` set to the rate it was opened at (`None` when it has none),
    /// other reels untouched: what a save writes, so a reopened EDL plays each sequence at its rate. A copy: the model the
    /// face's undo and dirty reading compare is left alone (a clean face opened with `@R` and no SEQRATE line still writes it).
    pub fn seq_rated(&self, tl: &Timeline) -> Timeline {
        let mut out = tl.clone();
        for s in out.sources.iter_mut() {
            if self.seq(s.id).is_some() && s.title.is_none() { // STRIASEQIMPORT (SR9122): never a title that took an undone import's id; STRIASEQFACE (SR9088): a sequence reel (its rate read below)
                s.seq_rate = self.seq_rate_in(tl, s.id).map(|r| (r.0, r.3)); s.seq_path = self.seq(s.id).map(Seq::pattern); s.seq_size = self.seq(s.id).map(|q| (q.w, q.h)); // STRIASEQRELINKUNDO (SR9196): the open frame size rides the SEQPATH line; STRIASEQPATH (SR9144): the opened pattern rides the save (file tail); STRIASEQFACE (SR9088): the effective rate (a face word's, else the open rate)
            }
        }
        out
    }
}


/// STRIASEQRATEEDL: a decoded file's canvases back to back: every composited frame of an animation (more than one), else
/// `first` (the still's own bytes, no copy).
pub(super) fn seq_canvases(frames: Option<Vec<gneiss_pal::dsp::image::Frame>>, first: Vec<u8>) -> Vec<u8> {
    match frames {
        Some(v) if v.len() > 1 => v.into_iter().flat_map(|f| f.rgba).collect(),
        _ => first,
    }
}

/// STRIASEQRATEEDL: canvas `i` of `all` (`w` x `h` RGBA canvases back to back), the last one held past the end.
pub(super) fn seq_pick(all: &[u8], w: u32, h: u32, i: usize) -> Vec<u8> {
    let size = w as usize * h as usize * 4;
    let count = if size == 0 { 1 } else { (all.len() / size).max(1) };
    if count == 1 {
        return all.to_vec();
    }
    let j = i.min(count - 1);
    all[j * size..(j + 1) * size].to_vec()
}

/// STRIASEQRATEEDL: [`seq_pick`] over an owned buffer: a single canvas is handed on as it is.
pub(super) fn seq_pick_vec(all: Vec<u8>, w: u32, h: u32, i: usize) -> Vec<u8> {
    let size = w as usize * h as usize * 4;
    if size == 0 || all.len() <= size { all } else { seq_pick(&all, w, h, i) }
}
// ---- STRIASTACK (LEDGER SR9066): the stack under the mixed layer, composited through the one mix (named tail block) ----
// NLE-OPACITY-STACK. A step's `stack` (timeline_core `schedule::Step::stack`, bottom to top) lies under `vmix`'s source:
// the bottom layer's frame (or opaque black), each next layer put on at the `t` of the entry below it, then
// `vmix`'s own frame at the top stack entry's `t`; that composite is `vmix_frame`'s outgoing, which the step's own frame
// then goes over at `vmix.t`. Every layer decodes on its own run (`stack_runs[j]`) through `vid_frame` / `reel_rgba`, and
// every mix is timeline_core's ONE `vmix::mix_step`. An empty stack returns the frame untouched (byte-identical).

// ---- STRIASPEEDREVERSE (LEDGER SR9067): a reversed clip on the one render — the back cache and the reversed take (named tail block) ----
// The schedule names a reversed clip's source ticks DESCENDING and seeks only at its first step (timeline_core's `src_at`
// continuity). VIDEO: a continuing run (same source, no seek) whose target is behind the frame it last showed is served by
// `vid_back` from `Vid.back`, the last `BACK_CACHE` frames the run decoded up to its target; a miss re-opens the run at the
// keyframe at or before the target through THE `Vid::open` and decodes forward to it keeping the last `BACK_CACHE` (at worst
// one GOP decode per `BACK_CACHE` steps; the decoded frames count as `runup_frames`, the open as `seeks`). A forward run never
// fills the cache, so every forward render is unchanged; a forward step on a run with a cache drops the run and the normal
// road re-opens it. AUDIO: a reversed layer's run hears source ticks `lo = src_at(end - 1) ..= src_at(out_t)`; `take_reversed`
// re-opens the layer's slot at the keyframe at or before `lo`, reads the run's `n` samples FORWARD from `lo` through THE
// `take_rated` (the 1x copy or the rated Sinc: a clone of the run whose layer starts at `lo`) and reverses the frames.
// STRIAKREVERSE (SR9095): the back-cache rule, its size (`BACK_CACHE`) and the frame reversal are timeline_core's, the Player's too.
// ---- STRIANORMALIZELUFSMORE (LEDGER SR9086): clip_alone measures a clip on a fresh track (named tail block) ----
// `clip_alone` rebuilds every track through `Timeline::add_track` (the ONE `Track` literal) instead of clearing the clone's,
// so a per-track flag (SR837's mute / solo, SR864's track gain, SR9200's lock; all folded) is at its default: a clip on a muted
// track is measured as if unmuted (NLE-NORMALIZE-LUFS-MUTE), with no field named here. The old clear loop is a no-op.
// ---- STRIAWAVECACHEPREF (LEDGER SR9098): the per-user peak cache dir a read-only media dir falls back to (named tail block) ----
// SR9071 wrote `<media>.una-peaks` beside the media and dropped a failed write, so a read-only media dir cached nothing.
// A face that turns the cache on also names a per-user dir ([`Sources::note_peak_dir`], stria-view passes
// [`peak_user_dir`]): `peak_file_write` writes there when the beside write fails, and `peak_file_read` tries the beside
// file then the dir file (the first that parses wins, so a stale beside file does not shadow the dir copy). The dir file
// is `<dir>/<FNV-1a 64 of the media path bytes, 16 hex>.una-peaks`, stamped like the beside file (media size, mtime).
// No dir noted: exactly SR9071. The library reads no environment (the caller passes `$XDG_CACHE_HOME` / `$HOME`). No
// lock: filled before the face's `Arc` wraps `Sources`, read-only after (as `peak_paths`). Owed:
// NLE-WAVEFORM-CACHE-PRUNE (the dir is never pruned).

impl Sources {
    /// STRIAWAVECACHEPREF (SR9098): a beside-the-media write that fails falls back to `dir` from now on (`None`: no fallback).
    pub fn note_peak_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.peak_dir = dir;
    }
    /// STRIAWAVECACHEPREF (SR9098): the per-user cache file for the beside file `beside` (`<media>.una-peaks`): keyed by
    /// the hash of the media path (`beside` less its `.una-peaks` extension). `None`: no dir noted.
    pub(super) fn peak_dir_file(&self, beside: &std::path::Path) -> Option<std::path::PathBuf> {
        let dir = self.peak_dir.as_ref()?;
        let media = beside.with_extension("");
        Some(dir.join(format!("{:016x}.una-peaks", peak_path_hash(media.as_os_str().as_encoded_bytes()))))
    }
}

/// STRIAWAVECACHEPREF (SR9098): the per-user peak cache dir: `<xdg_cache>/unaos/stria/peaks`, else
/// `<home>/.cache/unaos/stria/peaks` (aether `media::cache_dir`'s shape); an empty value counts as unset; neither: `None`.
pub fn peak_user_dir(xdg_cache: Option<std::ffi::OsString>, home: Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    let base = match (xdg_cache.filter(|x| !x.is_empty()), home.filter(|h| !h.is_empty())) {
        (Some(x), _) => std::path::PathBuf::from(x),
        (None, Some(h)) => std::path::PathBuf::from(h).join(".cache"),
        (None, None) => return None,
    };
    Some(base.join("unaos").join("stria").join("peaks"))
}

/// STRIAWAVECACHEPREF (SR9098): FNV-1a 64 over `bytes` (the cache file's name for a media path).
pub fn peak_path_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

// ---- STRIASEQFACE (LEDGER SR9088): the face's rate word, the effective rate, the summary's orientation and holes (named tail block) ----
// A sequence reel's rate is fixed on its `Seq` at the add (the pattern's `@R`, else the document's `* UNA SEQRATE`), and
// `Sources` is shared with a running export, so a word cannot change it there: the face commits the MODEL's `seq_rate` (and
// the reel's `duration`) and every rule that maps ticks to files reads ONE effective rate, [`Sources::seq_rate_in`]: the open
// rate while the model still says what the document said at open, else the model's. Undo back to the document's rate shows
// the open rate again. The summary names the first JPEG's EXIF orientation and a hole count, only when off-default.

/// STRIASEQFACE (SR9088): the rates the bare `seqrate` word steps through (frames a second), the next above the reel's
/// effective rate (one file per tick counts as the timeline's rate), wrapping to the first.
pub const SEQ_FACE_RATES: [u64; 7] = timeline_core::seq::LADDER; // STRIAKSEQRATEFACE (SR9151): timeline_core's ladder, the Player's too

impl Sources {
    /// STRIASEQFACE: sequence source `id`'s effective rate against `tl`: the open rate (`Seq.rate`) while the model's
    /// `seq_rate` equals the document's at open ([`Sources::seq_doc_rate`]), else the model's folded on `tl`'s tick (the
    /// open rate when it cannot fold). `None` for a reel that is no sequence, or one file per tick.
    pub(super) fn seq_rate_in(&self, tl: &Timeline, id: SourceId) -> SeqRate {
        let q = self.seq(id)?;
        let m = tl.source(id).and_then(|s| s.seq_rate);
        if m == self.seq_doc_rate(id) {
            return q.rate;
        }
        seq_rate_tick(m, tl.tb).unwrap_or(q.rate)
    }
    /// STRIASEQFACE: [`Sources::summary`] with a sequence reel's rate the effective one against `tl` (the face's message row).
    pub fn summary_in(&self, tl: &Timeline, id: SourceId) -> Option<String> {
        if tl.source(id).is_some_and(|s| s.title.is_some()) { return None; } match self.seq(id) { // STRIASEQIMPORT (SR9122): a title has no reel line, even on an undone import's id
            Some(q) => Some(format!("{}{}{}", q.summary(self.seq_rate_in(tl, id)), seq_holes_fact(tl, id), seq_skipped_fact(tl, id, q))), // STRIASEQHOLESMORE (SR9159): ` skipped <n>,...` under hold (file tail); STRIASEQHOLES (SR9137): ` holes hold` under hold (file tail)
            None => self.summary(id),
        }
    }
    /// STRIASEQFACE: the `seqrate [<rate>]` word on sequence source `id`: `Ok(Some((rate, duration)))` the reduced rate and
    /// the reel's length in ticks at it (what `EditorState::set_seq_rate` commits), `Ok(None)` when the reel already plays at
    /// that rate. `arg` is N, N/D or N.F (SR943's parser and refusal text); `None` steps to the next [`SEQ_FACE_RATES`] entry.
    /// Refused by name: `not an image sequence`; a rate the document gave but the open `@R` overrides (the effective-rate rule
    /// cannot tell it from the document's); a rate too fine for the tick.
    pub fn seq_rerate(&self, tl: &Timeline, id: SourceId, arg: Option<&str>) -> Result<Option<((u64, u64), i64)>, String> {
        let q = self.seq(id).ok_or_else(|| String::from("not an image sequence"))?;
        let now = self.seq_rate_in(tl, id).map(|r| (r.0, r.3));
        let want = match arg {
            Some(a) => {
                let s = format!("@{a}");
                let (_, r) = seq_rate(&s)?;
                Some(r.ok_or_else(|| format!("rate \"{a}\" is not a frame rate above 0 (N, N/D or N.F)"))?)
            }
            None => None, // STRIAKSEQRATEFACE (SR9151): the bare word: timeline_core `seq::rerate` steps the ladder
        };
        let Some((want, dur)) = timeline_core::seq::rerate(now, want, q.last - q.first + 1, tl.tb).map_err(|()| seq_rate_tick(want, tl.tb).err().unwrap_or_default())? else { return Ok(None) }; // STRIAKSEQRATEFACE (SR9151): the rate and the length at it, the rule the kernel Player's `@` calls too
        if self.seq_doc_rate(id) == Some(want) && q.rate.map(|r| (r.0, r.3)) != Some(want) {
            let txt = if want.1 == 1 { format!("{}", want.0) } else { format!("{}/{}", want.0, want.1) };
            return Err(format!("{txt} is the document's rate; the open{} holds", q.rate.map(seq_rate_text).unwrap_or_default()));
        }
        Ok(Some((want, dur)))
    }
}

/// STRIASEQFACE: the [`SourceIndex`] [`render`]'s schedule reads: a sequence reel lasts its files at the effective rate
/// against the timeline being rendered (a reel the face lengthened keeps its clips); every other answer is [`Sources`]'s.
pub(super) struct SeqRated<'a>(pub(super) &'a Sources, pub(super) &'a Timeline);

impl SourceIndex for SeqRated<'_> {
    fn duration(&self, src: SourceId) -> Option<i64> {
        match self.0.seq(src) {
            Some(q) => Some(q.ticks(q.last - q.first + 1, self.0.seq_rate_in(self.1, src))),
            None => self.0.duration(src),
        }
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        self.0.keyframe_ns(src, kind, t_ns)
    }
    fn picture_times(&self, src: SourceId, from_ns: i64, to_ns: i64) -> Option<Vec<i64>> {
        self.0.picture_times(src, from_ns, to_ns) // LONGPLAY (SR1451): a sequence states none (Sources' answer)
    }
}

/// STRIASEQFACE: the summary's facts past the size and rate: ` orient <o>` for a first JPEG whose EXIF orientation is not 1,
/// ` <found> of <range> files` when numbers between the first and the last have no file; empty by default.
pub(super) fn seq_facts(q: &Seq) -> String {
    let mut s = String::new();
    if q.orient != 1 {
        s.push_str(&format!(" orient {}", q.orient));
    }
    let range = q.last - q.first + 1;
    if q.files < range {
        s.push_str(&format!(" {} of {range} files", q.files));
    }
    s
}
// ---- STRIAWAVECACHEPRUNE (LEDGER SR9123): the per-user peak dir pruned least-recently-used to a byte budget (named tail block) ----
// SR9098's per-user dir was written by `peak_file_write`'s fallback and never pruned. A face that turns the cache on calls
// [`prune_peak_dir`] ONCE at start (stria-view `load`, with [`peak_user_dir`] and [`PEAK_DIR_BUDGET`]): it lists ONLY the
// regular `*.una-peaks` files directly in that dir (no symlink followed, no recursion, nothing beside the media), and the
// pure [`peak_prune_pick`] chooses the least recently used to delete until the rest fit the budget. The LRU clock is the
// dir file's mtime: `peak_file_write` sets it, and a dir-file hit sets it to now ([`Sources::peak_dir_touch`]); the
// cache stamp is the MEDIA's size / mtime inside the file, so a touch never invalidates it. No lock: the prune runs before
// the face wraps `Sources`; a file pruned under a racing reader is a miss (rescan). gneiss_pal api/http.rs `DiskCache` is
// the shape (mtime = last use, touch on hit). Owed: NLE-WAVEFORM-CACHE-BUDGET-PREF (the budget is this constant).

/// STRIAWAVECACHEPRUNE (SR9123): the per-user peak dir's byte budget (64 MiB).
pub const PEAK_DIR_BUDGET: u64 = 64 << 20;

/// STRIAWAVECACHEPRUNE (SR9123): the files to delete from a listing `files[i] = (bytes, last_use)` so the kept total is
/// at most `budget`: least recently used first (ties: the lower index first). Within budget: none.
pub fn peak_prune_pick(files: &[(u64, u64)], budget: u64) -> Vec<usize> {
    let mut total: u64 = files.iter().map(|f| f.0).sum();
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|&i| (files[i].1, i));
    let mut out = Vec::new();
    for i in order {
        if total <= budget {
            break;
        }
        total -= files[i].0;
        out.push(i);
    }
    out
}

/// STRIAWAVECACHEPRUNE (SR9123): prune `dir` to `budget` bytes, least recently used first; returns the files removed. Only
/// regular files named `*.una-peaks` directly in `dir` are listed (a symlink, a subdirectory or any other name is left
/// alone; nothing is recursed into). A missing or unreadable dir: 0.
pub fn prune_peak_dir(dir: &std::path::Path, budget: u64) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut list: Vec<(std::path::PathBuf, u64, u64)> = Vec::new();
    for ent in rd.flatten() {
        // `DirEntry::file_type` does not follow a symlink: a link (to a file or not) is not a regular file here.
        if !ent.file_type().is_ok_and(|t| t.is_file()) || !ent.file_name().as_encoded_bytes().ends_with(b".una-peaks") {
            continue;
        }
        let Ok(md) = ent.metadata() else { continue };
        let used = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
        list.push((ent.path(), md.len(), used));
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    let sizes: Vec<(u64, u64)> = list.iter().map(|f| (f.1, f.2)).collect();
    let (mut removed, mut kept) = (0, sizes.iter().map(|f| f.0).sum::<u64>());
    for i in peak_prune_pick(&sizes, budget) {
        match std::fs::remove_file(&list[i].0) {
            Ok(()) => {
                removed += 1;
                kept -= sizes[i].0;
            }
            Err(e) => log::debug!("[nle] peak dir prune {}: {e}", list[i].0.display()),
        }
    }
    log::debug!("[nle] peak dir pruned {removed} files {kept} bytes kept");
    removed
}

impl Sources {
    /// STRIAWAVECACHEPRUNE (SR9123): a hit on `file` in the per-user dir is a use: its mtime becomes now (errors ignored).
    /// A file anywhere else (the beside-the-media file) is never touched.
    pub(super) fn peak_dir_touch(&self, file: &std::path::Path) {
        if self.peak_dir.is_none() || file.parent() != self.peak_dir.as_deref() {
            return;
        }
        if let Ok(f) = std::fs::File::options().write(true).open(file) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
    }
}


// ---- STRIANORMALIZEPEAKCANCEL (LEDGER SR9120): the peak scan's stop and progress through SR903's watch (named tail block) ----
// `peak_at` (the one peak body) takes ONE optional `(watch, span)`: before each one-second chunk it raises the watch's
// `done` to the share of `span` ticks measured so far (the same tick count SR903's loudness sink raises, so the face's
// SR9086 `LufsRun::done` reads it unchanged) and returns the partial peak once `cancel` is set (the face names that
// run cancelled by its own flag, the timeline unmoved). `None` is the unwatched peak exactly.

/// STRIANORMALIZEPEAKCANCEL (SR9120): raise `watch`'s ticks-done count to `done / total` of its span (monotonic, clamped
/// to the span) and answer true once its cancel flag is set; false (and nothing counted) with no watch.
pub fn peak_watch(watch: Option<(&LoudnessWatch, u64)>, done: i64, total: i64) -> bool {
    let Some((w, span)) = watch else { return false };
    let ticks = if total <= 0 { span } else { ((done.clamp(0, total) as u128 * span as u128) / total as u128) as u64 };
    w.done.fetch_max(ticks, std::sync::atomic::Ordering::Relaxed);
    w.cancel.load(std::sync::atomic::Ordering::Relaxed)
}

/// STRIANORMALIZEPEAKCANCEL (SR9120): SR9035's [`peak_mix`] with the optional watch over `span` ticks ([`peak_watch`]).
pub fn peak_mix_watched(sources: &Sources, id: SourceId, ns: std::ops::Range<i64>, os: u32, watch: Option<(&LoudnessWatch, u64)>) -> Result<Option<f32>, RenderError> {
    peak_at(sources, id, ns, os, sources.audio_rate, watch)
}
// ---- STRIASEQIMPORT (LEDGER SR9122): what the face's `seq` word commits for a reel it opened (named tail block) ----
impl Sources {
    /// STRIASEQIMPORT: sequence source `id`'s open rate reduced `(n, d)` frames a second (`None`: one file per tick) and its
    /// length in ticks at it ([`Seq::len`]): the `seq_rate` and `duration` the face's `seq` word commits through
    /// `EditorState::add_reel`, so the effective rate ([`Sources::seq_rate_in`]) is the open one and the save writes it.
    /// `None` for a reel that is no sequence.
    pub fn seq_added(&self, id: SourceId) -> Option<(Option<(u64, u64)>, i64)> {
        let q = self.seq(id)?;
        Some((q.rate.map(|r| (r.0, r.3)), q.len()))
    }
}
// ---- STRIASEQHOLES (LEDGER SR9137): a sequence reel plays through its holes under hold (named tail block) ----
// A sequence reel's hole policy is the MODEL's (`Source::seq_holes`, `* UNA SEQHOLES`), since `Sources` is shared and
// immutable. Under hold, [`seq_frame`]'s pick shows the nearest present file at or below a missing number (a stat walk at
// the pick: a file removed after open counts as missing); the kept-frame cache, `frame_in` and `seq_pick` serve it as they
// serve any file, so an animated file holds its last canvas. Refuse (the default) leaves the pick as it was: the read names
// the missing file.

impl Seq {
    /// STRIASEQHOLES (SR9137): file number `n` as the pick shows it: `n` itself under refuse; under hold the nearest number
    /// at or below `n` (down to `first`) whose file is usable, else the nearest above it (up to `last`; STRIASEQHOLESMORE SR9159), else `n` (its read then refuses it by name).
    fn present(&self, n: u64, hold: bool) -> u64 {
        if !hold {
            return n;
        }
        timeline_core::seq::hold_pick(n, self.first, self.last, true, |m| self.usable(m)) // STRIASEQHOLESLIFT (SR9875): THE walk is timeline_core's, the Player's too (file tail); STRIASEQHOLESMORE (SR9159): down, then up, over usable files (file tail)
    }
}

/// STRIASEQHOLES: the reel line's policy token: ` holes hold` when `tl` holds source `id`'s holes, else empty (the default).
fn seq_holes_fact(tl: &Timeline, id: SourceId) -> &'static str {
    if tl.source(id).is_some_and(|s| s.seq_holes) { " holes hold" } else { "" }
}

impl Sources {
    /// STRIASEQHOLES: `true` when source `id` is an image sequence (the face's `seq-holes` word refuses any other reel).
    pub(crate) fn is_seq(&self, id: SourceId) -> bool {
        self.seq(id).is_some()
    }
}
// ---- STRIAKOPACITYRUNLINE (LEDGER SR9155): a kept opaque tick shows the top reel alone (named tail block) ----
// NLE-OPACITY-RUN-FIT. SR9135 keeps the lower run open through a keyed clip's opaque stretch with a full-weight mix whose
// picture is the top clip's own; `reel_fit` read any mix as "not alone", so an Adopt reel letterboxed there. The step's
// mix is named by timeline_core's ONE `schedule::mix_for` (the kernel Player's `mix_what` reads it too).

// ---- STRIASEQPATH (LEDGER SR9144): the sequence pattern in the document, a reopen with no --src (named tail block) ----
// A sequence reel's pattern rides the EDL as `* UNA SEQPATH <reel> "<pattern>"` (timeline_core `Source::seq_path`): the
// save copy ([`Sources::seq_rated`]) writes the pattern the reel was opened at (a `--src` or the face's `seq` word alike),
// absolute and without its `@R` (SEQRATE carries the rate); a loader with no `--src` for the reel opens it from there
// through THE one open road ([`Sources::add_sequence`]). A pattern that fails to open is a named refusal kept in
// `seq_lost` (the face's message row at `Face::new`); the document still loads and the reel stays empty.

impl Seq {
    /// STRIASEQPATH: the pattern this reel was opened at (`%d` or `%0Nd`, no `@R`), absolute: a relative prefix is joined
    /// onto the current directory, the one the open read it against.
    fn pattern(&self) -> String {
        let spec = if self.width == 0 { String::from("%d") } else { format!("%0{}d", self.width) };
        let prefix = if self.prefix.starts_with('/') {
            self.prefix.clone()
        } else {
            std::env::current_dir().map(|d| format!("{}/{}", d.display(), self.prefix)).unwrap_or_else(|_| self.prefix.clone())
        };
        format!("{prefix}{spec}{}", self.suffix)
    }
}

impl Sources {
    /// STRIASEQPATH: open source `s` from the document's pattern (`* UNA SEQPATH`) through [`Sources::add_sequence`]:
    /// `None` when the document names none; `Some(true)` opened; `Some(false)` refused, the refusal `<reel>: <why>` kept for
    /// [`Sources::seq_lost`] and the reel left empty (the document still loads); files whose frame size is not the
    /// document's `seq_size` are refused too ([`Sources::seq_doc_size`], STRIASEQSIZELOAD SR9953).
    pub fn add_doc_sequence(&mut self, s: &timeline_core::Source) -> Option<bool> {
        let p = s.seq_path.clone()?;
        match self.add_sequence(s.id, &p).map_err(|e| e.to_string()).and_then(|()| self.seq_doc_size(s)) { // STRIASEQSIZELOAD (SR9953): the opened files against the document's size (file tail)
            Ok(()) => Some(true),
            Err(e) => {
                log::warn!("[STRIA] :: nle seq reel={} lost: {e}", s.reel);
                self.seq_lost.push(format!("{}: {e}", s.reel));
                Some(false)
            }
        }
    }
    /// STRIASEQPATH: the document's sequence patterns that failed to open, joined `; ` (`None`: none).
    pub fn seq_lost(&self) -> Option<String> {
        (!self.seq_lost.is_empty()).then(|| self.seq_lost.join("; "))
    }
}

// ---- STRIASEQHOLESMORE (LEDGER SR9159): a hold walks past a head hole and an unreadable file (named tail block) ----
// Under hold, [`Seq::present`] walks down from a missing number and then UP (a hole at the reel's head shows the next present
// file), over USABLE files only: a file that would not read or decode is recorded on its [`Seq`] (`skipped`, with its stamp)
// by [`seq_frame_hold`], which picks again, bounded by [`SEQ_HOLD_TRIES`]. The reel line names the skipped numbers once
// (` skipped <n>,...`); one log line per file. Refuse (the default) is [`seq_frame`] as it was: both refused by name. A
// skipped file whose stamp changes is tried again. Kernel: no line (the Player opens no sequence).

/// STRIASEQHOLESMORE (LEDGER SR9159): a sequence reel's files a hold found unreadable `(file number, stamp at the failure)`,
/// owned by its [`Seq`] (dropped with it on a re-add), at most [`SEQ_SKIPPED`], oldest dropped. Locked for one lookup or one
/// insert, never across a stat, read or decode.
pub(super) type SeqSkipped = std::sync::Mutex<Vec<(u64, SeqStamp)>>;

/// STRIASEQHOLESMORE: at most this many skipped files recorded per sequence reel.
const SEQ_SKIPPED: usize = 16;
/// STRIASEQHOLESMORE: at most this many unreadable files one frame pick walks past before it refuses.
#[allow(dead_code)] const SEQ_HOLD_TRIES: usize = timeline_core::seq::HOLD_TRIES; // STRIASEQHOLESLIFT (SR9875): the bound is timeline_core's, the Player's too (`seq::hold_next` applies it; the name stays for the docs and the fold)



impl Seq {
    /// STRIASEQHOLESMORE: file number `m` exists and is not recorded skipped at its current stamp.
    pub(super) fn usable(&self, m: u64) -> bool {
        let p = self.path(m);
        if std::fs::metadata(&p).is_err() {
            return false;
        }
        !self.skipped_at(m) // STRIASEQHOLESLIFT (SR9875): the one recorded test (file tail)
    }
    /// STRIASEQHOLESMORE: record file number `n` (reel `src`) as skipped at its current stamp after failure `e`; `true` when newly
    /// recorded (logged once), `false` when it already was (no progress).
    pub(super) fn skip(&self, src: SourceId, n: u64, e: &RenderError) -> bool {
        let path = self.path(n);
        let st = seq_stamp(&path);
        let Ok(mut g) = self.skipped.lock() else { return false };
        if g.contains(&(n, st)) {
            return false;
        }
        g.retain(|x| x.0 != n);
        if g.len() >= SEQ_SKIPPED {
            g.remove(0);
        }
        g.push((n, st));
        drop(g);
        log::warn!("[STRIA] :: nle seq reel={} frame {n} skipped under hold ({path}): {e}", src.0);
        true
    }
}

/// STRIASEQHOLESMORE: the reel line's skipped token: ` skipped <n>[,<n>...]` (ascending, each once) when `tl` holds source `id`'s
/// holes and reel `q` has skipped a file, else empty (the default).
fn seq_skipped_fact(tl: &Timeline, id: SourceId, q: &Seq) -> String {
    if !tl.source(id).is_some_and(|s| s.seq_holes) {
        return String::new();
    }
    let mut v: Vec<u64> = q.skipped.lock().map(|g| g.iter().map(|x| x.0).collect()).unwrap_or_default();
    v.sort_unstable();
    v.dedup();
    if v.is_empty() {
        return String::new();
    }
    format!(" skipped {}", v.iter().map(u64::to_string).collect::<Vec<_>>().join(","))
}

// ---- STRIASEQSKIPFACE (LEDGER SR9178): seq-retry clears the skip record; the strip's hole ticks (named tail block) ----
// [`Sources::seq_retry`] clears a reel's SR9159 skip record so its files are tried again (the face's `seq-retry` word: a view
// word, no undo step, not dirty). [`Sources::seq_hole_ticks`] lists the visible ticks of every sequence clip under hold whose
// OWN file ([`Seq::own_file`], the same pick the render reads) is missing or skipped ([`Seq::usable`]); the face hands them to
// timeline_core's `view::paint_tick_marks`. A refuse reel or no sequence lists nothing (no stat): every golden unchanged.
// Fold line: the tick-to-source map `c.src_in + (t - c.at)` becomes `Clip::src_at` when SR829 lands. Kernel: no line.

impl Seq {
    /// STRIASEQSKIPFACE (LEDGER SR9178): the file number source tick `src_t` names at rate `r` before any hole policy
    /// (`None` before the reel or past its last file). THE own-file pick [`seq_file`] and [`Sources::seq_hole_ticks`] read.
    fn own_file(&self, src_t: i64, r: SeqRate) -> Option<u64> {
        u64::try_from(src_t).ok().and_then(|k| self.file_at(k, r)).filter(|&n| n <= self.last)
    }
}

impl Sources {
    /// STRIASEQSKIPFACE (LEDGER SR9178): clear sequence reel `id`'s skipped record (its files are tried again on the next
    /// pick); how many entries it held (0: none, or not a sequence). The record's own lock, held for the clear only.
    pub fn seq_retry(&self, id: SourceId) -> usize {
        let Some(q) = self.seq(id) else { return 0 };
        q.skipped.lock().map(|mut g| { let n = g.len(); g.clear(); n }).unwrap_or(0)
    }
    /// STRIASEQSKIPFACE (LEDGER SR9178): `(track row, timeline tick)` for each tick in `ticks` of a clip whose source is a
    /// sequence under hold and whose own file is missing or skipped; consecutive ticks of one file stat once. Empty when no
    /// sequence reel holds (no stat at all).
    pub fn seq_hole_ticks(&self, tl: &Timeline, ticks: std::ops::Range<i64>) -> Vec<(usize, i64, timeline_core::view::TickMark)> { // STRIASEQHOLESALL (SR9194): each tick with its kind (file tail)
        let mut out = Vec::new();
        for (row, tr) in tl.tracks.iter().enumerate() {
            for c in &tr.clips {
                let Some(q) = self.seq(c.src).filter(|_| tl.source(c.src).is_some_and(|s| s.seq_holes)) else { continue };
                let r = self.seq_rate_in(tl, c.src);
                let mut last: Option<(u64, Option<timeline_core::view::TickMark>)> = None; let mut serve: Option<Option<u64>> = None; // STRIASEQHOLESUPFAIL (SR9858): `Some(None)` once the walk found no usable file; STRIASEQHOLESALL (SR9194): the kind per file and the file the last hold pick showed (file tail)
                for t in c.at.max(ticks.start)..c.end().min(ticks.end) {
                    let Some(n) = q.own_file(c.src_in + (t - c.at), r) else { continue };
                    let hole = match last {
                        Some((m, h)) if m == n => h,
                        _ => q.tick_mark(n, &mut serve), // STRIASEQHOLESALL (SR9194): the kind from the one usable test and the one hold pick (file tail)
                    };
                    last = Some((n, hole));
                    if let Some(k) = hole { // STRIASEQHOLESALL (SR9194): a marked tick's kind (file tail)
                        out.push((row, t, k)); // STRIASEQHOLESALL (SR9194): the tick with its kind (file tail)
                    }
                }
            }
        }
        out
    }
}
// ---- STRIASEQRELINK (LEDGER SR9174): repoint a sequence reel, a pattern relative to the document (named tail block) ----
// `seq-relink` reopens a lost or moved sequence reel at a new pattern through THE one open road ([`Sources::add_sequence`])
// and keeps the old reel when the new files differ from the model ([`Sources::seq_relink`]). ONE path rule
// ([`seq_doc_rel_path`]) writes a pattern under the document's folder relative to it ([`seq_doc_rel`], the save) and the
// loaders read a relative one back against that folder ([`seq_doc_resolve`]), so a project folder can move. An absolute
// pattern outside the folder stays absolute; the model keeps the document's text.

/// STRIASEQRELINK: the absolute folder of the document `doc` (its parent joined onto the current directory when relative,
/// [`Seq::pattern`]'s rule; not canonicalized), without a trailing `/`.
fn seq_doc_dir(doc: &std::path::Path) -> String {
    let dir = doc.parent().unwrap_or(std::path::Path::new(""));
    let abs = if dir.is_absolute() { dir.to_path_buf() } else { std::env::current_dir().map(|d| d.join(dir)).unwrap_or_else(|_| dir.to_path_buf()) };
    let s = abs.display().to_string();
    s.strip_suffix('/').map(String::from).unwrap_or(s)
}

/// STRIASEQRELINK: pattern `p` as the document `doc` writes it: the remainder when `p` lies under the document's folder,
/// else `p` unchanged (a relative `p` is the document's text already).
pub fn seq_doc_rel_path(p: &str, doc: &std::path::Path) -> String {
    let dir = format!("{}/", seq_doc_dir(doc));
    match p.strip_prefix(dir.as_str()) {
        Some(rest) if !rest.is_empty() => String::from(rest),
        _ => String::from(p),
    }
}

/// STRIASEQRELINK: `tl` with every source's `seq_path` (and STRIAWATCHRELINKSAVE: `media_path`) through [`seq_doc_rel_path`] (what the face's save writes, after
/// [`Sources::seq_rated`]); lost reels too.
pub fn seq_doc_rel(mut tl: Timeline, doc: &std::path::Path) -> Timeline {
    for s in tl.sources.iter_mut() {
        s.media_path = s.media_path.take().map(|p| seq_doc_rel_path(&p, doc)); // STRIAWATCHRELINKSAVE (SR9931): a relinked movie reel's file by the same rule (file tail)
        if let Some(p) = s.seq_path.take() {
            s.seq_path = Some(seq_doc_rel_path(&p, doc));
        }
    }
    tl
}

/// STRIASEQRELINK: source `s` with a relative `seq_path` joined onto the document `doc`'s folder (an absolute one
/// untouched): what the loaders hand [`Sources::add_doc_sequence`].
pub fn seq_doc_resolve(s: &timeline_core::Source, doc: &std::path::Path) -> timeline_core::Source {
    let mut out = s.clone();
    if let Some(p) = out.seq_path.as_deref().filter(|p| !p.starts_with('/')) {
        out.seq_path = Some(seq_doc_join(p, doc)); // STRIASEQRELINKDOCREL (SR9942): the one join, shared with the face's `seq` / `seq-relink` words (file tail)
    }
    out
}

impl Sources {
    /// STRIASEQRELINK: reopen sequence source `id` (of `tl`) at `pattern` through [`Sources::add_sequence`]; the new
    /// absolute pattern ([`Seq::pattern`]) on success, the reel's `seq_lost` entry dropped. Refused by name, the old reel
    /// kept as it was: `no such reel`; `not an image sequence` (a title, or a reel neither opened nor named by the
    /// document's SEQPATH); `add_sequence`'s refusal; `<n> ticks of files, the reel is <d>` (the length at the effective
    /// rate against the model's `duration`); `<w>x<h> frames, the reel is <ow>x<oh>` (against the old open reel, else the
    /// model's `seq_size`, STRIASEQRELINKUNDO SR9196).
    pub fn seq_relink(&mut self, tl: &Timeline, id: SourceId, pattern: &str) -> Result<String, String> {
        let s = tl.source(id).ok_or_else(|| String::from("no such reel"))?;
        if s.title.is_some() || (self.seq(id).is_none() && s.seq_path.is_none()) {
            return Err(String::from("not an image sequence"));
        }
        let old = self.seqs.iter().position(|q| q.0 == id).map(|i| self.seqs.remove(i)); self.seq_base_keep(id, s.seq_path.is_none(), old.as_ref().map(|o| o.1.pattern())); // STRIASEQRELINKUNDO (SR9196): the pattern an undo returns a model-less reel to (file tail)
        let why = match self.add_sequence(id, pattern) {
            Err(e) => Some(format!("{e}")),
            Ok(()) => {
                let q = self.seq(id).expect("add_sequence pushed it");
                let len = q.ticks(q.last - q.first + 1, self.seq_rate_in(tl, id));
                if len != s.duration {
                    Some(format!("{len} ticks of files, the reel is {}", s.duration))
                } else {
                    old.as_ref().map(|o| (o.1.w, o.1.h)).or(s.seq_size).and_then(|o| seq_size_why((q.w, q.h), o)) // STRIASEQRELINKUNDO (SR9196): a lost reel against the document's size; STRIASEQSIZELOAD (SR9953): the one text (file tail)
                }
            }
        };
        if let Some(why) = why {
            self.seqs.retain(|q| q.0 != id);
            if let Some(o) = old {
                self.seqs.push(o);
            }
            return Err(why);
        }
        let tag = format!("{}: ", s.reel);
        self.seq_lost.retain(|l| !l.starts_with(&tag));
        Ok(self.seq(id).map(Seq::pattern).unwrap_or_default())
    }
}

// ---- STRIAWATCHRELINK (LEDGER SR9181): a relink's match against the open reel (named tail block) ----
// The face's `relink <reel> <path>` points a reel at a new file through the watch's ONE reload (`watch_sources`). Before
// that, the new bytes are opened once and compared with the reel's OPEN media (what the document plays): the video
// track's picture size, the track layout (has video / has audio) and `SourceIndex::duration` itself (a probe `Sources`
// holding only the new media; the one ticks rule, `set_proxy`'s one-tick tolerance). The probe is dropped; nothing here
// changes `self`.

/// STRIAWATCHRELINK (LEDGER SR9181): why [`Sources::relink_check`] refused a new file for a reel. Each by name; the face
/// prints it after `relink: <reel>: `.
#[derive(Debug)]
pub enum RelinkError {
    /// The new bytes did not open (or the reel has no open media: `RenderError::NoSource`).
    Open(RenderError),
    /// The video track's picture size differs.
    Size { now: (u32, u32), reel: (u32, u32) },
    /// The duration (whole ticks) differs by more than one tick.
    Duration { now: i64, reel: i64 },
    /// The track layout (video / audio present) differs.
    Layout { now: (bool, bool), reel: (bool, bool) },
}

/// STRIAWATCHRELINK (LEDGER SR9181): a layout as `video+audio`, `video`, `audio` or `none`.
fn relink_layout(l: (bool, bool)) -> &'static str {
    match l {
        (true, true) => "video+audio",
        (true, false) => "video",
        (false, true) => "audio",
        (false, false) => "none",
    }
}

impl std::fmt::Display for RelinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RelinkError::Open(e) => write!(f, "does not open: {e}"),
            RelinkError::Size { now, reel } => write!(f, "size {}x{}, the reel is {}x{}", now.0, now.1, reel.0, reel.1),
            RelinkError::Duration { now, reel } => write!(f, "duration {now} ticks, the reel is {reel}"),
            RelinkError::Layout { now, reel } => write!(f, "tracks {}, the reel is {}", relink_layout(*now), relink_layout(*reel)),
        }
    }
}
impl std::error::Error for RelinkError {}

impl Sources {
    /// STRIAWATCHRELINK (LEDGER SR9181): `bytes` may stand in for source `id`: they open, and their track layout, video
    /// picture size and duration (within one tick) match the reel's open media. Refused by name ([`RelinkError`]).
    pub fn relink_check(&self, id: SourceId, bytes: Vec<u8>) -> Result<(), RelinkError> {
        self.relink_check_media(id, || Media::open(bytes)) // DEMUX-READ-SPANS (SR1427): the one body `relink_check_file` shares
    }
    pub(super) fn relink_check_media(&self, id: SourceId, open: impl FnOnce() -> Result<Media, RenderError>) -> Result<(), RelinkError> {
        let old = self.get(id).map_err(RelinkError::Open)?;
        let mut probe = Sources::new(&Timeline::new(1));
        probe.tb = self.tb;
        probe.media.push((id, open().map_err(RelinkError::Open)?));
        let new = probe.get(id).map_err(RelinkError::Open)?;
        let layout = |m: &Media| (m.video.is_some(), m.audio.is_some());
        if layout(new) != layout(old) {
            return Err(RelinkError::Layout { now: layout(new), reel: layout(old) });
        }
        let size = |m: &Media| m.video.map(|i| (m.demux.tracks()[i].width, m.demux.tracks()[i].height));
        if let (Some(now), Some(reel)) = (size(new), size(old)) {
            if now != reel {
                return Err(RelinkError::Size { now, reel });
            }
        }
        let (now, reel) = (probe.duration(id).unwrap_or(0), self.duration(id).unwrap_or(0));
        if (now - reel).abs() > 1 {
            return Err(RelinkError::Duration { now, reel });
        }
        Ok(())
    }
}
// ---- STRIASEQBIN (LEDGER SR9187): a bin row's reel facts — the sequence reel line and the lost text (named tail block) ----
// The bin (timeline_core view `paint_bin`) reads only the model; its `facts` lookup is fed from here. A sequence reel's facts
// are THE reel line (`Sources::summary_in`: range, size, rate, orientation and holes); a document sequence that failed to
// open (`Sources::add_doc_sequence`, kept in `seq_lost` as `<reel>: <why>`) is `lost: <why>`; any other reel has none, so
// its row is unchanged.

impl Sources {
    /// STRIASEQBIN: why the document's sequence reel `reel` failed to open (the text after `<reel>: ` in `seq_lost`).
    pub fn seq_lost_of(&self, reel: &str) -> Option<&str> {
        self.seq_lost.iter().find_map(|l| l.strip_prefix(reel).and_then(|r| r.strip_prefix(": ")))
    }
    /// STRIASEQBIN: source `id`'s bin facts: a title none; an open sequence reel its reel line; a document sequence that
    /// failed to open `lost: <why>`; any other reel none.
    pub fn bin_facts(&self, tl: &Timeline, id: SourceId) -> Option<String> {
        let s = tl.source(id).filter(|s| s.title.is_none())?;
        if self.seq(id).is_some() {
            return self.summary_in(tl, id);
        }
        s.seq_path.as_ref()?;
        self.seq_lost_of(&s.reel).map(|why| format!("lost: {why}"))
    }
}
// ---- STRIASEQHOLESALL (LEDGER SR9194): retry every reel; a hole's kind and held-forward (named tail block) ----
// [`Sources::seq_retry_all`] runs SR9178's one clear ([`Sources::seq_retry`]) over every sequence reel (the face's
// `seq-retry all`). A marked tick's kind: [`Seq::hole`] tells a MISSING own file from one SKIPPED as unreadable (SR9159's
// [`Seq::usable`] first, one more stat for a hole only); held-forward is THE hold pick ([`Seq::present`]) landing ABOVE the
// tick's own number, memoised per clip by [`Seq::tick_mark`] (own files rise with the tick: one walk per clip). Kernel: no line.

impl Seq {
    /// STRIASEQHOLESALL (LEDGER SR9194): file `m` as a hole: `None` when usable, `Some(true)` when it exists but is recorded
    /// skipped, `Some(false)` when it is missing.
    fn hole(&self, m: u64) -> Option<bool> {
        if self.usable(m) {
            return None;
        }
        Some(std::fs::metadata(self.path(m)).is_ok())
    }
    /// STRIASEQHOLESALL: own file `n`'s mark under hold (`None`: usable, and `serve` becomes `n`). `serve` is the file the clip's
    /// last pick showed, at a lower own file: above `n`, the tick is served forward; below, a usable file lies under `n`; none
    /// yet, [`Seq::present`] walks once and `serve` keeps its answer.
    fn tick_mark(&self, n: u64, serve: &mut Option<Option<u64>>) -> Option<timeline_core::view::TickMark> { // STRIASEQHOLESUPFAIL (SR9858): the memo tells a failed walk (file tail)
        let Some(skipped) = self.hole(n) else {
            *serve = Some(Some(n)); // STRIASEQHOLESUPFAIL (SR9858): a usable own file serves itself (file tail)
            return None;
        };
        let m = *serve.get_or_insert_with(|| self.served(n)); // STRIASEQHOLESUPFAIL (SR9858): THE walk's answer, `None` when no file serves (file tail)
        Some(timeline_core::view::TickMark { skipped, forward: m.is_some_and(|m| m > n), unserved: m.is_none() }) // STRIASEQHOLESUPFAIL (SR9858): an unserved tick named (file tail)
    }
}

impl Sources {
    /// STRIASEQHOLESALL (LEDGER SR9194): clear every sequence reel's skipped record through [`Sources::seq_retry`]; how many
    /// sequence reels it cleared (0: none is a sequence). Each reel's own lock, one at a time.
    pub fn seq_retry_all(&self) -> usize {
        for (id, _) in &self.seqs {
            self.seq_retry(*id);
        }
        self.seqs.len()
    }
}
// ---- STRIASEQRELINKUNDO (LEDGER SR9196): the open files follow an undone or redone pattern (named tail block) ----
// After an undo or redo that changes a sequence reel's `seq_path`, the face reopens the reel from the model's pattern
// ([`Sources::seq_reopen`]) through THE document open road ([`Sources::add_doc_sequence`]); a reel the model names no
// pattern for (opened by `--src` or the `seq` word) returns to the pattern it was open at before its first relink
// (`seq_base`, kept by [`Sources::seq_relink`]). A refused reopen leaves the reel lost, as at load, so the picture
// matches the document. The rate needs no reopen: [`Sources::seq_rate_in`] already follows the model's.

impl Sources {
    /// STRIASEQRELINKUNDO: keep `pattern` as source `id`'s base when the model names no pattern (`model_none`) and the reel
    /// has no base yet (the first relink's old pattern wins).
    fn seq_base_keep(&mut self, id: SourceId, model_none: bool, pattern: Option<String>) {
        if let Some(p) = pattern.filter(|_| model_none && !self.seq_base.iter().any(|b| b.0 == id)) {
            self.seq_base.push((id, p));
        }
    }
    /// STRIASEQRELINKUNDO: reopen source `s` (the model after an undo or redo) at its pattern: the model's `seq_path`, read
    /// against the document `doc`'s folder when there is one ([`seq_doc_resolve`]), else the reel's base; nothing to do
    /// without either. Through [`Sources::add_doc_sequence`]; the reel's old `seq_lost` entry dropped first. A refusal
    /// drops the open reel too (the reel reads lost) and is returned as its `seq_lost` entry `<reel>: <why>`.
    pub fn seq_reopen(&mut self, s: &timeline_core::Source, doc: Option<&std::path::Path>) -> Result<(), String> {
        let want = match (&s.seq_path, doc) {
            (Some(_), Some(d)) => seq_doc_resolve(s, d),
            (Some(_), None) => s.clone(),
            (None, _) => {
                let Some(b) = self.seq_base.iter().find(|b| b.0 == s.id).map(|b| b.1.clone()) else { return Ok(()) };
                let mut c = s.clone();
                c.seq_path = Some(b);
                c
            }
        };
        let tag = format!("{}: ", s.reel);
        self.seq_lost.retain(|l| !l.starts_with(&tag));
        match self.add_doc_sequence(&want) {
            Some(false) => {
                self.seqs.retain(|q| q.0 != s.id);
                Err(self.seq_lost.iter().find(|l| l.starts_with(&tag)).cloned().unwrap_or_else(|| format!("{}lost", tag)))
            }
            _ => Ok(()),
        }
    }
}
// ---- STRIAEXPORTPRESETDIR (LEDGER SR9218): a preset directory relative to the document (named tail block) ----
// `export-preset save` stores its directory made absolute and, when the face has a document, relative to the document's
// folder when under it ([`preset_store_dir`]); `export-preset run` reads a relative one back against that folder
// ([`preset_doc_resolve`]), so a project folder can move and its presets still export beside it. ONE path rule: these
// fns have the SAME behaviour (but the folder itself, stored `.`, which a sequence pattern never is: STRIAEXPORTPRESETDIRSELF SR9882) as STRIASEQRELINK's `seq_doc_dir` / `seq_doc_rel_path` / `seq_doc_resolve` (branch
// exec-rmbp-striaseqrelink); the fold keeps one.

/// STRIAEXPORTPRESETDIR: the absolute folder of the document `doc` (its parent joined onto the current directory when
/// relative; not canonicalized), without a trailing `/`.
fn preset_doc_dir(doc: &std::path::Path) -> String {
    let dir = doc.parent().unwrap_or(std::path::Path::new(""));
    let abs = if dir.is_absolute() { dir.to_path_buf() } else { std::env::current_dir().map(|d| d.join(dir)).unwrap_or_else(|_| dir.to_path_buf()) };
    let s = abs.display().to_string();
    s.strip_suffix('/').map(String::from).unwrap_or(s)
}

/// STRIAEXPORTPRESETDIR: directory `p` as the document `doc` writes it: the remainder when `p` lies under the document's
/// folder, the folder itself `.` (STRIAEXPORTPRESETDIRSELF SR9882), else `p` unchanged (a relative `p` is the document's text already).
pub fn preset_doc_rel_path(p: &str, doc: &std::path::Path) -> String {
    let dir = format!("{}/", preset_doc_dir(doc));
    match p.strip_prefix(dir.as_str()) {
        Some(rest) if !rest.is_empty() => String::from(rest),
        _ if p.trim_end_matches('/') == dir.trim_end_matches('/') => String::from("."), // STRIAEXPORTPRESETDIRSELF (SR9882): the document's own folder is `.`, so a moved project runs into its new folder
        _ => String::from(p),
    }
}

/// STRIAEXPORTPRESETDIR: the text a preset keeps for export directory `dir` (as the job took it, maybe relative to the
/// current directory): made absolute, then [`preset_doc_rel_path`] when the face has a document `doc`.
pub fn preset_store_dir(dir: &std::path::Path, doc: Option<&std::path::Path>) -> String {
    let abs = if dir.is_absolute() { dir.to_path_buf() } else { std::env::current_dir().map(|d| d.join(dir)).unwrap_or_else(|_| dir.to_path_buf()) };
    let abs = abs.display().to_string();
    match doc {
        Some(doc) => preset_doc_rel_path(&abs, doc),
        None => abs,
    }
}

/// STRIAEXPORTPRESETDIR: a preset's stored directory `p` as the run takes it: a relative one joined onto the document
/// `doc`'s folder (`.` is the folder itself, STRIAEXPORTPRESETDIRSELF SR9882); an absolute one, or any with no document, as stored.
pub fn preset_doc_resolve(p: &str, doc: Option<&std::path::Path>) -> String {
    match doc {
        Some(doc) if p == "." => Some(preset_doc_dir(doc)).filter(|d| !d.is_empty()).unwrap_or_else(|| String::from("/")), // STRIAEXPORTPRESETDIRSELF (SR9882): `.` reads back as the document's folder (`/` for a document at the root)
        Some(doc) if !p.starts_with('/') => format!("{}/{p}", preset_doc_dir(doc)),
        _ => String::from(p),
    }
}
// ---- STRIABINMONITOR (LEDGER SR9919): what a bin row can feed the source monitor (named tail block) ----
// The bin's Shift-release load (`nle_face` `Face::bin_load`) gives the source monitor the kinds a reel can feed. A demuxed
// reel feeds what its media holds ([`Sources::holds`], unchanged: the bin's unused-reel click reads it); an open image
// sequence reel has no `Media` but feeds video. A lost sequence reel (no open sequence) feeds nothing.

impl Sources {
    /// STRIABINMONITOR (SR9919): whether source `id` can feed a track of `kind`: its opened media holds that stream, or it
    /// is an open image sequence reel and `kind` is video.
    pub fn feeds(&self, id: SourceId, kind: Kind) -> bool {
        self.holds(id, kind) || (kind == Kind::Video && self.seq(id).is_some())
    }
}

// ---- STRIATCNTSCNEW (LEDGER SR9992): a new timeline from NTSC media (named tail block) ----
// `from_media` builds its timeline at the caller's integer `fps`; a reel whose video runs at 23.976 / 29.97 / 47.952 / 59.94 / 119.88 (the cadence rule
// `timeline_core::edl::ntsc_media_tb`, SR9030's `ntsc_tb` beside it) gives the new timeline the NTSC base instead, whatever
// `fps` the caller passed. It runs before the source length and the edit lists are laid, so both are in NTSC ticks.

impl Sources {
    /// STRIATCNTSCNEW: when source `id`'s video track has an NTSC cadence, set the base of `tl` and of these sources to it
    /// together (the two copies never disagree); no video stream, another cadence or an unopened id changes nothing.
    pub(super) fn ntsc_adopt(&mut self, id: SourceId, tl: &mut Timeline) {
        let Ok(m) = self.get(id) else { return };
        let Some((i, _)) = m.stream(Kind::Video) else { return };
        let Some(t) = m.demux.tracks().get(i) else { return };
        let Some(tb) = timeline_core::edl::ntsc_media_tb(t.duration_ns, t.sample_count) else { return };
        self.tb = tb;
        tl.tb = tb;
    }
}

// ---- STRIASPEEDPITCHPRESERVE (LEDGER SR9921): a kept-pitch clip read at 1x and time-stretched, beside take_reversed (named tail block) ----
// A layer whose covering clip (`AudioRun::layer_clip`) has `keep_pitch` at a speed other than 1x is read at 1x and the
// project rate through THE `Aud::take_at` and stretched by audio_core's ONE time stretch (`stretch::Wsola`, a time-domain
// WSOLA, through the import Stria already uses), so it covers the clip's source span at its speed with its pitch kept.
// THE MAP: output sample x of the clip is source sample s_in + round((x - oc) * q / 0x1_0000) (oc / s_in: the clip's `at` /
// `src_in` in project samples). A run that continues the slot's stream (same clip, same speed, starting where the last run
// ended) pulls on. Any other run starts a FRESH stream anchored on a 1 s output grid from the clip's start, primed 40 ms of
// output before the anchor (never before `src_in`), the output before the run's own first sample discarded: so the face's
// one-tick play renders recompute the same stream inside each second (one join a second, NLE-SPEED-PITCH-LIVE owed). The
// fresh stream needs source before the run's own tick, so the slot is RE-OPENED here at the keyframe at or before the
// primed start (+1 seek), which is why the kept read lives in `mix_run` beside `take_reversed`, not in `take_rated`.
// Seeks: a fresh stream adds one to the render's count (a one-tick play render of a kept clip: one more than at tape
// pitch; an export: one for the first run, none while it continues). The source is read in `KEPT_CHUNK` frames, real up to
// `src_out`, zeros past it. A slot that last served a kept stream holds a read-ahead position (up to a chunk past what was
// heard) that a plain run must not read from: the next non-kept layer on that slot re-opens it at its own keyframe (+1
// seek), exactly as `mix_run` opens one. An under layer or a handle past the clip's end has no covering clip (`layer_clip`
// is None) and is heard at tape pitch (NLE-SPEED-PITCH-HANDLE owed).

/// STRIASPEEDPITCHPRESERVE: the source frames a kept stream reads at a time.





// ---- STRIAWATCHRELINKSAVE (LEDGER SR9931): a relinked movie reel's file read back from the document (named tail block) ----
// The face's `relink` keeps a movie reel's new file on the document (timeline_core `Source::media_path`, `* UNA MEDIAPATH`);
// the save writes it through STRIASEQRELINK's ONE path rule ([`seq_doc_rel`]: relative when under the document's folder,
// else absolute) and the loaders read it back here against that folder ([`seq_doc_dir`]), stria-view's `load` as a
// `--src` it was not given and the face's watch as a reel path.

/// STRIAWATCHRELINKSAVE: each source of `tl` with a document file, as (reel, path): a relative path joined onto the
/// document `doc`'s folder, an absolute one as written.
pub fn media_doc_paths(tl: &Timeline, doc: &std::path::Path) -> Vec<(String, String)> {
    tl.sources.iter().filter_map(|s| {
        let p = s.media_path.as_deref()?;
        let abs = if p.starts_with('/') { String::from(p) } else { format!("{}/{p}", seq_doc_dir(doc)) };
        Some((s.reel.clone(), abs))
    }).collect()
}
// ---- STRIASEQHOLESUPFAIL (LEDGER SR9858): a hold no file serves (named tail block) ----
// NLE-SEQ-HOLES-UPFAIL. When THE hold walk ([`Seq::present`]) finds no usable file down AND up it hands the hole's own number
// back; [`Seq::served`] reads that answer as `None` (no second walk), so the strip's mark carries
// `timeline_core::view::TickMark::unserved` and the clip's memo keeps the failure (no later hole reads as served from below).
// The render's retry ([`seq_frame_hold`]) goes through [`Seq::hold_step`]: a MISSING pick is never recorded as skipped (the
// reel line no longer says ` skipped <n>` for a file that is not there), and when no file is left the refusal keeps its
// variant and own-file text and names the range: `...; hold: no usable file in <first>..=<last>`. Every case with a usable
// file is unchanged.
// Fold note (kernel): the Player's `seq_hold_pick` (vplay.rs) gives up with `None` through timeline_core `seq::hold_next`;
// once the model's hold field reaches it (NLE-SEQ-KERNEL-HOLDFIELD) its refusal should name the range the same way.
// Fold note (one walk): [`Seq::present`] is the host's own walk beside timeline_core's pure `seq::hold_pick`; folding the host
// onto the one rule keeps `served` as it is (it reads only the walk's answer).

impl Seq {
    /// STRIASEQHOLESUPFAIL (LEDGER SR9858): the file THE hold walk serves hole `n` from, `None` when no usable file lies anywhere
    /// in the reel (the walk hands `n` itself back). Called for a hole only (a usable `n` serves itself).
    fn served(&self, n: u64) -> Option<u64> {
        Some(self.present(n, true)).filter(|&m| m != n)
    }
}
// ---- STRIASEQHOLESLIFT (LEDGER SR9875): the hold walk and its bound are timeline_core's (named tail block) ----
// NLE-SEQ-HOLES-LIFT. [`Seq::present`] walks by timeline_core's `seq::hold_pick`, [`SEQ_HOLD_TRIES`] is `seq::HOLD_TRIES`,
// and [`seq_frame_hold`] retries a failed pick only while `seq::hold_next` names a next file ([`seq_hold_more`]): the same
// rule the kernel Player's `seq_hold_pick` loops on. The decision is the old guard's (`tries < SEQ_HOLD_TRIES`) plus the old
// no-progress refusal (`Seq::skip` false: the pick is the fallback own file, already recorded), taken one step earlier,
// before the record: the same refusal text, the same skipped record, the same log lines.
// Fold note (SR9858 striaseqholesupfail, owed NLE-SEQ-HOLES-LIFT-UPFAIL): once both fold, the all-UNDECODABLE reel is refused
// by this guard (the recorded fallback is the core's bad pick) before `Seq::hold_step`, so it loses SR9858's
// `; hold: no usable file in <first>..=<last>` tail; the one line that restores it is the fall-through arm of
// `seq_frame_hold`'s match: `r => return r.map_err(|e| if tries < SEQ_HOLD_TRIES { q.upfail(e) } else { e }),`.
// Kernel: no line (the Player already calls `seq::hold_next`).


impl Seq {
    /// STRIASEQHOLESLIFT (LEDGER SR9875): file number `m` is recorded skipped at its current stamp. The record's own lock, held
    /// for the lookup only.
    pub(super) fn skipped_at(&self, m: u64) -> bool {
        let st = seq_stamp(&self.path(m));
        self.skipped.lock().is_ok_and(|g| g.contains(&(m, st)))
    }
}

// ---- STRIASEQRELINKDOCREL (LEDGER SR9942): the one join of a relative pattern onto the document's folder (named tail block) ----
// The loaders ([`seq_doc_resolve`]) and the face's `seq` / `seq-relink` words read a relative sequence pattern against the
// document's folder through this ONE join, so a word and a load cannot disagree about where a relative pattern lives. With
// no document the face hands the pattern on as typed (read against the working directory, as before).

/// STRIASEQRELINKDOCREL (SR9942): pattern `p` read against the document `doc`'s folder: an absolute `p` unchanged, a
/// relative one joined onto [`seq_doc_dir`] (a trailing `@R` rides along in the suffix).
pub fn seq_doc_join(p: &str, doc: &std::path::Path) -> String {
    if p.starts_with('/') {
        String::from(p)
    } else {
        format!("{}/{p}", seq_doc_dir(doc))
    }
}
// ---- STRIASEQSIZELOAD (LEDGER SR9953): the document's frame size is checked at load (named tail block) ----
// THE document open road ([`Sources::add_doc_sequence`]: the loaders and the undo / redo follow `seq_reopen`) compares the
// opened files' frame size with the size the document's `* UNA SEQPATH` line recorded (`Source.seq_size`), as the relink
// does; a mismatch drops the just-opened reel, so it reads lost (`seq_lost`, the message row) by the relink's own text
// ([`seq_size_why`]). A line with no size (an older document, `--src`, the `seq` word) opens as before. Kernel: no line.

/// STRIASEQSIZELOAD: files of frame size `open` against the reel's recorded size `reel`: `None` when equal, else
/// `<w>x<h> frames, the reel is <ow>x<oh>` (THE one text: [`Sources::seq_relink`] and [`Sources::seq_doc_size`]).
fn seq_size_why(open: (u32, u32), reel: (u32, u32)) -> Option<String> {
    (open != reel).then(|| format!("{}x{} frames, the reel is {}x{}", open.0, open.1, reel.0, reel.1))
}

impl Sources {
    /// STRIASEQSIZELOAD: source `s`'s opened sequence against the document's `seq_size`: `Ok` with no size on the line or
    /// no open reel; a mismatch drops the open reel and returns [`seq_size_why`]'s text.
    fn seq_doc_size(&mut self, s: &timeline_core::Source) -> Result<(), String> {
        let why = self.seq(s.id).zip(s.seq_size).and_then(|(q, o)| seq_size_why((q.w, q.h), o));
        match why {
            None => Ok(()),
            Some(why) => {
                self.seqs.retain(|q| q.0 != s.id);
                Err(why)
            }
        }
    }
}

// ---- STRIAAACRATECAPFACE (LEDGER SR9871): render's format walk, ONE fn the face asks too (named tail block) ----

/// The mix format [`render`] would give ticks `range` of `tl`: the same playing view and schedule, then [`format_walk`]
/// over a scratch report. The face's export verb asks it before any job (`nle_face` STRIAAACRATECAPFACE tail).
pub fn mix_format(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources) -> Result<Option<(u32, u16)>, RenderError> {
    let on = tl.playing();
    let tl: &Timeline = &on;
    let steps = schedule(tl, range.clone(), &SeqRated(sources, tl)).map_err(RenderError::Schedule)?;
    let runs = timeline_core::schedule::audio_runs(tl, range, &SeqRated(sources, tl)).map_err(RenderError::Schedule)?; // STRIA-CHANNEL-MAP (SR1393): the project count reads every layer's reel
    let rate = (sources.audio_rate > 0).then_some(sources.audio_rate);
    timeline_core::render::format_of(tl, &steps, &runs, &Host { s: sources, tl }, rate, None).map_err(from_core) // STRIARENDER (SR1361): the engine's ONE format walk
}

/// SR10230: `tl` with every clip on a video track whose reel has no video stream switched off (`Clip.off`: the playing
/// view drops it, as a gap), and the first such reel; `None` when no clip is picture-less (a title or an image sequence
/// draws its own frames). [`schedule`] refuses such a clip (`NoKeyframe`: no stream to seek) before any sound renders, so
/// the face renders this copy instead: the audio tracks play and it says the reel has no picture.
pub fn picture_off(tl: &Timeline, sources: &Sources) -> Option<(Timeline, SourceId)> {
    let blind = |src: SourceId| !titled(tl, src) && sources.seq(src).is_none() && sources.get(src).is_ok_and(|m| m.video.is_none());
    let mut out = tl.clone();
    let mut first = None;
    for tr in out.tracks.iter_mut().filter(|tr| tr.kind == Kind::Video) {
        for c in tr.clips.iter_mut().filter(|c| !c.off && blind(c.src)) {
            c.off = true;
            first = first.or(Some(c.src));
        }
    }
    first.map(|src| (out, src))
}

// ---- STRIATRACKDUPMETERS (LEDGER SR10121): the meters follow a track-list edit (named tail block) ----
// `MixMeters.tracks` is keyed by track index and reset only at a seek / restart (`feed`), so after a track-list edit while
// playing a meter stayed on its old index (painted in another track's row) and its track restarted from silence. The face
// hands the edit's SR955 `TrackMap` here (`Face::verb`, nle_face.rs tail): every key goes through it, the master and the
// feed's end stay, so the next tick continues each meter's window on its own track.
impl MixMeters {
    /// STRIATRACKDUPMETERS: every track meter's key through `f` (`None`: that meter goes), kept sorted by key.
    pub fn retrack(&mut self, f: impl Fn(usize) -> Option<usize>) {
        let moved: Vec<(usize, Meter)> = std::mem::take(&mut self.tracks).into_iter().filter_map(|(t, m)| f(t).map(|t| (t, m))).collect();
        self.tracks = moved;
        self.tracks.sort_by_key(|(t, _)| *t);
    }
}
// ---- STRIANORMALIZERATE (LEDGER SR10136): the source span a clip's audio plays (named tail block) ----
// `normalize` measured every clip over `src_in..src_out`; the mix plays a rated clip's runs for `Clip::len` ticks at
// `rated_hz`, so they cover len x rate source ticks from the run's start: forward from `src_in` (`take_rated`, past
// `src_out` when span / rate is not whole), reversed from `reverse_lo` = `src_at(end - 1)` (`take_reversed`); a kept-pitch
// clip is clamped to its window (`take_kept`). `played_src` states that span. `take_kept` reads its window from
// `played_ns` (STRIANORMALIZERATEONE SR10164): one rule. `take_rated` and `take_reversed` state no span: each run reads
// from its own start (the layer's `src_t`, or schedule.rs `AudioRun::reverse_lo`) for its own `n` samples at `rated_hz`,
// and `played_src` is their union at tick grain. Across split runs they differ by a sub-tick at forward 1.5x (round eight
// test `fold3r8_played_src_reversed_rated_split_runs`), and `rated_hz` rounds to 1 Hz; clamping those two roads to
// `played_src` would change bytes and waits with NLE-RATE-PLAYS-PAST-OUT.

/// STRIANORMALIZERATE (SR10136): the source ticks clip `c`'s audio plays in the mix: `src_in..src_out` at 1x, for an
/// empty clip and for a kept-pitch clip; else `lo .. lo + ceil(len x rate)` with `lo` = `src_in` forward, `src_at(end - 1)`
/// reversed (the ceil can only over-read a fraction of a tick: a normalize lands lower, never above its target).
pub fn played_src(c: &timeline_core::Clip) -> std::ops::Range<i64> {
    timeline_core::render::played_src(c) // STRIARENDER (SR1362): the ONE rule, moved into the render core (its kept-pitch window)
}

/// STRIANORMALIZERATE (SR10136): [`played_src`] as source time in nanoseconds on timebase `tb` (the range `peak_mix` reads).
pub fn played_ns(tb: Timebase, c: &timeline_core::Clip) -> std::ops::Range<i64> {
    let s = played_src(c);
    tb.to_ns(s.start)..tb.to_ns(s.end)
}
// ---- STRIASEQDIRNAMES (LEDGER SR10171): the ONE folder walk the sequence import and the Seq File offer share (named tail block) ----
// [`Sources::add_sequence`] and the face's Seq File offer (`nle_face` `seq_scan_offer`) list a folder through this ONE walk,
// so the offer cannot name a run the import will not read by a different name filter. An unreadable folder is the
// caller's: add_sequence refuses with the io text, the face offers nothing. Owed NLE-SEQ-DIR-NAMES-LIFT, BUILT here.

/// STRIASEQDIRNAMES (SR10171): the entry names directly in `dir`, in the order `read_dir` gives them; an entry that
/// cannot be read is skipped, a name that is not UTF-8 is skipped; `Err` when the folder cannot be read.
pub(crate) fn dir_names(dir: &std::path::Path) -> std::io::Result<impl Iterator<Item = String>> {
    let rd = std::fs::read_dir(dir)?;
    Ok(rd.flatten().filter_map(|e| e.file_name().into_string().ok()))
}

#[cfg(test)]
mod striaseqdirnames_tests {
    use super::*;

    /// The crate's own src folder (read, nothing written): the walk holds the nle module (a directory since
    /// STRIA-FILE-CAP SR1530) and nle_face.rs and, as a sorted set, equals a direct `read_dir` walk of the same folder.
    #[test]
    fn striaseqdirnames_lists_the_folder() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut got: Vec<String> = dir_names(&src).unwrap().collect();
        got.sort();
        let mut want: Vec<String> = std::fs::read_dir(&src).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
        want.sort();
        assert_eq!(got, want);
        assert!(got.iter().any(|n| n == "nle"), "{got:?}"); // STRIA-FILE-CAP (SR1530): nle.rs is the nle/ directory
        assert!(got.iter().any(|n| n == "nle_face"), "{got:?}"); // STRIA-FACE-FILE-CAP (SR1549): nle_face.rs is the nle_face/ directory
    }

    /// A missing folder: the walk is `Err`, and add_sequence refuses with the io text of the same read_dir on the same
    /// path string, as before the lift (by reading; nothing is written).
    #[test]
    fn striaseqdirnames_unreadable_folder() {
        let dir = format!("{}/no-such-folder-striaseqdirnames/", env!("CARGO_MANIFEST_DIR"));
        assert!(dir_names(std::path::Path::new(&dir)).is_err());
        let io = std::fs::read_dir(&dir).unwrap_err().to_string();
        let mut tl = Timeline::new(25);
        let s = tl.add_source("SEQ", 4);
        let mut src = Sources::new(&tl);
        let p = format!("{dir}frame_%04d.png");
        let e = src.add_sequence(s, &p).unwrap_err().to_string();
        assert_eq!(e, format!("demux: image sequence {p}: {io}"));
    }
}

