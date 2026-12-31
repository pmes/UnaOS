// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! What this decoder asks of its budget beside what tests/sizes_hevc.rs holds it to (SR10637, SR10757, SR10761; the join: SR10770). The runner is
//! demux_core's `sizes_kit`; the bits are written by this crate's own `common`.

#[allow(dead_code)]
mod common;
#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use common::{BitWriter, CabacEnc, PpsCfg, SpsCfg, idr_slice_header, nal, pps, sps, vps};
use hevc_core::budget::Live;
use hevc_core::tables::{GT1, GT2, LAST_X, LAST_Y, SAO_TYPE};
use hevc_core::{Budget, Decoder, Error, Refused};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// One I picture of `w` by `h` under the given PPS, whose slice holds four bytes.
fn stream(w: u32, h: u32, tiles: bool, pps: Vec<u8>) -> Vec<u8> {
    let mut s = vps(false);
    s.extend(sps(&SpsCfg { width: w, height: h, ..Default::default() }));
    s.extend(pps);
    let mut b = BitWriter::default();
    b.u(0b10, 2); // first slice segment, no_output_of_prior_pics
    b.ue(0);
    b.ue(2); // I
    b.se(0);
    b.bit(1); // loop filter across slices
    if tiles {
        b.ue(0); // num_entry_point_offsets
    }
    b.trailing();
    b.out.extend([0x55; 4]);
    s.extend(nal(19, &b.out));
    s
}

/// A stream whose second picture names 16 pictures by their full numbers (long-term), or one twice: as long-term and as
/// short-term, which no one picture is.
fn unlike_what_is_held(both: bool) -> Vec<u8> {
    let cfg = SpsCfg { width: 1024, height: 1024, log2_ctb: 5, ..Default::default() };
    let x = common::InterSps { max_dec_pic_buffering_minus1: 4, long_term_refs: true, ..Default::default() };
    let mut e = CabacEnc::new(common::idr_slice_header(false, false, false, false), 0, 26);
    for k in 0..1024 {
        if k > 0 {
            e.terminate(0);
        }
        e.split_cu(0, false);
        e.dc_cu(1);
    }
    let mut b = BitWriter::default();
    b.bit(1);
    b.ue(0);
    b.ue(2); // I
    b.u(1, 8); // POC 1
    b.bit(0);
    b.ue(both as u32); // the picture before, short-term
    b.ue(0);
    if both {
        b.ue(0);
        b.bit(1);
    }
    let n = if both { 1 } else { 16 };
    b.ue(n);
    for _ in 0..n {
        b.u(0, 8); // the low bits of the IDR picture's
        b.bit(1);
        b.flag(!both); // delta_poc_msb_present_flag
        if !both {
            b.ue(1); // one cycle more each: -256, -512 ..
        }
    }
    b.se(0);
    b.bit(1);
    b.trailing();
    [vps(false), nal(33, &common::sps_rbsp_ext(&cfg, &x)), pps(&PpsCfg { init_qp: 26, ..Default::default() }), nal(19, &e.finish().out), nal(1, &b.out)].concat()
}

/// READFIX (SR10757): the budget is asked for every reference that is made, by the rule that makes it. Sixteen of 6 MB were made in a room of 40.
#[test]
fn a_reference_that_is_made_is_asked_for() {
    for (both, room) in [(false, 40), (true, 21)] {
        within("a_reference_that_is_made_is_asked_for", 20, 256, || unlike_what_is_held(both), |b| {
            let mut d = Decoder::new(Budget::for_host_of(64 << 20).with_bytes(room << 20));
            d.set_conceal(true);
            assert_eq!(d.decode_annexb(b), Err(Error::Refused(Refused::Bytes)), "{} MB held in a room of {room}", d.held_bytes() >> 20);
            assert!(d.held_bytes() <= room << 20);
        });
    }
    // and with room they are made
    let mut d = Decoder::new(Budget::for_host_of(256 << 20));
    d.set_conceal(true);
    let _ = d.decode_annexb(&unlike_what_is_held(false));
    assert_eq!(d.take_generated_refs().len(), 16);
}

