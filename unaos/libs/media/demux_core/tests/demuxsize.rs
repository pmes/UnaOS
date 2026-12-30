// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUXSIZE (LEDGER SR10600-SR10606): a number a file states sizes nothing before the file backs it. Each case is the
//! smallest file of its fault, built here, and runs in a child process of this binary: the child's allocator holds at most
//! the case's cap of live bytes (above it an allocation fails, which aborts whatever did not ask fallibly) and the parent
//! gives it [`DEADLINE`] of its own processor time from the moment the file is built (a machine busy with other work fails nothing:
//! at a load of 36 the clock failed 14 cases that take a fraction of it), and 30 times that of the clock. A panic, an abort or the deadline is the case's red.
//! No file is read, nothing leaves the process.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use demux_core::build::{self, Mp4Extras, Mp4Options, TestPatternPacket};
use demux_core::fragment::{SegmentParser, SourceBufferModel};
use demux_core::{Demuxer, Error, OpenOptions, ReadAt, ReadFault, heif, mime};

const DEADLINE: Duration = Duration::from_secs(2);

struct Capped;
static CAP: AtomicUsize = AtomicUsize::new(usize::MAX);
static LIVE: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if LIVE.fetch_add(l.size(), Relaxed).saturating_add(l.size()) > CAP.load(Relaxed) {
            LIVE.fetch_sub(l.size(), Relaxed);
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Capped = Capped;

// ---- the containers by hand ----

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = (body.len() as u32 + 8).to_be_bytes().to_vec();
    v.extend_from_slice(kind);
    v.extend_from_slice(body);
    v
}
fn w32(xs: &[u32]) -> Vec<u8> {
    xs.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn mvhd() -> Vec<u8> {
    bx(b"mvhd", &w32(&[0, 0, 0, 1000, 0]))
}
/// A trak with the sample table given (`extra`: more of its children).
fn trak(id: u32, handler: &[u8; 4], stbl: &[Vec<u8>], extra: &[u8]) -> Vec<u8> {
    trak_at(id, handler, 1000, stbl, extra)
}
fn trak_at(id: u32, handler: &[u8; 4], scale: u32, stbl: &[Vec<u8>], extra: &[u8]) -> Vec<u8> {
    let hdlr = bx(b"hdlr", &[&w32(&[0, 0]), &handler[..]].concat());
    let mdhd = bx(b"mdhd", &w32(&[0, 0, 0, scale, 0]));
    let minf = bx(b"minf", &bx(b"stbl", &stbl.concat()));
    let mdia = bx(b"mdia", &[mdhd, hdlr, minf].concat());
    bx(b"trak", &[bx(b"tkhd", &w32(&[0, 0, 0, id])), mdia, extra.to_vec()].concat())
}
/// `stsz` (one size for all), `stco`, `stsc`, `stts`.
fn table(size: u32, n: u32, chunks: &[u32], stsc: &[u32]) -> [Vec<u8>; 4] {
    [
        bx(b"stsz", &w32(&[0, size, n])),
        bx(b"stco", &[w32(&[0, chunks.len() as u32]), w32(chunks)].concat()),
        bx(b"stsc", &[w32(&[0, stsc.len() as u32 / 3]), w32(stsc)].concat()),
        bx(b"stts", &w32(&[0, 1, n, 1])),
    ]
}
fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut v = id.to_vec();
    match body.len() {
        n if n < 127 => v.push(0x80 | n as u8),
        n => {
            v.push(0x01);
            v.extend_from_slice(&(n as u64).to_be_bytes()[1..]);
        }
    }
    v.extend_from_slice(body);
    v
}
const EBML: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
const SEGMENT: [u8; 4] = [0x18, 0x53, 0x80, 0x67];
const INFO: [u8; 4] = [0x15, 0x49, 0xA9, 0x66];
const TRACKS: [u8; 4] = [0x16, 0x54, 0xAE, 0x6B];
const CLUSTER: [u8; 4] = [0x1F, 0x43, 0xB6, 0x75];
/// The EBML header, and a Segment of `kids`.
fn mkv(kids: &[Vec<u8>]) -> Vec<u8> {
    [el(&EBML, &el(&[0x42, 0x82], b"webm")), el(&SEGMENT, &kids.concat())].concat()
}
/// Info with a TimestampScale (ns a tick).
fn info(scale: u32) -> Vec<u8> {
    el(&INFO, &el(&[0x2A, 0xD7, 0xB1], &scale.to_be_bytes()))
}
/// One audio TrackEntry, number 1, and what else it holds.
fn audio(more: &[u8]) -> Vec<u8> {
    el(&TRACKS, &el(&[0xAE], &[&el(&[0xD7], &[1]), &el(&[0x83], &[2])[..], more].concat()))
}
fn simple(rest: &[u8]) -> Vec<u8> {
    el(&[0xA3], &[&[0x81, 0, 0], rest].concat())
}
fn cluster(ts: u64, blocks: &[Vec<u8>]) -> Vec<u8> {
    el(&CLUSTER, &[el(&[0xE7], &ts.to_be_bytes()), blocks.concat()].concat())
}

// ---- the files, one per fault ----

