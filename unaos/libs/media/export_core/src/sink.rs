// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365): THE export sink. `Mux::AtFinish` is Stria's host `ExportSink` moved byte for byte (NLE5 SR204,
//! NLE5B SR206, H264ENCCOLOURHOST SR377, H264ENCHRDMP4 SR720, STRIACHAPTERSMP4 SR9076, NLE6EXPORTMKV B966, NLE6EXPORTAAC
//! B960): the coded units and the PCM held, ONE `build::mux` at finish. `Mux::Stream` is the kernel export's road moved
//! (NLE6EXPORTONE B963, NLE6EXPORTSTREAMPCM B976): ONE `build::MuxStream`, each unit written as it comes, PCM16 in 1024-
//! frame packets, AAC through the one encoder, the AAC entry restated and its priming edit at finish. The per-frame files
//! (PNG), the one appended file (raw / I420 / Y4M) and its `video.json`, and the WAV are written as they come on both.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use demux_core::Timebase;
use demux_core::build::{self, MuxStream, Sink};
use timeline_core::render::{FrameSink, PcmSink, Planes};

use crate::{Access, AudioOut, Codec, Colour, Encoder, Fail, Files, Layout, Mux, Options, Report};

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

/// `Mux::Stream`'s state.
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

/// THE export sink over the face's [`Files`]. Errors are latched: the first one stops the render ([`FrameSink::stop`])
/// and [`Export::finish`] returns it.
pub struct Export<F: Files> {
    files: F,
    video: Box<dyn Encoder>,
    audio: AudioOut,
    container: build::Container,
    mux: Mux,
    chapters: Vec<(i64, String, Option<i64>)>,
    reels: (u8, u8),
    audio_fmt: Option<(u32, u16)>,
    tb: Timebase,
    one: Option<Appended<F::File>>,
    wav: Option<Wav<F::File>>,
    /// `Mux::AtFinish`: the PCM and every unit, muxed at finish. `Mux::Stream`: the PCM met before the file exists only.
    pcm: Vec<i16>,
    samples: Vec<(bool, Vec<u8>, Option<(i64, i64)>)>,
    stream: Option<Streamed<F::File>>,
    afmt: Option<(u32, u16)>,
    size: (u32, u32),
    units: u64,
    report: Report,
    err: Option<Fail<F::Error>>,
    colour: Option<Colour>,
    colour_fixed: bool,
    planes: u64,
    /// Every file this export created (for [`Export::abandon`]).
    created: Vec<String>,
}

impl<F: Files> Export<F> {
    /// Export into `files` with `o`; `tb` the timeline's time base (`1/fps`: the video track's timescale, the sidecar's rate).
    pub fn new(files: F, o: Options, tb: Timebase) -> Export<F> {
        Export {
            files,
            video: o.video,
            audio: o.audio,
            container: o.container,
            mux: o.mux,
            chapters: o.chapters,
            reels: o.reels,
            audio_fmt: o.audio_fmt,
            tb,
            one: None,
            wav: None,
            pcm: Vec::new(),
            samples: Vec::new(),
            stream: None,
            afmt: None,
            size: (0, 0),
            units: 0,
            report: Report { fnv: 0xcbf2_9ce4_8422_2325, ..Report::default() },
            err: None,
            colour: None,
            colour_fixed: false,
            planes: 0,
            created: Vec::new(),
        }
    }

    /// The PCM's (rate, channels) the `PcmSink` road writes ([`crate::drive`] sets it from `Renderer::format`).
    pub fn set_audio_fmt(&mut self, fmt: Option<(u32, u16)>) {
        self.audio_fmt = fmt;
    }
    /// The time base (the host's door names it at its finish).
    pub fn set_tb(&mut self, tb: Timebase) {
        self.tb = tb;
    }
    /// What has been written so far.
    pub fn report(&self) -> &Report {
        &self.report
    }
    /// Frames that entered the encoder as planes.
    pub fn planes(&self) -> u64 {
        self.planes
    }
    /// Coded units and PCM frames the sink holds for a mux at finish (0 and less than a packet on `Mux::Stream`).
    pub fn held(&self) -> (usize, usize) {
        let ch = self.afmt.map_or(1, |(_, c)| c.max(1) as usize);
        let carry = self.stream.as_ref().map_or(0, |s| s.carry.len());
        (self.samples.len(), (self.pcm.len() + carry) / ch)
    }
    /// True once an error is latched.
    pub fn failed(&self) -> bool {
        self.err.is_some()
    }
    /// The PCM format the `PcmSink` road writes.
    pub(crate) fn held_fmt(&self) -> Option<(u32, u16)> {
        self.audio_fmt
    }
    /// The latched error, taken.
    pub fn take_fail(&mut self) -> Option<Fail<F::Error>> {
        self.err.take()
    }
    /// Latch `e` as the first error (a face's cancel).
    pub fn fail(&mut self, e: Fail<F::Error>) {
        self.err.get_or_insert(e);
    }

