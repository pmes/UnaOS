// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10966: hevc_core's rule for a film with a lost picture, in H.264: it goes on. The lost one and what predicts from it are not shown, everything
//! else is, with its own samples.

use h264_core::{Budget, Decoder, Frame, Refused};

#[path = "common/film.rs"]
mod kit;
use kit::{Bits, Mbs, Pic, raw, sets, sets_of, sets_with, slice, slice_with};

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
            assert_eq!(d.lost_pictures(), lost.clone().count() as u64, "{what}, {way}");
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

fn p(head: u8, slice: u32, frame_num: u32, order: u32) -> Pic {
    Pic { head, slice, frame_num: frame_num % 16, order: order * 2, first: 0, id: 0 }
}

fn recovery(n: u32) -> Vec<u8> {
    let mut b = Bits::default();
    b.ue(n).u(4, 0b1000).align();
    raw(0x06, &[&[6, b.0.len() as u8][..], &b.0, &[0x80]].concat())
}

/// One IDR picture, and then, with `points`, a recovery point every eighth picture, behind which it and the three after it each make a part anew.
fn refresh(points: bool) -> Vec<(i64, Vec<u8>)> {
    let part = |k: u32, at: u32| slice(p(0x61, 5, k, k), Mbs::One(50, at));
    let one = |k: u32| match k {
        0 => idr(0, 50, 4),
        k if k % 8 == 0 && points => [recovery(3), part(k, 0)].concat(),
        k if k % 8 < 4 => part(k, k % 8),
        k => slice(p(0x61, 5, k, k), Mbs::Copy(4)),
    };
    (0..40).map(|k| (k, one(k as u32))).collect()
}

/// Every picture makes a quarter anew over the one before, and a point stands at every eighth that names the `count`th behind it: refreshes that overlap
/// from 8 on. `dropped`: the picture right before such a point is not in the file, and none refers to it (gaps are allowed).
fn overlapping(total: u32, count: u32, dropped: &dyn Fn(u32) -> bool) -> Vec<(i64, Vec<u8>)> {
    let one = |k: u32| {
        let back = (k > 1 && dropped(k - 1)).then_some(2);
        let part = slice_with(p(0x61, 5, k % 16, 2 * k % 256), Mbs::One(50, k % 4), back, &[]);
        if k == 0 { idr(0, 50, 4) } else if k % 8 == 0 { [recovery(count), part].concat() } else { part }
    };
    (0..total).filter(|&k| !dropped(k)).map(|k| (k as i64, one(k))).collect()
}

/// A refresh goes on though the next begins before its end, and a gap no picture misses stands before that one: at a seek, at the film's beginning and
/// behind a loss.
#[test]
fn a_refresh_goes_on_over_the_beginning_of_the_next() {
    for count in [3, 7, 12, 15] {
        for all in [true, false] {
            let dropped = |k: u32| k > 0 && k % 8 == 7 && (all || k == 23);
            let f = overlapping(400, count, &dropped);
            let at = f.iter().position(|x| x.0 == 16).unwrap();
            // the pictures at 23 and 31 are not in the file; the refresh is `count` numbers long, and each of these has one
            let right = |from: i64| f.iter().map(|x| (x.0, 50)).filter(|x| x.0 >= from).collect::<Vec<_>>();
            for sought in [false, true] {
                let mut d = decoder_of(&sets_with(true));
                if sought {
                    let _ = play(&mut d, &f[..12]);
                    d.reset();
                }
                let shown = play(&mut d, &f[at..]).0;
                let named = 16 + count as i64 + i64::from(all && count == 15 && dropped(31));
                assert_eq!(shown, right(named), "count {count}, all {all}, sought {sought}");
                let before = f[at..].iter().filter(|x| x.0 < named).count() as u64;
                assert_eq!((d.lost_pictures(), d.lead_in_pictures()), (0, before), "count {count}, all {all}, sought {sought}");
            }
            // a loss behind the point at 8 is mended by the one at 16
            let mut g = f.clone();
            let i = f.iter().position(|x| x.0 == 13).unwrap();
            g[i].1 = raw(0x61, &[0x80]);
            let mut d = decoder_of(&sets_with(true));
            let shown = play(&mut d, &g).0;
            let named = 16 + count as i64 + i64::from(all && count == 15);
            assert_eq!(shown, right(0).into_iter().filter(|x| !(13..named).contains(&x.0)).collect::<Vec<_>>(), "count {count}, all {all}, a loss");
        }
    }
}

/// A picture that is truly missing right before a point ends the refreshes that began before it, and not the point's own.
#[test]
fn a_loss_before_an_overlapping_point_costs_that_ones_refresh() {
    for (count, gone, back) in [(3, 15, 19), (7, 15, 23), (12, 15, 28), (12, 23, 36)] {
        let mut f = overlapping(200, count, &|_| false);
        f.remove(gone);
        let mut d = decoder_of(&sets_with(true));
        let want: Vec<_> = (0..200).filter(|k| !(gone as i64..back).contains(k)).map(|k| (k, 50)).collect();
        assert_eq!((play(&mut d, &f).0, d.lost_pictures()), (want, back as u64 - gone as u64 - 1), "count {count}, {gone} gone");
    }
}

/// D.2.8: a recovery_frame_cnt of 0 says that the picture is right by itself. Made of intra blocks, though its slices are P ones, it begins a film.
#[test]
fn a_film_may_begin_at_a_p_picture_of_intra_blocks() {
    for first in [0u32, 9] {
        for point in [true, false] {
            let own = slice(p(0x61, 5, first, 0), Mbs::Own(50, 4));
            let mut f = vec![(0, if point { [recovery(0), own].concat() } else { own })];
            f.extend((1..40).map(|k| (k as i64, slice(p(0x61, 5, (first + k) % 16, 2 * k), Mbs::Copy(4)))));
            let mut d = decoder();
            assert_eq!((play(&mut d, &f).0, d.lost_pictures()), ((0..40).map(|k| (k, 50)).collect(), 0), "frame_num {first}, a point {point}");
        }
    }
}

/// The recovery point names a reference picture. One before it that is none has the same frame_num, and is not whole yet.
#[test]
fn the_picture_a_recovery_point_names_is_a_reference() {
    let mut f = refresh(true);
    f[13].1 = raw(0x61, &[0x80]);
    f.insert(19, (100, slice(Pic { order: 37, ..p(0x01, 5, 19, 0) }, Mbs::Copy(4))));
    let mut d = decoder();
    let (shown, failed) = play(&mut d, &f);
    assert_eq!(shown, (0..13).chain(19..40).map(|k| (k, 50)).collect::<Vec<_>>());
    assert_eq!((failed, d.lost_pictures()), ((13..19).chain([100]).collect(), 7));
}

