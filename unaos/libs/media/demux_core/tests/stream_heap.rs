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

/// The table's closed form: a list of `len` entries of `size` B in blocks of `per` holds whole blocks plus its block
/// pointers (a `Vec<Vec<T>>` of 24-B entries, grown 4, 8, 16, ...).
fn list(len: usize, per: usize, size: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let blocks = len.div_ceil(per);
    blocks * per * size + blocks.next_power_of_two().max(4) * 24
}

/// What the stream's tables hold for the shape: per track the sizes and chunk deltas (8,192-entry blocks of u32), the
/// duration and composition runs (512-entry blocks of 8 B), and the keyframe indices past the first non-keyframe.
fn closed_form(h: &Heap, b: bool) -> usize {
    let (v, a) = (h.video, h.audio);
    let video = 2 * list(v, 8192, 4) + list(1, 512, 8) + list(if b { v } else { 1 }, 512, 8) + list(v.div_ceil(25) - 1, 8192, 4);
    let audio = 2 * list(a, 8192, 4) + 2 * list(1, 512, 8);
    video + audio
}

/// DEMUX-STREAM-TABLE (SR1397): the heap the pushes hold is EXACTLY the closed form at N = 1,000, 100,000 and 1,000,000
/// samples (8 B a sample, 8.16 for video with its IDR list, plus whole blocks), it grows by 8.0 B a sample (within 0.1),
/// and the push peak is the final heap within one block (no doubling: no entry is ever copied).
#[test]
fn demuxstreamtable_held_is_the_closed_form() {
    let hs: Vec<Heap> = [1_000, 100_000, 1_000_000].map(|n| measure(frames(n), false)).to_vec();
    for h in hs.iter().rev() {
        println!("{h:?} closed form {} ({:.3} B/sample)", closed_form(h, false), h.held as f64 / h.n as f64);
        // Within one block of the smallest list (4 KiB): what is ever in flight is one sample's bytes and a block-pointer
        // list's realloc (measured: at most 99 B).
        assert!(h.push_peak - h.held <= 4096, "push peak {} over the final {} at {} samples", h.push_peak, h.held, h.n);
        assert_eq!(h.held, closed_form(h, false), "held at {} samples", h.n);
    }
    let slope = (hs[2].held - hs[1].held) as f64 / (hs[2].n - hs[1].n) as f64;
    println!("slope {slope:.4} B/sample");
    assert!((slope - 8.0).abs() < 0.1, "slope {slope}");
}

/// DEMUX-STREAM-TABLE (SR1396 / SR1397): `finish` writes the moov straight to the sink: it adds the 64 KiB buffer and a few
/// small boxes over what the pushes held, never a moov in memory (at c14639468: 42 B a sample more; 69.1 MB for 2 hours).
#[test]
fn demuxstreamtable_finish_writes_no_moov_in_memory() {
    for v in [frames(1_000), frames(100_000), frames(1_000_000), TWO_HOURS] {
        let h = measure(v, false);
        println!("{h:?}");
        assert!(h.len > h.n as u64 && h.video + h.audio == h.n && h.push_peak >= h.held);
        let extra = h.finish_peak - h.held;
        assert!(extra <= 64 * 1024 + 4096, "finish adds {} B over {} held for {} samples", extra, h.held, h.n);
    }
}

/// DEMUX-STREAM-TABLE (SR1397): the 2-hour shape (180,000 frames, 337,500 AAC units): held, push peak and finish peak, and
/// with B pictures (a composition run per frame). Before (c14639468): 47.2 / 59.8 / 69.1 MB, 70.5 MB with B pictures.
#[test]
fn demuxstreamtable_two_hours() {
    let h = measure(TWO_HOURS, false);
    let hb = measure(TWO_HOURS, true);
    println!("2 h: {h:?}\n2 h, B pictures: {hb:?}");
    assert_eq!((h.n, h.video, h.audio), (517_500, 180_000, 337_500));
    assert_eq!(h.held, closed_form(&h, false));
    assert_eq!(hb.held, closed_form(&hb, true));
    assert!(h.finish_peak < 4_500_000, "2 h finish peak {}", h.finish_peak);
    assert!(hb.finish_peak < 6_000_000, "2 h finish peak with B pictures {}", hb.finish_peak);
}
