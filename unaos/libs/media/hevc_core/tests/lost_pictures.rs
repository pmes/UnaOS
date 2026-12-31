// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10875: a film with a lost picture goes on. The lost one and what needs it are not shown, everything else is, with its own samples.

mod common;
use common::{CabacEnc, InterSps, PpsCfg, PpsInter, SliceCfg, SpsCfg, nal, picture, pps, pps_rbsp_ext, slice_header, sps_rbsp_ext, vps};
use hevc_core::{Budget, Decoder, Error};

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
        assert_eq!((d.lost_pictures(), d.goes_on()), (lost.count() as u64, true), "{what}");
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

/// Every picture torn: nothing is shown, nothing is kept, and past the bound the film is said to be over. A good IDR behind it is still shown.
#[test]
fn a_film_torn_all_through_has_an_end() {
    let mut d = decoder(0);
    let mut held = 0;
    for k in 0..=hevc_core::LOST_RUN {
        assert!(d.goes_on(), "{k}");
        let data = if k % 10 == 0 { intra(19, 0, 9, 2) } else { inter(1, k as u32 % 10, &[-1], &[], 2) };
        assert!(d.decode_sample(&sample(&data)).is_err());
        assert!(d.take_frames().is_empty());
        if k == 20 {
            held = d.held_bytes();
        }
    }
    assert_eq!((d.goes_on(), d.lost_pictures()), (false, hevc_core::LOST_RUN + 1));
    assert_eq!(d.held_bytes(), held);
    assert_eq!(d.decode_sample(&sample(&intra(19, 0, 80, 4))), Ok(()));
    assert_eq!((d.take_frames().len(), d.goes_on()), (1, true));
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

/// SR10879: a sample with no slice in it is a lost picture, whatever else it is, on both roads into the decoder. Nothing before it is a reference
/// behind it, for it may have been an IDR picture.
#[test]
fn a_sample_without_a_picture_is_a_lost_one() {
    let type_of = |mut u: Vec<u8>, ty: u8| {
        let at = u.windows(3).position(|w| w == [0, 0, 1]).unwrap() + 3;
        u[at] = ty << 1;
        u
    };
    // (what, prefixed, Annex B)
    let bad: Vec<(&str, Vec<u8>, Vec<u8>)> = vec![
        ("nothing", vec![], vec![]),
        ("zeros", vec![0; 512], vec![0; 512]),
        ("zeros, not a whole number of lengths", vec![0; 511], vec![0; 511]),
        ("parameter sets alone", sample(&sets(0)), sets(0)),
        ("a slice under a reserved type", sample(&type_of(inter(1, 3, &[-1], &[], 4), 12)), type_of(inter(1, 3, &[-1], &[], 4), 12)),
        ("a supplement alone", sample(&nal(39, &[0x80])), nal(39, &[0x80])),
    ];
    for (what, prefixed, annexb) in &bad {
        for at in [0, 10, 13, 29] {
            let end = at / 10 * 10 + 10;
            for by_length in [true, false] {
                let mut d = decoder(0);
                d.end_access_unit(); // the parameter sets
                d.reset();
                let before = d.lost_pictures();
                let mut shown = Vec::new();
                for (tag, data) in &film(3) {
                    d.set_tag(*tag);
                    let r = match (by_length, *tag == at) {
                        (true, true) => d.decode_sample(prefixed),
                        (true, false) => d.decode_sample(&sample(data)),
                        (false, bad) => {
                            let r = d.decode_annexb(if bad { annexb } else { data });
                            d.end_access_unit();
                            r.and(d.take_lost().map_or(Ok(()), Err))
                        }
                    };
                    assert_eq!(r.is_err(), (at..end).contains(tag), "{what} at {at}, by length {by_length}: {tag}");
                    shown.extend(d.take_frames().iter().map(|f| (f.tag, f.planes[0][0])));
                }
                assert_eq!(shown, whole((0..at).chain(end..30)), "{what} at {at}, by length {by_length}");
                assert_eq!(d.lost_pictures() - before, (end - at) as u64, "{what} at {at}, by length {by_length}");
            }
        }
    }
}

/// SR10960: so many pictures lost before their headers were read that the next one's order count is an old picture's again: it is not decoded over that.
#[test]
fn an_old_picture_does_not_answer_for_a_lost_one() {
    let mut f = vec![(0, intra(19, 0, 50, 4))];
    f.extend((1..300).map(|k| (k, inter(1, k as u32 % 256, &[-1], &[], 4))));
    f.push((300, intra(19, 0, 80, 4)));
    for bad in [nal(1, &[0x80]), nal(1, &[0xff; 2]), vec![]] {
        let mut g = f.clone();
        g[6..6 + 256].iter_mut().for_each(|s| s.1 = bad.clone());
        let mut d = decoder(0);
        let (shown, _) = play(&mut d, &g);
        assert_eq!(shown, (0..6).map(|k| (k, 50)).chain([(300, 80)]).collect::<Vec<_>>());
        assert_eq!(d.lost_pictures(), 294);
    }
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
