// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The video decoder seam (PLAYBACK M3).
//!
//! [`VideoDecoder`] is the contract every codec implements: packets in (decode order), frames out
//! (presentation order, each stamped with its pts in ns). [`decoder_for`] picks one for a track.
//! Today the registry holds [`TestPattern`], which decodes UnaOS's `utp1` stream exactly and
//! stands in — honestly labelled — for any codec whose decoder has not landed, so the whole
//! player (demux → decode → clock → sink) runs before AV1 does. AV1 arrives as `video::av1` from
//! AVCODEC (LEDGER SR24) behind the `av1` feature: that module provides
//! `av1::Av1Decoder::new(&Track) -> Result<Av1Decoder, DecodeError>` implementing
//! [`VideoDecoder`], and the registry arm below is already written against it. VP8 (WebM `V_VP8`,
//! MP4 `vp08`) is real: [`vp8::Vp8Decoder`] over `vp8_core` (VP8CORE, LEDGER SR40). VP9 (WebM
//! `V_VP9`, MP4 `vp09`, profiles 0 and 2) is real: [`vp9::Vp9Decoder`] over `vp9_core` (VP9CORE,
//! LEDGER SR116). H.264 / AVC (MP4 `avc1` / `avc3`, Matroska `V_MPEG4/ISO/AVC`; Baseline, Main and
//! High at 8-bit 4:2:0) is real: [`h264::H264Decoder`] over `h264_core` (H264CORE, LEDGER SR133). H.265 / HEVC (MP4
//! `hvc1` / `hev1`, Matroska `V_MPEGH/ISO/HEVC`; 8-bit 4:2:0 intra pictures) is real behind the `hevc` feature:
//! `hevc::HevcDecoder` over `hevc_core` (HEVCPAL, LEDGER SR215).

use super::demux::{Codec, Packet, Track};
use super::demux::build::TestPatternPacket;
// AV1COLOURONE (SR340): COLOURONE's kernel lives in yuv_core (no_std, no alloc, zero deps), shared with av1_core.
pub use yuv_core::Chroma; use yuv_core::{Matrix, Picture, KR_KB_601}; // AV1PLAYERCOLOUR (SR347): Chroma re-exported, `to_rgba_colour`'s upsampler
#[cfg(test)]
use yuv_core::{coeffs as yuv_coeffs, KR_KB_709};

/// Decoded pixels: packed 8-bit RGBA, or planar 8-bit 4:2:0 YCbCr (what an AV1 decoder emits), or planar YCbCr above 8 bits
/// (COLOURONE SR328: `I420Hi`, a Main10 picture's samples as decoded). COLOURONE422 (SR359): `I420Hi` is THE plane shape for
/// everything else — `ss` the chroma subsampling as yuv_core's `Picture` takes it ((1, 1) 4:2:0, (1, 0) 4:2:2, (0, 0) 4:4:4;
/// `uv_stride` samples per chroma row), `bit_depth` the luma's and `bit_depth_c` the Cb / Cr planes' (8..=16 each; 8-bit
/// 4:2:2 / 4:4:4 too). `I420` stays the 8-bit 4:2:0 shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pixels {
    Rgba(Vec<u8>),
    I420 { y: Vec<u8>, u: Vec<u8>, v: Vec<u8>, y_stride: usize, uv_stride: usize },
    I420Hi { y: Vec<u16>, u: Vec<u16>, v: Vec<u16>, y_stride: usize, uv_stride: usize, bit_depth: u8, ss: (u32, u32), bit_depth_c: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pts_ns: i64,
    pub pixels: Pixels,
}

impl Frame {
    /// Packed RGBA, row-major, top row first. YCbCr converts with BT.601 limited-range coefficients in fixed point
    /// (Y 16..235, CbCr 16..240 scaled to the sample depth; chroma sited at the 2×2 block) through the ONE kernel
    /// [`Frame::to_rgba_colour`] uses (COLOURONE SR328); at 8 bits its derived table is the historical 298 / 409 / 100 /
    /// 208 / 516 at >> 8, so every caller is byte-identical.
    pub fn to_rgba(&self) -> Vec<u8> {
        self.yuv_rgba(Matrix::Kr(KR_KB_601), false, Chroma::Nearest)
    }

    /// COLOURONE (LEDGER SR328): packed RGBA converted by the source's colour (`Track::colour`, NLEPROBEHDR SR226) —
    /// H.273 MatrixCoefficients 1 BT.709, 4 FCC, 5 / 6 BT.601, 7 SMPTE 240M, 9 BT.2020 non-constant-luminance, 0 identity
    /// (GBR) and 8 YCgCo (MATRIX-MORE, AV1COLOURONE SR340); any other matrix (2 unspecified, 10 BT.2020
    /// constant-luminance, reserved) and `None` take the size
    /// default, BT.601 below HD and BT.709 when the frame is at least 1280 wide or 720 high (the industry default for
    /// untagged video, as ffmpeg's swscale and the browsers do). `full_range == Some(true)` is full range, anything else
    /// limited. Integer only: a sample above 8 bits (`Pixels::I420Hi`) is narrowed to 8 inside the one rounded multiply,
    /// after the conversion (no dither: `yuv_core::to_rgba`'s `dither` is false here). No tone mapping: a PQ / HLG picture
    /// keeps its transfer. The pick (`yuv_core::pick`) and the kernel are `yuv_core`'s (AV1COLOURONE SR340), shared with av1_core
    /// and the kernel Player. AV1PLAYERCOLOUR (SR347): `chroma` is the upsampler, the track's [`chroma_of`] (AV1 bilinear, as
    /// the kernel Player's AV1 path; everything else nearest, COLOURONE's bytes).
    pub fn to_rgba_colour(&self, colour: Option<&super::demux::colour::Colour>, chroma: Chroma) -> Vec<u8> {
        let (m, full) = yuv_core::pick(colour.map(|c| c.matrix), colour.and_then(|c| c.full_range), self.width, self.height);
        self.yuv_rgba(m, full, chroma)
    }

