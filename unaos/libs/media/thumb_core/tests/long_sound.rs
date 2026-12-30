// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEMUXSIZE (LEDGER SR10602): the thumbnailer's own road ([`thumb_core::make`], which Matrix's worker calls) over 12 hours of 48 kHz
//! stereo PCM, a container sample a frame: a strip, within the face's caps, of the windows it asks for and nothing more.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

use common::TestHost;
use demux_core::ReadFault;
use thumb_core::{Caps, Kind, ReadAt, Thumb, make};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
struct Counting;
// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        MOST.fetch_max(LIVE.fetch_add(l.size(), Relaxed) + l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

const HOURS: u64 = 12;
const FRAMES: u64 = HOURS * 3600 * 48_000;

/// `head`, then 16-bit frames as loud as their hour: hour h is (h + 1) * 2000.
struct Made {
    head: Vec<u8>,
    read: AtomicUsize,
}
impl ReadAt for Made {
    fn len(&self) -> u64 {
        self.head.len() as u64 + FRAMES * 4
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let n = (buf.len() as u64).min(self.len().saturating_sub(offset)) as usize;
        self.read.fetch_add(n, Relaxed);
        for (i, b) in buf[..n].iter_mut().enumerate() {
            let at = offset + i as u64;
            *b = match at.checked_sub(self.head.len() as u64) {
                None => self.head[at as usize],
                Some(p) => ((p / 4 / (3600 * 48_000) + 1) as i16 * 2000).to_le_bytes()[p as usize % 2],
            };
        }
        Ok(n)
    }
}

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes(), &kind[..], body].concat()
}
fn w32(xs: &[u32]) -> Vec<u8> {
    xs.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn head(data: u64) -> Vec<u8> {
    let n = FRAMES as u32;
    let entry = [&[0u8; 7][..], &[1], &[0; 8], &[0, 2, 0, 16], &[0; 4], &w32(&[48_000 << 16])].concat();
    let chunks: Vec<u8> = (0..HOURS * 3600).flat_map(|s| (data + s * 48_000 * 4).to_be_bytes()).collect();
    let t = [
        bx(b"stsd", &[w32(&[0, 1]), bx(b"sowt", &entry)].concat()),
        bx(b"stsz", &w32(&[0, 4, n])),
        bx(b"stts", &w32(&[0, 1, n, 1])),
        bx(b"stsc", &w32(&[0, 1, 1, 48_000, 1])),
        bx(b"co64", &[w32(&[0, HOURS as u32 * 3600]), chunks].concat()),
    ];
    let hdlr = bx(b"hdlr", &[&w32(&[0, 0]), &b"soun"[..], &[0; 12]].concat());
    let mdia = bx(b"mdia", &[bx(b"mdhd", &w32(&[0, 0, 0, 48_000, n, 0])), hdlr, bx(b"minf", &bx(b"stbl", &t.concat()))].concat());
    let trak = bx(b"trak", &[bx(b"tkhd", &w32(&[0, 0, 0, 1, 0, 0])), mdia].concat());
    [bx(b"ftyp", b"qt  \0\0\0\0"), bx(b"moov", &[bx(b"mvhd", &w32(&[0, 0, 0, 1000, HOURS as u32 * 3_600_000])), trak].concat()), w32(&[0]), b"mdat".to_vec()].concat()
}

#[test]
fn twelve_hours_of_pcm_make_a_strip_within_the_caps() {
    let src = Arc::new(Made { head: head(head(0).len() as u64), read: AtomicUsize::new(0) });
    let before = LIVE.load(Relaxed);
    MOST.store(before, Relaxed);
    let t = make(Kind::Sound, src.clone(), &Caps::HOST, &Arc::new(AtomicBool::new(false)), &mut TestHost::new());
    let (held, read) = (MOST.load(Relaxed) - before, src.read.load(Relaxed));
    let Thumb::Strip { peaks, length_ns, .. } = t else { panic!("{t:?}") };
    assert_eq!((peaks.len(), length_ns), (Caps::HOST.windows as usize, Some(HOURS * 3600 * 1_000_000_000)));
    // each window is as loud as the hour it lies in
    assert!(peaks[0] > 0 && peaks[39] > 4 * peaks[0] && peaks.windows(2).all(|w| w[0] <= w[1]), "{peaks:?}");
    eprintln!("DEMUXSIZE thumbnailer, 12 h of PCM: {held} B held at most, {read} B read");
    assert!(held < 4 << 20 && read as u64 <= Caps::HOST.sound_bytes, "{held} B held, {read} B read");
}
