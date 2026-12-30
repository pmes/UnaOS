// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEMUXSIZE (LEDGER SR10602): a long fragmented film over a source is read a fragment at a time. Every answer is the one the whole
//! table gives: the same bytes opened in hand, whose samples are all made.

use std::sync::Arc;

use demux_core::{Demuxer, OpenOptions, ReadAt, ReadFault, most_listed};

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
    let trex = |id: u32| bx(b"trex", &w32(&[0, id, 1, 0, 0, 0]));
    let mut f = bx(b"moov", &[bx(b"mvhd", &w32(&[0, 0, 0, 1000, 0])), trak(1, b"vide", 60), trak(2, b"soun", 300), bx(b"mvex", &[trex(1), trex(2)].concat())].concat());
    let (mut v, mut a) = (0u32, 0u32);
    while v < frames {
        let n = per.min(frames - v);
        let sound = if v / per % 3 == 2 { 0 } else { n * 5 };
        let size = |k: u32| 1 + k % 5;
        let rows: Vec<u8> = (v..v + n).flat_map(|k| w32(&[size(k), if k % 50 == 0 { 0 } else { 0x01_0000 }, [2, 4, 0, 1][k as usize % 4]])).collect();
        let bytes: u32 = (v..v + n).map(size).sum();
        let moof = |len: u32| {
            let tfdt = |t: u32| if times { bx(b"tfdt", &w32(&[0, t])) } else { Vec::new() };
            let pics = [bx(b"tfhd", &w32(&[0x02_0008, 1, 1])), tfdt(v), bx(b"trun", &[w32(&[0xE01, n, len + 8]), rows.clone()].concat())].concat();
            let snd = [bx(b"tfhd", &w32(&[0x02_0018, 2, 1, 2])), tfdt(a), bx(b"trun", &w32(&[1, sound, len + 8 + bytes]))].concat();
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
    for (name, f, listed) in [("100 a fragment", film(16_000, 100, true), 102), ("one a fragment", film(16_000, 1, true), 3), ("no tfdt, 700 a fragment", film(16_000, 700, false), 702)] {
        assert_eq!(most_listed(&Src(f.clone())), Ok(listed), "{name}");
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
