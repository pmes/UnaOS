// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stria's editor export (NLE5, LEDGER SR204; CODEX §2 A/V): the HOST FACE of the one export sink.
//!
//! CHARTER: Stria — the export half of the non-linear editor, its host face. STRIAEXPORT (LEDGER SR1365, SR1375): the
//! sink is `export_core` (`unaos/libs/media/export_core`, shared-core, BP-handlers-4 / -14), which the UnaOS ring-3 Stria
//! links too: the encoders ([`PngSequence`], [`RawSequence`], [`H264Encoder`], [`I420Raw`], [`Y4m`], [`Scaled`],
//! [`HalfSize`]), the options table ([`H264Opts`], [`video_named_with`], [`h264_with`]), the file colour, the WAV, the
//! raw sidecar, the AAC track, the chapters, the btrt and the AAC-LC cap all live there, re-exported here under their
//! names. This face holds what is the host's own:
//!
//! * [`ExportSink`]: the [`RenderSink`] adapter from `nle::render` (its f32 PCM quantised by [`pcm16`], the inverse of the
//!   decoders' `s / 32768.0`) onto `export_core::Export` over [`HostFiles`] (`std::fs` under the export's directory).
//!   The host's road is `export_core::Mux::AtFinish`: the coded units and the PCM held and ONE `build::mux` call at the
//!   end, the bytes the host always wrote (the streamed road is STRIAEXPORT C3's, once the host drives the core's render).
//! * [`ExportError`] (the host's errors, `std::io::Error` among them) and the doors: [`export`], [`export_as`],
//!   [`export_as_with`] (progress and stop), [`export_png`], [`pass1_stats`], [`export_total`].
//! * The CLI and face words: [`audio_named`], [`audio_word`], [`qcomp_of`], [`qblur_of`], [`qpstep_of`], [`pass2_cli_of`],
//!   [`knob_what`], [`rate_word_into`] (owed STRIAEXPORT-WORDS: into the core when the ring-3 face reads them).
//! * Failure: a failed or cancelled host export leaves the files it wrote (today's behaviour); `export_core::Export::abandon`
//!   is the ring-3 road's, and the host takes it with C3.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use gneiss_pal::dsp::demux::build;
use gneiss_pal::dsp::image::PngError;
use timeline_core::render::FrameSink;
use timeline_core::{Timebase, Timeline};

use crate::nle::{RenderError, RenderSink, Sources, render};

/// NLE6EXPORTMKV (rmbp-ledger B966): the export's container, for the faces that name it (`nle export --mkv`).
pub use gneiss_pal::dsp::demux::build::Container;
/// STRIAEXPORT (SR1375): the one sink's types, encoders and options, under the host's names.
pub use export_core::{Access, AudioOut, H264Encoder, H264Opts, HalfSize, I420Raw, Layout, PngSequence, RGBA_COLOUR, RawSequence, Scaled, VideoConfig, Y4m};
pub use export_core::{Encoder as VideoEncoder, Report as ExportReport};
pub use export_core::{aac_ceiling, aac_max_bitrate, h264_with, half_size, pass2_of, scaled, scaled_size, video_named, video_named_with, wav_header};

#[derive(Debug)]
pub enum ExportError {
    Io(std::io::Error),
    Png(PngError),
    Render(RenderError),
    H264(h264enc_core::Error),
    /// NLE6EXPORTAAC (rmbp-ledger B960): the AAC encoder refused the stream (its rate or channel count).
    Aac(gneiss_pal::dsp::audio::Error),
    /// STRIAAACRATECAP (LEDGER SR9867): `aac:<kbps>` above the mix's AAC-LC cap ([`aac_max_bitrate`] / 1000 kb/s for `channels` at `rate`).
    AacCap { kbps: u32, cap_kbps: u32, rate: u32, channels: u16 },
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::Io(e) => write!(f, "io: {e}"),
            ExportError::Png(e) => write!(f, "png: {e:?}"),
            ExportError::Render(e) => write!(f, "render: {e}"),
            ExportError::H264(e) => write!(f, "{e}"),
            ExportError::Aac(e) => write!(f, "aac: {e:?}"),
            ExportError::AacCap { kbps, cap_kbps, rate, channels } => write!(f, "aac: aac:{kbps} is above the AAC-LC cap of {cap_kbps} kb/s for {channels} channel{} at {rate} Hz (6144 bits a channel a frame)", if *channels == 1 { "" } else { "s" }), // STRIAAACRATECAP (SR9867)
        }
    }
}
impl std::error::Error for ExportError {}

