// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10876: H.265 films (of 32x32 pictures, or as asked) with sound, written with hevc_core's own test kit, any picture of which may be torn (half its blocks
//! are not there). Taken by path by this crate's tests/lost_pictures.rs and by matrix's tests/thumbs.rs.
#![allow(dead_code)]

#[path = "../../../../unaos/libs/media/hevc_core/tests/common/mod.rs"]
#[allow(dead_code, unused_imports)]
mod hevc_kit;

use gneiss_pal::dsp::demux::build::{self, MediaTrack, Mp4Options, SampleSpec, TrackSpec};
use hevc_kit::{CabacEnc, InterSps, PpsCfg, PpsInter, SliceCfg, SpsCfg, nal, pps_rbsp_ext, slice_header, sps_rbsp_ext, vps};

/// Picture `k` of the film, one luma of its own; an IDR every `every`th; `neg` and `pos` name the pictures it needs: it has a block from each, brought to
/// its own luma by a weight, for a picture that takes nothing of a lost one is not lost.
fn coded((cols, rows): (usize, usize), every: usize, k: usize, torn: bool, neg: Vec<(i32, bool)>, pos: Vec<(i32, bool)>) -> Vec<u8> {
    let ty = if k % every == 0 { 19 } else { 1 };
    let luma = |k: usize| 30 + (k % 100) as i32 * 2;
    let needs: Vec<i32> = neg.iter().chain(&pos).filter(|r| r.1).map(|r| luma((k as i32 + r.0) as usize)).collect();
    let taken = needs.len();
    // (weight - 1, offset): the offset alone where it is no small step, and then the luma is a low one
    let weights = needs.iter().map(|from| Some(if (luma(k) - from).abs() < 100 { (0, luma(k) - from) } else { (-1, luma(k)) })).collect();
    let cfg = SliceCfg {
        nal_type: ty,
        slice_type: if taken > 0 { 1 } else { 2 },
        poc_lsb: (k % every) as u32 % 256,
        neg,
        pos,
        num_ref: (taken > 1).then_some((taken as u32, 1)),
        weights: (taken > 0).then_some((0, weights)),
        five_minus_max_num_merge_cand: 2,
        deblocking_disabled: true,
        ..Default::default()
    };
    let blocks = cols * rows / if torn { 2 } else { 1 };
    let mut e = CabacEnc::new(slice_header(&cfg), (taken > 0) as usize, 26);
    for b in 0..blocks {
        e.split_cu(0, false);
        if taken > 0 {
            // its context counts the skipped blocks to the left and above
            let inc = (b % cols > 0 && b - 1 < taken) as usize + (b >= cols && b - cols < taken) as usize;
            e.cu_skip(inc, b < taken);
        }
        if b < taken {
            e.merge_idx(if b == 0 { 0 } else { b as u32 + 1 }, 3); // behind the block to the left, the first of each reference
        } else {
            if taken > 0 {
                e.pred_mode_intra();
            }
            e.pcm_samples_fmt(4, 8, 8, &[luma(k) as u16; 256], &[128; 64], &[128; 64], (2, 2));
        }
        if b + 1 < blocks {
            e.terminate(0);
        }
    }
    let n = nal(ty, &e.finish().out);
    let u = unit(&n);
    [&(u.len() as u32).to_be_bytes()[..], u].concat()
}

/// The one unit behind its start code.
fn unit(n: &[u8]) -> &[u8] {
    &n[n.windows(3).position(|w| w == [0, 0, 1]).unwrap() + 3..]
}

/// The sound of `n` pictures.
pub fn pcm(n: usize) -> Vec<i16> {
    (0..n * 1920).map(|i| ((i as f64 * 0.05).sin() * 12000.0) as i16).collect()
}

