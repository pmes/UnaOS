// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A HEIF grid's tiles: which are decoded, what each is held to, what is shown of a grid past `MAX_PIXELS` (SR10752, SR10755, SR10760, SR10761). They
//! were in tests/sizes_heic.rs, which is the cloud seat's file since the join (SR10770). The runner is demux_core's `sizes_kit`.
#![cfg(feature = "hevc")]

#[path = "../../../unaos/libs/media/hevc_core/tests/common/mod.rs"]
#[allow(dead_code, unused_imports)]
mod hevc_kit;
#[path = "../../../unaos/libs/media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use demux_core::heif::build::{self, ItemSpec};
use gneiss_pal::dsp::image::{Error, Image, decode_heif_within, heic_kat};
use hevc_kit::{SpsCfg, sps};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// In a room of 512 MB (SR10773).
fn decode_heif(b: &[u8]) -> Result<Image, Error> {
    decode_heif_within(b, hevc_core::Budget::for_host_of(1 << 30))
}

/// The parameter sets and one flat grey picture of `w` by `h` (whole blocks of 32), without start codes.
fn flat(w: u32, h: u32) -> [Vec<u8>; 4] {
    flat_cut(w, h, 0)
}

/// The same, its last `cut` rows not shown.
fn flat_cut(w: u32, h: u32, cut: u32) -> [Vec<u8>; 4] {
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
    [bare(vps(false)), bare(sps(&SpsCfg { width: w, height: h, log2_ctb: 5, conf_win: (cut != 0).then_some([0, 0, 0, cut / 2]), ..Default::default() })), bare(pps(&PpsCfg { init_qp: 26, ..Default::default() })), bare(nal(19, &e.finish().out))]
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
/// DECJOIN (SR2237): what is timed here is mostly the reader in front, and demux_core's goes through all items for each that has a place: 13.9 s of 14.1
/// in an unoptimised build. The bench's demux_core has the cure (its SR10604).
#[test]
#[ignore = "open: LEDGER SR2237, demux_core's reader walks the items (the bench's SR10604 cures it)"]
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

/// DECJOIN (SR2235): how a photo past 64 million pixels, shown at half its size, stands after `props`: the size shown, and the rectangle
/// (left, top, right, bottom) of its first tile, the one whose samples are said to be of full range (128 where the others are 130).
fn marked(props: Vec<Vec<u8>>) -> ((u32, u32), [u32; 4]) {
    const { assert!(8224 * 8192 > gneiss_pal::dsp::image::MAX_PIXELS) };
    let [v, s, p, i] = flat(2048, 2048);
    let own = ItemSpec { kind: *b"grid", data: build::grid_data(4, 5, 8224, 8192), props: [vec![build::ispe(8224, 8192)], props].concat(), dimg: [vec![2], vec![3; 19]].concat(), construction: 1 };
    let tile = |full: bool| ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(2048, 2048), build::nclx(1, 13, 6, full)], ..Default::default() };
    let p = decode_heif(&build::still(1, &[own, tile(true), tile(false)])).unwrap();
    let mut r = [u32::MAX, u32::MAX, 0, 0];
    for (k, q) in p.rgba.chunks_exact(4).enumerate() {
        let (x, y) = (k as u32 % p.width, k as u32 / p.width);
        match q {
            [128, 128, 128, 255] => r = [r[0].min(x), r[1].min(y), r[2].max(x + 1), r[3].max(y + 1)],
            _ => assert_eq!(q, [130, 130, 130, 255], "{x}, {y}"),
        }
    }
    let n = p.rgba.chunks_exact(4).filter(|q| q[0] == 128).count();
    assert_eq!(n as u32, (r[2] - r[0]) * (r[3] - r[1]), "one whole rectangle");
    ((p.width, p.height), r)
}

/// DECJOIN (SR2235): the cut is said in the whole picture's pixels: 101 columns off, 50 of them at the left, and 201 rows, 100 at the top.
#[test]
fn a_cut_at_half_size() {
    assert_eq!(marked(vec![build::clap((8123, 1), (7991, 1), (0, 1), (0, 1))]), ((4062, 3996), [0, 0, 999, 974]));
}

/// A quarter turn anticlockwise: what was at the left is at the bottom.
#[test]
fn a_turn_at_half_size() {
    assert_eq!(marked(vec![build::irot(1)]), ((4096, 4112), [0, 3088, 1024, 4112]));
}

#[test]
fn a_mirror_at_half_size() {
    assert_eq!(marked(vec![build::imir(1)]), ((4112, 4096), [3088, 0, 4112, 1024]), "left for right");
    assert_eq!(marked(vec![build::imir(0)]), ((4112, 4096), [0, 3072, 1024, 4096]), "top for bottom");
}

