// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365, SR1377): THE export sink, one road on both faces. The muxed file is the kernel export's streamed
//! road (NLE6EXPORTONE B963, NLE6EXPORTSTREAMPCM B976): ONE `build::MuxStream`, each coded unit written as it comes (none
//! held), PCM16 in 1024-frame packets, AAC through the one encoder, the AAC entry restated and its priming edit at finish.
//! The per-frame files (PNG), the one appended file (raw / I420 / Y4M) and its `video.json`, and the WAV are written as
//! they come (Stria's host export's files, NLE5 SR204, byte for byte).
//!
//! WHAT A STOPPED EXPORT LEAVES ([`Export::stop`], the seat's one rule, the same on both faces): it depends on WHY it
//! stopped. The person stopped it ([`Why::Cancelled`]) or a codec / the container refused ([`Why::Failed`]): every file
//! that is whole and usable as it stands is left — a finished frame's PNG, the appended raw / I420 / Y4M file (whole
//! frames only), the WAV (its `data` size 0 reads to the end of the file: demux_core `wav.rs`, STRIAIMPORTWAVWIDE SR920)
//! — and every file that is not is removed (a muxed movie with no moov / no Tracks). A write failed ([`Why::WriteFailed`],
//! the volume full): everything this export created is removed (R139: a failed job does not leave the volume full).
//!
//! STREAM-FMP4 (SR1406): a FRAGMENTED movie ([`crate::Options::fragmented`]) is whole from its first written fragment:
//! - Cancelled / Failed: it is KEPT, whole up to its last complete fragment. The fragment held in memory is dropped, so
//!   no stop leaves a torn one. [`Left::movie`] names it and the time it holds.
//! - Before its first fragment: removed, as a progressive movie is.
//! - WriteFailed: removed with everything else.
//!
//! A crash or power cut (no stop at all) leaves the fragmented file whole up to its last complete fragment too:
//! demux_core's reader opens every whole fragment before a torn last one (DEMUX-TORN-MOOF, SR1405). A progressive movie
//! cut that way has no moov and does not open.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use demux_core::Timebase;
use demux_core::build::{self, MuxStream, Sink};
use timeline_core::render::{FrameSink, PcmSink, Planes};

use crate::{Access, AudioOut, Codec, Colour, Encoder, Fail, Files, Layout, Options, Report};

/// The 44-byte RIFF/WAVE header of `frames` sample frames of 16-bit PCM (format tag 1).
pub fn wav_header(rate: u32, channels: u16, frames: u64) -> [u8; 44] {
    let align = channels as u32 * 2;
    let data = (frames * align as u64).min(u32::MAX as u64 - 36) as u32;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * align).to_le_bytes());
    h[32..34].copy_from_slice(&(align as u16).to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

/// Why an export stopped short of [`Export::finish`] ([`Export::stop`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The person stopped it (the face's progress said stop).
    Cancelled,
    /// A write failed (the volume is full, the file refused).
    WriteFailed,
    /// A codec or the container refused (not a write).
    Failed,
}

impl Why {
    /// The cause of `f`: a write's failure, else a refusal.
    pub fn of<E>(f: &Fail<E>) -> Why {
        match f {
            Fail::Write(_) => Why::WriteFailed,
            _ => Why::Failed,
        }
    }
}

/// What a stopped export left behind and what it removed, by file name, in creation order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Left {
    pub kept: Vec<String>,
    pub removed: Vec<String>,
    /// STREAM-FMP4 (SR1406): a kept fragmented movie and the time it holds (ns): whole up to its last fragment.
    pub movie: Option<(String, u64)>,
    /// STRIAEXPORT-FIT (SR1459, R139): a full volume's stop (WriteFailed): the bytes it had written and removed, when
    /// the face's files say their sizes.
    pub written_removed: Option<u64>,
}