impl From<std::io::Error> for ExportError {
    fn from(e: std::io::Error) -> Self {
        ExportError::Io(e)
    }
}

/// f32 PCM to 16-bit: the inverse of the decoders' `s as f32 / 32768.0`, rounded and clamped.
pub fn pcm16(x: f32) -> i16 {
    timeline_core::render::to_i16(x) as i16 // STRIAEXPORT (SR1376): THE rule, the render core's (the same: export_core kat `striaexport_host_pcm16_is_to_i16`)
}

/// STRIAEXPORT (SR1375): the core's refusals as the host's, each onto the variant it was before the move (so every
/// message reads as it did): the file's `std::io::Error` as `Io`, a codec's own error, demux_core's words as `Io` (other).
impl From<export_core::Fail<std::io::Error>> for ExportError {
    fn from(f: export_core::Fail<std::io::Error>) -> Self {
        use export_core::{Codec, Fail};
        match f {
            Fail::Write(e) => ExportError::Io(e),
            Fail::Codec(Codec::Png(e)) => ExportError::Png(e),
            Fail::Codec(Codec::H264(e)) => ExportError::H264(e),
            Fail::Codec(Codec::Aac(e)) => ExportError::Aac(e),
            Fail::Codec(Codec::AacCap { kbps, cap_kbps, rate, channels }) => ExportError::AacCap { kbps, cap_kbps, rate, channels },
            Fail::Mux(s) => ExportError::Io(std::io::Error::other(s)),
        }
    }
}

/// STRIAEXPORT (SR1375): the export's directory on the host, `std::fs`: each file written at an offset (a seek only when
/// the offset is not the file's end: the WAV header's patch).
pub struct HostFiles(pub PathBuf);

/// One file of [`HostFiles`].
pub struct HostFile {
    file: File,
    pos: u64,
}

impl gneiss_pal::dsp::demux::build::Sink for HostFile {
    type Error = std::io::Error;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), std::io::Error> {
        if off != self.pos {
            self.file.seek(SeekFrom::Start(off))?;
        }
        self.file.write_all(bytes)?;
        self.pos = off + bytes.len() as u64;
        Ok(())
    }
}

impl export_core::Files for HostFiles {
    type Error = std::io::Error;
    type File = HostFile;
    fn create(&mut self, name: &str) -> Result<HostFile, std::io::Error> {
        Ok(HostFile { file: File::create(self.0.join(name))?, pos: 0 })
    }
    fn remove(&mut self, name: &str) -> Result<(), std::io::Error> {
        std::fs::remove_file(self.0.join(name))
    }
}

/// The export's [`RenderSink`]: `nle::render`'s frames and f32 PCM into the one sink (`export_core::Export`, the host's
/// road `Mux::AtFinish`); an error is latched and returned by [`ExportSink::finish`].
pub struct ExportSink {
    x: export_core::Export<HostFiles>,
    /// A face's refusal (the progress seam's cancel), latched beside the sink's own.
    err: Option<ExportError>,
}

impl ExportSink {
    /// Export into the existing directory `dir` (an MP4 when muxed, no chapters, reels 2 / 2).
    pub fn new(dir: &Path, video: Box<dyn VideoEncoder>, audio: AudioOut) -> ExportSink {
        ExportSink::with(dir, export_core::Options::new(video, audio))
    }

    fn with(dir: &Path, o: export_core::Options) -> ExportSink {
        ExportSink { x: export_core::Export::new(HostFiles(dir.to_path_buf()), o, Timebase { num: 1, den: 25 }), err: None }
    }

    /// Flush the encoder, close the files (the raw sidecar, the WAV header, the muxed file) and report. `tb` is the
    /// timeline's time base (`1/fps`), written to the raw sidecar and the video track's timescale.
    pub fn finish(mut self, tb: Timebase) -> Result<ExportReport, ExportError> {
        if let Some(e) = self.err.take() {
            return Err(e);
        }
        self.x.set_tb(tb);
        self.x.finish().map_err(ExportError::from)
    }

