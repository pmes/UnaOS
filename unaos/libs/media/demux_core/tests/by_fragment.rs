// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEMUXSIZE (LEDGER SR10602): a long fragmented film over a source is read a fragment at a time. Every answer is the one the whole
//! table gives: the same bytes opened in hand, whose samples are all made.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use demux_core::{Demuxer, OpenOptions, ReadAt, ReadFault};

struct Src(Vec<u8>);
impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.0.read_at(offset, buf)
    }
}

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes(), &kind[..], body].concat()
}
fn w32(xs: &[u32]) -> Vec<u8> {
    xs.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn trak(id: u32, kind: &[u8; 4], ts: u32) -> Vec<u8> {
    let entry = if kind == b"vide" { bx(b"vp09", &[0; 78]) } else { bx(b"sowt", &[&[0u8; 7][..], &[1], &[0; 8], &[0, 1, 0, 16], &[0; 4], &w32(&[ts << 16])].concat()) };
    let stsd = bx(b"stsd", &[w32(&[0, 1]), entry].concat());
    let none = [bx(b"stts", &[0; 8]), bx(b"stsc", &[0; 8]), bx(b"stsz", &[0; 12]), bx(b"stco", &[0; 8])].concat();
    let hdlr = bx(b"hdlr", &[&w32(&[0, 0]), &kind[..], &[0; 12]].concat());
    let mdia = bx(b"mdia", &[bx(b"mdhd", &w32(&[0, 0, 0, ts, 0, 0])), hdlr, bx(b"minf", &bx(b"stbl", &[stsd, none].concat()))].concat());
    bx(b"trak", &[bx(b"tkhd", &w32(&[0, 0, 0, id, 0, 0])), mdia].concat())
}

/// Pictures at 60 a second, out of order, a keyframe every 50, and sound of 2 bytes a sample in runs; `per` pictures a fragment and
/// (`times`) a `tfdt` in each. Every third fragment has no sound.
fn film(frames: u32, per: u32, times: bool) -> Vec<u8> {
    film_with(frames, per, times, false)
}
/// `chained`: the sound's `traf` has no base of its own: its bytes begin where the pictures' end.
fn film_with(frames: u32, per: u32, times: bool, chained: bool) -> Vec<u8> {
    let trex = |id: u32| bx(b"trex", &w32(&[0, id, 1, 0, 0, 0]));
    let mut f = bx(b"moov", &[bx(b"mvhd", &w32(&[0, 0, 0, 1000, 0])), trak(1, b"vide", 60), trak(2, b"soun", 300), bx(b"mvex", &[trex(1), trex(2)].concat())].concat());
    let (mut v, mut a) = (0u32, 0u32);
    while v < frames {
        let n = per.min(frames - v);
        let sound = if v / per % 3 == 2 { 0 } else { n * if per < 9000 { 5 } else { 4 } };
        let size = |k: u32| 1 + k % 5;
        let rows: Vec<u8> = (v..v + n).flat_map(|k| w32(&[size(k), if k % 50 == 0 { 0 } else { 0x01_0000 }, [2, 4, 0, 1][k as usize % 4]])).collect();
        let bytes: u32 = (v..v + n).map(size).sum();
        let moof = |len: u32| {
            let tfdt = |t: u32| if times { bx(b"tfdt", &w32(&[0, t])) } else { Vec::new() };
            let pics = [bx(b"tfhd", &w32(&[0x02_0008, 1, 1])), tfdt(v), bx(b"trun", &[w32(&[0xE01, n, len + 8]), rows.clone()].concat())].concat();
            let trun = if chained { bx(b"trun", &w32(&[0, sound])) } else { bx(b"trun", &w32(&[1, sound, len + 8 + bytes])) };
            let snd = [bx(b"tfhd", &w32(&[if chained { 0x18 } else { 0x02_0018 }, 2, 1, 2])), tfdt(a), trun].concat();
            bx(b"moof", &[bx(b"traf", &pics), if sound > 0 { bx(b"traf", &snd) } else { Vec::new() }].concat())
        };
        let len = moof(0).len() as u32;
        f.extend(moof(len));
        f.extend(w32(&[8 + bytes + sound * 2]));
        f.extend(b"mdat");
        f.extend((v..v + n).flat_map(|k| vec![k as u8; size(k) as usize]));
        f.extend((a..a + sound).flat_map(|k| (k as u16).to_le_bytes()));
        (v, a) = (v + n, a + sound);
    }
    f
}

#[test]
fn a_film_by_fragment_answers_as_its_whole_table() {
    let films = [
        ("100 a fragment", film(16_000, 100, true)),
        ("one a fragment", film(16_000, 1, true)),
        ("no tfdt, 700 a fragment", film(16_000, 700, false)),
        ("chained, 9000 a fragment", film_with(16_000, 9000, true, true)),
        ("chained, no tfdt, 7 a fragment", film_with(16_000, 7, false, true)),
        ("one fragment", film(16_000, 16_000, true)),
        ("one fragment, chained, no tfdt", film_with(16_000, 16_000, false, true)),
    ];
    for (name, f) in films {
        let mut whole = Demuxer::open_at(Arc::new(Src(f.clone())), OpenOptions { paged_table: false, ..Default::default() }).expect("opens");
        let mut d = Demuxer::open_at(Arc::new(Src(f)), OpenOptions::default()).expect("opens");
        assert_eq!((whole.paged(), d.paged()), (false, true), "{name}");
        assert!(whole.samples().len() > demux_core::EXPAND_MAX && d.window_bytes() > 0, "{name}");
        assert_eq!((d.duration_ns(), d.tracks()[0].sample_count, d.tracks()[1].sample_count), (whole.duration_ns(), whole.tracks()[0].sample_count, whole.tracks()[1].sample_count));
        for t in 0..2 {
            assert!(d.try_track_samples(t).map(|s| s.expect("reads")).eq(whole.try_track_samples(t).map(|s| s.expect("in hand"))), "{name}: track {t}");
            assert_eq!((d.pts_range(t), d.track_bytes(t)), (whole.pts_range(t), whole.track_bytes(t)), "{name}: track {t}");
        }
        assert_eq!(d.one_size(1), Some(2));
        assert_eq!(d.one_size(0), None);
        assert_eq!(d.try_survey(), whole.try_survey(), "{name}");
        // forty places, some past both ends
        for i in -1..40i64 {
            let ns = i * 7_013_000_000;
            for t in 0..2 {
                assert_eq!(d.keyframe_at_or_before(t, ns), whole.keyframe_at_or_before(t, ns), "{name}: {ns} track {t}");
                assert_eq!(d.count_before(t, ns), whole.count_before(t, ns), "{name}: {ns} track {t}");
                assert_eq!(d.seek_track(t, ns), whole.seek_track(t, ns), "{name}: {ns} track {t}");
                assert_eq!(d.position(), whole.position(), "{name}: {ns} track {t}");
                for _ in 0..150 {
                    assert_eq!(d.try_next_packet(), whole.try_next_packet(), "{name}: {ns} track {t}");
                }
            }
        }
        for pos in [0, 1, 777, 60_001, whole.samples().len() - 1, whole.samples().len()] {
            d.set_position(pos);
            whole.set_position(pos);
            assert_eq!((d.position(), d.try_next_packet()), (pos, whole.try_next_packet()), "{name}: position {pos}");
        }
        d.rewind();
        whole.rewind();
        while let Some(p) = whole.try_next_packet().expect("in hand") {
            assert_eq!(d.try_next_packet().expect("reads").as_ref(), Some(&p), "{name}");
        }
        assert_eq!(d.try_next_packet(), Ok(None), "{name}");
    }
}

/// The last fragment torn off mid-way is dropped whole; an earlier one that points past the end refuses the file, by name.
#[test]
fn a_torn_film_by_fragment_ends_at_its_last_whole_fragment() {
    let f = film(16_000, 100, true);
    let cut = f.len() - 1500;
    let of = |f: &[u8], paged_table| Demuxer::open_at(Arc::new(Src(f.to_vec())), OpenOptions { paged_table, ..Default::default() });
    let (d, whole) = (of(&f[..cut], true).expect("opens"), of(&f[..cut], false).expect("opens"));
    assert!(d.paged());
    assert_eq!((d.tracks()[0].sample_count, d.duration_ns()), (whole.tracks()[0].sample_count, whole.duration_ns()));
    assert_eq!(d.tracks()[0].sample_count, 15_900);
    let mut bad = f.clone();
    let at = bad.windows(4).position(|w| w == b"trun").expect("a trun");
    bad[at + 12..at + 16].copy_from_slice(&0x7FFF_0000u32.to_be_bytes());
    assert_eq!((of(&bad, true).err(), of(&bad, false).err()), (Some(demux_core::Error::Truncated), Some(demux_core::Error::Truncated)));
}

/// A file that counts what is read of it.
struct Metered(Vec<u8>, AtomicU64);
impl ReadAt for Metered {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.1.fetch_add(buf.len() as u64, Ordering::Relaxed);
        self.0.read_at(offset, buf)
    }
}

