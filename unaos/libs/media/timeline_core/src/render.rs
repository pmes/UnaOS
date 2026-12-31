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
mod guard;
#[cfg(test)]
mod growtests;
#[cfg(test)]
mod windowtests;
#[cfg(test)]
mod livecadtests;
#[cfg(test)]
mod lies;
mod seq;
mod sound;
#[cfg(test)]
mod tests;
mod video;

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::schedule::{self, ScheduleError, Step};
pub use crate::schedule::{Cadence, CadenceRefusal}; // SOURCECADENCE (SR1417): the caller names the cadence through `Options`
use crate::{Kind, SourceId, SourceIndex, Timeline};

pub use budget::Budget;
pub use guard::{MAX_RASTER_SIDE, MAX_SOURCE_SIDE};
pub use video::AREA_LIVE_MAX_PIXELS; // RESAMPLE-AREA (SR1412): the fit's live rule
pub use sound::{played_src, samples, CHUNK};
pub use sound::to_i16; // STRIAEXPORT (SR1376): the ONE f32 -> i16 rule, public (the ring-3 self-test and the host's `pcm16` read it)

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
    /// RENDER-PASSTHROUGH (LEDGER SR1465): a picture that converts into a buffer of its OWN hands that buffer over (its
    /// exact `w * h * 4` RGBA, freshly made by the conversion), sparing the renderer's zeroed buffer and the copy into it.
    /// Asked only after the budget and the allocator gave room for that size (RENDERGUARD); its length is checked (a short
    /// or long one is refused by name, `Error::Count`); `None` (the default): `rgba_into`. Every byte is the conversion's
    /// own: a buffer the host reuses must be rewritten whole, never carry a previous picture's bytes.
    fn rgba_owned(&self) -> Option<alloc::vec::Vec<u8>> {
        None
    }
    /// SR10876: the source's own picture here was lost, and this is the last good one again (or black, where none was).
    fn lost(&self) -> bool {
        false
    }
    /// STRIAEXPORT (SR1365): the picture as 8-bit 4:2:0 planes with its colour, when it is one; `None` (default): RGBA only.
    fn planes(&self) -> Option<Planes<'_>> {
        None
    }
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
    /// SR11083: the run was opened inside an intra refresh, so pictures before its first could not be shown. None of them is lost.
    fn led_in(&self) -> bool {
        false
    }
}

/// One audio decode run, opened at a keyframe: blocks in order, forward only.
pub trait AudioRun {
    /// The decoder's own rate.
    fn rate(&self) -> u32;
    /// The run's stream origin (source time 0 on its own clock).
    fn origin_ns(&self) -> i64;
    /// STRIA-CHANNEL-MAP (LEDGER SR1393): the channel count this run delivers (the decoder's own, which may differ from the
    /// project's and from the container's: an HE-AAC v2 reel the container calls mono decodes stereo). The mix maps it.
    fn channels(&self) -> u16;
    /// The next decoded frames, interleaved at the decoder's rate and the RUN's own channels, into `out` (at most its
    /// length): `(pts_ns of the first frame, frames)`; `pts` `None` continues the previous frames with no gap (a block cut
    /// to fit `out`); a pts past the buffered end is a hole (silence). `Ok(None)` at the stream's end.
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, Error>;
    /// The run plays a silent stand-in (no decoder, or a refused one).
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
    type A: AudioRun;
    /// Source `src`'s facts on `tl` (`None`: no such source).
    fn facts(&self, tl: &Timeline, src: SourceId) -> Option<Facts>;
    /// A video run of `src` from the keyframe `key_ns` (ns from source time 0); `proxy`: its attached proxy when it has one.
    fn open_video(&mut self, src: SourceId, key_ns: i64, proxy: bool) -> Result<Self::V, Error>;
    /// An audio run of `src` from the keyframe `key_ns`, delivering `channels`; `Err(Error::Format)` names a reel of
    /// another channel count (the host's refusal; owed STRIA-CHANNEL-MAP).
    fn open_audio(&mut self, src: SourceId, key_ns: i64, channels: u16) -> Result<Self::A, Error>;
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
    /// LIVEGROW (LEDGER SR1431): whether `src` is still growing ([`Growth`]); read ONCE per `video` / `sound` / `grow`
    /// call and used for the whole call. Default `Fixed`: today's behaviour, byte for byte. Contract: Growing -> Ended
    /// only (Ended or Fixed then Growing is refused by name); the face retries a `Waiting` render only after it called
    /// [`Renderer::grow`] or the answer changed; giving up on a source that never grows is the face's decision (no clock,
    /// no timeout in the core). A track that ends early waits while `Growing`, then resolves by today's rule once `Ended`.
    fn growth(&self, _src: SourceId) -> Growth {
        Growth::Fixed
    }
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
    /// STRIAEXPORT (SR1365): true: a step with no mix is offered as planes first ([`FrameSink::present_planes`]).
    fn takes_planes(&self) -> bool {
        false
    }
    /// STRIAEXPORT (SR1365): the step's own picture `p`, untouched at the raster; true: taken (no RGBA is made), false: its RGBA follows.
    /// RENDER-SIZE-FOLLOW (LEDGER SR1464): planes may arrive at a NEW size after an `Event::Size { adopted: true }` (a lone
    /// clip whose reel fit is Adopt, with no caller raster): a sink that cannot take a size change returns false for it
    /// (its RGBA follows, at the size it then reads) rather than misread the planes.
    fn present_planes(&mut self, _out_t: i64, _p: &Planes) -> bool {
        false
    }
}

