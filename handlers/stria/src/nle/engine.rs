// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stria's editor render: this crate's face of timeline_core::render, the export's opening, a reel through its open file, the bare audio door (STRIA-FILE-CAP SR1530: moved whole from nle.rs).

use super::*;

// ---- STRIARENDER (LEDGER SR1361): this crate's face of timeline_core::render (named tail block) ----
// The render engine is timeline_core's `render` (both faces). The host supplies its source: `Host` over `Sources` (the
// schedule's rated view, each reel's facts, a decode run per keyframe open on the reel or its proxy through `Vid`, the
// sequence files through `Seq`, the title cards through the cache) and prints the engine's picture events as its own
// log lines, byte for byte: `[STRIA] :: nle size <switch|fit> reel=<id> <W>x<H>-><w>x<h> scaled[ fit=<name>]` and
// `[STRIA] :: nle size <switch|fit> reel=<id> <W>x<H> adopted`; a stand-in run marks its reel ([`Sources::note_stand_in`]).

/// STRIARENDER: a decoded frame and the colour its run's track converts it by (`src_rgba`'s rule).
#[derive(Clone)]
pub(crate) struct HostPic {
    /// RENDER-PASSTHROUGH (SR1465, measured): shared, so the run's clones (`back`, `last`) never copy the decoded frame
    f: std::sync::Arc<Frame>,
    /// Its time (a picture held over a packet left out has the packet's, SR10640).
    at: i64,
    colour: Option<gneiss_pal::dsp::demux::colour::Colour>,
    chroma: gneiss_pal::dsp::video::Chroma,
    /// RENDER-PLANES-HOST (SR1454): its run is the Player's ([`Vid`]'s `planes`).
    planes: bool,
    /// PLAYERFACE (SR1454): the real decoder made it, and (the Player's runs) where its presentation says so.
    real: bool,
    shown: Option<Arc<std::sync::atomic::AtomicU8>>,
    /// SR10876: it stands for a lost one.
    lost: bool,
}