    fn failed(&self) -> bool {
        self.err.is_some() || self.x.failed()
    }
}

impl RenderSink for ExportSink {
    fn frame(&mut self, out_t: i64, width: u32, height: u32, rgba: &[u8]) {
        if self.err.is_none() {
            self.x.present(out_t, width, height, rgba);
        }
    }
    fn pcm(&mut self, _out_t: i64, rate: u32, channels: u16, interleaved: &[f32]) {
        if self.err.is_none() {
            let s: Vec<i16> = interleaved.iter().map(|&x| pcm16(x)).collect();
            self.x.pcm(rate, channels, &s);
        }
    }
}

/// Render output ticks `range` of `tl` into the existing directory `dir` through `video` and `audio`.
pub fn export(
    tl: &Timeline,
    range: std::ops::Range<i64>,
    sources: &Sources,
    dir: &Path,
    video: Box<dyn VideoEncoder>,
    audio: AudioOut,
) -> Result<ExportReport, ExportError> {
    export_as(tl, range, sources, dir, video, audio, build::Container::Mp4)
}

/// NLE6EXPORTMKV (rmbp-ledger B966): [`export`] with the muxed file's container: `movie.mp4` / `video.mp4` / `audio.mp4`, or
/// the same names in `.mkv` (`build::mux`: the Matroska `build::MkvStream` fed in decode order). The rule is the kernel's:
/// the file name's extension names the container (`build::Container::of`); `nle export --mkv` picks the `.mkv` names.
pub fn export_as(
    tl: &Timeline,
    range: std::ops::Range<i64>,
    sources: &Sources,
    dir: &Path,
    video: Box<dyn VideoEncoder>,
    audio: AudioOut,
    container: build::Container,
) -> Result<ExportReport, ExportError> {
    export_as_with(tl, range, sources, dir, video, audio, container, &mut |_, _| Ok(())) // NLEFACEEXPORT (SR694): the one door, its body the progress seam's (file tail)
}