/// Where the one mixed PCM16 stream goes.
pub trait PcmSink {
    /// Frames `at..` of the stream (interleaved): returns the frames taken (0: full, the rest is offered again).
    fn write(&mut self, at: u64, pcm: &[i16]) -> usize;
    /// True: the sink wants each audio track's own sum beside the stream ([`PcmSink::track`]).
    fn taps(&self) -> bool {
        false
    }
    /// Track `track`'s own sum of the frames written at `at` (the same terms, clamped once).
    fn track(&mut self, _at: u64, _track: usize, _pcm: &[i16]) {}
    /// RENDER-PCM-FLOAT (LEDGER SR1466): true: the live [`Renderer::sound`] hands this sink the mix BEFORE the one
    /// quantisation, through [`PcmSink::write_float`] ONLY (every chunk made while it is true is float, written only as
    /// float; never both, never interleaved; no taps on that road). The offline `render_all` road stays i16 (the export's).
    fn takes_float(&self) -> bool {
        false
    }
    /// RENDER-PCM-FLOAT (SR1466): frames `at..` of the float mix (interleaved, full scale 1.0, unclamped): the frames taken.
    fn write_float(&mut self, _at: u64, _pcm: &[f32]) -> usize {
        0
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
    /// The caller's budget cannot hold `what` (`need` bytes, `free` left; `free` 0 with a budget that held it: the
    /// allocator refused).
    Room { what: &'static str, need: usize, free: usize },
    /// RENDERGUARD (LEDGER SR1400): `src`'s picture (`None`: the caller's raster) is `w x h`, a side 0 or above `max`
    /// ([`MAX_SOURCE_SIDE`] for what a source states, [`MAX_RASTER_SIDE`] for what the renderer makes).
    Size { src: Option<SourceId>, w: u32, h: u32, max: u32 },
    /// RENDERGUARD (SR1400): `src` handed `what` (`audio read`, `title card`, `sequence file`, `planes`) claiming `said`
    /// where its buffer holds `room`: refused, never indexed.
    Count { src: SourceId, what: &'static str, said: usize, room: usize },
    /// LIVEGROW (LEDGER SR1431): `src` grows ([`Growth`]) and `what` cannot be done: `an export needs the source's end`
    /// (an offline render), `growth went back` (Ended or Fixed then Growing), `kept pitch` (a kept-pitch layer cannot
    /// pause), or a refused [`Renderer::grow`] (`not growing`, `no live clip`, `no duration`, `the duration shrank`,
    /// `the format changed`, `the steps cap`). [`NOT_YET`] is internal: `video` / `sound` answer it as `Waiting`.
    Growing { src: SourceId, what: &'static str },
}

/// LIVEGROW (LEDGER SR1431): how a source grows. A source that never says (the default `Fixed`) is today's, byte for byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Growth {
    /// Complete: a run's `Ok(None)` is its end.
    #[default]
    Fixed,
    /// More may arrive: a run's `Ok(None)` (a pull, a read) or a `keyframe_ns` of `None` means NOT YET. A run that said
    /// it MUST continue in order on its next pull / read once the source has grown (the face re-positions its decoder).
    Growing,
    /// No more will come (end of stream): `Ok(None)` is the end, as `Fixed`. Growing -> Ended at any moment; never back.
    Ended,
}

/// LIVEGROW (SR1431): the internal "not yet" (`Error::Growing { what: NOT_YET }`), answered as `Video::Waiting` /
/// `Sound::Waiting` by the calls a face makes; it never leaves them. CODECSIZE (SR10639): a `Fixed` source whose pictures are
/// decoded elsewhere answers it too, from `pull` or `seq_read` (never offline: there it waits itself).
pub const NOT_YET: &str = "not yet";

pub(crate) fn not_yet(src: SourceId) -> Error {
    Error::Growing { src, what: NOT_YET }
}

fn is_not_yet(e: &Error) -> bool {
    matches!(e, Error::Growing { what, .. } if *what == NOT_YET)
}

/// LIVEGROW (SR1431): a seek the schedule could not resolve because its keyframe was not buffered yet: resolved at play
/// time (the run asks `keyframe_ns` then, and waits while it is still not buffered). No real key is `i64::MIN`.
pub(crate) const PENDING_KEY: i64 = i64::MIN;

/// LIVEGROW (SR1431): the index the schedule reads while sources grow: a growing source's unknown keyframe is
/// [`PENDING_KEY`] (not the schedule's `NoKeyframe`); every other answer is `idx`'s own, so a fixed source's schedule is
/// today's byte for byte.
struct Lenient<'a> {
    idx: &'a dyn SourceIndex,
    growing: &'a [SourceId],
}

impl SourceIndex for Lenient<'_> {
    fn duration(&self, src: SourceId) -> Option<i64> {
        self.idx.duration(src)
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        self.idx.keyframe_ns(src, kind, t_ns).or(self.growing.contains(&src).then_some(PENDING_KEY))
    }
    fn picture_times(&self, src: SourceId, from_ns: i64, to_ns: i64) -> Option<Vec<i64>> {
        self.idx.picture_times(src, from_ns, to_ns) // LONGPLAY (SR1448): forwarded (the default answered None: a growing source lost its cadence)
    }
    fn buffered(&self, src: SourceId, at_ns: i64) -> Option<i64> {
        self.idx.buffered(src, at_ns) // LIVEGROW-CADENCE (SR1480): forwarded
    }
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
    /// Reels whose audio played a silent stand-in, each counted once.
    pub stand_in_audio: u32,
    /// Steps a clock found late: their runs advanced, nothing converted or shown.
    pub dropped: u64,
    /// SR10876: pictures of a source a step used that stand for lost ones ([`Picture::lost`]): what an export must tell of.
    pub lost_pictures: u64,
    /// SR11083: pictures shown before their time, in the place of ones that could not be shown because the clip starts inside an intra refresh
    /// ([`VideoRun::led_in`]). Nothing in the film is damaged there, so they are not in `lost_pictures`.
    pub lead_in_pictures: u64,
}

/// The face's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    /// The project's audio rate (`None`: the first scheduled audio source's).
    pub rate: Option<u32>,
    /// Decode attached proxies (a preview; never an export).
    pub proxy: bool,
    /// STRIARENDER C5 (LEDGER SR1385): the caller's raster `(w, h)`: every frame is fitted into it by its reel's policy
    /// (Adopt as Letterbox), and the mixes, stack, crop, titles and sequences happen at it; the runs hold their pictures
    /// fitted into it. `None`: the programme raster is the first scheduled reel's size (byte-identical to before C5).
    pub raster: Option<(u32, u32)>,
    /// STRIA-CHANNEL-MAP (LEDGER SR1393): the person's project channel count (1 or 2; any other value is taken as 2);
    /// `None`: the range's reels' own count when they all agree, else the widest capped at stereo. A reel of another count
    /// is mapped into it (mono on both sides, stereo folded, 5.1 downmixed by ITU-R BS.775), else refused by name.
    pub channels: Option<u16>,
    /// SOURCECADENCE (LEDGER SR1417): where the video steps fall: the output grid (the default, byte-identical to before), or
    /// the source's own picture times (a file player's one-clip timeline; `schedule::schedule_cadence`'s rule and scope).
    pub cadence: Cadence,
    /// SR1417: the most steps a source-cadence range may hold (`None`: [`schedule::MAX_SOURCE_STEPS`]); more is refused naming
    /// both figures. A long INDEXED file is meant to be stepped by window (owed SOURCECADENCE-WINDOWED), not raised here.
    pub max_source_steps: Option<usize>,
    /// LONGPLAY (LEDGER SR1448): the schedule built by WINDOW: `Some(w)`, `w` ticks at a time ahead of what is played (the
    /// first window at `new`, the next when `video`, `sound` or `render_all` reaches the end of what is built); `None`: the
    /// whole range at `new` (today's, byte for byte). The steps and runs are the whole build's either way (one walk:
    /// `schedule::Walk`). With a window, `new`'s `idx` must be the same view as the source's own [`SourceIndex`] (the
    /// extension reads the source), a schedule refusal past the first window surfaces at the call that reaches it, and
    /// [`Renderer::next_step`] walks only what is built (a face that drives `next_step` keeps `None`: owed
    /// LONGPLAY-HOSTSTEP).
    pub window: Option<i64>,
    /// LIVEGROW-TRIM (LEDGER SR1450): drop what was played more than `k` ticks behind what plays next (`Some(k)`): a played
    /// video step ending that far behind the next step, a handed audio header, a run behind both of its consumers
    /// (`sound`'s current run and the last one `next_step` / `render_all` handed) and ending that far behind the current one;
    /// memory then stays flat over a long session. Indexes stay absolute: `audio_run` / `run_pcm` of a trimmed run answer
    /// `None`, `steps()` is what is held. `None`: nothing is dropped (today).
    pub keep_back: Option<i64>,
}

/// What [`Renderer::video`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Video {
    Shown(i64),
    /// Skipped: the sink did not want it.
    Skipped(i64),
    NotDue,
    End,
    /// LIVEGROW (LEDGER SR1431): step `at` waits for a growing source: nothing was presented; the same call continues
    /// from it once the source has grown (the face's clock holds meanwhile).
    Waiting { at: i64 },
}

/// One render of output ticks `range`: the schedule walked step by step, the runs it holds.
pub struct Renderer<S: Source> {
    tl: Timeline,
    steps: Vec<Step>,
    next: usize,
    pub(crate) runs: video::Runs<S::V>,
    sound: SoundState<S::A>,
    budget: Budget,
    report: Report,
    refusals: Vec<Refusal>,
    audio: Option<(u32, u16)>,
    proxy: bool,
    black: Vec<u8>,
    /// STRIARENDER C5: a caller's raster is in force; runs fit each picture at pull (`fit_pull`).
    fixed: bool,
    fit_pull: bool,
    /// LIVEGROW (SR1431): every source's last answer (C2: never back to Growing), this call's growing ones, the range, the
    /// live clips ([`Renderer::grow`]). A step retried after a wait is handed again: the handoff converges (a run already
    /// in its slot does not move), so nothing reopens.
    growth: Vec<(SourceId, Growth)>,
    growing: Vec<SourceId>,
    range: Range<i64>,
    live: Vec<Live>,
    /// LONGPLAY (SR1448): the schedule's walk, the window (`None`: built whole at `new`), the tick the next window starts
    /// at, a grow's seam (the first run there may continue the last), and the source-cadence total once counted.
    walk: schedule::Walk,
    window: Option<i64>,
    /// LIVEGROW-TRIM (SR1450): the keep-back (`None`: no trim).
    keep_back: Option<i64>,
    horizon: i64,
    /// SR1480: the grow edges whose run is not yet emitted (a run starting there may continue the last one).
    seams: Vec<i64>,
    total: Option<u64>,
}

