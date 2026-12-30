// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SIZECURE (LEDGER SR2081): a HEIC whose box says a small picture and whose stream says one past `MAX_PIXELS` is refused before a
//! picture is made. The runner is demux_core's `sizes_kit`: under its ceiling the first plane alone could not be allocated.
#![cfg(feature = "hevc")]

#[path = "../../../unaos/libs/media/hevc_core/tests/common/mod.rs"]
#[allow(dead_code, unused_imports)]
mod hevc_kit;
#[path = "../../../unaos/libs/media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use demux_core::heif::build::{self, ItemSpec};
use gneiss_pal::dsp::image::{Error, MAX_PIXELS, decode_heif, heic_kat};
use hevc_kit::{SpsCfg, sps};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// The flat picture's file, its SPS saying `w` by `h` and its `ispe` 64 by 48, or nothing.
fn heic(w: u32, h: u32, says: bool) -> Vec<u8> {
    let nal = sps(&SpsCfg { width: w, height: h, ..Default::default() });
    let sps = hevc_core::nal::annexb_units(&nal)[0];
    let mut props = vec![build::hvcc(&build::hvcc_record(&[&heic_kat::VPS, sps, &heic_kat::PPS_FLAT]))];
    if says {
        props.push(build::ispe(64, 48));
    }
    build::still(1, &[ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&heic_kat::SLICE_FLAT), props, ..Default::default() }])
}

/// The control: the same file, its size the picture's own.
#[test]
fn the_small_picture_is_decoded() {
    within("the_small_picture_is_decoded", 10, 32, || heic(64, 48, true), |b| {
        let p = decode_heif(b).unwrap();
        assert_eq!((p.width, p.height), (64, 48));
    });
}

#[test]
fn a_picture_past_the_pixels_is_refused_before_it_is_made() {
    assert!(8192 * 8256 > MAX_PIXELS);
    // 32 MiB: the luma plane of such a picture is 129. A box that says 64 by 48, and none at all.
    within("a_picture_past_the_pixels_is_refused_before_it_is_made", 10, 32, || [heic(8192, 8256, true), heic(8192, 8256, false)].concat(), |b| {
        for b in <[&[u8]; 2]>::from(b.split_at(heic(8192, 8256, true).len())) {
            assert_eq!(decode_heif(b).err(), Some(Error::Unsupported("a picture larger than the budget's pixels (HEVC-BUDGET)")));
        }
    });
}

// ---- SIZEREAD-2 (LEDGER SR2108, SR2113, SR2114) ----

/// The parameter sets and one flat grey picture of `w` by `h` (whole blocks of 32), without start codes.
fn flat(w: u32, h: u32) -> [Vec<u8>; 4] {
    use hevc_kit::{CabacEnc, PpsCfg, idr_slice_header, nal, pps, vps};
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, false), 0, 26);
    for k in 0..(w / 32) * (h / 32) {
        if k > 0 {
            e.terminate(0);
        }
        e.split_cu(0, false);
        e.dc_cu(1);
    }
    let bare = |n: Vec<u8>| hevc_core::nal::annexb_units(&n)[0].to_vec();
    [bare(vps(false)), bare(sps(&SpsCfg { width: w, height: h, log2_ctb: 5, ..Default::default() })), bare(pps(&PpsCfg { init_qp: 26, ..Default::default() })), bare(nal(19, &e.finish().out))]
}

/// The pictures one packet holds beyond the first wait in the adapter, where the decoder's budget no longer sees them: a film of ten small
/// pictures a packet, 60 KB, fills the memory with frames as it plays.
#[test]
#[ignore = "red: LEDGER SR2108"]
fn frames_that_wait_are_held_to_the_budget() {
    use gneiss_pal::dsp::demux::{Codec, Demuxer, Packet, build};
    use gneiss_pal::dsp::video::{VideoDecoder, hevc::HevcDecoder};
    let make = || {
        let u = flat(1024, 1024);
        let mut b = Vec::new();
        for n in u[..3].iter().chain(std::iter::repeat_n(&u[3], 10)) {
            b.extend([0, 0, 0, 1]);
            b.extend(n);
        }
        b
    };
    within("frames_that_wait_are_held_to_the_budget", 120, 160, make, |b| {
        let samples = vec![build::SampleSpec { data: vec![0], dts: 0, pts: 0, duration: 40, keyframe: true }];
        let file = build::mp4(&[build::MediaTrack { spec: build::TrackSpec::test_pattern(1, 1024, 1024, 25), samples }], &build::Mp4Options::default());
        let mut t = Demuxer::open(file).unwrap().tracks()[0].clone();
        (t.codec, t.config) = (Codec::Hevc, Vec::new());
        let mut d = HevcDecoder::new(&t).unwrap();
        for k in 0..20 {
            let r = d.decode(&Packet { track: t.id, pts: k, dts: k, duration: 1, keyframe: true, data: b.to_vec(), discard_ns: 0 });
            if r.is_err() {
                return; // said, and not held
            }
        }
    });
}

/// A photo of 64 by 64 in `rows` and `columns` of one tile of `side` by `side`.
fn tiled(rows: u8, columns: u8, side: u32) -> Vec<u8> {
    let [v, s, p, i] = flat(side, side);
    let own = ItemSpec { kind: *b"grid", data: build::grid_data(rows, columns, 64, 64), props: vec![build::ispe(64, 64)], dimg: vec![2; rows as usize * columns as usize], construction: 1 };
    let tile = ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(side, side)], ..Default::default() };
    build::still(1, &[own, tile])
}

/// A photo of 64 by 64 whose third column of tiles lies past its edge: the copy of nothing begins past the picture's end, and the slice panics, in
/// every build, on a file of some hundred bytes. (One column over, it begins at the end, and is well.)
#[test]
#[ignore = "red: LEDGER SR2113, the bench's file"]
fn a_tile_past_the_edge_is_answered() {
    assert!(decode_heif(&tiled(1, 2, 64)).is_ok());
    within("a_tile_past_the_edge_is_answered", 20, 64, || tiled(1, 3, 64), |b| {
        let _ = decode_heif(b);
    });
}

/// A photo of 64 by 64 in 250 rows of one tile of 2,048 by 2,048: every one is decoded, and 249 lie outside.
#[test]
#[ignore = "red: LEDGER SR2113, the bench's file"]
fn tiles_outside_the_picture_are_not_decoded() {
    within("tiles_outside_the_picture_are_not_decoded", 20, 256, || tiled(250, 1, 2048), |b| {
        let _ = decode_heif(b);
    });
}

/// A photo whose box says 64 by 64 and whose stream says 2,048 by 2,048: the face was told of 100 KB, and holds what the stream says.
#[test]
#[ignore = "red: LEDGER SR2114"]
fn a_stream_larger_than_its_box_is_not_decoded() {
    let make = || {
        let [v, s, p, i] = flat(2048, 2048);
        build::still(1, &[ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(64, 64)], ..Default::default() }])
    };
    within("a_stream_larger_than_its_box_is_not_decoded", 60, 16, make, |b| {
        assert!(decode_heif(b).is_err());
    });
}