// ── ADOPTPNG (LEDGER SR405): the PNG sequence read back per frame (handlers.md §5 NLEPROBE-HDR's ADOPT-PNG) ──────────────
/// [`export_as`] through [`PngSequence`] into `dir` (created), then every written `%06d.png` read back by pixel_core's ONE
/// header reader (`gneiss_pal::dsp::image::facts_of`): `(path, width, height)` per frame in output order. A reel under
/// `SizePolicy::Adopt` hands its frames on at their own size, so the sizes may differ; every other policy gives the
/// project's size. Every I/O error is re-made naming `dir` (`io: <dir>: <error>`); a file that does not read back as a PNG
/// is `InvalidData` naming its path.
pub fn export_png(
    tl: &Timeline,
    range: std::ops::Range<i64>,
    sources: &Sources,
    dir: &Path,
    audio: AudioOut,
    container: build::Container,
) -> Result<(ExportReport, Vec<(PathBuf, u32, u32)>), ExportError> {
    let named = |e: std::io::Error| ExportError::Io(std::io::Error::new(e.kind(), format!("{}: {e}", dir.display())));
    std::fs::create_dir_all(dir).map_err(named)?;
    let r = export_as(tl, range, sources, dir, Box::new(PngSequence), audio, container).map_err(|e| match e {
        ExportError::Io(e) => named(e),
        e => e,
    })?;
    let mut frames = Vec::with_capacity(r.frames as usize);
    for n in 0..r.frames {
        let path = dir.join(format!("{n:06}.png"));
        let bytes = std::fs::read(&path).map_err(named)?;
        let Some(f) = gneiss_pal::dsp::image::facts_of(&bytes) else {
            return Err(ExportError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: not a PNG", path.display()))));
        };
        frames.push((path, f.width, f.height));
    }
    Ok((r, frames))
}

// ---- NLEFACEEXPORT (LEDGER SR694): the export's progress seam and the one encoder table (named tail block) ----
/// NLE5d (SR694): [`export_as`] with a progress reading: `progress(frames done, frames total)` after every encoded frame
/// (the sink's own frame count; total = the range's ticks when the timeline has a video track, 0 without). An
/// `Err` from `progress` is latched as the sink's first error (the encode stops, `finish` returns it): the editor face's
/// cancel refuses with `ExportError::Io(ErrorKind::Interrupted, "cancelled")`. `export_as` is this with a no-op closure.
/// STRIAEXPORT (SR1375): the sink is `export_core::Export` on `Mux::AtFinish`, the reels' colour pair and the range's
/// chapters its options.
#[allow(clippy::too_many_arguments)]
pub fn export_as_with(
    tl: &Timeline,
    range: std::ops::Range<i64>,
    sources: &Sources,
    dir: &Path,
    video: Box<dyn VideoEncoder>,
    audio: AudioOut,
    container: Container,
    progress: &mut dyn FnMut(u64, u64) -> Result<(), ExportError>,
) -> Result<ExportReport, ExportError> {
    let reels = tl.reels_colour(|id| sources.open_report(id).and_then(|r| r.colour)); // EXPORTCOLOURPRIM (rmbp-ledger B979): the reels' one primaries / transfer pair, the file's
    let chapters = tl.chapter_starts(range.clone()); // STRIACHAPTERSMP4 (SR9076): the range's markers, the one in-range rule (timeline_core)
    let mut sink = ExportSink::with(dir, export_core::Options { container, chapters, reels, ..export_core::Options::new(video, audio) });
    let total = export_total(tl, &range); // NLE5DEXPORTMESSAGEETATOTAL (SR820): the one frame-count rule, the face's seed too (file tail)
    let rr = render(tl, range, sources, &mut Ticked { sink: &mut sink, progress, total }).map_err(ExportError::Render)?; // NLESTANDINAUDIOEDITOR (SR713): the render report kept for its stand-in count
    sink.finish(tl.tb).map(|e| ExportReport { stand_in_audio: rr.stand_in_audio, ..e }) // NLESTANDINAUDIOEDITOR (SR713)
}

/// The progress wrapper over [`ExportSink`]: every [`RenderSink`] call forwarded unchanged, then the reading.
struct Ticked<'a> {
    sink: &'a mut ExportSink,
    progress: &'a mut dyn FnMut(u64, u64) -> Result<(), ExportError>,
    total: u64,
}

impl RenderSink for Ticked<'_> {
    fn frame(&mut self, out_t: i64, width: u32, height: u32, rgba: &[u8]) {
        self.sink.frame(out_t, width, height, rgba);
        if !self.sink.failed() {
            if let Err(e) = (self.progress)(self.sink.x.report().frames, self.total) {
                self.sink.err = Some(e);
            }
        }
    }
    fn pcm(&mut self, out_t: i64, rate: u32, channels: u16, interleaved: &[f32]) {
        self.sink.pcm(out_t, rate, channels, interleaved);
    }
    fn taps_tracks(&self) -> bool {
        self.sink.taps_tracks()
    }
    fn track_pcm(&mut self, out_t: i64, track: usize, rate: u32, channels: u16, interleaved: &[f32]) {
        self.sink.track_pcm(out_t, track, rate, channels, interleaved);
    }
    /// NLE5DEXPORTSTOP (SR705): a latched error (the face's cancel, or an encode failure) ends the render at its next step.
    fn stop(&self) -> bool {
        self.sink.failed()
    }
}

/// The video names [`video_named`] takes (`nle export --video`'s words).
pub const VIDEO_NAMES: [&str; 5] = ["h264", "png", "i420", "y4m", "raw"];

// ---- H264ENCTWOPASS (LEDGER SR698): the two-pass option of the H.264 export (named tail block) ----
/// h264enc_core's per-picture first-pass record (`rc::PicStat`), named here so a face needs no h264enc_core dependency.
pub use h264enc_core::rc::{Pass2Opts, PicStat, StatsError, StatsFile, read_stats, rescale_stats, write_stats}; // H264ENCTWOPASSFILE (SR719): the records' text form too; H264ENCTWOPASSBLUR (SR736): the plan's options

// ---- H264ENCTWOPASSQCOMPCLI (LEDGER SR753): the two-pass plan's options from the table and the CLI (named tail block) ----