    /// The one kernel, the caller's chroma upsampling (nearest: the 2x2 block at 4:2:0, COLOURONE's bytes), no dither;
    /// COLOURONE422 (SR359): an `I420Hi` frame at its own subsampling and per-plane depths (`yuv_core::to_rgba_depths`).
    fn yuv_rgba(&self, m: Matrix, full: bool, up: Chroma) -> Vec<u8> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut out = vec![0u8; w * h * 4];
        match &self.pixels {
            Pixels::Rgba(p) => return p.clone(),
            Pixels::I420 { y, u, v, y_stride, uv_stride } => {
                let p = Picture { w, h, y: &y[..], u: &u[..], v: &v[..], y_stride: *y_stride, uv_stride: *uv_stride, ss: (1, 1), mono: false, bit_depth: 8, full };
                yuv_core::to_rgba(&p, m, up, false, &mut out);
            }
            Pixels::I420Hi { y, u, v, y_stride, uv_stride, bit_depth, ss, bit_depth_c } => {
                let p = Picture { w, h, y: &y[..], u: &u[..], v: &v[..], y_stride: *y_stride, uv_stride: *uv_stride, ss: *ss, mono: false, bit_depth: *bit_depth as u32, full };
                yuv_core::to_rgba_depths(&p, *bit_depth_c as u32, m, up, false, &mut out);
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// No decoder for this codec is built in.
    Unsupported(String),
    /// The bitstream is malformed.
    Corrupt(String),
    /// CODECSIZE (LEDGER SR10640): this packet asked for more than its share of work, or was stopped. The decoder is whole: the
    /// last picture stands, the next packet has its own share, and the pictures are right again from the next keyframe.
    Heavy(String),
}

/// CODECSIZE (SR10640): what a core refused by the caller's budget is to a player: a packet left out, or (its picture too
/// large, no memory for it) a stream it cannot play.
fn over(r: budget_core::Refused, why: impl std::fmt::Display) -> DecodeError {
    use budget_core::Refused::*;
    match r {
        Work | Stopped => DecodeError::Heavy(why.to_string()),
        Output | Bytes | Memory => DecodeError::Unsupported(why.to_string()),
    }
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Unsupported(s) => write!(f, "no decoder: {s}"),
            DecodeError::Corrupt(s) => write!(f, "corrupt bitstream: {s}"),
            DecodeError::Heavy(s) => write!(f, "too heavy: {s}"),
        }
    }
}
impl std::error::Error for DecodeError {}

/// A video codec. Packets arrive in decode order with their track's timestamps; frames leave
/// in presentation order with `pts_ns` set. A decoder with reordering delay returns `Ok(None)`
/// until it has a frame and drains the rest on [`VideoDecoder::flush`].
pub trait VideoDecoder: Send {
    fn name(&self) -> &'static str;
    fn decode(&mut self, pkt: &Packet) -> Result<Option<Frame>, DecodeError>;
    /// End of stream (or before a seek): return every frame still held, in presentation order.
    fn flush(&mut self) -> Vec<Frame> {
        Vec::new()
    }
    /// Why a picture was lost at the last [`VideoDecoder::flush`], once: it has frames to give, and no other place to say so (SR10873).
    fn take_lost(&mut self) -> Option<DecodeError> {
        None
    }
    /// How many pictures were lost so far (SR10876): torn, refused, or in need of a lost one. A `decode` that gives nothing and raises this is a
    /// packet whose picture is lost: the film goes on, and the last picture stands. A decoder that ends the film at a broken packet
    /// ([`DecodeError::Corrupt`]) has none to count.
    fn lost_pictures(&self) -> u64 {
        0
    }
    /// SR11083: how many pictures could not be shown so far because decoding began inside an intra refresh. They are not lost: nothing is damaged.
    fn lead_in_pictures(&self) -> u64 {
        0
    }
    /// SR10961: the size its pictures are shown at, where the stream's own headers say it before a picture is there.
    fn picture_size(&self) -> Option<(u32, u32)> {
        None
    }
    /// Forget all state (after a seek; the next packet is a keyframe).
    fn reset(&mut self) {}
    /// True when frames are the codec's real output; false for a stand-in (the test pattern
    /// standing in for a codec with no decoder yet).
    fn is_real(&self) -> bool {
        true
    }
}

/// Pick the decoder for a video track.
///
/// `utp1` → [`TestPattern`] (real: it is that stream's decoder). VP8 → [`vp8::Vp8Decoder`]. VP9 →
/// [`vp9::Vp9Decoder`]. H.264 → [`h264::H264Decoder`]. AV1 →
/// `av1::Av1Decoder` when the `av1` feature is on. HEVC → `hevc::HevcDecoder` when the `hevc` feature is on. Anything else → `Err(Unsupported)`; the caller may then ask for
/// [`TestPattern::stand_in`] to keep the pipeline (clock, scheduling, sink) running, which marks
/// itself `is_real() == false`.
pub fn decoder_for(track: &Track) -> Result<Box<dyn VideoDecoder>, DecodeError> {
    match &track.codec {
        Codec::TestPattern => Ok(Box::new(TestPattern::new(track))),
        Codec::Vp8 => Ok(Box::new(vp8::Vp8Decoder::new(track)?)),
        Codec::Vp9 => Ok(Box::new(vp9::Vp9Decoder::new(track)?)),
        Codec::Avc => Ok(Box::new(h264::H264Decoder::new(track)?)),
        #[cfg(feature = "av1")]
        Codec::Av1 => Ok(Box::new(av1::Av1Decoder::new(track)?)),
        #[cfg(feature = "hevc")]
        Codec::Hevc => Ok(Box::new(hevc::HevcDecoder::new(track)?)),
        other => Err(DecodeError::Unsupported(format!("{other:?} ({})", track.codec_name))),
    }
}

