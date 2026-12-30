// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Taken from exec-rmbp-sizeread 343eedc9f and put on this tree's budget (budget_core; LEDGER SR10752). SIZECURE (LEDGER SR2081): a HEIC whose box says a small picture and whose stream says one past `MAX_PIXELS` is refused before a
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
            assert_eq!(decode_heif(b).err(), Some(Error::TooLarge));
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

/// The pictures one packet holds beyond the first wait to be taken, and the decoder's budget counts them (SR2108): a film of ten small pictures a
/// packet, 3 KB each, is refused at its room, with the budget's own words, where it filled the memory as it played.
#[test]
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
        let mut d = HevcDecoder::within(&t, hevc_core::Budget::for_host().with_bytes(64 << 20)).unwrap();
        for k in 0..20 {
            let r = d.decode(&Packet { track: t.id, pts: k, dts: k, duration: 1, keyframe: true, data: b.to_vec(), discard_ns: 0 });
            if let Err(e) = r {
                assert!(k > 0 && e.to_string().contains("over the budget: bytes held"), "{k}: {e}");
                return;
            }
        }
        panic!("twenty packets of ten pictures were taken in the room of forty");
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
fn a_tile_past_the_edge_is_answered() {
    assert!(decode_heif(&tiled(1, 2, 64)).is_ok());
    within("a_tile_past_the_edge_is_answered", 20, 64, || tiled(1, 3, 64), |b| {
        // READFIX (SR10752): what lies outside shows nothing, and the photo is shown
        assert_eq!(decode_heif(b), decode_heif(&tiled(1, 1, 64)));
        assert!(decode_heif(b).is_ok_and(|p| (p.width, p.height) == (64, 64)));
    });
}

/// A photo of 64 by 64 in 250 rows of one tile of 2,048 by 2,048: every one is decoded, and 249 lie outside.
#[test]
fn tiles_outside_the_picture_are_not_decoded() {
    within("tiles_outside_the_picture_are_not_decoded", 20, 256, || tiled(250, 1, 2048), |b| {
        // one tile's work is asked for and done, not 250
        assert!(decode_heif(b).is_ok_and(|p| (p.width, p.height) == (64, 64)));
    });
}

/// A photo whose box says 64 by 64 and whose stream says 2,048 by 2,048 (SR2114): the face was told of the box, and the stream is held to it.
#[test]
fn a_stream_larger_than_its_box_is_not_decoded() {
    let make = || {
        let [v, s, p, i] = flat(2048, 2048);
        build::still(1, &[ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(64, 64)], ..Default::default() }])
    };
    within("a_stream_larger_than_its_box_is_not_decoded", 60, 16, make, |b| {
        assert_eq!(decode_heif(b).err(), Some(Error::TooLarge));
    });
}

/// A grid of `side` of tiles a side of 64 by 64, all one item: `before` in front of its picture.
fn repeated(side: u8, before: &[u8], more: usize) -> Vec<u8> {
    let [v, s, p, i] = flat(64, 64);
    let px = side as u32 * 64;
    let own = ItemSpec { kind: *b"grid", data: build::grid_data(side, side, px, px), props: vec![build::ispe(px, px)], dimg: vec![2 + more as u32; side as usize * side as usize], construction: 1 };
    let tile = ItemSpec { kind: *b"hvc1", data: [before, &heic_kat::access_unit(&i)].concat(), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(64, 64)], ..Default::default() };
    let mut all = vec![own];
    all.extend(std::iter::repeat_n(ItemSpec { kind: *b"free", ..Default::default() }, more));
    all.push(tile);
    build::still(1, &all)
}

/// READFIX (SR10760): the bytes of a tile are copied and gone through each time it is listed: that is work, and counted.
#[test]
fn a_long_tile_listed_again_is_paid_for_again() {
    assert!(decode_heif(&repeated(16, &[], 0)).is_ok_and(|p| (p.width, p.height) == (1024, 1024)));
    within("a_long_tile_listed_again_is_paid_for_again", 60, 256, || repeated(16, &[0; 16 << 20], 0), |b| {
        assert_eq!(decode_heif(b).err(), Some(Error::Unsupported("heif: too much work for its size")));
    });
}

