// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEMUXSIZE (LEDGER SR10603): a Matroska held a Cluster at a time (`OpenOptions::by_cluster`), its pictures and its sound, as the
//! player opens it. A film of 3 hours and more than 4 GiB, made as it is read, with Cues and without; and the committed Opus and
//! Vorbis vectors, whose sound by Cluster is held block for block and seek for seek to the listed one.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use audio_core::container::open_demuxed;
use audio_core::{AudioDecoder, Decoder, Error, Pcm, Source};
use demux_core::build::{self, MediaTrack, MkvOptions, SampleSpec, TrackSpec};
use demux_core::{Demuxer, OpenOptions, ReadAt, ReadFault};

thread_local! {
    /// Of this test's thread: the bytes held now, and the most at once.
    static LIVE: Cell<(isize, isize)> = const { Cell::new((0, 0)) };
}
struct Counting;
fn note(n: isize) {
    let _ = LIVE.try_with(|c| {
        let (now, most) = c.get();
        c.set((now + n, most.max(now + n)));
    });
}
// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note(l.size() as isize);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note(-(l.size() as isize));
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

const RATE: u64 = 48_000;
const FILM_S: u64 = 3 * 3600;
/// Seconds and bytes a Cluster, pictures a second, frames of sound a packet.
const CLUSTER_S: u64 = 5;
const CLUSTER: usize = 2_080_000;

/// How a film is written. `cues`: a SeekHead first and a Cue for each keyframe after the Clusters; `points_at`: where that SeekHead says
/// they are, when not there; `sized`: the Clusters state their sizes; `cluster`: a Cluster's bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    cues: bool,
    points_at: Option<u64>,
    duration: bool,
    sized: bool,
    cluster: usize,
    /// The sound's length in s; past it the film has pictures alone.
    sound: u64,
    /// Where the sound begins, in s.
    begins: u64,
}
const CUED: Way = Way { cues: true, points_at: None, duration: true, sized: true, cluster: CLUSTER, sound: FILM_S, begins: 0 };
const BARE: Way = Way { cues: false, duration: false, ..CUED };
const FPS: u64 = 24;
const PACK: u64 = 1024;
const TOTAL: u64 = FILM_S * RATE;

fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    [id, &(0x0100_0000_0000_0000 | body.len() as u64).to_be_bytes(), body].concat()
}

/// The film: `head`, the Clusters (all of one length), `tail`. Pictures of 13,000 bytes that begin with their number, a keyframe every
/// 10 s; 16-bit mono sound whose frame n is n. The Cluster read last is kept.
struct Long {
    head: Vec<u8>,
    tail: Vec<u8>,
    kept: Mutex<(u64, Vec<u8>)>,
    read: AtomicU64,
    way: Way,
}

fn cluster(i: u64, w: &Way, o: &mut Vec<u8>) {
    let ms = |n: u64, of: u64| (n * 1000 + of / 2) / of;
    o.clear();
    o.extend([0x1F, 0x43, 0xB6, 0x75]);
    o.extend((if w.sized { 0x0100_0000_0000_0000 | (w.cluster as u64 - 12) } else { 0x01FF_FFFF_FFFF_FFFF }).to_be_bytes());
    let t0 = i * CLUSTER_S * 1000;
    o.extend([0xE7, 0x88]);
    o.extend(t0.to_be_bytes());
    let mut block = |track: u8, at: u64, key: bool, len: usize, fill: &mut dyn FnMut(&mut Vec<u8>)| {
        o.push(0xA3);
        o.extend((0x1000_0000 | (len as u32 + 4)).to_be_bytes());
        o.push(0x80 | track);
        o.extend(((at - t0) as i16).to_be_bytes());
        o.push(if key { 0x80 } else { 0 });
        let to = o.len() + len;
        fill(o);
        o.resize(to, 0);
    };
    let mut p = (i * CLUSTER_S * RATE).div_ceil(PACK);
    for k in i * CLUSTER_S * FPS..(i + 1) * CLUSTER_S * FPS {
        block(1, ms(k, FPS), k % (10 * FPS) == 0, 13_000, &mut |o| o.extend((k as u32).to_be_bytes()));
        let all = w.sound * RATE;
        while p * PACK * FPS < (k + 1) * RATE && p * PACK < all {
            let n = PACK.min(all - p * PACK);
            if p * PACK < w.begins * RATE {
                p += 1;
                continue;
            }
            block(2, ms(p * PACK, RATE), true, n as usize * 2, &mut |o| o.extend((p * PACK..p * PACK + n).flat_map(|f| (f as i16).to_le_bytes())));
            p += 1;
        }
    }
    let void = w.cluster - o.len() - 9;
    o.push(0xEC);
    o.extend((0x0100_0000_0000_0000 | void as u64).to_be_bytes());
    o.resize(w.cluster, 0);
}

impl ReadAt for Long {
    fn len(&self) -> u64 {
        self.head.len() as u64 + FILM_S / CLUSTER_S * self.way.cluster as u64 + self.tail.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let copy = |from: &[u8], at: u64, buf: &mut [u8]| {
            let b = &from[at as usize..];
            let n = b.len().min(buf.len());
            buf[..n].copy_from_slice(&b[..n]);
            self.read.fetch_add(n as u64, Relaxed);
            Ok(n)
        };
        let Some(at) = offset.checked_sub(self.head.len() as u64) else { return copy(&self.head, offset, buf) };
        let i = at / self.way.cluster as u64;
        if i >= FILM_S / CLUSTER_S {
            return copy(&self.tail, at - FILM_S / CLUSTER_S * self.way.cluster as u64, buf);
        }
        let mut kept = self.kept.lock().unwrap();
        if kept.0 != i {
            kept.0 = i;
            cluster(i, &self.way, &mut kept.1);
        }
        copy(&kept.1, at % self.way.cluster as u64, buf)
    }
}

