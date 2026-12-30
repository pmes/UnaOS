// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEMUXSIZE (LEDGER SR10602): hours of PCM through the container door. A container sample is one frame, as QuickTime writes sound,
//! so an hour has 172.8 million: the door opens the file, plays its first and its last second and seeks without a list of them. The
//! files are made as they are read; no bytes of the sound are held, and what the door allocates is counted.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use audio_core::container::open_demuxed;
use audio_core::{AudioDecoder, Decoder, Error, Pcm, Source};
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
// SAFETY: forwards to the system allocator unchanged; a request above 1 GiB is refused, so that the old door ends here.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if l.size() > 1 << 30 {
            return std::ptr::null_mut();
        }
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

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes(), &kind[..], body].concat()
}
fn w32(xs: &[u32]) -> Vec<u8> {
    xs.iter().flat_map(|x| x.to_be_bytes()).collect()
}
/// A `moov` of one 16-bit little-endian track with the sample table given.
fn moov(ch: u16, table: &[Vec<u8>]) -> Vec<u8> {
    let entry = [&[0u8; 6][..], &[0, 1], &[0; 8], &ch.to_be_bytes(), &[0, 16], &[0; 4], &w32(&[(RATE as u32) << 16])].concat();
    let stsd = bx(b"stsd", &[w32(&[0, 1]), bx(b"sowt", &entry)].concat());
    let minf = bx(b"minf", &bx(b"stbl", &[stsd, table.concat()].concat()));
    let hdlr = bx(b"hdlr", &[&w32(&[0, 0]), &b"soun"[..], &[0; 12]].concat());
    let mdia = bx(b"mdia", &[bx(b"mdhd", &w32(&[0, 0, 0, RATE as u32, 0, 0])), hdlr, minf].concat());
    let trak = bx(b"trak", &[bx(b"tkhd", &w32(&[0, 0, 0, 1, 0, 0])), mdia].concat());
    bx(b"moov", &[bx(b"mvhd", &w32(&[0, 0, 0, 1000, 0])), trak].concat())
}

/// `head`, then frame after frame: channel c of frame n is (n + c) as 16 bits.
struct Made {
    head: Vec<u8>,
    ch: u64,
    frames: u64,
    read: AtomicU64,
}
impl ReadAt for Made {
    fn len(&self) -> u64 {
        self.head.len() as u64 + self.frames * self.ch * 2
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let n = (buf.len() as u64).min(self.len().saturating_sub(offset)) as usize;
        self.read.fetch_add(n as u64, Relaxed);
        for (i, b) in buf[..n].iter_mut().enumerate() {
            let at = offset + i as u64;
            *b = match at.checked_sub(self.head.len() as u64) {
                None => self.head[at as usize],
                Some(p) => (((p / 2 / self.ch + p / 2 % self.ch) as i16).to_le_bytes())[(p % 2) as usize],
            };
        }
        Ok(n)
    }
}
fn made(head: Vec<u8>, ch: u16, secs: u64) -> Arc<Made> {
    Arc::new(Made { head, ch: ch as u64, frames: secs * RATE, read: AtomicU64::new(0) })
}

/// A progressive file: a chunk a second, a sample a frame.
fn progressive(ch: u16, secs: u64) -> Arc<Made> {
    let n = (secs * RATE) as u32;
    let head = |data: u64| {
        let co: Vec<u8> = (0..secs).flat_map(|s| (data + s * RATE * ch as u64 * 2).to_be_bytes()).collect();
        let t = [bx(b"stsz", &w32(&[0, ch as u32 * 2, n])), bx(b"stts", &w32(&[0, 1, n, 1])), bx(b"stsc", &w32(&[0, 1, 1, RATE as u32, 1])), bx(b"co64", &[w32(&[0, secs as u32]), co].concat())];
        [bx(b"ftyp", b"qt  \0\0\0\0"), moov(ch, &t), w32(&[0]), b"mdat".to_vec()].concat()
    };
    made(head(head(0).len() as u64), ch, secs)
}
/// A fragmented one: a single `moof` whose `trun` states one size and one duration for every frame.
fn fragmented(ch: u16, secs: u64) -> Arc<Made> {
    let tfhd = bx(b"tfhd", &w32(&[0x02_0018, 1, 1, ch as u32 * 2]));
    let moof = |off: u32| bx(b"moof", &bx(b"traf", &[tfhd.clone(), bx(b"tfdt", &w32(&[0, 0])), bx(b"trun", &w32(&[1, (secs * RATE) as u32, off]))].concat()));
    let len = moof(0).len() as u32;
    made([bx(b"ftyp", b"iso5\0\0\0\0"), moov(ch, &[]), moof(len + 8), w32(&[0]), b"mdat".to_vec()].concat(), ch, secs)
}

