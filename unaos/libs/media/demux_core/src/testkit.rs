// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — shared-core (test support). DEMUX-TEST-KIT (LEDGER SR1488): the ONE test kit for a reader that reads
//! through [`ReadAt`]: a counting source over bytes in hand ([`Src`]: every call and byte counted, a per-call ceiling, one
//! fault or one broken contract at a chosen call) and the GENERATED 2-hour films ([`Fmp4`] with `mfra`, the cue-less
//! [`Webm`], the progressive [`Film`] written by [`crate::build::Mp4Stream`]): headers rebuilt on demand, the payload a
//! function of the offset ([`pay`]), so a 28.8 GB film costs a test what a 0.9 GB one does.
//!
//! Behind the `testkit` feature, which ONLY a dev-dependency enables (demux_core's own tests through itself; another crate's
//! tests the same way): no product build and no kernel build compiles it (`cargo tree -e features`, the arc's evidence).

#![allow(missing_docs, clippy::new_ret_no_self)]

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::build::{self, Mp4Extras, Mp4Options};
use crate::{ReadAt, ReadFault, Timebase};

/// The payload byte at a file offset (every generated film's).
pub fn pay(off: u64) -> u8 {
    (off.wrapping_mul(0x9E37_79B9) >> 13) as u8
}

/// A counting source over bytes in hand.
pub struct Src {
    pub bytes: Vec<u8>,
    /// The most one call returns (a face's per-call ceiling; 1 = every read short).
    pub max: usize,
    /// Fail the call with this index once: `(index, busy)`.
    pub fail_at: Option<(u64, bool)>,
    /// Break the contract at this call: `true` answers more bytes than asked, `false` answers `Ok(0)` inside the length.
    pub lie_at: Option<(u64, bool)>,
    pub calls: AtomicU64,
    pub read: AtomicU64,
    pub biggest_ask: AtomicU64,
}

impl Src {
    pub fn new(bytes: Vec<u8>, max: usize) -> Arc<Src> {
        Arc::new(Src { bytes, max, fail_at: None, lie_at: None, calls: AtomicU64::new(0), read: AtomicU64::new(0), biggest_ask: AtomicU64::new(0) })
    }
    pub fn lying(bytes: Vec<u8>, at: u64, over: bool) -> Arc<Src> {
        Arc::new(Src { bytes, max: usize::MAX, fail_at: None, lie_at: Some((at, over)), calls: AtomicU64::new(0), read: AtomicU64::new(0), biggest_ask: AtomicU64::new(0) })
    }
    pub fn failing(bytes: Vec<u8>, max: usize, at: u64, busy: bool) -> Arc<Src> {
        Arc::new(Src { bytes, max, fail_at: Some((at, busy)), lie_at: None, calls: AtomicU64::new(0), read: AtomicU64::new(0), biggest_ask: AtomicU64::new(0) })
    }
    pub fn calls(&self) -> u64 {
        self.calls.load(Relaxed)
    }
    pub fn read(&self) -> u64 {
        self.read.load(Relaxed)
    }
}

impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let k = self.calls.fetch_add(1, Relaxed);
        self.biggest_ask.fetch_max(buf.len() as u64, Relaxed);
        if let Some((at, busy)) = self.fail_at {
            if k == at {
                return Err(if busy { ReadFault::Busy(alloc::format!("busy at call {k}")) } else { ReadFault::Gone(alloc::format!("gone at call {k}")) });
            }
        }
        if let Some((at, over)) = self.lie_at {
            if k == at {
                return Ok(if over { buf.len() + 1 } else { 0 });
            }
        }
        let o = offset as usize;
        if o >= self.bytes.len() {
            return Ok(0);
        }
        let n = buf.len().min(self.max).min(self.bytes.len() - o);
        buf[..n].copy_from_slice(&self.bytes[o..o + n]);
        self.read.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}


pub const SECONDS: u64 = 7_200;
pub const CALL_MAX: usize = 32 * 1024;

/// The sizes of one second at `mbps`: 25 video frames (90 %) and 50 audio units (10 %).
pub fn sizes(mbps: u64) -> (u32, u32) {
    let bytes = mbps * 1_000_000 / 8;
    ((bytes * 9 / 10 / 25) as u32, (bytes / 10 / 50) as u32)
}