/// LIVEGROW (LEDGER SR1432): a LIVE clip, declared at `Renderer::new`: its source answered `Growing` there, it is the last
/// on its track, at 1x, forward, with no fade out, and it runs to the source's duration (`dur`, whole ticks). Only these
/// grow; an ordinary clip of the same geometry on a `Fixed` source is not live.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Live {
    track: usize,
    src: SourceId,
    dur: i64,
    video: Option<(u32, u32)>,
    audio: Option<(u32, u16)>,
}

impl<S: Source> Renderer<S> {
    /// The playing view of `tl` over `range`, scheduled against `idx` (the source, or a face's rated view of it), sized
    /// (the first scheduled video reel, a sequence's first file, else the title rule) and its sound format found.
    pub fn new(tl: &Timeline, range: Range<i64>, src: &S, idx: &dyn SourceIndex, budget: Budget, opt: Options) -> Result<Renderer<S>, Error> {
        let tl = tl.playing().into_owned();
        let grown: Vec<SourceId> = tl.sources.iter().filter(|x| src.growth(x.id) == Growth::Growing).map(|x| x.id).collect();
        let lenient = Lenient { idx, growing: &grown }; // LIVEGROW (SR1431): a growing source's keyframe may be pending
        let idx: &dyn SourceIndex = if grown.is_empty() { idx } else { &lenient };
        // LONGPLAY (SR1448): ONE walk: the whole range now (`window` None: schedule_cadence's and audio_runs' own output), or
        // its first window
        let max = opt.max_source_steps.unwrap_or(schedule::MAX_SOURCE_STEPS);
        let fetch = opt.window.map(|w| tl.tb.to_ns(w.max(1)).max(1));
        let mut walk = schedule::Walk::new(&tl, range.clone(), idx, opt.cadence, max, fetch).map_err(Error::Schedule)?;
        let horizon = match opt.window {
            None => range.end,
            Some(w) => range.start.saturating_add(w.max(1)).min(range.end),
        };
        walk.set_growing(&grown); // LIVEGROW-CADENCE (SR1480): a growing source's frontier bounds the fetch
        let (steps, audio_runs) = walk.advance(&tl, idx, horizon).map_err(Error::Schedule)?;
        #[cfg(any(test, feature = "oracle"))]
        if opt.window.is_none() && grown.is_empty() { // SR1480: a growing source's whole build stops at its park
            assert_eq!(audio_runs, schedule::audio_runs(&tl, range.clone(), idx).map_err(Error::Schedule)?, "LONGPLAY: the walk's runs are audio_runs'");
        }
        // the raster, the sound format, RENDERGUARD's admit and the title rule read the whole range: under a window, its
        // summary (the first step of every distinct reel combination, in order; schedule::summary)
        let summary = match opt.window {
            None => None,
            Some(_) => Some(schedule::summary(&tl, range.clone(), idx, opt.cadence).map_err(Error::Schedule)?),
        };
        let (fsteps, fruns): (&[Step], &[schedule::AudioRun]) = match &summary {
            Some((s, r)) => (s, r),
            None => (&steps, &audio_runs),
        };
        let mut report = Report::default();
        let audio = format_walk(&tl, fsteps, fruns, src, &mut report, opt.rate, opt.channels)?;
        admit(&tl, fsteps, src)?; // RENDERGUARD (SR1400): every scheduled reel's stated size, before any buffer
        if report.width == 0 {
            let size = crate::view::title_size(&tl, fsteps, |id| {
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
        let fixed = opt.raster.is_some(); // STRIARENDER C5 (SR1385): the caller's raster; RENDERGUARD (SR1400): `None` is the only "none"
        if let Some((w, h)) = opt.raster {
            let d = guard::Dims::raster(None, w, h)?; // a zero side or above MAX_RASTER_SIDE: refused by name
            (report.width, report.height) = (d.w, d.h);
        } else if report.width > 0 || report.height > 0 {
            // RENDERGUARD (SR1400): a reel's own size as the raster, fitted into MAX_RASTER_SIDE (a panorama opens); one
            // zero side is refused
            let (w, h) = guard::raster_of_reel(report.width, report.height);
            let d = guard::Dims::raster(None, w, h)?;
            (report.width, report.height) = (d.w, d.h);
        }
        // the raster is checked: w * h <= 2^28 (guard.rs's bound)
        let black = Vec::new(); // RENDER-BLACK-LAZY (LEDGER SR1482): built at the first shown step with no source of its own
        let sound = SoundState::new(audio_runs, tl.tracks.len());
        let growth: Vec<(SourceId, Growth)> = tl.sources.iter().map(|x| (x.id, src.growth(x.id))).collect();
        let live = live_clips(&tl, src, idx, &growth);
        let growing = growth.iter().filter(|g| g.1 == Growth::Growing).map(|g| g.0).collect();
        let videos = steps.iter().filter(|s| s.kind == Kind::Video).count() as u64;
        walk.set_made(videos);
        let total = opt.window.is_none().then_some(videos); // LONGPLAY (SR1448): the whole build's count, today's
        Ok(Renderer { tl, steps, next: 0, runs: video::Runs::default(), sound, budget, report, refusals: Vec::new(), audio, proxy: opt.proxy, black, fixed, fit_pull: true, growth, growing, range, live, walk, window: opt.window, keep_back: opt.keep_back, horizon, seams: Vec::new(), total })
    }

    /// LIVEGROW (SR1431): read every source's growth ONCE for this call (C2): Growing after Ended or Fixed is refused by
    /// name; the growing set is this call's.
    fn snapshot(&mut self, src: &S) -> Result<(), Error> {
        for (id, prev) in self.growth.iter_mut() {
            let g = src.growth(*id);
            if g == Growth::Growing && *prev != Growth::Growing {
                return Err(Error::Growing { src: *id, what: "growth went back" });
            }
            *prev = g;
        }
        self.growing = self.growth.iter().filter(|g| g.1 == Growth::Growing).map(|g| g.0).collect();
        Ok(())
    }

    /// LIVEGROW (SR1431): an offline call (an export needs an end): refused while any source grows.
    fn offline(&mut self, src: &S) -> Result<(), Error> {
        self.snapshot(src)?;
        match self.growing.first() {
            Some(&id) => Err(Error::Growing { src: id, what: "an export needs the source's end" }),
            None => Ok(()),
        }
    }

    /// LIVEGROW (SR1431): a live clip's source still grows: the range's end is not the end.
    fn open_ended(&self) -> bool {
        self.live.iter().any(|l| self.growing.contains(&l.src))
    }

    /// LIVEGROW-TRIM (LEDGER SR1450): drop what was played more than `keep_back` behind what plays next (see
    /// `Options::keep_back`); the walk's cap then counts the steps held. Called by `video`, `sound` and each extension.
    fn trim(&mut self) {
        let Some(kb) = self.keep_back else { return };
        let kb = kb.max(0);
        let play = self.steps.get(self.next).map_or(self.range.end, |s| s.out_t);
        let lim = play.saturating_sub(kb);
        let prov = self.walk.provisional(); // SR1480 (C1): the provisional step is never dropped
        let k = self.steps[..self.next].iter().take_while(|s| s.kind == Kind::Audio || (s.out_t.saturating_add(s.len) <= lim && Some(s.out_t) != prov)).count();
        if k > 0 {
            let videos = self.steps[..k].iter().filter(|s| s.kind == Kind::Video).count() as u64;
            self.steps.drain(..k);
            self.next -= k;
            self.walk.forget(videos);
        }
        let (ri, handed) = (self.sound.ri, self.sound.steps);
        // behind both consumers: `sound`'s run and the runs `render_all` handed (`next_step` / `frame` / `run_pcm` call no
        // trim: a face that drives them is never trimmed under, C6)
        let cut = match (ri, handed) {
            (ri, 0) => ri,
            (0, h) => h,
            (ri, h) => ri.min(h),
        };
        let Some(splay) = self.sound.run(cut).map(|r| r.out_t) else { return };
        let lim = splay.saturating_sub(kb);
        let j = self.sound.runs.iter().take(cut - self.sound.base).take_while(|r| r.out_t.saturating_add(r.len) <= lim).count();
        if j > 0 {
            self.sound.runs.drain(..j);
            self.sound.base += j;
        }
    }

    /// LONGPLAY (SR1448): build the next window of the schedule (the source is the index, LIVEGROW's lenient view while
    /// sources grow). False: nothing is left to build (or the range was built whole at `new`).
    fn extend(&mut self, src: &S) -> Result<bool, Error> {
        // LIVEGROW-CADENCE (SR1480): a parked walk (a growing source's frontier) is retried even when built whole at new
        let parked = self.walk.park().is_some();
        let w = match self.window {
            Some(w) => w,
            None if parked => 0,
            None => return Ok(false),
        };
        self.trim(); // LIVEGROW-TRIM (SR1450): before building more
        if self.walk.done() {
            return Ok(false);
        }
        // parked, the horizon does not run on (what arrives is built when it is there)
        let to = if parked { self.horizon.max(self.walk.next_at().saturating_add(1)) } else { self.horizon.saturating_add(w.max(1)).max(self.walk.next_at().saturating_add(1)) };
        let lenient = Lenient { idx: src, growing: &self.growing };
        let idx: &dyn SourceIndex = if self.growing.is_empty() { src } else { &lenient };
        self.walk.set_growing(&self.growing);
        let (steps, runs) = self.walk.advance(&self.tl, idx, to).map_err(Error::Schedule)?;
        let fix = self.walk.take_fix();
        let moved = !steps.is_empty() || !runs.is_empty() || fix.is_some() || (!parked && to > self.horizon);
        self.horizon = self.horizon.max(to.min(self.walk.end()));
        self.fix(fix);
        self.splice(steps, runs);
        Ok(moved)
    }

    /// LIVEGROW (SR1432) / LONGPLAY (SR1448), fixed by SR1480: a run that continues the last one merges into it, the last
    /// run AND its held header (the header's length was left stale: the step list then differed from the whole build's).
    fn merge_into_last(&mut self, len: i64) {
        let Some(a) = self.sound.runs.last_mut() else { return };
        a.len += len;
        let (at, n) = (a.out_t, a.len);
        if let Some(h) = self.steps.iter_mut().rev().find(|x| x.kind == Kind::Audio && x.out_t == at) {
            h.len = n;
        }
    }

    /// LIVEGROW-CADENCE (SR1480): the provisional step (`out_t`) gets its final length; nothing is presented again.
    fn fix(&mut self, f: Option<(i64, i64)>) {
        if let Some((out_t, len)) = f {
            if let Some(s) = self.steps.iter_mut().rev().find(|s| s.kind == Kind::Video && s.out_t == out_t) {
                s.len = len;
            }
        }
    }

    /// LIVEGROW-CADENCE (LEDGER SR1480, C1): the out_t of the held step whose length is PROVISIONAL (a growing source's
    /// last buffered picture: shown, its successor not yet known); `None` when every held step is final. `steps()` shows it
    /// with its provisional length; trim never drops it; its fix changes only its length.
    pub fn provisional(&self) -> Option<i64> {
        self.walk.provisional()
    }

    /// LONGPLAY (SR1448): a window's steps and runs on the end of what is held; at a grow's seam the first run merges into
    /// the last when it continues it (`merges`), its header dropped (the k-th audio step stays the k-th run).
    fn splice(&mut self, mut steps: Vec<Step>, mut runs: Vec<schedule::AudioRun>) {
        self.seam_merge(&mut steps, &mut runs);
        self.steps.extend(steps);
        self.sound.runs.extend(runs);
    }

    /// LIVEGROW (SR1432) / SR1448, made whole by SR1480: the first of a batch of runs that starts at a pending grow edge
    /// merges into the last run held when it continues it (its header dropped: the k-th audio step stays the k-th run);
    /// the edge is consumed either way. Every path that emits runs (grow, an extension) goes through here.
    fn seam_merge(&mut self, steps: &mut Vec<Step>, runs: &mut Vec<schedule::AudioRun>) {
        let Some(b) = runs.first() else { return };
        let Some(k) = self.seams.iter().position(|&x| x == b.out_t) else { return };
        self.seams.remove(k);
        if self.sound.runs.last().is_some_and(|a| merges(a, b)) {
            let b = runs.remove(0);
            self.merge_into_last(b.len); // the run and its held header
            if let Some(i) = steps.iter().position(|x| x.kind == Kind::Audio && x.out_t == b.out_t) {
                steps.remove(i);
            }
        }
    }

    /// LONGPLAY (SR1448): the sound needs the next run (none held at `ri`, or run `ri` played out).
    fn sound_needs(&self, ri: usize, rate: u32) -> bool {
        ri >= self.sound.end() || self.sound.j0 >= self.sound.span(&self.tl, ri, rate).1
    }

    /// LONGPLAY (SR1448, C5): the old `video` scan (every remaining video step's index), the test oracle of the new one:
    /// `None` the end, `Some(None)` not due, `Some(Some(i))` the pick.
    #[cfg(test)]
    fn pick_old(&self, now: Option<i64>) -> Option<Option<usize>> {
        let idx: Vec<usize> = (self.next..self.steps.len()).filter(|&i| self.steps[i].kind == Kind::Video).collect();
        let first = *idx.first()?;
        Some(match now {
            None => Some(first),
            Some(t) => idx.iter().copied().take_while(|&i| self.steps[i].out_t <= t).last(),
        })
    }

    /// LONGPLAY (SR1448): the range's video steps, for an export's progress: whole (`window` None), counted at `new`, today's;
    /// on the grid, one a tick when a video track exists (the grid's own rule); under source cadence, counted once by a
    /// walk of its own window by window (nothing held past a window), then remembered.
    pub fn video_total(&mut self, src: &S) -> Result<u64, Error> {
        self.offline(src)?; // SR1480 (C1): an offline count: refused while a source grows (no provisional step is counted)
        let Some(w) = self.window else { return Ok(self.total.unwrap_or(0)) }; // counted at new (the whole build; SR1450: before any trim)
        if self.walk.cadence() == Cadence::Grid {
            let video = self.tl.tracks.iter().any(|t| t.kind == Kind::Video);
            return Ok(if video { (self.range.end - self.range.start).max(0) as u64 } else { 0 });
        }
        if let Some(n) = self.total {
            return Ok(n);
        }
        let fetch = Some(self.tl.tb.to_ns(w.max(1)).max(1));
        let mut walk = schedule::Walk::new(&self.tl, self.range.clone(), src, Cadence::Source, usize::MAX, fetch).map_err(Error::Schedule)?;
        let (mut n, mut to) = (0u64, self.range.start);
        while !walk.done() {
            to = to.saturating_add(w.max(1));
            n += walk.advance(&self.tl, src, to).map_err(Error::Schedule)?.0.iter().filter(|s| s.kind == Kind::Video).count() as u64;
        }
        self.total = Some(n);
        Ok(n)
    }

    /// STRIARENDER C5 (test only): under a caller's raster, hold source pictures and fit at show time (the reference
    /// road the fit-at-pull road is proven equal to).
    #[cfg(test)]
    pub(crate) fn fit_at_show(&mut self) {
        self.fit_pull = false;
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
    pub fn video(&mut self, src: &mut S, now: Option<i64>, sink: &mut dyn FrameSink) -> Result<Video, Error> {
        self.snapshot(src)?; // LIVEGROW (SR1431): growth read once for the call
        self.trim(); // LIVEGROW-TRIM (SR1450)
        // LONGPLAY (SR1448): build until a video step past `now` is held (or the range is built)
        while self.window.is_some() || self.walk.park().is_some() { // SR1480: a parked walk is retried
            let last = self.steps[self.next..].iter().rev().find(|s| s.kind == Kind::Video).map(|s| s.out_t);
            let ahead = match (last, now) {
                (None, _) => false,
                (Some(_), None) => true,
                (Some(l), Some(t)) => l > t,
            };
            if ahead || !self.extend(src)? {
                break;
            }
        }
        // LONGPLAY (SR1448, C5): the first video step from `next`, then on while due: no list of every remaining step
        let first = (self.next..self.steps.len()).find(|&i| self.steps[i].kind == Kind::Video);
        #[cfg(test)]
        let oracle = self.pick_old(now);
        let Some(first) = first else {
            #[cfg(test)]
            assert_eq!(oracle, None, "LONGPLAY C5: the old scan ended too");
            self.next = self.steps.len();
            if let Some(at) = self.walk.park() {
                return Ok(Video::Waiting { at }); // LIVEGROW-CADENCE (SR1480): parked at the frontier (the face maps `at` to its page)
            }
            if self.open_ended() {
                return Ok(Video::Waiting { at: self.range.end }); // LIVEGROW: the range grows with the source
            }
            return Ok(Video::End);
        };
        let pick = match now {
            None => first,
            Some(t) if self.steps[first].out_t > t => {
                #[cfg(test)]
                assert_eq!(oracle, Some(None), "LONGPLAY C5: the old scan was not due either");
                return Ok(Video::NotDue);
            }
            Some(t) => {
                let mut p = first;
                for i in first + 1..self.steps.len() {
                    if self.steps[i].kind != Kind::Video {
                        continue;
                    }
                    if self.steps[i].out_t > t {
                        break;
                    }
                    p = i;
                }
                p
            }
        };
        #[cfg(test)]
        assert_eq!(oracle, Some(Some(pick)), "LONGPLAY C5: the old scan's pick");
        for i in first..pick {
            if self.steps[i].kind != Kind::Video {
                continue;
            }
            let s = self.steps[i];
            // LIVEGROW (SR1431): a dropped step that reaches the buffered end waits there (the drops before it are done)
            if let Err(e) = self.step(src, &s, false, true) {
                self.next = i;
                return if is_not_yet(&e) { Ok(Video::Waiting { at: s.out_t }) } else { Err(e) };
            }
            self.report.dropped += 1;
            self.next = i + 1;
        }
        self.next = pick + 1;
        let s = self.steps[pick];
        if !sink.wanted(s.out_t) {
            return Ok(Video::Skipped(s.out_t));
        }
        let waits = |r: &mut Self, e: Error| -> Result<Video, Error> {
            r.next = pick; // LIVEGROW (SR1431): nothing presented; the same step next call
            if is_not_yet(&e) { Ok(Video::Waiting { at: s.out_t }) } else { Err(e) }
        };
        if sink.takes_planes() {
            match self.plain_step(src, &s, now.is_some(), sink) {
                Ok(true) => {
                    self.report.frames += 1;
                    return Ok(Video::Shown(s.out_t));
                } // STRIAEXPORT (SR1365): the planes road (file tail)
                Ok(false) => {}
                Err(e) => return waits(self, e),
            }
        }
        let (fw, fh, rgba) = match self.step(src, &s, true, now.is_some()) {
            Ok(f) => f.expect("shown"),
            Err(e) => return waits(self, e),
        };
        sink.present(s.out_t, fw, fh, &rgba);
        self.report.frames += 1;
        Ok(Video::Shown(s.out_t))
    }

    /// One video step: the runs moved by timeline_core's handoff, the step's own picture and its mix; `show` false
    /// pulls the runs only (a dropped step). `live`: a budget drop is a named refusal, else (offline) `Error::Room`.
    fn step(&mut self, src: &mut S, s: &Step, show: bool, live: bool) -> Result<Option<(u32, u32, Vec<u8>)>, Error> {
        let (w, h) = self.size();
        if w == 0 {
            return Err(Error::NoSize);
        }
        if show && s.src.is_none() && self.black.is_empty() {
            // RENDER-BLACK-LAZY (LEDGER SR1482): the programme-sized black a gap or a to-black step shows, made when one is
            // first shown (it was made at every new: 8.3 MB at 1080p, most of a seek's cost); the same bytes. The budget
            // never counted it (Budget::free counts the runs' held pictures), made eagerly or now.
            self.black = [0u8, 0, 0, 255].repeat(w as usize * h as usize);
        }
        let mut cx = video::Cx { tl: &self.tl, w, h, tol: self.tl.tb.to_ns(1) / 2, proxy: self.proxy, report: &mut self.report, budget: &mut self.budget, refusals: &mut self.refusals, live, out_t: s.out_t, fixed: self.fixed, fit_pull: self.fit_pull, growing: &self.growing };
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
            (Some((fw, fh, b)), None) => (fw, fh, b), // RENDER-PASSTHROUGH (SR1465, measured): no mix, own's RGBA as made (`mixed` copied it whole)
            (Some((fw, fh, b)), Some(_)) => (fw, fh, video::mixed(&mut cx, &mut self.runs, src, s, &b, true)?),
        }))
    }

    /// Offline: every step in the schedule's order, no clock, no drop (the export's road; a budget drop is `Error::Room`):
    /// a video step to `frames`, an audio step's run to `pcm` whole (`pcm` `None`: the sound is not rendered). The sink's
    /// stop ends it before the step (`Report::stopped`).
    pub fn render_all(&mut self, src: &mut S, frames: &mut dyn FrameSink, mut pcm: Option<&mut dyn PcmSink>) -> Result<(), Error> {
        self.offline(src)?; // LIVEGROW (SR1431): an export needs the source's end
        loop {
            if self.next >= self.steps.len() && !self.extend(src)? {
                break; // LONGPLAY (SR1448): the next window, else the end
            }
            let s = self.steps[self.next];
            if frames.stop() {
                self.report.stopped = Some(s.out_t);
                return Ok(());
            }
            self.next += 1;
            if s.kind == Kind::Audio {
                let ri = self.sound.steps;
                self.sound.steps += 1;
                if let Some(p) = pcm.as_deref_mut() {
                    self.run_whole(src, ri, p)?;
                }
                continue;
            }
            if !frames.wanted(s.out_t) {
                continue;
            }
            if frames.takes_planes() && self.plain_step(src, &s, false, frames)? { self.report.frames += 1; continue; } // STRIAEXPORT (SR1365): the planes road (file tail)
            let (fw, fh, rgba) = self.step(src, &s, true, false)?.expect("shown");
            frames.present(s.out_t, fw, fh, &rgba);
            self.report.frames += 1;
        }
        Ok(())
    }

    /// The face drives the steps itself (Stria's host adapter: its sink's stop and frame-wanted per step, one PCM call
    /// per run): the next step in the schedule's order, an audio step with its run's index; `None` at the end.
    pub fn next_step(&mut self) -> Option<Next> {
        let s = *self.steps.get(self.next)?;
        self.next += 1;
        Some(match s.kind {
            Kind::Audio => {
                self.sound.steps += 1;
                Next::Audio(s, self.sound.steps - 1)
            }
            Kind::Video => Next::Video(s),
        })
    }

    /// Video step `s`'s picture `(w, h, RGBA)`, offline (no drop: a budget drop is `Error::Room`).
    pub fn frame(&mut self, src: &mut S, s: &Step) -> Result<(u32, u32, Vec<u8>), Error> {
        self.offline(src)?; // LIVEGROW (SR1431)
        let f = self.step(src, s, true, false)?.expect("shown");
        self.report.frames += 1;
        Ok(f)
    }

    /// Audio run `ri` of the range (the schedule's `audio_runs`).
    pub fn audio_run(&self, ri: usize) -> Option<&schedule::AudioRun> {
        self.sound.run(ri) // SR1450: None when dropped
    }

    /// Audio run `ri` mixed whole, for a face that drives the steps: `(frames, PCM16, each track's own sum when `taps`)`
    /// (the track sums indexed by track; the face keeps the audio tracks'). `None` frames when the range has no sound.
    pub fn run_pcm(&mut self, src: &mut S, ri: usize, taps: bool) -> Result<Option<(i64, Vec<i16>, Option<Vec<Vec<i16>>>)>, Error> {
        self.offline(src)?; // LIVEGROW (SR1431)
        let Some((rate, ch)) = self.audio else { return Ok(None) };
        if self.sound.run(ri).is_none() {
            return Ok(None); // LIVEGROW-TRIM (SR1450): run `ri` was dropped (or never built)
        }
        let (s0, n) = self.sound.span(&self.tl, ri, rate);
        let mut pcm = Vec::with_capacity(n.max(0) as usize * ch.max(1) as usize);
        let mut sums: Option<Vec<Vec<i64>>> = None;
        let mut j0 = 0;
        while j0 < n {
            let k = (n - j0).min(CHUNK as i64);
            let (out, t) = self.sound_chunk(src, ri, s0, n, j0, k, taps, false)?;
            pcm.extend_from_slice(&out);
            if let Some(t) = t {
                let all = sums.get_or_insert_with(|| t.iter().map(|_| Vec::new()).collect());
                for (a, c) in all.iter_mut().zip(t) {
                    a.extend_from_slice(&c);
                }
            }
            j0 += k;
        }
        self.report.pcm_frames += n.max(0) as u64;
        Ok(Some((n.max(0), pcm, sums.map(|v| v.iter().map(|a| sound::out_i16(a)).collect()))))
    }

    /// Mutable access to the report (a face that drives the steps adds what it rendered itself).
    pub fn report_mut(&mut self) -> &mut Report {
        &mut self.report
    }

    /// Offline: every video step (the sound not rendered).
    pub fn render_video_all(&mut self, src: &mut S, frames: &mut dyn FrameSink) -> Result<(), Error> {
        self.render_all(src, frames, None)
    }

    /// Run `ri` mixed whole into `pcm` (chunk by chunk; a sink that takes less is offered the rest again).
    fn run_whole(&mut self, src: &mut S, ri: usize, pcm: &mut dyn PcmSink) -> Result<(), Error> {
        let Some((rate, ch)) = self.audio else { return Ok(()) };
        let (s0, n) = self.sound.span(&self.tl, ri, rate);
        let mut j0 = 0;
        while j0 < n {
            let k = (n - j0).min(CHUNK as i64);
            let (out, taps) = self.sound_chunk(src, ri, s0, n, j0, k, pcm.taps(), false)?;
            let at = (s0 + j0) as u64;
            if let Some(t) = taps {
                for (ti, acc) in t.iter().enumerate() {
                    if self.tl.tracks.get(ti).is_some_and(|tr| tr.kind == Kind::Audio) {
                        pcm.track(at, ti, &sound::out_i16(acc));
                    }
                }
            }
            let mut off = 0;
            while off < out.len() {
                let took = pcm.write(at + (off / ch.max(1) as usize) as u64, &out[off..]);
                off += took * ch.max(1) as usize;
            }
            j0 += k;
        }
        self.report.pcm_frames += n.max(0) as u64;
        Ok(())
    }

    /// Run `ri`'s frames `j0..j0 + k` (of `n`, the run starting at stream frame `s0`): the stream's PCM16 and, with `taps`,
    /// each track's own sum. `live` bounds a reversed layer's read to the budget (offline it is `Error::Room` past it).
    #[allow(clippy::too_many_arguments)]
    fn sound_chunk(&mut self, src: &mut S, ri: usize, s0: i64, n: i64, j0: i64, k: i64, taps: bool, live: bool) -> Result<(Vec<i16>, Option<Vec<Vec<i64>>>), Error> {
        let (rate, ch) = self.audio.expect("a format");
        let chn = ch.max(1) as usize;
        let free = self.budget.free(self.runs.held());
        let rev_chunk = if free == usize::MAX { usize::MAX } else { free / (chn * 4) };
        let Some(run) = self.sound.run(ri).cloned() else { return Ok((Vec::new(), None)) }; // SR1450: a dropped run is never mixed
        if rev_chunk == 0 && (0..run.layers.len()).any(|li| run.reverse_lo(&self.tl, li).is_some()) {
            let _ = live;
            return Err(Error::Room { what: "reverse sound", need: chn * 4, free });
        }
        let mut t = taps.then(Vec::new);
        let mut m = sound::Mix { tl: &self.tl, rate, ch, seeks: &mut self.report.seeks, rev_chunk, growing: &self.growing, ri, float: self.sound.float && live, out_f: Vec::new() }; // RENDER-PCM-FLOAT (SR1466): the live road only
        let acc = sound::mix_chunk(&mut m, src, &run, &mut self.sound.auds, &mut self.sound.rev, s0, n, j0, k, t.as_mut())?;
        let out_f = core::mem::take(&mut m.out_f);
        for a in self.sound.auds.iter().flatten() {
            if a.stood_in() && !self.sound.stand_in.contains(&a.src) {
                self.sound.stand_in.push(a.src);
            }
        }
        self.report.stand_in_audio = self.sound.stand_in.len() as u32;
        if self.sound.float && live {
            self.sound.pending_f = out_f.iter().map(|&x| x as f32).collect(); // RENDER-PCM-FLOAT (SR1466): the float chunk
            return Ok((Vec::new(), None));
        }
        Ok((sound::out_i16(&acc), t))
    }

    /// Live: write the stream from the next unsent frame as far as `pcm` takes (never skipped or repeated: a sink that
    /// takes 0 leaves the rest pending). [`Sound::Full`] when the sink stopped taking, [`Sound::End`] after the last run.
    pub fn sound(&mut self, src: &mut S, pcm: &mut dyn PcmSink) -> Result<Sound, Error> {
        let Some((rate, ch)) = self.audio else { return Ok(Sound::End) };
        self.snapshot(src)?; // LIVEGROW (SR1431): growth read once for the call
        self.trim(); // LIVEGROW-TRIM (SR1450)
        let chn = ch.max(1) as usize;
        let mut wrote = 0usize;
        loop {
            if self.sound.pending.is_empty() && self.sound.pending_f.is_empty() {
                self.sound.float = pcm.takes_float(); // RENDER-PCM-FLOAT (SR1466): decided per chunk, before it is made
                let ri = self.sound.ri;
                while ri + 1 >= self.sound.end() && self.sound_needs(ri, rate) && self.extend(src)? {} // LONGPLAY (SR1448)
                if ri >= self.sound.end() {
                    return Ok(if wrote > 0 { Sound::Wrote(wrote) } else if self.open_ended() { Sound::Waiting { at: self.sound.at } } else { Sound::End });
                }
                let (s0, n) = self.sound.span(&self.tl, ri, rate);
                if self.sound.j0 >= n {
                    if ri + 1 == self.sound.end() && self.open_ended() {
                        // LIVEGROW (SR1432): the last run of a live render waits to be extended, not passed
                        let at = (s0 + n) as u64;
                        return Ok(if wrote > 0 { Sound::Wrote(wrote) } else { Sound::Waiting { at } });
                    }
                    self.sound.ri += 1;
                    self.sound.j0 = 0;
                    self.report.pcm_frames += n.max(0) as u64;
                    continue;
                }
                let k = (n - self.sound.j0).min(CHUNK as i64);
                let (out, taps) = match self.sound_chunk(src, ri, s0, n, self.sound.j0, k, pcm.taps() && !self.sound.float, true) {
                    Ok(c) => c,
                    // LIVEGROW (SR1431): nothing of the chunk was drained; the same chunk next call
                    Err(e) if is_not_yet(&e) => return Ok(if wrote > 0 { Sound::Wrote(wrote) } else { Sound::Waiting { at: (s0 + self.sound.j0) as u64 } }),
                    Err(e) => return Err(e),
                };
                let at = (s0 + self.sound.j0) as u64;
                if let Some(t) = taps {
                    for (ti, acc) in t.iter().enumerate() {
                        if self.tl.tracks.get(ti).is_some_and(|tr| tr.kind == Kind::Audio) {
                            pcm.track(at, ti, &sound::out_i16(acc));
                        }
                    }
                }
                self.sound.pending = out;
                self.sound.at = at;
                self.sound.j0 += k;
            }
            // RENDER-PCM-FLOAT (SR1466): a float chunk is written only as float, an i16 chunk only as i16
            let took = if self.sound.pending_f.is_empty() {
                pcm.write(self.sound.at, &self.sound.pending).min(self.sound.pending.len() / chn)
            } else {
                pcm.write_float(self.sound.at, &self.sound.pending_f).min(self.sound.pending_f.len() / chn)
            };
            if took == 0 {
                return Ok(if wrote > 0 { Sound::Wrote(wrote) } else { Sound::Full });
            }
            if self.sound.pending_f.is_empty() {
                self.sound.pending.drain(..took * chn);
            } else {
                self.sound.pending_f.drain(..took * chn);
            }
            self.sound.at += took as u64;
            wrote += took;
        }
    }
}

/// A step handed to a face that drives the steps ([`Renderer::next_step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Video(Step),
    /// An audio step and its run's index ([`Renderer::audio_run`]).
    Audio(Step, usize),
}