/// 32 bytes: an `ftyp` and a `moov` whose 64-bit size is 2^64 - 16.
fn box_wraps() -> Vec<u8> {
    let mut f = bx(b"ftyp", b"isom\0\0\0\0");
    f.extend(w32(&[1]));
    f.extend(b"moov");
    f.extend((u64::MAX - 15).to_be_bytes());
    assert_eq!(f.len(), 32);
    f
}
/// 19,000,000 one-byte samples in one chunk.
fn stsz_lies() -> Vec<u8> {
    let n = 19_000_000;
    let f = bx(b"moov", &[mvhd(), trak(1, b"soun", &table(1, n, &[0], &[1, n, 1]), &[])].concat());
    assert!(f.len() < 320, "{}", f.len());
    f
}
/// 19,000,000 samples of no size in a `trun` with no per-sample field.
fn trun_lies() -> Vec<u8> {
    let moov = bx(b"moov", &[mvhd(), trak(1, b"soun", &[], &[])].concat());
    let traf = bx(b"traf", &[bx(b"tfhd", &w32(&[0, 1])), bx(b"tfdt", &w32(&[0, 0])), bx(b"trun", &w32(&[0, 19_000_000]))].concat());
    let f = [moov, bx(b"moof", &traf), bx(b"mdat", &[])].concat();
    assert!(f.len() < 256, "{}", f.len());
    f
}
/// Two fragments of a text track, `n` samples in all, 5 ms each, no byte in any: a constant size of 0 and no per-sample field.
fn empty_run(n: u32) -> Vec<u8> {
    let traf = |at: u32, n: u32| {
        let tfhd = bx(b"tfhd", &w32(&[0x02_0018, 1, 5, 0])); // default-base-is-moof, a default duration and a default size
        bx(b"moof", &bx(b"traf", &[tfhd, bx(b"tfdt", &w32(&[0, at])), bx(b"trun", &w32(&[0, n]))].concat()))
    };
    let moov = bx(b"moov", &[mvhd(), trak(1, b"text", &[], &[])].concat());
    let half = n / 2;
    [moov, traf(0, half), bx(b"mdat", &[]), traf(half.wrapping_mul(5), n - half), bx(b"mdat", &[])].concat()
}
/// 48 hours at 60 a second.
const TWO_DAYS: u32 = 48 * 3600 * 60;
/// [`empty_run`]'s file with a `sidx` of its two fragments before the first.
fn sidx_of(f: Vec<u8>) -> Vec<u8> {
    let moof = f.windows(4).position(|w| w == b"moof").expect("a moof") - 4;
    let half = (f.len() - moof) as u32 / 2;
    let of = |n: u32| [n, 500_000, 0x9000_0000];
    let sidx = bx(b"sidx", &[w32(&[0, 1, 1000, 0, 0]), vec![0, 0, 0, 2], w32(&[of(half), of(half)].concat())].concat());
    [&f[..moof], &sidx, &f[moof..]].concat()
}
/// The bytes of [`pcm_fragments`]`(1, _)` before its sound.
const PCM_HEAD: usize = 268;
/// `n` fragments of `per` one-byte samples at 48 kHz, each `trun` stating one size, by a `sidx`. Sample t is the byte t (more
/// than a second in a fragment: left out, the head is what is wanted).
fn pcm_fragments(n: u32, per: u32) -> Vec<u8> {
    let moov = bx(b"moov", &[mvhd(), trak_at(1, b"soun", 48_000, &[], &[])].concat());
    let moof = |at: u32| {
        let tfhd = bx(b"tfhd", &w32(&[0x02_0018, 1, 1, 1]));
        let traf = |off: u32| bx(b"moof", &bx(b"traf", &[tfhd.clone(), bx(b"tfdt", &w32(&[0, at])), bx(b"trun", &w32(&[1, per, off]))].concat()));
        let len = traf(0).len() as u32;
        [traf(len + 8), w32(&[per + 8]), b"mdat".to_vec()].concat()
    };
    let size = moof(0).len() as u32 + per;
    let refs: Vec<u8> = (0..n).flat_map(|_| w32(&[size, per, 0x9000_0000])).collect();
    let sidx = bx(b"sidx", &[w32(&[0, 1, 48_000, 0, 0]), (n as u16).to_be_bytes().iter().fold(vec![0, 0], |mut v, b| { v.push(*b); v }), refs].concat());
    let mut f = [moov, sidx].concat();
    for i in 0..n {
        f.extend(moof(i * per));
        if n == 1 {
            assert_eq!(f.len(), PCM_HEAD);
        }
        if per <= 48_000 {
            f.extend((i * per..(i + 1) * per).map(|t| t as u8));
        }
    }
    f
}
/// A WebM with no Cues and no Duration that ends in 4 MiB of 16-byte false Clusters: a Timestamp, a block of the declared track, and
/// a stated end 20,000 bytes on that is no element of the Segment.
fn false_clusters() -> Vec<u8> {
    let one = [&CLUSTER[..], &[0x20 | (20_000 >> 16) as u8, (20_000 >> 8) as u8, 20_000u32 as u8], &[0xE7, 0x81, 0], &[0xA3, 0x84, 0x81, 0, 0, 0x80]].concat();
    assert_eq!(one.len(), 16);
    let real: Vec<u8> = (0..200u64).flat_map(|t| cluster(t * 40, &[simple(&[0x80, 9])])).collect();
    mkv(&[info(1_000_000), audio(&[]), real, el(&[0xEC], &one.repeat(4 * MB / 16))])
}
/// A source that counts the bytes read of it.
struct Metered(Src, AtomicUsize);
impl ReadAt for Metered {
    fn len(&self) -> u64 {
        self.0.len()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.1.fetch_add(buf.len(), Relaxed);
        self.0.read_at(offset, buf)
    }
}
/// The same 200,000 samples in a whole `stsz` table of zeros.
fn empty_table() -> Vec<u8> {
    let n = 200_000u32;
    let mut t = table(0, n, &[0], &[1, n, 1]);
    t[0] = bx(b"stsz", &[w32(&[0, 0, n]), vec![0; 4 * n as usize]].concat());
    t[3] = bx(b"stts", &w32(&[0, 1, n, 5]));
    bx(b"moov", &[mvhd(), trak(1, b"text", &t, &[])].concat())
}
/// What both hold: 200,000 empty samples 5 ms apart, listed and sought.
fn silent(mut d: Demuxer) {
    const MS: i64 = 1_000_000;
    let mut n = 0i64;
    for s in d.try_track_samples(0) {
        let s = s.expect("a sample");
        assert_eq!((s.pts, s.dts, s.duration, s.size), (n * 5, n * 5, 5, 0));
        n += 1;
    }
    assert_eq!(n, 200_000);
    assert_eq!(d.tracks()[0].duration_ns, 1_000_000 * MS as u64);
    for at in [0, 123_456, 199_999, 7] {
        d.seek(at * 5 * MS + 2 * MS);
        let p = d.try_next_packet().expect("reads").expect("a packet");
        assert_eq!((p.pts, p.data.len()), (at * 5, 0));
    }
}

