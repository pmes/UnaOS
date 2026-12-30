// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The ring-3 heap (VEINTLS, SR36): tls_core is `no_std` + `alloc` (records, the handshake transcript, the
//! parsed trust store), so a program that links the TLS transport needs a `#[global_allocator]` that FREES —
//! a TLS stream allocates per record for as long as an answer streams, and BIG.ELF's bump allocator would
//! walk off the 4 MiB ELF window inside one long reply.
//!
//! Shape: power-of-two size classes (16 B .. 32 MiB: VUGF2 S2, the largest class that can fit the 64 MiB ELF window
//! at all, which also holds the image and the stack), one intrusive free list per class, carved from a bump
//! region that grows through [`Grow`] (SYS_SBRK in ring 3, a static arena in the host test). Freed blocks
//! go back to their class and are reused; memory is never handed back to the kernel (a program's peak is
//! its footprint, which is the honest budget for a 4 MiB window). O(1) alloc and free; `realloc` keeps the
//! block when the new size fits its class (a `Vec` doubling inside one class costs no copy). A block of
//! class 2^k is aligned to min(2^k, 4096), so any layout with align <= 4096 is served; larger alignments
//! are refused (null). One spin flag serialises callers (a ring-3 program may run a second thread).

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, Ordering};

const MIN_SHIFT: u32 = 4;
/// VUGF2 S2: half the ELF window (`USER_WINDOW_BYTES` 2^26 -> 2^25), the top class of every heap; whether a request fits at
/// run time is the grow's answer (`take` returns null when SYS_SBRK refuses), so the limit is min(what is wanted, what the
/// window holds). MEMROOM (SBRKCEIL §S5, R8): Stria's and Aether's private copies of this heap moved here.
const MAX_SHIFT: u32 = (una_abi::USER_WINDOW_BYTES as u64).ilog2() - 1;
const _: () = assert!(MAX_SHIFT == 25);
/// The largest top class any program may ask [`SizeClassHeap::sbrk_top`] for (32 MiB, Stria).
pub const TOP_SHIFT: u32 = MAX_SHIFT;
const CLASSES: usize = (TOP_SHIFT - MIN_SHIFT + 1) as usize;

/// MEMROOM (CONDITIONS-R3 5): set when this heap's `alloc` returns null, cleared by the next non-null `alloc` — so a
/// panic that follows an allocation failure ends the program with `EXIT_OOM`, and a HANDLED failure (a `try_reserve`
/// that fell back) followed by any later allocation does not.
static ALLOC_FAILED: AtomicBool = AtomicBool::new(false);

/// The `SYS_EXIT` status a panic handler uses: `una_abi::EXIT_OOM` when the last allocation failed, else `default`.
pub fn exit_status(default: u64) -> u64 {
    if ALLOC_FAILED.load(Ordering::Acquire) { una_abi::EXIT_OOM } else { default }
}
const MAX_ALIGN: usize = 4096;
/// The least the region grows by (fewer SYS_SBRK calls).
const GROW_MIN: usize = 64 * 1024;

/// Where fresh memory comes from: `grow(n)` returns the start of `n` new bytes, or null.
pub trait Grow {
    fn grow(&self, bytes: usize) -> *mut u8;
}

/// SYS_SBRK: the kernel extends the program's heap inside its ELF window.
pub struct Sbrk;

impl Grow for Sbrk {
    fn grow(&self, bytes: usize) -> *mut u8 {
        let r = crate::sys::sys(una_abi::SYS_SBRK, bytes as u64, 0, 0, 0);
        if r < 0 { null_mut() } else { r as usize as *mut u8 }
    }
}

struct Inner {
    free: [*mut u8; CLASSES],
    top: usize,
    end: usize,
    /// Bytes currently handed out (by class size), and the peak — for the program's wire line.
    live: usize,
    peak: usize,
    /// Bytes sitting in the free lists (by class size) — with the bump tail, what the heap can hand out without SYS_SBRK.
    listed: usize,
    /// The reserve ([`SizeClassHeap::reserve`]): what is left of it, `[kept, kept_end)`.
    kept: usize,
    kept_end: usize,
}

/// The largest block the reserve serves.
const KEPT_MAX: usize = 256 * 1024;

pub struct SizeClassHeap<G: Grow> {
    lock: AtomicBool,
    max_shift: u32,
    inner: UnsafeCell<Inner>,
    grow: G,
}

