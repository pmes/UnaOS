// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10631, SR10635): an H.264 decoder never holds more than its caller's `Budget` nor does more work. The pictures are the encoder's.

use h264_core::budget::Live;
use h264_core::{Budget, Decoder, Refused};
use h264enc_core::{Config, Encoder, Yuv420};

/// `n` grey pictures of `w` by `h`, each a key picture, as one Annex B run.
fn stream(w: u32, h: u32, n: usize) -> Vec<u8> {
    film(w, h, n, 1)
}

/// The same with a key picture every `gop`: the others are a slice of skipped macroblocks.
fn film(w: u32, h: u32, n: usize, gop: u32) -> Vec<u8> {
    let mut e = Encoder::new(Config { width: w, height: h, gop, qp: 28, ..Config::default() }).unwrap();
    let (y, c) = (vec![90u8; (w * h) as usize], vec![128u8; (w * h / 4) as usize]);
    let f = Yuv420 { width: w, height: h, y: &y, u: &c, v: &c, y_stride: w as usize, uv_stride: w as usize / 2 };
    let mut o = Vec::new();
    for _ in 0..n {
        for a in e.push(&f).unwrap() {
            for u in &a.nals {
                o.extend([0, 0, 0, 1]);
                o.extend(u);
            }
        }
    }
    o
}

#[test]
fn a_picture_past_the_pixels_is_refused_before_it_is_made() {
    let s = stream(64, 48, 1);
    let mut d = Decoder::with_budget(Budget { max_pixels: 64 * 48 - 1, max_bytes: 1 << 20, ..Budget::for_host_of(16 << 30) });
    assert!(d.decode_annexb(&s).unwrap_err().over_budget());
    assert!(d.held_bytes() < 64, "no more than the unit read");
    let mut d = Decoder::with_budget(Budget { max_pixels: 64 * 48, max_bytes: 1 << 20, ..Budget::for_host_of(16 << 30) });
    d.decode_annexb(&s).unwrap();
}

#[test]
fn a_budget_that_lets_a_picture_begin_lets_it_out() {
    let s = stream(64, 48, 1);
    let (mut no, mut yes) = (0, 0);
    for kb in 1..32 {
        let mut d = Decoder::with_budget(Budget::of_free(u64::MAX, 0, kb * 1000, 5 << 35));
        match d.decode_annexb(&s) {
            Err(e) => {
                assert!(e.over_budget() && d.held_bytes() < 64);
                no += 1;
            }
            Ok(()) => {
                d.flush();
                assert_eq!((d.take_lost(), d.take_frames().len()), (None, 1));
                yes += 1;
            }
        }
    }
    assert!(no > 0 && yes > 0, "{no} {yes}");
}

/// Pictures nobody takes: the queue is counted, and the frame that does not fit is said to be lost.
#[test]
fn frames_that_are_not_taken_are_counted() {
    let s = stream(64, 48, 200);
    let budget = Budget::of_free(u64::MAX, 0, 100_000, 5 << 35);
    let mut d = Decoder::with_budget(budget);
    assert!(d.decode_annexb(&s).unwrap_err().over_budget());
    assert!(d.held_bytes() <= budget.max_bytes);
    // Taken as they come, the same pictures all pass.
    let (mut d, mut n) = (Decoder::with_budget(budget), 0);
    for u in h264_core::nal::annexb_iter(&s) {
        d.decode_nal(u).unwrap();
        n += d.take_frames().len();
    }
    d.flush();
    assert_eq!(n + d.take_frames().len(), 200);
}

/// A reset keeps the budget.
#[test]
fn a_reset_keeps_the_budget() {
    let mut d = Decoder::with_budget(Budget::of_free(u64::MAX, 0, 1000, 5 << 35));
    d.reset();
    assert!(d.decode_annexb(&stream(64, 48, 1)).unwrap_err().over_budget());
}

/// A run of skipped macroblocks is a few bytes for a whole picture. Counted, it is refused as work, before it is done, and
/// the decoder stays refused through a reset: whoever goes on with the film pays once.
#[test]
fn skipped_pictures_are_counted_and_a_decoder_that_ran_out_stays_out() {
    let (one, many) = (film(256, 256, 1, 30), film(256, 256, 30, 30));
    assert!(many.len() - one.len() < 29 * 32, "{} bytes for 29 pictures", many.len() - one.len());
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode_annexb(&many).unwrap();
    assert!(d.work_done() > 29 * 256 * 1000, "{}", d.work_done());
    let budget = Budget { max_work: d.work_done() / 4, ..Budget::for_host_of(16 << 30) };
    let mut d = Decoder::with_budget(budget);
    assert_eq!(d.decode_annexb(&many).unwrap_err().refusal(), Some(Refused::Work));
    assert!(d.work_done() <= budget.max_work);
    let n = d.take_frames().len();
    assert!((4..12).contains(&n), "{n}");
    d.reset();
    assert_eq!(d.decode_annexb(&one).unwrap_err().refusal(), Some(Refused::Work));
    d.set_budget(budget);
    d.decode_annexb(&one).unwrap();
    // The same film a unit a call is inside it.
    let mut d = Decoder::with_budget(budget);
    h264_core::nal::annexb_iter(&many).for_each(|u| d.decode_nal(u).unwrap());
}