/// DEMUXWIRE (LEDGER SR213): the reorder depth of a video track, read by its codec core from the track's decoder
/// configuration — what `Demuxer::derive_dts` takes to give a Matroska track decode times (demux_core links no decoder).
/// H.264 → `h264_core::ps::avcc_reorder_depth` (avcC); AV1 → `av1_core::image::av1c_reorder_depth` (av1C) when the `av1`
/// feature is on; HEVC → `hevc::hvcc_reorder_depth` (hvcC's sps_max_num_reorder_pics, HEVCPAL SR215) when the `hevc`
/// feature is on. Anything else → `None`: VP9 (exact: a superframe is presented in decode order) stays
/// `DecodeTime::Presentation`. The one dispatch both of Stria's opens (the editor's and
/// the Player's) pass by name.
pub fn reorder_depth(track: &Track) -> Option<u32> {
    match &track.codec {
        Codec::Avc => h264_core::ps::avcc_reorder_depth(&track.config),
        #[cfg(feature = "av1")]
        Codec::Av1 => av1_core::image::av1c_reorder_depth(&track.config),
        #[cfg(feature = "hevc")]
        Codec::Hevc => hevc::hvcc_reorder_depth(&track.config),
        _ => None,
    }
}

/// NLEPROBEHDRWIRE (LEDGER SR305): the bitstream's colour of a video track, read by its codec core from the track's decoder
/// configuration — what `Demuxer::fill_colour` takes as the fallback for what the container did not say (NLEPROBEHDR SR226;
/// demux_core links no decoder, the [`reorder_depth`] shape). H.264 → `h264_core::ps::avcc_sps`'s VUI (only when
/// video_signal_type is present); AV1 → `av1_core::image::stream_codes` (the av1C configOBUs, else `first`'s in-band sequence header, AV1INBANDCOLOUR SR366) mapped by `Colour::from_av1` (KERNELCOLOUR B952; color_config, plus the METADATA OBUs' content light
/// levels and mastering display) when the `av1` feature is on; VP9 → `vp9_core::header::header_codes` (the first key frame's
/// color_space / color_range, AV1INBANDSIZE SR379's VP9-INBAND-COLOUR). Anything else → `None` (HEVC-VUI is owed: hevc_core's SPS
/// carries the VUI colour, but its hvcC SPS reader is still the depth's own walk). Both of Stria's opens pass it by name
/// beside [`reorder_depth`].
pub fn colour_of(track: &Track, first: &[u8]) -> Option<super::demux::colour::Colour> {
    use super::demux::colour::Colour;
    match &track.codec {
        Codec::Avc => {
            let s = h264_core::ps::avcc_sps(&track.config)?;
            if !s.video_signal_type {
                return None;
            }
            Some(Colour {
                primaries: s.colour_primaries,
                transfer: s.transfer_characteristics,
                matrix: s.matrix_coefficients,
                full_range: Some(s.full_range),
                mastering: None,
                light: None,
            })
        }
        #[cfg(feature = "av1")]
        Codec::Av1 => av1_core::image::stream_codes(&track.config, first).map(|(c, l, m)| Colour::from_av1(c, l, m)), // KERNELCOLOUR (B952): the one mapping, the kernel Player's too; AV1INBANDCOLOUR (SR366): `first` the track's first sample
        Codec::Vp9 => vp9_core::header::header_codes(first).map(|(primaries, transfer, matrix, full)| Colour { primaries, transfer, matrix, full_range: Some(full), mastering: None, light: None }), // AV1INBANDSIZE (SR379): VP9-INBAND-COLOUR, host only (the kernel decodes no VP9)
        _ => None,
    }
}

/// AV1PLAYERCOLOUR (LEDGER SR347): the chroma upsampling a video track's frames convert with ([`Frame::to_rgba_colour`]'s
/// `chroma`), the [`colour_of`] dispatch shape: AV1 -> `Chroma::Bilinear` (9-3-3-1, the kernel Player's `colour_rgba_av1`, so
/// the two agree pixel for pixel) when the `av1` feature is on; anything else -> `Chroma::Nearest` (COLOURONE's bytes, the
/// kernel's `colour_rgba_vp8`). Both of Stria's RGBA sinks (`media_bus`'s `BusSink`, `nle`'s `src_rgba`) pass it.
pub fn chroma_of(track: &Track) -> Chroma {
    match &track.codec {
        #[cfg(feature = "av1")]
        Codec::Av1 => Chroma::Bilinear,
        _ => Chroma::Nearest,
    }
}

#[cfg(feature = "av1")]
pub mod av1;
pub mod vp8;
pub mod h264;
#[cfg(feature = "hevc")]
pub mod hevc;
pub mod vp9;

// ---------------------------------------------------------------------------------------------
// TestPattern
// ---------------------------------------------------------------------------------------------