/// READFIX (SR10761): the frames of the pictures that wait are counted while they wait: an end of sequence, a new IDR picture and a flush make them all
/// at once, beside the pictures that are still references. Sixteen of 2.4 MB, ten bits, 4:4:4, in a room of 48 MB.
#[test]
fn the_frames_of_waiting_pictures_are_counted() {
    let make = || {
        let cfg = SpsCfg { width: 512, height: 512, log2_ctb: 5, bit_depth: 10, chroma_format_idc: 3, ..Default::default() };
        let x = common::InterSps { max_dec_pic_buffering_minus1: 15, max_num_reorder_pics: 15, ..Default::default() };
        let mut s = [vps(false), nal(33, &common::sps_rbsp_ext(&cfg, &x)), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat();
        for poc in 0..15u32 {
            let neg = (1..=poc as i32).map(|k| (-k, true)).collect();
            let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, poc_lsb: poc, neg, ..Default::default() }), 0, 26);
            for k in 0..16 * 16 {
                if k > 0 {
                    e.terminate(0);
                }
                e.split_cu(0, false);
                e.dc_cu_fmt(1, 3);
            }
            s.extend(nal(1, &e.finish().out));
        }
        s
    };
    within("the_frames_of_waiting_pictures_are_counted", 20, 256, make, |b| {
        let room = 48 << 20;
        for end in 0..2 {
            let mut d = Decoder::new(Budget::for_host_of(64 << 20).with_bytes(room));
            let mut refused = 0;
            for u in hevc_core::nal::annexb_units(b) {
                match d.decode_nal(u) {
                    Ok(()) => {}
                    Err(Error::Refused(Refused::Bytes)) => refused += 1,
                    Err(e) => panic!("{e}"),
                }
            }
            if end == 0 { d.decode_nal(&[36 << 1, 1]).unwrap() } else { d.flush() }
            assert!(d.held_bytes() <= room, "{} MB held in a room of 48", d.held_bytes() >> 20);
            assert!(refused > 0 && d.take_frames().len() > 5, "{refused} refused");
        }
        // and in a room for them all, all are shown
        let mut d = Decoder::new(Budget::for_host_of(256 << 20));
        d.decode_annexb(b).unwrap();
        d.flush();
        assert_eq!(d.take_frames().len(), 15);
    });
}

