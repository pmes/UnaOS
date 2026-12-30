// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAKSEQ (LEDGER SR9065): the image-sequence reel's shared rules (`timeline_core::seq`), the ONE copy Stria's loader and
//! the kernel Player's EDL mode both call. The Player side (vplay.rs `seq_open` / `seq_frame`) is not reached by any host test.

use timeline_core::seq::{Budget, decode, dir_shape, format, number};

#[test]
fn striakseq_format_table_names_six_formats() {
    let name = |s: &str| format(s).map(|q| q.1);
    assert_eq!(name(".png"), Some("PNG"));
    assert_eq!(name(".PNG"), Some("PNG"), "case-insensitive: FAT spells it .PNG");
    assert_eq!(name(".jpg"), Some("JPEG"));
    assert_eq!(name(".JPEG"), Some("JPEG"));
    assert_eq!(name(".gif"), Some("GIF"));
    assert_eq!(name(".bmp"), Some("BMP"));
    assert_eq!(name(".qoi"), Some("QOI"));
    assert_eq!(name(".webp"), Some("WebP"));
    for s in [".tif", ".tiff", ".svg", ".mp4", ""] {
        assert_eq!(format(s), None, "{s:?} is not a sequence format");
    }
    assert_eq!(format(".png").map(|q| q.0), format(".PNG").map(|q| q.0), "one format whatever the case");
}

#[test]
fn striakseq_number_keeps_the_width_round_trip() {
    assert_eq!(number("f_", 4, ".png", "f_0001.png"), Some(1));
    assert_eq!(number("f_", 4, ".png", "f_12345.png"), Some(12345), "a number wider than the pad is itself");
    assert_eq!(number("f_", 4, ".png", "f_001.png"), None, "three digits at width 4 is no member");
    assert_eq!(number("f_", 4, ".png", "f_1.png"), None);
    assert_eq!(number("f_", 0, ".png", "f_7.png"), Some(7));
    assert_eq!(number("f_", 0, ".png", "f_07.png"), None, "a padded name under %d is no member");
    assert_eq!(number("f_", 4, ".png", "f_00a1.png"), None);
    assert_eq!(number("f_", 4, ".png", "f_.png"), None);
    assert_eq!(number("f_", 4, ".png", "g_0001.png"), None);
    assert_eq!(number("f_", 4, ".png", "f_0001.jpg"), None);
    assert_eq!(number("", 4, ".PNG", "0042.PNG"), Some(42), "the Player's stemless reel directory");
}

#[test]
fn striakseq_dir_shape_reads_the_reel_directory() {
    assert_eq!(dir_shape(["0002.PNG", "0001.PNG", "NOTES.TXT"].into_iter()), Some((4, String::from(".PNG"))));
    assert_eq!(dir_shape(["2.png", "1.png", "10.png"].into_iter()), Some((0, String::from(".png"))), "unpadded: %d");
    assert_eq!(dir_shape(["cover.png", "0001.tif", "1.2.png", "0001.jpg"].into_iter()), Some((4, String::from(".jpg"))), "only <digits><format suffix> counts");
    assert_eq!(dir_shape(["readme", ".png", "x0001.png"].into_iter()), None);
    assert_eq!(dir_shape(core::iter::empty::<&str>()), None);
    let names = ["0001.PNG", "0002.PNG", "0003.PNG", "0010.PNG", "THUMBS.DB"];
    let (w, sfx) = dir_shape(names.into_iter()).unwrap();
    let ns: Vec<u64> = names.iter().filter_map(|n| number("", w, &sfx, n)).collect();
    assert_eq!(ns, [1, 2, 3, 10], "the members are what `number` takes with no stem");
}

#[test]
fn striakseq_decode_turns_a_jpeg_upright() {
    let img = decode(include_bytes!("../../../../../tools/eyes/suites/facet/fixtures/photo-o6.jpg"), &Budget::for_host()).unwrap();
    assert_eq!((img.width, img.height), (32, 48), "a 48x32 stored card with EXIF 6 is 32x48 upright");
    assert_eq!(img.orientation, 1, "the orientation is applied, not reported");
    assert_eq!(img.rgba.len(), 32 * 48 * 4);
    assert!(decode(b"not an image", &Budget::for_host()).is_err());
}