fn long(way: Way) -> Arc<Long> {
    let cues = way.cues;
    let f = |v: f64| v.to_be_bytes();
    let track = |n: u8, kind: u8, codec: &[u8], more: Vec<u8>| el(&[0xAE], &[el(&[0xD7], &[n]), el(&[0x83], &[kind]), el(&[0x86], codec), more].concat());
    let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &[
        track(1, 1, b"V_VP9", el(&[0xE0], &[el(&[0xB0], &[1, 0]), el(&[0xBA], &[1, 0])].concat())),
        track(2, 2, b"A_PCM/INT/LIT", el(&[0xE1], &[el(&[0xB5], &f(RATE as f64)), el(&[0x9F], &[1]), el(&[0x62, 0x64], &[16])].concat())),
    ].concat());
    let info = el(&[0x15, 0x49, 0xA9, 0x66], &[el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()), if way.duration { el(&[0x44, 0x89], &f(FILM_S as f64 * 1000.0)) } else { Vec::new() }].concat());
    let all = FILM_S / CLUSTER_S * way.cluster as u64;
    let seek = |at: u64| if cues { el(&[0x11, 0x4D, 0x9B, 0x74], &el(&[0x4D, 0xBB], &[el(&[0x53, 0xAB], &[0x1C, 0x53, 0xBB, 0x6B]), el(&[0x53, 0xAC], &at.to_be_bytes())].concat())) } else { Vec::new() };
    let first = (seek(0).len() + info.len() + tracks.len()) as u64;
    let tail = if cues {
        let points: Vec<u8> = (0..FILM_S / 10).flat_map(|k| el(&[0xBB], &[el(&[0xB3], &(k * 10_000).to_be_bytes()), el(&[0xB7], &[el(&[0xF7], &[1]), el(&[0xF1], &(first + k * 10 / CLUSTER_S * way.cluster as u64).to_be_bytes())].concat())].concat())).collect();
        el(&[0x1C, 0x53, 0xBB, 0x6B], &points)
    } else {
        Vec::new()
    };
    let ebml = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska"));
    let segment = [&[0x18, 0x53, 0x80, 0x67][..], &(0x0100_0000_0000_0000 | (first + all + tail.len() as u64)).to_be_bytes()].concat();
    let kept = (u64::MAX, Vec::with_capacity(way.cluster));
    Arc::new(Long { head: [ebml, segment, seek(way.points_at.unwrap_or(first + all)), info, tracks].concat(), tail, kept: Mutex::new(kept), read: AtomicU64::new(0), way })
}

fn player() -> OpenOptions {
    OpenOptions { by_cluster: true, whole_max: 1 << 20, window_max: 1 << 12, head_max: 16 << 20, open_read: 20 << 20, ..Default::default() }
}

/// The sound from frame `from` to `to` (or its end), held to its numbers.
fn hear(s: &mut dyn Source, from: u64, to: u64) -> u64 {
    let (mut pcm, mut at) = (Pcm::default(), from);
    while at < to && s.block(&mut pcm).expect("a block") {
        for i in 0..pcm.frames {
            assert_eq!(pcm.flt[0][i], (at + i as u64) as i16 as f32 / 32768.0, "frame {}", at + i as u64);
        }
        at += pcm.frames as u64;
    }
    at
}

#[test]
fn a_matroska_of_four_gibibytes_is_held_a_cluster_at_a_time() {
    for way in [
        CUED,
        BARE,
        // a browser's recording, and one a tool has written its length into
        Way { sized: false, ..BARE },
        Way { sized: false, duration: true, ..BARE },
        // a SeekHead that points at zeros, and one that points into a picture: the Cues are not found, the film is good
        Way { points_at: Some(CLUSTER as u64 - 500), ..CUED },
        Way { points_at: Some(1 << 20), ..CUED },
        // Clusters longer than one resync goes elsewhere
        Way { cluster: 20 << 20, ..BARE },
        Way { cluster: 20 << 20, duration: true, sized: false, ..BARE },
    ] {
        let cues = way.cues && way.points_at.is_none();
        let film = long(way);
        assert!(film.len() > 4 << 30);
        let before = LIVE.get().0;
        LIVE.set((before, before));
        // (the length of a film of 20 MiB Clusters that states none is an estimate within a player's limit: held in the test of a late sound)
        let o = if way.duration || way.cluster == CLUSTER { player() } else { OpenOptions { open_read: u64::MAX, ..player() } };
        let mut d = Demuxer::open_indexed_at(film.clone(), o).unwrap_or_else(|e| panic!("{way:?}: {e}"));
        assert!(d.by_cluster() && !d.index().is_empty() == cues, "{way:?}");
        assert_eq!(d.duration_ns() / 1_000_000_000, FILM_S);
        assert_eq!((d.first_pts(0), d.first_pts(1)), (Ok(Some(0)), Ok(Some(0))));
        let mut s = open_demuxed(d.share()).expect("the sound opens");
        assert_eq!(s.info().frames, Some(TOTAL), "{way:?}");
        let (at_open, read_open) = (LIVE.get().1 - before, film.read.swap(0, Relaxed));
        LIVE.set((LIVE.get().0, LIVE.get().0));
        // pictures from number `k` on, `n` of them, and the sound between them
        let see = |d: &mut Demuxer, k: u64, n: u64| {
            let mut at = k;
            while at < k + n {
                let p = d.try_next_packet().expect("reads").expect("a packet");
                if p.track == 1 {
                    assert_eq!((u32::from_be_bytes(p.data[..4].try_into().unwrap()) as u64, p.keyframe), (at, at % (10 * FPS) == 0));
                    at += 1;
                } else {
                    assert!(p.data.len() == 2048 || p.pts / 1000 >= FILM_S as i64 * 1000 - 30);
                }
            }
        };
        see(&mut d, 0, FPS);
        assert_eq!(hear(&mut *s, 0, RATE) / RATE, 1);
        let mut most = 0;
        for t in [FILM_S / 2, FILM_S - 1, 17, FILM_S / 3 + 4, FILM_S - 700] {
            film.read.store(0, Relaxed);
            let key = t / 10 * 10;
            assert_eq!(d.key_time(0, t as i64 * 1_000_000_000), Ok(Some(key as i64 * 1_000_000_000)));
            assert_eq!(d.try_seek_track(0, t as i64 * 1_000_000_000), Ok(Some(key as i64 * 1_000_000_000)), "{way:?}");
            most = most.max(film.read.load(Relaxed));
            see(&mut d, key * FPS, (t + 1 - key) * FPS);
            let p = s.seek(t * RATE + 77).expect("seeks").expect("a place");
            assert_eq!((p.sample, p.exact), ((t * RATE + 77) / PACK * PACK, true), "{way:?} t={t}");
            assert!(hear(&mut *s, p.sample, (t + 1) * RATE) >= (t + 1) * RATE);
        }
        // the last second, to the end
        d.try_seek_track(0, (FILM_S - 1) as i64 * 1_000_000_000).expect("seeks");
        see(&mut d, (FILM_S - 10) * FPS, 10 * FPS);
        while let Some(p) = d.try_next_packet().expect("reads") {
            assert_eq!(p.track, 2);
        }
        let p = s.seek((FILM_S - 1) * RATE).expect("seeks").expect("a place");
        assert_eq!(hear(&mut *s, p.sample, u64::MAX), TOTAL);
        // from the top again
        d.rewind();
        see(&mut d, 0, FPS);
        // ten minutes on end (one, for the ways after the first two): what is held does not grow with them
        see(&mut d, FPS, if way == CUED || way == BARE { 600 } else { 60 } * FPS);
        let playing = LIVE.get().1 - before;
        eprintln!("DEMUXSIZE 3 h Matroska of {} B, {way:?}: at most {at_open} B held and {read_open} B read at the open, {playing} B held in play, {most} B read by a seek; a reader's window {} B", film.len(), d.window_bytes());
        assert!(at_open < 4 << 20 && playing < 6 << 20, "{way:?}: {at_open} {playing}");
        // the Clusters from the keyframe on are read for their headers, twice, and the search's own
        assert!(most < (40 << 20) * (way.cluster as u64).div_ceil(1 << 21) && read_open < 30 * way.cluster as u64 + (10 << 20), "{way:?}: {most} B read by a seek, {read_open} at the open");
        assert!(!d.damage().expect("by Cluster").any(), "{way:?}");
    }
}