/// `secs` of sound from the source, held to what the file says: frame `from` on.
fn plays(src: &mut dyn Source, from: u64, frames: u64, ch: u64) {
    let (mut pcm, mut at) = (Pcm::default(), from);
    while at < from + frames {
        assert!(src.block(&mut pcm).expect("a block"), "ends at {at}");
        assert!((1..=16_384).contains(&pcm.frames), "{}", pcm.frames);
        for i in 0..pcm.frames as u64 {
            for c in 0..ch {
                assert_eq!(pcm.flt[c as usize][i as usize], (at + i + c) as i16 as f32 / 32768.0, "frame {} channel {c}", at + i);
            }
        }
        at += pcm.frames as u64;
    }
}

#[test]
fn hours_of_pcm_open_and_play_their_first_and_last_second() {
    for (name, file, ch, secs) in [
        ("1 h", progressive(1, 3600), 1, 3600),
        ("12 h, stereo", progressive(2, 43_200), 2, 43_200),
        ("1 h, one fragment", fragmented(1, 3600), 1, 3600),
        ("12 h, stereo, one fragment", fragmented(2, 43_200), 2, 43_200),
    ] {
        let total = secs * RATE;
        let before = LIVE.get().0;
        LIVE.set((before, before));
        let d = Demuxer::open_at(file.clone(), OpenOptions::default()).expect("opens");
        file.read.store(0, Relaxed);
        let mut s = open_demuxed(d).expect("the door opens");
        assert!(file.read.load(Relaxed) < 256 << 10, "{name}: the door read {} B", file.read.load(Relaxed));
        assert_eq!(s.info().frames, Some(total), "{name}");
        plays(&mut *s, 0, RATE, ch);
        let p = s.seek(total - RATE).expect("seeks").expect("a place");
        assert_eq!((p.sample, p.exact), (total - RATE, true), "{name}");
        plays(&mut *s, total - RATE, RATE, ch);
        assert!(!s.block(&mut Pcm::default()).expect("the end"), "{name}: the sound ends there");
        // as the thumbnailer asks: forty places, and only those are read
        file.read.store(0, Relaxed);
        let mut dec = Decoder::from_source(s);
        let mut out = vec![0f32; 480 * ch as usize];
        for i in 0..40 {
            assert!(dec.seek(secs * 1000 * i / 40).expect("seeks").is_some());
            assert!(dec.next(&mut out).expect("sound") > 0);
        }
        assert!(file.read.load(Relaxed) < 8 << 20, "{name}: {} B read", file.read.load(Relaxed));
        let most = LIVE.get().1 - before;
        assert!(most < 4 << 20, "{name}: {most} B held at once");
        eprintln!("DEMUXSIZE {name}: at most {most} B held");
    }
}

/// The same frames, a list of sizes in place of one: read by the stretches that lie end to end.
#[test]
fn listed_sizes_play_the_same() {
    let sizes = [2u32, 6, 0, 4, 400, 3, 2];
    let head = |data: u32| {
        let t = [bx(b"stsz", &[w32(&[0, 0, 7]), w32(&sizes)].concat()), bx(b"stts", &w32(&[0, 1, 7, 1])), bx(b"stsc", &w32(&[0, 1, 1, 7, 1])), bx(b"stco", &w32(&[0, 1, data]))];
        [moov(1, &t), w32(&[0]), b"mdat".to_vec()].concat()
    };
    let f = made(head(head(0).len() as u32), 1, 1);
    for o in [OpenOptions::default(), OpenOptions { paged_table: false, ..Default::default() }] {
        let mut s = open_demuxed(Demuxer::open_at(f.clone(), o).expect("opens")).expect("the door opens");
        // 3 bytes are one frame and a byte that is none; the 2 after it begin in the middle of a frame of `Made`
        assert_eq!(s.info().frames, Some(1 + 3 + 2 + 200 + 1 + 1));
        let mut pcm = Pcm::default();
        assert!(s.block(&mut pcm).expect("a block"));
        for n in 0..207 {
            assert_eq!(pcm.flt[0][n], n as f32 / 32768.0);
        }
        // the byte before frame 208 of `Made`, and that frame's first
        assert_eq!(pcm.flt[0][207], i16::from_le_bytes([0, 208]) as f32 / 32768.0);
    }
}

