// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERLOAD (LEDGER SR10730): the program's worker threads (what they do is parts.rs), in the shape of STRIA.ELF's one
// (user-stria/src/sys.rs `Thread`, src/ahead.rs `Lock`), which no crate holds for both: a stack out of the heap of the program's own
// size, the entry that makes the call on x86, the join that gives the kernel's row back. Here there are up to [`WORKERS`], each with a
// slot, and which thread runs is told by whose stack it is on.

use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use crate::sys::sleep_ms;

/// Threads at one time: one for each socket (sockets.rs), one of them kept for the tab on view (parts.rs `BACK`).
/// aarch64's kernel has 8 for all programs together.
pub const WORKERS: usize = crate::sockets::SOCKETS;

// ---- the program's end ----------------------------------------------------------------------------------------------

/// The status the program ended with (-1: it runs). The kernel ends one task a call and frees the program with its last one, so the
/// others read it here.
static ENDED: AtomicI64 = AtomicI64::new(-1);

pub fn ended() -> bool {
    ENDED.load(Ordering::Acquire) >= 0
}

/// `sys::exit`'s first step: every other thread leaves at its next wait. A worker does not return from it: the window's thread ends the
/// program ([`leave_if_ended`]).
pub fn ending(code: u64) {
    ENDED.store(code as i64, Ordering::Release);
    #[cfg(target_os = "none")]
    if me().is_some() {
        leave();
    }
}

/// The window's thread leaves when a worker ended the program (its panic).
pub fn leave_if_ended() {
    let code = ENDED.load(Ordering::Acquire);
    if code >= 0 {
        crate::sys::exit(code as u64);
    }
}

// ---- a lock ---------------------------------------------------------------------------------------------------------

/// What the window's thread and the workers share. Held for a few memory accesses, never across a wait or a decode, except where a
/// worker alone takes it ([`crate::parts`]'s decode).
pub struct Lock<T> {
    held: AtomicBool,
    v: UnsafeCell<T>,
}

// SAFETY: `held` lets one thread at a time at `v`, and what is inside may be another thread's in turn.
unsafe impl<T: Send> Sync for Lock<T> {}

pub struct Held<'a, T>(&'a Lock<T>);

impl<T> Lock<T> {
    pub const fn new(v: T) -> Self {
        Lock { held: AtomicBool::new(false), v: UnsafeCell::new(v) }
    }
    pub fn lock(&self) -> Held<'_, T> {
        let mut spins = 0;
        while self.held.swap(true, Ordering::Acquire) {
            spins += 1;
            if spins < 64 {
                core::hint::spin_loop();
            } else {
                leave_if_ended(); // the holder may have panicked
                sleep_ms(1);
            }
        }
        Held(self)
    }
    /// [`Lock::lock`], given up after `n` waits of a millisecond: for a program's last steps, when the holder may have panicked.
    pub fn lock_for(&self, n: u64) -> Option<Held<'_, T>> {
        for _ in 0..n {
            if !self.held.swap(true, Ordering::Acquire) {
                return Some(Held(self));
            }
            sleep_ms(1);
            #[cfg(test)]
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        None
    }
}

impl<T> Deref for Held<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: `held` is ours until the drop.
        unsafe { &*self.0.v.get() }
    }
}
impl<T> DerefMut for Held<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as above.
        unsafe { &mut *self.0.v.get() }
    }
}
impl<T> Drop for Held<'_, T> {
    fn drop(&mut self) {
        self.0.held.store(false, Ordering::Release);
    }
}

// ---- a thread -------------------------------------------------------------------------------------------------------

#[cfg(target_os = "none")]
mod ring3 {
    use super::WORKERS;
    use crate::sys::sys;
    use alloc::vec::Vec;
    use core::sync::atomic::{AtomicUsize, Ordering};

    /// A worker's stack: the program's own size (`-z stack-size`, unaos/arroyo), out of the heap.
    const STACK: usize = 256 << 10;
    /// What an unused part of a stack holds. The kernel offers a program no page it may not touch, so there is no guard: how deep a stack was
    /// used is read off this when the thread is joined, and one used to its last [`EDGE`] bytes ends the program, because what lies
    /// below it in the heap may be written over (SR10738; QUEUE RING3STACKGUARD).
    const FILL: u64 = 0x5AFE_57AC_5AFE_57AC;
    const EDGE: usize = 256;
    static DEEPEST: AtomicUsize = AtomicUsize::new(0);

    /// Each slot's stack (its lowest address), 0 without a thread.
    static LOW: [AtomicUsize; WORKERS] = [const { AtomicUsize::new(0) }; WORKERS];

    /// The slot of the running thread; `None` is the window's.
    pub fn me() -> Option<usize> {
        let here = 0u8;
        let at = &here as *const u8 as usize;
        LOW.iter().position(|l| {
            let low = l.load(Ordering::Acquire);
            low != 0 && at.wrapping_sub(low) < STACK
        })
    }

