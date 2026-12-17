// SPDX-License-Identifier: GPL-3.0-or-later
//! TABLE-DEFAULT (LEDGER SR1509): what an open of the 2-hour progressive film holds, and how long it takes, through each
//! of Stria's doors, under demux_core's DEFAULT `OpenOptions` (whatever `paged_table` is): the Player
//! (`Opened::from_source` + `Player::open_opened`), the editor (`Sources::add_at`: the door `add_file`, tools/nle and the
//! face reach) and export (it renders the editor's `Sources`, opened by that same door: its open is the editor's). The
//! film is demux_core's testkit generator (DEMUX-READ-TABLE's method: 517,500 samples, the payload a function of the
//! offset, never materialised). Figures are printed for the evidence; a paged default is pinned by bounds.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::time::Instant;

use demux_core::OpenOptions;
use demux_core::testkit::film;
use gneiss_pal::dsp::avsync::ManualTime;

struct Count;
static LIVE: AtomicI64 = AtomicI64::new(0);
static PEAK: AtomicI64 = AtomicI64::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = LIVE.fetch_add(l.size() as i64, Relaxed) + l.size() as i64;
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as i64, Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Count = Count;

/// (held after the open, peak above the start during it, ms) of `open`, the opened value kept alive while measured.
fn measure<T>(open: impl FnOnce() -> T) -> (i64, i64, u128, T) {
    let base = LIVE.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t0 = Instant::now();
    let v = open();
    let ms = t0.elapsed().as_millis();
    (LIVE.load(Relaxed) - base, PEAK.load(Relaxed) - base, ms, v)
}

#[test]
fn table_default_held_and_open_time_by_door() {
    let paged = OpenOptions::default().paged_table;
    let mut rows = Vec::new();
    for b in [false, true] {
        // the Player
        let f = film(b);
        let (held, peak, ms, p) = measure(|| {
            let o = stria::media_open::Opened::from_source(f.clone()).expect("opens");
            stria::media::Player::open_opened(o, Arc::new(ManualTime::new()), None, 50).expect("plays")
        });
        let (calls, bytes) = f.at();
        drop(p);
        rows.push(("player", b, held, peak, ms, calls, bytes));
        // the editor (and export, which renders the editor's Sources opened by this door)
        let f = film(b);
        let tl = timeline_core::Timeline::new(25);
        let (held, peak, ms, s) = measure(|| {
            let mut s = stria::nle::Sources::new(&tl);
            s.add_at(timeline_core::SourceId(0), f.clone()).expect("adds");
            s
        });
        let (calls, bytes) = f.at();
        drop(s);
        rows.push(("editor/export", b, held, peak, ms, calls, bytes));
    }
    for (door, b, held, peak, ms, calls, bytes) in &rows {
        println!("TABLEDEFAULT paged_default={paged} door={door} b_pictures={b} held={held} peak={peak} open_ms={ms} calls={calls} read={bytes}");
    }
    if paged {
        // a paged default: no door holds the 29 MB table (28,981,310 B whole, SR1477); the Player keeps its picture list
        // (8 B a picture, 1.44 MB for 180,000) beside a table of about 0.1 MB
        for (door, b, held, ..) in &rows {
            let cap = if *door == "player" { 4 << 20 } else { 1 << 20 };
            assert!(*held < cap, "{door} b={b}: held {held} B, over {cap}");
        }
    }
}