/// READFIX (SR10761): a refusal is told once. A sample whose work runs out while its picture is open refused the next one too.
#[test]
fn a_refused_sample_does_not_spoil_the_next() {
    let sets = [sps(&SpsCfg { width: 32, height: 32, log2_ctb: 5, ..Default::default() }), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat();
    let mut e = CabacEnc::new(common::idr_slice_header(false, false, false, false), 0, 26);
    e.split_cu(0, false);
    e.dc_cu(1);
    let good = [&sets[..], &nal(19, &e.finish().out)].concat();
    let sample = |b: &[u8]| hevc_core::nal::annexb_units(b).iter().flat_map(|u| [&(u.len() as u32).to_be_bytes()[..], u].concat()).collect::<Vec<u8>>();
    let heavy = [&good[..], &pps(&PpsCfg { init_qp: 26, ..Default::default() }).repeat(100)].concat();
    let mut d = Decoder::new(Budget::for_host_of(64 << 20).with_work(1_000_000));
    assert_eq!(d.decode_sample(&sample(&heavy)), Err(Error::Refused(Refused::Work)));
    assert_eq!(d.take_lost(), None);
    d.set_budget(d.budget()); // the next packet's share, as a player gives it
    assert_eq!(d.decode_sample(&sample(&good)), Ok(()));
    d.flush();
    assert_eq!(d.take_frames().len(), 1);
}

/// READFIX (SR10757): a PPS of some bytes with scaling lists fills 48 tables, and a slice of some bytes copies its sets: both are counted.
#[test]
fn small_units_are_counted() {
    let lists = {
        let mut b = BitWriter::default();
        b.ue(0);
        b.ue(0);
        b.u(0, 7);
        b.ue(0);
        b.ue(0);
        b.se(0);
        b.u(0, 3);
        b.se(0);
        b.se(0);
        b.u(0, 4);
        b.u(0, 2); // tiles, entropy_coding_sync
        b.bit(1);
        b.bit(0); // deblocking control
        b.bit(1); // scaling lists
        for size in 0..4 {
            for _ in 0..if size == 3 { 2 } else { 6 } {
                b.bit(0);
                b.ue(0);
            }
        }
        b.bit(0);
        b.ue(0);
        b.u(0, 2);
        b.trailing();
        nal(34, &b.out)
    };
    let work = |s: &[u8]| {
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        let mut n = 0;
        for u in hevc_core::nal::annexb_units(s) {
            let _ = d.decode_nal(u);
            n += d.work_done();
        }
        (n, d.pps(0).is_some_and(|p| p.scaling_list.is_some()))
    };
    let (n, there) = work(&lists.repeat(1000));
    assert!(there && n > 1000 * 20_000, "{n} units for 48,000 tables");
    let set = [sps(&SpsCfg::default()), lists].concat();
    let (n, _) = work(&[set, nal(1, &[0xC0]).repeat(1000)].concat()); // each ends in its header
    assert!(n > 1000 * 20_000, "{n} units for a thousand slices");
}

/// Pictures of ten bytes: one call goes over so many samples and no more, and the decoder stays so until it is given more.
#[test]
fn a_call_of_small_pictures_ends() {
    let make = || {
        let mut s = stream(8192, 4320, false, pps(&PpsCfg::default()));
        let one = s.split_off(s.len() - 14);
        assert!(one.windows(3).any(|w| w == [0, 0, 1]), "{one:?}");
        for _ in 0..20_000 {
            s.extend(&one);
        }
        s
    };
    within("a_call_of_small_pictures_ends", 60, 1024, make, |b| {
        let units: Vec<&[u8]> = hevc_core::nal::annexb_units(b);
        assert!(units.len() > 20_000);
        let sample: Vec<u8> = units.iter().flat_map(|u| [&(u.len() as u32).to_be_bytes()[..], u].concat()).collect();
        let mut d = Decoder::new(Budget::for_host_of(2 << 30).with_work(4 * hevc_core::picture_work(8192, 4320)));
        assert_eq!(d.decode_sample(&sample), Err(Error::Refused(Refused::Work)));
        assert_eq!(d.decode_nal(units[3]), Err(Error::Refused(Refused::Work)));
    });
}

fn headers(cfg: &SpsCfg, p: &PpsCfg) -> Vec<u8> {
    let mut s = vps(false);
    s.extend(sps(cfg));
    s.extend(pps(p));
    s
}

/// The coding units of the 64x48 CTB (7.3.8.4): the 64x64 CTB and its two lower 32x32 quadrants split implicitly
/// (they cross the bottom edge); (0,0) and (32,0) are 32x32 CUs, the lower ones 16x16 (their lower halves lie outside).
/// `last` codes the CU at (48,32): split into four 8x8 CUs when true.
fn all_dc_ctu(e: &mut CabacEnc, residual_in_last: bool) {
    e.split_cu(0, false); // (0,0): no left / above
    e.dc_cu(1); // MPM {planar, DC, 26}: DC is mpm_idx 1
    e.split_cu(0, false); // (32,0): left depth 1 is not > 1
    e.dc_cu(1);
    e.split_cu(0, false); // (0,32)
    e.dc_cu(1);
    e.split_cu(0, false); // (16,32)
    e.dc_cu(1);
    e.split_cu(0, false); // (32,32)
    e.dc_cu(1);
    if !residual_in_last {
        e.split_cu(0, false); // (48,32)
        e.dc_cu(1);
        return;
    }
    e.split_cu(0, true);
    for k in 0..4 {
        e.part_mode_2nx2n();
        e.prev_intra(true);
        e.mpm_idx(1);
        e.chroma_dm();
        e.cbf_chroma(0, false);
        e.cbf_chroma(0, false);
        e.cbf_luma(0, k == 3);
        if k == 3 {
            // residual_coding of an 8x8 luma TB holding one level 16 at (0,0): last position (0,0) (both prefixes 0,
            // ctxOffset 3), greater1 1 (ctxSet 0, greater1Ctx 1), greater2 1, sign 0, remaining 16 - 3 = 13.
            e.decision(LAST_X + 3, 0);
            e.decision(LAST_Y + 3, 0);
            e.decision(GT1 + 1, 1);
            e.decision(GT2, 1);
            e.bypass(0);
            e.remaining(13, 0);
        }
    }
}

fn all_dc_stream(sao_band: bool, conf_win: Option<[u32; 4]>) -> Vec<u8> {
    let cfg = SpsCfg { sao: sao_band, conf_win, ..Default::default() };
    let mut s = headers(&cfg, &PpsCfg { init_qp: 26, ..Default::default() });
    let mut e = CabacEnc::new(idr_slice_header(sao_band, false, sao_band, false), 0, 26);
    if sao_band {
        // sao(0, 0): no merge candidates; luma band offset (sao_type_idx 1: "10"), offsets 3 0 0 0, sign +, band 16.
        e.decision(SAO_TYPE, 1);
        e.bypass(0);
        e.bypass_tu(3, 7);
        for _ in 0..3 {
            e.bypass_tu(0, 7);
        }
        e.bypass(0);
        e.bypass_bits(16, 5);
    }
    all_dc_ctu(&mut e, false);
    s.extend(nal(19, &e.finish().out));
    s
}

/// CODECSIZE (SR10637): a picture past any limit is refused by it, the count is what is held, and what is given out goes back.
#[test]
fn a_picture_is_held_to_the_budget() {
    let s = all_dc_stream(true, None);
    let host = Budget::for_host_of(64 << 20);
    let of = |b: Budget| {
        let mut d = Decoder::new(b);
        let r = d.decode_annexb(&s).and_then(|()| {
            d.flush();
            d.take_lost().map_or(Ok(()), Err)
        });
        (r.map_err(|e| e.refusal()), d)
    };
    let (r, mut d) = of(host);
    assert_eq!(r, Ok(()));
    let work = d.work_done();
    assert!(work > 64 * 48 * 30 && d.widest_step() > 0 && 3 * d.widest_step() < hevc_core::budget::STEP, "{work}");
    assert_eq!(d.take_frames().len(), 1);
    d.reset();
    let held = d.held_bytes();
    assert!(held < 1000, "{held}: the unit read");
    assert_eq!(of(host.with_output(64 * 48 - 1)).0, Err(Some(Refused::Output)));
    assert_eq!(of(host.with_bytes(64 * 48 * 3)).0, Err(Some(Refused::Bytes)));
    assert_eq!(of(host.with_work(30_000)).0, Err(Some(Refused::Work)));
    assert_eq!(of(host.with_stop(|| true)).0, Err(Some(Refused::Stopped)));
}

// ---- HEVCJOIN (SR10770): what the other hevc_core refused and this one did not ----

/// No level has a picture of 16,384 by 16,384, whatever room there is.
#[test]
fn a_picture_past_every_level_is_refused_by_its_size() {
    let mut d = Decoder::new(Budget::for_host_of(64 << 20));
    assert_eq!(d.decode_annexb(&stream(16_384, 16_384, false, pps(&PpsCfg::default()))), Err(Error::Refused(Refused::Output)));
}

/// One count for the whole film: a player gives each packet its share anew, and pictures of ten bytes end all the same, for good.
#[test]
fn a_film_given_a_budget_a_packet_ends() {
    let bad = stream(8192, 4320, false, pps(&PpsCfg::default()));
    let share = Budget::for_host_of(2 << 30).with_work(16 * hevc_core::picture_work(8192, 4320));
    let units = hevc_core::nal::annexb_units(&bad);
    let mut d = Decoder::new(share);
    let _ = d.decode_annexb(&bad);
    let mut n = 0;
    let end = loop {
        d.set_budget(share);
        let r = d.decode_nal(units[3]);
        if r == Err(Error::Refused(Refused::Work)) {
            break r;
        }
        n += 1;
        assert!(n < 1000, "the film goes on");
    };
    assert_eq!(end, Err(Error::Refused(Refused::Work)));
    d.set_budget(share);
    assert_eq!(d.decode_nal(units[3]), Err(Error::Refused(Refused::Work)), "over is over");
    d.reset();
    assert_eq!(d.decode_nal(units[3]), Err(Error::Refused(Refused::Work)));
}

/// A slice there is no room for ends its picture: the slices after it are nobody's, however much room there is by then.
#[test]
fn a_picture_with_a_slice_refused_for_room_is_dropped() {
    let slice = |segment| {
        let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, segment, ..Default::default() }), 0, 26);
        for k in 0..2 {
            e.split_cu(0, false);
            e.dc_cu(1);
            if k == 0 {
                e.terminate(0);
            }
        }
        nal(1, &e.finish().out)
    };
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, ..Default::default() };
    let first = [vps(false), sps(&cfg), pps(&PpsCfg { init_qp: 26, ..Default::default() }), slice(None)].concat();
    let second = slice(Some((2, 2, None)));
    let host = Budget::for_host_of(64 << 20);
    let mut d = Decoder::new(host);
    d.decode_annexb(&[&first[..], &second].concat()).unwrap();
    d.flush();
    assert_eq!(d.take_frames().len(), 1, "with room it is a picture");
    let mut d = Decoder::new(host);
    d.decode_annexb(&first).unwrap();
    d.set_budget(host.with_bytes(d.held_bytes() + 100));
    assert_eq!(d.decode_annexb(&second), Err(Error::Refused(Refused::Bytes)));
    d.set_budget(host);
    assert!(d.decode_annexb(&second).is_err());
    d.flush();
    assert!(d.take_frames().is_empty());
}