/// Deterministic colour bars plus a frame counter.
///
/// For a `utp1` packet the counter is the frame ordinal the packet carries. As a stand-in for a
/// codec with no decoder, the counter is `round(pts / frame_duration)` (frame duration from the
/// track: span ÷ sample count), so frame N of a real file still shows N and the scheduling can be
/// checked against Chromium's frame times. Layout (any size ≥ 64×48): seven 75 % bars (white,
/// yellow, cyan, green, magenta, red, blue) over the top 2/3; the bottom 1/3 black with the
/// counter as white 5×7 digits in a [`COUNTER_DIGITS`]-wide field, scale chosen to fit.
pub struct TestPattern {
    width: u32,
    height: u32,
    timebase: super::demux::Timebase,
    frame_ns: i64,
    stand_in: bool,
}

/// SWAPBACKVPLAY (rmbp-ledger B956): the painter is demux_core's (`build::test_pattern_rgba`), the kernel's stand-in too.
pub use super::demux::build::COUNTER_DIGITS;

impl TestPattern {
    pub fn new(track: &Track) -> Self {
        TestPattern {
            width: track.width.max(64),
            height: track.height.max(48),
            timebase: track.timebase,
            frame_ns: super::demux::build::stand_in_frame_ns(track),
            stand_in: false,
        }
    }
    /// A test pattern standing in for a codec without a decoder (see the type docs).
    pub fn stand_in(track: &Track) -> Self {
        TestPattern { stand_in: true, ..Self::new(track) }
    }

    /// Render frame `n` at `w×h` as packed RGBA.
    pub fn render(w: u32, h: u32, n: u32) -> Vec<u8> {
        super::demux::build::test_pattern_rgba(w, h, n)
    }

    /// Read the counter back out of a rendered frame (the play-check oracle). Samples the centre
    /// of every glyph cell unit and matches each digit's 5×7 bitmap exactly; `None` if any digit
    /// does not match a glyph.
    pub fn read_counter(rgba: &[u8], w: u32, h: u32) -> Option<u32> {
        super::demux::build::test_pattern_counter(rgba, w, h)
    }
}

impl VideoDecoder for TestPattern {
    fn name(&self) -> &'static str {
        if self.stand_in { "test-pattern (stand-in)" } else { "test-pattern" }
    }
    fn decode(&mut self, pkt: &Packet) -> Result<Option<Frame>, DecodeError> {
        let pts_ns = self.timebase.to_ns(pkt.pts);
        let (n, w, h) = match TestPatternPacket::decode(&pkt.data) {
            Some(p) if !self.stand_in => (p.frame, p.width as u32, p.height as u32),
            None if !self.stand_in => return Err(DecodeError::Corrupt("not a UTP1 packet".into())),
            _ => (super::demux::build::stand_in_counter(pts_ns, self.frame_ns), self.width, self.height),
        };
        let (w, h) = (w.max(64), h.max(48));
        Ok(Some(Frame { width: w, height: h, pts_ns, pixels: Pixels::Rgba(Self::render(w, h, n)) }))
    }
    fn is_real(&self) -> bool {
        !self.stand_in
    }
}

