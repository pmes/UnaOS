// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — shared-core. THE EDL render engine (STRIARENDER, LEDGER SR1359+): one no_std + alloc module both
//! faces drive — Stria's host render (`handlers/stria/src/nle.rs` `render`, its adapter) and the UnaOS ring-3 app
//! STRIA.ELF. The face supplies a [`Source`] (facts, keyframes, decode runs that only read FORWARD from a keyframe,
//! image-sequence files, title cards), a clock (`now` in timeline ticks, or none offline) and the sinks
//! ([`FrameSink`]; the one mixed PCM stream, `render/sound.rs`). The renderer owns the step walk, the seek and keyframe
//! policy, the frame pick by presentation time, transition / opacity / stack mixing, crop / grade / placement / fit,
//! image sequences, reverse serving, and the drop rule under a clock.
//!
//! The rules are the host render's, moved (the design's D-V1..D-V5: the pts pick, the programme raster, the crop under a
//! placement, the kept opaque tick, the fitted stack layer). No thread, no lock, no static, no std, no decoder crate.
//!
//! Memory: every buffer the renderer holds is asked of a caller-given [`Budget`] first. A live face (`video(Some(now))`)
//! that cannot fit a stack layer or a mix gets a named [`Refusal`] and the picture without it; the top picture not
//! fitting, a reverse cache of depth 0, or ANY drop under [`Renderer::render_all`] (offline, the export) is
//! [`Error::Room`]: an export never quietly becomes a different film. [`Budget::UNBOUNDED`] (the host) never refuses.

mod budget;
mod seq;
#[cfg(test)]
mod tests;
mod video;

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::schedule::{self, ScheduleError, Step};
use crate::{Kind, SourceId, SourceIndex, Timeline};

pub use budget::Budget;

/// A decoded picture the source holds until the renderer converts it.
pub trait Picture: Clone {
    /// Presentation time on the reel's own clock (the stream's origin NOT subtracted: [`VideoFacts::origin_ns`] is).
    fn pts_ns(&self) -> i64;
    /// Its size (each side > 0).
    fn size(&self) -> (u32, u32);
    /// What holding it costs, counted against the [`Budget`].
    fn bytes(&self) -> usize;
    /// Straight RGBA at its own size into `out` (`w * h * 4`, a buffer the renderer counted), the track's colour applied.
    fn rgba_into(&self, out: &mut [u8]);
}

/// One video decode run, opened at a keyframe: pictures in presentation order, forward only.
pub trait VideoRun {
    type Pic: Picture;
    /// The next picture; `Ok(None)` at the stream's end.
    fn pull(&mut self) -> Result<Option<Self::Pic>, Error>;
    /// The run's own track size (a proxy's differs from its reel's).
    fn track_size(&self) -> (u32, u32);
    /// The run's stream origin (source time 0 on its own clock; a proxy's is its own).
    fn origin_ns(&self) -> i64;
    /// The run decodes the source's attached proxy.
    fn proxied(&self) -> bool {
        false
    }
    /// The run drew a stand-in picture (a decoder refusal).
    fn stood_in(&self) -> bool {
        false
    }
}

/// A reel's video facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFacts {
    /// The track's size (0 when the container states none).
    pub w: u32,
    pub h: u32,
    /// The stream's first presentation time: source time 0.
    pub origin_ns: i64,
    /// What one decoded picture of it costs (the budget's estimate before a run opens).
    pub pic_bytes: usize,
}

/// A reel's audio facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioFacts {
    pub rate: u32,
    pub channels: u16,
    pub origin_ns: i64,
    /// Frames the decoder needs after an open before its output is exact (0 for PCM): every audio open starts at least
    /// this far before the frame it needs and discards them.
    pub preroll: u32,
}

/// An image-sequence reel's facts: files `first..=last`, its first file's size, its rate on the tick, its hole policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeqFacts {
    pub first: u64,
    pub last: u64,
    pub w: u32,
    pub h: u32,
    pub rate: crate::seq::Rate,
    pub hold: bool,
}

/// What a source is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Facts {
    pub video: Option<VideoFacts>,
    pub audio: Option<AudioFacts>,
    pub seq: Option<SeqFacts>,
}

