// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10875: a film with a lost picture goes on. The lost one and what needs it are not shown, everything else is, with its own samples.

mod common;
use common::{CabacEnc, InterSps, PpsCfg, PpsInter, SliceCfg, SpsCfg, nal, picture, pps, pps_rbsp_ext, slice_header, sps_rbsp_ext, vps};
use hevc_core::{Budget, Decoder, Error, Frame};

/// `n` of the four 16x16 blocks of an intra picture, every luma sample `v`.
fn intra(ty: u8, poc: u32, v: u8, n: usize) -> Vec<u8> {
    let c = SliceCfg { nal_type: ty, slice_type: 2, poc_lsb: poc, deblocking_disabled: true, ..Default::default() };
    blocks(&c, v, n)
}

fn blocks(c: &SliceCfg, v: u8, n: usize) -> Vec<u8> {
    let mut e = CabacEnc::new(slice_header(c), 0, 26);
    for k in 0..n {
        e.split_cu(0, false);
        e.pcm_samples_fmt(4, 8, 8, &[v as u16; 256], &[90; 64], &[90; 64], (2, 2));
        if k + 1 < n {
            e.terminate(0);
        }
    }
    nal(c.nal_type, &e.finish().out)
}

/// A CRA picture at `poc` that keeps the picture `kept` before it for its leading ones.
fn cra(poc: u32, v: u8, kept: i32) -> Vec<u8> {
    let c = SliceCfg { nal_type: 21, slice_type: 2, poc_lsb: poc, neg: vec![(kept, false)], deblocking_disabled: true, ..Default::default() };
    blocks(&c, v, 4)
}

/// `n` skipped blocks: a copy of the first reference.
fn inter(ty: u8, poc: u32, neg: &[i32], pos: &[i32], n: usize) -> Vec<u8> {
    let set = |s: &[i32]| s.iter().map(|&d| (d, true)).collect();
    let c = SliceCfg { nal_type: ty, slice_type: if pos.is_empty() { 1 } else { 0 }, poc_lsb: poc, neg: set(neg), pos: set(pos), five_minus_max_num_merge_cand: 4, deblocking_disabled: true, ..Default::default() };
    picture(&c, |mut e| {
        for (k, inc) in [0usize, 1, 1, 2].into_iter().take(n).enumerate() {
            e.split_cu(0, false);
            e.cu_skip(inc, true);
            if k + 1 < n {
                e.terminate(0);
            }
        }
        e.finish().out
    })
}

fn sets(reorder: u32) -> Vec<u8> {
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    [vps(false), nal(33, &sps_rbsp_ext(&cfg, &InterSps { max_dec_pic_buffering_minus1: 4, max_num_reorder_pics: reorder, ..Default::default() })), pps(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() })].concat()
}

fn sample(annexb: &[u8]) -> Vec<u8> {
    hevc_core::nal::annexb_units(annexb).iter().flat_map(|u| [&(u.len() as u32).to_be_bytes()[..], u].concat()).collect()
}

fn decoder(reorder: u32) -> Decoder {
    let mut d = Decoder::new(Budget::for_host_of(64 << 20));
    d.decode_annexb(&sets(reorder)).unwrap();
    d
}

/// The film, a picture a sample: what is shown (the picture's place in the film as given, its luma) and which calls failed.
fn play(d: &mut Decoder, film: &[(i64, Vec<u8>)]) -> (Vec<(i64, u8)>, Vec<i64>) {
    let (mut shown, mut failed) = (Vec::new(), Vec::new());
    let mut take = |d: &mut Decoder| shown.extend(d.take_frames().iter().map(|f| (f.tag, if f.planes[0].iter().all(|&v| v == f.planes[0][0]) { f.planes[0][0] } else { 0 })));
    for (tag, data) in film {
        d.set_tag(*tag);
        if d.decode_sample(&sample(data)).is_err() {
            failed.push(*tag);
        }
        take(d);
    }
    d.flush();
    take(d);
    (shown, failed)
}

/// Groups of an IDR and nine pictures, each a copy of the one before it.
fn film(groups: i64) -> Vec<(i64, Vec<u8>)> {
    (0..groups * 10).map(|k| (k, if k % 10 == 0 { intra(19, 0, 50 + k as u8, 4) } else { inter(1, k as u32 % 10, &[-1], &[], 4) })).collect()
}

fn whole(places: impl Iterator<Item = i64>) -> Vec<(i64, u8)> {
    places.map(|k| (k, 50 + (k / 10 * 10) as u8)).collect()
}

#[test]
fn a_torn_picture_costs_its_run_and_no_more() {
    let torn = |k: i64| if k % 10 == 0 { intra(19, 0, 9, 2) } else { inter(1, k as u32 % 10, &[-1], &[], 2) };
    // (what, the torn picture, the lost ones)
    for (what, at, lost) in [("mid-group", 13, 13..20), ("an IDR", 10, 10..20), ("the first of all", 0, 0..10), ("the last of a group", 19, 19..20), ("the last of all", 29, 29..30)] {
        let mut f = film(3);
        f[at as usize].1 = torn(at);
        let mut d = decoder(0);
        let (shown, failed) = play(&mut d, &f);
        assert_eq!(shown, whole((0..30).filter(|k| !lost.contains(k))), "{what}");
        assert_eq!(failed, lost.clone().collect::<Vec<_>>(), "{what}: every lost picture's call says so");
        assert_eq!(d.lost_pictures(), lost.count() as u64, "{what}");
    }
    // an IDR whose header cannot be read, and a sample whose lengths are wrong where one was: no picture before it stands for it
    for bad in [nal(19, &[0x80]), vec![]] {
        let mut f = film(3);
        f[10].1 = bad.clone();
        let mut d = decoder(0);
        let shown = if bad.is_empty() {
            let mut shown = play(&mut d, &f[..10]).0;
            assert!(d.decode_sample(&[0, 0, 0, 9, 1]).is_err());
            shown.extend(play(&mut d, &f[11..]).0);
            shown
        } else {
            play(&mut d, &f).0
        };
        assert_eq!(shown, whole((0..10).chain(20..30)));
        assert_eq!(d.lost_pictures(), 10);
    }
}