/// D33 of the review of a42ea0561: a sound of 10 s in a film of 3 h: neither the open nor a seek reads the film for it, and past its end it
/// is silent beside the pictures.
#[test]
fn a_sound_much_shorter_than_its_film_is_opened_and_sought_in_few_reads() {
    for way in [CUED, BARE, Way { sized: false, ..BARE }, Way { sound: 9 * 3600 / 4, ..CUED }] {
        let way = Way { sound: way.sound.min(9 * 3600 / 4) / if way.sound == FILM_S { 810 } else { 1 }, ..way };
        let film = long(way);
        let d = Demuxer::open_indexed_at(film.clone(), player()).unwrap_or_else(|e| panic!("{way:?}: {e}"));
        film.read.store(0, Relaxed);
        let mut s = open_demuxed(d.share()).expect("the sound opens");
        let open = film.read.swap(0, Relaxed);
        let frames = s.info().frames.expect("a length");
        assert!(frames.abs_diff(TOTAL) < RATE, "{way:?}: {frames}");
        let end = way.sound * RATE;
        let from = end.saturating_sub(2 * RATE) / PACK * PACK;
        assert_eq!(s.seek(from).expect("seeks").expect("a place").sample, from);
        assert!(hear(&mut *s, from, end) >= end);
        film.read.store(0, Relaxed);
        // a minute past its end, a block at a time: silence, as the film goes on
        let (mut pcm, mut n) = (Pcm::default(), 0);
        while n < 60 * RATE {
            assert!(s.block(&mut pcm).expect("a block"));
            assert!(pcm.flt[0].iter().all(|&x| x == 0.0));
            n += pcm.frames as u64;
        }
        let silent = film.read.swap(0, Relaxed);
        let p = s.seek((FILM_S - 1800) * RATE).expect("seeks").expect("a place");
        assert_eq!((p.sample, p.exact), ((FILM_S - 1800) * RATE, false));
        assert!(s.block(&mut pcm).expect("a block") && pcm.flt[0].iter().all(|&x| x == 0.0));
        let sought = film.read.load(Relaxed);
        eprintln!("DEMUXSIZE a sound of {} s, {way:?}: {open} B read at the open, {silent} B by a minute of silence, {sought} B by a seek", way.sound);
        assert!(open < 96 << 20 && silent < 48 << 20 && sought < 128 << 20, "{way:?}: {open} {silent} {sought}");
        // to the film's end, and there it ends
        s.seek((FILM_S - 20) * RATE).expect("seeks").expect("a place");
        let mut n = 0;
        while s.block(&mut pcm).expect("a block") {
            n += pcm.frames as u64;
        }
        assert!((10 * RATE..=20 * RATE).contains(&n), "{n}");
    }
}

/// What a player asks of a film before it plays, in its order: the bytes it reads for it. (user-stria's `Session::open`.)
fn opened(film: &Arc<dyn Counted>) -> (Demuxer, Result<Box<dyn Source>, Error>, u64) {
    let mut d = Demuxer::open_indexed_at(film.clone().file(), player()).expect("opens");
    d.try_fill_colour(|_, _| None).expect("reads");
    d.first_pts(0).expect("reads");
    let mut rate = d.share();
    let limit = rate.limit_reads(2 << 20);
    for _ in 0..24 {
        if !matches!(rate.try_next_of(0), Ok(Some(_))) {
            break;
        }
    }
    rate.end_limit(limit);
    let s = open_demuxed(d.share());
    d.first_pts(1).expect("reads");
    (d, s, film.count())
}
trait Counted: Send + Sync {
    fn file(self: Arc<Self>) -> Arc<dyn ReadAt>;
    fn count(&self) -> u64;
}
impl Counted for Long {
    fn file(self: Arc<Self>) -> Arc<dyn ReadAt> {
        self
    }
    fn count(&self) -> u64 {
        self.read.load(Relaxed)
    }
}
/// The most a player's open reads.
const OPEN: u64 = 32 << 20;

/// D46 of the review of eb5fe3ca9 (MKVLATESOUND): the open of a film whose sound begins an hour and a half in reads no more than another's,
/// whatever its Clusters are; the sound is silent until it begins, and is at its time in play and after a seek.
#[test]
fn a_late_sound_is_placed_when_it_is_met() {
    let ways = [CUED, BARE, Way { sized: false, ..BARE }, Way { sized: false, duration: true, ..BARE }, Way { cluster: 20 << 20, ..BARE }, Way { cluster: 20 << 20, sized: false, ..BARE }, Way { cluster: 20 << 20, ..CUED }];
    for way in ways {
        for begins in [0, 5437] {
            let film = long(Way { begins, ..way });
            let (d, s, read) = opened(&(film.clone() as Arc<dyn Counted>));
            let name = format!("{way:?}, a sound from {begins} s");
            eprintln!("DEMUXSIZE {name}: {read} B read by a player's open; {} s long", d.duration_ns() / 1_000_000_000);
            assert!(read <= OPEN, "{name}: {read}");
            assert!((d.duration_ns() / 1_000_000_000).abs_diff(FILM_S) < 60, "{name}: {}", d.duration_ns());
            let mut s = s.expect("the sound opens");
            if begins == 0 {
                continue;
            }
            let first = (begins * RATE).div_ceil(PACK) * PACK;
            assert!((s.info().frames.expect("a length") / RATE).abs_diff(FILM_S) < 60, "{name}");
            // sought before it, into it, and before it again: silence, then each frame within a tick of its own time
            let mut pcm = Pcm::default();
            for to in [first - 3 * RATE, first + 1000 * RATE, 100 * RATE, first - RATE] {
                let p = s.seek(to).expect("seeks").expect("a place");
                assert!(p.sample <= to && to - p.sample < 2 * PACK, "{name}: {to} {}", p.sample);
                let mut at = p.sample;
                while at < to + 5 * RATE && s.block(&mut pcm).expect("a block") {
                    for i in 0..pcm.frames as u64 {
                        let (x, t) = ((pcm.flt[0][i as usize] * 32768.0) as i16, at + i);
                        if t + 96 < first {
                            assert_eq!(x, 0, "{name}: frame {t}");
                        } else if t > first + 96 {
                            assert!((x.wrapping_sub(t as i16) as i32).abs() <= 96, "{name}: frame {t} is {x}");
                        }
                    }
                    at += pcm.frames as u64;
                }
                assert!(at >= to + 5 * RATE, "{name}");
            }
        }
    }
}