impl HostPic {
    /// PLAYERFACE (SR1454): its bytes are being taken for presentation: say which decoder made it.
    fn mark(&self) {
        if let Some(s) = &self.shown {
            s.store(if self.real { 1 } else { 2 }, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl timeline_core::render::Picture for HostPic {
    fn lost(&self) -> bool {
        self.lost
    }
    fn pts_ns(&self) -> i64 {
        self.at
    }
    fn size(&self) -> (u32, u32) {
        (self.f.width, self.f.height)
    }
    fn bytes(&self) -> usize {
        self.f.width as usize * self.f.height as usize * 4
    }
    fn rgba_into(&self, out: &mut [u8]) {
        self.mark();
        out.copy_from_slice(&self.f.to_rgba_colour(self.colour.as_ref(), self.chroma));
    }
    /// RENDER-PASSTHROUGH (SR1465): the conversion's own buffer handed over (the same bytes `rgba_into` copies).
    fn rgba_owned(&self) -> Option<Vec<u8>> {
        self.mark();
        Some(self.f.to_rgba_colour(self.colour.as_ref(), self.chroma))
    }
    /// RENDER-PLANES-HOST (SR1454): an 8-bit 4:2:0 picture of the Player's run as its planes and its track's colour, as the
    /// old Player's `show` offered them; any other picture (RGBA, high depth), or a run not the Player's: RGBA only.
    fn planes(&self) -> Option<timeline_core::render::Planes<'_>> {
        if !self.planes {
            return None;
        }
        self.mark();
        match &self.f.pixels {
            gneiss_pal::dsp::video::Pixels::I420 { y, u, v, y_stride, uv_stride } => Some(timeline_core::render::Planes { w: self.f.width, h: self.f.height, y, u, v, y_stride: *y_stride, uv_stride: *uv_stride, colour: self.colour }),
            _ => None,
        }
    }
}

impl timeline_core::render::VideoRun for Vid {
    type Pic = HostPic;
    fn pull(&mut self) -> Result<Option<HostPic>, timeline_core::render::Error> {
        let f = Vid::pull(self).map_err(|e| if std::mem::take(&mut self.busy) { timeline_core::render::Error::Growing { src: self.src, what: timeline_core::render::NOT_YET } } else { to_core(e) })?;
        Ok(f.map(|(f, at)| HostPic { f, at, colour: self.track.colour, chroma: gneiss_pal::dsp::video::chroma_of(&self.track), planes: self.planes, real: self.last_real, shown: self.shown.clone(), lost: self.last_lost }))
    }
    fn track_size(&self) -> (u32, u32) {
        (self.track.width, self.track.height)
    }
    fn origin_ns(&self) -> i64 {
        self.origin
    }
    fn proxied(&self) -> bool {
        self.proxied
    }
    fn stood_in(&self) -> bool {
        self.stood_in
    }
    fn led_in(&self) -> bool {
        self.led_in
    }
}

/// STRIARENDER: an audio decode run (`Aud::open`'s decoder or silent stand-in) as the engine reads it: each packet's
/// samples in order, a block cut to fit the engine's buffer continuing with no pts.
pub(crate) struct HostAud {
    origin: i64,
    rate: u32,
    ch: usize,
    feed: Feed,
    rest: Vec<f32>,
    /// PLAYERFACE (SR1455, C6): the Player's runs answer a transient `Busy` read as the renderer's "not yet".
    pub(super) busy_waits: bool,
    src: SourceId,
    /// PLAYERFACE (SR1455): the Player's runs end SOFTLY: past their stream's last sample they hand silence until the
    /// core stops reading at the clip's stated end (the programme is the source laid at its stated length; a stream that
    /// decodes out a few ms before it, Opus's end trim, would else lose its last partial chunk to `Short`).
    pub(super) soft_end: bool,
    /// PLAYERFACE (SR1455): the Player's runs: where the stream's real samples end (ns after its origin), told once it is
    /// known, and the next real sample's time so far.
    pub(super) end_at: Option<Arc<std::sync::atomic::AtomicI64>>,
    next_ns: i64,
    /// AUDIO-SWAP-NAME-ROAD (LEDGER SR1537): the Player's runs say which decoder made the last block (1 real, 2 the
    /// stand-in), as its video runs do (`Vid::shown`).
    pub(super) shown: Option<Arc<std::sync::atomic::AtomicU8>>,
}

impl timeline_core::render::AudioRun for HostAud {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.ch as u16 // STRIA-CHANNEL-MAP (SR1394): the decoder's own count (Aud::open_own); the core maps it
    }
    fn origin_ns(&self) -> i64 {
        self.origin
    }
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, timeline_core::render::Error> {
        let ch = self.ch;
        if !self.rest.is_empty() {
            let k = (out.len() / ch).min(self.rest.len() / ch);
            out[..k * ch].copy_from_slice(&self.rest[..k * ch]);
            self.rest.drain(..k * ch);
            return Ok(Some((None, k)));
        }
        loop {
            let busy_waits = self.busy_waits;
            let src = self.src;
            match self.feed.next_block().map_err(|e| match e {
                FeedError::Busy(_) if busy_waits => timeline_core::render::Error::Growing { src, what: timeline_core::render::NOT_YET }, // SR1455, C6
                FeedError::NotYet => timeline_core::render::Error::Growing { src, what: timeline_core::render::NOT_YET }, // SR1457
                e => timeline_core::render::Error::from(e),
            })? { // FILEFACTS (SR1416) / DEMUX-READ-SPANS (SR1427): Demux and Decode kept apart
                Some(b) => {
                    if b.samples.is_empty() {
                        continue;
                    }
                    if let Some(s) = &self.shown {
                        s.store(if self.feed.stood_in() { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed); // SR1537
                    }
                    let k = (out.len() / ch).min(b.samples.len() / ch);
                    out[..k * ch].copy_from_slice(&b.samples[..k * ch]);
                    self.rest = b.samples[k * ch..].to_vec();
                    self.next_ns = b.pts_ns + ((b.samples.len() / ch) as i128 * 1_000_000_000 / self.rate.max(1) as i128) as i64;
                    return Ok(Some((Some(b.pts_ns), k)));
                }
                None if self.soft_end => {
                    if let Some(e) = &self.end_at {
                        e.store(self.next_ns - self.origin, std::sync::atomic::Ordering::Relaxed);
                    }
                    out.fill(0.0);
                    return Ok(Some((None, out.len() / ch)));
                }
                None => return Ok(None),
            }
        }
    }
    fn stood_in(&self) -> bool {
        self.feed.stood_in()
    }
}

/// STRIARENDER: the host's source for one render: the media behind `tl`'s sources.
pub(crate) struct Host<'a> {
    pub(super) s: &'a Sources,
    pub(super) tl: &'a Timeline,
}

impl SourceIndex for Host<'_> {
    fn duration(&self, src: SourceId) -> Option<i64> {
        SeqRated(self.s, self.tl).duration(src)
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        SeqRated(self.s, self.tl).keyframe_ns(src, kind, t_ns)
    }
    fn picture_times(&self, src: SourceId, from_ns: i64, to_ns: i64) -> Option<Vec<i64>> {
        SeqRated(self.s, self.tl).picture_times(src, from_ns, to_ns) // LONGPLAY (SR1451): the same view as the schedule's
    }
}

impl timeline_core::render::Source for Host<'_> {
    type V = Vid;
    type A = HostAud;
    fn facts(&self, tl: &Timeline, src: SourceId) -> Option<timeline_core::render::Facts> {
        use timeline_core::render::{AudioFacts, Facts, SeqFacts, VideoFacts};
        if let Some(q) = self.s.seq(src) {
            let hold = tl.source(src).is_some_and(|x| x.seq_holes);
            return Some(Facts { seq: Some(SeqFacts { first: q.first, last: q.last, w: q.w, h: q.h, rate: self.s.seq_rate_in(tl, src), hold }), ..Default::default() });
        }
        let m = self.s.get(src).ok()?;
        let video = m.video.map(|i| {
            let t = &m.demux.tracks()[i];
            let (w, h) = if t.width == 0 || t.height == 0 { m.picture_size(src).unwrap_or((t.width, t.height)) } else { (t.width, t.height) }; // SR1538
            VideoFacts { w, h, origin_ns: m.v0, pic_bytes: w as usize * h as usize * 4 }
        });
        let audio = m.audio.map(|i| {
            let t = &m.demux.tracks()[i];
            AudioFacts { rate: t.sample_rate, channels: t.channels, origin_ns: m.a0, preroll: 0 } // the host's opens as before: no pre-roll (STRIARENDER-PREROLL-HOST owed)
        });
        Some(Facts { video, audio, seq: None })
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, proxy: bool) -> Result<Vid, timeline_core::render::Error> {
        match self.s.proxied(src, proxy) {
            Some(p) => Vid::open(&p, src, key_ns).map(|mut v| { v.proxied = true; v }).map_err(to_core), // STRIAPROXYMEDIA (SR882): the attached proxy's run, its size seeded
            None => Vid::open(self.s.get(src).map_err(to_core)?, src, key_ns).map_err(to_core),
        }
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, _channels: u16) -> Result<HostAud, timeline_core::render::Error> {
        let m = self.s.get(src).map_err(to_core)?;
        let a = Aud::open_own_said(m, src, key_ns, !self.s.player_said).map_err(to_core)?; // STRIA-CHANNEL-MAP (SR1394): the project's count is a hint; the run delivers its own
        Ok(HostAud { origin: a.origin, rate: a.rate, ch: a.ch, feed: a.feed, rest: Vec::new(), busy_waits: false, src, soft_end: false, end_at: None, next_ns: i64::MIN, shown: None })
    }
    fn title(&mut self, text: &str, style: &timeline_core::TitleStyle, w: u32, h: u32) -> timeline_core::view::Still {
        (*self.s.title_card_cached(text, style, w, h)).clone()
    }
    fn seq_usable(&self, src: SourceId, n: u64) -> bool {
        self.s.seq(src).is_some_and(|q| q.usable(n))
    }
    fn seq_exists(&self, src: SourceId, n: u64) -> bool {
        self.s.seq(src).is_some_and(|q| std::fs::metadata(q.path(n)).is_ok())
    }
    fn seq_skipped(&self, src: SourceId, n: u64) -> bool {
        self.s.seq(src).is_some_and(|q| q.skipped_at(n))
    }
    fn seq_skip(&mut self, src: SourceId, n: u64, e: &timeline_core::render::Error) -> bool {
        self.s.seq(src).is_some_and(|q| q.skip(src, n, &from_core(e.clone())))
    }
    fn seq_kept(&mut self, src: SourceId, n: u64, i: usize) -> Option<(u32, u32, Vec<u8>)> {
        let f = self.s.seq(src)?.held_frame(n, i, 0)?;
        rgba_of(f)
    }
    fn seq_read(&mut self, src: SourceId, n: u64, i: usize) -> Result<(u32, u32, Vec<u8>), timeline_core::render::Error> {
        let f = seq_read_n(self.s, src, n, i).map_err(to_core)?;
        rgba_of(f).ok_or_else(|| timeline_core::render::Error::Decode(format!("image sequence reel={} frame {n}: not RGBA", src.0)))
    }
    fn event(&mut self, e: timeline_core::render::Event) {
        match e {
            timeline_core::render::Event::StandIn(id) => self.s.note_stand_in(id),
            timeline_core::render::Event::Size { src, from, to, fit, adopted, switch } => {
                let kind = if switch { "switch" } else { "fit" };
                if adopted {
                    log::info!("[STRIA] :: nle size {} reel={} {}x{} adopted", kind, src.0, from.0, from.1);
                } else {
                    let tok = if fit == SizePolicy::Letterbox { String::new() } else { format!(" fit={}", fit.name()) };
                    log::info!("[STRIA] :: nle size {} reel={} {}x{}->{}x{} scaled{}", kind, src.0, from.0, from.1, to.0, to.1, tok);
                }
            }
        }
    }
}

