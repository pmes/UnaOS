// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERDEEP (LEDGER SR10595, the cloud's SR2051): what recurses over a page runs on a stack sized for that page.
//
// The parser holds a page to `html_core::MAX_TREE_DEPTH` (512) nested elements. layout_core hands the boxes to taffy,
// which recurses once per box: 2.7 KiB a level for blocks, 5.4 KiB for grids (x86_64, opt-level s), so 512 levels take
// 2.7 MiB. The program's own stack is 256 KiB and the kernel lets a program declare at most 1 MiB
// (`una_abi::USER_STACK_MAX`), so the cascade, the layout and the paint run on a block of the heap instead. Ring 3 may:
// a thread's stack is memory its program chose too (SYS_THREAD_SPAWN).

use alloc::alloc::{alloc, dealloc, Layout};
use html_core::{Document, NodeId};

/// Stack per level of nesting: over twice the deepest measured walk (a grid in a grid, 5.4 KiB).
const PER_LEVEL: usize = 15 * 1024;
/// Stack for what does not depend on the page's depth (the largest: a stylesheet nested to css_core's bound, 130 KiB).
const BASE: usize = 256 * 1024;
/// The block's lowest words, written before the call and read after it. The block has no guard page under it.
const FENCE: [u64; 8] = [0x5AFE_57AC_5AFE_57AC; 8];

// 512 levels and the base fit the heap's 8 MiB class.
const _: () = assert!(html_core::MAX_TREE_DEPTH * PER_LEVEL + BASE <= 8 << 20);

/// How many nodes deep `doc` is.
pub fn depth(doc: &Document) -> usize {
    let (mut at, mut depth, mut max) = (Document::ROOT, 0usize, 0);
    loop {
        if let Some(c) = doc.first_child(at) {
            (at, depth) = (c, depth + 1);
            max = max.max(depth);
            continue;
        }
        let mut up: NodeId = at;
        at = loop {
            if let Some(n) = doc.next_sibling(up) {
                break n;
            }
            match doc.parent(up) {
                Some(p) if depth > 0 => (up, depth) = (p, depth - 1),
                _ => return max,
            }
        };
    }
}

/// `f()` on a stack for a page `depth` levels deep. `None`: the heap has no room for that stack, and `f` did not run.
pub fn run<R>(depth: usize, f: impl FnOnce() -> R) -> Option<R> {
    let size = (depth.min(html_core::MAX_TREE_DEPTH) * PER_LEVEL + BASE).next_power_of_two();
    let l = Layout::from_size_align(size, 4096).ok()?;
    // SAFETY: `l` is not empty.
    let block = unsafe { alloc(l) };
    if block.is_null() {
        return None;
    }
    let mut call = (Some(f), None::<R>);
    // SAFETY: the block is `size` bytes, aligned, and nobody else's until `dealloc`; its top is 16-aligned. `enter` gets
    // the pair it is instantiated for, which outlives the call. The fence is inside the block.
    unsafe {
        (block as *mut [u64; 8]).write_volatile(FENCE);
        switch(block.add(size), entry(&call), &mut call as *mut _ as *mut u8);
        if (block as *const [u64; 8]).read_volatile() != FENCE {
            // What lies below the block was overwritten: nothing in this program can be trusted any more.
            panic!("deep: the stack was too small");
        }
        dealloc(block, l);
    }
    call.1
}

/// [`enter`] for the types of this call.
fn entry<R, F: FnOnce() -> R>(_: &(Option<F>, Option<R>)) -> extern "C" fn(*mut u8) {
    enter::<R, F>
}

extern "C" fn enter<R, F: FnOnce() -> R>(call: *mut u8) {
    // SAFETY: `run` passes a live `(Option<F>, Option<R>)` that nothing else touches during the call.
    let call = unsafe { &mut *(call as *mut (Option<F>, Option<R>)) };
    call.1 = call.0.take().map(|f| f());
}

/// Call `f(arg)` with the stack pointer at `top`, and come back to this stack.
#[cfg(target_arch = "x86_64")]
unsafe fn switch(top: *mut u8, f: extern "C" fn(*mut u8), arg: *mut u8) {
    // SAFETY: r12 is kept by the callee (System V), so it holds this stack across the call.
    unsafe {
        core::arch::asm!("xchg rsp, r12", "call r13", "mov rsp, r12",
            inout("r12") top => _, in("r13") f, in("rdi") arg, clobber_abi("C"));
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn switch(top: *mut u8, f: extern "C" fn(*mut u8), arg: *mut u8) {
    // SAFETY: x20 is kept by the callee (AAPCS64), so it holds this stack across the call.
    unsafe {
        core::arch::asm!("mov x9, sp", "mov sp, x20", "mov x20, x9", "blr x21", "mov sp, x20",
            inout("x20") top => _, in("x21") f, in("x0") arg, clobber_abi("C"));
    }
}