/// What [`Renderer::sound`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Wrote(usize),
    Full,
    End,
    /// LIVEGROW (LEDGER SR1431): the stream waits at frame `at` for a growing source: nothing was written and no silence
    /// was invented; the face's clock stalls (R2's underrun rule) until it grows.
    Waiting { at: u64 },
}

/// The sound road's state: the runs, their slots (two per track: the layer, a crossfade's under layer), the live cursor.
struct SoundState<A: AudioRun> {
    runs: Vec<schedule::AudioRun>,
    /// LIVEGROW-TRIM (SR1450): the absolute index of `runs[0]` (runs before it dropped).
    base: usize,
    auds: Vec<Option<sound::Aud<A>>>,
    rev: Vec<sound::RevWin>,
    stand_in: Vec<SourceId>,
    /// Offline: audio steps met (the k-th audio step is the k-th run).
    steps: usize,
    /// Live: the run and its next frame, the frames made and not taken, their stream frame.
    ri: usize,
    j0: i64,
    pending: Vec<i16>,
    at: u64,
    /// RENDER-PCM-FLOAT (SR1466): the chunk being made is float (the sink takes float), and its frames not yet taken.
    float: bool,
    pending_f: Vec<f32>,
}

impl<A: AudioRun> SoundState<A> {
    /// LIVEGROW-TRIM (SR1450): run `ri` (absolute), `None` when dropped or not yet built.
    fn run(&self, ri: usize) -> Option<&schedule::AudioRun> {
        ri.checked_sub(self.base).and_then(|k| self.runs.get(k))
    }
    /// LIVEGROW-TRIM (SR1450): one past the last run held (absolute).
    fn end(&self) -> usize {
        self.base + self.runs.len()
    }
    fn new(runs: Vec<schedule::AudioRun>, tracks: usize) -> SoundState<A> {
        SoundState { runs, base: 0, auds: (0..2 * tracks).map(|_| None).collect(), rev: Vec::new(), stand_in: Vec::new(), steps: 0, ri: 0, j0: 0, pending: Vec::new(), at: 0, float: false, pending_f: Vec::new() }
    }
    /// Run `ri`'s first stream frame and its frame count at `rate`.
    fn span(&self, tl: &Timeline, ri: usize, rate: u32) -> (i64, i64) {
        let Some(r) = self.run(ri) else { return (0, 0) }; // SR1450: a dropped run has no span
        let s0 = samples(tl.tb.to_ns(r.out_t), rate);
        (s0, samples(tl.tb.to_ns(r.out_t + r.len), rate) - s0)
    }
}

