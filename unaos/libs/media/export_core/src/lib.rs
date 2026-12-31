// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — shared-core. THE editor export (STRIAEXPORT, LEDGER SR1365): one `no_std` + `alloc` sink both faces
//! link — Stria's host export (`handlers/stria/src/nle_export.rs`, its face over `nle::render`) and the UnaOS ring-3 app
//! STRIA.ELF (through [`drive`] over `timeline_core::render`). It owns no codec and no container: H.264 is h264enc_core's
//! `rgba::RgbaEncoder`, PNG pixel_core's `encode_rgba`, AAC audio_core's `aac::enc::Encoder`, the files demux_core's
//! `build::mux` (one-shot) and `build::MuxStream` (streamed), the colour rule yuv_core's `pick`.
//!
//! * The face supplies [`Files`]: a directory whose every file is a demux_core `build::Sink` (bytes at an offset).
//!   The host's is `std::fs`; ring 3's `SYS_PATH_WRITE`; [`Discard`] writes nothing (a two-pass export's first pass).
//! * [`Export`] implements `timeline_core::render::{FrameSink, PcmSink}`. ONE file road on both faces (STRIAEXPORT C3,
//!   SR1377): demux_core's `build::MuxStream`, each unit written as it comes (no coded unit held), the moov / Cues at the
//!   end. An export that does not finish is [`Export::stop`]ped by [`Why`] it stopped: the one rule for what is left.
//! * THE PLANES PATH: an unmixed 8-bit 4:2:0 picture the renderer offers (`FrameSink::present_planes`) enters the H.264
//!   encoder as planes when its colour is the file's (fixed at the first frame, [`colour`]); anything else is RGBA.
//! * Memory, two-pass and the ring-3 call table: `docs/dev/evidence/wave36-seat/striaexport/`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod colour;
mod drive;
mod enc;
pub mod fit; // STRIAEXPORT-FIT (SR1459): THE one question before the first byte: will it fit where it is going
mod options;
mod sink;
pub mod words; // STRIAEXPORT-WORDS (SR1418): THE export word table and its one parse

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub use demux_core::build::Container;
pub use demux_core::colour::Colour;
pub use drive::{DriveFail, drive};
pub use enc::{H264Encoder, HalfSize, I420Raw, PngSequence, RGBA_COLOUR, RawSequence, Scaled, Y4m, half_size, scaled, scaled_size};
pub use h264enc_core::rc::{Pass2Opts, PicStat};
pub use options::{H264Opts, aac_cap_check, aac_ceiling, aac_max_bitrate, h264_with, pass2_of, video_named, video_named_with};
pub use sink::{Export, Left, Why, wav_header};
pub use timeline_core::render::Planes;

/// One encoded unit: a whole PNG, a raw frame, or one H.264 access unit as an MP4 sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub keyframe: bool,
    pub data: Vec<u8>,
    /// (dts, pts) in frames when the encoder reorders; None = output order, unit i at i.
    pub time: Option<(i64, i64)>,
}

/// What a sample entry needs to carry the stream (`build::TrackSpec`'s `fourcc`, `config_box`, `config`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoConfig {
    pub fourcc: [u8; 4],
    pub config_box: Option<[u8; 4]>,
    pub config: Vec<u8>,
}

/// Where an encoder's units are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// One file per unit, `%06d.<ext>` (the frame ordinal from 0).
    FilePerFrame(&'static str),
    /// Every unit appended to `video.<ext>`, with a `video.json` sidecar.
    OneFile(&'static str),
    /// Every unit one sample of the muxed file's video track: `movie.<ext>` with an audio track, else `video.<ext>`.
    Mp4,
}

/// A codec's refusal, in its own words.
#[derive(Debug)]
pub enum Codec {
    Png(pixel_core::png::encode::PngError),
    H264(h264enc_core::Error),
    /// The AAC encoder refused the stream (its rate or channel count).
    Aac(audio_core::Error),
    /// STRIAAACRATECAP (SR9867): `aac:<kbps>` above the mix's AAC-LC cap.
    AacCap { kbps: u32, cap_kbps: u32, rate: u32, channels: u16 },
}

impl fmt::Display for Codec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Codec::Png(e) => write!(f, "png: {e:?}"),
            Codec::H264(e) => write!(f, "{e}"),
            Codec::Aac(e) => write!(f, "aac: {e:?}"),
            Codec::AacCap { kbps, cap_kbps, rate, channels } => write!(f, "aac: aac:{kbps} is above the AAC-LC cap of {cap_kbps} kb/s for {channels} channel{} at {rate} Hz (6144 bits a channel a frame)", if *channels == 1 { "" } else { "s" }),
        }
    }
}

