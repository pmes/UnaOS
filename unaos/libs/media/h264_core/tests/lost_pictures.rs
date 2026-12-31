// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10966: hevc_core's rule for a film with a lost picture, in H.264: it goes on. The lost one and what predicts from it are not shown, everything
//! else is, with its own samples.

use h264_core::{Budget, Decoder, Frame, LOST_RUN};

#[derive(Default)]
struct Bits(Vec<u8>, usize);

impl Bits {
    fn u(&mut self, n: u32, v: u32) -> &mut Self {
        for i in (0..n).rev() {
            if self.1 % 8 == 0 {
                self.0.push(0);
            }
            *self.0.last_mut().unwrap() |= ((v >> i & 1) as u8) << (7 - self.1 % 8);
            self.1 += 1;
        }
        self
    }
    fn ue(&mut self, v: u32) -> &mut Self {
        let n = 32 - (v + 1).leading_zeros();
        self.u(n - 1, 0).u(n, v + 1)
    }
    fn align(&mut self) -> &mut Self {
        while self.1 % 8 != 0 {
            self.u(1, 0);
        }
        self
    }
}

/// The unit `head` with the bits `b` behind its start code.
fn unit(head: u8, b: &mut Bits) -> Vec<u8> {
    b.u(1, 1).align();
    let mut v = vec![0, 0, 0, 1, head];
    let mut zeros = 0;
    for &x in &b.0 {
        if zeros >= 2 && x <= 3 {
            v.push(3);
            zeros = 0;
        }
        v.push(x);
        zeros = if x == 0 { zeros + 1 } else { 0 };
    }
    v
}

fn raw(head: u8, bytes: &[u8]) -> Vec<u8> {
    [&[0, 0, 0, 1, head], bytes].concat()
}

/// Main profile, 32x32, frame_num of 4 bits, order counts of 8; `gaps`: gaps_in_frame_num_value_allowed_flag.
fn sets_with(gaps: bool) -> Vec<u8> {
    let mut s = Bits::default();
    s.u(24, 0x4D_00_1E).ue(0).ue(0).ue(0).ue(4).ue(4).u(1, gaps as u32).ue(1).ue(1).u(2, 0b11).u(2, 0);
    let mut p = Bits::default();
    p.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).ue(0).ue(0).ue(0).u(3, 0);
    [unit(0x67, &mut s), unit(0x68, &mut p)].concat()
}

fn sets() -> Vec<u8> {
    sets_with(false)
}

/// What a slice holds: macroblocks of one luma each their own samples, or copies of the first reference (of the first of each list, for a B slice).
#[derive(Clone, Copy)]
enum Mbs {
    Own(u8, u32),
    Copy(u32),
    /// Copies, but the macroblock at this place its own.
    One(u8, u32),
}

#[derive(Clone, Copy)]
struct Pic {
    /// The unit's first byte: 0x65 an IDR picture, 0x61 another that is a reference, 0x01 one that is none.
    head: u8,
    /// 5 P, 6 B, 7 I.
    slice: u32,
    frame_num: u32,
    order: u32,
    first: u32,
    /// idr_pic_id of an IDR picture.
    id: u32,
}

fn slice(p: Pic, mbs: Mbs) -> Vec<u8> {
    let mut b = Bits::default();
    b.ue(p.first).ue(p.slice).ue(0).u(4, p.frame_num);
    if p.head == 0x65 {
        b.ue(p.id);
    }
    b.u(8, p.order);
    match p.slice {
        5 => b.u(1, 0).u(1, 0),
        6 => b.u(1, 1).u(1, 0).u(2, 0),
        _ => &mut b,
    };
    match p.head {
        0x65 => b.u(2, 0),
        0x61 => b.u(1, 0),
        _ => &mut b,
    };
    b.ue(0);
    match mbs {
        Mbs::Own(v, n) => {
            for _ in 0..n {
                if p.slice != 7 {
                    b.ue(0);
                }
                b.ue(if p.slice == 5 { 30 } else { 25 }).align();
                (0..256).for_each(|_| {
                    b.u(8, v as u32);
                });
                (0..128).for_each(|_| {
                    b.u(8, 128);
                });
            }
        }
        Mbs::Copy(n) => {
            b.ue(n);
        }
        Mbs::One(v, at) => {
            b.ue(at).ue(30).align();
            (0..384).for_each(|k| {
                b.u(8, if k < 256 { v as u32 } else { 128 });
            });
            if at < 3 {
                b.ue(3 - at);
            }
        }
    }
    unit(p.head, &mut b)
}