/// A picture event the face names on its wire the moment it happens (the host's log lines).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A run drew the stand-in for this source.
    StandIn(SourceId),
    /// A frame of another size than the programme's: `adopted` kept at its own size, else fitted from `from` into `to`
    /// by `fit`; `switch` is true when the reel's own size is the box (a mid-stream switch), false for a reel fitted.
    Size { src: SourceId, from: (u32, u32), to: (u32, u32), fit: crate::SizePolicy, adopted: bool, switch: bool },
}

/// The face's media behind a timeline. The [`SourceIndex`] half (duration, keyframe at or before) is the schedule's.
pub trait Source: SourceIndex {
    type V: VideoRun;
    /// Source `src`'s facts on `tl` (`None`: no such source).
    fn facts(&self, tl: &Timeline, src: SourceId) -> Option<Facts>;
    /// A video run of `src` from the keyframe `key_ns` (ns from source time 0); `proxy`: its attached proxy when it has one.
    fn open_video(&mut self, src: SourceId, key_ns: i64, proxy: bool) -> Result<Self::V, Error>;
    /// Title source `text` as a `w x h` opaque card (the face's glyphs).
    fn title(&mut self, text: &str, style: &crate::TitleStyle, w: u32, h: u32) -> crate::view::Still;
    /// Sequence file `n` exists and is not recorded skipped at its current stamp.
    fn seq_usable(&self, src: SourceId, n: u64) -> bool;
    /// Sequence file `n` exists.
    fn seq_exists(&self, src: SourceId, n: u64) -> bool;
    /// Sequence file `n` is recorded skipped at its current stamp.
    fn seq_skipped(&self, src: SourceId, n: u64) -> bool;
    /// Record file `n` skipped after `e` (named once by the face); false when it already was (no progress).
    fn seq_skip(&mut self, src: SourceId, n: u64, e: &Error) -> bool;
    /// Canvas `i` of file `n` from the face's kept set when its file is unchanged: `(w, h, RGBA)`.
    fn seq_kept(&mut self, src: SourceId, n: u64, i: usize) -> Option<(u32, u32, Vec<u8>)>;
    /// File `n` read, decoded upright and kept; canvas `i` handed on. The face's words name a missing or bad file.
    fn seq_read(&mut self, src: SourceId, n: u64, i: usize) -> Result<(u32, u32, Vec<u8>), Error>;
    /// A picture event, the moment it happens.
    fn event(&mut self, _e: Event) {}
}

/// Where pictures go.
pub trait FrameSink {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]);
    /// False: the step costs no decode (the frame is not wanted).
    fn wanted(&mut self, _out_t: i64) -> bool {
        true
    }
    /// True: stop before the next step.
    fn stop(&self) -> bool {
        false
    }
}

/// Why a render stopped. The source's words are carried verbatim; the core adds none but the sequence hold's range tail.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    Schedule(ScheduleError),
    NoSource(SourceId),
    NoStream(SourceId, Kind),
    Demux(String),
    Decode(String),
    Format { src: SourceId, rate: u32, channels: u16 },
    Short(SourceId),
    NoSize,
    /// The caller's budget cannot hold `what` (`need` bytes, `free` left).
    Room { what: &'static str, need: usize, free: usize },
}

/// A layer a live face showed without (the budget), named for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub out_t: i64,
    /// `stack`, `transition` or `opacity`.
    pub what: &'static str,
    pub need: usize,
    pub free: usize,
}

/// What a render did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub frames: u64,
    pub pcm_frames: u64,
    /// Decoder opens at a keyframe, video and audio.
    pub seeks: u64,
    /// Pictures decoded and not shown.
    pub runup_frames: u64,
    pub width: u32,
    pub height: u32,
    pub rate: u32,
    pub channels: u16,
    /// The step at which the sink's stop ended the render.
    pub stopped: Option<i64>,
    /// Steps a clock found late: their runs advanced, nothing converted or shown.
    pub dropped: u64,
}