/// A film's track: mono 48 kHz PCM of 24 bits or 8 for so many seconds (a sample a tick, a chunk a second), or so many
/// frames of 100 bytes a second, each with its size in the table.
#[derive(Clone, Copy)]
enum Kind {
    Pcm(u32),
    Bytes(u32),
    Frames(u32, u32),
}
use Kind::{Bytes, Frames, Pcm};
/// A QuickTime film's head: `ftyp`, a chapter title, the `moov` (the tracks, then the chapter track the first one names) and
/// the header of the `mdat` that runs to the end of the file, the tracks interleaved in it by the second.
fn film(kinds: &[Kind]) -> Vec<u8> {
    let head = [bx(b"ftyp", b"qt  \0\0\0\0"), bx(b"free", b"\0\x03one")].concat();
    let title = head.len() as u32 - 5;
    let of = |k: Kind| match k {
        Pcm(s) => (3u64, 48_000u32, s),
        Bytes(s) => (1, 48_000, s),
        Frames(rate, n) => (100, rate, n / rate),
    };
    let second: u64 = kinds.iter().map(|&k| of(k).0 * of(k).1 as u64).sum();
    let make = |data: u64| {
        let mut at = data;
        let mut traks = vec![mvhd()];
        for (i, &k) in kinds.iter().enumerate() {
            let (size, rate, secs) = of(k);
            let n = rate * secs;
            let stsz = match k {
                Frames(..) => [w32(&[0, 0, n]), w32(&vec![size as u32; n as usize])].concat(),
                _ => w32(&[0, size as u32, n]),
            };
            let co: Vec<u8> = (0..secs as u64).flat_map(|s| (at + s * second).to_be_bytes()).collect();
            at += size * rate as u64;
            let stbl = [bx(b"stsz", &stsz), bx(b"co64", &[w32(&[0, secs]), co].concat()), bx(b"stsc", &w32(&[0, 1, 1, rate, 1])), bx(b"stts", &w32(&[0, 1, n, 1]))];
            let chap = if i == 0 { bx(b"tref", &bx(b"chap", &w32(&[99]))) } else { Vec::new() };
            traks.push(trak_at(i as u32 + 1, if i == 0 && matches!(k, Frames(..)) { b"vide" } else { b"soun" }, rate, &stbl, &chap));
        }
        traks.push(trak(99, b"text", &table(5, 1, &[title], &[1, 1, 1]), &[]));
        [head.clone(), bx(b"moov", &traks.concat()), w32(&[0]), b"mdat".to_vec()].concat()
    };
    let len = make(0).len() as u64;
    make(len)
}
/// A file of `len` bytes that is `head` and then zeros.
struct Film {
    head: Vec<u8>,
    len: u64,
}
impl ReadAt for Film {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let n = (buf.len() as u64).min(self.len.saturating_sub(offset)) as usize;
        buf[..n].fill(0);
        if let Some(h) = self.head.get(offset as usize..) {
            let k = n.min(h.len());
            buf[..k].copy_from_slice(&h[..k]);
        }
        Ok(n)
    }
}
/// Cues for 20,000 Clusters, each header hidden in a Void of the one before it: every one runs to the end of the file.
fn clusters_nested() -> Vec<u8> {
    let n = 20_000usize;
    const UNIT: usize = 14 + 7; // the Void of a 12-byte Cluster header, then a SimpleBlock of 5
    const FIRST: usize = 12 + 3; // the first Cluster's header, and its Timestamp
    let head = [info(1_000_000), audio(&[])].concat();
    let cue = |i: usize, at: usize| {
        let pos = el(&[0xF1], &(at as u32).to_be_bytes());
        el(&[0xBB], &[el(&[0xB3], &(i as u32).to_be_bytes()), el(&[0xB7], &[el(&[0xF7], &[1]), pos].concat())].concat())
    };
    let cues = |from: usize| el(&[0x1C, 0x53, 0xBB, 0x6B], &(0..=n).flat_map(|i| cue(i, if i == 0 { from } else { from + FIRST + (i - 1) * UNIT + 2 })).collect::<Vec<u8>>());
    let from = head.len() + cues(0).len();
    let total = FIRST + n * UNIT;
    let header = |at: usize| [&CLUSTER[..], &(((total - at - 12) as u64) | 1 << 56).to_be_bytes()].concat();
    let mut c = [header(0), el(&[0xE7], &[0])].concat();
    for i in 0..n {
        c.extend(el(&[0xEC], &header(FIRST + i * UNIT + 2)));
        c.extend(simple(&[0x80, 9]));
    }
    assert_eq!(c.len(), total);
    mkv(&[head, cues(from), c])
}
/// A 60,000-byte stripped header and `blocks` laces of 256 empty frames.
fn empty_laces(blocks: usize) -> Vec<u8> {
    let comp = el(&[0x50, 0x34], &[el(&[0x42, 0x54], &[3]), el(&[0x42, 0x55], &[7; 60_000])].concat());
    let enc = el(&[0x6D, 0x80], &el(&[0x62, 0x40], &comp));
    mkv(&[info(1_000_000), audio(&enc), cluster(0, &vec![simple(&[0x84, 255]); blocks])])
}
/// 20,000 chapter samples that are one 64 KB title.
fn chapters_repeat() -> Vec<u8> {
    let title = [&60_000u16.to_be_bytes()[..], &[b'a'; 60_000]].concat();
    let n = 20_000u32;
    let mdat = bx(b"mdat", &title);
    let named = trak(1, b"vide", &[], &bx(b"tref", &bx(b"chap", &w32(&[2]))));
    let text = trak(2, b"text", &table(title.len() as u32, n, &vec![8; n as usize], &[1, 1, 1]), &[]);
    [mdat, bx(b"moov", &[mvhd(), named, text].concat())].concat()
}
/// 400,000 chunks and 400,000 `stsc` entries.
fn stsc_long() -> Vec<u8> {
    let n = 400_000u32;
    let stsc: Vec<u32> = (0..n).flat_map(|i| [i + 1, 1, 1]).collect();
    bx(b"moov", &[mvhd(), trak(1, b"soun", &table(1, n, &vec![0; n as usize], &stsc), &[])].concat())
}
/// 150,000 five-byte TrackEntries and 150,000 BlockGroups.
fn groups_by_tracks() -> Vec<u8> {
    let entry = el(&[0xAE], &el(&[0xD7], &[1]));
    let group = el(&[0xA0], &el(&[0xA1], &[0x81, 0, 0, 0, 1]));
    mkv(&[info(1_000_000), el(&TRACKS, &entry.repeat(150_000)), cluster(0, &[group.repeat(150_000)])])
}
/// An RF64 whose ds64 table holds 200,000 entries, and 75,000 chunks sized by its last one.
fn ds64_long() -> Vec<u8> {
    let n = 200_000u32;
    let mut f = b"RF64\xFF\xFF\xFF\xFFWAVEds64".to_vec();
    f.extend((28 + 12 * n).to_le_bytes());
    f.extend([0; 24]);
    f.extend(n.to_le_bytes());
    for i in 0..n {
        f.extend(if i + 1 == n { b"zzzz" } else { b"aaaa" });
        f.extend(0u64.to_le_bytes());
    }
    f.extend(b"zzzz\xFF\xFF\xFF\xFF".repeat(75_000));
    f
}
/// 2,000 items of 65,535 extents each, every size 0 bytes wide: 52 KB.
fn iloc_of_nothing() -> Vec<u8> {
    let n = 2_000u16;
    let infe: Vec<u8> = (1..=n).flat_map(|i| bx(b"infe", &[&[2, 0, 0, 0], &i.to_be_bytes()[..], &[0, 0], b"hvc1"].concat())).collect();
    let mut iloc = vec![0, 0, 0, 0, 0, 0];
    iloc.extend(n.to_be_bytes());
    for i in 1..=n {
        iloc.extend([&i.to_be_bytes()[..], &[0, 0, 0xFF, 0xFF]].concat());
    }
    heif_of(&[bx(b"iinf", &[&[0, 0, 0, 0], &n.to_be_bytes()[..], &infe].concat()), bx(b"iloc", &iloc)])
}
fn heif_of(kids: &[Vec<u8>]) -> Vec<u8> {
    let hdlr = bx(b"hdlr", &[&w32(&[0, 0]), &b"pict"[..], &[0; 13]].concat());
    let pitm = bx(b"pitm", &[0, 0, 0, 0, 0, 1]);
    let meta = bx(b"meta", &[w32(&[0]), hdlr, pitm, kids.concat()].concat());
    [bx(b"ftyp", b"heic\0\0\0\0heic"), meta].concat()
}
/// One item associated 40,000 times with one 1 MB `hvcC`, 2,000 items over.
fn props_repeat() -> Vec<u8> {
    let n = 2_000u16;
    let infe: Vec<u8> = (1..=n).flat_map(|i| bx(b"infe", &[&[2, 0, 0, 0], &i.to_be_bytes()[..], &[0, 0], b"hvc1"].concat())).collect();
    let mut ipma = w32(&[0, n as u32]);
    for i in 1..=n {
        ipma.extend([&i.to_be_bytes()[..], &[1, 1]].concat());
    }
    let ipco = bx(b"ipco", &bx(b"hvcC", &vec![0; 1 << 20]));
    heif_of(&[bx(b"iinf", &[&[0, 0, 0, 0], &n.to_be_bytes()[..], &infe].concat()), bx(b"iprp", &[ipco, bx(b"ipma", &ipma)].concat())])
}
/// One item of 60,000 extents, each the whole file.
fn extents_repeat() -> Vec<u8> {
    let infe = bx(b"infe", &[&[2, 0, 0, 0, 0, 1, 0, 0], &b"hvc1"[..]].concat());
    let n = 60_000u16;
    let mut iloc = vec![0, 0, 0, 0, 0x10, 0, 0, 1, 0, 1, 0, 0];
    iloc.extend(n.to_be_bytes());
    iloc.extend(vec![0; n as usize]);
    heif_of(&[bx(b"iinf", &[&[0, 0, 0, 0, 0, 1], &infe[..]].concat()), bx(b"iloc", &iloc)])
}
/// A SeekHead that names 150,000 other SeekHeads.
fn seek_heads() -> Vec<u8> {
    let seek: Vec<u8> = (0..150_000u32).flat_map(|i| el(&[0x4D, 0xBB], &[el(&[0x53, 0xAB], &[0x11, 0x4D, 0x9B, 0x74]), el(&[0x53, 0xAC], &i.to_be_bytes())].concat())).collect();
    mkv(&[el(&[0x11, 0x4D, 0x9B, 0x74], &seek)])
}
/// 100,000 one-byte frames of 1 ms, one after the other; half of them without optimisation, where the 100,000 take 1.4 to 1.9 s of
/// work on this host, too near the 2 s with nothing quadratic left in the source.
const IN_ORDER: u64 = if cfg!(debug_assertions) { 50_000 } else { 100_000 };
fn frames_in_order() -> Vec<u8> {
    let dd = el(&[0x23, 0xE3, 0x83], &1_000_000u32.to_be_bytes());
    let c: Vec<Vec<u8>> = (0..IN_ORDER).map(|t| cluster(t, &[simple(&[0x80, 9])])).collect();
    mkv(&[&[info(1_000_000), audio(&dd)][..], &c].concat())
}

