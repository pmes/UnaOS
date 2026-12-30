// SPDX-License-Identifier: LGPL-3.0-or-later
//! JPEG-DCT-SCALE (LEDGER SR1490): before and after, time and peak memory (a counting allocator, its own binary) of
//! the card's picture of a JPEG: the full road (the full decode, then the box) against the JPEG road (decode_scaled).
//! The 6000x4000 photo is the bench's (THUMB_PHOTO); the old-cap (8192 x 4096 = 1 << 25 pixels) and 100-megapixel
//! files are written here. Ignored by default: run in release with --ignored --nocapture.

mod common;
#[path = "../../pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use jpeg_synth::*;
use thumb_core::{Caps, Kind, ReadAt, Thumb, make, scale};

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

fn measure<T>(f: impl FnOnce() -> T) -> (T, std::time::Duration, usize) {
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = Instant::now();
    let r = f();
    (r, t.elapsed(), PEAK.load(Relaxed) - base)
}

fn says(t: &Thumb) -> String {
    match t {
        Thumb::Still { pic, .. } => format!("{}x{} picture", pic.w, pic.h),
        o => format!("{o:?}"),
    }
}

#[test]
#[ignore]
fn amberthumbs_jpeg_before_and_after() {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    if let Some(p) = std::env::var_os("THUMB_PHOTO") {
        let p = std::path::PathBuf::from(p);
        files.push((p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()));
    }
    files.push(("old-cap-8192x4096-photo".into(), write(&Spec::new(8192, 4096, S420, photo))));
    files.push(("100mpx-12000x8334-dc".into(), write(&Spec { dc_only: true, ..Spec::new(12000, 8334, S420, gradient) })));
    let caps = Caps::HOST;
    for (name, bytes) in files {
        let len = bytes.len();
        // Before: the full road, as thumb_core made a JPEG's picture until SR1490 (the pixel cap on the file's size).
        let (before, tb, pb) = measure(|| match pixel_core::decode_first_frame_within(&bytes, &pixel_core::Budget::for_host()) {
            Ok(img) if (img.width as u64) * (img.height as u64) <= caps.max_pixels => {
                scale::into_box(img.width, img.height, &img.rgba, caps.box_w, caps.box_h).map(|pic| Thumb::Still { pic, length_ns: None }).unwrap_or(Thumb::Nothing(thumb_core::Why::Unreadable))
            }
            _ => Thumb::Nothing(thumb_core::Why::TooLarge),
        });
        let src: Arc<dyn ReadAt> = Arc::new(bytes);
        let (after, ta, pa) = measure(|| make(Kind::Picture, src.clone(), &caps, &Arc::new(AtomicBool::new(false)), &mut common::TestHost::new()));
        println!("BEFORE-AFTER {name} ({len} B): before {} in {tb:?}, peak {pb} B; after {} in {ta:?}, peak {pa} B", says(&before), says(&after));
        assert!(matches!(after, Thumb::Still { .. }), "{name}");
        assert!(pa as u64 <= caps.jpeg_peak(), "{name}: peak {pa} over the stated {}", caps.jpeg_peak());
    }
}