/// The samples (each its picture's number and bytes, in coded order; every `every`th picture marked) as an mp4 at 25 a second, `late` pictures of reordering, the track stated full range if
/// `full`.
fn mp4((cols, rows): (usize, usize), stated: (u16, u16), every: usize, coded: Vec<(usize, Vec<u8>)>, late: u32, full: bool) -> Vec<u8> {
    let cfg = SpsCfg { width: cols as u32 * 16, height: rows as u32 * 16, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    let x = InterSps { max_dec_pic_buffering_minus1: 1 + late, max_num_reorder_pics: late, ..Default::default() };
    let sets = [vps(false), nal(33, &sps_rbsp_ext(&cfg, &x)), nal(34, &pps_rbsp_ext(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() }, &PpsInter { weighted_pred: true, ..Default::default() }))];
    let config = gneiss_pal::dsp::demux::heif::build::hvcc_record(&sets.iter().map(|s| unit(s)).collect::<Vec<_>>());
    let spec = TrackSpec { fourcc: *b"hvc1", config_box: Some(*b"hvcC"), codec_id: "V_MPEGH/ISO/HEVC", config, ..TrackSpec::test_pattern(1, stated.0, stated.1, 25) };
    let n = coded.len();
    let samples = coded.into_iter().enumerate();
    let samples = samples.map(|(i, (k, data))| SampleSpec { data, dts: (i as i64 - late as i64) * 1000, pts: k as i64 * 1000, duration: 1000, keyframe: k % every == 0 }).collect();
    let of = gneiss_pal::dsp::demux::colour::Colour { primaries: 1, transfer: 1, matrix: 1, full_range: Some(true), mastering: None, light: None };
    let colour = if full { vec![(1, of)] } else { vec![] };
    build::mp4_with(&[MediaTrack { spec, samples }, build::pcm16_track(2, 48_000, 1, &pcm(n), 960)], &Mp4Options::default(), &build::Mp4Extras { colour, ..Default::default() })
}

/// `n` pictures, each but the IDRs in need of the one before it.
pub fn film(n: usize, torn: &dyn Fn(usize) -> bool) -> Vec<u8> {
    film_of((2, 2), (32, 32), n, torn)
}

/// [`film`] of `blocks` columns and rows of 16 samples, in a file that states the size `stated`.
pub fn film_of(blocks: (usize, usize), stated: (u16, u16), n: usize, torn: &dyn Fn(usize) -> bool) -> Vec<u8> {
    let neg = |k: usize| if k % 10 == 0 { vec![] } else { vec![(-1, true)] };
    mp4(blocks, stated, 10, (0..n).map(|k| (k, coded(blocks, 10, k, torn(k), neg(k), vec![]))).collect(), 0, false)
}

/// [`film`] of ten pictures, the first torn, on a track that says its samples have the full range.
pub fn film_full_range() -> Vec<u8> {
    mp4((2, 2), (32, 32), 10, (0..10).map(|k| (k, coded((2, 2), 10, k, k == 0, if k == 0 { vec![] } else { vec![(-1, true)] }, vec![]))).collect(), 0, true)
}

/// [`film`] with the samples in `gone` all zeros.
pub fn film_zeroed(n: usize, gone: &dyn Fn(usize) -> bool) -> Vec<u8> {
    film_with(n, &|k| gone(k).then(|| vec![0; 512]))
}

/// [`film`] with the samples `of` gives in the place of its own.
pub fn film_with(n: usize, of: &dyn Fn(usize) -> Option<Vec<u8>>) -> Vec<u8> {
    let neg = |k: usize| if k % 10 == 0 { vec![] } else { vec![(-1, true)] };
    mp4((2, 2), (32, 32), 10, (0..n).map(|k| (k, of(k).unwrap_or_else(|| coded((2, 2), 10, k, false, neg(k), vec![])))).collect(), 0, false)
}

/// `n` pictures (whole tens) coded 0 2 1 4 3 6 5 8 7 9: the even ones need the even one before, the odd ones both beside them, 9 only 8.
pub fn reordered(n: usize, torn: &dyn Fn(usize) -> bool) -> Vec<u8> {
    let one = |k: usize| {
        let (neg, pos) = match k % 10 {
            0 => (vec![], vec![]),
            9 => (vec![(-1, true)], vec![]),
            p if p % 2 == 0 => (vec![(-2, true)], vec![]),
            _ => (vec![(-1, true)], vec![(1, true)]),
        };
        (k, coded((2, 2), 10, k, torn(k), neg, pos))
    };
    mp4((2, 2), (32, 32), 10, (0..n / 10).flat_map(|g| [0, 2, 1, 4, 3, 6, 5, 8, 7, 9].map(|p| one(g * 10 + p))).collect(), 1, false)
}

/// [`film_with`], an IDR every `every`th picture.
pub fn film_far(n: usize, every: usize, of: &dyn Fn(usize) -> Option<Vec<u8>>) -> Vec<u8> {
    let own = |k: usize| coded((2, 2), every, k, false, if k % every == 0 { vec![] } else { vec![(-1, true)] }, vec![]);
    mp4((2, 2), (32, 32), every, (0..n).map(|k| (k, of(k).unwrap_or_else(|| own(k)))).collect(), 0, false)
}