// ---- STRIAKSEQSOUND (LEDGER SR9103): the kept-frame set both faces keep (named tail block) ----
// `timeline_core::seq::Kept`: Stria's per-reel kept set and the kernel Player's (vplay.rs `SEQ_KEPT`, its own byte cap). The
// Player side is not reached by any host test.

use std::sync::Arc;
use timeline_core::seq::{KEPT, KEPT_BYTES, Kept, KeptBytes};

#[test]
fn striakseqsound_kept_evicts_least_recent_by_count() {
    let mut k: Kept<Vec<u8>, u64> = Kept::default();
    assert_eq!(k.1, KEPT_BYTES, "the default cap is Stria's");
    for n in 0..KEPT as u64 {
        k.put(n, 1, 1, Arc::new(vec![n as u8; 4]), Some(n));
    }
    assert!(k.get(0, Some(0)).is_some(), "file 0 is touched, so file 1 is now the least recent");
    k.put(99, 1, 1, Arc::new(vec![9; 4]), Some(99));
    assert_eq!(k.0.len(), KEPT);
    assert!(k.get(1, Some(1)).is_none(), "the least recent went first");
    assert!(k.get(0, Some(0)).is_some() && k.get(99, Some(99)).is_some());
}

#[test]
fn striakseqsound_cap_zero_keeps_only_the_newest() {
    let mut k: Kept<Vec<u32>, u64> = Kept::default();
    k.1 = 16;
    k.put(1, 2, 1, Arc::new(vec![0; 2]), Some(1));
    k.put(2, 2, 1, Arc::new(vec![0; 2]), Some(2));
    assert_eq!(k.0.iter().map(|e| e.0).collect::<Vec<_>>(), vec![1, 2], "16 bytes hold two 8-byte pictures");
    k.1 = 0;
    k.put(3, 2, 1, Arc::new(vec![0; 2]), Some(3));
    assert_eq!(k.0.iter().map(|e| e.0).collect::<Vec<_>>(), vec![3], "a refused heap keeps the newest frame alone");
}

#[test]
fn striakseqsound_stale_or_stampless_is_not_served() {
    let mut k: Kept<Vec<u8>, u64> = Kept::default();
    k.put(5, 2, 2, Arc::new(vec![7; 16]), Some(10));
    assert_eq!(k.get(5, Some(10)).map(|f| (f.0, f.1, f.2.len())), Some((2, 2, 16)));
    assert!(k.get(5, Some(11)).is_none(), "a rewritten file (other stamp) is not served");
    assert!(k.get(5, Some(10)).is_none(), "and its stale frame was dropped");
    k.put(5, 2, 2, Arc::new(vec![7; 16]), Some(10));
    assert!(k.get(5, None).is_none(), "a removed file (no stamp) is not served");
    k.put(6, 2, 2, Arc::new(vec![7; 16]), None);
    assert!(k.0.is_empty(), "a frame with no stamp is not kept");
}

#[test]
fn striakseqsound_u32_pixels_count_four_bytes() {
    assert_eq!(vec![0u32; 3].kept_bytes(), 12);
    assert_eq!(vec![0u8; 3].kept_bytes(), 3);
}

// ---- STRIAKSEQRATE (LEDGER SR9125): the sequence rate (named tail block) ----
use timeline_core::seq::{file_at, rate_tick, source_rate, ticks};
use timeline_core::{Timebase, Timeline};

#[test]
fn striakseqrate_unrated_is_one_file_a_tick() {
    let r = rate_tick(None, Timebase { num: 1, den: 25 }).unwrap();
    assert_eq!(r, None);
    assert_eq!(ticks(10, r), 10);
    assert_eq!(file_at(7, 3, r), Some(10));
    assert_eq!(file_at(u64::MAX, 1, r), None, "overflow is None");
}