/// READFIX (SR10760): 65,025 tiles, the last of 65,000 items each, and but one outside the picture: 4 thousand million items were looked at.
#[test]
fn a_tile_is_found_without_a_walk() {
    let make = || {
        let mut b = repeated(255, &[], 65_000);
        let at = b.windows(8).rposition(|w| w == [0, 0, 254, 254, 0x3f, 0xc0, 0x3f, 0xc0]).unwrap();
        b[at + 4..at + 8].copy_from_slice(&[0, 64, 0, 64]);
        b
    };
    within("a_tile_is_found_without_a_walk", 1, 128, make, |b| {
        assert!(decode_heif(b).is_ok_and(|p| (p.width, p.height) == (64, 64)));
    });
}

/// READFIX (SR10760; SR2114 for a tile): a tile whose box says 64 by 64 is held to that, however large the photo.
#[test]
fn a_tile_larger_than_its_box_is_not_decoded() {
    let photo = |says: u32| {
        let [v, s, p, i] = flat(2048, 2048);
        let own = ItemSpec { kind: *b"grid", data: build::grid_data(1, 1, 2048, 2048), props: vec![build::ispe(2048, 2048)], dimg: vec![2], construction: 1 };
        let tile = ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(says, says)], ..Default::default() };
        build::still(1, &[own, tile])
    };
    assert!(decode_heif(&photo(2048)).is_ok());
    assert_eq!(decode_heif(&photo(64)).err(), Some(Error::TooLarge));
}

/// READFIX (SR10761): a box may say 4,294,967,295 a side: no product of the two wraps or panics.
#[test]
fn a_box_past_every_number_is_an_answer() {
    let [v, s, p, i] = flat(64, 64);
    let photo = |w: u32, h: u32, grid: bool| {
        let tile = ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(w, h)], ..Default::default() };
        let own = ItemSpec { kind: *b"grid", data: build::grid_data(1, 1, 64, 64), props: vec![build::ispe(w, h)], dimg: vec![2], construction: 1 };
        if grid { build::still(1, &[own, tile]) } else { build::still(1, &[tile]) }
    };
    for (w, h) in [(u32::MAX, u32::MAX), (1 << 30, 1 << 30), (u32::MAX, 1)] {
        for grid in [false, true] {
            assert_eq!(decode_heif(&photo(w, h, grid)).err(), Some(Error::TooLarge), "{w} by {h}, {grid}");
        }
    }
}

/// SR2108: what goes in comes out, once and in the order it is shown: three groups of nine pictures decoded 0 4 2 1 3 8 6 5 7, each group begun by an IDR
/// that lets go of all that wait, so packets give none and flushes several.
#[test]
fn a_reordered_film_loses_no_picture() {
    use gneiss_pal::dsp::demux::{Codec, Demuxer, Packet, build};
    use gneiss_pal::dsp::video::{VideoDecoder, hevc::HevcDecoder};
    use hevc_kit::{CabacEnc, InterSps, PpsCfg, SliceCfg, idr_slice_header, nal, picture, pps, skip_picture, sps_rbsp_ext, vps};
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, ..Default::default() };
    let sets = [vps(false), nal(33, &sps_rbsp_ext(&cfg, &InterSps { max_dec_pic_buffering_minus1: 4, max_num_reorder_pics: 2, ..Default::default() })), pps(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() })].concat();
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 26);
    for k in 0..4 {
        e.split_cu(0, false);
        e.dc_cu(1);
        if k < 3 {
            e.terminate(0);
        }
    }
    let idr = nal(19, &e.finish().out);
    let b = |poc: u32, neg: &[i32], pos: &[i32]| {
        let set = |s: &[i32]| s.iter().map(|&d| (d, true)).collect();
        let c = SliceCfg { nal_type: 1, slice_type: if pos.is_empty() { 1 } else { 0 }, poc_lsb: poc, neg: set(neg), pos: set(pos), five_minus_max_num_merge_cand: 4, deblocking_disabled: true, ..Default::default() };
        picture(&c, skip_picture)
    };
    // (its place in the group, its bytes), as they are decoded.
    let group = [(0, idr), (4, b(4, &[-4], &[])), (2, b(2, &[-2], &[2])), (1, b(1, &[-1], &[1, 3])), (3, b(3, &[-1], &[1])), (8, b(8, &[-4], &[])), (6, b(6, &[-2], &[2])), (5, b(5, &[-1], &[1, 3])), (7, b(7, &[-1], &[1]))];
    let samples = vec![build::SampleSpec { data: vec![0], dts: 0, pts: 0, duration: 1000, keyframe: true }];
    let spec = build::TrackSpec { timescale: 1000, ..build::TrackSpec::test_pattern(1, 32, 32, 25) };
    let mut t = Demuxer::open(build::mp4(&[build::MediaTrack { spec, samples }], &build::Mp4Options::default())).unwrap().tracks()[0].clone();
    (t.codec, t.config) = (Codec::Hevc, Vec::new());
    let mut d = HevcDecoder::new(&t).unwrap();
    let (mut fed, mut out, mut none) = (0, Vec::new(), 0);
    for g in 0..3 {
        for (k, (place, data)) in group.iter().enumerate() {
            let data = if k == 0 { [&sets[..], data].concat() } else { data.clone() };
            let f = d.decode(&Packet { track: t.id, pts: g * 9 + place, dts: fed, duration: 1, keyframe: k == 0, data, discard_ns: 0 }).unwrap_or_else(|e| panic!("group {g}, picture {place}: {e}"));
            fed += 1;
            none += f.is_none() as i32;
            out.extend(f);
        }
    }
    let last = d.flush();
    assert!(none > 0 && last.len() > 1, "{none} packets gave none, and the end {}", last.len());
    out.extend(last);
    assert_eq!((fed, out.iter().map(|f| f.pts_ns / 1_000_000).collect::<Vec<_>>()), (27, (0..27).collect::<Vec<_>>()));
}