/// A film that begins at a recovery point, or is entered there by a seek: shown from the picture on that the point names, and nothing before it is
/// called lost, for nobody was to see it. A picture that is lost there costs what it does anywhere.
#[test]
fn a_film_may_be_entered_where_a_refresh_begins() {
    for at in [8, 16, 24] {
        for sought in [false, true] {
            let mut d = decoder();
            if sought {
                assert_eq!(play(&mut d, &refresh(true)[..5]).0.len(), 5);
                d.reset();
            }
            let whole = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
            assert_eq!(play(&mut d, &refresh(true)[at..]), (whole(at as i64 + 3..40), vec![]), "at {at}, sought {sought}");
            assert_eq!((d.lost_pictures(), d.lead_in_pictures()), (0, 3), "at {at}, sought {sought}: three are not shown, and none is lost");
            d.reset();
            let mut f = refresh(true);
            f[at + 1].1 = raw(0x61, &[0x80]);
            let (shown, failed) = play(&mut d, &f[at..]);
            assert_eq!((shown, failed.len(), d.lost_pictures()), (whole(at as i64 + 11..40), 10, 10), "at {at}, sought {sought}, the next one unread");
            assert_eq!(d.lead_in_pictures(), 4);
        }
    }
    // a B picture shown before the named one is passed over too, though decoded behind it
    let mut f = refresh(true)[8..12].to_vec();
    f[3].1 = slice(p(0x61, 5, 11, 12), Mbs::One(50, 3));
    f.push((100, slice(p(0x01, 6, 12, 11), Mbs::Copy(4))));
    f.push((101, slice(p(0x01, 5, 12, 13), Mbs::Copy(4))));
    let mut d = decoder();
    assert_eq!(play(&mut d, &f), (vec![(11, 50), (101, 50)], vec![]));
    assert_eq!((d.lost_pictures(), d.lead_in_pictures()), (0, 4));
}

/// Behind a refresh that is over, a picture that takes a frame of an allowed gap takes one that was never there: it is lost, and counted, and the next
/// refresh brings the film back. The refresh is a film's entry, or what ends an earlier loss.
#[test]
fn a_gap_behind_a_refresh_is_not_shown_as_right() {
    let whole = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
    for entered in [true, false] {
        let mut f = refresh(true);
        f[5].1 = raw(0x61, &[0x80]);
        f.drain(13..15);
        f.drain(..if entered { 8 } else { 0 });
        let mut d = decoder_of(&sets_with(true));
        let (shown, failed) = play(&mut d, &f);
        assert_eq!(shown, [whole(if entered { 11..13 } else { 0..5 }), whole(if entered { 19..19 } else { 11..13 }), whole(19..40)].concat(), "entered {entered}");
        assert_eq!((failed, d.lost_pictures()), (if entered { (15..19).collect() } else { (5..11).chain(15..19).collect() }, if entered { 4 } else { 10 }), "entered {entered}");
    }
}

/// So INSIDE a refresh: what should have been made anew there is not in the file, and the picture the point names is not right.
#[test]
fn a_gap_inside_a_refresh_is_not_shown_as_right() {
    let whole = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
    for (gone, lead_in) in [(10, 2), (11, 3)] {
        for entered in [true, false] {
            let mut f = refresh(true);
            f[5].1 = raw(0x61, &[0x80]);
            f.remove(gone);
            f.drain(..if entered { 8 } else { 0 });
            let mut d = decoder_of(&sets_with(true));
            let (shown, failed) = play(&mut d, &f);
            let behind = gone as i64 + 1..19;
            assert_eq!(shown, [whole(0..if entered { 0 } else { 5 }), whole(19..40)].concat(), "{gone} gone, entered {entered}");
            let lost: Vec<i64> = if entered { behind.collect() } else { (5..gone as i64).chain(behind).collect() };
            assert_eq!((d.lost_pictures(), d.lead_in_pictures()), (lost.len() as u64, if entered { lead_in } else { 0 }), "{gone} gone, entered {entered}");
            assert_eq!(failed, lost, "{gone} gone, entered {entered}");
        }
    }
}

/// A refresh does not make a picture that is not held any other one: a block that names it is lost, from the picture the point names on.
#[test]
fn a_picture_that_is_not_held_is_not_another_one() {
    let whole = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
    // nothing is torn: 13 names the picture 4, which is gone from the window
    let mut f = refresh(true);
    f[13].1 = slice_with(p(0x61, 5, 13, 13), Mbs::Copy(4), Some(9), &[]);
    let mut d = decoder();
    assert_eq!((play(&mut d, &f), d.lost_pictures()), (([whole(0..13), whole(19..40)].concat(), (13..19).collect()), 6));
    // the named picture itself does
    let mut f = refresh(true);
    f[5].1 = raw(0x61, &[0x80]);
    f[11].1 = slice_with(p(0x61, 5, 11, 11), Mbs::Copy(4), Some(9), &[]);
    let mut d = decoder();
    assert_eq!((play(&mut d, &f), d.lost_pictures()), (([whole(0..5), whole(19..40)].concat(), (5..19).collect()), 14));
}

/// A picture missing just BEFORE a recovery point is what the point is for: who takes its frame in the refresh is not shown, and the named one is.
/// So before a second point, behind a refresh that is over.
#[test]
fn a_gap_before_a_recovery_point_is_mended_by_it() {
    let whole = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
    for (gone, point) in [(7..8, 8), (6..8, 8), (15..16, 16), (13..16, 16)] {
        for torn in [false, true] {
            let mut f = refresh(true);
            if torn {
                f[1].1 = raw(0x61, &[0x80]); // the first point ends this loss
            }
            f.drain(gone.clone());
            let mut d = decoder_of(&sets_with(true));
            let (shown, failed) = play(&mut d, &f);
            let good = |k: &i64| !gone.contains(&(*k as usize)) && !(point..point + 3).contains(k) && !(torn && (1..11).contains(k));
            assert_eq!(shown, whole(0..40).into_iter().filter(|s| good(&s.0)).collect::<Vec<_>>(), "{gone:?} gone, torn {torn}");
            assert_eq!(failed.len() as u64, d.lost_pictures(), "{gone:?} gone, torn {torn}");
            assert_eq!(failed, f.iter().map(|p| p.0).filter(|k| !good(k)).collect::<Vec<_>>(), "{gone:?} gone, torn {torn}");
        }
    }
}