/// Why an export stopped: the face's file (`Write`, its own error), a codec, or demux_core's words for the container.
#[derive(Debug)]
pub enum Fail<E> {
    Write(E),
    Codec(Codec),
    /// demux_core's refusal, verbatim (a codec Matroska does not write, an edit list under Matroska).
    Mux(String),
}

impl<E: fmt::Display> fmt::Display for Fail<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fail::Write(e) => write!(f, "the export could not write its file: {e}"),
            Fail::Codec(c) => write!(f, "{c}"),
            Fail::Mux(s) => f.write_str(s),
        }
    }
}

impl<E> From<Codec> for Fail<E> {
    fn from(c: Codec) -> Self {
        Fail::Codec(c)
    }
}

impl<E> From<String> for Fail<E> {
    fn from(s: String) -> Self {
        Fail::Mux(s)
    }
}

/// The encoder seam: RGBA frames in output order in; zero or more [`Access`] units out (an encoder with delay returns
/// them late and the rest from [`flush`](Encoder::flush)). The host names it `VideoEncoder`.
pub trait Encoder {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, Codec>;
    fn flush(&mut self) -> Result<Vec<Access>, Codec> {
        Ok(Vec::new())
    }
    fn config(&self) -> VideoConfig;
    fn layout(&self) -> Layout;
    /// Called once, before the first frame: the file's one colour (the encoder states it in its stream too); `reels` the
    /// timeline's one (primaries, transfer) pair, (2, 2) when the reels state none or differ. None = no colour stated.
    fn colour(&mut self, reels: (u8, u8)) -> Option<Colour> {
        let _ = reels;
        None
    }
    /// Read at `finish`: Some((bufferSizeDB, maxBitrate)) = the sample entry carries a `btrt`.
    fn bitrate_hint(&self) -> Option<(u32, u32)> {
        None
    }
    /// The size a `w x h` frame is encoded at (the track's).
    fn out_size(&self, w: u32, h: u32) -> (u32, u32) {
        (w, h)
    }
    /// The size the stream is coded at for a handed `width x height` frame (the track header and video.json).
    fn coded_size(&self, width: u32, height: u32) -> (u32, u32) {
        (width, height)
    }
    /// STRIAEXPORT: the encoder takes 8-bit 4:2:0 planes ([`Encoder::encode_planes`]).
    fn takes_planes(&self) -> bool {
        false
    }
    /// STRIAEXPORT: called once, before the first frame when that frame comes as planes: the file's colour from them
    /// (default: [`Encoder::colour`], the RGBA path's).
    fn colour_planes(&mut self, reels: (u8, u8), first: &Planes) -> Option<Colour> {
        let _ = first;
        self.colour(reels)
    }
    /// STRIAEXPORT: one frame as planes; None = not taken (another colour than the file's, or no planes road): the RGBA follows.
    fn encode_planes(&mut self, p: &Planes) -> Option<Result<Vec<Access>, Codec>> {
        let _ = p;
        None
    }
    /// STRIAEXPORT: the constant bit rate this encoder holds (kbit/s), for [`estimate`]; None for a quality or QP stream.
    fn bitrate_kbps(&self) -> Option<u32> {
        None
    }
}

/// Where the PCM goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioOut {
    None,
    /// `audio.wav`: RIFF/WAVE PCM16.
    Wav,
    /// One `sowt` PCM16 track (`audio.<ext>`, or `movie.<ext>` beside a video track).
    Mp4,
    /// As [`AudioOut::Mp4`], the track AAC-LC at this many kb/s.
    Aac(u32),
}

/// What an export wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    pub frames: u64,
    pub files: u64,
    pub bytes: u64,
    /// FNV-1a 64 over the RGBA frames handed (`nle render`'s fnv); a frame taken as planes adds nothing.
    pub fnv: u64,
    pub pcm_frames: u64,
    /// The render's reels on the silent audio stand-in (the face fills it).
    pub stand_in_audio: u32,
    /// SR10876: the frames that stand for lost pictures of the film: the one before them, or black (the face fills it, and says so).
    pub lost_pictures: u64,
    /// SR11083: the frames at a clip's head that show a later picture, because the clip starts inside an intra refresh (the face fills it, and says so).
    pub lead_in_pictures: u64,
}