/// The face's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    /// The project's audio rate (`None`: the first scheduled audio source's).
    pub rate: Option<u32>,
    /// Decode attached proxies (a preview; never an export).
    pub proxy: bool,
}

/// What [`Renderer::video`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Video {
    Shown(i64),
    /// Skipped: the sink did not want it.
    Skipped(i64),
    NotDue,
    End,
}

/// One render of output ticks `range`: the schedule walked step by step, the runs it holds.
pub struct Renderer<V: VideoRun> {
    tl: Timeline,
    steps: Vec<Step>,
    next: usize,
    pub(crate) runs: video::Runs<V>,
    budget: Budget,
    report: Report,
    refusals: Vec<Refusal>,
    audio: Option<(u32, u16)>,
    proxy: bool,
    black: Vec<u8>,
}

impl<V: VideoRun> Renderer<V> {
    /// The playing view of `tl` over `range`, scheduled against `idx` (the source, or a face's rated view of it), sized
    /// (the first scheduled video reel, a sequence's first file, else the title rule) and its sound format found.
    pub fn new<S: Source<V = V>>(tl: &Timeline, range: Range<i64>, src: &S, idx: &dyn SourceIndex, budget: Budget, opt: Options) -> Result<Renderer<V>, Error> {
        let tl = tl.playing().into_owned();
        let steps = schedule::schedule(&tl, range, idx).map_err(Error::Schedule)?;
        let mut report = Report::default();
        let audio = format_walk(&tl, &steps, src, &mut report, opt.rate)?;
        if report.width == 0 {
            let size = crate::view::title_size(&tl, &steps, |id| {
                let f = src.facts(&tl, id)?;
                if let Some(q) = f.seq {
                    return Some((q.w, q.h));
                }
                f.video.filter(|v| v.w > 0 && v.h > 0).map(|v| (v.w, v.h))
            });
            if let Some((w, h)) = size {
                (report.width, report.height) = (w, h);
            }
        }
        if let Some((rate, ch)) = audio {
            (report.rate, report.channels) = (rate, ch);
        }
        let black = [0u8, 0, 0, 255].repeat(report.width as usize * report.height as usize);
        Ok(Renderer { tl, steps, next: 0, runs: video::Runs::default(), budget, report, refusals: Vec::new(), audio, proxy: opt.proxy, black })
    }

    /// The programme raster.
    pub fn size(&self) -> (u32, u32) {
        (self.report.width, self.report.height)
    }
    /// The one PCM stream's `(rate, channels)`; `None`: no audio track in the range (a face clocks by the wall).
    pub fn format(&self) -> Option<(u32, u16)> {
        self.audio
    }
    pub fn report(&self) -> &Report {
        &self.report
    }
    pub fn refusals(&self) -> &[Refusal] {
        &self.refusals
    }
    /// The playing view rendered.
    pub fn timeline(&self) -> &Timeline {
        &self.tl
    }
    /// Every scheduled step (video and audio, the schedule's order).
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The next video step under clock `now` (timeline ticks; `None` offline: the next step, never dropped). With a
    /// clock: the NEWEST step with `out_t <= now` is shown and every earlier unshown step is DROPPED (its runs advance,
    /// nothing is converted, mixed or presented; counted in [`Report::dropped`]); no step due is [`Video::NotDue`].
    pub fn video<S: Source<V = V>>(&mut self, src: &mut S, now: Option<i64>, sink: &mut dyn FrameSink) -> Result<Video, Error> {
        let idx: Vec<usize> = (self.next..self.steps.len()).filter(|&i| self.steps[i].kind == Kind::Video).collect();
        let Some(&first) = idx.first() else {
            self.next = self.steps.len();
            return Ok(Video::End);
        };
        let pick = match now {
            None => first,
            Some(t) => match idx.iter().copied().take_while(|&i| self.steps[i].out_t <= t).last() {
                Some(i) => i,
                None => return Ok(Video::NotDue),
            },
        };
        for &i in idx.iter().take_while(|&&i| i < pick) {
            let s = self.steps[i];
            self.step(src, &s, false, true)?;
            self.report.dropped += 1;
        }
        self.next = pick + 1;
        let s = self.steps[pick];
        if !sink.wanted(s.out_t) {
            return Ok(Video::Skipped(s.out_t));
        }
        let (fw, fh, rgba) = self.step(src, &s, true, now.is_some())?.expect("shown");
        sink.present(s.out_t, fw, fh, &rgba);
        self.report.frames += 1;
        Ok(Video::Shown(s.out_t))
    }