/// The sound format a render of `steps` gives (the first scheduled audio reel's, its rate replaced by `rate`): the face's
/// export check asks it before any job (Stria's `mix_format`).
pub fn format_of<S: Source>(tl: &Timeline, steps: &[Step], runs: &[schedule::AudioRun], src: &S, rate: Option<u32>, channels: Option<u16>) -> Result<Option<(u32, u16)>, Error> {
    format_walk(tl, steps, runs, src, &mut Report::default(), rate, channels)
}

/// The programme's size (the first scheduled video reel's track, else a sequence's first file) and the sound format
/// (the first scheduled audio reel's, its rate replaced by `rate`); a title sizes no frame.
#[allow(clippy::too_many_arguments)]
fn format_walk<S: Source>(tl: &Timeline, steps: &[Step], runs: &[schedule::AudioRun], src: &S, r: &mut Report, rate: Option<u32>, channels: Option<u16>) -> Result<Option<(u32, u16)>, Error> {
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
    Ok(afmt.map(|(hz, first)| (hz, project_channels(tl, runs, src, first, channels))))
}

/// STRIA-CHANNEL-MAP (LEDGER SR1393): the project's channel count. The person's (`channels`, 1 or 2) when set; else every
/// layer reel of the range's runs (top and under) of ONE count keeps that count (today's rule, any count, byte for byte);
/// else the widest, capped at stereo (the sinks and the AAC encoder are mono or stereo). `first` is today's (the first
/// audio reel's), used when no layer names a reel the source knows.
fn project_channels<S: Source>(tl: &Timeline, runs: &[schedule::AudioRun], src: &S, first: u16, channels: Option<u16>) -> u16 {
    if let Some(c) = channels {
        return if c == 1 { 1 } else { 2 };
    }
    let counts = runs.iter().flat_map(|r| r.layers.iter()).filter_map(|l| src.facts(tl, l.src).and_then(|f| f.audio)).map(|a| a.channels.max(1));
    let (mut lo, mut hi) = (u16::MAX, 0u16);
    for c in counts {
        (lo, hi) = (lo.min(c), hi.max(c));
    }
    match (lo, hi) {
        (u16::MAX, _) => first,
        (lo, hi) if lo == hi => hi,
        (_, hi) => hi.min(2),
    }
}