/// STRIARENDER: a kept / read sequence frame's RGBA.
fn rgba_of(f: Frame) -> Option<(u32, u32, Vec<u8>)> {
    match f.pixels {
        gneiss_pal::dsp::video::Pixels::Rgba(v) => Some((f.width, f.height, v)),
        _ => None,
    }
}

/// STRIARENDER: the host's refusal as the engine's, one to one.
fn to_core(e: RenderError) -> timeline_core::render::Error {
    use timeline_core::render::Error as E;
    match e {
        RenderError::Schedule(x) => E::Schedule(x),
        RenderError::NoSource(s) => E::NoSource(s),
        RenderError::NoStream(s, k) => E::NoStream(s, k),
        RenderError::Demux(x) => E::Demux(x),
        RenderError::Decode(x) => E::Decode(x),
        RenderError::Format { src, rate, channels } => E::Format { src, rate, channels },
        RenderError::Short(s) => E::Short(s),
        RenderError::NoSize => E::NoSize,
        RenderError::Size { src, width, height } => E::Decode(format!("source {} frame {width}x{height}", src.0)),
        RenderError::Edit(x) => E::Decode(format!("{x:?}")),
    }
}

/// STRIARENDER: the engine's refusal as the host's, one to one (the host's budget is unbounded: no `Room`).
pub(crate) fn from_core(e: timeline_core::render::Error) -> RenderError { // STRIAEXPORT C3 (SR1377): crate-visible, the export's refusals map through it
    use timeline_core::render::Error as E;
    match e {
        E::Schedule(x) => RenderError::Schedule(x),
        E::NoSource(s) => RenderError::NoSource(s),
        E::NoStream(s, k) => RenderError::NoStream(s, k),
        E::Demux(x) => RenderError::Demux(x),
        E::Decode(x) => RenderError::Decode(x),
        E::Format { src, rate, channels } => RenderError::Format { src, rate, channels },
        E::Short(s) => RenderError::Short(s),
        E::NoSize => RenderError::NoSize,
        E::Room { what, need, free } => RenderError::Decode(format!("room: {what} need={need} free={free}")),
        // RENDERGUARD (LEDGER SR1400): the core's two refusals of a crafted file's numbers, worded for the person
        E::Size { src: Some(s), w, h, max } => RenderError::Demux(format!("source {} states a {w}x{h} picture; Stria opens a side of 1 to {max} pixels", s.0)),
        E::Size { src: None, w, h, max } => RenderError::Demux(format!("the render size {w}x{h} is refused; a side is 1 to {max} pixels")),
        E::Count { src, what, said, room } => RenderError::Decode(format!("source {}'s {what} claims {said} where {room} fit; refused", src.0)),
        E::Growing { src, what } => RenderError::Demux(format!("source {} is still growing: {what}", src.0)), // LIVEGROW (SR1431)
    }
}