/// Pictures decoded 0 4 2 1 3 8 6 5 7: what needs none of the lost ones is shown, and what was good before the gap is not held back by it.
#[test]
fn only_what_needs_a_lost_picture_is_lost() {
    let group = |torn: i64| {
        let n = |k| if k == torn { 2 } else { 4 };
        vec![
            (0, intra(19, 0, 50, n(0))),
            (4, inter(1, 4, &[-4], &[], n(4))),
            (2, inter(1, 2, &[-2], &[2], n(2))),
            (1, inter(1, 1, &[-1], &[1, 3], n(1))),
            (3, inter(1, 3, &[-1], &[1], n(3))),
            (8, inter(1, 8, &[-4], &[], n(8))),
            (6, inter(1, 6, &[-2], &[2], n(6))),
            (5, inter(1, 5, &[-1], &[1, 3], n(5))),
            (7, inter(1, 7, &[-1], &[1], n(7))),
        ]
    };
    for (torn, want) in [(9, vec![0, 1, 2, 3, 4, 5, 6, 7, 8]), (1, vec![0, 2, 3, 4, 5, 6, 7, 8]), (2, vec![0, 4, 8, 6, 5, 7]), (8, vec![0, 1, 2, 3, 4]), (4, vec![0])] {
        let mut want: Vec<i64> = want;
        want.sort();
        let mut d = decoder(2);
        let (shown, _) = play(&mut d, &group(torn));
        // 1 and 3 need 2
        assert_eq!(shown.iter().map(|s| s.0).collect::<Vec<_>>(), want, "torn {torn}");
        assert!(shown.iter().all(|s| s.1 == 50), "torn {torn}: {shown:?}");
    }
    // 4 waits for its turn; the gap behind it lets it out as the pictures of the gap would have
    let mut d = decoder(2);
    let mut f = group(8);
    f.truncate(5);
    f.extend((8..12).map(|k| (k, inter(1, k as u32, &[-1], &[], 2))));
    for (tag, data) in &f {
        d.set_tag(*tag);
        let _ = d.decode_sample(&sample(data));
    }
    assert_eq!(d.take_frames().iter().map(|f| f.tag).collect::<Vec<_>>(), [0, 1, 2, 3, 4], "before any flush");
}

/// A CRA picture ends the gap: its leading pictures that need the lost one are lost, those that need only it are shown (the standard's RADL).
#[test]
fn a_cra_ends_the_gap() {
    let film = |torn: usize| {
        vec![
            (0, intra(19, 0, 50, 4)),
            (1, inter(1, 1, &[-1], &[], torn)),
            (4, cra(4, 70, -3)),
            (2, inter(8, 2, &[-1], &[2], 4)),
            (3, inter(6, 3, &[], &[1], 4)),
            (5, inter(1, 5, &[-1], &[], 4)),
        ]
    };
    assert_eq!(play(&mut decoder(2), &film(4)).0, [(0, 50), (1, 50), (2, 60), (3, 70), (4, 70), (5, 70)]); // 2 is the mean of 1 and 4
    let mut d = decoder(2);
    assert_eq!(play(&mut d, &film(2)), (vec![(0, 50), (3, 70), (4, 70), (5, 70)], vec![1, 2]));
    assert_eq!(d.lost_pictures(), 2);
}

/// An IDR picture 700 or 5,000 on: one loss, whatever it is, costs the pictures up to there, and no more is held than in the sound film.
#[test]
fn a_loss_ends_at_the_next_entry_however_far_it_is() {
    for every in [700u32, 5000] {
        let n = every + 10;
        let film: Vec<_> = (0..n).map(|k| (k as i64, if k % every == 0 { intra(19, 0, 50, 4) } else { inter(1, k % every % 256, &[-1], &[], 4) })).collect();
        let most = |d: &mut Decoder, f: &[(i64, Vec<u8>)]| {
            let (mut held, mut shown) = (0, Vec::new());
            for x in f.chunks(1) {
                shown.extend(play(d, x).0);
                held = held.max(d.held_bytes());
            }
            (held, shown)
        };
        let whole = |r: std::ops::Range<u32>| r.map(|k| (k as i64, 50)).collect::<Vec<_>>();
        let mut d = decoder(0);
        let (held, shown) = most(&mut d, &film);
        assert_eq!((shown, d.lost_pictures()), (whole(0..n), 0));
        for way in 0..3 {
            let mut f = film.clone();
            match way {
                0 => drop(f.remove(6)),
                1 => f[6].1 = nal(1, &[0x80]),
                _ => f[6].1 = inter(1, 6, &[-1], &[], 2),
            }
            let mut d = decoder(0);
            let (h, shown) = most(&mut d, &f);
            assert_eq!(shown, [whole(0..6), whole(every..n)].concat(), "an IDR every {every}, way {way}");
            assert_eq!(d.lost_pictures(), (every - 6 - u32::from(way == 0)) as u64, "an IDR every {every}, way {way}");
            assert!(h <= held, "an IDR every {every}, way {way}: {h} held, {held} in the sound film");
        }
    }
}

/// Every picture torn, 5,000 of them: nothing is shown, all are counted, and nothing is kept. A good IDR behind them is still shown.
#[test]
fn a_film_torn_all_through_holds_no_more_and_more() {
    let mut d = decoder(0);
    let mut held = 0;
    for k in 0..5000u64 {
        let data = if k % 10 == 0 { intra(19, 0, 9, 2) } else { inter(1, k as u32 % 10, &[-1], &[], 2) };
        assert!(d.decode_sample(&sample(&data)).is_err());
        assert!(d.take_frames().is_empty());
        if k == 20 {
            held = d.held_bytes();
        }
    }
    assert_eq!(d.lost_pictures(), 5000);
    assert_eq!(d.held_bytes(), held);
    assert_eq!(d.decode_sample(&sample(&intra(19, 0, 80, 4))), Ok(()));
    assert_eq!(d.take_frames().len(), 1);
}

/// A P picture whose block `at` is made anew, the others copies of the picture before it.
fn part(poc: u32, v: u8, at: usize) -> Vec<u8> {
    let c = SliceCfg { nal_type: 1, slice_type: 1, poc_lsb: poc, neg: vec![(-1, true)], five_minus_max_num_merge_cand: 4, deblocking_disabled: true, ..Default::default() };
    picture(&c, |mut e| {
        for k in 0..4 {
            e.split_cu(0, false);
            // cu_skip_flag's context counts the skipped neighbours to the left and above
            let inc = [0, (at != 0) as usize, (at != 0) as usize, (at != 1) as usize + (at != 2) as usize][k];
            e.cu_skip(inc, k != at);
            if k == at {
                e.pred_mode_intra();
                e.pcm_samples_fmt(4, 8, 8, &[v as u16; 256], &[90; 64], &[90; 64], (2, 2));
            }
            if k < 3 {
                e.terminate(0);
            }
        }
        e.finish().out
    })
}

/// The recovery point message (D.2.8) that names the picture `count` further on in output order, with exact_match_flag.
fn recovery(count: u32) -> Vec<u8> {
    let mut b = common::BitWriter::default();
    b.se(count as i32);
    b.u(0b10, 2); // exact_match_flag, broken_link_flag
    b.trailing();
    let p = b.out;
    nal(39, &[&[6, p.len() as u8][..], &p, &[0x80]].concat())
}

/// One IDR picture, and no other entry one. A recovery point at every `period`th names the `count`th behind it; each picture makes a quarter anew.
fn refreshes(total: u32, period: u32, count: u32) -> Vec<(i64, Vec<u8>)> {
    let one = |k: u32| match k {
        0 => intra(19, 0, 50, 4),
        k if k % period == 0 => [recovery(count), part(k % 256, 50, k as usize % 4)].concat(),
        k => part(k % 256, 50, k as usize % 4),
    };
    (0..total).map(|k| (k as i64, one(k))).collect()
}