/// A film entered at a refresh that does not end: what cannot be shown is told as its lead-in, all of it, and the named picture brings the film back,
/// however late it comes.
#[test]
fn a_refresh_without_an_end_is_a_lead_in_to_the_films_end() {
    let head = || (0, [recovery(3), slice(p(0x61, 5, 8, 8), Mbs::One(50, 0))].concat());
    // all at one number: 120 is what order counts of 8 bits have room for
    let film = |n: i64| std::iter::once(head()).chain((1..n).map(|k| (k, slice(p(0x01, 5, 9, 8 + k as u32), Mbs::Copy(4))))).collect::<Vec<_>>();
    let mut d = decoder();
    let mut f = film(120);
    let (shown, failed) = play(&mut d, &f);
    assert_eq!((shown.len(), failed.len(), d.lost_pictures(), d.lead_in_pictures()), (0, 0, 0, 120));
    let mut d = decoder();
    f.extend((9..16).map(|k| (2000 + k, slice(p(0x61, 5, k as u32, 120 + k as u32), Mbs::One(50, k as u32 % 4)))));
    let (shown, _) = play(&mut d, &f);
    assert_eq!((shown, d.lead_in_pictures(), d.lost_pictures()), ((2011..2016).map(|k| (k, 50)).collect(), 122, 0));
    // two numbers in turn, and none a reference, as no whole stream has: nobody can say whose loss they are
    let mut d = decoder();
    let f: Vec<_> = std::iter::once(head()).chain((1..1300).map(|k| (k, slice(p(0x01, 5, 8 + k as u32 % 2, 9 + k as u32 % 100), Mbs::Copy(4))))).collect();
    assert_eq!((play(&mut d, &f).0, d.lead_in_pictures() + d.lost_pictures()), (vec![], 1300));
}

/// What was not there where a film is entered is mid-level grey (H.264 D.2.8, NOTE 3): a stream may say that a picture is right by then but for a rest.
#[test]
fn what_is_not_there_at_a_films_entry_is_grey() {
    let mut f = refresh(true)[8..12].to_vec();
    f[3].1 = slice(p(0x61, 5, 11, 11), Mbs::Copy(4)); // the last stretch is made by none
    let mut d = decoder();
    for (_, data) in &f {
        let _ = d.decode_sample(&sample(data));
    }
    d.flush();
    let shown = d.take_frames();
    assert_eq!(shown.len(), 1);
    let at = |x: usize, y: usize| shown[0].planes[0][y * 32 + x];
    assert_eq!([at(0, 0), at(16, 0), at(0, 16), at(16, 16)], [50, 50, 50, 128]);
}

/// The blank frame a film entered at a refresh begins over is not the named picture's to take.
#[test]
fn the_named_picture_does_not_take_the_blank_frame() {
    let mut f = refresh(true)[8..].to_vec();
    f[3].1 = slice_with(p(0x61, 5, 11, 11), Mbs::Copy(4), Some(4), &[]);
    let mut d = decoder();
    let (shown, failed) = play(&mut d, &f);
    assert_eq!((shown, failed, d.lost_pictures()), ((19..40).map(|k| (k, 50)).collect(), (11..19).collect(), 8));
}

/// A long refresh with many pictures that are no references between its own is a lead-in to its end, however many those are.
#[test]
fn a_long_refresh_is_a_lead_in_to_its_end() {
    for (count, more) in [(3u32, 9u32), (15, 59), (15, 0)] {
        let mut f = Vec::new();
        for n in 0..count + 4 {
            let part = slice(p(0x61, 5, n, n * (more + 1)), if n < 4 { Mbs::One(50, n) } else { Mbs::Copy(4) });
            f.push((n as i64 * 1000, if n == 0 { [recovery(count), part].concat() } else { part }));
            f.extend((0..more).map(|k| ((n * 1000 + k + 1) as i64, slice(p(0x01, 5, n + 1, n * (more + 1) + k + 1), Mbs::Copy(4)))));
        }
        let mut d = decoder();
        let (shown, failed) = play(&mut d, &f);
        assert_eq!((failed.len(), d.lost_pictures()), (0, 0), "{count} numbers, {more} more each");
        assert!(shown.len() as u32 >= 4 * (more + 1), "{count} numbers, {more} more each");
        assert_eq!(d.lead_in_pictures(), (count * (more + 1)) as u64, "{count} numbers, {more} more each");
    }
}

/// `numbers` frame numbers of `each` pictures, one of them a reference, and a refresh of 15 numbers from every sixteenth on; pictures count from 0.
fn long_refreshes(numbers: u32, each: u32) -> Vec<(i64, Vec<u8>)> {
    let one = |k: u32| match (k / each, k % each) {
        (0, 0) => idr(0, 50, 4),
        (n, 0) => {
            let part = slice(p(0x61, 5, n, k), Mbs::One(50, n % 4));
            if n % 16 == 0 { [recovery(15), part].concat() } else { part }
        }
        (n, _) => slice(p(0x01, 5, n + 1, k), Mbs::Copy(4)),
    };
    (0..numbers * each).map(|k| (k as i64, one(k))).collect()
}

/// A film without damage has no loss by a seek, however many pictures lie between the point and the one it names. By D.2.8 and 7.4.3 those are up to
/// MaxFrameNum - 1 frame numbers, and as many pictures as the film likes at each.
#[test]
fn a_seek_loses_nothing_of_a_long_refresh() {
    let f = long_refreshes(40, 60);
    let mut d = decoder();
    for _ in 0..2 {
        let (shown, failed) = play(&mut d, &f[16 * 60..]);
        assert_eq!((shown.first(), shown.len(), failed.len()), (Some(&(31 * 60, 50)), 9 * 60, 0));
        d.reset();
    }
    assert_eq!((d.lost_pictures(), d.lead_in_pictures()), (0, 2 * 15 * 60));
}

/// One lost picture costs no more than up to the next whole refresh, though it takes the rest of one refresh and all of the next to be right again.
#[test]
fn one_loss_ends_with_the_next_whole_refresh() {
    for (at, back) in [(17, 47), (40, 63), (30, 47)] {
        let mut f = long_refreshes(70, 60);
        f[at * 60].1 = raw(0x61, &[0x80]);
        let mut d = decoder();
        let mut shown = Vec::new();
        for (tag, data) in &f {
            d.set_tag(*tag);
            let _ = d.decode_sample(&sample(data));
            shown.extend(d.take_frames().iter().map(grey));
        }
        d.flush();
        shown.extend(d.take_frames().iter().map(grey));
        let right = |r: std::ops::Range<usize>| r.map(|k| (k as i64, 50)).collect::<Vec<_>>();
        assert_eq!(shown, [right(0..at * 60), right(back * 60..70 * 60)].concat(), "{at} lost");
        assert_eq!(d.lost_pictures() as usize, (back - at) * 60);
    }
}

