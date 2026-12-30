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
