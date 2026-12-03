//! VUGVOLMESH (SR1329), MEASURE condition (c): a refused mesh allocated less than its budget's worth.
//!
//! A counting global allocator (this test binary only) records the peak of live heap bytes during each call. The
//! bound measured: a TooLarge refusal's peak is below `budget x size_of::<[u32; 10]>()`, the bytes the refused
//! elements' connectivity alone would take. From the estimate the refusal comes before any per-element allocation;
//! during the refinement the triangle arena is grown by hand and capped at 2 x (budget / (3 x layers)) + 8 x the
//! boundary nodes + 64 triangles.

mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use volmesh_core::{MeshParams, Refusal, mesh_sweep};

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

/// The peak of live bytes above the level at entry, while `f` runs.
fn peak_of<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = LIVE.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let r = f();
    (r, PEAK.load(Ordering::SeqCst) - base)
}

#[test]
fn a_refused_mesh_allocates_less_than_its_budget() {
    let per = std::mem::size_of::<[u32; 10]>();
    // 1. From the estimate: the bar at h 1e-4 against a budget of 1e6 elements.
    let b = bar();
    let budget = 1_000_000u64;
    let (r, peak) = peak_of(|| mesh_sweep(&extrude_z(&b, 100.0), &MeshParams { h: 1e-4, max_elements: budget }, T));
    assert!(matches!(r, Err(Refusal::TooLarge { .. })), "{r:?}");
    println!("estimate refusal: peak {peak} bytes against budget {budget} x {per} = {} bytes", budget as usize * per);
    assert!(peak < budget as usize * per);
    // 2. During the refinement: the quarter plate (extruded 12 at h 6, two layers) with the budget set to its own
    // estimate, which the Ruppert mesh outgrows.
    let p = quarter_plate();
    let s = extrude_z(&p, 12.0);
    let Err(Refusal::TooLarge { elements: est, .. }) = mesh_sweep(&s, &MeshParams { h: 6.0, max_elements: 1 }, T) else {
        panic!("no estimate")
    };
    let (r, peak) = peak_of(|| mesh_sweep(&s, &MeshParams { h: 6.0, max_elements: est }, T));
    let Err(Refusal::TooLarge { elements, budget }) = r else { panic!("{r:?}") };
    println!(
        "refinement refusal: estimate {est}, reached {elements} > {budget}; peak {peak} bytes against {} bytes ({:.2} bytes per budgeted element)",
        budget as usize * per,
        peak as f64 / budget as f64
    );
    assert!(elements > budget && budget == est);
    assert!(peak < budget as usize * per);
    // And with room it meshes.
    assert!(mesh_sweep(&s, &MeshParams { h: 6.0, max_elements: 10 * est }, T).is_ok());
}