/// Fragments of 60 pictures (a second) and, in every `every`th, one text sample.
fn with_text(fragments: u32, every: u32) -> Vec<u8> {
    let trex = |id: u32| bx(b"trex", &w32(&[0, id, 1, 0, 0, 0]));
    let mut f = bx(b"moov", &[bx(b"mvhd", &w32(&[0, 0, 0, 1000, 0])), trak(1, b"vide", 60), trak(2, b"text", 1), bx(b"mvex", &[trex(1), trex(2)].concat())].concat());
    fragments_of(&mut f, fragments, every);
    f
}
fn fragments_of(f: &mut Vec<u8>, fragments: u32, every: u32) {
    let sizes: Vec<u32> = (0..60).map(|k| 1 + k % 3).collect();
    let bytes: u32 = sizes.iter().sum();
    for i in 0..fragments {
        let text = i % every == every / 2;
        let moof = |len: u32| {
            let v = [bx(b"tfhd", &w32(&[0x02_0028, 1, 1, 0x01_0000])), bx(b"tfdt", &w32(&[0, i * 60])), bx(b"trun", &[w32(&[0x205, 60, len + 8, 0]), w32(&sizes)].concat())].concat();
            let t = [bx(b"tfhd", &w32(&[0x02_0008, 2, 1])), bx(b"tfdt", &w32(&[0, i])), bx(b"trun", &w32(&[0x201, 1, len + 8 + bytes, 4]))].concat();
            bx(b"moof", &[bx(b"traf", &v), if text { bx(b"traf", &t) } else { Vec::new() }].concat())
        };
        let len = moof(0).len() as u32;
        f.extend(moof(len));
        f.extend(w32(&[8 + bytes + if text { 4 } else { 0 }]));
        f.extend(b"mdat");
        f.extend(vec![i as u8; bytes as usize]);
        if text {
            f.extend(i.to_be_bytes());
        }
    }
}

