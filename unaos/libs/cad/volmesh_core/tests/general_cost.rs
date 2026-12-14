//! VUGVOLGENERAL (SR1341): wall time and peak heap bytes of the general road per fixture. ONE test in this binary: the
//! counting allocator is process-wide. Printed only (wall time depends on the machine); the one bound asserted is the
//! seat's: no fixture's mesh takes past 120 s.

mod bodies;
mod common;
use bodies::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use volmesh_core::{MeshParams, SizeField, mesh_general};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let now = LIVE.fetch_add(l.size(), Ordering::SeqCst) + l.size();
            PEAK.fetch_max(now, Ordering::SeqCst);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        LIVE.fetch_sub(l.size(), Ordering::SeqCst);
    }
}

#[global_allocator]
static A: Counting = Counting;

#[test]
fn wall_time_and_peak_bytes_per_fixture() {
    let q4 = SizeField { per_quarter_turn: Some(4), faces: vec![], grade: 1.3 };
    let cases: Vec<(&str, brep_core::Brep, f64, SizeField)> = vec![
        ("(a) bar", bar(), 5.0, SizeField::new()),
        ("(b) plate minus r5", plate_hole(), 5.0, q4.clone()),
        ("(b) Kirsch quarter t5", kirsch_quarter(5.0), 10.0, q4.clone()),
        ("(c) L bracket", bracket(), 5.0, SizeField::new()),
        ("(d) boss", boss(), 5.0, q4.clone()),
        ("(e) fillet", filleted(), 5.0, q4.clone()),
        ("(f) round pocket", round_pocket(), 5.0, q4.clone()),
        ("(f) square pocket", square_pocket(), 5.0, SizeField::new()),
        ("(h) thin wall", thin(), 5.0, SizeField::new()),
    ];
    println!("| fixture | T10 | ms | peak bytes |");
    for (name, b, h, f) in cases {
        let base = LIVE.load(Ordering::SeqCst);
        PEAK.store(base, Ordering::SeqCst);
        let t = Instant::now();
        let g = mesh_general(&b, &MeshParams { h, max_elements: 2_000_000 }, &f, T).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let peak = PEAK.load(Ordering::SeqCst) - base;
        println!("| {name} | {} | {ms:.0} | {peak} |", g.stats.elements);
        assert!(ms < 120_000.0, "{name}: {ms} ms");
    }
}