/// D.3.8: a film without a second IRAP picture comes back after a loss at the picture its next recovery point names, may begin at such a point, and may be
/// sought to one; refreshes may overlap, and the next point may be far.
#[test]
fn a_recovery_point_brings_a_film_back() {
    let whole = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
    for (period, count, total) in [(16u32, 4u32, 64i64), (16, 12, 100), (8, 20, 100), (800, 100, 1000)] {
        let f = refreshes(total as u32, period, count);
        let (point, named) = (period as usize, (period + count) as i64);
        let mut d = decoder(0);
        assert_eq!((play(&mut d, &f), d.lost_pictures(), d.lead_in_pictures()), ((whole(0..total), vec![]), 0, 0));
        for sought in [false, true] {
            let mut d = decoder(0);
            if sought {
                play(&mut d, &f[..5]);
                d.reset();
            }
            assert_eq!(play(&mut d, &f[point..]), (whole(named..total), vec![]), "a point every {period}, {count} on, sought {sought}");
            assert_eq!((d.lost_pictures(), d.lead_in_pictures()), (0, count as u64), "a point every {period}, {count} on, sought {sought}");
        }
        for way in 0..3 {
            let mut g = f.clone();
            match way {
                0 => drop(g.remove(6)),
                1 => g[6].1 = nal(1, &[0x80]),
                _ => g[6].1 = inter(1, 6, &[-1], &[], 2),
            }
            let mut d = decoder(0);
            let (shown, failed) = play(&mut d, &g);
            assert_eq!(shown, [whole(0..6), whole(named..total)].concat(), "a point every {period}, {count} on, way {way}");
            assert_eq!((failed.len() as u64, d.lost_pictures()), (named as u64 - 6 - u64::from(way == 0), failed.len() as u64), "a point every {period}, {count} on, way {way}");
        }
    }
}

/// A picture lost inside a refresh is not mended by it, and one behind it is lost as ever; the next point mends both. One lost right before a point
/// ends the refresh that began before it, and not the point's own.
#[test]
fn a_loss_inside_a_refresh_waits_for_the_next() {
    let whole = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
    for (period, count, gone, back) in [(16u32, 6u32, 18usize, 38i64), (16, 6, 24, 38), (16, 6, 16, 38), (16, 6, 15, 22), (8, 12, 15, 28), (8, 12, 17, 36)] {
        for way in 0..2 {
            let mut f = refreshes(100, period, count);
            if way == 0 {
                f.remove(gone);
            } else {
                f[gone].1 = nal(1, &[0x80]);
            }
            let mut d = decoder(0);
            let shown = play(&mut d, &f).0;
            assert_eq!(shown, [whole(0..gone as i64), whole(back..100)].concat(), "a point every {period}, {count} on, {gone} gone, way {way}");
        }
    }
}

/// What is not there where a film is entered at a recovery point is mid-level grey (D.3.8, NOTE 3): a stream may say that a picture is right by then but
/// for a rest.
#[test]
fn what_is_not_there_at_a_films_entry_is_grey() {
    let f = [[recovery(2), part(8, 50, 0)].concat(), part(9, 50, 1), part(10, 50, 2)];
    let mut d = decoder(0);
    f.iter().for_each(|s| assert_eq!(d.decode_sample(&sample(s)), Ok(())));
    let shown = d.take_frames();
    assert_eq!((shown.len(), d.lead_in_pictures()), (1, 2));
    assert_eq!([(0, 0), (16, 0), (0, 16), (16, 16)].map(|(x, y): (usize, usize)| shown[0].planes[0][y * 32 + x]), [50, 50, 50, 128]);
}

/// A picture none of whose blocks takes what is lost is right, whatever its reference picture set names: one made of intra blocks brings a film back, and
/// begins one, though it is no IRAP picture and no message says so.
#[test]
fn an_intra_picture_that_is_no_entry_one_begins_a_film() {
    let own = |k: u32| blocks(&SliceCfg { nal_type: 1, slice_type: 2, poc_lsb: k % 256, neg: vec![(-1, true)], deblocking_disabled: true, ..Default::default() }, 50, 4);
    let film: Vec<_> = (0..1000u32).map(|k| (k as i64, if k == 0 { intra(19, 0, 50, 4) } else if k % 16 == 0 { own(k) } else { inter(1, k % 256, &[-1], &[], 4) })).collect();
    let whole = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
    for (from, first) in [(16, 16), (160, 160), (20, 32)] {
        for sought in [false, true] {
            let mut d = decoder(0);
            if sought {
                play(&mut d, &film[..5]);
                d.reset();
            }
            assert_eq!((play(&mut d, &film[from..]).0, d.lost_pictures()), (whole(first..1000), first as u64 - from as u64), "from {from}, sought {sought}");
        }
    }
    let mut f = film.clone();
    f[20].1 = nal(1, &[0x80]);
    let mut d = decoder(0);
    assert_eq!((play(&mut d, &f).0, d.lost_pictures()), ([whole(0..20), whole(32..1000)].concat(), 12));
}

/// Pictures shown before the one a film begins at, which need one from before it, are lost to nobody; nor are those behind a point's named one in
/// decoding order that are shown before it: they are the lead-in's.
#[test]
fn pictures_shown_before_the_entry_are_not_lost() {
    let own = |k: u32| blocks(&SliceCfg { nal_type: 1, slice_type: 2, poc_lsb: k, neg: vec![(-4, true)], deblocking_disabled: true, ..Default::default() }, 50, 4);
    // coded 8 6 7 12 10 11
    let f = [(8, own(8)), (6, inter(1, 6, &[-2], &[2], 4)), (7, inter(1, 7, &[-1], &[1], 4)), (12, inter(1, 12, &[-4], &[], 4)), (10, inter(1, 10, &[-2], &[2], 4)), (11, inter(1, 11, &[-1], &[1], 4))];
    let mut d = decoder(2);
    let (mut shown, failed) = play(&mut d, &f);
    d.flush();
    shown.extend(d.take_frames().iter().map(|f| (f.tag, f.planes[0][0])));
    assert_eq!((shown, failed.len(), d.lost_pictures(), d.lead_in_pictures()), (vec![(8, 50), (10, 50), (11, 50), (12, 50)], 0, 0, 0));
    // coded 4 (a point that names 8) 5 9 7 10
    let f = [(4, [recovery(4), part(4, 50, 0)].concat()), (5, part(5, 50, 1)), (9, inter(1, 9, &[-4], &[], 4)), (7, inter(1, 7, &[-2], &[2], 4)), (10, inter(1, 10, &[-1], &[], 4))];
    let mut d = decoder(1);
    let (mut shown, failed) = play(&mut d, &f);
    d.flush();
    shown.extend(d.take_frames().iter().map(|f| (f.tag, 0)));
    assert_eq!((shown.iter().map(|s| s.0).collect::<Vec<_>>(), failed.len(), d.lost_pictures(), d.lead_in_pictures()), (vec![9, 10], 0, 0, 3));
}

/// SR10879: a reference that is not there is a lost one, though nothing was seen to go: the film begins behind its first picture, or a sample is not in
/// the file. It is made up only where the caller asks for that.
#[test]
fn a_reference_that_is_not_there_is_a_lost_one() {
    let mut d = decoder(0);
    assert!(d.decode_sample(&sample(&inter(1, 1, &[-1], &[], 4))).is_err());
    assert_eq!((d.take_frames().len(), d.take_generated_refs(), d.lost_pictures()), (0, vec![], 1));
    let mut f = film(3);
    f.remove(13);
    let mut d = decoder(0);
    assert_eq!(play(&mut d, &f), (whole((0..13).chain(20..30)), (14..20).collect()));
    assert_eq!(d.lost_pictures(), 6);
    let mut d = decoder(0);
    d.set_conceal(true);
    assert_eq!(d.decode_sample(&sample(&inter(1, 1, &[-1], &[], 4))), Ok::<(), Error>(()));
    assert_eq!((d.take_generated_refs(), d.lost_pictures()), (vec![0], 0));
}