/// RENDERGUARD (LEDGER SR1400): every reel a scheduled VIDEO step shows (its own, its mix's, its stack layers') states a
/// size each side of which is in `1..=MAX_SOURCE_SIDE`, else `Error::Size` naming it; `(0, 0)` is "the container states
/// none" (the facts' own words) and stays admitted. A title states no size (its card is checked when drawn).
fn admit<S: Source>(tl: &Timeline, steps: &[Step], src: &S) -> Result<(), Error> {
    for s in steps.iter().filter(|s| s.kind == Kind::Video) {
        let layers = s.stack.iter().flatten().filter_map(|m| m.src);
        for id in s.src.into_iter().chain(s.vmix.and_then(|m| m.src)).chain(layers) {
            if tl.source(id).is_some_and(|x| x.title.is_some()) {
                continue;
            }
            let Some(f) = src.facts(tl, id) else { continue };
            let sizes = f.video.map(|v| (v.w, v.h)).into_iter().chain(f.seq.map(|q| (q.w, q.h)));
            for (w, h) in sizes.filter(|&wh| wh != (0, 0)) {
                guard::Dims::source(Some(id), w, h)?;
            }
        }
    }
    Ok(())
}

// ---- LIVEGROW (LEDGER SR1432): a growing source's live clips and `grow` (named tail block) ----
// A live render's clips that run to a growing source's end extend as it grows: the face says "more arrived" with
// [`Renderer::grow`]; only the new tail is scheduled (schedule.rs untouched) and spliced on: what was played is never
// rebuilt. Cost of a long session: one `Step` per video tick (its `size_of`, measured in the tests) and one audio run per
// non-mergeable seam; the cap is the caller's (`max_steps`), past it `grow` refuses by name. Dropping played steps is owed
// (LIVEGROW-TRIM).