/// The same for a slice there is no room to read; one that begins the next picture leaves the picture before it, which is whole.
#[test]
fn a_picture_with_a_slice_too_long_to_read_is_dropped() {
    let slice = |poc_lsb, segment| {
        let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, poc_lsb, segment, ..Default::default() }), 0, 26);
        for k in 0..2 {
            e.split_cu(0, false);
            e.dc_cu(1);
            if k == 0 {
                e.terminate(0);
            }
        }
        nal(1, &e.finish().out)
    };
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, ..Default::default() };
    let sets = [vps(false), sps(&cfg), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat();
    let (first, second) = (slice(0, None), slice(0, Some((2, 2, None))));
    let long = |s: &[u8]| [s, &[0x55; 1 << 20]].concat();
    let host = Budget::for_host_of(64 << 20);
    for (before, refused, after, shown) in [
        ([&sets[..], &first].concat(), long(&second), &second, 0),
        ([&sets[..], &first, &second].concat(), long(&slice(1, None)), &slice(1, Some((2, 2, None))), 1),
    ] {
        let mut d = Decoder::new(host);
        d.decode_annexb(&before).unwrap();
        d.set_budget(host.with_bytes(d.held_bytes() + (512 << 10)));
        assert_eq!(d.decode_annexb(&refused), Err(Error::Refused(Refused::Bytes)));
        d.set_budget(host);
        assert!(d.decode_annexb(after).is_err());
        d.flush();
        assert_eq!(d.take_frames().len(), shown);
    }
}