// ---- the cases ----

type Case = (&'static str, usize, fn() -> Vec<u8>, fn(Vec<u8>));
const MB: usize = 1 << 20;

/// (name, the child's cap in bytes, the file, what is asked of it).
const CASES: &[Case] = &[
    ("sr2060_box_size_wraps", 48 * MB, box_wraps, |f| assert_eq!(mime::mime_of(&f), Some("video/mp4"))),
    ("sr2061_stsz_states_samples", 48 * MB, stsz_lies, |f| {
        assert_eq!(Demuxer::open(f.clone()).err(), Some(Error::Truncated));
        let d = Demuxer::open_partial(f.clone()).expect("a cut file opens to its cut");
        assert_eq!(d.samples().len(), f.len());
    }),
    ("sr2061_trun_states_samples", 48 * MB, trun_lies, |f| {
        // held as one run: nothing is made of the count
        for d in [Demuxer::open(f.clone()), Demuxer::open_at(Arc::new(Src(f)), OpenOptions::default())] {
            let d = d.expect("opens");
            assert_eq!((d.paged(), d.tracks()[0].sample_count), (true, 19_000_000));
        }
    }),
    ("sr2061_empty_laces_copy_the_header", 256 * MB, || empty_laces(100), |f| {
        assert!(matches!(SegmentParser::new().push(&f), Err(Error::TooBig { .. })));
    }),
    ("sr2061_empty_laces_past_the_limit", 256 * MB, || empty_laces(5_000), |f| assert_eq!(Demuxer::open(f).err(), Some(Error::TooBig { what: "count of samples without bytes", asked: (1 << 20) + 256, cap: 1 << 20 }))),
    // good files a limit must not refuse
    ("empty_samples_in_a_run", 64 * MB, || empty_run(200_000), |f| {
        assert!(f.len() < 1024, "{}", f.len());
        silent(Demuxer::open(f.clone()).expect("opens"));
        silent(Demuxer::open_partial(f.clone()).expect("opens"));
        silent(Demuxer::open_at(Arc::new(Src(f.clone())), OpenOptions::default()).expect("opens"));
        silent(Demuxer::open_indexed_at(Arc::new(Src(f.clone())), OpenOptions::default()).expect("opens"));
        let small = OpenOptions { run_max: 150_000, ..OpenOptions::default() };
        assert_eq!(Demuxer::open_at(Arc::new(Src(f)), small).err(), Some(Error::TooBig { what: "count of samples without bytes", asked: 200_000, cap: 150_000 }));
    }),
    ("empty_samples_in_a_table", 64 * MB, empty_table, |f| {
        silent(Demuxer::open(f.clone()).expect("opens"));
        silent(Demuxer::open_at(Arc::new(Src(f.clone())), OpenOptions { paged_table: false, ..OpenOptions::default() }).expect("opens"));
        silent(Demuxer::open_at(Arc::new(Src(f)), OpenOptions::default()).expect("opens"));
    }),
    ("pcm_of_twelve_hours_and_eight_tracks", 32 * MB, || film(&[Pcm(43_200); 8]), |f| {
        let len = 8 * 43_200 * 48_000 * 3 + f.len() as u64;
        let src = Arc::new(Film { head: f, len });
        let mut d = Demuxer::open_at(src.clone(), OpenOptions::default()).expect("opens");
        assert!(d.paged());
        let n = 43_200 * 48_000u64;
        for t in 0..8u64 {
            assert_eq!((d.tracks()[t as usize].sample_count, d.tracks()[t as usize].duration_ns), (n, 43_200_000_000_000));
            // interleaved by the second: the last sample ends the track's last second
            let s = d.sample(t as usize, n - 1).expect("reads").expect("the last");
            assert_eq!((s.pts as u64, s.offset, s.size), (n - 1, len - (7 - t) * 144_000 - 3, 3));
        }
        d.seek_track(3, 40_000_000_000_000);
        assert_eq!(d.position(), 8 * 40_000 * 48_000 + 1); // the chapter before it; the tracks below stand at the same tick
        assert_eq!(d.try_next_packet().expect("reads").expect("a packet").pts, 40_000 * 48_000);
        assert!(d.try_survey().is_ok());
        let ch = demux_core::facts::chapters_at(&*src, None).expect("reads");
        assert!(matches!(ch, demux_core::facts::Chapters::Read(c) if c.len() == 1 && c[0].1 == "one"));
    }),
    ("pcm_in_hand_past_a_table_of_samples", 128 * MB, || film(&[Bytes(210); 2]), |mut f| {
        f.resize(f.len() + 2 * 210 * 48_000, 0);
        let mut d = Demuxer::open(f).expect("opens");
        assert_eq!(d.tracks()[1].sample_count, 210 * 48_000);
        d.seek(200_000_000_000);
        assert_eq!(d.try_next_packet().expect("reads").expect("a packet").pts, 200 * 48_000);
    }),
    ("film_of_four_hours_and_thirty_nine_tracks", 64 * MB, || {
        let mut t = vec![Frames(24, 4 * 3600 * 24)];
        t.extend([Frames(47, 4 * 3600 * 47); 8]);
        t.extend([Frames(1, 4 * 3600); 30]);
        film(&t)
    }, |f| {
        let len = f.len() as u64 + (24 + 8 * 47 + 30) * 4 * 3600 * 100;
        let mut d = Demuxer::open_at(Arc::new(Film { head: f, len }), OpenOptions::default()).expect("opens");
        assert_eq!((d.tracks().len(), d.tracks()[8].sample_count, d.tracks()[38].sample_count), (39 + 1, 4 * 3600 * 47, 4 * 3600));
        for t in 0..39 {
            let rate = [24, 47, 1][(t > 0) as usize + (t > 8) as usize];
            let s = d.sample(t, 3 * 3600 * rate + rate - 1).expect("reads").expect("a sample");
            assert_eq!((s.pts as u64, s.size, d.keyframe_at_or_before(t, 10_800_000_000_000)), (3 * 3600 * rate + rate - 1, 100, Ok(Some((3 * 3600 * rate, 10_800_000_000_000)))));
        }
        d.seek(3 * 3600 * 1_000_000_000);
        assert_eq!(d.try_next_packet().expect("reads").expect("a packet").pts, 3 * 3600 * 24);
    }),
    ("empty_samples_of_two_days_at_sixty_a_second", 8 * MB, || empty_run(TWO_DAYS), |f| {
        assert!(f.len() < 1024, "{}", f.len());
        let src = Arc::new(Src(f.clone()));
        for d in [Demuxer::open(f.clone()), Demuxer::open_partial(f), Demuxer::open_at(src, OpenOptions::default())] {
            let mut d = d.expect("opens");
            assert_eq!((d.tracks()[0].sample_count, d.pts_range(0)), (TWO_DAYS as u64, Ok(Some((0, TWO_DAYS as i64 * 5)))));
            for at in [0, TWO_DAYS as i64 / 2 - 1, TWO_DAYS as i64 / 2, TWO_DAYS as i64 - 1, 77] {
                assert_eq!(d.sample(0, at as u64).expect("reads").expect("a sample").pts, at * 5);
                assert_eq!(d.seek(at * 5_000_000 + 2), Some(at * 5_000_000));
                assert_eq!((d.position() as i64, d.try_next_packet().expect("reads").expect("a packet").pts), (at, at * 5));
            }
            assert_eq!(d.try_next_packet().expect("reads").expect("a packet").pts, 78 * 5);
        }
    }),
    ("fragments_of_pcm_play_through_past_a_window", 192 * MB, || pcm_fragments(30, 48_000), |f| {
        // 30 s of 48 kHz sound, a sample a frame, by its index: past the window's end the played part is let go
        let want = |d: &mut Demuxer, from: i64, to: i64| for t in from..to {
            let p = d.try_next_packet().expect("reads").expect("a packet");
            assert_eq!((p.pts, p.data[0]), (t, t as u8));
        };
        let mut d = Demuxer::open_indexed(f.clone()).expect("opens");
        assert!(d.indexed());
        want(&mut d, 0, 30 * 48_000);
        assert_eq!(d.try_next_packet(), Ok(None));
        assert!(d.samples().len() <= 1 << 20, "{}", d.samples().len());
        assert_eq!(d.seek(7_500_000_000), Some(7_500_000_000));
        want(&mut d, 7 * 48_000 + 24_000, 9 * 48_000);
        let mut d = Demuxer::open(f).expect("opens");
        assert!(d.paged());
        assert_eq!(d.seek(29_000_000_000), Some(29_000_000_000));
        want(&mut d, 29 * 48_000, 30 * 48_000);
        assert_eq!(d.try_next_packet(), Ok(None));
    }),
    ("a_fragment_of_an_hour_of_pcm", 32 * MB, || pcm_fragments(1, 3600 * 48_000), |head| {
        let n = 3600 * 48_000u64;
        let src = Arc::new(Film { len: head.len() as u64 + n, head });
        let mut d = Demuxer::open_indexed_at(src.clone(), OpenOptions::default()).expect("opens");
        assert!(d.indexed());
        for s in [0, 1800, 3599, 5] {
            assert_eq!(d.seek(s * 1_000_000_000), Some(s * 1_000_000_000));
            assert_eq!(d.try_next_packet().expect("reads").expect("a packet").pts, s * 48_000);
        }
        for t in 5 * 48_000 + 1..9 * 48_000 {
            assert_eq!(d.try_next_packet().expect("reads").expect("a packet").pts, t);
        }
        let mut d = Demuxer::open_at(src, OpenOptions::default()).expect("opens");
        assert_eq!((d.tracks()[0].sample_count, d.one_size(0), d.track_bytes(0)), (n, Some(1), Ok(n)));
        assert_eq!(d.run_at(0, 48_000, u64::MAX).expect("reads").map(|(s, m)| (s.pts, m)), Some((48_000, n - 48_000)));
    }),
    // and the hostile ones beside them
    ("a_limit_met_in_play_is_said", 64 * MB, || empty_run(200_000), |f| {
        let small = OpenOptions { run_max: 150_000, ..OpenOptions::default() };
        let mut d = Demuxer::open_indexed_at(Arc::new(Src(sidx_of(f))), small).expect("opens");
        assert!(d.indexed());
        for _ in 0..100_000 {
            d.try_next_packet().expect("reads").expect("a packet");
        }
        let said = Error::TooBig { what: "count of samples without bytes", asked: 200_000, cap: 150_000 };
        assert_eq!((d.try_next_packet().err(), d.try_next_packet().err()), (Some(said.clone()), Some(said)));
    }),
    ("false_clusters_are_read_once", 64 * MB, false_clusters, |f| {
        let len = f.len();
        let src = Arc::new(Metered(Src(f), AtomicUsize::new(0)));
        let mut d = Demuxer::open_indexed_at(src.clone(), OpenOptions { cueless_lazy: true, ..OpenOptions::default() }).expect("opens");
        assert!(d.try_next_packet().expect("reads").is_some());
        assert!(src.1.load(Relaxed) < 10 * len + 2 * MB, "{} of {len}", src.1.load(Relaxed));
    }),
    ("counts_without_a_table_allocate_nothing", MB / 4, Vec::new, |_| {
        let of = |size: u32, n: u32| bx(b"moov", &[mvhd(), trak(1, b"text", &table(size, n, &[0], &[1, n, 1]), &[])].concat());
        assert_eq!(Demuxer::open(empty_run(100_000_000)).err(), Some(Error::Unsupported("a sample table larger than 1 GiB")));
        for f in [empty_run(u32::MAX), of(1, u32::MAX), of(1, 19_000_000), of(0, u32::MAX), of(0, 19_000_000)] {
            assert!(f.len() < 1024, "{}", f.len());
            assert!(Demuxer::open(f.clone()).is_err());
            assert!(Demuxer::open_at(Arc::new(Src(f.clone())), OpenOptions::default()).is_err());
            assert!(Demuxer::open_at(Arc::new(Src(f)), OpenOptions { paged_table: false, ..OpenOptions::default() }).is_err());
        }
    }),
    ("cueless_seek_back_through_small_clusters", 64 * MB, || {
        // a picture track and no keyframe in it: the walk back reaches the first Cluster
        let track = el(&TRACKS, &el(&[0xAE], &[el(&[0xD7], &[1]), el(&[0x83], &[1]), el(&[0x86], b"V_VP8")].concat()));
        let c: Vec<Vec<u8>> = (0..30_000u64).map(|t| cluster(t * 40, &[el(&[0xA3], &[0x81, 0, 0, 0, 9])])).collect();
        mkv(&[&[info(1_000_000), track][..], &c].concat())
    }, |f| {
        assert!(f.len() < MB, "{}", f.len());
        for src in [Arc::new(f.clone()) as Arc<dyn ReadAt>, Arc::new(Src(f))] {
            let mut d = Demuxer::open_indexed_at(src, OpenOptions { cueless_lazy: true, ..OpenOptions::default() }).expect("opens");
            assert!(d.indexed());
            d.load_at(0, i64::MAX).expect("loads");
            assert_eq!(d.samples().len(), 30_000);
            assert!(d.samples().windows(2).all(|w| w[0].pts < w[1].pts));
        }
    }),
    ("cues_name_clusters_inside_each_other", 64 * MB, clusters_nested, |f| {
        let mut d = Demuxer::open_indexed(f).expect("opens");
        assert!(d.indexed());
        let mut n = 0;
        while let Ok(Some(_)) = d.try_next_packet() {
            n += 1;
        }
        assert!((20_000..400_000).contains(&n), "{n}");
    }),
    ("sr2061_chapter_title_repeats", 48 * MB, chapters_repeat, |f| {
        let c = demux_core::mp4::chapters(&f);
        assert_eq!((c.len(), c[0].1.len()), (2, 60_000));
    }),
    ("sr2063_stsc_entries_by_chunks", 256 * MB, stsc_long, |f| assert_eq!(Demuxer::open(f).expect("opens").samples().len(), 400_000)),
    ("sr2063_block_groups_by_tracks", 256 * MB, groups_by_tracks, |f| assert_eq!(Demuxer::open(f).err(), Some(Error::Unsupported("more than 512 tracks")))),
    ("sr2063_ds64_table_by_chunks", 48 * MB, ds64_long, |f| assert_eq!(Demuxer::open_wav(f).err(), Some(Error::Invalid("wav: no fmt chunk")))),
    ("sr2062_iloc_extents_of_no_bytes", 48 * MB, iloc_of_nothing, |f| {
        assert!(f.len() < 53_000);
        assert_eq!(heif::parse_heif(&f).err(), Some(Error::Truncated));
    }),
    ("sr2064_vtt_hours", 48 * MB, Vec::new, |_| {
        assert_eq!(demux_core::vtt::timestamp("99999999999999999:00:00.000"), None);
        assert_eq!(demux_core::vtt::timestamp("2562047:59:59.999"), None);
        assert_eq!(demux_core::vtt::timestamp("01:00:00.500"), Some(3_600_500_000_000));
    }),
    ("sr2064_buffered_times", 48 * MB, || {
        let dd = el(&[0x23, 0xE3, 0x83], &1_000u32.to_be_bytes());
        mkv(&[info(1), audio(&dd), cluster(i64::MAX as u64 - 5, &[simple(&[0x80, 9])]), cluster(1 << 63, &[simple(&[0x80, 9])])])
    }, |f| {
        let mut m = SourceBufferModel::new("audio/webm");
        m.append(&f).expect("two frames");
        m.buffered();
        assert_eq!(m.highest_end(), Some(i64::MAX));
    }),
    ("sr2064_clean_aperture", 48 * MB, Vec::new, |_| {
        let c = heif::Clap { width: (1, 1), height: (1, 1), horiz_off: (i32::MIN, u32::MAX), vert_off: (0, 1) };
        assert_eq!(c.rect(u32::MAX, 1), Some((0x7FFF_FFFE, 0, 1, 1)));
    }),
    // the further sites
    ("mime_moov_of_empty_boxes", 6 * MB, || [bx(b"ftyp", b"isom\0\0\0\0"), bx(b"moov", &bx(b"free", &[]).repeat(MB / 2))].concat(), |f| assert_eq!(mime::mime_of(&f), Some("video/mp4"))),
    ("heif_properties_repeat", 256 * MB, props_repeat, |f| assert!(matches!(heif::parse_heif(&f), Err(Error::TooBig { .. }) | Err(Error::Unsupported(_))))),
    ("heif_extents_repeat", 48 * MB, extents_repeat, |f| {
        let h = heif::parse_heif(&f).expect("parses");
        assert!(matches!(h.data(&f, &h.items[0]), Err(Error::TooBig { .. })));
    }),
    ("mkv_seek_heads_named", 48 * MB, seek_heads, |f| assert!(demux_core::mkv::chapters(&f).is_empty())),
    ("mse_frames_in_order", 256 * MB, frames_in_order, |f| {
        let mut m = SourceBufferModel::new("audio/webm");
        assert_eq!(m.append(&f).expect("frames").frames as u64, IN_ORDER);
        assert_eq!(m.buffered(), [(0, IN_ORDER as i64 * 1_000_000)]);
    }),
    ("mse_unknown_cluster_in_pieces", 48 * MB, || {
        let head = [el(&EBML, &el(&[0x42, 0x82], b"webm")), [&SEGMENT[..], &[0x01, 255, 255, 255, 255, 255, 255, 255]].concat(), info(1_000_000), audio(&[])].concat();
        [head, [&CLUSTER[..], &[0xFF]].concat(), el(&[0xE7], &[0]), simple(&[0x80, 9]).repeat(60_000)].concat()
    }, |f| {
        let mut p = SegmentParser::new();
        for c in f.chunks(24) {
            p.push(c).expect("pieces");
        }
        assert_eq!(p.flush().expect("the Cluster").len(), 1);
    }),
];

fn case(name: &str) -> &'static Case {
    CASES.iter().find(|c| c.0 == name).expect("a case of the table")
}

