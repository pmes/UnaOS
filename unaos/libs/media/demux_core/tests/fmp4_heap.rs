// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STREAM-FMP4 (LEDGER SR1404): what the streamed fragmented MP4 holds, measured by a counting global allocator in this
//! binary of its own (counted per thread). The export's shape: avc1 at 25 fps with an IDR every 25 (1 s fragments), 200-B
//! units; AAC 1024-frame units of 20 B pushed as each frame's end passes them; a sink that keeps nothing. Without the
//! `mfra` the peak is the SAME at 10 s, 2 h and 20 h: one fragment's units and entries and the write's 64 KiB buffer,
//! whatever the length. The `mfra` adds exactly its index: 16 B a fragment in 512-entry blocks.

use demux_core::build::{self, FragRule, MuxStream, Sink};
use demux_core::Timebase;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static CUR: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

fn add(n: usize) {
    let _ = CUR.try_with(|c| {
        c.set(c.get().wrapping_add(n as isize));
        let _ = PEAK.try_with(|p| p.set(p.get().max(c.get())));
    });
}

fn sub(n: usize) {
    let _ = CUR.try_with(|c| c.set(c.get().wrapping_sub(n as isize)));
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        add(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        add(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        sub(l.size());
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        add(n);
        sub(l.size());
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn cur() -> isize {
    CUR.with(|c| c.get())
}

/// A file that keeps nothing: its length only.
struct Null(u64);

impl Sink for Null {
    type Error = String;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), String> {
        assert_eq!(off, self.0, "every write at the end");
        self.0 += bytes.len() as u64;
        Ok(())
    }
}

/// (the peak over the heap once the tracks were declared, the file's length, the fragments).
fn peak(frames: usize, mfra: bool) -> (usize, u64, u64) {
    let tb = Timebase { num: 1, den: 25 };
    let mut st: MuxStream<Null> = MuxStream::begin_fragmented(Null(0), FragRule { mfra, ..FragRule::default() }).unwrap();
    let v = st.track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 1920, 1080, tb)).unwrap();
    let a = st.track(build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 20, 128_000)).unwrap();
    let base = cur();
    PEAK.with(|p| p.set(base));
    let mut k_a = 0usize;
    for k in 0..frames {
        st.push(v, build::coded_video_sample(tb, k % 25 == 0, vec![k as u8; 200], k as i64, k as i64)).unwrap();
        while (k_a + 1) * 1024 <= (k + 1) * 1920 {
            st.push(a, build::mp4a_sample(k_a as u64, vec![k_a as u8; 20])).unwrap();
            k_a += 1;
        }
    }
    let n = st.fragments();
    let (sink, len) = st.finish(&build::Mp4Options::default(), &build::Mp4Extras::default()).unwrap();
    assert_eq!(sink.0, len);
    let p = (PEAK.with(|p| p.get()) - base) as usize;
    (p, len, n + 1)
}

/// The mfra's closed form: `n` rows of 16 B in 512-entry blocks, plus their block pointers (24 B each, grown 4, 8, ...).
fn rows(n: usize) -> usize {
    let blocks = n.div_ceil(512);
    blocks * 512 * 16 + blocks.next_power_of_two().max(4) * 24
}

const TEN_S: usize = 250;
const TWO_H: usize = 180_000;
const TWENTY_H: usize = 1_800_000;

/// No `mfra`: the peak is the same at 10 s, 2 h and 20 h (to the byte).
#[test]
fn streamfmp4_memory_independent_of_length() {
    let p: Vec<(usize, u64, u64)> = [TEN_S, TWO_H, TWENTY_H].map(|f| peak(f, false)).to_vec();
    println!("no mfra: 10 s {:?}, 2 h {:?}, 20 h {:?}", p[0], p[1], p[2]);
    assert_eq!((p[0].2, p[1].2, p[2].2), (10, 7_200, 72_000), "1 s fragments");
    assert_eq!(p[0].0, p[1].0, "10 s and 2 h peaks");
    assert_eq!(p[1].0, p[2].0, "2 h and 20 h peaks");
    assert!(p[0].0 < 96 * 1024, "one fragment (25 x 200 B + 47 x 20 B) and the 64 KiB write buffer: {}", p[0].0);
}

/// With the `mfra` (the default): the index grows by EXACTLY its closed form from 2 h to 20 h, and at 2 h the peak is the
/// no-mfra peak plus the index, less the first cut's moov transient (the moov's box list, alive only at that cut, where
/// the no-mfra peak falls): within 1 KiB below the closed form.
#[test]
fn streamfmp4_mfra_adds_its_index_exactly() {
    let (off2, _, n2) = peak(TWO_H, false);
    let (on2, _, _) = peak(TWO_H, true);
    let (on20, _, n20) = peak(TWENTY_H, true);
    println!("mfra: 2 h {n2} fragments peak {on2} (no mfra {off2}); 20 h {n20} fragments peak {on20}; closed form 2 h {}, 20 h {}", rows(n2 as usize), rows(n20 as usize));
    assert_eq!(on20 - on2, rows(n20 as usize) - rows(n2 as usize), "the index's growth is its closed form");
    let extra = on2 - off2;
    assert!(extra <= rows(n2 as usize) && extra + 1024 >= rows(n2 as usize), "2 h: +{extra} against the closed form {}", rows(n2 as usize));
}