/// HEVCJOIN (SR10777): the next picture's first slice is past the call's work. The picture before it is whole, and there is no work left for its
/// filters: it is kept until there is. The slices of the refused one are nobody's.
#[test]
fn a_whole_picture_waits_for_the_work_its_end_costs() {
    let slice = |poc_lsb, segment| {
        let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, poc_lsb, segment, ..Default::default() }), 0, 26);
        for k in 0..2 {
            e.split_cu(0, false);
            e.dc_cu(1);
            if k == 0 {
                e.terminate(0);
            }
        }
        nal(1, &e.finish().out)
    };
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, ..Default::default() };
    let first = [vps(false), sps(&cfg), pps(&PpsCfg { init_qp: 26, ..Default::default() }), slice(0, None), slice(0, Some((2, 2, None)))].concat();
    let both = [&first[..], &slice(1, None), &[0x55; 1 << 20]].concat();
    let host = Budget::for_host_of(64 << 20);
    let mut d = Decoder::new(host);
    d.decode_annexb(&first).unwrap();
    let tight = host.with_work(d.work_done() + 100);
    d.flush();
    let want = d.take_frames();
    assert_eq!(want.len(), 1);
    for ended in [false, true] {
        let mut d = Decoder::new(tight);
        assert_eq!(d.decode_annexb(&both), Err(Error::Refused(Refused::Work)));
        if ended {
            d.end_access_unit();
            assert!(d.take_frames().is_empty() && d.take_lost().is_none());
        }
        d.set_budget(host);
        assert!(d.decode_annexb(&slice(1, Some((2, 2, None)))).is_err());
        d.flush();
        let got = d.take_frames();
        assert_eq!(got.iter().map(|f| (f.poc, &f.planes)).collect::<Vec<_>>(), want.iter().map(|f| (f.poc, &f.planes)).collect::<Vec<_>>());
    }
}

/// HEVCJOIN (SR10781): a flush with a whole picture waiting. Orders 0, 4, 2 are decoded and 2 waits for the work its end costs: it came out after 4,
/// or never with nobody told. With a new budget first all three come, in order; without one it is lost, and the decoder says so.
#[test]
fn a_flush_does_not_put_a_waiting_picture_behind_the_others() {
    let slice = |poc_lsb| {
        let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, poc_lsb, ..Default::default() }), 0, 26);
        e.split_cu(0, false);
        e.dc_cu(1);
        nal(1, &e.finish().out)
    };
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 5, ..Default::default() };
    let x = common::InterSps { max_dec_pic_buffering_minus1: 4, max_num_reorder_pics: 3, ..Default::default() };
    let three = [vps(false), nal(33, &common::sps_rbsp_ext(&cfg, &x)), pps(&PpsCfg { init_qp: 26, ..Default::default() }), slice(0), slice(4), slice(2)].concat();
    let more = [&three[..], &slice(6), &[0x55; 1 << 20]].concat();
    let host = Budget::for_host_of(64 << 20);
    let mut d = Decoder::new(host);
    d.decode_annexb(&three).unwrap();
    let tight = host.with_work(d.work_done() + 100);
    let orders = |d: &mut Decoder| d.take_frames().iter().map(|f| f.poc).collect::<Vec<_>>();
    for (again, want, lost) in [(true, vec![0, 2, 4], None), (false, vec![0, 4], Some(Error::Refused(Refused::Work)))] {
        let mut d = Decoder::new(tight);
        assert_eq!(d.decode_annexb(&more), Err(Error::Refused(Refused::Work)));
        assert!(orders(&mut d).is_empty());
        if again {
            d.set_budget(host);
        }
        d.flush();
        assert_eq!((orders(&mut d), d.take_lost()), (want, lost));
        d.set_budget(host);
        d.flush();
        assert!(orders(&mut d).is_empty(), "nothing comes late");
    }
}

/// A heap that has not the room now, whatever the budget says, is a refusal before a plane is taken: for a picture, and for a lost reference.
#[test]
fn a_heap_that_ran_out_is_a_refusal() {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    /// What the next ask is told; the ones after it find nothing.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    fn free() -> usize {
        NEXT.swap(0, Relaxed)
    }
    let room = Budget::for_host_of(256 << 20).with_live(Live { free, keep: 0, account: None });
    let s = unlike_what_is_held(false);
    let mut d = Decoder::new(room);
    d.set_conceal(true);
    assert_eq!(d.decode_annexb(&s), Err(Error::Refused(Refused::Memory)));
    assert_eq!(d.held_bytes() >> 20, 0);
    // its last picture is begun, and the first of the sixteen it lost is not made
    let units: Vec<&[u8]> = hevc_core::nal::annexb_units(&s);
    let (last, sets) = units.split_last().unwrap();
    let mut d = Decoder::new(room.with_live(Live { free: || usize::MAX, keep: 0, account: None }));
    d.set_conceal(true);
    sets.iter().for_each(|u| d.decode_nal(u).unwrap());
    d.set_budget(room);
    NEXT.store(1 << 30, Relaxed);
    let _ = d.end_access_unit();
    NEXT.store(1 << 30, Relaxed);
    assert_eq!(d.decode_nal(last), Err(Error::Refused(Refused::Memory)));
    assert!(d.take_generated_refs().is_empty());
}