fn idr(id: u32, v: u8, n: u32) -> Vec<u8> {
    slice(Pic { head: 0x65, slice: 7, frame_num: 0, order: 0, first: 0, id }, Mbs::Own(v, n))
}

/// A reference picture of copies of the one before it.
fn copy(frame_num: u32, n: u32) -> Vec<u8> {
    slice(Pic { head: 0x61, slice: 5, frame_num, order: 2 * frame_num, first: 0, id: 0 }, Mbs::Copy(n))
}

/// Groups of an IDR and nine pictures, each a copy of the one before it.
fn film(groups: i64) -> Vec<(i64, Vec<u8>)> {
    (0..groups * 10).map(|k| (k, if k % 10 == 0 { idr((k / 10) as u32 % 2, 50 + k as u8, 4) } else { copy(k as u32 % 10, 4) })).collect()
}

fn whole(places: impl Iterator<Item = i64>) -> Vec<(i64, u8)> {
    places.map(|k| (k, 50 + (k / 10 * 10) as u8)).collect()
}

fn sample(annexb: &[u8]) -> Vec<u8> {
    h264_core::nal::annexb_units(annexb).iter().flat_map(|u| [&(u.len() as u32).to_be_bytes()[..], u].concat()).collect()
}

fn decoder_of(sets: &[u8]) -> Decoder {
    let mut d = Decoder::with_budget(Budget::for_host_of(64 << 20));
    d.decode_annexb(sets).unwrap();
    d.end_access_unit();
    assert_eq!((d.take_lost(), d.lost_pictures()), (None, 0));
    d
}

fn decoder() -> Decoder {
    decoder_of(&sets())
}

fn grey(f: &Frame) -> (i64, u8) {
    (f.tag, if f.planes[0].iter().all(|&v| v == f.planes[0][0]) { f.planes[0][0] } else { 0 })
}

/// The film, a picture a sample: what is shown (the picture's place in the film as given, its luma, 0 if it has more than one) and which calls failed.
fn play(d: &mut Decoder, film: &[(i64, Vec<u8>)]) -> (Vec<(i64, u8)>, Vec<i64>) {
    let (mut shown, mut failed) = (Vec::new(), Vec::new());
    for (tag, data) in film {
        d.set_tag(*tag);
        if d.decode_sample(&sample(data)).is_err() {
            failed.push(*tag);
        }
        shown.extend(d.take_frames().iter().map(grey));
    }
    d.flush();
    shown.extend(d.take_frames().iter().map(grey));
    (shown, failed)
}

#[test]
fn a_torn_picture_costs_its_run_and_no_more() {
    let torn = |k: i64| if k % 10 == 0 { idr((k / 10) as u32 % 2, 9, 2) } else { copy(k as u32 % 10, 2) };
    let cut = |mut u: Vec<u8>| {
        u.truncate(u.len() / 2);
        u
    };
    // (what, the lost picture, all that are lost)
    for (what, at, lost) in [("mid-group", 13, 13..20), ("an IDR", 10, 10..20), ("the first of all", 0, 0..10), ("the last of a group", 19, 19..20), ("the last of all", 29, 29..30)] {
        for way in 0..3 {
            let mut f = film(3);
            f[at as usize].1 = match way {
                0 => torn(at),
                1 if at % 10 == 0 => cut(f[at as usize].1.clone()),
                1 => continue,
                _ => raw(f[at as usize].1[4], &[0x80]), // its header cannot be read
            };
            let mut d = decoder();
            let (shown, failed) = play(&mut d, &f);
            assert_eq!(shown, whole((0..30).filter(|k| !lost.contains(k))), "{what}, {way}");
            assert_eq!(failed, lost.clone().collect::<Vec<_>>(), "{what}, {way}: every lost picture's call says so");
            assert_eq!((d.lost_pictures(), d.goes_on()), (lost.clone().count() as u64, true), "{what}, {way}");
        }
    }
    // lengths that are wrong
    let f = film(3);
    let mut d = decoder();
    let mut shown = play(&mut d, &f[..10]).0;
    assert!(d.decode_sample(&[0, 0, 0, 9, 1]).is_err());
    shown.extend(play(&mut d, &f[11..]).0);
    assert_eq!((shown, d.lost_pictures()), (whole((0..10).chain(20..30)), 10));
}