#[test]
fn striakseqrate_ticks_ceil_and_file_at_floor_at_12_on_25() {
    let r = rate_tick(Some((12, 1)), Timebase { num: 1, den: 25 }).unwrap();
    assert_eq!(r, Some((12, 1, 25, 1)));
    assert_eq!(ticks(10, r), 21, "10 files at 12 fps last ceil(250 / 12) ticks of 1/25");
    assert_eq!(file_at(1, 0, r), Some(1));
    assert_eq!(file_at(1, 20, r), Some(10), "the last tick shows the last file");
    assert_eq!(file_at(1, 21, r), Some(11), "one tick past is past the last file");
}

#[test]
fn striakseqrate_fractional_rate() {
    let r = rate_tick(Some((24000, 1001)), Timebase { num: 1, den: 25 }).unwrap();
    assert_eq!(r, Some((24000, 1, 25025, 1001)));
    assert_eq!(ticks(24, r), 26);
    assert_eq!(file_at(0, 25, r), Some(23));
    assert_eq!(file_at(0, 26, r), Some(24));
}

#[test]
fn striakseqrate_rate_tick_overflow_is_err() {
    assert!(rate_tick(Some((1, 2)), Timebase { num: 1, den: u64::MAX }).is_err());
}

#[test]
fn striakseqrate_source_rate_reads_seq_rate() {
    let mut tl = Timeline::new(25);
    let id = tl.add_source("SEQ", 10);
    assert_eq!(source_rate(&tl.sources[id.0 as usize]), None);
    tl.sources[id.0 as usize].seq_rate = Some((12, 1));
    assert_eq!(source_rate(&tl.sources[id.0 as usize]), Some((12, 1)));
}

// ---- STRIAKSEQRATEFACE (LEDGER SR9151): the rate word's rule (named tail block) ----
// `seq::next_rate` / `seq::rerate`: the ladder both faces' `seqrate` (host word and `@`, the Player's `@`) step through.

use timeline_core::seq::{LADDER, next_rate, rerate};

#[test]
fn striakseqrateface_next_rate_ladder_and_wrap() {
    assert_eq!(LADDER, [12, 15, 24, 25, 30, 50, 60]);
    assert_eq!(next_rate((25, 1)), (30, 1));
    assert_eq!(next_rate((11, 1)), (12, 1));
    assert_eq!(next_rate((24000, 1001)), (24, 1), "23.976 steps to 24");
    assert_eq!(next_rate((60, 1)), (12, 1), "wraps");
}

#[test]
fn striakseqrateface_rerate_bare_steps_from_the_timeline_rate() {
    let tb = Timebase { num: 1, den: 25 };
    assert_eq!(rerate(None, None, 3, tb), Ok(Some(((30, 1), 3))), "one file a tick is 25/s: next 30, ceil(75/30) ticks");
    assert_eq!(rerate(Some((30, 1)), None, 3, tb), Ok(Some(((50, 1), 2))));
    assert_eq!(rerate(Some((30, 1)), Some((12, 1)), 3, tb), Ok(Some(((12, 1), 7))), "an explicit rate: ceil(75/12)");
}

#[test]
fn striakseqrateface_rerate_same_rate_is_none() {
    assert_eq!(rerate(Some((12, 1)), Some((12, 1)), 3, Timebase { num: 1, den: 25 }), Ok(None));
}

#[test]
fn striakseqrateface_rerate_too_fine_is_err() {
    assert!(rerate(None, Some((1, 2)), 3, Timebase { num: 1, den: u64::MAX }).is_err());
}

// ---- STRIAKSEQHOLD (LEDGER SR9176): the hole pick (named tail block) ----
// `seq::hold_pick`: the file a reel shows for a number under refuse / hold, over a present probe (the Player's stat).

use timeline_core::seq::hold_pick;

#[test]
fn striakseqhold_refuse_is_the_number_and_probes_nothing() {
    let mut probes = 0;
    assert_eq!(hold_pick(5, 1, 9, false, |_| { probes += 1; false }), 5);
    assert_eq!(probes, 0, "refuse never probes");
}

#[test]
fn striakseqhold_present_is_itself() {
    assert_eq!(hold_pick(5, 1, 9, true, |_| true), 5);
}

#[test]
fn striakseqhold_nearest_below() {
    assert_eq!(hold_pick(5, 1, 9, true, |m| m == 3 || m == 7), 3, "below before above");
    assert_eq!(hold_pick(5, 1, 9, true, |m| m != 5), 4);
}