/// SWAPBACKSEEK (LEDGER SR353): the parameter-set NAL units of one sample of a video track — what Stria's
/// `decode_swap::reseed` feeds a fresh decoder before a seek target, so the target decodes with the in-band sets in
/// effect there instead of the pre-seek ones. Re-framed as the track frames its samples (the length size of its
/// avcC / hvcC, else Annex B start codes), through h264_core's ONE splitter (`nal::length_prefixed_units` /
/// `annexb_units`, which hevc_core re-exports); H.264 nal_unit_type 7 / 8, HEVC 32 / 33 / 34 (hevc_core's header read).
/// `None` = the codec carries no parameter-set NALs (VP8, VP9, AV1, `utp1`; HEVC without the `hevc` feature);
/// `Some(empty)` = this sample carries none (or does not split). The [`reorder_depth`] / [`colour_of`] dispatch shape.
pub fn param_sets(track: &Track, data: &[u8]) -> Option<Vec<u8>> {
    let (is_set, len): (fn(&[u8]) -> bool, Option<usize>) = match &track.codec {
        Codec::Avc => (
            |u| matches!(u.first().map(|b| b & 0x1F), Some(7 | 8)),
            if track.config.is_empty() { None } else { h264_core::nal::parse_avcc(&track.config).ok().map(|c| c.nal_length_size) },
        ),
        #[cfg(feature = "hevc")]
        Codec::Hevc => (
            |u| hevc_core::nal::parse_header(u).is_ok_and(|h| matches!(h.nal_type, 32..=34)),
            if track.config.is_empty() { None } else { hevc_core::nal::parse_hvcc(&track.config).ok().map(|c| c.nal_length_size) },
        ),
        _ => return None,
    };
    let units = match len {
        Some(n) => h264_core::nal::length_prefixed_units(data, n).unwrap_or_default(),
        None if track.config.is_empty() => h264_core::nal::annexb_units(data),
        None => Vec::new(),
    };
    let mut out = Vec::new();
    for u in units.into_iter().filter(|u| is_set(u)) {
        match len {
            Some(n) => out.extend_from_slice(&(u.len() as u32).to_be_bytes()[4 - n..]),
            None => out.extend_from_slice(&[0, 0, 0, 1]),
        }
        out.extend_from_slice(u);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::demux::build::{self, Mp4Options};
    use crate::dsp::demux::Demuxer;

    #[test]
    fn counter_round_trips_at_many_sizes() {
        for &(w, h) in &[(64, 48), (320, 240), (640, 480), (1920, 1080), (97, 61)] {
            for n in [0u32, 1, 7, 42, 999, 123_456] {
                let px = TestPattern::render(w, h, n);
                assert_eq!(TestPattern::read_counter(&px, w, h), Some(n), "{w}x{h} n={n}");
            }
        }
    }

    #[test]
    fn bars_are_where_the_layout_says() {
        let px = TestPattern::render(320, 240, 5);
        let at = |x: usize, y: usize| px[(y * 320 + x) * 4..(y * 320 + x) * 4 + 3].to_vec();
        assert_eq!(at(10, 10), vec![191, 191, 191]);
        assert_eq!(at(70, 100), vec![191, 191, 0]);
        assert_eq!(at(310, 150), vec![0, 0, 191]);
        assert_eq!(at(2, 238), vec![0, 0, 0]);
    }

    #[test]
    fn utp1_stream_decodes_to_its_ordinals() {
        let file = build::mp4(&[build::test_pattern_track(1, 160, 120, 25, 30, 10)], &Mp4Options::default());
        let mut d = Demuxer::open(file).unwrap();
        let t = d.tracks()[0].clone();
        let mut dec = decoder_for(&t).unwrap();
        assert!(dec.is_real());
        let mut i = 0;
        while let Some(p) = d.next_packet() {
            let f = dec.decode(&p).unwrap().unwrap();
            assert_eq!(f.pts_ns, i as i64 * 40_000_000);
            assert_eq!(TestPattern::read_counter(&f.to_rgba(), f.width, f.height), Some(i));
            i += 1;
        }
        assert_eq!(i, 30);
    }

    #[test]
    fn unsupported_codec_is_named_and_stand_in_is_labelled() {
        // HEVC has a decoder since HEVCPAL (SR215); MPEG-4 Part 2 Visual (`mp4v`) is mapped by no demux_core arm
        // (Codec::Other) and decoded by no core.
        let mut t = build::test_pattern_track(1, 320, 240, 10, 10, 10).spec;
        t.fourcc = *b"mp4v";
        t.config_box = None;
        let file = build::mp4(&[build::MediaTrack { spec: t, samples: vec![] }], &Mp4Options::default());
        let d = Demuxer::open(file).unwrap();
        assert!(matches!(decoder_for(&d.tracks()[0]), Err(DecodeError::Unsupported(_))));
        let s = TestPattern::stand_in(&d.tracks()[0]);
        assert!(!s.is_real());
    }

    /// SWAPBACKVPLAY (rmbp-ledger B956): Stria's stand-in paints demux_core's ONE painter — an `mp4v` 64x48 reel's sample 1
    /// hashes to the kernel's `tests nle` `STANDIN_KAT` (FNV-1a 64), pinned again by demux_core's `build::tests::stand_in_kat`.
    #[test]
    fn stand_in_paints_the_shared_kat() {
        let mut t = build::test_pattern_track(1, 64, 48, 25, 4, 1);
        t.spec.fourcc = *b"mp4v";
        t.spec.config_box = None;
        let d = Demuxer::open(build::mp4(&[t], &Mp4Options::default())).unwrap();
        let tr = d.tracks()[0].clone();
        let mut s = TestPattern::stand_in(&tr);
        let pk = d.packet_at(d.track_samples(0).nth(1).unwrap());
        let f = s.decode(&pk).unwrap().unwrap();
        let fnv = f.to_rgba().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
        assert_eq!(fnv, 0xdb29_ef26_80d9_5484);
    }

    /// VP8CORE (SR40): the WPT VP8 WebM through the registry. Every frame's I420 was byte-identical
    /// to the planes Chromium's own decoder presented (play-check --i420-oracle, 60/60); the FNV-1a over
    /// all 60 frames pins that answer here. VIDEO-VECTORS-IN-TREE (LEDGER SR1473): read from the tree's ONE copy,
    /// demux_core's `tests/data/wpt/` (provenance and licence in its NOTICE; the same file and sha256 as demux_core's
    /// tests/data/vectors.txt), its sha256 checked; nothing is fetched and an absent file FAILS, never skips.
    #[test]
    fn vp8_webm_decodes_to_chromiums_frames() {
        const NAME: &str = "test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm";
        const SHA: &str = "032d3fd8d1a0301820f5531d58477f9d54c42e2c43d4738fef97035b43ca5df0";
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/libs/media/demux_core/tests/data/wpt").join(NAME);
        let o = std::process::Command::new("sha256sum").arg(&path).output().unwrap_or_else(|e| panic!("{NAME}: cannot run sha256sum: {e}"));
        assert!(o.status.success(), "{NAME}: {} is not in the tree", path.display());
        assert_eq!(String::from_utf8_lossy(&o.stdout).split_whitespace().next(), Some(SHA), "{NAME}: {} has the wrong sha256", path.display());
        let mut d = Demuxer::open(std::fs::read(&path).unwrap()).unwrap();
        let vt = d.tracks().iter().find(|t| t.codec == Codec::Vp8).unwrap().clone();
        let mut dec = decoder_for(&vt).unwrap();
        assert!(dec.is_real());
        assert_eq!(dec.name(), "vp8 (vp8_core)");
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut n = 0;
        while let Some(p) = d.next_packet() {
            if p.track != vt.id {
                continue;
            }
            if let Some(f) = dec.decode(&p).unwrap() {
                assert_eq!((f.width, f.height), (320, 240));
                let Pixels::I420 { y, u, v, .. } = &f.pixels else { panic!("not I420") };
                for b in y.iter().chain(u).chain(v) {
                    h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3);
                }
                n += 1;
            }
        }
        assert_eq!(n, 60);
        assert_eq!(format!("{h:016x}"), "1cf9f393b689319c", "VP8 frames moved off Chromium's answer");
    }

    /// VP9CORE (SR116): a vp09 track gets the real decoder, and a chunk it cannot parse is a named
    /// error, never a stand-in frame.
    #[test]
    fn vp9_track_gets_vp9_core() {
        let mut t = build::test_pattern_track(1, 320, 240, 10, 10, 10).spec;
        t.fourcc = *b"vp09";
        t.config_box = Some(*b"vpcC");
        t.config = vec![1, 0, 0, 0, 0, 10, 8, 0, 0, 0, 0, 0];
        let file = build::mp4(&[build::MediaTrack { spec: t, samples: vec![] }], &Mp4Options::default());
        let d = Demuxer::open(file).unwrap();
        let vt = d.tracks()[0].clone();
        assert_eq!(vt.codec, Codec::Vp9);
        let mut dec = decoder_for(&vt).unwrap();
        assert!(dec.is_real());
        assert_eq!(dec.name(), "vp9 (vp9_core)");
        let pkt = crate::dsp::demux::Packet { track: vt.id, pts: 0, dts: 0, duration: 0, keyframe: true, data: vec![0x55; 16], discard_ns: 0 };
        assert!(matches!(dec.decode(&pkt), Err(DecodeError::Corrupt(_))));
        let empty = crate::dsp::demux::Packet { data: vec![], ..pkt };
        assert_eq!(dec.decode(&empty), Ok(None));
    }

    /// H264CORE (SR133): an avc1 track gets the real decoder (its avcC read at construction), a
    /// sample it cannot parse is a lost picture, never a stand-in frame, and an empty one is
    /// nothing, unless the file marks it as a key sample.
    #[test]
    fn h264_track_gets_h264_core() {
        let mut t = build::test_pattern_track(1, 320, 240, 10, 10, 10).spec;
        t.fourcc = *b"avc1";
        t.config_box = Some(*b"avcC");
        // AVCDecoderConfigurationRecord: version 1, Baseline, level 3.0, 4-byte lengths, no
        // parameter sets yet (they may arrive in band).
        t.config = vec![1, 66, 0, 30, 0xff, 0xe0, 0];
        let file = build::mp4(&[build::MediaTrack { spec: t, samples: vec![] }], &Mp4Options::default());
        let d = Demuxer::open(file).unwrap();
        let vt = d.tracks()[0].clone();
        assert_eq!(vt.codec, Codec::Avc);
        let mut dec = decoder_for(&vt).unwrap();
        assert!(dec.is_real());
        assert_eq!(dec.name(), "h264 (h264_core)");
        let pkt = crate::dsp::demux::Packet { track: vt.id, pts: 0, dts: 0, duration: 0, keyframe: true, data: vec![0x55; 16], discard_ns: 0 };
        assert_eq!((dec.decode(&pkt), dec.lost_pictures()), (Ok(None), 1)); // SR10966: the film goes on
        // an empty one: nothing in a group, a lost entry picture where the file marks one (SR10967)
        for (keyframe, lost) in [(false, 1), (true, 2)] {
            let empty = crate::dsp::demux::Packet { data: vec![], keyframe, ..pkt.clone() };
            assert_eq!((dec.decode(&empty), dec.lost_pictures()), (Ok(None), lost));
        }
        assert!(dec.flush().is_empty());
    }

    #[test]
    fn i420_to_rgba_bt601_limited() {
        // Y=235 Cb=Cr=128 → white; Y=16 → black; Y=81 Cb=90 Cr=240 → BT.601 red (≈255,0,0).
        let f = |y: u8, u: u8, v: u8| {
            Frame { width: 2, height: 2, pts_ns: 0, pixels: Pixels::I420 { y: vec![y; 4], u: vec![u], v: vec![v], y_stride: 2, uv_stride: 1 } }.to_rgba()[..3].to_vec()
        };
        assert_eq!(f(235, 128, 128), vec![255, 255, 255]);
        assert_eq!(f(16, 128, 128), vec![0, 0, 0]);
        let red = f(81, 90, 240);
        assert!(red[0] >= 253 && red[1] <= 2 && red[2] <= 2, "{red:?}");
    }

    // COLOURONE (LEDGER SR328): the one parametrised conversion.
    use crate::dsp::demux::colour::Colour;

    fn colour(matrix: u8, full: Option<bool>) -> Colour {
        Colour { primaries: 2, transfer: 2, matrix, full_range: full, mastering: None, light: None }
    }
    fn px8(w: u32, h: u32, y: u8, u: u8, v: u8, c: Option<&Colour>) -> Vec<u8> {
        let (cw, ch) = (w.div_ceil(2) as usize, h.div_ceil(2) as usize);
        let pixels = Pixels::I420 { y: vec![y; (w * h) as usize], u: vec![u; cw * ch], v: vec![v; cw * ch], y_stride: w as usize, uv_stride: cw };
        Frame { width: w, height: h, pts_ns: 0, pixels }.to_rgba_colour(c, Chroma::Nearest)[..3].to_vec()
    }

    #[test]
    fn colourone_the_601_limited_table_is_the_historical_one() {
        assert_eq!(yuv_coeffs(KR_KB_601, false, 8), (8, [298, 409, 100, 208, 516], 16, 128));
        // Every caller of to_rgba is byte-identical: None and an explicit BT.601 limited match it on an SD frame.
        let bt601 = colour(6, Some(false));
        for y in (0..=255u8).step_by(5) {
            for u in (0..=255u8).step_by(17) {
                for v in (0..=255u8).step_by(17) {
                    let f = Frame { width: 4, height: 2, pts_ns: 0, pixels: Pixels::I420 { y: vec![y; 8], u: vec![u; 2], v: vec![v; 2], y_stride: 4, uv_stride: 2 } };
                    let old = f.to_rgba();
                    assert_eq!(f.to_rgba_colour(None, Chroma::Nearest), old);
                    assert_eq!(f.to_rgba_colour(Some(&bt601), Chroma::Nearest), old);
                    assert_eq!(f.to_rgba_colour(Some(&colour(2, None)), Chroma::Nearest), old);
                }
            }
        }
    }

    #[test]
    fn colourone_hand_computed_samples() {
        // BT.709 limited 8-bit, Y 120 Cb 140 Cr 100: table (298, 459, 55, 136, 541); yy 104, cb 12, cr -28,
        // c = 298 * 104 + 128 = 31120: R (31120 - 12852) >> 8 = 71, G (31120 - 660 + 3808) >> 8 = 133, B (31120 + 6492) >> 8 = 146.
        assert_eq!(yuv_coeffs(KR_KB_709, false, 8), (8, [298, 459, 55, 136, 541], 16, 128));
        assert_eq!(px8(2, 2, 120, 140, 100, Some(&colour(1, Some(false)))), [71, 133, 146]);
        assert_eq!(px8(2, 2, 120, 140, 100, None), [76, 139, 145], "BT.601 differs");
        // BT.601 full range 8-bit, Y 100 Cb 150 Cr 60: table (256, 359, 88, 183, 454), offsets 0 / 128; c = 25600 + 128:
        // R (25728 - 24412) >> 8 = 5, G (25728 - 1936 + 12444) >> 8 = 141, B (25728 + 9988) >> 8 = 139.
        assert_eq!(yuv_coeffs(KR_KB_601, true, 8), (8, [256, 359, 88, 183, 454], 0, 128));
        assert_eq!(px8(2, 2, 100, 150, 60, Some(&colour(5, Some(true)))), [5, 141, 139]);
        // BT.2020 NCL limited 10-bit (I420Hi), Y 400 Cb 600 Cr 300: table (19077, 27503, 3069, 10657, 35091) at >> 16,
        // offsets 64 / 512; yy 336, cb 88, cr -212, c = 19077 * 336 + 32768 = 6442640:
        // R (6442640 - 5830636) >> 16 = 9, G (6442640 - 270072 + 2259284) >> 16 = 128, B (6442640 + 3088008) >> 16 = 145.
        assert_eq!(yuv_coeffs((2627, 593), false, 10), (16, [19077, 27503, 3069, 10657, 35091], 64, 512));
        let hi = Frame { width: 2, height: 2, pts_ns: 0, pixels: Pixels::I420Hi { y: vec![400; 4], u: vec![600], v: vec![300], y_stride: 2, uv_stride: 1, bit_depth: 10, ss: (1, 1), bit_depth_c: 10 } };
        assert_eq!(hi.to_rgba_colour(Some(&colour(9, Some(false))), Chroma::Nearest)[..4], [9, 128, 145, 255]);
        // A Main10 sample narrowed after the conversion, not before: 601 limited Y 515 Cb 600 Cr 400 is (87, 145, 176);
        // the >> 2 planes (128, 150, 100) through the 8-bit table give (86, 145, 175).
        let m10 = Frame { width: 2, height: 2, pts_ns: 0, pixels: Pixels::I420Hi { y: vec![515; 4], u: vec![600], v: vec![400], y_stride: 2, uv_stride: 1, bit_depth: 10, ss: (1, 1), bit_depth_c: 10 } };
        assert_eq!(m10.to_rgba()[..3], [87, 145, 176]);
        assert_eq!(px8(2, 2, 128, 150, 100, None), [86, 145, 175]);
    }

    #[test]
    fn colourone_untagged_hd_is_bt709() {
        // Matrix 2 (unspecified) and None: BT.601 below HD, BT.709 at 1280 wide or 720 high; to_rgba stays BT.601.
        let (sd, hd) = (px8(2, 2, 120, 140, 100, Some(&colour(2, None))), px8(1280, 2, 120, 140, 100, Some(&colour(2, None))));
        assert_eq!((sd, hd), (vec![76, 139, 145], vec![71, 133, 146]));
        assert_eq!(px8(2, 720, 120, 140, 100, None), [71, 133, 146]);
        assert_eq!(px8(1280, 2, 120, 140, 100, Some(&colour(6, Some(false)))), [76, 139, 145], "a stated matrix wins at HD");
        let f = Frame { width: 1280, height: 2, pts_ns: 0, pixels: Pixels::I420 { y: vec![120; 2560], u: vec![140; 640], v: vec![100; 640], y_stride: 1280, uv_stride: 640 } };
        assert_eq!(f.to_rgba()[..3], [76, 139, 145]);
        // RGBA frames pass through untouched.
        let rgba = Frame { width: 1, height: 1, pts_ns: 0, pixels: Pixels::Rgba(vec![1, 2, 3, 4]) };
        assert_eq!(rgba.to_rgba_colour(Some(&colour(9, Some(true))), Chroma::Nearest), [1, 2, 3, 4]);
    }
}