/// Where the refreshes are all torn, every picture behind the first tear is lost, to the next IDR one.
#[test]
fn a_film_whose_refreshes_are_all_torn_goes_on_to_the_next_idr() {
    let mut f = long_refreshes(200, 60);
    (1..200).filter(|n| n % 16 == 1).for_each(|n| f[n * 60].1 = raw(0x61, &[0x80]));
    f.push((99_999, idr(1, 80, 4)));
    let mut d = decoder();
    let shown = play(&mut d, &f).0;
    assert_eq!((shown.len(), shown.last(), d.lost_pictures()), (61, Some(&(99_999, 80)), 199 * 60));
}

/// A film whose one IDR picture and one recovery point are 700, 5,000 or 650 pictures on: one loss, whatever it is, costs the pictures up to there. What
/// is held meanwhile is no more than in the sound film.
#[test]
fn a_loss_ends_at_the_next_entry_however_far_it_is() {
    // (pictures, an IDR every, a recovery point at, the first whole one)
    for (n, every, point, back) in [(1400, 700, 0, 700), (5010, 5000, 0, 5000), (1400, 9000, 650, 665)] {
        let one = |k: u32| match k % every {
            0 => idr(k / every % 2, 50, 4),
            m => {
                let part = slice(p(0x61, 5, m % 16, 2 * m % 256), Mbs::One(50, m % 4));
                if point > 0 && m % point == 0 { [recovery(15), part].concat() } else { part }
            }
        };
        let film: Vec<_> = (0..n).map(|k| (k as i64, one(k))).collect();
        let most = |d: &mut Decoder, f: &[(i64, Vec<u8>)]| {
            let (mut held, mut shown) = (0, Vec::new());
            for (tag, data) in f {
                d.set_tag(*tag);
                let _ = d.decode_sample(&sample(data));
                shown.extend(d.take_frames().iter().map(grey));
                held = held.max(d.held_bytes());
            }
            d.flush();
            shown.extend(d.take_frames().iter().map(grey));
            (held, shown)
        };
        let whole = |r: std::ops::Range<u32>| r.map(|k| (k as i64, 50)).collect::<Vec<_>>();
        let mut d = decoder();
        let (held, shown) = most(&mut d, &film);
        assert_eq!((shown, d.lost_pictures()), (whole(0..n), 0));
        for way in 0..3 {
            let mut f = film.clone();
            match way {
                0 => drop(f.remove(6)),
                1 => f[6].1 = raw(0x61, &[0x80]),
                _ => f[6].1 = slice(p(0x61, 5, 6, 12), Mbs::Copy(2)),
            }
            let mut d = decoder();
            let (h, shown) = most(&mut d, &f);
            assert_eq!(shown, [whole(0..6), whole(back..n)].concat(), "an entry at {back}, way {way}");
            assert_eq!(d.lost_pictures(), (back - 6 - u32::from(way == 0)) as u64, "an entry at {back}, way {way}");
            assert!(h <= held, "an entry at {back}, way {way}: {h} held, {held} in the sound film");
        }
    }
}

/// In temporal direct prediction the co-located block's picture that is in no list is not another one either.
#[test]
fn temporal_direct_does_not_take_another_picture() {
    let mut f = refresh(true);
    f.truncate(11);
    f.push((11, slice(p(0x61, 5, 11, 11), Mbs::Own(80, 4))));
    f.push((12, slice_with(p(0x61, 5, 12, 13), Mbs::Copy(4), Some(3), &[]))); // all of it from 9
    let mut b = Bits::default();
    // a B slice of four skipped blocks, direct_spatial_mv_pred_flag 0
    b.ue(0).ue(6).ue(0).u(4, 13).u(8, 24).u(1, 0).u(1, 0).u(2, 0).ue(0).ue(4).u(1, 1).align();
    f.push((13, raw(0x01, &b.0)));
    let mut d = decoder();
    let (shown, failed) = play(&mut d, &f);
    assert_eq!((shown.iter().map(|s| s.0).collect::<Vec<_>>(), failed, d.lost_pictures()), ((0..13).collect(), vec![13], 1));
}

/// A film whose first pictures are not there begins at the first whole one, however late: behind an IDR picture, or a refresh. So behind a seek.
#[test]
fn a_film_without_its_first_picture_begins_at_the_next_entry() {
    for point in [650u32, 0] {
        let one = |k: u32| {
            let part = slice(p(0x61, 5, k % 16, 2 * k % 256), Mbs::One(50, k % 4));
            match k {
                650 if point > 0 => [recovery(15), part].concat(),
                650 => idr(0, 50, 4),
                _ => part,
            }
        };
        let film: Vec<_> = (30..700).map(|k| (k as i64, one(if point == 0 && k > 650 { k - 650 } else { k }))).collect();
        let back = if point > 0 { 665 } else { 650 };
        for gaps in [false, true] {
            let mut d = decoder_of(&sets_with(gaps));
            for sought in [false, true] {
                let before = d.lost_pictures();
                let shown = play(&mut d, &film).0;
                assert_eq!(shown, (back..700).map(|k| (k, 50)).collect::<Vec<_>>(), "point {point}, gaps {gaps}, sought {sought}");
                assert_eq!((d.lost_pictures() - before, d.lead_in_pictures()), (back as u64 - 30, 0), "point {point}, gaps {gaps}, sought {sought}");
                d.reset();
            }
        }
    }
}

/// Pictures that would be shown before a film's entry, and need one from before it, are none of the film from there on, however many they are.
#[test]
fn pictures_before_the_entry_are_passed_over() {
    let mut f = vec![(0, slice(p(0x61, 7, 5, 60), Mbs::Own(70, 4)))];
    f.extend((1..64).map(|k| (k, slice_with(p(0x01, 5, 6, 256 + 60 - k as u32), Mbs::Copy(4), Some(3), &[]))));
    let mut d = decoder();
    assert_eq!((play(&mut d, &f).0, d.lost_pictures()), (vec![(0, 70)], 0));
}

/// A refresh goes on over a picture that forgets all others and begins the numbers again.
#[test]
fn a_refresh_goes_on_over_new_numbers() {
    let mut f = refresh(true);
    f.truncate(9);
    f[5].1 = raw(0x61, &[0x80]);
    f.push((9, slice_with(p(0x61, 5, 9, 9), Mbs::One(50, 1), None, &[5])));
    f.extend((10..15).map(|k| (k, slice(p(0x61, 5, k as u32 - 9, k as u32 - 9), Mbs::One(50, k as u32 % 4)))));
    let mut d = decoder();
    assert_eq!((play(&mut d, &f), d.lost_pictures()), (((0..5).chain(11..15).map(|k| (k, 50)).collect(), (5..11).collect()), 6));
}

