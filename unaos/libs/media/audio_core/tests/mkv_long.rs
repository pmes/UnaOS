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
}

fn cluster(i: u64, o: &mut Vec<u8>) {
    let ms = |n: u64, of: u64| (n * 1000 + of / 2) / of;
    o.clear();
    o.extend([0x1F, 0x43, 0xB6, 0x75]);
    o.extend((0x0100_0000_0000_0000 | (CLUSTER as u64 - 12)).to_be_bytes());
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
        while p * PACK * FPS < (k + 1) * RATE && p * PACK < TOTAL {
            let n = PACK.min(TOTAL - p * PACK);
            block(2, ms(p * PACK, RATE), true, n as usize * 2, &mut |o| o.extend((p * PACK..p * PACK + n).flat_map(|f| (f as i16).to_le_bytes())));
            p += 1;
        }
    }
    let void = CLUSTER - o.len() - 9;
    o.push(0xEC);
    o.extend((0x0100_0000_0000_0000 | void as u64).to_be_bytes());
    o.resize(CLUSTER, 0);
}

impl ReadAt for Long {
    fn len(&self) -> u64 {
        self.head.len() as u64 + FILM_S / CLUSTER_S * CLUSTER as u64 + self.tail.len() as u64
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
        let i = at / CLUSTER as u64;
        if i >= FILM_S / CLUSTER_S {
            return copy(&self.tail, at - FILM_S / CLUSTER_S * CLUSTER as u64, buf);
        }
        let mut kept = self.kept.lock().unwrap();
        if kept.0 != i {
            kept.0 = i;
            cluster(i, &mut kept.1);
        }
        copy(&kept.1, at % CLUSTER as u64, buf)
    }
}

/// `cues`: a SeekHead first, a Cue for each keyframe after the Clusters, and the Duration; else none of these.
fn long(cues: bool) -> Arc<Long> {
    let f = |v: f64| v.to_be_bytes();
    let track = |n: u8, kind: u8, codec: &[u8], more: Vec<u8>| el(&[0xAE], &[el(&[0xD7], &[n]), el(&[0x83], &[kind]), el(&[0x86], codec), more].concat());
    let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &[
        track(1, 1, b"V_VP9", el(&[0xE0], &[el(&[0xB0], &[1, 0]), el(&[0xBA], &[1, 0])].concat())),
        track(2, 2, b"A_PCM/INT/LIT", el(&[0xE1], &[el(&[0xB5], &f(RATE as f64)), el(&[0x9F], &[1]), el(&[0x62, 0x64], &[16])].concat())),
    ].concat());
    let info = el(&[0x15, 0x49, 0xA9, 0x66], &[el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()), if cues { el(&[0x44, 0x89], &f(FILM_S as f64 * 1000.0)) } else { Vec::new() }].concat());
    let all = FILM_S / CLUSTER_S * CLUSTER as u64;
    let seek = |at: u64| if cues { el(&[0x11, 0x4D, 0x9B, 0x74], &el(&[0x4D, 0xBB], &[el(&[0x53, 0xAB], &[0x1C, 0x53, 0xBB, 0x6B]), el(&[0x53, 0xAC], &at.to_be_bytes())].concat())) } else { Vec::new() };
    let first = (seek(0).len() + info.len() + tracks.len()) as u64;
    let tail = if cues {
        let points: Vec<u8> = (0..FILM_S / 10).flat_map(|k| el(&[0xBB], &[el(&[0xB3], &(k * 10_000).to_be_bytes()), el(&[0xB7], &[el(&[0xF7], &[1]), el(&[0xF1], &(first + k * 10 / CLUSTER_S * CLUSTER as u64).to_be_bytes())].concat())].concat())).collect();
        el(&[0x1C, 0x53, 0xBB, 0x6B], &points)
    } else {
        Vec::new()
    };
    let ebml = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska"));
    let segment = [&[0x18, 0x53, 0x80, 0x67][..], &(0x0100_0000_0000_0000 | (first + all + tail.len() as u64)).to_be_bytes()].concat();
    let kept = (u64::MAX, Vec::with_capacity(CLUSTER));
    Arc::new(Long { head: [ebml, segment, seek(first + all), info, tracks].concat(), tail, kept: Mutex::new(kept), read: AtomicU64::new(0) })
}

fn player() -> OpenOptions {
    OpenOptions { by_cluster: true, whole_max: 1 << 20, window_max: 1 << 12, head_max: 16 << 20, ..Default::default() }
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
    for cues in [true, false] {
        let film = long(cues);
        assert!(film.len() > 4 << 30);
        let before = LIVE.get().0;
        LIVE.set((before, before));
        let mut d = Demuxer::open_indexed_at(film.clone(), player()).expect("opens");
        assert!(d.by_cluster() && !d.index().is_empty() == cues);
        assert_eq!(d.duration_ns() / 1_000_000_000, FILM_S);
        assert_eq!((d.first_pts(0), d.first_pts(1)), (Ok(Some(0)), Ok(Some(0))));
        let mut s = open_demuxed(d.share()).expect("the sound opens");
        assert_eq!(s.info().frames, Some(TOTAL), "cues={cues}");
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
            assert_eq!(d.try_seek_track(0, t as i64 * 1_000_000_000), Ok(Some(key as i64 * 1_000_000_000)), "cues={cues}");
            most = most.max(film.read.load(Relaxed));
            see(&mut d, key * FPS, (t + 1 - key) * FPS);
            let p = s.seek(t * RATE + 77).expect("seeks").expect("a place");
            assert_eq!((p.sample, p.exact), ((t * RATE + 77) / PACK * PACK, true), "cues={cues} t={t}");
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
        // ten minutes on end: what is held does not grow with them
        see(&mut d, FPS, 600 * FPS);
        let playing = LIVE.get().1 - before;
        eprintln!("DEMUXSIZE 3 h Matroska of {} B, cues={cues}: at most {at_open} B held and {read_open} B read at the open, {playing} B held in play, {most} B read by a seek; a reader's window {} B", film.len(), d.window_bytes());
        assert!(at_open < 4 << 20 && playing < 6 << 20, "{at_open} {playing}");
        // the Clusters from the keyframe on are read for their headers, twice, and the search's own
        assert!(most < 40 << 20, "{most} B read by a seek");
    }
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
        ("cut at its end", MkvOptions { discard_last_ns: 7_000_000, ..Default::default() }),
    ] {
        let (head, pk) = opus();
        v.push((format!("opus, {how}"), sound("A_OPUS", head, 48_000, 2, &pk, 6, &o)));
        for name in ["v01", "v02"] {
            if how == "laced" {
                continue; // the writer gives a Vorbis lace no times of its own
            }
            let (cfg, rate, ch, pk) = vorbis(&format!("vorbis/{name}.ogg"), how == "plain, times of the ends");
            v.push((format!("vorbis {name}, {how}"), sound("A_VORBIS", cfg, rate, ch, &pk, 6, &o)));
        }
        let pcm: Vec<i16> = (0..400_000).map(|i| i as i16).collect();
        v.push((format!("pcm, {how}"), build::mkv(&[build::pcm16_track(1, 44_100, 2, &pcm, 1000)], &o)));
    }
    v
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