/// The child's side: nothing unless this binary's parent named a case.
#[test]
fn child() {
    let Ok(name) = std::env::var("DEMUXSIZE_CASE") else { return };
    if name == "fuzz" {
        CAP.store(LIVE.load(Relaxed) + 256 * MB, Relaxed);
        println!("\nREADY");
        return fuzz();
    }
    let c = case(&name);
    let f = c.2();
    println!("\nREADY");
    CAP.store(LIVE.load(Relaxed) + c.1, Relaxed);
    c.3(f);
    CAP.store(usize::MAX, Relaxed);
    println!("DONE");
}

/// The processor time process `pid` (or "self") has used, all threads; `None` where /proc does not say.
fn worked(pid: &str) -> Option<Duration> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut f = s.rsplit_once(')')?.1.split_whitespace().skip(11);
    let ticks: u64 = f.next()?.parse::<u64>().ok()? + f.next()?.parse::<u64>().ok()?;
    Some(Duration::from_millis(ticks * 10)) // USER_HZ is 100
}

/// Runs `name` in a child; what went wrong, if anything did.
fn judge(name: &str, deadline: Duration) -> Result<(), String> {
    let exe = std::env::current_exe().expect("this binary");
    let mut c = Command::new(exe)
        .args(["child", "--exact", "--nocapture", "--test-threads=1"])
        .env("DEMUXSIZE_CASE", name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("NOT RUN demux_core::{name}: no child process: {e}"))?;
    let mut err = c.stderr.take().expect("piped");
    let err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let mut out = BufReader::new(c.stdout.take().expect("piped"));
    let mut line = String::new();
    while line.trim() != "READY" {
        line.clear();
        if out.read_line(&mut line).map_or(true, |n| n == 0) {
            break;
        }
    }
    let rest = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let pid = c.id().to_string();
    let (t0, w0) = (Instant::now(), worked(&pid));
    let status = loop {
        if let Some(s) = c.try_wait().expect("the child's state") {
            break s;
        }
        // no /proc: the clock judges
        let work = worked(&pid).zip(w0).map_or(t0.elapsed(), |(w, w0)| w.saturating_sub(w0));
        if work > deadline || t0.elapsed() > deadline * 30 {
            c.kill().expect("this test's own child");
            c.wait().expect("reaped");
            return Err(format!("past {deadline:?}"));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let (rest, err) = (rest.join().expect("stdout"), err.join().expect("stderr"));
    if status.success() && rest.contains("DONE") {
        return Ok(());
    }
    let why: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty() && !l.contains("RUST_BACKTRACE")).take(4).collect();
    Err(format!("{status}: {}", why.join(" | ")))
}

macro_rules! judged {
    ($($name:ident)*) => {
        $(#[test]
        fn $name() {
            if let Err(e) = judge(stringify!($name), DEADLINE) {
                panic!("{}: {e}", stringify!($name));
            }
        })*
        #[test]
        fn every_case_of_the_table_is_a_test() {
            assert_eq!([$(stringify!($name)),*].to_vec(), CASES.iter().map(|c| c.0).collect::<Vec<_>>());
        }
    };
}
judged! {
    sr2060_box_size_wraps
    sr2061_stsz_states_samples
    sr2061_trun_states_samples
    sr2061_empty_laces_copy_the_header
    sr2061_empty_laces_past_the_limit
    empty_samples_in_a_run
    empty_samples_in_a_table
    pcm_of_twelve_hours_and_eight_tracks
    pcm_in_hand_past_a_table_of_samples
    film_of_four_hours_and_thirty_nine_tracks
    empty_samples_of_two_days_at_sixty_a_second
    fragments_of_pcm_play_through_past_a_window
    a_fragment_of_an_hour_of_pcm
    a_limit_met_in_play_is_said
    false_clusters_are_read_once
    counts_without_a_table_allocate_nothing
    cueless_seek_back_through_small_clusters
    cues_name_clusters_inside_each_other
    sr2061_chapter_title_repeats
    sr2063_stsc_entries_by_chunks
    sr2063_block_groups_by_tracks
    sr2063_ds64_table_by_chunks
    sr2062_iloc_extents_of_no_bytes
    sr2064_vtt_hours
    sr2064_buffered_times
    sr2064_clean_aperture
    mime_moov_of_empty_boxes
    heif_properties_repeat
    heif_extents_repeat
    mkv_seek_heads_named
    mse_frames_in_order
    mse_unknown_cluster_in_pieces
}

// ---- the fuzz: every parser entry point over mutated small files, one seed ----

/// Bytes read as a face's source is (no slice): the window, the paged table and the lazy index.
struct Src(Vec<u8>);
impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.0.read_at(offset, buf)
    }
}

