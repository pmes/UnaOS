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
//! * [`HostFiles`] (`std::fs` under the export's directory) and the door [`export_as_with`]: the core's render opened by
//!   nle's `core_render` and walked in time order by `export_core::drive` into `export_core::Export` (STRIAEXPORT C3,
//!   SR1377: ONE road on both faces, the muxed file streamed). [`pcm16`] is THE f32 -> i16 rule
//!   (`timeline_core::render::to_i16`), kept by name for the host's callers.
//! * [`ExportError`] (the host's errors, `std::io::Error` among them) and the doors: [`export`], [`export_as`],
//!   [`export_as_with`] (progress and stop), [`export_png`], [`pass1_stats`], [`export_total`].
//! * The CLI and face words are export_core's ONE table (`export_core::words`, STRIAEXPORT-WORDS SR1418 / SR1419): both
//!   roads call `words::parse`; the names other crates import from here are re-exported.
//! * What a stopped export leaves is the core's ONE rule (`export_core::Export::stop`, by WHY it stopped), the same as on
//!   UnaOS: a cancel or a refusal leaves the whole files (the finished frames, the WAV) and removes the unfinished movie;
//!   a failed write removes everything and says `nothing was left`.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use gneiss_pal::fs::{land, part};
use gneiss_pal::dsp::demux::build;
use gneiss_pal::dsp::image::PngError;
use timeline_core::Timeline;

use crate::nle::{RenderError, Sources};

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
        Ok(HostFile { file: File::create(part(&self.0.join(name)))?, pos: 0 }) // SAFESAVE: the one host writer's part, until `keep`
    }
    fn keep(&mut self, name: &str) -> Result<(), std::io::Error> {
        land(&self.0.join(name))
    }
    fn remove(&mut self, name: &str) -> Result<(), std::io::Error> {
        let to = self.0.join(name);
        std::fs::remove_file(part(&to)).or_else(|_| std::fs::remove_file(&to))
    }
    fn len(&mut self, name: &str) -> Option<u64> {
        let to = self.0.join(name);
        std::fs::metadata(part(&to)).or_else(|_| std::fs::metadata(&to)).ok().map(|m| m.len()) // STRIAEXPORT-FIT (SR1460): what a full volume's stop removed, said in its refusal
    }
}

// ---- STRIAEXPORT-FIT (LEDGER SR1460): the host's volume facts for the one check before the first byte (named tail block) ----
/// The destination volume as the host reads it ([`export_core::fit::Room`]): rustix's safe `statvfs` on the nearest
/// EXISTING ancestor of the destination, found by `metadata` (which follows a symlink: a destination under a link to
/// another volume is read on the volume the bytes land on) without creating anything. The free space is `f_bavail x
/// f_frsize` (what an unprivileged person may still write); the place is that ancestor, a path a person can paste after
/// `amber usage`. A destination that resolves to nothing (no ancestor, a permission refused on the way) is free space
/// not read: never a refusal. A quota and a file system's per-file limit are not seen (owed EXPORT-FIT-QUOTA,
/// EXPORT-FIT-FILE-LIMIT).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRoom {
    place: String,
    free: Option<u64>,
    unit: u64,
}

impl HostRoom {
    /// The volume `dest` (a directory that may not exist yet) lands on.
    pub fn of(dest: &Path) -> HostRoom {
        let abs = std::path::absolute(dest).unwrap_or_else(|_| dest.to_path_buf());
        let mut at = Some(abs.as_path());
        while let Some(p) = at {
            match std::fs::metadata(p) {
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => at = p.parent(),
                Err(_) => return HostRoom { place: p.display().to_string(), free: None, unit: 1 },
            }
        }
        let Some(p) = at else { return HostRoom { place: abs.display().to_string(), free: None, unit: 1 } };
        match rustix::fs::statvfs(p) {
            Ok(v) => HostRoom { place: p.display().to_string(), free: Some(v.f_bavail.saturating_mul(v.f_frsize)), unit: v.f_frsize.max(1) },
            Err(_) => HostRoom { place: p.display().to_string(), free: None, unit: 1 },
        }
    }
}

