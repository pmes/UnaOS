// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10967: the acceptance run's tears of an entry picture (docs/dev/evidence/wave36-seat/hevcaccept4: differ.rs.txt, torn-films.txt), on its films: 70 for
//! each cause, 26 of which showed the picture of an older group as this one's. The films are its own; what a file marks as key is added.
//!
//! In all of them an unmarked picture stands before each tear, so they test that the marks are read, and not what becomes of an empty sample right
//! behind a marked picture: `an_older_group_does_not_answer_where_groups_are_of_one` has films for that.

mod common;
use common::*;
use hevc_core::{Budget, Decoder};
use std::collections::BTreeMap;

type Au = Vec<Vec<u8>>;

fn ty(u: &[u8]) -> u8 {
    u.first().map_or(99, |b| b >> 1 & 63)
}

fn units(b: &[u8]) -> Au {
    hevc_core::nal::annexb_units(b).into_iter().map(|u| u.to_vec()).collect()
}

#[rustfmt::skip]
fn sets(reorder: u32, dep: bool) -> Au {
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    units(&[vps(false), nal(33, &sps_rbsp_ext(&cfg, &InterSps { max_dec_pic_buffering_minus1: 4, max_num_reorder_pics: reorder, ..Default::default() })), nal(34, &pps_rbsp_ext(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() }, &PpsInter { dependent_slices: dep, ..Default::default() }))].concat())
}
#[rustfmt::skip]
fn intra(ty: u8, poc: u32, v: usize, neg: Vec<(i32, bool)>) -> Au {
    let c = SliceCfg { nal_type: ty, slice_type: 2, poc_lsb: poc, neg, deblocking_disabled: true, ..Default::default() };
    let mut e = CabacEnc::new(slice_header(&c), 0, 26);
    for k in 0..4 {
        e.split_cu(0, false);
        let y: Vec<u16> = (0..256).map(|i| ((v * 37 + (i % 16 + k % 2 * 16) * 5 + (i / 16 + k / 2 * 16) * 3) % 256) as u16).collect();
        e.pcm_samples_fmt(4, 8, 8, &y, &[90; 64], &[90; 64], (2, 2));
        if k < 3 { e.terminate(0); }
    }
    units(&nal(ty, &e.finish().out))
}
#[rustfmt::skip]
fn p(ty: u8, poc: u32, neg: i32, mv: [i32; 2]) -> Au { units(&picture(&SliceCfg { nal_type: ty, ..p_slice(poc, vec![(neg, true)]) }, |e| amvp_then_merge(e, mv))) }
#[rustfmt::skip]
/// `pos`: the picture after it that it needs, and one it only keeps.
fn b(ty: u8, poc: u32, neg: i32, pos: &[i32]) -> Au { units(&picture(&SliceCfg { nal_type: ty, slice_type: 0, pos: pos.iter().enumerate().map(|(k, &d)| (d, k == 0)).collect(), ..p_slice(poc, vec![(neg, true)]) }, |e| bi_body(e, 1, [8, 4], [-8, 4]))) }
#[rustfmt::skip]
fn with(mut s: Au, a: Au) -> Au { s.extend(a); s }
#[rustfmt::skip]
fn films() -> Vec<(&'static str, Vec<Au>)> {
    let mv = |k: usize| [(k as i32 % 5) * 4 - 8, (k as i32 % 3) * 8 - 4];
    let chain = |n: usize, gop: usize| (0..n).map(|k| if k % gop == 0 { intra(19, 0, k + 1, vec![]) } else { p(1, (k % gop) as u32, -1, mv(k)) }).collect::<Vec<_>>();
    let head = |mut f: Vec<Au>, s: Au| { f[0] = with(s, f[0].clone()); f };
    let pyramid = |ty: u8, lead: (u8, u8)| (0..4usize).flat_map(|g| {
        let at = if ty == 21 { g as u32 * 8 } else { 0 };
        let mut v = vec![if g == 0 || ty != 21 { intra(if g == 0 { 19 } else { ty }, at, g * 3 + 1, vec![]) } else { intra(21, at, g * 3 + 1, vec![(-4, false)]) }];
        if g > 0 && ty == 21 { v.push(b(lead.0, at - 2, -2, &[2])); v.push(b(lead.1, at - 3, -1, &[1, 3])); v.push(b(lead.1, at - 1, -1, &[1])); }
        v.push(p(1, at + 4, -4, mv(g + 1)));
        v.push(b(1, at + 2, -2, &[2]));
        v.push(b(0, at + 1, -1, &[1, 3]));
        v.push(b(0, at + 3, -1, &[1]));
        v
    }).collect::<Vec<_>>();
    let half = |n: usize, dep: Option<bool>| (0..n).map(|k| if k % 6 == 0 { intra(19, 0, k + 1, vec![]) } else { let c = p_slice((k % 6) as u32, vec![(-1, true)]); units(&two_segments(&c, &c, dep, mv(k))) }).collect::<Vec<_>>();
    vec![
        ("IDR and trailing, groups of 8", head(chain(24, 8), sets(0, false))),
        ("IDR and one trailing, groups of 2", head(chain(12, 2), sets(0, false))),
        ("IDR pictures only", head(chain(8, 1), sets(0, false))),
        ("one IDR and nothing else", head(chain(1, 1), sets(0, false))),
        ("one IDR and 39 trailing", head(chain(40, 40), sets(0, false))),
        ("IDR, B pictures in a pyramid", head(pyramid(19, (0, 0)), sets(2, false))),
        ("CRA with RASL pictures", head(pyramid(21, (9, 8)), sets(2, false))),
        ("BLA pictures and trailing, a pyramid", head(pyramid(16, (0, 0)), sets(2, false))),
        ("two slices a picture", head(half(18, None), sets(0, false))),
        ("two slices a picture, the second dependent", head(half(18, Some(true)), sets(0, true))),
        ("IDR and one trailing, the sets before every IDR", chain(12, 2).into_iter().enumerate().map(|(k, a)| if k % 2 == 0 { with(sets(0, false), a) } else { a }).collect()),
        ("groups of 6, the sets before every IDR", chain(18, 6).into_iter().enumerate().map(|(k, a)| if k % 6 == 0 { with(sets(0, false), a) } else { a }).collect()),
        ("each needs the picture three before it", head((0..24usize).map(|k| match k % 12 { 0 => intra(19, 0, k + 1, vec![]), g => { let g = g as i32; let set: Vec<(i32, bool)> = (1..=g.min(3)).map(|d| (-d, d == g.min(3))).collect(); units(&picture(&p_slice(g as u32, set), |e| amvp_then_merge(e, mv(k)))) } }).collect(), sets(0, false))),
        ("groups of 4 that keep their IDR to the end", head((0..16usize).map(|k| match k % 4 { 0 => intra(19, 0, k + 1, vec![]), 1 => p(1, 1, -1, mv(k)), g => { let g = g as i32; units(&picture(&p_slice(g as u32, vec![(-1, true), (-g, false)]), |e| amvp_then_merge(e, mv(k)))) } }).collect(), sets(0, false))),
    ]
}

