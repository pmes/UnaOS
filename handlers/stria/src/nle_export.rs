// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stria's editor export (NLE5, LEDGER SR204; CODEX §2 A/V).
//!
//! CHARTER: Stria — the export half of the non-linear editor: a [`RenderSink`] over [`crate::nle::render`] that hands
//! each frame to a [`VideoEncoder`] and the PCM to a WAV or a PCM16 MP4; it owns no encoder core (shared-core,
//! BP-handlers-4: PNG is pixel_core's `encode_rgba`, H.264 is h264enc_core's `Encoder` over its `yuv::I420`, the MP4
//! is demux_core's `build::mp4`).
//!
//! * The ENCODER SEAM is [`VideoEncoder`]: RGBA in, [`Access`] units out, plus the [`VideoConfig`] an MP4 sample entry
//!   needs and the [`Layout`] the units are stored in. [`PngSequence`] (one `%06d.png` per frame) and
//!   [`RawSequence`] (one `video.rgba` + a `video.json` sidecar) store files; [`H264Encoder`] (NLE5B, LEDGER SR206)
//!   is H264ENC's encoder fed by its RGBA -> I420 (`h264enc_core::yuv::I420::from_rgba`, the tree's one converter)
//!   and stores [`Layout::Mp4`]: every access unit an `avc1` sample, muxed at the end in ONE `build::mp4` call with
//!   the PCM16 track when the audio is [`AudioOut::Mp4`] (`movie.mp4`), alone otherwise (`video.mp4`).
//! * Audio: [`AudioOut::Wav`] streams RIFF/WAVE PCM16 (`audio.wav`, header patched at the end), [`AudioOut::Mp4`]
//!   muxes an audio-only `sowt` track (`audio.mp4`) through `build::pcm16_track` + `build::mp4`. The f32 → i16
//!   quantiser [`pcm16`] inverts the decoders' `s / 32768.0` exactly. [`AudioOut::Aac`] (NLE6EXPORTAAC, rmbp-ledger
//!   B960; `nle export --audio aac`) writes the same track as AAC-LC: audio_core's `aac::enc::Encoder` (the kernel's
//!   export encodes through it too) into `build::mp4a_track`, its 1024-sample priming trimmed by `build::mp4a_edit_list`
//!   in ONE `build::mp4_with`. PCM16 stays the default.
//! * [`ExportReport::fnv`] is FNV-1a 64 over the rendered RGBA stream: the same number `nle render` prints.
//! * H264ENCBFRAMES (SR333): [`H264Encoder::with_bframes`] codes B pictures through h264enc_core's `push` / `flush`;
//!   each unit carries its (dts, pts) ([`Access::time`]) and the MP4 track writes them per sample, so demux_core's
//!   `build::mp4` writes the `ctts` composition offsets. No edit list (demux_core shifts pts only), so a reordered
//!   video presents from tick 1, or tick 2 under h264enc_core's B pyramid at bframes >= 3 (reorder depth 2, H264ENCPYRAMID SR349).
//! * H264ENCCOLOURHOST (LEDGER SR377): the file states ONE colour, fixed at its first frame ([`VideoEncoder::colour`]):
//!   [`H264Encoder`] always encodes the mix's RGBA by `push_rgba` (BT.601 limited), so its file colour is
//!   [`RGBA_COLOUR`] (matrix 6, limited: the kernel export's RGBA-path tag, byte for byte), written
//!   as the SPS VUI (h264enc_core's `Config::colour`) and as the avc1's `colr` through `build::Mp4Extras::colour`. PNG and
//!   raw state none. EXPORTCOLOURPRIM (rmbp-ledger B979): its primaries / transfer are the reels' one pair
//!   (`timeline_core::Timeline::reels_colour` over `Sources::open_report`, the kernel export's rule too), else 2 / 2.
//! * Single-threaded: the sink owns its encoder, files and counters by `&mut self`; an I/O error is latched and
//!   returned by [`ExportSink::finish`].
//! * ADOPTPNG (LEDGER SR405): [`export_png`] is the PNG sequence ([`PngSequence`] through [`export_as`]) read back per frame
//!   by pixel_core's header reader (`facts_of`): each frame's path and size (Adopt's frames keep their own), every I/O
//!   refusal naming the directory.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use gneiss_pal::dsp::demux::build;
/// NLE6EXPORTMKV (rmbp-ledger B966): the export's container, for the faces that name it (`nle export --mkv`).
pub use gneiss_pal::dsp::demux::build::Container;
use gneiss_pal::dsp::image::{PngError, encode_rgba};
use h264enc_core::rgba::{RgbaEncoder, Unit};
use h264enc_core::{Config, RateControl};
use timeline_core::{Timebase, Timeline};

use crate::nle::{RenderError, RenderSink, Sources, render};
use gneiss_pal::dsp::demux::colour::Colour;

/// One encoded unit: a whole PNG, a raw frame, or (NLE5b) one H.264 access unit as an MP4 sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub keyframe: bool,
    pub data: Vec<u8>,
    /// (dts, pts) in frames when the encoder reorders (SR333); None = output order, unit i at i.
    pub time: Option<(i64, i64)>,
}

/// What an MP4 sample entry needs to carry the stream (`build::TrackSpec`'s `fourcc`, `config_box`, `config`).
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
    /// Every unit one MP4 sample (the [`VideoConfig`] its sample entry), muxed at [`ExportSink::finish`]: `movie.mp4`
    /// with the PCM16 track under [`AudioOut::Mp4`], else `video.mp4`.
    Mp4,
}

/// The encoder seam. RGBA frames in output order go in; zero or more [`Access`] units come out (an encoder with
/// delay returns them late and the rest from [`flush`](VideoEncoder::flush)).
///
/// [`H264Encoder`] (NLE5B, SR206) implements this once for `h264enc_core::Encoder`: its
/// `encode -> Access { keyframe, nals }` maps to [`Access`] `{ keyframe, data: Access::avcc_sample() }`, its `avcc()`
/// to [`VideoConfig`] `{ fourcc: *b"avc1", config_box: Some(*b"avcC"), config: avcc }`, and the [`Layout::Mp4`] arm
/// muxes it with the audio in one `build::mp4` call.
pub trait VideoEncoder {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, ExportError>;
    fn flush(&mut self) -> Result<Vec<Access>, ExportError> {
        Ok(Vec::new())
    }
    fn config(&self) -> VideoConfig;
    fn layout(&self) -> Layout;
    /// H264ENCCOLOURHOST (SR377): called once, before the first frame's `encode`: the file's one colour, which the encoder
    /// states in its own stream too. None = the stream states no colour. EXPORTCOLOURPRIM (B979): `reels` is the timeline's
    /// one (primaries, transfer) pair (`Timeline::reels_colour`), (2, 2) when the reels state none or differ.
    fn colour(&mut self, reels: (u8, u8)) -> Option<Colour> {
        let _ = reels;
        None
    }
    /// H264ENCHRDMP4 (SR720): read at `finish`: Some((bufferSizeDB, maxBitrate)) = the MP4 sample entry carries a `btrt` (avg from the coded bytes); (0, 0) = no bucket (max = avg, buffer 0, ffmpeg's CRF form).
    fn bitrate_hint(&self) -> Option<(u32, u32)> { None }
    fn out_size(&self, w: u32, h: u32) -> (u32, u32) { (w, h) } // STRIAPROXYMEDIA (SR882): the size a `w x h` frame is encoded at (the MP4 track's), [`HalfSize`]'s half (file tail)
    fn coded_size(&self, width: u32, height: u32) -> (u32, u32) { (width, height) } // STRIAEXPORTPRESETSNEXT (SR989): the size the stream is coded at for a handed `width x height` frame (identity; [`Scaled`] halves it), read by the sink's track header and video.json (file tail)
}