// ---- the fragmented MP4 + mfra ----

pub const MOOF: usize = 8 + 16 + (8 + 16 + 20 + 8 + 12 + 25 * 12) + (8 + 16 + 20 + 8 + 12 + 50 * 8);

pub struct Fmp4 {
    pub head: Vec<u8>,
    pub tail: Vec<u8>,
    pub v: u32,
    pub a: u32,
    pub frag: u64,
    pub calls: AtomicU64,
    pub read: AtomicU64,
}

pub fn be(o: &mut [u8], at: &mut usize, b: &[u8]) {
    o[*at..*at + b.len()].copy_from_slice(b);
    *at += b.len();
}

impl Fmp4 {
    pub fn new(mbps: u64) -> Arc<Fmp4> {
        let (v, a) = sizes(mbps);
        // ftyp + moov (mvex / trex) from the writer, everything before its first moof
        let tb = Timebase { num: 1, den: 25 };
        let units = (0..25).map(|k| (k == 0, alloc::vec![0u8; 4], k as i64, k as i64));
        let video = build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), alloc::vec![1, 0x64, 0, 0x28], 1920, 1080, tb), tb, units);
        let audio = build::MediaTrack { spec: build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 3, 128_000), samples: (0..50).map(|k| build::mp4a_sample(k, alloc::vec![0u8; 3])).collect() };
        let f = build::mp4_with(&[video, audio], &Mp4Options { fragment: 25, ..Default::default() }, &Mp4Extras::default());
        let mut p = 0;
        while &f[p + 4..p + 8] != b"moof" {
            p += u32::from_be_bytes(f[p..p + 4].try_into().unwrap()) as usize;
        }
        let head = f[..p].to_vec();
        let frag = (MOOF + 8) as u64 + 25 * v as u64 + 50 * a as u64;
        // the mfra: one tfra (the clock track, v1, 1-byte numbers) with an entry per fragment, then the mfro
        let n = SECONDS as usize;
        let tfra_len = 8 + 4 + 4 + 4 + 4 + n * 19;
        let mfra_len = 8 + tfra_len + 16;
        let mut t = Vec::with_capacity(mfra_len);
        t.extend_from_slice(&(mfra_len as u32).to_be_bytes());
        t.extend_from_slice(b"mfra");
        t.extend_from_slice(&(tfra_len as u32).to_be_bytes());
        t.extend_from_slice(b"tfra");
        t.extend_from_slice(&[1, 0, 0, 0]);
        t.extend_from_slice(&1u32.to_be_bytes());
        t.extend_from_slice(&0u32.to_be_bytes());
        t.extend_from_slice(&(n as u32).to_be_bytes());
        for k in 0..n as u64 {
            t.extend_from_slice(&(k * 25).to_be_bytes());
            t.extend_from_slice(&(head.len() as u64 + k * frag).to_be_bytes());
            t.extend_from_slice(&[1, 1, 1]);
        }
        t.extend_from_slice(&16u32.to_be_bytes());
        t.extend_from_slice(b"mfro");
        t.extend_from_slice(&[0, 0, 0, 0]);
        t.extend_from_slice(&(mfra_len as u32).to_be_bytes());
        Arc::new(Fmp4 { head, tail: t, v, a, frag, calls: AtomicU64::new(0), read: AtomicU64::new(0) })
    }
    pub fn body_len(&self) -> u64 {
        self.head.len() as u64 + SECONDS * self.frag
    }
    /// Fragment `k`'s moof and mdat header, on the stack.
    fn moof(&self, k: u64, o: &mut [u8; MOOF + 8]) {
        let mut at = 0;
        let b32 = |o: &mut [u8; MOOF + 8], at: &mut usize, x: u32| be(o, at, &x.to_be_bytes());
        b32(o, &mut at, MOOF as u32);
        be(o, &mut at, b"moof");
        b32(o, &mut at, 16);
        be(o, &mut at, b"mfhd");
        b32(o, &mut at, 0);
        b32(o, &mut at, k as u32 + 1);
        for (track, n, size, dur, tfdt) in [(1u32, 25u32, self.v, 1u32, k * 25), (2, 50, self.a, 960, k * 48_000)] {
            let video = track == 1;
            let per = if video { 12 } else { 8 };
            let trun = 8 + 12 + n as usize * per;
            b32(o, &mut at, (8 + 16 + 20 + trun) as u32);
            be(o, &mut at, b"traf");
            b32(o, &mut at, 16);
            be(o, &mut at, b"tfhd");
            b32(o, &mut at, 0x0002_0000);
            b32(o, &mut at, track);
            b32(o, &mut at, 20);
            be(o, &mut at, b"tfdt");
            b32(o, &mut at, 0x0100_0000);
            be(o, &mut at, &tfdt.to_be_bytes());
            b32(o, &mut at, trun as u32);
            be(o, &mut at, b"trun");
            b32(o, &mut at, if video { 0x701 } else { 0x301 });
            b32(o, &mut at, n);
            let data = MOOF as u32 + 8 + if video { 0 } else { 25 * self.v };
            b32(o, &mut at, data);
            for j in 0..n {
                b32(o, &mut at, dur);
                b32(o, &mut at, size);
                if video {
                    b32(o, &mut at, if j == 0 { 0x0200_0000 } else { 0x0101_0000 });
                }
            }
        }
        b32(o, &mut at, (self.frag - MOOF as u64) as u32);
        be(o, &mut at, b"mdat");
        assert_eq!(at, MOOF + 8);
    }
    fn byte_span(&self, off: u64, buf: &mut [u8]) -> usize {
        let h = self.head.len() as u64;
        if off < h {
            let n = buf.len().min((h - off) as usize);
            buf[..n].copy_from_slice(&self.head[off as usize..off as usize + n]);
            return n;
        }
        let body = self.body_len();
        if off >= body {
            let at = (off - body) as usize;
            let n = buf.len().min(self.tail.len() - at);
            buf[..n].copy_from_slice(&self.tail[at..at + n]);
            return n;
        }
        let (k, r) = ((off - h) / self.frag, (off - h) % self.frag);
        let hdr = (MOOF + 8) as u64;
        if r < hdr {
            let mut m = [0u8; MOOF + 8];
            self.moof(k, &mut m);
            let n = buf.len().min((hdr - r) as usize);
            buf[..n].copy_from_slice(&m[r as usize..r as usize + n]);
            return n;
        }
        let n = buf.len().min((self.frag - r) as usize);
        for (i, b) in buf[..n].iter_mut().enumerate() {
            *b = pay(off + i as u64);
        }
        n
    }
}