/// Slices cut after their header, in one sample: the pictures they begin are deblocked, stored and output all the same, and
/// counted; and a sample's units after the one that ran out are not looked at.
#[test]
fn pictures_begun_and_not_decoded_are_counted() {
    let film = stream(256, 256, 40);
    let mut b = Vec::new();
    for u in h264_core::nal::annexb_iter(&film) {
        let u = if u[0] & 31 == 5 { &u[..12] } else { u };
        b.extend((u.len() as u32).to_be_bytes());
        b.extend(u);
    }
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    assert_eq!(d.decode_sample(&b).unwrap_err().refusal(), None);
    assert!(d.work_done() > 40 * 256 * 1000, "{}", d.work_done());
    let budget = Budget { max_work: d.work_done() / 4, ..Budget::for_host_of(16 << 30) };
    let mut d = Decoder::with_budget(budget);
    assert_eq!(d.decode_sample(&b).unwrap_err().refusal(), Some(Refused::Work));
    assert!(d.work_done() <= budget.max_work && d.take_frames().len() < 12);
}

/// Each refusal has its own kind and its own words.
#[test]
fn a_refusal_says_which() {
    fn none() -> usize {
        0
    }
    let s = stream(128, 96, 1);
    let of = [
        Budget { max_pixels: 100, ..Budget::for_host_of(16 << 30) },
        Budget { max_bytes: 100, ..Budget::for_host_of(16 << 30) },
        Budget { max_work: 20_000, ..Budget::for_host_of(16 << 30) },
        Budget { live: Some(Live { free: none, keep: 0, account: None }), ..Budget::for_host_of(16 << 30) },
    ];
    let of = of.map(|b| Decoder::with_budget(b).decode_annexb(&s).unwrap_err());
    assert_eq!(of.clone().map(|e| e.refusal().unwrap()), [Refused::Pixels, Refused::Bytes, Refused::Work, Refused::Memory]);
    assert_eq!(of.clone().map(|e| e.over_budget()), [true, true, true, false]);
    let words = ["h264: over the decode budget: pixels", "h264: over the decode budget: bytes held", "h264: over the decode budget: work", "h264: out of memory"];
    assert_eq!(of.map(|e| e.to_string()), words);
    let bad = Decoder::with_budget(Budget::for_host_of(16 << 30)).decode_nal(&[0x67, 0]).unwrap_err();
    assert_eq!(bad.refusal(), None);
}

/// The film in the tree, taken to the top of level 6.2, is a quarter of the default's work at the most.
#[test]
fn a_real_film_at_8k_is_far_from_the_work() {
    let film = include_bytes!("../../demux_core/tests/data/wpt/test-v-128k-320x240-24fps-8kfr.mp4");
    let mut m = demux_core::Demuxer::open(film.to_vec()).unwrap();
    let t = m.video_track().unwrap().clone();
    let (mut d, mut most) = (Decoder::with_budget(Budget::for_host_of(16 << 30)), 0);
    d.configure_avcc(&t.config).unwrap();
    while let Some(p) = m.next_packet() {
        if p.track == t.id {
            d.decode_sample(&p.data).unwrap();
            most = most.max(d.work_done());
            d.take_frames();
        }
    }
    assert!(most > 0 && 4 * (139_264 / 300) * most <= Budget::for_host_of(16 << 30).max_work, "{most}");
}

/// Whoever stops the decoder is answered within one step (budget_core's rule), whatever the picture's size: here 1,920 by 1,088,
/// and by the sums the widest a picture can be.
#[test]
fn no_stretch_of_work_goes_unasked() {
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    d.decode_annexb(&film(1920, 1088, 2, 2)).unwrap();
    d.flush();
    assert_eq!(d.take_frames().len(), 2);
    let widest = d.widest_step();
    assert!(widest > 0 && widest * (1024 / 120 + 1) <= h264_core::budget::STEP, "{widest}");
}
