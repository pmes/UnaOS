// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! STRIAEXPORT-FIT (LEDGER SR1459): THE one question an export asks before its first byte, and before its directory
//! exists: will what it writes fit where it is going? (Peter's R139 / R141: a big job checks the space before it
//! starts and helps the person free room; nothing is ever removed to make it.)
//!
//! A face supplies the destination volume's facts through [`Room`], as it supplies its files through
//! [`crate::Files`]. The size is known three ways, kept apart:
//! - [`Size::exact`]: bytes known before the run and never exceeded (a WAV, raw / I420 / Y4M frames, `video.json`).
//! - [`Size::likely`]: a bitrate stream (an H.264 bitrate, AAC, PCM in the movie) with [`margin`] added: the measured
//!   worst miss (the evidence's matrix) is covered, so it is said as "about".
//! - [`Size::at_most`]: an honest upper bound where nothing closer is known (PNG frames, a qp / crf H.264 stream),
//!   proven against the encoders on adversarial pictures. A loose bound never refuses: it only says "may not fit".
//!
//! The comparison is fit_core's ONE rule (usage_core's fit check reads the same), in the file system's own blocks; the
//! sizes a person reads are fit_core's words (the same Amber shows). Only `skip-space-check`, a word a person types,
//! starts an export the check refuses. The check is asked once at the start: a volume that fills during the run is
//! the one stop rule's ([`crate::Export::stop`]: everything written is removed, and the refusal says how much).

use alloc::format;
use alloc::string::String;

use demux_core::Timebase;
use fit_core::{Costs, Need, Verdict};

use crate::{AudioOut, H264Opts};

/// The likely size's proportional margin, per mille (STRIAEXPORT-FIT C1: the worst measured miss of a run long
/// enough to converge is +0.64 %, 60 s at 320x240 with bframes 1 and AAC; 1 % covers it with headroom).
pub const MARGIN_PERMILLE: u64 = 10;
/// The likely size's floor per picture pixel, in tenths of a byte (C1: a short export's first pictures overshoot by
/// up to 0.41 byte a pixel, 0.2 s at 1280x720 with bframes 3; half a byte covers it, 0.4 does not).
pub const MARGIN_TENTHS_PER_PIXEL: u64 = 5;
/// The likely size's fixed floor (C1: the sound's frame granularity and the movie's own boxes of a short export).
pub const MARGIN_FLOOR: u64 = 4096;
/// Fits, but tight: less than this is left after it (or a tenth of the need, whichever is more).
pub const TIGHT_LEFT: u64 = 64 * 1024 * 1024;
/// An upper bound of `video.json` (its numbers at their widest).
pub const JSON_BOUND: u64 = 256;
/// An upper bound of the Y4M stream header (`YUV4MPEG2 W.. H.. F..:.. Ip A1:1 C420jpeg\n` at its widest).
pub const Y4M_HEADER_BOUND: u64 = 128;
/// An upper bound of one coded H.264 picture's bytes, per I420 byte, in eighths (C5: proven on noise at the lowest QP
/// the encoder takes, `h264_frame_bound`'s test).
pub const H264_BOUND_EIGHTHS: u64 = 16;
/// An upper bound of the bytes one coded H.264 picture adds beyond its macroblocks (slice header, the NAL framing,
/// a keyframe's parameter sets, the movie's index entry).
pub const H264_PICTURE_EXTRA: u64 = 1024;
/// An upper bound of a movie's own boxes beyond its samples' index entries.
pub const MOVIE_EXTRA: u64 = 16 * 1024;

/// The destination volume as a face reads it.
pub trait Room {
    /// The bytes this person may still write on the volume the export's files land on; `None`: not read.
    fn free(&self) -> Option<u64>;
    /// What that file system charges (its block size; a file's own blocks; its write margin).
    fn costs(&self) -> Costs;
    /// Where it is, as a path a person can paste after `amber usage`.
    fn place(&self) -> String;
}

/// What an export will write, known before the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Size {
    /// Bytes known exactly (never exceeded).
    pub exact: u64,
    /// A bitrate stream's bytes with [`margin`] added; `None`: none.
    pub likely: Option<u64>,
    /// An upper bound of the rest; `None`: nothing unbounded.
    pub at_most: Option<u64>,
    /// The new files.
    pub files: u64,
}