/// `nle export --qcomp F`'s parse: a finite fraction within 0.0..=1.0 as (round(F x 100), 100); None for anything else
/// (the CLI refuses it by name).
pub fn qcomp_of(s: &str) -> Option<(i64, i64)> {
    let f: f64 = s.trim().parse().ok()?;
    if !f.is_finite() || !(0.0..=1.0).contains(&f) {
        return None;
    }
    Some(((f * 100.0).round() as i64, 100))
}

// ---- NLE5DEXPORTAUDIOOPTIONS (LEDGER SR722): the one audio table, the video table's twin (named tail block) ----
/// AAC-LC's kb/s when the word names none (`nle export --audio aac` / `--aac`, NLE6EXPORTAAC rmbp-ledger B960's 128).
pub const DEFAULT_AAC_KBPS: u32 = timeline_core::export_presets::AAC_KBPS; // STRIAEXPORTPRESETSTHREE (SR9021): the shared core's, the kernel export's `aac` too

/// The audio words [`audio_named`] takes (`nle export --audio`'s, the editor face's `export` audio word); `aac` also as
/// `aac:KBPS`.
pub const AUDIO_NAMES: [&str; 4] = ["wav", "aac", "mp4", "none"];

/// THE audio table by name (NLE5D-EXPORT-AUDIO-OPTIONS): `wav` [`AudioOut::Wav`], `mp4` [`AudioOut::Mp4`], `none`
/// [`AudioOut::None`], `aac` [`AudioOut::Aac`] at [`DEFAULT_AAC_KBPS`], `aac:K` at K kb/s (K in digits, > 0; a sign is refused). None for any other word
/// (the encoder's own `Encoder::new` stays the authority on a rate it cannot code).
pub fn audio_named(word: &str) -> Option<AudioOut> {
    Some(match word.split_once(':') {
        None => match word {
            "wav" => AudioOut::Wav,
            "mp4" => AudioOut::Mp4,
            "aac" => AudioOut::Aac(DEFAULT_AAC_KBPS),
            "none" => AudioOut::None,
            _ => return None,
        },
        Some(("aac", k)) => AudioOut::Aac(timeline_core::aac_kbps_word(k)?), // STRIAAACRATEPLUS (SR9876): the core's one digits-only rule (`aac:+96` refused)
        Some(_) => return None,
    })
}

// ---- NLE5DEXPORTMESSAGEAUDIO (LEDGER SR756): the audio table's inverse (named tail block) ----
/// The word [`audio_named`] takes for `audio`, the table's inverse (`audio_named(&audio_word(&a)) == Some(a)`): `wav`,
/// `mp4`, `none`, `aac` at [`DEFAULT_AAC_KBPS`], `aac:K` at any other rate. The editor face's export line names its audio by it.
pub fn audio_word(audio: &AudioOut) -> String {
    match *audio {
        AudioOut::Wav => "wav".to_string(),
        AudioOut::Mp4 => "mp4".to_string(),
        AudioOut::None => "none".to_string(),
        AudioOut::Aac(DEFAULT_AAC_KBPS) => "aac".to_string(),
        AudioOut::Aac(k) => format!("aac:{k}"),
    }
}

// ---- H264ENCTWOPASSQBLURCLI (LEDGER SR766): `nle export --qblur F`'s parse (named tail block) ----
/// The largest `--qblur` taken: x264 accepts any non-negative qblur; 16 keeps `rc::blur_qscale`'s window ((qblur x 4) | 1
/// pictures) at 65.
pub const QBLUR_MAX: f64 = 16.0;

/// `nle export --qblur F`'s parse: a finite number within 0.0..=[`QBLUR_MAX`] as Q8 (round(F x 256); 0.5 = 128, x264's
/// default; 0 = no QP blur); None for anything else (the CLI refuses it by name).
pub fn qblur_of(s: &str) -> Option<u32> {
    let f: f64 = s.trim().parse().ok()?;
    if !f.is_finite() || !(0.0..=QBLUR_MAX).contains(&f) {
        return None;
    }
    Some((f * 256.0).round() as u32)
}