impl ReadAt for Fmp4 {
    fn len(&self) -> u64 {
        self.body_len() + self.tail.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.calls.fetch_add(1, Relaxed);
        let want = buf.len().min(CALL_MAX);
        let mut done = 0;
        while done < want && offset + (done as u64) < self.len() {
            done += self.byte_span(offset + done as u64, &mut buf[done..want]);
        }
        self.read.fetch_add(done as u64, Relaxed);
        Ok(done)
    }
}

// ---- the WebM without Cues ----

pub const BLOCK_HDR: u64 = 13;
pub const CLUSTER_HDR: u64 = 4 + 8 + 10;

pub struct Webm {
    pub head: Vec<u8>,
    pub v: u32,
    pub a: u32,
    /// Each block's start inside a Cluster, and whether it is video (25 video, 50 audio: V A A, in time order).
    pub blocks: Vec<(u64, bool, u32)>,
    pub cluster: u64,
    pub calls: AtomicU64,
    pub read: AtomicU64,
}

pub fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut v = id.to_vec();
    v.push(0x01);
    v.extend_from_slice(&(body.len() as u64).to_be_bytes()[1..]);
    v.extend_from_slice(body);
    v
}

impl Webm {
    pub fn new(mbps: u64) -> Arc<Webm> {
        let (v, a) = sizes(mbps);
        let mut head = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"webm"));
        let info = el(&[0x15, 0x49, 0xA9, 0x66], &[el(&[0x2A, 0xD7, 0xB1], &1_000_000u64.to_be_bytes()), el(&[0x44, 0x89], &((SECONDS * 1000) as f64).to_be_bytes())].concat());
        let video = el(&[0xAE], &[el(&[0xD7], &[1]), el(&[0x83], &[1]), el(&[0x86], b"V_VP9"), el(&[0xE0], &[el(&[0xB0], &1920u16.to_be_bytes()), el(&[0xBA], &1080u16.to_be_bytes())].concat())].concat());
        let audio = el(&[0xAE], &[el(&[0xD7], &[2]), el(&[0x83], &[2]), el(&[0x86], b"A_OPUS"), el(&[0xE1], &[el(&[0xB5], &48_000f64.to_be_bytes()), el(&[0x9F], &[2])].concat())].concat());
        let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &[video, audio].concat());
        head.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]); // Segment, unknown size
        head.extend(info);
        head.extend(tracks);
        let mut blocks = Vec::new();
        let mut p = CLUSTER_HDR;
        for j in 0..25u32 {
            for (is_v, idx) in [(true, j), (false, 2 * j), (false, 2 * j + 1)] {
                blocks.push((p, is_v, idx));
                p += BLOCK_HDR + if is_v { v } else { a } as u64;
            }
        }
        Arc::new(Webm { head, v, a, blocks, cluster: p, calls: AtomicU64::new(0), read: AtomicU64::new(0) })
    }
    fn byte_span(&self, off: u64, buf: &mut [u8]) -> usize {
        let h = self.head.len() as u64;
        if off < h {
            let n = buf.len().min((h - off) as usize);
            buf[..n].copy_from_slice(&self.head[off as usize..off as usize + n]);
            return n;
        }
        let (k, r) = ((off - h) / self.cluster, (off - h) % self.cluster);
        let mut hdr = [0u8; 22];
        if r < CLUSTER_HDR {
            hdr[..4].copy_from_slice(&[0x1F, 0x43, 0xB6, 0x75]);
            hdr[4] = 0x01;
            hdr[12..14].copy_from_slice(&[0xE7, 0x88]);
            hdr[14..22].copy_from_slice(&(k * 1000).to_be_bytes());
            // the Cluster's size covers its Timestamp and blocks: body = cluster - 12
            hdr[5..12].copy_from_slice(&(self.cluster - 12).to_be_bytes()[1..]);
            let n = buf.len().min((CLUSTER_HDR - r) as usize);
            buf[..n].copy_from_slice(&hdr[r as usize..r as usize + n]);
            return n;
        }
        let b = self.blocks.partition_point(|x| x.0 <= r) - 1;
        let (start, is_v, idx) = self.blocks[b];
        let size = if is_v { self.v } else { self.a } as u64;
        let in_b = r - start;
        if in_b < BLOCK_HDR {
            let mut bh = [0u8; BLOCK_HDR as usize];
            bh[0] = 0xA3;
            bh[1] = 0x01;
            bh[2..9].copy_from_slice(&(size + 4).to_be_bytes()[1..]);
            bh[9] = if is_v { 0x81 } else { 0x82 };
            let rel = if is_v { idx * 40 } else { idx * 20 } as i16;
            bh[10..12].copy_from_slice(&rel.to_be_bytes());
            bh[12] = if !is_v || idx == 0 { 0x80 } else { 0 };
            let n = buf.len().min((BLOCK_HDR - in_b) as usize);
            buf[..n].copy_from_slice(&bh[in_b as usize..in_b as usize + n]);
            return n;
        }
        let n = buf.len().min((BLOCK_HDR + size - in_b) as usize);
        for (i, x) in buf[..n].iter_mut().enumerate() {
            *x = pay(off + i as u64);
        }
        n
    }
}