/// Coded 0 4 2 1 3 8, shown 0 1 2 3 4 8, and 5 to 7 are not there: what takes no block of the lost ones is shown.
#[test]
fn only_what_needs_a_lost_picture_is_lost() {
    let p = |head, slice, frame_num, order: u32| Pic { head, slice, frame_num, order: order * 2, first: 0, id: 0 };
    let group = |torn: i64| {
        let n = |k| if k == torn { 2 } else { 4 };
        vec![
            (0, idr(0, 50, n(0))),
            (4, slice(p(0x61, 5, 1, 4), Mbs::Copy(n(4)))),
            (2, slice(p(0x61, 6, 2, 2), Mbs::Copy(n(2)))),
            (1, slice(p(0x01, 6, 3, 1), Mbs::Copy(n(1)))),
            (3, slice(p(0x01, 6, 3, 3), Mbs::Copy(n(3)))),
            (8, slice(p(0x61, 5, 3, 8), Mbs::Own(90, n(8)))),
            (9, slice(p(0x61, 5, 4, 9), Mbs::Copy(n(9)))),
        ]
    };
    // 1 is between 0 and 2, 3 between 2 and 4; 8 takes no block of another picture
    for (torn, want) in [
        (99, vec![0, 1, 2, 3, 4, 8, 9]),
        (1, vec![0, 2, 3, 4, 8, 9]),
        (3, vec![0, 1, 2, 4, 8, 9]),
        (2, vec![0, 4, 8, 9]),
        (4, vec![0, 8, 9]),
        (0, vec![8, 9]),
        (8, vec![0, 1, 2, 3, 4]),
    ] {
        let mut d = decoder();
        let (shown, failed) = play(&mut d, &group(torn));
        assert_eq!(shown, want.iter().map(|&k| (k, if k < 8 { 50 } else { 90 })).collect::<Vec<_>>(), "torn {torn}");
        assert_eq!((failed.len(), d.lost_pictures()), (7 - want.len(), 7 - want.len() as u64), "torn {torn}");
    }
    // one that no other needs, its header not read: it costs itself
    let mut f = group(99);
    f[3].1 = raw(0x01, &[0x80]);
    assert_eq!(play(&mut decoder(), &f).0.len(), 6);
}

/// Pictures that are not in the file show as a gap in frame_num: where the stream allows none, no older picture answers for a missing one.
#[test]
fn a_gap_nobody_allowed_loses_what_needs_a_picture() {
    let mut f = film(3);
    f.drain(13..15);
    let mut d = decoder();
    assert_eq!(play(&mut d, &f), (whole((0..13).chain(20..30)), (15..20).collect()));
    assert_eq!(d.lost_pictures(), 5);
    // so many that frame_num is an old picture's again, all of them seen and unread
    let mut f = vec![(0, idr(0, 50, 4))];
    f.extend((1..60).map(|k| (k, if (4..36).contains(&k) { raw(0x61, &[0x80]) } else { copy(k as u32 % 16, 4) })));
    f.push((60, idr(1, 80, 4)));
    let mut d = decoder();
    assert_eq!(play(&mut d, &f).0, [(0, 50), (1, 50), (2, 50), (3, 50), (60, 80)]);
    assert_eq!(d.lost_pictures(), 56);
    // where gaps are allowed, the frames of the gap are blank, and one that is predicted from them is lost; one that is not is shown
    let mut d = decoder_of(&sets_with(true));
    let own = slice(Pic { head: 0x61, slice: 5, frame_num: 7, order: 14, first: 0, id: 0 }, Mbs::Own(70, 4));
    let f = [(0, idr(0, 50, 4)), (4, copy(4, 4)), (7, own), (8, copy(8, 4))];
    assert_eq!(play(&mut d, &f), (vec![(0, 50), (7, 70), (8, 70)], vec![4]));
}