/// A recovery point is its own picture's: where that one is lost unread, the next is not taken for it.
#[test]
fn a_recovery_point_goes_with_its_picture() {
    let mut f = refresh(true);
    f[5].1 = raw(0x61, &[0x80]);
    f[8].1 = [recovery(3), raw(0x61, &[0x80])].concat();
    let mut d = decoder();
    assert_eq!(play(&mut d, &f), ((0..5).chain(19..40).map(|k| (k, 50)).collect(), (5..19).collect()));
    assert_eq!(d.lost_pictures(), 14);
}

/// A film entered at a picture that is no IDR one, and then one that forgets all others, whose order counts begin at 0 again: a loss behind that is one,
/// though its order count is below the entry's.
#[test]
fn a_loss_behind_new_order_counts_is_told() {
    let f = [
        (0, slice(p(0x61, 7, 5, 9), Mbs::Own(70, 4))),
        (1, slice_with(p(0x61, 7, 6, 12), Mbs::Own(90, 4), None, &[5])),
        (2, copy(1, 2)),
        (3, copy(2, 4)),
        (4, idr(0, 50, 4)),
    ];
    let mut d = decoder();
    assert_eq!((play(&mut d, &f), d.lost_pictures()), ((vec![(0, 70), (1, 90), (4, 50)], vec![2, 3]), 2));
}

/// Two pictures lost in one chunk of a byte stream, a delimiter between them, are two.
#[test]
fn two_losses_in_one_chunk_are_two() {
    let (delimiter, bad) = (raw(0x09, &[0xF0]), raw(0x61, &[0x80]));
    let mut d = decoder();
    d.decode_annexb(&idr(0, 50, 4)).unwrap();
    d.end_access_unit();
    assert!(d.decode_annexb(&[delimiter.clone(), bad.clone(), delimiter, bad].concat()).is_err());
    d.end_access_unit();
    assert_eq!(d.lost_pictures(), 2);
}

/// A lost picture that no other refers to needs no place, so it moves none out before its time.
#[test]
fn a_lost_picture_takes_no_place_in_a_full_buffer() {
    let group = |n: u32| {
        let of = |head, slice_type, frame_num, order| slice(p(head, slice_type, frame_num, order), Mbs::Copy(4));
        vec![(0, idr(0, 50, 4)), (8, of(0x61, 5, 1, 8)), (4, of(0x61, 6, 2, 4)), (2, of(0x61, 6, 3, 2)), (1, slice(p(0x01, 6, 4, 1), Mbs::Copy(n))), (3, of(0x01, 6, 4, 3))]
    };
    for (n, want) in [(4, vec![0, 1, 2, 3, 4, 8]), (2, vec![0, 2, 3, 4, 8])] {
        let mut d = decoder_of(&sets_of(false, Some((3, 4))));
        let (shown, _) = play(&mut d, &group(n));
        assert_eq!(shown, want.iter().map(|&k| (k, 50)).collect::<Vec<_>>());
        assert_eq!(d.lost_pictures(), 6 - want.len() as u64);
    }
}

/// Behind memory_management_control_operation 5 a picture has frame_num 0 (7.4.3): it is found by that.
#[test]
fn a_picture_that_forgets_the_others_has_number_0() {
    let f = [
        (0, idr(0, 50, 4)),
        (1, copy(1, 4)),
        (6, slice_with(p(0x61, 7, 2, 6), Mbs::Own(70, 4), None, &[5])),
        (7, slice(p(0x61, 7, 1, 1), Mbs::Own(90, 4))),
        (8, slice_with(p(0x61, 5, 2, 2), Mbs::Copy(4), Some(2), &[])),
    ];
    let mut d = decoder();
    assert_eq!(play(&mut d, &f), (vec![(0, 50), (1, 50), (6, 70), (7, 90), (8, 70)], vec![]));
}

/// A frame of a gap has no order count of type 0, so it is in no list of a B slice (8.2.4.2.3).
#[test]
fn a_frame_of_a_gap_is_in_no_list_of_a_b_slice() {
    let own = |k: u32, order| slice(p(0x61, 5, k, order), Mbs::Own(70, 4));
    let f = [(0, idr(0, 50, 4)), (8, own(3, 8)), (10, own(4, 10)), (1, slice(p(0x01, 6, 5, 1), Mbs::Copy(4)))];
    let mut d = decoder_of(&sets_with(true));
    assert_eq!(play(&mut d, &f), (vec![(0, 50), (1, 70), (8, 70), (10, 70)], vec![]));
}

/// A loss before an IDR picture that is missing itself: what waits is shown before what comes, whose order counts begin anew.
#[test]
fn a_gap_lets_what_waits_out_first() {
    let mut f = film(2);
    f.remove(10);
    let own = slice(p(0x61, 7, 4, 4), Mbs::Own(90, 4));
    f[13].1 = own;
    f.truncate(14);
    let (shown, _) = play(&mut decoder(), &f);
    assert_eq!(shown, [whole(0..10), vec![(14, 90)]].concat());
}