impl Left {
    /// The words a face adds to the refusal: `nothing was left` or `<n> partial file(s) left`; with a kept fragmented
    /// movie (STREAM-FMP4 SR1406), its name and the time it holds: `1 partial file left (movie.mp4: the first 1:23)`.
    pub fn words(&self) -> String {
        let n = match self.kept.len() {
            0 if self.written_removed.is_some_and(|b| b > 0) => format!("{} had been written and was removed; nothing was left", fit_core::size(self.written_removed.unwrap_or(0))), // STRIAEXPORT-FIT (SR1459): a full volume's stop says how much it removed
            0 => String::from("nothing was left"),
            1 => String::from("1 partial file left"),
            n => format!("{n} partial files left"),
        };
        match &self.movie {
            Some((name, ns)) => format!("{n} ({name}: the first {})", clock(*ns)),
            None => n,
        }
    }
}

/// `m:ss`, or `h:mm:ss` from an hour, of `ns` (whole seconds, rounded down).
fn clock(ns: u64) -> String {
    let s = ns / 1_000_000_000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// A face's file as the muxer's sink, its error the export's.
struct Out<T>(T);

impl<T: Sink> Sink for Out<T> {
    type Error = Fail<T::Error>;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), Self::Error> {
        self.0.write_at(off, bytes).map_err(Fail::Write)
    }
}

/// An appended file: the file and its end.
struct Appended<T> {
    file: T,
    end: u64,
}

impl<T: Sink> Appended<T> {
    fn push(&mut self, b: &[u8]) -> Result<(), T::Error> {
        self.file.write_at(self.end, b)?;
        self.end += b.len() as u64;
        Ok(())
    }
}

/// The streamed WAV: header placeholder, samples, header rewritten at the end.
struct Wav<T> {
    out: Appended<T>,
    rate: u32,
    channels: u16,
    frames: u64,
}

/// The muxed file's state.
struct Streamed<T: Sink> {
    mux: MuxStream<Out<T>>,
    video: Option<usize>,
    audio: Option<usize>,
    /// Video units pushed (the btrt's count).
    video_units: u64,
    /// Audio samples pushed, their biggest (the mp4a entry), the PCM16 frames short of a packet.
    audio_samples: u64,
    biggest: u32,
    carry: Vec<i16>,
    aac: Option<audio_core::aac::enc::Encoder>,
}

/// THE export sink over the face's [`Files`]. Errors are latched: the first one stops the render ([`FrameSink::stop`]);
/// [`Export::finish`] returns it, and [`Export::stop`] leaves or removes the files by its cause.
pub struct Export<F: Files> {
    files: F,
    video: Box<dyn Encoder>,
    audio: AudioOut,
    container: build::Container,
    chapters: Vec<(i64, String, Option<i64>)>,
    reels: (u8, u8),
    audio_fmt: Option<(u32, u16)>,
    tb: Timebase,
    one: Option<Appended<F::File>>,
    wav: Option<Wav<F::File>>,
    /// The PCM met before the muxed file's video track exists (the encoder's reorder delay).
    pcm: Vec<i16>,
    stream: Option<Streamed<F::File>>,
    afmt: Option<(u32, u16)>,
    size: (u32, u32),
    units: u64,
    report: Report,
    err: Option<Fail<F::Error>>,
    colour: Option<Colour>,
    colour_fixed: bool,
    /// RENDER-SIZE-FOLLOW (SR1464): the first planes frame's size; planes at another size are declined (the RGBA road fits
    /// them into the latched size, as before SR1464): an mp4 track holds one size.
    planes_size: Option<(u32, u32)>,
    planes: u64,
    /// Every file this export created, whether it is whole and usable as it stands ([`Export::stop`]), and whether it has its
    /// name for good ([`Files::keep`]).
    created: Vec<(String, bool, bool)>,
    /// STREAM-FMP4 (SR1406): the MP4 written fragmented, and the extras its moov carries (set at the stream's begin).
    fragmented: bool,
    fx: Option<build::Mp4Extras>,
}

impl<F: Files> Export<F> {
    /// Export into `files` with `o`; `tb` the timeline's time base (`1/fps`: the video track's timescale, the sidecar's rate).
    pub fn new(files: F, o: Options, tb: Timebase) -> Export<F> {
        Export {
            files,
            video: o.video,
            audio: o.audio,
            container: o.container,
            chapters: o.chapters,
            reels: o.reels,
            audio_fmt: o.audio_fmt,
            tb,
            one: None,
            wav: None,
            pcm: Vec::new(),
            stream: None,
            afmt: None,
            size: (0, 0),
            units: 0,
            report: Report { fnv: 0xcbf2_9ce4_8422_2325, ..Report::default() },
            err: None,
            colour: None,
            colour_fixed: false,
            planes_size: None,
            planes: 0,
            created: Vec::new(),
            fragmented: o.fragmented,
            fx: None,
        }
    }