/// Every other layout of PCM, by the stretch: each frame is what `pcm_sample` reads at its bytes.
#[test]
fn every_layout_plays_its_own_samples() {
    const N: usize = 5000;
    for (kind, bits, float, be) in [
        (b"sowt", 8, false, false), (b"twos", 8, false, true), (b"twos", 16, false, true), (b"sowt", 24, false, false), (b"twos", 24, false, true),
        (b"sowt", 32, false, false), (b"twos", 32, false, true), (b"ipcm", 24, false, true), (b"ipcm", 32, false, false),
        (b"fpcm", 32, true, false), (b"fpcm", 32, true, true), (b"fpcm", 64, true, false), (b"fpcm", 64, true, true),
    ] {
        let (ch, bps) = (2usize, bits as usize / 8);
        // values that differ in every byte
        let sound: Vec<u8> = (0..N * ch).flat_map(|i| {
            let v = i as f64 * 1.000_061 / 12_345.0 - 0.4;
            let b: Vec<u8> = match (float, bits) {
                (true, 32) => (v as f32).to_be_bytes().to_vec(),
                (true, _) => v.to_be_bytes().to_vec(),
                _ => (i as u32).wrapping_mul(0x9E37_79B1).to_be_bytes()[..bps].to_vec(),
            };
            if be { b } else { b.into_iter().rev().collect() }
        }).collect();
        let mut entry = [&[0u8; 6][..], &[0, 1], &[0; 8], &[0, ch as u8], &[0, bits], &[0; 4], &w32(&[(RATE as u32) << 16])].concat();
        if kind == b"ipcm" || kind == b"fpcm" {
            entry.extend(bx(b"pcmC", &[0, 0, 0, 0, !be as u8, bits]));
        }
        let head = |data: u32| {
            let t = [bx(b"stsz", &w32(&[0, (ch * bps) as u32, N as u32])), bx(b"stts", &w32(&[0, 1, N as u32, 1])), bx(b"stsc", &w32(&[0, 1, 1, N as u32, 1])), bx(b"stco", &w32(&[0, 1, data]))];
            let mut m = moov(ch as u16, &t);
            // the entry given in place of `moov`'s own, with every size around it
            let old = m.windows(4).position(|w| w == b"sowt").expect("the entry") - 4;
            let grown = bx(kind, &entry);
            let more = grown.len() as u32 - 36;
            m.splice(old..old + 36, grown);
            for name in [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"] {
                let at = m.windows(4).position(|w| w == name).expect("the box") - 4;
                let size = u32::from_be_bytes(m[at..at + 4].try_into().unwrap()) + more;
                m[at..at + 4].copy_from_slice(&size.to_be_bytes());
            }
            [m, w32(&[sound.len() as u32 + 8]), b"mdat".to_vec()].concat()
        };
        let file = [head(head(0).len() as u32), sound.clone()].concat();
        let d = Demuxer::open(file).expect("opens");
        assert_eq!(d.tracks()[0].codec, demux_core::Codec::Pcm { bits: bits as u16, float, big_endian: be });
        let mut s = open_demuxed(d).expect("the door opens");
        assert_eq!(s.info().frames, Some(N as u64));
        for from in [0, 1234] {
            assert_eq!(s.seek(from as u64).expect("seeks").expect("a place").sample, from as u64);
            let (mut pcm, mut at) = (Pcm::default(), from);
            while s.block(&mut pcm).expect("a block") {
                for i in 0..pcm.frames {
                    for c in 0..ch {
                        let b = ((at + i) * ch + c) * bps;
                        let want = audio_core::container::pcm_sample(&sound[b..b + bps], bits as u16, float, be);
                        assert_eq!(pcm.flt[c][i].to_bits(), want.to_bits(), "{} bits, float {float}, big-endian {be}: frame {}", bits, at + i);
                    }
                }
                at += pcm.frames;
            }
            assert_eq!(at, N);
        }
    }
}

/// Bytes in hand whose table is too long to expand give their first sample too.
#[test]
fn a_long_table_in_hand_gives_its_first_sample() {
    let f = fragmented(1, 2);
    let mut b = vec![0; f.len() as usize];
    assert_eq!(f.read_at(0, &mut b).expect("made"), b.len());
    let d = Demuxer::open(b).expect("opens");
    assert_eq!((d.paged(), d.first_sample(0)), (true, Some(&[0u8, 0][..])));
}