/// LIVEGROW (SR1432): the live clips of `tl` (see [`Live`]): declared, not inferred; a `Fixed` source's clip of the same
/// geometry is not live.
fn live_clips<S: Source>(tl: &Timeline, src: &S, idx: &dyn SourceIndex, growth: &[(SourceId, Growth)]) -> Vec<Live> {
    let mut out = Vec::new();
    for (ti, t) in tl.tracks.iter().enumerate() {
        let Some(c) = t.clips.iter().max_by_key(|c| c.at) else { continue };
        let growing = growth.iter().any(|g| g.0 == c.src && g.1 == Growth::Growing);
        let plain = c.rate_q16 == 0x1_0000 && !c.reverse && c.fade_out == 0;
        let Some(dur) = idx.duration(c.src) else { continue };
        if growing && plain && c.src_out == dur {
            let f = src.facts(tl, c.src).unwrap_or_default();
            out.push(Live { track: ti, src: c.src, dur, video: f.video.map(|v| (v.w, v.h)), audio: f.audio.map(|a| (a.rate, a.channels)) });
        }
    }
    out
}

impl<S: Source> Renderer<S> {
    /// LIVEGROW (LEDGER SR1432): the face's "more arrived" for `id`: its live clips (and the range, when it ended with
    /// them) extend to the source's new duration (`idx`, whole ticks); only the new tail is scheduled and spliced on (the
    /// seam's seek cleared when it continues the last step; contiguous flat audio runs merged). `Ok(false)`: nothing grew
    /// (a no-op). Refused by name, the renderer EXACTLY as it was (C3): a source not `Growing` (`not growing`), none of
    /// its clips live (`no live clip`), no duration, a duration that shrank, changed facts (`the format changed`), a tail
    /// RENDERGUARD refuses, or more than `max_steps` steps in all (`the steps cap`: the caller's bound on a long session).
    pub fn grow(&mut self, src: &S, idx: &dyn SourceIndex, id: SourceId, max_steps: usize) -> Result<bool, Error> {
        let Some(prev) = self.growth.iter().find(|x| x.0 == id).map(|x| x.1) else {
            return Err(Error::Growing { src: id, what: "no live clip" }); // not a source of this render
        };
        let g = src.growth(id);
        if g == Growth::Growing && prev != Growth::Growing {
            return Err(Error::Growing { src: id, what: "growth went back" });
        }
        if g != Growth::Growing {
            return Err(Error::Growing { src: id, what: "not growing" });
        }
        let lives: Vec<Live> = self.live.iter().copied().filter(|l| l.src == id).collect();
        let Some(first) = lives.first().copied() else { return Err(Error::Growing { src: id, what: "no live clip" }) };
        let Some(d) = idx.duration(id) else { return Err(Error::Growing { src: id, what: "no duration" }) };
        if d < first.dur {
            return Err(Error::Growing { src: id, what: "the duration shrank" });
        }
        let f = src.facts(&self.tl, id).unwrap_or_default();
        if f.video.map(|v| (v.w, v.h)) != first.video || f.audio.map(|a| (a.rate, a.channels)) != first.audio {
            return Err(Error::Growing { src: id, what: "the format changed" });
        }
        let delta = d - first.dur;
        if delta == 0 {
            return Ok(false);
        }
        // the extended timeline: each live clip of `id` runs `delta` ticks further; the range follows when it ended there
        let mut tl = self.tl.clone();
        if let Some(s) = tl.sources.iter_mut().find(|s| s.id == id) {
            s.duration = s.duration.max(d); // the source's own length grew with it (SR1433: a session declared at its buffered length)
        }
        let mut end = self.range.end;
        for l in &lives {
            let Some(c) = tl.tracks[l.track].clips.iter_mut().max_by_key(|c| c.at) else { continue };
            if c.end() == self.range.end {
                end = end.max(self.range.end + delta);
            }
            c.src_out += delta;
        }
        // LONGPLAY (SR1448): the SAME walk continues past the old end (a clone: a refusal leaves the renderer as it was); the
        // walk carries the video continuation, so a step that continues the last needs no seek (the old seam repair is gone)
        let old_end = self.range.end;
        let mut walk = self.walk.clone();
        walk.regrow(&tl, end);
        walk.set_growing(&self.growing); // LIVEGROW-CADENCE (SR1480): grow under source cadence continues the same walk
        let (mut tail, mut runs) = (Vec::new(), Vec::new());
        let mut fix = None;
        if end > old_end && self.window.is_none() {
            let growing = [id];
            let idx = Lenient { idx, growing: &growing };
            (tail, runs) = walk.advance(&tl, &idx, end).map_err(Error::Schedule)?;
            fix = walk.take_fix();
            admit(&tl, &tail, src)?; // RENDERGUARD (SR1400): the tail's reels pass the same checks as at new
        }
        if self.steps.len() + tail.len() > max_steps {
            return Err(Error::Growing { src: id, what: "the steps cap" });
        }
        // the moved clip end is the one edge a run may continue across: a pending edge, merged when its run is emitted
        if end > old_end {
            self.seams.push(old_end);
        }
        self.seam_merge(&mut tail, &mut runs);
        // commit
        self.tl = tl;
        self.walk = walk;
        self.fix(fix); // SR1480: a provisional step the grown tail completes
        self.steps.extend(tail);
        self.sound.runs.extend(runs);
        self.range.end = end;
        for l in self.live.iter_mut().filter(|l| l.src == id) {
            l.dur = d;
        }
        Ok(true)
    }
}