const FUZZ_CASES: usize = 6_000;
const SEED: u64 = 0x5EED_2060_2064;

#[test]
fn mutated_files_never_panic() {
    if let Err(e) = judge("fuzz", Duration::from_secs(120)) {
        panic!("{e}");
    }
}

fn fixtures() -> Vec<Vec<u8>> {
    let v = build::test_pattern_track(1, 16, 16, 25, 12, 4);
    let a = build::pcm16_track(2, 8_000, 1, &[7; 600], 100);
    let both = [v.clone(), a.clone()];
    let mk = |o: build::MkvOptions| build::mkv(&both, &o);
    let video_only = |o: build::MkvOptions| build::mkv(std::slice::from_ref(&v), &o);
    let mut wav = b"RF64\xFF\xFF\xFF\xFFWAVEds64\x34\0\0\0".to_vec();
    wav.extend([[0u8; 8], 64u64.to_le_bytes(), [0; 8]].concat());
    wav.extend(2u32.to_le_bytes());
    wav.extend(b"junk\x04\0\0\0\0\0\0\0LIST\x02\0\0\0\0\0\0\0");
    wav.extend(b"junk\xFF\xFF\xFF\xFFabcdfmt \x10\0\0\0\x01\0\x01\0\x40\x1F\0\0\x80\x3E\0\0\x02\0\x10\0data\xFF\xFF\xFF\xFF");
    wav.extend([3; 64]);
    let item = |kind: &[u8; 4], data: &[u8], props, dimg, construction| heif::build::ItemSpec { kind: *kind, data: data.to_vec(), props, dimg, construction };
    use heif::build::{clap, grid_data, hvcc, imir, irot, ispe, nclx, pixi};
    let still = heif::build::still(1, &[
        item(b"grid", &grid_data(1, 2, 100, 48), vec![ispe(100, 48), clap((90, 1), (40, 1), (1, 2), (0, 1)), irot(1), imir(1)], vec![2, 3], 1),
        item(b"hvc1", b"\0\0\0\x02AU", vec![hvcc(&[1; 23]), ispe(64, 48), nclx(1, 13, 6, true)], vec![], 0),
        item(b"av01", b"tile", vec![pixi(&[8, 8, 8]), ispe(64, 48)], vec![], 0),
    ]);
    let ch = vec![(0, String::from("one"), None), (200_000_000, String::from("two"), None)];
    vec![
        build::mp4_with(&both, &Mp4Options { chunk: 3, edits: vec![(1, 40, 0)], ..Default::default() }, &Mp4Extras { chapters: ch, ..Default::default() }),
        build::mp4(&both, &Mp4Options { co64: true, ..Default::default() }),
        build::mp4_with(&both, &Mp4Options { fragment: 4, ..Default::default() }, &Mp4Extras { sidx: true, mfra: true, ..Default::default() }),
        build::mp4_with(&both, &Mp4Options { fragment: 4, ..Default::default() }, &Mp4Extras { mfra: true, ..Default::default() }),
        mk(build::MkvOptions { webm: true, cues: true, cluster_blocks: 4, duration: true, ..Default::default() }),
        mk(build::MkvOptions { block_groups: true, lace: 3, lacing: build::Lacing::Ebml, discard_last_ns: 5, cluster_blocks: 3, ..Default::default() }),
        mk(build::MkvOptions { lace: 3, lacing: build::Lacing::Xiph, unknown_size_cluster: true, unknown_size_segment: true, cluster_blocks: 3, ..Default::default() }),
        video_only(build::MkvOptions { cluster_blocks: 2, ..Default::default() }),
        wav,
        still,
        chapters_small(),
        b"WEBVTT\n\nNOTE x\n\nid\n00:01.000 --> 01:00:02.500 line:0\n<b>a</b> &amp; b\n\n100:00:00.000 --> 100:00:01.000\nc\n".to_vec(),
    ]
}
/// A QuickTime chapter track of two titles.
fn chapters_small() -> Vec<u8> {
    let mdat = bx(b"mdat", b"\0\x03one\0\x03two");
    let named = trak(1, b"vide", &[], &bx(b"tref", &bx(b"chap", &w32(&[2]))));
    [mdat, bx(b"moov", &[mvhd(), named, trak(2, b"text", &table(5, 2, &[8], &[1, 2, 1]), &[])].concat())].concat()
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 8) as usize % n.max(1)
    }
}

