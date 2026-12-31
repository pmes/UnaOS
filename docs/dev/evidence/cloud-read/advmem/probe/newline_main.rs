extern crate alloc; use alloc::string::String; use linked_list_allocator::Heap; use std::alloc::{GlobalAlloc, Layout, System}; use std::sync::atomic::{AtomicBool, Ordering::*};
/// The kernel's heap: 256 MiB, first fit (allocator.rs:40, :65). Used only by the thread of the experiment once ON.
struct K; static ON: AtomicBool = AtomicBool::new(false); static mut HEAP: Heap = Heap::empty(); static mut LO: usize = 0; const SIZE: usize = 256 << 20;
#[allow(static_mut_refs)] unsafe impl GlobalAlloc for K { unsafe fn alloc(&self, l: Layout) -> *mut u8 { unsafe { if ON.load(Relaxed) { HEAP.allocate_first_fit(l).map_or(core::ptr::null_mut(), |p| p.as_ptr()) } else { System.alloc(l) } } }
  unsafe fn dealloc(&self, p: *mut u8, l: Layout) { unsafe { if LO != 0 && (p as usize) >= LO && (p as usize) < LO + SIZE { HEAP.deallocate(core::ptr::NonNull::new_unchecked(p), l) } else { System.dealloc(p, l) } } } }
#[global_allocator] static A: K = K;
mod fd { pub static mut NEXT: Vec<u8> = Vec::new(); #[allow(static_mut_refs)] pub fn out_take() -> Vec<u8> { unsafe { core::mem::take(&mut NEXT) } } }
fn drain_out(pend: &mut String, out: &mut dyn FnMut(&str), flush: bool) {
    let b = fd::out_take();
    if !b.is_empty() {
        pend.push_str(&String::from_utf8_lossy(&b));
    }
    while let Some(i) = pend.find('\n') {
        let line: String = String::from(pend[..i].trim_end_matches('\r'));
        out(&line);
        pend.drain(..=i);
    }
    if flush && !pend.is_empty() {
        let l = core::mem::take(pend);
        out(&l);
    }
}
#[allow(static_mut_refs)] fn main() { let byte: u8 = std::env::args().nth(1).unwrap().parse().unwrap(); let used: usize = std::env::args().nth(2).unwrap().parse().unwrap();
  unsafe { let m = System.alloc(Layout::from_size_align(SIZE, 4096).unwrap()); LO = m as usize; HEAP.init(m, SIZE); } eprintln!("byte {byte:#x}, no newline; heap 256 MiB, {used} MiB in use by the rest of the kernel");
  ON.store(true, Relaxed); let _rest: Vec<u8> = Vec::with_capacity(used << 20); let mut pend = String::new(); let mut wrote = 0usize; let mut said = 0;
  loop { unsafe { fd::NEXT = vec![byte; 4096]; } drain_out(&mut pend, &mut |_| (), false); wrote += 4096; if pend.capacity() != said { said = pend.capacity(); ON.store(false, Relaxed); eprintln!("  written {} KB, kernel String holds {} KB, capacity {} KB", wrote >> 10, pend.len() >> 10, said >> 10); ON.store(true, Relaxed); } } }