/// D13: a track with a sample here and there (40 forced subtitles in 6 hours) costs a seek no more than any other.
#[test]
fn a_sparse_track_costs_a_seek_a_block() {
    let film = Arc::new(Metered(with_text(21_600, 540), AtomicU64::new(0)));
    let mut d = Demuxer::open_at(film.clone(), OpenOptions::default()).expect("opens");
    assert_eq!((d.paged(), d.tracks()[0].sample_count, d.tracks()[1].sample_count), (true, 21_600 * 60, 40));
    let mut most = 0;
    for i in 0..200i64 {
        let s = i * 107;
        film.1.store(0, Ordering::Relaxed);
        assert_eq!(d.seek(s * 1_000_000_000), Some(s * 1_000_000_000));
        let p = d.try_next_packet().expect("reads").expect("a packet");
        // the text of that second, if it has one, is first or second
        assert_eq!((p.pts, p.track), if s % 540 == 270 && p.track == 2 { (s, 2) } else { (s * 60, 1) });
        most = most.max(film.1.load(Ordering::Relaxed));
        while let Some(p) = d.try_next_packet().expect("reads").filter(|p| p.pts < s * 60 + 30 || p.track == 2) {
            assert!(p.track == 1 || p.pts * 60 >= s * 60, "a text of {} after the seek to {s}", p.pts);
        }
    }
    eprintln!("DEMUXSIZE sparse track: at most {most} B read a seek, of a file of {} B", film.0.len());
    assert!(most < 128 << 10, "{most} B read by one seek");
    // the sparse track itself: each text by its time
    for k in 0..40i64 {
        let at = k * 540 + 270;
        assert_eq!(d.seek_track(1, (at + 5) * 1_000_000_000), Some(at * 1_000_000_000));
        let mut p = d.try_next_packet().expect("reads").expect("a packet");
        if p.track == 1 {
            assert_eq!(p.pts, at * 60); // the picture of the same time
            p = d.try_next_packet().expect("reads").expect("a packet");
        }
        assert_eq!((p.track, p.data), (2, (at as u32).to_be_bytes().to_vec()));
    }
}