/// RENDERGUARD (SR1400): the two refusals' sentences, pinned.
#[cfg(test)]
mod renderguard_words {
    use timeline_core::render::Error as E;
    use timeline_core::SourceId;

    #[test]
    fn renderguard_from_core_words_name_the_reel() {
        let w = |e| super::from_core(e).to_string();
        assert_eq!(w(E::Size { src: Some(SourceId(3)), w: 70000, h: 2, max: 65536 }), "demux: source 3 states a 70000x2 picture; Stria opens a side of 1 to 65536 pixels");
        assert_eq!(w(E::Size { src: None, w: 0, h: 2, max: 16384 }), "demux: the render size 0x2 is refused; a side is 1 to 16384 pixels");
        assert_eq!(w(E::Count { src: SourceId(1), what: "audio read", said: 1025, room: 1024 }), "decode: source 1's audio read claims 1025 where 1024 fit; refused");
    }
}

// ---- STRIAEXPORT C3 (LEDGER SR1377): the core render's ONE opening, `render`'s and the export's (named tail block) ----
/// The host's source over `sources` and `tl` (the PLAYING view the caller made) and the core renderer over `range` at the
/// project's audio rate (`proxy`: decode attached proxies; an export never does): `render`'s opening, moved here so the
/// export (`nle_export::export_as_with`, through `export_core::drive`) opens the same render.
pub(crate) fn core_render<'a>(tl: &'a Timeline, sources: &'a Sources, range: std::ops::Range<i64>, proxy: bool) -> Result<(Host<'a>, timeline_core::render::Renderer<Host<'a>>), RenderError> {
    use timeline_core::render::{Budget, Options, Renderer};
    let host = Host { s: sources, tl };
    let opt = Options { rate: (sources.audio_rate > 0).then_some(sources.audio_rate), proxy, raster: None, channels: None, ..Default::default() }; // SOURCECADENCE (SR1417): the grid cadence, as before // STRIARENDER C5 (SR1385): the host renders at the programme raster // STRIAPROXYMEDIA (SR882): the sink says whether an attached proxy decodes
    let rr = Renderer::new(tl, range, &host, &SeqRated(sources, tl), Budget::UNBOUNDED, opt).map_err(from_core)?; // STRIASEQFACE (SR9088): the schedule reads each sequence reel's effective rate
    Ok((host, rr))
}

// ---- DEMUX-READ-SPANS (LEDGER SR1427): a reel read through its open file (named tail block) ----

/// A reel's file: bytes in hand (tests, synth, `from_media`) or a source the demuxer reads through.
pub(super) enum Reel {
    Mem(Vec<u8>),
    At(Arc<dyn gneiss_pal::dsp::demux::ReadAt>),
}

/// DEMUX-READ-SPANS (SR1427): why a reel opened from a path did not: the file (the face prefixes its path) or the
/// media's own refusal, its words exactly as the bytes form says them.
#[derive(Debug)]
pub enum FileError<E> {
    Io(std::io::Error),
    Media(E),
}

impl<E: std::fmt::Display> std::fmt::Display for FileError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileError::Io(e) => write!(f, "{e}"),
            FileError::Media(e) => write!(f, "{e}"),
        }
    }
}

impl Sources {
    /// DEMUX-READ-SPANS (SR1427): [`Sources::add`] from `path`, read through its open file ([`crate::file_at`]), never
    /// held whole. Answers the file's length as it was opened.
    pub fn add_file(&mut self, id: SourceId, path: &std::path::Path) -> Result<u64, FileError<RenderError>> {
        let f = crate::file_at::open(path).map_err(FileError::Io)?;
        let n = gneiss_pal::dsp::demux::ReadAt::len(&*f);
        self.add_media(id, Media::open_at(f, self.bare_max_secs).map_err(FileError::Media)?); // FILEFACTS (SR1416): `add`'s bare limit
        Ok(n)
    }
    /// LONGPLAY (LEDGER SR1451): [`Sources::add_file`] from a source the face already holds (its own reader: an open file,
    /// a network span, a test's counting reader). Answers its length.
    pub fn add_at(&mut self, id: SourceId, src: Arc<dyn gneiss_pal::dsp::demux::ReadAt>) -> Result<u64, RenderError> {
        let n = src.len();
        self.add_media(id, Media::open_at(src, self.bare_max_secs)?);
        Ok(n)
    }
    /// DEMUX-READ-SPANS (SR1427): [`Sources::set_proxy`] from `path`, read through its open file.
    pub fn set_proxy_file(&self, id: SourceId, path: &std::path::Path) -> Result<(), FileError<ProxyError>> {
        let f = crate::file_at::open(path).map_err(FileError::Io)?;
        self.set_proxy_media(id, || Media::open_at(f, BARE_MAX_SECS)).map_err(FileError::Media) // as `set_proxy`'s `Media::open`
    }
    /// DEMUX-READ-SPANS (SR1427): [`Sources::relink_check`] of `path`, read through its open file.
    pub fn relink_check_file(&self, id: SourceId, path: &std::path::Path) -> Result<(), FileError<RelinkError>> {
        let f = crate::file_at::open(path).map_err(FileError::Io)?;
        self.relink_check_media(id, || Media::open_at(f, BARE_MAX_SECS)).map_err(FileError::Media) // as `relink_check`'s `Media::open`
    }
}