/// 64 small Clusters with pictures, one of 2 GB of Voids with a picture here and there, and the sound in a last one at a time near 2^63 ns.
struct Trap {
    head: Vec<u8>,
    tail: Vec<u8>,
    read: AtomicU64,
}
const TRAP: u64 = 2 << 30;
impl ReadAt for Trap {
    fn len(&self) -> u64 {
        self.head.len() as u64 + TRAP + self.tail.len() as u64
    }
    fn read_at(&self, at: u64, b: &mut [u8]) -> Result<usize, ReadFault> {
        const UNIT: u64 = 32 << 10;
        let mut unit = [&[0xA3, 0x85, 0x81, 0, 0, 0x80, 1][..], &[0xEC], &(0x0100_0000_0000_0000u64 | (UNIT - 16)).to_be_bytes()].concat();
        unit.resize(UNIT as usize, 0);
        for (i, x) in b.iter_mut().enumerate() {
            let p = at + i as u64;
            *x = match p.checked_sub(self.head.len() as u64) {
                None => self.head[p as usize],
                Some(q) if q < TRAP => unit[(q % UNIT) as usize],
                Some(q) => match self.tail.get((q - TRAP) as usize) {
                    Some(x) => *x,
                    None => return Ok(i),
                },
            };
        }
        self.read.fetch_add(b.len() as u64, Relaxed);
        Ok(b.len())
    }
}
impl Counted for Trap {
    fn file(self: Arc<Self>) -> Arc<dyn ReadAt> {
        self
    }
    fn count(&self) -> u64 {
        self.read.load(Relaxed)
    }
}

/// D47 of the same review: a file made to have a big Cluster read again and again: its whole open keeps to the same number of bytes.
#[test]
fn a_made_file_has_no_more_read_at_its_open() {
    let of = long(Way { cues: false, duration: false, ..CUED });
    let block = |track: u8, len: usize| el(&[0xA3], &[&[0x80 | track, 0, 0, 0x80][..], &vec![1; len]].concat());
    let time = |t: u64| el(&[0xE7], &t.to_be_bytes());
    for sized in [true, false] {
        for before in [0, 64] {
            let mut head = of.head.clone();
            let seg = head.windows(4).position(|w| w == [0x18, 0x53, 0x80, 0x67]).expect("a Segment");
            head[seg + 4..seg + 12].copy_from_slice(&0x01FF_FFFF_FFFF_FFFFu64.to_be_bytes());
            for i in 0..before {
                head.extend(el(&[0x1F, 0x43, 0xB6, 0x75], &[time(i * 1000), block(1, 20)].concat()));
            }
            head.extend([0x1F, 0x43, 0xB6, 0x75]);
            let t = time(before * 1000);
            head.extend((if sized { 0x0100_0000_0000_0000 | (TRAP + t.len() as u64) } else { 0x01FF_FFFF_FFFF_FFFF }).to_be_bytes());
            head.extend(t);
            let tail = el(&[0x1F, 0x43, 0xB6, 0x75], &[time((1 << 63) / 1_000_000 - 100_000), block(2, 2048), block(1, 20)].concat());
            let file = Arc::new(Trap { head, tail, read: AtomicU64::new(0) });
            let (_, s, read) = opened(&(file.clone() as Arc<dyn Counted>));
            eprintln!("DEMUXSIZE a trap, sizes {sized}, {before} before it: {read} B read by the open, a sound {}", s.is_ok());
            assert!(read <= OPEN, "sizes {sized}, {before}: {read}");
        }
    }
}

/// D45 of the same review: a film with 16-bit PCM and one with Opus, joined: not a frame of the second is played as samples.
#[test]
fn opus_behind_pcm_is_not_played_as_samples() {
    let pcm: Vec<i16> = (0..240_000).map(|i| (i as i16) | 1).collect();
    let (head, pk) = opus();
    for unknown in [false, true] {
        let o = MkvOptions { unknown_size_cluster: unknown, unknown_size_segment: unknown, duration: !unknown, ..Default::default() };
        let one = build::mkv(&[build::pcm16_track(1, 48_000, 1, &pcm, 960)], &o);
        let two = sound("A_OPUS", head.clone(), 48_000, 1, &pk, 2, &o);
        let f = [&one[..], &two].concat();
        let file = Arc::new(File(f, u64::MAX, AtomicU64::new(0)));
        let d = Demuxer::open_indexed_at(file, player()).expect("opens");
        let mut s = open_demuxed(d.share()).expect("the sound opens");
        for from in [0, 200_000] {
            let at = s.seek(from).expect("seeks").expect("a place").sample;
            let out = all_of(&mut *s);
            assert!(out.len() as u64 + at >= 240_000 && out[..(240_000 - at) as usize] == pcm[at as usize..], "unknown sizes {unknown}, from {from}: {}", out.len());
            assert!(out[(240_000 - at) as usize..].iter().all(|&x| x == 0), "unknown sizes {unknown}, from {from}: Opus is played");
        }
        assert!(d.damage().expect("by Cluster").other_kind(), "unknown sizes {unknown}");
    }
}

/// 20 s of pictures and sound a Block each; `edit` may change or take out a sound's Block (its number, its time in ms, relative to its Cluster).
fn blocks(mut edit: impl FnMut(usize, i16) -> Option<i16>, o: &MkvOptions) -> (Vec<u8>, Vec<i16>) {
    let pcm: Vec<i16> = (0..960_000).map(|i| (i as i16) | 1).collect();
    let mut f = build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 500, 25), build::pcm16_track(2, 48_000, 1, &pcm, 960)], o);
    let whole = Demuxer::open(f.clone()).expect("opens");
    let sound: Vec<usize> = whole.samples().iter().filter(|s| s.track_index == 1).map(|s| s.offset as usize).collect();
    for (k, at) in sound.into_iter().enumerate() {
        let rel = i16::from_be_bytes([f[at - 3], f[at - 2]]);
        match edit(k, rel) {
            Some(t) => f[at - 3..at - 1].copy_from_slice(&t.to_be_bytes()),
            None => f[at - 4] = 0x83, // of a track that is not declared
        }
    }
    (f, pcm)
}