/// The likely size of `bytes` of bitrate streams over pictures of `pixels`: [`MARGIN_PERMILLE`],
/// [`MARGIN_TENTHS_PER_PIXEL`] when there is a picture stream, and [`MARGIN_FLOOR`].
pub fn margin(bytes: u64, pixels: u64) -> u64 {
    margin_rule(bytes, pixels, MARGIN_PERMILLE, MARGIN_TENTHS_PER_PIXEL, MARGIN_FLOOR)
}

/// The margin's one rule with its three figures as arguments (the go-red tests narrow one of them).
pub fn margin_rule(bytes: u64, pixels: u64, permille: u64, tenths_per_pixel: u64, floor: u64) -> u64 {
    bytes.saturating_add(bytes.saturating_mul(permille).div_ceil(1000)).saturating_add(pixels.saturating_mul(tenths_per_pixel).div_ceil(10)).saturating_add(floor)
}

/// An I420 picture's bytes at `w` x `h` (chroma rounded up).
pub fn i420_bytes(w: u32, h: u32) -> u64 {
    let (w, h) = (w as u64, h as u64);
    w * h + 2 * w.div_ceil(2) * h.div_ceil(2)
}

/// An upper bound of one coded H.264 picture at `w` x `h`, any QP the encoder takes (C5).
pub fn h264_frame_bound(w: u32, h: u32) -> u64 {
    let (mw, mh) = (w.div_ceil(16) * 16, h.div_ceil(16) * 16);
    (i420_bytes(mw, mh) * H264_BOUND_EIGHTHS).div_ceil(8) + H264_PICTURE_EXTRA
}

/// `kbps` over `ns` in bytes, rounded up.
fn kbps_bytes(kbps: u32, ns: u64) -> u64 {
    (kbps as u128 * 1000 * ns as u128).div_ceil(8 * 1_000_000_000) as u64
}

impl Size {
    /// The size of an export: `video` (a [`crate::words::VIDEO_NAMES`] word) with `h264`, `audio`, `frames` pictures
    /// at `raster` (the programme's, before the `scale` divisor) over `ticks` of `tb`, the mix `audio_fmt`
    /// (`(rate, channels)`; `None`: no sound in the range).
    #[allow(clippy::too_many_arguments)]
    pub fn of(video: &str, h264: &H264Opts, audio: AudioOut, scale: u8, frames: u64, raster: (u32, u32), ticks: u64, tb: Timebase, audio_fmt: Option<(u32, u16)>) -> Size {
        let ns = tb.to_ns(ticks as i64).max(0) as u64;
        let (w, h) = if scale > 1 { crate::scaled_size(raster.0, raster.1, scale as u32) } else { raster };
        let pixels = if frames > 0 { w as u64 * h as u64 } else { 0 };
        let mut s = Size::default();
        let (mut likely, mut bound, mut movie) = (0u64, 0u64, false);
        if frames > 0 {
            match video {
                "h264" => {
                    movie = true;
                    match h264.bitrate {
                        Some(k) => likely += kbps_bytes(k, ns),
                        None => bound += frames.saturating_mul(h264_frame_bound(w, h)),
                    }
                }
                "png" => {
                    bound += frames.saturating_mul(pixel_core::png::encode::PngEncoder::encoded_bound(w, h, 4).unwrap_or(u64::MAX / 2));
                    s.files += frames;
                }
                "i420" => {
                    s.exact += frames * i420_bytes(w, h) + JSON_BOUND;
                    s.files += 2;
                }
                "y4m" => {
                    s.exact += Y4M_HEADER_BOUND + frames * (6 + i420_bytes(w, h)) + JSON_BOUND;
                    s.files += 2;
                }
                _ => {
                    s.exact += frames * w as u64 * h as u64 * 4 + JSON_BOUND;
                    s.files += 2;
                }
            }
        }
        let pcm = |(rate, ch): (u32, u16)| (rate as u128 * ch as u128 * 2 * ns as u128).div_ceil(1_000_000_000) as u64;
        match (audio, audio_fmt) {
            (AudioOut::Wav, Some(f)) => {
                s.exact += 44 + pcm(f);
                s.files += 1;
            }
            (AudioOut::Mp4, Some(f)) => {
                likely += pcm(f);
                movie = true;
            }
            (AudioOut::Aac(k), Some(_)) => {
                likely += kbps_bytes(k, ns);
                movie = true;
            }
            _ => {}
        }
        if movie {
            s.files += 1;
        }
        if likely > 0 {
            s.likely = Some(margin(likely, if h264.bitrate.is_some() && video == "h264" { pixels } else { 0 }));
        }
        if bound > 0 {
            s.at_most = Some(bound.saturating_add(if movie { MOVIE_EXTRA } else { 0 }));
        } else if movie && s.likely.is_none() {
            s.exact += MOVIE_EXTRA;
        }
        s
    }
}