/// A film of 4K's shape, 8 bits, 4:2:0, at a fifteenth of its samples: six pictures kept, four of them waiting. A frame of 8 bits is a byte a sample, and was
/// counted as three: 64 bytes a pixel, 512 MB at 4K, were too few.
#[test]
fn a_film_whose_frames_wait_fits_its_room() {
    let (w, h) = (960, 576);
    let cfg = SpsCfg { width: w, height: h, log2_ctb: 5, ..Default::default() };
    let x = common::InterSps { max_dec_pic_buffering_minus1: 6, max_num_reorder_pics: 4, ..Default::default() };
    let mut d = Decoder::new(Budget::for_host_of(0).with_bytes(64 * w as u64 * h as u64));
    d.decode_annexb(&[vps(false), nal(33, &common::sps_rbsp_ext(&cfg, &x)), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat()).unwrap();
    let mut shown = 0;
    for poc in 0..20u32 {
        let neg = (1..=poc.min(6) as i32).map(|k| (-k, true)).collect();
        let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, poc_lsb: poc, neg, ..Default::default() }), 0, 26);
        for k in 0..(w / 32) * (h / 32) {
            if k > 0 {
                e.terminate(0);
            }
            e.split_cu(0, false);
            e.dc_cu(1);
        }
        d.decode_annexb(&nal(1, &e.finish().out)).unwrap_or_else(|e| panic!("picture {poc}: {e}"));
        shown += d.take_frames().len();
    }
    assert_eq!(shown, 15, "four wait, and one is under decoding");
}

/// HEVCJOIN (SR10871): a broken parameter set between the two slices of a picture. A caller who goes no further has half a picture, and it was stored
/// and shown as a whole one. It is dropped, and said to be lost; a caller who reads on has all of it.
#[test]
fn half_a_picture_with_a_broken_set_behind_it_is_dropped() {
    let slice = |poc_lsb, segment| {
        let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, poc_lsb, segment, ..Default::default() }), 0, 26);
        for k in 0..2 {
            e.split_cu(0, false);
            e.dc_cu(1);
            if k == 0 {
                e.terminate(0);
            }
        }
        nal(1, &e.finish().out)
    };
    let picture = |poc| [slice(poc, None), slice(poc, Some((2, 2, None)))];
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, ..Default::default() };
    let sets = [vps(false), sps(&cfg), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat();
    let ([one, two], next) = (picture(0), picture(1).concat());
    let sample = |b: &[u8]| hevc_core::nal::annexb_units(b).iter().flat_map(|u| [&(u.len() as u32).to_be_bytes()[..], u].concat()).collect::<Vec<u8>>();
    let new = || Decoder::new(Budget::for_host_of(64 << 20));
    let shown = |d: &mut Decoder| {
        d.flush();
        d.take_frames().iter().map(|f| f.poc).collect::<Vec<_>>()
    };
    for kind in [32, 33, 34] {
        let bad = nal(kind, &[0x80]);
        let half = [&sets[..], &one, &bad].concat();
        let all = [&half[..], &two].concat();
        // the call ends there; the next picture is well
        let mut d = new();
        let e = d.decode_annexb(&all).unwrap_err();
        assert_eq!((d.take_lost(), d.decode_annexb(&next)), (None, Ok(())), "{kind}: told once");
        assert_eq!(shown(&mut d), [1], "{kind}");
        // unit by unit, and no more comes: it is lost at its end. A video or sequence set is its end, and is the answer itself
        let mut d = new();
        let mut last = Ok(());
        for u in hevc_core::nal::annexb_units(&half) {
            last = d.decode_nal(u);
        }
        assert_eq!(last, Err(e.clone()));
        assert_eq!(shown(&mut d), [0i32; 0], "{kind}");
        assert_eq!(d.take_lost(), (kind == 34).then(|| e.clone()));
        // the loss is told with the next picture, which is read to its end
        let mut d = new();
        hevc_core::nal::annexb_units(&half).iter().for_each(|u| drop(d.decode_nal(u)));
        assert_eq!(d.decode_annexb(&next), if kind == 34 { Err(e.clone()) } else { Ok(()) });
        assert_eq!(shown(&mut d), [1], "{kind}");
        // a sample is read on: behind a picture set the other slice is there
        let mut d = new();
        assert_eq!(d.decode_sample(&sample(&all)), Err(e.clone()));
        assert_eq!(shown(&mut d).len(), (kind == 34) as usize, "{kind}");
        // a picture that has all its slices is nobody's loss
        let mut d = new();
        assert_eq!(d.decode_annexb(&[&sets[..], &one, &two, &bad, &next].concat()), Err(e));
        assert_eq!(shown(&mut d), [0], "{kind}");
    }
}