// ---- FILEFACTS (LEDGER SR1416): a bare audio file through the Player's own decoder (named tail block) ----

/// FILEFACTS (SR1416): the longest bare audio file [`Sources::add`] opens unless the caller says ([`Sources::set_bare_max_secs`]):
/// a stated or counted length past it is refused by name, and a count stops there (its cost bounded).
pub const BARE_MAX_SECS: u64 = 24 * 3600;
/// FILEFACTS (SR1416): the rates a bare file may state (beyond: refused by name; the resampler's cost scales with it).
pub const BARE_RATES: std::ops::RangeInclusive<u32> = 1..=768_000;
/// FILEFACTS (SR1416): the channel counts a bare file may state, the WAV door's own (demux_core wav.rs: 1..=8).
pub const BARE_CHANNELS: std::ops::RangeInclusive<u16> = 1..=8;
/// Frames per block a bare run hands on (and the one scratch buffer a count or a pre-roll decodes into).
const BARE_BLOCK: usize = 4096;
/// DEMUX-READ-SPANS (SR1427) x FILEFACTS (SR1416): the head a reel opened from a path is asked `bare_of` with (its
/// predicates read at most 64 B: `demux::probe` 8, `wav::is_wav` 12, `audio_core::sniff` 64).
pub(super) const BARE_HEAD: u64 = 4096;

/// FILEFACTS (SR1416): the one predicate (audio_core's `bare_format`, the five formats, no MP3 guess for unknown bytes),
/// asked only of bytes no container demuxer and no WAV door takes.
pub(super) fn bare_of(bytes: &[u8]) -> Option<ac::Format> {
    if gneiss_pal::dsp::demux::probe(bytes).is_some() || gneiss_pal::dsp::demux::wav::is_wav(bytes) { return None; }
    ac::bare_format(bytes)
}

/// FILEFACTS (SR1416): a bare audio file's facts, read once at open from audio_core's decoder.
pub(crate) struct Bare {
    /// BARE-DOOR-READER (SR1453): the file's source, read through the ONE `file_at::Reader` (never held whole), and its length.
    src: crate::media_open::BareSrc,
    pub(super) file_bytes: u64,
    codec: ac::Codec,
    pub(super) rate: u32,
    pub(super) ch: usize,
    /// Its length in frames: the container's statement, else learnt by the decoder's own index walk, else counted by a decode.
    frames: u64,
    /// The decoder's seek restarts sample-exactly for this codec (measured: suites.md), so a run opens through it; else a
    /// run decodes from the top and drops up to its start (exact, its cost the distance).
    seeks: bool,
    /// MP3-FAST (SR1440): the MP3's header walk, made once at open and adopted by every run (no second walk).
    walk: Option<ac::mp3::Walk>,
}

impl Bare {
    fn decoder(&self) -> Result<ac::Decoder, String> {
        self.src.decoder().map_err(|e| bare_fault(&self.src, e))
    }
    /// Its length in ns (floor).
    pub(super) fn ns(&self) -> u64 {
        (self.frames as u128 * 1_000_000_000 / self.rate.max(1) as u128) as u64
    }
    pub(super) fn codec_name(&self) -> &'static str {
        match self.codec {
            ac::Codec::Pcm => "pcm",
            ac::Codec::Flac => "flac",
            ac::Codec::Opus => "opus",
            ac::Codec::Vorbis => "vorbis",
            ac::Codec::Mp3 => "mp3",
            ac::Codec::Aac => "aac",
            #[allow(unreachable_patterns)]
            _ => "audio",
        }
    }
}

/// A decoder's refusal, or the file's read fault behind it, by name.
fn bare_fault(src: &crate::media_open::BareSrc, e: ac::Error) -> String {
    match src.take_fault() {
        Some(f) => gneiss_pal::dsp::demux::Error::Read(f).to_string(),
        None => e.to_string(),
    }
}

/// FILEFACTS (SR1416): a length the decoder's own index walk learns (ADTS's header walk, Ogg's last granule) by a seek past
/// the limit; the Player's decoder (`given`) is never moved: a fresh one walks instead.
fn bare_learnt(src: &crate::media_open::BareSrc, dec: &mut ac::Decoder, given: bool, max_secs: u64) -> Option<u64> {
    let ms = max_secs.saturating_add(1).saturating_mul(1000);
    if given {
        let mut p = src.decoder().ok()?;
        p.seek(ms).ok().flatten().and_then(|_| p.info().frames)
    } else {
        dec.seek(ms).ok().flatten().and_then(|_| dec.info().frames)
    }
}