/// A film entered at a picture that is no IDR one (a recovery point): it is shown, and what is shown before it and needs pictures from before the
/// entry is passed over without a word.
#[test]
fn a_film_may_be_entered_at_a_picture_that_is_no_idr() {
    let p = |head, slice, frame_num, order: u32| Pic { head, slice, frame_num, order: order * 2, first: 0, id: 0 };
    let own = slice(p(0x61, 7, 5, 9), Mbs::Own(70, 4));
    let lead = slice(p(0x01, 6, 6, 8), Mbs::Copy(4));
    let next = slice(p(0x61, 5, 6, 12), Mbs::Copy(4));
    let mut d = decoder();
    assert_eq!(play(&mut d, &[(9, own.clone()), (8, lead), (12, next)]), (vec![(9, 70), (12, 70)], vec![]));
    assert_eq!(d.lost_pictures(), 0);
    // in the middle of a group that lost its first picture it brings the film back
    let mut f = film(1);
    f[2].1 = raw(0x61, &[0x80]);
    f[5].1 = slice(p(0x61, 7, 5, 5), Mbs::Own(70, 4));
    let mut d = decoder();
    assert_eq!(play(&mut d, &f), ([whole(0..2), (5..10).map(|k| (k, 70)).collect()].concat(), vec![2, 3, 4]));
}

/// A film with intra refresh: one IDR picture, and then recovery points behind which a part of each picture is made anew. A loss is held up to the picture
/// the recovery point names, which is whole again; without one nothing comes back.
#[test]
fn intra_refresh_brings_a_film_back() {
    let part = |frame_num: u32, at: u32| slice(Pic { head: 0x61, slice: 5, frame_num: frame_num % 16, order: 2 * frame_num, first: 0, id: 0 }, Mbs::One(50, at));
    let recovery = |n: u32| {
        let mut b = Bits::default();
        b.ue(n).u(4, 0b1000).align();
        raw(0x06, &[&[6, b.0.len() as u8][..], &b.0, &[0x80]].concat())
    };
    let film = |points: bool| -> Vec<(i64, Vec<u8>)> {
        let one = |k: i64| match k {
            0 => idr(0, 50, 4),
            k if k % 8 == 0 && points => [recovery(3), part(k as u32, 0)].concat(),
            k if k % 8 < 4 => part(k as u32, k as u32 % 8),
            k => slice(Pic { head: 0x61, slice: 5, frame_num: k as u32 % 16, order: 2 * k as u32, first: 0, id: 0 }, Mbs::Copy(4)),
        };
        (0..40).map(|k| (k, one(k))).collect()
    };
    let places = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
    assert_eq!(play(&mut decoder(), &film(true)), (places(0..40), vec![]));
    for (what, bad) in [("torn", slice(Pic { head: 0x61, slice: 5, frame_num: 13, order: 26, first: 0, id: 0 }, Mbs::Own(9, 2))), ("unread", raw(0x61, &[0x80]))] {
        let mut f = film(true);
        f[13].1 = bad.clone();
        let mut d = decoder();
        assert_eq!(play(&mut d, &f), ([places(0..13), places(19..40)].concat(), (13..19).collect()), "{what}");
        assert_eq!(d.lost_pictures(), 6, "{what}");
        // a second loss before it is whole again: the next point
        f[18].1 = bad.clone();
        let (shown, _) = play(&mut decoder(), &f);
        assert_eq!(shown, [places(0..13), places(27..40)].concat(), "{what} twice");
        let mut f = film(false);
        f[13].1 = bad;
        assert_eq!(play(&mut decoder(), &f).0, places(0..13), "{what}, no points");
    }
}