/// HEVCLEVELLINE (LEDGER SR368, HEVC-LEVEL-LINE): a video track's profile, tier and level as the Player's info line
/// tokens ([`profile_tokens`]), read by its codec core from the track's decoder configuration — the [`reorder_depth`]
/// dispatch shape. H.264 -> `h264_core::ps::avcc_sps` (profile_idc named per H.264 A.2, level_idc; H.264 has no tier);
/// HEVC -> `hevc::hvcc_ptl` (hevc_core's A.3 names) when the `hevc` feature is on. Anything else, or a track with no
/// configuration record (Annex B: the SPS arrives with the first sample), -> `None`.
pub fn profile_level(track: &Track) -> Option<String> {
    match &track.codec {
        Codec::Avc => {
            let s = h264_core::ps::avcc_sps(&track.config)?;
            let profile = match s.profile_idc {
                66 => "Baseline",
                77 => "Main",
                88 => "Extended",
                100 => "High",
                110 => "High10",
                122 => "High422",
                244 => "High444",
                44 => "CAVLC444",
                83 => "ScalableBaseline",
                86 => "ScalableHigh",
                118 => "MultiviewHigh",
                128 => "StereoHigh",
                _ => "Unknown",
            };
            // A.3.1 / A.3.2: level 1b is level_idc 9, or 11 with constraint_set3_flag in Baseline / Main / Extended.
            let one_b = s.level_idc == 9 || (s.level_idc == 11 && s.constraint_set3 && matches!(s.profile_idc, 66 | 77 | 88));
            let level = if one_b { (1, 0xB) } else { (s.level_idc / 10, s.level_idc % 10) };
            Some(profile_tokens(profile, None, level))
        }
        #[cfg(feature = "hevc")]
        Codec::Hevc => hevc::hvcc_ptl(&track.config).map(|p| profile_tokens(p.profile, Some(p.tier), p.level)),
        _ => None,
    }
}