fn all_of(s: &mut dyn Source) -> Vec<i16> {
    let (mut p, mut out) = (Pcm::default(), Vec::new());
    while s.block(&mut p).expect("a block") {
        out.extend(p.flt[0][..p.frames].iter().map(|x| (x * 32768.0) as i16));
    }
    out
}

/// D39 of the review of 2784ecb04: a Cluster's false time, and a Block's, do not silence the sound, nor leave it late.
#[test]
fn a_false_time_does_not_silence_the_sound() {
    for unknown in [false, true] {
        let o = MkvOptions { cluster_blocks: 75, unknown_size_cluster: unknown, unknown_size_segment: unknown, ..Default::default() };
        let (good, pcm) = blocks(|_, t| Some(t), &o);
        let at: Vec<usize> = (0..good.len() - 4).filter(|&i| good[i..i + 4] == [0x1F, 0x43, 0xB6, 0x75]).collect();
        let e7 = (at[6] + 4..at[6] + 16).find(|&i| good[i] == 0xE7 && good[i + 1] & 0xF0 == 0x80).expect("a Timestamp");
        let n = (good[e7 + 1] & 15) as usize;
        for bit in [0x80u8, 0x40] {
            let mut f = good.clone();
            f[e7 + 2] |= bit;
            assert!(f != good && n >= 2);
            let out = all_of(&mut *by_cluster(&f, u64::MAX).expect("opens").0);
            let lost = out.iter().filter(|&&x| x == 0).count();
            assert!(lost < 4_800 && out.len().abs_diff(pcm.len()) < 4_800, "unknown sizes {unknown}, bit {bit:#x}: {lost} silent of {}", out.len());
            assert_eq!(out[900_000..], pcm[900_000 + pcm.len() - out.len()..], "unknown sizes {unknown}");
        }
        // one Block 30 s late, and one 3 s late: that much silence at most, and the sound is in time again
        for (late, most) in [(30_000, 0), (3_000, 144_000)] {
            let (f, _) = blocks(|k, t| Some(if k == 400 { t + late } else { t }), &o);
            let out = all_of(&mut *by_cluster(&f, u64::MAX).expect("opens").0);
            assert!(out.iter().filter(|&&x| x == 0).count() <= most, "{late} ms");
            assert!(out.len().abs_diff(pcm.len()) <= 4_800 && out[900_000..940_000].iter().zip(&pcm[900_000..]).all(|(a, b)| a == b), "{late} ms: {}", out.len());
        }
    }
}

/// D40 of the same review: a call that lost one packet of 20 ms in every tenth: the sound does not run ahead.
#[test]
fn many_small_holes_do_not_add_up() {
    let (f, pcm) = blocks(|k, t| (k % 10 != 9 || k > 990).then_some(t), &MkvOptions::default());
    let out = all_of(&mut *by_cluster(&f, u64::MAX).expect("opens").0);
    assert!(out.len().abs_diff(pcm.len()) <= 5_800, "{}", out.len());
    // each frame that is heard is within a tenth of a second, and a packet, of its time (the frames are told apart mod 2^16)
    for (i, &x) in out.iter().enumerate().filter(|(_, x)| **x != 0) {
        let off = (x as u16).wrapping_sub(i as u16 | 1) as i16 as i32;
        assert!((-960..=5_800).contains(&off), "frame {i} is {off} early");
    }
}

/// D41 of the same review: times that lie at the end of 64 bits, at a rate of 4 GHz: no sum wraps.
#[test]
fn places_do_not_wrap() {
    let bytes = |id: &[u8], b: &[u8]| el(id, b);
    let head = bytes(&[0x1A, 0x45, 0xDF, 0xA3], &bytes(&[0x42, 0x82], b"matroska"));
    let track = [bytes(&[0xD7], &[1]), bytes(&[0x83], &[2]), bytes(&[0x86], b"A_PCM/INT/LIT"), bytes(&[0xE1], &[bytes(&[0xB5], &4_000_000_000f64.to_be_bytes()), bytes(&[0x9F], &[1]), bytes(&[0x62, 0x64], &[16])].concat())].concat();
    let at = |t: u64| bytes(&[0x1F, 0x43, 0xB6, 0x75], &[bytes(&[0xE7], &t.to_be_bytes()), bytes(&[0xA3], &[&[0x81, 0, 0, 0x80][..], &[1; 64]].concat())].concat());
    let mut asked = 0;
    for t in [1u64 << 62, i64::MAX as u64 - 2_000_000_000] {
        let body = [bytes(&[0x15, 0x49, 0xA9, 0x66], &bytes(&[0x2A, 0xD7, 0xB1], &1u32.to_be_bytes())), bytes(&[0x16, 0x54, 0xAE, 0x6B], &bytes(&[0xAE], &track)), at(0), at(t), at(t + 1_000_000_000)].concat();
        let f = [head.clone(), bytes(&[0x18, 0x53, 0x80, 0x67], &body)].concat();
        let Ok((mut s, _)) = by_cluster(&f, u64::MAX) else { continue };
        let mut p = Pcm::default();
        for to in [0, u64::MAX, 1 << 62] {
            let _ = s.seek(to);
            for _ in 0..50 {
                asked += s.block(&mut p).is_ok_and(|b| b) as u32;
            }
        }
    }
    assert!(asked > 0, "neither file was opened and played: nothing was tested");
}