/// HEVCJOIN (SR10872): a picture that ends without all its blocks is not one, whatever the cause, and no unit need have failed.
#[test]
fn a_picture_with_a_hole_is_dropped() {
    // `n` of the four blocks from `at` on
    let slice = |poc_lsb, at: u32, n| {
        let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, poc_lsb, segment: (at > 0).then_some((at, 2, None)), ..Default::default() }), 0, 26);
        for k in 0..n {
            e.split_cu(0, false);
            e.dc_cu(1);
            if k + 1 < n {
                e.terminate(0);
            }
        }
        nal(1, &e.finish().out)
    };
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, ..Default::default() };
    let set = || pps(&PpsCfg { init_qp: 26, ..Default::default() });
    let sets = [vps(false), sps(&cfg), set()].concat();
    let host = Budget::for_host_of(64 << 20);
    let hole = Err(Error::Invalid("a picture without all its slices"));
    let shown = |d: &mut Decoder| {
        d.flush();
        d.take_frames().iter().map(|f| f.poc).collect::<Vec<_>>()
    };
    let next = slice(1, 0, 4);
    for (what, units, answer, want) in [
        ("all four", vec![slice(0, 0, 1), slice(0, 1, 1), slice(0, 2, 2), next.clone()], Ok(()), vec![0, 1]),
        ("the middle slice is missing", vec![slice(0, 0, 1), slice(0, 2, 2), next.clone()], hole.clone(), vec![1]),
        ("an address skips a block", vec![slice(0, 0, 2), slice(0, 3, 1), next.clone()], hole.clone(), vec![1]),
        ("the last slice is missing, and a delimiter ends it", vec![slice(0, 0, 2), nal(35, &[0x50]), next.clone()], hole.clone(), vec![1]),
        ("and an end of sequence", vec![slice(0, 0, 2), nal(36, &[]), next.clone()], hole.clone(), vec![1]),
        ("a good video set among its slices", vec![slice(0, 0, 2), vps(false), slice(0, 2, 2)], hole.clone(), vec![]),
        ("a good sequence set", vec![slice(0, 0, 2), sps(&cfg), slice(0, 2, 2)], hole.clone(), vec![]),
        ("a good picture set ends nothing", vec![slice(0, 0, 2), set(), slice(0, 2, 2)], Ok(()), vec![0]),
    ] {
        let mut d = Decoder::new(host);
        assert_eq!(d.decode_annexb(&[&sets[..], &units.concat()].concat()), answer, "{what}");
        assert_eq!((shown(&mut d), d.take_lost()), (want, None), "{what}: told once");
    }
    // half a picture, and the stream, the access unit or the sample ends
    let half = [&sets[..], &slice(0, 0, 2)].concat();
    let mut d = Decoder::new(host);
    assert_eq!(d.decode_annexb(&half), Ok(()));
    assert_eq!((shown(&mut d), d.take_lost().map_or(Ok(()), Err)), (vec![], hole.clone()));
    let mut d = Decoder::new(host);
    assert_eq!(d.decode_annexb(&half), Ok(()));
    d.end_access_unit();
    assert_eq!((d.take_lost().map_or(Ok(()), Err), shown(&mut d)), (hole.clone(), vec![]));
    let sample: Vec<u8> = hevc_core::nal::annexb_units(&half).iter().flat_map(|u| [&(u.len() as u32).to_be_bytes()[..], u].concat()).collect();
    assert_eq!(Decoder::new(host).decode_sample(&sample), hole);
    // a broken unit is the last of its chunk, and the other slice comes in the next one: all of it is there
    let mut d = Decoder::new(host);
    assert!(d.decode_annexb(&[&half[..], &nal(34, &[0x80])].concat()).is_err());
    assert_eq!((d.decode_annexb(&slice(0, 2, 2)), shown(&mut d)), (Ok(()), vec![0]));
    // the next picture's first slice is too long to read: that makes no whole picture of the half before it
    let long = [&slice(1, 0, 4)[..], &[0x55; 1 << 20]].concat();
    let mut d = Decoder::new(host);
    d.decode_annexb(&half).unwrap();
    d.set_budget(host.with_bytes(d.held_bytes() + (512 << 10)));
    assert_eq!(d.decode_annexb(&long), Err(Error::Refused(Refused::Bytes)));
    d.set_budget(host);
    assert_eq!(shown(&mut d), [0i32; 0]);
    // the first picture is lost, and after it the work runs out: the caller hears of the work
    let two = [&half[..], &slice(1, 0, 4)].concat();
    let mut d = Decoder::new(host);
    assert_eq!(d.decode_annexb(&two), hole);
    d.set_budget(host.with_work(d.work_done() + 100));
    d.reset();
    assert_eq!(d.decode_annexb(&[&two[..], &long].concat()), Err(Error::Refused(Refused::Work)));
}