// ---- H264ENCTWOPASSQPSTEPCLI (LEDGER SR773): `nle export --qpstep N`'s parse (named tail block) ----
/// `nle export --qpstep N`'s parse: an integer within 0..=`rc::QP_MAX` (51; a step past the QP range is meaningless), 4
/// x264's default, 0 = no clamp; None for anything else (the CLI refuses it by name).
pub fn qpstep_of(s: &str) -> Option<u8> {
    s.trim().parse::<u8>().ok().filter(|&q| i32::from(q) <= h264enc_core::rc::QP_MAX)
}

// ---- H264ENCTWOPASSCLITABLE (LEDGER SR790): the two-pass plan's four CLI knobs as one value and one word (named tail block) ----
/// The planned pass's four CLI knobs gathered (`nle export --qcomp F --cplxblur N --qblur F --qpstep N` and `--pass2 k=v,...`):
/// each None = x264's default, as [`H264Opts`]'s four fields; [`Pass2Cli::into_opts`] puts them on the table's options.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pass2Cli {
    /// [`H264Opts::qcomp`] ([`qcomp_of`]'s (num, den)).
    pub qcomp: Option<(i64, i64)>,
    /// [`H264Opts::cplxblur`] in pictures.
    pub cplxblur: Option<u32>,
    /// [`H264Opts::qblur_q8`] ([`qblur_of`]'s Q8).
    pub qblur_q8: Option<u32>,
    /// [`H264Opts::qpstep`] ([`qpstep_of`]'s QP).
    pub qpstep: Option<u8>,
}

impl Pass2Cli {
    /// `base` with the knobs this value sets in place (a None keeps `base`'s field); every other field is `base`'s.
    pub fn into_opts(self, base: H264Opts) -> H264Opts {
        H264Opts { qcomp: self.qcomp.or(base.qcomp), cplxblur: self.cplxblur.or(base.cplxblur), qblur_q8: self.qblur_q8.or(base.qblur_q8), qpstep: self.qpstep.or(base.qpstep), ..base }
    }

    /// The last-wins merge of argv order: each knob this (later) value sets wins over `base`'s; a None keeps `base`'s.
    pub fn over(self, base: Pass2Cli) -> Pass2Cli {
        Pass2Cli { qcomp: self.qcomp.or(base.qcomp), cplxblur: self.cplxblur.or(base.cplxblur), qblur_q8: self.qblur_q8.or(base.qblur_q8), qpstep: self.qpstep.or(base.qpstep) }
    }
}

/// The keys [`pass2_cli_of`] takes, x264's flag names (`qblur` is F, held as Q8).
pub const PASS2_KEYS: [&str; 4] = ["qcomp", "cplxblur", "qblur", "qpstep"];

/// `nle export --pass2 k=v,...`'s parse: comma-separated `k=v` items over [`PASS2_KEYS`], each value through the knob's own
/// parse ([`qcomp_of`], `cplxblur` as an integer, [`qblur_of`], [`qpstep_of`]) and refused with that knob's message; an unknown
/// key refused by name; a key written twice: the later wins.
pub fn pass2_cli_of(s: &str) -> Result<Pass2Cli, String> {
    let mut p = Pass2Cli::default();
    for item in s.split(',') {
        let (k, v) = item.split_once('=').ok_or_else(|| format!("{item}: not k=v"))?;
        match k.trim() {
            "qcomp" => p.qcomp = Some(qcomp_of(v).ok_or_else(|| format!("qcomp {v}: not a fraction within 0..=1"))?),
            "cplxblur" => p.cplxblur = Some(v.trim().parse().map_err(|_| format!("cplxblur {v}: not an integer"))?),
            "qblur" => p.qblur_q8 = Some(qblur_of(v).ok_or_else(|| format!("qblur {v}: not a number within 0..={QBLUR_MAX}"))?),
            "qpstep" => p.qpstep = Some(qpstep_of(v).ok_or_else(|| format!("qpstep {v}: not an integer within 0..={}", h264enc_core::rc::QP_MAX))?),
            k => return Err(format!("unknown pass2 key {k} ({})", PASS2_KEYS.join("|"))),
        }
    }
    Ok(p)
}