/// The unit `u` under another type.
fn type_of(mut u: Vec<u8>, ty: u8) -> Vec<u8> {
    let at = u.windows(3).position(|w| w == [0, 0, 1]).unwrap() + 3;
    u[at] = ty << 1;
    u
}

/// The film through one of the two roads into the decoder, the sample at `at` being `odd` (its form with lengths, and with start codes): which calls
/// failed, what was shown, and how many pictures were lost.
fn over(odd: &(&str, Vec<u8>, Vec<u8>), at: i64, by_length: bool) -> (Vec<i64>, Vec<(i64, u8)>, u64) {
    let mut d = decoder(0);
    d.end_access_unit(); // the parameter sets
    d.reset();
    let (before, mut failed, mut shown) = (d.lost_pictures(), Vec::new(), Vec::new());
    for (tag, data) in &film(3) {
        d.set_tag(*tag);
        let r = if by_length {
            d.decode_sample(&if *tag == at { odd.1.clone() } else { sample(data) })
        } else {
            let r = d.decode_annexb(if *tag == at { &odd.2 } else { data });
            d.end_access_unit();
            r.and(d.take_lost().map_or(Ok(()), Err))
        };
        if r.is_err() {
            failed.push(*tag);
        }
        shown.extend(d.take_frames().iter().map(|f| (f.tag, f.planes[0][0])));
    }
    (failed, shown, d.lost_pictures() - before)
}

/// SR10879: a sample that has bytes, no slice, and anything in it that is not a well-formed unit of another kind, is a lost picture, on both roads into
/// the decoder. Nothing before it is a reference behind it, for it may have been an IDR picture.
#[test]
fn a_sample_without_a_picture_is_a_lost_one() {
    let two = |a: &[u8], b: &[u8]| [a, b].concat();
    let slice = || inter(1, 3, &[-1], &[], 4);
    let garbage: Vec<u8> = (0..300u32).map(|k| (k * 167 + 91) as u8 | 1).collect();
    let mut wrong = nal(39, &[0x80]);
    wrong[4] |= 0x80; // forbidden_zero_bit
    let bad: Vec<(&str, Vec<u8>, Vec<u8>)> = vec![
        ("zeros", vec![0; 512], vec![0; 512]),
        ("zeros, not a whole number of lengths", vec![0; 511], vec![0; 511]),
        ("garbage", garbage.clone(), garbage.clone()),
        ("garbage as one unit", two(&300u32.to_be_bytes(), &two(&[0x80], &garbage[1..])), two(&[0, 0, 1, 0x80], &garbage[1..])),
        ("a slice under a reserved type", sample(&type_of(slice(), 12)), type_of(slice(), 12)),
        ("a unit of a type reserved for entry pictures", sample(&nal(22, &[0x80])), nal(22, &[0x80])),
        ("a unit of one byte", vec![0, 0, 0, 1, 0x4e], vec![0, 0, 1, 0x4e]),
        ("forbidden_zero_bit", sample(&wrong), wrong.clone()),
        ("parameter sets and a slice whose header fails", two(&sample(&sets(0)), &sample(&nal(1, &[0xff; 2]))), two(&sets(0), &nal(1, &[0xff; 2]))),
        ("a parameter set that fails", sample(&nal(33, &[0xff; 2])), nal(33, &[0xff; 2])),
        ("parameter sets, then zeros where the picture was", two(&sample(&sets(0)), &[0; 512]), two(&sets(0), &nal(31, &[0x80]))),
        ("garbage before a supplement", two(&sample(&nal(31, &[0x80])), &sample(&nal(39, &[0x80]))), two(&[7; 40], &nal(39, &[0x80]))),
    ];
    for b in &bad {
        for at in [0, 10, 13, 29] {
            let end = at / 10 * 10 + 10;
            for by_length in [true, false] {
                assert_eq!(over(b, at, by_length), ((at..end).collect(), whole((0..at).chain(end..30)), (end - at) as u64), "{} at {at}, by length {by_length}", b.0);
            }
        }
    }
}

/// SR10967: a sample of nothing but well-formed units that are no picture's, or of no bytes at all, is no loss: it shows nothing and says nothing, and
/// the next picture still finds its reference. Where a picture is truly missing there, what needs it says so.
#[test]
fn a_sample_that_is_rightly_no_picture_costs_nothing() {
    let units = |u: &[Vec<u8>]| (sample(&u.concat()), u.concat());
    let sei = |ty| nal(ty, &[0x80]);
    let other_layer = |mut u: Vec<u8>| {
        u[5] |= 1 << 3;
        u
    };
    let good = [
        ("nothing", (vec![], vec![])),
        ("parameter sets", units(&[sets(0)])),
        ("a supplement", units(&[sei(39)])),
        ("a supplement of the picture before", units(&[sei(40)])),
        ("a delimiter", units(&[nal(35, &[0x50])])),
        ("filler", units(&[nal(38, &[0xff, 0xff, 0x80])])),
        ("all of them", units(&[nal(35, &[0x50]), sets(0), sei(39), nal(38, &[0xff, 0x80]), sei(40)])),
        ("a supplement of another layer", units(&[other_layer(sei(39))])),
        ("a slice of another layer", units(&[other_layer(inter(1, 3, &[-1], &[], 4))])),
        ("a reserved type of another layer", units(&[other_layer(sei(12))])),
        ("a type reserved among those of no slice", units(&[sei(41)])),
        ("a type left to others", units(&[sei(62), sei(63)])),
    ];
    for (what, (lengths, codes)) in good {
        for by_length in [true, false] {
            // a sample of its own between pictures, for the film's own ones have none to spare
            let mut d = decoder(0);
            d.end_access_unit();
            let mut shown = Vec::new();
            let mut feed = |d: &mut Decoder, lengths: &[u8], codes: &[u8]| {
                let r = if by_length {
                    d.decode_sample(lengths)
                } else {
                    let r = d.decode_annexb(codes);
                    d.end_access_unit();
                    r.and(d.take_lost().map_or(Ok(()), Err))
                };
                shown.extend(d.take_frames().iter().map(|f| (f.tag, f.planes[0][0])));
                r
            };
            for (tag, data) in &film(3) {
                d.set_tag(-1);
                assert_eq!(feed(&mut d, &lengths, &codes), Ok(()), "{what} before {tag}, by length {by_length}");
                d.set_tag(*tag);
                assert_eq!(feed(&mut d, &sample(data), data), Ok(()), "{tag} behind {what}, by length {by_length}");
            }
            assert_eq!((shown, d.lost_pictures()), (whole(0..30), 0), "{what}, by length {by_length}");
            // in the place of picture 13: it is missing, and 14 to 19 with it
            assert_eq!(over(&(what, lengths.clone(), codes.clone()), 13, by_length), ((14..20).collect(), whole((0..13).chain(20..30)), 6), "{what} for 13");
        }
    }
    // an end of the sequence: what comes behind it begins anew
    let mut d = decoder(0);
    let f = [intra(19, 0, 50, 4), nal(36, &[]), intra(19, 0, 70, 4), nal(37, &[])];
    f.iter().for_each(|s| assert_eq!(d.decode_sample(&sample(s)), Ok(())));
    assert_eq!((d.take_frames().len(), d.lost_pictures()), (2, 0));
    // and many such samples
    for _ in 0..609 {
        assert_eq!(d.decode_sample(&[]), Ok(()));
    }
    assert_eq!(d.lost_pictures(), 0);
}

