//! VUGVOLGENERAL (SR1341): the general road past its budget refuses TooLarge from its estimate, before meshing. ONE test in
//! this binary: the counting global allocator is process-wide (SR1336's graded_budget.rs lesson).

mod bodies;
mod common;
use bodies::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use volmesh_core::{MeshParams, Refusal, SizeField, general_estimate, mesh_general};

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

fn peak_of<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = LIVE.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let r = f();
    (r, PEAK.load(Ordering::SeqCst) - base)
}

/// The plate minus r 5 at a far field of 0.05 against a budget of 100,000 elements: TooLarge with the estimate, its peak
/// of live heap bytes below the budget's worth of element connectivity (budget x size_of [u32; 10]); a budget the
/// estimate passes but the mesh does not refuses TooLarge from inside the meshing.
#[test]
fn past_the_budget_refuses_too_large_before_meshing() {
    let b = plate_hole();
    let field = SizeField { per_quarter_turn: Some(4), faces: vec![], grade: 1.3 };
    let budget = 100_000u64;
    let per = std::mem::size_of::<[u32; 10]>();
    let (r, peak) = peak_of(|| mesh_general(&b, &MeshParams { h: 0.05, max_elements: budget }, &field, T));
    let Err(e @ Refusal::TooLarge { elements, budget: got }) = r else { panic!("{r:?}") };
    println!("{e}; peak {peak} bytes against {} bytes", budget as usize * per);
    assert_eq!(got, budget);
    assert!(elements > budget);
    assert!(peak < budget as usize * per);
    // The estimate is a FIELD figure: protection (thin walls, near features) and the curvature rule refine past it, so it
    // is not an upper bound (measured: 5042 against 17127 here); a budget between the two refuses TooLarge from inside
    // the meshing (the arena's cap, or the element count before the T10 is built), by name.
    let params = MeshParams { h: 5.0, max_elements: 2_000_000 };
    let est = general_estimate(&b, &params, &field, T).unwrap();
    let real = mesh_general(&b, &params, &field, T).unwrap().stats.elements as u64;
    println!("estimate {est} against the real {real} T10 at h 5 (ratio {:.3})", est as f64 / real as f64);
    let mid = (est + real) / 2;
    let r = mesh_general(&b, &MeshParams { h: 5.0, max_elements: mid }, &field, T);
    let Err(e @ Refusal::TooLarge { budget: got, .. }) = r else { panic!("{r:?}") };
    println!("budget {mid} between them: {e}");
    assert_eq!(got, mid);
}