/// A PNG per frame through pixel_core's writer (lossless RGBA, colour type 6).
#[derive(Debug, Default, Clone, Copy)]
pub struct PngSequence;

impl VideoEncoder for PngSequence {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, ExportError> {
        let data = encode_rgba(width, height, rgba).map_err(ExportError::Png)?;
        Ok(vec![Access { keyframe: true, data, time: None }])
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"png ", config_box: None, config: Vec::new() }
    }
    fn layout(&self) -> Layout {
        Layout::FilePerFrame("png")
    }
}

/// The render's RGBA bytes unchanged, every frame appended to one `video.rgba` (`w * h * 4` bytes each).
#[derive(Debug, Default, Clone, Copy)]
pub struct RawSequence;

impl VideoEncoder for RawSequence {
    fn encode(&mut self, _width: u32, _height: u32, rgba: &[u8]) -> Result<Vec<Access>, ExportError> {
        Ok(vec![Access { keyframe: true, data: rgba.to_vec(), time: None }])
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"raw ", config_box: None, config: Vec::new() }
    }
    fn layout(&self) -> Layout {
        Layout::OneFile("rgba")
    }
}

/// H.264 through H264ENC (Constrained Baseline, constant QP or a CBR target ([`H264Encoder::with_bitrate`], H264ENCRC
/// SR218) or a constant quality ([`H264Encoder::with_quality`], H264ENCVBRCRF SR383), an IDR every `gop` frames): each RGBA frame becomes I420
/// by `h264enc_core::yuv::I420::from_rgba`, then one access unit, stored as its avcC sample. The encoder is built at
/// the first frame (its size); a later frame of another size is refused (`h264enc_core::Error::FrameSize`).
/// NLE6EXPORT (rmbp-ledger B959): the glue is h264enc_core's `rgba::RgbaEncoder` (the kernel's `nle export` drives the same).
pub struct H264Encoder {
    rgba: RgbaEncoder,
    /// H264ENCTWOPASS (LEDGER SR698): the encoder's per-picture records, copied out at `flush` ([`H264Encoder::stats`]).
    stats: std::rc::Rc<std::cell::RefCell<Vec<PicStat>>>,
}

impl H264Encoder {
    /// `qp` 16..=40 and `gop` >= 1 (checked by `Encoder::new` at the first frame).
    pub fn new(qp: u8, gop: u32) -> H264Encoder {
        H264Encoder { rgba: RgbaEncoder::new(Config { qp, gop, ..Default::default() }), stats: Default::default() }
    }

    /// A constant bit rate of `kbps` kbit/s at `fps_num / fps_den` frames per second (`nle export --bitrate`): `qp`
    /// becomes the rate controller's starting QP.
    pub fn with_bitrate(mut self, kbps: u32, fps_num: u32, fps_den: u32) -> H264Encoder {
        self.rgba.cfg.rate = Some(RateControl::cbr(kbps, (fps_num, fps_den)));
        self
    }

    /// H264ENCVBRCRF (SR383): constant quality `crf` (0..=51, h264enc_core's `RcMode::Crf`) at `fps_num / fps_den` frames per
    /// second (`nle export --crf`): the one `Config.rate` [`H264Encoder::with_bitrate`] sets, so the last of the two wins
    /// (the faces refuse both by name).
    pub fn with_quality(mut self, crf: u8, fps_num: u32, fps_den: u32) -> H264Encoder {
        self.rgba.cfg.rate = Some(RateControl::crf(crf, (fps_num, fps_den)));
        self
    }

    /// `n` B pictures between anchors (H264ENCBFRAMES SR333, h264enc_core's `Config::bframes`): units come out in
    /// decoding order with their (dts, pts), the last ones from `flush`. 0 = the pinned stream.
    pub fn with_bframes(mut self, n: u8) -> H264Encoder {
        self.rgba.cfg.bframes = n;
        self
    }
}

/// h264enc_core's units (`rgba::Unit`: the avcC sample and its (dts, pts)) as the seam's [`Access`].
fn h264_units(units: Vec<Unit>) -> Vec<Access> {
    units.into_iter().map(|u| Access { keyframe: u.keyframe, data: u.sample, time: Some((u.dts, u.pts)) }).collect()
}

impl VideoEncoder for H264Encoder {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, ExportError> {
        Ok(h264_units(self.rgba.push_rgba(width, height, rgba).map_err(ExportError::H264)?))
    }
    fn flush(&mut self) -> Result<Vec<Access>, ExportError> {
        let u = self.rgba.flush().map_err(ExportError::H264)?; self.keep_stats(); Ok(h264_units(u)) // H264ENCTWOPASS (SR698): the records out
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"avc1", config_box: Some(*b"avcC"), config: self.rgba.avcc() }
    }
    fn layout(&self) -> Layout {
        Layout::Mp4
    }
    fn colour(&mut self, (primaries, transfer): (u8, u8)) -> Option<Colour> {
        let c = Colour { primaries, transfer, ..RGBA_COLOUR }; // H264ENCCOLOURHOST (SR377): the RGBA path's colour, also the SPS VUI. EXPORTCOLOURPRIM (B979): with the reels' one pair
        self.rgba.cfg.colour = Some((c.primaries, c.transfer, c.matrix, c.full_range == Some(true)));
        Some(c)
    }
    fn bitrate_hint(&self) -> Option<(u32, u32)> { Some(self.rgba.hrd().map_or((0, 0), |h| (h.cpb_size / 8, h.bit_rate))) } // H264ENCHRDMP4 (SR720): the bucket's CPB / rate (`RgbaEncoder::hrd`), none under constant QP / CRF
}

/// Where the PCM goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioOut {
    None,
    /// `audio.wav`: RIFF/WAVE PCM16.
    Wav,
    /// `audio.mp4`: an audio-only MP4, one `sowt` PCM16 track.
    Mp4,
    /// NLE6EXPORTAAC (rmbp-ledger B960): as [`AudioOut::Mp4`] (`audio.mp4`, or `movie.mp4` beside H.264), the track one
    /// `mp4a` AAC-LC track at this many kb/s.
    Aac(u32),
}