/// D31 of the same review: a Cluster passed over: the sound is silent for as long, and goes on beside its pictures.
#[test]
fn a_sound_waits_for_its_pictures_over_a_skipped_cluster() {
    for unknown in [false, true] {
        let pcm: Vec<i16> = (0..960_000).map(|i| (i as i16) | 1).collect();
        let o = MkvOptions { cluster_blocks: 75, unknown_size_cluster: unknown, unknown_size_segment: unknown, ..Default::default() };
        let mut f = build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 500, 25), build::pcm16_track(2, 48_000, 1, &pcm, 960)], &o);
        let at: Vec<usize> = (0..f.len() - 4).filter(|&i| f[i..i + 4] == [0x1F, 0x43, 0xB6, 0x75]).collect();
        // two holes: a Cluster's head and all of it, and two in a row
        for k in [4, 9, 10] {
            f[at[k]..at[k + 1]].fill(0xFF);
        }
        let mut s = by_cluster(&f, u64::MAX).expect("opens").0;
        assert_eq!(s.info().frames, Some(960_000));
        let (mut p, mut out) = (Pcm::default(), Vec::new());
        while s.block(&mut p).expect("a block") {
            out.extend(p.flt[0][..p.frames].iter().map(|x| (x * 32768.0) as i16));
        }
        assert_eq!(out.len(), 960_000);
        let lost = out.iter().filter(|&&x| x == 0).count();
        assert!((3 * 24_000..3 * 72_000).contains(&lost), "{lost} frames silent");
        assert!(out.iter().zip(&pcm).all(|(a, b)| *a == 0 || a == b), "unknown sizes {unknown}: a frame is not at its time");
        let gone = out.iter().position(|&x| x == 0).unwrap();
        // into the hole, and past it
        for t in [gone as u64 + 30_000, 700_000, gone as u64 - 5] {
            let q = s.seek(t).expect("seeks").expect("a place").sample as usize;
            assert!(q as u64 <= t);
            let mut v = Vec::new();
            while v.len() < 60_000 && s.block(&mut p).expect("a block") {
                v.extend(p.flt[0][..p.frames].iter().map(|x| (x * 32768.0) as i16));
            }
            assert!(v[..] == out[q..q + v.len()], "unknown sizes {unknown}: from {t}");
        }
    }
    // Opus and Vorbis: as long as the whole one
    for (name, f) in sounds().into_iter().filter(|s| s.0.contains("plain") && !s.0.starts_with("pcm")) {
        let mut f = f;
        let at: Vec<usize> = (0..f.len() - 4).filter(|&i| f[i..i + 4] == [0x1F, 0x43, 0xB6, 0x75]).collect();
        assert!(at.len() > 4, "{name}: {} Clusters", at.len());
        let k = at.len() / 2;
        let total = by_cluster(&f, u64::MAX).expect("opens").0.info().frames.unwrap();
        f[at[k]..at[k] + 40].fill(0xFF);
        let mut s = by_cluster(&f, u64::MAX).expect("opens").0;
        assert_eq!(s.info().frames, Some(total), "{name}");
        let (mut p, mut n, mut quiet) = (Pcm::default(), 0, 0u64);
        while s.block(&mut p).expect("a block") {
            n += p.frames as u64;
            let still = if p.float { p.flt[0][..p.frames].iter().all(|&x| x == 0.0) } else { p.int[0][..p.frames].iter().all(|&x| x == 0) };
            quiet += if still { p.frames as u64 } else { 0 };
        }
        eprintln!("DEMUXSIZE {name}: {n} frames of {total}, {quiet} silent");
        assert!(n.abs_diff(total) < 4800, "{name}: {n} of {total}");
        assert!(quiet > 4800, "{name}");
    }
}

/// D32 of the same review: a sound of which no packet was met is not called damaged.
#[test]
fn a_sound_not_found_is_not_called_damaged() {
    let f = build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 250, 25), build::pcm16_track(2, 48_000, 1, &[], 960)], &MkvOptions::default());
    let Err(e) = by_cluster(&f, u64::MAX) else { panic!("no sound is there") };
    assert_eq!(audio_core::container::why(&e), demux_core::Why::Missing);
}

/// Bytes in hand that are not said to be: a file. Its call `fail` fails.
struct File(Vec<u8>, u64, AtomicU64);
impl ReadAt for File {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        if self.2.fetch_add(1, Relaxed) == self.1 {
            return Err(ReadFault::Busy("once".into()));
        }
        self.0.read_at(offset, buf)
    }
}

fn data(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap()
}

/// `packets` as a Matroska's one sound track, `times` over.
fn sound(codec_id: &'static str, config: Vec<u8>, rate: u32, ch: u16, packets: &[(Vec<u8>, u32)], times: usize, o: &MkvOptions) -> Vec<u8> {
    let mut t = 0i64;
    let samples = (0..times).flat_map(|_| packets).map(|(data, n)| {
        let s = SampleSpec { data: data.clone(), dts: t, pts: t, duration: (*n).max(1), keyframe: true };
        t += *n as i64;
        s
    }).collect();
    let spec = TrackSpec { id: 1, kind: demux_core::TrackKind::Audio, fourcc: *b"none", config_box: None, codec_id, config, timescale: rate, width: 0, height: 0, sample_rate: rate, channels: ch, bit_depth: 0, default_duration_ns: 0 };
    build::mkv(&[MediaTrack { spec, samples }], o)
}

fn opus() -> (Vec<u8>, Vec<(Vec<u8>, u32)>) {
    let bits = data("opus/t01.bit");
    let (mut pk, mut p) = (Vec::new(), 0);
    while p + 8 <= bits.len() && pk.len() < 300 {
        let n = u32::from_be_bytes(bits[p..p + 4].try_into().unwrap()) as usize;
        let pkt = bits[p + 8..p + 8 + n].to_vec();
        p += 8 + n;
        let (toc, _, sizes) = audio_core::opus::decoder::parse_packet(&pkt).unwrap();
        pk.push((pkt, sizes.len() as u32 * audio_core::opus::decoder::packet_samples_per_frame(toc, 48_000) as u32));
    }
    let head = [&b"OpusHead"[..], &[1, 2, 0x38, 1], &48_000u32.to_le_bytes(), &[0, 0, 0]].concat();
    (head, pk)
}

fn vorbis(name: &str, ends: bool) -> (Vec<u8>, u32, u16, Vec<(Vec<u8>, u32)>) {
    let mut r = audio_core::ogg::OggReader::new(audio_core::io::ByteStream::new(Box::new(audio_core::io::VecReader::new(data(name)))));
    let mut pk = Vec::new();
    while let Some(p) = r.next_packet().unwrap() {
        pk.push(p.data);
    }
    let mut cfg = vec![2u8];
    for h in &pk[..2] {
        cfg.extend(vec![255; h.len() / 255]);
        cfg.push((h.len() % 255) as u8);
    }
    pk[..3].iter().for_each(|h| cfg.extend(h));
    let s = audio_core::vorbis::Setup::parse(&pk[0], &pk[2]).unwrap();
    let size = |p: &[u8]| s.packet_blocksize(p).unwrap_or(0) as u32;
    // a packet's time is where its output begins, so its length is a / 4 + b / 4 with the one before it (the first one of all decodes
    // to nothing and is given a length all the same, as some do); `ends`: it is where its output ends, as others write it
    let n = pk.len();
    let packets = (3..n).map(|i| (pk[i].clone(), size(&pk[i]) / 4 + size(&pk[if ends { if i + 1 < n { i + 1 } else { 3 } } else if i > 3 { i - 1 } else { n - 1 }]) / 4)).collect();
    (cfg, s.rate, s.channels as u16, packets)
}