/// LIVEGROW (SR1432): run `b` continues run `a` sample for sample: contiguous, the same layers continuing their source
/// ticks, flat (no fade, no pan movement).
fn merges(a: &schedule::AudioRun, b: &schedule::AudioRun) -> bool {
    a.out_t + a.len == b.out_t
        && a.layers.len() == b.layers.len()
        && a.layers.iter().zip(b.layers.iter()).all(|(x, y)| {
            let flat = |l: &schedule::Layer| l.env == [schedule::ENV_ONE, schedule::ENV_ONE] && l.pan_cq8 == l.pan_to;
            x.track == y.track && x.src == y.src && x.gain_cdb == y.gain_cdb && x.pan_cq8 == y.pan_cq8 && y.src_t == x.src_t + a.len && flat(x) && flat(y)
        })
}

// ---- STRIAEXPORT (LEDGER SR1365): the planes road an export sink takes (named tail block) ----
// A sink that `takes_planes` is offered a step with no mix through `plain_step`: the step's own picture goes to
// `present_planes` when it is untouched at the raster (no grade, no crop, its size the programme's) and the picture has
// planes; otherwise, or when the sink refuses, the same `reel_rgba` + `cropped` RGBA the ordinary road makes goes to
// `present`. A sink that does not take planes never enters this block.

/// One picture's 8-bit 4:2:0 planes and its colour (the source's), lent for one `present_planes` call.
#[derive(Debug, Clone, Copy)]
pub struct Planes<'a> {
    pub w: u32,
    pub h: u32,
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
    pub y_stride: usize,
    pub uv_stride: usize,
    pub colour: Option<demux_core::colour::Colour>,
}

impl<S: Source> Renderer<S> {
    /// Step `s` through the planes road when it has a source and no mix (false: not such a step, nothing touched).
    fn plain_step(&mut self, src: &mut S, s: &Step, live: bool, sink: &mut dyn FrameSink) -> Result<bool, Error> {
        let Some(id) = s.src.filter(|_| s.vmix.is_none()) else { return Ok(false) };
        let (w, h) = self.size();
        if w == 0 {
            return Err(Error::NoSize);
        }
        let mut cx = video::Cx { tl: &self.tl, w, h, tol: self.tl.tb.to_ns(1) / 2, proxy: self.proxy, report: &mut self.report, budget: &mut self.budget, refusals: &mut self.refusals, live, out_t: s.out_t, fixed: self.fixed, fit_pull: self.fit_pull, growing: &self.growing };
        self.runs.hand(s);
        video::own_planes(&mut cx, &mut self.runs, src, s, id, sink)?;
        Ok(true)
    }
}

/// STRIAEXPORT (SR1376): [`to_i16`]'s rule pinned at its edges (as it was before it was made public).
#[cfg(test)]
mod to_i16_pins {
    use super::to_i16;

    #[test]
    fn striaexport_to_i16_edges() {
        let lsb = 1.0f32 / 32768.0;
        let pins: [(f32, i64); 16] = [
            (0.0, 0),
            (-0.0, 0),
            (1.0, 32767),
            (-1.0, -32768),
            (1.0 + lsb, 32767),
            (-1.0 - lsb, -32768),
            (2.0, 32767),
            (-2.0, -32768),
            (0.5 * lsb, 1),
            (-0.5 * lsb, -1),
            (0.49 * lsb, 0),
            (-0.49 * lsb, 0),
            (1.5 * lsb, 2),
            (32766.5 * lsb, 32767),
            (f32::INFINITY, 32767),
            (f32::NEG_INFINITY, -32768),
        ];
        for (x, want) in pins {
            assert_eq!(to_i16(x), want, "{x:e}");
        }
        assert_eq!(to_i16(f32::NAN), 0, "NaN: the saturating cast");
    }

    /// STRIAEXPORT C3 (SR1377): a sample the decoders hand as `i / 32768` comes back as `i`, for every i16 (the export's
    /// PCM no longer takes the f32 round trip; the host's used to).
    #[test]
    fn striaexport_to_i16_every_i16_round_trips() {
        for i in i16::MIN..=i16::MAX {
            assert_eq!(to_i16(i as f32 / 32768.0), i as i64, "{i}");
        }
    }
}