    /// The PCM's (rate, channels) the `PcmSink` road writes ([`crate::drive`] sets it from `Renderer::format`).
    pub fn set_audio_fmt(&mut self, fmt: Option<(u32, u16)>) {
        self.audio_fmt = fmt;
    }
    /// The PCM format the `PcmSink` road writes.
    pub(crate) fn held_fmt(&self) -> Option<(u32, u16)> {
        self.audio_fmt
    }
    /// What has been written so far.
    pub fn report(&self) -> &Report {
        &self.report
    }
    /// Frames that entered the encoder as planes.
    pub fn planes(&self) -> u64 {
        self.planes
    }
    /// PCM frames the sink holds (before the video track exists, and short of a packet): never a coded unit.
    pub fn held(&self) -> usize {
        let ch = self.afmt.map_or(1, |(_, c)| c.max(1) as usize);
        let carry = self.stream.as_ref().map_or(0, |s| s.carry.len());
        (self.pcm.len() + carry) / ch
    }
    /// True once an error is latched.
    pub fn failed(&self) -> bool {
        self.err.is_some()
    }
    /// The latched error, taken.
    pub fn take_fail(&mut self) -> Option<Fail<F::Error>> {
        self.err.take()
    }
    /// Latch `e` as the first error.
    pub fn fail(&mut self, e: Fail<F::Error>) {
        self.err.get_or_insert(e);
    }

    /// Create `name`; `whole`: usable as it stands from now on (a per-frame file is marked so after its write).
    fn create(&mut self, name: String, whole: bool) -> Result<F::File, Fail<F::Error>> {
        let f = self.files.create(&name).map_err(Fail::Write)?;
        self.created.push((name, whole, false));
        Ok(f)
    }

    /// The `i`-th file created is whole: it takes its name (SAFESAVE).
    fn keep(&mut self, i: usize) -> Result<(), F::Error> {
        let c = &mut self.created[i];
        if !c.2 {
            self.files.keep(&c.0)?;
            c.2 = true;
        }
        Ok(())
    }

    /// The last created file's state.
    fn mark_whole(&mut self, whole: bool) {
        if let Some(c) = self.created.last_mut() {
            c.1 = whole;
        }
    }

    /// File `name`'s state.
    fn mark(&mut self, name: &str, whole: bool) {
        if let Some(c) = self.created.iter_mut().find(|c| c.0 == name) {
            c.1 = whole;
        }
    }

    fn store(&mut self, units: Vec<Access>) -> Result<(), Fail<F::Error>> {
        for u in units {
            match self.video.layout() {
                Layout::FilePerFrame(ext) => {
                    let mut f = self.create(format!("{:06}.{ext}", self.units), false)?;
                    f.write_at(0, &u.data).map_err(Fail::Write)?;
                    drop(f);
                    self.mark_whole(true);
                    self.keep(self.created.len() - 1).map_err(Fail::Write)?; // now, so that no handle stays open for it
                    self.report.files += 1;
                    self.report.bytes += u.data.len() as u64;
                }
                Layout::OneFile(ext) => {
                    if self.one.is_none() {
                        let file = self.create(format!("video.{ext}"), true)?;
                        self.one = Some(Appended { file, end: 0 });
                        self.report.files += 1;
                    }
                    if let Err(e) = self.one.as_mut().expect("opened above").push(&u.data) {
                        self.mark(&format!("video.{ext}"), false); // a frame cut short: not whole
                        return Err(Fail::Write(e));
                    }
                    self.report.bytes += u.data.len() as u64;
                }
                Layout::Mp4 => {
                    let i = self.units as i64;
                    let (dts, pts) = u.time.unwrap_or((i, i));
                    self.stream_begin()?;
                    let st = self.stream.as_mut().expect("begun above");
                    let vi = match st.video {
                        Some(v) => v,
                        None => {
                            let c = self.video.config();
                            let id = st.mux.track(build::coded_video_spec(1, c.fourcc, c.config_box, c.config, self.size.0 as u16, self.size.1 as u16, self.tb))?;
                            *st.video.insert(id)
                        }
                    };
                    st.mux.push(vi, build::coded_video_sample(self.tb, u.keyframe, u.data, dts, pts))?;
                    st.video_units += 1;
                    if !self.pcm.is_empty() {
                        let held = core::mem::take(&mut self.pcm);
                        let (rate, ch) = self.afmt.expect("PCM held with its format");
                        self.stream_pcm(rate, ch, &held, false)?;
                    }
                }
            }
            self.units += 1;
        }
        Ok(())
    }