impl Report {
    /// What an export that met a loss, or a clip that starts inside a refresh, says beside its count of frames; nothing without one.
    pub fn lost_words(&self) -> alloc::string::String {
        let lost = match self.lost_pictures {
            0 => Default::default(),
            1 => "; 1 frame stands for a lost picture of the film".into(),
            n => alloc::format!("; {n} frames stand for lost pictures of the film"),
        };
        match self.lead_in_pictures {
            0 => lost,
            1 => lost + "; 1 frame at the start shows a later picture: the clip begins mid-refresh",
            n => lost + &alloc::format!("; {n} frames at the start show a later picture: the clip begins mid-refresh"),
        }
    }
}

/// The face's directory: every file a demux_core `build::Sink`.
pub trait Files {
    type Error;
    type File: demux_core::build::Sink<Error = Self::Error>;
    /// Create (or truncate) `name`.
    fn create(&mut self, name: &str) -> Result<Self::File, Self::Error>;
    /// Remove `name` ([`Export::stop`]).
    fn remove(&mut self, name: &str) -> Result<(), Self::Error>;
    /// STRIAEXPORT-FIT (SR1459): `name`'s bytes as they stand (what a full volume's stop says it removed); `None`: not
    /// known here.
    fn len(&mut self, _name: &str) -> Option<u64> {
        None
    }
}

/// Files that are never written (a two-pass export's first pass): every write accepted and dropped.
#[derive(Debug, Default, Clone, Copy)]
pub struct Discard;

impl demux_core::build::Sink for Discard {
    type Error = core::convert::Infallible;
    fn write_at(&mut self, _off: u64, _bytes: &[u8]) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl Files for Discard {
    type Error = core::convert::Infallible;
    type File = Discard;
    fn create(&mut self, _name: &str) -> Result<Discard, Self::Error> {
        Ok(Discard)
    }
    fn remove(&mut self, _name: &str) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// The face's choices.
pub struct Options {
    pub video: alloc::boxed::Box<dyn Encoder>,
    pub audio: AudioOut,
    pub container: Container,
    /// The range's markers as (start ns from the range start, title, end ns): MP4 `chpl`, Matroska Chapters.
    pub chapters: Vec<(i64, String, Option<i64>)>,
    /// The reels' one (primaries, transfer) pair (`Timeline::reels_colour`), (2, 2) otherwise.
    pub reels: (u8, u8),
    /// The PCM's (rate, channels) when the face knows it before the first audio (`Renderer::format`): [`estimate`] and
    /// the `PcmSink` road read it; the host's road names it per call.
    pub audio_fmt: Option<(u32, u16)>,
    /// STREAM-FMP4 (SR1406): the MP4 written FRAGMENTED (`build::MuxStream::begin_fragmented`, the default rule: 1 s
    /// fragments at video keyframes, the `mfra` at the end): it can be played while it is written, and a stopped or
    /// interrupted export leaves it whole up to its last fragment. False (the default): the progressive MP4, its moov
    /// at the end. Matroska ignores it.
    pub fragmented: bool,
}

impl Options {
    /// `video` and `audio` into an MP4, no chapters, reels (2, 2).
    pub fn new(video: alloc::boxed::Box<dyn Encoder>, audio: AudioOut) -> Options {
        Options { video, audio, container: Container::Mp4, chapters: Vec::new(), reels: (2, 2), audio_fmt: None, fragmented: false }
    }
}

/// STRIAEXPORT-FIT's seam (Peter's R141: a big job checks before it starts): the bytes an export of `ticks` ticks of
/// `tb` will write, known BEFORE the run — a constant-bit-rate video's kbit/s x the duration, plus the audio (AAC its
/// kbit/s, PCM16 rate x channels x 2 from [`Options::audio_fmt`]) — the container's own boxes not counted. None when
/// the video is a quality / QP / still stream, or PCM16 with no format known.
pub fn estimate(o: &Options, ticks: u64, tb: demux_core::Timebase) -> Option<u64> {
    let ns = tb.to_ns(ticks as i64).max(0) as u128;
    let kbps_bytes = |k: u32| (k as u128 * 1000 * ns / 8 / 1_000_000_000) as u64;
    let video = kbps_bytes(o.video.bitrate_kbps()?);
    let audio = match o.audio {
        AudioOut::None => 0,
        AudioOut::Aac(k) => kbps_bytes(k),
        AudioOut::Wav | AudioOut::Mp4 => {
            let (rate, ch) = o.audio_fmt?;
            (rate as u128 * ch as u128 * 2 * ns / 1_000_000_000) as u64
        }
    };
    Some(video + audio)
}
