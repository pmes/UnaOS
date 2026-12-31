//! UnaOS: std's own dlmalloc over the kernel's memory mappings, behind a lock.
#![allow(static_mut_refs)]
use unaos_abi::{self as abi, ENOSYS, PAGE, PROT_READ, PROT_WRITE};

use crate::alloc::Layout;
use crate::ptr;
use crate::sys::sync::Mutex;

static mut HEAP: dlmalloc::Dlmalloc<Maps> = dlmalloc::Dlmalloc::new_with_allocator(Maps);
/// Not `std::sync::Mutex`, which counts panics in a thread-local.
static LOCK: Mutex = Mutex::new();

struct Maps;

unsafe impl dlmalloc::Allocator for Maps {
    fn alloc(&self, size: usize) -> (*mut u8, usize, u32) {
        let r = match abi::map(size, PROT_READ | PROT_WRITE) {
            // A kernel that cannot map has the old heap. `size` is whole pages, so it stays aligned.
            ENOSYS => abi::grow_heap(size),
            r => r,
        };
        if r < 0 {
            return (ptr::null_mut(), 0, 0);
        }
        (ptr::with_exposed_provenance_mut(r as usize), size, 0)
    }

    fn remap(&self, _ptr: *mut u8, _old: usize, _new: usize, _can_move: bool) -> *mut u8 {
        ptr::null_mut()
    }

    fn free_part(&self, ptr: *mut u8, old: usize, new: usize) -> bool {
        self.free(ptr.wrapping_add(new), old - new)
    }

    fn free(&self, ptr: *mut u8, size: usize) -> bool {
        // SAFETY: dlmalloc gives back only what it had from `alloc` and no longer uses.
        unsafe { abi::unmap(ptr.addr(), size) == 0 }
    }

    fn can_release_part(&self, _flags: u32) -> bool {
        true
    }

    fn allocates_zeros(&self) -> bool {
        true
    }

    fn page_size(&self) -> usize {
        PAGE
    }
}

struct Locked;

fn lock() -> Locked {
    LOCK.lock();
    Locked
}

impl Drop for Locked {
    fn drop(&mut self) {
        // SAFETY: `lock` locked it.
        unsafe { LOCK.unlock() }
    }
}

#[inline]
pub unsafe fn alloc(layout: Layout) -> *mut u8 {
    let _lock = lock();
    // SAFETY: the lock gives us the heap alone; the rest is the caller's contract.
    unsafe { HEAP.malloc(layout.size(), layout.align()) }
}

#[inline]
pub unsafe fn alloc_zeroed(layout: Layout) -> *mut u8 {
    let _lock = lock();
    // SAFETY: as in `alloc`.
    unsafe { HEAP.calloc(layout.size(), layout.align()) }
}

#[inline]
pub unsafe fn dealloc(ptr: *mut u8, layout: Layout) {
    let _lock = lock();
    // SAFETY: as in `alloc`.
    unsafe { HEAP.free(ptr, layout.size(), layout.align()) }
}

#[inline]
pub unsafe fn realloc(ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    let _lock = lock();
    // SAFETY: as in `alloc`.
    unsafe { HEAP.realloc(ptr, layout.size(), layout.align(), new_size) }
}