    /// The muxed file and its muxer, at the first sample (the Matroska Chapters before any Cluster). Not whole until
    /// [`Export::finish`] writes its moov / Tracks.
    fn stream_begin(&mut self) -> Result<(), Fail<F::Error>> {
        if self.stream.is_some() {
            return Ok(());
        }
        let name = format!("{}.{}", self.stem(), self.container.ext());
        let file = self.create(name, false)?;
        let frag = self.fragmented && self.container == build::Container::Mp4;
        let mut mux = if frag { MuxStream::begin_fragmented(Out(file), build::FragRule::default())? } else { MuxStream::begin(self.container, Out(file))? };
        if let MuxStream::Mkv(m) = &mut mux {
            m.chapters(&self.chapters)?;
        }
        if frag {
            // STREAM-FMP4 (SR1406): the moov is written at the first fragment, so what it carries is stated now: the colour
            // (fixed at the first frame, before its unit), the btrt from the encoder's hint with the asked rate as its
            // average, the chapters, the AAC priming edit (its duration 0: the length is not known yet).
            let x = self.moov_first_extras();
            mux.extras_first(&x)?;
            self.fx = Some(x);
        }
        self.stream = Some(Streamed { mux, video: None, audio: None, video_units: 0, audio_samples: 0, biggest: 0, carry: Vec::new(), aac: None });
        Ok(())
    }

    /// STREAM-FMP4 (SR1406): the extras a fragmented moov carries, known before its first fragment.
    fn moov_first_extras(&self) -> build::Mp4Extras {
        let mut x = build::Mp4Extras::default();
        if self.video.layout() == Layout::Mp4 {
            x.colour.extend(self.colour.map(|c| (1, c)));
            if let (Some((buffer, max)), Some(kbps)) = (self.video.bitrate_hint(), self.video.bitrate_kbps()) {
                let avg = kbps.saturating_mul(1000);
                x.btrt.push((1, (buffer, if max == 0 { avg } else { max }, avg)));
            }
        }
        x.chapters = self.chapters.clone();
        if let AudioOut::Aac(_) = self.audio {
            x.edit_lists.push(build::mp4a_edit_list(self.audio_id(), 1, audio_core::aac::enc::PRIMING, 0));
        }
        x
    }