fn mutate(r: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut f = base.to_vec();
    for _ in 0..1 + r.below(4) {
        let at = r.below(f.len());
        match r.below(8) {
            0 => f[at] = r.next() as u8,
            1 => f[at] ^= 1 << r.below(8),
            2 | 3 => {
                let v = [0u32, 1, 2, 7, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF, 0xFFFF_FFF0, 19_000_000, 65_536][r.below(10)];
                let v = v.to_be_bytes();
                for (b, x) in f[at..].iter_mut().zip(v) {
                    *b = x;
                }
            }
            4 => {
                let v = [u64::MAX, u64::MAX - 15, i64::MAX as u64, 1 << 63, u32::MAX as u64][r.below(5)].to_be_bytes();
                for (b, x) in f[at..].iter_mut().zip(v) {
                    *b = x;
                }
            }
            5 => f.truncate(at.max(1)),
            6 => {
                let n = r.below(40).min(f.len() - at);
                let piece = f[at..at + n].to_vec();
                f.splice(at..at, piece);
            }
            _ => {
                let n = r.below(12).min(f.len() - at);
                f.drain(at..at + n);
                if f.is_empty() {
                    f.push(0);
                }
            }
        }
    }
    f
}

fn use_demuxer(d: Result<Demuxer, Error>) {
    let Ok(mut d) = d else { return };
    let mut n = 0;
    while n < 200 {
        match d.try_next_packet() {
            Ok(Some(p)) => drop(TestPatternPacket::decode(&p.data)),
            _ => break,
        }
        n += 1;
    }
    d.derive_dts(|_| Some(2));
    for t in [i64::MIN, 0, 200_000_000, i64::MAX] {
        d.seek(t);
        d.seek_track(1, t);
        let _ = d.try_next_packet();
        d.samples_from(0, t).take(50).count();
        d.try_samples_from(0, t).take(50).count();
    }
    d.set_position(3);
    let _ = d.next_packet();
    let _ = d.walk(i64::MAX, 50);
    let _ = d.try_survey();
    d.fill_colour(|_, _| None);
    demux_core::facts::facts_in(&d);
    let _ = d.track_bytes(0);
    d.share().next_packet();
}

