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
// ceiling undercut) and aarch64's 16 MiB interim cap. An infallible allocation the heap cannot serve ends the program with
// EXIT_OOM, named by the panic handler (`:: STRIA: oom used= what= ::`).

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use budget_core::{Account, Budget, Live};

/// STRIAHOME R5.1(d): the side allowance every admission adds, an ESTIMATE (not measured until the self-test's
/// `live_kib=` / `edl_heap_peak_kib=` print it): the audio decoder's state (Vorbis setup and codebooks; at most two audio runs open) and the sinc's tables, the
/// `run_pcm` / `sound` chunk buffers and the live leg's sound ring. An under-estimate ends in the named oom.
/// The heap keeps it as its reserve.
pub const SIDE: usize = 1 << 20;

/// STRIAHOME (DEMUX-READ-SPANS SR1425): one cursor over a file read at an offset: demux_core's read-ahead, one window
/// (`at::READ_AHEAD`) for each of a film's two tracks. The file itself is not held, so it is no part of an admission.
pub const CURSOR: usize = 2 * demux_core::at::READ_AHEAD;

/// STRIACUT (SR10301): the editor's share of an edit's admission: the face's font (DejaVu Sans, a 1 MiB class) and its glyph
/// cache, the tracks' canvas and the copies its painters pass on (2 MiB), the clips' first pictures and the waveforms
/// (face/scan.rs `THUMB_BYTES`, `PEAK_BYTES`). An ESTIMATE, as SIDE is.
pub const FACE: usize = 5 << 20;

static BRK0: AtomicUsize = AtomicUsize::new(0);

/// The break before any allocation, and the heap's reserve (SIDE): `_start`'s FIRST statement.
pub fn init() {
    BRK0.store(crate::sys::sys(una_abi::SYS_SBRK, 0, 0, 0, 0).max(0) as usize, Ordering::Relaxed);
    crate::HEAP.reserve(SIDE);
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

/// What a new open may still take: the heap's own spare, its reserve and the kernel's answer. A kernel without SYS_MEM_ROOM
/// answers a negative errno: only the heap's own is counted then.
pub fn room() -> usize {
    let kernel = crate::sys::sys(una_abi::SYS_MEM_ROOM, una_abi::MEM_ROOM_HEAP, 0, 0, 0).max(0) as usize;
    crate::HEAP.spare().saturating_add(crate::HEAP.reserved()).saturating_add(kernel)
}

/// CODECSIZE (SR10636): the one account every picture decoder, and every picture kept from one, draws the bytes it holds from
/// and gives them back to. The admission goes by the size the CONTAINER states; this holds the stream's own. Filled at each
/// decoder's open with the room of that moment, less SIDE.
pub static ROOM: Account = Account::new();

/// The second check, asked at each allocation: the largest single one the heap may serve now, by heap class. SIDE is not in
/// it: that is the heap's reserve ([`init`]), which only small blocks are served from, so what the decoders take never ends
/// the program at its next small allocation.
fn free() -> usize {
    let n = room().saturating_sub(SIDE);
    if n == 0 { 0 } else { 1 << n.ilog2() }
}

/// Nobody waits any more for the packet being decoded: a seek, or the film's end. Every decoder's meter asks it.
static CANCEL: AtomicBool = AtomicBool::new(false);

pub fn cancel(on: bool) {
    CANCEL.store(on, Ordering::Release);
}

/// What a picture decoder opened now may make and hold. Its work is set for each packet (media.rs `VDec`).
pub fn decoder() -> Budget {
    ROOM.refill(room().saturating_sub(SIDE) as u64);
    let live = Live { free, keep: 0, account: Some(&ROOM) };
    Budget::new(1 << 26, una_abi::USER_WINDOW_BYTES as u64, 0).with_live(live).with_stop(|| CANCEL.load(Ordering::Acquire))
}

/// Bytes of a picture kept, drawn on [`ROOM`] while this lives.
pub struct Held(u64);

impl Held {
    /// `None`: the account or the heap has not the room.
    pub fn new(n: usize) -> Option<Held> {
        (free() >= n && ROOM.draw(n as u64)).then_some(Held(n as u64))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        ROOM.give(self.0);
    }
}

/// `n` times `v`, or `None` where the heap has not the room.
pub fn filled<T: Clone>(n: usize, v: T) -> Option<Vec<T>> {
    let mut o = Vec::new();
    o.try_reserve_exact(n).ok()?;
    o.resize(n, v);
    Some(o)
}

/// CODECSIZE (SR10636): what a person is told when a film or an edit is not shown whole: every such sentence is here.
pub mod words {
    /// A film: packets over their share of work were left out.
    pub const FILM_WORK: &str = "Some pictures of this film take too much work to decode and are left out.";
    /// A film: its pictures became too large in mid-play, and the bars stand for them.
    pub const FILM_LARGE: &str = "This film's pictures need more memory than there is. A test picture is shown.";
    /// A film: its pictures became of a kind no decoder here has.
    pub const FILM_KIND: &str = "This film has pictures that Stria cannot decode. A test picture is shown.";
    /// STRIAEDLBADPKT: at the end of an edit that went on past damaged packets.
    pub const EDIT_DAMAGED: &str = "Parts of this edit are damaged and could not be shown or heard.";
    /// The same when nothing was damaged: a decoder was refused the room or the work.
    pub const EDIT_LARGE: &str = "Parts of this edit need more memory or work than there is, and could not be shown.";
}

/// THE rule: `cost` against `room` (the program's `room()`, or a caller's override). `Err((need, room))` refuses.
pub fn admit(cost: usize, room: usize) -> Result<(), (usize, usize)> {
    if cost > room { Err((cost, room)) } else { Ok(()) }
}