/// A film with intra refresh: one IDR picture, and then recovery points behind which a part of each picture is made anew. A loss is held up to the picture
/// the recovery point names, which is whole again; without one nothing comes back.
#[test]
fn intra_refresh_brings_a_film_back() {
    let places = |r: std::ops::Range<i64>| r.map(|k| (k, 50)).collect::<Vec<_>>();
    assert_eq!(play(&mut decoder(), &refresh(true)), (places(0..40), vec![]));
    for (what, bad) in [("torn", slice(Pic { head: 0x61, slice: 5, frame_num: 13, order: 26, first: 0, id: 0 }, Mbs::Own(9, 2))), ("unread", raw(0x61, &[0x80]))] {
        let mut f = refresh(true);
        f[13].1 = bad.clone();
        let mut d = decoder();
        assert_eq!(play(&mut d, &f), ([places(0..13), places(19..40)].concat(), (13..19).collect()), "{what}");
        assert_eq!(d.lost_pictures(), 6, "{what}");
        // a second loss before it is whole again: the next point
        f[18].1 = bad.clone();
        let (shown, _) = play(&mut decoder(), &f);
        assert_eq!(shown, [places(0..13), places(27..40)].concat(), "{what} twice");
        let mut f = refresh(false);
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
        both("a slice under type 0", raw(0x20, &copy(3, 4)[5..])),
        both("forbidden_zero_bit", raw(0x86, &[1, 0, 0x80])),
        both("a parameter set that fails", raw(0x67, &[0xff])),
        ("parameter sets, then zeros where the picture was", two(&sample(&sets()), &[0; 512]), two(&sets(), &raw(0x20, &[0x80]))),
        ("garbage before a supplement", two(&sample(&raw(0x20, &[0x80])), &sample(&raw(0x06, &[0x80]))), two(&[7; 40], &raw(0x06, &[0x80]))),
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

/// An entry picture that is not in its sample, where the group before kept its own IDR picture alone: the next picture's frame_num is 1 and fits, and no
/// field of it says that the picture there is the old one. It was shown over that; the file's mark says that there was another (SR10967's rule).
#[test]
fn a_marked_sample_without_a_picture_lets_go_of_the_old_ones() {
    let film: Vec<Vec<u8>> = (0..8u8).map(|k| if k % 2 == 0 { idr(k as u32 / 2 % 2, 50 + k, 4) } else { slice(Pic { head: 0x01, slice: 5, frame_num: 1, order: 2, first: 0, id: 0 }, Mbs::Copy(4)) }).collect();
    let run = |odd: Option<&(Vec<u8>, Vec<u8>)>, at: i64, by_length: bool, marks: bool| {
        let (mut d, mut shown) = (decoder(), Vec::new());
        for (k, data) in (0i64..).zip(&film) {
            d.set_tag(k);
            d.set_key(marks && k % 2 == 0);
            let own = (sample(data), data.clone());
            let (lengths, codes) = odd.filter(|_| k == at).unwrap_or(&own);
            if by_length {
                let _ = d.decode_sample(lengths);
            } else {
                let _ = d.decode_annexb(codes);
                d.end_access_unit();
                d.take_lost();
            }
            shown.extend(d.take_frames().iter().map(grey));
        }
        d.flush();
        shown.extend(d.take_frames().iter().map(grey));
        (shown, d.lost_pictures())
    };
    let good = |gone: i64| (0..8i64).filter(|k| k / 2 * 2 != gone).map(|k| (k, 50 + (k / 2 * 2) as u8)).collect::<Vec<_>>();
    let both = |u: Vec<u8>| (sample(&u), u);
    let zeros = (sample(&sets()), [sets(), vec![0; 64]].concat());
    for (what, odd) in [("nothing", both(vec![])), ("a supplement", both(raw(0x06, &[5, 1, 9, 0x80]))), ("parameter sets", both(sets())), ("parameter sets and zeros", zeros)] {
        for by_length in [true, false] {
            assert_eq!(run(None, 0, by_length, true), (good(-2), 0));
            for at in [0, 2, 4, 6] {
                assert_eq!(run(Some(&odd), at, by_length, true), (good(at), 2), "{what} for {at}, by length {by_length}");
            }
            // without a mark the next picture's number tells, for it is the one before's
            assert_eq!(run(Some(&odd), 4, by_length, false), (good(4), 1), "{what}, by length {by_length}");
        }
    }
}

/// The same behind a group of one picture: two marked samples in a row, the second empty. The next picture is not marked, so the file does not mark every
/// one, and the empty one was the first picture of a group.
#[test]
fn a_marked_sample_without_a_picture_behind_a_group_of_one() {
    for odd in [vec![], sample(&raw(0x06, &[5, 1, 9, 0x80])), sample(&sets())] {
        let mut d = decoder();
        let mut shown = Vec::new();
        for (k, (key, data)) in [(true, sample(&idr(0, 50, 4))), (true, odd), (false, sample(&copy(1, 4))), (false, sample(&copy(2, 4))), (true, sample(&idr(0, 60, 4))), (false, sample(&copy(1, 4)))].iter().enumerate() {
            (d.set_key(*key), d.set_tag(k as i64));
            assert_eq!(d.decode_sample(data).is_err(), k == 2 || k == 3, "{k}");
            shown.extend(d.take_frames().iter().map(grey));
        }
        d.flush();
        shown.extend(d.take_frames().iter().map(grey));
        assert_eq!((shown, d.lost_pictures()), (vec![(0, 50), (4, 60), (5, 60)], 3));
    }
}

/// What a film with marks shows, by place, which calls failed, and the count at its end.
fn keyed(d: &mut Decoder, f: &[(bool, Vec<u8>)]) -> (Vec<(i64, u8)>, Vec<usize>, u64) {
    let (mut shown, mut failed) = (Vec::new(), Vec::new());
    let before = d.lost_pictures();
    for (k, (key, data)) in f.iter().enumerate() {
        (d.set_key(*key), d.set_tag(k as i64));
        if d.decode_sample(&sample(data)).is_err() {
            failed.push(k);
        }
        shown.extend(d.take_frames().iter().map(grey));
    }
    d.flush();
    shown.extend(d.take_frames().iter().map(grey));
    (shown, failed, d.lost_pictures() - before)
}

/// An entry picture missing behind a group of one, and then a picture that a film can be entered at but that leaves the older ones in place: they do
/// not answer for the missing one.
#[test]
fn an_older_group_does_not_answer_behind_a_picture_that_leaves_it_in_place() {
    let own = || slice(p(0x61, 7, 1, 1), Mbs::Own(60, 4));
    let point = || [recovery(0), own()].concat();
    let takes = || slice_with(p(0x61, 5, 2, 2), Mbs::Copy(4), Some(2), &[]); // the missing picture's frame_num, 0
    for (what, odd) in [("nothing", vec![]), ("a supplement", raw(0x06, &[5, 1, 9, 0x80])), ("parameter sets", sets())] {
        for (key, entry) in [(false, own()), (true, own()), (false, point()), (true, point())] {
            if key && what == "parameter sets" {
                continue; // a marked entry picture behind marked sets is the sets' own
            }
            let mut f = vec![(true, idr(0, 50, 4)), (true, odd.clone()), (key, entry), (false, takes())];
            assert_eq!(keyed(&mut decoder(), &f), (vec![(0, 50), (2, 60)], vec![3], 2), "{what}, marked {key}");
            // the file is known not to mark every sample: what is empty is lost there and then
            f.splice(0..0, [(true, idr(1, 40, 4)), (false, copy(1, 4))]);
            let failed = if what == "parameter sets" { vec![5] } else { vec![3, 5] };
            assert_eq!(keyed(&mut decoder(), &f), (vec![(0, 40), (1, 40), (2, 50), (4, 60)], failed, 2), "{what}, marked {key}, mixed");
        }
        // a refresh takes what was before it
        let mut f = vec![(true, idr(0, 50, 4)), (true, odd.clone())];
        f.extend((1..6u32).map(|k| (false, [if k == 1 { recovery(3) } else { vec![] }, slice(p(0x61, 5, k, k), if k < 5 { Mbs::One(60, k - 1) } else { Mbs::Copy(4) })].concat())));
        let (shown, failed, lost) = keyed(&mut decoder(), &f);
        assert_eq!((shown.iter().map(|s| s.0).collect::<Vec<_>>(), failed, lost), (vec![0, 5, 6], vec![2, 3, 4], 4), "{what}, a refresh");
    }
}

/// A missing entry picture is counted, though nothing behind it is lost with it.
#[test]
fn a_missing_picture_is_counted_though_nothing_needs_it() {
    let own = || slice(p(0x61, 5, 1, 1), Mbs::Own(60, 4));
    let (first, next) = ((true, idr(0, 50, 4)), (false, copy(1, 4)));
    let empty = || (true, vec![]);
    for (what, f, lost) in [
        ("the next one takes nothing", vec![first.clone(), empty(), (false, own())], 1),
        ("an IDR picture without a mark is next", vec![first.clone(), empty(), (false, idr(1, 60, 4))], 1),
        ("marks that mean something, an IDR picture next", vec![first.clone(), next.clone(), first.clone(), empty(), (true, idr(1, 60, 4))], 1),
        ("marks that mean something, the last sample", vec![first.clone(), next.clone(), first.clone(), empty()], 1),
        // the limit: it may be a file that marks every sample
        ("an IDR picture with a mark is next", vec![first.clone(), empty(), (true, idr(1, 60, 4))], 0),
        ("the last sample", vec![first.clone(), empty()], 0),
    ] {
        let (shown, _, n) = keyed(&mut decoder(), &f);
        assert_eq!((shown.len(), n), (f.len() - 1, lost), "{what}");
    }
}

/// Whether a file marks every sample is known for good, over a seek too.
#[test]
fn what_the_marks_mean_is_kept_over_a_seek() {
    let i = || slice(p(0x61, 7, 1, 1), Mbs::Own(60, 4));
    let head = |key| vec![(true, idr(0, 50, 4)), (key, copy(1, 4))];
    for back in [false, true] {
        // a picture that is no entry one was marked: an empty sample is nothing, whatever comes behind it
        let mut d = decoder();
        assert_eq!(keyed(&mut d, &head(true)).2, 0);
        if back {
            d.reset();
        }
        let f = [(true, idr(1, 70, 4)), (true, vec![]), (true, i()), (true, slice_with(p(0x61, 5, 2, 2), Mbs::Copy(4), Some(2), &[]))];
        assert_eq!(keyed(&mut d, &f), (vec![(0, 70), (2, 60), (3, 70)], vec![], 0), "every one marked, set back {back}");
        // one was not marked: an empty one is lost at its own time
        let mut d = decoder();
        assert_eq!(keyed(&mut d, &head(false)).2, 0);
        if back {
            d.reset();
        }
        assert_eq!(keyed(&mut d, &f), (vec![(0, 70), (2, 60)], vec![1, 3], 2), "not every one marked, set back {back}");
    }
    // only entry ones so far: it waits, and a marked picture that is none tells
    let mut d = decoder();
    assert_eq!(keyed(&mut d, &[(true, idr(0, 50, 4))]).2, 0);
    d.reset();
    d.set_key(true);
    assert_eq!((d.decode_sample(&[]), d.lost_pictures()), (Ok(()), 0));
}

/// SR10967: what a film's marks say holds though the last marked picture was no entry one, if others are not marked: a file may mark where a gradual
/// refresh begins. And sets with a mark of their own before a picture that needs nothing are that one's.
#[test]
fn a_marked_picture_that_is_no_entry_does_not_end_the_marks() {
    let f = [(true, idr(0, 40, 4)), (false, copy(1, 4)), (true, idr(1, 50, 4)), (true, copy(1, 4)), (true, vec![]), (false, copy(1, 4))];
    assert_eq!(keyed(&mut decoder(), &f), (vec![(0, 40), (1, 40), (2, 50), (3, 50)], vec![5], 2));
    let own = || slice(p(0x61, 7, 1, 1), Mbs::Own(60, 4));
    for back in [false, true] {
        let mut d = decoder();
        if back {
            assert_eq!(keyed(&mut d, &[(true, idr(0, 50, 4)), (false, copy(1, 4))]).2, 0);
            d.reset();
        }
        assert_eq!(keyed(&mut d, &[(true, sets()), (false, own()), (false, copy(2, 4))]), (vec![(1, 60), (2, 60)], vec![], 0), "at the start, set back {back}");
    }
    assert_eq!(keyed(&mut decoder(), &[(true, idr(0, 50, 4)), (false, copy(1, 4)), (true, sets()), (false, idr(1, 60, 4))]), (vec![(0, 50), (1, 50), (3, 60)], vec![], 0));
}

/// SR10967: a missing entry picture is counted with the next that is lost, or by a seek, whichever is first.
#[test]
fn a_missing_picture_is_counted_with_the_next_loss_or_by_a_seek() {
    let head = [(true, idr(0, 50, 4)), (true, vec![]), (false, slice(p(0x61, 5, 1, 1), Mbs::Own(60, 4)))];
    for seek in [false, true] {
        let mut d = decoder();
        for (key, data) in &head {
            d.set_key(*key);
            assert_eq!((d.decode_sample(&sample(data)), d.lost_pictures()), (Ok(()), 0));
        }
        if seek {
            d.reset();
        } else {
            assert!(d.decode_sample(&sample(&copy(2, 2))).is_err());
        }
        assert_eq!(d.lost_pictures(), if seek { 1 } else { 2 });
    }
}

/// The first sample of a film is empty, and the decoder was set back before it (a player's open): lost there and then, not with the next one.
#[test]
fn a_missing_first_picture_is_lost_at_its_own_time() {
    for back in [false, true] {
        let mut d = decoder();
        if back {
            d.reset();
        }
        d.set_key(true);
        assert!(d.decode_sample(&[]).is_err());
        assert_eq!(d.lost_pictures(), 1, "set back: {back}");
    }
}

/// A missing first picture is counted once, though the next sample cannot be read either.
#[test]
fn a_missing_picture_is_not_counted_twice() {
    let mut d = decoder();
    for (key, data, lost) in [(true, sample(&idr(0, 50, 4)), 0), (false, sample(&copy(1, 4)), 0), (true, sample(&sets()), 0), (false, vec![0, 0, 9, 9, 0x65], 1), (false, sample(&copy(1, 4)), 2)] {
        d.set_key(key);
        assert_eq!((d.decode_sample(&data).is_err(), d.lost_pictures()), (lost > 0, lost));
    }
}

/// Marks that say nothing of a loss: on parameter sets before the picture they belong to, and on every sample of a file.
#[test]
fn a_mark_alone_is_no_loss() {
    for every in [false, true] {
        let (mut d, mut n) = (decoder(), 0);
        for (tag, data) in film(3) {
            let first = tag % 10 == 0;
            if first || every {
                d.set_key(tag > 0); // an empty one at the head of a film is its first picture gone
                assert_eq!(d.decode_sample(&if every { vec![] } else { sample(&sets()) }), Ok(()), "before {tag}");
            }
            d.set_key(first || every);
            assert_eq!(d.decode_sample(&sample(&data)), Ok(()), "{tag}, every one marked: {every}");
            n += d.take_frames().len();
        }
        d.flush();
        assert_eq!((n + d.take_frames().len(), d.lost_pictures()), (30, 0));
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
        ("a slice of another view", raw(0x74, &copy(3, 4)[5..])),
        ("a reserved type", raw(0x36, &copy(3, 4)[5..])),
        ("a type left to others", raw(0x38, &[0x80])),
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
    for _ in 0..609 {
        assert_eq!(d.decode_sample(&[]), Ok(()));
    }
    assert_eq!(d.lost_pictures(), 0);
    // a chunk without units behind one that has a slice
    for chunk in [&[][..], &[0; 9], &[7; 9]] {
        let mut d = decoder();
        d.decode_annexb(&idr(0, 50, 4)).unwrap();
        d.decode_annexb(chunk).unwrap();
        d.end_access_unit();
        assert_eq!((d.take_lost(), d.lost_pictures()), (None, 0));
    }
}

/// Work that runs out as the picture is finished is told, though a unit before it was broken: that ends the film, a broken unit does not.
#[test]
fn a_refusal_of_work_stands_before_a_broken_unit() {
    let picture = [sets(), slice(Pic { head: 0x65, slice: 7, frame_num: 0, order: 0, first: 0, id: 0 }, Mbs::Own(50, 4))].concat();
    let broken = [&[0, 0, 0, 1, 0x67][..], &picture].concat();
    let refused = |data: &[u8], work| {
        let r = Decoder::with_budget(Budget { max_work: work, ..Budget::for_host_of(64 << 20) }).decode_sample(&sample(data));
        r.is_err_and(|e| matches!(e.refusal(), Some(Refused::Work)))
    };
    let (mut under, mut enough) = (0, 1 << 24);
    while enough - under > 1 {
        let w = (under + enough) / 2;
        *if refused(&picture, w) { &mut under } else { &mut enough } = w;
    }
    assert!(refused(&picture, under) && !refused(&picture, enough));
    for work in (0..enough).rev().step_by(97) {
        assert!(refused(&broken, work), "{work} of {enough}");
    }
}

/// Every picture torn, 5,000 of them: nothing is shown, all are counted, and no more and more is held. A good IDR behind them is shown.
#[test]
fn a_film_torn_all_through_holds_no_more_and_more() {
    let mut d = decoder();
    let mut held = 0;
    for k in 0..5000u64 {
        let data = if k % 10 == 0 { idr((k / 10 % 2) as u32, 9, 2) } else { copy(k as u32 % 10, 2) };
        assert!(d.decode_sample(&sample(&data)).is_err());
        assert!(d.take_frames().is_empty());
        if k == 29 {
            held = d.held_bytes();
        }
        assert!(k < 30 || d.held_bytes() <= held, "{k}");
    }
    assert_eq!(d.lost_pictures(), 5000);
    assert_eq!(d.shown_size(), Some((32, 32)));
    d.set_tag(7);
    assert_eq!(d.decode_sample(&sample(&idr(1, 80, 4))), Ok(()));
    d.flush();
    assert_eq!(d.take_frames().iter().map(grey).collect::<Vec<_>>(), [(7, 80)]);
}

/// A film entered at an I picture with leading ones, whatever number that has: 0 and 1 are no gap behind nothing. The leading picture takes one from before
/// the entry, and that is not the I picture.
#[test]
fn a_films_entry_has_nothing_before_it_at_any_number() {
    for (number, gaps, point) in (0..16).flat_map(|n| [false, true].into_iter().flat_map(move |g| [false, true].map(|p| (n, g, p)))) {
        let i = slice(p(0x61, 7, number, 20), Mbs::Own(70, 4));
        let i = if point { [recovery(0), i].concat() } else { i };
        let f = [(0, i), (1, slice(p(0x01, 6, number + 1, 18), Mbs::Copy(4))), (2, slice(p(0x61, 5, number + 1, 24), Mbs::Copy(4)))];
        for sought in [false, true] {
            let mut d = decoder_of(&sets_with(gaps));
            if sought {
                play(&mut d, &film(1)[..3]);
                d.reset();
            }
            let mut shown = play(&mut d, &f).0;
            d.flush();
            shown.extend(d.take_frames().iter().map(grey));
            assert_eq!((shown, d.lost_pictures()), (vec![(0, 70), (2, 70)], 0), "number {number}, gaps {gaps}, point {point}, sought {sought}");
        }
    }
}

/// An IDR picture that is not in the file, and nothing marks it: the next picture has the number of the reference before (7.4.3), or an order count that was
/// there (8.2.1), as no whole stream does. So the older group does not answer for it.
#[test]
fn a_number_or_an_order_count_that_comes_again_tells_of_a_lost_idr() {
    for gaps in [false, true] {
        // groups of an IDR picture and one P; and of an IDR picture and two that are no references
        for kept in [false, true] {
            let n = if kept { 3 } else { 2 };
            let one = |k: i64| match k % n {
                0 => idr((k / n) as u32 % 2, 50 + k as u8, 4),
                m if kept => slice(p(0x01, 5, 1, 2 * m as u32), Mbs::Copy(4)),
                _ => copy(1, 4),
            };
            let f: Vec<_> = (0..4 * n).map(|k| (k, one(k))).collect();
            let good = |gone: i64| (0..4 * n).filter(|k| k / n != gone).map(|k| (k, 50 + (k / n * n) as u8)).collect::<Vec<_>>();
            let mut d = decoder_of(&sets_with(gaps));
            assert_eq!((play(&mut d, &f).0, d.lost_pictures()), (good(-1), 0));
            for gone in 1..4 {
                let mut torn = f.clone();
                torn.remove((gone * n) as usize);
                let mut d = decoder_of(&sets_with(gaps));
                assert_eq!((play(&mut d, &torn).0, d.lost_pictures()), (good(gone), n as u64 - 1), "gaps {gaps}, kept {kept}, group {gone}");
            }
        }
    }
}

/// Where a file marks some pictures that are no entry ones, a marked sample without a picture in the middle of a group is a dropped one, for the next
/// picture's numbers go on from the one before's: nothing is lost by it.
#[test]
fn an_empty_marked_sample_costs_nothing_where_the_numbers_go_on() {
    // the first such mark is picture 3's
    for at in 4..30usize {
        for odd in [vec![], sets()] {
            let mut d = decoder();
            let mut f: Vec<_> = film(3).into_iter().map(|(k, data)| (k % 3 == 0 || k % 10 == 0, data)).collect();
            f.insert(at, (true, odd));
            let (shown, _, lost) = keyed(&mut d, &f);
            // right behind an IDR picture nothing tells it from the next group's own, and there it is one
            let good = at % 10 != 1;
            assert_eq!((shown.len(), lost), if good { (30, 0) } else { (21, 10) }, "at {at}");
        }
    }
}