/// D19: two recordings end to end, the second one's times from 0 again: a seek leaves every track in the same recording.
#[test]
fn a_seek_in_joined_recordings_keeps_the_tracks_together() {
    let mut f = with_text(2000, 3);
    fragments_of(&mut f, 2500, 3);
    let mut d = Demuxer::open_at(Arc::new(Src(f)), OpenOptions::default()).expect("opens");
    assert!(d.paged());
    // past the first one's 2000 s only the second has a keyframe; a time both have is found in the second (the later of two equals)
    for s in [100i64, 1000, 1999, 2200] {
        assert_eq!(d.seek(s * 1_000_000_000), Some(s * 1_000_000_000));
        let (mut pics, mut texts) = (0, Vec::new());
        while pics < 600 {
            let p = d.try_next_packet().expect("reads").expect("a packet");
            if p.track == 1 {
                assert_eq!(p.pts, s * 60 + pics);
                pics += 1;
            } else {
                texts.push(p.pts);
            }
        }
        let want: Vec<i64> = (s..s + 10).filter(|t| t % 3 == 1).collect();
        assert_eq!(texts, want, "the texts after {s} s");
    }
}

/// D15: 4 hours written as one fragment (30 pictures and 48 sound units a second, each of a size of its own).
#[test]
fn a_film_of_one_fragment_is_read_in_parts() {
    const S: u32 = 4 * 3600;
    let trex = |id: u32| bx(b"trex", &w32(&[0, id, 1, 0, 0, 0]));
    let mut f = bx(b"moov", &[bx(b"mvhd", &w32(&[0, 0, 0, 1000, 0])), trak(1, b"vide", 30), trak(2, b"soun", 48), bx(b"mvex", &[trex(1), trex(2)].concat())].concat());
    let (nv, na) = (S * 30, S * 48);
    let v: Vec<u32> = (0..nv).flat_map(|k| [4 + k % 3, if k % 60 == 0 { 0 } else { 0x01_0000 }]).collect();
    let a: Vec<u32> = (0..na).map(|k| 4 + k % 2).collect();
    let vb: u32 = (0..nv).map(|k| 4 + k % 3).sum();
    let moof = |len: u32| {
        let v = [bx(b"tfhd", &w32(&[0x02_0008, 1, 1])), bx(b"trun", &[w32(&[0x601, nv, len + 8]), w32(&v)].concat())].concat();
        let a = [bx(b"tfhd", &w32(&[0x02_0008, 2, 1])), bx(b"trun", &[w32(&[0x201, na, len + 8 + vb]), w32(&a)].concat())].concat();
        bx(b"moof", &[bx(b"traf", &v), bx(b"traf", &a)].concat())
    };
    let len = moof(0).len();
    f.extend(moof(len as u32));
    f.extend(w32(&[8 + vb + a.iter().sum::<u32>()]));
    f.extend(b"mdat");
    f.extend((0..nv).flat_map(|k| [&k.to_be_bytes()[..], &[0; 2][..k as usize % 3]].concat()));
    f.extend((0..na).flat_map(|k| [&k.to_be_bytes()[..], &[0; 1][..k as usize % 2]].concat()));
    let film = Arc::new(Metered(f, AtomicU64::new(0)));
    // no element over 1 MiB is read whole: the fragment's own table is larger
    let mut d = Demuxer::open_at(film.clone(), OpenOptions { head_max: 1 << 20, ..Default::default() }).expect("opens");
    assert!(len > 5 << 20 && d.paged());
    assert_eq!((d.tracks()[0].sample_count, d.tracks()[1].sample_count, d.duration_ns() / 1_000_000_000), (nv as u64, na as u64, S as u64));
    let mut most = 0;
    for s in [0, S / 2, S - 2, 7, S / 3] {
        film.1.store(0, Ordering::Relaxed);
        let key = s / 2 * 2;
        assert_eq!(d.seek(s as i64 * 1_000_000_000), Some(key as i64 * 1_000_000_000));
        let (mut pics, mut snd) = (key * 30, None);
        while pics < (key + 2) * 30 {
            let p = d.try_next_packet().expect("reads").expect("a packet");
            let n = u32::from_be_bytes(p.data[..4].try_into().expect("4 bytes"));
            assert_eq!(p.pts, n as i64);
            if p.track == 1 {
                assert_eq!((n, p.keyframe), (pics, n % 60 == 0));
                pics += 1;
            } else {
                assert_eq!(n, snd.map_or(key * 48, |k| k + 1));
                snd = Some(n);
            }
        }
        most = most.max(film.1.load(Ordering::Relaxed));
    }
    eprintln!("DEMUXSIZE one fragment of {len} B: a reader holds {} B at most, a seek and 2 s of play read {most} B", d.window_bytes());
    assert!(d.window_bytes() < 2 << 20 && most < 1 << 20);
}