/// FILEFACTS (SR1416): the codecs whose audio_core seek restarts sample-exactly (an independent frame, or a pre-roll that
/// rebuilds all of the decoder's state): PCM (AIFF), FLAC, Vorbis (one packet of overlap) and AAC-LC (one frame of
/// overlap; not HE-AAC, whose SBR state the pre-roll is not proven to rebuild). MP3 (a bit reservoir up to 511 bytes
/// back and seek points that are estimates without a VBRI table) and Opus (a pre-roll that converges, not exact) decode
/// from the top. `sbr`: the output rate is twice the ADTS header's (implicit SBR).
pub(crate) fn bare_seeks(codec: ac::Codec, sbr: bool) -> bool { // DEMUX-READ-SPANS-PLAYER (SR1437): the Player's bare seek asks this ONE predicate too
    matches!(codec, ac::Codec::Pcm | ac::Codec::Flac | ac::Codec::Vorbis | ac::Codec::Mp3) || (codec == ac::Codec::Aac && !sbr) // MP3-FAST (SR1440): MP3 restarts exactly from its walk's table
}

/// The sampling rate an ADTS header states (`None`: not ADTS at the top).
pub(crate) fn adts_rate(b: &[u8]) -> Option<u32> {
    const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
    (b.len() >= 3 && b[0] == 0xFF && b[1] & 0xF6 == 0xF0).then(|| RATES.get(((b[2] >> 2) & 15) as usize).copied()).flatten()
}

impl Media {
    /// FILEFACTS (SR1416): the third door. The rate and channels are refused outside [`BARE_RATES`] / [`BARE_CHANNELS`]
    /// by name; the length is the container's statement, else what the decoder's index walk learns (ADTS, Ogg), else a
    /// counting decode into one block buffer (never the whole PCM held) that stops past `max_secs` (refused by name).
    pub(super) fn open_bare(bytes: Vec<u8>, format: ac::Format, max_secs: u64) -> Result<Media, RenderError> {
        let len = bytes.len() as u64;
        Media::open_bare_src(crate::media_open::BareSrc::new(Arc::new(bytes)), len, format, max_secs, None, None)
    }
    /// BARE-DOOR-READER (PLAYERFACE SR1453): the third door over a bare file's source (`file_at::Reader`, never whole).
    /// `opened`: the decoder the Player's one open made (its MP3 walk is then the one both share: a second `length` reads
    /// nothing); `None`: the door opens its own. `known`: the length the Player's open already learnt (its walk or its
    /// count), taken as stated (under the same limit): the file is not walked or counted twice.
    pub(super) fn open_bare_src(src: crate::media_open::BareSrc, file_bytes: u64, format: ac::Format, max_secs: u64, opened: Option<&mut ac::Decoder>, known: Option<u64>) -> Result<Media, RenderError> {
        let refuse = |what: String| RenderError::Demux(format!("bare audio ({}): {what}", format.name()));
        let mut own;
        let given = opened.is_some();
        let dec: &mut ac::Decoder = match opened {
            Some(d) => d,
            None => {
                own = src.decoder().map_err(|e| refuse(bare_fault(&src, e)))?;
                &mut own
            }
        };
        let info = dec.info();
        if !BARE_RATES.contains(&info.rate) {
            return Err(refuse(format!("{} Hz, outside {}..={} Hz", info.rate, BARE_RATES.start(), BARE_RATES.end())));
        }
        if !BARE_CHANNELS.contains(&info.channels) {
            return Err(refuse(format!("{} channels, outside {}..={}", info.channels, BARE_CHANNELS.start(), BARE_CHANNELS.end())));
        }
        // RENDER-CHANNEL-MAP-ALL (SR1463), condition (a): the map reads WAVE order; AIFF 1.3 states 3 channels as L R C
        // (WAVE's) but 4 as quad OR L C R S and 6 as L Lc C R Rc S: an order that cannot be proven is refused by name,
        // never mapped wrongly (owed: CHANNEL-LAYOUT-MASK)
        if format == ac::Format::Aiff && info.channels >= 4 {
            return Err(refuse(format!("{} channels: an AIFF's order for that count is not WAVE's (AIFF 1.3), so it is not mapped", info.channels)));
        }
        let max_frames = max_secs.saturating_mul(info.rate as u64);
        let too_long = |frames: u64| refuse(format!("at least {frames} frames ({} s), more than the limit of {max_secs} s", frames / info.rate as u64));
        let mut walk = None;
        let frames = if let Some(f) = known {
            walk = dec.walked(); // MP3-FAST: the Player's walk, shared (None for other codecs)
            f
        } else if info.codec == ac::Codec::Mp3 {
            // MP3-FAST (LEDGER SR1439): what a full decode delivers, by audio_core's header walk under the caller's cap
            match dec.length(max_frames).map_err(|e| refuse(e.to_string()))? {
                Some(f) => { walk = dec.walked(); f }
                None => return Err(too_long(max_frames.saturating_add(1))),
            }
        } else { match info.frames {
            Some(f) => f,
            None => match bare_learnt(&src, dec, given, max_secs) { // past the limit: a walk that learns the length (ADTS, Ogg) says so
                Some(f) => f,
                None => {
                    let mut dec = src.decoder().map_err(|e| refuse(bare_fault(&src, e)))?;
                    let mut buf = vec![0f32; BARE_BLOCK * info.channels as usize];
                    let mut n = 0u64;
                    loop {
                        let k = dec.next(&mut buf).map_err(|e| refuse(e.to_string()))?;
                        if k == 0 { break; }
                        n += k as u64;
                        if n > max_frames { return Err(too_long(n)); }
                    }
                    n
                }
            },
        } };
        if frames > max_frames { return Err(too_long(frames)); }
        let sbr = format == ac::Format::Adts && adts_rate(&src.head(3)).is_some_and(|r| info.rate == 2 * r);
        let bare = Bare { src, file_bytes, codec: info.codec, rate: info.rate, ch: info.channels as usize, frames, seeks: bare_seeks(info.codec, sbr), walk };
        // the empty one-track table every track-fact reader (peaks, facts, the edit-list lay) reads the rate and channels from
        let demux = Demuxer::open_wav(bare_table(info.rate, info.channels)).map_err(|e| refuse(e.to_string()))?;
        let audio = demux.tracks().iter().position(|t| t.kind == TrackKind::Audio);
        Ok(Media { demux, video: None, audio, v0: 0, a0: 0, sets: Default::default(), park: Default::default(), bare: Some(Arc::new(bare)), live: None, table_fault: Default::default(), walk: None, pic_size: Default::default(), lost: Default::default(), lead_in: Default::default() })
    }
}