/// What an export wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExportReport {
    pub frames: u64,
    pub files: u64,
    pub bytes: u64,
    /// FNV-1a 64 over the rendered RGBA stream (`nle render`'s fnv).
    pub fnv: u64,
    pub pcm_frames: u64,
    /// NLESTANDINAUDIOEDITOR (SR713): the render's [`crate::nle::RenderReport::stand_in_audio`] (reels on the silent audio stand-in).
    pub stand_in_audio: u32,
}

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
    (x * 32768.0).round().clamp(-32768.0, 32767.0) as i16
}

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

/// The streamed WAV: header placeholder, samples, header rewritten at the end.
struct Wav {
    file: BufWriter<File>,
    rate: u32,
    channels: u16,
    frames: u64,
}

/// The export's [`RenderSink`]: drives the encoder per frame and the audio writer per PCM step.
pub struct ExportSink {
    dir: PathBuf,
    video: Box<dyn VideoEncoder>,
    audio: AudioOut,
    one: Option<BufWriter<File>>,
    wav: Option<Wav>,
    pcm: Vec<i16>,
    /// [`Layout::Mp4`]: (keyframe, sample, (dts, pts)) per unit, muxed at `finish`.
    samples: Vec<(bool, Vec<u8>, Option<(i64, i64)>)>,
    afmt: Option<(u32, u16)>,
    size: (u32, u32),
    units: u64,
    report: ExportReport,
    err: Option<ExportError>,
    /// H264ENCCOLOURHOST (SR377): the file's colour, fixed at the first frame by [`VideoEncoder::colour`].
    colour: Option<Colour>,
    /// EXPORTCOLOURPRIM (B979): the reels' one (primaries, transfer), set by [`export`]; (2, 2) otherwise.
    reels: (u8, u8),
    /// NLE6EXPORTMKV (rmbp-ledger B966): the muxed file's container (its name's extension, `build::Container`).
    container: build::Container, chapters: Vec<(i64, String, Option<i64>)>, // STRIACHAPTERSMKV (SR9096): a ranged marker's end too, the Matroska ChapterTimeEnd; STRIACHAPTERSMP4 (SR9076): the range's markers as (start ns, title), the MP4's `chpl`
}

impl ExportSink {
    /// Export into the existing directory `dir`.
    pub fn new(dir: &Path, video: Box<dyn VideoEncoder>, audio: AudioOut) -> ExportSink {
        ExportSink {
            dir: dir.to_path_buf(),
            video,
            audio,
            one: None,
            wav: None,
            pcm: Vec::new(),
            samples: Vec::new(),
            afmt: None,
            size: (0, 0),
            units: 0,
            report: ExportReport { fnv: 0xcbf2_9ce4_8422_2325, ..ExportReport::default() },
            err: None,
            colour: None,
            reels: (2, 2),
            container: build::Container::Mp4, chapters: Vec::new(),
        }
    }

    fn store(&mut self, units: Vec<Access>) -> Result<(), ExportError> {
        for u in units {
            match self.video.layout() {
                Layout::FilePerFrame(ext) => {
                    std::fs::write(self.dir.join(format!("{:06}.{ext}", self.units)), &u.data)?;
                    self.report.files += 1;
                    self.report.bytes += u.data.len() as u64;
                }
                Layout::OneFile(ext) => {
                    if self.one.is_none() {
                        self.one = Some(BufWriter::new(File::create(self.dir.join(format!("video.{ext}")))?));
                        self.report.files += 1;
                    }
                    self.one.as_mut().expect("opened above").write_all(&u.data)?;
                    self.report.bytes += u.data.len() as u64;
                }
                Layout::Mp4 => self.samples.push((u.keyframe, u.data, u.time)),
            }
            self.units += 1;
        }
        Ok(())
    }

