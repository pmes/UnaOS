// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAHOME C3 (LEDGER SR10270; DESIGN-CUT0-CUT1.md R2.5, R3.5, R4.2, R5.1, R5.2): THE one budget rule both opens use —
// a film (`Session::open`) and an edit (`edl::Player::open`). An open names its parts; each single allocation costs its
// heap class (`class`, heap.rs `class_of`), estimates are counted raw; the sum is refused BY NAME (`over-room`, or the
// film's `frame-over-heap`) when it is over `room()`, before any decoder exists.
//
// ROOM = capacity less the bytes the heap hands out NOW (`HEAP.usage().0`: a freed block is reusable, so the break's
// high-water mark is not the figure). Capacity:
//   x86     — the ELF window: window top (`USER_XWIN_VA_X86 + USER_WINDOW_BYTES - USER_STACK_MAX - 4096`) less the break
//             at `_start`. An UPPER BOUND, not the room the kernel will grant: x86's `sys_sbrk` TERMINATES the caller
//             past its APPFAULT ceiling (half the free kernel heap at launch, kernel arch/x86_64/memory.rs `xwin_ceil_arm`,
//             the check in `sys_sbrk`), which ring 3 cannot read; only past the window itself does it answer -ENOMEM.
//             A grow the ceiling refuses ends the program with the kernel's `[task] oom` line, not Stria's.
//   aarch64 — the same window figure, capped by AARCH64_INTERIM_ROOM, which `heap::Sbrk::grow` ENFORCES (R4.2).
//
// The out-of-memory note (OOM_NEED / OOM_USED) is set by `heap::Sbrk::grow` when it refuses or the kernel refuses; the
// panic handler names it (`:: STRIA: oom need= used= [cap=] ::`). It is cleared by every graceful refusal (sys.rs) and by
// the heap's next successful take, so only an allocation failure with no allocation after it is named oom.

use core::sync::atomic::{AtomicUsize, Ordering};

/// STRIAHOME: the most heap Stria lets itself take on aarch64, INTERIM. aarch64 has no per-program ceiling:
/// SYS_SBRK maps every page at once from the 48 MiB kernel heap (allocator.rs:42; arch/aarch64/xwin.rs:377-418),
/// which also holds the image's frames and every other program's, and a kernel heap run dry panics the kernel
/// (handle_alloc_error, main.rs:2330), not this program. 16 MiB is a third of that heap: the fixture's estimate
/// (~8 MiB, DESIGN-CUT0-CUT1.md R3.4) with room for the self-test's reference data. It goes when the kernel answers
/// the room itself: the seat's KERNEL finding AARCH64-SBRK-CEILING and SYS_MEM_ROOM (79, the kernel memory job).
#[cfg(target_arch = "aarch64")]
pub(crate) const AARCH64_INTERIM_ROOM: usize = 16 << 20;

/// STRIAHOME R5.1(d): the side allowance every admission adds, an ESTIMATE (not measured until the self-test's
/// `live_kib=` / `edl_heap_peak_kib=` print it): the demuxer's order tables copied per run (demux_core `Demuxer::share`),
/// the audio decoder's state (Vorbis setup and codebooks; at most two audio runs open) and the sinc's tables, the
/// `run_pcm` / `sound` chunk buffers and the live leg's sound ring. An under-estimate ends in the named oom.
pub const SIDE: usize = 1 << 20;

/// STRIAHOME (DEMUX-READ-SPANS SR1425): one cursor over a file read at an offset: demux_core's read-ahead, one window
/// (`at::READ_AHEAD`) for each of a film's two tracks. The file itself is not held, so it is no part of an admission.
pub const CURSOR: usize = 2 * demux_core::at::READ_AHEAD;

static BRK0: AtomicUsize = AtomicUsize::new(0);
/// The out-of-memory note: the request and the use when the last grow was refused (0 = none).
pub static OOM_NEED: AtomicUsize = AtomicUsize::new(0);
pub static OOM_USED: AtomicUsize = AtomicUsize::new(0);

/// The break before any allocation: `_start`'s FIRST statement.
pub fn init() {
    BRK0.store(crate::sys::sys(una_abi::SYS_SBRK, 0, 0, 0, 0).max(0) as usize, Ordering::Relaxed);
}

pub fn brk0() -> usize {
    BRK0.load(Ordering::Relaxed)
}

pub fn note_oom(need: usize, used: usize) {
    OOM_NEED.store(need, Ordering::Relaxed);
    OOM_USED.store(used, Ordering::Relaxed);
}

/// A refusal handled by its caller (an `Err` returned, not an oom end).
pub fn clear_oom() {
    OOM_NEED.store(0, Ordering::Relaxed);
}

/// The heap's class rounding (heap.rs `class_of`): a single allocation of `n` bytes costs this.
/// Saturates at `usize::MAX` (review B1: an admission sum never wraps; a saturated figure is over any room).
pub fn class(n: usize) -> usize {
    n.max(16).checked_next_power_of_two().unwrap_or(usize::MAX)
}

/// Admission arithmetic that never wraps: `None` on overflow (the caller refuses by name).
pub fn mul(a: usize, b: usize) -> Option<usize> {
    a.checked_mul(b)
}
pub fn add(a: usize, b: usize) -> Option<usize> {
    a.checked_add(b)
}
/// `class` as an admission figure: `None` when the class itself overflows.
pub fn class_checked(n: usize) -> Option<usize> {
    n.max(16).checked_next_power_of_two()
}

#[cfg(target_arch = "x86_64")]
fn window_base() -> usize {
    una_abi::USER_XWIN_VA_X86 as usize
}
#[cfg(target_arch = "aarch64")]
fn window_base() -> usize {
    una_abi::USER_XWIN_VA_ARM as usize // the link base (user-stria.ld: 0x7840200000)
}

/// The window's top for the heap: the window less the largest stack a program may declare and the guard page.
fn window_top() -> usize {
    window_base() + una_abi::USER_WINDOW_BYTES as usize - una_abi::USER_STACK_MAX as usize - 4096
}

/// Window top less `brk0`: fixed for the program's life.
fn window_capacity() -> usize {
    window_top().saturating_sub(brk0())
}

#[cfg(target_arch = "aarch64")]
fn capacity() -> usize {
    AARCH64_INTERIM_ROOM.min(window_capacity())
}
/// x86: an UPPER BOUND (the APPFAULT ceiling under it is not readable from ring 3; see the file head).
#[cfg(not(target_arch = "aarch64"))]
fn capacity() -> usize {
    window_capacity()
}

/// What a new open may still take: the capacity less the bytes handed out NOW (freed blocks are reusable).
pub fn room() -> usize {
    let live = crate::HEAP.usage().0;
    let room = capacity().saturating_sub(live);
    // STRIAHOME review condition 2: aarch64's cap is enforced on the BREAK's growth (`heap::Sbrk::grow`), and freed
    // blocks of other classes and abandoned region tails count against the break but not against `live`: the room
    // there is the lesser of the two figures.
    #[cfg(target_arch = "aarch64")]
    let room = {
        let brk = crate::sys::sys(una_abi::SYS_SBRK, 0, 0, 0, 0);
        let grown = if brk < 0 { usize::MAX } else { (brk as usize).saturating_sub(brk0()) };
        room.min(AARCH64_INTERIM_ROOM.saturating_sub(grown))
    };
    room
}

/// THE rule: `cost` against `room` (the program's `room()`, or a caller's override). `Err((need, room))` refuses.
pub fn admit(cost: usize, room: usize) -> Result<(), (usize, usize)> {
    if cost > room { Err((cost, room)) } else { Ok(()) }
}