/// One sample and whether the file marks it, by either road.
fn marked(d: &mut Decoder, by_length: bool, key: bool, data: &(Vec<u8>, Vec<u8>)) -> Result<(), Error> {
    d.set_key(key);
    if by_length {
        d.decode_sample(&data.0)
    } else {
        let r = d.decode_annexb(&data.1);
        d.end_access_unit();
        r.and(d.take_lost().map_or(Ok(()), Err))
    }
}

/// SR10967: an entry picture that is not in its sample. Its group's other picture finds the entry before under its own reference's count, 0, and was
/// shown over it: the file's mark says that there was one.
#[test]
fn a_marked_sample_without_a_picture_lets_go_of_the_old_ones() {
    let both = |u: Vec<u8>| (sample(&u), u);
    let film: Vec<Vec<u8>> = (0..8u8).map(|k| if k % 2 == 0 { intra(19, 0, 50 + k, 4) } else { inter(1, 1, &[-1], &[], 4) }).collect();
    let run = |odd: Option<&(Vec<u8>, Vec<u8>)>, at: i64, by_length, marks: bool| {
        let (mut d, mut shown) = (decoder(0), Vec::new());
        d.end_access_unit();
        d.reset();
        for (k, data) in (0i64..).zip(&film) {
            d.set_tag(k);
            let _ = marked(&mut d, by_length, marks && k % 2 == 0, odd.filter(|_| k == at).unwrap_or(&both(data.clone())));
            shown.extend(d.take_frames().iter().map(|f| (f.tag, f.planes[0][0])));
        }
        (shown, d.lost_pictures())
    };
    let good = |gone: i64| (0..8i64).filter(|k| k / 2 * 2 != gone).map(|k| (k, 50 + (k / 2 * 2) as u8)).collect::<Vec<_>>();
    let zeros = [sets(0), vec![0; 64]].concat();
    for (what, odd) in [("nothing", both(vec![])), ("a supplement", both(nal(39, &[0x80]))), ("parameter sets", both(sets(0))), ("a type left to others", both(nal(62, &[0x80]))), ("parameter sets and zeros", (sample(&sets(0)), zeros))] {
        for by_length in [true, false] {
            assert_eq!(run(None, 0, by_length, true), (good(-2), 0));
            for at in [0, 2, 4, 6] {
                assert_eq!(run(Some(&odd), at, by_length, true), (good(at), 2), "{what} for {at}, by length {by_length}");
            }
            // without a mark the next picture's order count tells, for it is the one before's (8.3.1)
            assert_eq!(run(Some(&odd), 4, by_length, false), (good(4), 1), "{what}, by length {by_length}");
        }
    }
}

/// SR10967: the same behind a group of one picture: two marked samples in a row, the second empty. The next picture is not marked, so the file does not
/// mark every one, and the empty one was the first picture of a group.
#[test]
fn a_marked_sample_without_a_picture_behind_a_group_of_one() {
    let both = |u: Vec<u8>| (sample(&u), u);
    let p = |poc| both(inter(1, poc, &[-1], &[], 4));
    for by_length in [true, false] {
        for odd in [both(vec![]), both(nal(39, &[0x80])), both(sets(0))] {
            let (mut d, mut shown) = (decoder(0), Vec::new());
            d.end_access_unit();
            let film = [(true, both(intra(19, 0, 50, 4))), (true, odd), (false, p(1)), (false, p(2)), (true, both(intra(19, 0, 60, 4))), (false, p(1))];
            for (k, (key, data)) in film.iter().enumerate() {
                d.set_tag(k as i64);
                assert_eq!(marked(&mut d, by_length, *key, data).is_err(), k == 2 || k == 3, "{k}");
                shown.extend(d.take_frames().iter().map(|f| (f.tag, f.planes[0][0])));
            }
            assert_eq!((shown, d.lost_pictures()), (vec![(0, 50), (4, 60), (5, 60)], 3), "by length {by_length}");
        }
    }
}

/// SR10967: an entry picture missing behind a group of one, and then a CRA picture, which leaves the older ones in place: they do not answer for the
/// missing one where a leading picture needs it.
#[test]
fn an_older_group_does_not_answer_behind_a_cra() {
    let both = |u: Vec<u8>| (sample(&u), u);
    for by_length in [true, false] {
        for (what, odd) in [("nothing", vec![]), ("a supplement", nal(39, &[0x80])), ("parameter sets", sets(0))] {
            for (key, mixed) in [(false, false), (true, false), (false, true), (true, true)] {
                if key && what == "parameter sets" {
                    continue; // a marked entry picture behind marked sets is the sets' own
                }
                let mut film = vec![(true, intra(19, 0, 50, 4)), (true, odd.clone()), (key, cra(4, 70, -4)), (false, inter(8, 2, &[-2], &[2], 4)), (false, inter(1, 5, &[-1], &[], 4))];
                if mixed {
                    film.splice(0..0, [(true, intra(19, 0, 40, 4)), (false, inter(1, 1, &[-1], &[], 4))]);
                }
                let (mut d, mut shown) = (decoder(0), Vec::new());
                d.end_access_unit();
                for (key, data) in &film {
                    let _ = marked(&mut d, by_length, *key, &both(data.clone()));
                    shown.extend(d.take_frames().iter().map(|f| f.planes[0][0]));
                }
                d.flush();
                shown.extend(d.take_frames().iter().map(|f| f.planes[0][0]));
                assert_eq!((shown, d.lost_pictures()), ([&[40, 40][..if mixed { 2 } else { 0 }], &[50, 70, 70]].concat(), 2), "{what}, by length {by_length}, marked {key}, mixed {mixed}");
            }
        }
    }
}