fn has(a: &Au, types: std::ops::RangeInclusive<u8>) -> bool {
    a.iter().any(|u| types.contains(&ty(u)))
}

/// Every sample's tag, whether the file marks it, and its units.
type Film = Vec<(i64, bool, Au)>;

fn film(f: &[Au]) -> Film {
    f.iter().enumerate().map(|(k, a)| (k as i64, has(a, 16..=23), a.clone())).collect()
}

/// What is shown, by tag (each picture's samples), and the count; by samples with lengths, or with start codes.
fn play(f: &Film, by_length: bool, marks: bool) -> (BTreeMap<i64, Vec<Vec<u16>>>, u64) {
    let (mut d, mut shown) = (Decoder::new(Budget::for_host_of(256 << 20)), BTreeMap::new());
    let mut take = |d: &mut Decoder| shown.extend(d.take_frames().into_iter().map(|f| (f.tag, f.planes.iter().map(|p| p.iter().map(|&v| v as u16).collect()).collect())));
    for (tag, key, a) in f {
        d.set_tag(*tag);
        d.set_key(marks && *key);
        let bytes: Vec<u8> = a.iter().flat_map(|u| [&if by_length { u.len() as u32 } else { 1 }.to_be_bytes()[..], u].concat()).collect();
        let _ = if by_length { d.decode_sample(&bytes) } else { d.decode_annexb(&bytes) };
        d.end_access_unit();
        take(&mut d);
    }
    d.flush();
    take(&mut d);
    (shown, d.lost_pictures())
}

/// The tears that show a wrong picture where nothing is marked: film, samples; on both roads.
const WRONG: [(&str, &[usize]); 3] = [
    ("IDR and one trailing, groups of 2", &[2, 4, 6, 8, 10]),
    ("IDR and one trailing, the sets before every IDR", &[2, 4, 6, 8, 10]),
    ("groups of 4 that keep their IDR to the end", &[4, 8, 12]),
];