/// A size of one byte for frames of two holds no whole frame: said, not played as silence.
#[test]
fn samples_smaller_than_a_frame_are_refused() {
    let t = [bx(b"stsz", &w32(&[0, 1, 800])), bx(b"stts", &w32(&[0, 1, 800, 1])), bx(b"stsc", &w32(&[0, 1, 1, 800, 1])), bx(b"stco", &w32(&[0, 1, 0]))];
    let f = made([moov(1, &t), w32(&[0]), b"mdat".to_vec()].concat(), 1, 1);
    let d = Demuxer::open_at(f, OpenOptions::default()).expect("opens");
    assert_eq!(open_demuxed(d).err(), Some(Error::Unsupported("pcm: samples smaller than a frame")));
}

/// A coded track may state any count of one-byte units: it is refused before they are listed.
#[test]
fn a_coded_track_of_too_many_units_is_refused() {
    let n = 60_000_000u32;
    let t = |data: u32| [bx(b"stsz", &w32(&[0, 1, n])), bx(b"stts", &w32(&[0, 1, n, 1])), bx(b"stsc", &w32(&[0, 1, 1, n, 1])), bx(b"stco", &w32(&[0, 1, data]))];
    let head = |data: u32| {
        let mut m = moov(1, &t(data));
        let at = m.windows(4).position(|w| w == b"sowt").expect("the entry");
        m[at..at + 4].copy_from_slice(b".mp3");
        [m, w32(&[0]), b"mdat".to_vec()].concat()
    };
    let d = Demuxer::open_at(made(head(head(0).len() as u32), 1, 700), OpenOptions::default()).expect("opens");
    assert!(matches!(open_demuxed(d).err(), Some(Error::Unsupported(_))));
}

// ---- a film of six hours ----

/// 6 hours in fragments of 2 s: 60 pictures a second (their number as the last 4 bytes) and AAC at 48 kHz (one coded unit of silence, its
/// number after it).
fn six_hours(unit: &[u8]) -> Vec<u8> {
    let trak = |id: u32, kind: &[u8; 4], ts: u32, entry: Vec<u8>| {
        let none = [bx(b"stts", &[0; 8]), bx(b"stsc", &[0; 8]), bx(b"stsz", &[0; 12]), bx(b"stco", &[0; 8])].concat();
        let hdlr = bx(b"hdlr", &[&w32(&[0, 0]), &kind[..], &[0; 12]].concat());
        let stbl = bx(b"stbl", &[bx(b"stsd", &[w32(&[0, 1]), entry].concat()), none].concat());
        let mdia = bx(b"mdia", &[bx(b"mdhd", &w32(&[0, 0, 0, ts, 0, 0])), hdlr, bx(b"minf", &stbl)].concat());
        bx(b"trak", &[bx(b"tkhd", &w32(&[0, 0, 0, id, 0, 0])), mdia].concat())
    };
    // AAC LC, 48 kHz, mono
    let esds = bx(b"esds", &[&[0u8; 4][..], &[3, 22, 0, 0, 0, 4, 17, 0x40, 0x15], &[0; 11], &[5, 2, 0x11, 0x88]].concat());
    let mp4a = bx(b"mp4a", &[&[0u8; 7][..], &[1], &[0; 8], &[0, 1, 0, 16], &[0; 4], &w32(&[(RATE as u32) << 16]), &esds].concat());
    let trex = |id: u32| bx(b"trex", &w32(&[0, id, 1, 0, 0, 0]));
    let mvex = bx(b"mvex", &[trex(1), trex(2)].concat());
    let mut f = bx(b"ftyp", b"iso5\0\0\0\0");
    f.extend(bx(b"moov", &[bx(b"mvhd", &w32(&[0, 0, 0, 1000, 0])), trak(1, b"vide", 60, bx(b"vp09", &[0; 78])), trak(2, b"soun", RATE as u32, mp4a), mvex].concat()));
    for i in 0..FILM_S / 2 {
        let units = (i * 2 * RATE).div_ceil(1024)..((i + 1) * 2 * RATE).div_ceil(1024);
        let na = (units.end - units.start) as u32;
        // no two neighbours of one size, as in a film: a reader holds an entry a sample
        let pad = |k: u64| k as usize % 3;
        let pics = i * 120..(i + 1) * 120;
        let vs: Vec<u32> = pics.clone().map(|k| 4 + pad(k) as u32).collect();
        let sizes: Vec<u32> = units.clone().map(|k| (unit.len() + 4 + pad(k)) as u32).collect();
        let (vb, ab): (u32, u32) = (vs.iter().sum(), sizes.iter().sum());
        let moof = |len: u32| {
            let v = [bx(b"tfhd", &w32(&[0x02_0028, 1, 1, 0x01_0000])), bx(b"tfdt", &w32(&[0, i as u32 * 120])), bx(b"trun", &[w32(&[0x205, 120, len + 8, 0]), w32(&vs)].concat())].concat();
            let a = [bx(b"tfhd", &w32(&[0x02_0008, 2, 1024])), bx(b"tfdt", &w32(&[0, units.start as u32 * 1024])), bx(b"trun", &[w32(&[0x201, na, len + 8 + vb]), w32(&sizes)].concat())].concat();
            bx(b"moof", &[bx(b"traf", &v), bx(b"traf", &a)].concat())
        };
        let len = moof(0).len() as u32;
        f.extend(moof(len));
        f.extend(w32(&[8 + vb + ab]));
        f.extend(b"mdat");
        f.extend(pics.flat_map(|k| [&[0; 2][..pad(k)], &(k as u32).to_be_bytes()].concat()));
        f.extend(units.flat_map(|k| [unit, &[0; 2][..pad(k)], &(k as u32).to_be_bytes()].concat()));
    }
    f
}
const FILM_S: u64 = 6 * 3600;