/// Two halves of different pictures are never shown as one, but for the case every rule allows: one sample with two IDR pictures of one id.
#[test]
fn halves_of_two_pictures_are_not_joined() {
    let half = |id, first, v| slice(Pic { head: 0x65, slice: 7, frame_num: 0, order: 0, first, id }, Mbs::Own(v, 2));
    let p_half = |frame_num, first| slice(Pic { head: 0x61, slice: 5, frame_num, order: 2 * frame_num, first, id: 0 }, Mbs::Copy(2));
    let both = |a: Vec<u8>, b: Vec<u8>| [a, b].concat();
    let cases = [
        ("whole ones", vec![both(half(0, 0, 50), half(0, 2, 50)), both(half(1, 0, 70), half(1, 2, 70))], vec![50, 70], 0),
        ("a sample each", vec![half(0, 0, 50), half(0, 2, 70), idr(1, 90, 4)], vec![90], 2),
        ("one sample, two ids", vec![both(half(0, 0, 50), half(1, 2, 70)), idr(0, 90, 4)], vec![90], 2),
        ("one sample, the second whole", vec![[half(0, 0, 50), half(1, 0, 70), half(1, 2, 70)].concat()], vec![70], 1),
        ("one sample, one id", vec![both(half(0, 0, 50), half(0, 2, 70))], vec![0], 0),
        ("no IDR ones", vec![idr(0, 50, 4), both(p_half(1, 0), p_half(2, 2)), idr(1, 90, 4)], vec![50, 90], 2),
    ];
    for (what, samples, want, lost) in cases {
        for by_length in [true, false] {
            let mut d = decoder();
            for s in &samples {
                if by_length {
                    let _ = d.decode_sample(&sample(s));
                } else {
                    let _ = d.decode_annexb(s);
                    d.end_access_unit();
                    let _ = d.take_lost();
                }
            }
            d.flush();
            let shown: Vec<u8> = d.take_frames().iter().map(|f| grey(f).1).collect();
            assert_eq!((shown, d.lost_pictures()), (want.clone(), lost), "{what}, by length {by_length}");
        }
    }
}

/// The film through one of the two roads into the decoder, the sample at `at` being `odd` (its form with lengths, and with start codes): which calls
/// failed, what was shown, and how many pictures were lost.
fn over(odd: &(&str, Vec<u8>, Vec<u8>), at: i64, by_length: bool) -> (Vec<i64>, Vec<(i64, u8)>, u64) {
    let mut d = decoder();
    let (mut failed, mut shown) = (Vec::new(), Vec::new());
    for (tag, data) in &film(3) {
        d.set_tag(*tag);
        if road(&mut d, by_length, if *tag == at { &odd.1 } else { &[] }, if *tag == at { &odd.2 } else { data }, *tag == at).is_err() {
            failed.push(*tag);
        }
        shown.extend(d.take_frames().iter().map(grey));
    }
    d.flush();
    shown.extend(d.take_frames().iter().map(grey));
    (failed, shown, d.lost_pictures())
}

/// One sample: by lengths `lengths` if it is given as such, else `codes` with its start codes made lengths.
fn road(d: &mut Decoder, by_length: bool, lengths: &[u8], codes: &[u8], given: bool) -> h264_core::Result<()> {
    if by_length {
        return d.decode_sample(&if given { lengths.to_vec() } else { sample(codes) });
    }
    let r = d.decode_annexb(codes);
    d.end_access_unit();
    r.and(d.take_lost().map_or(Ok(()), Err))
}

