// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAHOME C3 (LEDGER SR10270; DESIGN-CUT0-CUT1.md R2.5, R3.5, R4.2, R5.1, R5.2): THE one budget rule both opens use —
// a film (`Session::open`) and an edit (`edl::Player::open`). An open names its parts; each single allocation costs its
// heap class (`class`, vein_ring3 heap.rs `class_upto`), estimates are counted raw; the sum is refused BY NAME (`over-room`, or the
// film's `frame-over-heap`) when it is over `room()`, before any decoder exists.
//
// ROOM = what the heap holds and has not handed out (`HEAP.spare()`) plus what the kernel says SYS_SBRK may still take
// (`SYS_MEM_ROOM(MEM_ROOM_HEAP)`, MEMROOM SR10268: the lesser of the window's rest and what all programs together may
// take, on both arches). STRIACUT: that answer replaces the x86 window arithmetic (an upper bound the kernel's own
// ceiling undercut) and aarch64's 16 MiB interim cap. An allocation the heap cannot serve ends the program with
// EXIT_OOM, named by the panic handler (`:: STRIA: oom used= what= ::`).

use core::sync::atomic::{AtomicUsize, Ordering};

/// STRIAHOME R5.1(d): the side allowance every admission adds, an ESTIMATE (not measured until the self-test's
/// `live_kib=` / `edl_heap_peak_kib=` print it): the audio decoder's state (Vorbis setup and codebooks; at most two audio runs open) and the sinc's tables, the
/// `run_pcm` / `sound` chunk buffers and the live leg's sound ring. An under-estimate ends in the named oom.
pub const SIDE: usize = 1 << 20;

/// STRIAHOME (DEMUX-READ-SPANS SR1425): one cursor over a file read at an offset: demux_core's read-ahead, one window
/// (`at::READ_AHEAD`) for each of a film's two tracks. The file itself is not held, so it is no part of an admission.
pub const CURSOR: usize = 2 * demux_core::at::READ_AHEAD;

/// STRIACUT (SR10301): the editor's share of an edit's admission: the face's font (DejaVu Sans, a 1 MiB class) and its glyph
/// cache, the tracks' canvas and the copies its painters pass on (2 MiB), the clips' first pictures and the waveforms
/// (face/scan.rs `THUMB_BYTES`, `PEAK_BYTES`). An ESTIMATE, as SIDE is.
pub const FACE: usize = 5 << 20;

static BRK0: AtomicUsize = AtomicUsize::new(0);

/// The break before any allocation: `_start`'s FIRST statement.
pub fn init() {
    BRK0.store(crate::sys::sys(una_abi::SYS_SBRK, 0, 0, 0, 0).max(0) as usize, Ordering::Relaxed);
}

pub fn brk0() -> usize {
    BRK0.load(Ordering::Relaxed)
}

/// The heap's class rounding (vein_ring3 heap.rs `class_upto`): a single allocation of `n` bytes costs this.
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

/// What a new open may still take: the heap's own spare and the kernel's answer. A kernel without SYS_MEM_ROOM answers
/// a negative errno: only the spare is counted then.
pub fn room() -> usize {
    let kernel = crate::sys::sys(una_abi::SYS_MEM_ROOM, una_abi::MEM_ROOM_HEAP, 0, 0, 0).max(0) as usize;
    crate::HEAP.spare().saturating_add(kernel)
}

/// CODECSIZE (SR10634, SR10635): the largest single allocation a picture decoder may make now: the room, less the sound's and
/// the buffers' share, by heap class. Every decoder open asks it at each allocation (the cores' `budget::Live`), so the
/// program's room is ONE budget they draw from and, by freeing, give back to: whichever asks for more than is left is told
/// so, and shows the stand-in or holds its last picture. The admission goes by the size the CONTAINER states; this holds
/// the stream's own.
pub fn free() -> usize {
    let n = room().saturating_sub(SIDE);
    if n == 0 { 0 } else { 1 << n.ilog2() }
}

/// THE rule: `cost` against `room` (the program's `room()`, or a caller's override). `Err((need, room))` refuses.
pub fn admit(cost: usize, room: usize) -> Result<(), (usize, usize)> {
    if cost > room { Err((cost, room)) } else { Ok(()) }
}