impl ReadAt for Webm {
    fn len(&self) -> u64 {
        self.head.len() as u64 + SECONDS * self.cluster
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.calls.fetch_add(1, Relaxed);
        let want = buf.len().min(CALL_MAX);
        let mut done = 0;
        while done < want && offset + (done as u64) < self.len() {
            done += self.byte_span(offset + done as u64, &mut buf[done..want]);
        }
        self.read.fetch_add(done as u64, Relaxed);
        Ok(done)
    }
}


/// A sink that keeps what `Mp4Stream` writes at the head (ftyp, the mdat header and its size patch) and the moov it writes
/// at `finish`; every payload write is dropped (the source serves payload as a function of the offset).
pub struct Keep {
    pub head: Vec<u8>,
    pub moov: Vec<u8>,
    pub moov_at: u64,
    pub finishing: alloc::rc::Rc<core::cell::Cell<bool>>,
}
impl build::Sink for Keep {
    type Error = core::convert::Infallible;
    fn write_at(&mut self, off: u64, b: &[u8]) -> Result<(), Self::Error> {
        if off + b.len() as u64 <= 64 {
            let e = off as usize + b.len();
            if self.head.len() < e {
                self.head.resize(e, 0);
            }
            self.head[off as usize..e].copy_from_slice(b);
        } else if self.finishing.get() {
            if self.moov.is_empty() {
                self.moov_at = off;
            }
            let at = (off - self.moov_at) as usize;
            if self.moov.len() < at + b.len() {
                self.moov.resize(at + b.len(), 0);
            }
            self.moov[at..at + b.len()].copy_from_slice(b);
        }
        Ok(())
    }
}