fn block(p: &Pcm) -> (usize, Vec<Vec<f32>>, Vec<Vec<i32>>) {
    let (f, i) = if p.float { (&p.flt[..], &p.int[..0]) } else { (&p.flt[..0], &p.int[..]) };
    (p.frames, f.iter().map(|c| c[..p.frames].to_vec()).collect(), i.iter().map(|c| c[..p.frames].to_vec()).collect())
}

fn sounds() -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    for (how, o) in [
        ("plain", MkvOptions::default()),
        ("plain, times of the ends", MkvOptions::default()),
        ("laced", MkvOptions { lace: 4, cluster_blocks: 7, ..Default::default() }),
        ("unknown sizes, no Duration", MkvOptions { unknown_size_cluster: true, unknown_size_segment: true, duration: false, ..Default::default() }),
        ("laced by eight", MkvOptions { lace: 8, cluster_blocks: 7, ..Default::default() }),
        ("cut at its end", MkvOptions { discard_last_ns: 7_000_000, ..Default::default() }),
    ] {
        let (head, pk) = opus();
        v.push((format!("opus, {how}"), sound("A_OPUS", head, 48_000, 2, &pk, 6, &o)));
        for name in ["v01", "v02"] {
            if how.starts_with("laced") {
                continue; // the writer gives a Vorbis lace no times of its own
            }
            let (cfg, rate, ch, pk) = vorbis(&format!("vorbis/{name}.ogg"), how == "plain, times of the ends");
            v.push((format!("vorbis {name}, {how}"), sound("A_VORBIS", cfg, rate, ch, &pk, 6, &o)));
        }
        if how == "laced" {
            v.push(("opus, no key flags".into(), without_keys(&sound("A_OPUS", opus().0, 48_000, 2, &opus().1, 2, &MkvOptions::default()))));
        }
        let pcm: Vec<i16> = (0..400_000).map(|i| i as i16).collect();
        v.push((format!("pcm, {how}"), build::mkv(&[build::pcm16_track(1, 44_100, 2, &pcm, 1000)], &o)));
    }
    v
}

/// `f` (sizes known) with no SimpleBlock's key flag set.
fn without_keys(f: &[u8]) -> Vec<u8> {
    let mut f = f.to_vec();
    let d = Demuxer::open(f.clone()).expect("opens");
    for s in d.samples() {
        let at = s.offset as usize - 1; // the flags end a SimpleBlock's head
        assert_eq!(f[at], 0x80);
        f[at] = 0;
    }
    f
}

fn listed(f: &[u8]) -> Box<dyn Source> {
    open_demuxed(Demuxer::open(f.to_vec()).expect("opens")).expect("the door")
}
fn by_cluster(f: &[u8], fail: u64) -> Result<(Box<dyn Source>, Arc<File>), Error> {
    let file = Arc::new(File(f.to_vec(), fail, AtomicU64::new(0)));
    let d = Demuxer::open_indexed_at(file.clone(), player()).map_err(|_| Error::Io)?;
    assert!(d.by_cluster());
    open_demuxed(d).map(|s| (s, file))
}

#[test]
fn a_sound_by_cluster_is_the_listed_one() {
    for (name, f) in sounds() {
        let (mut want, (mut got, _)) = (listed(&f), by_cluster(&f, u64::MAX).expect("opens"));
        let total = want.info().frames.expect("a length");
        assert_eq!(got.info().frames, Some(total), "{name}");
        if name.starts_with("pcm") {
            // the listed door joins packets to blocks of its own: held to each other as they are heard
            let (mut a, mut b) = (Decoder::from_source(want), Decoder::from_source(got));
            let same = |a: &mut Decoder, b: &mut Decoder, frames: usize| {
                let hear = |d: &mut Decoder| {
                    let (mut v, mut buf) = (Vec::new(), [0f32; 2000]);
                    while v.len() < frames * 2 {
                        let most = buf.len().min(frames * 2 - v.len());
                        match d.next(&mut buf[..most]).expect("plays") {
                            0 => break,
                            n => v.extend_from_slice(&buf[..n * 2]),
                        }
                    }
                    v
                };
                assert!(hear(a) == hear(b), "{name}");
            };
            same(&mut a, &mut b, usize::MAX / 2);
            for i in 0..62 {
                let t = total * i / 60 + i * 13;
                let (x, y) = (a.seek_sample(t).expect("seeks").expect("a place"), b.seek_sample(t).expect("seeks").expect("a place"));
                assert_eq!((y.landed, y.exact), (x.landed, x.exact), "{name}: to {t}");
                same(&mut a, &mut b, 5000);
            }
            continue;
        }
        let (mut a, mut b) = (Pcm::default(), Pcm::default());
        let mut frames = 0;
        while want.block(&mut a).expect("a block") {
            assert!(got.block(&mut b).expect("a block"), "{name}: ends at {frames}");
            assert!(block(&a) == block(&b), "{name}: at {frames}");
            frames += a.frames as u64;
        }
        assert!(!got.block(&mut b).expect("the end"), "{name}");
        // sixty places, and past the end
        for i in 0..62 {
            let t = total * i / 60 + i * 13;
            let (x, y) = (want.seek(t).expect("seeks").expect("a place"), got.seek(t).expect("seeks").expect("a place"));
            assert_eq!((y.sample, y.byte, y.exact), (x.sample, x.byte, x.exact), "{name}: to {t} of {total}");
            for _ in 0..6 {
                let (more, same) = (want.block(&mut a).expect("a block"), got.block(&mut b).expect("a block"));
                assert_eq!(more, same, "{name}: after {t}");
                assert!(!more || block(&a) == block(&b), "{name}: after {t}");
            }
        }
    }
}

#[test]
fn a_fault_in_a_sound_by_cluster_is_io_and_the_block_is_asked_again() {
    for (name, f) in sounds().into_iter().take(3) {
        let mut want = Vec::new();
        let (mut s, file) = by_cluster(&f, u64::MAX).expect("opens");
        let opened = file.2.load(Relaxed);
        let mut pcm = Pcm::default();
        while s.block(&mut pcm).expect("a block") {
            want.push(block(&pcm));
        }
        let all = file.2.load(Relaxed);
        for k in (0..opened).step_by((opened as usize / 20).max(1)) {
            assert!(matches!(by_cluster(&f, k), Err(Error::Io)), "{name}: call {k} of the open");
        }
        for k in (opened..all).step_by(((all - opened) as usize / 25).max(1)) {
            let (mut s, _) = by_cluster(&f, k).expect("opens");
            let (mut got, mut faults) = (Vec::new(), 0);
            loop {
                match s.block(&mut pcm) {
                    Ok(true) => got.push(block(&pcm)),
                    Ok(false) => break,
                    Err(Error::Io) => faults += 1,
                    Err(e) => panic!("{name}: {e:?}"),
                }
            }
            assert!(faults == 1 && got == want, "{name}: call {k}, {faults} faults");
        }
    }
}