/// The effective four of the planned pass (through [`pass2_of`], x264's defaults for a None) as `qcomp=0.6 cplxblur=20 qblur=0.5
/// qpstep=4`: `nle: two-pass plan <words>` on stderr when a plan runs.
pub fn pass2_words(cli: &Pass2Cli) -> String {
    let p = pass2_of(cli.qcomp, cli.cplxblur, cli.qblur_q8, cli.qpstep);
    format!("qcomp={} cplxblur={} qblur={} qpstep={}", p.qcomp.0 as f64 / p.qcomp.1 as f64, p.cplxblur, f64::from(p.qblur_q8) / 256.0, p.qpstep)
}

// ---- NLE5DEXPORTMESSAGEETATOTAL (LEDGER SR820): the export's one frame count (named tail block) ----
// SR803's face read `total` 0 until the export thread's first reading (`export: starting`, stria-view `"total":0`). The count
// is known the moment the export is asked for: [`export_as_with`] reports it with every frame and the editor face's
// `start_export` seeds `ExportJob.total` with it before the spawn, both through this ONE rule. Owed:
// NLE5D-EXPORT-MESSAGE-ETA-KERNEL, NLE5D-EXPORT-MESSAGE-ETA-STALL-WITNESS, NLE5D-EXPORT-MESSAGE-ETA-STALL-FINALIZE,
// NLE5D-EXPORT-MESSAGE-DURATION-WITNESS (carried).

/// The frames an export of output ticks `range` of `tl` encodes: the range's ticks (a tick is a frame: `Timebase` is seconds
/// per tick) when the timeline has a video track, 0 without one; an empty or reversed range is 0.
pub fn export_total(tl: &Timeline, range: &std::ops::Range<i64>) -> u64 {
    if tl.tracks.iter().any(|t| t.kind == timeline_core::Kind::Video) { (range.end - range.start).max(0) as u64 } else { 0 }
}

// ---- STRIAEXPORTPRESETS (LEDGER SR871): the export presets, named bundles of the two tables' words (named tail block) ----
/// THE preset table lives in timeline_core (STRIAEXPORTPRESETSTHREE, LEDGER SR9021: the kernel's `nle export --preset` reads
/// the same rows); every name is re-exported here. A preset is no second table: both faces hand its words to the two tables
/// they already read ([`VIDEO_NAMES`] through [`video_named_with`], [`audio_named`]), its knobs through [`PresetOpts::opts`].
pub use timeline_core::export_presets::{ExportPreset, PRESETS, preset_named, preset_words, preset_in, preset_words_in}; // STRIAEXPORTPRESETUSER (SR9891): THE lookup over a face's table (timeline_core tail)
/// The H.264 options a preset sets (the [`H264Opts`] type is this crate's, the table timeline_core's).
pub trait PresetOpts {
    /// The H.264 options the preset sets, every other field [`H264Opts::default`]'s.
    fn opts(&self) -> H264Opts;
}
impl PresetOpts for ExportPreset {
    fn opts(&self) -> H264Opts {
        H264Opts { qp: self.qp, crf: self.crf, scenecut: self.scenecut, aq: self.aq, ..H264Opts::default() }
    }
}
// ---- STRIAAACRATECAP (LEDGER SR9867): the AAC-LC rate cap, refused by name (named tail block) ----
// STRIAEXPORT (SR1375): the cap (`aac_max_bitrate`, `aac_ceiling`, the check) is export_core's; the face's check reads it.

/// The sink's check at each audio step: `aac:<k>` above the mix's cap ([`aac_max_bitrate`]) is [`ExportError::AacCap`];
/// every other audio word, and a mix the encoder refuses on its own (rate, channels), passes.
pub(crate) fn striaaacratecap_check(audio: AudioOut, rate: u32, ch: u16) -> Result<(), ExportError> {
    export_core::aac_cap_check(audio, rate, ch).map_err(|c| ExportError::from(export_core::Fail::<std::io::Error>::Codec(c)))
}