/// A picture that refers to one that was dropped gets what a missing reference gets: it is made, and said to be.
/// H41 (SR10874), the other seat's streams: a slice that is not the first of its picture is taken only into the picture it is of.
#[test]
fn a_slice_of_another_picture_is_not_joined() {
    // `n` of the four 16x16 blocks from `at` on, every luma sample `v`
    let slice = |ty: u8, poc_lsb: u32, at: u32, n: usize, v: u16| {
        let c = common::SliceCfg { nal_type: ty, slice_type: 2, poc_lsb, deblocking_disabled: true, segment: (at > 0).then_some((at, 2, None)), ..Default::default() };
        let mut e = CabacEnc::new(common::slice_header(&c), 0, 26);
        for k in 0..n {
            e.split_cu(0, false);
            e.pcm_samples_fmt(4, 8, 8, &[v; 256], &[90; 64], &[90; 64], (2, 2));
            if k + 1 < n {
                e.terminate(0);
            }
        }
        nal(ty, &e.finish().out)
    };
    let temporal = |mut u: Vec<u8>| {
        let at = u.windows(3).position(|w| w == [0, 0, 1]).unwrap() + 4;
        u[at] += 1; // nuh_temporal_id_plus1
        u
    };
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    let sets = [vps(false), sps(&cfg), pps(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() })].concat();
    let kind = Err(Error::Invalid("slice segments of one picture differ in NAL unit type or TemporalId"));
    let other = Err(Error::Invalid("a slice segment of another picture"));
    let grow = Err(Error::Invalid("slice segment address does not grow"));
    let first = || slice(1, 0, 0, 2, 200);
    type Shown = Vec<(i32, [u8; 4])>;
    let cases: Vec<(&str, Vec<Vec<u8>>, Result<(), Error>, Shown)> = vec![
        ("two whole pictures", vec![first(), slice(1, 0, 2, 2, 200), slice(1, 1, 0, 2, 50), slice(1, 1, 2, 2, 50)], Ok(()), vec![(0, [200; 4]), (1, [50; 4])]),
        ("the first half of 0, the second half of 1", vec![first(), slice(1, 1, 2, 2, 50)], other.clone(), vec![]),
        ("a trailing picture's half and an IDR's", vec![first(), slice(19, 0, 2, 2, 50)], kind.clone(), vec![]),
        ("an IDR's half and a trailing picture's", vec![slice(19, 0, 0, 2, 200), slice(1, 0, 2, 2, 50)], kind.clone(), vec![]),
        ("halves of two sublayers", vec![first(), temporal(slice(1, 0, 2, 2, 50))], kind.clone(), vec![]),
        ("a slice over blocks already written", vec![first(), slice(1, 0, 1, 3, 50)], grow.clone(), vec![]),
        ("all blocks written, then three again", vec![slice(1, 0, 0, 4, 200), slice(1, 0, 1, 3, 50)], grow.clone(), vec![]),
        ("the third block, then the second", vec![slice(1, 0, 0, 1, 200), slice(1, 0, 2, 2, 200), slice(1, 0, 1, 1, 50)], grow.clone(), vec![]),
        // nothing in their slices tells these apart: `CurPic::takes` says so
        ("two IDR pictures in one packet", vec![slice(19, 0, 0, 2, 200), slice(19, 0, 2, 2, 50)], Ok(()), vec![(0, [200, 200, 50, 50])]),
    ];
    let host = Budget::for_host_of(64 << 20);
    for (what, units, answer, want) in cases {
        for sample in [false, true] {
            let mut d = Decoder::new(host);
            d.decode_annexb(&sets).unwrap();
            let bytes = units.concat();
            let got = if sample {
                let s: Vec<u8> = hevc_core::nal::annexb_units(&bytes).iter().flat_map(|u| [&(u.len() as u32).to_be_bytes()[..], u].concat()).collect();
                d.decode_sample(&s)
            } else {
                d.decode_annexb(&bytes)
            };
            d.flush();
            let shown: Shown = d.take_frames().iter().map(|f| (f.poc, [0, 16, 512, 528].map(|i| f.planes[0][i]))).collect();
            assert_eq!((got, d.take_lost(), shown), (answer.clone(), None, want.clone()), "{what}, sample {sample}: told once");
        }
    }
    // the picture behind the refused slice is whole and shown
    let mut d = Decoder::new(host);
    d.decode_annexb(&[&sets[..], &first()].concat()).unwrap();
    assert_eq!(d.decode_annexb(&slice(1, 1, 2, 2, 50)), other);
    assert_eq!(d.decode_annexb(&slice(1, 2, 0, 4, 70)), Ok(()));
    d.flush();
    assert_eq!(d.take_frames().iter().map(|f| f.poc).collect::<Vec<_>>(), [2]);
    // an access unit's end parts two IDR pictures
    let mut d = Decoder::new(host);
    d.decode_annexb(&[&sets[..], &slice(19, 0, 0, 2, 200)].concat()).unwrap();
    d.end_access_unit();
    assert!(d.take_lost().is_some() && d.decode_annexb(&slice(19, 0, 2, 2, 50)).is_err());
    d.flush();
    assert!(d.take_frames().is_empty());
}

#[test]
fn a_picture_that_needs_a_dropped_one_is_lost() {
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, ..Default::default() };
    let sets = [vps(false), sps(&cfg), pps(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() })].concat();
    let p = common::picture(&common::p_slice(1, vec![(-1, true)]), common::skip_picture);
    for (blocks, shown) in [(4, vec![0, 1]), (3, vec![])] {
        let mut e = CabacEnc::new(common::slice_header(&common::SliceCfg { nal_type: 1, slice_type: 2, deblocking_disabled: true, ..Default::default() }), 0, 26);
        for k in 0..blocks {
            e.split_cu(0, false);
            e.dc_cu(1);
            if k + 1 < blocks {
                e.terminate(0);
            }
        }
        let mut d = Decoder::new(Budget::for_host_of(64 << 20));
        assert_eq!(d.decode_annexb(&[&sets[..], &nal(1, &e.finish().out), &p].concat()).is_ok(), blocks == 4);
        d.flush();
        assert_eq!(d.take_frames().iter().map(|f| f.poc).collect::<Vec<_>>(), shown);
        assert!(d.take_generated_refs().is_empty(), "none is made up for a lost one");
    }
}