/// The 2-hour film: ftyp + mdat (payload generated) + moov, counting calls and bytes.
pub struct Film {
    pub head: Vec<u8>,
    pub moov: Vec<u8>,
    pub moov_at: u64,
    pub calls: AtomicU64,
    pub read: AtomicU64,
}
impl ReadAt for Film {
    fn len(&self) -> u64 {
        self.moov_at + self.moov.len() as u64
    }
    fn read_at(&self, off: u64, b: &mut [u8]) -> Result<usize, ReadFault> {
        self.calls.fetch_add(1, Relaxed);
        let n = b.len().min(32 * 1024).min((self.len() - off.min(self.len())) as usize);
        for (i, x) in b[..n].iter_mut().enumerate() {
            let p = off + i as u64;
            *x = if p < self.head.len() as u64 {
                self.head[p as usize]
            } else if p >= self.moov_at {
                self.moov[(p - self.moov_at) as usize]
            } else {
                pay(p)
            };
        }
        self.read.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}
impl Film {
    pub fn at(&self) -> (u64, u64) {
        (self.calls.load(Relaxed), self.read.load(Relaxed))
    }
}


/// 180,000 avc1 frames at 25 fps (an IDR every 25; `b`: B pictures, a `ctts` of one entry a sample) and 337,500 AAC units
/// (517,500 samples), each a few hundred bytes (the table is what is measured; the payload is a function of the offset).
pub fn film(b: bool) -> Arc<Film> {
    const SECONDS: i64 = super::testkit::SECONDS as i64;
    let flag = alloc::rc::Rc::new(core::cell::Cell::new(false));
    let sink = Keep { head: Vec::new(), moov: Vec::new(), moov_at: 0, finishing: flag.clone() };
    let mut s = build::Mp4Stream::begin(sink).unwrap();
    let tb = Timebase { num: 1, den: 25 };
    let v = s.track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), alloc::vec![1, 0x64, 0, 0x28], 1920, 1080, tb));
    let a = s.track(build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 64, 128_000));
    let (mut k, mut j) = (0i64, 0u64);
    while k < 25 * SECONDS || (j as i64) < 48_000 * SECONDS / 1024 {
        // decode order by time: the video frame k at k / 25 s, the audio unit j at j * 1024 / 48000 s
        if k < 25 * SECONDS && (k * 48_000 <= j as i64 * 1024 * 25 || j as i64 >= 48_000 * SECONDS / 1024) {
            let pts = if !b || k % 25 == 0 { k } else if k % 2 == 1 { k + 1 } else { k - 1 };
            s.push(v, build::coded_video_sample(tb, k % 25 == 0, alloc::vec![0u8; 200 + (k % 97) as usize], k, if b { pts + 1 } else { pts })).unwrap();
            k += 1;
        } else {
            s.push(a, build::mp4a_sample(j, alloc::vec![0u8; 40 + (j % 23) as usize])).unwrap();
            j += 1;
        }
    }
    flag.set(true);
    let (sink, _) = s.finish(&Mp4Options::default(), &Mp4Extras::default()).unwrap();
    Arc::new(Film { head: sink.head, moov: sink.moov, moov_at: sink.moov_at, calls: AtomicU64::new(0), read: AtomicU64::new(0) })
}