/// A RIFF/WAVE of ONE silent frame (the WAV door refuses none): 16-bit PCM at `rate` x `ch`. Only its track's facts are
/// read; the length, the runs and the bytes are the bare file's.
fn bare_table(rate: u32, ch: u16) -> Vec<u8> {
    let data = ch as u32 * 2;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&ch.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate.saturating_mul(ch as u32 * 2)).to_le_bytes());
    w.extend_from_slice(&(ch * 2).to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    w.resize(44 + data as usize, 0);
    w
}

/// FILEFACTS (SR1416): where an audio run's blocks come from: a demuxer's packets through the track's decoder, or a bare
/// audio file through audio_core's own decoder (the Player's).
pub(super) enum Feed {
    Packets { cursor: Demuxer, dec: Box<dyn AudioTrackDecoder>, track_id: u32, live: Option<LiveRun> },
    Bare(BareRun),
}

/// DEMUX-READ-SPANS (SR1427) x FILEFACTS (SR1416): why a feed gave no block, its kind kept: a read fault of the reel
/// (the demuxer's, named: "read failed: the file changed since it was opened ...") is never folded into a decode string.
#[derive(Debug)]
pub(super) enum FeedError {
    Demux(String),
    Decode(String),
    /// PLAYERFACE (SR1455, C6): a transient `Busy` read (its words as `Demux` gave them; the cursor kept).
    Busy(String),
    /// PLAYERFACE (SR1457): a live source's buffered end: not yet.
    NotYet,
}

impl From<FeedError> for RenderError {
    fn from(e: FeedError) -> RenderError {
        match e {
            FeedError::Demux(w) | FeedError::Busy(w) => RenderError::Demux(w),
            FeedError::Decode(w) => RenderError::Decode(w),
            FeedError::NotYet => RenderError::Demux(String::from("live: not yet")),
        }
    }
}

impl From<FeedError> for timeline_core::render::Error {
    fn from(e: FeedError) -> timeline_core::render::Error {
        match e {
            FeedError::Demux(w) | FeedError::Busy(w) => timeline_core::render::Error::Demux(w),
            FeedError::Decode(w) => timeline_core::render::Error::Decode(w),
            FeedError::NotYet => timeline_core::render::Error::Demux(String::from("live: not yet")),
        }
    }
}

impl Feed {
    pub(super) fn next_block(&mut self) -> Result<Option<gneiss_pal::dsp::audio_track::AudioBlock>, FeedError> {
        match self {
            Feed::Packets { cursor, dec, track_id, live } => loop {
                let next = cursor.try_next_packet().map_err(|e| match e {
                    gneiss_pal::dsp::demux::Error::Read(gneiss_pal::dsp::demux::ReadFault::Busy(_)) => FeedError::Busy(e.to_string()),
                    e => FeedError::Demux(e.to_string()),
                });
                match next? { // DEMUX-READ-SPANS (SR1427): a read fault named, the cursor kept
                    Some(p) if p.track == *track_id => {
                        if let Some(l) = live.as_mut() {
                            l.last_dts = Some(p.dts); // SR1457
                        }
                        return dec.decode(&p).map(Some).map_err(|e| FeedError::Decode(e.to_string()));
                    }
                    Some(_) => {}
                    None if live.is_some() => match live.as_mut().expect("live").resume(cursor) {
                        LiveEnd::Continue => {}
                        LiveEnd::NotYet => return Err(FeedError::NotYet), // SR1457: a growing source's buffered end
                        LiveEnd::Ended => {
                            *live = None;
                            return Ok(None);
                        }
                    },
                    None => return Ok(None),
                }
            },
            Feed::Bare(r) => r.next_block(),
        }
    }
    fn stood_in(&self) -> bool {
        matches!(self, Feed::Packets { dec, .. } if dec.name() == "stand-in")
    }
}