/// SR10967: a missing entry picture is counted, though nothing behind it is lost with it; and what the marks of a file mean is kept over a seek.
#[test]
fn a_missing_picture_is_counted_though_nothing_needs_it() {
    let (first, next) = ((true, intra(19, 0, 50, 4)), (false, inter(1, 1, &[-1], &[], 4)));
    let empty = || (true, vec![]);
    let feed = |d: &mut Decoder, f: &[(bool, Vec<u8>)]| {
        let before = d.lost_pictures();
        for (key, data) in f {
            d.set_key(*key);
            let _ = d.decode_sample(&sample(data));
        }
        d.flush();
        (d.take_frames().len(), d.lost_pictures() - before)
    };
    for (what, f, lost) in [
        ("the next one takes nothing", vec![first.clone(), empty(), (false, intra(1, 1, 60, 4))], 1),
        ("an IDR picture without a mark is next", vec![first.clone(), empty(), (false, intra(19, 0, 60, 4))], 1),
        ("marks that mean something, an IDR picture next", vec![first.clone(), next.clone(), first.clone(), empty(), first.clone()], 1),
        ("marks that mean something, the last sample", vec![first.clone(), next.clone(), first.clone(), empty()], 1),
        // the limit: it may be a file that marks every sample
        ("an IDR picture with a mark is next", vec![first.clone(), empty(), first.clone()], 0),
        ("the last sample", vec![first.clone(), empty()], 0),
    ] {
        assert_eq!(feed(&mut decoder(0), &f), (f.len() - 1, lost), "{what}");
    }
    let f = [first.clone(), empty(), (true, cra(4, 70, -4)), (true, inter(8, 2, &[-2], &[2], 4))];
    for back in [false, true] {
        for (key, want) in [(true, (3, 0)), (false, (2, 2))] {
            let mut d = decoder(0);
            assert_eq!(feed(&mut d, &[first.clone(), (key, next.1.clone())]), (2, 0));
            if back {
                d.reset();
            }
            assert_eq!(feed(&mut d, &f), want, "every one marked {key}, set back {back}");
        }
    }
}

/// SR10967: what a film's marks say holds though the last marked picture was no entry one, if others are not marked: a file may mark where a gradual
/// refresh begins. And sets with a mark of their own before a picture that needs nothing are that one's.
#[test]
fn a_marked_picture_that_is_no_entry_does_not_end_the_marks() {
    let feed = |d: &mut Decoder, f: &[(bool, Vec<u8>)]| {
        let before = d.lost_pictures();
        let failed: Vec<bool> = f.iter().map(|(key, data)| marked(d, true, *key, &(sample(data), vec![])).is_err()).collect();
        d.flush();
        (d.take_frames().iter().map(|f| f.planes[0][0]).collect::<Vec<_>>(), failed, d.lost_pictures() - before)
    };
    let (i, p) = (|v| intra(19, 0, v, 4), |poc, neg: &[i32]| inter(1, poc, neg, &[], 4));
    let kept = blocks(&SliceCfg { nal_type: 1, slice_type: 2, poc_lsb: 4, neg: vec![(-4, false)], deblocking_disabled: true, ..Default::default() }, 55, 4);
    let f = [(true, i(40)), (false, p(1, &[-1])), (true, i(50)), (true, kept), (true, vec![]), (false, p(1, &[-1]))];
    assert_eq!(feed(&mut decoder(0), &f), (vec![40, 40, 50, 55], vec![false, false, false, false, false, true], 2));
    for back in [false, true] {
        let mut d = decoder(0);
        if back {
            assert_eq!(feed(&mut d, &[(true, i(50)), (false, p(1, &[-1]))]).2, 0);
            d.reset();
        }
        assert_eq!(feed(&mut d, &[(true, sets(0)), (false, cra(4, 70, -4)), (false, p(5, &[-1]))]), (vec![70, 70], vec![false; 3], 0), "at the start, set back {back}");
    }
    assert_eq!(feed(&mut decoder(0), &[(true, i(50)), (false, p(1, &[-1])), (true, sets(0)), (false, i(60))]), (vec![50, 50, 60], vec![false; 4], 0));
    // over a seek: where one was not marked, an empty one is lost at once; where all were, it waits
    for (key, lost) in [(None, 0), (Some(false), 1)] {
        let mut d = decoder(0);
        let film: Vec<_> = std::iter::once((true, i(50))).chain(key.map(|k| (k, p(1, &[-1])))).collect();
        assert_eq!(feed(&mut d, &film).2, 0);
        d.reset();
        for (data, lost) in [(i(60), 0), (vec![], lost)].into_iter().skip(key.is_none() as usize) {
            d.set_key(true);
            assert_eq!((d.decode_sample(&sample(&data)).is_err(), d.lost_pictures()), (lost > 0, lost), "{key:?}");
        }
    }
}

/// SR10967: a missing entry picture is counted with the next that is lost, or by a seek, whichever is first.
#[test]
fn a_missing_picture_is_counted_with_the_next_loss_or_by_a_seek() {
    let head = [(true, intra(19, 0, 50, 4)), (true, vec![]), (false, intra(1, 1, 60, 4))];
    for seek in [false, true] {
        let mut d = decoder(0);
        for (key, data) in &head {
            d.set_key(*key);
            assert_eq!((d.decode_sample(&sample(data)), d.lost_pictures()), (Ok(()), 0));
        }
        if seek {
            d.reset();
        } else {
            assert!(d.decode_sample(&sample(&inter(1, 2, &[-1], &[], 2))).is_err());
        }
        assert_eq!(d.lost_pictures(), if seek { 1 } else { 2 });
    }
}

/// The first sample of a film is empty, and the decoder was set back before it (a player's open): lost there and then, not with the next one.
#[test]
fn a_missing_first_picture_is_lost_at_its_own_time() {
    for back in [false, true] {
        let mut d = decoder(0);
        if back {
            d.reset();
        }
        d.set_key(true);
        assert!(d.decode_sample(&[]).is_err());
        assert_eq!(d.lost_pictures(), 1, "set back: {back}");
    }
}

/// SR10967: a missing entry picture is counted once, though the next sample cannot be read either.
#[test]
fn a_missing_picture_is_not_counted_twice() {
    let mut d = decoder(0);
    for (key, data, lost) in [(true, sample(&intra(19, 0, 50, 4)), 0), (false, sample(&inter(1, 1, &[-1], &[], 4)), 0), (true, sample(&sets(0)), 0), (false, vec![0, 0, 9, 9, 0x26], 1), (false, sample(&inter(1, 1, &[-1], &[], 4)), 2)] {
        d.set_key(key);
        assert_eq!((d.decode_sample(&data).is_err(), d.lost_pictures()), (lost > 0, lost));
    }
}

/// SR10967: marks that say nothing of a loss: on parameter sets before the entry picture they belong to, and on every sample of a file.
#[test]
fn a_mark_alone_is_no_loss() {
    let both = |u: Vec<u8>| (sample(&u), u);
    let leading = [(4, cra(4, 70, -3)), (2, inter(8, 2, &[-1], &[2], 4)), (3, inter(6, 3, &[], &[1], 4)), (5, inter(1, 5, &[-1], &[], 4))];
    for by_length in [true, false] {
        // a CRA picture in mid-film, whose leading ones need the one before it
        let mut d = decoder(2);
        let mut shown = Vec::new();
        for (k, (tag, data)) in [(0, intra(19, 0, 50, 4)), (1, inter(1, 1, &[-1], &[], 4))].into_iter().chain(leading.clone()).enumerate() {
            if k == 2 {
                d.set_tag(-1);
                assert_eq!(marked(&mut d, by_length, true, &both(sets(2))), Ok(()));
            }
            d.set_tag(tag as i64);
            assert_eq!(marked(&mut d, by_length, k == 0 || k == 2, &both(data)), Ok(()), "{tag}, by length {by_length}");
            shown.extend(d.take_frames().iter().map(|f| f.tag));
        }
        d.flush();
        shown.extend(d.take_frames().iter().map(|f| f.tag));
        assert_eq!((shown, d.lost_pictures()), (vec![0, 1, 2, 3, 4, 5], 0));

        let mut d = decoder(0);
        let mut n = 0;
        for (tag, data) in film(3) {
            if tag > 0 {
                assert_eq!(marked(&mut d, by_length, true, &both(vec![])), Ok(()), "before {tag}");
            }
            assert_eq!(marked(&mut d, by_length, true, &both(data)), Ok(()), "{tag}");
            n += d.take_frames().len();
        }
        assert_eq!((n, d.lost_pictures()), (30, 0));
    }
}