/// A sample that has bytes, no slice, and anything in it that is not a well-formed unit of another kind, is a lost picture, on both roads. Nothing
/// before it is a reference behind it, for it may have been an IDR picture.
#[test]
fn a_sample_without_a_picture_is_a_lost_one() {
    let two = |a: &[u8], b: &[u8]| [a, b].concat();
    let garbage: Vec<u8> = (0..300u32).map(|k| (k * 167 + 91) as u8 | 1).collect();
    let both = |what, u: Vec<u8>| (what, sample(&u), u);
    let bad = [
        ("zeros", vec![0; 512], vec![0; 512]),
        ("zeros, not a whole number of lengths", vec![0; 511], vec![0; 511]),
        ("garbage", garbage.clone(), garbage.clone()),
        both("a unit of a type nobody knows", raw(0x38, &[0x80])),
        both("a slice under a reserved type", raw(0x36, &copy(3, 4)[5..])),
        both("forbidden_zero_bit", raw(0x86, &[1, 0, 0x80])),
        both("a parameter set that fails", raw(0x67, &[0xff])),
        ("parameter sets, then zeros where the picture was", two(&sample(&sets()), &[0; 512]), two(&sets(), &raw(0x38, &[0x80]))),
        ("garbage before a supplement", two(&sample(&raw(0x38, &[0x80])), &sample(&raw(0x06, &[0x80]))), two(&[7; 40], &raw(0x06, &[0x80]))),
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

/// A sample of nothing but well-formed units that are no picture's, or of no bytes at all, is no loss: it shows nothing and says nothing, and the next
/// picture still finds its reference. Where a picture is truly missing there, the gap says so.
#[test]
fn a_sample_that_is_rightly_no_picture_costs_nothing() {
    let good = [
        ("nothing", vec![]),
        ("parameter sets", sets()),
        ("a supplement", raw(0x06, &[5, 1, 9, 0x80])),
        ("a delimiter", raw(0x09, &[0xF0])),
        ("filler", raw(0x0C, &[0xff, 0xff, 0x80])),
        ("an end of the sequence", raw(0x0A, &[])),
        ("all of them", [raw(0x09, &[0xF0]), sets(), raw(0x06, &[5, 1, 9, 0x80]), raw(0x0C, &[0xff, 0x80])].concat()),
    ];
    for (what, codes) in good {
        for by_length in [true, false] {
            let (mut d, mut shown) = (decoder(), Vec::new());
            for (tag, data) in &film(3) {
                d.set_tag(-1);
                assert_eq!(road(&mut d, by_length, &[], &codes, false), Ok(()), "{what} before {tag}, by length {by_length}");
                d.set_tag(*tag);
                assert_eq!(road(&mut d, by_length, &[], data, false), Ok(()), "{tag} behind {what}, by length {by_length}");
                shown.extend(d.take_frames().iter().map(grey));
            }
            d.flush();
            shown.extend(d.take_frames().iter().map(grey));
            assert_eq!((shown, d.lost_pictures()), (whole(0..30), 0), "{what}, by length {by_length}");
            assert_eq!(over(&(what, sample(&codes), codes.clone()), 13, by_length), ((14..20).collect(), whole((0..13).chain(20..30)), 6), "{what} for 13");
        }
    }
    let mut d = decoder();
    for _ in 0..LOST_RUN + 9 {
        assert_eq!(d.decode_sample(&[]), Ok(()));
    }
    assert_eq!((d.goes_on(), d.lost_pictures()), (true, 0));
    // a chunk without units behind one that has a slice
    for chunk in [&[][..], &[0; 9], &[7; 9]] {
        let mut d = decoder();
        d.decode_annexb(&idr(0, 50, 4)).unwrap();
        d.decode_annexb(chunk).unwrap();
        d.end_access_unit();
        assert_eq!((d.take_lost(), d.lost_pictures()), (None, 0));
    }
}

/// Every picture torn: nothing is shown, no more and more is held, and past the bound the film is said to be over. A good IDR behind it is shown.
#[test]
fn a_film_torn_all_through_has_an_end() {
    let mut d = decoder();
    let mut held = 0;
    for k in 0..=LOST_RUN {
        assert!(d.goes_on(), "{k}");
        let data = if k % 10 == 0 { idr((k / 10 % 2) as u32, 9, 2) } else { copy(k as u32 % 10, 2) };
        assert!(d.decode_sample(&sample(&data)).is_err());
        assert!(d.take_frames().is_empty());
        if k == 29 {
            held = d.held_bytes();
        }
        assert!(k < 30 || d.held_bytes() <= held, "{k}");
    }
    assert_eq!((d.goes_on(), d.lost_pictures()), (false, LOST_RUN + 1));
    assert_eq!(d.shown_size(), Some((32, 32)));
    d.set_tag(7);
    assert_eq!(d.decode_sample(&sample(&idr(1, 80, 4))), Ok(()));
    d.flush();
    assert_eq!((d.take_frames().iter().map(grey).collect::<Vec<_>>(), d.goes_on()), (vec![(7, 80)], true));
}
