// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10966: an H.264 film of 32x32 pictures with sound, any picture of which may be another's bytes.

#[path = "../../../../unaos/libs/media/h264_core/tests/common/film.rs"]
pub mod kit;

use gneiss_pal::dsp::demux::build::{self, MediaTrack, Mp4Extras, Mp4Options, SampleSpec, TrackSpec};
use kit::{Mbs, Pic, sets, slice};

fn unit(u: &[u8]) -> Vec<u8> {
    [&(u.len() as u32 - 4).to_be_bytes()[..], &u[4..]].concat()
}

/// Picture `k`: an IDR every tenth, the others copies of the one before with one macroblock of their own; `half` of it is not there.
pub fn coded(k: usize, half: bool) -> Vec<u8> {
    let (n, luma) = (k as u32 % 10, 30 + (k % 100) as u8 * 2);
    let p = Pic { head: 0x61, slice: 5, frame_num: n, order: 2 * n, first: 0, id: 0 };
    unit(&match (n, half) {
        (0, _) => slice(Pic { head: 0x65, slice: 7, id: k as u32 / 10 % 2, ..p }, Mbs::Own(luma, if half { 2 } else { 4 })),
        (_, true) => slice(p, Mbs::Copy(2)),
        (_, false) => slice(p, Mbs::One(luma, n % 4)),
    })
}

/// Picture `k` of a film whose pictures all make a quarter anew over the one before: an IDR every `every`th, and from the `point`th behind one on, at every
/// `point`th, a recovery point that names the 15th behind it.
pub fn far(k: usize, every: usize, point: usize) -> Vec<u8> {
    let (n, luma) = ((k % every) as u32, 30 + (k % 100) as u8 * 2);
    let p = Pic { head: 0x61, slice: 5, frame_num: n % 16, order: 2 * n % 256, first: 0, id: 0 };
    if n == 0 {
        return unit(&slice(Pic { head: 0x65, slice: 7, id: (k / every % 2) as u32, ..p }, Mbs::Own(luma, 4)));
    }
    let pic = unit(&slice(p, Mbs::One(luma, n % 4)));
    // recovery_frame_cnt 15, exact_match, no broken link (D.1.8)
    if n as usize % point == 0 { [&[0, 0, 0, 6, 6, 6, 2, 0x08, 0x44, 0x80][..], &pic].concat() } else { pic }
}

/// Picture `k` of a film without IDR pictures: at every eighth a recovery point that names the third behind it, and those four each make a part anew.
pub fn refreshed(k: usize) -> Vec<u8> {
    let (n, at) = (k as u32, k as u32 % 8);
    let p = Pic { head: 0x61, slice: 5, frame_num: n % 16, order: 2 * n, first: 0, id: 0 };
    let pic = unit(&slice(p, if at < 4 { Mbs::One(60 + (n / 8 * 40) as u8 + at as u8, at) } else { Mbs::Copy(4) }));
    // the message: recovery_frame_cnt 3, exact_match, and no broken link (D.1.8)
    if at == 0 { [&[0, 0, 0, 5, 6, 6, 1, 0b0010_0100, 0x80][..], &pic].concat() } else { pic }
}

/// `n` pictures at 25 a second, the samples those `of` gives, else the pictures themselves.
pub fn film(n: usize, of: &dyn Fn(usize) -> Option<Vec<u8>>) -> Vec<u8> {
    film_keyed(n, 10, of)
}

/// The same, every `key`th sample marked.
pub fn film_keyed(n: usize, key: usize, of: &dyn Fn(usize) -> Option<Vec<u8>>) -> Vec<u8> {
    let s = sets();
    let at = s[4..].windows(4).position(|w| w == [0, 0, 0, 1]).unwrap() + 4;
    let (sps, pps) = (&s[4..at], &s[at + 4..]);
    let config = [&[1, sps[1], sps[2], sps[3], 0xff, 0xe1, 0, sps.len() as u8][..], sps, &[1, 0, pps.len() as u8], pps].concat();
    let spec = TrackSpec { fourcc: *b"avc1", config_box: Some(*b"avcC"), codec_id: "V_MPEG4/ISO/AVC", config, ..TrackSpec::test_pattern(1, 32, 32, 25) };
    let samples = (0..n).map(|k| SampleSpec { data: of(k).unwrap_or_else(|| coded(k, false)), dts: k as i64 * 1000, pts: k as i64 * 1000, duration: 1000, keyframe: k % key == 0 }).collect();
    build::mp4_with(&[MediaTrack { spec, samples }, build::pcm16_track(2, 48_000, 1, &super::hevc_film::pcm(n), 960)], &Mp4Options::default(), &Mp4Extras::default())
}