impl export_core::fit::Room for HostRoom {
    fn free(&self) -> Option<u64> {
        self.free
    }
    fn costs(&self) -> fit_core::Costs {
        // A file's last block is partly empty: one block a file, the file system's own blocks beyond that unread.
        fit_core::Costs { unit: self.unit, per_file_blocks: 1, write_margin: 0 }
    }
    fn place(&self) -> String {
        self.place.clone()
    }
}

/// The host's [`export_core::fit::Room`] of `dest` (the faces' default; a test hands its own through the library).
pub fn host_room(dest: &Path) -> Box<dyn export_core::fit::Room> {
    Box::new(HostRoom::of(dest))
}

/// What an export of `range` of `tl` through `video` / `h264` / `audio` at `scale` will write
/// ([`export_core::fit::Size::of`] over the render's own raster and mix, read before any frame). `None`: the render
/// cannot be opened here (the job names that error itself, as before).
#[allow(clippy::too_many_arguments)]
pub fn export_size(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources, video: &str, h264: &H264Opts, audio: AudioOut, scale: u8) -> Option<export_core::fit::Size> {
    let frames = export_total(tl, &range);
    let ticks = (range.end - range.start).max(0) as u64;
    let on = tl.playing();
    let (_, r) = crate::nle::core_render(&on, sources, range, false).ok()?;
    Some(export_core::fit::Size::of(video, h264, audio, scale, frames, r.size(), ticks, tl.tb, r.format()))
}

/// THE check on the host: `size` against `room`, refused by its sentence (the face's `export: ` / the CLI's `nle: ` go
/// before it), else the line to say (tight, may not fit, skipped) or nothing. `skip`: the person typed
/// `skip-space-check` (`skip_word`: its road's spelling).
pub fn room_check(size: Option<export_core::fit::Size>, room: &dyn export_core::fit::Room, skip: bool, skip_word: &str) -> Result<Option<String>, String> {
    let Some(size) = size else { return Ok(None) };
    let a = export_core::fit::check(&size, room);
    let line = export_core::fit::words(a, &room.place(), size.likely.is_some(), skip, skip_word);
    if export_core::fit::refuses(a, skip) { Err(line.unwrap_or_default()) } else { Ok(line) }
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
    export_png_layout(tl, range, sources, dir, audio, container, false)
}