    pub fn leave() -> ! {
        sys(una_abi::SYS_THREAD_EXIT, 0, 0, 0, 0);
        loop {
            core::hint::spin_loop();
        }
    }

    extern "C" fn body(slot: usize) -> ! {
        crate::parts::work(slot);
        leave()
    }

    // The kernel enters a thread with the stack pointer on a 16-byte line; the x86 C ABI has a function begin 8 below one: the entry
    // makes the call itself. Entry: rdi = the slot.
    #[cfg(target_arch = "x86_64")]
    core::arch::global_asm!(
        ".pushsection .text.aether_thread_entry,\"ax\",@progbits",
        ".globl aether_thread_entry",
        "aether_thread_entry:",
        "and rsp, -16",
        "xor ebp, ebp",
        "call {body}",
        "ud2",
        ".popsection",
        body = sym body,
    );
    #[cfg(target_arch = "x86_64")]
    extern "C" {
        fn aether_thread_entry();
    }

    /// Dropped = joined: its body has ended, or was told to.
    pub struct Thread {
        h: i64,
        slot: usize,
        stack: Vec<u8>,
    }

    impl Thread {
        /// `None`: no room for the stack, or the kernel has no thread to give (said on the wire).
        pub fn spawn(slot: usize) -> Option<Thread> {
            let mut stack: Vec<u8> = Vec::new();
            stack.try_reserve_exact(STACK).ok()?;
            let low = stack.as_ptr() as usize;
            #[cfg(target_arch = "x86_64")]
            let entry = aether_thread_entry as *const () as u64;
            #[cfg(not(target_arch = "x86_64"))]
            let entry = body as *const () as u64;
            // SAFETY: the block is `STACK` bytes and nobody's yet; heap blocks are aligned to their size, up to a page.
            unsafe { core::slice::from_raw_parts_mut(low as *mut u64, STACK / 8) }.fill(FILL);
            LOW[slot].store(low, Ordering::Release);
            // place 1: another core, or this one when no other runs.
            let h = sys(una_abi::SYS_THREAD_SPAWN, entry, ((low + STACK) & !15) as u64, slot as u64, 1);
            if h < 0 {
                LOW[slot].store(0, Ordering::Release);
                crate::Line::new(b":: AETHER: thread refused code=").dec(h).put(b" ::").wire();
                return None;
            }
            Some(Thread { h, slot, stack })
        }
        /// How much of the stack the ended thread used: `:: AETHER: worker stack used=<n> of=<n> ::` for each new depth.
        fn measure(&self) {
            // SAFETY: the thread has ended; the block is ours and was filled whole.
            let words = unsafe { core::slice::from_raw_parts(self.stack.as_ptr() as *const u64, STACK / 8) };
            let used = STACK - 8 * words.iter().take_while(|w| **w == FILL).count();
            if used > DEEPEST.fetch_max(used, Ordering::Relaxed) {
                crate::Line::new(b":: AETHER: worker stack used=").dec(used as i64).put(b" of=").dec(STACK as i64).put(b" ::").wire();
            }
            if used > STACK - EDGE {
                crate::Line::new(b":: AETHER: worker stack -> FAIL reason=overflow ::").wire();
                crate::sys::exit(4);
            }
        }
    }

    impl Drop for Thread {
        fn drop(&mut self) {
            sys(una_abi::SYS_THREAD_JOIN, self.h as u64, 0, 0, 0);
            LOW[self.slot].store(0, Ordering::Release);
            self.measure();
        }
    }
}
#[cfg(target_os = "none")]
pub use ring3::{leave, me, Thread};

/// The host's test of the program has the host's threads.
#[cfg(not(target_os = "none"))]
mod host {
    extern crate std;
    use core::cell::Cell;
    use core::sync::atomic::{AtomicBool, Ordering};
    std::thread_local!(static SLOT: Cell<Option<usize>> = const { Cell::new(None) });
    /// No thread is to be had.
    pub static NONE_LEFT: AtomicBool = AtomicBool::new(false);

    pub fn me() -> Option<usize> {
        SLOT.with(Cell::get)
    }
    pub struct Thread(Option<std::thread::JoinHandle<()>>);
    impl Thread {
        pub fn spawn(slot: usize) -> Option<Thread> {
            if NONE_LEFT.load(Ordering::Relaxed) {
                return None;
            }
            std::thread::Builder::new()
                .spawn(move || {
                    SLOT.with(|s| s.set(Some(slot)));
                    crate::parts::work(slot);
                })
                .ok()
                .map(|h| Thread(Some(h)))
        }
    }
    impl Drop for Thread {
        fn drop(&mut self) {
            if let Some(h) = self.0.take() {
                let _ = h.join();
            }
        }
    }
}
#[cfg(not(target_os = "none"))]
pub use host::*;
