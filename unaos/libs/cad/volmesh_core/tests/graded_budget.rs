//! VUGVOLGRADED (SR1336): a size field past max_elements refuses TooLarge before allocating. ONE test in this binary,
//! on purpose: the counting global allocator below is process-wide, so any other test running on another thread would
//! add its allocations to the peak (the seat's verification found exactly that when this test shared a binary).

mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use volmesh_core::{MeshParams, Refusal, SizeField, mesh_sweep_sized};

fn sized(n: Option<u32>, grade: f64) -> SizeField {
    SizeField { per_quarter_turn: n, faces: vec![], grade }
}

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

/// A field past max_elements refuses TooLarge naming the count it needs, from the estimate, with a peak of live heap
/// bytes below the budget's worth of element connectivity (budget x size_of [u32; 10]), as SR1329's budget.rs does.
#[test]
fn a_field_past_the_budget_refuses_too_large_before_allocating() {
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    let budget = 100_000u64;
    let per = std::mem::size_of::<[u32; 10]>();
    let (r, peak) = peak_of(|| mesh_sweep_sized(&s, &MeshParams { h: 10.0, max_elements: budget }, &sized(Some(4096), 1.3), T));
    let Err(Refusal::TooLarge { elements, budget: b }) = r else { panic!("{r:?}") };
    println!("per_quarter_turn 4096: needs {elements} elements against {b}; peak {peak} bytes against {} bytes", budget as usize * per);
    assert_eq!(b, budget);
    assert!(elements > budget);
    assert!(peak < budget as usize * per);
    println!("{}", Refusal::TooLarge { elements, budget: b });
}