/// HEVCLEVELLINE (SR368): THE one formatter of the profile / tier / level tokens, both codecs':
/// `profile=<name>[ tier=<main|high>] level=<major>[.<minor>]`; minor 0xB is H.264's level "1b".
pub fn profile_tokens(profile: &str, tier: Option<&str>, level: (u8, u8)) -> String {
    let mut s = format!("profile={profile}");
    if let Some(t) = tier {
        s += &format!(" tier={t}");
    }
    match level {
        (m, 0xB) => s += &format!(" level={m}b"),
        (m, 0) => s += &format!(" level={m}"),
        (m, n) => s += &format!(" level={m}.{n}"),
    }
    s
}

#[cfg(test)]
mod profile_tests {
    use super::profile_tokens;

    #[test]
    fn profile_tokens_kat() {
        assert_eq!(profile_tokens("High", None, (4, 1)), "profile=High level=4.1");
        assert_eq!(profile_tokens("Baseline", None, (1, 0xB)), "profile=Baseline level=1b");
        assert_eq!(profile_tokens("Main10", Some("main"), (5, 0)), "profile=Main10 tier=main level=5");
        assert_eq!(profile_tokens("Main422_10", Some("high"), (6, 2)), "profile=Main422_10 tier=high level=6.2");
    }
}