    /// One video step: the runs moved by timeline_core's handoff, the step's own picture and its mix; `show` false
    /// pulls the runs only (a dropped step). `live`: a budget drop is a named refusal, else (offline) `Error::Room`.
    fn step<S: Source<V = V>>(&mut self, src: &mut S, s: &Step, show: bool, live: bool) -> Result<Option<(u32, u32, Vec<u8>)>, Error> {
        let (w, h) = self.size();
        if w == 0 {
            return Err(Error::NoSize);
        }
        let mut cx = video::Cx { tl: &self.tl, w, h, tol: self.tl.tb.to_ns(1) / 2, proxy: self.proxy, report: &mut self.report, budget: &mut self.budget, refusals: &mut self.refusals, live, out_t: s.out_t };
        self.runs.hand(s);
        let own = match s.src {
            None => None,
            Some(id) => Some(video::own(&mut cx, &mut self.runs, src, s, id, show)?),
        };
        if !show {
            if s.vmix.is_some() {
                video::mixed(&mut cx, &mut self.runs, src, s, &[], false)?;
            }
            return Ok(None);
        }
        Ok(Some(match (own, s.vmix) {
            (None, None) => (w, h, self.black.clone()),
            (None, Some(_)) => (w, h, video::mixed(&mut cx, &mut self.runs, src, s, &self.black, true)?),
            (Some((fw, fh, b)), _) => (fw, fh, video::mixed(&mut cx, &mut self.runs, src, s, &b, true)?),
        }))
    }

    /// Offline: every step in the schedule's order, no clock, no drop (the export's road; a budget drop is `Error::Room`).
    /// The sink's stop ends it before the step (`Report::stopped`). Audio steps are the sound road's.
    pub fn render_video_all<S: Source<V = V>>(&mut self, src: &mut S, sink: &mut dyn FrameSink) -> Result<(), Error> {
        while self.next < self.steps.len() {
            let s = self.steps[self.next];
            if sink.stop() {
                self.report.stopped = Some(s.out_t);
                return Ok(());
            }
            self.next += 1;
            if s.kind != Kind::Video || !sink.wanted(s.out_t) {
                continue;
            }
            let (fw, fh, rgba) = self.step(src, &s, true, false)?.expect("shown");
            sink.present(s.out_t, fw, fh, &rgba);
            self.report.frames += 1;
        }
        Ok(())
    }
}

/// The programme's size (the first scheduled video reel's track, else a sequence's first file) and the sound format
/// (the first scheduled audio reel's, its rate replaced by `rate`); a title sizes no frame.
fn format_walk<S: Source>(tl: &Timeline, steps: &[Step], src: &S, r: &mut Report, rate: Option<u32>) -> Result<Option<(u32, u16)>, Error> {
    let mut afmt: Option<(u32, u16)> = None;
    for s in steps {
        let Some(id) = s.src.or(s.vmix.and_then(|m| m.src)) else { continue };
        if tl.source(id).is_some_and(|x| x.title.is_some()) {
            continue;
        }
        let f = src.facts(tl, id).ok_or(Error::NoSource(id))?;
        if let Some(q) = f.seq {
            if s.kind == Kind::Video && r.width == 0 {
                (r.width, r.height) = (q.w, q.h);
            }
            continue;
        }
        match s.kind {
            Kind::Video if r.width == 0 => {
                if let Some(v) = f.video {
                    (r.width, r.height) = (v.w, v.h);
                }
            }
            Kind::Audio if afmt.is_none() => {
                if let Some(a) = f.audio {
                    afmt = Some((a.rate, a.channels.max(1)));
                }
            }
            _ => {}
        }
    }
    if let Some(hz) = rate.filter(|&hz| hz > 0) {
        afmt = afmt.map(|(_, ch)| (hz, ch));
    }
    Ok(afmt)
}
