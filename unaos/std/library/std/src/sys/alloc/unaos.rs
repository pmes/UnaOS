// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! UnaOS: std's own dlmalloc over `SYS_SBRK`. The heap is one piece that grows upward; dlmalloc
//! joins each new piece to the last. No lock: this target has one thread, and std's `thread_local`
//! relies on the same fact.
#![allow(static_mut_refs)]

use unaos_abi::SYS_SBRK;

use crate::alloc::Layout;
use crate::ptr;
use crate::sys::pal::call;

const PAGE: usize = 4096;

static mut HEAP: dlmalloc::Dlmalloc<Sbrk> = dlmalloc::Dlmalloc::new_with_allocator(Sbrk);

struct Sbrk;

fn sbrk(delta: i64) -> Option<usize> {
    // SAFETY: no pointers; growing the break touches no memory the program already has.
    let r = unsafe { call(SYS_SBRK, delta as u64, 0, 0, 0) };
    (r >= 0).then_some(r as usize)
}

unsafe impl dlmalloc::Allocator for Sbrk {
    fn alloc(&self, size: usize) -> (*mut u8, usize, u32) {
        const NONE: (*mut u8, usize, u32) = (ptr::null_mut(), 0, 0);
        let Some(brk) = sbrk(0) else { return NONE };
        // The break starts on a page; this keeps it on one if anything else ever moves it.
        let pad = brk.wrapping_neg() % PAGE;
        let Some(size) = size.checked_next_multiple_of(PAGE) else { return NONE };
        let Some(grow) = size.checked_add(pad).and_then(|g| i64::try_from(g).ok()) else {
            return NONE;
        };
        match sbrk(grow) {
            Some(old) => ((old + pad) as *mut u8, size, 0),
            None => NONE,
        }
    }

    fn remap(&self, _ptr: *mut u8, _old: usize, _new: usize, _can_move: bool) -> *mut u8 {
        ptr::null_mut()
    }

    fn free_part(&self, _ptr: *mut u8, _old: usize, _new: usize) -> bool {
        false
    }

    fn free(&self, _ptr: *mut u8, _size: usize) -> bool {
        false
    }

    fn can_release_part(&self, _flags: u32) -> bool {
        false
    }

    fn allocates_zeros(&self) -> bool {
        true // SYS_SBRK maps zeroed pages, and this heap never gives one back
    }

    fn page_size(&self) -> usize {
        PAGE
    }
}

#[inline]
pub unsafe fn alloc(layout: Layout) -> *mut u8 {
    // SAFETY: one thread, so the heap is never entered twice; the rest is the caller's contract.
    unsafe { HEAP.malloc(layout.size(), layout.align()) }
}

#[inline]
pub unsafe fn alloc_zeroed(layout: Layout) -> *mut u8 {
    // SAFETY: as in `alloc`.
    unsafe { HEAP.calloc(layout.size(), layout.align()) }
}

#[inline]
pub unsafe fn dealloc(ptr: *mut u8, layout: Layout) {
    // SAFETY: as in `alloc`.
    unsafe { HEAP.free(ptr, layout.size(), layout.align()) }
}

#[inline]
pub unsafe fn realloc(ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    // SAFETY: as in `alloc`.
    unsafe { HEAP.realloc(ptr, layout.size(), layout.align(), new_size) }
}