// ---- H264ENCTWOPASSQCOMPFACE (LEDGER SR1076): the first pass in the lib, the CLI's and the editor face's one (named tail block) ----
/// H264ENCTWOPASS (SR698)'s first pass, moved from tools/nle by H264ENCTWOPASSQCOMPFACE (SR1076) so `nle export --two-pass` and the
/// editor face's `export .. two-pass` run ONE first pass: the same timeline exported once more through [`export_as`] as a CBR H.264
/// stream at `kbps` into `<dir>/pass1/` (no audio), its per-picture records read through [`H264Encoder::stats`], the directory
/// removed. A refusal is the text tools/nle prints (`<dir>/pass1: <io>`, or the export's own). `progress` is [`export_as_with`]'s (H264ENCTWOPASSFACEPROGRESS SR1093).
#[allow(clippy::too_many_arguments)]
pub fn pass1_stats(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources, dir: &Path, qp: u8, gop: u32, kbps: u32, scenecut: Option<u8>, aq: Option<u8>, container: Container, progress: &mut dyn FnMut(u64, u64) -> Result<(), ExportError>) -> Result<Vec<PicStat>, String> {
    let pass1 = dir.join("pass1");
    std::fs::create_dir_all(&pass1).map_err(|e| format!("{}: {e}", pass1.display()))?;
    let enc = h264_with(tl.tb, H264Opts { qp, gop: Some(gop), bitrate: Some(kbps), scenecut, aq, ..H264Opts::default() }); // NLE5DCLITABLEPASS1 (SR10146): the ONE table's h264 arm, concrete for the stats() handle
    let stats = enc.stats();
    export_as_with(tl, range, sources, &pass1, Box::new(enc), AudioOut::None, container, progress).map_err(|e| e.to_string())?; // H264ENCTWOPASSFACEPROGRESS (SR1093): the export's one progress road (`Ticked`), the face's band and cancel through pass 1
    std::fs::remove_dir_all(&pass1).map_err(|e| format!("{}: {e}", pass1.display()))?;
    let v = stats.borrow().clone();
    Ok(v)
}

// ---- NLEFACEEXPORTQPWORDS (LEDGER SR1091): the H.264 rate knobs' ONE parse, moved from tools/nle (named tail block) ----
// `nle export`'s rate knobs (`--qp` `--gop` `--crf` `--scenecut [K]` `--min-keyint` `--aq [K]`, SR218 / SR680 / SR693 / SR757)
// were parsed inline in tools/nle; the editor face's `export` words read the same values, so the text of a bad whole number and
// the optional value of `scenecut` / `aq` live here and both call them. Owed: NLE-FACE-EXPORT-WORDS-ONE-TABLE.

/// What a rate knob's whole number takes (tools/nle `what`'s numeric arms, moved): `qp` / `crf` (with or without the `--`) a
/// u8, every other knob a u32. The refusal reads `<flag> <s>: <knob_what(flag)>`.
pub fn knob_what(flag: &str) -> String {
    match flag.trim_start_matches('-') {
        "qp" | "crf" => format!("not a whole number within 0..={}", u8::MAX),
        _ => format!("not a whole number within 0..={}", u32::MAX),
    }
}

/// `--scenecut [K]` / `--aq [K]`'s optional value (tools/nle's arms, moved): `next` when it parses as a u8 (`true`: the caller
/// takes it), else x264's default (scenecut 40, aq 10) and `next` left unread (`false`).
pub fn knob_or_default(flag: &str, next: Option<&str>) -> (u8, bool) {
    match next.and_then(|s| s.parse().ok()) {
        Some(k) => (k, true),
        None => (if flag.trim_start_matches('-') == "aq" { 10 } else { 40 }, false),
    }
}

/// One rate word's value onto `opts`: `qp` / `crf` / `scenecut` / `aq` a u8, `gop` / `min-keyint` a u32 (the CLI's field types);
/// a bad value refused `<key> <s>: <knob_what(key)>` (tools/nle's `bad` grammar). None: `key` is no rate word.
pub fn rate_word_into(key: &str, s: &str, opts: &mut H264Opts) -> Option<Result<(), String>> {
    let r = match key {
        "qp" => s.parse().map(|v| opts.qp = v),
        "crf" => s.parse().map(|v| opts.crf = Some(v)),
        "gop" => s.parse().map(|v| opts.gop = Some(v)),
        "min-keyint" => s.parse().map(|v| opts.min_keyint = Some(v)),
        "scenecut" => s.parse().map(|v| opts.scenecut = Some(v)),
        "aq" => s.parse().map(|v| opts.aq = Some(v)),
        _ => return None,
    };
    Some(r.map_err(|_| format!("{key} {s}: {}", knob_what(key))))
}