/// All three, in the file's order: the turn, then the cut of what it shows (8,192 by 8,224), then left for right.
#[test]
fn all_three_at_half_size() {
    assert_eq!(marked(vec![build::irot(1), build::clap((8092, 1), (8024, 1), (0, 1), (0, 1)), build::imir(1)]), ((4046, 4012), [3047, 3038, 4046, 4012]));
}

/// Sixteen tiles of 2,048 by 2,048.
fn large_grid() -> Vec<u8> {
    let [v, s, p, i] = flat(2048, 2048);
    let own = ItemSpec { kind: *b"grid", data: build::grid_data(4, 4, 8192, 8192), props: vec![build::ispe(8192, 8192)], dimg: vec![2; 16], construction: 1 };
    let tile = ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(2048, 2048)], ..Default::default() };
    build::still(1, &[own, tile])
}

/// HEVCJOIN (SR10778): the canvas of a grid of 8,192 by 8,192 is 268 MB, and was made in a room of 1 MB before its first tile was refused.
#[test]
fn a_canvas_past_the_room_is_not_made() {
    // under a ceiling of 1 MB a canvas that is tried for is another answer: `OutOfMemory`
    within("a_canvas_past_the_room_is_not_made", 10, 1, large_grid, |b| {
        assert_eq!(decode_heif_within(b, hevc_core::Budget::for_host_of(1 << 30).with_bytes(1 << 20)).err(), Some(Error::TooLarge));
    });
}

/// A test of its own: what stands after `within` runs in its child too, under its clock, and an unoptimised build takes longer than that (SR10870).
#[test]
fn a_canvas_with_room_is_made() {
    assert!(decode_heif(&large_grid()).is_ok_and(|p| (p.width, p.height) == (8192, 8192)));
}

/// A photo of one item, coded 8,192 by `h`, in a box of 8,192 by 8,192.
fn largest_box(h: u32) -> Vec<u8> {
    let [v, s, p, i] = flat(8192, h);
    let tile = ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(8192, 8192)], ..Default::default() };
    build::still(1, &[tile])
}

/// HEVCJOIN (SR10785): a box of 8,192 by 8,192 is the largest there is, and the 64 beside a box let its stream be 8,256 high: 68 million pixels were
/// decoded, and then refused. Now they are refused before a plane is made; the box's own size is shown.
#[test]
fn a_stream_past_the_largest_box_is_refused_before_it_is_made() {
    // under a ceiling of 32 MB a plane that is tried for is another answer, or none
    within("a_stream_past_the_largest_box_is_refused_before_it_is_made", 20, 32, || largest_box(8256), |b| {
        assert_eq!(decode_heif_within(b, hevc_core::Budget::for_host_of(8 << 30)).err(), Some(Error::TooLarge));
    });
}

#[test]
fn a_stream_of_the_largest_box_is_shown() {
    assert!(decode_heif_within(&largest_box(8192), hevc_core::Budget::for_host_of(8 << 30)).is_ok_and(|p| (p.width, p.height) == (8192, 8192)));
}

/// A photo of one item, coded 10,592 by `coded`, its last `cut` rows not shown, in a box `shown` high.
fn wide(coded: u32, cut: u32, shown: u32) -> Vec<u8> {
    let [v, s, p, i] = flat_cut(10592, coded, cut);
    let tile = ItemSpec { kind: *b"hvc1", data: heic_kat::access_unit(&i), props: vec![build::hvcc(&build::hvcc_record(&[&v, &s, &p])), build::ispe(10592, shown)], ..Default::default() };
    build::still(1, &[tile])
}

fn read(b: &[u8]) -> Result<(u32, u32), Error> {
    decode_heif_within(b, hevc_core::Budget::for_host_of(8 << 30)).map(|p| (p.width, p.height))
}

/// SR10789: 10,592 by 6,334 is under the most pixels a picture may have, by a hair, and its 6,336 rows of blocks are over it: it is shown. Were all of
/// them shown, it is refused.
#[test]
fn the_rows_a_picture_is_coded_in_are_not_what_is_shown() {
    const { assert!(10592 * 6334 <= gneiss_pal::dsp::image::MAX_PIXELS && 10592 * 6336 > gneiss_pal::dsp::image::MAX_PIXELS) };
    assert_eq!(read(&wide(6336, 2, 6334)), Ok((10592, 6334)));
    assert_eq!(read(&wide(6336, 0, 6336)), Err(Error::TooLarge), "the box is over");
    assert_eq!(read(&wide(6336, 0, 6334)), Err(Error::TooLarge), "the box is not, and what it shows is");
}

/// And a row of tree blocks more is refused before a plane is made.
#[test]
fn a_row_of_blocks_more_is_refused_before_it_is_made() {
    within("a_row_of_blocks_more_is_refused_before_it_is_made", 20, 32, || wide(6368, 34, 6334), |b| assert_eq!(read(b), Err(Error::TooLarge)));
}