    fn create(&mut self, name: String) -> Result<F::File, Fail<F::Error>> {
        let f = self.files.create(&name).map_err(Fail::Write)?;
        self.created.push(name);
        Ok(f)
    }

    fn store(&mut self, units: Vec<Access>) -> Result<(), Fail<F::Error>> {
        for u in units {
            match self.video.layout() {
                Layout::FilePerFrame(ext) => {
                    let mut f = self.create(format!("{:06}.{ext}", self.units))?;
                    f.write_at(0, &u.data).map_err(Fail::Write)?;
                    self.report.files += 1;
                    self.report.bytes += u.data.len() as u64;
                }
                Layout::OneFile(ext) => {
                    if self.one.is_none() {
                        let file = self.create(format!("video.{ext}"))?;
                        self.one = Some(Appended { file, end: 0 });
                        self.report.files += 1;
                    }
                    self.one.as_mut().expect("opened above").push(&u.data).map_err(Fail::Write)?;
                    self.report.bytes += u.data.len() as u64;
                }
                Layout::Mp4 if self.mux == Mux::AtFinish => self.samples.push((u.keyframe, u.data, u.time)),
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

    /// `Mux::Stream`: the file and the muxer, at the first sample (the Matroska Chapters before any Cluster).
    fn stream_begin(&mut self) -> Result<(), Fail<F::Error>> {
        if self.stream.is_some() {
            return Ok(());
        }
        let name = format!("{}.{}", self.stem(), self.container.ext());
        let file = self.create(name)?;
        let mut mux = MuxStream::begin(self.container, Out(file))?;
        if let MuxStream::Mkv(m) = &mut mux {
            m.chapters(&self.chapters)?;
        }
        self.stream = Some(Streamed { mux, video: None, audio: None, video_units: 0, audio_samples: 0, biggest: 0, carry: Vec::new(), aac: None });
        Ok(())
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

    /// `Mux::Stream`: frames into the audio track as they come (`end`: the last partial packet / the AAC flush).
    fn stream_pcm(&mut self, rate: u32, ch: u16, pcm: &[i16], end: bool) -> Result<(), Fail<F::Error>> {
        let id = self.audio_id();
        if self.video.layout() == Layout::Mp4 && self.stream.as_ref().is_none_or(|s| s.video.is_none()) && !end {
            self.pcm.extend_from_slice(pcm); // the video track is declared first (id 1): the PCM waits for its first unit
            return Ok(());
        }
        self.stream_begin()?;
        let audio = self.audio;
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
                    push(st, &|| build::mp4a_spec(id, rate, ch, &asc, 0, bps), build::mp4a_sample(i, u.data))?;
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

    /// Interleaved PCM16 at `rate` x `ch` (the host's door; the `PcmSink` road calls it with [`Export::set_audio_fmt`]'s).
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
            AudioOut::Mp4 | AudioOut::Aac(_) if self.mux == Mux::AtFinish => self.pcm.extend_from_slice(s),
            AudioOut::Mp4 | AudioOut::Aac(_) => self.stream_pcm(rate, ch, s, false)?,
            AudioOut::Wav => {
                if self.wav.is_none() {
                    let file = self.create(String::from("audio.wav"))?;
                    let mut out = Appended { file, end: 0 };
                    out.push(&wav_header(rate, ch, 0)).map_err(Fail::Write)?;
                    self.wav = Some(Wav { out, rate, channels: ch, frames: 0 });
                }
                let wav = self.wav.as_mut().expect("opened above");
                let bytes: Vec<u8> = s.iter().flat_map(|x| x.to_le_bytes()).collect();
                wav.out.push(&bytes).map_err(Fail::Write)?;
                wav.frames += n;
            }
        }
        Ok(())
    }

    /// Flush the encoder, close the files (the sidecar, the WAV header, the muxed file) and report.
    pub fn finish(mut self) -> Result<Report, Fail<F::Error>> {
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
                let mut f = self.create(String::from("video.json"))?;
                f.write_at(0, json.as_bytes()).map_err(Fail::Write)?;
                self.report.files += 1;
                self.report.bytes += json.len() as u64;
            }
        }
        if let Some(mut wav) = self.wav.take() {
            wav.out.file.write_at(0, &wav_header(wav.rate, wav.channels, wav.frames)).map_err(Fail::Write)?;
            self.report.files += 1;
            self.report.bytes += 44 + wav.frames * wav.channels as u64 * 2;
        }
        match self.mux {
            Mux::AtFinish => self.finish_at_end(tb)?,
            Mux::Stream => self.finish_stream(tb)?,
        }
        Ok(self.report)
    }

    /// The extras every muxed file carries: the video's colour and btrt (track 1), the chapters.
    fn extras(&mut self, video_bytes: u64, video_units: u64) -> build::Mp4Extras {
        let mut x = build::Mp4Extras::default();
        if self.video.layout() == Layout::Mp4 {
            x.colour.extend(self.colour.map(|c| (1, c)));
            x.btrt.extend(self.btrt(video_bytes, video_units));
        }
        x.chapters = core::mem::take(&mut self.chapters);
        x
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

    fn finish_at_end(&mut self, tb: Timebase) -> Result<(), Fail<F::Error>> {
        let movie = self.video.layout() == Layout::Mp4;
        let bytes: u64 = self.samples.iter().map(|(_, d, _)| d.len() as u64).sum();
        let mut extras = self.extras(bytes, self.samples.len() as u64);
        let id = self.audio_id();
        let audio = match (self.audio, self.afmt) {
            (AudioOut::Mp4, Some((rate, ch))) => Some(build::pcm16_track(id, rate, ch, &self.pcm, 1024)),
            (AudioOut::Aac(kbps), Some((rate, ch))) => {
                let (t, edit) = aac_track(id, rate, ch, &self.pcm, kbps)?;
                extras.edit_lists.push(edit);
                Some(t)
            }
            _ => None,
        };
        let mut tracks: Vec<build::MediaTrack> = Vec::new();
        if movie {
            let c = self.video.config();
            let spec = build::coded_video_spec(1, c.fourcc, c.config_box, c.config, self.size.0 as u16, self.size.1 as u16, tb);
            let units = core::mem::take(&mut self.samples).into_iter().enumerate().map(|(i, (k, data, time))| {
                let (dts, pts) = time.unwrap_or((i as i64, i as i64));
                (k, data, dts, pts)
            });
            tracks.push(build::coded_video_track(spec, tb, units));
        }
        tracks.extend(audio);
        if !tracks.is_empty() {
            let name = format!("{}.{}", self.stem(), self.container.ext());
            let file = build::mux(&tracks, self.container, &extras)?;
            let mut f = self.create(name)?;
            f.write_at(0, &file).map_err(Fail::Write)?;
            self.report.files += 1;
            self.report.bytes += file.len() as u64;
        }
        Ok(())
    }

    fn finish_stream(&mut self, _tb: Timebase) -> Result<(), Fail<F::Error>> {
        if let Some((rate, ch)) = self.afmt.filter(|_| matches!(self.audio, AudioOut::Mp4 | AudioOut::Aac(_))) {
            let held = core::mem::take(&mut self.pcm);
            self.stream_pcm(rate, ch, &held, true)?;
        }
        let Some(st) = self.stream.as_ref() else { return Ok(()) };
        let (vb, vn) = (st.mux.video_bytes(), st.video_units);
        let mut extras = self.extras(vb, vn);
        let id = self.audio_id();
        let audio = self.audio;
        let frames = self.report.pcm_frames;
        let st = self.stream.take().expect("seen above");
        let Streamed { mut mux, audio: atrack, biggest, aac, .. } = st;
        if let (AudioOut::Aac(kbps), Some(i), Some(enc), Some((rate, ch))) = (audio, atrack, aac.as_ref(), self.afmt) {
            let bps = kbps.saturating_mul(1000);
            mux.respec(i, build::mp4a_spec(id, rate, ch, &enc.asc(), biggest, bps))?;
            extras.edit_lists.push(build::mp4a_edit_list(id, rate, audio_core::aac::enc::PRIMING, frames));
        }
        let (_, len) = mux.finish(&build::Mp4Options::default(), &extras)?;
        self.report.files += 1;
        self.report.bytes += len;
        Ok(())
    }

    /// A failed or stopped export: every file it created removed (none on [`crate::Discard`]); the first refusal returned.
    pub fn abandon(mut self) -> Result<(), F::Error> {
        self.stream = None;
        self.one = None;
        self.wav = None;
        for name in core::mem::take(&mut self.created) {
            self.files.remove(&name)?;
        }
        Ok(())
    }
}

/// Interleaved PCM16 as an `mp4a` AAC-LC track `id` through audio_core's encoder, and the edit list that trims its
/// priming to the PCM's own length.
fn aac_track<E>(id: u32, rate: u32, ch: u16, pcm: &[i16], kbps: u32) -> Result<(build::MediaTrack, (u32, Vec<(u32, i64, i32)>)), Fail<E>> {
    use audio_core::aac::enc::{Encoder, PRIMING};
    let mut enc = Encoder::new(rate, ch, kbps.saturating_mul(1000)).map_err(|e| Fail::Codec(Codec::Aac(e)))?;
    let mut units = enc.encode(pcm);
    units.extend(enc.flush());
    let frames = (pcm.len() / ch.max(1) as usize) as u64;
    let track = build::mp4a_track(id, rate, ch, &enc.asc(), units.into_iter().map(|u| u.data).collect(), kbps.saturating_mul(1000));
    Ok((track, build::mp4a_edit_list(id, rate, PRIMING, frames)))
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