/// Packets of a frame each, a Cluster each: what is remembered of the Clusters met has an end.
#[test]
fn the_clusters_remembered_are_bounded() {
    let pcm: Vec<i16> = (0..100_000u32).map(|i| i as i16).collect();
    let f = build::mkv(&[build::pcm16_track(1, 1000, 1, &pcm, 1)], &MkvOptions { cluster_blocks: 1, ..Default::default() });
    let file = Arc::new(File(f, u64::MAX, AtomicU64::new(0)));
    let before = LIVE.get().0;
    let mut d = Demuxer::open_indexed_at(file, player()).expect("opens");
    LIVE.set((LIVE.get().0, LIVE.get().0));
    let mut n = 0;
    while let Some(p) = d.try_next_packet().expect("reads") {
        assert_eq!(p.data, (n as i16).to_le_bytes());
        n += 1;
    }
    let held = LIVE.get().1 - before;
    assert!(n == 100_000 && held < 5 << 20 && held as u64 <= d.window_bytes() + (1 << 20), "{n} packets, {held} B held");
    for t in [99_999i64, 3, 50_001, 77_777, 20_000] {
        assert_eq!(d.try_seek_track(0, t * 1_000_000), Ok(Some(t * 1_000_000)));
        assert_eq!(d.try_next_packet().expect("reads").expect("a packet").data, (t as i16).to_le_bytes());
    }
}

/// The review's D21: the first packet's time is past what 64 bits hold and the second one's is 0, so a search for the end met one packet
/// from the same place for ever. A step here is a call of the source.
#[test]
fn a_sound_whose_times_cannot_be_searched_is_refused_in_bounded_steps() {
    let track = el(&[0xAE], &[el(&[0xD7], &[1]), el(&[0x83], &[2]), el(&[0x86], b"A_PCM/INT/LIT"), el(&[0xE1], &[el(&[0xB5], &48_000f64.to_be_bytes()), el(&[0x9F], &[1]), el(&[0x62, 0x64], &[16])].concat())].concat());
    let body = [
        el(&[0x15, 0x49, 0xA9, 0x66], &el(&[0x2A, 0xD7, 0xB1], &(1u64 << 62).to_be_bytes())),
        el(&[0x16, 0x54, 0xAE, 0x6B], &track),
        el(&[0x1F, 0x43, 0xB6, 0x75], &[el(&[0xE7], &[0]), el(&[0xA3], &[0x81, 0, 2, 0x80, 1, 2, 3, 4]), el(&[0xA3], &[0x81, 0, 0, 0x80, 1, 2, 3, 4])].concat()),
    ].concat();
    let f = [el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska")), el(&[0x18, 0x53, 0x80, 0x67], &body)].concat();
    let steps = Arc::new(Steps(f, AtomicU64::new(0), 5_000));
    let d = Demuxer::open_indexed_at(steps.clone(), player()).expect("opens");
    assert!(d.by_cluster());
    let e = open_demuxed(d).err().expect("refused");
    let n = steps.1.load(Relaxed);
    assert!(matches!(e, Error::Invalid(_)) && audio_core::container::why(&e) == demux_core::Why::Damaged, "{e:?} after {n} steps");
    eprintln!("DEMUXSIZE D21: {n} steps");
    assert!(n < 1_000, "{n} steps");
}

/// Bytes that count the calls and read no more past the last one allowed: a loop without end is an error and a count, not a hang.
struct Steps(Vec<u8>, AtomicU64, u64);
impl ReadAt for Steps {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        if self.1.fetch_add(1, Relaxed) >= self.2 {
            return Err(ReadFault::Gone("too many steps".into()));
        }
        self.0.read_at(offset, buf)
    }
}

/// The door of a sound by Cluster over changed files: opened, sought and played in bounded steps, with no panic.
#[test]
fn changed_sounds_end_in_bounded_steps() {
    const STEPS: u64 = 60_000;
    let mut files: Vec<Vec<u8>> = Vec::new();
    let (head, pk) = opus();
    let (cfg, rate, ch, vb) = vorbis("vorbis/v01.ogg", false);
    let pcm: Vec<i16> = (0..3000).map(|i| i as i16).collect();
    for o in [MkvOptions { cluster_blocks: 3, ..Default::default() }, MkvOptions { cluster_blocks: 5, unknown_size_cluster: true, duration: false, discard_last_ns: 1_000_000, ..Default::default() }] {
        files.push(sound("A_OPUS", head.clone(), 48_000, 2, &pk[..12], 1, &o));
        files.push(sound("A_VORBIS", cfg.clone(), rate, ch, &vb[..12.min(vb.len())], 1, &o));
        files.push(build::mkv(&[build::pcm16_track(1, 8000, 1, &pcm, 100)], &o));
    }
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut r = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as usize % n.max(1)
    };
    let (mut opened, mut most) = (0, 0);
    for i in 0..3000 {
        let mut f = files[i % files.len()].clone();
        for _ in 0..1 + r(4) {
            // the scale, the times, sizes and heads: all of a small file's bytes, the ones after an element's ID more often
            let ids = [0xE7u8, 0xA3, 0xB1, 0x75, 0x89, 0xA0, 0xA2];
            let mut at = r(f.len());
            if r(2) == 0 {
                at = (at..f.len()).find(|&k| ids.contains(&f[k])).map_or(at, |k| (k + 1 + r(6)).min(f.len() - 1));
            }
            f[at] = [0, 0xFF, 0x80, 0x7F, 1, r(256) as u8, f[at] ^ 1 << r(8)][r(7)];
        }
        if r(8) == 0 {
            f.truncate(r(f.len()));
        }
        let steps = Arc::new(Steps(f.clone(), AtomicU64::new(0), STEPS));
        let Ok(d) = Demuxer::open_indexed_at(steps.clone(), player()) else { continue };
        if let Ok(mut s) = open_demuxed(d) {
            opened += 1;
            let total = s.info().frames.unwrap_or(0);
            let mut p = Pcm::default();
            for t in [0, total / 2, total, u64::MAX / 4] {
                for _ in 0..40 {
                    if !s.block(&mut p).unwrap_or(false) {
                        break;
                    }
                }
                let _ = s.seek(t);
            }
        }
        let n = steps.1.load(Relaxed);
        most = most.max(n);
        assert!(n < STEPS, "file {i}: {n} steps and no end, {} B", f.len());
    }
    eprintln!("DEMUXSIZE changed sounds: {opened} of 3000 opened, {most} steps at most");
    assert!(opened > 500);
}