/// FILEFACTS (SR1416): one run over a bare file, its next block starting at output sample `at`.
pub(crate) struct BareRun {
    /// SR1455: the file's source, asked for its read fault when the decoder stops.
    src: crate::media_open::BareSrc,
    dec: ac::Decoder,
    at: u64,
    rate: u32,
    ch: usize,
    buf: Vec<f32>,
}

impl BareRun {
    /// A run whose first block starts at sample `start`: through the decoder's seek where it restarts exactly
    /// ([`Bare::seeks`] and the point `exact`), else from the top; then the samples up to `start` decoded and dropped.
    pub(super) fn open(b: &Bare, start: u64) -> Result<BareRun, String> {
        let mut dec = b.decoder()?;
        if let Some(w) = &b.walk { dec.adopt(w.clone()); }
        let mut at = 0u64;
        if b.seeks && start > 0 {
            match dec.seek_sample(start).map_err(|e| e.to_string())? { // MP3-FAST (SR1440): to the sample, no millisecond rounding
                Some(p) if p.exact => at = p.landed,
                Some(_) => dec = b.decoder()?,
                None => {}
            }
        }
        let mut r = BareRun { dec, at, rate: b.rate, ch: b.ch, buf: vec![0f32; BARE_BLOCK * b.ch], src: b.src.clone() };
        while r.at < start {
            let want = ((start - r.at) as usize).min(BARE_BLOCK);
            let n = r.dec.next(&mut r.buf[..want * r.ch]).map_err(|e| e.to_string())?;
            if n == 0 { break; }
            r.at += n as u64;
        }
        Ok(r)
    }
    /// The next block; a decoder that stops on the file's read fault names the fault (the editor's "read failed: ..."
    /// words, `Demux`), never a decode string (PLAYERFACE SR1455: what the old Player's bare road said).
    fn next_block(&mut self) -> Result<Option<gneiss_pal::dsp::audio_track::AudioBlock>, FeedError> {
        let n = match self.dec.next(&mut self.buf) {
            Ok(n) => n,
            Err(e) => {
                return Err(match self.src.take_fault() {
                    Some(f) => FeedError::Demux(gneiss_pal::dsp::demux::Error::Read(f).to_string()),
                    None => FeedError::Decode(e.to_string()),
                })
            }
        };
        if n == 0 { return Ok(None); }
        let pts_ns = (self.at as i128 * 1_000_000_000 / self.rate as i128) as i64;
        self.at += n as u64;
        Ok(Some(gneiss_pal::dsp::audio_track::AudioBlock { pts_ns, sample_rate: self.rate, channels: self.ch as u16, samples: self.buf[..n * self.ch].to_vec() }))
    }
}

impl Sources {
    /// FILEFACTS (SR1416): the longest bare audio file [`Sources::add`] opens from now on (seconds).
    pub fn set_bare_max_secs(&mut self, secs: u64) {
        self.bare_max_secs = secs;
    }
}

// ---- RENDER-SIZE-FROM-PICTURE (LEDGER SR1538): a track that states no size is sized by its first picture (named tail block) ----

/// SR1538: the largest picture side taken from a bitstream: the decoders' own bound (h264_core ps.rs refuses "picture
/// larger than 16384 samples on a side"); a larger or empty side sizes nothing.
pub const PICTURE_SIDE_MAX: u32 = 16_384;

/// SR1538: `(w, h)` when both sides are in `1..=PICTURE_SIDE_MAX`.
pub fn picture_side_bound(w: u32, h: u32) -> Option<(u32, u32)> {
    ((1..=PICTURE_SIDE_MAX).contains(&w) && (1..=PICTURE_SIDE_MAX).contains(&h)).then_some((w, h))
}

impl Media {
    /// SR1538: a video track that states no size (0 x 0) and that a REAL decoder takes is sized by its first decoded picture
    /// (a run from the reel's start, the first pictures pulled), bounded by [`picture_side_bound`]; kept once found (a
    /// miss, e.g. a cue-less reel not walked there yet, is asked again). `None`: no real decoder, or no picture.
    pub(super) fn picture_size(&self, src: SourceId) -> Option<(u32, u32)> {
        if let Some(&s) = self.pic_size.get() {
            return Some(s);
        }
        let t = &self.demux.tracks()[self.video?];
        decoder_for(t).ok()?;
        let mut v = Vid::open(self, src, 0).ok()?;
        for _ in 0..16 {
            if let Some((f, _)) = v.pull().ok()? {
                if v.last_lost {
                    continue; // SR10876: black in place of a lost one has no size of its own
                }
                let s = picture_side_bound(f.width, f.height)?;
                log::info!("[STRIA] :: reel={} states no size: sized {}x{} by its first picture", src.0, s.0, s.1);
                return Some(*self.pic_size.get_or_init(|| s));
            }
        }
        None
    }
}

impl Sources {
    /// MEDIAINFO-SIZE-FROM-PICTURE (LEDGER SR1547): source `id`'s first picture's size by [`Media::picture_size`] (the one
    /// the renderer's facts take, kept once found): what the Player's `MediaInfo` shows for a track that states 0 x 0.
    pub(crate) fn picture_size(&self, id: SourceId) -> Option<(u32, u32)> {
        self.get(id).ok()?.picture_size(id)
    }
}