fn ask(f: &[u8]) {
    mime::mime_of(f);
    mime::iso_moov_kind(f);
    mime::iso_brand_kind(f);
    mime::iso_box_header(f);
    use_demuxer(Demuxer::open(f.to_vec()));
    use_demuxer(Demuxer::open_partial(f.to_vec()));
    use_demuxer(Demuxer::open_indexed(f.to_vec()));
    use_demuxer(Demuxer::open_wav(f.to_vec()));
    use_demuxer(Demuxer::open_wav_partial(f.to_vec()));
    let src: Arc<dyn ReadAt> = Arc::new(Src(f.to_vec()));
    let o = OpenOptions { resync_window: 256, ..OpenOptions::default() };
    use_demuxer(Demuxer::open_at(src.clone(), o));
    use_demuxer(Demuxer::open_partial_at(src.clone(), o));
    use_demuxer(Demuxer::open_indexed_at(src.clone(), o));
    use_demuxer(Demuxer::open_indexed_at(src.clone(), OpenOptions { cueless_lazy: true, ..o }));
    for window_max in [1, 64] {
        let d = Demuxer::open_indexed_at(src.clone(), OpenOptions { by_cluster: true, window_max, ..o });
        if let Ok(d) = &d {
            let mut d = d.share();
            for t in [i64::MAX, 0, 200_000_000, i64::MIN] {
                let _ = (d.first_pts(0), d.key_time(0, t), d.try_seek_track(1, t), d.try_next_of(1));
            }
            d.rewind();
            let _ = d.try_next_of(0);
        }
        use_demuxer(d);
    }
    use_demuxer(Demuxer::open_wav_at(src.clone(), o));
    demux_core::facts::facts_of(f);
    demux_core::facts::chapters_of(f);
    let _ = demux_core::facts::chapters_at(&*src, None);
    if let Ok(h) = heif::parse_heif(f) {
        for i in &h.items {
            if let Ok(b) = h.data(f, i) {
                let _ = heif::parse_grid(&b);
            }
            for t in &i.transforms {
                if let heif::Transform::Clap(c) = t {
                    c.rect(100, 48);
                }
            }
        }
    }
    let mut m = SourceBufferModel::new("video/mp4");
    for c in f.chunks(300) {
        if m.append(c).is_err() {
            break;
        }
    }
    let _ = m.flush();
    m.buffered();
    m.highest_end();
    m.remove(0, 100_000_000, i64::MAX);
    let _ = demux_core::fragment::Op::decode(f);
    if let Ok(cues) = demux_core::vtt::parse(&String::from_utf8_lossy(f)) {
        for c in cues {
            demux_core::vtt::plain_text(&c.text);
        }
    }
}

fn fuzz() {
    let base = fixtures();
    for f in &base {
        ask(f);
    }
    let mut r = Rng(SEED);
    let mut slow = (Duration::ZERO, 0); // of work, as the judge counts it
    for k in 0..FUZZ_CASES {
        let f = mutate(&mut r, &base[k % base.len()]);
        let (t0, w0) = (Instant::now(), worked("self"));
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ask(&f))).is_err() {
            panic!("case {k} (fixture {}, {} B)", k % base.len(), f.len());
        }
        slow = slow.max((worked("self").zip(w0).map_or(t0.elapsed(), |(w, w0)| w - w0), k));
    }
    assert!(slow.0 < DEADLINE, "case {} took {:?}", slow.1, slow.0);
    println!("DONE {FUZZ_CASES} cases, the slowest {:?}", slow.0);
}