/// SR2114 on good input: photos of every small shape and one of 12 million pixels are decoded in the room their box gives: coded sizes go up to the next
/// whole block, 8 at the least and 32 here, and the window cuts them back.
#[test]
fn a_photo_is_decoded_in_its_boxs_room() {
    let photo = |w: u32, h: u32| {
        let (cw, ch) = (w.next_multiple_of(32), h.next_multiple_of(32));
        let mut u = flat(cw, ch);
        let window = SpsCfg { width: cw, height: ch, log2_ctb: 5, conf_win: Some([0, (cw - w) / 2, 0, (ch - h) / 2]), ..Default::default() };
        u[1] = hevc_core::nal::annexb_units(&sps(&window))[0].to_vec();
        build::still(1, &[ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&u[3]), props: vec![build::hvcc(&build::hvcc_record(&[&u[0], &u[1], &u[2]])), build::ispe(w, h)], ..Default::default() }])
    };
    for (w, h) in [(2, 2), (2, 1000), (34, 30), (512, 512), (4032, 3024)] {
        let p = decode_heif(&photo(w, h)).unwrap_or_else(|e| panic!("{w} by {h}: {e}"));
        assert_eq!((p.width, p.height), (w, h));
    }
}

/// READFIX (SR10755): a phone's photo of 200 million pixels in tiles is shown at half its size, cut and turned as the file says; one past
/// four times what is shown whole, or that is no grid, is too large.
#[test]
fn a_grid_of_two_hundred_million_pixels_is_shown_smaller() {
    let photo = |w: u32, h: u32| {
        let side = 2048;
        let (rows, columns) = (h.div_ceil(side), w.div_ceil(side));
        let [v, s, p, i] = flat(side, side);
        let props = vec![build::ispe(w, h), build::clap((w - 100, 1), (h, 1), (0, 1), (0, 1)), build::irot(1)];
        let own = ItemSpec { kind: *b"grid", data: build::grid_data(rows as u8, columns as u8, w, h), props, dimg: vec![2; (rows * columns) as usize], construction: 1 };
        let tile = ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(side, side)], ..Default::default() };
        build::still(1, &[own, tile])
    };
    let p = decode_heif(&photo(16_320, 12_240)).unwrap();
    assert_eq!((p.width, p.height), (6120, 8110)); // of 12,240 by 16,220
    assert!(p.rgba.chunks_exact(4).all(|q| q == [130, 130, 130, 255]));
    let p = decode_heif(&photo(8192, 8192)).unwrap();
    assert_eq!((p.width, p.height), (8192, 8092), "one that fits is whole");
    assert_eq!(decode_heif(&photo(20_000, 16_000)).err(), Some(Error::TooLarge));
}