// SAFETY: every access to `inner` happens under `lock`.
unsafe impl<G: Grow + Sync> Sync for SizeClassHeap<G> {}

/// The ring-3 heap: `#[global_allocator] static HEAP: vein_ring3::heap::Heap = vein_ring3::heap::Heap::sbrk();`
pub type Heap = SizeClassHeap<Sbrk>;

impl SizeClassHeap<Sbrk> {
    pub const fn sbrk() -> Self {
        Self::new(Sbrk)
    }
    /// The same heap with a larger top class (`shift` <= [`TOP_SHIFT`]): Stria's 32 MiB.
    pub const fn sbrk_top(shift: u32) -> Self {
        let mut h = Self::new(Sbrk);
        h.max_shift = if shift > TOP_SHIFT { TOP_SHIFT } else { shift };
        h
    }
}

#[cfg(test)]
fn class_of(l: &Layout) -> Option<usize> {
    class_upto(l, MAX_SHIFT)
}

fn class_upto(l: &Layout, max_shift: u32) -> Option<usize> {
    if l.align() > MAX_ALIGN {
        return None;
    }
    let need = l.size().max(l.align()).max(1 << MIN_SHIFT);
    let size = need.checked_next_power_of_two()?;
    let shift = size.trailing_zeros();
    if shift > max_shift {
        return None;
    }
    Some((shift - MIN_SHIFT) as usize)
}

const fn class_size(c: usize) -> usize {
    1 << (c as u32 + MIN_SHIFT)
}

impl<G: Grow> SizeClassHeap<G> {
    pub const fn new(grow: G) -> Self {
        SizeClassHeap { lock: AtomicBool::new(false), max_shift: MAX_SHIFT, inner: UnsafeCell::new(Inner { free: [null_mut(); CLASSES], top: 0, end: 0, live: 0, peak: 0, listed: 0, kept: 0, kept_end: 0 }), grow }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Inner, &G) -> R) -> R {
        let mut spins = 0u32;
        while self.lock.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            // AETHERLOAD (LEDGER SR10739): whoever holds it may be waiting for this core, or be asking the kernel for memory.
            spins += 1;
            if spins < 256 {
                core::hint::spin_loop();
            } else {
                crate::sys::sleep_ms(1);
            }
        }
        // SAFETY: the flag gives exclusive access.
        let r = f(unsafe { &mut *self.inner.get() }, &self.grow);
        self.lock.store(false, Ordering::Release);
        r
    }

    /// (live bytes, peak bytes) by class size.
    pub fn usage(&self) -> (usize, usize) {
        self.with(|i, _| (i.live, i.peak))
    }

    /// MEMROOM (SBRKCEIL R8): bytes the heap holds and has not handed out — the free lists plus the bump tail. A
    /// class block serves only its own class, so this is an upper bound on one allocation's success, not a promise.
    pub fn spare(&self) -> usize {
        self.with(|i, _| i.listed + (i.end - i.top))
    }

    /// MEMROOM (SBRKCEIL R8): grow the region by up to `bytes` now (a program's working set at start), halving the ask
    /// on a refusal down to `GROW_MIN`; the bytes gotten (0 = refused). Memory not contiguous with the old region
    /// starts a fresh one, as `take` does: the old bump tail `[top, end)` is then dropped — never handed out, never
    /// listed, and no longer counted by [`spare`](Self::spare). It is at most one grow's worth (third review 7).
    /// SYS_SBRK returns the old break, so a grow follows the last one unless something else in the program moved the
    /// break in between; at start, before the first grow, the tail is empty and nothing is dropped.
    pub fn try_grow(&self, bytes: usize) -> usize {
        self.with(|i, g| {
            let mut want = bytes.max(GROW_MIN);
            loop {
                let p = g.grow(want) as usize;
                if p != 0 {
                    if p != i.end {
                        i.top = p;
                    }
                    i.end = p + want;
                    return want;
                }
                if want <= GROW_MIN {
                    return 0;
                }
                want = (want / 2).max(GROW_MIN);
            }
        })
    }

    /// SR10636: `bytes` set aside for the program's small allocations (256 KiB at most each), handed out only when nothing
    /// else is left: a program whose large allocations are fallible is not ended by the next small one after they took the
    /// rest. A block of it goes, once freed, to its class like any other. For a program's start; the bytes gotten, or 0.
    pub fn reserve(&self, bytes: usize) -> usize {
        self.with(|i, g| {
            let p = g.grow(bytes) as usize;
            if p == 0 {
                return 0;
            }
            (i.kept, i.kept_end) = (p, p + bytes);
            bytes
        })
    }

    /// What is left of the reserve; [`spare`](Self::spare) does not count it.
    pub fn reserved(&self) -> usize {
        self.with(|i, _| i.kept_end - i.kept)
    }

    fn take(i: &mut Inner, g: &G, c: usize) -> *mut u8 {
        let p = Self::take_common(i, g, c);
        if !p.is_null() || class_size(c) > KEPT_MAX {
            return p;
        }
        let align = class_size(c).min(MAX_ALIGN);
        let start = (i.kept + align - 1) & !(align - 1);
        if start + class_size(c) > i.kept_end {
            return null_mut();
        }
        i.kept = start + class_size(c);
        start as *mut u8
    }

    fn take_common(i: &mut Inner, g: &G, c: usize) -> *mut u8 {
        let head = i.free[c];
        if !head.is_null() {
            // SAFETY: a free block's first word is the next pointer we stored in `put`.
            i.free[c] = unsafe { *(head as *mut *mut u8) };
            i.listed -= class_size(c);
            return head;
        }
        let size = class_size(c);
        let align = size.min(MAX_ALIGN);
        let mut start = (i.top + align - 1) & !(align - 1);
        if i.end == 0 || start + size > i.end {
            let want = (size + align).max(GROW_MIN);
            let p = g.grow(want) as usize;
            if p == 0 {
                return null_mut();
            }
            if p != i.end {
                // Not contiguous with the old region: start a fresh one (the old tail is abandoned).
                i.top = p;
            }
            i.end = p + want;
            start = (i.top + align - 1) & !(align - 1);
            if start + size > i.end {
                return null_mut();
            }
        }
        i.top = start + size;
        start as *mut u8
    }

    fn put(i: &mut Inner, c: usize, p: *mut u8) {
        // SAFETY: the block is at least 16 bytes and pointer-aligned (class >= 16, aligned >= 16).
        unsafe { *(p as *mut *mut u8) = i.free[c] };
        i.free[c] = p;
        i.listed += class_size(c);
    }
}