/// What the check says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// It fits with room to spare: nothing is said.
    Room,
    /// It fits, with little left: said, and it starts. Bytes.
    Tight { need: u64, free: u64 },
    /// Only an upper bound does not fit: said, and it starts. Bytes.
    MayNotFit { at_most: u64, free: u64 },
    /// It will not fit: refused before anything is written (unless `skip-space-check`). Bytes.
    Short { need: u64, free: u64, short_by: u64 },
    /// The volume's free space was not read: nothing is said.
    NotRead,
}

/// THE check: `size` against `room`, in the file system's own blocks (fit_core's rule).
pub fn check(size: &Size, room: &dyn Room) -> Answer {
    let costs = room.costs();
    let unit = costs.unit.max(1);
    let free = room.free().map(|b| b / unit);
    let firm = size.exact.saturating_add(size.likely.unwrap_or(0));
    let loose = firm.saturating_add(size.at_most.unwrap_or(0));
    let need = |bytes| Need::Bytes { bytes, files: size.files };
    match fit_core::verdict(free, costs, need(firm), 0) {
        Verdict::FreeNotRead | Verdict::Unknown { .. } => Answer::NotRead,
        Verdict::Short { need, free, short_by } => Answer::Short { need: need * unit, free: free * unit, short_by: short_by * unit },
        Verdict::Fits { .. } => match fit_core::verdict(free, costs, need(loose), 0) {
            Verdict::Short { need, free, .. } => Answer::MayNotFit { at_most: need * unit, free: free * unit },
            Verdict::Fits { need, free, free_after } => {
                if free_after * unit < (need * unit / 10).max(TIGHT_LEFT) { Answer::Tight { need: need * unit, free: free * unit } } else { Answer::Room }
            }
            _ => Answer::NotRead,
        },
    }
}

/// `place` as a person pastes it after `amber usage`: as it is when it holds no shell-special character, else in
/// single quotes.
pub fn paste(place: &str) -> String {
    let plain = !place.is_empty() && place.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+,:@%".contains(c));
    if plain { String::from(place) } else { format!("'{}'", place.replace('\'', "'\\''")) }
}

/// The sentence for `a` (none for [`Answer::Room`] and [`Answer::NotRead`]): `place` where, `about` the size is a
/// likely one, `skip` the person typed `skip_word` (its road's spelling).
pub fn words(a: Answer, place: &str, about: bool, skip: bool, skip_word: &str) -> Option<String> {
    let sz = fit_core::size;
    let ab = if about { "about " } else { "" };
    let p = paste(place);
    match a {
        Answer::Room | Answer::NotRead => None,
        Answer::Tight { need, free } => Some(format!("tight on space: {ab}{} needed, {} free in {p}; starting", sz(need), sz(free))),
        Answer::MayNotFit { at_most, free } => Some(format!("may not fit: up to {} needed, {} free in {p}; if the space runs out the export stops and removes what it wrote", sz(at_most), sz(free))),
        Answer::Short { need, free, .. } if skip => Some(format!("not enough space ({skip_word}): this needs {ab}{} and {} is free in {p}; starting", sz(need), sz(free))),
        Answer::Short { need, free, short_by } => Some(format!(
            "not enough space: this needs {ab}{} and {} is free in {p} ({} more is needed); nothing was written. To see what uses the space: amber usage {p}. To start anyway: add {skip_word}",
            sz(need),
            sz(free),
            sz(short_by)
        )),
    }
}

/// Whether `a` refuses the export (a [`Answer::Short`] the person did not skip).
pub fn refuses(a: Answer, skip: bool) -> bool {
    matches!(a, Answer::Short { .. }) && !skip
}