/// Bytes in hand that are not said to be: a file.
struct File(Vec<u8>);
impl ReadAt for File {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.0.read_at(offset, buf)
    }
}

#[test]
fn a_fragmented_film_of_six_hours_is_held_a_fragment_at_a_time() {
    let mut e = audio_core::aac::enc::Encoder::new(RATE as u32, 1, 64_000).expect("an encoder");
    let unit = e.encode(&[0i16; 4096]).pop().expect("a unit").data;
    let file = Arc::new(File(six_hours(&unit)));
    let units = (FILM_S * RATE).div_ceil(1024);
    let before = LIVE.get().0;
    LIVE.set((before, before));
    let mut d = Demuxer::open_at(file, OpenOptions::default()).expect("opens");
    let at_open = LIVE.get().1 - before;
    assert_eq!((d.tracks()[0].sample_count, d.tracks()[1].sample_count), (FILM_S * 60, units));
    assert_eq!(d.duration_ns() / 1_000_000, units * 1024 * 1000 / RATE);
    // as the player: a reader for the pictures, one for the sound
    let mut s = open_demuxed(d.share()).expect("the sound opens");
    assert_eq!(s.info().frames, Some(units * 1024));
    LIVE.set((LIVE.get().0, LIVE.get().0));
    // a second of both tracks from second `t` on, each packet known by its number
    let second = |d: &mut Demuxer, t: u64| {
        let (mut pics, mut snd) = (0, 0);
        while pics < 60 {
            let p = d.try_next_packet().expect("reads").expect("a packet");
            let n = u32::from_be_bytes(p.data[p.data.len() - 4..].try_into().expect("4 bytes")) as i64;
            if p.track == 1 {
                assert_eq!((p.pts, n), (t as i64 * 60 + pics, p.pts));
                pics += 1;
            } else {
                assert_eq!(p.pts, n * 1024);
                snd += 1;
            }
        }
        assert!((45..=48).contains(&snd), "{snd} units in second {t}");
    };
    let sound = |s: &mut dyn Source, from: u64, to: u64| {
        let (mut pcm, mut at) = (Pcm::default(), from);
        while at < to {
            assert!(s.block(&mut pcm).expect("a block"), "the sound ends at {at}");
            at += pcm.frames as u64;
        }
        at
    };
    second(&mut d, 0);
    sound(&mut *s, 0, RATE);
    for t in [FILM_S / 2, FILM_S - 2] {
        assert_eq!(d.seek(t as i64 * 1_000_000_000 + 5), Some(t as i64 * 1_000_000_000));
        second(&mut d, t);
        let p = s.seek(t * RATE).expect("seeks").expect("a place");
        assert!(p.exact && t * RATE - p.sample < 1024, "{}", p.sample);
        sound(&mut *s, p.sample, (t + 1) * RATE);
    }
    // the last second, to the end
    second(&mut d, FILM_S - 1);
    while let Some(p) = d.try_next_packet().expect("reads") {
        assert_eq!(p.track, 2);
    }
    let p = s.seek((FILM_S - 1) * RATE).expect("seeks").expect("a place");
    let end = sound(&mut *s, p.sample, units * 1024);
    assert_eq!(end, units * 1024);
    assert!(!s.block(&mut Pcm::default()).expect("the end"));
    let playing = LIVE.get().1 - before;
    eprintln!("DEMUXSIZE 6 h film: at most {at_open} B at the open, {playing} B in play, a reader's window {} B", d.window_bytes());
    assert!(at_open < 12 << 20, "{at_open} B at the open");
    assert!(playing < 2 << 20, "{playing} B in play");
}