/// STRIAEXPORT-WORDS (SR1419): [`export_png`] with the `crash-safe` word (the movie of an `mp4` / `aac` sound written
/// fragmented), as `nle export --png --crash-safe` asks.
pub fn export_png_layout(
    tl: &Timeline,
    range: std::ops::Range<i64>,
    sources: &Sources,
    dir: &Path,
    audio: AudioOut,
    container: build::Container,
    fragmented: bool,
) -> Result<(ExportReport, Vec<(PathBuf, u32, u32)>), ExportError> {
    let named = |e: std::io::Error| ExportError::Io(std::io::Error::new(e.kind(), format!("{}: {e}", dir.display())));
    std::fs::create_dir_all(dir).map_err(named)?;
    let r = export_as_with_layout(tl, range, sources, dir, Box::new(PngSequence), audio, container, fragmented, &mut |_, _| Ok(())).map_err(|e| match e {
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
/// (total = the range's ticks when the timeline has a video track, 0 without). An `Err` from `progress` stops the export
/// there and is returned: the editor face's cancel refuses with `ExportError::Io(ErrorKind::Interrupted, "cancelled")`.
/// `export_as` is this with a no-op closure.
/// STRIAEXPORT C3 (SR1377): ONE road on both faces. The render is the core's, opened by nle's `core_render` (the door
/// `render` opens with too), walked in time order by `export_core::drive` into `export_core::Export` over [`HostFiles`]:
/// the muxed file streamed (no coded unit held), the reels' colour pair and the range's chapters its options. An export
/// that does not finish is `Export::stop`ped by WHY (the one rule): the person's cancel and a codec's refusal leave every
/// file whole as it stands (the finished frames, the WAV) and remove the movie that has no moov; a failed write removes
/// everything the export created, and its refusal says `nothing was left`.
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
    export_as_with_layout(tl, range, sources, dir, video, audio, container, false, progress)
}

/// STREAM-FMP4 (SR1406): [`export_as_with`] with export_core's one face-neutral layout option: `fragmented` writes the MP4
/// fragmented (`export_core::Options::fragmented`: playable while written, whole up to its last fragment if stopped or
/// interrupted). The face offers it later (STRIAEXPORT-WORDS); the host tests drive it here.
#[allow(clippy::too_many_arguments)]
pub fn export_as_with_layout(
    tl: &Timeline,
    range: std::ops::Range<i64>,
    sources: &Sources,
    dir: &Path,
    video: Box<dyn VideoEncoder>,
    audio: AudioOut,
    container: Container,
    fragmented: bool,
    progress: &mut dyn FnMut(u64, u64) -> Result<(), ExportError>,
) -> Result<ExportReport, ExportError> {
    use export_core::DriveFail;
    let reels = tl.reels_colour(|id| sources.open_report(id).and_then(|r| r.colour)); // EXPORTCOLOURPRIM (rmbp-ledger B979): the reels' one primaries / transfer pair, the file's
    let total = export_total(tl, &range); // NLE5DEXPORTMESSAGEETATOTAL (SR820): the one frame-count rule, the face's seed too (file tail)
    let on = tl.playing(); // STRIACLIPOFFMORE (SR9219): ONE playing view per render, `render`'s rule
    let playing: &Timeline = &on;
    walk_first(playing, &range, sources, total, progress)?; // NOCUES-EDITOR (SR1536): the range's cue-less reels walked before frame 0 and before any file
    let chapters = walked_chapter_starts(tl, sources, &range).map_err(ExportError::Render)?; // STRIACHAPTERSMP4 (SR9076): the range's markers, the one in-range rule (timeline_core); CHAPTERS-AFTER-WALK (SR1556): taken after the walk, a reel's late chapters laid (file tail)
    let (mut host, mut r) = crate::nle::core_render(playing, sources, range, false).map_err(ExportError::Render)?; // an export never decodes a proxy
    let mut x = export_core::Export::new(HostFiles(dir.to_path_buf()), export_core::Options { container, chapters, reels, fragmented, ..export_core::Options::new(video, audio) }, tl.tb);
    let mut cancel: Option<ExportError> = None;
    let run = export_core::drive(&mut r, &mut host, &mut x, &mut |done, _| match progress(done, total) {
        Ok(()) => true,
        Err(e) => {
            cancel = Some(e);
            false
        }
    });
    let stand_in_audio = r.report().stand_in_audio; // NLESTANDINAUDIOEDITOR (SR713): the reels on the silent audio stand-in
    let fail = match run {
        Ok(()) => match x.finish() {
            Ok(rep) => return Ok(ExportReport { stand_in_audio, ..rep }),
            Err(f) => DriveFail::Export(f),
        },
        Err(e) => e,
    };
    let why = fail.why();
    let left = x.stop(why).map_err(ExportError::Io)?;
    Err(match fail {
        DriveFail::Stopped => cancel.unwrap_or_else(|| ExportError::Io(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"))),
        DriveFail::Render(e) => ExportError::Render(crate::nle::from_core(e)),
        DriveFail::Export(export_core::Fail::Write(e)) => ExportError::Io(std::io::Error::new(e.kind(), format!("{e}; {}", left.words()))), // R139: a failed write leaves nothing, and says so
        DriveFail::Export(f) => ExportError::from(f),
    })
}

/// STRIAEXPORT-WORDS (SR1419): the export words are export_core's ONE table (`export_core::words`); these names are
/// re-exported for the crates that import them from here.
pub use export_core::words; // the table itself, for tools/nle
pub use export_core::fit; // STRIAEXPORT-FIT (SR1460): the one check's Room / Size / Answer, for tools/nle
pub use export_core::words::{AUDIO_NAMES, DEFAULT_AAC_KBPS, PASS2_KEYS, QBLUR_MAX, VIDEO_NAMES, audio_named, audio_word, knob_what, qblur_of, qcomp_of, qpstep_of};

// ---- H264ENCTWOPASS (LEDGER SR698): the two-pass option of the H.264 export (named tail block) ----
/// h264enc_core's per-picture first-pass record (`rc::PicStat`), named here so a face needs no h264enc_core dependency.
pub use h264enc_core::rc::{Pass2Opts, PicStat, StatsError, StatsFile, read_stats, rescale_stats, write_stats}; // H264ENCTWOPASSFILE (SR719): the records' text form too; H264ENCTWOPASSBLUR (SR736): the plan's options

/// The effective four of the planned pass (through [`pass2_of`], x264's defaults for a None) as `qcomp=0.6 cplxblur=20 qblur=0.5
/// qpstep=4`: `nle: two-pass plan <words>` on stderr when a plan runs (STRIAEXPORT-WORDS SR1419: read from the options).
pub fn pass2_words(o: &H264Opts) -> String {
    let p = pass2_of(o.qcomp, o.cplxblur, o.qblur_q8, o.qpstep);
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
/// every other audio word, and a mix the encoder refuses on its own (rate, channels), passes. STRIAEXPORT-WORDS (SR1419): public, so
/// `nle export` refuses it before any file as the face does.
pub fn striaaacratecap_check(audio: AudioOut, rate: u32, ch: u16) -> Result<(), ExportError> {
    export_core::aac_cap_check(audio, rate, ch).map_err(|c| ExportError::from(export_core::Fail::<std::io::Error>::Codec(c)))
}

// ---- H264ENCTWOPASSQCOMPFACE (LEDGER SR1076): the first pass in the lib, the CLI's and the editor face's one (named tail block) ----
/// H264ENCTWOPASS (SR698)'s first pass, moved from tools/nle by H264ENCTWOPASSQCOMPFACE (SR1076) so `nle export --two-pass` and the
/// editor face's `export .. two-pass` run ONE first pass: the same timeline driven once more as a CBR H.264 stream at `kbps` (no
/// audio), its per-picture records read through [`H264Encoder::stats`]. STRIAEXPORT-FIT (SR1461): the pass is driven into
/// `export_core::Discard`, which writes nothing (SR1365's H: the records equal a pass that wrote its whole film): no `<dir>/pass1`
/// folder is ever made, so a two-pass export needs no more room than its output (`_dir` is kept for the callers' shape). The
/// render, the reels' colour pair and the chapters are [`export_as_with_layout`]'s, so the encoder sees the same pictures. A
/// refusal is the export's own text; `progress` is the export's one progress road (H264ENCTWOPASSFACEPROGRESS SR1093): a closure's
/// refusal (the face's cancel) is returned as its own text.
#[allow(clippy::too_many_arguments)]
pub fn pass1_stats(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources, _dir: &Path, qp: u8, gop: u32, kbps: u32, scenecut: Option<u8>, aq: Option<u8>, container: Container, progress: &mut dyn FnMut(u64, u64) -> Result<(), ExportError>) -> Result<Vec<PicStat>, String> {
    let enc = h264_with(tl.tb, H264Opts { qp, gop: Some(gop), bitrate: Some(kbps), scenecut, aq, ..H264Opts::default() }); // NLE5DCLITABLEPASS1 (SR10146): the ONE table's h264 arm, concrete for the stats() handle
    let stats = enc.stats();
    let reels = tl.reels_colour(|id| sources.open_report(id).and_then(|r| r.colour)); // export_as_with_layout's own options, so the pictures are the second pass's
    let total = export_total(tl, &range);
    let on = tl.playing();
    walk_first(&on, &range, sources, total, progress).map_err(|e| e.to_string())?; // NOCUES-EDITOR (SR1536): walked first, as the export
    let chapters = walked_chapter_starts(tl, sources, &range).map_err(|e| ExportError::Render(e).to_string())?; // CHAPTERS-AFTER-WALK (SR1556): as the export
    let (mut host, mut r) = crate::nle::core_render(&on, sources, range, false).map_err(|e| ExportError::Render(e).to_string())?;
    let mut x = export_core::Export::new(export_core::Discard, export_core::Options { container, chapters, reels, ..export_core::Options::new(Box::new(enc), AudioOut::None) }, tl.tb);
    let mut held: Option<ExportError> = None;
    let run = export_core::drive(&mut r, &mut host, &mut x, &mut |done, _| match progress(done, total) { // H264ENCTWOPASSFACEPROGRESS (SR1093): the face's band and cancel through pass 1
        Ok(()) => true,
        Err(e) => {
            held = Some(e);
            false
        }
    });
    match run {
        Ok(()) => {
            x.finish().map_err(|e| e.to_string())?;
        }
        Err(export_core::DriveFail::Stopped) => return Err(held.map_or_else(|| String::from("stopped"), |e| e.to_string())),
        Err(e) => return Err(e.to_string()),
    }
    let v = stats.borrow().clone();
    Ok(v)
}

// ---- NOCUES-EDITOR (LEDGER SR1536): an export walks its cue-less reels first (named tail block) ----

/// SR1536: before frame 0 and before any file is made, every cue-less reel the range lays is walked as far as its clips
/// need (`Sources::walk_range`); what it is doing is named on the log (`export: walking <reel> <t> s of <d> s`) and the
/// progress reads 0 of `total` between steps, so the face's Esc (`progress`'s refusal) stops it there: nothing is written.
/// A walk that cannot go on refuses the export by name.
fn walk_first(tl: &Timeline, range: &std::ops::Range<i64>, sources: &Sources, total: u64, progress: &mut dyn FnMut(u64, u64) -> Result<(), ExportError>) -> Result<(), ExportError> {
    let mut held: Option<ExportError> = None;
    let mut said = String::new();
    let walked = sources.walk_range(tl, range, &mut |w| {
        let words = w.words(tl);
        if words.split(' ').take(2).ne(said.split(' ').take(2)) {
            log::info!("[STRIA] :: export: {words}");
            said = words;
        }
        match progress(0, total) {
            Ok(()) => false,
            Err(e) => {
                held = Some(e);
                true
            }
        }
    });
    match walked {
        Ok(true) => Ok(()),
        Ok(false) => Err(held.unwrap_or_else(|| ExportError::Io(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled")))),
        Err(e) => Err(ExportError::Render(e)),
    }
}

// ---- CHAPTERS-AFTER-WALK (LEDGER SR1556): the range's chapters taken after the walk (named tail block) ----

/// SR1556: the range's chapter starts (`Timeline::chapter_starts`, the one in-range rule) of `tl` with every reel's
/// chapters read after its walk laid (`Sources::with_walked_chapters`): asked after `walk_first`, so a cue-less reel
/// whose Chapters lie after its Clusters carries them into the file as an open that could read them at once does. The
/// ask's read fault refuses the export by its words, before any file.
fn walked_chapter_starts(tl: &Timeline, sources: &Sources, range: &std::ops::Range<i64>) -> Result<Vec<(i64, String, Option<i64>)>, RenderError> {
    Ok(sources.with_walked_chapters(tl)?.chapter_starts(range.clone()))
}