#[test]
fn an_older_group_does_not_answer_for_a_torn_entry_picture() {
    let sei = units(&nal(39, &[1, 0, 0x80]));
    for (cause, left) in [("of size 0", Some(vec![])), ("an SEI only", Some(sei)), ("not in the file", None)] {
        let (mut tears, mut unmarked, mut marked) = (0, Vec::new(), Vec::new());
        for (name, f) in films() {
            for by_length in [true, false] {
                let f = film(&f);
                let (good, lost) = play(&f, by_length, true);
                assert_eq!((good.len(), lost), (f.len(), 0), "{name}");
                if good.len() < 2 {
                    continue; // as in the run: one picture is no film
                }
                for a in (1..f.len()).filter(|&a| has(&f[a].2, 16..=20)) {
                    tears += 1;
                    let mut torn = f.clone();
                    match &left {
                        Some(x) => torn[a].2 = x.clone(),
                        None => drop(torn.remove(a)),
                    }
                    let wrong = |s: &BTreeMap<_, _>| s.iter().any(|(k, v)| good.get(k) != Some(v));
                    if wrong(&play(&torn, by_length, false).0) {
                        unmarked.push((name, a, by_length));
                    }
                    let (shown, lost) = play(&torn, by_length, true);
                    if wrong(&shown) {
                        marked.push((name, a, by_length));
                    }
                    // a film of entry pictures alone is one that marks every sample: the last picture stays, and nothing is counted
                    if left.is_some() && name != "IDR pictures only" {
                        assert_eq!(lost as usize, good.len() - shown.len(), "{cause}: {name}, sample {a}, by length {by_length}");
                    }
                }
            }
        }
        let named: Vec<_> = WRONG.iter().flat_map(|(n, at)| [true, false].into_iter().flat_map(move |l| at.iter().map(move |&a| (*n, a, l)))).collect();
        assert_eq!((tears, named.len()), (70, 26), "{cause}");
        assert_eq!(unmarked, named, "{cause}: nothing marked");
        // a sample that is not in the file has no mark either: the limit
        assert_eq!(marked, if left.is_some() { vec![] } else { named }, "{cause}: marked");
    }
}

/// Groups of one before a CRA picture whose leading one takes the picture of the group between: no film of the run has that. As its own films are, each
/// is torn at each of its entry pictures, and nothing wrong is shown, whether the leading pictures and the CRA ones are marked by the file or not.
#[test]
fn an_older_group_does_not_answer_where_groups_are_of_one() {
    let sei = units(&nal(39, &[1, 0, 0x80]));
    let group = |k: usize| {
        let kept = vec![(-4, false)];
        vec![intra(19, 0, k + 1, vec![]), intra(19, 0, k + 2, vec![]), intra(21, 4, k + 3, kept), b(8, 2, -2, &[2]), p(1, 5, -1, [4, 4])]
    };
    let mut f: Vec<Au> = (0..3).flat_map(|g| group(g * 5)).collect();
    f[0] = with(sets(1, false), f[0].clone());
    let mut old = 0;
    for by_length in [true, false] {
        for cra in [true, false] {
            let mut f = film(&f);
            f.iter_mut().for_each(|s| s.1 &= cra || !has(&s.2, 21..=21));
            let (good, lost) = play(&f, by_length, true);
            assert_eq!((good.len(), lost), (f.len(), 0));
            for a in (1..f.len()).filter(|&a| has(&f[a].2, 16..=21)) {
                for left in [vec![], sei.clone()] {
                    let mut torn = f.clone();
                    torn[a].2 = left;
                    let (shown, lost) = play(&torn, by_length, true);
                    assert!(shown.iter().all(|(k, v)| good.get(k) == Some(v)), "sample {a}, by length {by_length}, CRA marked {cra}");
                    // an empty CRA sample without a mark is a dropped one, for all that can be told
                    assert!(lost > 0 || !torn[a].1, "sample {a}, by length {by_length}, CRA marked {cra}: not counted");
                    old += play(&torn, by_length, false).0.iter().any(|(k, v)| good.get(k) != Some(v)) as u32;
                }
            }
        }
    }
    assert!(old > 0, "without marks an older picture does answer");
}

/// The same films in a file that marks every sample, with a sample of no bytes right behind each entry picture, and behind every picture: whole.
#[test]
fn an_empty_sample_in_a_file_that_marks_every_one_costs_nothing() {
    for (name, f) in films() {
        for by_length in [true, false] {
            let every: Film = film(&f).into_iter().map(|(k, _, a)| (k, true, a)).collect();
            let good = play(&every, by_length, true);
            assert_eq!((good.0.len(), good.1), (f.len(), 0), "{name}");
            for behind_all in [false, true] {
                let odd: Film = every.iter().flat_map(|s| [Some(s.clone()), (behind_all || has(&s.2, 16..=23)).then(|| (-1, true, vec![]))]).flatten().collect();
                assert!(play(&odd, by_length, true) == good, "{name}, by length {by_length}, behind all {behind_all}");
            }
        }
    }
}