unsafe impl<G: Grow> GlobalAlloc for SizeClassHeap<G> {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let Some(c) = class_upto(&l, self.max_shift) else {
            ALLOC_FAILED.store(true, Ordering::Release);
            return null_mut();
        };
        self.with(|i, g| {
            let p = Self::take(i, g, c);
            ALLOC_FAILED.store(p.is_null(), Ordering::Release);
            if !p.is_null() {
                i.live += class_size(c);
                i.peak = i.peak.max(i.live);
            }
            p
        })
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let Some(c) = class_upto(&l, self.max_shift) else { return };
        self.with(|i, _| {
            i.live -= class_size(c);
            Self::put(i, c, p)
        })
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, new_size: usize) -> *mut u8 {
        let Some(old) = class_upto(&l, self.max_shift) else { return null_mut() };
        let Ok(nl) = Layout::from_size_align(new_size, l.align()) else { return null_mut() };
        let Some(new) = class_upto(&nl, self.max_shift) else {
            ALLOC_FAILED.store(true, Ordering::Release);
            return null_mut();
        };
        if new == old {
            return p;
        }
        // SAFETY: the GlobalAlloc contract — `p` is live with layout `l`.
        let q = unsafe { self.alloc(nl) };
        if !q.is_null() {
            unsafe {
                core::ptr::copy_nonoverlapping(p, q, l.size().min(new_size));
                self.dealloc(p, l);
            }
        }
        q
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use core::cell::Cell;

    /// A fixed arena as the "kernel": hands out consecutive pieces, refuses past its end.
    struct Arena {
        base: usize,
        len: usize,
        used: Cell<usize>,
        calls: Cell<usize>,
    }
    unsafe impl Sync for Arena {}
    impl Grow for Arena {
        fn grow(&self, bytes: usize) -> *mut u8 {
            self.calls.set(self.calls.get() + 1);
            if self.used.get() + bytes > self.len {
                return null_mut();
            }
            let p = self.base + self.used.get();
            self.used.set(self.used.get() + bytes);
            p as *mut u8
        }
    }

    fn arena(len: usize) -> SizeClassHeap<Arena> {
        let mem = std::vec![0u8; len + 4096].leak();
        let base = (mem.as_ptr() as usize + 4095) & !4095;
        SizeClassHeap::new(Arena { base, len, used: Cell::new(0), calls: Cell::new(0) })
    }

    #[test]
    fn classes_align_and_reuse() {
        let h = arena(1 << 20);
        unsafe {
            for (size, align) in [(1, 1), (16, 8), (17, 8), (100, 16), (4096, 4096), (5000, 8), (70_000, 64)] {
                let l = Layout::from_size_align(size, align).unwrap();
                let p = h.alloc(l);
                assert!(!p.is_null());
                assert_eq!(p as usize % align, 0);
                assert_eq!(p as usize % class_size(class_of(&l).unwrap()).min(MAX_ALIGN), 0);
                p.write_bytes(0xA5, size);
                h.dealloc(p, l);
                // The freed block is the next one handed out for the same class.
                assert_eq!(h.alloc(l), p);
                h.dealloc(p, l);
            }
            assert_eq!(h.usage().0, 0);
            assert!(h.alloc(Layout::from_size_align(8, 8192).unwrap()).is_null(), "align > 4096 refused");
        }
    }

    #[test]
    fn a_tls_shaped_stream_stays_bounded() {
        // A long answer: per record a 16 KiB plaintext Vec and a 17 KiB record Vec, freed in turn. A bump
        // allocator would need ~100 MB for 3000 records; this heap must stay at its first peak.
        let h = arena(1 << 20);
        unsafe {
            let (a, b) = (Layout::from_size_align(16_384, 1).unwrap(), Layout::from_size_align(16_384 + 256, 1).unwrap());
            for _ in 0..3000 {
                let p = h.alloc(a);
                let q = h.alloc(b);
                assert!(!p.is_null() && !q.is_null());
                h.dealloc(p, a);
                h.dealloc(q, b);
            }
            let (live, peak) = h.usage();
            assert_eq!(live, 0);
            assert_eq!(peak, 16_384 + 32_768);
            assert!(h.grow.used.get() <= 2 * GROW_MIN + 32_768, "used {}", h.grow.used.get());
        }
    }

    #[test]
    fn realloc_in_class_keeps_the_block_and_copies_across() {
        let h = arena(1 << 20);
        unsafe {
            let l = Layout::from_size_align(40, 8).unwrap();
            let p = h.alloc(l);
            for i in 0..40 {
                *p.add(i) = i as u8;
            }
            assert_eq!(h.realloc(p, l, 64), p, "40 -> 64 stays in the 64 B class");
            let l64 = Layout::from_size_align(64, 8).unwrap();
            let q = h.realloc(p, l64, 1000);
            assert_ne!(q, p);
            for i in 0..40 {
                assert_eq!(*q.add(i), i as u8);
            }
            h.dealloc(q, Layout::from_size_align(1000, 8).unwrap());
            assert_eq!(h.usage().0, 0);
        }
    }

    #[test]
    fn a_16_mib_layout_is_served_and_past_the_largest_class_is_null() {
        // VUGF2 S2: a single 16 MiB block (the 2^24 class, null before S2 at MAX_SHIFT 23) from a 17 MiB arena.
        let h = arena((16 << 20) + (1 << 20));
        unsafe {
            let l = Layout::from_size_align(16 << 20, 8).unwrap();
            let p = h.alloc(l);
            assert!(!p.is_null());
            p.write_bytes(0x5A, 16 << 20);
            assert_eq!(h.usage().0, 16 << 20);
            h.dealloc(p, l);
            assert!(class_of(&Layout::from_size_align(32 << 20, 8).unwrap()).is_some(), "2^25 is the largest class");
            assert!(class_of(&Layout::from_size_align((32 << 20) + 1, 8).unwrap()).is_none(), "past 2^25 is refused");
            assert!(h.alloc(Layout::from_size_align(32 << 20, 8).unwrap()).is_null(), "the arena refuses the grow: null");
        }
    }

    #[test]
    fn try_grow_and_spare_count_what_is_not_handed_out() {
        let h = arena(1 << 20);
        assert_eq!(h.spare(), 0);
        assert_eq!(h.try_grow(256 * 1024), 256 * 1024);
        assert_eq!(h.spare(), 256 * 1024);
        unsafe {
            let l = Layout::from_size_align(1000, 8).unwrap();
            let p = h.alloc(l);
            assert!(!p.is_null());
            assert_eq!(h.spare(), 256 * 1024 - 1024, "served from the grown tail, no SYS_SBRK");
            assert_eq!(h.grow.calls.get(), 1);
            h.dealloc(p, l);
            assert_eq!(h.spare(), 256 * 1024, "the freed block is listed");
        }
        // Past the arena: the ask halves down to what is left.
        assert_eq!(h.try_grow(1 << 20), 512 * 1024);
        assert_eq!(h.try_grow(1 << 20), 256 * 1024);
        assert_eq!(h.try_grow(1 << 20), 0);
    }

    /// MEMROOM (SBRKCEIL R8, third review 1): Holocron's request gate admits a request when `spare + room >=
    /// REQ_WORST`. Replay the handlers' allocations, all live at once and in their order, on a heap that has exactly
    /// `REQ_WORST` bytes (at least `GROW_MIN`): every one must be served.
    #[cfg(feature = "tls")]
    #[test]
    fn holocron_request_worst_fits() {
        use crate::holocron::{FILE_CAP, REQ_WORST};
        use holocron_core::frame::FRAME_MAX;
        // The heap never grows by less than GROW_MIN, so that is the least a gate's figure can mean.
        let have = REQ_WORST.max(GROW_MIN);
        let h = arena(have);
        assert_eq!(h.try_grow(have), have);
        let path_req = una_abi::PATH_IO_HDR_LEN + una_abi::PATH_IO_PATH_MAX;
        let steps: [(&str, usize); 7] = [
            ("request-body", FRAME_MAX),
            ("read-buf", una_abi::PATH_IO_MAX),
            ("path-req", path_req),
            ("out", FILE_CAP),
            ("copy", FILE_CAP),
            ("reply-body", FRAME_MAX),
            ("reply-frame", FRAME_MAX),
        ];
        unsafe {
            for (what, n) in steps {
                let p = h.alloc(Layout::from_size_align(n, 1).unwrap());
                assert!(!p.is_null(), "{what} ({n} B) refused in a heap of {have} B (REQ_WORST = {REQ_WORST})");
            }
        }
        assert_eq!(h.grow.calls.get(), 1, "served from the working set, no further SYS_SBRK");
    }

    /// SR10636: large blocks take all there is, one of them is freed (it serves its own class alone), and small ones are
    /// still served, from the reserve; a large one never is.
    #[test]
    fn the_reserve_serves_small_blocks_when_nothing_else_is_left() {
        let h = arena(5 << 20);
        assert_eq!(h.reserve(1 << 20), 1 << 20);
        let (big, small) = (Layout::from_size_align(1 << 20, 8).unwrap(), Layout::from_size_align(5_000, 8).unwrap());
        unsafe {
            let first = h.alloc(big);
            while !h.alloc(big).is_null() {}
            h.dealloc(first, big);
            let mut p = null_mut();
            while h.reserved() == 1 << 20 {
                p = h.alloc(small); // the tail between the large blocks, and the arena's last pieces
                assert!(!p.is_null());
            }
            assert!(h.spare() < (1 << 20) + 8_192 && h.grow.len - h.grow.used.get() < GROW_MIN, "not touched while there was anything else");
            assert_eq!(h.reserved(), (1 << 20) - 8_192);
            assert!(h.alloc(Layout::from_size_align(KEPT_MAX + 1, 8).unwrap()).is_null());
            h.dealloc(p, small);
            assert_eq!(h.alloc(small), p, "it is its class's now");
            while h.reserved() > 0 {
                assert!(!h.alloc(small).is_null());
            }
            assert!(h.alloc(small).is_null());
        }
    }

    #[test]
    fn exhaustion_is_null_not_a_crash() {
        let h = arena(GROW_MIN * 2);
        unsafe {
            let l = Layout::from_size_align(GROW_MIN, 8).unwrap();
            assert!(!h.alloc(l).is_null());
            assert!(h.alloc(Layout::from_size_align(GROW_MIN * 4, 8).unwrap()).is_null());
        }
    }
}

/// MEMROOM (SBRKCEIL R8): `SYS_MEM_ROOM(MEM_ROOM_HEAP)` — the bytes this program's SYS_SBRK may still take now (rounded
/// down to 1 MiB by the kernel); 0 when refused.
#[cfg(not(test))]
pub fn room() -> usize {
    let r = crate::sys::sys(una_abi::SYS_MEM_ROOM, una_abi::MEM_ROOM_HEAP, 0, 0, 0);
    if r < 0 { 0 } else { r as usize }
}
