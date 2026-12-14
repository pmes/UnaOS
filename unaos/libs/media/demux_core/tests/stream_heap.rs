// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUX-STREAM-TABLE (LEDGER SR1396 / SR1397): what `build::Mp4Stream` holds, measured by a counting global allocator in
//! this binary of its own (counted per thread, so the tests do not see each other). The shape is the export's: avc1 at
//! 25 fps with an IDR every 25, AAC-LC 1024-frame units at 48 kHz pushed as each video frame's end passes them (1.875 a
//! frame), payloads of 1 to 3 bytes (the file's bytes are the sink's, not the index's), into a sink that keeps nothing.

use demux_core::build::{self, Mp4Extras, Mp4Options, Mp4Stream, Sink};
use demux_core::Timebase;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    // Signed: a thread may free what another allocated (the harness's buffers), so its own count can dip below 0.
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
        add(n); // the old and the new block both live across a moving realloc: count the overlap
        sub(l.size());
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn cur() -> isize {
    CUR.with(|c| c.get())
}

/// Restart the peak at the current heap.
fn mark() {
    PEAK.with(|p| p.set(cur()));
}

fn peak() -> isize {
    PEAK.with(|p| p.get())
}

/// A file that keeps nothing: its length only.
struct Null(u64);

impl Sink for Null {
    type Error = std::convert::Infallible;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), Self::Error> {
        self.0 = self.0.max(off + bytes.len() as u64);
        Ok(())
    }
}

/// One measure of the shape: `v` video frames (B pictures when `b`) and the AAC units due by their end.
#[derive(Debug, Clone, Copy)]
struct Heap {
    /// Samples pushed.
    n: usize,
    video: usize,
    audio: usize,
    /// Held after the pushes, over the heap once the tracks were declared.
    held: usize,
    /// The peak while pushing, over the same.
    push_peak: usize,
    /// The peak during `finish`, over the same.
    finish_peak: usize,
    /// The file's length.
    len: u64,
}

fn measure(v: usize, b: bool) -> Heap {
    let tb = Timebase { num: 1, den: 25 };
    let mut st = Mp4Stream::begin(Null(0)).unwrap();
    let vi = st.track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28, 0xff, 0xe1], 1920, 1080, tb));
    let ai = st.track(build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 3, 128_000));
    let base = cur();
    mark();
    let mut a = 0usize;
    for k in 0..v {
        let pts = if !b || k % 25 == 0 { k } else if k % 2 == 1 { k + 1 } else { k - 1 };
        st.push(vi, build::coded_video_sample(tb, k % 25 == 0, vec![k as u8; 1 + k % 3], k as i64, pts as i64)).unwrap();
        while (a + 1) * 1024 <= (k + 1) * 1920 {
            st.push(ai, build::mp4a_sample(a as u64, vec![a as u8; 1 + a % 3])).unwrap();
            a += 1;
        }
    }
    let held = (cur() - base) as usize;
    let push_peak = (peak() - base) as usize;
    mark();
    let (sink, len) = st.finish(&Mp4Options::default(), &Mp4Extras::default()).unwrap();
    let finish_peak = (peak() - base) as usize;
    assert_eq!(sink.0, len);
    Heap { n: v + a, video: v, audio: a, held, push_peak, finish_peak, len }
}

/// Video frames for about `n` samples in all (1 + 1.875 per frame).
fn frames(n: usize) -> usize {
    n * 8 / 23
}

/// The 2-hour shape: 180,000 frames, 337,500 AAC units.
const TWO_HOURS: usize = 180_000;

/// DEMUX-STREAM-TABLE (SR1396): `finish` writes the moov straight to the sink. What it adds over the heap the pushes left is
/// the sample tables (about 8 B a sample) and the 64 KiB buffer, never a moov in memory and its copies (at c14639468:
/// 42 B a sample over the held entries; 69.1 MB at finish for 2 hours).
#[test]
fn demuxstreamtable_finish_writes_no_moov_in_memory() {
    for v in [frames(100_000), frames(1_000_000), TWO_HOURS] {
        let h = measure(v, false);
        println!("{h:?}");
        assert!(h.len > h.n as u64 && h.video + h.audio == h.n && h.push_peak >= h.held);
        let extra = h.finish_peak.saturating_sub(h.held);
        assert!(extra <= 9 * h.n + 256 * 1024, "finish adds {} B over {} held for {} samples ({:.1} B/sample)", extra, h.held, h.n, extra as f64 / h.n as f64);
    }
}