#[test]
fn striakseqhold_head_hole_is_next_above() {
    assert_eq!(hold_pick(2, 1, 9, true, |m| m >= 6), 6);
}

#[test]
fn striakseqhold_none_present_is_the_number() {
    assert_eq!(hold_pick(5, 1, 9, true, |_| false), 5);
}

#[test]
fn striakseqhold_bounded_to_first_last() {
    let mut seen = Vec::new();
    assert_eq!(hold_pick(5, 3, 7, true, |m| { seen.push(m); false }), 5);
    assert_eq!(seen, vec![5, 4, 3, 6, 7], "down to first, then up to last, nothing outside");
    assert_eq!(hold_pick(u64::MAX, u64::MAX - 1, u64::MAX, true, |m| m == u64::MAX - 1), u64::MAX - 1, "no overflow at the top");
}

// ---- STRIAKSEQHOLDDECODE (LEDGER SR9188): the walk-on after a bad file (named tail block) ----
// `seq::hold_next`: the next file to try after read / decode failures the caller recorded, bounded by `seq::HOLD_TRIES`.

use timeline_core::seq::{hold_next, HOLD_TRIES};

#[test]
fn striakseqholddecode_first_try_is_hold_pick() {
    assert_eq!(hold_next(5, 1, 9, true, 0, |m| m != 5, |_| false), Some(4));
    assert_eq!(hold_next(5, 1, 9, false, 0, |_| false, |_| false), Some(5), "refuse tries the number itself");
}

#[test]
fn striakseqholddecode_refuse_gives_up_after_one_failure() {
    assert_eq!(hold_next(5, 1, 9, false, 1, |_| true, |m| m == 5), None);
}

#[test]
fn striakseqholddecode_walks_past_bad() {
    assert_eq!(hold_next(5, 1, 9, true, 1, |_| true, |m| m == 5), Some(4), "below first");
    assert_eq!(hold_next(2, 1, 9, true, 2, |_| true, |m| m <= 2), Some(3), "then above");
}

#[test]
fn striakseqholddecode_bound_is_hold_tries() {
    let bad = |m: u64| m >= 90;
    assert_eq!(hold_next(99, 1, 99, true, HOLD_TRIES, |_| true, bad), Some(89), "the last try inside the bound");
    assert_eq!(hold_next(99, 1, 99, true, HOLD_TRIES + 1, |_| true, bad), None, "past the bound");
}

#[test]
fn striakseqholddecode_all_bad_gives_up() {
    assert_eq!(hold_next(5, 3, 7, true, 1, |_| true, |_| true), None);
}

#[test]
fn striakseqholddecode_bad_none_is_missing_number() {
    assert_eq!(hold_next(5, 1, 9, true, 0, |_| false, |_| false), Some(5), "nothing present: the caller's stat refuses it");
}

// ---- STRIASEQFACEDIALOGSCAN (LEDGER SR10014): the folder's numbered runs (named tail block) ----
// `seq::dir_runs`, the stem-ful rule built on `dir_shape` and `number`. Written, not run here.

#[test]
fn striaseqfacedialogscan_dir_runs() {
    use timeline_core::seq::dir_runs;
    let names = ["frame_0008.png", "seq.edl", "shot12.jpg", "frame_0007.png", "0001.PNG", "notes.txt", "shot1.jpg", "x_007.tif", "frame_0009.png"];
    let runs = dir_runs(&names);
    let want = vec![
        (String::new(), 4, String::from(".PNG"), 1),
        (String::from("frame_"), 4, String::from(".png"), 3),
        (String::from("shot"), 0, String::from(".jpg"), 2),
    ];
    assert_eq!(runs, want, "byte order of stem then suffix; .tif, .edl and .txt are in no run");
}

#[test]
fn striaseqfacedialogscan_no_run() {
    use timeline_core::seq::dir_runs;
    assert!(dir_runs(&[]).is_empty());
    assert!(dir_runs(&["seq.edl", "frame.png", "7", "notes.txt", "x_007.tif"]).is_empty(), "no digits before a frame suffix");
}