/// SR10968: a leading picture its entry cannot serve is not to be shown, so one that is torn is no loss, wherever it is cut.
#[test]
fn a_torn_picture_that_was_not_to_be_shown_is_not_counted() {
    let rasl = inter(8, 2, &[-1], &[2], 4);
    let whole = sample(&rasl);
    let header = sample(&nal(8, &[]));
    for (what, torn) in [("half", whole[..whole.len() / 2].to_vec()), ("its header", header), ("a header and half", whole[..7].to_vec())] {
        let mut d = decoder(2);
        for (tag, data) in [(4, sample(&cra(4, 70, -3))), (2, torn.clone()), (3, sample(&inter(6, 3, &[], &[1], 4))), (5, sample(&inter(1, 5, &[-1], &[], 4)))] {
            d.set_tag(tag);
            assert_eq!(d.decode_sample(&data), Ok(()), "{what}: {tag}");
        }
        d.flush();
        assert_eq!((d.take_frames().iter().map(|f| f.tag).collect::<Vec<_>>(), d.lost_pictures()), (vec![3, 4, 5], 0), "{what}");
    }
}

/// SR10967: a chunk without units, behind one that has a slice, does not make that one's picture a lost one.
#[test]
fn an_empty_chunk_behind_a_slice_costs_nothing() {
    for chunk in [&[][..], &[0; 9], &[7; 9]] {
        let mut d = decoder(0);
        d.decode_annexb(&intra(19, 0, 50, 4)).unwrap();
        d.decode_annexb(chunk).unwrap();
        d.end_access_unit();
        assert_eq!((d.take_lost(), d.lost_pictures(), d.take_frames().len()), (None, 0, 1));
        d.decode_annexb(&inter(1, 1, &[-1], &[], 4)).unwrap();
        d.end_access_unit();
        assert_eq!((d.take_lost(), d.take_frames().len()), (None, 1));
    }
}

/// SR10960: so many pictures lost before their headers were read that the next one's order count is an old picture's again: it is not decoded over that.
#[test]
fn an_old_picture_does_not_answer_for_a_lost_one() {
    let mut f = vec![(0, intra(19, 0, 50, 4))];
    f.extend((1..300).map(|k| (k, inter(1, k as u32 % 256, &[-1], &[], 4))));
    f.push((300, intra(19, 0, 80, 4)));
    for bad in [nal(1, &[0x80]), nal(1, &[0xff; 2]), nal(31, &[0x80])] {
        let mut g = f.clone();
        g[6..6 + 256].iter_mut().for_each(|s| s.1 = bad.clone());
        let mut d = decoder(0);
        let (shown, _) = play(&mut d, &g);
        assert_eq!(shown, (0..6).map(|k| (k, 50)).chain([(300, 80)]).collect::<Vec<_>>());
        assert_eq!(d.lost_pictures(), 294);
    }
}

/// SR10968: an entry picture (CRA, BLA) whose set names pictures of which it takes blocks, against the standard, is over nothing that is there: it is
/// lost as any other in need of a lost one, at the start, behind a good film, and behind the end of a sequence, and nothing is made up for it.
#[test]
fn an_entry_picture_in_need_of_another_is_lost() {
    let good = || film(1);
    let ended = || {
        let mut f = film(1);
        f[9].1.extend(nal(36, &[]));
        f
    };
    for ty in [21, 16, 17, 18] {
        for (what, mut f, shown) in [("the first of all", vec![], 0), ("behind an end", ended(), 10), ("behind a good film", good(), 10)] {
            if ty == 21 && what == "behind a good film" {
                continue; // no entry: its reference is there
            }
            f.extend([(20, inter(ty, 10, &[-1], &[], 4)), (21, inter(1, 11, &[-1], &[], 4)), (22, intra(19, 0, 60, 4))]);
            let mut d = decoder(0);
            let got = play(&mut d, &f);
            assert_eq!(got, (whole(0..shown).into_iter().chain([(22, 60)]).collect(), vec![20, 21]), "type {ty}, {what}");
            assert_eq!((d.lost_pictures(), d.take_generated_refs()), (2, vec![]), "type {ty}, {what}");
        }
    }
    // the same picture where it is no entry, and where a caller asks for made-up ones
    let mut f = film(1);
    f.push((10, inter(21, 10, &[-1], &[], 4)));
    assert_eq!(play(&mut decoder(0), &f), ([whole(0..10), vec![(10, 50)]].concat(), vec![]));
    let mut d = decoder(0);
    d.set_conceal(true);
    assert_eq!(play(&mut d, &[(0, inter(21, 10, &[-1], &[], 4))]).1, []);
    assert_eq!(d.take_generated_refs(), [9]);
}

/// The leading pictures of an entry picture that need what came before it (RASL) are the standard's own case: not shown, and no loss (SR10968). Behind a
/// CRA picture lost unread they are not the entry's, though the film began with one: they are lost, and counted (SR10960).
#[test]
fn leading_pictures_are_dropped_behind_an_entry_and_lost_behind_a_lost_one() {
    let group = |at: i64, v: u8| {
        let p = at as u32;
        vec![
            (at + 4, cra(p + 4, v, -3)),
            (at + 2, inter(8, p + 2, &[-1], &[2], 4)),
            (at + 3, inter(6, p + 3, &[], &[1], 4)),
            (at + 5, inter(1, p + 5, &[-1], &[], 4)),
        ]
    };
    let mut d = decoder(2);
    assert_eq!(play(&mut d, &group(0, 70)), (vec![(3, 70), (4, 70), (5, 70)], vec![]));
    assert_eq!(d.lost_pictures(), 0);
    let mut bla = group(0, 70);
    bla[0].1 = type_of(bla[0].1.clone(), 16);
    let mut d = decoder(2);
    assert_eq!((play(&mut d, &bla), d.lost_pictures()), ((vec![(3, 70), (4, 70), (5, 70)], vec![]), 0));

    let mut f = [group(0, 70), group(5, 90)].concat();
    f[4].1 = nal(21, &[0x80]);
    let mut d = decoder(2);
    assert_eq!(play(&mut d, &f), (vec![(3, 70), (4, 70), (5, 70)], vec![9, 7, 8, 10]));
    assert_eq!(d.lost_pictures(), 4);
}