// ── VP9INBANDSWITCH (LEDGER SR400): the ONE host in-band switch step (handlers.md §5 NLEPROBE-HDR's VP9-INBAND-SWITCH) ─────────
// AV1INBANDSWITCH (SR373) / AV1INBANDSIZE (SR379) wrote this as `Av1Decoder::inband`; it moved here unchanged so the VP9 arm
// reports by it too. The rule is `yuv_core::inband::InBand` (av1_core's `StreamDecoder::switch` / `size_switch` and the kernel
// Player's `inband_colour` / `inband_size` delegate to it). `now` is the code points the picture states (AV1: the current sequence
// header's color_config; VP9: the frame's color_space / color_range by `vp9_core::header::colour_codes`), `open` the open's
// colour (`Track::colour`), `chroma` the track's (`chroma_of`). While the codes equal the first stated ones the frame leaves as it
// came, byte-identical; once they differ it leaves CONVERTED by the switched colour through the ONE conversion
// (`Frame::to_rgba_colour`), so the bus sink, the editor's `src_rgba` and play-check pass it through. Wire, once per change:
// `[STRIA] :: video size switch at <pts_ns> <w>x<h>-><w>x<h>`, `[STRIA] :: video colour switch at <pts_ns> matrix=<a>-><b> range=<full|limited>`.
pub(crate) fn inband_frame(st: &mut yuv_core::inband::InBand, now: Option<(u8, u8, u8, bool)>, open: Option<super::demux::colour::Colour>, chroma: Chroma, f: Frame) -> Frame {
    use super::demux::colour::Colour;
    if let Some(((w0, h0), (w1, h1))) = st.size_switch(f.width, f.height) {
        log::info!("[STRIA] :: video size switch at {} {}x{}->{}x{}", f.pts_ns, w0, h0, w1, h1); // AV1INBANDSIZE (SR379): the ONE size rule, once per change; the frame carries its size
    }
    let open4 = open.map(|c| (c.primaries, c.transfer, c.matrix, c.full_range));
    let (now, changed) = st.switch(now, open4);
    let range = |r: Option<bool>| if r == Some(true) { "full" } else { "limited" };
    if let Some((a, b)) = changed {
        log::info!("[STRIA] :: video colour switch at {} matrix={}->{} range={}", f.pts_ns, a, b, range(now.map_or(open.and_then(|c| c.full_range), |n| n.3)));
    }
    let Some((primaries, transfer, matrix, full_range)) = now else { return f };
    let c = Colour { primaries, transfer, matrix, full_range, mastering: open.and_then(|c| c.mastering), light: open.and_then(|c| c.light) };
    let rgba = f.to_rgba_colour(Some(&c), chroma);
    Frame { pixels: Pixels::Rgba(rgba), ..f }
}

// ---- STRIAINFOBITRATE (LEDGER SR728): the video's declared HRD bit rate (named tail block) ----
/// The NAL HRD BitRate (bits per second, SchedSelIdx 0; H264COREHRD SR708's `Sps::nal_hrd`) of an H.264 track's configuration
/// record, through the SPS [`profile_level`] reads; None for another codec or an SPS without one (HEVC's VUI HRD: owed,
/// STRIA-INFO-BITRATE-HEVC).
pub fn hrd_bit_rate(track: &Track) -> Option<u64> {
    match &track.codec {
        Codec::Avc => h264_core::ps::avcc_sps(&track.config)?.nal_hrd.map(|h| h.bit_rate),
        _ => None,
    }
}