    /// `movie` (a video track and an audio track asked), `video`, or `audio`: the muxed file's stem (the host's names).
    fn stem(&self) -> &'static str {
        match (self.video.layout() == Layout::Mp4, matches!(self.audio, AudioOut::Mp4 | AudioOut::Aac(_))) {
            (true, true) => "movie",
            (true, false) => "video",
            (false, _) => "audio",
        }
    }

    fn audio_id(&self) -> u32 {
        if self.video.layout() == Layout::Mp4 { 2 } else { 1 }
    }

    /// Frames into the audio track as they come (`end`: the last partial packet / the AAC flush).
    fn stream_pcm(&mut self, rate: u32, ch: u16, pcm: &[i16], end: bool) -> Result<(), Fail<F::Error>> {
        let id = self.audio_id();
        if self.video.layout() == Layout::Mp4 && self.stream.as_ref().is_none_or(|s| s.video.is_none()) && !end {
            self.pcm.extend_from_slice(pcm); // the video track is declared first (id 1): the PCM waits for its first unit
            return Ok(());
        }
        self.stream_begin()?;
        let audio = self.audio;
        // STREAM-FMP4 (SR1406): a fragmented moov states the AAC entry before any unit: its biggest unit the ISO frame
        // bound (6144 bits a channel), so its maxBitrate is the bound too; the progressive file restates it at finish.
        let bound = if self.fx.is_some() { 768 * ch.max(1) as u32 } else { 0 };
        let st = self.stream.as_mut().expect("begun above");
        let chn = ch.max(1) as usize;
        let push = |st: &mut Streamed<F::File>, spec: &dyn Fn() -> build::TrackSpec, s: build::SampleSpec| -> Result<(), Fail<F::Error>> {
            let i = match st.audio {
                Some(i) => i,
                None => *st.audio.insert(st.mux.track(spec())?),
            };
            st.biggest = st.biggest.max(s.data.len() as u32);
            st.mux.push(i, s)?;
            st.audio_samples += 1;
            Ok(())
        };
        match audio {
            AudioOut::Aac(kbps) => {
                let bps = kbps.saturating_mul(1000);
                if st.aac.is_none() {
                    st.aac = Some(audio_core::aac::enc::Encoder::new(rate, ch, bps).map_err(|e| Fail::Codec(Codec::Aac(e)))?);
                }
                let enc = st.aac.as_mut().expect("made above");
                let mut units = enc.encode(pcm);
                if end {
                    units.extend(enc.flush());
                }
                let asc = enc.asc();
                for u in units {
                    let i = st.audio_samples;
                    push(st, &|| build::mp4a_spec(id, rate, ch, &asc, bound, bps), build::mp4a_sample(i, u.data))?;
                }
            }
            _ => {
                st.carry.extend_from_slice(pcm);
                let whole = 1024 * chn;
                let mut at = 0usize;
                while st.carry.len() - at >= whole || (end && at < st.carry.len()) {
                    let stop = (at + whole).min(st.carry.len());
                    let s = build::pcm16_sample(st.audio_samples * 1024, &st.carry[at..stop], ch);
                    at = stop;
                    push(st, &|| build::pcm16_spec(id, rate, ch), s)?;
                }
                st.carry.drain(..at);
            }
        }
        Ok(())
    }

    fn frame_inner(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<(), Fail<F::Error>> {
        for &b in rgba {
            self.report.fnv = (self.report.fnv ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
        let (ow, oh) = self.video.out_size(w, h);
        self.size = self.video.coded_size(ow, oh);
        if !self.colour_fixed {
            self.colour = self.video.colour(self.reels);
            self.colour_fixed = true;
        }
        let units = self.video.encode(w, h, rgba)?;
        self.store(units)?;
        self.report.frames += 1;
        Ok(())
    }

    /// Interleaved PCM16 at `rate` x `ch`.
    pub fn pcm(&mut self, rate: u32, ch: u16, s: &[i16]) {
        if self.err.is_none() {
            if let Err(e) = self.pcm_inner(rate, ch, s) {
                self.err = Some(e);
            }
        }
    }

    fn pcm_inner(&mut self, rate: u32, ch: u16, s: &[i16]) -> Result<(), Fail<F::Error>> {
        self.afmt.get_or_insert((rate, ch));
        crate::options::aac_cap_check(self.audio, rate, ch)?;
        let n = (s.len() / ch.max(1) as usize) as u64;
        self.report.pcm_frames += n;
        match self.audio {
            AudioOut::None => {}
            AudioOut::Mp4 | AudioOut::Aac(_) => self.stream_pcm(rate, ch, s, false)?,
            AudioOut::Wav => {
                if self.wav.is_none() {
                    // whole as it stands: a `data` size 0 reads to the end of the file (demux_core wav.rs, SR920)
                    let file = self.create(String::from("audio.wav"), true)?;
                    let mut out = Appended { file, end: 0 };
                    if let Err(e) = out.push(&wav_header(rate, ch, 0)) {
                        self.mark("audio.wav", false);
                        return Err(Fail::Write(e));
                    }
                    self.wav = Some(Wav { out, rate, channels: ch, frames: 0 });
                }
                let wav = self.wav.as_mut().expect("opened above");
                let bytes: Vec<u8> = s.iter().flat_map(|x| x.to_le_bytes()).collect();
                if let Err(e) = wav.out.push(&bytes) {
                    self.mark("audio.wav", false); // a frame cut short: not whole
                    return Err(Fail::Write(e));
                }
                wav.frames += n;
            }
        }
        Ok(())
    }

    /// Flush the encoder, close the files (the sidecar, the WAV header, the muxed file's moov / Tracks) and report. On a
    /// refusal the export stays, so the face can [`Export::stop`] it by the cause ([`Why::of`]).
    pub fn finish(&mut self) -> Result<Report, Fail<F::Error>> {
        if let Some(e) = self.err.take() {
            return Err(e);
        }
        let tb = self.tb;
        let tail = self.video.flush()?;
        self.store(tail)?;
        if self.one.is_some() {
            if let Layout::OneFile(ext) = self.video.layout() {
                let c = self.video.config();
                let json = format!(
                    "{{\"format\":\"{ext}\",\"fourcc\":\"{}\",\"w\":{},\"h\":{},\"fps_num\":{},\"fps_den\":{},\"frames\":{}}}\n",
                    String::from_utf8_lossy(&c.fourcc),
                    self.size.0,
                    self.size.1,
                    tb.den,
                    tb.num,
                    self.units
                );
                let mut f = self.create(String::from("video.json"), false)?;
                f.write_at(0, json.as_bytes()).map_err(Fail::Write)?;
                self.mark_whole(true);
                self.report.files += 1;
                self.report.bytes += json.len() as u64;
            }
        }
        if let Some(mut wav) = self.wav.take() {
            wav.out.file.write_at(0, &wav_header(wav.rate, wav.channels, wav.frames)).map_err(Fail::Write)?;
            self.report.files += 1;
            self.report.bytes += 44 + wav.frames * wav.channels as u64 * 2;
        }
        self.finish_stream()?;
        self.one = None;
        for i in 0..self.created.len() {
            self.keep(i).map_err(Fail::Write)?;
        }
        Ok(self.report)
    }

    /// The muxed file's end: the held PCM and the last packet / the AAC flush, the AAC entry restated and its priming
    /// edit, the colour, btrt and chapters, then the moov (MP4) or the Cues and Tracks (Matroska): whole from then on.
    fn finish_stream(&mut self) -> Result<(), Fail<F::Error>> {
        if let Some((rate, ch)) = self.afmt.filter(|_| matches!(self.audio, AudioOut::Mp4 | AudioOut::Aac(_))) {
            let held = core::mem::take(&mut self.pcm);
            self.stream_pcm(rate, ch, &held, true)?;
        }
        let Some(st) = self.stream.as_ref() else { return Ok(()) };
        if let Some(x) = self.fx.take() {
            // STREAM-FMP4 (SR1406): the moov is out; finish writes the last fragment and the mfra with the same extras.
            let Streamed { mux, .. } = self.stream.take().expect("seen above");
            let (_, len) = mux.finish(&build::Mp4Options::default(), &x)?;
            let name = format!("{}.{}", self.stem(), self.container.ext());
            self.mark(&name, true);
            self.report.files += 1;
            self.report.bytes += len;
            return Ok(());
        }
        let (vb, vn) = (st.mux.video_bytes(), st.video_units);
        let mut x = build::Mp4Extras::default();
        if self.video.layout() == Layout::Mp4 {
            x.colour.extend(self.colour.map(|c| (1, c)));
            x.btrt.extend(self.btrt(vb, vn));
        }
        x.chapters = core::mem::take(&mut self.chapters);
        let id = self.audio_id();
        let audio = self.audio;
        let frames = self.report.pcm_frames;
        let Streamed { mut mux, audio: atrack, biggest, aac, .. } = self.stream.take().expect("seen above");
        if let (AudioOut::Aac(kbps), Some(i), Some(enc), Some((rate, ch))) = (audio, atrack, aac.as_ref(), self.afmt) {
            let bps = kbps.saturating_mul(1000);
            mux.respec(i, build::mp4a_spec(id, rate, ch, &enc.asc(), biggest, bps))?;
            x.edit_lists.push(build::mp4a_edit_list(id, rate, audio_core::aac::enc::PRIMING, frames));
        }
        let (_, len) = mux.finish(&build::Mp4Options::default(), &x)?;
        let name = format!("{}.{}", self.stem(), self.container.ext());
        self.mark(&name, true);
        self.report.files += 1;
        self.report.bytes += len;
        Ok(())
    }

    /// The video track's `btrt` from the encoder's hint: avg = floor(coded bits x `tb.den` / (frames x `tb.num`)).
    fn btrt(&self, bytes: u64, n: u64) -> Option<(u32, (u32, u32, u32))> {
        let (buffer, max) = self.video.bitrate_hint()?;
        let ticks = n as u128 * self.tb.num.max(1) as u128;
        let avg = if ticks == 0 { 0 } else { (bytes as u128 * 8 * self.tb.den as u128 / ticks).min(u32::MAX as u128) as u32 };
        let max = if max == 0 { avg } else { max };
        if buffer == 0 && max == 0 && avg == 0 {
            return None;
        }
        Some((1, (buffer, max, avg)))
    }

    /// An export that will not finish, by `why` (the one rule, the module doc): Cancelled / Failed leave every file
    /// whole as it stands and remove the rest; WriteFailed removes everything this export created. The first removal
    /// refused is returned.
    pub fn stop(mut self, why: Why) -> Result<Left, F::Error> {
        // STREAM-FMP4 (SR1406): a fragmented movie with a fragment written is whole up to it (the held one is dropped).
        let mut movie = None;
        if let Some(st) = self.stream.as_ref().filter(|s| s.mux.fragments() > 0) {
            let name = format!("{}.{}", self.stem(), self.container.ext());
            movie = Some((name.clone(), st.mux.written_ns()));
            self.mark(&name, true);
        }
        self.stream = None;
        self.one = None;
        self.wav = None;
        let mut left = Left::default();
        let mut removed_bytes = Some(0u64);
        for (name, whole, kept) in core::mem::take(&mut self.created) {
            if whole && why != Why::WriteFailed {
                if !kept {
                    self.files.keep(&name)?;
                }
                left.kept.push(name);
            } else {
                removed_bytes = removed_bytes.zip(self.files.len(&name)).map(|(a, b)| a + b);
                self.files.remove(&name)?;
                left.removed.push(name);
            }
        }
        left.movie = movie.filter(|(n, _)| left.kept.contains(n));
        left.written_removed = removed_bytes.filter(|_| why == Why::WriteFailed && !left.removed.is_empty());
        Ok(left)
    }
}

impl<F: Files> FrameSink for Export<F> {
    fn present(&mut self, _out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        if self.err.is_none() {
            if let Err(e) = self.frame_inner(w, h, rgba) {
                self.err = Some(e);
            }
        }
    }
    fn stop(&self) -> bool {
        self.err.is_some()
    }
    fn takes_planes(&self) -> bool {
        self.video.takes_planes()
    }
    fn present_planes(&mut self, _out_t: i64, p: &Planes) -> bool {
        if self.err.is_some() {
            return true;
        }
        if *self.planes_size.get_or_insert((p.w, p.h)) != (p.w, p.h) {
            return false; // RENDER-SIZE-FOLLOW (SR1464): another size than the track's: the RGBA road (fitted), never misread
        }
        if !self.colour_fixed {
            self.colour = self.video.colour_planes(self.reels, p);
            self.colour_fixed = true;
        }
        let Some(r) = self.video.encode_planes(p) else { return false };
        let (ow, oh) = self.video.out_size(p.w, p.h);
        self.size = self.video.coded_size(ow, oh);
        match r.map_err(Fail::Codec).and_then(|u| self.store(u)) {
            Ok(()) => {
                self.report.frames += 1;
                self.planes += 1;
            }
            Err(e) => self.err = Some(e),
        }
        true
    }
}

impl<F: Files> PcmSink for Export<F> {
    fn write(&mut self, _at: u64, pcm: &[i16]) -> usize {
        let (rate, ch) = self.audio_fmt.unwrap_or((0, 1));
        self.pcm(rate, ch, pcm);
        pcm.len() / ch.max(1) as usize
    }
}
