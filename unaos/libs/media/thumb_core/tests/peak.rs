// SPDX-License-Identifier: LGPL-3.0-or-later
//! AMBERTHUMBS (LEDGER SR1483), C4: the memory one thumbnail holds at its worst is measured (a counting allocator, its
//! own test binary) and stays under the bound the face's caps state (`Caps::peak_bytes`).

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

use common::*;
use thumb_core::{Caps, Kind, ReadAt, Thumb, make};

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

#[test]
fn amberthumbs_peak_memory_under_the_stated_bound() {
    // A picture AT the face's caps: its pixels are the pixel cap and its file the file cap.
    let (w, h) = (2400u32, 1800u32);
    let file = png(w, h);
    let caps = Caps { max_pixels: w as u64 * h as u64, max_file: file.len() as u64, ..Caps::HOST };
    let src: Arc<dyn ReadAt> = Arc::new(file);
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = make(Kind::Picture, src, &caps, &Arc::new(AtomicBool::new(false)), &mut TestHost::new());
    assert!(matches!(t, Thumb::Still { .. }));
    let peak = PEAK.load(Relaxed) - base;
    println!("MEASURE peak {w}x{h} picture: {peak} B held at once; stated picture bound {} B", caps.picture_peak());
    assert!(peak as u64 <= caps.picture_peak(), "{peak} > {}", caps.picture_peak());
    // The film at the host caps.
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = make(Kind::Film, film_7gb(), &Caps::HOST, &Arc::new(AtomicBool::new(false)), &mut TestHost::new());
    assert!(matches!(t, Thumb::Still { .. }));
    let peak = PEAK.load(Relaxed) - base;
    // The film's bound at a pixel cap of its own frame (640 x 480 here), so the measure is not lost under the host's.
    let fc = Caps { max_pixels: 640 * 480, ..Caps::HOST };
    println!("MEASURE peak 7 GB film poster: {peak} B held at once; stated film bound at its frame {} B", fc.film_peak());
    assert!(peak as u64 <= fc.film_peak());
}