/// SR10968: a picture lost unread, of a type that no other's order count goes by and that is no entry, takes nothing with it but what needs it.
#[test]
fn a_picture_no_order_count_goes_by_costs_only_what_needs_it() {
    let bad = |ty| nal(ty, &[0x80]);
    for ty in [0u8, 2, 4, 6, 7] {
        let f = vec![
            (0, intra(19, 0, 50, 4)),
            (4, inter(1, 4, &[-4], &[], 4)),
            (2, bad(ty)),
            (1, inter(0, 1, &[-1], &[3], 4)),
            (8, inter(1, 8, &[-4], &[], 4)),
            (6, inter(1, 6, &[-2], &[2], 4)),
        ];
        let mut d = decoder(2);
        assert_eq!(play(&mut d, &f), (vec![(0, 50), (1, 50), (4, 50), (6, 50), (8, 50)], vec![2]), "type {ty}");
        assert_eq!(d.lost_pictures(), 1);
    }
    for ty in [1u8, 3, 5, 16, 19, 21] {
        let mut d = decoder(0);
        let mut f = film(2);
        f[3].1 = bad(ty);
        assert_eq!((play(&mut d, &f).0, d.lost_pictures()), (whole((0..3).chain(10..20)), 7), "type {ty}");
    }
}

/// SR10968: a torn picture that was not to be shown leaves no gap on the screen and is not counted, what needs it is; and the size told is the one of
/// the parameter set the pictures use, not of the first there is.
#[test]
fn what_is_told_is_what_would_be_shown() {
    let cfg = |w| SpsCfg { width: w, height: 32, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    let sps = |w, id| nal(33, &sps_rbsp_ext(&cfg(w), &InterSps { max_dec_pic_buffering_minus1: 4, id, ..Default::default() }));
    let pps = |x| nal(34, &pps_rbsp_ext(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() }, &x));
    let one = |ty: u8, poc, on, n| blocks(&SliceCfg { nal_type: ty, slice_type: 2, poc_lsb: poc, output: Some(on), deblocking_disabled: true, ..Default::default() }, 50, n);
    let mut d = Decoder::new(Budget::for_host_of(64 << 20));
    d.decode_annexb(&[vps(false), sps(32, 0), pps(PpsInter { output_flag: true, ..Default::default() })].concat()).unwrap();
    let f = [(0, one(19, 0, true, 4)), (1, one(1, 1, false, 2)), (2, one(1, 2, true, 4)), (3, one(1, 3, true, 2))];
    assert_eq!(play(&mut d, &f), (vec![(0, 50), (2, 50)], vec![1, 3]));
    assert_eq!(d.lost_pictures(), 1);

    let mut d = Decoder::new(Budget::for_host_of(64 << 20));
    d.decode_annexb(&[vps(false), sps(32, 0), sps(64, 1), pps(PpsInter { sps_id: 1, ..Default::default() })].concat()).unwrap();
    assert_eq!(d.shown_size(), Some((32, 32)), "no picture yet: the first there is");
    assert!(d.decode_sample(&sample(&intra(19, 0, 50, 4))).is_err());
    assert_eq!(d.shown_size(), Some((64, 32)));
    assert_eq!(d.decode_sample(&sample(&intra(19, 0, 50, 8))), Ok(()));
    assert_eq!(d.take_frames().iter().map(|f: &Frame| (f.width, f.height)).collect::<Vec<_>>(), [(64, 32)]);
}

/// SR10878: `n` blocks from block `at` on of an IDR picture; `dep`: a dependent slice segment, its contexts those of the segment before it.
fn idr_part(at: u32, n: usize, v: u8, dep: bool) -> Vec<u8> {
    let part = |at: u32, n: usize, dep: bool, state: Option<[u8; 460]>| {
        let c = SliceCfg { nal_type: 19, slice_type: 2, deblocking_disabled: true, segment: (at > 0).then_some((at, 2, Some(dep))), ..Default::default() };
        let mut e = CabacEnc::new(slice_header(&c), 0, 26);
        e.state = state.unwrap_or(e.state);
        for k in 0..n {
            e.split_cu(0, false);
            e.pcm_samples_fmt(4, 8, 8, &[v as u16; 256], &[90; 64], &[90; 64], (2, 2));
            if k + 1 < n {
                e.terminate(0);
            }
        }
        (e.state, nal(19, &e.finish().out))
    };
    let before = dep.then(|| part(0, at as usize, false, None).0);
    part(at, n, dep, before).1
}

/// SR10878: a picture that is not whole ends, lost, at the next picture's first slice segment and at the end of its sample. So two pictures' halves
/// are never one picture unless one sample holds both and the second one's first segment is not in it: what the last case shows.
#[test]
fn halves_of_two_pictures_are_not_joined() {
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    let pps = nal(34, &pps_rbsp_ext(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() }, &PpsInter { dependent_slices: true, ..Default::default() }));
    let sets = [vps(false), nal(33, &sps_rbsp_ext(&cfg, &InterSps { max_dec_pic_buffering_minus1: 4, ..Default::default() })), pps].concat();
    for dep in [false, true] {
        let (top, end) = (|v| idr_part(0, 2, v, false), |v| idr_part(2, 2, v, dep));
        // (what, the samples, the luma of what is shown (0: of two pictures), how many are lost)
        let cases = [
            ("whole ones", vec![[top(50), end(50)].concat(), [top(70), end(70)].concat()], vec![50, 70], 0),
            ("a sample each, the second without its first segment", vec![top(50), end(70), [top(90), end(90)].concat()], vec![90], 2),
            ("one sample, the second whole", vec![[top(50), top(70), end(70)].concat()], vec![70], 1),
            ("one sample, both halves the first", vec![[top(50), top(70)].concat(), [top(90), end(90)].concat()], vec![90], 2),
            ("one sample, the second without its first segment", vec![[top(50), end(70)].concat()], vec![0], 0),
        ];
        for (what, samples, want, lost) in cases {
            for prefixed in [true, false] {
                let mut d = Decoder::new(Budget::for_host_of(64 << 20));
                d.decode_annexb(&sets).unwrap();
                for s in &samples {
                    if prefixed {
                        let _ = d.decode_sample(&sample(s));
                    } else {
                        // as a player hands over a sample of a file without a configuration record
                        let _ = d.decode_annexb(s);
                        d.end_access_unit();
                        let _ = d.take_lost();
                    }
                }
                d.flush();
                let shown: Vec<u8> = d.take_frames().iter().map(|f| if f.planes[0].iter().all(|&v| v == f.planes[0][0]) { f.planes[0][0] } else { 0 }).collect();
                assert_eq!((shown, d.lost_pictures()), (want.clone(), lost), "{what}, dependent {dep}, prefixed {prefixed}");
            }
        }
    }
}

/// Where a file marks some pictures that are no entry ones, a marked sample without a picture in the middle of a group is a dropped one, for the next
/// picture's references go on from the one before's: nothing is lost by it.
#[test]
fn an_empty_marked_sample_costs_nothing_where_the_references_go_on() {
    // the first such mark is picture 3's
    for at in 4..30usize {
        for odd in [vec![], sets(0)] {
            let mut d = decoder(0);
            let mut f: Vec<_> = film(3).into_iter().map(|(k, data)| (k % 3 == 0 || k % 10 == 0, data)).collect();
            f.insert(at, (true, odd));
            for (key, data) in &f {
                let _ = marked(&mut d, true, *key, &(sample(data), vec![]));
            }
            d.flush();
            // right behind an IDR picture nothing tells it from the next group's own, and there it is one
            let good = at % 10 != 1;
            assert_eq!((d.take_frames().len(), d.lost_pictures()), if good { (30, 0) } else { (21, 10) }, "at {at}");
        }
    }
}
