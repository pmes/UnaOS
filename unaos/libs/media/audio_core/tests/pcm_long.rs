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