    fn frame_inner(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<(), ExportError> {
        for &b in rgba {
            self.report.fnv = (self.report.fnv ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
        let (ow, oh) = self.video.out_size(w, h); self.size = self.video.coded_size(ow, oh); // STRIAPROXYMEDIA (SR882): the encoded size (a scaling encoder's), the track's; STRIAEXPORTPRESETSNEXT (SR989): the coded size, not the handed one (file tail); SR9837 COMPOSED: SR882's `self.video.out_size(w, h)` and SR989's `self.video.coded_size(w, h)` each replaced `self.size = (w, h)`; the fold kept only SR989's (631d40936), so HalfSize's half never reached the track
        if self.report.frames == 0 { self.colour = self.video.colour(self.reels); } // H264ENCCOLOURHOST (SR377): the file colour, fixed at the first frame
        let units = self.video.encode(w, h, rgba)?;
        self.store(units)?;
        self.report.frames += 1;
        Ok(())
    }

    fn pcm_inner(&mut self, rate: u32, ch: u16, s: &[f32]) -> Result<(), ExportError> {
        self.afmt.get_or_insert((rate, ch));
        striaaacratecap_check(self.audio, rate, ch)?; // STRIAAACRATECAP (SR9867): a rate above the mix's cap ends the export at its first audio step (file tail)
        let n = (s.len() / ch.max(1) as usize) as u64;
        self.report.pcm_frames += n;
        match self.audio {
            AudioOut::None => {}
            AudioOut::Mp4 | AudioOut::Aac(_) => self.pcm.extend(s.iter().map(|&x| pcm16(x))),
            AudioOut::Wav => {
                if self.wav.is_none() {
                    let mut file = BufWriter::new(File::create(self.dir.join("audio.wav"))?);
                    file.write_all(&wav_header(rate, ch, 0))?;
                    self.wav = Some(Wav { file, rate, channels: ch, frames: 0 });
                }
                let wav = self.wav.as_mut().expect("opened above");
                let bytes: Vec<u8> = s.iter().flat_map(|&x| pcm16(x).to_le_bytes()).collect();
                wav.file.write_all(&bytes)?;
                wav.frames += n;
            }
        }
        Ok(())
    }

    /// Flush the encoder, close the files (the raw sidecar, the WAV header, the MP4) and report. `tb` is the
    /// timeline's time base (`1/fps`), written to the raw sidecar and the MP4 video track's timescale.
    pub fn finish(mut self, tb: Timebase) -> Result<ExportReport, ExportError> {
        if let Some(e) = self.err.take() {
            return Err(e);
        }
        let tail = self.video.flush()?;
        self.store(tail)?;
        if let Some(mut one) = self.one.take() {
            one.flush()?;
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
                std::fs::write(self.dir.join("video.json"), &json)?;
                self.report.files += 1;
                self.report.bytes += json.len() as u64;
            }
        }
        if let Some(mut wav) = self.wav.take() {
            wav.file.seek(SeekFrom::Start(0))?;
            wav.file.write_all(&wav_header(wav.rate, wav.channels, wav.frames))?;
            wav.file.flush()?;
            self.report.files += 1;
            self.report.bytes += 44 + wav.frames * wav.channels as u64 * 2;
        }
        let movie = self.video.layout() == Layout::Mp4;
        let mut extras = build::Mp4Extras::default();
        if movie { extras.colour.extend(self.colour.map(|c| (1, c))); extras.btrt.extend(self.btrt(tb)); } extras.chapters = std::mem::take(&mut self.chapters); // STRIACHAPTERSMP4 (SR9076): every MP4 file carries the chapters; H264ENCCOLOURHOST (SR377): the file colour as the avc1's (track 1) `colr`
        let audio = match (self.audio, self.afmt) {
            (AudioOut::Mp4, Some((rate, ch))) => Some(build::pcm16_track(if movie { 2 } else { 1 }, rate, ch, &self.pcm, 1024)),
            (AudioOut::Aac(kbps), Some((rate, ch))) => {
                let (t, edit) = aac_track(if movie { 2 } else { 1 }, rate, ch, &self.pcm, kbps)?;
                extras.edit_lists.push(edit);
                Some(t)
            }
            _ => None,
        };
        let mut tracks: Vec<build::MediaTrack> = Vec::new();
        if movie {
            tracks.push(self.video_track(tb));
        }
        tracks.extend(audio);
        if !tracks.is_empty() {
            let stem = match (movie, matches!(self.audio, AudioOut::Mp4 | AudioOut::Aac(_))) {
                (true, true) => "movie",
                (true, false) => "video",
                (false, _) => "audio",
            };
            // NLE6EXPORTMKV (rmbp-ledger B966): the container is the file name's extension; ONE one-shot muxer for both
            let name = format!("{stem}.{}", self.container.ext());
            let mp4 = build::mux(&tracks, self.container, &extras).map_err(|e| ExportError::Io(std::io::Error::other(e)))?;
            std::fs::write(self.dir.join(name), &mp4)?;
            self.report.files += 1;
            self.report.bytes += mp4.len() as u64;
        }
        Ok(self.report)
    }

    /// The [`Layout::Mp4`] video track: the encoder's sample entry, timescale = the project's fps (`tb.den`), sample
    /// `i` at `i * tb.num`, or at its unit's (dts, pts) x `tb.num` (SR333: pts != dts writes `ctts`).
    fn video_track(&mut self, tb: Timebase) -> build::MediaTrack {
        let c = self.video.config();
        let spec = build::coded_video_spec(1, c.fourcc, c.config_box, c.config, self.size.0 as u16, self.size.1 as u16, tb);
        let units = std::mem::take(&mut self.samples).into_iter().enumerate().map(|(i, (keyframe, data, time))| {
            let (dts, pts) = time.unwrap_or((i as i64, i as i64));
            (keyframe, data, dts, pts)
        });
        build::coded_video_track(spec, tb, units)
    }
}

impl RenderSink for ExportSink {
    fn frame(&mut self, _out_t: i64, width: u32, height: u32, rgba: &[u8]) {
        if self.err.is_none() {
            if let Err(e) = self.frame_inner(width, height, rgba) {
                self.err = Some(e);
            }
        }
    }
    fn pcm(&mut self, _out_t: i64, rate: u32, channels: u16, interleaved: &[f32]) {
        if self.err.is_none() {
            if let Err(e) = self.pcm_inner(rate, channels, interleaved) {
                self.err = Some(e);
            }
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

/// NLE6EXPORTAAC (rmbp-ledger B960): interleaved PCM16 as an `mp4a` AAC-LC track `id` through audio_core's encoder, and
/// the edit list that trims its priming to the PCM's own length.
fn aac_track(id: u32, rate: u32, ch: u16, pcm: &[i16], kbps: u32) -> Result<(build::MediaTrack, (u32, Vec<(u32, i64, i32)>)), ExportError> {
    use gneiss_pal::dsp::audio::aac::enc::{Encoder, PRIMING};
    let mut enc = Encoder::new(rate, ch, kbps.saturating_mul(1000)).map_err(ExportError::Aac)?;
    let mut units = enc.encode(pcm);
    units.extend(enc.flush());
    let frames = (pcm.len() / ch.max(1) as usize) as u64;
    let track = build::mp4a_track(id, rate, ch, &enc.asc(), units.into_iter().map(|u| u.data).collect(), kbps.saturating_mul(1000));
    Ok((track, build::mp4a_edit_list(id, rate, PRIMING, frames)))
}

// ── H264ENCCOLOURHOST (LEDGER SR377): the host export's ONE file colour (handlers.md §5 NLEPROBE-HDR's H264ENC-COLOUR-HOST) ──
/// The RGBA path's colour: `push_rgba` encodes BT.601 limited, primaries / transfer unspecified — the kernel export's
/// `RGBA_COLOUR` (`unaos/crates/kernel/src/video/export.rs`), so host and kernel state the same file colour for it.
/// EXPORTCOLOURPRIM (B979): the base; [`H264Encoder`] states the reels' one primaries / transfer pair over it.
pub const RGBA_COLOUR: Colour = Colour { primaries: 2, transfer: 2, matrix: 6, full_range: Some(false), mastering: None, light: None };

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

// ---- H264ENCSCENECUT (LEDGER SR680): the scene-cut option of the H.264 export (named tail block) ----
impl H264Encoder {
    /// Scene-cut IDRs (h264enc_core's `Config::scenecut`, `nle export --scenecut [K]`): Some(k) codes an IDR at a detected
    /// cut, k the threshold in percent (40 the documented default); None = the pinned stream.
    pub fn with_scenecut(mut self, k: Option<u8>) -> H264Encoder {
        self.rgba.cfg.scenecut = k;
        self
    }
}

// ---- NLERAWEXPORT (LEDGER SR689): the raw planar exports over the ONE RGBA -> I420 converter (named tail block) ----
/// Raw planar 4:2:0 (handlers.md §5 NLE5b's NLE5-I420): each frame through `h264enc_core::yuv::I420::from_rgba` (the tree's ONE
/// RGBA -> I420 converter: BT.601 limited range, chroma the 2x2 block average), its Y, Cb, Cr planes appended to one
/// `video.i420` (`w*h + 2*ceil(w/2)*ceil(h/2)` bytes per frame, no padding) beside the `video.json` sidecar ([`Layout::OneFile`]).
/// The size is latched at the first frame; a later frame of another size (an Adopt reel's size switch) is letterboxed into
/// the latched size by `fit_into` (NLE5-RAW-SIZE-SCALE, SR10139) and [`VideoEncoder::coded_size`] states the latch, so the
/// sidecar's one size is true.
#[derive(Debug, Default, Clone)]
pub struct I420Raw {
    size: std::rc::Rc<std::cell::Cell<Option<(u32, u32)>>>,
}

impl I420Raw {
    /// The latched size (None before the first frame), readable after the encoder moved into [`export_as`].
    pub fn size(&self) -> std::rc::Rc<std::cell::Cell<Option<(u32, u32)>>> {
        std::rc::Rc::clone(&self.size)
    }

    /// One frame's planes, Y then Cb then Cr, through the ONE converter; a second size is first fitted into the latch (`fit_into`).
    fn planes(&self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, ExportError> {
        match self.size.get() {
            Some(s) if s != (width, height) => return self.planes(s.0, s.1, &fit_into(s, width, height, rgba)), // NLE5-RAW-SIZE-SCALE (SR10139): the fitted frame re-enters at the latched size
            Some(_) => {}
            None => self.size.set(Some((width, height))),
        }
        let f = h264enc_core::yuv::I420::from_rgba(width, height, rgba).map_err(ExportError::H264)?;
        let mut out = Vec::with_capacity(f.y.len() + f.u.len() + f.v.len());
        out.extend_from_slice(&f.y);
        out.extend_from_slice(&f.u);
        out.extend_from_slice(&f.v);
        Ok(out)
    }
}

impl VideoEncoder for I420Raw {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, ExportError> {
        Ok(vec![Access { keyframe: true, data: self.planes(width, height, rgba)?, time: None }])
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"I420", config_box: None, config: Vec::new() }
    }
    fn layout(&self) -> Layout {
        Layout::OneFile("i420")
    }
    fn coded_size(&self, width: u32, height: u32) -> (u32, u32) {
        self.size.get().unwrap_or((width, height)) // NLE5-RAW-SIZE-SCALE (SR10139): the latched size, so video.json states the one size the planes hold
    }
}

/// NLE5-RAW-SIZE-SCALE (SR10139): a frame of `width x height` placed in the latched size `s` by the export's ONE fit
/// (`timeline_core::view::Canvas::blit_policy`, over `FIELD`). NLE5-RAW-SIZE-SCALE-ONE (SR10165): only an Adopt reel's
/// frame reaches here at a second size (`timeline_core::Timeline::reel_fit` answers Adopt for it alone), so the frame's
/// own policy, Adopt, is handed on and timeline_core's ONE geometry (`SizePolicy::place`) places Adopt in a one-size box
/// as Letterbox, the rule `reel_fit` applies in a mix. The encoder states no policy of its own (it has no timeline to ask).
fn fit_into(s: (u32, u32), width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    use timeline_core::view::{Canvas, FIELD, Order, Still};
    let mut c = Canvas::new(s.0, s.1, Order::Rgba);
    c.rect(0, 0, s.0 as i64, s.1 as i64, FIELD);
    c.blit_policy(&Still { width, height, rgba: rgba.to_vec() }, 0, 0, s.0, s.1, timeline_core::SizePolicy::Adopt); // NLE5-RAW-SIZE-SCALE-ONE (SR10165): the frame's own policy; timeline_core places Adopt in a box as reel_fit's mix rule does
    c.px
}

/// YUV4MPEG2 (handlers.md §5 NLEPROBE-HDR's RAW-EXPORT): [`I420Raw`]'s planes (one plane path, one size latch) in the stream
/// ffmpeg / x264 / mpv read directly, one `video.y4m`: the header `YUV4MPEG2 W<w> H<h> F<num>:<den> Ip A1:1 C420jpeg` once
/// (the first frame's size; the frame rate reduced; `C420jpeg` = the converter's 2x2 block average, centred chroma), then
/// `FRAME` + the planes per picture. Progressive only; no `XCOLORRANGE` tag (the planes are BT.601 limited).
#[derive(Debug, Clone)]
pub struct Y4m {
    raw: I420Raw,
    fps: (u32, u32),
    header: bool,
}

impl Y4m {
    /// `fps_num / fps_den` frames per second (the timeline's `tb.den / tb.num`), reduced by their gcd.
    pub fn new(fps_num: u32, fps_den: u32) -> Y4m {
        let (mut a, mut b) = (fps_num, fps_den);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let g = a.max(1);
        Y4m { raw: I420Raw::default(), fps: (fps_num / g, fps_den / g), header: false }
    }

    /// The latched size ([`I420Raw::size`]).
    pub fn size(&self) -> std::rc::Rc<std::cell::Cell<Option<(u32, u32)>>> {
        self.raw.size()
    }
}

impl VideoEncoder for Y4m {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, ExportError> {
        let planes = self.raw.planes(width, height, rgba)?;
        let mut data = Vec::with_capacity(planes.len() + 64);
        if !self.header {
            data.extend_from_slice(format!("YUV4MPEG2 W{width} H{height} F{}:{} Ip A1:1 C420jpeg\n", self.fps.0, self.fps.1).as_bytes());
            self.header = true;
        }
        data.extend_from_slice(b"FRAME\n");
        data.extend_from_slice(&planes);
        Ok(vec![Access { keyframe: true, data, time: None }])
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"I420", config_box: None, config: Vec::new() }
    }
    fn layout(&self) -> Layout {
        Layout::OneFile("y4m")
    }
    fn coded_size(&self, width: u32, height: u32) -> (u32, u32) {
        self.raw.coded_size(width, height) // NLE5-RAW-SIZE-SCALE (SR10139): the header's size, the latch
    }
}

// ---- H264ENCAQ (LEDGER SR693): the adaptive-quantisation option of the H.264 export (named tail block) ----
impl H264Encoder {
    /// Adaptive quantisation per macroblock (h264enc_core's `Config::aq`, `nle export --aq [K]`): Some(k), k the strength in
    /// tenths (10 = x264's 1.0); None = the pinned stream.
    pub fn with_aq(mut self, k: Option<u8>) -> H264Encoder {
        self.rgba.cfg.aq = k;
        self
    }
}

// ---- NLEFACEEXPORT (LEDGER SR694): the export's progress seam and the one encoder table (named tail block) ----
/// NLE5d (SR694): [`export_as`] with a progress reading: `progress(frames done, frames total)` after every encoded frame
/// (the sink's own `frame_inner` count; total = the range's ticks when the timeline has a video track, 0 without). An
/// `Err` from `progress` is latched as the sink's first error (the encode stops, `finish` returns it): the editor face's
/// cancel refuses with `ExportError::Io(ErrorKind::Interrupted, "cancelled")`. `export_as` is this with a no-op closure.
#[allow(clippy::too_many_arguments)]
pub fn export_as_with(
    tl: &Timeline,
    range: std::ops::Range<i64>,
    sources: &Sources,
    dir: &Path,
    video: Box<dyn VideoEncoder>,
    audio: AudioOut,
    container: build::Container,
    progress: &mut dyn FnMut(u64, u64) -> Result<(), ExportError>,
) -> Result<ExportReport, ExportError> {
    let mut sink = ExportSink::new(dir, video, audio); sink.reels = tl.reels_colour(|id| sources.open_report(id).and_then(|r| r.colour)); // EXPORTCOLOURPRIM (rmbp-ledger B979): the reels' one primaries / transfer pair, the file's
    sink.container = container; sink.chapters = tl.chapter_starts(range.clone()); // STRIACHAPTERSMP4 (SR9076): the range's markers, the one in-range rule (timeline_core)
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
        if self.sink.err.is_none() {
            if let Err(e) = (self.progress)(self.sink.report.frames, self.total) {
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
        self.sink.err.is_some()
    }
}

/// The video names [`video_named`] takes (`nle export --video`'s words).
pub const VIDEO_NAMES: [&str; 5] = ["h264", "png", "i420", "y4m", "raw"];

/// THE encoder table by name, with `nle export`'s defaults: `png` [`PngSequence`], `raw` [`RawSequence`], `i420`
/// [`I420Raw`], `y4m` [`Y4m`] at the timeline's rate, `h264` [`H264Encoder`] at QP 26 with a one-second GOP (`tb` is the
/// timeline's `1/fps`). None for any other word. (The encoders are not `Send`: build one on the thread that exports.)
/// NLE5DCLITABLE (SR718): the face's defaults; [`video_named_with`] takes `nle export`'s options.
pub fn video_named(name: &str, tb: Timebase) -> Option<Box<dyn VideoEncoder>> {
    video_named_with(name, tb, H264Opts::default())
}

// ---- H264ENCTWOPASS (LEDGER SR698): the two-pass option of the H.264 export (named tail block) ----
/// h264enc_core's per-picture first-pass record (`rc::PicStat`), named here so a face needs no h264enc_core dependency.
pub use h264enc_core::rc::{Pass2Opts, PicStat, StatsError, StatsFile, read_stats, rescale_stats, write_stats}; // H264ENCTWOPASSFILE (SR719): the records' text form too; H264ENCTWOPASSBLUR (SR736): the plan's options

impl H264Encoder {
    /// The second pass of a two-pass export (h264enc_core's `RcMode::TwoPass`, `nle export --two-pass`): a mean of `kbps` kbit/s
    /// at `fps_num / fps_den` frames per second, each picture's start QP planned from the first pass's `stats` (its
    /// [`H264Encoder::stats`] after an export of the same timeline). The caller runs the export twice.
    pub fn with_two_pass(mut self, kbps: u32, fps_num: u32, fps_den: u32, stats: Vec<PicStat>) -> H264Encoder {
        self.rgba.cfg.rate = Some(RateControl::two_pass(kbps, (fps_num, fps_den)));
        self.rgba = self.rgba.with_two_pass(stats);
        self
    }

    /// The per-picture records of this encoder's stream, filled when the export flushes it (the NLERAWEXPORT `size()` handle
    /// idiom: `export_as` consumes the encoder, the handle outlives it).
    pub fn stats(&self) -> std::rc::Rc<std::cell::RefCell<Vec<PicStat>>> {
        self.stats.clone()
    }

    fn keep_stats(&self) {
        *self.stats.borrow_mut() = self.rgba.stats().to_vec();
    }
}

// ---- H264ENCHRD (LEDGER SR699): the HRD option of the H.264 export (named tail block) ----
impl H264Encoder {
    /// Signal the rate controller's bucket as the NAL HRD (h264enc_core's `Config::hrd`, `nle export --bitrate K --hrd`): the
    /// SPS VUI timing_info + nal_hrd_parameters, buffering-period / pic-timing SEI in the samples, CBR filler; false = the pinned
    /// stream (and without a bit rate nothing is signalled).
    pub fn with_hrd(mut self, on: bool) -> H264Encoder {
        self.rgba.cfg.hrd = on;
        self
    }
}

// ---- H264ENCHRDMP4 (LEDGER SR720): the H.264 movie's btrt from the encoder's bucket and the coded bytes (named tail block) ----
impl ExportSink {
    /// The video track's (track 1) `btrt` (bufferSizeDB, maxBitrate, avgBitrate) from [`VideoEncoder::bitrate_hint`], read
    /// while `samples` still holds every coded unit: avg = floor(coded bits x `tb.den` / (frames x `tb.num`)) (ffmpeg movenc's
    /// size x 8 x timescale / duration), max = the hint's or avg when the hint has none, buffer the hint's. None without a hint
    /// or when all three are 0 (ffmpeg writes no btrt then).
    fn btrt(&self, tb: Timebase) -> Option<(u32, (u32, u32, u32))> {
        let (buffer, max) = self.video.bitrate_hint()?;
        let bytes: u64 = self.samples.iter().map(|(_, data, _)| data.len() as u64).sum();
        let ticks = self.samples.len() as u128 * tb.num.max(1) as u128;
        let avg = if ticks == 0 { 0 } else { (bytes as u128 * 8 * tb.den as u128 / ticks).min(u32::MAX as u128) as u32 };
        let max = if max == 0 { avg } else { max };
        if buffer == 0 && max == 0 && avg == 0 {
            return None;
        }
        Some((1, (buffer, max, avg)))
    }
}

// ---- NLE5DCLITABLE (LEDGER SR718): the encoder table's H.264 options (named tail block) ----
/// The H.264 options of [`video_named_with`] (`nle export --qp --gop --bitrate --crf --scenecut --min-keyint --aq --hrd --two-pass`).
/// Default = [`video_named`]'s: QP 26, a one-second GOP, constant QP, every coding option off.
#[derive(Debug, Clone, PartialEq)] // STRIAEXPORTAGAINOPTS (SR9908): PartialEq, so the face tells a preset's settings from the defaults (file tail of nle_face.rs)
pub struct H264Opts {
    /// The constant QP, or the rate controller's starting QP.
    pub qp: u8,
    /// The IDR period in frames; None = one second at the timeline's rate.
    pub gop: Option<u32>,
    /// A CBR target in kbit/s ([`H264Encoder::with_bitrate`]); with `two_pass_stats`, the two-pass mean.
    pub bitrate: Option<u32>,
    /// A constant quality ([`H264Encoder::with_quality`]); the bitrate wins when both are set (the CLI refuses both).
    pub crf: Option<u8>,
    /// [`H264Encoder::with_scenecut`].
    pub scenecut: Option<u8>,
    /// [`H264Encoder::with_aq`].
    pub aq: Option<u8>,
    /// [`H264Encoder::with_min_keyint`] (H264ENCSCENECUTKEYINTMIN SR757); read with `scenecut` only.
    pub min_keyint: Option<u32>,
    /// [`H264Encoder::with_hrd`], read on the CBR arm only (not under a constant quality or a second pass).
    pub hrd: bool,
    /// The first pass's records: with `bitrate`, the second pass of a two-pass export ([`H264Encoder::with_two_pass`]).
    pub two_pass_stats: Option<Vec<PicStat>>,
    /// x264's qcompress of the planned pass as (num, den) ([`Pass2Opts::qcomp`], H264ENCTWOPASSQCOMPCLI SR753); None = x264's 0.6.
    pub qcomp: Option<(i64, i64)>,
    /// x264's complexity blur of the planned pass in pictures ([`Pass2Opts::cplxblur`], SR753); None = x264's 20.
    pub cplxblur: Option<u32>,
    /// x264's QP blur of the planned pass in Q8 ([`Pass2Opts::qblur_q8`], H264ENCTWOPASSQBLURCLI SR766); None = x264's 0.5 (128).
    pub qblur_q8: Option<u32>,
    /// x264's qpstep of the planned pass in QP ([`Pass2Opts::qpstep`], H264ENCTWOPASSQPSTEPCLI SR773); None = x264's 4 (`rc::QP_STEP`).
    pub qpstep: Option<u8>,
}

impl Default for H264Opts {
    fn default() -> H264Opts {
        H264Opts { qp: 26, gop: None, bitrate: None, crf: None, scenecut: None, aq: None, min_keyint: None, hrd: false, two_pass_stats: None, qcomp: None, cplxblur: None, qblur_q8: None, qpstep: None }
    }
}

/// THE encoder table by name with the H.264 options (NLE5D-CLI-TABLE): `png` [`PngSequence`], `raw` [`RawSequence`], `i420`
/// [`I420Raw`], `y4m` [`Y4m`] at the timeline's rate, `h264` [`H264Encoder`] built as tools/nle built it ([`h264_with`]): `new(qp, gop)`,
/// scene cut, AQ, then one rate arm (two-pass, CBR with the HRD, constant quality, or constant QP). None for any other word.
pub fn video_named_with(name: &str, tb: Timebase, opts: H264Opts) -> Option<Box<dyn VideoEncoder>> {
    let (num, den) = (tb.num.max(1) as u32, tb.den.max(1) as u32);
    Some(match name {
        "png" => Box::new(PngSequence),
        "raw" => Box::new(RawSequence),
        "i420" => Box::new(I420Raw::default()),
        "y4m" => Box::new(Y4m::new(den, num)),
        "h264" => Box::new(h264_with(tb, opts)), // NLE5DCLITABLEPASS1 (SR10146): the arm's chain lives in `h264_with` (file tail)
        _ => return None,
    })
}

// ---- H264ENCTWOPASSBLUR (LEDGER SR736): the two-pass plan's options (named tail block) ----
impl H264Encoder {
    /// The options a two-pass export's second pass is planned with ([`H264Encoder::with_two_pass`]; h264enc_core's
    /// `Encoder::planned_with`): x264's qcomp, complexity blur, QP blur and I rule. Without this call, x264's defaults
    /// (`Pass2Opts::default()`); unread without a plan.
    pub fn with_pass2_opts(mut self, opts: Pass2Opts) -> H264Encoder {
        self.rgba = self.rgba.with_pass2_opts(opts);
        self
    }
}

// ---- H264ENCTWOPASSQCOMPCLI (LEDGER SR753): the two-pass plan's options from the table and the CLI (named tail block) ----
/// The plan options of [`video_named_with`]'s two-pass arm: x264's defaults ([`Pass2Opts::default`]) with the given qcomp and
/// complexity blur (and SR766's QP blur, SR773's qpstep) in place; `pass2_of(None, None, None, None)` is the Default, so a table call without them codes SR736's bytes.
pub fn pass2_of(qcomp: Option<(i64, i64)>, cplxblur: Option<u32>, qblur_q8: Option<u32>, qpstep: Option<u8>) -> Pass2Opts {
    let d = Pass2Opts::default();
    Pass2Opts { qcomp: qcomp.unwrap_or(d.qcomp), cplxblur: cplxblur.unwrap_or(d.cplxblur), qblur_q8: qblur_q8.unwrap_or(d.qblur_q8), qpstep: qpstep.unwrap_or(d.qpstep), ..d }
}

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

// ---- H264ENCSCENECUTKEYINTMIN (LEDGER SR757): the min-keyint option of the H.264 export (named tail block) ----
impl H264Encoder {
    /// The scene cut's min keyint (h264enc_core's `Config::min_keyint`, x264's `--min-keyint`, `nle export --min-keyint N`):
    /// Some(n) clamped to 1..=gop / 2 + 1 as x264 clamps; None = gop / 4, the pinned stream. Unread without a scene cut.
    pub fn with_min_keyint(mut self, n: Option<u32>) -> H264Encoder {
        self.rgba.cfg.min_keyint = n;
        self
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
// ---- STRIAEXPORTPRESETSNEXT (LEDGER SR989): a preset's scale, the export frame through THE one scaler (named tail block) ----
/// An encoder over a reduced frame ([`ExportPreset::scale`], `proxy` = 2): each handed frame is sampled through THE one
/// scaler (timeline_core's `Canvas::blit_policy`, yuv_core::scale's `nearest_rows`, `SizePolicy::Stretch`) into
/// [`scaled_size`] and handed to `inner`; every other call is `inner`'s, and [`VideoEncoder::coded_size`] states the
/// reduced size so the track header and video.json name it.
pub struct Scaled {
    inner: Box<dyn VideoEncoder>,
    div: u32,
}

/// `inner` over frames divided by `div`; `div` 0 or 1 hands `inner` back itself (the export byte-identical).
pub fn scaled(inner: Box<dyn VideoEncoder>, div: u8) -> Box<dyn VideoEncoder> {
    if div <= 1 {
        return inner;
    }
    Box::new(Scaled { inner, div: div as u32 })
}

/// The coded size of a `w x h` frame divided by `div` (timeline_core's, STRIAEXPORTPRESETSTHREE SR9021: the kernel's export reads it too).
pub use timeline_core::export_presets::scaled_size;

impl VideoEncoder for Scaled {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, ExportError> {
        let (dw, dh) = scaled_size(width, height, self.div);
        let still = timeline_core::view::Still { width, height, rgba: rgba.to_vec() };
        let mut c = timeline_core::view::Canvas::new(dw, dh, timeline_core::view::Order::Rgba);
        c.blit_policy(&still, 0, 0, dw, dh, timeline_core::SizePolicy::Stretch);
        self.inner.encode(dw, dh, &c.px)
    }
    fn flush(&mut self) -> Result<Vec<Access>, ExportError> {
        self.inner.flush()
    }
    fn config(&self) -> VideoConfig {
        self.inner.config()
    }
    fn layout(&self) -> Layout {
        self.inner.layout()
    }
    fn colour(&mut self, reels: (u8, u8)) -> Option<Colour> {
        self.inner.colour(reels)
    }
    fn bitrate_hint(&self) -> Option<(u32, u32)> {
        self.inner.bitrate_hint()
    }
    fn coded_size(&self, width: u32, height: u32) -> (u32, u32) {
        let (dw, dh) = scaled_size(width, height, self.div);
        self.inner.coded_size(dw, dh) // NLE5-RAW-SIZE-SCALE (SR10139): the inner's statement of it (identity but for I420Raw / Y4m's latch)
    }
}

// ---- STRIAPROXYMEDIA (LEDGER SR882): the half-size encoder a preview proxy is exported through (named tail block) ----
/// STRIAPROXYMEDIA (LEDGER SR882): the proxy's size for a `w x h` frame: half each side, even, at least 2.
pub fn half_size(w: u32, h: u32) -> (u32, u32) {
    ((w / 2).max(2) & !1, (h / 2).max(2) & !1)
}

/// STRIAPROXYMEDIA (LEDGER SR882): any [`VideoEncoder`] fed each frame at [`half_size`]: the frame scaled through the editor's
/// ONE fit (`timeline_core::view::Canvas::blit_fit`, yuv_core::scale's `nearest_rows` over the RGBA as a mono picture),
/// over `FIELD`, then the inner encoder. [`VideoEncoder::out_size`] reports the half size, so the MP4 track states it.
/// The export has no scale knob: a proxy is [`export_as_with`] over `HalfSize(video_named("h264", tb))`.
pub struct HalfSize(pub Box<dyn VideoEncoder>);

impl VideoEncoder for HalfSize {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, ExportError> {
        use timeline_core::view::{Canvas, FIELD, Order, Still};
        let (dw, dh) = half_size(width, height);
        let mut c = Canvas::new(dw, dh, Order::Rgba);
        c.rect(0, 0, dw as i64, dh as i64, FIELD);
        c.blit_fit(&Still { width, height, rgba: rgba.to_vec() }, 0, 0, dw, dh);
        self.0.encode(dw, dh, &c.px)
    }
    fn flush(&mut self) -> Result<Vec<Access>, ExportError> {
        self.0.flush()
    }
    fn config(&self) -> VideoConfig {
        self.0.config()
    }
    fn layout(&self) -> Layout {
        self.0.layout()
    }
    fn colour(&mut self, reels: (u8, u8)) -> Option<Colour> {
        self.0.colour(reels)
    }
    fn bitrate_hint(&self) -> Option<(u32, u32)> {
        self.0.bitrate_hint()
    }
    fn out_size(&self, w: u32, h: u32) -> (u32, u32) {
        half_size(w, h)
    }
}

// ---- STRIAAACRATECAP (LEDGER SR9867): the AAC-LC rate cap, refused by name (named tail block) ----
/// The largest frame one AAC-LC channel may spend (bits, the decoder's input buffer, §4.5.3). MIRRORS audio_core
/// `aac/enc.rs` :126 `AU_MAX_BITS`; it and the two below are private there, so they are written ONCE here and the
/// `striaaacratecap_cap_values` test in tests/nle.rs pins the caps they give (NLE-AAC-RATE-CAP-CORE owes the move).
const AAC_AU_MAX_BITS: u64 = 6144;
/// The frame's bits outside the channels' budget. MIRRORS audio_core `aac/enc.rs` :129 `FRAME_OVERHEAD` (3 + 4 + 1 + 3 + 7).
const AAC_FRAME_OVERHEAD: u64 = 18;
/// Room for the largest M/S mask. MIRRORS audio_core `aac/enc.rs` :130 `MS_MASK_MAX`.
const AAC_MS_MASK_MAX: u64 = 128;

/// The largest bitrate (bits per second) audio_core's AAC-LC encoder codes at `rate` with `channels` without clamping:
/// the rate whose mean frame fits the encoder's largest frame, `(6144 * channels - 18 - 128) * rate / 1024`. Above it
/// `Encoder::new` clamps its per-channel budget and the stream carries less than the track states. `None` for a rate that
/// is not an AAC rate or channels outside 1..=2 (the encoder's own refusals). 48 kHz mono 281156, 48 kHz stereo
/// 569156, 96 kHz stereo 1138312.
pub fn aac_max_bitrate(rate: u32, channels: u16) -> Option<u32> {
    use gneiss_pal::dsp::audio::aac::{RATES, enc::FRAME};
    if !RATES.contains(&rate) || !(1..=2).contains(&channels) {
        return None;
    }
    let frame = AAC_AU_MAX_BITS * channels as u64 - AAC_FRAME_OVERHEAD - AAC_MS_MASK_MAX;
    Some((frame * rate as u64 / FRAME as u64) as u32)
}

/// The ceiling no mix can lift: [`aac_max_bitrate`] at the highest AAC rate in stereo, as `(kb/s, rate)` (1138, 96000).
pub fn aac_ceiling() -> (u32, u32) {
    let rate = gneiss_pal::dsp::audio::aac::RATES.iter().copied().max().unwrap_or(96_000);
    (aac_max_bitrate(rate, 2).unwrap_or(0) / 1000, rate)
}

/// The sink's check at each audio step: `aac:<k>` above the mix's cap ([`aac_max_bitrate`]) is [`ExportError::AacCap`];
/// every other audio word, and a mix the encoder refuses on its own (rate, channels), passes.
pub(crate) fn striaaacratecap_check(audio: AudioOut, rate: u32, ch: u16) -> Result<(), ExportError> {
    let AudioOut::Aac(kbps) = audio else { return Ok(()) };
    match aac_max_bitrate(rate, ch) {
        Some(cap) if kbps as u64 * 1000 > cap as u64 => Err(ExportError::AacCap { kbps, cap_kbps: cap / 1000, rate, channels: ch }),
        _ => Ok(()),
    }
}

// ---- NLE5DCLITABLEPASS1 (LEDGER SR10146): the table's h264 arm as a concrete encoder (named tail block) ----
/// THE h264 arm of [`video_named_with`], handed back as the concrete [`H264Encoder`]: `new(qp, gop)`, scene cut, AQ, min
/// keyint, then one rate arm (two-pass, CBR with the HRD, constant quality, or constant QP). A caller that needs the encoder's
/// [`H264Encoder::stats`] handle (tools/nle `pass1_stats`) takes this; every other caller takes [`video_named_with`].
pub fn h264_with(tb: Timebase, opts: H264Opts) -> H264Encoder {
    let (num, den) = (tb.num.max(1) as u32, tb.den.max(1) as u32);
    let e = H264Encoder::new(opts.qp, opts.gop.unwrap_or((den / num).max(1))).with_scenecut(opts.scenecut).with_aq(opts.aq).with_min_keyint(opts.min_keyint);
    match (opts.bitrate, opts.crf, opts.two_pass_stats) {
        (Some(k), _, Some(stats)) => e.with_pass2_opts(pass2_of(opts.qcomp, opts.cplxblur, opts.qblur_q8, opts.qpstep)).with_two_pass(k, den, num, stats),
        (Some(k), _, None) => e.with_hrd(opts.hrd).with_bitrate(k, den, num),
        (None, Some(c), _) => e.with_quality(c, den, num),
        (None, None, _) => e,
    }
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
