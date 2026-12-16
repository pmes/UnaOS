// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365): the export's options -> encoder table and the AAC-LC cap, moved from Stria's host export
//! (NLE5DCLITABLE SR718, NLE5DCLITABLEPASS1 SR10146, H264ENCTWOPASSQCOMPCLI SR753, STRIAAACRATECAP SR9867).

use alloc::boxed::Box;
use alloc::vec::Vec;

use demux_core::Timebase;
use h264enc_core::rc::{Pass2Opts, PicStat};

use crate::enc::{H264Encoder, I420Raw, PngSequence, RawSequence, Y4m};
use crate::{AudioOut, Codec, Encoder};

/// The H.264 options (`nle export --qp --gop --bitrate --crf --scenecut --min-keyint --aq --hrd --two-pass`). Default:
/// QP 26, a one-second GOP, constant QP, every coding option off.
#[derive(Debug, Clone, PartialEq)]
pub struct H264Opts {
    /// The constant QP, or the rate controller's starting QP.
    pub qp: u8,
    /// The IDR period in frames; None = one second at the timeline's rate.
    pub gop: Option<u32>,
    /// A CBR target in kbit/s; with `two_pass_stats`, the two-pass mean.
    pub bitrate: Option<u32>,
    /// A constant quality; the bitrate wins when both are set.
    pub crf: Option<u8>,
    pub scenecut: Option<u8>,
    pub aq: Option<u8>,
    /// Read with `scenecut` only.
    pub min_keyint: Option<u32>,
    /// Read on the CBR arm only.
    pub hrd: bool,
    /// The first pass's records: with `bitrate`, the second pass of a two-pass export.
    pub two_pass_stats: Option<Vec<PicStat>>,
    /// x264's qcompress of the planned pass as (num, den); None = 0.6.
    pub qcomp: Option<(i64, i64)>,
    /// x264's complexity blur in pictures; None = 20.
    pub cplxblur: Option<u32>,
    /// x264's QP blur in Q8; None = 0.5 (128).
    pub qblur_q8: Option<u32>,
    /// x264's qpstep; None = 4.
    pub qpstep: Option<u8>,
    /// STRIAEXPORT-WORDS (SR1418): B pictures between anchors (0..=4); None = none (the pinned stream).
    pub bframes: Option<u8>,
}

impl Default for H264Opts {
    fn default() -> H264Opts {
        H264Opts { qp: 26, gop: None, bitrate: None, crf: None, scenecut: None, aq: None, min_keyint: None, hrd: false, two_pass_stats: None, qcomp: None, cplxblur: None, qblur_q8: None, qpstep: None, bframes: None }
    }
}

/// The plan options of the two-pass arm: x264's defaults with the given knobs in place.
pub fn pass2_of(qcomp: Option<(i64, i64)>, cplxblur: Option<u32>, qblur_q8: Option<u32>, qpstep: Option<u8>) -> Pass2Opts {
    let d = Pass2Opts::default();
    Pass2Opts { qcomp: qcomp.unwrap_or(d.qcomp), cplxblur: cplxblur.unwrap_or(d.cplxblur), qblur_q8: qblur_q8.unwrap_or(d.qblur_q8), qpstep: qpstep.unwrap_or(d.qpstep), ..d }
}

/// THE encoder table by name with the default H.264 options.
pub fn video_named(name: &str, tb: Timebase) -> Option<Box<dyn Encoder>> {
    video_named_with(name, tb, H264Opts::default())
}

/// THE encoder table by name: `png`, `raw`, `i420`, `y4m` at the timeline's rate, `h264` ([`h264_with`]). None otherwise.
pub fn video_named_with(name: &str, tb: Timebase, opts: H264Opts) -> Option<Box<dyn Encoder>> {
    let (num, den) = (tb.num.max(1) as u32, tb.den.max(1) as u32);
    Some(match name {
        "png" => Box::new(PngSequence),
        "raw" => Box::new(RawSequence),
        "i420" => Box::new(I420Raw::default()),
        "y4m" => Box::new(Y4m::new(den, num)),
        "h264" => Box::new(h264_with(tb, opts)),
        _ => return None,
    })
}

/// THE h264 arm: `new(qp, gop)`, scene cut, AQ, min keyint, then one rate arm (two-pass, CBR with the HRD, constant
/// quality, or constant QP).
pub fn h264_with(tb: Timebase, opts: H264Opts) -> H264Encoder {
    let (num, den) = (tb.num.max(1) as u32, tb.den.max(1) as u32);
    let e = H264Encoder::new(opts.qp, opts.gop.unwrap_or((den / num).max(1))).with_scenecut(opts.scenecut).with_aq(opts.aq).with_min_keyint(opts.min_keyint);
    let e = match opts.bframes { Some(n) => e.with_bframes(n), None => e }; // STRIAEXPORT-WORDS (SR1418): the `bframes N` word
    match (opts.bitrate, opts.crf, opts.two_pass_stats) {
        (Some(k), _, Some(stats)) => e.with_pass2_opts(pass2_of(opts.qcomp, opts.cplxblur, opts.qblur_q8, opts.qpstep)).with_two_pass(k, den, num, stats),
        (Some(k), _, None) => e.with_hrd(opts.hrd).with_bitrate(k, den, num),
        (None, Some(c), _) => e.with_quality(c, den, num),
        (None, None, _) => e,
    }
}

/// The largest frame one AAC-LC channel may spend (bits). MIRRORS audio_core `aac/enc.rs` `AU_MAX_BITS` (private there).
const AAC_AU_MAX_BITS: u64 = 6144;
/// The frame's bits outside the channels' budget. MIRRORS audio_core `aac/enc.rs` `FRAME_OVERHEAD`.
const AAC_FRAME_OVERHEAD: u64 = 18;
/// Room for the largest M/S mask. MIRRORS audio_core `aac/enc.rs` `MS_MASK_MAX`.
const AAC_MS_MASK_MAX: u64 = 128;

/// The largest bitrate (bits per second) audio_core's AAC-LC encoder codes at `rate` with `channels` without clamping;
/// None for a rate that is not an AAC rate or channels outside 1..=2.
pub fn aac_max_bitrate(rate: u32, channels: u16) -> Option<u32> {
    use audio_core::aac::{RATES, enc::FRAME};
    if !RATES.contains(&rate) || !(1..=2).contains(&channels) {
        return None;
    }
    let frame = AAC_AU_MAX_BITS * channels as u64 - AAC_FRAME_OVERHEAD - AAC_MS_MASK_MAX;
    Some((frame * rate as u64 / FRAME as u64) as u32)
}

/// The ceiling no mix can lift: [`aac_max_bitrate`] at the highest AAC rate in stereo, as `(kb/s, rate)`.
pub fn aac_ceiling() -> (u32, u32) {
    let rate = audio_core::aac::RATES.iter().copied().max().unwrap_or(96_000);
    (aac_max_bitrate(rate, 2).unwrap_or(0) / 1000, rate)
}

/// The sink's check at each audio step: `aac:<k>` above the mix's cap is [`Codec::AacCap`].
pub fn aac_cap_check(audio: AudioOut, rate: u32, ch: u16) -> Result<(), Codec> {
    let AudioOut::Aac(kbps) = audio else { return Ok(()) };
    match aac_max_bitrate(rate, ch) {
        Some(cap) if kbps as u64 * 1000 > cap as u64 => Err(Codec::AacCap { kbps, cap_kbps: cap / 1000, rate, channels: ch }),
        _ => Ok(()),
    }
}
